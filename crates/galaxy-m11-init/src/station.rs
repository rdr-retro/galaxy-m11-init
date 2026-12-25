//! Conexión a redes Wi-Fi: `wpa_supplicant` (el mismo que usa Android) habla
//! con la tarjeta y aquí se le dan las órdenes de Ajustes, se pide la
//! dirección y se cuenta el resultado en `asteroid_vm::wifi`.
use asteroid_vm::wifi::{self, Command as Order, Link, Network};
use std::fs;
use std::io::{self, BufRead, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;
use std::path::Path;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

const CARD: &str = "wlan0";
const DIR: &str = "/dev/wpa";
/// Redes guardadas: contiene contraseñas, solo lo lee el sistema.
const SAVED: &str = "/data/android2rust/wifi/wpa.conf";
const TURNED_OFF: &str = "/data/android2rust/wifi/apagado";
/// wpa_supplicant 2.11 (BSD), compilado con tools/galaxy-m11/wpa/build.sh.
static PROGRAM: &[u8] = include_bytes!("../assets/wpa_supplicant");

fn say(msg: &str) { crate::log(&format!("wifi: {msg}")); }

fn start_program() -> io::Result<std::process::Child> {
    for dir in [DIR, "/data/android2rust/wifi"] {
        fs::create_dir_all(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    if !Path::new(SAVED).exists() {
        fs::write(SAVED, format!("ctrl_interface={DIR}\nupdate_config=1\n"))?;
    }
    fs::set_permissions(SAVED, fs::Permissions::from_mode(0o600))?;
    let _ = fs::remove_file(format!("{DIR}/{CARD}"));
    // Se ejecuta desde la memoria: no hay que instalar nada.
    let fd = unsafe { libc::syscall(libc::SYS_memfd_create, c"wpa_supplicant".as_ptr(), 0) } as i32;
    if fd < 0 { return Err(io::Error::last_os_error()); }
    let mut program = unsafe { fs::File::from_raw_fd(fd) };
    program.write_all(PROGRAM)?;
    let mut child = std::process::Command::new(format!("/proc/self/fd/{}", program.as_raw_fd()))
        .args(["-i", CARD, "-D", "nl80211", "-c", SAVED])
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
        .spawn()?;
    if let Some(out) = child.stdout.take() {
        // Sin `-K` nunca escribe claves.
        std::thread::spawn(move || {
            // Se lee siempre hasta el final: con el tubo cerrado se moriría.
            let lines = io::BufReader::new(out).split(b'\n').map_while(Result::ok);
            let mut told = 0;
            for line in lines.map(|l| String::from_utf8_lossy(&l).into_owned()).filter(|l| worth(l)) {
                told += 1;
                if told < 400 { say(&line); }
            }
        });
    }
    Ok(child)
}

/// En modo detallado solo interesa lo que cuenta de la búsqueda.
fn worth(line: &str) -> bool {
    !line.contains("BSS") && (!DETAIL.load(std::sync::atomic::Ordering::Relaxed)
        || ["scan", "Scan", "SCAN", "ountry", "requenc"].iter().any(|w| line.contains(w)))
}
static DETAIL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Un extremo del control de wpa_supplicant.
struct Control(UnixDatagram);

impl Control {
    fn open(name: &str) -> io::Result<Control> {
        let own = format!("{DIR}/{name}");
        let _ = fs::remove_file(&own);
        let s = UnixDatagram::bind(&own)?;
        s.connect(format!("{DIR}/{CARD}"))?;
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        Ok(Control(s))
    }

    fn ask(&self, order: &str) -> io::Result<String> {
        self.0.send(order.as_bytes())?;
        let mut buf = vec![0u8; 16384];
        let n = self.0.recv(&mut buf)?;
        Ok(String::from_utf8_lossy(&buf[..n]).trim_end().to_string())
    }

    fn done(&self, order: &str) -> io::Result<()> {
        // El motivo no repite la orden: puede llevar la contraseña.
        if self.ask(order)? == "OK" { Ok(()) } else { Err(io::Error::other(format!("no acepta {}", order.split(' ').next().unwrap_or("")))) }
    }
}

/// Nombre de red tal como lo escribe wpa_supplicant (`\xc3\xb1`, `\"`…).
fn plain(name: &str) -> Vec<u8> {
    let b = name.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        if b[i] != b'\\' || i + 1 == b.len() { out.push(b[i]); i += 1; continue; }
        i += 2;
        match b[i - 1] {
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'e' => out.push(27),
            b'x' => {
                let hex = name.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
                if let Some(v) = hex { out.push(v); i += 2; }
            }
            c => out.push(c),
        }
    }
    out
}

fn shown(name: &str) -> String { String::from_utf8_lossy(&plain(name)).into_owned() }

/// Una por nombre, la de mejor señal; las ocultas no salen.
fn networks(scan: &str, saved: &[(u32, String)]) -> Vec<Network> {
    let mut out: Vec<Network> = Vec::new();
    for line in scan.lines().skip(1) {
        let f: Vec<&str> = line.splitn(5, '\t').collect();
        let [_, _, signal, flags, name] = f[..] else { continue };
        let ssid = shown(name);
        if ssid.is_empty() || ssid.starts_with('\0') { continue; }
        let signal = signal.parse().unwrap_or(-100);
        let secured = ["WPA", "RSN", "WEP", "SAE"].iter().any(|k| flags.contains(k));
        match out.iter_mut().find(|n| n.ssid == ssid) {
            Some(n) => n.signal = n.signal.max(signal),
            None => out.push(Network { saved: saved.iter().any(|s| s.1 == ssid), ssid, signal, secured }),
        }
    }
    out.sort_by_key(|n| std::cmp::Reverse(n.signal));
    out
}

fn saved(c: &Control) -> Vec<(u32, String)> {
    c.ask("LIST_NETWORKS").unwrap_or_default().lines().skip(1)
        .filter_map(|l| { let mut f = l.split('\t'); Some((f.next()?.parse().ok()?, shown(f.next()?))) }).collect()
}

/// La clave como la quiere wpa_supplicant, si puede ser una clave WPA.
fn key(password: &str) -> Option<String> {
    if password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit()) { return Some(password.to_string()); }
    ((8..=63).contains(&password.len()) && password.bytes().all(|b| (32..127).contains(&b))).then(|| format!("\"{password}\""))
}

fn connect(c: &Control, ssid: &str, password: Option<&str>) -> io::Result<()> {
    let known = saved(c).into_iter().find(|s| s.1 == ssid).map(|s| s.0);
    let id = match known {
        Some(id) => id,
        None => c.ask("ADD_NETWORK")?.parse().map_err(|_| io::Error::other("no acepta más redes"))?,
    };
    let ready = (|| {
        if known.is_none() {
            let hex: String = ssid.bytes().map(|b| format!("{b:02x}")).collect();
            c.done(&format!("SET_NETWORK {id} ssid {hex}"))?;
            c.done(&format!("SET_NETWORK {id} scan_ssid 1"))?;
        }
        match password {
            Some(p) => {
                let key = key(p).ok_or_else(|| io::Error::other("la contraseña debe tener entre 8 y 63 letras"))?;
                c.done(&format!("SET_NETWORK {id} psk {key}"))
            }
            None if known.is_none() => c.done(&format!("SET_NETWORK {id} key_mgmt NONE")),
            None => Ok(()),
        }
    })();
    if let Err(e) = ready {
        if known.is_none() { let _ = c.ask(&format!("REMOVE_NETWORK {id}")); }
        return Err(e);
    }
    c.done(&format!("SELECT_NETWORK {id}"))
}

fn mac() -> Option<[u8; 6]> {
    let text = fs::read_to_string(format!("/sys/class/net/{CARD}/address")).ok()?;
    let v: Vec<u8> = text.trim().split(':').filter_map(|h| u8::from_str_radix(h, 16).ok()).collect();
    v.try_into().ok()
}

fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
}

