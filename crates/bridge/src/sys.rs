//! Linux system facts and serial-port plumbing, shared by the
//! device (Galaxy M11 init), the desktop host and asteroid-ctl.

use std::fs;
use std::io;
use std::os::fd::RawFd;
use std::path::{Path, PathBuf};

fn read_trim(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn kv_kb(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find(|l| l.starts_with(key) && l[key.len()..].starts_with(':'))
        .and_then(|l| l[key.len() + 1..].split_whitespace().next())
        .and_then(|v| v.parse().ok())
}

/// Process and system figures as `key: value` lines: memory of the
/// system process (VmRSS/VmHWM), free RAM, CPU time, load, uptime,
/// battery and temperature when the kernel exposes them.
pub fn proc_report() -> String {
    let mut out = String::new();
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        if let Some(rss) = kv_kb(&status, "VmRSS") {
            out += &format!("memoria_proceso_kb: {rss}\n");
        }
        if let Some(hwm) = kv_kb(&status, "VmHWM") {
            out += &format!("memoria_pico_kb: {hwm}\n");
        }
        if let Some(t) = kv_kb(&status, "Threads") {
            out += &format!("hilos_nativos: {t}\n");
        }
    }
    if let Ok(mem) = fs::read_to_string("/proc/meminfo") {
        if let (Some(total), Some(avail)) = (kv_kb(&mem, "MemTotal"), kv_kb(&mem, "MemAvailable")) {
            out += &format!("ram_total_kb: {total}\nram_libre_kb: {avail}\n");
        }
    }
    if let Some(stat) = read_trim("/proc/self/stat") {
        // Fields after the ")" of comm: utime is 14th, stime 15th.
        if let Some(rest) = stat.rsplit_once(')').map(|(_, r)| r) {
            let f: Vec<&str> = rest.split_whitespace().collect();
            if let (Some(u), Some(s)) = (f.get(11), f.get(12)) {
                let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
                let secs = (u.parse::<f64>().unwrap_or(0.0) + s.parse::<f64>().unwrap_or(0.0)) / hz;
                out += &format!("cpu_proceso_s: {secs:.1}\n");
            }
        }
    }
    if let Some(load) = read_trim("/proc/loadavg") {
        out += &format!("carga: {}\n", load.split_whitespace().take(3).collect::<Vec<_>>().join(" "));
    }
    if let Some(up) = read_trim("/proc/uptime") {
        if let Some(s) = up.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()) {
            out += &format!("encendido_s: {s:.0}\n");
        }
    }
    if let Ok(dir) = fs::read_dir("/sys/class/power_supply") {
        for e in dir.flatten() {
            let p = e.path();
            if read_trim(p.join("type")).as_deref() == Some("Battery") {
                if let Some(cap) = read_trim(p.join("capacity")) {
                    let st = read_trim(p.join("status")).unwrap_or_default();
                    out += &format!("bateria: {cap}% {st}\n");
                    break;
                }
            }
        }
    }
    if let Some(t) = read_trim("/sys/class/thermal/thermal_zone0/temp").and_then(|t| t.parse::<f64>().ok()) {
        out += &format!("temperatura_c: {:.1}\n", if t > 1000.0 { t / 1000.0 } else { t });
    }
    out
}

/// Put a tty in raw mode: no echo, no line editing, no CR/LF
/// translation, 8-bit clean. `vtime_ds` > 0 makes reads return
/// 0 bytes after that many deciseconds without data.
pub fn tty_raw(fd: RawFd, vtime_ds: u8) -> io::Result<()> {
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut t) != 0 {
            return Err(io::Error::last_os_error());
        }
        libc::cfmakeraw(&mut t);
        t.c_cflag |= libc::CLOCAL | libc::CREAD;
        t.c_cc[libc::VMIN] = if vtime_ds > 0 { 0 } else { 1 };
        t.c_cc[libc::VTIME] = vtime_ds;
        if libc::tcsetattr(fd, libc::TCSANOW, &t) != 0 {
            return Err(io::Error::last_os_error());
        }
        libc::tcflush(fd, libc::TCIOFLUSH);
    }
    Ok(())
}

pub fn tty_flush_input(fd: RawFd) {
    unsafe {
        libc::tcflush(fd, libc::TCIFLUSH);
    }
}

