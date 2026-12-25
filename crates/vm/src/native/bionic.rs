//! Bionic (Android's libc) on the host libc, in the spirit of
//! libhybris: an app's libraries link against libc.so / libm.so /
//! libdl.so / liblog.so... Symbols whose ABI is the same resolve to the
//! host C library; the ones that differ, or that are Android-specific
//! (liblog, system properties, the dynamic linker itself, fdsan...),
//! are implemented here in Rust.

use super::call::{Regs, RegsReader};
use super::registry;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::Mutex;

/// System properties visible to native code (__system_property_get).
pub static PROPERTIES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

pub fn set_property(k: &str, v: &str) {
    let mut p = PROPERTIES.lock().unwrap_or_else(|e| e.into_inner());
    p.retain(|(a, _)| a != k);
    p.push((k.to_string(), v.to_string()));
}

fn prop(k: &str) -> Option<String> {
    PROPERTIES.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(a, _)| a == k).map(|(_, v)| v.clone())
}

extern "C" {
    fn snprintf(buf: *mut c_char, n: usize, fmt: *const c_char, ...) -> c_int;
    fn vsnprintf(buf: *mut c_char, n: usize, fmt: *const c_char, ap: *mut c_void) -> c_int;
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn level(prio: c_int) -> char {
    match prio {
        2 => 'V',
        3 => 'D',
        4 => 'I',
        5 => 'W',
        6 => 'E',
        7 => 'F',
        _ => 'I',
    }
}

pub fn emit_log(prio: c_int, tag: &str, msg: &str) {
    let line = format!("Log.{} [{}] {} (nativo)", level(prio).to_ascii_lowercase(), tag, msg.trim_end());
    println!("framework: {line}");
    crate::crash::said(line);
}

/// Re-issue a variadic call to the host `snprintf` with the same
/// register image: `fmt` sits at integer slot `fmt_slot`.
fn format_regs(r: &Regs, fmt_slot: usize) -> String {
    let mut buf = vec![0u8; 4096];
    let fmt = r.ints[fmt_slot] as *const c_char;
    if fmt.is_null() {
        return String::new();
    }
    // Shift the integer registers so that fmt lands in the 3rd slot of
    // snprintf(buf, n, fmt, ...) and the variadic ones follow.
    let mut reader = RegsReader::new(r, fmt_slot + 1);
    let mut ints = [0u64; 32];
    for v in ints.iter_mut() {
        *v = reader.int();
    }
    let f = r.fps;
    unsafe {
        snprintf(
            buf.as_mut_ptr() as *mut c_char,
            buf.len(),
            fmt,
            ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6], ints[7],
            ints[8], ints[9], ints[10], ints[11], ints[12], ints[13], ints[14], ints[15],
            ints[16], ints[17], ints[18], ints[19], ints[20], ints[21], ints[22], ints[23],
            f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7],
        );
    }
    // NB: integers are passed before the doubles: the classification of
    // each C argument is independent, so the int args fill the integer
    // registers then stack slots, and the doubles fill the vector
    // registers, as in the original call (stack doubles beyond the 8
    // vector registers are not supported).
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

crate::a2_regs_fn!(fn android_log_print -> c_int, |r| {
    let prio = r.ints[0] as c_int;
    let tag = cstr(r.ints[1] as *const c_char);
    let msg = format_regs(r, 2);
    emit_log(prio, &tag, &msg);
    1
});

crate::a2_regs_fn!(fn android_log_assert -> (), |r| {
    let cond = cstr(r.ints[0] as *const c_char);
    let tag = cstr(r.ints[1] as *const c_char);
    let msg = format_regs(r, 2);
    emit_log(7, &tag, &format!("{msg} ({cond})"));
    std::process::abort();
});

unsafe extern "C" fn android_log_vprint(prio: c_int, tag: *const c_char, fmt: *const c_char, ap: *mut c_void) -> c_int {
    let mut buf = vec![0u8; 4096];
    unsafe { vsnprintf(buf.as_mut_ptr() as *mut c_char, buf.len(), fmt, ap) };
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    emit_log(prio, &cstr(tag), &String::from_utf8_lossy(&buf[..end]));
    1
}

unsafe extern "C" fn android_log_write(prio: c_int, tag: *const c_char, msg: *const c_char) -> c_int {
    emit_log(prio, &cstr(tag), &cstr(msg));
    1
}

unsafe extern "C" fn android_log_buf_write(_buf: c_int, prio: c_int, tag: *const c_char, msg: *const c_char) -> c_int {
    emit_log(prio, &cstr(tag), &cstr(msg));
    1
}

extern "C" fn android_log_is_loggable(_prio: c_int, _tag: *const c_char, _default: c_int) -> c_int {
    1
}

unsafe extern "C" fn android_set_abort_message(msg: *const c_char) {
    emit_log(7, "libc", &cstr(msg));
}

unsafe extern "C" fn assert2(file: *const c_char, line: c_int, func: *const c_char, msg: *const c_char) {
    emit_log(7, "libc", &format!("{}:{} {}: assertion \"{}\" failed", cstr(file), line, cstr(func), cstr(msg)));
    std::process::abort();
}

unsafe extern "C" fn system_property_get(name: *const c_char, value: *mut c_char) -> c_int {
    let v = prop(&cstr(name)).unwrap_or_default();
    let n = v.len().min(91);
    unsafe {
        std::ptr::copy_nonoverlapping(v.as_ptr(), value as *mut u8, n);
        *value.add(n) = 0;
    }
    n as c_int
}

/// `prop_info`: opaco para las apps. Uno por nombre, para siempre.
struct PropInfo {
    name: std::ffi::CString,
}

fn prop_info(name: &str) -> *const PropInfo {
    static KNOWN: Mutex<Vec<&'static PropInfo>> = Mutex::new(Vec::new());
    let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = k.iter().find(|p| p.name.to_bytes() == name.as_bytes()) {
        return *p;
    }
    let p: &'static PropInfo = Box::leak(Box::new(PropInfo { name: std::ffi::CString::new(name).unwrap_or_default() }));
    k.push(p);
    p
}

unsafe extern "C" fn system_property_find(name: *const c_char) -> *const PropInfo {
    let n = cstr(name);
    if prop(&n).is_some() { prop_info(&n) } else { std::ptr::null() }
}

unsafe extern "C" fn system_property_read(p: *const PropInfo, name: *mut c_char, value: *mut c_char) -> c_int {
    let p = unsafe { &*p };
    if !name.is_null() {
        let b = p.name.as_bytes_with_nul();
        let n = b.len().min(32);
        unsafe {
            std::ptr::copy_nonoverlapping(b.as_ptr(), name as *mut u8, n);
            *name.add(n - 1) = 0;
        }
    }
    unsafe { system_property_get(p.name.as_ptr(), value) }
}

type PropCallback = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, u32);
unsafe extern "C" fn system_property_read_callback(p: *const PropInfo, f: PropCallback, cookie: *mut c_void) {
    let p = unsafe { &*p };
    let v = std::ffi::CString::new(prop(&p.name.to_string_lossy()).unwrap_or_default()).unwrap_or_default();
    unsafe { f(cookie, p.name.as_ptr(), v.as_ptr(), 0) }
}

unsafe extern "C" fn system_property_foreach(f: unsafe extern "C" fn(*const PropInfo, *mut c_void), cookie: *mut c_void) -> c_int {
    let names: Vec<String> = PROPERTIES.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(k, _)| k.clone()).collect();
    for n in names {
        unsafe { f(prop_info(&n), cookie) };
    }
    0
}

