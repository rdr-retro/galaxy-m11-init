//! bionic ↔ glibc ABI differences: functions that exist in both libcs
//! but with different structure layouts or constants. App code calls
//! these with bionic's types; we translate to the host C library.
//! (Layouts from bionic's headers in AOSP / the NDK, Apache-2.0.)
#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::atomic::{AtomicU32, Ordering};

// ---- signals: bionic LP64 sigset_t is one `unsigned long` ----

type BSet = u64;

fn to_host_set(s: *const BSet) -> libc::sigset_t {
    let mut h: libc::sigset_t = unsafe { std::mem::zeroed() };
    unsafe { libc::sigemptyset(&mut h) };
    if !s.is_null() {
        let bits = unsafe { *s };
        for sig in 1..=64 {
            if bits & (1u64 << (sig - 1)) != 0 {
                unsafe { libc::sigaddset(&mut h, sig) };
            }
        }
    }
    h
}

fn from_host_set(h: &libc::sigset_t) -> BSet {
    let mut bits = 0u64;
    for sig in 1..=64 {
        if unsafe { libc::sigismember(h, sig) } == 1 {
            bits |= 1u64 << (sig - 1);
        }
    }
    bits
}

fn set_errno(e: c_int) {
    unsafe { *libc::__errno_location() = e };
}

unsafe extern "C" fn b_sigemptyset(s: *mut BSet) -> c_int {
    if s.is_null() {
        set_errno(libc::EINVAL);
        return -1;
    }
    unsafe { *s = 0 };
    0
}
unsafe extern "C" fn b_sigfillset(s: *mut BSet) -> c_int {
    if s.is_null() {
        set_errno(libc::EINVAL);
        return -1;
    }
    unsafe { *s = !0 };
    0
}
fn sig_ok(s: *const BSet, sig: c_int) -> bool {
    if s.is_null() || !(1..=64).contains(&sig) {
        set_errno(libc::EINVAL);
        return false;
    }
    true
}
unsafe extern "C" fn b_sigaddset(s: *mut BSet, sig: c_int) -> c_int {
    if !sig_ok(s, sig) {
        return -1;
    }
    unsafe { *s |= 1u64 << (sig - 1) };
    0
}
unsafe extern "C" fn b_sigdelset(s: *mut BSet, sig: c_int) -> c_int {
    if !sig_ok(s, sig) {
        return -1;
    }
    unsafe { *s &= !(1u64 << (sig - 1)) };
    0
}
unsafe extern "C" fn b_sigismember(s: *const BSet, sig: c_int) -> c_int {
    if !sig_ok(s, sig) {
        return -1;
    }
    ((unsafe { *s } >> (sig - 1)) & 1) as c_int
}
unsafe extern "C" fn b_pthread_sigmask(how: c_int, set: *const BSet, old: *mut BSet) -> c_int {
    let h = to_host_set(set);
    let mut o: libc::sigset_t = unsafe { std::mem::zeroed() };
    let r = unsafe { libc::pthread_sigmask(how, if set.is_null() { std::ptr::null() } else { &h }, &mut o) };
    if r == 0 && !old.is_null() {
        unsafe { *old = from_host_set(&o) };
    }
    r
}
unsafe extern "C" fn b_sigprocmask(how: c_int, set: *const BSet, old: *mut BSet) -> c_int {
    match unsafe { b_pthread_sigmask(how, set, old) } {
        0 => 0,
        e => {
            set_errno(e);
            -1
        }
    }
}
unsafe extern "C" fn b_sigsuspend(set: *const BSet) -> c_int {
    let h = to_host_set(set);
    unsafe { libc::sigsuspend(&h) }
}
unsafe extern "C" fn b_sigpending(set: *mut BSet) -> c_int {
    let mut h: libc::sigset_t = unsafe { std::mem::zeroed() };
    let r = unsafe { libc::sigpending(&mut h) };
    if r == 0 && !set.is_null() {
        unsafe { *set = from_host_set(&h) };
    }
    r
}
unsafe extern "C" fn b_sigwait(set: *const BSet, sig: *mut c_int) -> c_int {
    let h = to_host_set(set);
    unsafe { libc::sigwait(&h, sig) }
}

/// bionic LP64 `struct sigaction` (bits/signal_types.h; not the kernel's).
#[repr(C)]
pub struct BSigaction {
    flags: u32,
    handler: usize,
    mask: BSet,
    restorer: usize,
}

const SA_RESTORER: u32 = 0x0400_0000;
const FATAL: [c_int; 6] = [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGABRT, libc::SIGTRAP];
/// Lo que había en cada señal antes de que una app pusiera la suya: al
/// quitarla vuelve, y el sistema puede recuperarse de la caída.
static OURS: std::sync::Mutex<[Option<libc::sigaction>; 32]> = std::sync::Mutex::new([None; 32]);
/// Manejador que puso la app para cada señal de `FATAL`.
static APP_HANDLER: [std::sync::atomic::AtomicUsize; 32] = [const { std::sync::atomic::AtomicUsize::new(0) }; 32];

/// Nombre legible de una dirección: librería de la app (con el símbolo si lo
/// exporta), o función del sistema.
#[cfg(target_arch = "x86_64")]
pub(crate) fn place(p: usize) -> String {
    if let Some((n, base)) = super::registry::lib_for_addr(p) {
        return unsafe { format!("{}+{:#x}", std::ffi::CStr::from_ptr(n).to_string_lossy(), p - base) };
    }
    unsafe {
        let mut i: libc::Dl_info = std::mem::zeroed();
        if libc::dladdr(p as *const _, &mut i) == 0 { return format!("{p:#x}"); }
        let text = |s: *const libc::c_char| if s.is_null() { String::new() } else { std::ffi::CStr::from_ptr(s).to_string_lossy().into_owned() };
        let file = text(i.dli_fname);
        let name = text(i.dli_sname);
        // Sin símbolo exportado: desplazamiento, para `nm` o `addr2line`.
        if name.is_empty() { return format!("{}+{:#x}", file.rsplit('/').next().unwrap_or(""), p - i.dli_fbase as usize); }
        format!("{} {name}", file.rsplit('/').next().unwrap_or(""))
    }
}

