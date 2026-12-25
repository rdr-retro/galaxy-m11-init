//! Librerías ARM64 en un PC x86-64: puentes entre el código traducido
//! (`asteroid-arm`) y la bionic, el JNI y las API del sistema que ya usa el
//! código nativo del propio PC.
//!
//! La mayoría de funciones pasan tal cual. Aquí están las que no: las que
//! reciben punteros a función o un `va_list`, y las estructuras y constantes
//! que en ARM64 son distintas.

use super::{bionic, jnienv, registry};
use asteroid_arm::cpu::Cpu;
use asteroid_arm::run::{self, Adapt, Narrow};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::OnceLock;

pub const ABI: &str = "arm64-v8a";

/// Símbolos que son datos: el código ARM los lee en su dirección real.
const DATA: &[&str] = &[
    "__sF", "stdin", "stdout", "stderr", "environ", "__environ", "_ctype_", "__stack_chk_guard", "timezone", "daylight", "tzname",
    "optarg", "optind", "opterr", "optopt", "signgam", "__progname", "in6addr_any", "in6addr_loopback",
    "__fe_dfl_env", "sys_siglist", "sys_signame", "_tolower_tab_", "_toupper_tab_",
];

/// Funciones con punteros a función entre sus argumentos (bit = posición).
const CALLBACKS: &[(&str, u8)] = &[
    ("pthread_key_create", 1 << 1), ("pthread_once", 1 << 1), ("__cxa_atexit", 1), ("atexit", 1),
    ("__cxa_thread_atexit_impl", 1), ("__register_atfork", 7), ("pthread_atfork", 7), ("qsort", 1 << 3),
    ("bsearch", 1 << 4), ("lfind", 1 << 4), ("lsearch", 1 << 4), ("dl_iterate_phdr", 1), ("signal", 1 << 1),
    ("bsd_signal", 1 << 1), ("funopen", 0b11110), ("tsearch", 1 << 2), ("tfind", 1 << 2), ("tdelete", 1 << 2),
    ("twalk", 1 << 1), ("tdestroy", 1 << 1), ("ftw", 1 << 1), ("nftw", 1 << 1), ("scandir", 0b1100),
    ("__system_property_foreach", 1), ("__system_property_read_callback", 1 << 1), ("__pthread_cleanup_push", 1 << 1),
    ("ALooper_addFd", 1 << 4), ("AInputQueue_attachLooper", 1 << 3), ("glDebugMessageCallback", 1), ("glDebugMessageCallbackKHR", 1),
];

/// Funciones con un `va_list` (posición).
const VA_LISTS: &[(&str, u8)] = &[
    ("vprintf", 1), ("vfprintf", 2), ("vsprintf", 2), ("vsnprintf", 3), ("vasprintf", 2), ("vdprintf", 2),
    ("vscanf", 1), ("vsscanf", 2), ("vfscanf", 2), ("__vsnprintf_chk", 5), ("__vsprintf_chk", 4),
    ("vwprintf", 1), ("vswprintf", 3), ("vsyslog", 2), ("__android_log_vprint", 3),
];

/// Dirección que ve una librería ARM para el símbolo `name`.
pub fn resolve(name: &str) -> Option<usize> {
    if let Some(f) = special(name) {
        return Some(run::gate_special(f) as usize);
    }
    if name == "__cxa_thread_atexit" {
        return registry::lookup_global(name).or_else(|| resolve("__cxa_thread_atexit_impl"));
    }
    if name == "__fe_dfl_env" {
        // fenv_t de ARM64: FPCR y FPSR a cero.
        static DEFAULT: u64 = 0;
        return Some(&DEFAULT as *const u64 as usize);
    }
    let a = bionic::resolve(name)?;
    if DATA.contains(&name) || name.starts_with("AMEDIAFORMAT_KEY_") || name.starts_with("SL_IID_") || registry::lib_for_addr(a).is_some() {
        return Some(a);
    }
    Some(wrap(name, a))
}

