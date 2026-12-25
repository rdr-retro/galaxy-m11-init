//! Memoria que comparten la app y el sistema: `ASharedMemory` (libandroid) y
//! los píxeles de un Bitmap (libjnigraphics).

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::sync::Mutex;

/// Como en los Android actuales, un `memfd` sellado.
unsafe extern "C" fn memory_create(name: *const c_char, size: usize) -> c_int {
    if size == 0 {
        *libc::__errno_location() = libc::EINVAL;
        return -1;
    }
    let name = if name.is_null() { c"none".as_ptr() } else { name };
    let fd = libc::memfd_create(name, libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING);
    if fd < 0 { return fd; }
    if libc::ftruncate(fd, size as libc::off_t) != 0 || libc::fcntl(fd, libc::F_ADD_SEALS, libc::F_SEAL_GROW | libc::F_SEAL_SHRINK) != 0 {
        libc::close(fd);
        return -1;
    }
    fd
}

unsafe extern "C" fn memory_size(fd: c_int) -> usize {
    let mut st: libc::stat = std::mem::zeroed();
    if libc::fstat(fd, &mut st) == 0 { st.st_size as usize } else { 0 }
}

/// Quitar la escritura es para siempre; los mapas que ya hay siguen valiendo.
unsafe extern "C" fn memory_protect(fd: c_int, prot: c_int) -> c_int {
    let seals = libc::fcntl(fd, libc::F_GET_SEALS);
    if seals < 0 { return -1; }
    let locked = seals & (libc::F_SEAL_FUTURE_WRITE | libc::F_SEAL_WRITE) != 0;
    if prot & libc::PROT_WRITE != 0 {
        if !locked { return 0; }
        *libc::__errno_location() = libc::EINVAL;
        return -1;
    }
    if locked { 0 } else { libc::fcntl(fd, libc::F_ADD_SEALS, libc::F_SEAL_FUTURE_WRITE) }
}

// ---- píxeles de un Bitmap ----

const RESULT_BAD_PARAMETER: c_int = -1;
const RGBA_8888: i32 = 1;

#[repr(C)]
struct BitmapInfo {
    width: u32,
    height: u32,
    stride: u32,
    format: i32,
    flags: u32,
}

/// Copias que está usando el código nativo, en RGBA premultiplicado.
static LOCKED: Mutex<Option<HashMap<u32, (Vec<u32>, u32)>>> = Mutex::new(None);

fn to_native(p: u32) -> u32 {
    let a = p >> 24;
    let m = |s: u32| { let c = p >> s & 0xff; if a == 255 { c } else { (c * a + 127) / 255 } };
    a << 24 | m(0) << 16 | m(8) << 8 | m(16)
}
fn from_native(p: u32) -> u32 {
    let a = p >> 24;
    if a == 255 { return p & 0xff00_ff00 | (p & 0xff) << 16 | p >> 16 & 0xff; }
    if a == 0 { return 0; }
    let m = |s: u32| (((p >> s & 0xff) * 255 + a / 2) / a).min(255);
    a << 24 | m(0) << 16 | m(8) << 8 | m(16)
}

unsafe extern "C" fn bitmap_info(_env: *mut c_void, bitmap: usize, info: *mut BitmapInfo) -> c_int {
    let _gil = super::gil::Guard::enter();
    let Some(img) = super::ndk::vm().and_then(|vm| vm.bitmaps.get(&(bitmap as u32))) else { return RESULT_BAD_PARAMETER };
    if !info.is_null() {
        *info = BitmapInfo { width: img.width as u32, height: img.height as u32, stride: img.width as u32 * 4, format: RGBA_8888, flags: 0 };
    }
    0
}

unsafe extern "C" fn bitmap_lock(_env: *mut c_void, bitmap: usize, out: *mut *mut c_void) -> c_int {
    let _gil = super::gil::Guard::enter();
    let h = bitmap as u32;
    let Some(img) = super::ndk::vm().and_then(|vm| vm.bitmaps.get(&h)) else { return RESULT_BAD_PARAMETER };
    let mut g = LOCKED.lock().unwrap_or_else(|e| e.into_inner());
    let (pixels, users) = g.get_or_insert_with(HashMap::new).entry(h)
        .or_insert_with(|| (img.pixels.iter().map(|p| to_native(*p)).collect(), 0));
    *users += 1;
    if !out.is_null() { *out = pixels.as_mut_ptr() as *mut c_void; }
    0
}

unsafe extern "C" fn bitmap_unlock(_env: *mut c_void, bitmap: usize) -> c_int {
    let _gil = super::gil::Guard::enter();
    let h = bitmap as u32;
    let mut g = LOCKED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(all) = g.as_mut() else { return RESULT_BAD_PARAMETER };
    let Some((_, users)) = all.get_mut(&h) else { return RESULT_BAD_PARAMETER };
    *users -= 1;
    if *users > 0 { return 0; }
    let Some((pixels, _)) = all.remove(&h) else { return RESULT_BAD_PARAMETER };
    if let Some(img) = super::ndk::vm().and_then(|vm| vm.bitmaps.get_mut(&h)) {
        if img.pixels.len() == pixels.len() {
            for (to, p) in img.pixels.iter_mut().zip(pixels) { *to = from_native(p); }
        }
    }
    0
}

pub(super) fn shim(name: &str) -> Option<usize> {
    Some(match name {
        "ASharedMemory_create" => memory_create as *const () as usize,
        "ASharedMemory_getSize" => memory_size as *const () as usize,
        "ASharedMemory_setProt" => memory_protect as *const () as usize,
        "AndroidBitmap_getInfo" => bitmap_info as *const () as usize,
        "AndroidBitmap_lockPixels" => bitmap_lock as *const () as usize,
        "AndroidBitmap_unlockPixels" => bitmap_unlock as *const () as usize,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_cross_both_ways() {
        assert_eq!(to_native(0xff11_2233), 0xff33_2211);
        for p in [0xff11_2233, 0, 0x80ff_0000, 0xffff_ffff] { assert_eq!(from_native(to_native(p)), p); }
    }

    #[test]
    fn shared_memory_becomes_read_only() {
        unsafe {
            let fd = memory_create(c"prueba".as_ptr(), 8192);
            assert!(fd >= 0);
            assert_eq!(memory_size(fd), 8192);
            let map = |prot| libc::mmap(std::ptr::null_mut(), 8192, prot, libc::MAP_SHARED, fd, 0);
            assert_ne!(map(libc::PROT_READ | libc::PROT_WRITE), libc::MAP_FAILED);
            assert_eq!(memory_protect(fd, libc::PROT_READ), 0);
            assert_eq!(map(libc::PROT_READ | libc::PROT_WRITE), libc::MAP_FAILED);
            assert_ne!(map(libc::PROT_READ), libc::MAP_FAILED);
            assert_eq!(memory_protect(fd, libc::PROT_READ | libc::PROT_WRITE), -1);
            libc::close(fd);
        }
    }
}
