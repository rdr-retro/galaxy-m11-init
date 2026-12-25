//! `GLSurfaceView` con OpenGL ES 2/3 de verdad, y las API de EGL para Java
//! (`javax.microedition.khronos.egl.EGL10` y `android.opengl.EGL14`).
//!
//! Como en Android, cada vista tiene su hilo GL, que crea el contexto y llama
//! al `Renderer`. Las apps de OpenGL ES 1 siguen con el motor de `gpu.rs`.
use super::{bionic, ndk};
use crate::*;
use std::time::{Duration, Instant};

const VIEW: &str = "Landroid/opengl/GLSurfaceView;";
const OBJ: &str = "Ljava/lang/Object;";
const GL10: &str = "Ljavax/microedition/khronos/opengles/GL10;";
const EGL10: &str = "Ljavax/microedition/khronos/egl/EGL10;";
const EGL14: &str = "Landroid/opengl/EGL14;";
const HOLDER: &str = "Landroid/view/SurfaceHolder;";
const NONE: i32 = 0x3038;
/// Clases de cada API: pantalla, configuración, contexto y superficie.
const JAVAX: [&str; 4] = ["Ljavax/microedition/khronos/egl/EGLDisplay;", "Ljavax/microedition/khronos/egl/EGLConfig;", "Ljavax/microedition/khronos/egl/EGLContext;", "Ljavax/microedition/khronos/egl/EGLSurface;"];
const DROID: [&str; 4] = ["Landroid/opengl/EGLDisplay;", "Landroid/opengl/EGLConfig;", "Landroid/opengl/EGLContext;", "Landroid/opengl/EGLSurface;"];
const NAMES: [&str; 4] = ["EGL_NO_DISPLAY", "", "EGL_NO_CONTEXT", "EGL_NO_SURFACE"];

/// Función nativa con argumentos enteros (los que sobran no estorban).
fn call(name: &str, a: &[usize]) -> usize {
    let Some(f) = bionic::resolve(name) else { return 0 };
    let g = |i: usize| a.get(i).copied().unwrap_or(0);
    // SAFETY: firmas de EGL/GLES con hasta nueve enteros o punteros.
    unsafe {
        std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize, usize, usize, usize, usize, usize, usize, usize) -> usize>(f)(g(0), g(1), g(2), g(3), g(4), g(5), g(6), g(7), g(8))
    }
}
fn ok(name: &str, a: &[usize]) -> bool { call(name, a) as u32 != 0 }
fn floats(name: &str, a: [f32; 4]) {
    let Some(f) = bionic::resolve(name) else { return };
    unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(f32, f32, f32, f32)>(f)(a[0], a[1], a[2], a[3]) }
}

fn nm(name: &str, sig: &str, access: u32) -> MethodInfo {
    MethodInfo { name: name.into(), access_flags: access, signature: sig.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) }
}

