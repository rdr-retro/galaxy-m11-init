//! Wire protocol of the ASTEROID bridge.
//!
//! Requests are one text line (`\n` or `\r` ends it), optionally
//! tagged with an id: `@7 tap 360 1240`. Responses are a header
//! line plus an exact-length payload, so binary screenshots and
//! text share one framing and a client can resync after noise
//! (a serial port may carry stray bytes, e.g. a modem prober):
//!
//! ```text
//! #A2 7 OK 1234\n<1234 bytes>
//! #A2 7 ERR 18\n<18 bytes of UTF-8>
//! ```

use std::io::{self, Read, Write};

pub const MAGIC: &str = "#A2";
/// Longest request line accepted (text input included).
pub const MAX_LINE: usize = 8192;
/// Largest payload a client accepts (an uncompressed 4K frame).
pub const MAX_PAYLOAD: usize = 64 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Back,
    Home,
    Menu,
    Power,
}

impl Key {
    pub fn parse(s: &str) -> Option<Key> {
        Some(match s.to_ascii_lowercase().as_str() {
            "back" | "atras" | "atrás" => Key::Back,
            "home" | "inicio" => Key::Home,
            "menu" | "menú" => Key::Menu,
            "power" | "encendido" => Key::Power,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Key::Back => "back",
            Key::Home => "home",
            Key::Menu => "menu",
            Key::Power => "power",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Device identity and state, one line per field.
    Hello,
    /// Answered by the bridge thread itself: alive even when the
    /// main loop hangs.
    Ping,
    /// PNG of the screen as presented.
    Screenshot,
    Tap(i32, i32),
    /// Finger held `ms` milliseconds.
    LongPress(i32, i32, u32),
    /// Finger moved from (x1,y1) to (x2,y2) in `ms` milliseconds.
    Swipe(i32, i32, i32, i32, u32),
    Key(Key),
    /// Text typed into the focused field.
    Text(String),
    /// Open an installed app by package; answers its load times.
    Launch(String),
    Apps,
    /// Last N lines of the system log.
    Log(usize),
    /// Last N error lines (exceptions, blocked calls, panics).
    Errors(usize),
    /// Frame times, load times, memory and CPU.
    Perf,
    /// Every app opening timed so far.
    Launches,
    /// View tree of the foreground window.
    Tree,
    /// Java threads of the VM.
    Threads,
    /// What the UI thread is executing for `ms` milliseconds
    /// (answered from the bridge thread: works during a hang).
    Sample(u32),
    /// Play the charging animation, as if just plugged in.
    Charging,
    /// CPU samples for `ms` milliseconds, as code addresses.
    Profile(u32),
    /// Restart the device: "normal", "recovery" or "off".
    Reboot(String),
    /// Kernel log (last N lines), from the bridge thread.
    Dmesg(usize),
    /// Read a file or list a directory (diagnostics, read-only).
    Cat(String),
    /// M11 only. Inspect the camera stack on temporary read-only mounts.
    MountSuper,
    /// M11 only. Write a piece of a test program (name, offset, bytes).
    Put(String, u64, Vec<u8>),
    /// M11 only. Run a test program sent before (name, seconds, arguments).
    Run(String, u32, Vec<String>),
}

impl Request {
    /// Parse one request line (without the optional `@id`).
    pub fn parse(line: &str) -> Result<Request, String> {
        let line = line.trim();
        let (cmd, rest) = match line.split_once(char::is_whitespace) {
            Some((c, r)) => (c, r.trim()),
            None => (line, ""),
        };
        let nums = || -> Result<Vec<i64>, String> {
            rest.split_whitespace()
                .map(|t| t.parse::<i64>().map_err(|_| format!("número no válido: {t}")))
                .collect()
        };
        let count = |default: usize| -> Result<usize, String> {
            if rest.is_empty() {
                Ok(default)
            } else {
                rest.parse::<usize>().map_err(|_| format!("número no válido: {rest}"))
            }
        };
        Ok(match cmd.to_ascii_lowercase().as_str() {
            "hello" | "info" => Request::Hello,
            "ping" => Request::Ping,
            "screenshot" | "shot" | "captura" => Request::Screenshot,
            "tap" => match nums()?.as_slice() {
                [x, y] => Request::Tap(*x as i32, *y as i32),
                _ => return Err("uso: tap X Y".into()),
            },
            "longpress" => match nums()?.as_slice() {
                [x, y] => Request::LongPress(*x as i32, *y as i32, 800),
                [x, y, ms] => Request::LongPress(*x as i32, *y as i32, (*ms).clamp(1, 30_000) as u32),
                _ => return Err("uso: longpress X Y [MS]".into()),
            },
            "swipe" => match nums()?.as_slice() {
                [a, b, c, d] => Request::Swipe(*a as i32, *b as i32, *c as i32, *d as i32, 300),
                [a, b, c, d, ms] => Request::Swipe(
                    *a as i32,
                    *b as i32,
                    *c as i32,
                    *d as i32,
                    (*ms).clamp(1, 30_000) as u32,
                ),
                _ => return Err("uso: swipe X1 Y1 X2 Y2 [MS]".into()),
            },
            "key" => Request::Key(Key::parse(rest).ok_or("uso: key back|home|menu|power")?),
            "back" | "home" | "menu" | "power" => Request::Key(Key::parse(cmd).unwrap()),
            "text" => {
                if rest.is_empty() {
                    return Err("uso: text TEXTO".into());
                }
                Request::Text(unescape(rest))
            }
            "launch" | "open" => {
                if rest.is_empty() || rest.contains(char::is_whitespace) {
                    return Err("uso: launch PAQUETE".into());
                }
                Request::Launch(rest.to_string())
            }
            "apps" => Request::Apps,
            "log" => Request::Log(count(200)?),
            "errors" => Request::Errors(count(100)?),
            "perf" => Request::Perf,
            "launches" => Request::Launches,
            "charging" | "carga" => Request::Charging,
            "tree" => Request::Tree,
            "threads" => Request::Threads,
            "sample" | "muestreo" => Request::Sample(count(1500)?.clamp(10, 20_000) as u32),
            "profile" | "perfil" => Request::Profile(count(5000)?.clamp(100, 20_000) as u32),
            "dmesg" => Request::Dmesg(count(300)?),
            "mountsuper" if rest.is_empty() => Request::MountSuper,
            "mountsuper" => return Err("uso: mountsuper (sin argumentos)".into()),
            "cat" | "ls" => {
                if rest.is_empty() {
                    return Err("uso: cat RUTA".into());
                }
                Request::Cat(rest.to_string())
            }
            "reboot" | "reiniciar" => {
                let mode = if rest.is_empty() { "normal" } else { rest };
                match mode {
                    "normal" | "recovery" | "off" => Request::Reboot(mode.to_string()),
                    _ => return Err("uso: reboot [normal|recovery|off]".into()),
                }
            }
            "put" => {
                let v: Vec<&str> = rest.split_whitespace().collect();
                let [name, offset, hex] = v[..] else { return Err("uso: put NOMBRE POSICIÓN HEX".into()) };
                let offset = offset.parse().map_err(|_| format!("número no válido: {offset}"))?;
                Request::Put(name.into(), offset, unhex(hex).ok_or("hexadecimal no válido")?)
            }
            "run" => {
                let mut v = rest.split_whitespace();
                let (Some(name), Some(secs)) = (v.next(), v.next().and_then(|s| s.parse::<u32>().ok())) else {
                    return Err("uso: run NOMBRE SEGUNDOS [ARGUMENTOS]".into());
                };
                Request::Run(name.into(), secs.clamp(1, 600), v.map(String::from).collect())
            }
            "" => return Err("petición vacía".into()),
            other => return Err(format!("orden desconocida: {other}")),
        })
    }

    /// The line a client sends for this request.
    pub fn to_line(&self) -> String {
        match self {
            Request::Hello => "hello".into(),
            Request::Ping => "ping".into(),
            Request::Screenshot => "screenshot".into(),
            Request::Tap(x, y) => format!("tap {x} {y}"),
            Request::LongPress(x, y, ms) => format!("longpress {x} {y} {ms}"),
            Request::Swipe(a, b, c, d, ms) => format!("swipe {a} {b} {c} {d} {ms}"),
            Request::Key(k) => format!("key {}", k.name()),
            Request::Text(t) => format!("text {}", escape(t)),
            Request::Launch(p) => format!("launch {p}"),
            Request::Apps => "apps".into(),
            Request::Log(n) => format!("log {n}"),
            Request::Errors(n) => format!("errors {n}"),
            Request::Perf => "perf".into(),
            Request::Launches => "launches".into(),
            Request::Charging => "charging".into(),
            Request::Tree => "tree".into(),
            Request::Threads => "threads".into(),
            Request::Sample(ms) => format!("sample {ms}"),
            Request::Profile(ms) => format!("profile {ms}"),
            Request::Reboot(mode) => format!("reboot {mode}"),
            Request::Dmesg(n) => format!("dmesg {n}"),
            Request::Cat(p) => format!("cat {p}"),
            Request::MountSuper => "mountsuper".into(),
            Request::Put(name, offset, data) => {
                let hex: String = data.iter().map(|b| format!("{b:02x}")).collect();
                format!("put {name} {offset} {hex}")
            }
            Request::Run(name, secs, args) => format!("run {name} {secs} {}", args.join(" ")).trim_end().into(),
        }
    }

    /// How long the main loop may take before the bridge gives up
    /// and reports it as not responding.
    pub fn budget(&self) -> std::time::Duration {
        use std::time::Duration;
        match self {
            Request::Launch(_) => Duration::from_secs(90),
            Request::Run(_, secs, _) => Duration::from_secs(*secs as u64 + 20),
            Request::LongPress(_, _, ms) | Request::Swipe(_, _, _, _, ms) => {
                Duration::from_millis(*ms as u64) + Duration::from_secs(20)
            }
            _ => Duration::from_secs(20),
        }
    }
}

fn unhex(hex: &str) -> Option<Vec<u8>> {
    let digit = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    if hex.len() % 2 != 0 { return None; }
    hex.as_bytes().chunks_exact(2).map(|p| Some(digit(p[0])? << 4 | digit(p[1])?)).collect()
}

/// Split `@id rest` into (id, rest); id 0 when absent.
pub fn split_id(line: &str) -> (u64, &str) {
    let line = line.trim();
    if let Some(tagged) = line.strip_prefix('@') {
        if let Some((id, rest)) = tagged.split_once(char::is_whitespace) {
            if let Ok(id) = id.parse() {
                return (id, rest.trim_start());
            }
        }
    }
    (0, line)
}

/// Newlines inside typed text travel as `\n`; a backslash as `\\`.
pub fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r")
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn write_frame(w: &mut dyn Write, id: u64, ok: bool, payload: &[u8]) -> io::Result<()> {
    let header = format!("{MAGIC} {id} {} {}\n", if ok { "OK" } else { "ERR" }, payload.len());
    w.write_all(header.as_bytes())?;
    w.write_all(payload)?;
    w.flush()
}

/// A parsed response header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub id: u64,
    pub ok: bool,
    pub len: usize,
}

/// Parse `#A2 <id> OK|ERR <len>` (the line without `\n`).
pub fn parse_header(line: &str) -> Option<Header> {
    let mut parts = line.trim_end_matches('\r').split(' ');
    if parts.next()? != MAGIC {
        return None;
    }
    let id = parts.next()?.parse().ok()?;
    let ok = match parts.next()? {
        "OK" => true,
        "ERR" => false,
        _ => return None,
    };
    let len: usize = parts.next()?.parse().ok()?;
    if parts.next().is_some() || len > MAX_PAYLOAD {
        return None;
    }
    Some(Header { id, ok, len })
}

/// Read one request line from a byte stream: `\n` or `\r` ends it
/// (modem probers send `AT\r`); empty lines are skipped; overlong
/// lines are discarded whole. Ok(None) = end of stream.
pub fn read_line(r: &mut dyn Read, buf: &mut Vec<u8>) -> io::Result<Option<String>> {
    let mut byte = [0u8; 1];
    let mut overlong = false;
    buf.clear();
    loop {
        match r.read(&mut byte) {
            Ok(0) => return Ok(None),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
        match byte[0] {
            b'\n' | b'\r' => {
                if overlong {
                    overlong = false;
                    buf.clear();
                    continue;
                }
                if buf.is_empty() {
                    continue;
                }
                return Ok(Some(String::from_utf8_lossy(buf).into_owned()));
            }
            b => {
                if buf.len() >= MAX_LINE {
                    overlong = true;
                    buf.clear();
                }
                if !overlong {
                    buf.push(b);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_requests() {
        assert_eq!(Request::parse("tap 360 1240"), Ok(Request::Tap(360, 1240)));
        assert_eq!(Request::parse("longpress 1 2"), Ok(Request::LongPress(1, 2, 800)));
        assert_eq!(Request::parse("swipe 1 2 3 4 50"), Ok(Request::Swipe(1, 2, 3, 4, 50)));
        assert_eq!(Request::parse("key MENU"), Ok(Request::Key(Key::Menu)));
        assert_eq!(Request::parse("home"), Ok(Request::Key(Key::Home)));
        assert_eq!(Request::parse("text hola\\nadiós"), Ok(Request::Text("hola\nadiós".into())));
        assert_eq!(Request::parse("log"), Ok(Request::Log(200)));
        assert!(Request::parse("AT").is_err());
        assert!(Request::parse("mountsuper /dev/test").is_err());
        assert!(Request::parse("mountsuper rw").is_err());
        assert!(Request::parse("tap 1").is_err());
        assert!(Request::parse("put gpu 0 0g").is_err());
        assert!(Request::parse("run gpu").is_err());
        for r in [
            Request::Swipe(1, 2, 3, 4, 5),
            Request::Text("a\\b\nc".into()),
            Request::Launch("de.x.y".into()),
            Request::Errors(7),
            Request::MountSuper,
            Request::Put("gpu".into(), 4000, vec![0, 127, 255]),
            Request::Run("gpu".into(), 30, vec!["a".into(), "b".into()]),
        ] {
            assert_eq!(Request::parse(&r.to_line()), Ok(r));
        }
        assert_eq!(split_id("@12 ping"), (12, "ping"));
        assert_eq!(split_id("ping"), (0, "ping"));
    }

    #[test]
    fn frames_roundtrip() {
        let mut out = Vec::new();
        write_frame(&mut out, 9, false, b"no").unwrap();
        let text = String::from_utf8(out).unwrap();
        let (head, body) = text.split_once('\n').unwrap();
        assert_eq!(parse_header(head), Some(Header { id: 9, ok: false, len: 2 }));
        assert_eq!(body, "no");
        assert_eq!(parse_header("#A2 1 OK x"), None);
    }

    #[test]
    fn line_reader_handles_cr_and_noise() {
        let mut input: &[u8] = b"AT\r\r\n@3 ping\n";
        let mut buf = Vec::new();
        assert_eq!(read_line(&mut input, &mut buf).unwrap().as_deref(), Some("AT"));
        assert_eq!(read_line(&mut input, &mut buf).unwrap().as_deref(), Some("@3 ping"));
        assert_eq!(read_line(&mut input, &mut buf).unwrap(), None);
    }
}
