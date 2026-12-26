//! Actualizaciones desde Ajustes: el relevo al arrancar y la descarga desde
//! las releases de GitHub. Las reglas y los archivos los lleva `asteroid-ota`.
use asteroid_ota::json::Json;
use asteroid_ota::release::{accept, candidates, open_manifest, Candidate, Manifest};
use asteroid_ota::store::{Boot, Fetch, Store};
use asteroid_ota::KEY;
use asteroid_vm::update::{self, Command, Phase};
use asteroid_vm::wifi::{self, Link};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Versión del arranque que cedió el paso a la que corre.
const BOOT_VERSION: &str = "A2R_ARRANQUE";
const RELEASES: &str = "https://api.github.com/repos/rdr-retro/galaxy-m11-init/releases?per_page=100";
const PAGES: u32 = 5;
const TRIES: u32 = 6;

/// Ocupado mientras se entrega un firmware al núcleo.
pub(super) static FIRMWARE: Mutex<()> = Mutex::new(());
/// Ya se ha visto el escritorio: apagar ahora no es un arranque fallido.
static DESKTOP: AtomicBool = AtomicBool::new(false);
/// Señales de vida del bucle principal, una cada dos segundos.
static BEATS: AtomicU32 = AtomicU32::new(0);
/// Las que hacen falta para dar por buena la versión.
const ENOUGH: u32 = 12;

pub(super) fn beat() { BEATS.fetch_add(1, Relaxed); }

pub(super) fn version() -> u32 { crate::version!().parse().expect("número de versión") }

fn say(msg: &str) { crate::log(&format!("actualizaciones: {msg}")); }

fn store() -> Store { Store::new(Path::new(crate::SYSTEM_DIR)) }

fn boot_version() -> Option<u32> { std::env::var(BOOT_VERSION).ok()?.parse().ok() }

/// Cede el paso a la versión descargada, si la hay y vale. Solo vuelve si
/// tiene que seguir este mismo programa.
pub(super) fn relay() {
    if boot_version().is_some() { return; }
    let start = Instant::now();
    let Boot::Go { version, init } = store().choose(self::version(), &KEY, &mut |m| say(m)) else { return };
    crate::log_sync(&format!("actualizaciones: sigue la v{version} ({} ms)", start.elapsed().as_millis()));
    let _quiet = FIRMWARE.lock().unwrap_or_else(|e| e.into_inner());
    let error = std::process::Command::new(init).env(BOOT_VERSION, self::version().to_string()).exec();
    say(&format!("la v{version} no se puede ejecutar: {error}"));
}

/// Las apps del sistema: las de la versión en marcha mandan sobre las de base.
pub(super) fn apps(base: &Path) -> Vec<PathBuf> {
    let mut out = if boot_version().is_some() { crate::apks_in(&store().dir(version()).join("apps")) } else { Vec::new() };
    let names: Vec<String> = out.iter().map(|p| crate::apk_name(p)).collect();
    // La ROM base conserva Camera2 para poder volver a una OTA anterior.
    // La cámara propia de la OTA sustituye también su segundo nombre.
    let camera = names.iter().any(|name| name == "camera.apk");
    out.extend(crate::apks_in(base).into_iter().filter(|p| {
        let name = crate::apk_name(p);
        !names.contains(&name) && !(camera && name == "z17-camera2.apk")
    }));
    out
}

/// Se apaga o se reinicia por las buenas.
pub(super) fn closing() { if DESKTOP.load(Relaxed) { store().healthy(); } }

struct Net;
impl Fetch for Net {
    fn fetch(&self, url: &str, from: u64, sink: &mut dyn FnMut(u64, &[u8]) -> io::Result<()>) -> Result<(), String> {
        asteroid_vm::http::download(url, from, sink)
    }
}

struct Found { release: Candidate, manifest: Manifest, raw: Vec<u8>, signature: Vec<u8> }

