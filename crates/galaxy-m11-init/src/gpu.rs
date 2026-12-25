//! GPU del M11 (Adreno 506): lanza el motor de dibujo, un programa de 32 bits
//! que usa los controladores que trae el propio teléfono, y le manda cada
//! fotograma como órdenes. El programa está en `tools/galaxy-m11/gpu`.
//!
//! Si deja de responder pinta la CPU mientras se levanta otro; si cae muchas
//! veces seguidas, se queda la CPU.
use std::fs;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use asteroid_vm::record::{Scene, Wire};

static PROGRAM: &[u8] = include_bytes!("../assets/gpu-motor");
/// Tiempo sin fallos para darlo por seguro.
const TRUSTED: Duration = Duration::from_secs(20);

static READY: AtomicBool = AtomicBool::new(false);
static NEW: Mutex<Option<Motor>> = Mutex::new(None);

/// Cuándo se ha caído hace poco.
static FALLS: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
const RECENT: Duration = Duration::from_secs(600);

/// Cuánto esperar para levantar otro motor. `None`: ya ha caído demasiado.
fn next_try(falls: &mut Vec<Instant>, now: Instant) -> Option<Duration> {
    falls.retain(|t| now.saturating_duration_since(*t) < RECENT);
    falls.push(now);
    (falls.len() <= 5).then(|| Duration::from_millis(250 << (falls.len() - 1)))
}

fn say(msg: &str) { crate::log_sync(&format!("gpu: {msg}")); }

/// ¿Hay que anotar en vez de pintar?
pub(super) fn ready() -> bool { READY.load(Ordering::Acquire) }

/// El motor recién arrancado; se lo queda quien presenta.
pub(super) fn take() -> Option<Motor> { if ready() { NEW.lock().unwrap().take() } else { None } }

/// Con `/vendor` y `/system` montados y los nodos creados.
pub(super) fn start() {
    // Una sola oportunidad: con la pantalla colgada no se puede hacer nada.
    let trial = match crate::trial::begin("gpu", 1) {
        Ok(Some(t)) => t,
        Ok(None) => return say("el intento anterior no terminó: esta vez pinta la CPU"),
        Err(e) => return say(&format!("sin sitio para la marca de seguridad ({e}): pinta la CPU")),
    };
    let path = Path::new("/tmp/gpu-motor");
    let (w, h) = (720, 1560);
    let made = fs::write(path, PROGRAM)
        .and_then(|_| fs::set_permissions(path, fs::Permissions::from_mode(0o700)))
        .and_then(|_| {
            let mut program = crate::bench::android(path);
            crate::camera::for_gpu(&mut program);
            Motor::launch(program, w, h)
        });
    match made {
        Ok(m) => {
            *NEW.lock().unwrap() = Some(m);
            READY.store(true, Ordering::Release);
            say("motor en marcha: desde ahora dibuja la GPU");
            std::thread::sleep(TRUSTED);
            if ready() {
                trial.passed();
                say("sin fallos: se queda");
            }
        }
        Err(e) => {
            say(&format!("el motor no arranca: {e}"));
            trial.passed();
        }
    }
}

pub(super) struct Motor {
    child: Child,
    input: BufWriter<ChildStdin>,
    output: ChildStdout,
    wire: Wire,
    refused: u32,
}

impl Motor {
    fn launch(mut program: std::process::Command, w: usize, h: usize) -> io::Result<Motor> {
        let mut child = program.arg(w.to_string()).arg(h.to_string())
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        if let Some(err) = child.stderr.take() { std::thread::spawn(move || tell(err)); }
        let input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let output = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        // Un tubo grande: las imágenes entran sin tanto ir y venir.
        unsafe { libc::fcntl(input.as_raw_fd(), libc::F_SETPIPE_SZ, 1 << 20) };
        let mut m = Motor { child, input: BufWriter::with_capacity(64 << 10, input), output, wire: Wire::default(), refused: 0 };
        m.answer(1, Duration::from_secs(20))?;
        Ok(m)
    }