/// Puerta para la función del sistema `a`, adaptada si hace falta.
fn wrap(name: &str, a: usize) -> usize {
    let functions = CALLBACKS.iter().find(|(n, _)| *n == name).map_or(0, |(_, m)| *m);
    let va = VA_LISTS.iter().find(|(n, _)| *n == name).map(|(_, k)| *k);
    let null = if name.starts_with("vk") { super::vulkan::allocator(name) } else { 0 };
    if functions != 0 || null != 0 || va.is_some() {
        run::gate_adapted(Adapt { f: a, functions, null, va, narrow: None }) as usize
    } else {
        run::gate_host(a) as usize
    }
}

fn special(name: &str) -> Option<run::Special> {
    Some(match name {
        "setjmp" | "_setjmp" | "sigsetjmp" => run::setjmp,
        "longjmp" | "_longjmp" | "siglongjmp" => run::longjmp,
        "pthread_create" => pthread_create,
        "pthread_exit" => pthread_exit,
        "pthread_getattr_np" => pthread_getattr,
        "sigaction" | "sigaction64" => sigaction,
        "dlsym" => dlsym,
        "__tls_get_addr" => run::tls_get_addr,
        "getauxval" => getauxval,
        "syscall" => syscall,
        "mprotect" => mprotect,
        "mremap" => mremap,
        "open" | "open64" => open,
        "__open_2" => open2,
        "openat" | "openat64" => openat,
        "__openat_2" => openat2,
        "fcntl" | "fcntl64" => fcntl,
        "stat" | "stat64" => stat,
        "lstat" | "lstat64" => lstat,
        "fstat" | "fstat64" => fstat,
        "fstatat" | "fstatat64" => fstatat,
        "epoll_ctl" => epoll_ctl,
        "epoll_wait" => epoll_wait,
        "epoll_pwait" => epoll_wait,
        "fesetenv" => fesetenv,
        "fegetenv" => fegetenv,
        "mallinfo" => mallinfo,
        "strtold" => strtold,
        "eglGetProcAddress" => get_proc_address,
        "vkGetInstanceProcAddr" => vk_instance_proc,
        "vkGetDeviceProcAddr" => vk_device_proc,
        _ => return None,
    })
}

/// Llama a la función de bionic `name` con los argumentos ya puestos en `c`.
unsafe fn bionic_call(c: &mut Cpu, name: &str) {
    match bionic::resolve(name) {
        Some(f) => run::call_host(c, f),
        None => c.x[0] = u64::MAX,
    }
}

// ---- hilos ----

struct Start {
    f: u64,
    arg: u64,
    /// App para la que trabaja: la del hilo que lo crea.
    owner: Option<super::gil::Identity>,
}

extern "C" fn thread_main(p: *mut c_void) -> *mut c_void {
    let s = unsafe { Box::from_raw(p as *mut Start) };
    super::gil::inherit(s.owner);
    unsafe { run::call(s.f, &[s.arg]) as *mut c_void }
}

unsafe fn pthread_create(c: &mut Cpu) {
    let s = Box::into_raw(Box::new(Start { f: c.x[2], arg: c.x[3], owner: super::gil::owner_for(c.x[2] as usize) }));
    c.x[2] = thread_main as *const () as u64;
    c.x[3] = s as u64;
    bionic_call(c, "pthread_create");
    if c.x[0] as i32 != 0 {
        drop(Box::from_raw(s));
    }
}

unsafe fn pthread_exit(c: &mut Cpu) {
    let v = c.x[0];
    run::unwind(c, v);
}

unsafe fn pthread_getattr(c: &mut Cpu) {
    let attr = c.x[1] as *mut libc::pthread_attr_t;
    bionic_call(c, "pthread_getattr_np");
    if c.x[0] as i32 == 0 {
        // La pila que ve el código ARM es la suya, no la del intérprete.
        let (base, len) = run::stack();
        libc::pthread_attr_setstack(attr, base as *mut c_void, len);
    }
}