/// `__pthread_cleanup_t` de bionic: anterior, función, argumento.
#[repr(C)]
struct Cleanup {
    prev: *mut Cleanup,
    routine: Option<unsafe extern "C" fn(*mut c_void)>,
    arg: *mut c_void,
}
unsafe extern "C" fn cleanup_push(c: *mut Cleanup, f: Option<unsafe extern "C" fn(*mut c_void)>, arg: *mut c_void) {
    unsafe { *c = Cleanup { prev: std::ptr::null_mut(), routine: f, arg } };
}
unsafe extern "C" fn cleanup_pop(c: *mut Cleanup, execute: c_int) {
    let c = unsafe { &*c };
    if let (true, Some(f)) = (execute != 0, c.routine) {
        unsafe { f(c.arg) };
    }
}

extern "C" fn device_api_level() -> c_int {
    prop("ro.build.version.sdk").and_then(|v| v.parse().ok()).unwrap_or(34)
}

unsafe extern "C" fn errno_loc() -> *mut c_int {
    unsafe { libc::__errno_location() }
}

unsafe extern "C" fn strlen_chk(s: *const c_char, _n: usize) -> usize {
    unsafe { libc::strlen(s) }
}

unsafe extern "C" fn strchr_chk(s: *const c_char, c: c_int, _n: usize) -> *mut c_char {
    unsafe { libc::strchr(s, c) }
}

unsafe extern "C" fn strrchr_chk(s: *const c_char, c: c_int, _n: usize) -> *mut c_char {
    unsafe { libc::strrchr(s, c) }
}

unsafe extern "C" fn memchr_chk(s: *const c_void, c: c_int, n: usize, _b: usize) -> *mut c_void {
    unsafe { libc::memchr(s, c, n) }
}

unsafe extern "C" fn strlcpy(dst: *mut c_char, src: *const c_char, size: usize) -> usize {
    let len = unsafe { libc::strlen(src) };
    if size > 0 {
        let n = len.min(size - 1);
        unsafe {
            std::ptr::copy_nonoverlapping(src, dst, n);
            *dst.add(n) = 0;
        }
    }
    len
}

unsafe extern "C" fn strlcat(dst: *mut c_char, src: *const c_char, size: usize) -> usize {
    let dlen = unsafe { libc::strlen(dst) }.min(size);
    if dlen == size {
        return size + unsafe { libc::strlen(src) };
    }
    dlen + unsafe { strlcpy(dst.add(dlen), src, size - dlen) }
}

unsafe extern "C" fn strlcpy_chk(dst: *mut c_char, src: *const c_char, size: usize, _b: usize) -> usize {
    unsafe { strlcpy(dst, src, size) }
}

unsafe extern "C" fn strlcat_chk(dst: *mut c_char, src: *const c_char, size: usize, _b: usize) -> usize {
    unsafe { strlcat(dst, src, size) }
}

unsafe extern "C" fn fd_set_chk(fd: c_int, set: *mut libc::fd_set, _sz: usize) {
    unsafe { libc::FD_SET(fd, set) }
}

unsafe extern "C" fn fd_clr_chk(fd: c_int, set: *mut libc::fd_set, _sz: usize) {
    unsafe { libc::FD_CLR(fd, set) }
}

unsafe extern "C" fn fd_isset_chk(fd: c_int, set: *const libc::fd_set, _sz: usize) -> c_int {
    unsafe { libc::FD_ISSET(fd, set) as c_int }
}

extern "C" fn fdsan_exchange(_fd: c_int, _expected: u64, _new: u64) {}

unsafe extern "C" fn fdsan_close(fd: c_int, _tag: u64) -> c_int {
    unsafe { libc::close(fd) }
}

extern "C" fn fdsan_get_tag(_fd: c_int) -> u64 {
    0
}

extern "C" fn fdsan_create_tag(_ty: c_int, owner: u64) -> u64 {
    owner
}

// ---- dynamic linker (libdl) ----

/// Handles returned by dlopen for libraries of this linker: a tagged
/// index; RTLD_DEFAULT-like handle for system libraries.
const HANDLE_TAG: usize = 0xa2_0000;
const SYSTEM_HANDLE: usize = 0xa1_0000;

static DLERROR: Mutex<Option<std::ffi::CString>> = Mutex::new(None);

fn set_dlerror(msg: String) {
    *DLERROR.lock().unwrap_or_else(|e| e.into_inner()) = std::ffi::CString::new(msg).ok();
}

unsafe extern "C" fn dl_open(filename: *const c_char, _flags: c_int) -> *mut c_void {
    if filename.is_null() {
        return SYSTEM_HANDLE as *mut c_void;
    }
    let name = cstr(filename);
    match registry::dlopen_hook(&name) {
        Ok(Some(idx)) => (HANDLE_TAG + idx) as *mut c_void,
        Ok(None) => SYSTEM_HANDLE as *mut c_void,
        Err(e) => {
            set_dlerror(e);
            std::ptr::null_mut()
        }
    }
}

unsafe extern "C" fn dl_open_ext(filename: *const c_char, flags: c_int, _info: *const c_void) -> *mut c_void {
    unsafe { dl_open(filename, flags) }
}

unsafe extern "C" fn dl_sym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void {
    let name = cstr(symbol);
    let h = handle as usize;
    let found = if (HANDLE_TAG..HANDLE_TAG + 0x10000).contains(&h) {
        registry::lookup_in(h - HANDLE_TAG, &name)
    } else {
        resolve(&name)
    };
    match found {
        Some(a) => a as *mut c_void,
        None => {
            set_dlerror(format!("undefined symbol: {name}"));
            std::ptr::null_mut()
        }
    }
}

extern "C" fn dl_close(_h: *mut c_void) -> c_int {
    0
}

extern "C" fn dl_error() -> *const c_char {
    let mut g = DLERROR.lock().unwrap_or_else(|e| e.into_inner());
    // The pointer stays valid until the next dl* error (leaked copy).
    match g.take() {
        Some(s) => s.into_raw(),
        None => std::ptr::null(),
    }
}

#[repr(C)]
struct DlInfo {
    fname: *const c_char,
    fbase: *mut c_void,
    sname: *const c_char,
    saddr: *mut c_void,
}

unsafe extern "C" fn dl_addr(addr: *const c_void, info: *mut DlInfo) -> c_int {
    if let Some((name, base)) = registry::lib_for_addr(addr as usize) {
        unsafe {
            (*info).fname = name;
            (*info).fbase = base as *mut c_void;
            (*info).sname = std::ptr::null();
            (*info).saddr = std::ptr::null_mut();
        }
        return 1;
    }
    unsafe { libc::dladdr(addr, info as *mut libc::Dl_info) }
}

type PhdrCallback = unsafe extern "C" fn(*mut libc::dl_phdr_info, usize, *mut c_void) -> c_int;

unsafe extern "C" fn dl_iterate_phdr(cb: Option<PhdrCallback>, data: *mut c_void) -> c_int {
    let Some(cb) = cb else { return 0 };
    // Libraries of this linker first (the app's code unwinds through
    // them), then the host's.
    for (name, bias, phdr, phnum) in registry::phdr_list() {
        let mut info: libc::dl_phdr_info = unsafe { std::mem::zeroed() };
        info.dlpi_addr = bias as u64;
        info.dlpi_name = name;
        info.dlpi_phdr = phdr as *const _;
        info.dlpi_phnum = phnum;
        let r = unsafe { cb(&mut info, std::mem::size_of::<libc::dl_phdr_info>(), data) };
        if r != 0 {
            return r;
        }
    }
    unsafe { libc::dl_iterate_phdr(Some(cb), data) }
}