/// Con la tarjeta sin encender: hasta que alguien toca «Usar Wi-Fi».
pub(super) fn wait_for_switch() {
    for order in wifi::offer() { if matches!(order, Order::Enable(true)) { return; } }
}

/// Atiende las órdenes mientras viva el sistema.
pub(super) fn run() {
    let orders = wifi::offer();
    let mut on = !Path::new(TURNED_OFF).exists();
    let mut failures = 0;
    loop {
        if !on {
            wifi::update(|s| { s.link = Link::Off; s.networks.clear(); });
            match orders.recv() {
                Ok(Order::Enable(true)) => { on = true; let _ = fs::remove_file(TURNED_OFF); }
                Ok(_) => continue,
                Err(_) => return,
            }
        }
        let started = Instant::now();
        let mut child = match crate::dhcp::turn_on(CARD).and_then(|_| start_program()) {
            Ok(c) => c,
            Err(e) => return say(&format!("no arranca: {e}")),
        };
        let ended = session(&orders);
        crate::dhcp::clear(CARD);
        let _ = child.kill();
        let _ = child.wait();
        match ended {
            Ok(()) => { on = false; let _ = fs::write(TURNED_OFF, "1"); }
            Err(e) => {
                say(&format!("se corta: {e}"));
                failures = if started.elapsed() > Duration::from_secs(60) { 1 } else { failures + 1 };
                if failures > 4 { say("demasiados fallos seguidos: apagado"); on = false; }
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }
}

/// Hasta que se apaga el Wi-Fi (`Ok`) o wpa_supplicant deja de responder.
fn session(orders: &std::sync::mpsc::Receiver<Order>) -> io::Result<()> {
    let until = Instant::now() + Duration::from_secs(10);
    let control = loop {
        match Control::open("ordenes").and_then(|c| c.ask("PING").map(|_| c)) {
            Ok(c) => break c,
            Err(e) if Instant::now() > until => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    let events = Control::open("avisos")?;
    events.done("ATTACH")?;
    events.0.set_nonblocking(true)?;
    wifi::update(|s| s.link = Link::Idle);
    say("listo para conectarse");
    let mac = mac().ok_or_else(|| io::Error::other("la tarjeta no tiene dirección"))?;
    // Sin país el controlador apenas deja buscar.
    if let Err(e) = control.done("SET country ES") { say(&format!("país: {e}")); }
    let _ = control.ask("SCAN");
    // Cuántas búsquedas seguidas no han encontrado nada.
    let mut empty = 0u32;
    // Hasta cuándo vale la dirección; `None` sin conectar.
    let mut renew: Option<Instant> = None;
    let mut wanted = String::new();
    let mut polled = Instant::now();
    loop {
        match orders.recv_timeout(Duration::from_millis(500)) {
            Ok(Order::Enable(false)) => return Ok(()),
            Ok(Order::Enable(true)) => {}
            Ok(Order::Scan) => { let _ = control.ask("SCAN"); }
            Ok(Order::Forget(ssid)) => {
                for (id, name) in saved(&control) { if name == ssid { control.done(&format!("REMOVE_NETWORK {id}"))?; } }
                let _ = control.ask("SAVE_CONFIG");
                wifi::update(|s| s.networks.iter_mut().filter(|n| n.ssid == ssid).for_each(|n| n.saved = false));
            }
            Ok(Order::Connect { ssid, password }) => {
                wifi::update(|s| s.link = Link::Connecting(ssid.clone()));
                if let Err(e) = connect(&control, &ssid, password.as_deref()) {
                    say(&format!("conectar: {e}"));
                    wifi::update(|s| s.link = Link::WrongPassword(ssid.clone()));
                }
                wanted = ssid;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        let mut buf = [0u8; 4096];
        while let Ok(n) = events.0.recv(&mut buf) {
            let text = String::from_utf8_lossy(&buf[..n]).into_owned();
            if text.contains("CTRL-EVENT-SCAN-RESULTS") {
                let found = networks(&control.ask("SCAN_RESULTS")?, &saved(&control));
                say(&format!("{} redes a la vista, la mejor a {} dBm", found.len(), found.first().map_or(0, |n| n.signal)));
                empty = if found.is_empty() { empty + 1 } else { 0 };
                wifi::update(|s| s.networks = found);
                let detail = empty == 1;
                if DETAIL.swap(detail, std::sync::atomic::Ordering::Relaxed) != detail {
                    let _ = control.ask(if detail { "LOG_LEVEL DEBUG" } else { "LOG_LEVEL INFO" });
                }
                if empty == 1 { let _ = control.ask("SCAN"); }
            } else if text.contains("CTRL-EVENT-DISCONNECTED") {
                if renew.take().is_some() { crate::dhcp::clear(CARD); }
                wifi::update(|s| if matches!(s.link, Link::Up { .. }) { s.link = Link::Idle });
            } else if text.contains("reason=WRONG_KEY") {
                // No se guarda: seguiría intentándolo con la mala.
                for (id, name) in saved(&control) { if name == wanted { let _ = control.ask(&format!("REMOVE_NETWORK {id}")); } }
                let _ = control.ask("ENABLE_NETWORK all");
                wifi::update(|s| s.link = Link::WrongPassword(wanted.clone()));
            } else if text.contains("CTRL-EVENT-TERMINATING") {
                return Err(io::Error::other("wpa_supplicant ha terminado"));
            }
        }
        if polled.elapsed() < Duration::from_secs(if renew.is_some() { 5 } else { 1 }) { continue; }
        polled = Instant::now();
        let status = control.ask("STATUS")?;
        if value(&status, "wpa_state") != Some("COMPLETED") { continue; }
        let ssid = value(&status, "ssid").map(shown).unwrap_or_default();
        if renew.is_none_or(|t| Instant::now() > t) {
            if renew.is_none() { wifi::update(|s| s.link = Link::Connecting(ssid.clone())); }
            match crate::dhcp::ask(CARD, mac).and_then(|l| crate::dhcp::apply(CARD, &l).map(|_| l)) {
                Ok(l) => {
                    // La clave ha valido: ahora sí se guarda, y vuelven las demás.
                    let _ = control.ask("ENABLE_NETWORK all");
                    let _ = control.ask("SAVE_CONFIG");
                    renew = Some(Instant::now() + Duration::from_secs((l.seconds as u64 / 2).clamp(60, 43_200)));
                    say(&format!("conectado, dirección {}", l.address));
                    std::thread::spawn(crate::clock::sync);
                    wifi::update(|s| s.link = Link::Up { ssid: ssid.clone(), address: l.address.octets(), signal: -60 });
                }
                Err(e) => { say(&format!("sin dirección: {e}")); continue; }
            }
        }
        let signal = value(&control.ask("SIGNAL_POLL")?, "RSSI").and_then(|v| v.parse::<i32>().ok());
        wifi::update(|s| if let (Link::Up { signal: now, .. }, Some(v)) = (&mut s.link, signal) { *now = v });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_la_lista_de_redes() {
        let scan = "bssid / frequency / signal level / flags / ssid\n\
            a\t2412\t-70\t[WPA2-PSK-CCMP][ESS]\tCasa\nb\t5180\t-50\t[WPA2-PSK-CCMP][ESS]\tCasa\n\
            c\t2437\t-60\t[ESS]\tPi\\xc3\\xb1a \\\"1\\\"\nd\t2437\t-40\t[ESS]\t\n";
        let n = networks(scan, &[(0, "Casa".into())]);
        assert_eq!(n.len(), 2);
        assert_eq!((n[0].ssid.as_str(), n[0].signal, n[0].secured, n[0].saved), ("Casa", -50, true, true));
        assert_eq!((n[1].ssid.as_str(), n[1].secured, n[1].saved), ("Piña \"1\"", false, false));
    }

    #[test]
    fn claves_validas() {
        assert_eq!(key("con \"comillas\"").as_deref(), Some("\"con \"comillas\"\""));
        assert!(key("corta").is_none() && key("salto\nde linea").is_none());
        assert_eq!(key(&"a1".repeat(32)).unwrap().len(), 64);
    }
}