/// Como `debuggerd` en Android: el fallo queda en el registro aunque la app
/// tenga su propio informador, que recibe la señal después.
unsafe extern "C" fn crash_shim(sig: c_int, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static TOLD: AtomicU32 = AtomicU32::new(0);
    unsafe {
        if TOLD.fetch_add(1, Ordering::Relaxed) < 3 {
            let at = |p: usize| match super::registry::lib_for_addr(p) {
                Some((n, base)) => format!("{}+{:#x}", std::ffi::CStr::from_ptr(n).to_string_lossy(), p - base),
                None => format!("{p:#x}"),
            };
            #[cfg(target_arch = "x86_64")]
            let ip = (*(ctx as *const libc::ucontext_t)).uc_mcontext.gregs[libc::REG_RIP as usize] as usize;
            #[cfg(target_arch = "aarch64")]
            let ip = (*(ctx as *const libc::ucontext_t)).uc_mcontext.pc as usize;
            #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
            let ip = 0usize;
            let addr = if sig == libc::SIGABRT { 0 } else { (*info).si_addr() as usize };
            eprintln!("ASTEROID: fallo nativo, señal {sig} (código {}), dirección {addr:#x}, en {}", (*info).si_code, at(ip));
            #[cfg(target_arch = "x86_64")]
            if let Some((block, x)) = asteroid_arm::run::crash_state(ip) {
                eprintln!("  bloque ARM {}  lr {}", at(block as usize), at(x[30] as usize));
                let mut name = [0u8; 16];
                libc::prctl(libc::PR_GET_NAME, name.as_mut_ptr());
                eprintln!("  hilo {} ({})", std::ffi::CStr::from_ptr(name.as_ptr().cast()).to_string_lossy(), libc::gettid());
                for (k, r) in x.chunks(4).enumerate() { eprintln!("  x{:<2} {:016x} {:016x} {:016x} {:016x}", k * 4, r[0], r[1], r[2], r[3]); }
                let mut fp = x[29] as usize;
                // Sin preguntar por la pila del hilo: aquí sus datos pueden no valer.
                let (low, len) = (x[31] as usize, 1 << 20);
                for _ in 0..24 {
                    if fp % 8 != 0 || fp < low || fp + 16 > low + len { break; }
                    let f = fp as *const usize;
                    eprintln!("  de {}", at(*f.add(1)));
                    if *f <= fp { break; }
                    fp = *f;
                }
            }
        }
        let h = APP_HANDLER[sig as usize & 31].load(Ordering::Acquire);
        if h > 1 { std::mem::transmute::<usize, unsafe extern "C" fn(c_int, *mut libc::siginfo_t, *mut libc::c_void)>(h)(sig, info, ctx); }
    }
}

unsafe extern "C" fn b_sigaction(sig: c_int, act: *const BSigaction, old: *mut BSigaction) -> c_int {
    let mut h: libc::sigaction = unsafe { std::mem::zeroed() };
    if !act.is_null() {
        let a = unsafe { &*act };
        h.sa_sigaction = a.handler;
        h.sa_flags = (a.flags & !SA_RESTORER) as c_int;
        h.sa_mask = to_host_set(&a.mask);
    }
    let fatal = FATAL.contains(&sig);
    let mut before = 0;
    if fatal {
        use std::sync::atomic::Ordering;
        before = APP_HANDLER[sig as usize].load(Ordering::Acquire);
        if !act.is_null() && h.sa_sigaction != libc::SIG_IGN {
            // Puede llamarse desde un manejador: no se espera a nadie.
            let mut ours = OURS.try_lock().ok();
            let mut first = ours.as_ref().and_then(|o| o[sig as usize]);
            if first.is_none() {
                let mut now: libc::sigaction = unsafe { std::mem::zeroed() };
                if unsafe { libc::sigaction(sig, std::ptr::null(), &mut now) } == 0 && now.sa_sigaction != crash_shim as *const () as usize {
                    first = Some(now);
                    if let Some(o) = ours.as_mut() { o[sig as usize] = first; }
                }
            }
            match first {
                // Quita el suyo, o devuelve el que se encontró: vuelve el nuestro.
                Some(o) if h.sa_sigaction == libc::SIG_DFL || h.sa_sigaction == o.sa_sigaction => {
                    APP_HANDLER[sig as usize].store(0, Ordering::Release);
                    h = o;
                }
                _ if h.sa_sigaction == libc::SIG_DFL => APP_HANDLER[sig as usize].store(0, Ordering::Release),
                _ => {
                    APP_HANDLER[sig as usize].store(h.sa_sigaction, Ordering::Release);
                    h.sa_sigaction = crash_shim as *const () as usize;
                    h.sa_flags |= libc::SA_SIGINFO;
                }
            }
        }
    }
    let mut o: libc::sigaction = unsafe { std::mem::zeroed() };
    let r = unsafe { libc::sigaction(sig, if act.is_null() { std::ptr::null() } else { &h }, &mut o) };
    if r == 0 && !old.is_null() {
        unsafe {
            *old = BSigaction {
                handler: if fatal && o.sa_sigaction == crash_shim as *const () as usize { before } else { o.sa_sigaction },
                flags: o.sa_flags as u32 & !SA_RESTORER,
                restorer: 0,
                mask: from_host_set(&o.sa_mask),
            }
        };
    }
    r
}

unsafe extern "C" fn b_signal(sig: c_int, handler: usize) -> usize {
    let act = BSigaction { flags: libc::SA_RESTART as u32, handler, mask: from_host_set(&unsafe { std::mem::zeroed() }), restorer: 0 };
    let mut old = BSigaction { flags: 0, handler: 0, mask: from_host_set(&unsafe { std::mem::zeroed() }), restorer: 0 };
    if unsafe { b_sigaction(sig, &act, &mut old) } == 0 { old.handler } else { libc::SIG_ERR }
}

// ---- semaphores: bionic LP64 sem_t is 16 bytes (glibc: 32) ----

fn sem_word(s: *mut c_void) -> &'static AtomicU32 {
    unsafe { &*(s as *const AtomicU32) }
}

fn futex(addr: &AtomicU32, op: c_int, val: u32, ts: *const libc::timespec, bitset: u32) -> libc::c_long {
    unsafe {
        libc::syscall(
            libc::SYS_futex,
            addr as *const AtomicU32,
            op,
            val,
            ts,
            std::ptr::null::<u32>(),
            bitset,
        )
    }
}

