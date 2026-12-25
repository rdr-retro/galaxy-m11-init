//! Diagnóstico bajo demanda desde el hilo USB del init. No se monta nada
//! en /vendor ni se ejecutan binarios del fabricante. Linux 4.9, UAPI
//! linux/dm-ioctl.h: un mapa lineal de solo lectura por partición LP.

use crate::lp::{self, Partition};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

// /dev está en el ramdisk del M11. Crear un directorio exclusivo, nunca
// reutilizar nodos existentes ni seguir enlaces aportados por el cliente.
const DIR: &str = "/dev/asteroid-probe";
const ROOT: &str = "/dev/asteroid-probe/fs";
const BLOCK: &str = "/dev/asteroid-probe/part";
const CONTROL: &str = "/dev/asteroid-probe/control";
const SUPER: &str = "/dev/asteroid-probe/super";

fn read_dev(sysfs: &Path) -> io::Result<(u32, u32)> {
    let dev = fs::read_to_string(sysfs.join("dev"))?;
    dev.trim()
        .split_once(':')
        .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
        .ok_or_else(|| io::Error::other("major:minor inválido"))
}

fn make_node(path: &str, kind: libc::mode_t, id: (u32, u32)) -> io::Result<()> {
    let dev = libc::makedev(id.0 as _, id.1 as _);
    if unsafe { libc::mknod(crate::cstr(path).as_ptr(), kind | 0o400, dev) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// Tamaños en bytes en ARM64 y x86_64. ioctl copia el búfer sin exigir
// alineación al usuario. dm_target_spec.next sí debe ser múltiplo de 8.
const HEADER: usize = 312;
const TARGET: usize = 40;
const READONLY: u32 = 1;
const CREATE: u32 = 3;
const REMOVE: u32 = 4;
const RESUME: u32 = 6;
const LOAD: u32 = 9;

fn table(source: (u32, u32), extents: &[(u64, u64)]) -> io::Result<Vec<u8>> {
    let mut buf = vec![0; HEADER];
    let mut sector = 0u64;
    for &(offset, bytes) in extents {
        if bytes == 0 || (bytes | offset) % 512 != 0 {
            return Err(io::Error::other("tramo no alineado a 512 bytes"));
        }
        let params = format!("{}:{} {}", source.0, source.1, offset / 512);
        let size = (TARGET + params.len() + 1).next_multiple_of(8);
        let start = buf.len();
        buf.resize(start + size, 0);
        let target = &mut buf[start..];
        target[0..8].copy_from_slice(&sector.to_ne_bytes());
        target[8..16].copy_from_slice(&(bytes / 512).to_ne_bytes());
        target[20..24].copy_from_slice(&(size as u32).to_ne_bytes());
        target[24..30].copy_from_slice(b"linear");
        target[TARGET..TARGET + params.len()].copy_from_slice(params.as_bytes());
        sector = sector
            .checked_add(bytes / 512)
            .ok_or_else(|| io::Error::other("mapa excesivo"))?;
    }
    buf[20..24].copy_from_slice(&(extents.len() as u32).to_ne_bytes());
    buf[28..32].copy_from_slice(&READONLY.to_ne_bytes());
    Ok(buf)
}

fn dm(control: &File, cmd: u32, mut buf: Vec<u8>) -> io::Result<u64> {
    let size = buf.len() as u32;
    buf[..4].copy_from_slice(&4u32.to_ne_bytes()); // ABI 4.0.0
    buf[12..16].copy_from_slice(&size.to_ne_bytes());
    buf[16..20].copy_from_slice(&(HEADER as u32).to_ne_bytes());
    let name = b"asteroid-camera-ro";
    buf[48..48 + name.len()].copy_from_slice(name);
    // _IOWR(0xfd, cmd, struct dm_ioctl)
    let request = 0xc000_fd00u32 | ((HEADER as u32) << 16) | cmd;
    if unsafe { libc::ioctl(control.as_raw_fd(), request as _, buf.as_mut_ptr()) } != 0 {
        return Err(io::Error::other(format!(
            "dm ioctl {cmd}: {}",
            io::Error::last_os_error()
        )));
    }
    let mut bytes = [0; 8];
    bytes.copy_from_slice(&buf[40..48]);
    Ok(u64::from_ne_bytes(bytes))
}

const FLAGS: libc::c_ulong =
    libc::MS_RDONLY | libc::MS_NOEXEC | libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOATIME;

fn mounted_inventory() -> io::Result<String> {
    let node = File::open(BLOCK)?;
    let mut ro = 0i32;
    // BLKROGET sobre el mapa ya activo. Si no es de solo lectura, parar.
    if unsafe { libc::ioctl(node.as_raw_fd(), 0x125e, &mut ro) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if ro != 1 {
        return Err(io::Error::other("dm no ha activado solo lectura"));
    }
    let root = crate::cstr(ROOT);
    // MS_RDONLY por sí solo permite la reproducción del journal de ext4.
    if unsafe {
        libc::mount(
            crate::cstr(BLOCK).as_ptr(),
            root.as_ptr(),
            c"ext4".as_ptr(),
            FLAGS,
            c"noload".as_ptr().cast(),
        )
    } != 0
    {
        return Err(io::Error::other(format!(
            "ext4 ro,noload: {}",
            io::Error::last_os_error()
        )));
    }
    let report = inventory(Path::new(ROOT));
    if unsafe { libc::umount2(root.as_ptr(), libc::MNT_DETACH) } != 0 {
        return Err(io::Error::other(format!(
            "desmontar: {}",
            io::Error::last_os_error()
        )));
    }
    report
}

fn inspect_partition(control: &File, source: (u32, u32), part: &Partition) -> io::Result<String> {
    let targets = table(source, &part.extents)?;
    // Si CREATE falla (p. ej. colisión de nombres), nunca tocar ese mapa.
    let dev = dm(control, CREATE, vec![0; HEADER])?;
    let result = (|| {
        dm(control, LOAD, targets)?;
        dm(control, RESUME, vec![0; HEADER])?;
        make_node(
            BLOCK,
            libc::S_IFBLK,
            (libc::major(dev) as u32, libc::minor(dev) as u32),
        )?;
        let report = mounted_inventory();
        fs::remove_file(BLOCK)?;
        report
    })();
    let mut remove = vec![0; HEADER];
    // Dejar que el kernel retire el mapa al cerrarse la última referencia.
    remove[28..32].copy_from_slice(&(1u32 << 17).to_ne_bytes()); // DM_DEFERRED_REMOVE
    dm(control, REMOVE, remove)?;
    result
}

fn run() -> Result<String, String> {
    let mut devices = fs::read_dir("/sys/class/block")
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            fs::read_to_string(p.join("uevent"))
                .is_ok_and(|s| s.lines().any(|l| l == "PARTNAME=super"))
        });
    let path = devices.next().ok_or("no hay PARTNAME=super en sysfs")?;
    if devices.next().is_some() {
        return Err("super ambiguo".into());
    }
    let size = fs::read_to_string(path.join("size"))
        .map_err(|e| e.to_string())?
        .trim()
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(512))
        .ok_or("tamaño de super inválido")?;
    let id = read_dev(&path).map_err(|e| e.to_string())?;
    make_node(SUPER, libc::S_IFBLK, id).map_err(|e| format!("nodo super: {e}"))?;
    let file = File::open(SUPER).map_err(|e| format!("abrir super: {e}"))?;
    let parts = lp::read(&file, size)?;
    let dm_id = read_dev(Path::new("/sys/class/misc/device-mapper"))
        .map_err(|e| format!("sysfs dm: {e}"))?;
    make_node(CONTROL, libc::S_IFCHR, dm_id).map_err(|e| format!("nodo dm: {e}"))?;
    let control = File::open(CONTROL).map_err(|e| format!("control dm: {e}"))?;
    fs::create_dir(ROOT).map_err(|e| e.to_string())?;
    let mut report = format!(
        "super {}:{} ({size} bytes), slot 0, ext4 ro,noload\n",
        id.0, id.1
    );
    let mut success = true;
    for name in ["vendor", "odm", "system", "product"] {
        let Some(part) = parts.iter().find(|p| p.name == name) else {
            report += &format!("[{name}] sin partición LP\n");
            if name == "vendor" {
                success = false;
            }
            continue;
        };
        report += &format!("[{name}] {} tramos\n", part.extents.len());
        match inspect_partition(&control, id, part) {
            Ok(files) => report += &files,
            Err(e) => {
                report += &format!("error en {name}: {e}\n");
                success = false;
                if crate::is_mounted(ROOT) {
                    break;
                }
            }
        }
    }
    if success {
        Ok(report)
    } else {
        Err(report)
    }
}