impl Vm {
    pub(crate) fn register_egl(&mut self) {
        let fns = |c: [&str; 4], window: &str, st: bool| -> Vec<MethodInfo> {
            let [d, g, x, s] = c;
            let access = if st { 9 } else { 1 };
            // EGL14 añade a cada vector su desplazamiento.
            let (i, gs) = if st { ("[II".to_string(), format!("[{g}I")) } else { ("[I".to_string(), format!("[{g}")) };
            let mut m = vec![
                nm("eglChooseConfig", &if st { format!("({d}[II[{g}II[II)Z") } else { format!("({d}[I[{g}I[I)Z") }, access),
                nm("eglGetConfigs", &format!("({d}{gs}I{i})Z"), access),
                nm("eglGetConfigAttrib", &format!("({d}{g}I{i})Z"), access),
                nm("eglCreateContext", &format!("({d}{g}{x}{i}){x}"), access),
                nm("eglCreateWindowSurface", &format!("({d}{g}{window}{i}){s}"), access),
                nm("eglCreatePbufferSurface", &format!("({d}{g}{i}){s}"), access),
                nm("eglDestroyContext", &format!("({d}{x})Z"), access),
                nm("eglDestroySurface", &format!("({d}{s})Z"), access),
                nm("eglGetCurrentContext", &format!("(){x}"), access),
                nm("eglGetCurrentDisplay", &format!("(){d}"), access),
                nm("eglGetCurrentSurface", &format!("(I){s}"), access),
                nm("eglGetError", "()I", access),
                nm("eglInitialize", &if st { format!("({d}[II[II)Z") } else { format!("({d}[I)Z") }, access),
                nm("eglMakeCurrent", &format!("({d}{s}{s}{x})Z"), access),
                nm("eglQueryContext", &format!("({d}{x}I{i})Z"), access),
                nm("eglQueryString", &format!("({d}I)Ljava/lang/String;"), access),
                nm("eglQuerySurface", &format!("({d}{s}I{i})Z"), access),
                nm("eglSwapBuffers", &format!("({d}{s})Z"), access),
                nm("eglTerminate", &format!("({d})Z"), access),
                nm("eglWaitGL", "()Z", access),
                nm("eglWaitNative", "(I)Z", access),
            ];
            m.push(if st { nm("eglGetDisplay", &format!("(I){d}"), access) } else { nm("eglGetDisplay", &format!("(Ljava/lang/Object;){d}"), access) });
            if st {
                m.extend([nm("eglSwapInterval", &format!("({d}I)Z"), 9), nm("eglBindAPI", "(I)Z", 9), nm("eglQueryAPI", "()I", 9), nm("eglReleaseThread", "()Z", 9), nm("eglSurfaceAttrib", &format!("({d}{s}II)Z"), 9)]);
            }
            m
        };
        let put = |vm: &mut Vm, desc: &str, sup: &str, methods: Vec<MethodInfo>| {
            vm.classes.insert(desc.into(), ClassInfo { descriptor: desc.into(), superclass: Some(sup.into()), static_fields: vec![], instance_fields: vec![], methods });
        };
        put(self, "Ljavax/microedition/khronos/egl/EGL;", OBJ, vec![]);
        put(self, EGL10, "Ljavax/microedition/khronos/egl/EGL;", fns(JAVAX, OBJ, false));
        put(self, "Ljavax/microedition/khronos/egl/EGL11;", EGL10, vec![]);
        put(self, EGL14, OBJ, fns(DROID, OBJ, true));
        for c in JAVAX.into_iter().chain(DROID) {
            let mut m = vec![nm("equals", "(Ljava/lang/Object;)Z", 1), nm("hashCode", "()I", 1)];
            if c == JAVAX[2] { m.push(nm("getEGL", "()Ljavax/microedition/khronos/egl/EGL;", 9)); }
            if c.starts_with("Landroid/") { m.push(nm("getNativeHandle", "()J", 1)); }
            put(self, c, OBJ, m);
        }
        for (owner, c) in [(EGL10, JAVAX), (EGL14, DROID)] {
            for k in [0, 2, 3] {
                if let Ok(h) = self.alloc_object(c[k]) { self.set_static(owner, NAMES[k], c[k], h); }
            }
        }
        // EGL_DEFAULT_DISPLAY es un objeto en EGL10 y un 0 en EGL14.
        if let Ok(h) = self.alloc_object(OBJ) { self.set_static(EGL10, "EGL_DEFAULT_DISPLAY", OBJ, h); }
        if let Some(c) = self.classes.get_mut(GL10) {
            for (n, s) in [("glColorMask", "(ZZZZ)V"), ("glDepthMask", "(Z)V"), ("glDepthRangef", "(FF)V"), ("glScissor", "(IIII)V"), ("glCullFace", "(I)V"), ("glFrontFace", "(I)V"), ("glActiveTexture", "(I)V"),
                ("glPixelStorei", "(II)V"), ("glStencilFunc", "(III)V"), ("glStencilOp", "(III)V"), ("glStencilMask", "(I)V"), ("glClearStencil", "(I)V"), ("glLineWidth", "(F)V"), ("glPolygonOffset", "(FF)V"),
                ("glReadPixels", "(IIIIIILjava/nio/Buffer;)V"), ("glGetIntegerv", "(I[II)V")] {
                if !c.methods.iter().any(|m| m.name == n && m.signature == s) { c.methods.push(nm(n, s, 1)); }
            }
        }
    }

    fn egl_handle(&self, h: u32) -> usize {
        let Some(c) = self.object_class(h) else { return 0 };
        self.obj_field(h, c, "egl:lo", "I") as usize | (self.obj_field(h, c, "egl:hi", "I") as usize) << 32
    }
    fn egl_object(&mut self, set: [&str; 4], kind: usize, v: usize) -> Result<u32, VmError> {
        if v == 0 {
            if kind == 1 { return Ok(0); }
            let owner = if set == JAVAX { EGL10 } else { EGL14 };
            return Ok(self.statics.get(&(owner.into(), NAMES[kind].into(), set[kind].into())).copied().unwrap_or(0));
        }
        let h = self.alloc_object(set[kind])?;
        self.set_obj_field(h, set[kind], "egl:lo", "I", v as u32);
        self.set_obj_field(h, set[kind], "egl:hi", "I", (v >> 32) as u32);
        Ok(h)
    }
    fn ints(&self, h: u32, from: usize) -> Vec<i32> {
        (from..self.array_len(h).unwrap_or(0)).map(|i| self.array_get_at(h, i).unwrap_or(0) as i32).collect()
    }
    /// Atributos EGL de un vector Java, siempre con su final.
    fn egl_attribs(&self, h: u32, from: usize) -> Vec<i32> {
        let mut v = self.ints(h, from);
        v.extend([NONE, NONE]);
        v
    }
    fn put_int(&mut self, h: u32, i: usize, v: i32) -> Result<(), VmError> {
        if h == 0 { return Ok(()); }
        self.array_set_at(h, i, v as u32 as u64)
    }

