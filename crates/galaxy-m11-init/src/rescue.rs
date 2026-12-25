//! Una caída del sistema no apaga el teléfono: se apunta dónde fue y el
//! programa se relanza en el mismo proceso 1. Sin esto, el núcleo entra en
//! pánico y hay que esperar un arranque entero.
use std::ffi::{c_char, c_int, c_void, CString};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering::SeqCst};
use std::time::Duration;

const REPORT: &str = "/data/android2rust/caida.txt";
/// Caídas seguidas y cuándo fue la última, de un relanzamiento al siguiente.
const COUNT: &str = "A2R_CAIDAS";
const AT: &str = "A2R_CAIDA_A";
/// Con más de estas sin un rato bueno en medio, que decida el arranque: así
/// una actualización que no funciona se descarta.
const LIMIT: u32 = 3;
const CALM: Duration = Duration::from_secs(300);
const SIGNALS: [c_int; 6] = [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGABRT, libc::SIGTRAP];

static ENTERED: AtomicU32 = AtomicU32::new(0);
/// Programa, argumentos y entorno del relevo, hechos antes de que haga falta.
static NEXT: AtomicPtr<Next> = AtomicPtr::new(std::ptr::null_mut());

struct Next { path: CString, argv: [*const c_char; 2], envp: Vec<*const c_char>, _env: Vec<CString> }

/// ¿Viene este arranque de una caída?
pub(super) fn relaunched() -> bool { std::env::var_os(COUNT).is_some() }

fn uptime() -> u64 {
    // SAFETY: `t` es memoria nuestra.
    let mut t: libc::timespec = unsafe { std::mem::zeroed() };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec as u64
}

/// Caídas que lleva la racha si ocurre otra a los `now` segundos.
fn streak(count: u32, last: u64, now: u64) -> u32 { if now.saturating_sub(last) > CALM.as_secs() { 1 } else { count + 1 } }

fn number(name: &str) -> u64 { std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(0) }

/// Prepara el relevo y atiende las señales de caída.
pub(super) fn install() {
    if let Ok(text) = std::fs::read_to_string(REPORT) {
        crate::log(&format!("caída anterior:\n{text}"));
        let _ = std::fs::rename(REPORT, format!("{REPORT}.anterior"));
    }
    let Ok(path) = std::fs::read_link("/proc/self/exe") else { return };
    // Por /proc aunque el archivo ya no esté en su sitio.
    let path = CString::new(if path.exists() { path.to_string_lossy().into_owned() } else { "/proc/self/exe".into() }).unwrap_or_default();
    prepare(path);
    let calm = std::thread::Builder::new().name("rescate".into());
    let _ = calm.spawn(|| loop {
        // El instante de la caída se escribe en el entorno del relevo; se
        // renueva aquí porque dentro de la señal no se puede pedir memoria.
        std::thread::sleep(Duration::from_secs(20));
        let path = match unsafe { NEXT.load(SeqCst).as_ref() } { Some(n) => n.path.clone(), None => return };
        prepare(path);
    });
    // SAFETY: el manejador solo usa la pila y llamadas permitidas en una señal.
    unsafe {
        let mut act: libc::sigaction = std::mem::zeroed();
        act.sa_sigaction = crashed as *const () as usize;
        act.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_NODEFER;
        for sig in SIGNALS { libc::sigaction(sig, &act, std::ptr::null_mut()); }
    }
}

fn prepare(path: CString) {
    let now = uptime();
    let count = streak(number(COUNT) as u32, number(AT), now);
    let mut env: Vec<CString> = std::env::vars().filter(|(k, _)| k != COUNT && k != AT).filter_map(|(k, v)| CString::new(format!("{k}={v}")).ok()).collect();
    env.extend([format!("{COUNT}={count}"), format!("{AT}={now}")].into_iter().filter_map(|t| CString::new(t).ok()));
    let envp = env.iter().map(|e| e.as_ptr()).chain([std::ptr::null()]).collect();
    let argv = [path.as_ptr(), std::ptr::null()];
    let next = Box::into_raw(Box::new(Next { path, argv, envp, _env: env }));
    // El de antes puede estar usándose en una señal: son unos cientos de
    // bytes cada 20 s y solo se guarda uno de margen.
    static OLD: AtomicPtr<Next> = AtomicPtr::new(std::ptr::null_mut());
    let old = OLD.swap(NEXT.swap(next, SeqCst), SeqCst);
    // SAFETY: salió de `Box::into_raw` y lleva 20 s fuera de uso.
    if !old.is_null() { drop(unsafe { Box::from_raw(old) }); }
}

