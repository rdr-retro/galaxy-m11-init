//! android2-rust como init (PID 1) para Samsung Galaxy M11 SM-M115F.
//!
//! Sobre el kernel Samsung (SDM450, pantalla 720x1560): monta
//! /proc /sys /dev, abre el framebuffer (/dev/graphics/fb0 o
//! /dev/fb0, driver MDSS fbdev de Qualcomm) y el táctil evdev
//! (/dev/input/event* con ABS_MT_POSITION_X/Y), arranca el
//! Launcher Éclair 2.0 del paquete del sistema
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

use android2_apk::layout::ApkResources;
use android2_apk::Apk;
use android2_vm::{InstalledPackage, PackageActivity, Vm};

/// Densidad para un ancho de panel: lógico ~360dp de ancho
/// (720px -> 2.0 exacto en el M11), acotada 1.0..=3.0.
fn density_for_width(width: usize) -> f32 {
    (width as f32 / 360.0).clamp(1.0, 3.0)
}
/// Batería real del M11 (v24) desde /sys/class/power_supply:
/// (porcentaje 0..=100, cargando). Samsung expone `battery`
/// con capacity/status; se acepta cualquier entrada type=Battery
/// y, si no hay type, una con capacity. status Charging/Full con
/// cargador cuenta como cargando (animación Froyo); Discharging/
/// Not charging no. Sin lectura válida: None y la barra muestra
/// el icono original stat_sys_battery_unknown. Sin cambio
/// gráfico: solo el estado que elige el icono Froyo.
fn read_battery_in(root: &Path) -> Option<(u8, bool)> {
    let entries = std::fs::read_dir(root).ok()?;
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
        let charging = status.eq_ignore_ascii_case("Charging")
            || (status.eq_ignore_ascii_case("Full")
                && read("online").map(|s| s == "1").unwrap_or(false));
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
const LOG_PATHS: [&str; 4] = [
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
    } else if path.starts_with("/android2rust/") {
        mask & 7 != 0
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
                            log(&format!("backlight {name}: brillo -> {max}"));
                        }
                        write_sysfs(&dir.join("brightness").to_string_lossy(), &max.to_string());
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
}

