//! Sonido del M11, primera parte: cargar los controladores que trae el propio
//! teléfono, arrancar el procesador de audio y comprobar que aparece la
//! tarjeta. Tocar algo por ella es otro paso.
use std::fs;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::time::{Duration, Instant};

const MODULES: &str = "/vendor/lib/modules";

fn say(msg: &str) { crate::log_sync(&format!("audio: {msg}")); }

/// Los de audio, en el orden en que los carga Android.
fn wanted(list: &str) -> Vec<&str> {
    list.lines().map(str::trim).filter(|l| l.starts_with("audio_") && l.ends_with(".ko")).collect()
}

/// Lo que hay que cargar antes que `name`, según `modules.dep` (lo último
/// de la línea es lo primero que hace falta), y él al final.
fn chain<'a>(deps: &'a str, name: &'a str) -> Vec<&'a str> {
    let file = |p: &'a str| p.rsplit('/').next().unwrap_or(p);
    let line = deps.lines().filter_map(|l| l.split_once(':')).find(|(m, _)| file(m.trim()) == name);
    let mut all: Vec<&str> = line.map_or(Vec::new(), |(_, d)| d.split_whitespace().rev().map(file).collect());
    all.push(name);
    all
}

fn load(name: &str) -> std::io::Result<()> {
    let file = fs::File::open(format!("{MODULES}/{name}"))?;
    if unsafe { libc::syscall(libc::SYS_finit_module, file.as_raw_fd(), c"".as_ptr(), 0) } == 0 { return Ok(()); }
    match std::io::Error::last_os_error() {
        e if e.raw_os_error() == Some(libc::EEXIST) => Ok(()),
        e => Err(e),
    }
}

/// Sin `devtmpfs` los nodos de `/dev/snd` hay que crearlos.
fn nodes() -> Vec<String> {
    let _ = fs::create_dir_all("/dev/snd");
    let mut made = Vec::new();
    for e in fs::read_dir("/sys/class/sound").into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(dev) = fs::read_to_string(e.path().join("dev")) else { continue };
        let Some((Ok(major), Ok(minor))) = dev.trim().split_once(':').map(|(a, b)| (a.parse::<u32>(), b.parse::<u32>())) else { continue };
        let path = crate::cstr(&format!("/dev/snd/{name}"));
        unsafe { libc::mknod(path.as_ptr(), libc::S_IFCHR | 0o600, libc::makedev(major as _, minor as _)) };
        made.push(name);
    }
    made
}

/// Va en su propio hilo, con `/vendor` y su firmware ya montados.
pub(super) fn start() {
    match crate::trial::begin("audio", 2) {
        Ok(Some(trial)) => { bring_up(); trial.passed(); }
        Ok(None) => say("dos intentos seguidos no terminaron: esta vez no se enciende"),
        Err(e) => say(&format!("sin sitio para la marca de seguridad ({e}): no se enciende")),
    }
}

fn bring_up() {
    let list = match fs::read_to_string(format!("{MODULES}/modules.load")) {
        Ok(l) => l,
        Err(e) => return say(&format!("sin lista de controladores: {e}")),
    };
    let deps = fs::read_to_string(format!("{MODULES}/modules.dep")).unwrap_or_default();
    let (mut good, mut bad) = (0, Vec::new());
    let mut done = std::collections::HashSet::new();
    for name in wanted(&list).into_iter().flat_map(|n| chain(&deps, n)) {
        if !done.insert(name) { continue; }
        match load(name) { Ok(()) => good += 1, Err(e) => bad.push(format!("{name}: {e}")) }
    }
    say(&format!("{good} controladores cargados{}", if bad.is_empty() { String::new() } else { format!("; no cargan {}", bad.join(", ")) }));
    if let Err(e) = fs::write("/sys/kernel/boot_adsp/boot", "1") { say(&format!("el procesador de audio no arranca: {e}")); }
    let started = Instant::now();
    let cards = || fs::read_to_string("/proc/asound/cards").unwrap_or_default();
    while !cards().contains('[') && started.elapsed() < Duration::from_secs(20) { std::thread::sleep(Duration::from_millis(250)); }
    let found = cards();
    if !found.contains('[') { return say("no aparece ninguna tarjeta tras 20 s"); }
    say(&format!("tarjeta en {} ms: {}", started.elapsed().as_millis(), found.split_whitespace().collect::<Vec<_>>().join(" ")));
    say(&format!("{} nodos en /dev/snd", nodes().len()));
}

#[cfg(test)]
mod tests {
    #[test]
    fn primero_lo_que_hace_falta() {
        let deps = "/v/audio_adsp.ko: /v/audio_apr.ko /v/audio_aviso.ko\n/v/audio_aviso.ko:\n";
        assert_eq!(super::chain(deps, "audio_adsp.ko"), ["audio_aviso.ko", "audio_apr.ko", "audio_adsp.ko"]);
        assert_eq!(super::chain(deps, "audio_aviso.ko"), ["audio_aviso.ko"]);
        assert_eq!(super::chain(deps, "otro.ko"), ["otro.ko"]);
    }

    #[test]
    fn solo_los_de_audio_y_en_su_orden() {
        assert_eq!(super::wanted("audio_apr.ko\npronto_wlan.ko\naudio_q6.ko\n"), ["audio_apr.ko", "audio_q6.ko"]);
    }
}
