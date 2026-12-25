//! Banco de pruebas por USB: el PC deja un programa en memoria y el teléfono
//! lo ejecuta. Es para poner en marcha la GPU sin instalar una ROM en cada
//! intento, y se quita (este módulo, `put` y `run`) cuando ya no haga falta.
//!
//! Solo se llega por el cable, nada sobrevive a un reinicio, cada programa
//! tiene un tiempo máximo y todo queda en el registro.
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DIR: &str = "/tmp/pruebas";
const MAX_FILE: u64 = 32 << 20;
const MAX_TEXT: usize = 1 << 20;

fn say(msg: &str) { crate::log_sync(&format!("banco: {msg}")); }

/// Solo nombres sueltos: nada de rutas.
fn place(name: &str) -> io::Result<PathBuf> {
    let good = !name.is_empty() && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if good { Ok(PathBuf::from(DIR).join(name)) } else { Err(io::Error::other("nombre no válido")) }
}

/// Escribe un trozo; el primero (`offset` 0) empieza el fichero de nuevo.
pub(super) fn put(name: &str, offset: u64, data: &[u8]) -> io::Result<String> {
    let path = place(name)?;
    if offset.saturating_add(data.len() as u64) > MAX_FILE { return Err(io::Error::other("demasiado grande")); }
    fs::create_dir_all(DIR)?;
    let mut file = fs::OpenOptions::new().write(true).create(true).truncate(offset == 0).open(&path)?;
    if file.metadata()?.len() != offset { return Err(io::Error::other("falta un trozo anterior")); }
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(data)?;
    if offset == 0 { say(&format!("recibiendo {name}")); }
    Ok(format!("{}", offset + data.len() as u64))
}

/// Entorno de los programas de Android que usan los controladores del
/// teléfono, sin nada de su sistema en marcha.
pub(super) fn android(program: &std::path::Path) -> Command {
    let mut c = Command::new(program);
    c.env_clear()
        .env("ANDROID_ROOT", "/system").env("ANDROID_DATA", "/data")
        .env("LD_LIBRARY_PATH", "/system/lib/bootstrap:/vendor/lib/egl:/vendor/lib:/system/lib")
        .stdin(Stdio::null())
        .process_group(0);
    c
}

/// Espera a que acabe o lo cierra al llegar a `limit`.
pub(super) fn wait(child: &mut Child, limit: Duration) -> String {
    let started = Instant::now();
    let mut killed = false;
    loop {
        match child.try_wait() {
            Ok(Some(end)) if killed => return format!("cerrado a los {} s: {end}", limit.as_secs()),
            Ok(Some(end)) => return format!("acaba en {} ms: {end}", started.elapsed().as_millis()),
            Ok(None) => {}
            // PID 1 recoge a todos los que acaban: a veces llega antes que nosotros.
            Err(e) if e.raw_os_error() == Some(libc::ECHILD) => return format!("acaba en {} ms", started.elapsed().as_millis()),
            Err(e) => return e.to_string(),
        }
        if !killed && started.elapsed() > limit {
            unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
            killed = true;
        }
        // Atascado dentro del núcleo no se puede cerrar: no se espera más.
        if started.elapsed() > limit + Duration::from_secs(3) { return "no responde ni al cierre".into(); }
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(super) fn run(name: &str, seconds: u32, args: &[String]) -> io::Result<Vec<u8>> {
    let path = place(name)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    let output = PathBuf::from(DIR).join(".salida");
    let out = fs::File::create(&output)?;
    say(&format!("ejecutando {name}"));
    let mut child = android(&path).args(args).stdout(out.try_clone()?).stderr(out).spawn()?;
    let end = wait(&mut child, Duration::from_secs(seconds as u64));
    say(&format!("{name} {end}"));
    let mut text = Vec::new();
    fs::File::open(&output)?.take(MAX_TEXT as u64).read_to_end(&mut text)?;
    text.extend_from_slice(format!("[{end}]\n").as_bytes());
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_nombres_sueltos() {
        assert!(place("gpu-1.bin").is_ok());
        for bad in ["", "..", ".salida", "a/b", "/data/x", "a b"] { assert!(place(bad).is_err(), "{bad}"); }
    }

    #[test]
    fn cierra_lo_que_no_acaba() {
        let mut c = Command::new("sleep").arg("30").process_group(0).spawn().unwrap();
        assert!(wait(&mut c, Duration::from_millis(100)).starts_with("cerrado"));
        let mut c = Command::new("true").process_group(0).spawn().unwrap();
        assert!(wait(&mut c, Duration::from_secs(5)).starts_with("acaba"));
    }
}
