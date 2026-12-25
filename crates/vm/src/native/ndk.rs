//! API nativas de ventana, 3D y entrada del NDK: `ANativeWindow`, EGL,
//! OpenGL ES, `ALooper`, `AInputQueue`, `AConfiguration` y `NativeActivity`.
//!
//! OpenGL ES va directo al controlador del sistema (libGLESv2). EGL también,
//! salvo las ventanas: una superficie de ventana es un pbuffer, y al
//! presentar se copia el fotograma a la vista `SurfaceView` de la app.
#![allow(clippy::missing_safety_doc)]

use super::{call, jnienv, registry};
use crate::{gui, Outcome, Vm, VmError};
use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

type Handle = *mut c_void;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// La VM en la que corre el código nativo, con el GIL cogido por quien llama.
pub(super) unsafe fn vm() -> Option<&'static mut Vm> {
    registry::CURRENT.load(Ordering::Acquire).as_mut()
}

// ---- ANativeWindow ----

const HOLDER: &str = "Landroid/view/SurfaceHolder;";

pub struct Window {
    holder: u32,
    width: AtomicI32,
    height: AtomicI32,
    /// Tamaño del búfer que pide la app (0: el de la ventana).
    buffer: Mutex<(i32, i32)>,
    format: AtomicI32,
    frame: Mutex<Option<gui::GuiImage>>,
    /// Memoria de `ANativeWindow_lock`.
    locked: Mutex<(i32, i32, Vec<u8>)>,
    /// La superficie sigue viva para la app.
    alive: AtomicBool,
}

impl Window {
    pub(super) fn size(&self) -> (i32, i32) {
        let b = *lock(&self.buffer);
        if b.0 > 0 && b.1 > 0 { b } else { (self.width.load(Ordering::Relaxed), self.height.load(Ordering::Relaxed)) }
    }
    pub(super) fn post(&self, width: usize, height: usize, pixels: Vec<u32>) {
        let mut img = gui::GuiImage::new(0, 0, 0);
        img.width = width;
        img.height = height;
        img.pixels = pixels;
        *lock(&self.frame) = Some(img);
    }
}

/// Una por SurfaceHolder. No se liberan: la app guarda el puntero.
static WINDOWS: Mutex<Vec<&'static Window>> = Mutex::new(Vec::new());

fn window_for(holder: u32, size: (usize, usize)) -> &'static Window {
    let mut all = lock(&WINDOWS);
    if let Some(w) = all.iter().find(|w| w.holder == holder && w.alive.load(Ordering::Relaxed)) {
        return w;
    }
    let w: &'static Window = Box::leak(Box::new(Window {
        holder,
        width: AtomicI32::new(size.0 as i32),
        height: AtomicI32::new(size.1 as i32),
        buffer: Mutex::new((0, 0)),
        format: AtomicI32::new(1),
        frame: Mutex::new(None),
        locked: Mutex::new((0, 0, Vec::new())),
        alive: AtomicBool::new(true),
    }));
    all.push(w);
    w
}

pub(super) fn window_ptr(holder: u32, size: (usize, usize)) -> usize { window_for(holder, size) as *const Window as usize }

/// La dirección de una ventana conocida (las demás vienen de otro sitio).
pub(super) fn window(p: *const Window) -> Option<&'static Window> {
    lock(&WINDOWS).iter().copied().find(|w| std::ptr::eq(*w, p))
}

unsafe extern "C" fn window_from_surface(_env: Handle, surface: usize) -> *const Window {
    let _gil = super::gil::Guard::enter();
    let Some(vm) = vm() else { return std::ptr::null() };
    let holder = vm.obj_field(surface as u32, "Landroid/view/Surface;", "surface:holder", HOLDER);
    if holder == 0 { return std::ptr::null(); }
    let size = vm.surface_size(holder);
    window_for(holder, size)
}
extern "C" fn window_ref(_w: *const Window) {}
extern "C" fn window_width(w: *const Window) -> i32 { window(w).map_or(-1, |w| w.size().0) }
extern "C" fn window_height(w: *const Window) -> i32 { window(w).map_or(-1, |w| w.size().1) }
extern "C" fn window_format(w: *const Window) -> i32 { window(w).map_or(-1, |w| w.format.load(Ordering::Relaxed)) }
extern "C" fn window_geometry(w: *const Window, width: i32, height: i32, format: i32) -> i32 {
    let Some(w) = window(w) else { return -libc::EINVAL };
    if width < 0 || height < 0 || (width == 0) != (height == 0) { return -libc::EINVAL; }
    *lock(&w.buffer) = (width, height);
    if format != 0 { w.format.store(format, Ordering::Relaxed); }
    0
}
extern "C" fn window_ok(_w: *const Window) -> i32 { 0 }

#[repr(C)]
struct WindowBuffer {
    width: i32,
    height: i32,
    stride: i32,
    format: i32,
    bits: *mut u8,
    reserved: [u32; 6],
}
const RGB_565: i32 = 4;

unsafe extern "C" fn window_lock(w: *const Window, out: *mut WindowBuffer, dirty: *mut [i32; 4]) -> i32 {
    let Some(w) = window(w) else { return -libc::EINVAL };
    let (width, height) = w.size();
    let format = w.format.load(Ordering::Relaxed);
    let bytes = if format == RGB_565 { 2 } else { 4 };
    let mut l = lock(&w.locked);
    let need = width as usize * height as usize * bytes;
    if (l.0, l.1) != (width, height) || l.2.len() != need { *l = (width, height, vec![0; need]); }
    *out = WindowBuffer { width, height, stride: width, format, bits: l.2.as_mut_ptr(), reserved: [0; 6] };
    if !dirty.is_null() { *dirty = [0, 0, width, height]; }
    0
}
extern "C" fn window_unlock(w: *const Window) -> i32 {
    let Some(w) = window(w) else { return -libc::EINVAL };
    let l = lock(&w.locked);
    let px = if w.format.load(Ordering::Relaxed) == RGB_565 {
        l.2.chunks_exact(2).map(|c| {
            let v = u16::from_le_bytes([c[0], c[1]]) as u32;
            let (r, g, b) = (v >> 11, v >> 5 & 63, v & 31);
            0xff00_0000 | (r << 3 | r >> 2) << 16 | (g << 2 | g >> 4) << 8 | b << 3 | b >> 2
        }).collect()
    } else {
        l.2.chunks_exact(4).map(|c| 0xff00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32).collect()
    };
    w.post(l.0 as usize, l.1 as usize, px);
    0
}

// ---- EGL y OpenGL ES ----

/// Controlador del sistema. Vacío si no lo hay: la app recibe
/// EGL_NO_DISPLAY, como en un equipo sin 3D.
struct Gl {
    egl: usize,
    gles: usize,
}

fn gl() -> &'static Gl {
    static GL: OnceLock<Gl> = OnceLock::new();
    GL.get_or_init(|| {
        #[cfg(target_env = "gnu")]
        let open = |n: &CStr| unsafe { libc::dlopen(n.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) as usize };
        #[cfg(not(target_env = "gnu"))]
        let open = |_: &CStr| 0usize;
        Gl { egl: open(c"libEGL.so.1"), gles: open(c"libGLESv2.so.2") }
    })
}