unsafe extern "C" fn b_sem_init(s: *mut c_void, _pshared: c_int, value: libc::c_uint) -> c_int {
    if s.is_null() || value > i32::MAX as u32 {
        set_errno(libc::EINVAL);
        return -1;
    }
    unsafe { std::ptr::write_bytes(s as *mut u8, 0, 16) };
    sem_word(s).store(value, Ordering::Release);
    0
}
unsafe extern "C" fn b_sem_destroy(_s: *mut c_void) -> c_int {
    0
}
unsafe extern "C" fn b_sem_post(s: *mut c_void) -> c_int {
    let w = sem_word(s);
    w.fetch_add(1, Ordering::AcqRel);
    futex(w, libc::FUTEX_WAKE, 1, std::ptr::null(), 0);
    0
}
fn sem_try(w: &AtomicU32) -> bool {
    let mut v = w.load(Ordering::Acquire);
    while v > 0 {
        match w.compare_exchange_weak(v, v - 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(n) => v = n,
        }
    }
    false
}
unsafe extern "C" fn b_sem_trywait(s: *mut c_void) -> c_int {
    if sem_try(sem_word(s)) {
        0
    } else {
        set_errno(libc::EAGAIN);
        -1
    }
}
/// `abs`: absolute CLOCK_REALTIME deadline, or null to wait forever.
unsafe fn sem_wait_until(s: *mut c_void, abs: *const libc::timespec) -> c_int {
    let w = sem_word(s);
    loop {
        if sem_try(w) {
            return 0;
        }
        let r = if abs.is_null() {
            futex(w, libc::FUTEX_WAIT, 0, std::ptr::null(), 0)
        } else {
            futex(w, libc::FUTEX_WAIT_BITSET | libc::FUTEX_CLOCK_REALTIME, 0, abs, u32::MAX)
        };
        if r != 0 {
            let e = unsafe { *libc::__errno_location() };
            if e == libc::ETIMEDOUT {
                return -1;
            }
            if e == libc::EINTR {
                return -1;
            }
        }
    }
}
unsafe extern "C" fn b_sem_wait(s: *mut c_void) -> c_int {
    unsafe { sem_wait_until(s, std::ptr::null()) }
}
unsafe extern "C" fn b_sem_timedwait(s: *mut c_void, abs: *const libc::timespec) -> c_int {
    if abs.is_null() {
        set_errno(libc::EINVAL);
        return -1;
    }
    unsafe { sem_wait_until(s, abs) }
}
unsafe extern "C" fn b_sem_getvalue(s: *mut c_void, v: *mut c_int) -> c_int {
    unsafe { *v = sem_word(s).load(Ordering::Acquire) as c_int };
    0
}

// ---- setjmp: bionic's jmp_buf is smaller than glibc's when the signal
// mask is saved, so always call glibc's __sigsetjmp(env, 0). These are
// tail jumps (setjmp returns twice: no frame of ours may sit between). ----

unsafe extern "C" {
    fn __sigsetjmp(env: *mut c_void, savemask: c_int) -> c_int;
}

#[cfg(target_arch = "x86_64")]
std::arch::global_asm!(
    ".globl a2_bionic_setjmp",
    ".type a2_bionic_setjmp,@function",
    "a2_bionic_setjmp:",
    "xor esi, esi",
    "jmp {f}",
    f = sym __sigsetjmp,
);
#[cfg(target_arch = "aarch64")]
std::arch::global_asm!(
    ".globl a2_bionic_setjmp",
    ".type a2_bionic_setjmp,%function",
    "a2_bionic_setjmp:",
    "mov w1, #0",
    "b {f}",
    f = sym __sigsetjmp,
);
unsafe extern "C" {
    fn a2_bionic_setjmp();
}

// ---- getaddrinfo: bionic's struct addrinfo has ai_canonname before
// ai_addr, and different AI_* flags and EAI_* codes ----

#[repr(C)]
pub struct BAddrinfo {
    flags: c_int,
    family: c_int,
    socktype: c_int,
    protocol: c_int,
    addrlen: libc::socklen_t,
    canonname: *mut c_char,
    addr: *mut libc::sockaddr,
    next: *mut BAddrinfo,
}

const AI_MAP: [(c_int, c_int); 7] = [
    (0x1, libc::AI_PASSIVE),
    (0x2, libc::AI_CANONNAME),
    (0x4, libc::AI_NUMERICHOST),
    (0x8, libc::AI_NUMERICSERV),
    (0x100, libc::AI_ALL),
    (0x400, libc::AI_ADDRCONFIG),
    (0x800, libc::AI_V4MAPPED),
];

fn eai_to_bionic(e: c_int) -> c_int {
    match e {
        0 => 0,
        libc::EAI_AGAIN => 2,
        libc::EAI_BADFLAGS => 3,
        libc::EAI_FAIL => 4,
        libc::EAI_FAMILY => 5,
        libc::EAI_MEMORY => 6,
        libc::EAI_NODATA => 7,
        libc::EAI_NONAME => 8,
        libc::EAI_SERVICE => 9,
        libc::EAI_SOCKTYPE => 10,
        libc::EAI_SYSTEM => 11,
        libc::EAI_OVERFLOW => 14,
        _ => 4,
    }
}

