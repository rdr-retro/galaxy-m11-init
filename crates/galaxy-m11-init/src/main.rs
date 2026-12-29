//! asteroid-rust como init (PID 1) para Samsung Galaxy M11 SM-M115F.
//!
//! Sobre el kernel Samsung (SDM450, pantalla 720x1560): monta
//! /proc /sys /dev, abre el framebuffer (/dev/graphics/fb0 o
//! /dev/fb0, driver MDSS fbdev de Qualcomm) y el táctil evdev
//! (/dev/input/event* con ABS_MT_POSITION_X/Y), arranca el
//! launcher de Android 17 del paquete del sistema
//! (/android2rust/apps/*.apk) con la VM/framework/GUI Rust del
//! port y pinta a resolución nativa del panel (720x1560 en el
//! M11, densidad 2.0/320dpi = 360x780dp lógicos, sin bandas ni
//! escalado). Arranque directo al escritorio: sin test de
//! colores ni vibraciones de diagnóstico (v14); la página de
//! error solo aparece si algo falla de verdad.
//!
//! Fluidez (v14): el bucle duerme en poll() sobre el táctil
//! (despierta al instante con el dedo, sin sleep fijo), render
//! solo si algo cambió, blit memcpy del dirty-rect, commit MDSS
//! sin pan redundante, log sin fsync en el camino caliente y
//! ritmo de frame acotado a ~60 fps cuando hay animación.
//! Táctil: slots multitouch, coordenadas del paquete SYN
//! completo (nada de posición anterior), mapeo con min/max
//! reales del panel (1:1 en el M11), scroll por arrastre con
//! inercia, KEY_BACK/KEY_HOME/KEY_MENU.
//!
//! Como PID 1 nunca sale: si algo falla, log en consola/kmsg y
//! página de error en pantalla, y sigue vivo (un init que muere
//! = kernel panic). Recoge zombies con waitpid(-1, WNOHANG).

use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use asteroid_apk::layout::ApkResources;
use asteroid_apk::Apk;
use asteroid_vm::{InstalledPackage, PackageActivity, Vm};

mod camera;
mod camera_hal;
mod cpu;
mod audio;
mod bench;
mod dhcp;
mod gpu;
mod modem;
mod sound;
mod station;
mod trial;
mod wifi;
mod lp;
mod ota;
mod compare;
mod rescue;
mod clock;
mod super_camera;

/// Densidad para un ancho de panel: lógico ~360dp de ancho
/// (720px -> 2.0 exacto en el M11), acotada 1.0..=3.0.
/// Número de esta versión: el de la ROM y el de la actualización.
macro_rules! version { () => { "105" } }
pub(crate) use version;

fn density_for_width(width: usize) -> f32 {
    // Galaxy S3 mini (golden): 480x800 hdpi = 1.5 exacto
    // (320x533dp logicos, su densidad de fabrica).
    if width <= 480 {
        return 1.5;
    }
    (width as f32 / 360.0).clamp(1.0, 3.0)
}
/// Batería real del M11 (v24) desde /sys/class/power_supply:
/// (porcentaje 0..=100, cargando). Samsung expone `battery`
/// con capacity/status; se acepta cualquier entrada type=Battery
/// y, si no hay type, una con capacity. Con el cable puesto cuenta
/// como cargando aunque esté llena o el chip haga una pausa. Sin lectura válida: None y la barra muestra
/// el icono original stat_sys_battery_unknown. Sin cambio
/// gráfico: solo el estado que elige el icono Froyo.
fn read_battery_in(root: &Path) -> Option<(u8, bool)> {
    let entries = std::fs::read_dir(root).ok()?;
    let plugged = charger_connected(root);
    let mut fallback: Option<(u8, bool)> = None;
    for entry in entries.flatten() {
        let dir = entry.path();
        let read = |name: &str| {
            std::fs::read_to_string(dir.join(name))
                .ok()
                .map(|s| s.trim().to_string())
        };
        let Some(cap) = read("capacity")
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|c| (0..=100).contains(c))
        else {
            continue;
        };
        let status = read("status").unwrap_or_default();
        let charging = status.eq_ignore_ascii_case("Charging") || plugged;
        let is_battery = read("type")
            .map(|t| t.eq_ignore_ascii_case("Battery"))
            .unwrap_or(false)
            || dir
                .file_name()
                .map(|n| n.to_string_lossy().eq_ignore_ascii_case("battery"))
                .unwrap_or(false);
        if is_battery {
            return Some((cap as u8, charging));
        }
        if fallback.is_none() {
            fallback = Some((cap as u8, charging));
        }
    }
    fallback
}

/// ¿Hay cargador? En `battery/online` Samsung no pone un sí o un no, sino el
/// tipo de cable: 1 es ninguno y 3, 4… cada clase de cargador. Los demás
/// (`usb`, `pc_port`, `ac`) sí dicen 0 o 1.
fn charger_connected(root: &Path) -> bool {
    let number = |path: &str| std::fs::read_to_string(root.join(path)).ok().and_then(|s| s.trim().parse::<i32>().ok()).unwrap_or(0);
    number("battery/online") > 1 || ["usb/online", "usb/present", "pc_port/online", "ac/online", "wireless/online"].iter().any(|p| number(p) == 1)
}

fn read_battery() -> Option<(u8, bool)> {
    read_battery_in(Path::new("/sys/class/power_supply"))
}

const SYSTEM_DIR: &str = "/android2rust";
const DATA_DIR: &str = "/android2rust/data";

/// Rutas de log persistente. El v4 solo escribía en
/// /android2rust/init.log, que solo existe si el sistema se
/// encontró y se hizo bind: si algo fallaba antes, no quedaba
/// rastro y la pantalla negra no decía nada. Ahora se escribe en
/// todos los sitios montados que puedan existir (cache y SD
/// externa se montan aunque el sistema no esté), con fsync.
const LOG_PATHS: [&str; 6] = [
    "/data/android2rust/init.log",
    "/data/media/0/android2rust-init.log",
    "/cache/android2rust/init.log",
    "/external_sd/android2rust-init.log",
    "/android2rust/init.log",
    "/sdcard/android2rust-init.log",
];

/// Líneas generadas antes de montar cache/SD. En v5/v6 el log de
/// cmdline/montajes se escribía cuando /cache aún no existía y se
/// perdía: si el arranque moría ahí, no quedaba pista. Ahora se
/// guardan en memoria y se vuelcan al log persistente en cuanto
/// hay un sitio montado de verdad.
static EARLY_LOG: Mutex<Option<Vec<String>>> = Mutex::new(Some(Vec::new()));

fn is_mounted(target: &str) -> bool {
    let Ok(mounts) = std::fs::read_to_string("/proc/mounts") else {
        return false;
    };
    let needle = format!(" {target} ");
    mounts.lines().any(|l| l.contains(&needle))
}

/// Máscara de montajes reales (cache/external_sd/android2rust/
/// sdcard), leída una vez de /proc/mounts y refrescada tras
/// montar almacenamiento. Antes cada línea de log releía
/// /proc/mounts 4 veces y hacía fsync en hasta 4 archivos:
/// un clic costaba varios fsync a flash. Ahora el log normal
/// solo añade (sin fsync) y el del bucle ni toca disco.
static MOUNT_MASK: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn refresh_mount_cache() {
    let mut mask = 0u8;
    if let Ok(mounts) = std::fs::read_to_string("/proc/mounts") {
        for (bit, target) in [
            (1u8, "/cache"),
            (2, "/external_sd"),
            (4, "/android2rust"),
            (8, "/sdcard"),
            (16, "/data"),
        ] {
            if mounts.lines().any(|l| l.contains(&format!(" {target} "))) {
                mask |= bit;
            }
        }
    }
    MOUNT_MASK.store(mask, std::sync::atomic::Ordering::Relaxed);
}

fn persistent_log_ready(path: &str) -> bool {
    let mut mask = MOUNT_MASK.load(std::sync::atomic::Ordering::Relaxed);
    if mask == 0 {
        refresh_mount_cache();
        mask = MOUNT_MASK.load(std::sync::atomic::Ordering::Relaxed);
    }
    if path.starts_with("/cache/") {
        mask & 1 != 0
    } else if path.starts_with("/external_sd/") {
        mask & 2 != 0
    } else if path.starts_with("/data/") {
        mask & 16 != 0
    } else if path.starts_with("/android2rust/") {
        mask & 23 != 0
    } else if path.starts_with("/sdcard/") {
        mask & 8 != 0
    } else {
        false
    }
}

fn write_persistent(line: &str) -> bool {
    write_persistent_sync(line, false)
}

fn write_persistent_sync(line: &str, sync: bool) -> bool {
    let mut wrote = false;
    for path in LOG_PATHS {
        if !persistent_log_ready(path) {
            continue;
        }
        if let Some(parent) = Path::new(path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            if f.write_all(line.as_bytes()).is_ok() {
                if sync {
                    let _ = f.sync_all();
                }
                wrote = true;
            }
        }
    }
    wrote
}

fn flush_early_log() {
    if !LOG_PATHS.iter().any(|p| persistent_log_ready(p)) {
        return;
    }
    let lines = {
        let mut guard = EARLY_LOG.lock().unwrap();
        guard.take()
    };
    if let Some(lines) = lines {
        if !lines.is_empty() {
            write_persistent(&format!(
                "[android2rust-init] --- log temprano ({} líneas, antes de montar cache/SD) ---\n",
                lines.len()
            ));
            for line in &lines {
                write_persistent(line);
            }
            write_persistent("[android2rust-init] --- fin log temprano ---\n");
        }
    }
}

/// Últimas líneas del log del init en memoria, para el puente USB
/// (`asteroid-ctl log`): el número de secuencia permite devolver
/// a cada orden solo lo que su acción registró.
static RING: Mutex<(u64, std::collections::VecDeque<String>)> =
    Mutex::new((0, std::collections::VecDeque::new()));

fn ring_push(msg: &str) {
    if let Ok(mut ring) = RING.lock() {
        ring.0 += 1;
        if ring.1.len() >= 2000 {
            ring.1.pop_front();
        }
        ring.1.push_back(msg.to_string());
    }
}

fn ring_seq() -> u64 {
    RING.lock().map(|r| r.0).unwrap_or(0)
}

/// Líneas registradas después de `seq` (como mucho las que quedan).
fn ring_since(seq: u64) -> Vec<String> {
    let Ok(ring) = RING.lock() else { return Vec::new() };
    let newer = ring.0.saturating_sub(seq) as usize;
    let skip = ring.1.len().saturating_sub(newer);
    ring.1.iter().skip(skip).cloned().collect()
}

fn ring_tail(n: usize) -> Vec<String> {
    let Ok(ring) = RING.lock() else { return Vec::new() };
    let skip = ring.1.len().saturating_sub(n);
    ring.1.iter().skip(skip).cloned().collect()
}

fn log(msg: &str) {
    ring_push(msg);
    let line = format!("[android2rust-init] {msg}\n");
    let _ = std::io::stdout().write_all(line.as_bytes());
    if let Ok(mut f) = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/dev/kmsg")
    {
        let _ = f.write_all(line.as_bytes());
    }
    if !write_persistent(&line) {
        if let Ok(mut guard) = EARLY_LOG.lock() {
            if let Some(buf) = guard.as_mut() {
                if buf.len() < 400 {
                    buf.push(line);
                }
            }
        }
    }
}

/// Log del bucle principal (clics, scroll): solo stdout/kmsg,
/// cero disco. Antes cada clic hacía fsync a flash y se notaba.
fn log_fast(msg: &str) {
    ring_push(msg);
    let line = format!("[android2rust-init] {msg}\n");
    let _ = std::io::stdout().write_all(line.as_bytes());
    if let Ok(mut f) = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/dev/kmsg")
    {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Log de error: persistente con fsync, que quede aunque el
/// siguiente paso se cuelgue.
fn log_sync(msg: &str) {
    ring_push(msg);
    let line = format!("[android2rust-init] {msg}\n");
    let _ = std::io::stdout().write_all(line.as_bytes());
    if let Ok(mut f) = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/dev/kmsg")
    {
        let _ = f.write_all(line.as_bytes());
    }
    write_persistent_sync(&line, true);
}

/// Marcador de etapa: log + archivo stage.txt en cache/SD. Si la
/// pantalla sigue negra, en TWRP se ve hasta qué etapa llegó el
/// init aunque el log completo no se pueda abrir bien.
fn marker(stage: &str) {
    flush_early_log();
    log(&format!("ETAPA {stage}"));
    for (mount, path) in [
        ("/data", "/data/android2rust/stage.txt"),
        ("/data", "/data/media/0/android2rust-stage.txt"),
        ("/cache", "/cache/android2rust/stage.txt"),
        ("/external_sd", "/external_sd/android2rust-stage.txt"),
    ] {
        if is_mounted(mount) {
            if let Some(parent) = Path::new(path).parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
                let _ = f.write_all(format!("{stage}\n").as_bytes());
                let _ = f.sync_all();
            }
        }
    }
}

fn write_sysfs(path: &str, value: &str) -> bool {
    match std::fs::write(path, value) {
        Ok(()) => true,
        Err(e) => {
            // Solo la primera vez por ruta: wake_display se repite
            // y no debe inundar el log persistente.
            use std::collections::HashSet;
            static FAILED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
            let first = {
                let mut guard = FAILED.lock().unwrap();
                guard
                    .get_or_insert_with(HashSet::new)
                    .insert(path.to_string())
            };
            if first {
                log(&format!("sysfs {path} = {value}: {e}"));
            }
            false
        }
    }
}

/// Enciende panel y backlight por sysfs. En el M11 el panel puede
/// venir apagado del bootloader y FBIOBLANK solo no basta:
/// hay que quitar el blank de fb0 y subir el brillo.
fn wake_display() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static LOGGED: AtomicBool = AtomicBool::new(false);
    let verbose = !LOGGED.swap(true, Ordering::Relaxed);
    write_sysfs("/sys/class/graphics/fb0/blank", "0");
    for base in ["/sys/class/backlight", "/sys/class/leds"] {
        match std::fs::read_dir(base) {
            Ok(entries) => {
                for e in entries.flatten() {
                    let dir = e.path();
                    let name = e.file_name().to_string_lossy().to_string();
                    let cur = std::fs::read_to_string(dir.join("brightness"))
                        .map(|s| s.trim().to_string())
                        .unwrap_or_else(|_| "?".into());
                    if verbose {
                        log(&format!("{base}/{name}: brightness={cur}"));
                    }
                    if base.ends_with("leds")
                        && !name.contains("backlight")
                        && !name.contains("lcd")
                    {
                        continue;
                    }
                    let max = std::fs::read_to_string(dir.join("max_brightness"))
                        .ok()
                        .and_then(|s| s.trim().parse::<u32>().ok())
                        .unwrap_or(255);
                    if dir.join("brightness").exists() {
                        if verbose {
                            log(&format!("backlight {name}: máximo {max}"));
                        }
                    }
                    if dir.join("bl_power").exists() {
                        write_sysfs(&dir.join("bl_power").to_string_lossy(), "0");
                    }
                }
            }
            Err(e) => {
                if verbose {
                    log(&format!("sin {base}: {e}"));
                }
            }
        }
    }
    asteroid_vm::brightness17::light_panel();
}

/// Apaga panel y backlight (botón power, v21): espejo de
/// wake_display(). El frame negro se presenta antes de llamar
/// aquí, así aunque un sysfs no responda la pantalla queda
/// negra y no con el escritorio congelado.
fn sleep_display() {
    asteroid_vm::brightness17::dark_panel();
    for base in ["/sys/class/backlight", "/sys/class/leds"] {
        if let Ok(entries) = std::fs::read_dir(base) {
            for e in entries.flatten() {
                let dir = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if base.ends_with("leds")
                    && !name.contains("backlight")
                    && !name.contains("lcd")
                {
                    continue;
                }
                if dir.join("bl_power").exists() {
                    write_sysfs(&dir.join("bl_power").to_string_lossy(), "1");
                }
            }
        }
    }
    write_sysfs("/sys/class/graphics/fb0/blank", "1");
    log("pantalla apagada (power)");
}

fn log_file_head(path: &str, max_lines: usize) {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            for line in text.lines().take(max_lines) {
                log(&format!("{path}: {}", line.trim()));
            }
        }
        Err(e) => log(&format!("{path}: no legible ({e})")),
    }
}

fn log_dir(path: &str) {
    match std::fs::read_dir(path) {
        Ok(entries) => {
            let mut names: Vec<String> = entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect();
            names.sort();
            log(&format!("{path}: {}", names.join(" ")));
        }
        Err(e) => log(&format!("{path}: no legible ({e})")),
    }
}

/// Diagnóstico de pantalla/kernel al log persistente: qué fb hay,
/// si existe DRM, cmdline y líneas del dmesg sobre display. Es la
/// pista que faltaba con la pantalla negra de v4/v6.
fn diagnostics() {
    log_file_head("/proc/cmdline", 2);
    log_file_head("/proc/fb", 8);
    log_dir("/sys/class/graphics");
    log_dir("/dev/graphics");
    log_dir("/dev/dri");
    log_dir("/sys/class/backlight");
    log_dir("/sys/class/leds");
    if let Ok(mounts) = std::fs::read_to_string("/proc/mounts") {
        for line in mounts.lines() {
            if line.contains(" /data ")
                || line.contains(" /cache ")
                || line.contains(" /external_sd ")
                || line.contains(" /android2rust ")
                || line.contains(" /dev ")
            {
                log(&format!("mount: {line}"));
            }
        }
    }
    // dmesg filtrado (SYSLOG_ACTION_READ_ALL = 3).
    let mut buf = vec![0u8; 256 * 1024];
    let n = unsafe { libc::klogctl(3, buf.as_mut_ptr() as *mut libc::c_char, buf.len() as i32) };
    if n > 0 {
        let text = String::from_utf8_lossy(&buf[..n as usize]);
        let keys = [
            "mdss",
            "fb0",
            "framebuffer",
            "display",
            "panel",
            "dsi",
            "backlight",
            "initramfs",
            "selinux",
            "android2rust",
            "panic",
            "watchdog",
            "drm",
        ];
        let mut shown = 0;
        for line in text.lines() {
            let low = line.to_lowercase();
            if keys.iter().any(|k| low.contains(k)) && shown < 80 {
                log(&format!("dmesg: {}", line.trim()));
                shown += 1;
            }
        }
        log(&format!(
            "dmesg: {shown} líneas de display/kernel copiadas al log"
        ));
    } else {
        log("dmesg no legible vía klogctl");
    }
}

/// Watchdog: si nadie lo alimenta, el SoC reinicia en bucle y
/// parece pantalla negra eterna. Se abre y se alimenta en los
/// bucles; escribir cualquier byte (menos 'V') lo reinicia.
fn open_watchdog() -> Option<File> {
    for path in ["/dev/watchdog", "/dev/watchdog0"] {
        if let Ok(f) = OpenOptions::new().write(true).open(path) {
            log(&format!(
                "watchdog abierto en {path}, se alimenta en el bucle"
            ));
            return Some(f);
        }
    }
    log("sin /dev/watchdog accesible");
    None
}

