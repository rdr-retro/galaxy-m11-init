//! Módem del M11 (Qualcomm, dentro del propio procesador): encenderlo, darle
//! su «disco», encender la radio y contar la cobertura a `asteroid_vm::phone`.
//!
//! El módem no llega solo a sus particiones (`modemst1`, `modemst2`, `fsg`,
//! `fsc`): se las pide al sistema. Ahí está el IMEI, así que se abren de SOLO
//! LECTURA y lo que él escribe se queda en memoria hasta apagar.
//!
//! Se habla con él por el bus del núcleo (`AF_MSM_IPC`) con mensajes QMI. En el
//! registro no se escribe nada que identifique a la persona, la tarjeta o el
//! operador.
use crate::wifi::{mount_ro, node, partition};
use asteroid_vm::phone::{self, Call, CallState, Order, Radio, Sim};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn say(msg: &str) { crate::log_sync(&format!("módem: {msg}")); }

const FIRMWARE: &str = "/mnt/vendor/firmware-modem";
const SECTOR: usize = 512;

// ---- Mensajes QMI ----

const REQUEST: u8 = 0;
const RESPONSE: u8 = 2;
const HEADER: usize = 7;
const RESULT: u8 = 2;

/// Mensaje con sus campos (tipo, bytes).
fn encode(flags: u8, transaction: u16, id: u16, fields: &[(u8, &[u8])]) -> Vec<u8> {
    let mut out = vec![flags];
    out.extend(transaction.to_le_bytes());
    out.extend(id.to_le_bytes());
    out.extend((fields.iter().map(|f| 3 + f.1.len()).sum::<usize>() as u16).to_le_bytes());
    for (kind, data) in fields {
        out.push(*kind);
        out.extend((data.len() as u16).to_le_bytes());
        out.extend(*data);
    }
    out
}

/// Un campo de un mensaje. Nada de lo que llega del módem se da por bueno:
/// las longitudes que no cuadran acaban en `None`.
fn field(msg: &[u8], kind: u8) -> Option<&[u8]> {
    let mut rest = msg.get(HEADER..)?;
    while let [k, a, b, tail @ ..] = rest {
        let data = tail.get(..usize::from(u16::from_le_bytes([*a, *b])))?;
        if *k == kind { return Some(data); }
        rest = &tail[data.len()..];
    }
    None
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> { Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?)) }
fn u16_at(data: &[u8], at: usize) -> Option<u16> { Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?)) }

fn accepted(msg: &[u8]) -> bool { field(msg, RESULT).and_then(|r| u16_at(r, 0)) == Some(0) }

// ---- Bus del núcleo ----

const AF_MSM_IPC: i32 = 27;
const BY_NAME: u8 = 1;
const BY_PORT: u8 = 2;

/// `struct sockaddr_msm_ipc`: 20 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Address { family: u16, _a: u16, kind: u8, _b: [u8; 3], first: u32, second: u32, _c: u32 }

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Server { node: u32, port: u32, service: u32, instance: u32 }

#[repr(C)]
#[derive(Default)]
struct Lookup { service: u32, instance: u32, room: i32, found: i32, mask: u32, servers: [Server; 16] }

const LOOKUP: u32 = 0xc014_c302;
const RULES: u32 = 0x8010_c305;

fn check(r: isize) -> io::Result<usize> { if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r as usize) } }

struct Bus(OwnedFd);

impl Bus {
    fn open() -> io::Result<Bus> {
        // SAFETY: socket nuevo; si es válido, pasa a ser nuestro.
        unsafe {
            let fd = check(libc::socket(AF_MSM_IPC, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) as isize)?;
            Ok(Bus(OwnedFd::from_raw_fd(fd as i32)))
        }
    }

    /// Ofrece un servicio con ese número.
    fn offer(service: u32, instance: u32) -> io::Result<Bus> {
        let bus = Bus::open()?;
        let me = Address { family: AF_MSM_IPC as u16, kind: BY_NAME, first: service, second: instance, ..Address::default() };
        // SAFETY: dirección completa y viva durante la llamada.
        check(unsafe { libc::bind(bus.0.as_raw_fd(), (&raw const me).cast(), size_of::<Address>() as u32) } as isize)?;
        Ok(bus)
    }

    fn find(&self, service: u32) -> Option<Address> {
        let mut q = Lookup { service, room: 16, ..Lookup::default() };
        // SAFETY: `q` tiene sitio para los 16 que se piden.
        if unsafe { libc::ioctl(self.0.as_raw_fd(), LOOKUP as _, &raw mut q) } < 0 { return None; }
        let s = q.servers.iter().take(q.found.clamp(0, 16) as usize).next()?;
        Some(Address { family: AF_MSM_IPC as u16, kind: BY_PORT, first: s.node, second: s.port, ..Address::default() })
    }