unsafe extern "C" fn b_getaddrinfo(
    node: *const c_char,
    service: *const c_char,
    hints: *const BAddrinfo,
    res: *mut *mut BAddrinfo,
) -> c_int {
    let mut h: libc::addrinfo = unsafe { std::mem::zeroed() };
    if !hints.is_null() {
        let b = unsafe { &*hints };
        h.ai_flags = AI_MAP.iter().filter(|(bf, _)| b.flags & bf != 0).fold(0, |a, (_, g)| a | g);
        h.ai_family = b.family;
        h.ai_socktype = b.socktype;
        h.ai_protocol = b.protocol;
    }
    let mut out: *mut libc::addrinfo = std::ptr::null_mut();
    let r = unsafe { libc::getaddrinfo(node, service, if hints.is_null() { std::ptr::null() } else { &h }, &mut out) };
    if r != 0 {
        return eai_to_bionic(r);
    }
    let mut head: *mut BAddrinfo = std::ptr::null_mut();
    let mut tail: *mut *mut BAddrinfo = &mut head;
    let mut cur = out;
    while !cur.is_null() {
        let g = unsafe { &*cur };
        let addr = if g.ai_addr.is_null() {
            std::ptr::null_mut()
        } else {
            let p = unsafe { libc::malloc(g.ai_addrlen as usize) } as *mut libc::sockaddr;
            unsafe { std::ptr::copy_nonoverlapping(g.ai_addr as *const u8, p as *mut u8, g.ai_addrlen as usize) };
            p
        };
        let canon = if g.ai_canonname.is_null() { std::ptr::null_mut() } else { unsafe { libc::strdup(g.ai_canonname) } };
        let node = Box::into_raw(Box::new(BAddrinfo {
            flags: g.ai_flags,
            family: g.ai_family,
            socktype: g.ai_socktype,
            protocol: g.ai_protocol,
            addrlen: g.ai_addrlen,
            canonname: canon,
            addr,
            next: std::ptr::null_mut(),
        }));
        unsafe {
            *tail = node;
            tail = &mut (*node).next;
        }
        cur = g.ai_next;
    }
    unsafe { libc::freeaddrinfo(out) };
    unsafe { *res = head };
    0
}

unsafe extern "C" fn b_freeaddrinfo(mut ai: *mut BAddrinfo) {
    while !ai.is_null() {
        let n = unsafe { Box::from_raw(ai) };
        unsafe {
            libc::free(n.addr as *mut c_void);
            libc::free(n.canonname as *mut c_void);
        }
        ai = n.next;
    }
}

unsafe extern "C" fn b_gai_strerror(e: c_int) -> *const c_char {
    let s: &CStr = match e {
        0 => c"Success",
        2 => c"Temporary failure in name resolution",
        3 => c"Invalid value for ai_flags",
        4 => c"Non-recoverable failure in name resolution",
        5 => c"ai_family not supported",
        6 => c"Memory allocation failure",
        7 => c"No address associated with hostname",
        8 => c"hostname nor servname provided, or not known",
        9 => c"servname not supported for ai_socktype",
        10 => c"ai_socktype not supported",
        11 => c"System error returned in errno",
        14 => c"Argument buffer overflow",
        _ => c"Unknown error",
    };
    s.as_ptr()
}

// ---- sysconf / pathconf: different _SC_* / _PC_* numbering ----

unsafe extern "C" fn b_sysconf(name: c_int) -> libc::c_long {
    match sc_to_host(name) {
        Some(h) => unsafe { libc::sysconf(h) },
        None => {
            set_errno(libc::EINVAL);
            -1
        }
    }
}
unsafe extern "C" fn b_pathconf(p: *const c_char, name: c_int) -> libc::c_long {
    match pc_to_host(name) {
        Some(h) => unsafe { libc::pathconf(p, h) },
        None => {
            set_errno(libc::EINVAL);
            -1
        }
    }
}
unsafe extern "C" fn b_fpathconf(fd: c_int, name: c_int) -> libc::c_long {
    match pc_to_host(name) {
        Some(h) => unsafe { libc::fpathconf(fd, h) },
        None => {
            set_errno(libc::EINVAL);
            -1
        }
    }
}

// ---- strings ----

/// bionic `strerror_r` is the POSIX one (int); glibc's symbol is GNU.
unsafe extern "C" fn b_strerror_r(e: c_int, buf: *mut c_char, n: usize) -> c_int {
    unsafe extern "C" {
        fn __xpg_strerror_r(e: c_int, buf: *mut c_char, n: usize) -> c_int;
    }
    unsafe { __xpg_strerror_r(e, buf, n) }
}
unsafe extern "C" fn b_gnu_strerror_r(e: c_int, buf: *mut c_char, n: usize) -> *mut c_char {
    // musl solo tiene la POSIX: el texto queda en `buf`.
    #[cfg(target_env = "musl")]
    unsafe {
        b_strerror_r(e, buf, n);
        buf
    }
    #[cfg(not(target_env = "musl"))]
    {
        unsafe extern "C" {
            fn strerror_r(e: c_int, buf: *mut c_char, n: usize) -> *mut c_char;
        }
        unsafe { strerror_r(e, buf, n) }
    }
}

thread_local! {
    static BASENAME: std::cell::RefCell<[u8; 4096]> = const { std::cell::RefCell::new([0; 4096]) };
}
/// POSIX basename (bionic's `basename`; glibc's symbol is the GNU one).
unsafe extern "C" fn b_basename(p: *const c_char) -> *mut c_char {
    let s: &[u8] = if p.is_null() { b"" } else { unsafe { CStr::from_ptr(p) }.to_bytes() };
    let trimmed = {
        let mut e = s.len();
        while e > 1 && s[e - 1] == b'/' {
            e -= 1;
        }
        &s[..e]
    };
    let out: &[u8] = if trimmed.is_empty() {
        b"."
    } else if trimmed == b"/" {
        b"/"
    } else {
        match trimmed.iter().rposition(|c| *c == b'/') {
            Some(i) => &trimmed[i + 1..],
            None => trimmed,
        }
    };
    BASENAME.with(|b| {
        let mut b = b.borrow_mut();
        let n = out.len().min(4095);
        b[..n].copy_from_slice(&out[..n]);
        b[n] = 0;
        b.as_mut_ptr() as *mut c_char
    })
}

// ---- misc ----

/// BSD ctype table (`_ctype_`, 1 + 256 entries) used by bionic's
/// ctype macros in older NDK code.
#[repr(C)]
pub struct Ctype(pub [u8; 257]);
pub static BIONIC_CTYPE: Ctype = Ctype(ctype_table());
/// bionic declares `extern const char* _ctype_;`: a pointer to the table.
#[repr(C)]
pub struct CtypePtr(pub *const u8);
unsafe impl Sync for CtypePtr {}
pub static BIONIC_CTYPE_PTR: CtypePtr = CtypePtr(BIONIC_CTYPE.0.as_ptr());

