//! asteroid-ctl: drive an ASTEROID device from Ubuntu.
//!
//! Finds the Galaxy M11 on USB (manufacturer "ASTEROID") or a
//! desktop `apk-run --window --bridge` session, then:
//!
//! ```text
//! asteroid-ctl detect                 devices reachable now
//! asteroid-ctl wait [SEG]             block until one answers
//! asteroid-ctl hello | perf | apps | launches | tree | threads
//! asteroid-ctl shot captura.png       screenshot (PNG)
//! asteroid-ctl tap X Y | longpress X Y [MS] | swipe X1 Y1 X2 Y2 [MS]
//! asteroid-ctl key back|home|menu|power
//! asteroid-ctl text "hola"
//! asteroid-ctl launch PAQUETE         open an app: load times
//! asteroid-ctl bench PAQUETE [N]      N opens (cold+warm), stats
//! asteroid-ctl log [N] | errors [N]
//! asteroid-ctl sample [MS]            what the UI thread runs (works while hung)
//! asteroid-ctl reboot [normal|recovery|off]
//! asteroid-ctl dmesg [N] | cat RUTA     kernel log, read a file/dir
//! asteroid-ctl mountsuper              M11 read-only camera inventory
//! asteroid-ctl watch [SEG]            print new errors as they come
//! asteroid-ctl udev                   permission rule for the USB port
//! ```
//!
//! `--target usb|local|/dev/ttyACMx|/ruta.sock` picks one device.

use asteroid_bridge::client::{self, Client, Target};
use asteroid_bridge::{Key, Request};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

const UDEV_RULE: &str = include_str!("../../../../tools/galaxy-m11/99-asteroid-bridge.rules");

fn usage() -> ExitCode {
    eprintln!(
        "uso: asteroid-ctl [--target usb|local|RUTA] ORDEN\n\
         órdenes: detect | wait [seg] | hello | ping | perf | apps | launches | tree | threads\n\
         \x20        shot FICHERO.png | tap X Y | longpress X Y [ms] | swipe X1 Y1 X2 Y2 [ms]\n\
         \x20        key back|home|menu|power | text TEXTO | launch PAQUETE | bench PAQUETE [N]\n\
         \x20        log [N] | errors [N] | watch [seg] | sample [ms] | profile [ms] | charging | reboot [normal|recovery|off]\n\
         \x20        dmesg [N] | cat RUTA | mountsuper (M11, inventario de cámara en solo lectura)\n\
         \x20        run PROGRAMA [seg] [argumentos] (M11: envía un programa de prueba y lo ejecuta)\n\
         \x20        udev | raw LÍNEA"
    );
    ExitCode::from(2)
}

fn pick(target: &Option<String>) -> Result<Target, String> {
    let found = client::detect();
    match target.as_deref() {
        None => found.into_iter().next().ok_or_else(|| {
            "ningún dispositivo ASTEROID: conecta el Galaxy M11 por USB o abre apk-run --window --bridge".to_string()
        }),
        Some("usb") => found
            .into_iter()
            .find(|t| matches!(t, Target::Usb(_)))
            .ok_or_else(|| "el Galaxy M11 no aparece por USB (asteroid-ctl detect)".to_string()),
        Some("local") => found
            .into_iter()
            .find(|t| matches!(t, Target::Local(_)))
            .ok_or_else(|| "no hay sesión de escritorio con --bridge".to_string()),
        Some(path) if path.starts_with("/dev/") => Ok(Target::Usb(PathBuf::from(path))),
        Some(path) => Ok(Target::Local(PathBuf::from(path))),
    }
}

fn call(c: &mut Client, req: &Request) -> Result<Vec<u8>, String> {
    let timeout = req.budget() + Duration::from_secs(10);
    match c.call(req, timeout) {
        Ok(Ok(payload)) => Ok(payload),
        Ok(Err(msg)) => Err(msg),
        Err(e) => Err(format!("{}: {e}", c.target.describe())),
    }
}

fn text_of(payload: Vec<u8>) -> String {
    String::from_utf8_lossy(&payload).into_owned()
}

fn num<T: std::str::FromStr>(s: Option<&String>, default: T) -> Result<T, String> {
    match s {
        None => Ok(default),
        Some(v) => v.parse().map_err(|_| format!("número no válido: {v}")),
    }
}