/// Apaga panel y backlight (botón power, v21): espejo de
/// wake_display(). El frame negro se presenta antes de llamar
/// aquí, así aunque un sysfs no responda la pantalla queda
/// negra y no con el escritorio congelado.
fn sleep_display() {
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
                if dir.join("brightness").exists() {
                    write_sysfs(&dir.join("brightness").to_string_lossy(), "0");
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
            if line.contains(" /cache ")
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
    mknod("/dev/console", libc::S_IFCHR | 0o620, 5, 1);
    mknod("/dev/kmsg", libc::S_IFCHR | 0o620, 1, 11);
    mknod("/dev/watchdog", libc::S_IFCHR | 0o620, 10, 130);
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
    let mut sd_devs: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/block") {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let uevent = std::fs::read_to_string(e.path().join("uevent")).unwrap_or_default();
            if uevent.lines().any(|l| l.trim() == "PARTNAME=cache") {
                cache_devs.push(ensure_block_node(&name));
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
    sd_devs.sort();
    sd_devs.dedup();
    log(&format!(
        "particiones cache candidatas: {}",
        cache_devs.join(" ")
    ));
    log(&format!("particiones SD candidatas: {}", sd_devs.join(" ")));

    // Cache primero: es donde el instalador deja el sistema y
    // el primer sitio donde puede quedar log persistente.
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
        if system_at("/cache") {
            log("sistema encontrado en /cache");
        }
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
    let found = if system_at("/cache") {
        Some("/cache".to_string())
    } else if system_at("/external_sd") {
        Some("/external_sd".to_string())
    } else {
        None
    };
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
            log("sistema no encontrado ni en cache ni en SD externa");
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
// MDSS (Qualcomm): escribir en la memoria del fb NO presenta el
// frame en paneles command-mode; hace falta commit explícito.
// Sin esto el v4 pintaba en RAM y la pantalla seguía negra.
// _IOW('m', 0x0e, struct msmfb_display_commit { u32 flags;
// struct fb_var_screeninfo var; }) — linux/msm_mdp.h.
const MSMFB_DISPLAY_COMMIT: i32 = 0x40a4_6d0e;
const MSMFB_COMMIT_PRESENT: u32 = 0x0000_0001;

#[repr(C)]
struct MsmfbDisplayCommit {
    flags: u32,
    var: FbVarScreeninfo,
}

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
    commit_ok: bool,
    commit_logged: bool,
}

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

    /// Presenta el frame con commit MDSS. El FBIOPAN con el
    /// mismo offset era redundante (v14 hacía los dos por frame):
    /// ahora solo se usa de reserva si el commit falla, que es
    /// cuando este kernel presentaría por pan/deferred-io.
    fn commit(&mut self) {
        let fd = self.file.as_raw_fd();
        unsafe {
            let commit = MsmfbDisplayCommit {
                flags: MSMFB_COMMIT_PRESENT,
                var: self.var,
            };
            let rc = libc::ioctl(fd, MSMFB_DISPLAY_COMMIT as _, &commit);
            let errno = *libc::__errno_location();
            if rc != 0 {
                let pan_rc = libc::ioctl(fd, FBIOPAN_DISPLAY as _, &self.var);
                if !self.commit_logged || self.commit_ok {
                    log(&format!(
                        "MSMFB_DISPLAY_COMMIT rc={rc} errno={errno}; reserva FBIOPAN rc={pan_rc}"
                    ));
                }
                self.commit_ok = false;
            } else if !self.commit_logged {
                log("MSMFB_DISPLAY_COMMIT ok (sin pan redundante)");
                self.commit_ok = true;
            }
            self.commit_logged = true;
        }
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
            var,
            commit_ok: true,
            commit_logged: false,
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

    fn blit_rect(&mut self, pixels: &[u32], dirty: (usize, usize, usize, usize)) -> (f64, f64) {
        let t = std::time::Instant::now();
        let (x0, y0, x1, y1) = (
            dirty.0.min(self.width),
            dirty.1.min(self.height),
            dirty.2.min(self.width),
            dirty.3.min(self.height),
        );
        if x0 < x1 && y0 < y1 && pixels.len() >= self.width * self.height {
            let standard =
                self.bpp == 4 && self.red_off == 16 && self.green_off == 8 && self.blue_off == 0;
            if standard && x0 == 0 && x1 == self.width && self.stride == self.width * 4 {
                // Frame completo sin padding: un solo memcpy.
                let n = (y1 - y0) * self.width;
                if y1 * self.width <= self.len / 4 {
                    let out = unsafe {
                        std::slice::from_raw_parts_mut(
                            (self.ptr as *mut u32).add(y0 * self.width),
                            n,
                        )
                    };
                    out.copy_from_slice(&pixels[y0 * self.width..y1 * self.width]);
                }
            } else if standard {
                let stride_px = self.stride / 4;
                for y in y0..y1 {
                    let src = &pixels[y * self.width + x0..y * self.width + x1];
                    let start = y * stride_px + x0;
                    if start + src.len() <= self.len / 4 {
                        let out = unsafe {
                            std::slice::from_raw_parts_mut(
                                (self.ptr as *mut u32).add(start),
                                src.len(),
                            )
                        };
                        out.copy_from_slice(src);
                    }
                }
            } else {
                for y in y0..y1 {
                    for x in x0..x1 {
                        self.put_pixel(x, y, pixels[y * self.width + x]);
                    }
                }
            }
        }
        let blit_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        self.commit();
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
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    for y in 0..h {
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

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct InputEvent {
    sec: i64,
    usec: i64,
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
        if !self.has_mt && self.single_pending != 0 {
            let (x, y) = (self.sx(self.single_x, fb_w), self.sy(self.single_y, fb_h));
            out.push(if self.single_pending == 1 {
                TouchEvent::Down(x, y)
            } else {
                TouchEvent::Up(x, y)
            });
            self.single_pending = 0;
        } else if !self.has_mt && self.single_down {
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
                        (EV_ABS, ABS_MT_POSITION_X) => self.slots[self.cur_slot].x = ev.value,
                        (EV_ABS, ABS_MT_POSITION_Y) => self.slots[self.cur_slot].y = ev.value,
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
                        (EV_KEY, BTN_TOUCH) if !self.has_mt => {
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

// ---- Arranque del sistema (Launcher Éclair 2.0 + corpus) ----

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
    vm.install_package(InstalledPackage {
        package: apk.manifest.package.clone(),
        label,
        icon: apk.icon_image(),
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
}

/// Runtime completo (DEX cargado en la VM), igual que apk-run
/// en host: sin esto, ensure_application no conoce la clase
/// Application del
    // manifiesto y crea una android.app.Application genérica.
    // Launcher.onCreate hace cast a LauncherApplication y muere
    // con ClassCastException (visto en el M11 con v10).
fn register_runtime(vm: &mut Vm, apk: &Apk) {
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
    let app_descriptor = apk
        .manifest
        .qualified_application()
        .map(|q| format!("L{};", q.replace('.', "/")))
        .unwrap_or_else(|| "Landroid/app/Application;".to_string());
    let package = apk.manifest.package.clone();
    let resources = ApkResources::from_apk(apk);
    let dex = apk.dex.clone();
    vm.register_package_runtime_services(
        &package,
        Some(dex),
        &app_descriptor,
        activities,
        services,
        Some(Box::new(resources)),
    );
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
) -> Result<(Vm, std::sync::mpsc::Receiver<Apk>, usize), String> {
    let apps_dir = PathBuf::from(SYSTEM_DIR).join("apps");
    let launcher_path = apps_dir.join("launcher.apk");
    let launcher_bytes = std::fs::read(&launcher_path).map_err(|e| {
        format!(
            "leyendo {}: {e}. El paquete del sistema debe estar en {SYSTEM_DIR}/apps/",
            launcher_path.display()
        )
    })?;
    let apk = Apk::open(&launcher_bytes).map_err(|e| format!("abriendo Launcher Éclair 2.0: {e}"))?;
    let activity = apk
        .manifest
        .entry_activity()
        .ok_or("Launcher Éclair sin activity de entrada")?;
    let qualified = apk.manifest.qualified(activity);
    let descriptor = format!("L{};", qualified.replace('.', "/"));
    let app_descriptor = apk
        .manifest
        .qualified_application()
        .map(|q| format!("L{};", q.replace('.', "/")))
        .unwrap_or_else(|| "Landroid/app/Application;".to_string());
    let package = apk.manifest.package.clone();
    let resources = ApkResources::from_apk(&apk);
    let icon = apk.icon_image();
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
    // Pantalla completa nativa ANTES de instalar/arrancar apps:
    // DisplayMetrics/dimens/inflación con la densidad real
    // (M11 720x1560 @2.0). Sin esto la UI saldría diminuta.
    let density = density_for_width(display_w);
    vm.set_display(display_w as i32, display_h as i32, density);
    log(&format!(
        "display nativo {display_w}x{display_h} densidad {density} ({}dpi, {}x{}dp lógicos)",
        (density * 160.0).round() as i32,
        (display_w as f32 / density).round() as i32,
        (display_h as f32 / density).round() as i32
    ));
    vm.set_package_name(&package);
    vm.set_data_dir(PathBuf::from(DATA_DIR));
    vm.set_storage_dir(PathBuf::from(SYSTEM_DIR).join("storage"));
    vm.install_package(InstalledPackage {
        package: package.clone(),
        label: "Launcher".to_string(),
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
            None,
            &app_descriptor,
            activities,
            services,
            None,
        );
    }
    let mut pending_paths: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&apps_dir) {
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.extension().map(|e| e == "apk").unwrap_or(false)
                && path
                    .file_name()
                    .map(|n| n != "launcher.apk")
                    .unwrap_or(false)
            {
                match std::fs::read(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|b| Apk::open_metadata(&b).map_err(|e| e.to_string()))
                {
                    Ok(other) => {
                        log(&format!(
                            "metadatos instalados: {} ({})",
                            other.manifest.package,
                            path.file_name().unwrap().to_string_lossy()
                        ));
                        install_metadata(&mut vm, &other);
                        pending_paths.push(path);
                    }
                    Err(e) => log(&format!("no se pudo instalar {}: {e}", path.display())),
                }
            }
        }
    }
    // Parseo completo (DEX + recursos) fuera del hilo principal.
    let pending_total = pending_paths.len();
    let (tx, rx) = std::sync::mpsc::channel::<Apk>();
    std::thread::spawn(move || {
        for path in pending_paths {
            match std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| Apk::open(&b).map_err(|e| e.to_string()))
            {
                Ok(apk) => {
                    if tx.send(apk).is_err() {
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
    let describe = |vm: &Vm, e: &android2_vm::VmError| match e {
        android2_vm::VmError::UncaughtException(h) => {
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
    vm.call_instance(act, "onCreate", "(Landroid/os/Bundle;)V", &[act, bundle])
        .map_err(|e| describe(&vm, &e))?;
    vm.call_instance(act, "onStart", "()V", &[act])
        .map_err(|e| describe(&vm, &e))?;
    vm.call_instance(act, "onResume", "()V", &[act])
        .map_err(|e| describe(&vm, &e))?;
    let _ = vm.refresh_adapters();
    log("Launcher Éclair 2.0 arrancado en el Galaxy M11 (interactivo; runtimes en fondo)");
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
    draw(
        "Android2Rust M11: error",
        12.0,
        8.0,
        20.0,
        0xffff_ffff,
        &mut px,
    );
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in msg.split_whitespace() {
        if cur.len() + word.len() > 34 && !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    for (i, line) in lines.iter().take(24).enumerate() {
        draw(
            line,
            12.0,
            60.0 + i as f32 * 20.0,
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

/// Pantalla de bloqueo simple y honesta (v21): fondo negro,
/// hora y fecha del reloj del sistema (UTC, igual que la barra
/// de estado) y tocar para desbloquear. Sin PIN ni patrón:
/// eso sería fingir una seguridad que el port aún no tiene.
fn lock_framebuffer(width: usize, height: usize) -> Vec<u32> {
    use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
    let mut px = vec![0xff00_0000u32; width * height];
    let Ok(font) = FontArc::try_from_slice(include_bytes!("../../vm/assets/fonts/DroidSans.ttf"))
    else {
        return px;
    };
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let clock = format!("{:02}:{:02}", (secs / 3600) % 24, (secs / 60) % 60);
    // Fecha civil desde días epoch (algoritmo de Hinnant).
    let days = (secs / 86400) as i64 + 719468;
    let era = days.div_euclid(146097);
    let doe = days.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    let date = format!("{day:02}/{month:02}/{year}");
    let draw_centered = |text: &str, y0: f32, size: f32, color: u32, px: &mut Vec<u32>| {
        let scaled = font.as_scaled(PxScale::from(size));
        let text_w: f32 = text.chars()
            .map(|ch| scaled.h_advance(scaled.scaled_glyph(ch).id))
            .sum();
        let mut cx = (width as f32 - text_w) / 2.0;
        for ch in text.chars() {
            let glyph = scaled.scaled_glyph(ch);
            let advance = scaled.h_advance(glyph.id);
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let x = (cx + bounds.min.x) as i32 + gx as i32;
                    let y = (y0 + bounds.min.y) as i32 + gy as i32;
                    if x >= 0 && (x as usize) < width && y >= 0 && (y as usize) < height
                        && cov > 0.3
                    {
                        px[y as usize * width + x as usize] = color;
                    }
                });
            }
            cx += advance;
        }
    };
    let scale = (width as f32 / 360.0).max(1.0);
    draw_centered(&clock, height as f32 * 0.30, 64.0 * scale, 0xffff_ffff, &mut px);
    draw_centered(&date, height as f32 * 0.30 + 84.0 * scale, 22.0 * scale, 0xffbb_bb_bb, &mut px);
    draw_centered(
        "Toca para desbloquear",
        height as f32 * 0.82,
        20.0 * scale,
        0xff88_88_88,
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

fn run() {
    log("android2-rust init v26 para Galaxy M11 SM-M115F (PID 1 vivo)");
    basic_mounts();
    start_firmware_helper();
    refresh_mount_cache();
    // Directo: almacenamiento, pantalla, escritorio. Sin colores
    // ni vibraciones; el error solo se pinta si algo falla.
    let mut found_root = discover_storage();
    refresh_mount_cache();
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
                "Sistema no encontrado en cache ni SD. Log en external_sd/android2rust-init.log. Reintentando...",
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
    run_launcher(&mut fb);
}

/// Bootanimation de Raúl (v23, sustituye a la Froyo de v18):
/// su secuencia Blender de 60 PNG en un hilo,
/// mientras boot() registra apps y arranca el Launcher en el
/// hilo principal. Se detiene en cuanto el Launcher está listo:
/// sin duración mínima, no alarga el arranque. Hilo con su
/// propio fd/mmap del fb; al parar se hace join antes de pintar
/// el escritorio, así nunca hay dos escritores a la vez.
struct BootAnimation {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl BootAnimation {
    fn start(width: usize, height: usize) -> BootAnimation {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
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

    fn stop(&mut self) {
        self.stop
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Secuencia de Raúl (Blender, 60 fotogramas PNG en bucle,
/// logo «asteroid» con barrido de brillo) embebida en el init:
/// assets/bootanimation/0001..0060.png, reescalados a 648x106
/// y cuantizados a paleta (430 KB en total; los originales
/// 1867x305 quedan en su zip). Fondo negro (v30, pedido por
/// Raúl): el logo oscuro con transparencia se compone sobre
/// negro tal cual, sin recolorearlo.
/// Vacío si el build no encontró los PNG (ver build.rs).
const BOOT_FRAMES: &[&[u8]] = include!(concat!(env!("OUT_DIR"), "/boot_frames.rs"));

fn boot_animation_loop(
    width: usize,
    height: usize,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    // Decodificar una vez: 60 fotogramas 648x106 en memoria.
    if BOOT_FRAMES.is_empty() {
        // Compilado sin los PNG de la bootanimation: negro hasta
        // que el escritorio esté listo.
        let mut fb = Framebuffer::open()?;
        fb.blit(&vec![0xff00_0000u32; width * height]);
        log("bootanimation: init compilado sin los PNG, pantalla negra hasta el escritorio");
        return Ok(());
    }
    let mut frames = Vec::with_capacity(BOOT_FRAMES.len());
    for bytes in BOOT_FRAMES {
        frames.push(android2_vm::png::decode_png(bytes)?);
    }
    let (fw, fh) = (frames[0].width, frames[0].height);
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
        "bootanimation de Raúl: 60 fotogramas en bucle a 30 fps, logo {lw}x{lh} centrado en {width}x{height} sobre negro"
    ));
    let start = std::time::Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let idx = ((start.elapsed().as_millis() / 33) as usize) % frames.len();
        let img = &frames[idx];
        for y in 0..lh {
            let sy = (y * fh / lh).min(fh - 1);
            for x in 0..lw {
                let sx = (x * fw / lw).min(fw - 1);
                let p = img.pixels[sy * fw + sx];
                let a = ((p >> 24) & 0xff) as u32;
                // Alfa sobre negro.
                let blend = |c: u32| c * a / 255;
                let (r, g, b) = (
                    blend((p >> 16) & 0xff),
                    blend((p >> 8) & 0xff),
                    blend(p & 0xff),
                );
                frame[(y0 + y) * width + x0 + x] =
                    0xff00_0000 | (r << 16) | (g << 8) | b;
            }
        }
        fb.blit_rect(&frame, (x0, y0, x0 + lw, y0 + lh));
        std::thread::sleep(Duration::from_millis(33));
    }
    Ok(())
}

/// Puente ASTEROID por USB (v34): el móvil aparece en Ubuntu como
/// puerto serie "ASTEROID" y `asteroid-ctl` lo detecta y lo maneja.
/// Se desactiva creando `/cache/android2rust/puente-off`.
fn start_bridge() -> Option<asteroid_bridge::Bridge> {
    for off in ["/cache/android2rust/puente-off", "/android2rust/puente-off"] {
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
        Request::Sample(ms) => Some(Response::text(android2_vm::hang::sample(
            50_000,
            Duration::from_millis(*ms as u64),
        ))),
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
fn power_message(fb: &mut Framebuffer, text: &str) {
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
    fb.blit(&px);
}

/// Log del init + del framework para `asteroid-ctl log/errors`.
fn bridge_log(vm: Option<&android2_vm::Vm>, n: usize, errors_only: bool) -> String {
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
                "sistema: ASTEROID android2-rust\ndispositivo: galaxy-m11\npantalla: {width}x{height}\nestado: ARRANQUE FALLIDO: {error}\n{}",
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

fn run_launcher(fb: &mut Framebuffer) {
    // Watchdog con latido real (v26): el hilo solo alimenta el
    // watchdog si el bucle principal ha iterado hace <15 s. Antes
    // se alimentaba siempre, así que un UI colgado (Market 2 en
    // red) nunca disparaba recuperación. Si el bucle muere o se
    // atasca de verdad, el watchdog del kernel reinicia.
    let heartbeat = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let boot_instant = std::time::Instant::now();
    let mut watchdog = open_watchdog();
    {
        // ANR (v34): si el bucle lleva 8 s sin dar vuelta (una app
        // atascada), se para el código de la app y el bucle vuelve
        // al Launcher, como «La aplicación no responde» de Android.
        // Antes el watchdog del kernel reiniciaba el móvil entero.
        let hb = heartbeat.clone();
        std::thread::spawn(move || {
            let mut anr_for = u64::MAX;
            loop {
                let last = hb.load(std::sync::atomic::Ordering::Relaxed);
                let now = boot_instant.elapsed().as_secs();
                let stalled = now.saturating_sub(last);
                if stalled >= 8 && last > 0 && anr_for != last {
                    anr_for = last;
                    log_sync(&format!("ANR: bucle principal parado {stalled} s; parando la app"));
                    android2_vm::hang::interrupt();
                }
                if stalled < 15 {
                    if let Some(wd) = watchdog.as_mut() {
                        let _ = wd.write_all(b"\0");
                    }
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }
    marker("04-cargando-launcher");
    let mut touch = Touch::open();
    let bridge = start_bridge();
    // Bootanimation Froyo mientras boot() termina de arrancar;
    // se para y se espera (join) antes de pintar escritorio o
    // error, sin alargar el arranque.
    let mut bootanim = BootAnimation::start(fb.width, fb.height);
    let boot_result = boot(fb.width, fb.height);
    bootanim.stop();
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
    marker("06-launcher-arrancado");
    let mut pending_registered = 0usize;
    // Estado del dedo principal.
    let mut press: Option<(f32, f32)> = None; // origen
    let mut nav_held = false; // dedo sobre la barra de navegación
    let mut last: (f32, f32) = (0.0, 0.0);
    let mut scrolling = false;
    // Arrastre del tirador SlidingDrawer (v30): en el M11 el
    // init solo hacía scroll_at y nunca llamaba a drag_drawer,
    // así que el cajón solo subía de toque. Mientras esto sea
    // true el gesto es del cajón, no del scroll ni del clic.
    let mut drawer_dragging = false;
    let mut scroll_target: (i32, i32) = (0, 0);
    // Velocidad reciente para la inercia al soltar (px/ms).
    let mut move_hist: Vec<(std::time::Instant, f32)> = Vec::new();
    let mut fling_px_frame: f32 = 0.0;
    let mut frames: u64 = 0;
    let mut diag_shown = false;
    let mut prev_pixels: Vec<u32> = Vec::new();
    let mut stat_start = std::time::Instant::now();
    let mut stat_frames: u64 = 0;
    let mut stat_idle: u64 = 0;
    let mut stat_identical: u64 = 0;
    let mut stat_render_ms: f64 = 0.0;
    let mut stat_blit_ms: f64 = 0.0;
    let mut stat_commit_ms: f64 = 0.0;
    let mut stat_touches: u64 = 0;
    let mut idle_streak: u64 = 0;
    // Botón power (v21): encendido -> apagado -> bloqueo ->
    // apagado...; tocar en bloqueo desbloquea al escritorio.
    #[derive(PartialEq, Clone, Copy)]
    enum Screen { On, Off, Locked }
    let mut screen = Screen::On;
    let mut lock_minute: u64 = u64::MAX;
    // Umbral de arrastre: 12dp a la densidad del panel.
    let slop = 12.0 * density_for_width(fb.width);
    let status_h = 35.0 * density_for_width(fb.width); // v26 wider UI bar
    // Barra de navegación: 64dp reservados abajo (v26, más
    // ancha); un arrastre que empieza en ella no hace scroll.
    let nav_top = fb.height as f32 - 64.0 * density_for_width(fb.width);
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
        "loop v37: hilos Java reales (AsyncTask fuera de la interfaz), firmware al instante (táctil sin esperar 60 s), dmesg/cat por USB, menú de apagado (power mantenido, recovery), ANR en 8 s en vez de reinicio, red: fallo inmediato sin conexión y DNS con plazo, muestreo de cuelgues por USB, puente USB ASTEROID (asteroid-ctl), botón menú clásico, recientes con inicio mantenido, recursos gráficos vectoriales/nine-patch, arranque interactivo, runtimes en fondo, presupuesto por frame, arrastre tirador cajón, bootanimation fondo negro, estabilidad (sin precarga, multitarea acotada), render nativo {}x{} densidad {}, poll táctil sin sleep fijo, scroll con inercia, barra navegación blanca, batería real",
        fb.width,
        fb.height,
        density_for_width(fb.width)
    ));
    loop {
        let loop_start = std::time::Instant::now();
        heartbeat.store(
            boot_instant.elapsed().as_secs(),
            std::sync::atomic::Ordering::Relaxed,
        );
        reap_zombies();
        if std::time::Instant::now() >= battery_next {
            battery_next = std::time::Instant::now() + Duration::from_secs(2);
            let now_battery = read_battery();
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
        if android2_vm::hang::take_interrupt() {
            let fg = vm.foreground_activity().unwrap_or("-").to_string();
            log_sync(&format!("ANR: {fg} no respondía; parada y vuelta al Launcher"));
            press = None;
            scrolling = false;
            fling_px_frame = 0.0;
            match vm.press_home() {
                Ok(what) => log(&format!("ANR: {what}")),
                Err(e) => log(&format!("ANR: inicio bloqueado: {e:?}")),
            }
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
                        let px = if prev_pixels.len() == fb.width * fb.height {
                            prev_pixels.clone()
                        } else {
                            vec![0xff00_0000u32; fb.width * fb.height]
                        };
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
                                log_fast(&format!("puente: abrir {pkg} bloqueado: {e:?}"));
                                inc.reply(Response::Err(format!("{pkg}: {e:?}")));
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
                        if screen == Screen::On {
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
                            let black = vec![0xff00_0000u32; fb.width * fb.height];
                            fb.blit(&black);
                            prev_pixels = black;
                            sleep_display();
                            screen = Screen::Off;
                            log("power: pantalla bloqueada y apagada");
                        }
                        Screen::Off => {
                            wake_display();
                            let px = lock_framebuffer(fb.width, fb.height);
                            fb.blit(&px);
                            prev_pixels = px;
                            lock_minute = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs() / 60)
                                .unwrap_or(0);
                            screen = Screen::Locked;
                            log("power: pantalla de bloqueo");
                        }
                    }
                    continue;
                }
                (Screen::Off, _) => continue,
                (Screen::Locked, TouchEvent::Down(..)) => {
                    screen = Screen::On;
                    press = None;
                    // Repintado completo del escritorio: el frame
                    // anterior es la pantalla de bloqueo.
                    if let Some(frame) = vm.render_gui(fb.width, fb.height) {
                        fb.blit(&frame.pixels);
                        prev_pixels = frame.pixels;
                    } else {
                        prev_pixels = Vec::new();
                    }
                    log("desbloqueado al tocar");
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
                }
                TouchEvent::Up(..) | TouchEvent::PrimarySwitch(..) if nav_held => {
                    nav_held = false;
                    match vm.nav_touch_up() {
                        Ok(Some(what)) => log_fast(&format!("navegación: {what}")),
                        Ok(None) => {}
                        Err(e) => log_fast(&format!("navegación bloqueada: {e:?}")),
                    }
                }
                TouchEvent::Move(..) if nav_held => {}
                TouchEvent::Down(x, y) => {
                    press = Some((x, y));
                    last = (x, y);
                    scrolling = false;
                    drawer_dragging = false;
                    fling_px_frame = 0.0;
                    move_hist.clear();
                    move_hist.push((std::time::Instant::now(), y));
                }
                TouchEvent::Move(x, y) => {
                    if let Some((px, py)) = press {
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
                            scroll_target = (px as i32, py as i32);
                            last = (x, y);
                        }
                        if scrolling {
                            let dy = (last.1 - y).round() as i32;
                            if dy != 0 {
                                vm.scroll_at(scroll_target.0, scroll_target.1, dy);
                            }
                            last = (x, y);
                            let now = std::time::Instant::now();
                            move_hist.push((now, y));
                            move_hist.retain(|(t, _)| now.duration_since(*t).as_millis() < 100);
                        }
                    }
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
                                Err(e) => log(&format!("click ({cx},{cy}) bloqueado: {e:?}")),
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
                android2_vm::gui::PowerAction::PowerOff => ("off", "Apagando..."),
                android2_vm::gui::PowerAction::Reboot => ("normal", "Reiniciando..."),
                android2_vm::gui::PowerAction::Recovery => ("recovery", "Reiniciando en modo recovery..."),
            };
            power_message(fb, text);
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
        if screen != Screen::On {
            // Apagado/bloqueado: no renderizar apps. En bloqueo
            // solo se repinta el reloj cuando cambia el minuto.
            if screen == Screen::Locked {
                let minute = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() / 60)
                    .unwrap_or(0);
                if minute != lock_minute {
                    lock_minute = minute;
                    let px = lock_framebuffer(fb.width, fb.height);
                    fb.blit(&px);
                    prev_pixels = px;
                }
            }
            last_pass = std::time::Instant::now();
            touch.wait(if injected.is_empty() && waiting.is_empty() { 50 } else { 8 });
            continue;
        }
        let t_render = std::time::Instant::now();
        let rendered = match std::panic::catch_unwind(
            std::panic::AssertUnwindSafe(|| vm.render_gui_if_needed(fb.width, fb.height)),
        ) {
            Ok(r) => r,
            Err(_) => {
                log_sync("PANIC en render: recuperando al Launcher");
                let _ = vm.press_home();
                prev_pixels = Vec::new();
                android2_vm::FrameState::NoContent
            }
        };
        let render_ms = t_render.elapsed().as_secs_f64() * 1000.0;
        last_pass = std::time::Instant::now();
        let mut presented = false;
        match rendered {
            android2_vm::FrameState::Drawn(frame) => {
                diag_shown = false;
                idle_streak = 0;
                stat_render_ms += render_ms;
                match dirty_rect(&prev_pixels, &frame.pixels, fb.width, fb.height) {
                    None => {
                        stat_identical += 1;
                        prev_pixels = frame.pixels;
                    }
                    Some(rect) => {
                        let (blit_ms, commit_ms) = fb.blit_rect(&frame.pixels, rect);
                        stat_blit_ms += blit_ms;
                        stat_commit_ms += commit_ms;
                        prev_pixels = frame.pixels;
                        frames += 1;
                        stat_frames += 1;
                        presented = true;
                    }
                }
                if frames == 1 {
                    marker("07-primer-frame-launcher");
                    log("primer frame del Launcher presentado (escritorio directo, sin colores)");
                }
            }
            android2_vm::FrameState::Unchanged => {
                stat_idle += 1;
                idle_streak += 1;
            }
            android2_vm::FrameState::NoContent => {
                idle_streak += 1;
                if !diag_shown {
                    diag_shown = true;
                    log_sync("render sin content view: pintando error una vez");
                    let px = error_framebuffer(
                        "Launcher arrancó pero no hay content view (setContentView no llegó). Log en cache/android2rust/init.log",
                        fb.width, fb.height,
                    );
                    fb.blit(&px);
                    prev_pixels = px;
                }
            }
        }
        if stat_start.elapsed() >= Duration::from_secs(5) {
            let secs = stat_start.elapsed().as_secs_f64();
            log(&format!(
                "fps v26: {:.1} presentados/s, {} vueltas sin cambio, {} idénticos, {} eventos táctiles, render medio {:.1} ms, blit medio {:.1} ms, commit medio {:.1} ms",
                stat_frames as f64 / secs, stat_idle, stat_identical, stat_touches,
                if stat_frames + stat_identical > 0 {
                    stat_render_ms / (stat_frames + stat_identical) as f64
                } else { 0.0 },
                if stat_frames > 0 { stat_blit_ms / stat_frames as f64 } else { 0.0 },
                if stat_frames > 0 { stat_commit_ms / stat_frames as f64 } else { 0.0 }
            ));
            stat_start = std::time::Instant::now();
            stat_frames = 0;
            stat_idle = 0;
            stat_identical = 0;
            stat_touches = 0;
            stat_render_ms = 0.0;
            stat_blit_ms = 0.0;
            stat_commit_ms = 0.0;
        }
        // Runtimes diferidos (v31): un registro por vuelta y
        // solo sin dedo encima, entre frames. El parseo ya vino
        // hecho del hilo de fondo; aquí solo se carga el DEX en
        // la VM. Táctil y barra de estado siguen vivos entre
        // registro y registro.
        if press.is_none() && pending_registered < pending_total {
            if let Ok(apk) = pending_rx.try_recv() {
                let t = std::time::Instant::now();
                register_runtime(&mut vm, &apk);
                pending_registered += 1;
                log(&format!(
                    "runtime registrado en fondo {pending_registered}/{pending_total}: {} ({} ms)",
                    apk.manifest.package,
                    t.elapsed().as_millis()
                ));
                if pending_registered == pending_total {
                    log("todas las apps registradas; arranque completo");
                }
            }
        }
        // Ritmo: si presentamos, esperar a ~16 ms desde el inicio
        // de la vuelta (60 fps) durmiendo en poll: un toque
        // despierta antes y se procesa sin esperar al frame.
        // Quieto: poll largo, el dedo despierta al instante.
        let timeout_ms = if presented {
            let elapsed = loop_start.elapsed().as_millis() as i32;
            (16 - elapsed).clamp(0, 16)
        } else if press.is_some() || fling_px_frame != 0.0 {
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
            touch.wait((timeout_ms - used).max(0));
        } else {
            touch.wait(timeout_ms);
        }
    }
}

/// Montajes mínimos y log: lo primero, sin vibraciones ni LED.
fn first_signal() {
    unsafe { libc::fcntl(1, libc::F_SETFL, libc::O_NONBLOCK) };
    mount("proc", "/proc", "proc");
    mount("sysfs", "/sys", "sysfs");
    mount("devtmpfs", "/dev", "devtmpfs");
    log("android2-rust init v26: PID 1 vivo, arranque directo al escritorio con barra de navegación");
}

fn main() {
    first_signal();
    std::panic::set_hook(Box::new(|info| {
        log(&format!("PANIC hook: {info}"));
    }));
    // Pila grande: el intérprete Dalvik recursa por llamada Java.
    let child = std::thread::Builder::new()
        .name("android2-system".into())
        .stack_size(64 * 1024 * 1024)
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
    use super::{dirty_rect, map_axis, read_battery_in};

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
        std::fs::write(bat.join("capacity"), "999
").unwrap();
        assert_eq!(read_battery_in(&root), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