unsafe fn sigaction(c: &mut Cpu) {
    let mut copy: [u64; 4];
    if c.x[1] != 0 {
        copy = *(c.x[1] as *const [u64; 4]);
        if copy[1] > 4096 {
            copy[1] = run::host_fn(copy[1]) as u64;
        }
        c.x[1] = copy.as_ptr() as u64;
    }
    let old = c.x[2] as *mut [u64; 4];
    bionic_call(c, "sigaction");
    if c.x[0] as i32 == 0 && !old.is_null() && (*old)[1] > 4096 {
        (*old)[1] = run::gate_host((*old)[1] as usize);
    }
}

// ---- enlazador ----

unsafe fn dlsym(c: &mut Cpu) {
    let name = CStr::from_ptr(c.x[1] as *const c_char).to_string_lossy().into_owned();
    bionic_call(c, "dlsym");
    if c.x[0] != 0 && registry::lib_for_addr(c.x[0] as usize).is_none() {
        c.x[0] = resolve(&name).unwrap_or(0) as u64;
    }
}

unsafe fn get_proc_address(c: &mut Cpu) {
    let name = CStr::from_ptr(c.x[0] as *const c_char).to_string_lossy().into_owned();
    // Las extensiones solo las conoce el controlador.
    c.x[0] = resolve(&name).or_else(|| super::ndk::proc_address(&name).map(|f| wrap(&name, f))).unwrap_or(0) as u64;
}

/// Cada función de Vulkan que se pide por su nombre sale con su puerta.
unsafe fn vk_proc(c: &mut Cpu, from: &str) {
    let name = CStr::from_ptr(c.x[1] as *const c_char).to_string_lossy().into_owned();
    bionic_call(c, from);
    if !super::vulkan::available() || c.x[0] == 0 { c.x[0] = 0; return; }
    c.x[0] = match special(&name) {
        Some(f) => run::gate_special(f),
        None => wrap(&name, c.x[0] as usize) as u64,
    };
}
unsafe fn vk_instance_proc(c: &mut Cpu) { vk_proc(c, "vkGetInstanceProcAddr") }
unsafe fn vk_device_proc(c: &mut Cpu) { vk_proc(c, "vkGetDeviceProcAddr") }

/// Capacidades que se anuncian: FP, NEON, CRC32, atómicas LSE y SDOT/UDOT.
const HWCAP: u64 = 1 | 1 << 1 | 1 << 7 | 1 << 8 | 1 << 20;

unsafe fn getauxval(c: &mut Cpu) {
    match c.x[0] {
        16 => c.x[0] = HWCAP,
        26 => c.x[0] = 0,
        _ => bionic_call(c, "getauxval"),
    }
}

/// MREMAP_DONTUNMAP cuenta con que el original se vuelva a leer del fichero,
/// y aquí el código de las librerías es una copia en memoria: se rechaza,
/// como en los núcleos que no lo tienen.
unsafe fn mremap(c: &mut Cpu) {
    if c.x[3] & libc::MREMAP_DONTUNMAP as u64 != 0 {
        *libc::__errno_location() = libc::EINVAL;
        c.x[0] = u64::MAX;
        return;
    }
    bionic_call(c, "mremap");
}

unsafe fn mprotect(c: &mut Cpu) {
    if c.x[2] & libc::PROT_EXEC as u64 != 0 { run::invalidate_range(c.x[0], c.x[1]); }
    bionic_call(c, "mprotect");
}

// ---- ficheros ----

/// O_DIRECTORY, O_NOFOLLOW, O_DIRECT y O_LARGEFILE cambian de bit.
const OPEN: [(u64, c_int); 4] = [
    (0o40000, libc::O_DIRECTORY), (0o100000, libc::O_NOFOLLOW), (0o200000, libc::O_DIRECT), (0o400000, 0o100000),
];
fn open_flags(f: u64) -> u64 {
    let mut r = f & 0xffff_ffff & !0o740000;
    for (a, h) in OPEN {
        if f & a != 0 { r |= h as u64; }
    }
    r
}
unsafe fn open(c: &mut Cpu) { c.x[1] = open_flags(c.x[1]); bionic_call(c, "open") }
unsafe fn open2(c: &mut Cpu) { c.x[1] = open_flags(c.x[1]); bionic_call(c, "__open_2") }
unsafe fn openat(c: &mut Cpu) { c.x[2] = open_flags(c.x[2]); bionic_call(c, "openat") }
unsafe fn openat2(c: &mut Cpu) { c.x[2] = open_flags(c.x[2]); bionic_call(c, "__openat_2") }