fn run(target: Option<String>, args: &[String]) -> Result<(), String> {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    match cmd {
        "detect" => {
            let ports = asteroid_bridge::sys::find_usb_ports();
            for p in &ports {
                let access = std::fs::OpenOptions::new().read(true).write(true).open(&p.tty);
                println!(
                    "usb\t{}\t{}\tserie {}\t{}",
                    p.tty.display(),
                    p.product,
                    p.serial,
                    match access {
                        Ok(_) => "accesible".to_string(),
                        Err(e) => format!("sin acceso ({e}): asteroid-ctl udev"),
                    }
                );
            }
            let sock = asteroid_bridge::sys::default_socket();
            if std::os::unix::net::UnixStream::connect(&sock).is_ok() {
                println!("local\t{}\tapk-run --bridge", sock.display());
            } else if ports.is_empty() {
                return Err("ningún dispositivo ASTEROID conectado".into());
            }
            Ok(())
        }
        "udev" => {
            println!("# Guarda esta regla y recarga udev (una sola vez, necesita sudo):");
            println!("#   sudo cp tools/galaxy-m11/99-asteroid-bridge.rules /etc/udev/rules.d/");
            println!("#   sudo udevadm control --reload && sudo udevadm trigger");
            print!("{UDEV_RULE}");
            Ok(())
        }
        "wait" => {
            let secs: u64 = num(args.get(1), 600)?;
            let deadline = Instant::now() + Duration::from_secs(secs);
            let mut last_note = String::new();
            loop {
                match pick(&target) {
                    Ok(t) => match Client::connect(&t).and_then(|mut c| c.call(&Request::Hello, Duration::from_secs(15))) {
                        Ok(Ok(p)) => {
                            println!("conectado: {}\n{}", t.describe(), text_of(p));
                            return Ok(());
                        }
                        Ok(Err(e)) => note(&mut last_note, format!("{}: {e}", t.describe())),
                        Err(e) => note(&mut last_note, format!("{}: {e}", t.describe())),
                    },
                    Err(e) => note(&mut last_note, e),
                }
                if Instant::now() > deadline {
                    return Err(format!("nada en {secs} s: {last_note}"));
                }
                std::thread::sleep(Duration::from_millis(700));
            }
        }
        "" | "help" | "-h" | "--help" => Err(String::new()),
        _ => {
            let t = pick(&target)?;
            let mut c = Client::connect(&t).map_err(|e| format!("{}: {e}", t.describe()))?;
            device_command(&mut c, cmd, &args[1..])
        }
    }
}

fn note(last: &mut String, msg: String) {
    if *last != msg {
        eprintln!("esperando: {msg}");
        *last = msg;
    }
}

fn device_command(c: &mut Client, cmd: &str, rest: &[String]) -> Result<(), String> {
    let simple = |c: &mut Client, req: Request| -> Result<(), String> {
        let out = text_of(call(c, &req)?);
        println!("{}", out.trim_end());
        Ok(())
    };
    let ints = |n: usize| -> Result<Vec<i32>, String> {
        if rest.len() < n {
            return Err(format!("{cmd}: faltan coordenadas"));
        }
        rest.iter().map(|v| v.parse::<i32>().map_err(|_| format!("número no válido: {v}"))).collect()
    };
    match cmd {
        "hello" | "info" => simple(c, Request::Hello),
        "ping" => {
            let t0 = Instant::now();
            call(c, &Request::Ping)?;
            println!("pong en {:.1} ms ({})", t0.elapsed().as_secs_f64() * 1000.0, c.target.describe());
            Ok(())
        }
        "perf" => simple(c, Request::Perf),
        "apps" => simple(c, Request::Apps),
        "launches" => simple(c, Request::Launches),
        "charging" | "carga" => simple(c, Request::Charging),
        "tree" => simple(c, Request::Tree),
        "threads" => simple(c, Request::Threads),
        "dmesg" => simple(c, Request::Dmesg(num(rest.first(), 300)?)),
        "mountsuper" if rest.is_empty() => simple(c, Request::MountSuper),
        "run" => {
            let mut send = |path: &str| -> Result<String, String> {
                let path = PathBuf::from(path);
                let name = path.file_name().and_then(|n| n.to_str()).ok_or("nombre no válido")?.to_string();
                let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                for (n, piece) in data.chunks(3500).enumerate() {
                    call(c, &Request::Put(name.clone(), n as u64 * 3500, piece.to_vec()))?;
                }
                Ok(name)
            };
            let name = send(rest.first().ok_or("uso: run PROGRAMA [seg] [argumentos]")?)?;
            // Un argumento `@FICHERO` también se envía y llega como su ruta allí.
            let args = rest.iter().skip(2).map(|a| match a.strip_prefix('@') {
                Some(file) => send(file).map(|n| format!("/tmp/pruebas/{n}")),
                None => Ok(a.clone()),
            }).collect::<Result<Vec<_>, _>>()?;
            simple(c, Request::Run(name, num(rest.get(1), 30)?, args))
        }
        "mountsuper" => Err("uso: mountsuper (sin argumentos)".into()),
        "cat" | "ls" => {
            let path = rest.first().ok_or("uso: cat RUTA")?;
            let out = call(c, &Request::Cat(path.clone()))?;
            use std::io::Write;
            let _ = std::io::stdout().write_all(&out);
            if !out.ends_with(b"\n") {
                println!();
            }
            Ok(())
        }
        "sample" | "muestreo" => simple(c, Request::Sample(num(rest.first(), 1500)?)),
        "profile" | "perfil" => simple(c, Request::Profile(num(rest.first(), 5000)?)),
        "reboot" | "reiniciar" => {
            let mode = rest.first().map(String::as_str).unwrap_or("normal");
            simple(c, Request::parse(&format!("reboot {mode}"))?)
        }
        "log" => simple(c, Request::Log(num(rest.first(), 200)?)),
        "errors" => simple(c, Request::Errors(num(rest.first(), 100)?)),
        "shot" | "screenshot" | "captura" => {
            let path = rest.first().cloned().unwrap_or_else(|| "asteroid-captura.png".into());
            let t0 = Instant::now();
            let png = call(c, &Request::Screenshot)?;
            std::fs::write(&path, &png).map_err(|e| format!("{path}: {e}"))?;
            println!("captura: {path} ({} KB, {:.0} ms)", png.len() / 1024, t0.elapsed().as_secs_f64() * 1000.0);
            Ok(())
        }
        "tap" => {
            let v = ints(2)?;
            simple(c, Request::Tap(v[0], v[1]))
        }
        "longpress" => {
            let v = ints(2)?;
            simple(c, Request::LongPress(v[0], v[1], v.get(2).copied().unwrap_or(800).max(1) as u32))
        }
        "swipe" => {
            let v = ints(4)?;
            simple(c, Request::Swipe(v[0], v[1], v[2], v[3], v.get(4).copied().unwrap_or(300).max(1) as u32))
        }
        "key" => {
            let k = rest.first().and_then(|k| Key::parse(k)).ok_or("uso: key back|home|menu|power")?;
            simple(c, Request::Key(k))
        }
        "back" | "home" | "menu" | "power" => simple(c, Request::Key(Key::parse(cmd).unwrap())),
        "text" => simple(c, Request::Text(rest.join(" "))),
        "launch" | "open" => {
            let pkg = rest.first().ok_or("uso: launch PAQUETE")?;
            simple(c, Request::Launch(pkg.clone()))
        }
        "bench" => bench(c, rest),
        "watch" => watch(c, num(rest.first(), 0)?),
        "raw" => {
            let req = Request::parse(&rest.join(" "))?;
            simple(c, req)
        }
        other => Err(format!("orden desconocida: {other}")),
    }
}