const fn ctype_table() -> [u8; 257] {
    const U: u8 = 0x01;
    const L: u8 = 0x02;
    const N: u8 = 0x04;
    const S: u8 = 0x08;
    const P: u8 = 0x10;
    const C: u8 = 0x20;
    const X: u8 = 0x40;
    const B: u8 = 0x80;
    let mut t = [0u8; 257];
    let mut c = 0usize;
    while c < 128 {
        let ch = c as u8;
        let mut f = 0u8;
        if ch < 0x20 || ch == 0x7f {
            f |= C;
        }
        if ch == b' ' || (ch >= 0x09 && ch <= 0x0d) {
            f |= S;
        }
        if ch == b' ' {
            f |= B;
        }
        if ch.is_ascii_uppercase() {
            f |= U;
        }
        if ch.is_ascii_lowercase() {
            f |= L;
        }
        if ch.is_ascii_digit() {
            f |= N;
        }
        if ch.is_ascii_punctuation() {
            f |= P;
        }
        if ch.is_ascii_hexdigit() && !ch.is_ascii_digit() {
            f |= X;
        }
        t[c + 1] = f;
        c += 1;
    }
    t
}

pub static PROGNAME: std::sync::Mutex<Option<std::ffi::CString>> = std::sync::Mutex::new(None);
static DEFAULT_PROGNAME: &CStr = c"app_process64";

/// Canario de pila que leen las librerías compiladas con el NDK antiguo.
static STACK_CHK_GUARD: usize = 0x00a5_7e01_d3c1_9b00;

// Los valores FP_* de bionic no son los de glibc ni musl.
fn fp_class(c: std::num::FpCategory) -> c_int {
    use std::num::FpCategory::*;
    match c { Infinite => 1, Nan => 2, Normal => 4, Subnormal => 8, Zero => 16 }
}
extern "C" fn b_fpclassifyd(x: f64) -> c_int { fp_class(x.classify()) }
extern "C" fn b_fpclassifyf(x: f32) -> c_int { fp_class(x.classify()) }
extern "C" fn b_isfinite(x: f64) -> c_int { x.is_finite() as c_int }
extern "C" fn b_isfinitef(x: f32) -> c_int { x.is_finite() as c_int }
extern "C" fn b_isnormal(x: f64) -> c_int { x.is_normal() as c_int }
extern "C" fn b_isnormalf(x: f32) -> c_int { x.is_normal() as c_int }

/// Las variables de entorno de una app Android. Las del PC no se ven: `LANG`
/// tumbaba a quien confía en ella y `HOME` o `USER` son cosa del usuario.
/// Cada valor es «NOMBRE=valor» y nunca se libera (`getenv` da punteros).
static ENV: std::sync::Mutex<Vec<&'static std::ffi::CStr>> = std::sync::Mutex::new(Vec::new());
/// Lo que ve quien lee `environ` sin más.
static ENVIRON: [std::sync::atomic::AtomicPtr<c_char>; 5] = [const { std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()) }; 5];
static ENVIRON_AT: std::sync::atomic::AtomicPtr<c_char> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

fn env_list() -> std::sync::MutexGuard<'static, Vec<&'static std::ffi::CStr>> {
    let mut all = ENV.lock().unwrap_or_else(|e| e.into_inner());
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        *all = vec![c"PATH=/system/bin:/system/xbin", c"ANDROID_ROOT=/system", c"ANDROID_DATA=/data", c"EXTERNAL_STORAGE=/sdcard"];
        for (slot, v) in ENVIRON.iter().zip(all.iter()) { slot.store(v.as_ptr() as *mut c_char, std::sync::atomic::Ordering::Relaxed); }
        ENVIRON_AT.store(ENVIRON.as_ptr() as *mut c_char, std::sync::atomic::Ordering::Release);
    });
    all
}
fn env_at(all: &[&'static std::ffi::CStr], name: &[u8]) -> Option<usize> {
    all.iter().position(|v| v.to_bytes().strip_prefix(name).is_some_and(|r| r.first() == Some(&b'=')))
}
unsafe extern "C" fn b_getenv(name: *const c_char) -> *const c_char {
    let name = std::ffi::CStr::from_ptr(name).to_bytes();
    let all = env_list();
    env_at(&all, name).map_or(std::ptr::null(), |i| all[i].as_ptr().add(name.len() + 1))
}
unsafe extern "C" fn b_unsetenv(name: *const c_char) -> c_int {
    let mut all = env_list();
    if let Some(i) = env_at(&all, std::ffi::CStr::from_ptr(name).to_bytes()) { all.remove(i); }
    0
}
unsafe extern "C" fn b_setenv(name: *const c_char, value: *const c_char, replace: c_int) -> c_int {
    let (name, value) = (std::ffi::CStr::from_ptr(name).to_bytes(), std::ffi::CStr::from_ptr(value).to_bytes());
    let mut all = env_list();
    let old = env_at(&all, name);
    if old.is_some() && replace == 0 { return 0; }
    let Ok(v) = std::ffi::CString::new([name, b"=", value].concat()) else { return -1 };
    let v: &'static std::ffi::CStr = Box::leak(v.into_boxed_c_str());
    match old { Some(i) => all[i] = v, None => all.push(v) }
    0
}
unsafe extern "C" fn b_putenv(pair: *const c_char) -> c_int {
    let pair = std::ffi::CStr::from_ptr(pair);
    let Some(n) = pair.to_bytes().iter().position(|b| *b == b'=') else { return b_unsetenv(pair.as_ptr()) };
    let name = std::ffi::CString::new(&pair.to_bytes()[..n]).unwrap_or_default();
    b_setenv(name.as_ptr(), pair.as_ptr().add(n + 1), 1)
}
unsafe extern "C" fn b_clearenv() -> c_int { env_list().clear(); 0 }

unsafe extern "C" fn b_getprogname() -> *const c_char {
    let g = PROGNAME.lock().unwrap_or_else(|e| e.into_inner());
    // The CString is never dropped once set (only replaced at startup).
    g.as_ref().map_or(DEFAULT_PROGNAME.as_ptr(), |c| c.as_ptr())
}

/// bionic `mallinfo` has size_t fields: glibc's `mallinfo2`.
unsafe extern "C" fn b_mallinfo(out: *mut [usize; 10]) -> *mut [usize; 10] {
    // Returned by value through the hidden result pointer (sret).
    #[cfg(target_env = "musl")]
    unsafe { *out = [0; 10] };
    #[cfg(not(target_env = "musl"))]
    unsafe {
        unsafe extern "C" {
            fn mallinfo2() -> [usize; 10];
        }
        *out = mallinfo2();
    }
    out
}

/// `flock` tomados por código nativo: (descriptor, dispositivo, inodo).
static FLOCKS: std::sync::Mutex<Vec<(i32, u64, u64)>> = std::sync::Mutex::new(Vec::new());

fn inode(fd: i32) -> Option<(u64, u64)> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    (unsafe { libc::fstat(fd, &mut st) } == 0).then_some((st.st_dev as u64, st.st_ino as u64))
}