    /// Dibuja y enseña. Devuelve milisegundos de GPU y hasta la pantalla.
    pub(super) fn show(&mut self, scene: &Scene) -> io::Result<(f64, f64)> {
        self.wire.frame(scene, &mut self.input)?;
        self.input.flush()?;
        let r = self.answer(2, Duration::from_secs(4))?;
        let word = |i: usize| r.get(i * 4..i * 4 + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
        // Con el panel apagado puede negarse: no es para rendirse a la primera.
        self.refused = if word(3) == 0 { 0 } else { self.refused + 1 };
        if self.refused == 1 { say(&format!("el panel no admite el fotograma (error {})", word(3))); }
        if self.refused > 60 { return Err(io::Error::other("el panel rechaza los fotogramas")); }
        Ok((word(1) as f64 / 1000.0, word(2).saturating_sub(word(1)) as f64 / 1000.0))
    }

    /// Lo que hay de verdad en la memoria de la GPU, en ARGB.
    pub(super) fn grab(&mut self) -> io::Result<Vec<u32>> {
        self.input.write_all(&[4, 0, 0, 0, 0, 0, 0, 0])?;
        self.input.flush()?;
        let p = self.answer(3, Duration::from_secs(4))?;
        Ok(p.chunks_exact(4).map(|p| 0xff00_0000 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect())
    }

    fn answer(&mut self, kind: u32, limit: Duration) -> io::Result<Vec<u8>> {
        let mut head = [0u8; 8];
        self.read(&mut head, limit)?;
        let [k, n] = [0, 4].map(|i| u32::from_le_bytes(head[i..i + 4].try_into().unwrap()));
        if k != kind || n > 64 << 20 { return Err(io::Error::other(format!("respuesta inesperada ({k}, {n})"))); }
        let mut body = vec![0; n as usize];
        self.read(&mut body, limit)?;
        Ok(body)
    }

    fn read(&mut self, mut to: &mut [u8], limit: Duration) -> io::Result<()> {
        while !to.is_empty() {
            let mut p = libc::pollfd { fd: self.output.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            match unsafe { libc::poll(&mut p, 1, limit.as_millis() as i32) } {
                0 => return Err(io::Error::other("no responde")),
                n if n < 0 => {
                    let e = io::Error::last_os_error();
                    if e.kind() != io::ErrorKind::Interrupted { return Err(e); }
                    continue;
                }
                _ => {}
            }
            match self.output.read(to)? {
                0 => return Err(io::Error::other("se ha cerrado")),
                n => to = &mut to[n..],
            }
        }
        Ok(())
    }

    /// Ya no sirve: pinta la CPU hasta que haya otro.
    pub(super) fn retire(mut self, why: &io::Error) {
        READY.store(false, Ordering::Release);
        say(&format!("motor fuera ({why}): vuelve a pintar la CPU"));
        unsafe { libc::kill(-(self.child.id() as i32), libc::SIGKILL) };
        let wait = next_try(&mut FALLS.lock().unwrap(), Instant::now());
        std::thread::Builder::new().name("gpu".into()).spawn(move || {
            crate::bench::wait(&mut self.child, Duration::from_secs(5));
            crate::trial::clear("gpu");
            match wait {
                Some(t) => { std::thread::sleep(t); say("levanto otro motor"); start() }
                None => say("ha caído demasiadas veces: se queda la CPU"),
            }
        }).ok();
    }
}

/// Lee siempre hasta el final: un tubo lleno pararía el programa.
fn tell(out: impl Read) {
    for (n, line) in BufReader::new(out).split(b'\n').map_while(Result::ok).enumerate() {
        if n < 200 { say(&String::from_utf8_lossy(&line)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_levanta_solo_pero_no_para_siempre() {
        let (mut falls, t) = (Vec::new(), Instant::now());
        let waits: Vec<_> = (0..6).map(|i| next_try(&mut falls, t + Duration::from_secs(i))).collect();
        assert_eq!(waits[0], Some(Duration::from_millis(250)));
        assert_eq!(waits[4], Some(Duration::from_secs(4)));
        assert_eq!(waits[5], None);
        assert_eq!(next_try(&mut falls, t + RECENT * 2), Some(Duration::from_millis(250)), "lo antiguo no cuenta");
    }
}