fn cstr(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn mount(source: &str, target: &str, fstype: &str) -> bool {
    if is_mounted(target) {
        return true;
    }
    let _ = std::fs::create_dir_all(target);
    let rc = unsafe {
        libc::mount(
            cstr(source).as_ptr(),
            cstr(target).as_ptr(),
            cstr(fstype).as_ptr(),
            0,
            std::ptr::null(),
        )
    };
    if rc != 0 {
        log(&format!(
            "mount {source} ({fstype}) en {target} falló (errno {})",
            unsafe { *libc::__errno_location() }
        ));
        false
    } else {
        true
    }
}

/// mount con timeout real: se hace en un hijo fork y si el
/// syscall se atasca (cache/SD que no responde) se mata al hijo
/// y el init sigue vivo. En v8 un mount
/// colgado en early_mounts dejaba el logo Samsung para siempre,
/// sin stage.txt ni log, porque el marcador iba al final.
fn mount_bounded(source: &str, target: &str, fstype: &str, secs: u64) -> bool {
    if is_mounted(target) {
        return true;
    }
    let _ = std::fs::create_dir_all(target);
    let pid = unsafe { libc::fork() };
    if pid == 0 {
        let rc = unsafe {
            libc::mount(
                cstr(source).as_ptr(),
                cstr(target).as_ptr(),
                cstr(fstype).as_ptr(),
                0,
                std::ptr::null(),
            )
        };
        unsafe { libc::_exit(if rc == 0 { 0 } else { 1 }) };
    }
    if pid < 0 {
        log(&format!(
            "fork para mount {source} en {target} falló; intento directo"
        ));
        return mount(source, target, fstype);
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(secs);
    loop {
        let mut status = 0;
        let r = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
        if r == pid {
            let ok = libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0;
            if !ok {
                log(&format!("mount {source} ({fstype}) en {target} falló"));
            }
            return ok;
        }
        if std::time::Instant::now() >= deadline {
            log(&format!(
                "mount {source} ({fstype}) en {target}: TIMEOUT {secs}s, sigo sin colgarme"
            ));
            unsafe {
                libc::kill(pid, libc::SIGKILL);
                let mut st = 0;
                libc::waitpid(pid, &mut st, 0);
            }
            return is_mounted(target);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Nodo de bloque desde sysfs: devtmpfs puede no poblar /dev
/// (o tapar los nodos del ramdisk stock al montarse encima), así
/// que el nodo se crea con major:minor de /sys/class/block/*/dev.
fn ensure_block_node(name: &str) -> String {
    let path = format!("/dev/{name}");
    if !Path::new(&path).exists() {
        if let Ok(dev) = std::fs::read_to_string(format!("/sys/class/block/{name}/dev")) {
            if let Some((maj, min)) = dev.trim().split_once(':') {
                if let (Ok(maj), Ok(min)) = (maj.parse::<u64>(), min.parse::<u64>()) {
                    mknod(&path, libc::S_IFBLK | 0o660, maj, min);
                    log(&format!(
                        "nodo de bloque creado {path} ({maj}:{min}) desde sysfs"
                    ));
                }
            }
        }
    }
    path
}

/// ¿Está el sistema instalado bajo este directorio?
fn system_at(dir: &str) -> bool {
    Path::new(dir)
        .join("android2rust/apps/launcher.apk")
        .exists()
}

/// ¿Instalación terminada? El instalador escribe `completo` al final,
/// después de comprobar todos los archivos.
fn system_complete(dir: &str) -> bool {
    let root = Path::new(dir).join("android2rust");
    match std::fs::read_to_string(root.join("completo")) {
        Ok(build) if system_at(dir) => {
            log(&format!("sistema completo {} en {}", build.trim(), root.display()));
            true
        }
        _ => false,
    }
}

/// Memoria comprimida (zram): con 3 GB, las páginas poco usadas de las
/// apps grandes se comprimen en vez de agotar la RAM.
fn enable_zram() {
    if std::fs::read_to_string("/proc/swaps").is_ok_and(|s| s.lines().count() > 1) {
        return;
    }
    if !Path::new("/sys/class/block/zram0").exists() {
        log("zram: el kernel no la ofrece; sigo sin ella");
        return;
    }
    let total_kb = meminfo_kb("MemTotal").unwrap_or(0);
    let size = total_kb * 1024 / 2 / 4096 * 4096;
    let dev = ensure_block_node("zram0");
    let _ = std::fs::write("/sys/block/zram0/reset", "1");
    let _ = std::fs::write("/sys/block/zram0/comp_algorithm", "lz4");
    if let Err(e) = std::fs::write("/sys/block/zram0/disksize", size.to_string()) {
        log(&format!("zram: no acepta el tamaño: {e}"));
        return;
    }
    let result = write_swap_header(&dev, size).and_then(|_| {
        match unsafe { libc::swapon(cstr(&dev).as_ptr(), 0) } {
            0 => Ok(()),
            _ => Err(std::io::Error::last_os_error()),
        }
    });
    match result {
        Ok(()) => {
            write_sysfs("/proc/sys/vm/swappiness", "100");
            log(&format!("zram: {} MB de memoria comprimida activos", size >> 20));
        }
        Err(e) => log(&format!("zram: no se pudo activar: {e}")),
    }
}

/// Cabecera de swap (lo que escribe mkswap), en páginas de 4 KB.
fn write_swap_header(dev: &str, size: u64) -> std::io::Result<()> {
    use std::io::Write;
    let mut page = [0u8; 4096];
    page[1024..1028].copy_from_slice(&1u32.to_le_bytes());
    page[1028..1032].copy_from_slice(&((size / 4096 - 1) as u32).to_le_bytes());
    page[4086..].copy_from_slice(b"SWAPSPACE2");
    let mut f = std::fs::OpenOptions::new().write(true).open(dev)?;
    f.write_all(&page)?;
    f.sync_all()
}

fn meminfo_kb(key: &str) -> Option<u64> {
    std::fs::read_to_string("/proc/meminfo").ok()?
        .lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.split_whitespace().next()?.parse().ok())
}

/// Deja escrito en el log que la memoria se acaba: si el móvil se
/// reinicia después, el motivo queda guardado.
fn watch_memory() {
    std::thread::spawn(|| {
        let mut warned = false;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let free = meminfo_kb("MemAvailable").unwrap_or(u64::MAX);
            if free < 150_000 && !warned {
                log_sync(&format!("MEMORIA CRÍTICA: {} MB libres, swap libre {} MB",
                    free / 1024, meminfo_kb("SwapFree").unwrap_or(0) / 1024));
            }
            warned = free < 250_000;
        }
    });
}

/// v48: qué se ve de verdad en una ruta montada (hasta 24
/// nombres). Si userdata va cifrado (FBE), aquí salen nombres
/// cifrados o nada: el log lo dice en vez de adivinar.
fn log_listing(dir: &str) {
    match std::fs::read_dir(dir) {
        Ok(entries) => {
            let mut names: Vec<String> = entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect();
            names.sort();
            let total = names.len();
            names.truncate(24);
            log(&format!(
                "contenido de {dir} ({total} entradas): {}",
                names.join(" ")
            ));
        }
        Err(e) => log(&format!("no pude listar {dir}: {e}")),
    }
}

/// Monta `dev` en `target` probando fstypes con timeout y DEJA
/// el montaje puesto aunque ahí no esté el sistema: en v8 se
/// desmontaba si no había launcher, perdiendo el único sitio
/// donde escribir stage.txt/log. Devuelve el fstype que montó.
fn try_mount_keep(dev: &str, target: &str, fstypes: &[&str]) -> Option<String> {
    if is_mounted(target) {
        return Some("ya-montado".into());
    }
    for fstype in fstypes {
        log(&format!(
            "intentando mount {dev} ({fstype}) en {target} (timeout 4s)"
        ));
        if mount_bounded(dev, target, fstype, 4) {
            log(&format!("montado {dev} ({fstype}) en {target}"));
            // En cuanto hay un destino real, volcar log temprano
            // y marcador: que quede rastro aunque lo siguiente
            // se atasque.
            flush_early_log();
            marker(&format!("almacenamiento-montado-{target}"));
            return Some(fstype.to_string());
        }
    }
    None
}

fn mknod(path: &str, mode: u32, major: u64, minor: u64) {
    if Path::new(path).exists() {
        return;
    }
    if let Some(parent) = Path::new(path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let dev = libc::makedev(major as _, minor as _);
    unsafe { libc::mknod(cstr(path).as_ptr(), mode, dev) };
}

/// Montajes básicos sin almacenamiento: proc/sys/dev y nodos.
/// Nada aquí puede esperar a cache/SD (eso va después, con
/// timeout por montaje).
fn basic_mounts() {
    mount("proc", "/proc", "proc");
    mount("sysfs", "/sys", "sysfs");
    if let Ok(cmdline) = std::fs::read_to_string("/proc/cmdline") {
        log(&format!("cmdline: {}", cmdline.trim()));
    }
    mount_bounded("selinuxfs", "/sys/fs/selinux", "selinuxfs", 3);
    if let Ok(enforce) = std::fs::read_to_string("/sys/fs/selinux/enforce") {
        log(&format!("selinux enforce={}", enforce.trim()));
        if enforce.trim() == "1" {
            write_sysfs("/sys/fs/selinux/enforce", "0");
        }
    }
    mount("devtmpfs", "/dev", "devtmpfs");
    mount_bounded("devpts", "/dev/pts", "devpts", 3);
    mount_bounded("tmpfs", "/tmp", "tmpfs", 3);
    // Nodo fb0 con major:minor REAL de sysfs si el driver MDSS ya
    // registró fb0; si no, el clásico 29,0. devtmpfs puede no
    // poblar /dev/graphics y el ramdisk stock tampoco traerlo.
    let (fb_maj, fb_min) = std::fs::read_to_string("/sys/class/graphics/fb0/dev")
        .ok()
        .and_then(|d| {
            let (a, b) = d.trim().split_once(':')?;
            Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?))
        })
        .unwrap_or((29, 0));
    log(&format!(
        "fb0 sysfs: existe={} dev={fb_maj}:{fb_min} nodo_graphics={} nodo_fb0={}",
        Path::new("/sys/class/graphics/fb0").exists(),
        Path::new("/dev/graphics/fb0").exists(),
        Path::new("/dev/fb0").exists()
    ));
    let _ = std::fs::create_dir_all("/dev/graphics");
    let _ = std::fs::create_dir_all("/dev/input");
    mknod("/dev/graphics/fb0", libc::S_IFCHR | 0o660, fb_maj, fb_min);
    mknod("/dev/fb0", libc::S_IFCHR | 0o660, fb_maj, fb_min);
    for i in 0..16 {
        mknod(
            &format!("/dev/input/event{i}"),
            libc::S_IFCHR | 0o660,
            13,
            64 + i,
        );
    }
    // Sin devtmpfs nadie más los crea. Sin urandom, WhatsApp caía al abrir.
    for (name, minor) in [("null", 3), ("zero", 5), ("full", 7), ("random", 8), ("urandom", 9)] {
        let path = format!("/dev/{name}");
        // Abrir para escribir pudo dejar un archivo normal en su lugar.
        if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file()) {
            let _ = std::fs::remove_file(&path);
        }
        mknod(&path, libc::S_IFCHR | 0o666, 1, minor);
        let _ = std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o666));
    }
    mknod("/dev/tty", libc::S_IFCHR | 0o666, 5, 0);
    let _ = std::os::unix::fs::symlink("pts/ptmx", "/dev/ptmx");
    let _ = std::os::unix::fs::symlink("/proc/self/fd", "/dev/fd");
    let _ = std::fs::create_dir_all("/dev/shm");
    mount_bounded("tmpfs", "/dev/shm", "tmpfs", 3);
    mknod("/dev/console", libc::S_IFCHR | 0o620, 5, 1);
    mknod("/dev/kmsg", libc::S_IFCHR | 0o620, 1, 11);
    mknod("/dev/watchdog", libc::S_IFCHR | 0o620, 10, 130);
    // v2.3 S3 mini ERROR 134 (SIGABRT): kernel 3.0 golden no
    // tiene getrandom; musl/Rust cae a /dev/urandom (canario,
    // HashMap) y sin nodo aborta. devtmpfs montado encima
    // puede tapar los nodos del supervisor/ramdisk: recrear
    // el /dev basico entero tras el mount, con directorios.
    for d in ["/dev/graphics", "/dev/input", "/dev/pts", "/dev/block"] {
        let _ = std::fs::create_dir_all(d);
    }
    for (path, maj, min) in [
        ("/dev/null", 1, 3),
        ("/dev/zero", 1, 5),
        ("/dev/full", 1, 7),
        ("/dev/random", 1, 8),
        ("/dev/urandom", 1, 9),
        ("/dev/tty", 5, 0),
        ("/dev/ptmx", 5, 2),
    ] {
        mknod(path, libc::S_IFCHR | 0o666, maj, min);
    }
    log(&format!(
        "dev basico: urandom={} null={} ptmx={}",
        Path::new("/dev/urandom").exists(),
        Path::new("/dev/null").exists(),
        Path::new("/dev/ptmx").exists()
    ));
    log("montajes básicos hechos (proc/sys/dev), sin esperar almacenamiento");
}

/// Cargador de firmware (v36), el papel de ueventd en Android.
/// Los drivers (táctil FocalTech del panel, etc.) piden firmware al
/// arrancar; sin nadie que conteste, el kernel espera 60 s antes de
/// rendirse y usar el firmware interno: ese era el táctil muerto
/// los primeros segundos. Aquí se sirve el archivo si está en una
/// ruta conocida y si no se contesta «no hay» al instante.
fn start_firmware_helper() {
    let _ = std::fs::write("/sys/class/firmware/timeout", "2");
    std::thread::Builder::new()
        .name("firmware".into())
        .spawn(|| {
            const PATHS: [&str; 7] = [
                "/cache/android2rust/firmware",
                "/android2rust/firmware",
                "/vendor/firmware",
                "/vendor/firmware_mnt/image",
                "/system/etc/firmware",
                "/system/vendor/firmware",
                "/lib/firmware",
            ];
            let start = std::time::Instant::now();
            loop {
                // El relevo de versión espera a que no haya ninguna a medias.
                let turn = ota::FIRMWARE.lock().unwrap_or_else(|e| e.into_inner());
                if let Ok(dir) = std::fs::read_dir("/sys/class/firmware") {
                    for e in dir.flatten() {
                        let entry = e.path();
                        let loading = entry.join("loading");
                        if !loading.exists() {
                            continue;
                        }
                        let req = e.file_name().to_string_lossy().replace('!', "/");
                        let found = PATHS.iter().map(|p| Path::new(p).join(&req)).find(|p| p.is_file());
                        let ms = start.elapsed().as_millis();
                        match found.and_then(|p| std::fs::read(&p).ok().map(|b| (p, b))) {
                            Some((path, bytes)) => {
                                let ok = std::fs::write(&loading, "1").is_ok()
                                    && std::fs::write(entry.join("data"), &bytes).is_ok()
                                    && std::fs::write(&loading, "0").is_ok();
                                log(&format!(
                                    "firmware {req}: servido desde {} ({} bytes, {}) a los {ms} ms",
                                    path.display(),
                                    bytes.len(),
                                    if ok { "ok" } else { "fallo al escribir" }
                                ));
                            }
                            None => {
                                let _ = std::fs::write(&loading, "-1");
                                log(&format!(
                                    "firmware {req}: no está en el sistema; respuesta inmediata (el driver usa su firmware interno) a los {ms} ms"
                                ));
                            }
                        }
                    }
                }
                drop(turn);
                // Atento al arranque; después, de vez en cuando
                // (al despertar la pantalla el táctil puede pedirlo).
                let pause = if start.elapsed() < Duration::from_secs(60) { 20 } else { 250 };
                std::thread::sleep(Duration::from_millis(pause));
            }
        })
        .ok();
}

/// Busca y monta cache y SD por PARTNAME en sysfs (los enlaces
/// /dev/block/by-name los crea el init de Android, no existen
/// aquí), cada mount con timeout, dejando log en cuanto algo
/// monte. Devuelve la raíz con el sistema, si está.
fn discover_storage() -> Option<String> {
    // Espera acotada a que el kernel enumere bloques: 5 s máximo.
    for attempt in 0..25 {
        let mut seen = false;
        if let Ok(entries) = std::fs::read_dir("/sys/class/block") {
            for e in entries.flatten() {
                let uevent = std::fs::read_to_string(e.path().join("uevent")).unwrap_or_default();
                if uevent.lines().any(|l| l.trim() == "PARTNAME=cache") {
                    seen = true;
                }
            }
        }
        if seen {
            if attempt > 0 {
                log(&format!(
                    "partición cache apareció tras {} ms",
                    attempt * 200
                ));
            }
            break;
        }
        if attempt == 24 {
            log("partición cache no apareció en sysfs tras 5 s; sigo con lo que haya");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let mut cache_devs: Vec<String> = Vec::new();
    let mut userdata_devs: Vec<String> = Vec::new();
    let mut sd_devs: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/block") {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let uevent = std::fs::read_to_string(e.path().join("uevent")).unwrap_or_default();
            if uevent.lines().any(|l| l.trim() == "PARTNAME=cache") {
                cache_devs.push(ensure_block_node(&name));
            }
            if uevent.lines().any(|l| l.trim() == "PARTNAME=userdata") {
                userdata_devs.push(ensure_block_node(&name));
            }
            if (name.starts_with("mmcblk1p")
                || name == "mmcblk1"
                || (name.starts_with("sd")
                    && name.len() > 3
                    && name[3..].chars().all(|c| c.is_ascii_digit())))
                && (uevent.contains("DEVTYPE=partition") || name == "mmcblk1")
            {
                sd_devs.push(ensure_block_node(&name));
            }
        }
    }
    for cand in [
        "/dev/block/by-name/cache",
        "/dev/block/bootdevice/by-name/cache",
    ] {
        if Path::new(cand).exists() {
            cache_devs.push(cand.into());
        }
    }
    for cand in [
        "/dev/block/by-name/userdata",
        "/dev/block/bootdevice/by-name/userdata",
    ] {
        if Path::new(cand).exists() {
            userdata_devs.push(cand.into());
        }
    }
    userdata_devs.dedup();
    // Galaxy S3 mini (golden, kernel 3.0): sysfs puede no traer
    // PARTNAME. Tabla golden: boot p20, system p22, cache p23
    // (826 MB), data p25. Solo como reserva si no se encontro
    // cache por nombre; el supervisor nostdlib ya la monta.
    if cache_devs.is_empty() && Path::new("/sys/class/block/mmcblk0p23").exists() {
        cache_devs.push(ensure_block_node("mmcblk0p23"));
    }
    sd_devs.sort();
    sd_devs.dedup();
    log(&format!(
        "particiones userdata (NAND interna) candidatas: {}",
        userdata_devs.join(" ")
    ));
    log(&format!(
        "particiones cache candidatas: {}",
        cache_devs.join(" ")
    ));
    log(&format!("particiones SD candidatas: {}", sd_devs.join(" ")));

    // v48: núcleo en cache (ruta probada v11-v44, ~42 MB) y
    // WhatsApp (124 MB) en la NAND interna como app extra. La
    // v47 puso TODO en userdata y el init no lo encontró
    // («Sistema no encontrado en NAND interna» en el M11 de
    // Raúl): userdata en crudo puede ir cifrado (FBE) y TWRP
    // lo ve descifrado, el init no. Userdata se monta igual y
    // se lista en el log para saber qué se ve de verdad.
    let _ = std::fs::create_dir_all("/data");
    let mut data_mounted = is_mounted("/data");
    if !data_mounted {
        for dev in &userdata_devs {
            if try_mount_keep(dev, "/data", &["f2fs", "ext4"]).is_some() {
                data_mounted = true;
                break;
            }
        }
    }
    if data_mounted {
        flush_early_log();
        marker("userdata-montada");
        log_listing("/data");
        log_listing("/data/android2rust/apps");
        log_listing("/data/media/0");
        log_listing("/data/media/0/android2rust/apps");
        if system_at("/data/media/0") {
            log("sistema encontrado en NAND interna /data/media/0");
        } else if system_at("/data") {
            log("sistema encontrado en NAND interna /data");
        }
    } else {
        log("userdata NO montó en crudo (¿cifrado FBE o fstype?)");
    }
    // Cache después: solo log y compatibilidad con instalaciones
    // viejas sin WhatsApp.
    let mut cache_mounted = is_mounted("/cache");
    if !cache_mounted {
        for dev in &cache_devs {
            if try_mount_keep(dev, "/cache", &["ext4", "f2fs"]).is_some() {
                cache_mounted = true;
                break;
            }
        }
    }
    if cache_mounted {
        flush_early_log();
        marker("cache-montada");
        log_listing("/cache/android2rust/apps");
        if system_at("/cache") {
            log("sistema encontrado en /cache");
        }
    } else {
        log("cache NO montó");
    }
    // SD después, también para log aunque el sistema esté en cache.
    let mut sd_mounted = is_mounted("/external_sd");
    if !sd_mounted {
        for dev in &sd_devs {
            if try_mount_keep(dev, "/external_sd", &["vfat", "exfat", "ext4", "f2fs"]).is_some() {
                sd_mounted = true;
                break;
            }
        }
    }
    if sd_mounted {
        flush_early_log();
        marker("sd-montada");
    }
    // v51: el sistema completo vive en el almacenamiento interno
    // (/data/android2rust, fuera de las carpetas que Android cifra).
    // Solo vale si el instalador lo dejó marcado como completo; si no
    // se puede leer, arranca el rescate de cache.
    let found = if system_complete("/data") {
        Some("/data")
    } else {
        log("sin sistema completo legible en /data: pruebo el rescate de cache");
        ["/cache", "/data", "/data/media/0", "/external_sd"].into_iter().find(|d| system_at(d))
    }
    .map(str::to_string);
    match &found {
        Some(root) => {
            let src = format!("{root}/android2rust");
            let _ = std::fs::create_dir_all("/android2rust");
            if !is_mounted("/android2rust") {
                let rc = unsafe {
                    libc::mount(
                        cstr(&src).as_ptr(),
                        cstr("/android2rust").as_ptr(),
                        std::ptr::null(),
                        libc::MS_BIND,
                        std::ptr::null(),
                    )
                };
                if rc != 0 {
                    log(&format!(
                        "bind {src} -> /android2rust falló (errno {})",
                        unsafe { *libc::__errno_location() }
                    ));
                }
            }
            marker(&format!("02-sistema-encontrado-en-{root}"));
        }
        None => {
            log("sistema no encontrado ni en cache, NAND interna ni SD externa");
            marker("02-sin-sistema");
        }
    }
    let _ = std::fs::create_dir_all(DATA_DIR);
    let _ = std::fs::create_dir_all("/android2rust/storage");
    found
}