    /// Llamadas de `EGL10`, `EGL14` y sus objetos.
    pub(crate) fn egl_java_call(&mut self, declaring: &str, args: &[u32], name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if JAVAX.contains(&declaring) || DROID.contains(&declaring) {
            return Some(match name {
                "getEGL" => self.alloc_object(EGL10).map(Outcome::ReturnObject),
                "getNativeHandle" => Ok(Outcome::ReturnWide(self.egl_handle(a(0)) as i64)),
                "equals" => Ok(Outcome::ReturnInt((self.object_class(a(0)) == self.object_class(a(1)) && self.egl_handle(a(0)) == self.egl_handle(a(1))) as i32)),
                "hashCode" => Ok(Outcome::ReturnInt(self.egl_handle(a(0)) as i32)),
                _ => return None,
            });
        }
        // `GLES20.glGetIntegerv(int, int[], int)`, también en sus herederas.
        if name == "glGetIntegerv" && declaring.starts_with("Landroid/opengl/GLES") {
            let mut v = [0i32; 64];
            call(name, &[a(0) as usize, v.as_mut_ptr() as usize]);
            // Sin contexto (o sin GPU para las apps) no hay respuesta: lo que
            // admite cualquier aparato, porque se usa para medir imágenes.
            if a(0) == 0x0d33 && v[0] == 0 { v[0] = 2048; }
            let n = self.array_len(a(1)).unwrap_or(0).saturating_sub(a(2) as usize).min(64);
            for (i, x) in v[..n].iter().enumerate() { if let Err(e) = self.put_int(a(1), a(2) as usize + i, *x) { return Some(Err(e)); } }
            return Some(Ok(Outcome::ReturnVoid));
        }
        let st = declaring == EGL14;
        if !st && !matches!(declaring, EGL10 | "Ljavax/microedition/khronos/egl/EGL11;") { return None; }
        // Sin el objeto en EGL10, los argumentos quedan igual en las dos.
        Some(self.egl_java(if st { args } else { args.get(1..).unwrap_or(&[]) }, name, st))
    }