unsafe fn fcntl(c: &mut Cpu) {
    let cmd = c.x[1] as c_int;
    if cmd == libc::F_SETFL { c.x[2] = open_flags(c.x[2]); }
    bionic_call(c, "fcntl");
    if cmd == libc::F_GETFL && c.x[0] as c_int >= 0 {
        let f = c.x[0];
        let mut r = f & !OPEN.iter().fold(0, |m, (_, h)| m | *h as u64);
        for (a, h) in OPEN {
            if f & h as u64 != 0 { r |= a; }
        }
        c.x[0] = r;
    }
}

/// `struct stat` de ARM64 (la genérica del núcleo).
#[repr(C)]
struct ArmStat {
    dev: u64,
    ino: u64,
    mode: u32,
    nlink: u32,
    uid: u32,
    gid: u32,
    rdev: u64,
    pad: u64,
    size: i64,
    blksize: i32,
    pad2: i32,
    blocks: i64,
    times: [i64; 6],
    unused: [u32; 2],
}

unsafe fn with_stat(c: &mut Cpu, arg: usize, name: &str) {
    let out = c.x[arg] as *mut ArmStat;
    let mut s: libc::stat = std::mem::zeroed();
    c.x[arg] = &mut s as *mut _ as u64;
    bionic_call(c, name);
    if c.x[0] as c_int == 0 {
        *out = arm_stat(&s);
    }
}
fn arm_stat(s: &libc::stat) -> ArmStat {
    ArmStat {
        dev: s.st_dev, ino: s.st_ino, mode: s.st_mode, nlink: s.st_nlink as u32, uid: s.st_uid, gid: s.st_gid,
        rdev: s.st_rdev, pad: 0, size: s.st_size, blksize: s.st_blksize as i32, pad2: 0, blocks: s.st_blocks,
        times: [s.st_atime, s.st_atime_nsec, s.st_mtime, s.st_mtime_nsec, s.st_ctime, s.st_ctime_nsec], unused: [0; 2],
    }
}
unsafe fn stat(c: &mut Cpu) { with_stat(c, 1, "stat") }
unsafe fn lstat(c: &mut Cpu) { with_stat(c, 1, "lstat") }
unsafe fn fstat(c: &mut Cpu) { with_stat(c, 1, "fstat") }
unsafe fn fstatat(c: &mut Cpu) { with_stat(c, 2, "fstatat") }

/// En x86-64 `epoll_event` va empaquetado (12 bytes); en ARM64 ocupa 16.
#[repr(C)]
struct ArmEpoll {
    events: u32,
    pad: u32,
    data: u64,
}
unsafe fn epoll_ctl(c: &mut Cpu) {
    let p = c.x[3] as *const ArmEpoll;
    let mut e = libc::epoll_event { events: 0, u64: 0 };
    if !p.is_null() {
        e = libc::epoll_event { events: (*p).events, u64: (*p).data };
        c.x[3] = &mut e as *mut _ as u64;
    }
    c.x[0] = libc::epoll_ctl(c.x[0] as c_int, c.x[1] as c_int, c.x[2] as c_int, if p.is_null() { std::ptr::null_mut() } else { &mut e }) as u64;
}
unsafe fn epoll_wait(c: &mut Cpu) {
    let n = (c.x[2] as c_int).clamp(0, 4096);
    let mut v = vec![libc::epoll_event { events: 0, u64: 0 }; n as usize];
    let r = libc::epoll_wait(c.x[0] as c_int, v.as_mut_ptr(), n, c.x[3] as c_int);
    let out = c.x[1] as *mut ArmEpoll;
    for (k, e) in v.iter().take(r.max(0) as usize).enumerate() {
        *out.add(k) = ArmEpoll { events: e.events, pad: 0, data: e.u64 };
    }
    c.x[0] = r as u64;
}