// ---- Framebuffer fbdev ----

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FbBitfield {
    offset: u32,
    length: u32,
    msb_right: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FbVarScreeninfo {
    xres: u32,
    yres: u32,
    xres_virtual: u32,
    yres_virtual: u32,
    xoffset: u32,
    yoffset: u32,
    bits_per_pixel: u32,
    grayscale: u32,
    red: FbBitfield,
    green: FbBitfield,
    blue: FbBitfield,
    transp: FbBitfield,
    nonstd: u32,
    activate: u32,
    height: u32,
    width: u32,
    accel_flags: u32,
    pixclock: u32,
    left_margin: u32,
    right_margin: u32,
    upper_margin: u32,
    lower_margin: u32,
    hsync_len: u32,
    vsync_len: u32,
    sync: u32,
    vmode: u32,
    rotate: u32,
    colorspace: u32,
    reserved: [u32; 4],
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FbFixScreeninfo {
    id: [u8; 16],
    smem_start: usize,
    smem_len: u32,
    type_: u32,
    type_aux: u32,
    visual: u32,
    xpanstep: u16,
    ypanstep: u16,
    ywrapstep: u16,
    line_length: u32,
    mmio_start: usize,
    mmio_len: u32,
    accel: u32,
    capabilities: u16,
    reserved: [u16; 2],
}

const FBIOGET_VSCREENINFO: i32 = 0x4600;
const FBIOPUT_VSCREENINFO: i32 = 0x4601;
const FBIOGET_FSCREENINFO: i32 = 0x4602;
const FBIOPAN_DISPLAY: i32 = 0x4606;
const FBIOBLANK: i32 = 0x4611;
const FB_ACTIVATE_NOW: u32 = 0;
const FB_ACTIVATE_FORCE: u32 = 128;
struct Framebuffer {
    file: File,
    ptr: *mut u8,
    len: usize,
    width: usize,
    height: usize,
    stride: usize, // bytes por línea
    bpp: usize,
    red_off: u32,
    green_off: u32,
    blue_off: u32,
    transp_off: u32,
    transp_len: u32,
    var: FbVarScreeninfo,
    present_ok: bool,
    /// La memoria da para dos imágenes: se dibuja en la que no se ve.
    double: bool,
    /// Fila en la que empieza la que se ve.
    front: usize,
    /// Zona que cambió en el último fotograma (falta en el otro búfer).
    behind: Option<Rect>,
}

/// Zona de la pantalla: izquierda, arriba, derecha, abajo.
type Rect = (usize, usize, usize, usize);

fn join(a: Rect, b: Rect) -> Rect { (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)) }

/// De 0xAARRGGBB a opaco con el rojo en el byte bajo.
#[inline(always)]
fn swap_red_blue(p: u32) -> u32 { 0xff00_0000 | (p & 0xff00) | (p >> 16 & 0xff) | (p & 0xff) << 16 }

impl Framebuffer {
    fn open() -> Result<Framebuffer, String> {
        // Esperar a fb0: el driver MDSS puede tardar en registrarlo.
        let mut last_err = String::new();
        for attempt in 0..25 {
            for path in ["/dev/graphics/fb0", "/dev/fb0"] {
                match Self::open_path(path) {
                    Ok(fb) => {
                        log(&format!(
                            "framebuffer {path}: {}x{} virtual {}x{} {}bpp stride {} smem {} offsets r{} g{} b{} a{}/{} rotate {} vmode {} grayscale {}",
                            fb.width, fb.height, fb.var.xres_virtual, fb.var.yres_virtual,
                            fb.bpp * 8, fb.stride, fb.len,
                            fb.red_off, fb.green_off, fb.blue_off, fb.transp_off, fb.transp_len,
                            fb.var.rotate, fb.var.vmode, fb.var.grayscale
                        ));
                        return Ok(fb);
                    }
                    Err(e) => last_err = format!("{path}: {e}"),
                }
            }
            if attempt == 0 {
                log(&format!(
                    "fb0 aún no abre ({last_err}), esperando hasta 5 s"
                ));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err(format!("sin framebuffer fbdev ({last_err}). Si el kernel solo expone DRM/KMS (/dev/dri/card0), falta el backend DRM."))
    }

    /// Enseña la imagen que empieza en `var.yoffset`. El kernel vuelve cuando
    /// la pantalla ya la ha cogido, así que la otra queda libre.
    fn present(&mut self) -> bool {
        let rc = unsafe { libc::ioctl(self.file.as_raw_fd(), FBIOPAN_DISPLAY as _, &self.var) };
        let ok = rc == 0;
        if ok != self.present_ok {
            let why = std::io::Error::last_os_error();
            log(&format!("FBIOPAN_DISPLAY rc={rc} yoffset={} {why}", self.var.yoffset));
            // Quien llama mira el motivo.
            if !ok { unsafe { *libc::__errno_location() = why.raw_os_error().unwrap_or(0) }; }
        }
        self.present_ok = ok;
        ok
    }

    /// Abre el fb, lee el modo real y mapea la memoria.
    fn open_path(path: &str) -> Result<Framebuffer, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| format!("open errno={:?} {e}", e.raw_os_error()))?;
        let fd = file.as_raw_fd();
        let mut var = FbVarScreeninfo::default();
        let mut fix = FbFixScreeninfo::default();
        unsafe {
            if libc::ioctl(fd, FBIOGET_VSCREENINFO as _, &mut var) != 0 {
                return Err(format!(
                    "FBIOGET_VSCREENINFO errno={}",
                    *libc::__errno_location()
                ));
            }
            if libc::ioctl(fd, FBIOGET_FSCREENINFO as _, &mut fix) != 0 {
                return Err(format!(
                    "FBIOGET_FSCREENINFO errno={}",
                    *libc::__errno_location()
                ));
            }
            // Despertar pantalla y fijar offset 0. FORCE para que
            // MDSS reaplique el modo aunque no cambie nada.
            // FBIOBLANK/FBIOPUT pueden bloquear esperando al panel
            // DSI: solo si hace falta (offset != 0) y con errno al
            // log. Si el modo ya es el del bootloader, no tocarlo:
            // el logo Samsung ya se ve con este modo.
            let blank_rc = libc::ioctl(fd, FBIOBLANK as _, 0usize);
            log(&format!(
                "FBIOBLANK unblank rc={blank_rc} errno={}",
                *libc::__errno_location()
            ));
            if var.xoffset != 0 || var.yoffset != 0 {
                var.xoffset = 0;
                var.yoffset = 0;
                var.activate = FB_ACTIVATE_NOW | FB_ACTIVATE_FORCE;
                if libc::ioctl(fd, FBIOPUT_VSCREENINFO as _, &mut var) != 0 {
                    log(&format!(
                        "FBIOPUT_VSCREENINFO falló (errno {})",
                        *libc::__errno_location()
                    ));
                }
            } else {
                log("modo fb ya con offset 0: no hago FBIOPUT (evita cuelgue de panel)");
            }
        }
        let id = String::from_utf8_lossy(&fix.id)
            .trim_matches('\0')
            .trim()
            .to_string();
        log(&format!(
            "fb fix {path}: id={id} smem_len={} type={} visual={} line_length={} accel={} capabilities={}",
            fix.smem_len, fix.type_, fix.visual, fix.line_length, fix.accel, fix.capabilities
        ));
        if var.xres == 0 || var.yres == 0 || var.bits_per_pixel == 0 {
            return Err(format!(
                "fb con modo inválido {}x{} {}bpp",
                var.xres, var.yres, var.bits_per_pixel
            ));
        }
        let bpp = (var.bits_per_pixel / 8) as usize;
        let mut stride = fix.line_length as usize;
        if stride < var.xres as usize * bpp {
            log(&format!(
                "line_length {stride} menor que ancho*bpp {}; uso ancho*bpp como stride",
                var.xres as usize * bpp
            ));
            stride = var.xres as usize * bpp;
        }
        let mut len = fix.smem_len as usize;
        let need = stride * var.yres as usize;
        if len < need {
            log(&format!(
                "smem_len {len} menor que stride*alto {need}; mmap de {need}"
            ));
            len = need;
        }
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(format!("mmap framebuffer errno={}", unsafe {
                *libc::__errno_location()
            }));
        }
        Ok(Framebuffer {
            file,
            ptr: ptr as *mut u8,
            len,
            width: var.xres as usize,
            height: var.yres as usize,
            stride,
            bpp,
            red_off: var.red.offset,
            green_off: var.green.offset,
            blue_off: var.blue.offset,
            transp_off: var.transp.offset,
            transp_len: var.transp.length,
            double: var.yres_virtual >= 2 * var.yres && len >= 2 * need,
            front: if var.yoffset >= var.yres { var.yres as usize } else { 0 },
            behind: Some((0, 0, var.xres as usize, var.yres as usize)),
            var,
            present_ok: true,
        })
    }

    /// v14: blit nativo 1:1. El frame ya viene a resolución del
    /// panel (720x1560, densidad 2): sin escalado ni bandas.
    /// Formato estándar (ARGB8888): memcpy por filas del
    /// dirty-rect; otro formato: conversión por píxel solo del
    /// rect. Commit solo aquí, y solo se llama si el frame
    /// cambió. Devuelve (blit_ms, commit_ms).
    fn blit(&mut self, pixels: &[u32]) -> (f64, f64) {
        self.blit_rect(pixels, (0, 0, self.width, self.height))
    }

    fn blit_rect(&mut self, pixels: &[u32], dirty: Rect) -> (f64, f64) {
        let t = std::time::Instant::now();
        // Con dos búferes, en el que toca falta también lo del fotograma anterior.
        let area = if self.double { self.behind.map_or(dirty, |b| join(b, dirty)) } else { dirty };
        let (x0, y0, x1, y1) = (area.0.min(self.width), area.1.min(self.height), area.2.min(self.width), area.3.min(self.height));
        let back = if self.double { self.height - self.front } else { 0 };
        if x0 < x1 && y0 < y1 && pixels.len() >= self.width * self.height {
            // Un entero por píxel con cada color en su byte: casi todos los paneles.
            let order = (self.bpp == 4 && self.stride % 4 == 0 && (back + self.height) * self.stride <= self.len)
                .then_some((self.red_off, self.green_off, self.blue_off))
                .filter(|o| [(16, 8, 0), (0, 8, 16)].contains(o));
            if let Some((red, ..)) = order {
                let (stride, width) = (self.stride / 4, self.width);
                // SAFETY: las filas caben en `len`, comprobado arriba.
                let rows = unsafe {
                    std::slice::from_raw_parts_mut((self.ptr as *mut u32).add((back + y0) * stride), (y1 - y0) * stride)
                };
                asteroid_vm::pool::in_bands(rows, stride, |first, rows| {
                    for (n, row) in rows.chunks_mut(stride).enumerate() {
                        let from = (y0 + first + n) * width;
                        let (out, src) = (&mut row[x0..x1], &pixels[from + x0..from + x1]);
                        if red == 16 {
                            out.copy_from_slice(src);
                        } else {
                            for (d, &p) in out.iter_mut().zip(src) { *d = swap_red_blue(p); }
                        }
                    }
                });
            } else {
                for y in y0..y1 {
                    for x in x0..x1 { self.put_pixel(x, back + y, pixels[y * self.width + x]); }
                }
            }
        }
        let blit_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        self.var.yoffset = back as u32;
        if self.present() {
            self.front = back;
            self.behind = Some(dirty);
        } else {
            // Pantalla apagada: la que se ve sigue siendo la misma y a la otra
            // le faltará todo lo de ahora.
            let refused = std::io::Error::last_os_error().raw_os_error() == Some(libc::EINVAL);
            self.behind = Some(area);
            if self.double && refused {
                // Este panel no cambia de búfer: todo en el primero.
                self.double = false;
                self.var.yoffset = 0;
                self.front = 0;
                log("pantalla: sin doble búfer");
                return self.blit_rect(pixels, (0, 0, self.width, self.height));
            }
        }
        (blit_ms, t.elapsed().as_secs_f64() * 1000.0)
    }
    fn put_pixel(&mut self, x: usize, y: usize, argb: u32) {
        let r = (argb >> 16) & 0xff;
        let g = (argb >> 8) & 0xff;
        let b = argb & 0xff;
        let off = y * self.stride + x * self.bpp;
        if off + self.bpp > self.len {
            return;
        }
        unsafe {
            let p = self.ptr.add(off);
            if self.bpp == 4 {
                // Alpha según el bitfield real (en MDSS suele ser
                // offset 24 len 8; si len=0, sin alpha). El v4
                // forzaba 0xff000000 siempre.
                let alpha = if self.transp_len > 0 {
                    ((0xffu32 >> (8 - self.transp_len.min(8))) << self.transp_off) as u32
                } else {
                    0
                };
                let v = (r << self.red_off) | (g << self.green_off) | (b << self.blue_off) | alpha;
                (p as *mut u32).write(v);
            } else if self.bpp == 2 {
                let v = (((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as u16;
                (p as *mut u16).write(v);
            }
        }
    }
}

/// Lleva los fotogramas al panel en su propio hilo: copiar y esperar al
/// panel no frena a la interfaz, que ya puede preparar el siguiente.
struct Presenter {
    width: usize,
    height: usize,
    shared: std::sync::Arc<(std::sync::Mutex<PresentState>, std::sync::Condvar)>,
}

type Frame = std::sync::Arc<asteroid_vm::gui::Framebuffer>;

#[derive(Default)]
struct PresentState {
    next: Option<Frame>,
    /// Último fotograma entregado.
    last: Option<Frame>,
    /// Hay una copia o un envío al panel en curso.
    busy: bool,
    /// Alguien espera una copia de lo que dibujó la GPU.
    grab: Option<std::sync::mpsc::Sender<Option<Vec<u32>>>>,
    stats: PresentStats,
}

#[derive(Default, Clone, Copy)]
struct PresentStats {
    frames: u64,
    identical: u64,
    blit_ms: f64,
    commit_ms: f64,
}

impl Presenter {
    /// `out` recibe cada fotograma con la zona que cambia y devuelve lo que
    /// tardaron la copia y el envío.
    fn start(
        width: usize,
        height: usize,
        mut out: impl FnMut(&[u32], (usize, usize, usize, usize)) -> (f64, f64) + Send + 'static,
    ) -> Presenter {
        let shared = std::sync::Arc::new((std::sync::Mutex::new(PresentState::default()), std::sync::Condvar::new()));
        let state = shared.clone();
        std::thread::Builder::new()
            .name("pantalla".into())
            .spawn(move || {
                let mut shown: Option<Frame> = None;
                let mut motor: Option<gpu::Motor> = None;
                let mut guard = state.0.lock().unwrap();
                loop {
                    let Some(frame) = guard.next.take() else {
                        if let Some(ask) = guard.grab.take() {
                            drop(guard);
                            let _ = ask.send(motor.as_mut().and_then(|m| m.grab().ok()));
                            guard = state.0.lock().unwrap();
                            continue;
                        }
                        guard = state.1.wait(guard).unwrap();
                        continue;
                    };
                    guard.busy = true;
                    drop(guard);
                    state.1.notify_all();
                    if let Some(new) = gpu::take() { motor = Some(new); shown = None; }
                    let done = if let Some(m) = &mut motor {
                        if shown.as_ref().is_some_and(|old| same_frame(old, &frame)) {
                            None
                        } else {
                            // Lo que pintó la CPU (avisos, arranque) va como una imagen.
                            let wrapped;
                            let scene = match frame.scene() {
                                Some(scene) => scene,
                                None => { wrapped = asteroid_vm::record::Scene::of(&frame); &wrapped }
                            };
                            match m.show(scene) {
                                Ok(times) => Some(times),
                                Err(e) => {
                                    if let Some(m) = motor.take() { m.retire(&e); }
                                    Some(out(&frame.argb(), (0, 0, width, height)))
                                }
                            }
                        }
                    } else {
                        let new = frame.argb();
                        let rect = match &shown {
                            Some(old) if old.scene().is_none() => dirty_rect(&old.pixels, &new, width, height),
                            _ => Some((0, 0, width, height)),
                        };
                        rect.map(|rect| out(&new, rect))
                    };
                    shown = Some(frame);
                    if let Some(ask) = state.0.lock().unwrap().grab.take() {
                        let _ = ask.send(motor.as_mut().and_then(|m| m.grab().ok()));
                    }
                    guard = state.0.lock().unwrap();
                    guard.busy = false;
                    match done {
                        Some((blit, commit)) => {
                            guard.stats.frames += 1;
                            guard.stats.blit_ms += blit;
                            guard.stats.commit_ms += commit;
                        }
                        None => guard.stats.identical += 1,
                    }
                    state.1.notify_all();
                }
            })
            .expect("hilo de pantalla");
        Presenter { width, height, shared }
    }

    /// Encola un fotograma. Espera si aún hay otro sin recoger, para no
    /// dibujar más deprisa de lo que admite el panel.
    fn show(&self, frame: Frame) {
        let mut guard = self.shared.0.lock().unwrap();
        if guard.next.is_some() {
            drop(guard);
            asteroid_vm::unlocked(|| {
                let guard = self.shared.0.lock().unwrap();
                drop(self.shared.1.wait_while(guard, |s| s.next.is_some()).unwrap());
            });
            guard = self.shared.0.lock().unwrap();
        }
        guard.last = Some(frame.clone());
        guard.next = Some(frame);
        self.shared.1.notify_all();
    }

    /// Encola y espera a que esté en el panel.
    fn show_now(&self, pixels: Vec<u32>) {
        self.show(std::sync::Arc::new(asteroid_vm::gui::Framebuffer { width: self.width, height: self.height, pixels, rec: None }));
        self.flush();
    }

    fn flush(&self) {
        let guard = self.shared.0.lock().unwrap();
        drop(self.shared.1.wait_while(guard, |s| s.next.is_some() || s.busy).unwrap());
    }

    /// Lo último que se mandó a la pantalla.
    fn last(&self) -> Option<Frame> {
        self.shared.0.lock().unwrap().last.clone()
    }

    /// La pantalla como está: leída de la GPU si es ella la que dibuja.
    fn capture(&self) -> Vec<u32> {
        let Some(frame) = self.last() else { return vec![0xff00_0000; self.width * self.height] };
        if gpu::ready() {
            let (tx, rx) = std::sync::mpsc::channel();
            self.shared.0.lock().unwrap().grab = Some(tx);
            self.shared.1.notify_all();
            if let Ok(Some(px)) = rx.recv_timeout(Duration::from_secs(5)) { return px; }
        }
        frame.argb().into_owned()
    }

    fn take_stats(&self) -> PresentStats {
        std::mem::take(&mut self.shared.0.lock().unwrap().stats)
    }
}

fn same_frame(a: &Frame, b: &Frame) -> bool {
    match (a.scene(), b.scene()) {
        (Some(x), Some(y)) => x == y,
        (None, None) => a.pixels == b.pixels,
        _ => false,
    }
}

/// Dirty-rect entre dos frames nativos (w x h); None si idénticos.
/// Comparación por filas (memcmp) y solo escanea píxeles en las
/// filas que difieren.
fn dirty_rect(
    prev: &[u32],
    cur: &[u32],
    w: usize,
    h: usize,
) -> Option<(usize, usize, usize, usize)> {
    if prev.len() != cur.len() || cur.len() < w * h {
        return Some((0, 0, w, h));
    }
    // Entre núcleos: casi siempre es comparar mucho para encontrar poco.
    let bands = asteroid_vm::pool::cores().min(h / 64).max(1);
    let step = h.div_ceil(bands);
    let found = std::sync::Mutex::new(None);
    asteroid_vm::pool::run(bands, &|n| {
        if let Some(part) = dirty_rows(prev, cur, w, n * step..((n + 1) * step).min(h)) {
            let mut found = found.lock().unwrap();
            *found = Some(found.map_or(part, |f| join(f, part)));
        }
    });
    found.into_inner().unwrap()
}

fn dirty_rows(prev: &[u32], cur: &[u32], w: usize, rows: std::ops::Range<usize>) -> Option<Rect> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, rows.end, 0usize, 0usize);
    for y in rows {
        let r = y * w;
        let (a, b) = (&prev[r..r + w], &cur[r..r + w]);
        if a == b {
            continue;
        }
        y0 = y0.min(y);
        y1 = y1.max(y + 1);
        // Primer/último píxel distinto de la fila, de 2 en 2.
        let first = a.iter().zip(b).position(|(p, c)| p != c).unwrap_or(0);
        let last = a.iter().zip(b).rposition(|(p, c)| p != c).unwrap_or(w - 1);
        x0 = x0.min(first);
        x1 = x1.max(last + 1);
    }
    if y1 == 0 {
        None
    } else {
        Some((x0, y0, x1, y1))
    }
}

// ---- Táctil evdev ----

// struct input_event del kernel: timeval + type/code/value.
// En arm64 (M11) timeval son 16 bytes -> evento de 24. En
// armv7 (S3 mini golden, kernel 3.0) timeval son 8 bytes ->
// evento de 16. Usar i64 en golden desalineaba TODO evento:
// tacto, teclas y power se parseaban como basura (v2.4 foto:
// interfaz pintada pero sin respuesta alguna).
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct InputEvent {
    sec: isize,
    usec: isize,
    type_: u16,
    code: u16,
    value: i32,
}

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const BTN_TOUCH: u16 = 0x14a;
const KEY_BACK: u16 = 158;
const KEY_MENU: u16 = 139;
const KEY_HOME: u16 = 172;
const KEY_POWER: u16 = 116;
const MAX_SLOTS: usize = 10;

/// Mapea un eje evdev [min, max] a píxeles [0, size-1] con
/// redondeo. En el M11 el rango es 0..719 / 0..1559 para un
/// panel 720x1560: identidad exacta, tacto 1:1.
fn map_axis(value: i32, min: i32, max: i32, size: usize) -> f32 {
    if max <= min || size == 0 {
        return value as f32;
    }
    let v = value.clamp(min, max);
    ((v - min) as f32 * (size - 1) as f32 / (max - min) as f32).round()
}

#[derive(Clone, Copy, Default)]
struct Slot {
    tracking_id: i32, // -1 = libre
    x: i32,
    y: i32,
    /// Down/up pendiente de publicar en el SYN_REPORT: el
    /// paquete evdev trae TRACKING_ID antes que la posición, y
    /// publicar al instante daba la coordenada anterior (el
    /// clic caía donde estaba el dedo antes, no donde tocó).
    pending: i32, // 0 nada, 1 down, 2 up
}

struct Touch {
    files: Vec<File>,
    slots: [Slot; MAX_SLOTS],
    cur_slot: usize,
    /// Slot del dedo principal (el primero que bajó); los demás
    /// se siguen sin corromper su posición.
    primary: Option<usize>,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
    has_mt: bool,
    // Reserva sin multitouch (BTN_TOUCH + ABS_X/Y).
    single_x: i32,
    single_y: i32,
    single_down: bool,
    single_pending: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct InputAbsinfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

fn eviocgabs(code: u16) -> i32 {
    // _IOR('E', 0x40 + code, struct input_absinfo)
    (0x8000_0000u32
        | ((std::mem::size_of::<InputAbsinfo>() as u32) << 16)
        | (0x45 << 8)
        | (0x40 + code as u32)) as i32
}

/// EVIOCGBIT(ev, len): bitmap de códigos que soporta el
/// dispositivo. Sirve para quedarse solo con el táctil y las
/// teclas, y no sondear 16 event* en cada vuelta del bucle.
fn eviocgbit(ev: u16, len: usize) -> i32 {
    (0x8000_0000u32 | ((len as u32) << 16) | (0x45 << 8) | (0x20 + ev as u32)) as i32
}

fn has_code(fd: i32, ev: u16, code: u16) -> bool {
    let mut bits = [0u8; 96];
    let rc = unsafe { libc::ioctl(fd, eviocgbit(ev, bits.len()) as _, bits.as_mut_ptr()) };
    rc >= 0 && bits[(code / 8) as usize] & (1 << (code % 8)) != 0
}

/// Eventos táctiles ya mapeados a píxeles del panel.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TouchEvent {
    Down(f32, f32),
    Move(f32, f32),
    Up(f32, f32),
    /// El dedo principal se levantó y otro sigue: nuevo origen,
    /// sin clic ni salto de scroll.
    PrimarySwitch(f32, f32),
    Back,
    Home,
    Menu,
    /// Botón físico de encendido (KEY_POWER, v21): bloquea /
    /// despierta. Vive en otro evdev (gpio-keys/pmic), no en el
    /// táctil: sin incluirlo en el filtro de apertura el init
    /// ni siquiera abría ese dispositivo.
    Power,
    /// Power pulsado / soltado (v34): pulsación corta = Power de
    /// siempre (bloqueo), mantener 0,7 s = menú de apagado.
    PowerDown,
    PowerUp,
}

impl Touch {
    fn open() -> Touch {
        let mut files = Vec::new();
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (0, 719, 0, 1559);
        let mut has_mt = false;
        for i in 0..16 {
            let path = format!("/dev/input/event{i}");
            let Ok(f) = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&path)
            else {
                continue;
            };
            let fd = f.as_raw_fd();
            let mt =
                has_code(fd, EV_ABS, ABS_MT_POSITION_X) && has_code(fd, EV_ABS, ABS_MT_POSITION_Y);
            let keys = has_code(fd, EV_KEY, KEY_BACK)
                || has_code(fd, EV_KEY, KEY_HOME)
                || has_code(fd, EV_KEY, KEY_MENU)
                || has_code(fd, EV_KEY, KEY_POWER)
                || has_code(fd, EV_KEY, BTN_TOUCH);
            if !mt && !keys {
                continue;
            }
            if mt {
                let mut info = InputAbsinfo::default();
                if unsafe { libc::ioctl(fd, eviocgabs(ABS_MT_POSITION_X) as _, &mut info) } == 0
                    && info.maximum > info.minimum
                {
                    min_x = info.minimum;
                    max_x = info.maximum;
                }
                let mut info_y = InputAbsinfo::default();
                if unsafe { libc::ioctl(fd, eviocgabs(ABS_MT_POSITION_Y) as _, &mut info_y) } == 0
                    && info_y.maximum > info_y.minimum
                {
                    min_y = info_y.minimum;
                    max_y = info_y.maximum;
                }
                has_mt = true;
                log(&format!(
                    "táctil evdev {path}: rango x {min_x}..{max_x} y {min_y}..{max_y}"
                ));
            } else {
                log(&format!("teclas evdev {path}"));
            }
            files.push(f);
        }
        if files.is_empty() {
            log("sin dispositivos evdev: el sistema pinta pero no recibe tacto");
        }
        Touch {
            files,
            slots: [Slot {
                tracking_id: -1,
                ..Slot::default()
            }; MAX_SLOTS],
            cur_slot: 0,
            primary: None,
            min_x,
            max_x,
            min_y,
            max_y,
            has_mt,
            single_x: 0,
            single_y: 0,
            single_down: false,
            single_pending: 0,
        }
    }

    /// Duerme en poll() hasta que haya entrada o pase el
    /// timeout: el dedo despierta el bucle al instante, sin el
    /// sleep fijo de 16 ms que añadía latencia a cada toque.
    fn wait(&self, timeout_ms: i32) {
        if self.files.is_empty() {
            std::thread::sleep(Duration::from_millis(timeout_ms.max(0) as u64));
            return;
        }
        let mut pfds: Vec<libc::pollfd> = self
            .files
            .iter()
            .map(|f| libc::pollfd {
                fd: f.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();
        unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as _, timeout_ms) };
    }

    fn sx(&self, x: i32, fb_w: usize) -> f32 {
        map_axis(x, self.min_x, self.max_x, fb_w)
    }
    fn sy(&self, y: i32, fb_h: usize) -> f32 {
        map_axis(y, self.min_y, self.max_y, fb_h)
    }

    /// Publica downs/ups/moves pendientes al cerrar el paquete
    /// SYN, ya con la posición final del paquete.
    fn flush(&mut self, fb_w: usize, fb_h: usize, out: &mut Vec<TouchEvent>) {
        for idx in 0..MAX_SLOTS {
            let slot = self.slots[idx];
            if slot.pending == 1 {
                self.slots[idx].pending = 0;
                if self.primary.is_none() {
                    self.primary = Some(idx);
                    out.push(TouchEvent::Down(
                        self.sx(slot.x, fb_w),
                        self.sy(slot.y, fb_h),
                    ));
                }
            } else if slot.pending == 2 {
                self.slots[idx].pending = 0;
                if self.primary == Some(idx) {
                    out.push(TouchEvent::Up(self.sx(slot.x, fb_w), self.sy(slot.y, fb_h)));
                    // Promover otro dedo que siga apoyado.
                    self.primary = (0..MAX_SLOTS).find(|&i| self.slots[i].tracking_id >= 0);
                    if let Some(p) = self.primary {
                        let s = self.slots[p];
                        out.push(TouchEvent::PrimarySwitch(
                            self.sx(s.x, fb_w),
                            self.sy(s.y, fb_h),
                        ));
                    }
                }
            }
        }
        if let Some(p) = self.primary {
            let s = self.slots[p];
            if s.tracking_id >= 0 && s.pending == 0 {
                out.push(TouchEvent::Move(self.sx(s.x, fb_w), self.sy(s.y, fb_h)));
            }
        }
        if self.primary.is_none() && self.single_pending != 0 {
            let (x, y) = (self.sx(self.single_x, fb_w), self.sy(self.single_y, fb_h));
            out.push(if self.single_pending == 1 {
                TouchEvent::Down(x, y)
            } else {
                TouchEvent::Up(x, y)
            });
            self.single_pending = 0;
        } else if self.primary.is_none() && self.single_down {
            out.push(TouchEvent::Move(
                self.sx(self.single_x, fb_w),
                self.sy(self.single_y, fb_h),
            ));
        }
    }

    /// Drena todos los evdev sin bloquear y devuelve los eventos
    /// del paquete completo, en orden.
    fn poll(&mut self, fb_w: usize, fb_h: usize) -> Vec<TouchEvent> {
        let mut out = Vec::new();
        let mut buf = [0u8; std::mem::size_of::<InputEvent>() * 64];
        // Índices para no pelear con el borrow de self.files.
        for fi in 0..self.files.len() {
            loop {
                let read = self.files[fi].read(&mut buf);
                let n = match read {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let count = n / std::mem::size_of::<InputEvent>();
                for i in 0..count {
                    let ev: InputEvent = unsafe {
                        std::ptr::read_unaligned(
                            buf.as_ptr().add(i * std::mem::size_of::<InputEvent>())
                                as *const InputEvent,
                        )
                    };
                    match (ev.type_, ev.code) {
                        (EV_ABS, ABS_MT_SLOT) => {
                            if (0..MAX_SLOTS as i32).contains(&ev.value) {
                                self.cur_slot = ev.value as usize;
                            }
                        }
                        (EV_ABS, ABS_MT_POSITION_X) => { self.slots[self.cur_slot].x = ev.value; self.single_x = ev.value; }
                        (EV_ABS, ABS_MT_POSITION_Y) => { self.slots[self.cur_slot].y = ev.value; self.single_y = ev.value; }
                        (EV_ABS, ABS_MT_TRACKING_ID) => {
                            let slot = &mut self.slots[self.cur_slot];
                            if ev.value >= 0 && slot.tracking_id < 0 {
                                slot.tracking_id = ev.value;
                                slot.pending = 1;
                            } else if ev.value < 0 && slot.tracking_id >= 0 {
                                slot.tracking_id = -1;
                                slot.pending = 2;
                            }
                        }
                        (EV_ABS, ABS_X) => self.single_x = ev.value,
                        (EV_ABS, ABS_Y) => self.single_y = ev.value,
                        (EV_KEY, BTN_TOUCH) => {
                            if ev.value == 1 && !self.single_down {
                                self.single_down = true;
                                self.single_pending = 1;
                            } else if ev.value == 0 && self.single_down {
                                self.single_down = false;
                                self.single_pending = 2;
                            }
                        }
                        (EV_KEY, KEY_BACK) if ev.value == 1 => out.push(TouchEvent::Back),
                        (EV_KEY, KEY_HOME) if ev.value == 1 => out.push(TouchEvent::Home),
                        (EV_KEY, KEY_MENU) if ev.value == 1 => out.push(TouchEvent::Menu),
                        (EV_KEY, KEY_POWER) if ev.value == 1 => out.push(TouchEvent::PowerDown),
                        (EV_KEY, KEY_POWER) if ev.value == 0 => out.push(TouchEvent::PowerUp),
                        (EV_SYN, SYN_REPORT) => self.flush(fb_w, fb_h, &mut out),
                        (EV_KEY, code) if ev.value == 1 => {
                            log(&format!("tecla evdev sin mapear code={code}"));
                        }
                        _ => {}
                    }
                }
                if n < buf.len() {
                    break;
                }
            }
        }
        // Drivers sin SYN_REPORT en el lote: publicar igual.
        self.flush(fb_w, fb_h, &mut out);
        out
    }
}


/// Fecha/hora (v2.5 S3 mini): golden arranca con RTC en 2012
/// si la pila interna no guarda hora. Se restaura el mayor de:
/// RTC /dev/rtc0 y la ultima hora guardada en cache/SD (se
/// guarda cada minuto en el bucle). Nunca hacia atras.
fn restaurar_hora() {
    fn epoch_guardado() -> i64 {
        ["/cache/android2rust/time-epoch", "/external_sd/asteroid-time-epoch"]
            .iter()
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .filter_map(|t| t.trim().parse::<i64>().ok())
            .max()
            .unwrap_or(0)
    }
    fn epoch_rtc() -> i64 {
        #[repr(C)]
        #[derive(Default)]
        struct RtcTime { tm_sec: i32, tm_min: i32, tm_hour: i32, tm_mday: i32,
            tm_mon: i32, tm_year: i32, tm_wday: i32, tm_yday: i32, tm_isdst: i32 }
        let Ok(f) = std::fs::File::open("/dev/rtc0") else { return 0 };
        let mut t = RtcTime::default();
        // RTC_RD_TIME = _IOR('p', 0x09, struct rtc_time)
        let req = (0x8000_0000u32 | ((std::mem::size_of::<RtcTime>() as u32) << 16)
            | (0x70 << 8) | 0x09) as libc::c_ulong;
        if unsafe { libc::ioctl(f.as_raw_fd(), req as _, &mut t) } != 0 { return 0; }
        // dias desde epoch (algoritmo civil, sin libc mktime/TZ)
        let (y, m, d) = (t.tm_year as i64 + 1900, t.tm_mon as i64 + 1, t.tm_mday as i64);
        let yy = if m <= 2 { y - 1 } else { y };
        let era = yy.div_euclid(400);
        let yoe = yy - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let dias = era * 146097 + doe - 719468;
        dias * 86400 + t.tm_hour as i64 * 3600 + t.tm_min as i64 * 60 + t.tm_sec as i64
    }
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let candidato = epoch_rtc().max(epoch_guardado());
    // Solo si es claramente posterior (RTC 2012 no gana a nada
    // guardado) y no es un valor corrupto futuro lejano.
    if candidato > ahora + 60 && candidato < 4_102_444_800 {
        let tv = libc::timeval { tv_sec: candidato as _, tv_usec: 0 };
        let rc = unsafe { libc::settimeofday(&tv, std::ptr::null()) };
        log(&format!("hora restaurada a epoch {candidato} (antes {ahora}) rc={rc}"));
    } else {
        log(&format!("hora sin restaurar: sistema {ahora} candidato {candidato}"));
    }
}

fn guardar_hora() {
    if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        let _ = std::fs::write("/cache/android2rust/time-epoch", format!("{}\n", d.as_secs()));
    }
}

