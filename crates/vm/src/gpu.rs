//! Ubuntu GL10 subset. EGL offscreen surface, desktop compatibility OpenGL.
//! Resolve both libraries lazily so 2D applications need neither one.
#![allow(non_snake_case)]
use super::{gui::GuiImage, ObjectKind, Outcome, Vm};
use libloading::Library;
use std::{
    ffi::{c_void, CStr},
    ptr::null_mut,
    sync::OnceLock,
};
type Handle = *mut c_void;
const END: i32 = 0x3038;
const INVALID_OPERATION: u32 = 0x502;

macro_rules! api {
    ($($name:ident($($arg:ty),*) $(-> $ret:ty)?;)+) => {
        struct Api {
            _egl: Library, _gl: Library,
            $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)+
        }
        impl Api {
            unsafe fn load() -> Result<Self, libloading::Error> {
                let egl = Library::new("libEGL.so.1")?;
                let gl = Library::new("libGL.so.1")?;
                Ok(Self {
                    $($name: {
                        let name = stringify!($name);
                        let lib = if name.starts_with("egl") { &egl } else { &gl };
                        *lib.get(name.as_bytes())?
                    },)+
                    _egl: egl, _gl: gl,
                })
            }
        }
    };
}
api! {
    eglGetPlatformDisplay(u32,Handle,*const isize) -> Handle;
    eglInitialize(Handle,*mut i32,*mut i32) -> u32;
    eglBindAPI(u32) -> u32;
    eglChooseConfig(Handle,*const i32,*mut Handle,i32,*mut i32) -> u32;
    eglCreatePbufferSurface(Handle,Handle,*const i32) -> Handle;
    eglCreateContext(Handle,Handle,Handle,*const i32) -> Handle;
    eglMakeCurrent(Handle,Handle,Handle,Handle) -> u32;
    eglGetCurrentContext() -> Handle;
    eglDestroySurface(Handle,Handle) -> u32;
    eglDestroyContext(Handle,Handle) -> u32;
    glGetString(u32) -> *const i8;
    glGetError() -> u32;
    glViewport(i32,i32,i32,i32);
    glClearColor(f32,f32,f32,f32);
    glClearDepth(f64);
    glClear(u32);
    glEnable(u32);
    glDisable(u32);
    glDepthFunc(u32);
    glBlendFunc(u32,u32);
    glShadeModel(u32);
    glMatrixMode(u32);
    glLoadIdentity();
    glPushMatrix();
    glPopMatrix();
    glFrustum(f64,f64,f64,f64,f64,f64);
    glOrtho(f64,f64,f64,f64,f64,f64);
    glTranslatef(f32,f32,f32);
    glRotatef(f32,f32,f32,f32);
    glScalef(f32,f32,f32);
    glColor4f(f32,f32,f32,f32);
    glEnableClientState(u32);
    glDisableClientState(u32);
    glVertexPointer(i32,u32,i32,*const c_void);
    glDrawArrays(u32,i32,i32);
    glReadPixels(i32,i32,i32,i32,u32,u32,Handle);
    glFinish();
    glFlush();
}

pub(crate) struct Surface {
    api: &'static Api,
    display: Handle,
    surface: Handle,
    context: Handle,
    pub size: (usize, usize),
    pub renderer: String,
    enabled: bool,
    vertex: Option<(u32, usize, usize, usize)>,
    error: u32,
}

// SAFETY: handles are owned exclusively by Surface. Every entry point
// releases its thread-local EGL binding before the VM can move threads.
unsafe impl Send for Surface {}

