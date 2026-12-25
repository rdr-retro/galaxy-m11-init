//! Diagnóstico de rendimiento: `ASTEROID_PERFIL=SEG` muestrea los hilos y cada
//! SEG segundos escribe dónde se va el tiempo de CPU (código ARM traducido,
//! ASTEROID o librerías del sistema).
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

const SIZE: usize = 1 << 16;
/// Por muestra: dirección x86, hilo y último `pc` ARM guardado.
static SAMPLES: [[AtomicU64; 3]; SIZE] = [const { [const { AtomicU64::new(0) }; 3] }; SIZE];
static NEXT: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn tick(_s: i32, _i: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
    let ip = (*(ctx as *const libc::ucontext_t)).uc_mcontext.gregs[libc::REG_RIP as usize] as u64;
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let Some(s) = SAMPLES.get(n) else { return };
    s[0].store(ip, Ordering::Relaxed);
    s[1].store(libc::syscall(libc::SYS_gettid) as u64, Ordering::Relaxed);
    s[2].store(asteroid_arm::run::saved_pc(), Ordering::Relaxed);
}

pub(crate) fn start() {
    let Some(secs) = std::env::var("ASTEROID_PERFIL").ok().and_then(|v| v.parse::<u64>().ok()).filter(|s| *s > 0) else { return };
    unsafe {
        let mut a: libc::sigaction = std::mem::zeroed();
        a.sa_sigaction = tick as *const () as usize;
        a.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
        libc::sigaction(libc::SIGPROF, &a, std::ptr::null_mut());
        let t = libc::timeval { tv_sec: 0, tv_usec: 1000 };
        libc::setitimer(libc::ITIMER_PROF, &libc::itimerval { it_interval: t, it_value: t }, std::ptr::null_mut());
    }
    let _ = std::thread::Builder::new().name("perfil".into()).spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(secs));
        report();
    });
}

fn report() {
    let n = NEXT.load(Ordering::Relaxed).min(SIZE);
    let (mut threads, mut places) = (HashMap::<u64, usize>::new(), HashMap::<(u64, String), usize>::new());
    let blocks = asteroid_arm::run::blocks();
    for s in &SAMPLES[..n] {
        let [ip, tid, _pc] = [0, 1, 2].map(|k| s[k].load(Ordering::Relaxed));
        *threads.entry(tid).or_default() += 1;
        let at = blocks.partition_point(|b| b.0 <= ip as usize);
        let translated = asteroid_arm::run::is_code(ip as usize);
        let name = if translated && at > 0 { format!("ARM {}", super::bionic_abi::place(blocks[at - 1].1 as usize)) }
            else if translated { "ARM (puentes)".into() }
            else { super::bionic_abi::place(ip as usize) };
        *places.entry((tid, name)).or_default() += 1;
    }
    let mut t: Vec<_> = threads.into_iter().collect();
    t.sort_by_key(|x| std::cmp::Reverse(x.1));
    eprintln!("PERFIL: {n} muestras");
    for (tid, c) in t.iter().take(3) {
        let comm = std::fs::read_to_string(format!("/proc/self/task/{tid}/comm")).unwrap_or_default();
        eprintln!("PERFIL hilo {tid} {}: {c}", comm.trim());
        let mut p: Vec<_> = places.iter().filter(|((h, _), _)| h == tid).collect();
        p.sort_by_key(|x| std::cmp::Reverse(x.1));
        for ((_, name), k) in p.iter().take(4000) { eprintln!("PERFIL   {:5.1}% {name}", **k as f64 * 100.0 / *c as f64); }
    }
    NEXT.store(0, Ordering::Relaxed);
}