// ---- Arranque del sistema (Launcher Éclair 2.0 + corpus) ----
// ---- Arranque del sistema (launcher + corpus) ----

/// Metadatos del paquete (etiqueta, icono, activities): basta
/// para escritorio/cajón/favoritos y no parsea el DEX.
fn install_metadata(vm: &mut Vm, apk: &Apk) {
    let label = apk
        .manifest
        .application_label
        .clone()
        .and_then(|label| {
            label
                .strip_prefix("@0x")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .and_then(|id| apk.resolve_string(id))
                .or(Some(label))
        })
        .unwrap_or_else(|| apk.manifest.package.clone());
    vm.install_package_with_display_icon(InstalledPackage {
        package: apk.manifest.id().to_string(),
        label: label + asteroid_vm::spaces::label_mark(apk.manifest.id()),
        icon: apk.icon_image_for_density(vm.density()),
        launcher_activity: apk
            .manifest
            .launcher_activity()
            .map(|a| apk.manifest.qualified(a)),
        home_activity: apk
            .manifest
            .home_activity()
            .map(|a| apk.manifest.qualified(a)),
        widget_providers: apk.widget_providers(),
        min_sdk: apk.manifest.min_sdk,
        target_sdk: apk.manifest.target_sdk,
    });
    asteroid_apk::install::register_label(vm, apk);
}

/// Runtime completo (DEX cargado en la VM), igual que apk-run
/// en host: sin esto, ensure_application no conoce la clase
/// Application del
    // manifiesto y crea una android.app.Application genérica.
    // Launcher.onCreate hace cast a LauncherApplication y muere
    // con ClassCastException (visto en el M11 con v10).
fn register_runtime(vm: &mut Vm, apk: &Apk, path: &Path) {
    asteroid_apk::install::register_label(vm, apk);
    let m = &apk.manifest;
    // La app lee sus propios archivos y librerías nativas de su APK.
    vm.set_package_apk(m.id(), path.to_path_buf());
    let mut meta: Vec<(String, String, asteroid_vm::MetaValue)> =
        m.application_meta.iter().map(|(n, v)| (String::new(), n.clone(), v.clone())).collect();
    for c in m.activities.iter().chain(&m.services).chain(&m.receivers) {
        let q = m.qualified(c);
        meta.extend(c.meta_values.iter().map(|(n, v)| (q.clone(), n.clone(), v.clone())));
    }
    vm.set_component_meta(m.id(), meta);
    asteroid_apk::install::register_runtime(vm, apk);
    vm.launch_waiting();
}