/// Bionic symbol table: names implemented here.
fn shim(name: &str) -> Option<usize> {
    Some(match name {
        "__errno" => errno_loc as usize,
        "__android_log_print" => android_log_print as usize,
        "__android_log_vprint" => android_log_vprint as usize,
        "__android_log_write" => android_log_write as usize,
        "__android_log_buf_write" => android_log_buf_write as usize,
        "__android_log_assert" => android_log_assert as usize,
        "__android_log_is_loggable" => android_log_is_loggable as usize,
        "android_set_abort_message" => android_set_abort_message as usize,
        "__assert2" => assert2 as usize,
        "__system_property_get" => system_property_get as usize,
        "__system_property_find" => system_property_find as usize,
        "__system_property_read" => system_property_read as usize,
        "__system_property_read_callback" => system_property_read_callback as usize,
        "__system_property_foreach" => system_property_foreach as usize,
        "__pthread_cleanup_push" => cleanup_push as usize,
        "__pthread_cleanup_pop" => cleanup_pop as usize,
        "android_get_device_api_level" => device_api_level as usize,
        "__strlen_chk" => strlen_chk as usize,
        "__strchr_chk" => strchr_chk as usize,
        "__strrchr_chk" => strrchr_chk as usize,
        "__memchr_chk" => memchr_chk as usize,
        "strlcpy" => strlcpy as usize,
        "strlcat" => strlcat as usize,
        "__strlcpy_chk" => strlcpy_chk as usize,
        "__strlcat_chk" => strlcat_chk as usize,
        "__FD_SET_chk" => fd_set_chk as usize,
        "__FD_CLR_chk" => fd_clr_chk as usize,
        "__FD_ISSET_chk" => fd_isset_chk as usize,
        "android_fdsan_exchange_owner_tag" => fdsan_exchange as usize,
        "android_fdsan_close_with_tag" => fdsan_close as usize,
        "android_fdsan_get_owner_tag" => fdsan_get_tag as usize,
        "android_fdsan_create_owner_tag" => fdsan_create_tag as usize,
        "dlopen" => dl_open as usize,
        "android_dlopen_ext" => dl_open_ext as usize,
        "dlsym" => dl_sym as usize,
        "dlclose" => dl_close as usize,
        "dlerror" => dl_error as usize,
        "dladdr" => dl_addr as usize,
        "dl_iterate_phdr" => dl_iterate_phdr as usize,
        _ => return None,
    })
}

/// Address for an undefined symbol of an app library: bionic shims,
/// then the libraries this linker loaded, then the host C library.
pub fn resolve(name: &str) -> Option<usize> {
    if let Some(a) = shim(name).or_else(|| super::waits::shim(name)).or_else(|| stdio_shim(name)).or_else(|| android_shim(name)).or_else(|| fs_shim(name)).or_else(|| chk_shim(name)).or_else(|| super::bionic_abi::abi_shim(name)) {
        return Some(a);
    }
    if let Some(a) = registry::lookup_global(name) {
        return Some(a);
    }
    if let Some(a) = super::ndk::shim(name) {
        return Some(a);
    }
    // Graphics/audio/... of the NDK must never bind to a host library
    // of the same name (different ABI): stub until implemented.
    if system_api(name) {
        return system_stub(name);
    }
    if let Some(k) = name.strip_prefix("AMEDIAFORMAT_KEY_") {
        return Some(media_key(k));
    }
    // OpenSL ES interface IDs: `const SLInterfaceID SL_IID_X` (a pointer
    // to a 16-byte GUID), one per name.
    if name.starts_with("SL_IID_") {
        return Some(sl_interface_id(name));
    }
    host_symbol(name)
}

#[cfg(target_env = "musl")]
fn host_symbol(name: &str) -> Option<usize> {
    static TLS_OK: std::sync::Once = std::sync::Once::new();
    TLS_OK.call_once(|| {
        if !super::musl::tls_slots_free() {
            eprintln!("JNI: las casillas TLS de bionic no están libres en este programa");
        }
    });
    super::musl::symbol(name)
}

#[cfg(not(target_env = "musl"))]
fn host_symbol(name: &str) -> Option<usize> {
    // Host libraries whose ABI matches the NDK's (libm, zlib): loaded
    // globally the first time an app library needs them.
    static HOST_LIBS: std::sync::Once = std::sync::Once::new();
    HOST_LIBS.call_once(|| {
        for lib in [c"libm.so.6", c"libz.so.1"] {
            let h = unsafe { libc::dlopen(lib.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
            if h.is_null() {
                eprintln!("JNI: no se pudo abrir {:?} del sistema", lib);
            }
        }
    });
    let c = std::ffi::CString::new(name).ok()?;
    let p = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr()) };
    (!p.is_null()).then_some(p as usize)
}

// ---- stdio: bionic's `__sF` (stdin/stdout/stderr) and BSD funopen ----

/// sizeof(FILE) in bionic LP64.
const BIONIC_FILE: usize = 152;

#[repr(C, align(16))]
pub struct SfArray(pub [u8; 3 * BIONIC_FILE]);
/// `FILE __sF[3]`: app code takes `&__sF[1]` as stdout. Only the
/// addresses matter: every stdio entry point translates them.
pub static mut BIONIC_SF: SfArray = SfArray([0; 3 * BIONIC_FILE]);

unsafe extern "C" {
    static mut stdin: *mut libc::FILE;
    static mut stdout: *mut libc::FILE;
    static mut stderr: *mut libc::FILE;
}

/// bionic FILE* → host FILE*.
fn hf(p: *mut libc::FILE) -> *mut libc::FILE {
    let base = std::ptr::addr_of!(BIONIC_SF) as usize;
    let a = p as usize;
    if a >= base && a < base + 3 * BIONIC_FILE {
        unsafe {
            match (a - base) / BIONIC_FILE {
                0 => stdin,
                1 => stdout,
                _ => stderr,
            }
        }
    } else {
        p
    }
}

