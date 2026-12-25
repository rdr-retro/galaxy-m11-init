//! Pide una dirección a la red (DHCP, RFC 2131) y la pone en la tarjeta.
use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd};
use std::time::{Duration, Instant};

const MAGIC: [u8; 4] = [99, 130, 83, 99];
const DISCOVER: u8 = 1;
const OFFER: u8 = 2;
const REQUEST: u8 = 3;
const ACK: u8 = 5;
const NAK: u8 = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Lease {
    pub address: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub router: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    pub server: Ipv4Addr,
    pub seconds: u32,
}

fn message(kind: u8, xid: u32, mac: [u8; 6], wanted: Option<&Lease>) -> Vec<u8> {
    let mut m = vec![0u8; 236];
    m[..4].copy_from_slice(&[1, 1, 6, 0]);
    m[4..8].copy_from_slice(&xid.to_be_bytes());
    // Respuesta a todos: aún no tenemos dirección a la que contestar.
    m[10] = 0x80;
    m[28..34].copy_from_slice(&mac);
    m.extend(MAGIC);
    m.extend([53, 1, kind]);
    m.extend([61, 7, 1]);
    m.extend(mac);
    if let Some(l) = wanted {
        m.extend([50, 4]);
        m.extend(l.address.octets());
        m.extend([54, 4]);
        m.extend(l.server.octets());
    }
    m.extend([55, 4, 1, 3, 6, 51, 255]);
    m.resize(m.len().max(300), 0);
    m
}

/// Tipo de mensaje y lo que ofrece, si es respuesta a `xid`.
fn read(m: &[u8], xid: u32, mac: [u8; 6]) -> Option<(u8, Lease)> {
    if m.len() < 240 || m[0] != 2 || m[4..8] != xid.to_be_bytes() || m[28..34] != mac || m[236..240] != MAGIC { return None; }
    let ip = |b: &[u8]| Some(Ipv4Addr::new(*b.first()?, *b.get(1)?, *b.get(2)?, *b.get(3)?));
    let mut kind = 0;
    let mut lease = Lease {
        address: ip(&m[16..20])?, mask: Ipv4Addr::new(255, 255, 255, 0), router: None, dns: Vec::new(),
        server: ip(&m[20..24])?, seconds: 3600,
    };
    let mut rest = &m[240..];
    while let [code, tail @ ..] = rest {
        if *code == 255 { break; }
        if *code == 0 { rest = tail; continue; }
        let [len, tail @ ..] = tail else { break };
        let Some(value) = tail.get(..*len as usize) else { break };
        match code {
            1 => lease.mask = ip(value).unwrap_or(lease.mask),
            3 => lease.router = ip(value),
            6 => lease.dns = value.chunks_exact(4).filter_map(ip).collect(),
            51 => if let Ok(b) = value.try_into() { lease.seconds = u32::from_be_bytes(b) },
            53 => kind = value.first().copied().unwrap_or(0),
            54 => lease.server = ip(value).unwrap_or(lease.server),
            _ => {}
        }
        rest = &tail[*len as usize..];
    }
    Some((kind, lease))
}

fn check(rc: i32) -> io::Result<()> { if rc < 0 { Err(io::Error::last_os_error()) } else { Ok(()) } }

fn socket(card: &str) -> io::Result<UdpSocket> {
    unsafe {
        let fd = libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0);
        check(fd)?;
        let s = UdpSocket::from_raw_fd(fd);
        let on = 1i32;
        check(libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_REUSEADDR, (&on as *const i32).cast(), 4))?;
        check(libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_BINDTODEVICE, card.as_ptr().cast(), card.len() as u32))?;
        let mut at: libc::sockaddr_in = std::mem::zeroed();
        at.sin_family = libc::AF_INET as _;
        at.sin_port = 68u16.to_be();
        check(libc::bind(fd, (&at as *const libc::sockaddr_in).cast(), std::mem::size_of_val(&at) as u32))?;
        s.set_broadcast(true)?;
        s.set_read_timeout(Some(Duration::from_millis(500)))?;
        Ok(s)
    }
}

pub(super) fn ask(card: &str, mac: [u8; 6]) -> io::Result<Lease> {
    let s = socket(card)?;
    let mut noise = [0u8; 4];
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut noise)?;
    let xid = u32::from_ne_bytes(noise);
    let mut offer: Option<Lease> = None;
    let mut buf = [0u8; 1500];
    let mut refused = false;
    for wait in [1u64, 2, 3, 4, 5, 6] {
        let kind = if offer.is_some() { REQUEST } else { DISCOVER };
        s.send_to(&message(kind, xid, mac, offer.as_ref()), (Ipv4Addr::BROADCAST, 67))?;
        let until = Instant::now() + Duration::from_secs(wait);
        while Instant::now() < until {
            let Ok(n) = s.recv(&mut buf) else { continue };
            match read(&buf[..n], xid, mac) {
                Some((OFFER, l)) if offer.is_none() => {
                    s.send_to(&message(REQUEST, xid, mac, Some(&l)), (Ipv4Addr::BROADCAST, 67))?;
                    offer = Some(l);
                }
                Some((ACK, l)) => return Ok(l),
                Some((NAK, _)) => { offer = None; refused = true; break; }
                _ => {}
            }
        }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, if refused { "la red rechaza la dirección" } else { "la red no da dirección" }))
}