    fn send(&self, to: &Address, msg: &[u8]) -> io::Result<usize> {
        // SAFETY: ambos punteros viven durante la llamada, con su tamaño.
        check(unsafe { libc::sendto(self.0.as_raw_fd(), msg.as_ptr().cast(), msg.len(), 0, (&raw const *to).cast(), size_of::<Address>() as u32) })
    }

    fn receive(&self, buf: &mut [u8]) -> io::Result<(usize, Address)> {
        let mut from = Address::default();
        let mut len = size_of::<Address>() as u32;
        // SAFETY: ídem; el núcleo no escribe más de `len`.
        let n = check(unsafe { libc::recvfrom(self.0.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0, (&raw mut from).cast(), &raw mut len) })?;
        Ok((n, from))
    }

    fn wait(&self, limit: Duration) -> bool {
        let mut p = libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: un solo descriptor, válido.
        unsafe { libc::poll(&raw mut p, 1, limit.as_millis() as i32) > 0 }
    }
}

/// El núcleo no deja enviar nada por el bus hasta que alguien entrega sus
/// reglas de permisos. Sin reglas propias valen las suyas: solo root.
fn open_bus() -> io::Result<()> {
    let bus = Bus::open()?;
    let none = [0u32; 4];
    // SAFETY: estructura vacía del tamaño que lleva la orden. La rechaza, pero
    // al cerrarse el socket el núcleo da las reglas por entregadas.
    unsafe { libc::ioctl(bus.0.as_raw_fd(), RULES as _, none.as_ptr()) };
    Ok(())
}

/// Pregunta a un servicio del módem.
fn ask(service: u32, id: u16, fields: &[(u8, &[u8])]) -> Option<Vec<u8>> {
    let bus = Bus::open().ok()?;
    let to = bus.find(service)?;
    bus.send(&to, &encode(REQUEST, 1, id, fields)).ok()?;
    let started = Instant::now();
    let limit = Duration::from_secs(5);
    let mut buf = vec![0; 8192];
    while let Some(left) = limit.checked_sub(started.elapsed()).filter(|d| !d.is_zero()) {
        if !bus.wait(left) { return None; }
        let (n, _) = bus.receive(&mut buf).ok()?;
        if n >= HEADER && buf[0] == RESPONSE && u16_at(&buf, 3) == Some(id) {
            buf.truncate(n);
            return Some(buf);
        }
    }
    None
}

// ---- Disco del módem ----

const DISK_SERVICE: u32 = 14;
const PARTS: [(&str, &str); 4] = [("/boot/modem_fs1", "modemst1"), ("/boot/modem_fs2", "modemst2"), ("/boot/modem_fsg", "fsg"), ("/boot/modem_fsc", "fsc")];

/// Una partición que solo se lee, con lo escrito encima en memoria.
struct Disk { file: File, sectors: u64, written: HashMap<u64, [u8; SECTOR]> }

impl Disk {
    fn read(&self, sector: u64, out: &mut [u8; SECTOR]) -> io::Result<()> {
        match self.written.get(&sector) {
            Some(s) => { *out = *s; Ok(()) }
            None => self.file.read_exact_at(out, sector * SECTOR as u64),
        }
    }
}

/// Memoria que comparten el módem y el sistema.
trait Shared {
    fn base(&self) -> u64;
    fn size(&self) -> u64;
    /// `at` y el tamaño ya están comprobados.
    fn load(&self, at: usize, out: &mut [u8; SECTOR]);
    fn store(&mut self, at: usize, data: &[u8; SECTOR]);
}

struct Window { at: *mut u32, base: u64, size: u64 }
// SAFETY: solo la usa el hilo del disco.
unsafe impl Send for Window {}

