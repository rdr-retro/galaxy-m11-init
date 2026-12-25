//! Cámaras del M11: lanza el motor de `tools/galaxy-m11/camera`, un programa
//! de 32 bits que usa el controlador que trae el propio teléfono, y lo une a
//! las apps (`asteroid_vm::camera`) y a la GPU, que recibe las imágenes por
//! un socket sin que nadie las copie.
//!
//! Se prepara en segundo plano al encender (reconocer los sensores tarda) y
//! se queda dormido, con los sensores apagados, hasta que una app abre uno.
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::RawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use asteroid_vm::camera;

static PROGRAM: &[u8] = include_bytes!("../assets/camara-motor");

fn say(msg: &str) { crate::log_sync(&format!("cámara: {msg}")); }

/// Las dos puntas del socket: la de la GPU y la de la cámara.
fn ends() -> Option<(RawFd, RawFd)> {
    static ENDS: OnceLock<Option<(RawFd, RawFd)>> = OnceLock::new();
    *ENDS.get_or_init(|| {
        let mut f = [0; 2];
        let made = unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0, f.as_mut_ptr()) };
        (made == 0).then_some((f[0], f[1]))
    })
}

fn inherit(c: &mut Command, name: &str, fd: RawFd) {
    c.env(name, fd.to_string());
    // SAFETY: entre fork y exec solo se llama a `fcntl`, que se puede.
    unsafe { c.pre_exec(move || if libc::fcntl(fd, libc::F_SETFD, 0) == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }); }
}

/// Le da al motor de dibujo su punta del socket.
pub(super) fn for_gpu(c: &mut Command) { if let Some((gpu, _)) = ends() { inherit(c, "A2R_CAMARA", gpu); } }

/// Con `/vendor` y `/system` montados. Vuelve cuando el motor se cierra.
pub(super) fn start() {
    camera::starting();
    let trial = match crate::trial::begin("camara", 2) {
        Ok(Some(t)) => t,
        Ok(None) => { camera::gone(); return say("los últimos intentos no terminaron: esta vez, sin cámara"); }
        Err(e) => { camera::gone(); return say(&format!("sin sitio para la marca de seguridad ({e})")); }
    };
    let mut trial = Some(trial);
    for again in 0..4 {
        if again > 0 { camera::starting(); }
        let began = Instant::now();
        match launch() {
            Ok(mut child) => {
                let end = serve(&mut child, || if let Some(t) = trial.take() { t.passed(); });
                unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
                say(&format!("motor fuera ({end}; {})", crate::bench::wait(&mut child, Duration::from_secs(5))));
            }
            Err(e) => say(&format!("el motor no arranca: {e}")),
        }
        camera::gone();
        if began.elapsed() < Duration::from_secs(30) { std::thread::sleep(Duration::from_secs(5)); }
    }
    if let Some(t) = trial { t.passed(); }
}

fn launch() -> io::Result<Child> {
    let path = Path::new("/tmp/camara-motor");
    // Si se relanza, el anterior puede seguir ocupando el archivo.
    let _ = fs::remove_file(path);
    fs::write(path, PROGRAM)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    let mut c = crate::bench::android(path);
    if let Some((_, cam)) = ends() { inherit(&mut c, "A2R_GPU", cam); }
    // La hora que el controlador apunta en la foto.
    c.env("TZ", asteroid_vm::tz_value());
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
}

fn serve(child: &mut Child, mut ready: impl FnMut()) -> io::Error {
    let (Some(mut input), Some(mut output), Some(err)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else { return io::ErrorKind::BrokenPipe.into() };
    unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&output), libc::F_SETPIPE_SZ, 1 << 20) };
    std::thread::spawn(move || {
        for (n, line) in BufReader::new(err).split(b'\n').map_while(Result::ok).enumerate() { if n < 200 { say(&String::from_utf8_lossy(&line)); } }
    });
    loop {
        let (kind, data) = match message(&mut output) { Ok(m) => m, Err(e) => return e };
        if kind != camera::LIST { camera::event(kind, data); continue; }
        let list = String::from_utf8_lossy(&data).into_owned();
        say(&format!("{} cámaras listas", list.matches("camara ").count()));
        ready();
        let orders = camera::offer(list);
        let Ok(mut to) = input.try_clone_pipe() else { return io::ErrorKind::BrokenPipe.into() };
        std::thread::spawn(move || while let Ok(o) = orders.recv() { if to.write_all(format!("{o}\n").as_bytes()).is_err() { break; } });
        let _ = input.flush();
    }
}

/// Otra escritura por el mismo tubo.
trait ClonePipe { fn try_clone_pipe(&self) -> io::Result<fs::File>; }
impl ClonePipe for std::process::ChildStdin {
    fn try_clone_pipe(&self) -> io::Result<fs::File> { std::os::fd::AsFd::as_fd(self).try_clone_to_owned().map(fs::File::from) }
}

/// Tipo, número de bytes y datos.
fn message(from: &mut impl Read) -> io::Result<(u32, Vec<u8>)> {
    let mut head = [0u8; 8];
    from.read_exact(&mut head)?;
    let [kind, n] = [0, 4].map(|i| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]));
    if n > 64 << 20 { return Err(io::Error::other("respuesta demasiado grande")); }
    let mut data = vec![0; n as usize];
    from.read_exact(&mut data)?;
    Ok((kind, data))
}

/// En el PC, para probar las apps sin sensor: el programa de `A2R_CAMARA_PRUEBA`.
pub(super) fn rehearse() {
    let Ok(program) = std::env::var("A2R_CAMARA_PRUEBA") else { return };
    camera::starting();
    std::thread::spawn(move || {
        match Command::new(program).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
            Ok(mut child) => { let end = serve(&mut child, || {}); say(&format!("prueba: {end}")); }
            Err(e) => say(&format!("prueba: {e}")),
        }
        camera::gone();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_mensajes_enteros() {
        let mut b: &[u8] = &[4, 0, 0, 0, 3, 0, 0, 0, 1, 2, 3, 6, 0, 0, 0, 0, 0, 0, 0, 9];
        assert_eq!(message(&mut b).unwrap(), (4, vec![1, 2, 3]));
        assert_eq!(message(&mut b).unwrap(), (6, vec![]));
        assert!(message(&mut b).is_err());
    }
}