/// Arranque interactivo (v31): el Launcher arranca ya; el resto
/// de apps solo instala metadatos (sin parsear DEX) y su parseo
/// completo va en un hilo de fondo (otros núcleos del M11). El
/// bucle principal registra un runtime por vuelta, entre
/// frames, así el escritorio responde desde el primer frame en
/// vez de tras parsear las 15 apps en el hilo principal (~40 s
/// sin poder tocar, según Raúl).
fn boot(
    display_w: usize,
    display_h: usize,
) -> Result<(Vm, std::sync::mpsc::Receiver<(Apk, PathBuf)>, usize), String> {
    asteroid_apk::set_code_cache(PathBuf::from(DATA_DIR).join("system/codigo"));
    let apps_dir = PathBuf::from(SYSTEM_DIR).join("apps");
    let launcher_path = ota::apps(&apps_dir).into_iter().find(|p| apk_name(p) == "launcher.apk").unwrap_or_else(|| apps_dir.join("launcher.apk"));
    let apk = Apk::open_path(&launcher_path).map_err(|e| {
        format!("abriendo {}: {e}. El paquete del sistema debe estar en {SYSTEM_DIR}/apps/", launcher_path.display())
    })?;
    let activity = apk
        .manifest
        .entry_activity()
        .ok_or("launcher sin activity de entrada")?;
    let qualified = apk.manifest.qualified(activity);
    let descriptor = format!("L{};", qualified.replace('.', "/"));
    let app_descriptor = apk
        .manifest
        .qualified_application()
        .map(|q| format!("L{};", q.replace('.', "/")))
        .unwrap_or_else(|| "Landroid/app/Application;".to_string());
    let package = apk.manifest.package.clone();
    let resources = ApkResources::from_apk(&apk);
    let density = density_for_width(display_w);
    let icon = apk.icon_image_for_density(density);
    let launcher_activity = apk
        .manifest
        .launcher_activity()
        .map(|a| apk.manifest.qualified(a));
    let home_activity = apk
        .manifest
        .home_activity()
        .map(|a| apk.manifest.qualified(a));
    let widget_providers = apk.widget_providers();
    let (min_sdk, target_sdk) = (apk.manifest.min_sdk, apk.manifest.target_sdk);
    let mut vm = Vm::new(apk.dex);
    vm.enable_camera();
    // Pantalla completa nativa ANTES de instalar/arrancar apps:
    // DisplayMetrics/dimens/inflación con la densidad real
    // (M11 720x1560 @2.0). Sin esto la UI saldría diminuta.
    vm.set_display(display_w as i32, display_h as i32, density);
    // Recursos por tamaño de pantalla (values-h600dp, layout-sw360dp).
    asteroid_apk::res::set_screen_dp(
        (display_w as f32 / density) as u16,
        (display_h as f32 / density) as u16,
    );
    log(&format!(
        "display nativo {display_w}x{display_h} densidad {density} ({}dpi, {}x{}dp lógicos)",
        (density * 160.0).round() as i32,
        (display_w as f32 / density).round() as i32,
        (display_h as f32 / density).round() as i32
    ));
    // El launcher corre con su versión de Android desde la primera clase.
    let profile = asteroid_vm::ApiProfile::for_app(min_sdk, target_sdk);
    if profile != asteroid_vm::ApiProfile::Android2 {
        log(&vm.switch_api_profile(profile));
    }
    vm.set_package_name(&package);
    vm.set_data_dir(PathBuf::from(DATA_DIR));
    vm.set_storage_dir(PathBuf::from(SYSTEM_DIR).join("storage"));
    vm.install_package_with_display_icon(InstalledPackage {
        package: package.clone(),
        label: "Inicio".to_string(),
        icon,
        launcher_activity,
        home_activity,
        widget_providers,
        min_sdk,
        target_sdk,
    });
    // Runtime del Launcher con su Application del manifiesto
    // (com.android.launcher.LauncherApplication), igual que
    // apk-run: dex None porque ya es el DEX 0 de la VM.
    {
        let activities: Vec<PackageActivity> = apk
            .manifest
            .activities
            .iter()
            .map(|a| PackageActivity {
                descriptor: format!("L{};", apk.manifest.qualified(a).replace('.', "/")),
                actions: a.intent_actions.clone(),
                categories: a.intent_categories.clone(),
                mime_types: a.intent_mime_types.clone(),
            })
            .collect();
        let services: Vec<PackageActivity> = apk
            .manifest
            .services
            .iter()
            .map(|a| PackageActivity {
                descriptor: format!("L{};", apk.manifest.qualified(a).replace('.', "/")),
                actions: a.intent_actions.clone(),
                categories: a.intent_categories.clone(),
                mime_types: a.intent_mime_types.clone(),
            })
            .collect();
        vm.register_package_runtime_services(
            &package,
            Vec::new(),
            &app_descriptor,
            activities,
            services,
            None,
        );
    }
    let mut pending_paths: Vec<PathBuf> = Vec::new();
    {
        for path in ota::apps(&apps_dir) {
            if path != launcher_path {
                match Apk::open_metadata_path(&path)
                {
                    Ok(mut other) => {
                        asteroid_apk::install::enter_space(&vm, &mut other, &path);
                        log(&format!(
                            "metadatos instalados: {} ({})",
                            other.manifest.id(),
                            apk_name(&path)
                        ));
                        install_metadata(&mut vm, &other);
                        pending_paths.push(path);
                    }
                    Err(e) => log(&format!("no se pudo instalar {}: {e}", path.display())),
                }
            }
        }
    }
    // v48: apps extra fuera del núcleo en cache (WhatsApp en la
    // NAND interna). Si userdata monta legible, se instalan
    // igual que las del núcleo; si va cifrado, no aparecen y el
    // log de discover_storage dice qué se vio en /data.
    {
        let mut seen: Vec<String> = pending_paths
            .iter()
            .map(|p| apk_name(p))
            .collect();
        seen.push("launcher.apk".to_string());
        for extra_dir in [
            "/data/media/0/android2rust/apps",
            "/data/android2rust/apps",
            "/external_sd/android2rust/apps",
        ] {
            for path in apks_in(Path::new(extra_dir)) {
                let name = apk_name(&path);
                if seen.contains(&name) {
                    continue;
                }
                match Apk::open_metadata_path(&path)
                {
                    Ok(mut other) => {
                        asteroid_apk::install::enter_space(&vm, &mut other, &path);
                        log(&format!(
                            "metadatos extra instalados: {} ({name} en {extra_dir})",
                            other.manifest.id()
                        ));
                        install_metadata(&mut vm, &other);
                        seen.push(name);
                        pending_paths.push(path);
                    }
                    Err(e) => log(&format!(
                        "no se pudo instalar extra {}: {e}",
                        path.display()
                    )),
                }
            }
        }
    }
    asteroid_apk::install::register_lock_screen(&mut vm);
    // Apps que instaló el usuario (instalador de paquetes, Market).
    let installer = asteroid_apk::install::HostPackageInstaller::new(PathBuf::from(DATA_DIR).join("app"));
    for path in installer.installed_apks() {
        match Apk::open_metadata_path(&path) {
            Ok(mut other) => {
                asteroid_apk::install::enter_space(&vm, &mut other, &path);
                log(&format!("app del usuario: {} ({})", other.manifest.id(), path.display()));
                install_metadata(&mut vm, &other);
                pending_paths.push(path);
            }
            Err(e) => log(&format!("app del usuario {}: {e}", path.display())),
        }
    }
    vm.set_package_host(Box::new(installer));
    // Parseo completo (DEX + recursos) fuera del hilo principal.
    let pending_total = pending_paths.len();
    let (tx, rx) = std::sync::mpsc::channel::<(Apk, PathBuf)>();
    std::thread::spawn(move || {
        for path in pending_paths {
            match Apk::open_path(&path) {
                Ok(apk) => {
                    if tx.send((apk, path)).is_err() {
                        return;
                    }
                }
                Err(e) => log(&format!("parseo en fondo falló {}: {e}", path.display())),
            }
        }
    });
    vm.set_resource_provider(Box::new(resources));
    vm.set_status_bar(true);
    // Barra de navegación blanca inferior (v19, componente
    // SystemUI de la VM, no un APK de sistema: el port no tiene
    // proceso SystemUI). Atrás/inicio/recientes funcionales; las
    // apps se dibujan encima, la barra reserva su altura.
    vm.set_nav_bar(true);
    vm.set_window_title("");
    let describe = |vm: &Vm, e: &asteroid_vm::VmError| match e {
        asteroid_vm::VmError::UncaughtException(h) => {
            format!("excepción no capturada {}", vm.describe_exception(*h))
        }
        other => format!("{other:?}"),
    };
    let app = vm
        .alloc_object(&app_descriptor)
        .map_err(|e| describe(&vm, &e))?;
    vm.call_instance(app, "<init>", "()V", &[app])
        .map_err(|e| describe(&vm, &e))?;
    vm.call_instance(
        app,
        "attachBaseContext",
        "(Landroid/content/Context;)V",
        &[app, app],
    )
    .map_err(|e| describe(&vm, &e))?;
    // Registrar ESTA Application (la subclase del manifiesto)
    // antes de onCreate: getApplication() debe devolverla, no
    // crear una genérica. Sin esto, Launcher.onCreate muere con
    // ClassCastException Application -> LauncherApplication.
    vm.set_application_handle(&package, app);
    log(&format!(
        "Application {app_descriptor} de {package} instanciada"
    ));
    vm.call_instance(app, "onCreate", "()V", &[app])
        .map_err(|e| describe(&vm, &e))?;
    let act = vm
        .alloc_object(&descriptor)
        .map_err(|e| describe(&vm, &e))?;
    vm.call_instance(act, "<init>", "()V", &[act])
        .map_err(|e| describe(&vm, &e))?;
    vm.push_root_activity(act, &package, &descriptor);
    vm.call_instance(
        act,
        "attachBaseContext",
        "(Landroid/content/Context;)V",
        &[act, app],
    )
    .map_err(|e| describe(&vm, &e))?;
    // Launch intent MAIN/LAUNCHER con componente, igual que
    // apk-run en host: el init no lo ponía y getIntent() en la
    // raíz difería entre host y dispositivo.
    {
        let intent = vm
            .alloc_object("Landroid/content/Intent;")
            .map_err(|e| describe(&vm, &e))?;
        let action = vm.alloc_string("android.intent.action.MAIN");
        let _ = vm.call_instance(
            intent,
            "<init>",
            "(Ljava/lang/String;)V",
            &[intent, action],
        );
        let cat = vm.alloc_string("android.intent.category.LAUNCHER");
        let _ = vm.call_instance(
            intent,
            "addCategory",
            "(Ljava/lang/String;)Landroid/content/Intent;",
            &[intent, cat],
        );
        let pkg_h = vm.alloc_string(&package);
        let cls_h = vm.alloc_string(&qualified);
        let comp = vm
            .alloc_object("Landroid/content/ComponentName;")
            .map_err(|e| describe(&vm, &e))?;
        let _ = vm.call_instance(
            comp,
            "<init>",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[comp, pkg_h, cls_h],
        );
        let _ = vm.call_instance(
            intent,
            "setComponent",
            "(Landroid/content/ComponentName;)Landroid/content/Intent;",
            &[intent, comp],
        );
        let _ = vm.call_instance(
            act,
            "setIntent",
            "(Landroid/content/Intent;)V",
            &[act, intent],
        );
    }
    let bundle = vm
        .alloc_object("Landroid/os/Bundle;")
        .map_err(|e| describe(&vm, &e))?;
    vm.call_instance(bundle, "<init>", "()V", &[bundle])
        .map_err(|e| describe(&vm, &e))?;
    vm.perform_activity_lifecycle(act, "onCreate", bundle)
        .map_err(|e| describe(&vm, &e))?;
    vm.perform_activity_lifecycle(act, "onStart", 0)
        .map_err(|e| describe(&vm, &e))?;
    vm.perform_activity_lifecycle(act, "onResume", 0)
        .map_err(|e| describe(&vm, &e))?;
    let _ = vm.refresh_adapters();
    log("Launcher arrancado (interactivo; runtimes en fondo)");
    Ok((vm, rx, pending_total))
}

fn error_framebuffer(msg: &str, width: usize, height: usize) -> Vec<u32> {
    use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
    // Escala tipográfica según ancho nativo (720 -> x2.25 sobre
    // el diseño 320; legible a pantalla completa, sin bandas).
    let scale = (width as f32 / 320.0).max(1.0);
    let mut px = vec![0xffff_ffffu32; width * height];
    for y in 0..((44.0 * scale) as usize).min(height) {
        px[y * width..(y + 1) * width].fill(0xffb0_0020);
    }
    let Ok(font) = FontArc::try_from_slice(include_bytes!("../../vm/assets/fonts/DroidSans.ttf"))
    else {
        return px;
    };
    let draw = |text: &str, x0: f32, y0: f32, size: f32, color: u32, px: &mut Vec<u32>| {
        let scaled = font.as_scaled(PxScale::from(size * scale));
        let mut cx = x0 * scale;
        for ch in text.chars() {
            let glyph = scaled.scaled_glyph(ch);
            let advance = scaled.h_advance(glyph.id);
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let x = (cx + bounds.min.x) as i32 + gx as i32;
                    let y = (y0 * scale + bounds.min.y) as i32 + gy as i32;
                    if x >= 0
                        && (x as usize) < width
                        && y >= 0
                        && (y as usize) < height
                        && cov > 0.3
                    {
                        px[y as usize * width + x as usize] = color;
                    }
                });
            }
            cx += advance;
        }
    };
    // Titulo segun panel: S3 mini golden 480x800, resto M11.
    let title = if width <= 480 {
        "Asteroid S3 mini: error"
    } else {
        "Android2Rust M11: error"
    };
    draw(title, 12.0, 30.0, 20.0, 0xffff_ffff, &mut px);
    // Wrap medido con la fuente real: ninguna linea pasa del
    // ancho nativo menos margenes (480 en el S3 mini), y las
    // palabras largas (clases/metodos) se parten por caracteres.
    let text_w = |text: &str, size: f32| -> f32 {
        let scaled = font.as_scaled(PxScale::from(size * scale));
        text.chars()
            .map(|ch| scaled.h_advance(scaled.scaled_glyph(ch).id))
            .sum()
    };
    let max_w = width as f32 - 24.0 * scale;
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in msg.split_whitespace() {
        let mut rest = word;
        loop {
            let cand = if cur.is_empty() {
                rest.to_string()
            } else {
                format!("{cur} {rest}")
            };
            if text_w(&cand, 15.0) <= max_w {
                cur = cand;
                break;
            }
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                continue;
            }
            // Palabra sola mas ancha que la pantalla: partirla.
            let mut cut = 1usize;
            while cut < rest.len()
                && text_w(&rest[..rest.char_indices().nth(cut).map(|(i, _)| i).unwrap_or(rest.len())], 15.0) <= max_w
            {
                cut += 1;
            }
            let byte = rest
                .char_indices()
                .nth(cut.saturating_sub(1).max(1))
                .map(|(i, _)| i)
                .unwrap_or(rest.len());
            let byte = if byte == 0 { rest.len() } else { byte };
            lines.push(rest[..byte].to_string());
            rest = &rest[byte..];
            if rest.is_empty() {
                break;
            }
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    for (i, line) in lines.iter().take(24).enumerate() {
        draw(
            line,
            12.0,
            72.0 + i as f32 * 20.0,
            15.0,
            0xff11_1111,
            &mut px,
        );
    }
    draw(
        "Log en /android2rust/init.log",
        12.0,
        height as f32 / scale - 40.0,
        15.0,
        0xff55_5555,
        &mut px,
    );
    px
}

fn reap_zombies() {
    unsafe {
        let mut status = 0;
        while libc::waitpid(-1, &mut status, libc::WNOHANG) > 0 {}
    }
}

/// Las apps de una carpeta: archivos sueltos y, si vienen en varias piezas,
/// CARPETA/base.apk con sus split_*.apk al lado.
fn apks_in(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .map(|e| e.path())
        .map(|p| if p.is_dir() { p.join("base.apk") } else { p })
        .filter(|p| p.extension().is_some_and(|e| e == "apk") && p.is_file())
        .collect();
    out.sort();
    out
}

/// Nombre con el que se distingue una app de `apks_in`.
fn apk_name(path: &Path) -> String {
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    match (name(path), path.parent()) {
        (n, Some(dir)) if n == "base.apk" => format!("{}/{n}", name(dir)),
        (n, _) => n,
    }
}

/// Zona horaria: la que tenía puesta Android (propiedad guardada en
/// /data/property); si no se puede leer o no se conoce, la peninsular.
fn set_local_time() {
    let saved = std::fs::read("/data/property/persistent_properties").ok().and_then(|data| saved_time_zone(&data));
    let zone = saved.as_deref().filter(|z| asteroid_vm::use_local_time(Some(z)));
    if zone.is_none() {
        asteroid_vm::use_local_time(Some("Europe/Madrid"));
    }
    log(&format!("zona horaria: {} (guardada por Android: {saved:?})", zone.unwrap_or("Europe/Madrid")));
}

/// El archivo es un protobuf: nombre de la propiedad, etiqueta 0x12,
/// longitud y valor.
fn saved_time_zone(data: &[u8]) -> Option<String> {
    let key = b"persist.sys.timezone";
    let at = data.windows(key.len()).position(|w| w == key)? + key.len();
    let len = *data.get(at + 1)? as usize;
    (data[at] == 0x12).then(|| String::from_utf8(data.get(at + 2..at + 2 + len)?.to_vec()).ok())?
}

fn run() {
    log("asteroid-rust init (PID 1 vivo)");
    basic_mounts();
    start_firmware_helper();
    refresh_mount_cache();
    // Directo: almacenamiento, pantalla, escritorio. Sin colores
    // ni vibraciones; el error solo se pinta si algo falla.
    let mut found_root = discover_storage();
    refresh_mount_cache();
    // Si hay una versión descargada más nueva, sigue ella.
    if found_root.as_deref() == Some("/data") { ota::relay(); }
    if std::process::id() == 1 { rescue::install(); }
    set_local_time();
    enable_zram();
    watch_memory();
    wake_display();
    let mut fb = loop {
        match Framebuffer::open() {
            Ok(fb) => break fb,
            Err(e) => {
                log_sync(&format!("ERROR framebuffer: {e}; reintento en 5 s"));
                diagnostics();
                reap_zombies();
                std::thread::sleep(Duration::from_secs(5));
                wake_display();
            }
        }
    };
    if found_root.is_none() {
        // Sin sistema: página de error y reintento de montaje,
        // sin patrón de colores parpadeando.
        loop {
            let px = error_framebuffer(
                "Sistema no encontrado en el almacenamiento interno ni en cache. Log en android2rust-init.log. Reintentando...",
                fb.width, fb.height,
            );
            fb.blit(&px);
            log_sync("sistema no encontrado; reintento en 10 s");
            for _ in 0..10 {
                reap_zombies();
                std::thread::sleep(Duration::from_secs(1));
            }
            found_root = discover_storage();
            refresh_mount_cache();
            if found_root.is_some() {
                break;
            }
        }
    }
    log(&format!(
        "sistema listo desde {}",
        found_root.as_deref().unwrap_or("?")
    ));
    marker("03-sistema-encontrado");
    run_launcher(fb);
}

/// Bootanimation de Raúl (v23, sustituye a la Froyo de v18):
/// su secuencia Blender de 60 PNG en un hilo,
/// mientras boot() registra apps y arranca el Launcher en el
/// hilo principal. Siempre se ve entera (Raúl, v54): con el
/// Launcher listo, acaba la entrada y el ciclo del aura en curso.
/// Solo se corta si el arranque falla. Hilo con su
/// propio fd/mmap del fb; al parar se hace join antes de pintar
/// el escritorio, así nunca hay dos escritores a la vez.
struct BootAnimation {
    stop: std::sync::Arc<std::sync::atomic::AtomicU8>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl BootAnimation {
    fn start(width: usize, height: usize) -> BootAnimation {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(BOOT_ANIM_RUN));
        let flag = stop.clone();
        let handle = std::thread::spawn(move || {
            if let Err(e) = boot_animation_loop(width, height, &flag) {
                log(&format!("bootanimation no disponible: {e}"));
            }
        });
        BootAnimation {
            stop,
            handle: Some(handle),
        }
    }

    /// `BOOT_ANIM_FINISH` espera al final de la animación;
    /// `BOOT_ANIM_ABORT` la corta.
    fn stop(&mut self, how: u8) {
        self.stop
            .store(how, std::sync::atomic::Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Secuencia de Raúl v45 «Wake up»: SVG SMIL renderizado a
/// 139 fotogramas PNG 648x648 (assets/bootanimation/, 2 MB): el 90 %
/// del ancho del M11, para no escalarlos. Intro de 86 fotogramas a 20 fps una vez (logo sube y
/// entra el texto «asteroid») y luego el ciclo del aura
/// (53) en bucle. Cada fotograma se decodifica bajo
/// demanda: decodificar los 139 de golpe
/// serían >100 MB en un móvil que ya carga WhatsApp.
/// Vacío si el build no encontró los PNG (ver build.rs).
const BOOT_FRAMES: &[&[u8]] = include!(concat!(env!("OUT_DIR"), "/boot_frames.rs"));
const BOOT_INTRO_FRAMES: usize = 86;
const BOOT_ANIM_RUN: u8 = 0;
const BOOT_ANIM_FINISH: u8 = 1;
const BOOT_ANIM_ABORT: u8 = 2;

/// Fotograma del instante `tick`: la entrada una vez y el aura en bucle.
fn boot_frame(tick: usize, intro: usize, total: usize) -> usize {
    if tick < intro || total <= intro { tick % total } else { intro + (tick - intro) % (total - intro) }
}

/// Primer instante, desde `tick`, en que la animación ha acabado: tras la
/// entrada y al menos un ciclo de aura, al cerrar el ciclo en curso.
fn boot_end(tick: usize, intro: usize, total: usize) -> usize {
    let (base, cycle) = if total > intro { (intro, total - intro) } else { (0, total) };
    if tick <= total { total } else { base + (tick - base).div_ceil(cycle) * cycle }
}

/// Pinta el logo a `lw`x`lh` sobre negro. Los fotogramas ya vienen a la medida
/// del panel del M11 y pasan tal cual; en otra medida se mezclan los vecinos.
fn boot_logo(img: &asteroid_vm::png::PngImage, lw: usize, lh: usize, mut put: impl FnMut(usize, usize, u32)) {
    let axis = |n: usize, out: usize, max: usize| {
        let at = ((n as f32 + 0.5) * max as f32 / out as f32 - 0.5).clamp(0.0, (max - 1) as f32);
        (at as usize, (at as usize + 1).min(max - 1), at.fract())
    };
    let same = (img.width, img.height) == (lw, lh);
    let columns: Vec<_> = (0..lw).map(|x| axis(x, lw, img.width)).collect();
    for y in 0..lh {
        let (r0, r1, v) = axis(y, lh, img.height);
        for (x, &(c0, c1, u)) in columns.iter().enumerate() {
            let at = |r: usize, c: usize| img.pixels[r * img.width + c];
            if same && at(y, x) >> 24 == 0xff {
                put(x, y, at(y, x));
                continue;
            }
            let corners = [(at(r0, c0), (1.0 - u) * (1.0 - v)), (at(r0, c1), u * (1.0 - v)), (at(r1, c0), (1.0 - u) * v), (at(r1, c1), u * v)];
            let channel = |shift: u32| {
                corners.iter().map(|(p, k)| ((p >> shift & 0xff) * (p >> 24)) as f32 / 255.0 * k).sum::<f32>().round() as u32
            };
            put(x, y, 0xff00_0000 | channel(16) << 16 | channel(8) << 8 | channel(0));
        }
    }
}

fn boot_animation_loop(
    width: usize,
    height: usize,
    stop: &std::sync::atomic::AtomicU8,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    if BOOT_FRAMES.is_empty() {
        let mut fb = Framebuffer::open()?;
        fb.blit(&vec![0xff00_0000u32; width * height]);
        log("bootanimation: init compilado sin los PNG, pantalla negra hasta el escritorio");
        return Ok(());
    }
    let first = asteroid_vm::png::decode_png(BOOT_FRAMES[0])?;
    let (fw, fh) = (first.width, first.height);
    // Logo al 90% del ancho del panel, centrado, sin deformar.
    let lw = (width * 9 / 10).max(1);
    let lh = (lw * fh / fw).max(1);
    if lw > width || lh > height {
        return Err(format!("bootanimation {lw}x{lh} no cabe en {width}x{height}"));
    }
    let (x0, y0) = ((width - lw) / 2, (height - lh) / 2);
    let mut fb = Framebuffer::open()?;
    let mut frame = vec![0xff00_0000u32; width * height];
    fb.blit(&frame);
    log(&format!(
        "bootanimation Wake up de Raúl: {} fotogramas a 20 fps (intro {} + bucle aura), logo {lw}x{lh} centrado en {width}x{height} sobre negro",
        BOOT_FRAMES.len(),
        BOOT_INTRO_FRAMES.min(BOOT_FRAMES.len())
    ));
    let start = std::time::Instant::now();
    let mut last_idx = usize::MAX;
    let mut end = None;
    loop {
        let tick = (start.elapsed().as_millis() / 50) as usize;
        let intro = BOOT_INTRO_FRAMES.min(BOOT_FRAMES.len());
        match stop.load(Ordering::Relaxed) {
            BOOT_ANIM_RUN => {}
            BOOT_ANIM_ABORT => break,
            _ => {
                if tick >= *end.get_or_insert_with(|| boot_end(tick, intro, BOOT_FRAMES.len())) {
                    log(&format!("bootanimation completa: {} fotogramas de tiempo", tick));
                    break;
                }
            }
        }
        let idx = boot_frame(tick, intro, BOOT_FRAMES.len());
        if idx != last_idx {
            last_idx = idx;
            let img = asteroid_vm::png::decode_png(BOOT_FRAMES[idx])?;
            boot_logo(&img, lw, lh, |x, y, c| frame[(y0 + y) * width + x0 + x] = c);
            fb.blit_rect(&frame, (x0, y0, x0 + lw, y0 + lh));
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    Ok(())
}

/// Puente ASTEROID por USB (v34): el móvil aparece en Ubuntu como
/// puerto serie "ASTEROID" y `asteroid-ctl` lo detecta y lo maneja.
/// Se desactiva creando `/cache/android2rust/puente-off`.
fn start_bridge() -> Option<asteroid_bridge::Bridge> {
    for off in ["/data/android2rust/puente-off", "/cache/android2rust/puente-off", "/android2rust/puente-off"] {
        if Path::new(off).exists() {
            log(&format!("puente usb desactivado por {off}"));
            return None;
        }
    }
    let serial = std::fs::read_to_string("/proc/cmdline")
        .ok()
        .and_then(|c| {
            c.split_whitespace()
                .find_map(|kv| kv.strip_prefix("androidboot.serialno=").map(str::to_string))
        })
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_else(|| "asteroid-m11".to_string());
    log(&format!("puente usb: preparando gadget ACM (serie {serial})"));
    asteroid_bridge::server::set_local_handler(Box::new(bridge_local));
    Some(asteroid_bridge::Bridge::usb_device(
        serial,
        std::sync::Arc::new(|m: &str| log(m)),
    ))
}

/// Apagar / reiniciar / reiniciar en recovery (menú de apagado y
/// `asteroid-ctl reboot`). Vuelca discos antes: el sistema vive en
/// /cache y el log también.
fn system_reboot(mode: &str) {
    trial::forgive();
    ota::closing();
    log_sync(&format!("reinicio pedido: {mode}"));
    unsafe {
        libc::sync();
        for target in ["/android2rust", "/cache"] {
            let t = cstr(target);
            libc::mount(
                std::ptr::null(),
                t.as_ptr(),
                std::ptr::null(),
                libc::MS_REMOUNT | libc::MS_RDONLY,
                std::ptr::null(),
            );
        }
        libc::sync();
        match mode {
            "off" => {
                libc::reboot(libc::LINUX_REBOOT_CMD_POWER_OFF);
            }
            "recovery" => {
                let arg = cstr("recovery");
                libc::syscall(
                    libc::SYS_reboot,
                    libc::LINUX_REBOOT_MAGIC1,
                    libc::LINUX_REBOOT_MAGIC2,
                    libc::LINUX_REBOOT_CMD_RESTART2,
                    arg.as_ptr(),
                );
            }
            _ => {
                libc::reboot(libc::LINUX_REBOOT_CMD_RESTART);
            }
        }
    }
    log_sync(&format!("reinicio {mode} falló: {}", std::io::Error::last_os_error()));
}

/// Órdenes que el hilo del puente atiende sin el bucle principal:
/// funcionan aunque una app tenga el sistema colgado.
fn bridge_local(request: &asteroid_bridge::Request) -> Option<asteroid_bridge::Response> {
    use asteroid_bridge::{Request, Response};
    match request {
        Request::MountSuper => Some(match super_camera::inspect() {
            Ok(report) => Response::text(report),
            Err(error) => Response::Err(format!("mountsuper: {error}")),
        }),
        Request::Put(name, offset, data) => Some(match bench::put(name, *offset, data) {
            Ok(t) => Response::text(t),
            Err(e) => Response::Err(format!("put: {e}")),
        }),
        Request::Run(name, seconds, args) => Some(match bench::run(name, *seconds, args) {
            Ok(t) => Response::Ok(t),
            Err(e) => Response::Err(format!("run: {e}")),
        }),
        Request::Sample(ms) => Some(Response::text(asteroid_vm::hang::sample(
            50_000,
            Duration::from_millis(*ms as u64),
        ))),
        Request::Profile(ms) => Some(Response::text(asteroid_vm::profiler::run(Duration::from_millis(*ms as u64)))),
        Request::Reboot(mode) => {
            let mode = mode.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(400));
                system_reboot(&mode);
            });
            Some(Response::text(format!("reiniciando: {}", request.to_line())))
        }
        _ => None,
    }
}

/// Pantalla de aviso mientras se apaga/reinicia.
fn power_message(fb: &Presenter, text: &str) {
    use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
    let (width, height) = (fb.width, fb.height);
    let mut px = vec![0xff00_0000u32; width * height];
    if let Ok(font) = FontArc::try_from_slice(include_bytes!("../../vm/assets/fonts/DroidSans.ttf")) {
        let scaled = font.as_scaled(PxScale::from(22.0 * (width as f32 / 320.0).max(1.0)));
        let total: f32 = text.chars().map(|c| scaled.h_advance(scaled.glyph_id(c))).sum();
        let mut cx = ((width as f32 - total) / 2.0).max(0.0);
        let baseline = height as f32 / 2.0;
        for ch in text.chars() {
            let glyph = scaled.scaled_glyph(ch);
            let advance = scaled.h_advance(glyph.id);
            if let Some(outlined) = font.outline_glyph(ab_glyph::Glyph { position: ab_glyph::point(cx, baseline), ..glyph }) {
                let b = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let x = b.min.x as i32 + gx as i32;
                    let y = b.min.y as i32 + gy as i32;
                    if x >= 0 && (x as usize) < width && y >= 0 && (y as usize) < height {
                        let v = (cov.clamp(0.0, 1.0) * 255.0) as u32;
                        px[y as usize * width + x as usize] = 0xff00_0000 | v << 16 | v << 8 | v;
                    }
                });
            }
            cx += advance;
        }
    }
    fb.show_now(px);
}

