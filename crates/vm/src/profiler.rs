//! Qué código gasta el procesador, medido en el propio aparato
//! (`asteroid-ctl profile`): muestrea durante un rato y da direcciones
//! relativas al ejecutable, que se traducen a nombres en el PC.
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
pub fn run(time: std::time::Duration) -> String {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    const SIZE: usize = 1 << 15;
    static SAMPLES: [[AtomicU64; 2]; SIZE] = [const { [const { AtomicU64::new(0) }; 2] }; SIZE];
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn tick(_s: i32, _i: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
        let context = &(*(ctx as *const libc::ucontext_t)).uc_mcontext;
        #[cfg(target_arch = "x86_64")]
        let pc = context.gregs[libc::REG_RIP as usize] as u64;
        #[cfg(target_arch = "aarch64")]
        let pc = context.pc as u64;
        let Some(s) = SAMPLES.get(NEXT.fetch_add(1, Ordering::Relaxed)) else { return };
        s[0].store(pc, Ordering::Relaxed);
        s[1].store(libc::syscall(libc::SYS_gettid) as u64, Ordering::Relaxed);
    }

    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let base = maps.lines().find(|l| l.contains(" r-xp ") || l.contains(" r--p "))
        .and_then(|l| u64::from_str_radix(l.split('-').next()?, 16).ok()).unwrap_or(0);
    NEXT.store(0, Ordering::Relaxed);
    // SAFETY: el manejador solo toca átomos y gettid.
    let old = unsafe {
        let (mut new, mut old): (libc::sigaction, libc::sigaction) = (std::mem::zeroed(), std::mem::zeroed());
        new.sa_sigaction = tick as *const () as usize;
        new.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART | libc::SA_ONSTACK;
        libc::sigaction(libc::SIGPROF, &new, &mut old);
        old
    };
    let every = |us: i64| unsafe {
        let t = libc::timeval { tv_sec: 0, tv_usec: us as _ };
        libc::setitimer(libc::ITIMER_PROF, &libc::itimerval { it_interval: t, it_value: t }, std::ptr::null_mut());
    };
    every(1000);
    std::thread::sleep(time);
    every(0);
    std::thread::sleep(std::time::Duration::from_millis(20));
    // Una señal rezagada con la acción por defecto mataría el proceso.
    if old.sa_sigaction != libc::SIG_DFL { unsafe { libc::sigaction(libc::SIGPROF, &old, std::ptr::null_mut()); } }
    let n = NEXT.load(Ordering::Relaxed).min(SIZE);
    let mut places = HashMap::<(u64, u64), usize>::new();
    for s in &SAMPLES[..n] { *places.entry((s[1].load(Ordering::Relaxed), s[0].load(Ordering::Relaxed))).or_default() += 1; }
    let mut rows: Vec<_> = places.into_iter().collect();
    rows.sort_by_key(|(place, count)| (std::cmp::Reverse(*count), *place));
    let mut out = format!("muestras {n} base {base:x}\n");
    let mut names = HashMap::new();
    for ((tid, pc), count) in rows {
        let name = names.entry(tid).or_insert_with(|| std::fs::read_to_string(format!("/proc/self/task/{tid}/comm")).unwrap_or_default().trim().replace(' ', "_"));
        out += &format!("{count} {:x} {name}\n", pc.wrapping_sub(base));
    }
    out
}

#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
pub fn run(_time: std::time::Duration) -> String { "este sistema no lo admite\n".into() }
