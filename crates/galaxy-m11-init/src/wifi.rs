//! Wi-Fi del M11: encender el chip (Qualcomm Pronto) con el
//! controlador y el firmware que trae el propio teléfono, y comprobar que
//! aparece `wlan0`. De conectarse se encarga `station`.
//!
//! Todo se monta de solo lectura. Si el intento anterior no llegó a acabar
//! (el núcleo se reinició), en este arranque no se repite.
use std::fs;
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const DRIVER: &str = "/vendor/lib/modules/pronto_wlan.ko";

fn say(msg: &str) { crate::log_sync(&format!("wifi: {msg}")); }

fn numbers(dev: &Path) -> Option<(u32, u32)> {
    let text = fs::read_to_string(dev).ok()?;
    let (a, b) = text.trim().split_once(':')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

pub(super) fn node(path: &str, kind: libc::mode_t, dev: &Path) -> io::Result<()> {
    if Path::new(path).exists() { return Ok(()); }
    let (major, minor) = numbers(dev).ok_or_else(|| io::Error::other(format!("no está {}", dev.display())))?;
    if unsafe { libc::mknod(crate::cstr(path).as_ptr(), kind | 0o600, libc::makedev(major as _, minor as _)) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Carpeta en sysfs de la partición con ese nombre exacto.
pub(super) fn partition(blocks: &Path, name: &str) -> Option<PathBuf> {
    let wanted = format!("PARTNAME={name}");
    fs::read_dir(blocks).ok()?.flatten().map(|e| e.path())
        .find(|p| fs::read_to_string(p.join("uevent")).is_ok_and(|s| s.lines().any(|l| l.trim() == wanted)))
}

pub(super) fn mount_ro(name: &str, target: &str, fstype: &str, options: &str) -> io::Result<()> {
    if crate::is_mounted(target) { return Ok(()); }
    let dir = partition(Path::new("/sys/class/block"), name).ok_or_else(|| io::Error::other("no existe la partición"))?;
    let device = format!("/dev/block-{name}");
    node(&device, libc::S_IFBLK, &dir.join("dev"))?;
    let _ = fs::create_dir_all(target);
    let flags = libc::MS_RDONLY | libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOATIME;
    let [device, target, fstype, options] = [device.as_str(), target, fstype, options].map(crate::cstr);
    if unsafe { libc::mount(device.as_ptr(), target.as_ptr(), fstype.as_ptr(), flags, options.as_ptr().cast()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn load_driver() -> io::Result<()> {
    let file = fs::File::open(DRIVER)?;
    if unsafe { libc::syscall(libc::SYS_finit_module, file.as_raw_fd(), c"".as_ptr(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Enciende el chip. Tarda unos segundos: va en su propio hilo, con
/// `/vendor` ya montado.
pub(super) fn start() {
    let trial = match crate::trial::begin("wifi", 2) {
        Ok(Some(t)) => t,
        Ok(None) => {
            say("dos intentos seguidos no terminaron: espera a que se encienda en Ajustes");
            crate::station::wait_for_switch();
            match crate::trial::begin("wifi", 2) { Ok(Some(t)) => t, _ => return say("no se enciende") }
        }
        Err(e) => return say(&format!("sin sitio para la marca de seguridad ({e}): no se enciende")),
    };
    if !bring_up() { return trial.passed(); }
    // Buscar redes también es parte de la prueba.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(8));
        trial.passed();
    });
    crate::station::run();
}

fn no(msg: &str) -> bool { say(msg); false }

/// Firmware de los chips y su calibración de fábrica.
pub(super) fn mount_firmware() {
    for (name, target, fstype, options) in [
        ("apnhlos", "/vendor/firmware_mnt", "vfat", "shortname=lower"),
        ("persist", "/mnt/vendor/persist", "ext4", "noload"),
    ] {
        match mount_ro(name, target, fstype, options) {
            Ok(()) => say(&format!("{target} montado, solo lectura")),
            Err(e) => say(&format!("{target}: {e}")),
        }
    }
}

/// Cierto si aparece la tarjeta.
fn bring_up() -> bool {
    for name in ["wcnss_wlan", "wcnss_ctrl"] {
        if let Err(e) = node(&format!("/dev/{name}"), libc::S_IFCHR, &Path::new("/sys/class/wcnss").join(name).join("dev")) {
            return no(&format!("/dev/{name}: {e}"));
        }
    }
    // Abrirlo arranca el procesador del chip, que pide su firmware.
    let chip = match fs::OpenOptions::new().read(true).write(true).open("/dev/wcnss_wlan") {
        Ok(f) => f,
        Err(e) => return no(&format!("el chip no arranca: {e}")),
    };
    say("chip encendido");
    std::thread::sleep(Duration::from_secs(2));
    match load_driver() {
        Ok(()) => say("controlador cargado"),
        Err(e) if e.raw_os_error() == Some(libc::EEXIST) => say("el controlador ya estaba"),
        Err(e) => return no(&format!("el controlador no carga: {e}")),
    }
    let started = Instant::now();
    let card = Path::new("/sys/class/net/wlan0");
    while !card.exists() && started.elapsed() < Duration::from_secs(20) { std::thread::sleep(Duration::from_millis(200)); }
    let ready = card.exists();
    if ready {
        say(&format!("wlan0 listo en {} ms", started.elapsed().as_millis()));
    } else {
        say("wlan0 no aparece tras 20 s");
    }
    // El chip se apaga si nadie lo tiene abierto.
    std::mem::forget(chip);
    ready
}

/// `/system` es la raíz del Android del teléfono: lo suyo está un nivel más
/// adentro y, sin esto, `/system/bin` es un enlace a sí mismo.
pub(super) fn system_inside(mounted: &str) -> bool {
    let inner = format!("{mounted}/system");
    if !Path::new(&inner).join("bin").is_dir() { return false; }
    let (from, to) = (crate::cstr(&inner), crate::cstr(mounted));
    unsafe { libc::mount(from.as_ptr(), to.as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null()) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encuentra_la_particion_por_su_nombre_exacto() {
        let root = std::env::temp_dir().join(format!("a2r-wifi-{}", std::process::id()));
        for (dir, name) in [("mmcblk0p54", "persist"), ("mmcblk0p66", "persistent")] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("uevent"), format!("MAJOR=179\nPARTNAME={name}\n")).unwrap();
        }
        fs::write(root.join("mmcblk0p54/dev"), "179:54\n").unwrap();
        let found = partition(&root, "persist").unwrap();
        assert!(found.ends_with("mmcblk0p54"));
        assert_eq!(numbers(&found.join("dev")), Some((179, 54)));
        assert!(partition(&root, "efs").is_none());
        fs::remove_dir_all(&root).unwrap();
    }
}