/// `fenv_t` de ARM64: FPCR y FPSR.
unsafe fn fesetenv(c: &mut Cpu) {
    let p = c.x[0] as *const [u32; 2];
    (c.fpcr, c.fpsr) = ((*p)[0] as u64, (*p)[1] as u64);
    c.x[0] = 0;
}
unsafe fn fegetenv(c: &mut Cpu) {
    *(c.x[0] as *mut [u32; 2]) = [c.fpcr as u32, c.fpsr as u32];
    c.x[0] = 0;
}

/// Diez contadores que vuelven por la dirección de x8.
unsafe fn mallinfo(c: &mut Cpu) {
    *(c.x[8] as *mut [u64; 10]) = [0; 10];
}

/// `long double` es de 128 bits en ARM64: se pasa por f64.
unsafe fn strtold(c: &mut Cpu) {
    let d = libc::strtod(c.x[0] as *const c_char, c.x[1] as *mut *mut c_char);
    c.v[0] = quad(d);
}
fn quad(d: f64) -> u128 {
    let b = d.to_bits();
    let (sign, exp, man) = ((b >> 63) as u128, (b >> 52 & 0x7ff) as u128, (b & ((1 << 52) - 1)) as u128);
    let (e, m) = match (exp, man) {
        (0, 0) => (0, 0),
        (0, m) => {
            // Subnormal: en 128 bits ya es normal.
            let up = m.leading_zeros() - (127 - 52);
            (15361 - up as u128, (m << up & ((1 << 52) - 1)) << 60)
        }
        (0x7ff, m) => (0x7fff, m << 60),
        (e, m) => (e + 15360, m << 60),
    };
    sign << 127 | e << 112 | m
}

// ---- llamadas al núcleo ----

/// Número ARM64 → x86-64.
const SYSCALLS: &[(u64, i64)] = &[
    (17, libc::SYS_getcwd), (19, libc::SYS_eventfd2), (20, libc::SYS_epoll_create1), (23, libc::SYS_dup), (24, libc::SYS_dup3),
    (29, libc::SYS_ioctl), (32, libc::SYS_flock), (34, libc::SYS_mkdirat), (35, libc::SYS_unlinkat), (43, libc::SYS_statfs), (44, libc::SYS_fstatfs), (46, libc::SYS_ftruncate), (260, libc::SYS_wait4), (117, libc::SYS_ptrace),
    (47, libc::SYS_fallocate), (48, libc::SYS_faccessat), (57, libc::SYS_close), (59, libc::SYS_pipe2), (61, libc::SYS_getdents64),
    (62, libc::SYS_lseek), (63, libc::SYS_read), (64, libc::SYS_write), (65, libc::SYS_readv), (66, libc::SYS_writev),
    (67, libc::SYS_pread64), (68, libc::SYS_pwrite64), (73, libc::SYS_ppoll), (78, libc::SYS_readlinkat), (82, libc::SYS_fsync),
    (85, libc::SYS_timerfd_create), (86, libc::SYS_timerfd_settime), (93, libc::SYS_exit), (94, libc::SYS_exit_group),
    (98, libc::SYS_futex), (101, libc::SYS_nanosleep), (113, libc::SYS_clock_gettime), (114, libc::SYS_clock_getres),
    (115, libc::SYS_clock_nanosleep), (122, libc::SYS_sched_setaffinity), (123, libc::SYS_sched_getaffinity),
    (124, libc::SYS_sched_yield), (129, libc::SYS_kill), (130, libc::SYS_tkill), (131, libc::SYS_tgkill),
    (135, libc::SYS_rt_sigprocmask), (140, libc::SYS_setpriority), (141, libc::SYS_getpriority), (160, libc::SYS_uname),
    (163, libc::SYS_getrlimit), (165, libc::SYS_getrusage), (167, libc::SYS_prctl), (168, libc::SYS_getcpu),
    (169, libc::SYS_gettimeofday), (172, libc::SYS_getpid), (173, libc::SYS_getppid), (174, libc::SYS_getuid),
    (175, libc::SYS_geteuid), (176, libc::SYS_getgid), (177, libc::SYS_getegid), (178, libc::SYS_gettid), (179, libc::SYS_sysinfo),
    (132, libc::SYS_sigaltstack),
    (198, libc::SYS_socket), (203, libc::SYS_connect), (206, libc::SYS_sendto), (207, libc::SYS_recvfrom), (210, libc::SYS_shutdown),
    (215, libc::SYS_munmap), (216, libc::SYS_mremap), (222, libc::SYS_mmap), (226, libc::SYS_mprotect), (232, libc::SYS_mincore),
    (233, libc::SYS_madvise), (240, libc::SYS_rt_tgsigqueueinfo), (261, libc::SYS_prlimit64), (270, libc::SYS_process_vm_readv), (278, libc::SYS_getrandom),
    (279, libc::SYS_memfd_create), (283, libc::SYS_membarrier), (291, libc::SYS_statx),
];

