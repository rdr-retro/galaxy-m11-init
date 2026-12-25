//! Mini-capa vendor v43 (sin sondas): monta vendor/system/product/odm
//! desde `super` (LP+dm, solo lectura, con exec), crea los nodos
//! binder/hwbinder/vndbinder/ion/vídeo desde sysfs (devtmpfs no existe
//! en este kernel: errno 19 en logs v40-v42) y arranca los servicios
//! reales del fabricante: hwservicemanager, servicemanager,
//! mm-qcamera-daemon y el proveedor HAL de cámara que haya en
//! /vendor/bin/hw. Salida de cada servicio a /external_sd/camera-hal.log.
//! No finge frame: si un servicio muere, su error queda en el log.

use crate::lp::{self, Partition};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

fn logf(out: &mut String, msg: String) {
    out.push_str(&msg);
    out.push('\n');
    crate::log_sync(&format!("camera-hal v43: {msg}"));
}

fn dev_of(sysfs: &Path) -> Option<(u32, u32)> {
    let s = fs::read_to_string(sysfs.join("dev")).ok()?;
    let (a, b) = s.trim().split_once(':')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn mknod(path: &str, kind: libc::mode_t, id: (u32, u32), mode: libc::mode_t) -> io::Result<()> {
    if Path::new(path).exists() {
        return Ok(());
    }
    let dev = libc::makedev(id.0 as _, id.1 as _);
    if unsafe { libc::mknod(crate::cstr(path).as_ptr(), kind | mode, dev) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Nodos que Android init crearía y aquí faltan sin devtmpfs.
fn make_nodes(out: &mut String) {
    for name in ["binder", "hwbinder", "vndbinder", "ion", "ashmem", "logd"] {
        match dev_of(&Path::new("/sys/class/misc").join(name)) {
            Some(id) => match mknod(&format!("/dev/{name}"), libc::S_IFCHR, id, 0o666) {
                Ok(()) => logf(out, format!("/dev/{name} creado ({}:{})", id.0, id.1)),
                Err(e) => logf(out, format!("/dev/{name}: {e}")),
            },
            None => logf(out, format!("/dev/{name}: sin entrada en /sys/class/misc")),
        }
    }
    // Vídeo/media/subdev de cámara y gralloc/kgsl si existen.
    for class in ["video4linux", "media", "misc", "kgsl"] {
        let Ok(entries) = fs::read_dir(Path::new("/sys/class").join(class)) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let keep = name.starts_with("video")
                || name.starts_with("media")
                || name.starts_with("v4l-subdev")
                || name == "kgsl-3d0";
            if keep {
                if let Some(id) = dev_of(&e.path()) {
                    let _ = mknod(&format!("/dev/{name}"), libc::S_IFCHR, id, 0o666);
                }
            }
        }
    }
    let videos: Vec<String> = fs::read_dir("/dev")
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("video") || n.starts_with("media"))
                .collect()
        })
        .unwrap_or_default();
    logf(out, format!("nodos vídeo/media: {videos:?}"));
}

// dm lineal de solo lectura persistente (mismo UAPI que super_camera,
// pero el mapa NO se retira: vendor/system quedan montados).
const HEADER: usize = 312;
const TARGET: usize = 40;

fn dm(control: &File, cmd: u32, mut buf: Vec<u8>, name: &str) -> io::Result<u64> {
    let size = buf.len() as u32;
    buf[..4].copy_from_slice(&4u32.to_ne_bytes());
    buf[12..16].copy_from_slice(&size.to_ne_bytes());
    buf[16..20].copy_from_slice(&(HEADER as u32).to_ne_bytes());
    buf[48..48 + name.len()].copy_from_slice(name.as_bytes());
    let request = 0xc000_fd00u32 | ((HEADER as u32) << 16) | cmd;
    if unsafe { libc::ioctl(control.as_raw_fd(), request as _, buf.as_mut_ptr()) } != 0 {
        return Err(io::Error::other(format!(
            "dm ioctl {cmd}: {}",
            io::Error::last_os_error()
        )));
    }
    let mut b = [0; 8];
    b.copy_from_slice(&buf[40..48]);
    Ok(u64::from_ne_bytes(b))
}

fn table(source: (u32, u32), extents: &[(u64, u64)]) -> io::Result<Vec<u8>> {
    let mut buf = vec![0; HEADER];
    let mut sector = 0u64;
    for &(offset, bytes) in extents {
        if bytes == 0 || (bytes | offset) % 512 != 0 {
            return Err(io::Error::other("tramo no alineado"));
        }
        let params = format!("{}:{} {}", source.0, source.1, offset / 512);
        let size = (TARGET + params.len() + 1).next_multiple_of(8);
        let start = buf.len();
        buf.resize(start + size, 0);
        let t = &mut buf[start..];
        t[0..8].copy_from_slice(&sector.to_ne_bytes());
        t[8..16].copy_from_slice(&(bytes / 512).to_ne_bytes());
        t[20..24].copy_from_slice(&(size as u32).to_ne_bytes());
        t[24..30].copy_from_slice(b"linear");
        t[TARGET..TARGET + params.len()].copy_from_slice(params.as_bytes());
        sector += bytes / 512;
    }
    buf[20..24].copy_from_slice(&(extents.len() as u32).to_ne_bytes());
    buf[28..32].copy_from_slice(&1u32.to_ne_bytes()); // READONLY
    Ok(buf)
}