struct Binding(&'static Api, Handle);
impl Drop for Binding {
    fn drop(&mut self) {
        unsafe {
            (self.0.eglMakeCurrent)(self.1, null_mut(), null_mut(), null_mut());
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.context.is_null() {
                if (self.api.eglGetCurrentContext)() == self.context {
                    (self.api.eglMakeCurrent)(self.display, null_mut(), null_mut(), null_mut());
                }
                (self.api.eglDestroyContext)(self.display, self.context);
            }
            if !self.surface.is_null() {
                (self.api.eglDestroySurface)(self.display, self.surface);
            }
        }
    }
}

impl Surface {
    pub fn new(w: usize, h: usize) -> Result<Self, String> {
        if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 8_388_608 {
            return Err("tamaño fuera de límites".into());
        }
        static API: OnceLock<Result<Api, String>> = OnceLock::new();
        let a = API
            .get_or_init(|| unsafe { Api::load().map_err(|e| e.to_string()) })
            .as_ref()
            .map_err(Clone::clone)?;
        unsafe {
            // EGL_PLATFORM_SURFACELESS_MESA, shared process display.
            let d = (a.eglGetPlatformDisplay)(0x31dd, null_mut(), null_mut());
            if d.is_null()
                || (a.eglInitialize)(d, null_mut(), null_mut()) == 0
                || (a.eglBindAPI)(0x30a2) == 0
            {
                return Err("EGL sin OpenGL de escritorio".into());
            }
            // Pbuffer, OpenGL, depth >=16 and RGBA8.
            let attrs = [
                0x3033, 1, 0x3040, 8, 0x3025, 16, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, END,
            ];
            let mut cfg = null_mut();
            let mut n = 0;
            if (a.eglChooseConfig)(d, attrs.as_ptr(), &mut cfg, 1, &mut n) == 0 || n != 1 {
                return Err("EGL sin configuración RGBA con profundidad".into());
            }
            let dims = [0x3057, w as i32, 0x3056, h as i32, END];
            let mut s = Self {
                api: a,
                display: d,
                surface: (a.eglCreatePbufferSurface)(d, cfg, dims.as_ptr()),
                context: (a.eglCreateContext)(d, cfg, null_mut(), null_mut()),
                size: (w, h),
                renderer: String::new(),
                enabled: false,
                vertex: None,
                error: 0,
            };
            if s.surface.is_null() || s.context.is_null() {
                return Err("no se pudo activar el contexto EGL".into());
            }
            let _current = s.bind().ok_or("eglMakeCurrent falló")?;
            let name = (a.glGetString)(0x1f01);
            if name.is_null() {
                return Err("GL_RENDERER ausente".into());
            }
            s.renderer = CStr::from_ptr(name).to_string_lossy().into_owned();
            (a.glClearColor)(0., 0., 0., 1.);
            (a.glClear)(0x4100);
            Ok(s)
        }
    }
    fn bind(&self) -> Option<Binding> {
        unsafe {
            if (self.api.eglBindAPI)(0x30a2) == 0 || !(self.api.eglGetCurrentContext)().is_null() {
                return None;
            }
            ((self.api.eglMakeCurrent)(self.display, self.surface, self.surface, self.context) != 0)
                .then(|| Binding(self.api, self.display))
        }
    }
    pub fn read(&self, img: &mut GuiImage) -> Result<(), String> {
        let (w, h) = self.size;
        if (img.width, img.height) != self.size || img.pixels.len() != w * h {
            return Err("superficie GL incompatible".into());
        }
        let _current = self.bind().ok_or("eglMakeCurrent falló")?;
        // BGRA maps directly to ARGB u32 on little endian x86_64.
        unsafe {
            (self.api.glReadPixels)(
                0,
                0,
                w as i32,
                h as i32,
                0x80e1,
                0x1401,
                img.pixels.as_mut_ptr().cast(),
            );
        }
        for y in 0..h / 2 {
            let (top, bottom) = img.pixels.split_at_mut((h - 1 - y) * w);
            top[y * w..(y + 1) * w].swap_with_slice(&mut bottom[..w]);
        }
        Ok(())
    }
    fn fail(&mut self, code: u32) -> Outcome {
        if self.error == 0 {
            self.error = code;
        }
        Outcome::ReturnVoid
    }
    pub fn vertex_handle(&self) -> u32 {
        self.vertex.map_or(0, |v| v.0)
    }
    pub fn call(&mut self, vm: &Vm, name: &str, args: &[u32]) -> Outcome {
        let a = self.api;
        let u = |i: usize| args.get(i).copied().unwrap_or(0);
        let f = |i| f32::from_bits(u(i));
        let d = |i| f(i) as f64;
        let Some(_current) = self.bind() else {
            if name == "glGetError" {
                return Outcome::ReturnInt(INVALID_OPERATION as i32);
            }
            return self.fail(INVALID_OPERATION);
        };
        unsafe {
            match name {
                "glGetError" => {
                    return Outcome::ReturnInt(if self.error != 0 {
                        std::mem::take(&mut self.error)
                    } else {
                        (a.glGetError)()
                    } as i32)
                }
                "glViewport" => (a.glViewport)(u(1) as i32, u(2) as i32, u(3) as i32, u(4) as i32),
                "glClearColor" => (a.glClearColor)(f(1), f(2), f(3), f(4)),
                "glClearDepthf" => (a.glClearDepth)(d(1)),
                "glClear" => (a.glClear)(u(1)),
                "glEnable" | "glDisable" if !matches!(u(1), 0x0b71 | 0x0be2 | 0x0b44 | 0x0bd0) => {
                    return self.fail(0x500)
                }
                "glEnable" => (a.glEnable)(u(1)),
                "glDisable" => (a.glDisable)(u(1)),
                "glDepthFunc" => (a.glDepthFunc)(u(1)),
                "glBlendFunc" => (a.glBlendFunc)(u(1), u(2)),
                "glShadeModel" => (a.glShadeModel)(u(1)),
                "glMatrixMode" => (a.glMatrixMode)(u(1)),
                "glLoadIdentity" => (a.glLoadIdentity)(),
                "glPushMatrix" => (a.glPushMatrix)(),
                "glPopMatrix" => (a.glPopMatrix)(),
                "glFrustumf" => (a.glFrustum)(d(1), d(2), d(3), d(4), d(5), d(6)),
                "glOrthof" => (a.glOrtho)(d(1), d(2), d(3), d(4), d(5), d(6)),
                "glTranslatef" => (a.glTranslatef)(f(1), f(2), f(3)),
                "glRotatef" => (a.glRotatef)(f(1), f(2), f(3), f(4)),
                "glScalef" => (a.glScalef)(f(1), f(2), f(3)),
                "glColor4f" => (a.glColor4f)(f(1), f(2), f(3), f(4)),
                "glFlush" => (a.glFlush)(),
                "glFinish" => (a.glFinish)(),
                "glEnableClientState" | "glDisableClientState" if u(1) == 0x8074 => {
                    self.enabled = name == "glEnableClientState"
                }
                "glVertexPointer" => {
                    let (size, stride) = (u(1) as usize, u(3) as usize);
                    if u(2) != 0x1406 {
                        return self.fail(0x500);
                    }
                    if !(2..=4).contains(&size) || stride > i32::MAX as usize {
                        return self.fail(0x501);
                    }
                    let Some(ObjectKind::RustByteBuffer { pos, scale, .. }) =
                        vm.object(u(4)).map(|o| &o.kind)
                    else {
                        return self.fail(INVALID_OPERATION);
                    };
                    self.vertex = Some((
                        u(4),
                        size,
                        if stride == 0 { size * 4 } else { stride },
                        pos.saturating_mul(*scale),
                    ));
                }
                "glDrawArrays" => {
                    let (mode, first, count) = (u(1), u(2) as usize, u(3) as usize);
                    if mode > 6 {
                        return self.fail(0x500);
                    }
                    if first > i32::MAX as usize || count > 1_000_000 {
                        return self.fail(0x501);
                    }
                    if count == 0 {
                        return Outcome::ReturnVoid;
                    }
                    let Some((handle, size, stride, offset)) = self.vertex.filter(|_| self.enabled)
                    else {
                        return self.fail(INVALID_OPERATION);
                    };
                    let Some(ObjectKind::RustByteBuffer {
                        data, limit, scale, ..
                    }) = vm.object(handle).map(|o| &o.kind)
                    else {
                        return self.fail(INVALID_OPERATION);
                    };
                    let end = offset
                        .saturating_add((first + count - 1) * stride)
                        .saturating_add(size * 4);
                    if end > data.len().min(limit.saturating_mul(*scale)) {
                        return self.fail(INVALID_OPERATION);
                    }
                    // Only enable this validated array for the synchronous draw.
                    // No Java-provided pointer ever reaches the driver.
                    (a.glEnableClientState)(0x8074);
                    (a.glVertexPointer)(
                        size as i32,
                        0x1406,
                        stride as i32,
                        data.as_ptr().add(offset + first * stride).cast(),
                    );
                    (a.glDrawArrays)(mode, 0, count as i32);
                    (a.glDisableClientState)(0x8074);
                    (a.glVertexPointer)(4, 0x1406, 0, null_mut());
                }
                _ => return self.fail(INVALID_OPERATION),
            }
        }
        Outcome::ReturnVoid
    }
}