type F = *mut libc::FILE;
unsafe extern "C" fn b_fclose(f: F) -> c_int { unsafe { libc::fclose(hf(f)) } }
unsafe extern "C" fn b_fflush(f: F) -> c_int { unsafe { libc::fflush(if f.is_null() { f } else { hf(f) }) } }
unsafe extern "C" fn b_fgets(s: *mut c_char, n: c_int, f: F) -> *mut c_char { unsafe { libc::fgets(s, n, hf(f)) } }
unsafe extern "C" fn b_fputc(c: c_int, f: F) -> c_int { unsafe { libc::fputc(c, hf(f)) } }
unsafe extern "C" fn b_fputs(s: *const c_char, f: F) -> c_int { unsafe { libc::fputs(s, hf(f)) } }
unsafe extern "C" fn b_fread(p: *mut libc::c_void, s: usize, n: usize, f: F) -> usize { unsafe { libc::fread(p, s, n, hf(f)) } }
unsafe extern "C" fn b_fwrite(p: *const libc::c_void, s: usize, n: usize, f: F) -> usize { unsafe { libc::fwrite(p, s, n, hf(f)) } }
unsafe extern "C" fn b_fseek(f: F, o: libc::c_long, w: c_int) -> c_int { unsafe { libc::fseek(hf(f), o, w) } }
unsafe extern "C" fn b_fseeko(f: F, o: libc::off_t, w: c_int) -> c_int { unsafe { libc::fseeko(hf(f), o, w) } }
unsafe extern "C" fn b_ftell(f: F) -> libc::c_long { unsafe { libc::ftell(hf(f)) } }
unsafe extern "C" fn b_ftello(f: F) -> libc::off_t { unsafe { libc::ftello(hf(f)) } }
unsafe extern "C" fn b_feof(f: F) -> c_int { unsafe { libc::feof(hf(f)) } }
unsafe extern "C" fn b_ferror(f: F) -> c_int { unsafe { libc::ferror(hf(f)) } }
unsafe extern "C" fn b_clearerr(f: F) { unsafe { libc::clearerr(hf(f)) } }
unsafe extern "C" fn b_fileno(f: F) -> c_int { unsafe { libc::fileno(hf(f)) } }
unsafe extern "C" fn b_fgetc(f: F) -> c_int { unsafe { libc::fgetc(hf(f)) } }
unsafe extern "C" fn b_ungetc(c: c_int, f: F) -> c_int { unsafe { libc::ungetc(c, hf(f)) } }
unsafe extern "C" fn b_setvbuf(f: F, b: *mut c_char, m: c_int, s: usize) -> c_int { unsafe { libc::setvbuf(hf(f), b, m, s) } }
unsafe extern "C" fn b_vfprintf(f: F, fmt: *const c_char, ap: *mut libc::c_void) -> c_int {
    unsafe extern "C" {
        fn vfprintf(f: *mut libc::FILE, fmt: *const c_char, ap: *mut libc::c_void) -> c_int;
    }
    unsafe { vfprintf(hf(f), fmt, ap) }
}

crate::a2_regs_fn!(fn b_fprintf -> c_int, |r| {
    let s = format_regs(r, 1);
    let c = std::ffi::CString::new(s.replace('\0', "")).unwrap_or_default();
    let f = hf(r.ints[0] as F);
    unsafe { libc::fputs(c.as_ptr(), f) };
    s.len() as c_int
});

/// funopen(cookie, read, write, seek, close) (BSD/bionic) over glibc's
/// fopencookie: the callbacks keep bionic's signatures.
struct Funopen {
    cookie: *mut libc::c_void,
    read: Option<unsafe extern "C" fn(*mut libc::c_void, *mut c_char, c_int) -> c_int>,
    write: Option<unsafe extern "C" fn(*mut libc::c_void, *const c_char, c_int) -> c_int>,
    seek: Option<unsafe extern "C" fn(*mut libc::c_void, libc::off_t, c_int) -> libc::off_t>,
    close: Option<unsafe extern "C" fn(*mut libc::c_void) -> c_int>,
}

#[repr(C)]
struct CookieIo {
    read: unsafe extern "C" fn(*mut libc::c_void, *mut c_char, usize) -> isize,
    write: unsafe extern "C" fn(*mut libc::c_void, *const c_char, usize) -> isize,
    seek: unsafe extern "C" fn(*mut libc::c_void, *mut i64, c_int) -> c_int,
    close: unsafe extern "C" fn(*mut libc::c_void) -> c_int,
}

unsafe extern "C" fn fo_read(c: *mut libc::c_void, b: *mut c_char, n: usize) -> isize {
    let f = unsafe { &*(c as *const Funopen) };
    match f.read {
        Some(r) => unsafe { r(f.cookie, b, n.min(c_int::MAX as usize) as c_int) as isize },
        None => -1,
    }
}
unsafe extern "C" fn fo_write(c: *mut libc::c_void, b: *const c_char, n: usize) -> isize {
    let f = unsafe { &*(c as *const Funopen) };
    match f.write {
        Some(w) => match unsafe { w(f.cookie, b, n.min(c_int::MAX as usize) as c_int) } {
            r if r < 0 => -1,
            r => r as isize,
        },
        None => -1,
    }
}
unsafe extern "C" fn fo_seek(c: *mut libc::c_void, off: *mut i64, whence: c_int) -> c_int {
    let f = unsafe { &*(c as *const Funopen) };
    match f.seek {
        Some(s) => {
            let r = unsafe { s(f.cookie, *off, whence) };
            if r < 0 {
                return -1;
            }
            unsafe { *off = r };
            0
        }
        None => -1,
    }
}
unsafe extern "C" fn fo_close(c: *mut libc::c_void) -> c_int {
    let f = unsafe { Box::from_raw(c as *mut Funopen) };
    match f.close {
        Some(cl) => unsafe { cl(f.cookie) },
        None => 0,
    }
}

unsafe extern "C" fn b_funopen(
    cookie: *mut libc::c_void,
    read: usize,
    write: usize,
    seek: usize,
    close: usize,
) -> F {
    unsafe extern "C" {
        fn fopencookie(cookie: *mut libc::c_void, mode: *const c_char, io: CookieIo) -> *mut libc::FILE;
    }
    let st = Box::new(Funopen {
        cookie,
        read: unsafe { std::mem::transmute::<usize, _>(read) },
        write: unsafe { std::mem::transmute::<usize, _>(write) },
        seek: unsafe { std::mem::transmute::<usize, _>(seek) },
        close: unsafe { std::mem::transmute::<usize, _>(close) },
    });
    let mode: &[u8] = match (read != 0, write != 0) {
        (true, true) => b"r+\0",
        (false, true) => b"w\0",
        _ => b"r\0",
    };
    let io = CookieIo { read: fo_read, write: fo_write, seek: fo_seek, close: fo_close };
    let p = Box::into_raw(st);
    let f = unsafe { fopencookie(p as *mut _, mode.as_ptr() as *const c_char, io) };
    if f.is_null() {
        drop(unsafe { Box::from_raw(p) });
    }
    f
}

/// `fork` de una biblioteca de app: no se puede. El hijo se queda sin los
/// demás hilos, espera para siempre al que tenía el turno y retiene una copia
/// de toda la memoria (el informador de fallos del motor web dejaba 1 GB por
/// sesión, incluso después de cerrar). EAGAIN es la respuesta prevista.
unsafe extern "C" fn no_fork() -> c_int {
    *libc::__errno_location() = libc::EAGAIN;
    -1
}

fn stdio_shim(name: &str) -> Option<usize> {
    Some(match name {
        "fork" | "vfork" => no_fork as *const () as usize,
        "__sF" => std::ptr::addr_of!(BIONIC_SF) as usize,
        "fclose" => b_fclose as usize,
        "fflush" => b_fflush as usize,
        "fgets" => b_fgets as usize,
        "fputc" | "putc" => b_fputc as usize,
        "fputs" => b_fputs as usize,
        "fread" => b_fread as usize,
        "fwrite" => b_fwrite as usize,
        "fseek" => b_fseek as usize,
        "fseeko" => b_fseeko as usize,
        "ftell" => b_ftell as usize,
        "ftello" => b_ftello as usize,
        "feof" => b_feof as usize,
        "ferror" => b_ferror as usize,
        "clearerr" => b_clearerr as usize,
        "fileno" => b_fileno as usize,
        "fgetc" | "getc" => b_fgetc as usize,
        "ungetc" => b_ungetc as usize,
        "setvbuf" => b_setvbuf as usize,
        "vfprintf" => b_vfprintf as usize,
        "fprintf" => b_fprintf as usize,
        "funopen" => b_funopen as usize,
        _ => return None,
    })
}

// ---- libandroid: AAssetManager / AAsset (NDK asset API) ----

/// The NDK asset manager reads the APK's assets/ through the VM.
static ASSET_MANAGER: u8 = 0;

pub struct AAsset {
    data: Vec<u8>,
    pos: usize,
}