fn mount_part(
    out: &mut String,
    control: &File,
    source: (u32, u32),
    part: &Partition,
    target: &str,
) -> bool {
    if crate::is_mounted(target) {
        return true;
    }
    let _ = fs::create_dir_all(target);
    let name = format!("asteroid-{}", part.name);
    let node = format!("/dev/block-{}", part.name);
    let run = || -> io::Result<()> {
        let dev = dm(control, 3, vec![0; HEADER], &name)?; // CREATE
        dm(control, 9, table(source, &part.extents)?, &name)?; // LOAD
        dm(control, 6, vec![0; HEADER], &name)?; // RESUME
        mknod(
            &node,
            libc::S_IFBLK,
            (libc::major(dev) as u32, libc::minor(dev) as u32),
            0o400,
        )?;
        // ext4 ro,noload con exec (binarios vendor) y suid/nodev fuera.
        let flags = libc::MS_RDONLY | libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOATIME;
        if unsafe {
            libc::mount(
                crate::cstr(&node).as_ptr(),
                crate::cstr(target).as_ptr(),
                c"ext4".as_ptr(),
                flags,
                c"noload".as_ptr().cast(),
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    };
    match run() {
        Ok(()) => {
            logf(out, format!("{target} montado ro desde super"));
            true
        }
        Err(e) => {
            logf(out, format!("montar {target}: {e}"));
            false
        }
    }
}

fn mount_super(out: &mut String) -> bool {
    let mut devices = match fs::read_dir("/sys/class/block") {
        Ok(d) => d
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                fs::read_to_string(p.join("uevent"))
                    .is_ok_and(|s| s.lines().any(|l| l == "PARTNAME=super"))
            })
            .collect::<Vec<_>>(),
        Err(e) => {
            logf(out, format!("sysfs block: {e}"));
            return false;
        }
    };
    if devices.len() != 1 {
        logf(out, format!("super: {} candidatos", devices.len()));
        return false;
    }
    let path = devices.remove(0);
    let Some(id) = dev_of(&path) else {
        return false;
    };
    let size = fs::read_to_string(path.join("size"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|n| n * 512)
        .unwrap_or(0);
    if mknod("/dev/block-super", libc::S_IFBLK, id, 0o400).is_err() {
        return false;
    }
    let Ok(file) = File::open("/dev/block-super") else {
        return false;
    };
    let parts = match lp::read(&file, size) {
        Ok(p) => p,
        Err(e) => {
            logf(out, format!("LP super: {e}"));
            return false;
        }
    };
    let Some(dm_id) = dev_of(Path::new("/sys/class/misc/device-mapper")) else {
        logf(out, "sin device-mapper en sysfs".into());
        return false;
    };
    if mknod("/dev/device-mapper", libc::S_IFCHR, dm_id, 0o600).is_err() {
        return false;
    }
    let Ok(control) = File::open("/dev/device-mapper") else {
        return false;
    };
    let mut vendor = false;
    for (name, target) in [
        ("vendor", "/vendor"),
        ("system", "/system"),
        ("product", "/product"),
        ("odm", "/odm"),
    ] {
        if let Some(part) = parts.iter().find(|p| p.name == name) {
            let ok = mount_part(out, &control, id, part, target);
            if name == "vendor" {
                vendor = ok;
            }
        } else {
            logf(out, format!("sin partición LP {name}"));
        }
    }
    vendor
}

fn find(pattern_dir: &str, needle: &str) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(pattern_dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.path().to_string_lossy().into_owned())
                .filter(|p| p.to_ascii_lowercase().contains(needle))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn spawn_service(out: &mut String, label: &str, path: &str, children: &mut Vec<(String, Child)>) {
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open("/external_sd/camera-hal.log")
        .or_else(|_| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open("/cache/android2rust/camera-hal.log")
        });
    let (stdout, stderr) = match log {
        Ok(f) => {
            let e = f.try_clone().ok();
            (Stdio::from(f), e.map(Stdio::from).unwrap_or_else(Stdio::null))
        }
        Err(_) => (Stdio::null(), Stdio::null()),
    };
    // Entorno mínimo Android: linker config y propiedades por defecto.
    let mut cmd = Command::new(path);
    cmd.env_clear()
        .env("PATH", "/vendor/bin:/system/bin")
        .env("ANDROID_ROOT", "/system")
        .env("ANDROID_DATA", "/data")
        .env("ANDROID_VENDOR", "/vendor")
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr);
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    match cmd.spawn() {
        Ok(child) => {
            logf(out, format!("{label} arrancado: {path} pid {}", child.id()));
            children.push((label.into(), child));
        }
        Err(e) => logf(out, format!("{label} {path}: NO arrancó: {e}")),
    }
}