unsafe extern "C" fn b_flock(fd: i32, op: i32) -> i32 {
    let r = libc::flock(fd, op);
    if r == 0 {
        let e = *libc::__errno_location();
        let mut held = FLOCKS.lock().unwrap_or_else(|e| e.into_inner());
        held.retain(|h| h.0 != fd);
        if op & libc::LOCK_UN == 0 {
            if let Some((d, i)) = inode(fd) { held.push((fd, d, i)); }
        }
        *libc::__errno_location() = e;
    }
    r
}

/// La app mata su proceso (`System.exit`) con otras pantallas suyas vivas:
/// era un proceso aparte (`android:process`). Aquí comparten el nuestro, así
/// que se suelta a mano lo que el núcleo soltaría al morir.
pub(crate) fn release_flocks() -> usize {
    let held = std::mem::take(&mut *FLOCKS.lock().unwrap_or_else(|e| e.into_inner()));
    // El descriptor pudo cerrarse y reutilizarse: solo si es el mismo fichero.
    held.into_iter().filter(|&(fd, d, i)| inode(fd) == Some((d, i)) && unsafe { libc::flock(fd, libc::LOCK_UN) } == 0).count()
}

type Body = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
struct Start { body: Body, arg: *mut c_void, owner: Option<super::gil::Identity> }

unsafe extern "C" fn thread_main(p: *mut c_void) -> *mut c_void {
    // `pthread_exit` no vuelve aquí: que no quede nada por soltar.
    let Start { body, arg, owner } = *unsafe { Box::from_raw(p as *mut Start) };
    super::gil::inherit(owner);
    unsafe { body(arg) }
}

/// El hilo nuevo trabaja para la app de quien lo crea.
unsafe extern "C" fn b_pthread_create(out: *mut libc::pthread_t, attr: *const libc::pthread_attr_t, body: Body, arg: *mut c_void) -> c_int {
    let start = Box::into_raw(Box::new(Start { body, arg, owner: super::gil::owner_for(body as usize) }));
    unsafe {
        let r = libc::pthread_create(out, attr, std::mem::transmute::<Body, _>(thread_main), start.cast());
        if r != 0 { drop(Box::from_raw(start)); }
        r
    }
}

pub(crate) fn abi_shim(name: &str) -> Option<usize> {
    Some(match name {
        "flock" => b_flock as usize,
        "pthread_create" => b_pthread_create as usize,
        "sigemptyset" => b_sigemptyset as usize,
        "sigfillset" => b_sigfillset as usize,
        "sigaddset" => b_sigaddset as usize,
        "sigdelset" => b_sigdelset as usize,
        "sigismember" => b_sigismember as usize,
        "sigprocmask" => b_sigprocmask as usize,
        "pthread_sigmask" => b_pthread_sigmask as usize,
        "sigsuspend" => b_sigsuspend as usize,
        "sigpending" => b_sigpending as usize,
        "sigwait" => b_sigwait as usize,
        "sigaction" => b_sigaction as usize,
        "signal" => b_signal as usize,
        "sem_init" => b_sem_init as usize,
        "sem_destroy" => b_sem_destroy as usize,
        "sem_post" => b_sem_post as usize,
        "sem_wait" => b_sem_wait as usize,
        "sem_trywait" => b_sem_trywait as usize,
        "sem_timedwait" => b_sem_timedwait as usize,
        "sem_getvalue" => b_sem_getvalue as usize,
        "setjmp" | "sigsetjmp" => a2_bionic_setjmp as usize,
        "getaddrinfo" => b_getaddrinfo as usize,
        "freeaddrinfo" => b_freeaddrinfo as usize,
        "gai_strerror" => b_gai_strerror as usize,
        "sysconf" => b_sysconf as usize,
        "pathconf" => b_pathconf as usize,
        "fpathconf" => b_fpathconf as usize,
        "strerror_r" => b_strerror_r as usize,
        "__gnu_strerror_r" => b_gnu_strerror_r as usize,
        "basename" => b_basename as usize,
        "_ctype_" => &BIONIC_CTYPE_PTR as *const CtypePtr as usize,
        "getprogname" => b_getprogname as usize,
        "getenv" | "secure_getenv" => b_getenv as usize,
        "setenv" => b_setenv as usize,
        "unsetenv" => b_unsetenv as usize,
        "putenv" => b_putenv as usize,
        "clearenv" => b_clearenv as usize,
        "environ" | "__environ" => {
            drop(env_list());
            &ENVIRON_AT as *const _ as usize
        }
        "__stack_chk_guard" => &STACK_CHK_GUARD as *const usize as usize,
        "__fpclassify" | "__fpclassifyd" => b_fpclassifyd as usize,
        "__fpclassifyf" => b_fpclassifyf as usize,
        "__isfinite" => b_isfinite as usize,
        "__isfinitef" => b_isfinitef as usize,
        "__isnormal" => b_isnormal as usize,
        "__isnormalf" => b_isnormalf as usize,
        "mallinfo" => b_mallinfo as usize,
        _ => return None,
    })
}