/// Log del init + del framework para `asteroid-ctl log/errors`.
fn bridge_log(vm: Option<&asteroid_vm::Vm>, n: usize, errors_only: bool) -> String {
    let keep = |l: &String| !errors_only || asteroid_bridge::vmq::is_error_line(l);
    let init: Vec<String> = ring_tail(2000).into_iter().filter(|l| keep(l)).collect();
    let mut out = String::from("== init ==\n");
    out += &init[init.len().saturating_sub(n)..].join("\n");
    if let Some(vm) = vm {
        let fw: Vec<&String> = vm.framework_log().iter().filter(|l| keep(l)).collect();
        out += "\n== framework ==\n";
        out += &fw[fw.len().saturating_sub(n)..].iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n");
    }
    out
}

/// Arranque fallido: el puente sigue contestando (log, errores,
/// captura de la página de error) para diagnosticar desde el PC.
fn serve_boot_error(bridge: &asteroid_bridge::Bridge, error: &str, px: &[u32], width: usize, height: usize) {
    use asteroid_bridge::{Request, Response};
    while let Some(inc) = bridge.try_recv() {
        let response = match &inc.request {
            Request::Hello => Response::text(format!(
                "sistema: ASTEROID asteroid-rust\ndispositivo: galaxy-m11\npantalla: {width}x{height}\nestado: ARRANQUE FALLIDO: {error}\n{}",
                asteroid_bridge::sys::proc_report()
            )),
            Request::Screenshot => Response::png(width, height, px.to_vec()),
            Request::Log(n) => Response::text(bridge_log(None, *n, false)),
            Request::Errors(n) => Response::text(bridge_log(None, *n, true)),
            Request::Perf => Response::text(asteroid_bridge::sys::proc_report()),
            _ => Response::Err(format!("sin VM: el arranque falló: {error}")),
        };
        inc.reply(response);
    }
}

/// Segundos sin que el bucle dé una vuelta antes de parar la app: abrir
/// una app grande en frío (WhatsApp) pasa de sobra de los 8 s de antes.
const ANR_SECS: u64 = 60;
const ANR_LAUNCH_SECS: u64 = 180;