/// Con el escritorio ya en pantalla.
pub(super) fn start() {
    DESKTOP.store(true, Relaxed);
    let (store, me) = (store(), version());
    let orders = update::offer(me, store.failed());
    if store.current() > me { update::set(Phase::Ready { version: store.current() }); }
    std::thread::Builder::new().name("actualizaciones".into()).spawn(move || {
        // Un minuto sin caerse, y con la pantalla atendida: esta versión vale.
        let mut steady = Instant::now() + Duration::from_secs(60);
        let mut settled = false;
        let mut found: Option<Found> = None;
        loop {
            let order = orders.recv_timeout(if settled { Duration::from_secs(3600) } else { steady.saturating_duration_since(Instant::now()) });
            if !settled && Instant::now() >= steady && BEATS.load(Relaxed) < ENOUGH { steady = Instant::now() + Duration::from_secs(10); }
            if !settled && Instant::now() >= steady {
                settled = true;
                store.healthy();
                store.clean(me, None);
                say(&format!("la v{me} arranca bien (arranque v{})", boot_version().unwrap_or(me)));
            }
            match order {
                Ok(Command::Check) => {
                    update::set(Phase::Checking);
                    found = None;
                    update::set(match check(&store, me) {
                        Ok(Some(f)) => {
                            let bytes = store.missing(&f.manifest).iter().map(|i| i.download).sum();
                            let phase = Phase::Found { version: f.manifest.version, notes: f.manifest.notes.clone(), bytes };
                            found = Some(f);
                            phase
                        }
                        Ok(None) => Phase::UpToDate,
                        Err(e) => { say(&e); Phase::Failed(e) }
                    });
                }
                Ok(Command::Download) => {
                    let Some(f) = &found else { continue };
                    let version = f.manifest.version;
                    update::set(match download(&store, f, me) {
                        Ok(()) => { say(&format!("v{version} lista: falta reiniciar")); Phase::Ready { version } }
                        Err(e) => { say(&e); Phase::Failed(e) }
                    });
                }
                Ok(Command::Restart) => if store.current() > me { crate::system_reboot("restart") },
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
        }
    }).ok();
}

fn online() -> Result<(), String> {
    if !matches!(wifi::state().link, Link::Up { .. }) && std::process::id() == 1 { return Err("Conéctate antes a una red Wi-Fi".into()); }
    // Con la hora mal, ningún certificado parece válido.
    crate::clock::sync();
    Ok(())
}

fn check(store: &Store, me: u32) -> Result<Option<Found>, String> {
    online()?;
    let boot = boot_version().unwrap_or(me);
    for page in 1..=PAGES {
        let text = Net.small(&format!("{RELEASES}&page={page}"), 8 << 20).map_err(|e| format!("No se puede consultar la lista: {e}"))?;
        let text = String::from_utf8_lossy(&text);
        let list = candidates(&text, me).ok_or("La lista de versiones no se entiende")?;
        for release in list {
            // La que ya se tuvo que retirar no se ofrece otra vez.
            if release.version == store.failed() { continue; }
            match open(&release, me, boot) {
                Ok(f) => return Ok(Some(f)),
                Err(e) => say(&format!("{} descartada: {e}", release.tag)),
            }
        }
        if Json::parse(&text).is_none_or(|j| j.list().len() < 100) { break; }
    }
    Ok(None)
}

fn open(release: &Candidate, me: u32, boot: u32) -> Result<Found, String> {
    let get = |name: String, limit| Net.small(release.url(&name).ok_or("incompleta")?, limit);
    let raw = get(format!("{}.json", release.tag), 256 << 10)?;
    let signature = get(format!("{}.json.sig", release.tag), 64)?;
    let manifest = open_manifest(&raw, &signature, &KEY)?;
    accept(release, &manifest, me, boot)?;
    Ok(Found { release: release.clone(), manifest, raw, signature })
}

fn free_space() -> u64 {
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(crate::cstr(crate::SYSTEM_DIR).as_ptr(), &mut s) } != 0 { return 0; }
    s.f_bavail as u64 * s.f_frsize as u64
}

fn download(store: &Store, f: &Found, me: u32) -> Result<(), String> {
    let version = f.manifest.version;
    let mut last = String::new();
    let mut best = 0;
    let mut tries = 0;
    while tries < TRIES {
        if tries > 0 { std::thread::sleep(Duration::from_secs(4)); }
        tries += 1;
        if let Err(e) = online() { last = e; continue; }
        let mut reached = 0;
        let mut shown = Instant::now() - Duration::from_secs(1);
        let done = store.install(&f.manifest, (&f.raw, &f.signature), &|n| f.release.url(n).map(str::to_string), &Net, me, free_space(), &mut |done, total| {
            reached = done;
            if shown.elapsed() >= Duration::from_millis(200) || done == total {
                shown = Instant::now();
                update::set(Phase::Downloading { version, done, total });
            }
            Ok(())
        });
        match done {
            Ok(()) => return Ok(()),
            Err(e) => { say(&format!("intento {tries}: {e}")); last = e; }
        }
        // Mientras avance, no se rinde.
        if reached > best { best = reached; tries = 0; }
        if last.contains("libres") { break; }
    }
    Err(last)
}