fn sym(lib: usize, name: &str) -> Option<usize> {
    if lib == 0 { return None; }
    let c = CString::new(name).ok()?;
    let p = unsafe { libc::dlsym(lib as Handle, c.as_ptr()) } as usize;
    (p != 0).then_some(p)
}

/// Función de EGL del sistema, con su tipo.
macro_rules! egl {
    ($name:ident($($a:expr),*) -> $r:ty) => {{
        static F: OnceLock<Option<usize>> = OnceLock::new();
        F.get_or_init(|| sym(gl().egl, stringify!($name)))
            .map(|f| std::mem::transmute::<usize, unsafe extern "C" fn($(egl!(@t $a)),*) -> $r>(f)($($a as usize),*))
    }};
    (@t $a:expr) => { usize };
}
/// Función de OpenGL ES del sistema con argumentos enteros.
macro_rules! gles {
    ($name:ident($($a:expr),*)) => {{
        static F: OnceLock<Option<usize>> = OnceLock::new();
        if let Some(f) = *F.get_or_init(|| sym(gl().gles, stringify!($name))) {
            std::mem::transmute::<usize, unsafe extern "C" fn($(egl!(@t $a)),*) -> usize>(f)($($a as usize),*)
        } else { 0 }
    }};
}

const EGL_NONE: i32 = 0x3038;
const EGL_SURFACE_TYPE: i32 = 0x3033;
const EGL_PBUFFER_BIT: i32 = 1;
const EGL_WINDOW_BIT: i32 = 4;

struct Surface {
    egl: usize,
    window: &'static Window,
    size: (i32, i32),
    config: usize,
    last: Instant,
    /// Presentación sin parar la GPU, con el contexto para el que se hizo.
    /// Sin canal: ese contexto no puede y se lee en el acto.
    screen: Option<(usize, Option<Arc<Screen>>)>,
}
static SURFACES: Mutex<Vec<Surface>> = Mutex::new(Vec::new());

unsafe extern "C" fn egl_get_display(_native: usize) -> usize {
    // EGL_PLATFORM_SURFACELESS_MESA: sin servidor gráfico de por medio.
    let null = 0usize;
    egl!(eglGetPlatformDisplay(0x31ddusize, null, null) -> usize).filter(|d| *d != 0)
        .or_else(|| egl!(eglGetDisplay(null) -> usize)).unwrap_or(0)
}

unsafe extern "C" fn egl_choose_config(dpy: usize, attribs: *const i32, out: usize, n: i32, count: usize) -> u32 {
    let mut list = Vec::new();
    let mut surface = EGL_WINDOW_BIT;
    let mut p = attribs;
    while !p.is_null() && *p != EGL_NONE {
        match *p {
            EGL_SURFACE_TYPE => surface = *p.add(1),
            // Visual nativo, RECORDABLE y FRAMEBUFFER_TARGET: de Android.
            0x302e | 0x3142 | 0x3147 => {}
            k => list.extend([k, *p.add(1)]),
        }
        p = p.add(2);
    }
    list.extend([EGL_SURFACE_TYPE, surface & !EGL_WINDOW_BIT | EGL_PBUFFER_BIT, EGL_NONE]);
    egl!(eglChooseConfig(dpy, list.as_ptr(), out, n, count) -> u32).unwrap_or(0)
}

unsafe extern "C" fn egl_config_attrib(dpy: usize, config: usize, attr: i32, out: *mut i32) -> u32 {
    let r = egl!(eglGetConfigAttrib(dpy, config, attr, out) -> u32).unwrap_or(0);
    if r != 0 && !out.is_null() {
        match attr {
            0x302e => *out = 1, // WINDOW_FORMAT_RGBA_8888
            EGL_SURFACE_TYPE => *out |= EGL_WINDOW_BIT,
            _ => {}
        }
    }
    r
}

unsafe fn pbuffer(dpy: usize, config: usize, (w, h): (i32, i32)) -> usize {
    let a = [0x3057, w.max(1), 0x3056, h.max(1), EGL_NONE];
    egl!(eglCreatePbufferSurface(dpy, config, a.as_ptr()) -> usize).unwrap_or(0)
}

unsafe extern "C" fn egl_window_surface(dpy: usize, config: usize, win: *const Window, _attribs: *const i32) -> usize {
    let Some(window) = window(win) else { return 0 };
    let size = window.size();
    let egl = pbuffer(dpy, config, size);
    if egl != 0 {
        lock(&SURFACES).push(Surface { egl, window, size, config, last: Instant::now(), screen: None });
    }
    egl
}

unsafe extern "C" fn egl_destroy_surface(dpy: usize, s: usize) -> u32 {
    lock(&SURFACES).retain(|x| {
        if x.egl == s { if let Some((_, Some(screen))) = &x.screen { screen.close(); } }
        x.egl != s
    });
    egl!(eglDestroySurface(dpy, s) -> u32).unwrap_or(0)
}

/// Fotogramas que la app puede llevar por delante de la pantalla, como la
/// cola de búferes de Android.
const AHEAD: usize = 3;
const VSYNC: Duration = Duration::from_nanos(16_666_667);

/// Espera a que toque el siguiente refresco de la pantalla.
fn pace(last: &mut Instant) {
    let next = *last + VSYNC;
    let now = Instant::now();
    if next > now { std::thread::sleep(next - now); }
    *last = if now > next + VSYNC { now } else { next };
}

/// La copia del fotograma la hace la GPU en un búfer; un hilo con su propio
/// contexto espera a que acabe y lo enseña. La app sigue con el siguiente.
struct Screen {
    buffers: [u32; AHEAD],
    free: Mutex<Vec<usize>>,
    changed: Condvar,
    work: Mutex<Option<mpsc::Sender<(usize, usize)>>>,
}