/// Arranque completo de la mini-capa. Bloquea unos segundos en su hilo.
pub(super) fn start() {
    let mut out = String::from("camera-hal v43: mini-capa vendor real\n");
    if std::process::id() != 1 {
        return;
    }
    let _ = fs::create_dir_all("/data");
    let _ = fs::create_dir_all("/dev/socket");
    make_nodes(&mut out);
    if !mount_super(&mut out) {
        finish(out);
        return;
    }
    crate::wifi::mount_firmware();
    std::thread::Builder::new().name("wifi".into()).spawn(crate::wifi::start).ok();
    std::thread::Builder::new().name("audio".into()).spawn(crate::audio::start).ok();
    if crate::wifi::system_inside("/system") { logf(&mut out, "/system colocado en su sitio".into()); }
    std::thread::Builder::new().name("gpu".into()).spawn(crate::gpu::start).ok();
    std::thread::Builder::new().name("camara".into()).spawn(crate::camera::start).ok();
    std::thread::Builder::new().name("modem".into()).spawn(crate::modem::start).ok();
    // Inventario exacto encontrado en ESTE vendor (no de internet).
    for dir in ["/vendor/bin/hw", "/vendor/bin", "/system/bin"] {
        for p in find(dir, "camera") {
            logf(&mut out, format!("encontrado: {p}"));
        }
    }
    if let Ok(m) = fs::read_to_string("/vendor/etc/vintf/manifest.xml") {
        for line in m.lines().filter(|l| l.contains("camera")) {
            logf(&mut out, format!("vintf: {}", line.trim()));
        }
    }
    let mut children: Vec<(String, Child)> = Vec::new();
    // Orden Android: servicemanager + hwservicemanager, daemon Qualcomm,
    // proveedor HAL. Cada uno con su error en camera-hal.log.
    for (label, candidates) in [
        ("servicemanager", vec!["/system/bin/servicemanager"]),
        ("hwservicemanager", vec!["/system/bin/hwservicemanager"]),
        (
            "mm-qcamera-daemon",
            vec!["/vendor/bin/mm-qcamera-daemon", "/system/bin/mm-qcamera-daemon"],
        ),
    ] {
        match candidates.iter().find(|p| Path::new(p).exists()) {
            Some(p) => {
                spawn_service(&mut out, label, p, &mut children);
                std::thread::sleep(Duration::from_millis(700));
            }
            None => logf(&mut out, format!("{label}: no existe en vendor/system")),
        }
    }
    let providers = find("/vendor/bin/hw", "camera.provider");
    if providers.is_empty() {
        logf(&mut out, "sin proveedor HAL cámara en /vendor/bin/hw".into());
    }
    for p in &providers {
        spawn_service(&mut out, "camera-provider", p, &mut children);
        std::thread::sleep(Duration::from_millis(700));
    }
    std::thread::sleep(Duration::from_secs(3));
    for (label, child) in &mut children {
        match child.try_wait() {
            Ok(Some(status)) => logf(&mut out, format!("{label}: murió ({status})")),
            Ok(None) => logf(&mut out, format!("{label}: vivo pid {}", child.id())),
            Err(e) => logf(&mut out, format!("{label}: try_wait {e}")),
        }
    }
    // Cliente de comprobación: lshal/service del propio sistema si existe.
    for (label, path, arg) in [
        ("lshal", "/system/bin/lshal", None),
        ("service-list", "/system/bin/service", Some("list")),
    ] {
        if Path::new(path).exists() {
            match Command::new(path).args(arg).output() {
                Ok(o) => {
                    let text = String::from_utf8_lossy(&o.stdout);
                    let cam: Vec<&str> =
                        text.lines().filter(|l| l.contains("camera")).collect();
                    logf(
                        &mut out,
                        format!("{label}: {} líneas cámara: {:?}", cam.len(), cam),
                    );
                }
                Err(e) => logf(&mut out, format!("{label}: {e}")),
            }
        }
    }
    // Los servicios quedan vivos (hijos del init); no se matan.
    std::mem::forget(children);
    finish(out);
}

fn finish(out: String) {
    let _ = fs::write("/cache/android2rust/camera-hal.txt", &out);
    let _ = fs::write("/external_sd/camera-hal.txt", &out);
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open("/external_sd/camera-hal.log")
    {
        let _ = f.write_all(out.as_bytes());
    }
}