pub(crate) fn asset_manager() -> usize {
    &ASSET_MANAGER as *const u8 as usize
}

unsafe extern "C" fn a_manager_from_java(_env: *mut c_void, _obj: usize) -> *const u8 {
    &ASSET_MANAGER
}

unsafe extern "C" fn a_open(_mgr: *const u8, name: *const c_char, _mode: c_int) -> *mut AAsset {
    let name = cstr(name);
    let _gil = super::gil::Guard::enter();
    let p = registry::CURRENT.load(std::sync::atomic::Ordering::Acquire);
    if p.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the VM thread is blocked in this native call.
    let vm = unsafe { &mut *p };
    match vm.asset_bytes(name.trim_start_matches('/')) {
        Some(data) => Box::into_raw(Box::new(AAsset { data, pos: 0 })),
        None => std::ptr::null_mut(),
    }
}

pub struct AAssetDir {
    names: Vec<std::ffi::CString>,
    next: usize,
}

/// Solo los ficheros de la carpeta, sin subcarpetas, como en Android.
unsafe extern "C" fn a_open_dir(_mgr: *const u8, name: *const c_char) -> *mut AAssetDir {
    let name = cstr(name);
    let _gil = super::gil::Guard::enter();
    let p = registry::CURRENT.load(std::sync::atomic::Ordering::Acquire);
    // SAFETY: la VM está parada en esta llamada nativa.
    let names = if p.is_null() { Vec::new() } else { unsafe { &mut *p }.asset_files(name.trim_matches('/')) };
    let names = names.into_iter().filter_map(|n| std::ffi::CString::new(n).ok()).collect();
    Box::into_raw(Box::new(AAssetDir { names, next: 0 }))
}
unsafe extern "C" fn a_next_file(d: *mut AAssetDir) -> *const c_char {
    let d = unsafe { &mut *d };
    d.next += 1;
    d.names.get(d.next - 1).map_or(std::ptr::null(), |n| n.as_ptr())
}
unsafe extern "C" fn a_rewind_dir(d: *mut AAssetDir) {
    unsafe { (*d).next = 0 };
}
unsafe extern "C" fn a_close_dir(d: *mut AAssetDir) {
    if !d.is_null() {
        drop(unsafe { Box::from_raw(d) });
    }
}

unsafe extern "C" fn a_close(a: *mut AAsset) {
    if !a.is_null() {
        drop(unsafe { Box::from_raw(a) });
    }
}

unsafe extern "C" fn a_read(a: *mut AAsset, buf: *mut u8, n: usize) -> c_int {
    let a = unsafe { &mut *a };
    let k = n.min(a.data.len() - a.pos);
    unsafe { std::ptr::copy_nonoverlapping(a.data[a.pos..].as_ptr(), buf, k) };
    a.pos += k;
    k as c_int
}

unsafe extern "C" fn a_seek64(a: *mut AAsset, off: i64, whence: c_int) -> i64 {
    let a = unsafe { &mut *a };
    let base = match whence {
        libc::SEEK_SET => 0,
        libc::SEEK_CUR => a.pos as i64,
        libc::SEEK_END => a.data.len() as i64,
        _ => return -1,
    };
    let np = base + off;
    if np < 0 || np as usize > a.data.len() {
        return -1;
    }
    a.pos = np as usize;
    np
}
unsafe extern "C" fn a_seek(a: *mut AAsset, off: libc::off_t, whence: c_int) -> libc::off_t {
    unsafe { a_seek64(a, off, whence) }
}
unsafe extern "C" fn a_length(a: *mut AAsset) -> i64 {
    unsafe { &*a }.data.len() as i64
}
unsafe extern "C" fn a_remaining(a: *mut AAsset) -> i64 {
    let a = unsafe { &*a };
    (a.data.len() - a.pos) as i64
}
unsafe extern "C" fn a_buffer(a: *mut AAsset) -> *const u8 {
    unsafe { &*a }.data.as_ptr()
}
unsafe extern "C" fn a_is_allocated(_a: *mut AAsset) -> c_int {
    1
}