/// Resultado como el del núcleo: -errno si falla.
unsafe fn kernel(nr: u64, a: [u64; 6]) -> i64 {
    let r = match nr {
        56 => {
            // openat: por la capa de bionic, que traduce las rutas de Android.
            let mut c = Cpu::default();
            c.x[..6].copy_from_slice(&a);
            c.x[31] = a.as_ptr() as u64;
            c.x[2] = open_flags(a[2]);
            bionic_call(&mut c, "openat");
            c.x[0] as i32 as i64
        }
        // clone como fork: con pila propia o memoria compartida sería un hilo.
        220 if a[0] & 0x100 == 0 && a[1] == 0 => {
            let r = libc::syscall(libc::SYS_clone, a[0], 0, a[2], a[4], a[3]);
            // La copia no sobrevive a quien la creó: quedaban colgadas para
            // siempre, con toda la memoria del programa.
            if r == 0 { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL); }
            else { eprintln!("ASTEROID: copia del proceso {r}, clone({:#x})", a[0]); }
            r
        }
        79 | 80 => {
            let mut s: libc::stat = std::mem::zeroed();
            let (r, out) = if nr == 80 { (libc::fstat(a[0] as c_int, &mut s), a[1]) } else {
                (libc::fstatat(a[0] as c_int, a[1] as *const c_char, &mut s, a[3] as c_int), a[2])
            };
            if r == 0 { *(out as *mut ArmStat) = arm_stat(&s); }
            r as i64
        }
        _ => match SYSCALLS.iter().find(|(n, _)| *n == nr) {
            Some((_, h)) => {
                if matches!(nr, 222 | 226) && a[2] & 4 != 0 { run::invalidate_range(a[0], a[1]); }
                libc::syscall(*h, a[0], a[1], a[2], a[3], a[4], a[5])
            }
            None => {
                eprintln!("ASTEROID: llamada al núcleo ARM64 {nr} sin traducir");
                return -(libc::ENOSYS as i64);
            }
        },
    };
    if r == -1 { -(*libc::__errno_location() as i64) } else { r }
}

unsafe fn syscall(c: &mut Cpu) {
    let a = [c.x[1], c.x[2], c.x[3], c.x[4], c.x[5], c.x[6]];
    let r = kernel(c.x[0], a);
    c.x[0] = if (-4095..0).contains(&r) {
        *libc::__errno_location() = -r as c_int;
        u64::MAX
    } else {
        r as u64
    };
}