/// A USB serial port on the host whose device says it is ASTEROID.
#[derive(Debug, Clone)]
pub struct UsbPort {
    pub tty: PathBuf,
    pub product: String,
    pub serial: String,
}

/// ttyACM ports whose USB device has manufacturer "ASTEROID".
pub fn find_usb_ports() -> Vec<UsbPort> {
    let mut found = Vec::new();
    let Ok(dir) = fs::read_dir("/sys/class/tty") else { return found };
    let mut names: Vec<String> = dir
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("ttyACM"))
        .collect();
    names.sort();
    for name in names {
        // device -> USB interface; its parent is the USB device.
        let Ok(iface) = fs::canonicalize(format!("/sys/class/tty/{name}/device")) else { continue };
        let Some(usb) = iface.parent() else { continue };
        // The Samsung kernel overwrites the gadget strings
        // (SAMSUNG / SAMSUNG_Android): match our ids too. A stock
        // Samsung phone uses 04e8:*, never 1d6b:0104.
        let ours = read_trim(usb.join("manufacturer")).as_deref() == Some("ASTEROID")
            || (read_trim(usb.join("idVendor")).as_deref() == Some("1d6b")
                && read_trim(usb.join("idProduct")).as_deref() == Some("0104"));
        if !ours {
            continue;
        }
        found.push(UsbPort {
            tty: PathBuf::from(format!("/dev/{name}")),
            product: read_trim(usb.join("product")).unwrap_or_default(),
            serial: read_trim(usb.join("serial")).unwrap_or_default(),
        });
    }
    found
}

/// Default local socket of a desktop session (apk-run --bridge).
pub fn default_socket() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => PathBuf::from(dir).join("asteroid-bridge.sock"),
        None => PathBuf::from(format!("/tmp/asteroid-bridge-{}.sock", unsafe { libc::getuid() })),
    }
}

/// Kernel log records (/dev/kmsg), newest last, as "[s.ms] text".
pub fn dmesg(n: usize) -> io::Result<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open("/dev/kmsg")?;
    let mut lines = std::collections::VecDeque::new();
    let mut buf = vec![0u8; 8192];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => {
                let rec = String::from_utf8_lossy(&buf[..k]);
                // "prio,seq,usec,flags;text\n KEY=VAL..."
                let (head, text) = rec.split_once(';').unwrap_or(("", &rec));
                let usec: u64 = head.split(',').nth(2).and_then(|v| v.parse().ok()).unwrap_or(0);
                let text = text.lines().next().unwrap_or("");
                if lines.len() >= n.max(1) {
                    lines.pop_front();
                }
                lines.push_back(format!("[{:>5}.{:03}] {text}", usec / 1_000_000, usec / 1000 % 1000));
            }
            // EPIPE: records overwritten while reading; keep going.
            Err(e) if e.raw_os_error() == Some(libc::EPIPE) => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
            Err(e) => return Err(e),
        }
    }
    Ok(lines.into_iter().collect::<Vec<_>>().join("\n"))
}

/// Read-only file/dir view for diagnostics (capped at 512 KB).
pub fn cat(path: &str) -> io::Result<Vec<u8>> {
    let p = Path::new(path);
    if p.is_dir() {
        let mut names: Vec<String> = fs::read_dir(p)?
            .flatten()
            .map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                match e.file_type() {
                    Ok(t) if t.is_dir() => format!("{n}/"),
                    Ok(t) if t.is_symlink() => format!("{n}@"),
                    _ => n,
                }
            })
            .collect();
        names.sort();
        return Ok(names.join("\n").into_bytes());
    }
    use std::io::Read;
    let mut out = Vec::new();
    fs::File::open(p)?.take(512 * 1024).read_to_end(&mut out)?;
    Ok(out)
}

/// dmesg / cat, answered on the bridge thread by any host.
pub fn local_diag(request: &crate::Request) -> Option<crate::Response> {
    use crate::{Request, Response};
    Some(match request {
        Request::Dmesg(n) => match dmesg(*n) {
            Ok(t) => Response::text(t),
            Err(e) => Response::Err(format!("/dev/kmsg: {e}")),
        },
        Request::Cat(path) => match cat(path) {
            Ok(b) => Response::Ok(b),
            Err(e) => Response::Err(format!("{path}: {e}")),
        },
        _ => return None,
    })
}