/// Open an app N times, going Home in between: the first open is
/// cold (onCreate), the rest warm (parked task restored).
fn bench(c: &mut Client, rest: &[String]) -> Result<(), String> {
    let pkg = rest.first().ok_or("uso: bench PAQUETE [N]")?.clone();
    let n: usize = num(rest.get(1), 3)?;
    let (mut cold, mut warm) = (Vec::new(), Vec::new());
    for i in 0..n.max(1) {
        let out = text_of(call(c, &Request::Launch(pkg.clone()))?);
        let first = out.lines().next().unwrap_or("").to_string();
        println!("{}: {first}", i + 1);
        let ms = first
            .split('\t')
            .find_map(|f| f.strip_prefix("primer_fotograma "))
            .and_then(|v| v.trim_end_matches(" ms").parse::<f64>().ok());
        if let Some(ms) = ms {
            if first.contains("\tfrío") { cold.push(ms) } else { warm.push(ms) }
        }
        call(c, &Request::Key(Key::Home))?;
        std::thread::sleep(Duration::from_millis(400));
    }
    let stats = |v: &Vec<f64>| -> String {
        if v.is_empty() {
            return "-".into();
        }
        let min = v.iter().cloned().fold(f64::MAX, f64::min);
        let max = v.iter().cloned().fold(0.0, f64::max);
        format!("{} veces, media {:.0} ms, mín {min:.0}, máx {max:.0}", v.len(), v.iter().sum::<f64>() / v.len() as f64)
    };
    println!("en frío: {}\nen caliente: {}", stats(&cold), stats(&warm));
    Ok(())
}

/// Poll the error log and print lines not seen before.
fn watch(c: &mut Client, secs: u64) -> Result<(), String> {
    let deadline = (secs > 0).then(|| Instant::now() + Duration::from_secs(secs));
    let mut seen: Vec<String> = text_of(call(c, &Request::Errors(500))?).lines().map(String::from).collect();
    println!("vigilando errores ({} ya registrados)...", seen.len());
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let now: Vec<String> = text_of(call(c, &Request::Errors(500))?).lines().map(String::from).collect();
        // New lines: the suffix of `now` past the longest overlap.
        let overlap = (0..=seen.len().min(now.len()))
            .rev()
            .find(|&k| seen[seen.len() - k..] == now[..k])
            .unwrap_or(0);
        for line in &now[overlap..] {
            if line != "sin errores registrados" {
                println!("{line}");
            }
        }
        seen = now;
        if deadline.map(|d| Instant::now() > d).unwrap_or(false) {
            return Ok(());
        }
    }
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut target = None;
    if let Some(pos) = args.iter().position(|a| a == "--target") {
        if pos + 1 >= args.len() {
            return usage();
        }
        target = Some(args.remove(pos + 1));
        args.remove(pos);
    }
    match run(target, &args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.is_empty() => usage(),
        Err(e) => {
            eprintln!("asteroid-ctl: {e}");
            ExitCode::FAILURE
        }
    }
}