impl Window {
    fn open() -> io::Result<Window> {
        let dir = fs::read_dir("/sys/class/uio")?.flatten().map(|e| e.path())
            .find(|p| fs::read_to_string(p.join("name")).is_ok_and(|n| n.trim() == "rmtfs"))
            .ok_or_else(|| io::Error::other("no está su memoria compartida"))?;
        let number = |name: &str| fs::read_to_string(dir.join("maps/map0").join(name)).ok()
            .and_then(|t| u64::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok()).ok_or_else(|| io::Error::other("memoria compartida sin medidas"));
        let (base, size) = (number("addr")?, number("size")?);
        node("/dev/uio-modem", libc::S_IFCHR, &dir.join("dev"))?;
        let file = File::options().read(true).write(true).open("/dev/uio-modem")?;
        // SAFETY: proyección nueva del tamaño que declara el controlador.
        let at = unsafe { libc::mmap(std::ptr::null_mut(), size as usize, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if at == libc::MAP_FAILED { return Err(io::Error::last_os_error()); }
        Ok(Window { at: at.cast(), base, size })
    }
}

impl Shared for Window {
    fn base(&self) -> u64 { self.base }
    fn size(&self) -> u64 { self.size }
    // Memoria sin caché: solo accesos de 4 bytes alineados.
    fn load(&self, at: usize, out: &mut [u8; SECTOR]) {
        for (i, w) in out.chunks_exact_mut(4).enumerate() {
            // SAFETY: `at + SECTOR` cabe y `at` es múltiplo de 4.
            w.copy_from_slice(&unsafe { self.at.add(at / 4 + i).read_volatile() }.to_ne_bytes());
        }
    }
    fn store(&mut self, at: usize, data: &[u8; SECTOR]) {
        for (i, w) in data.chunks_exact(4).enumerate() {
            // SAFETY: ídem.
            unsafe { self.at.add(at / 4 + i).write_volatile(u32::from_ne_bytes([w[0], w[1], w[2], w[3]])) };
        }
    }
}

const OPEN: u16 = 1;
const CLOSE: u16 = 2;
const TRANSFER: u16 = 3;
const BUFFER: u16 = 4;
const ERRORS: u16 = 5;

/// Atiende una petición del módem y devuelve la respuesta.
fn serve(disks: &mut [Option<Disk>; 4], shared: &mut impl Shared, msg: &[u8]) -> Option<Vec<u8>> {
    if msg.len() < HEADER || msg[0] != REQUEST { return None; }
    let (transaction, id) = (u16_at(msg, 1)?, u16_at(msg, 3)?);
    let extra: Option<Vec<u8>> = match id {
        OPEN => field(msg, 1).and_then(|name| PARTS.iter().position(|p| p.0.as_bytes() == name))
            .filter(|i| disks[*i].is_some()).map(|i| (i as u32 + 1).to_le_bytes().to_vec()),
        CLOSE => Some(Vec::new()),
        TRANSFER => transfer(disks, shared, msg).map(|()| Vec::new()),
        BUFFER => field(msg, 2).and_then(|f| u32_at(f, 0)).filter(|n| u64::from(*n) <= shared.size()).map(|_| shared.base().to_le_bytes().to_vec()),
        ERRORS => Some(vec![0]),
        _ => None,
    };
    // Resultado y código de error: QMI_ERR_INTERNAL.
    let result: [u8; 4] = if extra.is_some() { [0; 4] } else { [1, 0, 3, 0] };
    let mut fields: Vec<(u8, &[u8])> = vec![(RESULT, &result)];
    if let Some(e) = extra.as_deref().filter(|e| !e.is_empty()) { fields.push((0x10, e)); }
    Some(encode(RESPONSE, transaction, id, &fields))
}

fn transfer(disks: &mut [Option<Disk>; 4], shared: &mut impl Shared, msg: &[u8]) -> Option<()> {
    let which = u32_at(field(msg, 1)?, 0)?.checked_sub(1)? as usize;
    let disk = disks.get_mut(which)?.as_mut()?;
    let write = match field(msg, 2)? { [0] => false, [1] => true, _ => return None };
    let (count, list) = field(msg, 3)?.split_first()?;
    if list.len() < usize::from(*count) * 12 { return None; }
    for part in list.chunks_exact(12).take((*count).into()) {
        let (sector, at, sectors) = (u64::from(u32_at(part, 0)?), u64::from(u32_at(part, 4)?), u64::from(u32_at(part, 8)?));
        let at = at.checked_sub(shared.base()).unwrap_or(at);
        if sector + sectors > disk.sectors || at + sectors * SECTOR as u64 > shared.size() || at % 4 != 0 { return None; }
        let mut data = [0; SECTOR];
        for i in 0..sectors {
            let place = (at + i * SECTOR as u64) as usize;
            if write {
                shared.load(place, &mut data);
                disk.written.insert(sector + i, data);
            } else {
                disk.read(sector + i, &mut data).ok()?;
                shared.store(place, &data);
            }
        }
    }
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
    Some(())
}

fn open_disks() -> io::Result<[Option<Disk>; 4]> {
    let mut out = [None, None, None, None];
    for (slot, (_, name)) in out.iter_mut().zip(PARTS) {
        let Some(dir) = partition(Path::new("/sys/class/block"), name) else { continue };
        let device = format!("/dev/block-{name}");
        node(&device, libc::S_IFBLK, &dir.join("dev"))?;
        let file = File::open(&device)?; // solo lectura, siempre
        let sectors = fs::read_to_string(dir.join("size"))?.trim().parse().map_err(io::Error::other)?;
        *slot = Some(Disk { file, sectors, written: HashMap::new() });
    }
    if out.iter().take(3).any(Option::is_none) { return Err(io::Error::other("faltan sus particiones")); }
    Ok(out)
}

fn disk_service() -> io::Result<()> {
    let (mut disks, mut shared, bus) = (open_disks()?, Window::open()?, Bus::offer(DISK_SERVICE, 1)?);
    std::thread::Builder::new().name("módem-disco".into()).spawn(move || {
        let mut buf = vec![0; 8192];
        loop {
            match bus.receive(&mut buf) {
                Ok((n, from)) => if let Some(answer) = serve(&mut disks, &mut shared, &buf[..n]) { let _ = bus.send(&from, &answer); },
                // El módem se ha reiniciado: su puerto ya no existe.
                Err(e) if matches!(e.raw_os_error(), Some(libc::EINTR | libc::ENETRESET | libc::ECONNRESET)) => {}
                Err(e) => { say(&format!("su disco: {e}")); std::thread::sleep(Duration::from_secs(1)); }
            }
        }
    })?;
    Ok(())
}

// ---- Tarjeta y red ----

const DMS: u32 = 2;
const NAS: u32 = 3;
const VOICE: u32 = 9;
const UIM: u32 = 11;

const ONLINE: u8 = 0;
const LOW_POWER: u8 = 1;

/// Estado de la primera SIM que haya en las ranuras.
fn card(msg: &[u8]) -> Sim {
    fn parse(data: &[u8]) -> Option<Sim> {
        let (cards, mut rest) = data.get(8..)?.split_first()?;
        let mut seen = Sim::Absent;
        for _ in 0..*cards {
            let head = rest.get(..6)?;
            rest = &rest[6..];
            for _ in 0..head[5] {
                let (state, personal, aid) = (*rest.get(1)?, *rest.get(2)?, usize::from(*rest.get(6)?));
                rest = rest.get(7 + aid + 7..)?;
                if head[0] != 1 { continue; }
                let sim = match state {
                    2 => Sim::NeedsPin,
                    3 => Sim::NeedsPuk,
                    4 | 5 if personal > 1 => Sim::Locked,
                    7 => Sim::Ready,
                    _ => Sim::Unknown,
                };
                if matches!(seen, Sim::Absent | Sim::Unknown) { seen = sim; }
            }
            if head[0] == 1 && seen == Sim::Absent { seen = Sim::Unknown; }
        }
        Some(seen)
    }
    field(msg, 0x10).and_then(parse).unwrap_or(Sim::Unknown)
}

/// Nombre del operador que da la tarjeta o, si no, la red (`Get PLMN Name`).
/// El de `Get Serving System` llega a veces comprimido en 7 bits.
fn operator(msg: &[u8]) -> Option<String> {
    fn text(encoding: u8, data: &[u8]) -> Option<String> {
        let text = match encoding {
            0 => String::from_utf8_lossy(data).into_owned(),
            1 => String::from_utf16_lossy(&data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
            _ => return None,
        };
        let text = text.trim();
        (!text.is_empty() && text.chars().all(|c| !c.is_control() && c != char::REPLACEMENT_CHARACTER)).then(|| text.to_string())
    }
    let data = field(msg, 0x10)?;
    // Del proveedor (codificación, longitud), corto y largo (con dos bytes más).
    let (spn, rest) = data.get(2..)?.split_at_checked((*data.get(1)?).into())?;
    let short_encoding = *rest.first()?;
    let (short, rest) = rest.get(4..)?.split_at_checked((*rest.get(3)?).into())?;
    let long = rest.get(4..)?.get(..usize::from(*rest.get(3)?))?;
    text(data[0], spn).or_else(|| text(rest[0], long)).or_else(|| text(short_encoding, short))
}

/// Red en la que está (`Get Serving System`): registrado, itinerancia y nombre.
fn network(msg: &[u8]) -> (bool, bool, String, Radio) {
    let registered = field(msg, 1).is_some_and(|s| s.first() == Some(&1));
    let radio = field(msg, 1).and_then(|s| s.get(5)).map_or(Radio::None, |r| match r { 4 => Radio::Gsm, 5 | 9 => Radio::Umts, 8 => Radio::Lte, _ => Radio::None });
    let roaming = field(msg, 0x10).is_some_and(|r| r.first() == Some(&0));
    let name = field(msg, 0x12).and_then(|p| p.get(5..5 + usize::from(*p.get(4)?))).map(|n| String::from_utf8_lossy(n).trim().to_string())
        .filter(|n| n.chars().all(|c| !c.is_control() && c != char::REPLACEMENT_CHARACTER)).unwrap_or_default();
    (registered, roaming, name, radio)
}

/// dBm de la tecnología en uso (`Get Signal Info`).
fn signal(msg: &[u8], radio: Radio) -> Option<i32> {
    let first = |kind| field(msg, kind).and_then(|f| f.first()).map(|v| i32::from(*v as i8));
    match radio {
        Radio::Gsm => first(0x12),
        Radio::Umts => first(0x13),
        Radio::Lte => field(msg, 0x14).and_then(|f| u16_at(f, 2)).map(|v| i32::from(v as i16)),
        Radio::None => None,
    }
}

fn mode() -> Option<u8> { ask(DMS, 0x2d, &[]).and_then(|m| field(&m, 1)?.first().copied()) }

/// Enciende el módem y se queda vigilando la cobertura.
pub(super) fn start() {
    // Que no compita con el arranque de la pantalla.
    std::thread::sleep(Duration::from_secs(6));
    let trial = match crate::trial::begin("modem", 2) {
        Ok(Some(t)) => t,
        Ok(None) => return say("los últimos intentos no terminaron: esta vez, sin él"),
        Err(e) => return say(&format!("sin sitio para la marca de seguridad ({e}): no se enciende")),
    };
    let started = Instant::now();
    if let Err(e) = power_on() {
        say(&format!("no se enciende: {e}"));
        return trial.passed();
    }
    say(&format!("encendido en {} ms", started.elapsed().as_millis()));
    phone::set(phone::State { sim: Sim::Unknown, ..phone::State::default() });
    std::thread::Builder::new().name("llamadas".into()).spawn(calls).ok();
    let mut trial = Some(trial);
    let mut last = None;
    loop {
        let wanted = if asteroid_vm::gui::qs_state().airplane { LOW_POWER } else { ONLINE };
        if mode().is_some_and(|now| now != wanted) {
            let done = ask(DMS, 0x2e, &[(1, &[wanted])]).is_some_and(|m| accepted(&m));
            say(&format!("radio {}: {}", if wanted == ONLINE { "encendida" } else { "apagada (modo avión)" }, if done { "hecho" } else { "no lo acepta" }));
        }
        let mut now = phone::State { sim: ask(UIM, 0x2f, &[]).map_or(Sim::Unknown, |m| card(&m)), ..phone::State::default() };
        if let Some(m) = ask(NAS, 0x24, &[]) { (now.registered, now.roaming, now.operator, now.radio) = network(&m); }
        if now.registered {
            if let Some(name) = ask(NAS, 0x44, &[]).and_then(|m| operator(&m)) { now.operator = name; }
            now.signal = ask(NAS, 0x4f, &[]).and_then(|m| signal(&m, now.radio));
        }
        let summary = (now.sim, now.registered, now.radio);
        if last != Some(summary) {
            last = Some(summary);
            say(&format!("SIM {:?}, {}, {:?}, {} dBm", now.sim, if now.registered { "con red" } else { "sin red" }, now.radio, now.signal.unwrap_or(0)));
        }
        let settled = now.registered;
        phone::set(now);
        if settled || started.elapsed() > Duration::from_secs(60) { if let Some(t) = trial.take() { t.passed(); } }
        std::thread::sleep(Duration::from_secs(if settled { 5 } else { 2 }));
    }
}

// ---- Llamadas ----

const DIAL: u16 = 0x20;
const HANG_UP: u16 = 0x21;
const ANSWER: u16 = 0x22;
// 0x28, que manda varios de golpe, es solo de las redes CDMA.
const TONE: u16 = 0x29;
const TONE_END: u16 = 0x2a;
/// Con 8 termina todas; con 3 retiene la que habla o recupera la retenida.
const MANAGE: u16 = 0x31;
const CALLS: u16 = 0x2f;
const CALLS_CHANGED: u16 = 0x2e;

/// La llamada que hay que enseñar. `None` si el mensaje no trae la lista.
fn current_call(msg: &[u8]) -> Option<Option<Call>> {
    let (list, numbers) = match (msg[0], u16_at(msg, 3)?) {
        (4, CALLS_CHANGED) => (field(msg, 1)?, field(msg, 0x10)),
        (RESPONSE, CALLS) => match field(msg, 0x10) { Some(l) => (l, field(msg, 0x11)), None => return Some(None) },
        _ => return None,
    };
    let (count, list) = list.split_first()?;
    let found = list.chunks_exact(7).take((*count).into()).find_map(|c| match c[1] {
        2 => Some((c[0], CallState::Ringing)),
        // Iniciando, saliendo, preparando o sonando allí; solo si la hacemos nosotros.
        1 | 4 | 5 | 10 if c[3] == 1 => Some((c[0], CallState::Dialing)),
        3 => Some((c[0], CallState::Talking)),
        6 => Some((c[0], CallState::Held)),
        _ => None,
    });
    Some(found.map(|(id, state)| Call { id, state, number: numbers.and_then(|n| number(n, id)) }))
}

/// Número de quien llama: (llamada, si se puede enseñar, longitud, cifras).
fn number(list: &[u8], call: u8) -> Option<String> {
    let (count, mut rest) = list.split_first()?;
    for _ in 0..*count {
        let [id, shown, len, tail @ ..] = rest else { return None };
        let digits = tail.get(..usize::from(*len))?;
        if *id == call {
            let ok = *shown == 0 && !digits.is_empty() && digits.iter().all(|d| d.is_ascii_digit() || b"+*#".contains(d));
            return ok.then(|| String::from_utf8_lossy(digits).into_owned());
        }
        rest = &tail[digits.len()..];
    }
    None
}

/// Con 0, para.
fn vibrate(ms: u32) {
    let dir = Path::new("/sys/class/leds/vibrator");
    let _ = fs::write(dir.join("duration"), ms.to_string());
    let _ = fs::write(dir.join("activate"), if ms > 0 { "1" } else { "0" });
}

fn calls() {
    let orders = phone::offer();
    loop {
        if let Err(e) = listen(&orders) { say(&format!("llamadas: {e}")); }
        phone::set_call(None);
        std::thread::sleep(Duration::from_secs(3));
    }
}

fn listen(orders: &std::sync::mpsc::Receiver<Order>) -> io::Result<()> {
    let bus = Bus::open()?;
    let to = bus.find(VOICE).ok_or_else(|| io::Error::other("el módem no las ofrece"))?;
    let mut buf = vec![0; 8192];
    let (mut last, mut asked, mut buzzed) = (None, None::<Instant>, None::<Instant>);
    // Se sueltan solos si esto falla: ni el tono ni el micrófono se quedan abiertos.
    let (mut tune, mut voice) = (None, None);
    // A quién se llama, por si el módem no lo dice, y el tono que suena.
    let (mut dialed, mut tone) = (None::<String>, None::<(Instant, u8)>);
    loop {
        if let Some((_, c)) = tone.take_if(|(t, _)| t.elapsed() >= Duration::from_millis(200)) {
            bus.send(&to, &encode(REQUEST, 4, TONE_END, &[(1, &[c])]))?;
        }
        // Los avisos llegan solos; preguntar es por si se pierde alguno.
        let pause = Duration::from_secs(if last.is_some() { 1 } else { 5 });
        if asked.is_none_or(|t| t.elapsed() >= pause) {
            asked = Some(Instant::now());
            bus.send(&to, &encode(REQUEST, 1, CALLS, &[]))?;
        }
        for order in orders.try_iter() {
            // Las teclas no se apuntan: pueden ser una clave.
            let (id, body, what) = match order {
                Order::Answer(c) => (ANSWER, vec![c], "coger"),
                Order::HangUp(c) => (HANG_UP, vec![c], "colgar"),
                Order::Hold(_) => (MANAGE, vec![3], "retener o recuperar"),
                Order::Dial(number) => {
                    dialed = Some(number.clone());
                    (DIAL, number.into_bytes(), "llamar")
                }
                Order::Tone(c, key) => {
                    // Uno detrás de otro: el anterior se corta antes.
                    if let Some((_, c)) = tone.replace((Instant::now(), c)) { bus.send(&to, &encode(REQUEST, 4, TONE_END, &[(1, &[c])]))?; }
                    (TONE, vec![c, key], "tecla")
                }
                Order::Mute(on) => {
                    if let Some(Err(e)) = voice.as_ref().map(|v: &crate::sound::Voice| v.mute(on)) { say(&format!("silenciar: {e}")); }
                    continue;
                }
                Order::Speaker(on) => {
                    if let Some(Err(e)) = voice.as_mut().map(|v: &mut crate::sound::Voice| v.speaker(on)) { say(&format!("altavoz: {e}")); }
                    continue;
                }
            };
            bus.send(&to, &encode(REQUEST, 2, id, &[(1, &body)]))?;
            say(what);
        }
        if last == Some(CallState::Ringing) && buzzed.is_none_or(|t| t.elapsed() >= Duration::from_secs(2)) {
            buzzed = Some(Instant::now());
            if phone::ringer() > 0 { vibrate(1000); }
        }
        if !bus.wait(Duration::from_millis(if last.is_some() { 60 } else { 500 })) { continue; }
        let (n, _) = bus.receive(&mut buf)?;
        let msg = &buf[..n];
        if n < HEADER { continue; }
        if let (RESPONSE, Some(order @ (DIAL | ANSWER | HANG_UP | MANAGE | TONE))) = (msg[0], u16_at(msg, 3)) {
            if !accepted(msg) {
                say(&format!("orden {order:#x} rechazada: {:?}", field(msg, RESULT).and_then(|r| u16_at(r, 2))));
                if order == HANG_UP { bus.send(&to, &encode(REQUEST, 3, MANAGE, &[(1, &[8])]))?; }
            }
        }
        let Some(mut call) = current_call(msg) else { continue };
        match &mut call {
            Some(c) if c.state != CallState::Ringing && c.number.is_none() => c.number.clone_from(&dialed),
            None if last.is_some() => dialed = None,
            _ => {}
        }
        let state = call.as_ref().map(|c| c.state);
        if state != last {
            say(&format!("llamada: {}", match state { Some(CallState::Ringing) => "entrante", Some(CallState::Dialing) => "llamando", Some(CallState::Talking) => "en curso", Some(CallState::Held) => "retenida", None => "terminada" }));
            if last == Some(CallState::Ringing) { vibrate(0); }
            // Primero se suelta lo que sonaba: comparten la tarjeta. Retenida,
            // la voz sigue abierta: conserva el silencio y el altavoz.
            tune = None;
            if !matches!(state, Some(CallState::Dialing | CallState::Talking | CallState::Held)) { voice = None; }
            match state {
                Some(CallState::Ringing) if phone::ringer() == 2 => tune = Some(crate::sound::Ringing::start()),
                // Al llamar, los pitidos los pone la red.
                Some(CallState::Dialing | CallState::Talking) if voice.is_none() => match crate::sound::Voice::start() {
                    Ok(v) => { say("voz conectada"); voice = Some(v); }
                    Err(e) => say(&format!("sin voz: {e}")),
                },
                _ => {}
            }
            (last, buzzed) = (state, None);
        }
        phone::set_call(call);
    }
}

fn power_on() -> io::Result<()> {
    open_bus()?;
    disk_service()?;
    mount_ro("modem", FIRMWARE, "vfat", "shortname=lower")?;
    // Si el módem falla, que se reinicie él y no el teléfono.
    if let Some(dir) = subsystem() { let _ = fs::write(dir.join("restart_level"), "related"); }
    fs::write("/sys/module/firmware_class/parameters/path", format!("{FIRMWARE}/image"))?;
    node("/dev/subsys_modem", libc::S_IFCHR, Path::new("/sys/class/subsys/subsys_modem/dev"))?;
    // Vuelve cuando ha arrancado, y se apaga si nadie lo tiene abierto.
    std::mem::forget(File::open("/dev/subsys_modem")?);
    Ok(())
}

fn subsystem() -> Option<PathBuf> {
    fs::read_dir("/sys/bus/msm_subsys/devices").ok()?.flatten().map(|e| e.path())
        .find(|p| fs::read_to_string(p.join("name")).is_ok_and(|n| n.trim() == "modem"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Memory(Vec<u8>);
    impl Shared for Memory {
        fn base(&self) -> u64 { 0xff80_0000 }
        fn size(&self) -> u64 { self.0.len() as u64 }
        fn load(&self, at: usize, out: &mut [u8; SECTOR]) { out.copy_from_slice(&self.0[at..at + SECTOR]); }
        fn store(&mut self, at: usize, data: &[u8; SECTOR]) { self.0[at..at + SECTOR].copy_from_slice(data); }
    }

    fn io_request(disk: u32, write: u8, sector: u32, at: u32, sectors: u32) -> Vec<u8> {
        let list: Vec<u8> = std::iter::once(1).chain([sector, at, sectors].into_iter().flat_map(u32::to_le_bytes)).collect();
        encode(REQUEST, 9, TRANSFER, &[(1, &disk.to_le_bytes()), (2, &[write]), (3, &list), (4, &[0])])
    }

    #[test]
    fn what_the_modem_writes_never_reaches_the_partition() {
        assert_eq!((size_of::<Address>(), std::mem::offset_of!(Address, kind), std::mem::offset_of!(Address, first)), (20, 4, 8));
        let path = std::env::temp_dir().join(format!("a2r-modem-{}", std::process::id()));
        let original: Vec<u8> = (0..4 * SECTOR).map(|i| (i / SECTOR) as u8 + 1).collect();
        fs::write(&path, &original).unwrap();
        let mut disks = [Some(Disk { file: File::open(&path).unwrap(), sectors: 4, written: HashMap::new() }), None, None, None];
        let mut mem = Memory(vec![0; 4 * SECTOR]);
        let mut go = |mem: &mut Memory, m: &[u8]| serve(&mut disks, mem, m).unwrap();

        let opened = go(&mut mem, &encode(REQUEST, 1, OPEN, &[(1, b"/boot/modem_fs1")]));
        assert!(accepted(&opened) && field(&opened, 0x10) == Some(&[1, 0, 0, 0]));
        assert!(!accepted(&go(&mut mem, &encode(REQUEST, 1, OPEN, &[(1, b"/boot/otra")]))));
        assert!(!accepted(&go(&mut mem, &encode(REQUEST, 1, OPEN, &[(1, b"/boot/modem_fs2")]))), "no está");

        // Lee, escribe encima y vuelve a leer lo suyo.
        assert!(accepted(&go(&mut mem, &io_request(1, 0, 2, 0xff80_0000, 1))));
        assert_eq!(mem.0[0], 3);
        mem.0[..SECTOR].fill(0xaa);
        assert!(accepted(&go(&mut mem, &io_request(1, 1, 2, 0xff80_0000, 1))));
        assert!(accepted(&go(&mut mem, &io_request(1, 0, 1, 0xff80_0200, 2))));
        assert_eq!((mem.0[SECTOR], mem.0[2 * SECTOR]), (2, 0xaa));
        assert_eq!(fs::read(&path).unwrap(), original, "la partición sigue como estaba");

        // Peticiones imposibles.
        for bad in [io_request(1, 0, 4, 0xff80_0000, 1), io_request(1, 0, 0, 0xff80_0000, 5), io_request(1, 1, 0, 0xff80_0601, 1),
                    io_request(1, 0, u32::MAX, 0xff80_0000, u32::MAX), io_request(3, 0, 0, 0xff80_0000, 1), io_request(0, 0, 0, 0, 1), io_request(1, 2, 0, 0, 1)] {
            assert!(!accepted(&go(&mut mem, &bad)));
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reads_calls_numbers_and_operator() {
        let ring = |state: u8, shown: u8| {
            let mut who = vec![1, 1, shown, 9];
            who.extend(b"600000000");
            encode(4, 0, CALLS_CHANGED, &[(1, &[1, 1, state, 0, 2, 3, 0, 0]), (0x10, &who)])
        };
        let call = |m: &[u8]| current_call(m).unwrap().map(|c| (c.id, c.state, c.number));
        assert_eq!(call(&ring(2, 0)), Some((1, CallState::Ringing, Some("600000000".into()))));
        assert_eq!(call(&ring(3, 1)), Some((1, CallState::Talking, None)), "número oculto");
        assert_eq!(call(&ring(9, 0)), None);
        let out = |state: u8| encode(4, 0, CALLS_CHANGED, &[(1, &[1, 1, state, 0, 1, 3, 0, 0])]);
        for state in [1, 4, 5, 10] { assert_eq!(call(&out(state)), Some((1, CallState::Dialing, None))); }
        assert_eq!(call(&ring(10, 0)), None, "la que entra no se está marcando");
        assert_eq!(call(&encode(RESPONSE, 1, CALLS, &[(RESULT, &[0; 4])])), None, "sin llamadas");
        assert!(current_call(&encode(4, 0, 0x32, &[])).is_none(), "otro aviso no cambia nada");
        assert_eq!(number(&[1, 1, 0, 200, b'6'], 1), None, "cortado");

        let name = |spn: &[u8]| {
            let mut d = vec![0, spn.len() as u8];
            d.extend(spn);
            d.extend([0, 0, 0, 2, b'R', b'D', 1, 0, 0, 6, b'R', 0, 0xf3, 0, b'd', 0]);
            operator(&encode(RESPONSE, 1, 0x44, &[(0x10, &d)]))
        };
        assert_eq!((name(b"Prueba"), name(b"")), (Some("Prueba".into()), Some("Ród".into())));
        assert_eq!(operator(&encode(RESPONSE, 1, 0x44, &[(0x10, &[0, 9, b'x'])])), None);
    }

    #[test]
    fn reads_card_network_and_signal() {
        // Una SIM lista en la ranura 1 y la 2 con error, como en el teléfono.
        let mut status = vec![0; 8];
        status.extend([2, 1, 0, 3, 10, 0, 1, 2, 7, 0, 0, 0, 0, 2, 0xa0, 0, 0, 3, 3, 10, 3, 3, 10, 2, 0, 0, 0, 0, 0]);
        let msg = |s: &[u8]| encode(RESPONSE, 1, 0x2f, &[(0x10, s)]);
        assert_eq!(card(&msg(&status)), Sim::Ready);
        status[16] = 2;
        assert_eq!(card(&msg(&status)), Sim::NeedsPin);
        assert_eq!(card(&msg(&[0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0])), Sim::Absent);
        assert_eq!(card(&msg(&status[..18])), Sim::Unknown, "respuesta cortada");

        let mut plmn = vec![1, 0, 1, 0, 6];
        plmn.extend(b"Prueba");
        let serving = encode(RESPONSE, 1, 0x24, &[(1, &[1, 1, 1, 2, 1, 8]), (0x10, &[1]), (0x12, &plmn)]);
        assert_eq!(network(&serving), (true, false, "Prueba".into(), Radio::Lte));
        let levels = encode(RESPONSE, 1, 0x4f, &[(0x14, &[0xbf, 0xf5, 0xa7, 0xff, 0, 0])]);
        assert_eq!(signal(&levels, Radio::Lte), Some(-89));
        assert_eq!((signal(&levels, Radio::Gsm), network(&[2, 0, 0]).0), (None, false));
    }
}