/// A file descriptor with the asset's bytes (an in-memory file), as
/// Android does for uncompressed assets: offset 0, full length.
unsafe extern "C" fn a_open_fd64(a: *mut AAsset, start: *mut i64, len: *mut i64) -> c_int {
    let a = unsafe { &*a };
    let fd = unsafe { libc::memfd_create(c"aasset".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return -1;
    }
    let mut off = 0;
    while off < a.data.len() {
        let w = unsafe { libc::write(fd, a.data[off..].as_ptr() as *const c_void, a.data.len() - off) };
        if w <= 0 {
            unsafe { libc::close(fd) };
            return -1;
        }
        off += w as usize;
    }
    unsafe {
        libc::lseek(fd, 0, libc::SEEK_SET);
        if !start.is_null() {
            *start = 0;
        }
        if !len.is_null() {
            *len = a.data.len() as i64;
        }
    }
    fd
}

unsafe extern "C" fn strncpy_chk2(d: *mut c_char, s: *const c_char, n: usize, _dl: usize, _sl: usize) -> *mut c_char {
    unsafe { libc::strncpy(d, s, n) }
}

fn android_shim(name: &str) -> Option<usize> {
    Some(match name {
        "AAssetManager_fromJava" => a_manager_from_java as usize,
        "AAssetManager_open" => a_open as usize,
        "AAssetManager_openDir" => a_open_dir as usize,
        "AAssetDir_getNextFileName" => a_next_file as usize,
        "AAssetDir_rewind" => a_rewind_dir as usize,
        "AAssetDir_close" => a_close_dir as usize,
        "AAsset_close" => a_close as usize,
        "AAsset_read" => a_read as usize,
        "AAsset_seek" => a_seek as usize,
        "AAsset_seek64" => a_seek64 as usize,
        "AAsset_getLength" => a_length as usize,
        "AAsset_getLength64" => a_length as usize,
        "AAsset_getRemainingLength" => a_remaining as usize,
        "AAsset_getRemainingLength64" => a_remaining as usize,
        "AAsset_getBuffer" => a_buffer as usize,
        "AAsset_isAllocated" => a_is_allocated as usize,
        "AAsset_openFileDescriptor" | "AAsset_openFileDescriptor64" => a_open_fd64 as usize,
        "__strncpy_chk2" => strncpy_chk2 as usize,
        _ => return None,
    })
}

// ---- file system: Android paths of native code → ASTEROID's dirs ----

/// Snapshot of the VM's path mapping (usable from native threads).
pub struct PathMap {
    pub data: std::path::PathBuf,
    /// Datos de la versión de Android de la app (ver spaces.rs).
    pub app_data: std::path::PathBuf,
    pub storage: std::path::PathBuf,
    pub apks: Vec<(String, std::path::PathBuf)>,
    /// `/proc/cpuinfo` de una app ARM traducida (ver cpu_abi.rs).
    pub cpuinfo: Option<std::path::PathBuf>,
}

pub static PATHS: Mutex<Option<PathMap>> = Mutex::new(None);

/// Same rules as `Vm::host_path_for`; None: use the path as is.
pub fn map_android_path(path: &str) -> Option<std::path::PathBuf> {
    let g = PATHS.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.as_ref()?;
    for prefix in ["/storage/emulated/0", "/storage/sdcard0", "/mnt/sdcard", "/sdcard"] {
        if path == prefix {
            return Some(m.storage.clone());
        }
        if let Some(rest) = path.strip_prefix(prefix).and_then(|r| r.strip_prefix('/')) {
            return Some(m.storage.join(rest));
        }
    }
    if let Some(rest) = path.strip_prefix("/data/app/") {
        if let Some((pkg, file)) = rest.split_once('/') {
            if let Some((_, base)) = m.apks.iter().find(|(p, _)| p == pkg) {
                if file == "base.apk" {
                    return Some(base.clone());
                }
                if !file.contains('/') && file.ends_with(".apk") {
                    return base.parent().map(|d| d.join(file));
                }
            }
        }
    }
    if path == "/proc/cpuinfo" {
        return m.cpuinfo.clone();
    }
    if path == "/data" {
        return Some(m.app_data.clone());
    }
    if let Some(rest) = path.strip_prefix("/data/") {
        return Some(if crate::spaces::is_shared(rest) { m.data.join(rest) } else { m.app_data.join(rest) });
    }
    if let Some(lib) = crate::jni::system_library_file(&m.data, path) {
        return Some(lib);
    }
    if path == "/system" {
        return Some(m.data.join("system"));
    }
    if let Some(rest) = path.strip_prefix("/system/") {
        return Some(m.data.join("system").join(rest));
    }
    None
}

/// A C path argument rewritten for the host (kept alive by the guard).
struct HostPath(Option<std::ffi::CString>);
impl HostPath {
    fn new(p: *const c_char) -> Self {
        if p.is_null() {
            return HostPath(None);
        }
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy();
        if !s.starts_with('/') {
            return HostPath(None);
        }
        HostPath(map_android_path(&s).and_then(|h| {
            use std::os::unix::ffi::OsStrExt;
            std::ffi::CString::new(h.as_os_str().as_bytes()).ok()
        }))
    }
    fn ptr(&self, orig: *const c_char) -> *const c_char {
        self.0.as_ref().map_or(orig, |c| c.as_ptr())
    }
}

macro_rules! path_fn {
    ($name:ident ( $p:ident $(, $a:ident : $t:ty)* ) -> $r:ty => $host:path) => {
        unsafe extern "C" fn $name($p: *const c_char $(, $a: $t)*) -> $r {
            let h = HostPath::new($p);
            unsafe { $host(h.ptr($p) $(, $a)*) }
        }
    };
}
macro_rules! path_at_fn {
    ($name:ident ( $d:ident, $p:ident $(, $a:ident : $t:ty)* ) -> $r:ty => $host:path) => {
        unsafe extern "C" fn $name($d: c_int, $p: *const c_char $(, $a: $t)*) -> $r {
            let h = HostPath::new($p);
            unsafe { $host($d, h.ptr($p) $(, $a)*) }
        }
    };
}

path_fn!(p_open(p, f: c_int, m: libc::c_uint) -> c_int => libc::open);
path_fn!(p_open2(p, f: c_int) -> c_int => libc::open);
path_fn!(p_creat(p, m: libc::mode_t) -> c_int => libc::creat);
path_fn!(p_fopen(p, m: *const c_char) -> *mut libc::FILE => libc::fopen);
path_fn!(p_stat(p, b: *mut libc::stat) -> c_int => libc::stat);
path_fn!(p_lstat(p, b: *mut libc::stat) -> c_int => libc::lstat);
path_fn!(p_access(p, m: c_int) -> c_int => libc::access);
path_fn!(p_mkdir(p, m: libc::mode_t) -> c_int => libc::mkdir);
path_fn!(p_rmdir(p) -> c_int => libc::rmdir);
path_fn!(p_unlink(p) -> c_int => libc::unlink);
path_fn!(p_remove(p) -> c_int => libc::remove);
path_fn!(p_opendir(p) -> *mut libc::DIR => libc::opendir);
path_fn!(p_chmod(p, m: libc::mode_t) -> c_int => libc::chmod);
path_fn!(p_chdir(p) -> c_int => libc::chdir);
path_fn!(p_truncate(p, l: libc::off_t) -> c_int => libc::truncate);
path_fn!(p_statvfs(p, b: *mut libc::statvfs) -> c_int => libc::statvfs);
path_fn!(p_statfs(p, b: *mut libc::statfs) -> c_int => libc::statfs);
path_fn!(p_readlink(p, b: *mut c_char, n: usize) -> isize => libc::readlink);
path_fn!(p_realpath(p, b: *mut c_char) -> *mut c_char => libc::realpath);
path_fn!(p_utimes(p, t: *const libc::timeval) -> c_int => libc::utimes);
path_fn!(p_chown(p, u: libc::uid_t, g: libc::gid_t) -> c_int => libc::chown);
path_at_fn!(p_openat(d, p, f: c_int, m: libc::c_uint) -> c_int => libc::openat);
path_at_fn!(p_openat2(d, p, f: c_int) -> c_int => libc::openat);
path_at_fn!(p_fstatat(d, p, b: *mut libc::stat, f: c_int) -> c_int => libc::fstatat);
path_at_fn!(p_faccessat(d, p, m: c_int, f: c_int) -> c_int => libc::faccessat);
path_at_fn!(p_mkdirat(d, p, m: libc::mode_t) -> c_int => libc::mkdirat);
path_at_fn!(p_unlinkat(d, p, f: c_int) -> c_int => libc::unlinkat);
path_at_fn!(p_readlinkat(d, p, b: *mut c_char, n: usize) -> isize => libc::readlinkat);
path_at_fn!(p_utimensat(d, p, t: *const libc::timespec, f: c_int) -> c_int => libc::utimensat);
path_at_fn!(p_fchmodat(d, p, m: libc::mode_t, f: c_int) -> c_int => libc::fchmodat);

unsafe extern "C" fn p_freopen(p: *const c_char, m: *const c_char, f: *mut libc::FILE) -> *mut libc::FILE {
    let h = HostPath::new(p);
    unsafe { libc::freopen(h.ptr(p), m, hf(f)) }
}
unsafe extern "C" fn p_rename(a: *const c_char, b: *const c_char) -> c_int {
    let (ha, hb) = (HostPath::new(a), HostPath::new(b));
    unsafe { libc::rename(ha.ptr(a), hb.ptr(b)) }
}
unsafe extern "C" fn p_renameat(da: c_int, a: *const c_char, db: c_int, b: *const c_char) -> c_int {
    let (ha, hb) = (HostPath::new(a), HostPath::new(b));
    unsafe { libc::renameat(da, ha.ptr(a), db, hb.ptr(b)) }
}
unsafe extern "C" fn p_symlink(a: *const c_char, b: *const c_char) -> c_int {
    let (ha, hb) = (HostPath::new(a), HostPath::new(b));
    unsafe { libc::symlink(ha.ptr(a), hb.ptr(b)) }
}
unsafe extern "C" fn p_link(a: *const c_char, b: *const c_char) -> c_int {
    let (ha, hb) = (HostPath::new(a), HostPath::new(b));
    unsafe { libc::link(ha.ptr(a), hb.ptr(b)) }
}

pub(crate) fn fs_shim(name: &str) -> Option<usize> {
    Some(match name {
        "open" | "open64" => p_open as usize,
        "__open_2" => p_open2 as usize,
        "openat" | "openat64" => p_openat as usize,
        "__openat_2" => p_openat2 as usize,
        "creat" | "creat64" => p_creat as usize,
        "fopen" | "fopen64" => p_fopen as usize,
        "freopen" | "freopen64" => p_freopen as usize,
        "stat" | "stat64" => p_stat as usize,
        "lstat" | "lstat64" => p_lstat as usize,
        "fstatat" | "fstatat64" => p_fstatat as usize,
        "access" => p_access as usize,
        "faccessat" => p_faccessat as usize,
        "mkdir" => p_mkdir as usize,
        "mkdirat" => p_mkdirat as usize,
        "rmdir" => p_rmdir as usize,
        "unlink" => p_unlink as usize,
        "unlinkat" => p_unlinkat as usize,
        "remove" => p_remove as usize,
        "rename" => p_rename as usize,
        "renameat" => p_renameat as usize,
        "symlink" => p_symlink as usize,
        "link" => p_link as usize,
        "opendir" => p_opendir as usize,
        "chmod" => p_chmod as usize,
        "fchmodat" => p_fchmodat as usize,
        "chown" => p_chown as usize,
        "chdir" => p_chdir as usize,
        "truncate" | "truncate64" => p_truncate as usize,
        "statvfs" | "statvfs64" => p_statvfs as usize,
        "statfs" | "statfs64" => p_statfs as usize,
        "readlink" => p_readlink as usize,
        "readlinkat" => p_readlinkat as usize,
        "realpath" => p_realpath as usize,
        "utimes" => p_utimes as usize,
        "utimensat" => p_utimensat as usize,
        _ => return None,
    })
}

// ---- FORTIFY entry points whose bionic signature differs from glibc's
// (or that glibc lacks) ----

unsafe extern "C" fn fgets_chk(buf: *mut c_char, size: c_int, f: F, _dst: usize) -> *mut c_char {
    unsafe { libc::fgets(buf, size, hf(f)) }
}
unsafe extern "C" fn fread_chk(p: *mut c_void, s: usize, n: usize, f: F, _dst: usize) -> usize {
    unsafe { libc::fread(p, s, n, hf(f)) }
}
unsafe extern "C" fn fwrite_chk(p: *const c_void, s: usize, n: usize, f: F, _dst: usize) -> usize {
    unsafe { libc::fwrite(p, s, n, hf(f)) }
}
unsafe extern "C" fn write_chk(fd: c_int, b: *const c_void, n: usize, _bl: usize) -> isize {
    unsafe { libc::write(fd, b, n) }
}
unsafe extern "C" fn pwrite_chk(fd: c_int, b: *const c_void, n: usize, o: libc::off_t, _bl: usize) -> isize {
    unsafe { libc::pwrite(fd, b, n, o) }
}
unsafe extern "C" fn sendto_chk(s: c_int, b: *const c_void, n: usize, _bl: usize, fl: c_int, a: *const libc::sockaddr, al: libc::socklen_t) -> isize {
    unsafe { libc::sendto(s, b, n, fl, a, al) }
}
unsafe extern "C" fn umask_chk(m: libc::mode_t) -> libc::mode_t {
    unsafe { libc::umask(m) }
}
unsafe extern "C" fn memrchr_chk(s: *const c_void, c: c_int, n: usize, _bl: usize) -> *mut c_void {
    unsafe { libc::memrchr(s, c, n) }
}
unsafe extern "C" fn getdelim_b(l: *mut *mut c_char, n: *mut usize, d: c_int, f: F) -> isize {
    unsafe extern "C" {
        fn getdelim(l: *mut *mut c_char, n: *mut usize, d: c_int, f: *mut libc::FILE) -> isize;
    }
    unsafe { getdelim(l, n, d, hf(f)) }
}
unsafe extern "C" fn getline_b(l: *mut *mut c_char, n: *mut usize, f: F) -> isize {
    unsafe { libc::getline(l, n, hf(f)) }
}
unsafe extern "C" fn vfscanf_b(f: F, fmt: *const c_char, ap: *mut c_void) -> c_int {
    unsafe extern "C" {
        fn vfscanf(f: *mut libc::FILE, fmt: *const c_char, ap: *mut c_void) -> c_int;
    }
    unsafe { vfscanf(hf(f), fmt, ap) }
}
unsafe extern "C" fn flockfile_b(f: F) {
    unsafe extern "C" {
        fn flockfile(f: *mut libc::FILE);
    }
    unsafe { flockfile(hf(f)) }
}
unsafe extern "C" fn funlockfile_b(f: F) {
    unsafe extern "C" {
        fn funlockfile(f: *mut libc::FILE);
    }
    unsafe { funlockfile(hf(f)) }
}
unsafe extern "C" fn fstat_b(fd: c_int, b: *mut libc::stat) -> c_int {
    unsafe { libc::fstat(fd, b) }
}

pub(crate) fn chk_shim(name: &str) -> Option<usize> {
    Some(match name {
        "__fgets_chk" => fgets_chk as usize,
        "__fread_chk" => fread_chk as usize,
        "__fwrite_chk" => fwrite_chk as usize,
        "__write_chk" => write_chk as usize,
        "__pwrite_chk" | "__pwrite64_chk" => pwrite_chk as usize,
        "__sendto_chk" => sendto_chk as usize,
        "__umask_chk" => umask_chk as usize,
        "__memrchr_chk" => memrchr_chk as usize,
        "getdelim" => getdelim_b as usize,
        "getline" => getline_b as usize,
        "vfscanf" => vfscanf_b as usize,
        "flockfile" => flockfile_b as usize,
        "funlockfile" => funlockfile_b as usize,
        "fstat" | "fstat64" => fstat_b as usize,
        _ => return None,
    })
}

// ---- NDK system libraries not implemented yet (EGL, GLES, OpenSL ES,
// ANativeWindow, jnigraphics...): each symbol gets its own small code
// stub that logs its name once and returns the API's "unavailable"
// value, so libraries load as on a device without that capability.

fn system_api(name: &str) -> bool {
    let up = |rest: &str| rest.chars().next().is_some_and(|c| c.is_ascii_uppercase());
    [
        "egl", "gl", "sl", "vk", "AAudio", "AMedia", "ACamera", "AHardwareBuffer", "ANativeWindow",
        "AndroidBitmap", "ASensor", "AChoreographer", "ALooper", "AConfiguration", "AInput",
        "AThermal", "ASurface", "ATrace", "APerformance", "AFont", "ASystemFont", "AStorage",
        "AWorkDuration", "ANeuralNetworks", "AImageDecoder", "AImage", "ANativeActivity",
        "AIBinder", "AParcel", "AStatus", "ANativeService", "ACodec",
        "AMidi", "ASharedMemory", "AFileDescriptor", "AImageReader",
    ]
    .iter()
    .any(|p| name.starts_with("android_res_") || name.strip_prefix(p).is_some_and(|rest| p.chars().next().is_some_and(|c| c.is_ascii_uppercase()) || up(rest)))
}

/// Value a not-implemented system API call returns.
fn unavailable_value(name: &str) -> u64 {
    match name {
        // OpenSL ES: SL_RESULT_FEATURE_UNSUPPORTED.
        n if n.starts_with("sl") => 0x0C,
        // jnigraphics: ANDROID_BITMAP_RESULT_BAD_PARAMETER.
        n if n.starts_with("AndroidBitmap") => (-1i64) as u64,
        // AAudio: AAUDIO_ERROR_UNAVAILABLE.
        n if n.starts_with("AAudio") => (-889i64) as u64,
        // ANativeWindow_lock & co: -ENOSYS.
        "ANativeWindow_lock" | "ANativeWindow_setBuffersGeometry" | "ANativeWindow_unlockAndPost" => (-38i64) as u64,
        // vkCreate*/vkEnumerate*: VK_ERROR_INITIALIZATION_FAILED.
        n if n.starts_with("vk") => (-3i64) as u64,
        // Binder del NDK: STATUS_INVALID_OPERATION; medios: AMEDIA_ERROR_UNSUPPORTED.
        "AIBinder_transact" | "AIBinder_prepareTransaction" | "AIBinder_linkToDeath" | "AIBinder_unlinkToDeath" => (-38i64) as u64,
        "AMediaCodec_configure" | "AMediaCodec_start" | "AImageReader_new" | "AImageReader_newWithUsage" => (-10002i64) as u64,
        // Sin este servicio de nombres, la app usa el suyo: -ENOSYS.
        n if n.starts_with("AHardwareBuffer_allocate") || n.starts_with("AHardwareBuffer_lock") => (-38i64) as u64,
        n if n.starts_with("android_res_") => (-38i64) as u64,
        // EGL_NO_DISPLAY / EGL_FALSE / null handles, GL zero.
        _ => 0,
    }
}

static LOGGED_STUBS: Mutex<Vec<String>> = Mutex::new(Vec::new());

extern "C" fn unavailable_called(name: *const c_char, ret: u64) -> u64 {
    let n = cstr(name);
    let mut g = LOGGED_STUBS.lock().unwrap_or_else(|e| e.into_inner());
    if !g.contains(&n) {
        println!("framework: JNI: {n} (biblioteca del sistema aún no implementada en Rust)");
        g.push(n);
    }
    ret
}

struct StubPage {
    base: usize,
    used: usize,
}
static STUB_PAGES: Mutex<Option<StubPage>> = Mutex::new(None);
const STUB_PAGE: usize = 64 * 1024;

/// Emit `name`'s stub: load (name, ret) as the first two arguments and
/// tail-jump to `unavailable_called`.
/// ARM64: `ldr x{reg}, …` puesto en `at` que lee los 8 bytes de `data`.
#[cfg(any(target_arch = "aarch64", test))]
fn ldr_literal(reg: u32, at: u32, data: u32) -> u32 { 0x5800_0000 | ((data - at) / 4) << 5 | reg }

fn system_stub(name: &str) -> Option<usize> {
    let cname: &'static CStr = Box::leak(std::ffi::CString::new(name).ok()?.into_boxed_c_str());
    let ret = unavailable_value(name);
    let target = unavailable_called as usize as u64;
    let mut code: Vec<u8> = Vec::new();
    #[cfg(target_arch = "x86_64")]
    {
        // mov rdi, imm64; mov rsi, imm64; mov rax, imm64; jmp rax
        code.extend_from_slice(&[0x48, 0xbf]);
        code.extend_from_slice(&(cname.as_ptr() as u64).to_le_bytes());
        code.extend_from_slice(&[0x48, 0xbe]);
        code.extend_from_slice(&ret.to_le_bytes());
        code.extend_from_slice(&[0x48, 0xb8]);
        code.extend_from_slice(&target.to_le_bytes());
        code.extend_from_slice(&[0xff, 0xe0]);
    }
    #[cfg(target_arch = "aarch64")]
    {
        // Tres `ldr` de lo que sigue y `br x16`; .quad name, ret, target
        for w in [ldr_literal(0, 0, 16), ldr_literal(1, 4, 24), ldr_literal(16, 8, 32), 0xd61f_0200] {
            code.extend_from_slice(&w.to_le_bytes());
        }
        code.extend_from_slice(&(cname.as_ptr() as u64).to_le_bytes());
        code.extend_from_slice(&ret.to_le_bytes());
        code.extend_from_slice(&target.to_le_bytes());
    }
    let len = (code.len() + 15) & !15;
    let mut g = STUB_PAGES.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|p| p.used + len > STUB_PAGE) {
        let p = unsafe {
            libc::mmap(std::ptr::null_mut(), STUB_PAGE, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0)
        };
        if p == libc::MAP_FAILED {
            return None;
        }
        *g = Some(StubPage { base: p as usize, used: 0 });
    }
    let page = g.as_mut()?;
    let at = page.base + page.used;
    unsafe {
        libc::mprotect(page.base as *mut c_void, STUB_PAGE, libc::PROT_READ | libc::PROT_WRITE);
        std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len());
        libc::mprotect(page.base as *mut c_void, STUB_PAGE, libc::PROT_READ | libc::PROT_EXEC);
    }
    #[cfg(all(target_arch = "aarch64", not(target_env = "musl")))]
    unsafe {
        unsafe extern "C" {
            fn __clear_cache(b: *mut c_char, e: *mut c_char);
        }
        __clear_cache(at as *mut c_char, (at + code.len()) as *mut c_char);
    }
    #[cfg(all(target_arch = "aarch64", target_env = "musl"))]
    unsafe {
        // musl has no __clear_cache: clean D-cache to PoU, invalidate I-cache.
        let mut a = at & !63;
        while a < at + code.len() {
            std::arch::asm!("dc cvau, {x}", x = in(reg) a, options(nostack));
            a += 64;
        }
        std::arch::asm!("dsb ish", options(nostack));
        let mut a = at & !63;
        while a < at + code.len() {
            std::arch::asm!("ic ivau, {x}", x = in(reg) a, options(nostack));
            a += 64;
        }
        std::arch::asm!("dsb ish", "isb", options(nostack));
    }
    page.used += len;
    Some(at)
}