unsafe fn fault(c: &mut Cpu, i: u32) -> bool {
    if i == 0xd400_0001 {
        let a = [c.x[0], c.x[1], c.x[2], c.x[3], c.x[4], c.x[5]];
        c.x[0] = kernel(c.x[8], a) as u64;
        c.pc += 4;
        return true;
    }
    let why = if i >> 21 == 0x6a1 { "BRK" } else { "instrucción sin traducir" };
    eprintln!("ASTEROID ARM64: {why} {i:#010x} en {} (lr {}), hilo {:?}", at(c.pc), at(c.x[30]), std::thread::current().name().unwrap_or("nativo"));
    callers(c);
    false
}

/// Dirección como `biblioteca+desplazamiento`.
unsafe fn at(p: u64) -> String {
    match registry::lib_for_addr(p as usize) {
        Some((n, base)) => format!("{}+{:#x}", CStr::from_ptr(n).to_string_lossy(), p as usize - base),
        None => format!("{p:#x}"),
    }
}

/// Quién llamó: la cadena de marcos de pila de ARM64 (x29).
unsafe fn callers(c: &Cpu) {
    let (base, len) = run::stack();
    let mut fp = c.x[29] as usize;
    for _ in 0..24 {
        if fp < base || fp + 16 > base + len || fp % 8 != 0 { break; }
        let [next, lr] = *(fp as *const [u64; 2]);
        eprintln!("  desde {}", at(lr));
        if next as usize <= fp { break; }
        fp = next as usize;
    }
}

/// Diagnóstico: con `ASTEROID_TRAZA_JAVA=método` se ve qué código ARM llama a
/// ese método de Java.
pub(crate) fn trace_java_call(name: &str, args: &[u32]) {
    static WHICH: OnceLock<Option<String>> = OnceLock::new();
    if WHICH.get_or_init(|| std::env::var("ASTEROID_TRAZA_JAVA").ok()).as_deref() != Some(name) { return; }
    let Some(c) = run::current() else { return };
    eprintln!("Java {name} {args:?}");
    // SAFETY: estamos dentro de una llamada de este hilo.
    unsafe { eprintln!("  desde {}", at(c.x[30])); callers(c); }
}

/// Diagnóstico: con `ASTEROID_PILAS=n`, a los n segundos cada hilo de código
/// ARM escribe dónde está. Sirve para ver en qué se queda parada una app.
fn watch_stacks() {
    unsafe extern "C" fn dump(_: c_int) {
        let Some(c) = run::current() else { return };
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut name = [0u8; 16];
        libc::prctl(libc::PR_GET_NAME, name.as_mut_ptr());
        eprintln!("PILA de {} ({}): {} lr {}", CStr::from_ptr(name.as_ptr().cast()).to_string_lossy(), libc::gettid(), at(c.pc), at(c.x[30]));
        callers(c);
    }
    let Some(secs) = std::env::var("ASTEROID_PILAS").ok().and_then(|v| v.parse().ok()) else { return };
    std::thread::spawn(move || unsafe {
        std::thread::sleep(std::time::Duration::from_secs(secs));
        libc::signal(libc::SIGUSR2, dump as *const () as usize);
        for t in std::fs::read_dir("/proc/self/task").into_iter().flatten().flatten() {
            let Some(id) = t.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
            libc::syscall(libc::SYS_tgkill, libc::getpid(), id, libc::SIGUSR2);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
}

// ---- JNI ----

struct Tables {
    env: [usize; 1],
    jvm: [usize; 1],
    _env_fns: Box<[usize; 233]>,
    _jvm_fns: Box<[usize; 8]>,
}

/// JNIEnv y JavaVM que ve el código ARM: las mismas funciones, tras puertas.
fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        run::on_fault(fault);
        watch_stacks();
        let host = unsafe { std::slice::from_raw_parts((*jnienv::env_ptr()).functions, 233) };
        let names = &jnienv::NAMES;
        let mut env = Box::new([0usize; 233]);
        for k in 0..233 {
            if host[k] == 0 { continue; }
            let n = names[k];
            let va = if n.starts_with("CallNonvirtual") && n.ends_with("MethodV") { Some(4) }
                else if n == "NewObjectV" || (n.starts_with("Call") && n.ends_with("MethodV")) { Some(3) } else { None };
            let kind = match n.trim_start_matches("SetStatic").trim_start_matches("Set") {
                "BooleanField" => Some(Narrow::U8),
                "ByteField" => Some(Narrow::I8),
                "CharField" => Some(Narrow::U16),
                "ShortField" => Some(Narrow::I16),
                _ => None,
            };
            env[k] = match n {
                "GetJavaVM" => run::gate_special(get_java_vm),
                "RegisterNatives" => run::gate_special(register_natives),
                _ if va.is_some() || kind.is_some() => {
                    run::gate_adapted(Adapt { f: host[k], functions: 0, null: 0, va, narrow: kind.map(|k| (3, k)) })
                }
                _ => run::gate_host(host[k]),
            } as usize;
        }
        let hj = unsafe { std::slice::from_raw_parts((*jnienv::java_vm_ptr()).functions, 8) };
        let mut jvm = Box::new([0usize; 8]);
        for k in 3..8 {
            jvm[k] = if matches!(k, 4 | 6 | 7) { run::gate_special(get_env) } else { run::gate_host(hj[k]) } as usize;
        }
        Tables { env: [env.as_ptr() as usize], jvm: [jvm.as_ptr() as usize], _env_fns: env, _jvm_fns: jvm }
    })
}