impl Screen {
    /// Con el contexto `ctx` de la app en uso.
    unsafe fn new(dpy: usize, config: usize, ctx: usize, window: &'static Window, (w, h): (i32, i32)) -> Option<Arc<Screen>> {
        if !es3() { return None; }
        let attrs = [0x3098, 3, EGL_NONE];
        let own = egl!(eglCreateContext(dpy, config, ctx, attrs.as_ptr()) -> usize).filter(|c| *c != 0)?;
        let surface = pbuffer(dpy, config, (1, 1));
        let mut buffers = [0u32; AHEAD];
        let bound = gl_int(0x88ed);
        let bytes = w as usize * h as usize * 4;
        gles!(glGenBuffers(AHEAD, buffers.as_mut_ptr()));
        for b in buffers {
            gles!(glBindBuffer(0x88eb, b));
            gles!(glBufferData(0x88eb, bytes, 0, 0x88e1)); // STREAM_READ
        }
        gles!(glBindBuffer(0x88eb, bound));
        let (tx, rx) = mpsc::channel::<(usize, usize)>();
        let screen = Arc::new(Screen { buffers, free: Mutex::new((0..AHEAD).collect()), changed: Condvar::new(), work: Mutex::new(Some(tx)) });
        let me = screen.clone();
        let started = std::thread::Builder::new().name("gl-pantalla".into()).spawn(move || {
            let null = 0usize;
            egl!(eglBindAPI(0x30a0usize) -> u32);
            let ok = egl!(eglMakeCurrent(dpy, surface, surface, own) -> u32).unwrap_or(0) != 0;
            let mut last = Instant::now();
            for (slot, sync) in rx {
                if ok {
                    // GL_SYNC_FLUSH_COMMANDS_BIT, 5 s como mucho.
                    gles!(glClientWaitSync(sync, 1, 5_000_000_000u64));
                    gles!(glDeleteSync(sync));
                    gles!(glBindBuffer(0x88eb, buffers[slot]));
                    let p = gles!(glMapBufferRange(0x88eb, 0, bytes, 1)) as *const u32;
                    if !p.is_null() {
                        window.post(w as usize, h as usize, flipped(std::slice::from_raw_parts(p, bytes / 4), w as usize));
                    }
                    gles!(glUnmapBuffer(0x88eb));
                }
                pace(&mut last);
                lock(&me.free).push(slot);
                me.changed.notify_all();
            }
            if ok {
                gles!(glDeleteBuffers(AHEAD, buffers.as_ptr()));
                egl!(eglMakeCurrent(dpy, null, null, null) -> u32);
            }
            egl!(eglDestroySurface(dpy, surface) -> u32);
            egl!(eglDestroyContext(dpy, own) -> u32);
        });
        started.ok().map(|_| screen)
    }

    /// Encarga la copia del fotograma actual; espera si la app va demasiado
    /// por delante.
    unsafe fn present(&self, w: i32, h: i32) {
        let mut free = lock(&self.free);
        while free.is_empty() { free = self.changed.wait(free).unwrap_or_else(|e| e.into_inner()); }
        let slot = free.remove(0);
        drop(free);
        read_pixels(w, h, true, self.buffers[slot], 0);
        let sync = gles!(glFenceSync(0x9117, 0));
        gles!(glFlush());
        let sent = lock(&self.work).as_ref().is_some_and(|t| t.send((slot, sync)).is_ok());
        if !sent { lock(&self.free).push(slot); }
    }

    /// El hilo termina lo que tenga encargado y se va.
    fn close(&self) { lock(&self.work).take(); }
}

/// BGRA de abajo arriba → ARGB de arriba abajo; la ventana es opaca.
fn flipped(px: &[u32], w: usize) -> Vec<u32> {
    let mut out = Vec::with_capacity(px.len());
    for row in px.chunks_exact(w.max(1)).rev() { out.extend(row.iter().map(|p| p | 0xff00_0000)); }
    out
}

unsafe extern "C" fn egl_swap_buffers(dpy: usize, s: usize) -> u32 {
    let ctx = egl!(eglGetCurrentContext() -> usize).unwrap_or(0);
    let found = lock(&SURFACES).iter().find(|x| x.egl == s).map(|x| (x.window, x.size, x.last, x.config, x.screen.clone()));
    let Some((window, (w, h), mut last, config, screen)) = found else { return egl!(eglSwapBuffers(dpy, s) -> u32).unwrap_or(0) };
    let screen = match screen {
        Some((c, screen)) if c == ctx => screen,
        old => {
            if let Some((_, Some(old))) = old { old.close(); }
            let new = Screen::new(dpy, config, ctx, window, (w, h));
            if let Some(x) = lock(&SURFACES).iter_mut().find(|x| x.egl == s) { x.screen = Some((ctx, new.clone())); }
            new
        }
    };
    if let Some(screen) = screen {
        screen.present(w, h);
        return 1;
    }
    window.post(w as usize, h as usize, read_frame(w, h));
    // Como en Android, presentar va al ritmo de la pantalla.
    pace(&mut last);
    if let Some(x) = lock(&SURFACES).iter_mut().find(|x| x.egl == s) { x.last = last; }
    1
}

/// `glGetString` del controlador para un contexto OpenGL ES 3 (o 2). Se mira
/// en un hilo aparte para no tocar el contexto actual de nadie.
pub(crate) fn gles_string(key: u32) -> Option<String> {
    static ALL: OnceLock<Vec<(u32, String)>> = OnceLock::new();
    ALL.get_or_init(|| std::thread::spawn(|| unsafe {
        let mut out = Vec::new();
        let null = 0usize;
        let dpy = egl_get_display(0);
        if dpy == 0 || egl!(eglInitialize(dpy, null, null) -> u32).unwrap_or(0) == 0 { return out; }
        egl!(eglBindAPI(0x30a0usize) -> u32);
        for version in [3i32, 2] {
            // EGL_RENDERABLE_TYPE: ES3 o ES2.
            let want = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, 0x3040, if version == 3 { 0x40 } else { 4 }, EGL_NONE];
            let (mut config, mut n) = (0usize, 0i32);
            egl!(eglChooseConfig(dpy, want.as_ptr(), &mut config as *mut usize, 1usize, &mut n as *mut i32) -> u32);
            if n < 1 { continue; }
            let attrs = [0x3098, version, EGL_NONE];
            let ctx = egl!(eglCreateContext(dpy, config, null, attrs.as_ptr()) -> usize).unwrap_or(0);
            if ctx == 0 { continue; }
            let s = pbuffer(dpy, config, (1, 1));
            if egl!(eglMakeCurrent(dpy, s, s, ctx) -> u32).unwrap_or(0) != 0 {
                for k in 0x1f00u32..=0x1f03 {
                    let p = gles!(glGetString(k)) as *const c_char;
                    if !p.is_null() { out.push((k, CStr::from_ptr(p).to_string_lossy().into_owned())); }
                }
                egl!(eglMakeCurrent(dpy, null, null, null) -> u32);
            }
            egl!(eglDestroySurface(dpy, s) -> u32);
            egl!(eglDestroyContext(dpy, ctx) -> u32);
            if !out.is_empty() { break; }
        }
        out
    }).join().unwrap_or_default()).iter().find(|(k, _)| *k == key).map(|(_, s)| s.clone())
}

unsafe fn gl_int(k: u32) -> i32 { let mut v = 0i32; gles!(glGetIntegerv(k, &mut v as *mut i32)); v }

/// ¿Es OpenGL ES 3 el contexto en uso? ("OpenGL ES N.…")
unsafe fn es3() -> bool {
    let v = gles!(glGetString(0x1f02)) as *const c_char;
    !v.is_null() && CStr::from_ptr(v).to_bytes().get(10).is_some_and(|c| *c >= b'3')
}