static INSPECT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Sonda v41: inventario automático (hilo de fondo, tras arrancar el
/// escritorio) guardado en /cache/android2rust/camera-probe.txt.
/// Solo lectura: no ejecuta binarios del fabricante ni monta /vendor.
/// Es el paso previo a la mini-capa vendor: saber HAL, proveedor y ABI.
/// Resumen accionable v42: qué hay y qué falta para la mini-capa.
pub(super) fn summarize(report: &str) -> String {
    let has = |needle: &str| report.to_ascii_lowercase().contains(needle);
    let mut out = String::from("RESUMEN CAMARA v42\n");
    for (label, needle) in [
        ("HAL proveedor camara", "camera.provider"),
        ("daemon Qualcomm mm-qcamera", "mm-qcamera"),
        ("hwservicemanager (system)", "hwservicemanager"),
        ("linker bionic", "linker"),
        ("gralloc", "gralloc"),
        ("VINTF camara", "vintf:"),
    ] {
        out += &format!("{label}: {}\n", if has(needle) { "SI" } else { "NO visto" });
    }
    out += if has("camera.provider") {
        "SIGUIENTE: mini-capa vendor (bionic+binder+hwservicemanager+HAL); enviar este archivo a Muse.\n"
    } else {
        "SIGUIENTE: enviar este archivo a Muse; sin proveedor en inventario no se arranca nada a ciegas.\n"
    };
    out
}

pub(super) fn probe_and_store() -> String {
    let report = match inspect() {
        Ok(r) => r,
        Err(e) => e,
    };
    let mut out = String::from("camera-probe v42 (solo lectura, sin ejecutar vendor)\n");
    for node in [
        "/dev/binder",
        "/dev/hwbinder",
        "/dev/vndbinder",
        "/dev/ion",
        "/dev/video0",
        "/dev/media0",
    ] {
        out += &format!(
            "{node}: {}\n",
            if Path::new(node).exists() {
                "presente"
            } else {
                "ausente"
            }
        );
    }
    out += &summarize(&report);
    out += &report;
    // Exportable fácil: cache + SD externa (visible en TWRP/PC).
    let _ = fs::write("/cache/android2rust/camera-probe.txt", &out);
    let _ = fs::write("/external_sd/camera-probe.txt", &out);
    out
}

pub(super) fn inspect() -> Result<String, String> {
    let _guard = INSPECT_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if std::process::id() != 1 {
        return Err("solo disponible en el init del Galaxy M11".into());
    }
    fs::DirBuilder::new()
        .mode(0o700)
        .create(DIR)
        .map_err(|e| format!("{DIR}: {e}"))?;
    let result = run();
    // Nunca borrar recursivamente un punto de montaje.
    for path in [CONTROL, SUPER] {
        let _ = fs::remove_file(path);
    }
    let _ = fs::remove_dir(ROOT);
    if let Err(e) = fs::remove_dir(DIR) {
        return Err(format!(
            "{}\nlimpieza de {DIR}: {e}",
            result.unwrap_or_else(|e| e)
        ));
    }
    result
}

// Solo directorios conocidos. Un enlace absoluto dentro de una partición
// Android no debe sacar la búsqueda del montaje de diagnóstico.
fn inventory(root: &Path) -> io::Result<String> {
    let mut found = Vec::new();
    for dir in [
        "bin",
        "bin/hw",
        "system/bin",
        "lib",
        "lib/hw",
        "lib/camera",
        "lib64",
        "lib64/hw",
        "lib64/camera",
        "etc",
        "etc/init",
        "etc/camera",
        "etc/vintf",
        "etc/vintf/manifest",
        "firmware",
        "etc/firmware",
    ] {
        let mut path = root.to_path_buf();
        let mut skip = false;
        for component in dir.split('/') {
            path.push(component);
            match path.symlink_metadata() {
                Ok(m) if m.is_dir() => (),
                Ok(_) => {
                    skip = true;
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    skip = true;
                    break;
                }
                Err(e) => return Err(e),
            }
        }
        if skip {
            continue;
        }
        for entry in path.read_dir()? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let lower = name.to_ascii_lowercase();
            if !(lower.contains("camera")
                || lower.contains("qcam")
                || lower.contains("chromatix")
                || lower.contains("gralloc")
                || matches!(
                    lower.as_str(),
                    "linker" | "linker64" | "libc.so" | "manifest.xml"
                        | "hwservicemanager" | "servicemanager"
                )
                || dir.ends_with("/camera"))
            {
                continue;
            }
            if !entry.file_type()?.is_file() {
                continue;
            }
            let mut file = File::options()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(entry.path())?;
            let mut prefix = [0; 5];
            let bytes = file.read(&mut prefix)?;
            let info = match &prefix[..bytes] {
                b"\x7fELF\x01" => " ELF32",
                b"\x7fELF\x02" => " ELF64",
                _ => "",
            };
            let clean: String = name.chars().filter(|c| !c.is_control()).collect();
            found.push(format!("{dir}/{clean}{info}\n"));
            // Manifiesto VINTF: líneas de cámara = versión exacta del HAL.
            if clean == "manifest.xml" {
                if let Ok(text) = fs::read_to_string(entry.path()) {
                    for line in text.lines().filter(|l| l.contains("camera")) {
                        let line: String =
                            line.trim().chars().filter(|c| !c.is_control()).collect();
                        found.push(format!("  vintf: {line}\n"));
                    }
                }
            }
            if found.len() >= 512 {
                found.push("… lista limitada a 512 archivos\n".into());
                return Ok(found.concat());
            }
        }
    }
    found.sort_unstable();
    if found.is_empty() {
        return Ok("sin coincidencias en las rutas revisadas\n".into());
    }
    Ok(found.concat())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_only_linear_map_keeps_logical_order() {
        let data = table((259, 40), &[(4096, 8192), (1024, 1024)]).unwrap();
        assert_eq!(&data[28..32], &READONLY.to_ne_bytes());
        assert_eq!(&data[20..24], &2u32.to_ne_bytes());
        let target = &data[HEADER..];
        assert_eq!(&target[24..31], b"linear\0");
        assert_eq!(&target[40..49], b"259:40 8\0");
        let next = u32::from_ne_bytes(target[20..24].try_into().unwrap()) as usize;
        assert_eq!(next % 8, 0);
        assert_eq!(&target[next..next + 8], &16u64.to_ne_bytes());
        assert_eq!(&target[next + 8..next + 16], &2u64.to_ne_bytes());
        assert_eq!(&target[next + 40..next + 49], b"259:40 2\0");
        assert_ne!(FLAGS & libc::MS_RDONLY, 0);
        assert_ne!(FLAGS & libc::MS_NOEXEC, 0);
        assert!(table((259, 40), &[(1, 512)]).is_err());
    }

    #[test]
    fn summary_is_actionable() {
        let s = summarize("bin/hw/android.hardware.camera.provider@2.4-service ELF32\nvintf: camera\n");
        assert!(s.contains("HAL proveedor camara: SI"));
        assert!(s.contains("mini-capa vendor"));
        assert!(summarize("nada").contains("NO visto"));
    }

    #[test]
    fn inventory_reports_both_abis_and_does_not_follow_links() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("asteroid-inventory-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("lib/hw")).unwrap();
        fs::create_dir_all(root.join("bin/hw")).unwrap();
        fs::write(root.join("lib/hw/camera.so"), b"\x7fELF\x01").unwrap();
        fs::write(root.join("bin/hw/camera.provider"), b"\x7fELF\x02").unwrap();
        fs::write(root.join("lib/other.so"), b"other").unwrap();
        symlink(root.join("lib"), root.join("lib64")).unwrap();
        symlink(root.join("lib/other.so"), root.join("lib/camera.fake")).unwrap();
        let report = inventory(&root).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            report,
            "bin/hw/camera.provider ELF64\nlib/hw/camera.so ELF32\n"
        );
    }
}