/// Vigilante del bucle principal. Con la app atascada para su código y el
/// bucle vuelve al Launcher, como «La aplicación no responde» de Android.
/// El watchdog del kernel se alimenta mientras quede plazo: si ni así
/// vuelve el bucle, reinicia el móvil.
fn supervise(mut watchdog: Option<File>) -> impl Fn() {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    let heartbeat = std::sync::Arc::new(AtomicU64::new(0));
    let start = std::time::Instant::now();
    let hb = heartbeat.clone();
    let forced = std::env::var("A2R_ANR").ok().and_then(|v| v.parse::<u64>().ok());
    std::thread::spawn(move || {
        let mut anr_for = u64::MAX;
        loop {
            let last = hb.load(Relaxed);
            let stalled = start.elapsed().as_secs().saturating_sub(last);
            let limit = forced.unwrap_or(if asteroid_vm::hang::launching() { ANR_LAUNCH_SECS } else { ANR_SECS });
            if stalled >= limit && last > 0 && anr_for != last {
                anr_for = last;
                log_sync(&format!("ANR: bucle principal parado {stalled} s; parando la app"));
                asteroid_vm::hang::interrupt();
            }
            if stalled < limit + 15 {
                if let Some(wd) = watchdog.as_mut() {
                    let _ = wd.write_all(b"\0");
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    move || heartbeat.store(start.elapsed().as_secs().max(1), Relaxed)
}

/// La app atascada ya ha sido parada: vuelta al Launcher.
fn recover_anr(vm: &mut Vm) -> bool {
    if !asteroid_vm::hang::take_interrupt() {
        return false;
    }
    let fg = vm.foreground_activity().unwrap_or("-").to_string();
    log_sync(&format!("ANR: {fg} no respondía; parada y vuelta al Launcher"));
    match vm.press_home() {
        Ok(what) => log(&format!("ANR: {what}")),
        Err(e) => log(&format!("ANR: inicio bloqueado: {e:?}")),
    }
    true
}

fn run_launcher(mut fb: Framebuffer) {
    let boot_instant = std::time::Instant::now();
    let heartbeat = supervise(open_watchdog());
    marker("04-cargando-launcher");
    let mut cpu = cpu::Cpu::start(Path::new("/sys/devices/system/cpu"), &log);
    // Arrancar también merece ir a tope.
    restaurar_hora();
    let mut touch = Touch::open();
    let bridge = start_bridge();
    // Bootanimation Froyo mientras boot() termina de arrancar;
    // acaba entera y se espera (join) antes de pintar escritorio;
    // si boot() falla se corta y sale el error.
    let mut bootanim = BootAnimation::start(fb.width, fb.height);
    let boot_result = boot(fb.width, fb.height);
    bootanim.stop(if boot_result.is_ok() && !rescue::relaunched() { BOOT_ANIM_FINISH } else { BOOT_ANIM_ABORT });
    let (mut vm, pending_rx, pending_total) = match boot_result {
        Ok(triple) => triple,
        Err(e) => {
            marker("ERROR-arranque-launcher");
            log_sync(&format!("ERROR arranque: {e}"));
            diagnostics();
            let px = error_framebuffer(&e, fb.width, fb.height);
            fb.blit(&px);
            let mut wake_at = std::time::Instant::now();
            loop {
                reap_zombies();
                if let Some(bridge) = bridge.as_ref() {
                    serve_boot_error(bridge, &e, &px, fb.width, fb.height);
                }
                std::thread::sleep(Duration::from_millis(200));
                if wake_at.elapsed() >= Duration::from_secs(5) {
                    wake_at = std::time::Instant::now();
                    wake_display();
                }
            }
        }
    };
    // Hilos Java reales (v37): Thread y AsyncTask en hilos del
    // sistema con testigo, como en el PC. Sin esto doInBackground
    // corría dentro del bucle de la interfaz (Market 2 bloqueaba
    // todo 8 s al pulsar Continuar). La Vm ya no se mueve de aquí.
    vm.enable_threads();
    log("hilos Java reales activados: AsyncTask/Thread fuera del hilo de la interfaz");
    // Sonda de cámara v42: en fondo y con retraso para no competir
    // con el arranque interactivo. Solo lectura del vendor.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(5));
        camera_hal::start();
    });
    marker("06-launcher-arrancado");
    ota::start();
    // Desde aquí la pantalla es del hilo que presenta.
    unsafe impl Send for Framebuffer {}
    let fb = {
        let (width, height) = (fb.width, fb.height);
        let mut panel = fb;
        Presenter::start(width, height, move |pixels, rect| panel.blit_rect(pixels, rect))
    };
    let mut pending_registered = 0usize;
    let mut pending_apps: Vec<(Apk, PathBuf)> = Vec::new();
    let mut last_touch = std::time::Instant::now();
    // Estado del dedo principal.
    let mut press: Option<(f32, f32)> = None; // origen
    let mut nav_held = false;
    let mut edge_start: Option<(f32,f32)> = None;
    let mut nav_start = (0.0f32, 0.0f32, std::time::Instant::now());
    let mut nav_end = (0.0f32, 0.0f32);
    let mut shade_held = false; // dedo en la barra/cortina: sigue al dedo (v92)
    let mut home_held: Option<(f32, f32)> = None; // dedo sobre la barra de navegación
    let mut last: (f32, f32) = (0.0, 0.0);
    let mut scrolling = false;
    // Arrastre del tirador SlidingDrawer (v30): en el M11 el
    // init solo hacía scroll_at y nunca llamaba a drag_drawer,
    // así que el cajón solo subía de toque. Mientras esto sea
    // true el gesto es del cajón, no del scroll ni del clic.
    let (mut app_drag, mut first_scroll) = (false, false);
    let mut drawer_dragging = false;
    let mut scroll_target: (i32, i32) = (0, 0);
    // Velocidad reciente para la inercia al soltar (px/ms).
    let mut move_hist: Vec<(std::time::Instant, f32)> = Vec::new();
    let mut fling_px_frame: f32 = 0.0;
    let mut frames: u64 = 0;
    let mut diag_shown = false;
    let mut stat_start = std::time::Instant::now();
    let mut stat_drawn: u64 = 0;
    let mut stat_idle: u64 = 0;
    let mut stat_render_ms: f64 = 0.0;
    let mut stat_touches: u64 = 0;
    let mut idle_streak: u64 = 0;
    // Botón power (v21): encendido -> apagado -> bloqueo ->
    // apagado...; tocar en bloqueo desbloquea al escritorio.
    #[derive(PartialEq, Clone, Copy)]
    enum Screen { On, Off, Locked }
    let mut screen = Screen::On;
    // Umbral de arrastre: 12dp a la densidad del panel.
    let slop = 12.0 * density_for_width(fb.width);
    let status_h = 35.0 * density_for_width(fb.width); // v26 wider UI bar
    // Barra de navegación: 64dp reservados abajo (v26, más
    // ancha); un arrastre que empieza en ella no hace scroll.
    let nav_top = fb.height as f32 - 24.0 * density_for_width(fb.width);
    // Batería real (v24): primer estado antes del primer frame
    // y refresco cada 2 s en el bucle.
    let mut battery_state: Option<Option<(u8, bool)>> = None;
    let mut battery_next = std::time::Instant::now();
    // Puente ASTEROID: los toques de asteroid-ctl entran en la cola
    // con su hora y pasan por el mismo camino que un dedo real
    // (barra, cajón, scroll, bloqueo). La respuesta espera a que se
    // haya dibujado un frame después de la acción.
    enum BridgeWait {
        Input,
        Launch(String, String),
    }
    let mut injected: std::collections::VecDeque<(std::time::Instant, TouchEvent)> =
        std::collections::VecDeque::new();
    let mut waiting: Vec<(asteroid_bridge::Incoming, std::time::Instant, u64, BridgeWait)> = Vec::new();
    let mut last_pass = std::time::Instant::now();
    let mut power_down_at: Option<std::time::Instant> = None;
    log(&format!(
        "loop v{}: la GPU dibuja toda la interfaz, banco de pruebas por USB, dibujo repartido entre los núcleos, Wi-Fi con su pantalla, controladores de sonido, pantalla con doble búfer, carga de apps en calma, launcher de Android 17, Ajustes y WhatsApp 2.27.1.71 instalados, bootanimation Wake up,  codigo nativo real (enlazador ELF/bionic/JNI, WhatsApp onCreate en host), SystemUI 17, perfil moderno, renombre Asteroid + mountsuper bajo demanda, iconos a densidad nativa, Navegador y Cámara de Android 4.0 (AOSP), pantalla de bloqueo real de Android 2.2 (pestañas), multitarea al cambiar de app, hilos Java reales (AsyncTask fuera de la interfaz), firmware al instante (táctil sin esperar 60 s), dmesg/cat por USB, menú de apagado (power mantenido, recovery), ANR en 8 s en vez de reinicio, red: fallo inmediato sin conexión y DNS con plazo, muestreo de cuelgues por USB, puente USB ASTEROID (asteroid-ctl), botón menú clásico, recientes con inicio mantenido, recursos gráficos vectoriales/nine-patch, arranque interactivo, runtimes en fondo, presupuesto por frame, arrastre tirador cajón, bootanimation fondo negro, estabilidad (sin precarga, multitarea acotada), render nativo {}x{} densidad {}, poll táctil sin sleep fijo, scroll con inercia, barra navegación blanca, batería real",
        version!(),
        fb.width,
        fb.height,
        density_for_width(fb.width)
    ));
    loop {
        let loop_start = std::time::Instant::now();
        heartbeat();
        reap_zombies();
        if std::time::Instant::now() >= battery_next {
            battery_next = std::time::Instant::now() + Duration::from_secs(2);
            ota::beat();
            let now_battery = read_battery();
            let wifi_level = asteroid_vm::wifi::level();
            let signal_level = asteroid_vm::phone::state().bars();
            let state = vm.status_bar_state();
            if (state.wifi_level, state.signal_level) != (wifi_level, signal_level) {
                vm.set_status_bar_state(asteroid_vm::gui::StatusBarState { wifi_level, signal_level, ..state });
            }
            if battery_state != Some(now_battery) {
                battery_state = Some(now_battery);
                let mut state = vm.status_bar_state();
                match now_battery {
                    Some((percent, charging)) => {
                        state.battery_percent = percent;
                        state.charging = charging;
                        state.battery_unknown = false;
                        log(&format!(
                            "batería real: {percent}%{}",
                            if charging { " cargando" } else { "" }
                        ));
                    }
                    None => {
                        state.charging = false;
                        state.battery_unknown = true;
                        log("batería real: sin lectura en /sys/class/power_supply, icono unknown");
                    }
                }
                vm.set_status_bar_state(state);
            }
        }
        // ANR: la app atascada ya ha sido parada; vuelta al Launcher.
        if recover_anr(&mut vm) {
            press = None;
            scrolling = false;
            fling_px_frame = 0.0;
        }
        // Respuestas pendientes del puente cuya acción ya se dibujó.
        if !waiting.is_empty() {
            let mut i = 0;
            while i < waiting.len() {
                let ready_at = waiting[i].1;
                let consumed = injected.front().map(|(t, _)| *t > ready_at).unwrap_or(true);
                if last_pass > ready_at && consumed {
                    let (inc, _, seq, kind) = waiting.remove(i);
                    let response = match kind {
                        BridgeWait::Input => {
                            let lines: Vec<String> = ring_since(seq)
                                .into_iter()
                                .filter(|l| !l.starts_with("fps "))
                                .collect();
                            asteroid_bridge::Response::text(format!(
                                "{}primer_plano: {}{}",
                                if lines.is_empty() { String::new() } else { lines.join("\n") + "\n" },
                                vm.foreground_activity().unwrap_or("(ninguna)"),
                                match screen {
                                    Screen::On => "",
                                    Screen::Off => " (pantalla apagada)",
                                    Screen::Locked => " (pantalla bloqueada)",
                                }
                            ))
                        }
                        BridgeWait::Launch(pkg, desc) => asteroid_bridge::vmq::launch_result(&vm, &pkg, &desc),
                    };
                    inc.reply(response);
                } else {
                    i += 1;
                }
            }
        }
        // Peticiones nuevas del puente USB.
        if let Some(bridge) = bridge.as_ref() {
            use asteroid_bridge::{Key, Request, Response};
            while let Some(inc) = bridge.try_recv() {
                idle_streak = 0;
                let now = std::time::Instant::now();
                let seq = ring_seq();
                let ms = Duration::from_millis;
                match inc.request.clone() {
                    Request::Screenshot => {
                        let px = asteroid_vm::unlocked(|| fb.capture());
                        inc.reply(Response::png(fb.width, fb.height, px));
                    }
                    Request::Tap(x, y) => {
                        let (x, y) = (x as f32, y as f32);
                        injected.push_back((now, TouchEvent::Down(x, y)));
                        injected.push_back((now + ms(60), TouchEvent::Up(x, y)));
                        waiting.push((inc, now + ms(60), seq, BridgeWait::Input));
                    }
                    Request::LongPress(x, y, hold) => {
                        let (x, y) = (x as f32, y as f32);
                        injected.push_back((now, TouchEvent::Down(x, y)));
                        injected.push_back((now + ms(hold as u64), TouchEvent::Up(x, y)));
                        waiting.push((inc, now + ms(hold as u64), seq, BridgeWait::Input));
                    }
                    Request::Swipe(x1, y1, x2, y2, dur) => {
                        let steps = (dur / 16).max(1);
                        injected.push_back((now, TouchEvent::Down(x1 as f32, y1 as f32)));
                        for i in 1..=steps {
                            let f = i as f32 / steps as f32;
                            let x = x1 as f32 + (x2 - x1) as f32 * f;
                            let y = y1 as f32 + (y2 - y1) as f32 * f;
                            let at = now + ms(dur as u64 * i as u64 / steps as u64);
                            injected.push_back((at, TouchEvent::Move(x, y)));
                        }
                        let end = now + ms(dur as u64 + 1);
                        injected.push_back((end, TouchEvent::Up(x2 as f32, y2 as f32)));
                        waiting.push((inc, end, seq, BridgeWait::Input));
                    }
                    Request::Key(key) => {
                        let ev = match key {
                            Key::Back => TouchEvent::Back,
                            Key::Home => TouchEvent::Home,
                            Key::Menu => TouchEvent::Menu,
                            Key::Power => TouchEvent::Power,
                        };
                        injected.push_back((now, ev));
                        waiting.push((inc, now, seq, BridgeWait::Input));
                    }
                    Request::Text(text) => {
                        let typed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| vm.type_text(&text)));
                        match typed {
                            Ok(Ok(Some(now_text))) => log_fast(&format!("puente: texto -> {now_text:?}")),
                            Ok(Ok(None)) => log_fast("puente: texto sin campo con foco"),
                            Ok(Err(e)) => log_fast(&format!("puente: texto bloqueado: {e:?}")),
                            Err(_) => {
                                log_sync("PANIC tecleando por el puente: recuperando al Launcher");
                                let _ = vm.press_home();
                            }
                        }
                        let _ = vm.refresh_adapters();
                        waiting.push((inc, now, seq, BridgeWait::Input));
                    }
                    Request::Charging => {
                        vm.replay_charging();
                        inc.reply(Response::text("animación de carga".to_string()));
                    }
                    Request::Launch(pkg) => {
                        if screen != Screen::On {
                            inc.reply(Response::Err("pantalla apagada o bloqueada: asteroid-ctl key power y tap".into()));
                            continue;
                        }
                        log_fast(&format!("puente: abrir {pkg}"));
                        let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| vm.launch_package(&pkg)));
                        match opened {
                            Ok(Ok(desc)) => {
                                let _ = vm.refresh_adapters();
                                waiting.push((inc, std::time::Instant::now(), seq, BridgeWait::Launch(pkg, desc)));
                            }
                            Ok(Err(e)) => {
                                let why = vm.describe_error(&e);
                                log_fast(&format!("puente: abrir {pkg} bloqueado: {why}"));
                                inc.reply(Response::Err(format!("{pkg}: {why}")));
                            }
                            Err(_) => {
                                log_sync(&format!("PANIC abriendo {pkg} por el puente: recuperando al Launcher"));
                                let _ = vm.press_home();
                                inc.reply(Response::Err(format!("{pkg}: pánico al abrir; vuelta al Launcher")));
                            }
                        }
                    }
                    Request::Log(n) => inc.reply(Response::text(bridge_log(Some(&vm), n, false))),
                    Request::Errors(n) => inc.reply(Response::text(bridge_log(Some(&vm), n, true))),
                    other => {
                        let info = asteroid_bridge::vmq::HostInfo {
                            device: "galaxy-m11",
                            width: fb.width,
                            height: fb.height,
                            density: density_for_width(fb.width),
                            uptime_s: boot_instant.elapsed().as_secs(),
                            extra: format!(
                                "pantalla_estado: {}\nbateria: {}\npuente: usb\n",
                                match screen {
                                    Screen::On => "encendida",
                                    Screen::Off => "apagada",
                                    Screen::Locked => "bloqueada",
                                },
                                match battery_state {
                                    Some(Some((p, c))) => format!("{p}%{}", if c { " cargando" } else { "" }),
                                    _ => "sin lectura".into(),
                                }
                            ),
                        };
                        let response = asteroid_bridge::vmq::answer(&vm, &info, &other)
                            .unwrap_or_else(|| Response::Err(format!("no soportado: {}", other.to_line())));
                        inc.reply(response);
                    }
                }
            }
        }
        {
            static ULTIMA: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let seg = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs()).unwrap_or(0);
            if seg > ULTIMA.load(std::sync::atomic::Ordering::Relaxed) + 60 {
                ULTIMA.store(seg, std::sync::atomic::Ordering::Relaxed);
                guardar_hora();
            }
        }
        let mut events = touch.poll(fb.width, fb.height);
        {
            let now = std::time::Instant::now();
            while let Some(&(t, ev)) = injected.front() {
                if t > now {
                    break;
                }
                injected.pop_front();
                events.push(ev);
            }
        }
        // Power: corto = bloqueo de siempre; mantenido = menú.
        let events: Vec<TouchEvent> = {
            let mut out = Vec::with_capacity(events.len());
            for ev in events {
                match ev {
                    TouchEvent::PowerDown => {
                        // Mantenido también sobre la pantalla de bloqueo
                        // (en Froyo el menú de apagado sale encima).
                        if screen != Screen::Off {
                            power_down_at = Some(std::time::Instant::now());
                        } else {
                            out.push(TouchEvent::Power);
                        }
                    }
                    TouchEvent::PowerUp => {
                        if power_down_at.take().is_some() {
                            out.push(TouchEvent::Power);
                        }
                    }
                    other => out.push(other),
                }
            }
            out
        };
        if let Some(t) = power_down_at {
            if t.elapsed() >= Duration::from_millis(700) {
                power_down_at = None;
                vm.open_power_menu();
                log("power mantenido: menú de apagado");
            }
        }
        // Llamada entrante: se enciende la pantalla y sale encima de todo.
        if vm.call_tick() {
            log("llamada: pantalla abierta");
            if screen == Screen::Off {
                wake_display();
                if let Some(frame) = vm.render_gui(fb.width, fb.height) {
                    fb.show(std::sync::Arc::new(frame));
                    fb.flush();
                }
            }
            screen = Screen::Locked;
            press = None;
            last_touch = std::time::Instant::now();
        }
        // La app de bloqueo se cierra sola al acabar su animación, y también
        // se puede abrir desde el cajón de apps.
        if screen == Screen::Locked && !vm.is_locked() {
            screen = Screen::On;
            press = None;
            log("pantalla de bloqueo: desbloqueado");
        } else if screen == Screen::On && vm.is_locked() {
            screen = Screen::Locked;
            press = None;
        }
        cpu.screen(screen != Screen::Off);
        vm.screen_lit(screen != Screen::Off);
        if events.iter().any(|e| matches!(e, TouchEvent::Down(..))) { vm.dismiss_charging(); }
        if !events.is_empty() { last_touch = std::time::Instant::now(); }
        for ev in events {
            stat_touches += 1;
            idle_streak = 0;
            // Power / bloqueo antes que el tacto normal: con la
            // pantalla apagada o bloqueada ningún toque llega a
            // las apps.
            match (screen, ev) {
                (_, TouchEvent::Power) => {
                    if drawer_dragging {
                        if let Some((px, py)) = press {
                            let _ = vm.drag_drawer(px as i32, py as i32, last.1 as i32, true);
                        }
                        drawer_dragging = false;
                    }
                    press = None;
                    scrolling = false;
                    fling_px_frame = 0.0;
                    match screen {
                        Screen::On | Screen::Locked => {
                            fb.show_now(vec![0xff00_0000u32; fb.width * fb.height]);
                            sleep_display();
                            screen = Screen::Off;
                            // Se abre ya, a oscuras: al encender está lista.
                            vm.lock_screen();
                            log("power: pantalla bloqueada y apagada");
                        }
                        Screen::Off => {
                            wake_display();
                            // Ya estaba abierta: solo falta pintarla.
                            vm.lock_screen();
                            if let Some(frame) = vm.render_gui(fb.width, fb.height) {
                                fb.show(std::sync::Arc::new(frame));
                                fb.flush();
                            }
                            screen = Screen::Locked;
                            log("power: pantalla de bloqueo");
                        }
                    }
                    continue;
                }
                (Screen::Off, _) => continue,
                // Menú de apagado abierto encima del bloqueo: sus
                // toques y Atrás van al menú.
                (Screen::Locked, TouchEvent::Up(x, y)) if vm.power_menu_open() => {
                    if let Ok(Some(what)) = vm.click_at(x as i32, y as i32) {
                        log(&format!("bloqueo: {what}"));
                    }
                    continue;
                }
                (Screen::Locked, TouchEvent::Back) if vm.power_menu_open() => {
                    vm.close_power_menu();
                    continue;
                }
                (Screen::Locked, _) if vm.power_menu_open() => continue,
                (Screen::Locked, TouchEvent::Down(x, y) | TouchEvent::Move(x, y) | TouchEvent::Up(x, y)) => {
                    let phase = match ev {
                        TouchEvent::Down(..) => 0,
                        TouchEvent::Move(..) => 1,
                        _ => 2,
                    };
                    if let Some(what) = vm.keyguard_touch(phase, x as i32, y as i32) {
                        log(&format!("pantalla de bloqueo: {what}"));
                        if !vm.is_locked() {
                            screen = Screen::On;
                            press = None;
                        }
                    }
                    continue;
                }
                (Screen::Locked, _) => continue,
                (Screen::On, _) => {}
            }
            match ev {
                TouchEvent::Down(x, y) if vm.nav_touch_down(x as i32, y as i32) => {
                    // Barra de navegación: toque al soltar; Inicio
                    // mantenido abre las apps recientes.
                    press = None;
                    nav_held = true;
                    nav_start = (x,y,std::time::Instant::now());
                    nav_end = (x,y);
                }
                TouchEvent::Up(x,y) | TouchEvent::PrimarySwitch(x,y) if nav_held => {
                    nav_held = false;
                    let (end_x,end_y)=if x==0.0 && y==0.0 {nav_end} else {(x,y)};
                    let dy=nav_start.1-end_y;
                    let action=if dy>35.0*density_for_width(fb.width) {
                        vm.nav_gesture_up(nav_start.1 as i32,end_x as i32,end_y as i32,nav_start.2.elapsed().as_millis()).map(Some)
                    } else {
                        // Un toque en la zona de gestos es de la app: si
                        // panica, se vuelve al Launcher como en click_at.
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| vm.nav_touch_up())).unwrap_or_else(|_| {
                            log_sync("PANIC en un toque de abajo: recuperando al Launcher");
                            let _ = vm.press_home();
                            Ok(None)
                        })
                    };
                    match action {
                        Ok(Some(what)) => log_fast(&format!("navegación: {what}")),
                        Ok(None) => {}
                        Err(e) => log_fast(&format!("navegación bloqueada: {e:?}")),
                    }
                }
                TouchEvent::Move(x,y) if nav_held => { nav_end=(x,y); }
                TouchEvent::Down(x,y) if x < 24.0*density_for_width(fb.width) && y>status_h && y<nav_top && !vm.recents_open() => {
                    edge_start=Some((x,y));
                    press=None;
                }
                TouchEvent::Move(..) if edge_start.is_some() => {}
                TouchEvent::Up(x,y) if edge_start.is_some() => {
                    let (sx,sy)=edge_start.take().unwrap();
                    if x-sx>50.0*density_for_width(fb.width) && (y-sy).abs()<130.0*density_for_width(fb.width) {
                        if let Err(e)=vm.press_back() { log_fast(&format!("atrás bloqueado: {e:?}")); }
                    } else { let _=vm.click_at(sx as i32,sy as i32); }
                }
                TouchEvent::PrimarySwitch(..) if edge_start.is_some() => { edge_start=None; }
                // La barra de brillo sigue al dedo hasta que se levanta.
                TouchEvent::Down(x, y) if vm.brightness_touch(0, x as i32, y as i32) => {
                    press = None;
                    fling_px_frame = 0.0;
                }
                TouchEvent::Move(x, y) if vm.brightness_touch(1, x as i32, y as i32) => {}
                TouchEvent::Up(..) | TouchEvent::PrimarySwitch(..) if vm.brightness_touch(2, 0, 0) => {}
                // La cortina sigue al dedo (v92): baja y sube con él
                // y al soltar se asienta; un toque sin arrastre vale
                // como clic (baldosas de ajustes rápidos).
                TouchEvent::Down(x, y) if vm.touch_is_shade_gesture(y as i32) => {
                    vm.shade_touch(0, x as i32, y as i32);
                    press = Some((x, y));
                    last = (x, y);
                    scrolling = false;
                    drawer_dragging = false;
                    fling_px_frame = 0.0;
                    shade_held = true;
                }
                TouchEvent::Move(x, y) if shade_held => {
                    vm.shade_touch(1, x as i32, y as i32);
                    last = (x, y);
                }
                TouchEvent::Up(x, y) if shade_held => {
                    shade_held = false;
                    // Si al levantar no llega el sitio, vale el último.
                    let (x, y) = if x == 0.0 && y == 0.0 { last } else { (x, y) };
                    press = None;
                    if vm.shade_touch(2, x as i32, y as i32) {
                        log_fast("cortina asentada tras arrastre");
                    } else {
                        let click_result = std::panic::catch_unwind(
                            std::panic::AssertUnwindSafe(|| vm.click_at(x as i32, y as i32)),
                        );
                        match click_result.unwrap_or_else(|_| {
                            log_sync("PANIC en click_at: recuperando al Launcher");
                            let _ = vm.press_home();
                            Ok(None)
                        }) {
                            Ok(Some(what)) => log(&format!("click cortina ({x:.0},{y:.0}): {what}")),
                            Ok(None) => {}
                            Err(e) => log(&format!("click cortina bloqueado: {e:?}")),
                        }
                    }
                }
                // El launcher recibe el dedo tal cual.
                TouchEvent::Down(x, y) if vm.home_touch(0, x as i32, y as i32) => {
                    press = None;
                    fling_px_frame = 0.0;
                    home_held = Some((x, y));
                }
                TouchEvent::Move(x, y) if home_held.is_some() => {
                    vm.home_touch(1, x as i32, y as i32);
                    home_held = Some((x, y));
                }
                TouchEvent::Up(..) | TouchEvent::PrimarySwitch(..) if home_held.is_some() => {
                    // Donde estaba al moverse: el levantar puede venir sin sitio.
                    let (x, y) = home_held.take().unwrap_or_default();
                    vm.home_touch(2, x as i32, y as i32);
                }
                TouchEvent::Down(x, y) => {
                    vm.touch_began();
                    app_drag = false;
                    press = Some((x, y));
                    last = (x, y);
                    scrolling = false;
                    drawer_dragging = false;
                    fling_px_frame = 0.0;
                    move_hist.clear();
                    move_hist.push((std::time::Instant::now(), y));
                }
                TouchEvent::Move(x, y) => {
                    if app_drag {
                        vm.app_drag(1, (0, 0), x as i32, y as i32);
                        last = (x, y);
                    } else if let Some((px, py)) = press {
                        // De lado no hay otro camino: que lo lleve la app.
                        let (dx, dy) = ((x - px).abs(), (y - py).abs());
                        if !scrolling && !drawer_dragging && py > status_h && py < nav_top && dx > slop && dx > dy {
                            app_drag = vm.app_drag(0, (px as i32, py as i32), x as i32, y as i32);
                            if app_drag { last = (x, y); continue; }
                        }
                        // El tirador del cajón manda sobre el scroll:
                        // si el dedo empezó en el handle del
                        // SlidingDrawer, el cajón sigue al dedo
                        // (función normal), no sube de golpe al soltar.
                        if drawer_dragging {
                            // Ya capturado: sigue al dedo siempre,
                            // también al volver cerca del origen.
                            let _ = vm.drag_drawer(px as i32, py as i32, y as i32, false);
                            last = (x, y);
                        } else if !scrolling
                            && py > status_h
                            && py < nav_top
                            && (y - py).abs() > slop
                            && vm
                                .drag_drawer(px as i32, py as i32, y as i32, false)
                                .unwrap_or(false)
                        {
                            drawer_dragging = true;
                            last = (x, y);
                        } else if !drawer_dragging
                            && !scrolling
                            && py > status_h
                            && py < nav_top
                            && ((x - px).abs() > slop || (y - py).abs() > slop)
                        {
                            scrolling = true;
                            first_scroll = true;
                            scroll_target = (px as i32, py as i32);
                            last = (x, y);
                        }
                        if scrolling {
                            let dy = (last.1 - y).round() as i32;
                            if dy != 0 && vm.scroll_at(scroll_target.0, scroll_target.1, dy).is_none() && first_scroll {
                                app_drag = vm.app_drag(0, (px as i32, py as i32), x as i32, y as i32);
                                scrolling = !app_drag;
                            }
                            first_scroll &= dy == 0;
                            last = (x, y);
                            let now = std::time::Instant::now();
                            move_hist.push((now, y));
                            move_hist.retain(|(t, _)| now.duration_since(*t).as_millis() < 100);
                        }
                    }
                }
                TouchEvent::Up(..) if app_drag => {
                    // El levantar puede venir sin sitio: vale el último.
                    app_drag = false;
                    press = None;
                    vm.app_drag(2, (0, 0), last.0 as i32, last.1 as i32);
                }
                TouchEvent::Up(x, y) => {
                    if let Some((px, py)) = press.take() {
                        if drawer_dragging {
                            // Soltar el tirador: el cajón se asienta
                            // abierto o cerrado según dónde quedó el
                            // dedo. Sin clic ni inercia después.
                            let _ = vm.drag_drawer(px as i32, py as i32, y as i32, true);
                            drawer_dragging = false;
                            scrolling = false;
                            fling_px_frame = 0.0;
                            log_fast("cajón asentado tras arrastre");
                        } else if scrolling {
                            // Inercia: velocidad media de los
                            // últimos 100 ms, acotada.
                            if let (Some(&(t0, y0)), Some(&(t1, y1))) =
                                (move_hist.first(), move_hist.last())
                            {
                                let dt = t1.duration_since(t0).as_secs_f32() * 1000.0;
                                if dt > 10.0 {
                                    let v = (y0 - y1) / dt; // px/ms, + = contenido arriba
                                    if v.abs() > 0.15 {
                                        fling_px_frame = (v * 16.0).clamp(-140.0, 140.0);
                                    }
                                }
                            }
                            scrolling = false;
                        } else if vm.swipe_vertical(py as i32, y as i32) {
                            log_fast("cortina conmutada");
                        } else {
                            // A tap that starts on the navigation bar
                            // clicks where the finger landed, not where
                            // it lifted: lift-off drift (or a driver
                            // reporting a stale/zero position on release)
                            // must not move back/home/recents taps into
                            // the app or off the bar entirely.
                            let (cx, cy) = if py >= nav_top {
                                (px as i32, py as i32)
                            } else {
                                (x as i32, y as i32)
                            };
                            // Una app que panica en el clic no debe
                            // tumbar el sistema: se registra y se
                            // vuelve al Launcher (recuperación).
                            let click_result = std::panic::catch_unwind(
                                std::panic::AssertUnwindSafe(|| vm.click_at(cx, cy)),
                            );
                            match click_result.unwrap_or_else(|_| {
                                log_sync("PANIC en click_at: recuperando al Launcher");
                                let _ = vm.press_home();
                                Ok(None)
                            }) {
                                Ok(Some(what)) => {
                                    log(&format!("click ({cx},{cy}) desde ({px:.0},{py:.0}) hasta ({x:.0},{y:.0}): {what}"))
                                }
                                Ok(None) => {
                                    log(&format!("click ({cx},{cy}) desde ({px:.0},{py:.0}) hasta ({x:.0},{y:.0}): sin destino"))
                                }
                                Err(e) => log(&format!("click ({cx},{cy}) bloqueado: {}", vm.describe_error(&e))),
                            }
                            let _ = vm.refresh_adapters();
                        }
                    }
                }
                TouchEvent::PrimarySwitch(x, y) => {
                    if drawer_dragging {
                        if let Some((px, py)) = press {
                            let _ = vm.drag_drawer(px as i32, py as i32, last.1 as i32, true);
                        }
                        drawer_dragging = false;
                    }
                    press = Some((x, y));
                    last = (x, y);
                    scrolling = false;
                    move_hist.clear();
                }
                TouchEvent::Back => match vm.press_back() {
                    Ok(what) => log_fast(&format!("atrás: {what}")),
                    Err(e) => log_fast(&format!("atrás bloqueado: {e:?}")),
                },
                TouchEvent::Home => match vm.press_home() {
                    Ok(what) => log_fast(&format!("inicio: {what}")),
                    Err(e) => log_fast(&format!("inicio bloqueado: {e:?}")),
                },
                TouchEvent::Menu => match vm.press_menu() {
                    Ok(what) => log_fast(&format!("menú: {what}")),
                    Err(e) => log_fast(&format!("menú bloqueado: {e:?}")),
                },
                // Interceptado arriba, nunca llega aquí.
                TouchEvent::Power | TouchEvent::PowerDown | TouchEvent::PowerUp => {}
            }
        }
        if let Some(action) = vm.take_power_action() {
            let (mode, text) = match action {
                asteroid_vm::gui::PowerAction::PowerOff => ("off", "Apagando..."),
                asteroid_vm::gui::PowerAction::Reboot => ("normal", "Reiniciando..."),
                asteroid_vm::gui::PowerAction::Recovery => ("recovery", "Reiniciando en modo recovery..."),
            };
            power_message(&fb, text);
            system_reboot(mode);
        }
        // Inicio mantenido: recientes sin esperar a soltar.
        if nav_held {
            if let Some(what) = vm.nav_touch_poll() {
                log_fast(&format!("navegación: {what}"));
            }
        }
        // Inercia del scroll tras soltar, con fricción.
        if press.is_none() && fling_px_frame.abs() >= 2.0 {
            vm.scroll_at(
                scroll_target.0,
                scroll_target.1,
                fling_px_frame.round() as i32,
            );
            fling_px_frame *= 0.92;
            idle_streak = 0;
        } else if fling_px_frame != 0.0 && press.is_none() {
            fling_px_frame = 0.0;
        }
        if screen == Screen::Off {
            // Apagado: no renderizar. Bloqueado sí: la VM pinta la
            // pantalla de bloqueo (reloj, batería, notificaciones).
            // Las apps siguen vivas (mensajes, descargas), sin pintar.
            vm.poll_system_services();
            vm.run_workers(Duration::from_millis(12));
            last_pass = std::time::Instant::now();
            let wait = if injected.is_empty() && waiting.is_empty() { 50 } else { 8 };
            asteroid_vm::unlocked(|| touch.wait(wait));
            continue;
        }
        // Con el motor en marcha, la interfaz solo anota órdenes.
        // host_recording, no recording: la VM puede pintar un
        // fotograma en CPU si lleva Liquid Glass visible, y eso
        // no es que el motor GPU se haya parado.
        if gpu::ready() != asteroid_vm::record::host_recording() {
            asteroid_vm::record::set_recording(gpu::ready());
            vm.redraw();
        }
        let t_render = std::time::Instant::now();
        let rendered = match std::panic::catch_unwind(
            std::panic::AssertUnwindSafe(|| vm.render_gui_if_needed(fb.width, fb.height)),
        ) {
            Ok(r) => r,
            Err(_) => {
                log_sync("PANIC en render: recuperando al Launcher");
                let _ = vm.press_home();
                asteroid_vm::FrameState::NoContent
            }
        };
        let render_ms = t_render.elapsed().as_secs_f64() * 1000.0;
        last_pass = std::time::Instant::now();
        let mut presented = false;
        match rendered {
            asteroid_vm::FrameState::Drawn(frame) => {
                diag_shown = false;
                idle_streak = 0;
                stat_render_ms += render_ms;
                stat_drawn += 1;
                fb.show(frame);
                frames += 1;
                presented = true;
                if frames == 1 {
                    marker("07-primer-frame-launcher");
                    log("primer frame del Launcher presentado (escritorio directo, sin colores)");
                }
            }
            asteroid_vm::FrameState::Unchanged => {
                stat_idle += 1;
                idle_streak += 1;
            }
            asteroid_vm::FrameState::NoContent => {
                idle_streak += 1;
                if !diag_shown {
                    diag_shown = true;
                    log_sync("render sin content view: pintando error una vez");
                    let px = error_framebuffer(
                        "Launcher arrancó pero no hay content view (setContentView no llegó). Log en /data/android2rust/init.log",
                        fb.width, fb.height,
                    );
                    fb.show_now(px);
                }
            }
        }
        if stat_start.elapsed() >= Duration::from_secs(5) {
            let secs = stat_start.elapsed().as_secs_f64();
            let shown = fb.take_stats();
            let per_frame = |ms: f64| if shown.frames > 0 { ms / shown.frames as f64 } else { 0.0 };
            log(&format!(
                "fps v26: {:.1} presentados/s, {} vueltas sin cambio, {} idénticos, {} eventos táctiles, render medio {:.1} ms, blit medio {:.1} ms, commit medio {:.1} ms",
                shown.frames as f64 / secs, stat_idle, shown.identical, stat_touches,
                if stat_drawn > 0 { stat_render_ms / stat_drawn as f64 } else { 0.0 },
                per_frame(shown.blit_ms), per_frame(shown.commit_ms)
            ));
            stat_start = std::time::Instant::now();
            stat_drawn = 0;
            stat_idle = 0;
            stat_touches = 0;
            stat_render_ms = 0.0;
        }
        // Cargar una app ocupa este hilo: la que se acaba de tocar, ya; las
        // demás, solo con la pantalla quieta y sin nadie tocándola.
        pending_apps.extend(pending_rx.try_iter());
        let quiet = press.is_none() && home_held.is_none() && !vm.brightness_held() && fling_px_frame == 0.0
            && !vm.overlay_moving() && injected.is_empty() && waiting.is_empty();
        let wanted = pending_apps.iter().position(|(apk, _)| vm.waiting_app() == Some(apk.manifest.id()));
        let calm = quiet && !presented && last_touch.elapsed() > Duration::from_millis(1500);
        // De menor a mayor: las que más tardan, al final.
        let next = wanted.or_else(|| calm.then(|| {
            let size = |i: usize| std::fs::metadata(&pending_apps[i].1).map_or(0, |m| m.len());
            let i = (0..pending_apps.len()).min_by_key(|&i| size(i))?;
            // Las enormes, mientras nadie usa el teléfono.
            let unused = screen != Screen::On || last_touch.elapsed() > Duration::from_secs(8);
            (unused || size(i) < 50 << 20).then_some(i)
        })?);
        if let Some(i) = next {
            let (mut apk, path) = pending_apps.swap_remove(i);
            asteroid_apk::install::enter_space(&vm, &mut apk, &path);
            let t = std::time::Instant::now();
            register_runtime(&mut vm, &apk, &path);
            pending_registered += 1;
            log(&format!("runtime registrado en fondo {pending_registered}/{pending_total}: {} ({} ms)", apk.manifest.package, t.elapsed().as_millis()));
            if pending_registered == pending_total { log("todas las apps registradas; arranque completo"); }
        }
        // Ritmo: si presentamos, esperar a ~16 ms desde el inicio
        // de la vuelta (60 fps) durmiendo en poll: un toque
        // despierta antes y se procesa sin esperar al frame.
        // Quieto: poll largo, el dedo despierta al instante.
        let timeout_ms = if presented {
            let elapsed = loop_start.elapsed().as_millis() as i32;
            (16 - elapsed).clamp(0, 16)
        } else if press.is_some() || vm.brightness_held() || fling_px_frame != 0.0 {
            8
        } else if idle_streak > 60 {
            50
        } else {
            8
        };
        // Sin precarga en reposo (v26, estabilidad manda): crear
        // la Application de cada app en segundo plano ejecutaba
        // onCreate/servicios/red de apps no abiertas y desesta-
        // bilizaba el M11 (sospecha de Raúl, confirmada como
        // riesgo). Reabrir puede tardar un poco más; a cambio el
        // escritorio queda quieto y predecible.
        // Acción del puente en curso: no dormir el poll largo.
        let timeout_ms = if injected.is_empty() && waiting.is_empty() && power_down_at.is_none() {
            timeout_ms
        } else {
            timeout_ms.min(8)
        };
        let loop_ms = loop_start.elapsed().as_millis();
        if loop_ms > 2_000 {
            log(&format!(
                "vuelta lenta: {loop_ms} ms (posible app/red bloqueando; timeouts acotados en v26)"
            ));
        }
        // Tiempo libre del bucle para los hilos Java en curso
        // (descarga, parseo de catálogos...): hasta 12 ms y luego
        // poll; un toque espera como mucho una porción.
        if timeout_ms > 0 && vm.worker_count() > 0 {
            let start = std::time::Instant::now();
            vm.run_workers(Duration::from_millis(timeout_ms.min(12) as u64));
            let used = start.elapsed().as_millis() as i32;
            asteroid_vm::unlocked(|| touch.wait((timeout_ms - used).max(0)));
        } else {
            asteroid_vm::unlocked(|| touch.wait(timeout_ms));
        }
    }
}