/// bionic `sc_to_host` constant → glibc (generated from the NDK and glibc headers).
fn sc_to_host(b: c_int) -> Option<c_int> {
    Some(match b {
        0 => 0, // _SC_ARG_MAX
        1 => 36, // _SC_BC_BASE_MAX
        2 => 37, // _SC_BC_DIM_MAX
        3 => 38, // _SC_BC_SCALE_MAX
        4 => 39, // _SC_BC_STRING_MAX
        5 => 1, // _SC_CHILD_MAX
        6 => 2, // _SC_CLK_TCK
        7 => 40, // _SC_COLL_WEIGHTS_MAX
        8 => 42, // _SC_EXPR_NEST_MAX
        9 => 43, // _SC_LINE_MAX
        10 => 3, // _SC_NGROUPS_MAX
        11 => 4, // _SC_OPEN_MAX
        12 => 88, // _SC_PASS_MAX
        13 => 47, // _SC_2_C_BIND
        14 => 48, // _SC_2_C_DEV
        15 => 96, // _SC_2_C_VERSION
        16 => 95, // _SC_2_CHAR_TERM
        17 => 49, // _SC_2_FORT_DEV
        18 => 50, // _SC_2_FORT_RUN
        19 => 52, // _SC_2_LOCALEDEF
        20 => 51, // _SC_2_SW_DEV
        21 => 97, // _SC_2_UPE
        22 => 46, // _SC_2_VERSION
        23 => 7, // _SC_JOB_CONTROL
        24 => 8, // _SC_SAVED_IDS
        25 => 29, // _SC_VERSION
        26 => 44, // _SC_RE_DUP_MAX
        27 => 5, // _SC_STREAM_MAX
        28 => 6, // _SC_TZNAME_MAX
        29 => 92, // _SC_XOPEN_CRYPT
        30 => 93, // _SC_XOPEN_ENH_I18N
        31 => 94, // _SC_XOPEN_SHM
        32 => 89, // _SC_XOPEN_VERSION
        33 => 90, // _SC_XOPEN_XCU_VERSION
        34 => 130, // _SC_XOPEN_REALTIME
        35 => 131, // _SC_XOPEN_REALTIME_THREADS
        36 => 129, // _SC_XOPEN_LEGACY
        37 => 87, // _SC_ATEXIT_MAX
        38 => 60, // _SC_IOV_MAX
        39 => 30, // _SC_PAGESIZE
        40 => 30, // _SC_PAGE_SIZE
        41 => 91, // _SC_XOPEN_UNIX
        42 => 125, // _SC_XBS5_ILP32_OFF32
        43 => 126, // _SC_XBS5_ILP32_OFFBIG
        44 => 127, // _SC_XBS5_LP64_OFF64
        45 => 128, // _SC_XBS5_LPBIG_OFFBIG
        46 => 23, // _SC_AIO_LISTIO_MAX
        47 => 24, // _SC_AIO_MAX
        48 => 25, // _SC_AIO_PRIO_DELTA_MAX
        49 => 26, // _SC_DELAYTIMER_MAX
        50 => 27, // _SC_MQ_OPEN_MAX
        51 => 28, // _SC_MQ_PRIO_MAX
        52 => 31, // _SC_RTSIG_MAX
        53 => 32, // _SC_SEM_NSEMS_MAX
        54 => 33, // _SC_SEM_VALUE_MAX
        55 => 34, // _SC_SIGQUEUE_MAX
        56 => 35, // _SC_TIMER_MAX
        57 => 12, // _SC_ASYNCHRONOUS_IO
        58 => 15, // _SC_FSYNC
        59 => 16, // _SC_MAPPED_FILES
        60 => 17, // _SC_MEMLOCK
        61 => 18, // _SC_MEMLOCK_RANGE
        62 => 19, // _SC_MEMORY_PROTECTION
        63 => 20, // _SC_MESSAGE_PASSING
        64 => 13, // _SC_PRIORITIZED_IO
        65 => 10, // _SC_PRIORITY_SCHEDULING
        66 => 9, // _SC_REALTIME_SIGNALS
        67 => 21, // _SC_SEMAPHORES
        68 => 22, // _SC_SHARED_MEMORY_OBJECTS
        69 => 14, // _SC_SYNCHRONIZED_IO
        70 => 11, // _SC_TIMERS
        71 => 69, // _SC_GETGR_R_SIZE_MAX
        72 => 70, // _SC_GETPW_R_SIZE_MAX
        73 => 71, // _SC_LOGIN_NAME_MAX
        74 => 73, // _SC_THREAD_DESTRUCTOR_ITERATIONS
        75 => 74, // _SC_THREAD_KEYS_MAX
        76 => 75, // _SC_THREAD_STACK_MIN
        77 => 76, // _SC_THREAD_THREADS_MAX
        78 => 72, // _SC_TTY_NAME_MAX
        79 => 67, // _SC_THREADS
        80 => 77, // _SC_THREAD_ATTR_STACKADDR
        81 => 78, // _SC_THREAD_ATTR_STACKSIZE
        82 => 79, // _SC_THREAD_PRIORITY_SCHEDULING
        83 => 80, // _SC_THREAD_PRIO_INHERIT
        84 => 81, // _SC_THREAD_PRIO_PROTECT
        85 => 68, // _SC_THREAD_SAFE_FUNCTIONS
        96 => 83, // _SC_NPROCESSORS_CONF
        97 => 84, // _SC_NPROCESSORS_ONLN
        98 => 85, // _SC_PHYS_PAGES
        99 => 86, // _SC_AVPHYS_PAGES
        100 => 149, // _SC_MONOTONIC_CLOCK
        101 => 168, // _SC_2_PBS
        102 => 169, // _SC_2_PBS_ACCOUNTING
        103 => 175, // _SC_2_PBS_CHECKPOINT
        104 => 170, // _SC_2_PBS_LOCATE
        105 => 171, // _SC_2_PBS_MESSAGE
        106 => 172, // _SC_2_PBS_TRACK
        107 => 132, // _SC_ADVISORY_INFO
        108 => 133, // _SC_BARRIERS
        109 => 137, // _SC_CLOCK_SELECTION
        110 => 138, // _SC_CPUTIME
        111 => 180, // _SC_HOST_NAME_MAX
        112 => 235, // _SC_IPV6
        113 => 236, // _SC_RAW_SOCKETS
        114 => 153, // _SC_READER_WRITER_LOCKS
        115 => 155, // _SC_REGEXP
        116 => 157, // _SC_SHELL
        117 => 159, // _SC_SPAWN
        118 => 154, // _SC_SPIN_LOCKS
        119 => 160, // _SC_SPORADIC_SERVER
        120 => 241, // _SC_SS_REPL_MAX
        121 => 173, // _SC_SYMLOOP_MAX
        122 => 139, // _SC_THREAD_CPUTIME
        123 => 82, // _SC_THREAD_PROCESS_SHARED
        124 => 247, // _SC_THREAD_ROBUST_PRIO_INHERIT
        125 => 248, // _SC_THREAD_ROBUST_PRIO_PROTECT
        126 => 161, // _SC_THREAD_SPORADIC_SERVER
        127 => 164, // _SC_TIMEOUTS
        128 => 181, // _SC_TRACE
        129 => 182, // _SC_TRACE_EVENT_FILTER
        130 => 242, // _SC_TRACE_EVENT_NAME_MAX
        131 => 183, // _SC_TRACE_INHERIT
        132 => 184, // _SC_TRACE_LOG
        133 => 243, // _SC_TRACE_NAME_MAX
        134 => 244, // _SC_TRACE_SYS_MAX
        135 => 245, // _SC_TRACE_USER_EVENT_MAX
        136 => 165, // _SC_TYPED_MEMORY_OBJECTS
        137 => 237, // _SC_V7_ILP32_OFF32
        138 => 238, // _SC_V7_ILP32_OFFBIG
        139 => 239, // _SC_V7_LP64_OFF64
        140 => 240, // _SC_V7_LPBIG_OFFBIG
        141 => 246, // _SC_XOPEN_STREAMS
        143 => 185, // _SC_LEVEL1_ICACHE_SIZE
        144 => 186, // _SC_LEVEL1_ICACHE_ASSOC
        145 => 187, // _SC_LEVEL1_ICACHE_LINESIZE
        146 => 188, // _SC_LEVEL1_DCACHE_SIZE
        147 => 189, // _SC_LEVEL1_DCACHE_ASSOC
        148 => 190, // _SC_LEVEL1_DCACHE_LINESIZE
        149 => 191, // _SC_LEVEL2_CACHE_SIZE
        150 => 192, // _SC_LEVEL2_CACHE_ASSOC
        151 => 193, // _SC_LEVEL2_CACHE_LINESIZE
        152 => 194, // _SC_LEVEL3_CACHE_SIZE
        153 => 195, // _SC_LEVEL3_CACHE_ASSOC
        154 => 196, // _SC_LEVEL3_CACHE_LINESIZE
        155 => 197, // _SC_LEVEL4_CACHE_SIZE
        156 => 198, // _SC_LEVEL4_CACHE_ASSOC
        157 => 199, // _SC_LEVEL4_CACHE_LINESIZE
        _ => return None,
    })
}