    fn egl_java(&mut self, args: &[u32], name: &str, st: bool) -> Result<Outcome, VmError> {
        let set = if st { DROID } else { JAVAX };
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        // Desplazamiento que sigue a cada vector en EGL14.
        let off = |i: usize| if st { a(i) as usize } else { 0 };
        let h = |vm: &Vm, i: usize| vm.egl_handle(a(i));
        let yes = |b: bool| Ok(Outcome::ReturnInt(b as i32));
        match name {
            "eglGetDisplay" => { let d = call(name, &[0]); self.egl_object(set, 0, d).map(Outcome::ReturnObject) }
            "eglInitialize" => {
                let mut v = [0i32; 2];
                let r = ok(name, &[h(self, 0), &mut v[0] as *mut i32 as usize, &mut v[1] as *mut i32 as usize]);
                if st { self.put_int(a(1), off(2), v[0])?; self.put_int(a(3), off(4), v[1])?; }
                else { self.put_int(a(1), 0, v[0])?; self.put_int(a(1), 1, v[1])?; }
                yes(r)
            }
            "eglChooseConfig" | "eglGetConfigs" => {
                let choose = name == "eglChooseConfig";
                // (d, [attr, oa], out, [oo], n, count, [oc])
                let mut i = 1;
                let mut attrs = vec![NONE];
                if choose { attrs = self.egl_attribs(a(1), off(2)); i = if st { 3 } else { 2 }; }
                let (out, oo) = (a(i), off(i + 1));
                i += if st { 2 } else { 1 };
                let (n, count, oc) = (a(i) as usize, a(i + 1), off(i + 2));
                let mut found = vec![0usize; n.max(1)];
                let mut got = 0i32;
                let list = if out == 0 { 0 } else { found.as_mut_ptr() as usize };
                let mut p = vec![h(self, 0)];
                if choose { p.push(attrs.as_ptr() as usize); }
                p.extend([list, n, &mut got as *mut i32 as usize]);
                let r = ok(name, &p);
                if out != 0 {
                    for (k, c) in found.iter().take(got.max(0) as usize).enumerate() {
                        let o = self.egl_object(set, 1, *c)?;
                        self.array_set_at(out, oo + k, o as u64)?;
                    }
                }
                self.put_int(count, oc, got)?;
                yes(r)
            }
            "eglGetConfigAttrib" | "eglQueryContext" | "eglQuerySurface" => {
                let mut v = 0i32;
                let r = ok(name, &[h(self, 0), h(self, 1), a(2) as usize, &mut v as *mut i32 as usize]);
                if r { self.put_int(a(3), off(4), v)?; }
                yes(r)
            }
            "eglCreateContext" => {
                let attrs = self.egl_attribs(a(3), off(4));
                call("eglBindAPI", &[0x30a0]);
                let c = call(name, &[h(self, 0), h(self, 1), h(self, 2), attrs.as_ptr() as usize]);
                self.egl_object(set, 2, c).map(Outcome::ReturnObject)
            }
            "eglCreatePbufferSurface" => {
                let attrs = self.egl_attribs(a(2), off(3));
                let s = call(name, &[h(self, 0), h(self, 1), attrs.as_ptr() as usize]);
                self.egl_object(set, 3, s).map(Outcome::ReturnObject)
            }
            "eglCreateWindowSurface" => {
                let w = self.egl_window(a(2));
                if w == 0 { return Err(VmError::Throw("Ljava/lang/UnsupportedOperationException;".into(), "eglCreateWindowSurface() can only be called with an instance of Surface, SurfaceView, SurfaceTexture or SurfaceHolder at the moment, this will be fixed later.".into())); }
                let s = call(name, &[h(self, 0), h(self, 1), w, 0]);
                self.egl_object(set, 3, s).map(Outcome::ReturnObject)
            }
            "eglMakeCurrent" => yes(ok(name, &[h(self, 0), h(self, 1), h(self, 2), h(self, 3)])),
            "eglSwapBuffers" => { let p = [h(self, 0), h(self, 1)]; yes(self.blocking(|| ok("eglSwapBuffers", &p))) }
            "eglDestroyContext" | "eglDestroySurface" => yes(ok(name, &[h(self, 0), h(self, 1)])),
            // La pantalla EGL es de todo el proceso.
            "eglTerminate" => yes(true),
            "eglGetCurrentContext" => { let c = call(name, &[]); self.egl_object(set, 2, c).map(Outcome::ReturnObject) }
            "eglGetCurrentDisplay" => { let c = call(name, &[]); self.egl_object(set, 0, c).map(Outcome::ReturnObject) }
            "eglGetCurrentSurface" => { let c = call(name, &[a(0) as usize]); self.egl_object(set, 3, c).map(Outcome::ReturnObject) }
            "eglGetError" => Ok(Outcome::ReturnInt(call(name, &[]) as i32)),
            "eglQueryAPI" => Ok(Outcome::ReturnInt(call(name, &[]) as i32)),
            "eglQueryString" => {
                let p = call(name, &[h(self, 0), a(1) as usize]) as *const std::ffi::c_char;
                if p.is_null() { return Ok(Outcome::ReturnObject(0)); }
                let s = unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned();
                Ok(Outcome::ReturnObject(self.alloc_string(&s)))
            }
            "eglBindAPI" | "eglWaitNative" => yes(ok(name, &[a(0) as usize])),
            "eglReleaseThread" | "eglWaitGL" => yes(ok(name, &[])),
            "eglSwapInterval" => yes(true),
            "eglSurfaceAttrib" => yes(ok(name, &[h(self, 0), h(self, 1), a(2) as usize, a(3) as usize])),
            _ => Err(VmError::NoSuchMethod(format!("EGL.{name}"))),
        }
    }

    /// Ventana nativa de un SurfaceHolder, SurfaceView o Surface.
    fn egl_window(&mut self, h: u32) -> usize {
        let class = self.object_class(h).unwrap_or("").to_string();
        let holder = if class == HOLDER { h }
            else if class == "Landroid/view/Surface;" { self.obj_field(h, &class, "surface:holder", HOLDER) }
            else if self.class_is(&class, "Landroid/view/SurfaceView;") { self.gl_holder(h) } else { 0 };
        if holder == 0 { return 0; }
        let size = self.surface_size(holder);
        ndk::window_ptr(holder, size)
    }
    fn gl_holder(&mut self, view: u32) -> u32 {
        match self.surface_view_get_holder(view) { Some(Ok(Outcome::ReturnObject(h))) => h, _ => 0 }
    }

    // ---- GLSurfaceView ----

    fn gl_int(&self, view: u32, f: &str) -> u32 { self.obj_field(view, VIEW, f, "I") }
    fn set_gl_int(&mut self, view: u32, f: &str, v: u32) { self.set_obj_field(view, VIEW, f, "I", v); }
    fn gl_obj(&self, view: u32, f: &str) -> u32 { self.obj_field(view, VIEW, f, OBJ) }
    fn set_gl_obj(&mut self, view: u32, f: &str, v: u32) { self.set_obj_field(view, VIEW, f, OBJ, v); }