/// `glReadPixels` del búfer por defecto en el búfer `to` (o, si es 0, en la
/// memoria `at`), en BGRA, sin alterar el estado de la app.
unsafe fn read_pixels(w: i32, h: i32, es3: bool, to: u32, at: usize) {
    let target = if es3 { 0x8ca8usize } else { 0x8d40 };
    let fb = gl_int(if es3 { 0x8caa } else { 0x8ca6 });
    let align = gl_int(0x0d05);
    let (pbo, row, skip_r, skip_p) = if es3 { (gl_int(0x88ed), gl_int(0x0d02), gl_int(0x0d03), gl_int(0x0d04)) } else { (0, 0, 0, 0) };
    if fb != 0 { gles!(glBindFramebuffer(target, 0)); }
    // glReadBuffer es de cada framebuffer: el de la ventana puede estar en NONE.
    let from = if es3 { gl_int(0x0c02) } else { 0x0405 };
    if from != 0x0405 { gles!(glReadBuffer(0x0405)); }
    if align != 4 { gles!(glPixelStorei(0x0d05, 4)); }
    if pbo != to as i32 { gles!(glBindBuffer(0x88eb, to)); }
    for (k, v) in [(0x0d02, row), (0x0d03, skip_r), (0x0d04, skip_p)] {
        if v != 0 { gles!(glPixelStorei(k, 0)); }
    }
    gles!(glReadPixels(0, 0, w, h, 0x80e1, 0x1401, at));
    for (k, v) in [(0x0d02, row), (0x0d03, skip_r), (0x0d04, skip_p)] {
        if v != 0 { gles!(glPixelStorei(k, v)); }
    }
    if pbo != to as i32 { gles!(glBindBuffer(0x88eb, pbo)); }
    if align != 4 { gles!(glPixelStorei(0x0d05, align)); }
    if from != 0x0405 { gles!(glReadBuffer(from)); }
    if fb != 0 { gles!(glBindFramebuffer(target, fb)); }
}

/// Lee el fotograma del búfer por defecto, esperando a la GPU.
unsafe fn read_frame(w: i32, h: i32) -> Vec<u32> {
    let mut px = vec![0u32; w as usize * h as usize];
    read_pixels(w, h, es3(), 0, px.as_mut_ptr() as usize);
    flipped(&px, w as usize)
}

extern "C" fn egl_true() -> u32 { 1 }

/// `eglGetProcAddress`: lo nuestro primero.
pub(crate) fn proc_address(name: &str) -> Option<usize> {
    shim(name).or_else(|| {
        let c = CString::new(name).ok()?;
        let p = unsafe { egl!(eglGetProcAddress(c.as_ptr()) -> usize) }?;
        (p != 0).then_some(p)
    })
}
unsafe extern "C" fn egl_proc(name: *const c_char) -> usize {
    proc_address(&CStr::from_ptr(name).to_string_lossy()).unwrap_or(0)
}

// ---- ALooper ----

#[derive(Clone, Copy)]
struct Watch {
    fd: c_int,
    ident: c_int,
    events: c_int,
    callback: Option<unsafe extern "C" fn(c_int, c_int, *mut c_void) -> c_int>,
    data: *mut c_void,
}
unsafe impl Send for Watch {}

pub struct Looper {
    wake: c_int,
    watches: Mutex<Vec<Watch>>,
}

thread_local! {
    static LOOPER: std::cell::Cell<Option<&'static Looper>> = const { std::cell::Cell::new(None) };
}

fn eventfd() -> c_int {
    unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) }
}
fn signal(fd: c_int) {
    let one = 1u64;
    unsafe { libc::write(fd, &one as *const u64 as *const c_void, 8) };
}
fn drain(fd: c_int) -> bool {
    let mut v = 0u64;
    unsafe { libc::read(fd, &mut v as *mut u64 as *mut c_void, 8) == 8 }
}

extern "C" fn looper_prepare(_opts: c_int) -> *const Looper {
    LOOPER.with(|l| {
        if l.get().is_none() { l.set(Some(Box::leak(Box::new(Looper { wake: eventfd(), watches: Mutex::default() })))); }
        l.get().unwrap() as *const Looper
    })
}
extern "C" fn looper_for_thread() -> *const Looper {
    if let Some(l) = LOOPER.get() { return l; }
    // El hilo principal siempre tiene uno: el de Java.
    if unsafe { libc::syscall(libc::SYS_gettid) } as i32 == MAIN_THREAD.load(Ordering::Relaxed) { looper_prepare(0) } else { std::ptr::null() }
}
static MAIN_THREAD: AtomicI32 = AtomicI32::new(0);

/// Looper nativo de este hilo; lo crea si hace falta y nunca se libera.
pub(crate) fn thread_looper() -> usize { looper_prepare(0) as usize }
/// Despierta al hilo de un Looper que dio `thread_looper`.
pub(crate) fn wake_thread_looper(l: usize) { unsafe { looper_wake(l as *const Looper) } }

impl Vm {
    /// Atiende el Looper nativo de este hilo, esperando hasta `wait`.
    /// Devuelve la excepción que dejara su código.
    pub(crate) fn poll_thread_looper(&mut self, wait: Duration) -> Option<u32> {
        let l = LOOPER.get()?;
        if wait.is_zero() && lock(&l.watches).is_empty() { return None; }
        self.with_native(|_| unsafe { poll_once(l, wait.as_millis() as c_int, [std::ptr::null_mut(); 2], std::ptr::null_mut()) }).1
    }
}

extern "C" fn looper_ref(_l: *const Looper) {}
unsafe extern "C" fn looper_wake(l: *const Looper) { signal((*l).wake) }
unsafe extern "C" fn looper_add(l: *const Looper, fd: c_int, ident: c_int, events: c_int, callback: Option<unsafe extern "C" fn(c_int, c_int, *mut c_void) -> c_int>, data: *mut c_void) -> c_int {
    let mut w = lock(&(*l).watches);
    w.retain(|x| x.fd != fd);
    w.push(Watch { fd, ident: if callback.is_some() { -2 } else { ident }, events, callback, data });
    drop(w);
    signal((*l).wake);
    1
}
unsafe extern "C" fn looper_remove(l: *const Looper, fd: c_int) -> c_int {
    let mut w = lock(&(*l).watches);
    let n = w.len();
    w.retain(|x| x.fd != fd);
    (w.len() != n) as c_int
}

const POLL_WAKE: c_int = -1;
const POLL_CALLBACK: c_int = -2;
const POLL_TIMEOUT: c_int = -3;
const POLL_ERROR: c_int = -4;