struct Requests { fd: std::fs::File, name: [libc::c_char; libc::IFNAMSIZ] }

impl Requests {
    fn new(card: &str) -> io::Result<Requests> {
        let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
        check(fd)?;
        let mut name = [0 as libc::c_char; libc::IFNAMSIZ];
        for (to, from) in name.iter_mut().zip(card.bytes().take(libc::IFNAMSIZ - 1)) { *to = from as _; }
        Ok(Requests { fd: unsafe { std::fs::File::from_raw_fd(fd) }, name })
    }

    fn call(&self, what: u64, fill: impl FnOnce(&mut libc::ifreq)) -> io::Result<libc::ifreq> {
        let mut r: libc::ifreq = unsafe { std::mem::zeroed() };
        r.ifr_name = self.name;
        fill(&mut r);
        check(unsafe { libc::ioctl(self.fd.as_raw_fd(), what as _, &mut r) })?;
        Ok(r)
    }
}

fn address(ip: Ipv4Addr) -> libc::sockaddr {
    unsafe {
        let mut a: libc::sockaddr_in = std::mem::zeroed();
        a.sin_family = libc::AF_INET as _;
        a.sin_addr.s_addr = u32::from_ne_bytes(ip.octets());
        std::mem::transmute(a)
    }
}

pub(super) fn turn_on(card: &str) -> io::Result<()> {
    let r = Requests::new(card)?;
    let now = r.call(libc::SIOCGIFFLAGS as u64, |_| {})?;
    r.call(libc::SIOCSIFFLAGS as u64, |r| unsafe { r.ifr_ifru.ifru_flags = now.ifr_ifru.ifru_flags | libc::IFF_UP as i16 }).map(|_| ())
}

/// Pone la dirección, la salida a internet y los servidores de nombres.
pub(super) fn apply(card: &str, lease: &Lease) -> io::Result<()> {
    let r = Requests::new(card)?;
    r.call(libc::SIOCSIFADDR as u64, |r| r.ifr_ifru.ifru_addr = address(lease.address))?;
    r.call(libc::SIOCSIFNETMASK as u64, |r| r.ifr_ifru.ifru_netmask = address(lease.mask))?;
    if let Some(router) = lease.router {
        let mut route: libc::rtentry = unsafe { std::mem::zeroed() };
        route.rt_dst = address(Ipv4Addr::UNSPECIFIED);
        route.rt_genmask = address(Ipv4Addr::UNSPECIFIED);
        route.rt_gateway = address(router);
        route.rt_flags = (libc::RTF_UP | libc::RTF_GATEWAY) as _;
        let name = crate::cstr(card);
        route.rt_dev = name.as_ptr() as *mut _;
        let rc = unsafe { libc::ioctl(r.fd.as_raw_fd(), libc::SIOCADDRT as _, &route) };
        if rc < 0 && io::Error::last_os_error().raw_os_error() != Some(libc::EEXIST) { return Err(io::Error::last_os_error()); }
    }
    let _ = std::fs::create_dir_all("/etc");
    let names = lease.dns.iter().copied().chain(lease.router.filter(|_| lease.dns.is_empty()));
    std::fs::write("/etc/resolv.conf", names.map(|d| format!("nameserver {d}\n")).collect::<String>())
}

/// Quita la dirección; el núcleo quita con ella las rutas.
pub(super) fn clear(card: &str) {
    if let Ok(r) = Requests::new(card) {
        let _ = r.call(libc::SIOCSIFADDR as u64, |r| r.ifr_ifru.ifru_addr = address(Ipv4Addr::UNSPECIFIED));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_lo_que_ofrece_la_red() {
        let mac = [2, 0, 0, 1, 2, 3];
        let mut m = message(DISCOVER, 7, mac, None);
        assert!(read(&m, 7, mac).is_none(), "lo que enviamos no es una respuesta");
        m.truncate(240);
        m[0] = 2;
        m[16..20].copy_from_slice(&[192, 168, 1, 40]);
        m.extend([53, 1, OFFER, 1, 4, 255, 255, 0, 0, 3, 4, 192, 168, 1, 1, 0, 6, 8, 1, 1, 1, 1, 9, 9, 9, 9, 51, 4, 0, 0, 14, 16, 54, 4, 192, 168, 1, 2, 255]);
        let (kind, l) = read(&m, 7, mac).unwrap();
        assert_eq!((kind, l.address, l.mask, l.seconds), (OFFER, Ipv4Addr::new(192, 168, 1, 40), Ipv4Addr::new(255, 255, 0, 0), 3600));
        assert_eq!((l.router, l.dns.len(), l.server), (Some(Ipv4Addr::new(192, 168, 1, 1)), 2, Ipv4Addr::new(192, 168, 1, 2)));
        assert!(read(&m, 8, mac).is_none(), "respuesta para otro");
        m.truncate(250);
        assert!(read(&m, 7, mac).is_some(), "cortada a medias no rompe");
    }
}