/// Prepara los puentes de JNI antes de ejecutar código ARM.
pub fn init() {
    let t = tables();
    run::swap_pointer(jnienv::env_ptr() as usize, t.env.as_ptr() as usize);
    run::swap_pointer(jnienv::java_vm_ptr() as usize, t.jvm.as_ptr() as usize);
}

unsafe fn get_java_vm(c: &mut Cpu) {
    *(c.x[1] as *mut usize) = tables().jvm.as_ptr() as usize;
    c.x[0] = 0;
}
unsafe fn get_env(c: &mut Cpu) {
    if c.x[1] != 0 { *(c.x[1] as *mut usize) = tables().env.as_ptr() as usize; }
    c.x[0] = 0;
}
unsafe fn register_natives(c: &mut Cpu) {
    let list = std::slice::from_raw_parts(c.x[2] as *const [usize; 3], (c.x[3] as i32).max(0) as usize);
    let copy: Vec<[usize; 3]> = list.iter().map(|m| [m[0], m[1], run::host_fn(m[2] as u64)]).collect();
    c.x[2] = copy.as_ptr() as u64;
    let f = *(*jnienv::env_ptr()).functions.add(jnienv::NAMES.iter().position(|n| *n == "RegisterNatives").unwrap_or(0));
    run::call_host(c, f);
    drop(copy);
}

/// (JNIEnv, JavaVM) para el código ARM.
pub fn jni_pointers() -> (usize, usize) {
    (tables().env.as_ptr() as usize, tables().jvm.as_ptr() as usize)
}

/// Puntero que puede llamar la VM para una función de una librería ARM.
pub fn callable(f: usize) -> usize {
    run::host_fn(f as u64)
}

/// Ejecuta un inicializador o resolutor de la librería.
pub unsafe fn call(f: usize, args: &[u64]) -> u64 {
    run::call(f as u64, args)
}

pub fn hwcap() -> u64 {
    HWCAP
}

#[cfg(test)]
mod tests {
    /// Diagnóstico: qué símbolos de una lista (uno por línea) faltan.
    #[test]
    fn missing_symbols() {
        let Ok(list) = std::env::var("ASTEROID_SYMBOLS") else { return };
        for l in std::fs::read_to_string(list).unwrap().lines() {
            let n = l.split(' ').next().unwrap();
            if super::resolve(n).is_none() { println!("FALTA {l}"); }
        }
    }

    #[test]
    fn long_double() {
        assert_eq!(super::quad(1.0), 0x3fff << 112);
        assert_eq!(super::quad(-2.5), 0xc000_4000_0000_0000_u128 << 64);
        assert_eq!(super::quad(f64::from_bits(1)), (15361u128 - 52) << 112);
    }
}