unsafe fn poll_once(l: &Looper, timeout: c_int, out: [*mut c_int; 2], data: *mut *mut c_void) -> c_int {
    let watches = lock(&l.watches).clone();
    let mut fds = vec![libc::pollfd { fd: l.wake, events: libc::POLLIN, revents: 0 }];
    for w in &watches {
        let mut e = 0;
        if w.events & 1 != 0 { e |= libc::POLLIN; }
        if w.events & 2 != 0 { e |= libc::POLLOUT; }
        fds.push(libc::pollfd { fd: w.fd, events: e, revents: 0 });
    }
    let n = libc::poll(fds.as_mut_ptr(), fds.len() as _, timeout);
    if n < 0 { return if *libc::__errno_location() == libc::EINTR { POLL_WAKE } else { POLL_ERROR }; }
    if n == 0 { return POLL_TIMEOUT; }
    let mut result = if fds[0].revents != 0 && drain(l.wake) { POLL_WAKE } else { POLL_TIMEOUT };
    for (w, p) in watches.iter().zip(&fds[1..]) {
        if p.revents == 0 { continue; }
        let r = p.revents;
        let ev = (r & libc::POLLIN != 0) as c_int | ((r & libc::POLLOUT != 0) as c_int) << 1
            | ((r & libc::POLLERR != 0) as c_int) << 2 | ((r & libc::POLLHUP != 0) as c_int) << 3 | ((r & libc::POLLNVAL != 0) as c_int) << 4;
        match w.callback {
            Some(f) => {
                if f(w.fd, ev, w.data) == 0 { looper_remove(l, w.fd); }
                result = POLL_CALLBACK;
            }
            None => {
                // El resto sigue pendiente para la próxima llamada.
                if !out[0].is_null() { *out[0] = w.fd; }
                if !out[1].is_null() { *out[1] = ev; }
                if !data.is_null() { *data = w.data; }
                return w.ident;
            }
        }
    }
    result
}
unsafe extern "C" fn looper_poll_once(timeout: c_int, fd: *mut c_int, events: *mut c_int, data: *mut *mut c_void) -> c_int {
    let Some(l) = LOOPER.get() else { return POLL_ERROR };
    for p in [fd, events] { if !p.is_null() { *p = 0; } }
    if !data.is_null() { *data = std::ptr::null_mut(); }
    poll_once(l, timeout, [fd, events], data)
}
unsafe extern "C" fn looper_poll_all(timeout: c_int, fd: *mut c_int, events: *mut c_int, data: *mut *mut c_void) -> c_int {
    let end = (timeout >= 0).then(|| Instant::now() + Duration::from_millis(timeout as u64));
    loop {
        let left = end.map_or(-1, |e| e.saturating_duration_since(Instant::now()).as_millis() as c_int);
        let r = looper_poll_once(left, fd, events, data);
        if r != POLL_CALLBACK { return r; }
        if left == 0 { return POLL_TIMEOUT; }
    }
}

// ---- entrada ----

pub struct InputEvent {
    /// 1 tecla, 2 movimiento.
    kind: i32,
    action: i32,
    key: i32,
    x: f32,
    y: f32,
    down: i64,
    time: i64,
}

pub struct InputQueue {
    fd: c_int,
    events: Mutex<VecDeque<Box<InputEvent>>>,
}

impl InputQueue {
    fn send(&self, e: InputEvent) {
        lock(&self.events).push_back(Box::new(e));
        signal(self.fd);
    }
}

unsafe extern "C" fn queue_attach(q: *const InputQueue, l: *const Looper, ident: c_int, cb: Option<unsafe extern "C" fn(c_int, c_int, *mut c_void) -> c_int>, data: *mut c_void) {
    looper_add(l, (*q).fd, ident, 1, cb, data);
}
unsafe extern "C" fn queue_detach(q: *const InputQueue) {
    // Solo puede estar en el looper de este hilo.
    if let Some(l) = LOOPER.get() { looper_remove(l, (*q).fd); }
}
unsafe extern "C" fn queue_has(q: *const InputQueue) -> c_int { !lock(&(*q).events).is_empty() as c_int }
unsafe extern "C" fn queue_get(q: *const InputQueue, out: *mut *mut InputEvent) -> c_int {
    let mut e = lock(&(*q).events);
    match e.pop_front() {
        Some(b) => {
            if e.is_empty() { drain((*q).fd); }
            *out = Box::into_raw(b);
            0
        }
        None => {
            drain((*q).fd);
            -libc::EWOULDBLOCK
        }
    }
}
extern "C" fn queue_pre(_q: *const InputQueue, _e: *const InputEvent) -> c_int { 0 }
unsafe extern "C" fn queue_finish(_q: *const InputQueue, e: *mut InputEvent, _handled: c_int) {
    if !e.is_null() { drop(Box::from_raw(e)); }
}

unsafe extern "C" fn ev_type(e: *const InputEvent) -> i32 { (*e).kind }
unsafe extern "C" fn ev_source(e: *const InputEvent) -> i32 { if (*e).kind == 1 { 0x101 } else { 0x1002 } }
unsafe extern "C" fn ev_action(e: *const InputEvent) -> i32 { (*e).action }
unsafe extern "C" fn ev_key(e: *const InputEvent) -> i32 { (*e).key }
unsafe extern "C" fn ev_zero(_e: *const InputEvent) -> i32 { 0 }
unsafe extern "C" fn ev_one(_e: *const InputEvent) -> usize { 1 }
unsafe extern "C" fn ev_down(e: *const InputEvent) -> i64 { (*e).down }
unsafe extern "C" fn ev_time(e: *const InputEvent) -> i64 { (*e).time }
unsafe extern "C" fn ev_x(e: *const InputEvent) -> f32 { (*e).x }
unsafe extern "C" fn ev_y(e: *const InputEvent) -> f32 { (*e).y }
extern "C" fn ev_f0() -> f32 { 0.0 }
extern "C" fn ev_f1() -> f32 { 1.0 }
unsafe extern "C" fn ev_historical_axis(e: *const InputEvent, axis: i32, pointer: usize, _history: usize) -> f32 {
    ev_axis(e, axis, pointer)
}
unsafe extern "C" fn ev_axis(e: *const InputEvent, axis: i32, _i: usize) -> f32 {
    match axis { 0 => (*e).x, 1 => (*e).y, 2 => 1.0, _ => 0.0 }
}

// ---- AConfiguration ----

#[derive(Default)]
pub struct Configuration {
    sdk: i32,
    density: i32,
    width_dp: i32,
    height_dp: i32,
    language: [u8; 2],
    country: [u8; 2],
}
extern "C" fn conf_new() -> *mut Configuration { Box::into_raw(Box::default()) }
unsafe extern "C" fn conf_delete(c: *mut Configuration) { if !c.is_null() { drop(Box::from_raw(c)); } }
unsafe extern "C" fn conf_from_assets(c: *mut Configuration, _m: usize) {
    let _gil = super::gil::Guard::enter();
    let Some(vm) = vm() else { return };
    let (w, h) = vm.display_size();
    let d = vm.density().max(0.1);
    let lang = vm.language();
    let mut parts = lang.split(['-', '_']);
    let two = |s: Option<&str>, or: [u8; 2]| s.and_then(|s| s.as_bytes().get(..2)).map_or(or, |b| [b[0], b[1]]);
    *c = Configuration {
        sdk: vm.api_profile.sdk_int(),
        density: vm.density_dpi(),
        width_dp: (w as f32 / d) as i32,
        height_dp: (h as f32 / d) as i32,
        language: two(parts.next(), *b"es"),
        country: two(parts.next(), *b"ES"),
    };
}
unsafe extern "C" fn conf_language(c: *const Configuration, out: *mut u8) { std::ptr::copy_nonoverlapping((*c).language.as_ptr(), out, 2) }
unsafe extern "C" fn conf_country(c: *const Configuration, out: *mut u8) { std::ptr::copy_nonoverlapping((*c).country.as_ptr(), out, 2) }
unsafe extern "C" fn conf_sdk(c: *const Configuration) -> i32 { (*c).sdk }
unsafe extern "C" fn conf_density(c: *const Configuration) -> i32 { (*c).density }
unsafe extern "C" fn conf_width(c: *const Configuration) -> i32 { (*c).width_dp }
unsafe extern "C" fn conf_height(c: *const Configuration) -> i32 { (*c).height_dp }
unsafe extern "C" fn conf_smallest(c: *const Configuration) -> i32 { (*c).width_dp.min((*c).height_dp) }
unsafe extern "C" fn conf_orientation(c: *const Configuration) -> i32 { if (*c).width_dp > (*c).height_dp { 2 } else { 1 } }
unsafe extern "C" fn conf_size(c: *const Configuration) -> i32 {
    match conf_smallest(c) { 720.. => 4, 480.. => 3, 320.. => 2, _ => 1 }
}
unsafe extern "C" fn conf_long(c: *const Configuration) -> i32 {
    let (a, b) = ((*c).width_dp.max((*c).height_dp), conf_smallest(c).max(1));
    if a * 3 / 5 >= b - 1 { 2 } else { 1 }
}
extern "C" fn conf_touch() -> i32 { 3 }
extern "C" fn conf_one() -> i32 { 1 }
extern "C" fn conf_zero() -> i32 { 0 }