/// bionic `pc_to_host` constant → glibc (generated from the NDK and glibc headers).
fn pc_to_host(b: c_int) -> Option<c_int> {
    Some(match b {
        0 => 13, // _PC_FILESIZEBITS
        1 => 0, // _PC_LINK_MAX
        2 => 1, // _PC_MAX_CANON
        3 => 2, // _PC_MAX_INPUT
        4 => 3, // _PC_NAME_MAX
        5 => 4, // _PC_PATH_MAX
        6 => 5, // _PC_PIPE_BUF
        7 => 20, // _PC_2_SYMLINKS
        8 => 18, // _PC_ALLOC_SIZE_MIN
        9 => 14, // _PC_REC_INCR_XFER_SIZE
        10 => 15, // _PC_REC_MAX_XFER_SIZE
        11 => 16, // _PC_REC_MIN_XFER_SIZE
        12 => 17, // _PC_REC_XFER_ALIGN
        13 => 19, // _PC_SYMLINK_MAX
        14 => 6, // _PC_CHOWN_RESTRICTED
        15 => 7, // _PC_NO_TRUNC
        16 => 8, // _PC_VDISABLE
        17 => 10, // _PC_ASYNC_IO
        18 => 11, // _PC_PRIO_IO
        19 => 9, // _PC_SYNC_IO
        _ => return None,
    })
}

#[cfg(test)]
mod flock_tests {
    use super::*;
    use std::os::fd::AsRawFd;

    #[test]
    fn exit_releases_native_flocks() {
        let path = std::env::temp_dir().join(format!("a2-flock-{}", std::process::id()));
        let (a, b) = (std::fs::File::create(&path).unwrap(), std::fs::File::open(&path).unwrap());
        let try_lock = |f: &std::fs::File| unsafe { b_flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        assert_eq!(try_lock(&a), 0);
        assert_eq!(try_lock(&b), -1);
        assert!(release_flocks() >= 1);
        assert_eq!(try_lock(&b), 0);
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod env_tests {
    use super::*;

    #[test]
    fn apps_do_not_see_the_host_environment() {
        let get = |n: &std::ffi::CStr| unsafe {
            let p = b_getenv(n.as_ptr());
            (!p.is_null()).then(|| std::ffi::CStr::from_ptr(p).to_str().unwrap().to_string())
        };
        assert!(std::env::var_os("PATH").is_some());
        assert_eq!((get(c"LANG"), get(c"HOME"), get(c"ANDROID_ROOT")), (None, None, Some("/system".into())));
        unsafe {
            b_setenv(c"A2X".as_ptr(), c"1".as_ptr(), 1);
            b_setenv(c"A2X".as_ptr(), c"2".as_ptr(), 0);
            assert_eq!(get(c"A2X").as_deref(), Some("1"));
            b_putenv(c"A2X=3".as_ptr());
            assert_eq!(get(c"A2X").as_deref(), Some("3"));
            b_unsetenv(c"A2X".as_ptr());
        }
        assert_eq!(get(c"A2X"), None);
        assert_eq!(std::env::var_os("A2X"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un hilo de una biblioteca es de la app que lo crea aunque, antes de que
    /// llame a Java, otra ejecute código nativo.
    #[test]
    fn native_threads_belong_to_their_creator() {
        use crate::native::gil;
        use crate::profile::ApiProfile;
        unsafe extern "C" fn body(gate: *mut c_void) -> *mut c_void {
            let gate = unsafe { &*(gate as *const std::sync::Barrier) };
            gate.wait();
            Box::into_raw(Box::new(gil::identity())).cast()
        }
        let id = |p: &str| Some((Some(p.to_string()), ApiProfile::Android17));
        let gate = std::sync::Barrier::new(2);
        let before = gil::set_identity(id("com.tienda"));
        let made = unsafe {
            let mut t: libc::pthread_t = std::mem::zeroed();
            assert_eq!(b_pthread_create(&mut t, std::ptr::null(), body, &gate as *const _ as *mut c_void), 0);
            gil::set_identity(id("com.ajustes"));
            gate.wait();
            let mut r = std::ptr::null_mut();
            libc::pthread_join(t, &mut r);
            *Box::from_raw(r as *mut Option<gil::Identity>)
        };
        gil::inherit(before);
        assert_eq!(made, id("com.tienda"));
    }
}