static SL_IIDS: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());

/// `const char* AMEDIAFORMAT_KEY_X`: el nombre con el que MediaFormat guarda
/// ese dato (NdkMediaFormat.cpp).
fn media_key(key: &str) -> usize {
    static KEYS: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());
    let mut g = KEYS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, a)) = g.iter().find(|(n, _)| n == key) { return *a; }
    let text = match key {
        "BIT_RATE" => "bitrate".to_string(),
        "TEMPORAL_LAYERING" => "ts-schema".to_string(),
        "CAPTURE_RATE" => "capture-rate".to_string(),
        "DURATION" => "durationUs".to_string(),
        k => k.to_ascii_lowercase().replace('_', "-"),
    };
    let text = std::ffi::CString::new(text).unwrap_or_default().into_raw() as usize;
    let a = Box::leak(Box::new(text)) as *const usize as usize;
    g.push((key.to_string(), a));
    a
}

fn sl_interface_id(name: &str) -> usize {
    let mut g = SL_IIDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, a)) = g.iter().find(|(n, _)| n == name) {
        return *a;
    }
    let mut guid = [0u8; 16];
    for (i, b) in name.bytes().enumerate() {
        guid[i % 16] = guid[i % 16].wrapping_mul(31).wrapping_add(b);
    }
    let guid: &'static [u8; 16] = Box::leak(Box::new(guid));
    let slot: &'static usize = Box::leak(Box::new(guid.as_ptr() as usize));
    let a = slot as *const usize as usize;
    g.push((name.to_string(), a));
    a
}

#[cfg(test)]
mod stub_tests {
    use super::*;

    #[test]
    fn cada_carga_lee_su_dato() {
        // Comprobado con un ensamblador: ldr x0, +16; ldr x1, +20; ldr x16, +24.
        assert_eq!([ldr_literal(0, 0, 16), ldr_literal(1, 4, 24), ldr_literal(16, 8, 32)], [0x5800_0080, 0x5800_00a1, 0x5800_00d0]);
    }

    #[test]
    fn lo_que_no_hay_contesta_sin_caerse() {
        let f = system_stub("eglInitialize").unwrap();
        let f: extern "C" fn(usize, usize, usize) -> u64 = unsafe { std::mem::transmute(f) };
        assert_eq!(f(1, 2, 3), unavailable_value("eglInitialize"));
    }
}