// ---- NativeActivity ----

const NATIVE_ACTIVITY: &str = "Landroid/app/NativeActivity;";

/// `ANativeActivity` (native_activity.h).
#[repr(C)]
struct Activity {
    callbacks: *mut [usize; 16],
    vm: usize,
    env: usize,
    clazz: usize,
    internal: *const c_char,
    external: *const c_char,
    sdk: i32,
    instance: usize,
    assets: usize,
    obb: *const c_char,
}

/// Orden de `ANativeActivityCallbacks`.
#[derive(Clone, Copy)]
enum Cb { Start = 0, Resume = 1, Pause = 3, Stop = 4, Destroy = 5, Focus = 6, Created = 7, Resized = 8, Destroyed = 10, Queue = 11, QueueGone = 12 }

struct Native {
    handle: u32,
    act: &'static mut Activity,
    guest: bool,
    holder: u32,
    window: Option<&'static Window>,
    queue: &'static InputQueue,
    down: i64,
}
// SAFETY: solo lo usa el hilo de la VM.
unsafe impl Send for Native {}
static ACTIVITIES: Mutex<Vec<Native>> = Mutex::new(Vec::new());

extern "C" fn activity_finish(a: *const Activity) {
    let handle = lock(&ACTIVITIES).iter().find(|n| std::ptr::eq(&*n.act, a)).map(|n| n.handle);
    if let Some(h) = handle { lock(&FINISH).push(h); }
}
static FINISH: Mutex<Vec<u32>> = Mutex::new(Vec::new());
extern "C" fn activity_nop() {}

fn now_ns() -> i64 {
    let mut t: libc::timespec = unsafe { std::mem::zeroed() };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec as i64 * 1_000_000_000 + t.tv_nsec as i64
}

impl Vm {
    pub(crate) fn language(&self) -> String {
        std::env::var("LANG").ok().and_then(|l| l.split('.').next().map(str::to_string)).filter(|l| l.len() >= 2 && l != "C" && l != "POSIX").unwrap_or_else(|| "es_ES".into())
    }