/// Montajes mínimos y log: lo primero, sin vibraciones ni LED.
fn first_signal() {
    unsafe { libc::fcntl(1, libc::F_SETFL, libc::O_NONBLOCK) };
    mount("proc", "/proc", "proc");
    mount("sysfs", "/sys", "sysfs");
    mount("devtmpfs", "/dev", "devtmpfs");
    log("asteroid-rust init v26: PID 1 vivo, arranque directo al escritorio con barra de navegación");
}

/// Prueba en seco fuera del móvil (el mismo binario, sin pantalla ni
/// montajes): `A2R_PRUEBA="esperar 5;abrir com.x;tocar 10 20;foto f.png"`.
/// El sistema tiene que estar en /android2rust.
fn dry_run(script: &str) {
    let (w, h) = (720, 1560);
    set_local_time();
    let start = std::time::Instant::now();
    let (mut vm, rx, total) = match boot(w, h) {
        Ok(v) => v,
        Err(e) => {
            println!("PRUEBA: arranque fallido: {e}");
            return;
        }
    };
    vm.enable_threads();
    ota::start();
    let mem = || std::fs::read_to_string("/proc/self/status").ok()
        .and_then(|s| Some(s.lines().find(|l| l.starts_with("VmRSS"))?.split_whitespace().nth(1)?.parse::<u64>().ok()? / 1024))
        .unwrap_or(0);
    println!("PRUEBA: escritorio a los {} ms, {} MB", start.elapsed().as_millis(), mem());
    let heartbeat = supervise(None);
    let mut had_content = true;
    let mut registered = 0;
    let mut spin = |vm: &mut Vm, time: Duration| {
        let until = std::time::Instant::now() + time;
        while std::time::Instant::now() < until || registered < total {
            if let Ok((mut apk, path)) = rx.try_recv() {
                asteroid_apk::install::enter_space(vm, &mut apk, &path);
                register_runtime(vm, &apk, &path);
                registered += 1;
            }
            heartbeat();
            ota::beat();
            recover_anr(vm);
            let content = !matches!(vm.render_gui_if_needed(w, h), asteroid_vm::FrameState::NoContent);
            if !content && had_content {
                println!("PRUEBA: ERROR: el escritorio se ha quedado sin contenido (primer plano {:?})", vm.foreground_activity());
            }
            had_content = content;
            vm.idle(Duration::from_millis(16));
        }
    };
    for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let words: Vec<&str> = step.split_whitespace().collect();
        let number = |i: usize| words.get(i).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        let result = match words[0] {
            "esperar" => {
                spin(&mut vm, Duration::from_secs(number(1) as u64));
                Ok(String::new())
            }
            "abrir" => vm.launch_package(words.get(1).unwrap_or(&"")).map_err(|e| vm.describe_error(&e)),
            "tocar" => vm.click_at(number(1), number(2)).map(|r| format!("{r:?}")).map_err(|e| vm.describe_error(&e)),
            // Mueve la lista que haya en X Y.
            "rodar" => Ok(format!("{:?}", vm.scroll_at(number(1), number(2), number(3)))),
            "inicio" => vm.press_home().map_err(|e| vm.describe_error(&e)),
            "atras" => vm.press_back().map_err(|e| vm.describe_error(&e)),
            "apagado" => {
                vm.open_power_menu();
                spin(&mut vm, Duration::from_millis(400));
                Ok(String::new())
            }
            // `llamada entrante|hablando|fin`, con un número inventado.
            "llamada" => {
                use asteroid_vm::phone::{set_call, Call, CallState};
                let call = |state| Some(Call { id: 1, state, number: Some("600 000 000".into()) });
                set_call(match words.get(1) { Some(&"entrante") => call(CallState::Ringing), Some(&"hablando") => call(CallState::Talking), Some(&"saliente") => call(CallState::Dialing), Some(&"retenida") => call(CallState::Held), _ => None });
                Ok(format!("abierta={} bloqueado={}", vm.call_tick(), vm.is_locked()))
            }
            "bloquear" => {
                vm.lock_screen();
                Ok(format!("bloqueado={}", vm.is_locked()))
            }
            // Dedo que cruza una app: `deslizar X0 Y0 X1 Y1`.
            "deslizar" => {
                let (x0, y0, x1, y1) = (number(1), number(2), number(3), number(4));
                if vm.brightness_touch(0, x0, y0) {
                    for i in 1..=12 {
                        vm.brightness_touch(1, x0 + (x1 - x0) * i / 12, y0 + (y1 - y0) * i / 12);
                        spin(&mut vm, Duration::from_millis(16));
                    }
                    vm.brightness_touch(2, x1, y1);
                    Ok("lo lleva la barra de brillo".into())
                } else {
                vm.touch_began();
                spin(&mut vm, Duration::from_millis(16));
                let mut took = false;
                for i in 1..=12 {
                    let (x, y) = (x0 + (x1 - x0) * i / 12, y0 + (y1 - y0) * i / 12);
                    if i == 1 { took = vm.app_drag(0, (x0, y0), x, y); } else { vm.app_drag(1, (0, 0), x, y); }
                    spin(&mut vm, Duration::from_millis(16));
                }
                vm.app_drag(2, (0, 0), x1, y1);
                Ok(format!("lo lleva la app: {took}"))
                }
            }
            "arrastrar" => {
                // Dedo sobre el bloqueo o el launcher; con «quieto» no se levanta.
                let (x0, y0, x1, y1) = (number(1), number(2), number(3), number(4));
                let locked = vm.is_locked();
                if locked { vm.keyguard_touch(0, x0, y0); } else { vm.home_touch(0, x0, y0); }
                for i in 1..=12 {
                    let (x, y) = (x0 + (x1 - x0) * i / 12, y0 + (y1 - y0) * i / 12);
                    if locked { vm.keyguard_touch(1, x, y); } else { vm.home_touch(1, x, y); }
                    spin(&mut vm, Duration::from_millis(16));
                }
                if words.get(5) != Some(&"quieto") {
                    if !locked { vm.home_touch(2, x1, y1); } else if vm.is_locked() { vm.keyguard_touch(2, x1, y1); }
                }
                Ok(format!("bloqueado={}", vm.is_locked()))
            }
            // Qué vistas hay, dónde y cuáles se pueden tocar.
            "arbol" => {
                println!("{}", vm.view_tree());
                Ok(String::new())
            }
            "foto" => {
                let saved = vm.render_gui(w, h).map(|f| std::fs::write(words[1], f.to_png()).is_ok());
                Ok(format!("{saved:?}"))
            }
            // Enchufa (1) o desenchufa (0) el cargador.
            "cargador" => {
                vm.set_status_bar_state(asteroid_vm::gui::StatusBarState { charging: number(1) != 0, ..Default::default() });
                Ok(String::new())
            }
            // La misma pantalla por los dos caminos: `X.png` con la CPU, `X-r.png`
            // con las órdenes repasadas y `X.ordenes` para el motor.
            "comparar" => {
                use asteroid_vm::record;
                let cpu = vm.render_gui(w, h);
                record::set_recording(true);
                let gpu = vm.render_gui(w, h);
                record::set_recording(false);
                match (cpu, gpu) {
                    (Some(a), Some(b)) => {
                        let mut wire = Vec::new();
                        // Con cristal visible no hay escena: el
                        // fotograma va en CPU como imagen (v98).
                        match b.scene() {
                            None => {
                                let ok = std::fs::write(format!("{}.png", words[1]), b.to_png()).is_ok();
                                Ok(format!("{ok}: cristal en CPU, sin órdenes"))
                            }
                            Some(scene) => {
                                let _ = record::Wire::default().frame(scene, &mut wire);
                                let ok = [("", a.to_png()), ("-r", b.to_png())].iter().all(|(s, png)| std::fs::write(format!("{}{s}.png", words[1]), png).is_ok());
                                let ok = ok && std::fs::write(format!("{}.ordenes", words[1]), &wire).is_ok();
                                Ok(format!("{ok}: {} órdenes, {} capas, {} imágenes, {} KB", scene.ops.len(), scene.layers.len(), scene.textures.len(), wire.len() / 1024))
                            }
                        }
                    }
                    _ => Err("sin contenido".into()),
                }
            }
            // Una caída de verdad, para ver que el sistema se levanta solo.
            "caer" => { unsafe { libc::raise(libc::SIGTRAP) }; Ok("sigue vivo".into()) }
            other => Err(format!("orden desconocida: {other}")),
        };
        println!("PRUEBA: {step}: {result:?} ({} s, {} MB)", start.elapsed().as_secs(), mem());
    }
    println!("{}", vm.framework_log().iter().rev().take(60).rev().cloned().collect::<Vec<_>>().join("\n"));
}

fn main() {
    if std::process::id() != 1 || std::env::var_os("A2R_PRUEBA").is_some() {
        if std::env::var_os("A2R_PRUEBA").is_some() { ota::relay(); camera::rehearse(); }
        if let Ok(script) = std::env::var("A2R_PRUEBA") {
            if std::process::id() == 1 { rescue::install(); }
            let _ = std::thread::Builder::new()
                .stack_size(asteroid_vm::JAVA_STACK_BYTES)
                .spawn(move || dry_run(&script))
                .map(|t| t.join());
            std::process::exit(0);
        }
    }
    first_signal();
    eprintln!("[asteroid] montajes minimos hechos");
    std::panic::set_hook(Box::new(|info| {
        log(&format!("PANIC hook: {info}"));
    }));
    // Pila grande: el intérprete Dalvik recursa por llamada Java.
    let child = std::thread::Builder::new()
        .name("android2-system".into())
        .stack_size(asteroid_vm::JAVA_STACK_BYTES)
        .spawn(|| {
            if let Err(payload) = std::panic::catch_unwind(run) {
                let msg = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "panic sin mensaje".into());
                log(&format!("PANIC: {msg}"));
            }
        });
    match child {
        Ok(handle) => {
            let _ = handle.join();
        }
        Err(e) => {
            log(&format!(
                "no se pudo crear hilo del sistema: {e}; ejecuto en el hilo principal"
            ));
            if let Err(payload) = std::panic::catch_unwind(run) {
                log(&format!(
                    "PANIC en hilo principal: {:?}",
                    payload.downcast_ref::<&str>()
                ));
            }
        }
    }
    // PID 1 no debe morir: si el hilo acabó, quedarse vivo.
    loop {
        reap_zombies();
        std::thread::sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::{boot_end, boot_frame, dirty_rect, map_axis, read_battery_in, saved_time_zone};

    #[test]
    fn the_boot_logo_is_drawn_smooth_and_at_the_panel_size() {
        let first = asteroid_vm::png::decode_png(super::BOOT_FRAMES[100]).unwrap();
        assert_eq!((first.width, first.height), (648, 648), "el 90 % de los 720 del panel");
        let mut out = vec![0; 648 * 648];
        super::boot_logo(&first, 648, 648, |x, y, c| out[y * 648 + x] = c);
        assert!(out == first.pixels, "a su medida no se toca ningún píxel");
        // En otra medida, un escalón se convierte en tonos intermedios.
        let step = asteroid_vm::png::PngImage { width: 2, height: 1, pixels: vec![0xff00_0000, 0xffff_ffff], nine_patch: None };
        let mut row = vec![0; 8];
        super::boot_logo(&step, 8, 1, |x, _, c| row[x] = c & 0xff);
        assert!(row.windows(2).all(|w| w[0] <= w[1]) && row.iter().any(|&c| c > 0x20 && c < 0xe0), "{row:x?}");
    }

    #[test]
    fn la_animacion_de_arranque_acaba_entera() {
        // Escritorio listo al principio o a mitad: se ve hasta el final.
        assert_eq!((boot_end(0, 86, 139), boot_end(100, 86, 139), boot_end(139, 86, 139)), (139, 139, 139));
        // Con el aura ya en bucle, hasta cerrar esa vuelta.
        assert_eq!((boot_end(140, 86, 139), boot_end(192, 86, 139), boot_end(193, 86, 139)), (192, 192, 245));
        for tick in 0..600 {
            let end = boot_end(tick, 86, 139);
            assert!(end >= tick && boot_frame(end - 1, 86, 139) == 138, "{tick} -> {end}");
        }
        assert_eq!((boot_end(3, 86, 10), boot_end(12, 86, 10)), (10, 20));
    }

    #[test]
    fn lee_la_zona_horaria_de_android() {
        let file = b"\n\x24\n\x14persist.sys.timezone\x12\x0dEurope/Madrid\n\x05otra";
        assert_eq!(saved_time_zone(file).as_deref(), Some("Europe/Madrid"));
        assert_eq!(saved_time_zone(b"nada"), None);
        assert_eq!(saved_time_zone(b"persist.sys.timezone"), None);
    }

    #[test]
    fn mapeo_m11_es_1_a_1() {
        // Panel 720x1560, rango evdev 0..719 / 0..1559.
        for v in [0, 1, 100, 359, 718, 719] {
            assert_eq!(map_axis(v, 0, 719, 720), v as f32);
        }
        for v in [0, 780, 1559] {
            assert_eq!(map_axis(v, 0, 1559, 1560), v as f32);
        }
        // Fuera de rango se acota al borde, no se sale.
        assert_eq!(map_axis(-50, 0, 719, 720), 0.0);
        assert_eq!(map_axis(5000, 0, 719, 720), 719.0);
        // Rango con mínimo no cero y resolución mayor que el panel.
        assert_eq!(map_axis(100, 100, 1099, 720), 0.0);
        assert_eq!(map_axis(1099, 100, 1099, 720), 719.0);
    }

    #[test]
    fn dirty_rect_solo_lo_que_cambia() {
        let prev = vec![0u32; 100 * 50];
        assert_eq!(dirty_rect(&prev, &prev, 100, 50), None);
        let mut cur = prev.clone();
        cur[10 * 100 + 20] = 1;
        cur[12 * 100 + 30] = 1;
        assert_eq!(dirty_rect(&prev, &cur, 100, 50), Some((20, 10, 31, 13)));
    }
    #[test]
    fn el_hilo_de_pantalla_entrega_en_orden_y_cuenta_iguales() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        let p = super::Presenter::start(4, 2, move |px, rect| {
            log.lock().unwrap().push((px[5], rect));
            (1.0, 2.0)
        });
        for v in [7u32, 7, 9] {
            let mut px = vec![0u32; 8];
            px[5] = v;
            p.show_now(px);
        }
        assert_eq!(*seen.lock().unwrap(), vec![(7, (0, 0, 4, 2)), (9, (1, 1, 2, 2))]);
        let s = p.take_stats();
        assert_eq!((s.frames, s.identical, s.blit_ms, s.commit_ms), (2, 1, 2.0, 4.0));
        assert_eq!(p.last().unwrap().pixels[5], 9);
    }
    #[test]
    fn bateria_real_desde_power_supply() {
        let root = std::env::temp_dir().join(format!("a2-batt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bat = root.join("battery");
        std::fs::create_dir_all(&bat).unwrap();
        std::fs::write(bat.join("type"), "Battery
").unwrap();
        std::fs::write(bat.join("capacity"), "75
").unwrap();
        std::fs::write(bat.join("status"), "Charging
").unwrap();
        assert_eq!(read_battery_in(&root), Some((75, true)));
        std::fs::write(bat.join("status"), "Discharging
").unwrap();
        std::fs::write(bat.join("capacity"), "42
").unwrap();
        assert_eq!(read_battery_in(&root), Some((42, false)));
        // Sin cable Samsung escribe un 1; con cable, su tipo. Llena o en
        // pausa sigue enchufada: el icono no puede despistarse.
        for (status, cable, charging) in [("Full", "4", true), ("Not charging", "4", true), ("Discharging", "3", true), ("Full", "1", false), ("Discharging", "1", false)] {
            std::fs::write(bat.join("status"), status).unwrap();
            std::fs::write(bat.join("online"), cable).unwrap();
            assert_eq!(read_battery_in(&root), Some((42, charging)), "{status} con cable {cable}");
        }
        std::fs::write(bat.join("capacity"), "999
").unwrap();
        assert_eq!(read_battery_in(&root), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
