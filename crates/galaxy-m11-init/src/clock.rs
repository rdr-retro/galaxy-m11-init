//! Hora por red (SNTP, RFC 4330): el reloj del teléfono lo ponía Android y
//! aquí nadie más lo corrige.
use std::net::UdpSocket;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SERVERS: [&str; 3] = ["time.cloudflare.com:123", "pool.ntp.org:123", "time.nist.gov:123"];
/// Segundos entre 1900 y 1970.
const EPOCH: u64 = 2_208_988_800;
/// 1 de diciembre de 2026: antes de eso, la respuesta no puede ser verdad.
const EARLIEST: u64 = 1_796_083_200;

/// Hora de una respuesta al paquete marcado con `mark`.
fn parse(reply: &[u8], mark: &[u8]) -> Option<Duration> {
    // Modo servidor, sincronizado, y que conteste a nuestra pregunta.
    if reply.len() < 48 || reply[0] & 7 != 4 || reply[0] >> 6 == 3 || !(1..16).contains(&reply[1]) || &reply[24..32] != mark { return None; }
    let word = |i: usize| u32::from_be_bytes(reply[i..i + 4].try_into().expect("cuatro bytes")) as u64;
    // Desde 2036 la cuenta empieza otra vez en cero.
    let secs = if word(40) < 1 << 31 { word(40) + (1 << 32) } else { word(40) }.checked_sub(EPOCH)?;
    (secs > EARLIEST).then(|| Duration::new(secs, (word(44) * 1_000_000_000 >> 32) as u32))
}

fn ask(server: &str) -> Option<Duration> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect(server).ok()?;
    socket.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut mark = [0u8; 8];
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom").ok()?, &mut mark).ok()?;
    let mut packet = [0u8; 48];
    packet[0] = 4 << 3 | 3;
    packet[40..48].copy_from_slice(&mark);
    let sent = std::time::Instant::now();
    socket.send(&packet).ok()?;
    let mut reply = [0u8; 128];
    let n = socket.recv(&mut reply).ok()?;
    Some(parse(&reply[..n], &mark)? + sent.elapsed() / 2)
}

/// Pone el reloj en hora si va mal. Solo en el teléfono.
pub(super) fn sync() {
    if std::process::id() != 1 { return; }
    let Some(now) = SERVERS.iter().find_map(|s| ask(s)) else { return crate::log("reloj: ningún servidor de hora contesta") };
    let mine = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let off = now.as_secs_f64() - mine.as_secs_f64();
    if off.abs() < 1.0 { return; }
    let t = libc::timespec { tv_sec: now.as_secs() as _, tv_nsec: now.subsec_nanos() as _ };
    let ok = unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &t) } == 0;
    crate::log(&format!("reloj: iba {off:.1} s mal; {}", if ok { "en hora" } else { "no se deja corregir" }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_answer_sets_the_clock() {
        let mark = [7u8; 8];
        let mut r = [0u8; 48];
        (r[0], r[1]) = (0x24, 2);
        r[24..32].copy_from_slice(&mark);
        r[40..44].copy_from_slice(&((1_800_000_000 + EPOCH) as u32).to_be_bytes());
        r[44] = 0x80;
        assert_eq!(parse(&r, &mark), Some(Duration::new(1_800_000_000, 500_000_000)));
        assert_eq!(parse(&r, &[1; 8]), None, "respuesta a otra pregunta");
        for (i, v) in [(0, 0xe4), (0, 0x23), (1, 0), (40, 0x80)] {
            let mut bad = r;
            bad[i] = v;
            assert_eq!(parse(&bad, &mark), None, "byte {i}");
        }
        assert_eq!(parse(&r[..40], &mark), None);
    }
}