    /// `NativeActivity.onCreate`: carga su librería y llama a su entrada.
    fn native_activity_create(&mut self, act: u32) -> Result<(), String> {
        let package = self.package_name.clone().unwrap_or_default();
        let class = self.object_class(act).unwrap_or("").trim_start_matches('L').trim_end_matches(';').replace('/', ".");
        let meta = |vm: &Vm, key: &str| {
            let all = vm.component_meta.get(&package)?;
            [class.as_str(), ""].iter().find_map(|c| all.iter().find_map(|(k, n, v)| match v {
                crate::MetaValue::Str(s) if k == c && n == key => Some(s.clone()),
                _ => None,
            }))
        };
        let lib = meta(self, "android.app.lib_name").unwrap_or_else(|| "main".into());
        let entry = meta(self, "android.app.func_name").unwrap_or_else(|| "ANativeActivity_onCreate".into());
        if !self.native_load(&lib)? {
            return Err(format!("Unable to find native library {lib}"));
        }
        let file = format!("lib{lib}.so");
        let idx = registry::index_of(&file).ok_or("librería sin registrar")?;
        let f = registry::callable_in(idx, &entry).ok_or_else(|| format!("{file} no exporta {entry}"))?;
        let guest = registry::is_guest(idx);

        // Contenido: una SurfaceView a pantalla completa.
        let e = |e: VmError| format!("{e:?}");
        let sv = self.alloc_object("Landroid/view/SurfaceView;").map_err(e)?;
        self.local_roots.push(sv);
        self.call_instance(sv, "<init>", "(Landroid/content/Context;)V", &[sv, act]).map_err(e)?;
        self.call_instance(act, "setContentView", "(Landroid/view/View;)V", &[act, sv]).map_err(e)?;
        let holder = match self.call_instance(sv, "getHolder", "()Landroid/view/SurfaceHolder;", &[sv]).map_err(e)? {
            Outcome::ReturnObject(h) => h,
            _ => 0,
        };

        let path = |p: String| CString::new(p).unwrap_or_default().into_raw() as *const c_char;
        #[cfg(target_arch = "x86_64")]
        let (env, jvm) = if guest { super::arm::jni_pointers() } else { (jnienv::env_ptr() as usize, jnienv::java_vm_ptr() as usize) };
        #[cfg(not(target_arch = "x86_64"))]
        let (env, jvm) = (jnienv::env_ptr() as usize, jnienv::java_vm_ptr() as usize);
        registry::GLOBALS.lock().unwrap_or_else(|e| e.into_inner()).push(act);
        let assets = super::bionic::asset_manager();
        // La app guarda estos punteros: viven lo que el proceso.
        let a: &'static mut Activity = Box::leak(Box::new(Activity {
            callbacks: Box::leak(Box::new([0; 16])),
            vm: jvm,
            env,
            clazz: act as usize,
            internal: path(format!("/data/data/{package}/files")),
            external: path(format!("/sdcard/Android/data/{package}/files")),
            sdk: self.api_profile.sdk_int(),
            instance: 0,
            assets,
            obb: path(format!("/sdcard/Android/obb/{package}")),
        }));
        let ptr = a as *mut Activity as u64;
        let queue: &'static InputQueue = Box::leak(Box::new(InputQueue { fd: eventfd(), events: Mutex::default() }));
        lock(&ACTIVITIES).push(Native { handle: act, act: a, guest, holder, window: None, queue, down: 0 });
        self.native_plain(f, &[ptr, 0, 0])?;
        self.log_framework(format!("NativeActivity: {file} en marcha"));
        self.native_activity_call(act, Cb::Queue, queue as *const InputQueue as u64);
        Ok(())
    }

    fn native_plain(&mut self, f: usize, args: &[u64]) -> Result<u64, String> {
        let mut a = call::Args::default();
        for v in args { a.int(*v).map_err(|e| e.to_string())?; }
        let (r, pending) = self.with_native(|_| unsafe { call::call_int(f, &a) });
        match pending {
            Some(h) => Err(self.describe_exception(h)),
            None => Ok(r),
        }
    }

    fn native_activity_call(&mut self, handle: u32, cb: Cb, arg: u64) {
        let found = lock(&ACTIVITIES).iter().find(|n| n.handle == handle)
            .map(|n| (unsafe { (*n.act.callbacks)[cb as usize] }, &*n.act as *const Activity as u64, n.guest));
        let Some((f, a, guest)) = found else { return };
        if f == 0 { return; }
        #[cfg(target_arch = "x86_64")]
        let f = if guest { super::arm::callable(f) } else { f };
        let _ = guest;
        if let Err(e) = self.native_plain(f, &[a, arg]) {
            self.log_framework(format!("NativeActivity: {e}"));
        }
    }

    /// Ciclo de vida de una `NativeActivity`, tras el de Java.
    pub(crate) fn native_activity_lifecycle(&mut self, act: u32, method: &str) -> Result<(), VmError> {
        let class = self.object_class(act).unwrap_or("").to_string();
        if !self.class_is(&class, NATIVE_ACTIVITY) { return Ok(()); }
        match method {
            "onCreate" => {
                if let Err(e) = self.native_activity_create(act) {
                    self.log_framework(format!("NativeActivity: {e}"));
                    return Err(VmError::Runtime(format!("NativeActivity: {e}")));
                }
            }
            "onStart" => self.native_activity_call(act, Cb::Start, 0),
            "onResume" => self.native_activity_call(act, Cb::Resume, 0),
            "onPause" => {
                self.native_activity_call(act, Cb::Focus, 0);
                self.native_activity_call(act, Cb::Pause, 0);
            }
            "onStop" => {
                self.native_activity_call(act, Cb::Stop, 0);
                self.native_window_gone(act);
            }
            "onDestroy" => {
                self.native_window_gone(act);
                let q = lock(&ACTIVITIES).iter().find(|n| n.handle == act).map(|n| n.queue as *const InputQueue as u64);
                if let Some(q) = q { self.native_activity_call(act, Cb::QueueGone, q); }
                self.native_activity_call(act, Cb::Destroy, 0);
                lock(&ACTIVITIES).retain(|n| n.handle != act);
                let mut g = registry::GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(k) = g.iter().position(|h| *h == act) { g.remove(k); }
            }
            _ => {}
        }
        Ok(())
    }

    fn native_window_gone(&mut self, act: u32) {
        let w = lock(&ACTIVITIES).iter_mut().find(|n| n.handle == act).and_then(|n| n.window.take());
        if let Some(w) = w {
            self.native_activity_call(act, Cb::Destroyed, w as *const Window as u64);
            w.alive.store(false, Ordering::Relaxed);
        }
    }

    /// El dedo, tal cual, para la `NativeActivity` que esté delante.
    pub(crate) fn native_touch(&mut self, phase: u8, x: i32, y: i32) -> bool {
        let Some(top) = self.activity_stack.last().map(|r| r.handle) else { return false };
        let holder = lock(&ACTIVITIES).iter().find(|n| n.handle == top && n.window.is_some()).map(|n| n.holder);
        let Some(holder) = holder else { return false };
        let view = self.obj_field(holder, HOLDER, "holder:view", "Landroid/view/View;");
        let (vx, vy) = self.find_view_node_mut(view).map_or((0, 0), |n| (n.bounds.0, n.bounds.1));
        if phase == 0 && y < vy { return false; }
        let mut all = lock(&ACTIVITIES);
        let Some(n) = all.iter_mut().find(|n| n.handle == top) else { return false };
        let time = now_ns();
        if phase == 0 { n.down = time; } else if n.down == 0 { return false; }
        n.queue.send(InputEvent { kind: 2, action: [0, 2, 1][phase.min(2) as usize], key: 0, x: (x - vx) as f32, y: (y - vy) as f32, down: n.down, time });
        if phase == 2 { n.down = 0; }
        true
    }

    /// En cada vuelta del hilo principal: ventanas nuevas o con otro tamaño,
    /// el looper nativo y los fotogramas presentados.
    pub(crate) fn ndk_tick(&mut self) -> bool {
        if lock(&WINDOWS).is_empty() && lock(&ACTIVITIES).is_empty() && LOOPER.get().is_none() { return false; }
        for h in std::mem::take(&mut *lock(&FINISH)) {
            let _ = self.call_instance(h, "finish", "()V", &[h]);
        }
        let waiting: Vec<(u32, u32)> = lock(&ACTIVITIES).iter().filter(|n| n.window.is_none()).map(|n| (n.handle, n.holder)).collect();
        let top = self.activity_stack.last().map(|r| r.handle);
        for (act, holder) in waiting {
            if top != Some(act) || !self.surface_ready(holder) { continue; }
            let size = self.surface_size(holder);
            let w = window_for(holder, size);
            if let Some(n) = lock(&ACTIVITIES).iter_mut().find(|n| n.handle == act) { n.window = Some(w); }
            self.native_activity_call(act, Cb::Created, w as *const Window as u64);
            self.native_activity_call(act, Cb::Focus, 1);
        }
        let windows: Vec<&'static Window> = lock(&WINDOWS).iter().copied().filter(|w| w.alive.load(Ordering::Relaxed)).collect();
        for w in &windows {
            if !self.surface_ready(w.holder) { continue; }
            let (nw, nh) = self.surface_size(w.holder);
            let old = (w.width.swap(nw as i32, Ordering::Relaxed), w.height.swap(nh as i32, Ordering::Relaxed));
            if old == (nw as i32, nh as i32) { continue; }
            let act = lock(&ACTIVITIES).iter().find(|n| n.holder == w.holder).map(|n| n.handle);
            if let Some(act) = act {
                self.native_activity_call(act, Cb::Resized, *w as *const Window as u64);
            }
            let cb = self.obj_field(w.holder, HOLDER, "mCallback", "Landroid/view/SurfaceHolder$Callback;");
            if cb != 0 {
                let _ = self.call_instance(cb, "surfaceChanged", "(Landroid/view/SurfaceHolder;III)V", &[cb, w.holder, 1, nw as u32, nh as u32]);
            }
        }
        if let Some(l) = LOOPER.get() {
            if !lock(&l.watches).is_empty() {
                self.with_native(|_| unsafe { poll_once(l, 0, [std::ptr::null_mut(); 2], std::ptr::null_mut()) });
            }
        }
        let mut drawn = false;
        for w in windows {
            let Some(img) = lock(&w.frame).take() else { continue };
            let view = self.obj_field(w.holder, HOLDER, "holder:view", "Landroid/view/View;");
            if let Some(node) = self.find_view_node_mut(view) {
                node.surface_image = Some(img);
                node.dirty_rect = Some((0, 0, node.bounds.2, node.bounds.3));
                drawn = true;
            }
        }
        drawn
    }

    /// ¿Tiene ya su vista un tamaño de verdad?
    pub(crate) fn surface_ready(&mut self, holder: u32) -> bool {
        let view = self.obj_field(holder, HOLDER, "holder:view", "Landroid/view/View;");
        self.find_view_node_mut(view).is_some_and(|n| n.bounds.2 > 0 && n.bounds.3 > 0)
    }

    /// El hilo que lleva la interfaz (su looper es el principal).
    pub(crate) fn ndk_main_thread(&self) {
        if MAIN_THREAD.load(Ordering::Relaxed) == 0 {
            MAIN_THREAD.store(unsafe { libc::syscall(libc::SYS_gettid) } as i32, Ordering::Relaxed);
            #[cfg(target_arch = "x86_64")]
            super::prof::start();
        }
    }
}