/// Texto sin pedir memoria.
struct Fixed { buf: [u8; 6144], len: usize }
impl std::fmt::Write for Fixed {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

fn place(out: &mut Fixed, what: &str, addr: usize) {
    let _ = match asteroid_vm::crash::library_at(addr) {
        Some((name, off)) => writeln!(out, "{what} {}+{off:x}", name.to_str().unwrap_or("?")),
        None => writeln!(out, "{what} {addr:x}"),
    };
}

unsafe extern "C" fn crashed(sig: c_int, info: *mut libc::siginfo_t, ctx: *mut c_void) {
    // SAFETY: todo son lecturas del contexto que da el núcleo y llamadas
    // permitidas dentro de una señal.
    unsafe {
        let turn = ENTERED.fetch_add(1, SeqCst);
        // Otro hilo que cae a la vez espera al relevo; si es este mismo quien
        // cae contándolo, se relanza ya.
        static WHO: AtomicU32 = AtomicU32::new(0);
        let me = libc::syscall(libc::SYS_gettid) as u32;
        if turn == 0 {
            WHO.store(me, SeqCst);
            tell(sig, info, ctx);
        } else if WHO.load(SeqCst) != me {
            loop { libc::pause(); }
        }
        relaunch();
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
}

unsafe fn tell(sig: c_int, info: *mut libc::siginfo_t, ctx: *mut c_void) {
    unsafe {
        // Fuera de la pila: la de las señales es de pocos KB. Solo entra aquí
        // un hilo, el primero que cae.
        static mut OUT: Fixed = Fixed { buf: [0; 6144], len: 0 };
        let mut out = &mut *(&raw mut OUT);
        let mut name = [0u8; 16];
        libc::prctl(libc::PR_GET_NAME, name.as_mut_ptr());
        let name = std::ffi::CStr::from_ptr(name.as_ptr().cast()).to_str().unwrap_or("?");
        let _ = writeln!(out, "v{} señal {sig} código {} dirección {:x} hilo {name} a los {} s", crate::version!(), (*info).si_code, (*info).si_addr() as usize, uptime());
        #[cfg(target_arch = "aarch64")]
        {
            let m = &(*(ctx as *const libc::ucontext_t)).uc_mcontext;
            place(out, "en", m.pc as usize);
            place(out, "lr", m.regs[30] as usize);
            for (n, r) in m.regs.chunks(4).enumerate() { let _ = writeln!(out, "x{} {:x?}", n * 4, r); }
            let (low, mut fp) = (m.sp as usize, m.regs[29] as usize);
            for _ in 0..40 {
                if fp % 8 != 0 || fp < low || fp > low + (8 << 20) { break; }
                let frame = fp as *const usize;
                place(out, "de", *frame.add(1));
                if *frame <= fp { break; }
                fp = *frame;
            }
        }
        #[cfg(not(target_arch = "aarch64"))]
        let _ = ctx;
        asteroid_vm::crash::last_words(|l| { let _ = writeln!(out, "| {}", l.get(..200).unwrap_or(l)); });
        write_to(REPORT, libc::O_CREAT | libc::O_TRUNC, &out.buf[..out.len]);
        for line in out.buf[..out.len].split(|b| *b == b'\n') { write_to("/dev/kmsg", libc::O_NONBLOCK, line); }
    }
}

/// `path` es un literal: se copia con su cero final en la pila.
unsafe fn write_to(path: &str, flags: c_int, bytes: &[u8]) {
    let mut z = [0u8; 64];
    z[..path.len()].copy_from_slice(path.as_bytes());
    unsafe {
        let fd = libc::open(z.as_ptr().cast(), libc::O_WRONLY | libc::O_CLOEXEC | flags, 0o600);
        if fd < 0 { return; }
        libc::write(fd, bytes.as_ptr().cast(), bytes.len());
        if flags & libc::O_CREAT != 0 { libc::fsync(fd); }
        libc::close(fd);
    }
}

/// Se cambia por el mismo programa recién empezado. Vuelve si no debe o no puede.
unsafe fn relaunch() {
    unsafe {
        let Some(next) = NEXT.load(SeqCst).as_ref() else { return };
        let limit = next._env.iter().rev().nth(1).and_then(|e| e.to_bytes().last().copied()).unwrap_or(b'9');
        if limit > b'0' + LIMIT as u8 || libc::getpid() != 1 { return; }
        // Los motores de GPU y cámara, el Wi-Fi…: el nuevo arranca los suyos.
        libc::kill(-1, libc::SIGKILL);
        // Solo la entrada y las salidas pasan al nuevo.
        for fd in 3..4096 { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC); }
        let mut none: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut none);
        libc::sigprocmask(libc::SIG_SETMASK, &none, std::ptr::null_mut());
        libc::execve(next.path.as_ptr(), next.argv.as_ptr(), next.envp.as_ptr());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calm_while_forgives_older_crashes() {
        assert_eq!(streak(0, 0, 40), 1);
        assert_eq!(streak(1, 100, 130), 2);
        assert_eq!(streak(3, 100, 399), 4);
        assert_eq!(streak(3, 100, 401), 1);
    }

    #[test]
    fn text_that_does_not_fit_is_cut() {
        let mut f = Fixed { buf: [0; 6144], len: 0 };
        for _ in 0..1000 { writeln!(f, "0123456789").unwrap(); }
        assert_eq!(f.len, 6144);
        assert!(f.buf.starts_with(b"0123456789\n0123"));
    }
}