    /// ¿Dibuja esta vista con su propio hilo GL?
    pub(crate) fn gl_threaded(&self, view: u32) -> bool { self.gl_int(view, "gl:gpu") != 0 }

    /// Lo que cambia en `GLSurfaceView` con OpenGL ES 2 o posterior.
    pub(crate) fn gl_view_call(&mut self, view: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        const VOID: Option<Result<Outcome, VmError>> = Some(Ok(Outcome::ReturnVoid));
        match name {
            "setEGLContextClientVersion" => self.set_gl_int(view, "gl:version", a(1)),
            "setEGLContextFactory" => self.set_gl_obj(view, "gl:ctxFactory", a(1)),
            "setEGLWindowSurfaceFactory" => self.set_gl_obj(view, "gl:surfFactory", a(1)),
            "setEGLConfigChooser" => match sig {
                "(Z)V" => self.set_gl_int(view, "gl:noDepth", (a(1) == 0) as u32),
                "(IIIIII)V" => {
                    self.set_gl_int(view, "gl:cfg", 1);
                    for i in 0..6 { self.set_gl_int(view, &format!("gl:cfg{i}"), a(i + 1)); }
                }
                _ => self.set_gl_obj(view, "gl:chooser", a(1)),
            },
            "setRenderer" => {
                if self.gl_int(view, "gl:version") < 2 && self.gl_obj(view, "gl:ctxFactory") == 0 { return None; }
                if !self.threads_enabled() || ndk::gles_string(0x1f02).is_none() { return None; }
                if self.gl_threaded(view) { return Some(Err(VmError::IllegalState("setRenderer has already been called for this instance.".into()))); }
                self.set_obj_field(view, VIEW, "gl:renderer", "Landroid/opengl/GLSurfaceView$Renderer;", a(1));
                self.set_gl_int(view, "gl:gpu", 1);
                let r = self.gl_start(view);
                return Some(r.map(|_| Outcome::ReturnVoid));
            }
            "queueEvent" if self.gl_threaded(view) => {
                if a(1) == 0 { return Some(Err(VmError::IllegalArgument("r must not be null".into()))); }
                let list = match self.gl_events(view) { Ok(l) => l, Err(e) => return Some(Err(e)) };
                return Some(self.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, a(1)]).map(|_| Outcome::ReturnVoid));
            }
            "onPause" | "onResume" if self.gl_threaded(view) => {
                let pause = name == "onPause";
                self.set_gl_int(view, "gl:paused", pause as u32);
                // Vuelve cuando el hilo GL ya no dibuja, como en Android.
                if pause && self.current_thread != self.gl_obj(view, "gl:thread") {
                    self.blocking_wait(Some(Instant::now() + Duration::from_secs(2)), |vm| vm.gl_int(view, "gl:busy") == 0);
                }
            }
            _ => return None,
        }
        VOID
    }

    fn gl_events(&mut self, view: u32) -> Result<u32, VmError> {
        let l = self.gl_obj(view, "gl:events");
        if l != 0 { return Ok(l); }
        let l = self.new_list(&[])?;
        self.set_gl_obj(view, "gl:events", l);
        Ok(l)
    }

    fn gl_start(&mut self, view: u32) -> Result<(), VmError> {
        let thread = self.alloc_object("Ljava/lang/Thread;")?;
        self.set_gl_obj(view, "gl:thread", thread);
        self.gl_holder(view);
        self.thread_registry.register(format!("GLThread {thread}"), thread);
        self.spawn_worker(sched::Job::Gl { view, thread }, "gl");
        Ok(())
    }

    /// Cuerpo del hilo GL de una vista.
    pub(crate) fn gl_thread(&mut self, view: u32) {
        if let Err(e) = self.gl_loop(view) {
            let detail = self.describe_vm_error(&e);
            self.log_framework(format!("GLThread: {detail}"));
            eprintln!("ASTEROID: el hilo GL acaba por una excepción: {detail}");
        }
        self.set_gl_int(view, "gl:busy", 0);
        self.gl_release(view);
    }

    fn gl_loop(&mut self, view: u32) -> Result<(), VmError> {
        let renderer = self.obj_field(view, VIEW, "gl:renderer", "Landroid/opengl/GLSurfaceView$Renderer;");
        let mut home = 0;
        let mut size = (0, 0);
        loop {
            let events = self.gl_events(view)?;
            for e in self.iterable_elements(events)? {
                if self.gl_obj(view, "gl:context") == 0 { break; }
                self.call_instance(events, "remove", "(Ljava/lang/Object;)Z", &[events, e])?;
                self.call_instance(e, "run", "()V", &[e])?;
            }
            // La vista acaba con su actividad.
            if home != 0 && !self.activity_stack.iter().any(|r| r.handle == home) { return Ok(()); }
            let bounds = self.find_view_node_mut(view).map(|n| (n.bounds.2, n.bounds.3)).filter(|b| b.0 > 0 && b.1 > 0);
            let Some(_) = bounds.filter(|_| self.gl_int(view, "gl:paused") == 0) else {
                self.set_gl_int(view, "gl:busy", 0);
                self.worker_yield(sched::WState::Sleep(Instant::now() + Duration::from_millis(5)));
                continue;
            };
            if home == 0 { home = self.activity_stack.last().map_or(0, |r| r.handle); }
            self.set_gl_int(view, "gl:busy", 1);
            let holder = self.gl_holder(view);
            let now = self.surface_size(holder);
            let fresh = self.gl_obj(view, "gl:context") == 0;
            if fresh { self.gl_create(view)?; }
            if fresh || now != size { self.gl_surface(view, holder, now)?; }
            let gl = self.gl_obj(view, "gl:gl");
            if fresh {
                let config = self.gl_obj(view, "gl:config");
                self.call_instance(renderer, "onSurfaceCreated", "(Ljavax/microedition/khronos/opengles/GL10;Ljavax/microedition/khronos/egl/EGLConfig;)V", &[renderer, gl, config])?;
            }
            if fresh || now != size {
                size = now;
                self.call_instance(renderer, "onSurfaceChanged", "(Ljavax/microedition/khronos/opengles/GL10;II)V", &[renderer, gl, now.0 as u32, now.1 as u32])?;
            } else {
                let dirty_mode = self.gl_int(view, "gl:renderModeSet") != 0 && self.gl_int(view, "gl:renderMode") == 0;
                if dirty_mode && self.gl_int(view, "gl:requestRender") == 0 {
                    self.set_gl_int(view, "gl:busy", 0);
                    self.worker_yield(sched::WState::Sleep(Instant::now() + Duration::from_millis(2)));
                    continue;
                }
            }
            self.set_gl_int(view, "gl:requestRender", 0);
            self.call_instance(renderer, "onDrawFrame", "(Ljavax/microedition/khronos/opengles/GL10;)V", &[renderer, gl])?;
            let (d, s) = (self.egl_handle(self.gl_obj(view, "gl:display")), self.egl_handle(self.gl_obj(view, "gl:surface")));
            self.blocking(|| ok("eglSwapBuffers", &[d, s]));
        }
    }

    fn egl_fail<T>(what: &str) -> Result<T, VmError> {
        Err(VmError::Runtime(format!("{what} failed: 0x{:x}", call("eglGetError", &[]) as u32)))
    }

    /// Configuración y contexto, con las fábricas de la app si las puso.
    fn gl_create(&mut self, view: u32) -> Result<(), VmError> {
        let egl = self.alloc_object(EGL10)?;
        self.set_gl_obj(view, "gl:egl", egl);
        let d = call("eglGetDisplay", &[0]);
        if d == 0 || !ok("eglInitialize", &[d, 0, 0]) { return Self::egl_fail("eglInitialize"); }
        let display = self.egl_object(JAVAX, 0, d)?;
        self.set_gl_obj(view, "gl:display", display);
        let version = self.gl_int(view, "gl:version").max(2);
        let chooser = self.gl_obj(view, "gl:chooser");
        let config = if chooser != 0 {
            let sig = format!("({EGL10}{}){}", JAVAX[0], JAVAX[1]);
            match self.call_instance(chooser, "chooseConfig", &sig, &[chooser, egl, display])? { Outcome::ReturnObject(c) => c, _ => 0 }
        } else {
            let want = if self.gl_int(view, "gl:cfg") != 0 { std::array::from_fn(|i| self.gl_int(view, &format!("gl:cfg{i}")) as i32) }
                else { [8, 8, 8, 0, if self.gl_int(view, "gl:noDepth") != 0 { 0 } else { 16 }, 0] };
            let c = Self::pick_config(d, want, version);
            self.egl_object(JAVAX, 1, c)?
        };
        if config == 0 { return Err(VmError::IllegalArgument("No config chosen".into())); }
        self.set_gl_obj(view, "gl:config", config);
        let factory = self.gl_obj(view, "gl:ctxFactory");
        call("eglBindAPI", &[0x30a0]);
        let context = if factory != 0 {
            let sig = format!("({EGL10}{}{}){}", JAVAX[0], JAVAX[1], JAVAX[2]);
            match self.call_instance(factory, "createContext", &sig, &[factory, egl, display, config])? { Outcome::ReturnObject(c) => c, _ => 0 }
        } else {
            let attrs = [0x3098, version as i32, NONE];
            let c = call("eglCreateContext", &[d, self.egl_handle(config), 0, attrs.as_ptr() as usize]);
            self.egl_object(JAVAX, 2, c)?
        };
        if self.egl_handle(context) == 0 { return Self::egl_fail("createContext"); }
        self.set_gl_obj(view, "gl:context", context);
        let gl = self.alloc_object(GL10)?;
        self.set_obj_field(gl, GL10, "gl:gpu", "I", 1);
        self.set_gl_obj(view, "gl:gl", gl);
        Ok(())
    }

    /// La primera que cumple y clava los bits de color, como `ComponentSizeChooser`.
    fn pick_config(d: usize, want: [i32; 6], version: u32) -> usize {
        let bit = if version >= 3 { 0x40 } else { 4 };
        let mut attrs = Vec::new();
        for (k, v) in [0x3024, 0x3023, 0x3022, 0x3021, 0x3025, 0x3026].into_iter().zip(want) { attrs.extend([k, v]); }
        attrs.extend([0x3040, bit, NONE]);
        let mut found = [0usize; 128];
        let mut n = 0i32;
        call("eglChooseConfig", &[d, attrs.as_ptr() as usize, found.as_mut_ptr() as usize, found.len(), &mut n as *mut i32 as usize]);
        let list = &found[..n.clamp(0, 128) as usize];
        let get = |c: usize, k: i32| { let mut v = 0i32; call("eglGetConfigAttrib", &[d, c, k as usize, &mut v as *mut i32 as usize]); v };
        list.iter().copied().find(|c| [0x3024, 0x3023, 0x3022, 0x3021].into_iter().zip(want).all(|(k, v)| get(*c, k) == v))
            .or(list.first().copied()).unwrap_or(0)
    }

    fn gl_drop_surface(&mut self, view: u32) {
        let old = self.gl_obj(view, "gl:surface");
        if old == 0 { return; }
        self.set_gl_obj(view, "gl:surface", 0);
        let (egl, display) = (self.gl_obj(view, "gl:egl"), self.gl_obj(view, "gl:display"));
        let d = self.egl_handle(display);
        call("eglMakeCurrent", &[d, 0, 0, 0]);
        let factory = self.gl_obj(view, "gl:surfFactory");
        if factory != 0 {
            let sig = format!("({EGL10}{}{})V", JAVAX[0], JAVAX[3]);
            let _ = self.call_instance(factory, "destroySurface", &sig, &[factory, egl, display, old]);
        } else { call("eglDestroySurface", &[d, self.egl_handle(old)]); }
    }

    fn gl_surface(&mut self, view: u32, holder: u32, size: (usize, usize)) -> Result<(), VmError> {
        self.gl_drop_surface(view);
        let (egl, display, config) = (self.gl_obj(view, "gl:egl"), self.gl_obj(view, "gl:display"), self.gl_obj(view, "gl:config"));
        let d = self.egl_handle(display);
        let window = ndk::window_ptr(holder, size);
        let factory = self.gl_obj(view, "gl:surfFactory");
        let surface = if factory != 0 {
            let sig = format!("({EGL10}{}{}Ljava/lang/Object;){}", JAVAX[0], JAVAX[1], JAVAX[3]);
            match self.call_instance(factory, "createWindowSurface", &sig, &[factory, egl, display, config, holder])? { Outcome::ReturnObject(s) => s, _ => 0 }
        } else {
            let s = call("eglCreateWindowSurface", &[d, self.egl_handle(config), window, 0]);
            self.egl_object(JAVAX, 3, s)?
        };
        let s = self.egl_handle(surface);
        if s == 0 { return Self::egl_fail("createWindowSurface"); }
        self.set_gl_obj(view, "gl:surface", surface);
        let c = self.egl_handle(self.gl_obj(view, "gl:context"));
        if !ok("eglMakeCurrent", &[d, s, s, c]) { return Self::egl_fail("eglMakeCurrent"); }
        Ok(())
    }

    fn gl_release(&mut self, view: u32) {
        self.gl_drop_surface(view);
        let context = self.gl_obj(view, "gl:context");
        if context == 0 { return; }
        self.set_gl_obj(view, "gl:context", 0);
        let (egl, display, factory) = (self.gl_obj(view, "gl:egl"), self.gl_obj(view, "gl:display"), self.gl_obj(view, "gl:ctxFactory"));
        if factory != 0 {
            let sig = format!("({EGL10}{}{})V", JAVAX[0], JAVAX[2]);
            let _ = self.call_instance(factory, "destroyContext", &sig, &[factory, egl, display, context]);
        } else { call("eglDestroyContext", &[self.egl_handle(display), self.egl_handle(context)]); }
    }

    /// `GL10` sobre un contexto ES 2 o posterior: solo lo que comparten.
    pub(crate) fn gl_gpu_call(&mut self, gl: u32, args: &[u32], name: &str) -> Option<Result<Outcome, VmError>> {
        if self.obj_field(gl, GL10, "gl:gpu", "I") == 0 { return None; }
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let f = |i: usize| f32::from_bits(a(i));
        Some(Ok(match name {
            "glGetString" => {
                let p = call(name, &[a(1) as usize]) as *const std::ffi::c_char;
                if p.is_null() { return Some(Ok(Outcome::ReturnObject(0))); }
                let s = unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned();
                Outcome::ReturnObject(self.alloc_string(&s))
            }
            "glGetError" => Outcome::ReturnInt(call(name, &[]) as i32),
            "glClearColor" | "glDepthRangef" | "glClearDepthf" | "glLineWidth" | "glPolygonOffset" => { floats(name, [f(1), f(2), f(3), f(4)]); Outcome::ReturnVoid }
            "glClear" | "glViewport" | "glScissor" | "glEnable" | "glDisable" | "glDepthFunc" | "glDepthMask" | "glColorMask" | "glBlendFunc" | "glCullFace" | "glFrontFace" | "glActiveTexture" | "glBindTexture"
            | "glPixelStorei" | "glStencilFunc" | "glStencilOp" | "glStencilMask" | "glClearStencil" | "glHint" | "glFinish" | "glFlush" | "glTexParameteri" | "glDrawArrays" => {
                call(name, &[a(1) as usize, a(2) as usize, a(3) as usize, a(4) as usize]);
                Outcome::ReturnVoid
            }
            "glGetIntegerv" => {
                let mut v = [0i32; 64];
                call(name, &[a(1) as usize, v.as_mut_ptr() as usize]);
                let (arr, at) = (a(2), a(3) as usize);
                let n = self.array_len(arr).unwrap_or(0).saturating_sub(at).min(64);
                for (i, x) in v[..n].iter().enumerate() { if let Err(e) = self.put_int(arr, at + i, *x) { return Some(Err(e)); } }
                Outcome::ReturnVoid
            }
            "glReadPixels" => {
                let (mut data, pos, limit, le, scale) = match self.bb_take(a(7), 0) { Ok(b) => b, Err(e) => return Some(Err(e)) };
                let need = a(3) as usize * a(4) as usize * 4;
                if data.len() < pos * scale + need { return Some(Err(VmError::IllegalArgument("remaining() < needed".into()))); }
                let at = data[pos * scale..].as_mut_ptr() as usize;
                call(name, &[a(1) as usize, a(2) as usize, a(3) as usize, a(4) as usize, a(5) as usize, a(6) as usize, at]);
                if let Err(e) = self.bb_store(a(7), data, pos, limit, le, scale, 0) { return Some(Err(e)); }
                Outcome::ReturnVoid
            }
            // Funciones fijas de ES 1: en ES 2 no existen.
            _ => Outcome::ReturnVoid,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egl10_creates_a_context_through_java_objects() {
        if ndk::gles_string(0x1f02).is_none() { return; }
        let mut vm = Vm::empty();
        vm.register_egl();
        let get = |r: Result<Outcome, VmError>| match r.unwrap() { Outcome::ReturnObject(h) => h, Outcome::ReturnInt(n) => n as u32, _ => 0 };
        let d = get(vm.egl_java(&[0], "eglGetDisplay", false));
        assert_ne!(vm.egl_handle(d), 0);
        assert_eq!(get(vm.egl_java(&[d, 0], "eglInitialize", false)), 1);
        let c = Vm::pick_config(vm.egl_handle(d), [8, 8, 8, 8, 16, 0], 3);
        assert_ne!(c, 0);
        let config = vm.egl_object(JAVAX, 1, c).unwrap();
        let attrs = vm.alloc_array("[I", 3).unwrap();
        for (i, v) in [0x3098u64, 3, 0x3038].into_iter().enumerate() { vm.array_set_at(attrs, i, v).unwrap(); }
        let ctx = get(vm.egl_java(&[d, config, 0, attrs], "eglCreateContext", false));
        assert_ne!(vm.egl_handle(ctx), 0);
        let none = get(vm.egl_java(&[], "eglGetCurrentContext", false));
        assert_eq!(vm.statics.get(&(EGL10.into(), "EGL_NO_CONTEXT".into(), JAVAX[2].into())).copied(), Some(none));
        assert_eq!(get(vm.egl_java(&[d, ctx], "eglDestroyContext", false)), 1);
    }
}