// ---- tabla ----

pub(crate) fn shim(name: &str) -> Option<usize> {
    if let Some(f) = super::shared::shim(name) { return Some(f); }
    Some(match name {
        "ANativeWindow_fromSurface" => window_from_surface as usize,
        "ANativeWindow_acquire" | "ANativeWindow_release" => window_ref as usize,
        "ANativeWindow_getWidth" => window_width as usize,
        "ANativeWindow_getHeight" => window_height as usize,
        "ANativeWindow_getFormat" => window_format as usize,
        "ANativeWindow_setBuffersGeometry" => window_geometry as usize,
        "ANativeWindow_setBuffersTransform" | "ANativeWindow_setFrameRate" | "ANativeWindow_setFrameRateWithChangeStrategy"
        | "ANativeWindow_setBuffersDataSpace" | "ANativeWindow_getBuffersDataSpace" => window_ok as usize,
        "ANativeWindow_lock" => window_lock as usize,
        "ANativeWindow_unlockAndPost" => window_unlock as usize,

        "eglGetDisplay" => egl_get_display as usize,
        "eglChooseConfig" => egl_choose_config as usize,
        "eglGetConfigAttrib" => egl_config_attrib as usize,
        "eglCreateWindowSurface" | "eglCreatePlatformWindowSurface" | "eglCreatePlatformWindowSurfaceEXT" => egl_window_surface as usize,
        "eglDestroySurface" => egl_destroy_surface as usize,
        "eglSwapBuffers" => egl_swap_buffers as usize,
        "eglSwapInterval" | "eglPresentationTimeANDROID" => egl_true as usize,
        "eglGetProcAddress" => egl_proc as usize,
        n if n.starts_with("egl") && gl().egl != 0 => return sym(gl().egl, n),
        n if n.starts_with("gl") && n.as_bytes().get(2).is_some_and(u8::is_ascii_uppercase) => return sym(gl().gles, n),

        n if n.starts_with("vk") && n.as_bytes().get(2).is_some_and(u8::is_ascii_uppercase) => return super::vulkan::shim(n),

        "ALooper_prepare" => looper_prepare as usize,
        "ALooper_forThread" => looper_for_thread as usize,
        "ALooper_acquire" | "ALooper_release" => looper_ref as usize,
        "ALooper_wake" => looper_wake as usize,
        "ALooper_addFd" => looper_add as usize,
        "ALooper_removeFd" => looper_remove as usize,
        "ALooper_pollOnce" => looper_poll_once as usize,
        "ALooper_pollAll" => looper_poll_all as usize,

        "AInputQueue_attachLooper" => queue_attach as usize,
        "AInputQueue_detachLooper" => queue_detach as usize,
        "AInputQueue_hasEvents" => queue_has as usize,
        "AInputQueue_getEvent" => queue_get as usize,
        "AInputQueue_preDispatchEvent" => queue_pre as usize,
        "AInputQueue_finishEvent" => queue_finish as usize,
        "AInputEvent_getType" => ev_type as usize,
        "AInputEvent_getSource" => ev_source as usize,
        "AMotionEvent_getAction" | "AKeyEvent_getAction" => ev_action as usize,
        "AKeyEvent_getKeyCode" => ev_key as usize,
        "AInputEvent_getDeviceId" | "AMotionEvent_getFlags" | "AMotionEvent_getMetaState" | "AMotionEvent_getButtonState"
        | "AMotionEvent_getEdgeFlags" | "AMotionEvent_getHistorySize" | "AMotionEvent_getPointerId" | "AKeyEvent_getFlags"
        | "AKeyEvent_getScanCode" | "AKeyEvent_getMetaState" | "AKeyEvent_getRepeatCount" => ev_zero as usize,
        "AMotionEvent_getPointerCount" | "AMotionEvent_getToolType" => ev_one as usize,
        "AMotionEvent_getDownTime" | "AKeyEvent_getDownTime" => ev_down as usize,
        "AMotionEvent_getEventTime" | "AKeyEvent_getEventTime" => ev_time as usize,
        "AMotionEvent_getX" | "AMotionEvent_getRawX" => ev_x as usize,
        "AMotionEvent_getY" | "AMotionEvent_getRawY" => ev_y as usize,
        "AMotionEvent_getXOffset" | "AMotionEvent_getYOffset" | "AMotionEvent_getOrientation" => ev_f0 as usize,
        "AMotionEvent_getXPrecision" | "AMotionEvent_getYPrecision" | "AMotionEvent_getPressure" | "AMotionEvent_getSize"
        | "AMotionEvent_getTouchMajor" | "AMotionEvent_getTouchMinor" | "AMotionEvent_getToolMajor" | "AMotionEvent_getToolMinor" => ev_f1 as usize,
        "AMotionEvent_getAxisValue" => ev_axis as usize,
        // Sin muestras intermedias (getHistorySize = 0): la posición actual.
        "AMotionEvent_getHistoricalAxisValue" => ev_historical_axis as usize,
        "AMotionEvent_getHistoricalX" | "AMotionEvent_getHistoricalRawX" => ev_x as usize,
        "AMotionEvent_getHistoricalY" | "AMotionEvent_getHistoricalRawY" => ev_y as usize,
        "AMotionEvent_getHistoricalEventTime" => ev_time as usize,
        "AMotionEvent_getHistoricalTouchMajor" => ev_f1 as usize,
        "AMotionEvent_getClassification" => ev_zero as usize,

        "AConfiguration_new" => conf_new as usize,
        "AConfiguration_delete" => conf_delete as usize,
        "AConfiguration_fromAssetManager" => conf_from_assets as usize,
        "AConfiguration_getLanguage" => conf_language as usize,
        "AConfiguration_getCountry" => conf_country as usize,
        "AConfiguration_getSdkVersion" => conf_sdk as usize,
        "AConfiguration_getDensity" => conf_density as usize,
        "AConfiguration_getScreenWidthDp" => conf_width as usize,
        "AConfiguration_getScreenHeightDp" => conf_height as usize,
        "AConfiguration_getSmallestScreenWidthDp" => conf_smallest as usize,
        "AConfiguration_getOrientation" => conf_orientation as usize,
        "AConfiguration_getScreenSize" => conf_size as usize,
        "AConfiguration_getScreenLong" => conf_long as usize,
        "AConfiguration_getTouchscreen" => conf_touch as usize,
        "AConfiguration_getKeyboard" | "AConfiguration_getNavigation" | "AConfiguration_getUiModeType" | "AConfiguration_getUiModeNight" | "AConfiguration_getNavHidden" => conf_one as usize,
        "AConfiguration_getMcc" | "AConfiguration_getMnc" | "AConfiguration_getKeysHidden" | "AConfiguration_getLayoutDirection" => conf_zero as usize,

        "ANativeActivity_finish" => activity_finish as usize,
        "ANativeActivity_setWindowFlags" | "ANativeActivity_setWindowFormat" | "ANativeActivity_showSoftInput"
        | "ANativeActivity_hideSoftInput" => activity_nop as usize,
        _ => return None,
    })
}
