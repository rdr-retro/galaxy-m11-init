//! Native code of Android apps, executed for real: the app's own
//! `lib*.so` files (unmodified, from its APK) are loaded by a Rust port
//! of Android's dynamic linker, linked against bionic implemented over
//! the host libc, and talk to the VM through a Rust JNI.
//!
//! The ABI is the device's, as on Android: x86_64 libraries on a PC,
//! arm64-v8a on ARM devices (Galaxy M11). On a PC, arm64-v8a libraries
//! also run: `asteroid-arm` translates their code to x86-64 (see `arm`).
//!
//! Reference implementations: AOSP bionic/linker, libnativehelper and
//! ART runtime/jni (Apache-2.0).

pub(crate) mod bionic;
pub(crate) mod bionic_abi;
mod engine_fix;
pub mod gil;
pub mod call;
#[cfg(target_arch = "x86_64")]
pub(crate) mod arm;
mod jnienv;
#[cfg(target_env = "musl")]
mod musl;
pub(crate) mod linker;
pub(crate) mod ndk;
mod egl_java;
mod waits;
pub(crate) mod vulkan;
mod system_files;
pub(crate) use jnienv::mutf8_encode as mutf8;
mod shared;
#[cfg(target_arch = "x86_64")]
mod prof;

use crate::{Outcome, Vm, VmError};
use std::sync::atomic::Ordering;

/// Android ABI directory name of this host.
#[cfg(target_arch = "x86_64")]
pub const HOST_ABI: &str = "x86_64";
#[cfg(target_arch = "aarch64")]
pub const HOST_ABI: &str = "arm64-v8a";

/// El hilo del sistema que llama. `std::thread::current()` no vale aquí:
/// SDL y otros llaman a DetachCurrentThread desde el destructor de una clave
/// de pthread, cuando Rust ya ha soltado los datos del hilo.
pub(crate) fn thread_id() -> i32 {
    unsafe { libc::syscall(libc::SYS_gettid) as i32 }
}

pub(crate) mod registry {
    use super::linker::Library;
    use crate::Vm;
    use std::collections::HashMap;
    use std::ffi::CString;
    use std::sync::atomic::AtomicPtr;
    use std::sync::Mutex;

    pub struct Loaded {
        pub file: String,
        pub cname: CString,
        pub lib: Library,
        /// App que la cargó.
        pub owner: super::gil::Identity,
    }

    /// Boxed so a library's address stays fixed while others load.
    pub static LIBS: Mutex<Vec<Box<Loaded>>> = Mutex::new(Vec::new());
    /// Libraries whose initializers / JNI_OnLoad are still running, and
    /// the thread loading each. Like bionic's dlopen lock, another
    /// thread asking for one waits until it is fully loaded (its
    /// RegisterNatives done) instead of seeing it half-initialised.
    pub static LOADING: Mutex<Vec<(String, i32)>> = Mutex::new(Vec::new());
    pub static BINDINGS: Mutex<Option<HashMap<(String, String, String), usize>>> = Mutex::new(None);
    pub static GLOBALS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    /// Exception raised through JNI, pending until native code returns
    /// (per thread, as in JNI).
    pub struct Pending;
    thread_local! {
        static PENDING_EXC: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    impl Pending {
        pub fn load(&self, _o: std::sync::atomic::Ordering) -> u32 {
            PENDING_EXC.with(|p| p.get())
        }
        pub fn store(&self, v: u32, _o: std::sync::atomic::Ordering) {
            PENDING_EXC.with(|p| p.set(v))
        }
        pub fn swap(&self, v: u32, _o: std::sync::atomic::Ordering) -> u32 {
            PENDING_EXC.with(|p| p.replace(v))
        }
    }
    pub static PENDING: Pending = Pending;
    /// Local references created by native threads other than the VM's.
    pub static THREAD_LOCALS: Mutex<Vec<(i32, u32)>> = Mutex::new(Vec::new());
    /// The VM whose thread is running native code.
    pub static CURRENT: AtomicPtr<Vm> = AtomicPtr::new(std::ptr::null_mut());

    pub fn bind(class: &str, name: &str, sig: &str, f: usize) {
        let mut g = BINDINGS.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(HashMap::new).insert((class.into(), name.into(), sig.into()), f);
    }

    pub fn unbind_class(class: &str) {
        let mut g = BINDINGS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(m) = g.as_mut() {
            m.retain(|(c, _, _), _| c != class);
        }
    }

    pub fn binding(class: &str, name: &str, sig: &str) -> Option<usize> {
        let g = BINDINGS.lock().unwrap_or_else(|e| e.into_inner());
        g.as_ref()?.get(&(class.to_string(), name.to_string(), sig.to_string())).copied()
    }

    pub fn lookup_global(name: &str) -> Option<usize> {
        let libs = LIBS.lock().unwrap_or_else(|e| e.into_inner());
        libs.iter().find_map(|l| l.lib.lookup(name))
    }

    pub fn lookup_in(idx: usize, name: &str) -> Option<usize> {
        let libs = LIBS.lock().unwrap_or_else(|e| e.into_inner());
        libs.get(idx)?.lib.lookup(name)
    }

    /// Como `lookup_global`, pero algo que la VM puede llamar.
    pub fn callable_global(name: &str) -> Option<usize> {
        let libs = LIBS.lock().unwrap_or_else(|e| e.into_inner());
        libs.iter().find_map(|l| l.lib.lookup(name).map(|f| callable(&l.lib, f)))
    }

    pub fn callable_in(idx: usize, name: &str) -> Option<usize> {
        let libs = LIBS.lock().unwrap_or_else(|e| e.into_inner());
        let l = libs.get(idx)?;
        l.lib.lookup(name).map(|f| callable(&l.lib, f))
    }

    /// ¿Es de otra arquitectura (se ejecuta traducida)?
    pub fn is_guest(idx: usize) -> bool {
        LIBS.lock().unwrap_or_else(|e| e.into_inner()).get(idx).is_some_and(|l| l.lib.guest())
    }

    pub fn callable(lib: &Library, f: usize) -> usize {
        #[cfg(target_arch = "x86_64")]
        if lib.guest() {
            return super::arm::callable(f);
        }
        let _ = lib;
        f
    }

    pub fn index_of(file: &str) -> Option<usize> {
        LIBS.lock().unwrap_or_else(|e| e.into_inner()).iter().position(|l| l.file == file)
    }

    pub fn lib_for_addr(addr: usize) -> Option<(*const std::ffi::c_char, usize)> {
        let libs = LIBS.lock().unwrap_or_else(|e| e.into_inner());
        libs.iter().find(|l| l.lib.contains(addr)).map(|l| (l.cname.as_ptr(), l.lib.base))
    }

    /// App que cargó la biblioteca a la que pertenece `addr`.
    pub fn owner_at(addr: usize) -> Option<super::gil::Identity> {
        let libs = LIBS.lock().unwrap_or_else(|e| e.into_inner());
        libs.iter().find(|l| l.lib.contains(addr)).map(|l| l.owner.clone())
    }

    /// Como `lib_for_addr`, sin esperar: desde el manejador de una señal.
    pub fn lib_for_addr_now(addr: usize) -> Option<(*const std::ffi::c_char, usize)> {
        let libs = LIBS.try_lock().ok()?;
        libs.iter().find(|l| l.lib.contains(addr)).map(|l| (l.cname.as_ptr(), l.lib.base))
    }

    pub fn phdr_list() -> Vec<(*const std::ffi::c_char, usize, usize, u16)> {
        let libs = LIBS.lock().unwrap_or_else(|e| e.into_inner());
        libs.iter().map(|l| (l.cname.as_ptr(), l.lib.load_bias(), l.lib.phdr, l.lib.phnum)).collect()
    }

    /// dlopen() from native code: load through the VM running it.
    pub fn dlopen_hook(name: &str) -> Result<Option<usize>, String> {
        let _gil = super::gil::Guard::enter();
        let file = name.rsplit('/').next().unwrap_or(name).to_string();
        if let Some(i) = index_of(&file) {
            return Ok(Some(i));
        }
        let lib = file.trim_start_matches("lib").trim_end_matches(".so");
        // Sin controlador, como en un móvil sin Vulkan: no está.
        if lib == "vulkan" && !super::vulkan::available() {
            return Err(format!("dlopen failed: library \"{name}\" not found"));
        }
        if crate::jni::SYSTEM_LIBRARIES.contains(&lib) {
            return Ok(None);
        }
        let p = CURRENT.load(std::sync::atomic::Ordering::Acquire);
        if p.is_null() {
            return Err(format!("dlopen {name}: sin VM"));
        }
        // SAFETY: CURRENT is the VM blocked in this native call.
        let vm = unsafe { &mut *p };
        match vm.native_load(name) {
            Ok(true) => Ok(index_of(&file)),
            Ok(false) => Err(format!("dlopen failed: library \"{name}\" not found")),
            Err(e) => Err(e),
        }
    }
}

/// Handles kept alive by native code (global refs, pending exception).
pub(crate) fn gc_roots() -> Vec<u32> {
    let mut v = registry::GLOBALS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    v.extend(registry::THREAD_LOCALS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(_, h)| *h));
    let p = registry::PENDING.load(Ordering::Acquire);
    if p != 0 {
        v.push(p);
    }
    v
}

/// JNI short name mangling ("Java_<class>_<method>").
pub fn mangle(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '/' => out.push('_'),
            '_' => out.push_str("_1"),
            ';' => out.push_str("_2"),
            '[' => out.push_str("_3"),
            c if c.is_ascii_alphanumeric() => out.push(c),
            c => {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    out.push_str(&format!("_0{:04x}", u));
                }
            }
        }
    }
    out
}

/// Symbol names a native method may be exported under.
pub fn jni_symbols(class: &str, name: &str, sig: &str) -> [String; 2] {
    let class = crate::spaces::plain_class(class);
    let cls = class.trim_start_matches('L').trim_end_matches(';');
    let short = format!("Java_{}_{}", mangle(cls), mangle(name));
    let params = sig.trim_start_matches('(').split(')').next().unwrap_or("");
    [short.clone(), format!("{short}__{}", mangle(params))]
}

/// Los hilos nativos no deben encontrar una VM que ya no existe.
impl Drop for Vm {
    fn drop(&mut self) {
        let _ = registry::CURRENT.compare_exchange(self, std::ptr::null_mut(), Ordering::AcqRel, Ordering::Relaxed);
    }
}

impl Vm {
    /// Load an app library and its dependencies with the Rust linker,
    /// then run its initializers and JNI_OnLoad. Ok(false): no library
    /// of this device's ABI was found (the caller falls back).
    pub(crate) fn native_load(&mut self, arg: &str) -> Result<bool, String> {
        let file = if arg.contains('/') || arg.ends_with(".so") {
            arg.rsplit('/').next().unwrap_or(arg).to_string()
        } else {
            format!("lib{arg}.so")
        };
        let me = crate::native::thread_id();
        let loading_elsewhere = |f: &str| {
            registry::LOADING.lock().unwrap_or_else(|e| e.into_inner())
                .iter().any(|(n, t)| n == f && *t != me)
        };
        if loading_elsewhere(&file) {
            // Another thread is running this library's initializers:
            // wait for it without holding the VM (it needs JNI).
            let f = file.clone();
            if self.on_worker() {
                self.blocking(|| {
                    while loading_elsewhere(&f) {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                });
            } else {
                self.ui_wait_for(None, |_| !loading_elsewhere(&f));
            }
        }
        {
            let mut loading = registry::LOADING.lock().unwrap_or_else(|e| e.into_inner());
            if registry::index_of(&file).is_some() {
                return Ok(true);
            }
            if loading.iter().any(|(n, _)| *n == file) {
                // Same thread, re-entrant dlopen from its own init.
                return Ok(true);
            }
            loading.push((file.clone(), me));
        }
        struct Done(String);
        impl Drop for Done {
            fn drop(&mut self) {
                registry::LOADING.lock().unwrap_or_else(|e| e.into_inner()).retain(|(n, _)| *n != self.0);
            }
        }
        let _done = Done(file.clone());
        let short = file.trim_start_matches("lib").trim_end_matches(".so");
        if crate::jni::SYSTEM_LIBRARIES.contains(&short) {
            return Ok(true);
        }
        let bytes = if arg.contains('/') { self.android_file_bytes(arg) } else { None };
        let bytes = bytes.or_else(|| self.android_file_bytes(&file));
        let engine = if bytes.is_none() { self.engine_library(&file) } else { None };
        let stored = format!("lib/arm64-v8a/{file}");
        let Some(bytes) = bytes.as_deref().or_else(|| engine.as_ref()?.stored(&stored)) else { return Ok(false) };
        match linker::Library::machine_of(bytes) {
            Some(m) if linker::runs(m) => {}
            Some(m) => {
                self.log_framework(format!(
                    "JNI: {file} es para otra ABI (e_machine {m}); este sistema ejecuta {HOST_ABI}"
                ));
                return Ok(false);
            }
            None => return Ok(false),
        }
        let mut lib = linker::Library::map(&file, bytes).map_err(|e| e.to_string())?;
        for dep in lib.needed.clone() {
            let dshort = dep.trim_start_matches("lib").trim_end_matches(".so");
            if crate::jni::SYSTEM_LIBRARIES.contains(&dshort) || registry::index_of(&dep).is_some() {
                continue;
            }
            if !self.native_load(&dep)? {
                return Err(format!("dlopen failed: library \"{dep}\" needed by \"{file}\" not found"));
            }
        }
        #[cfg(target_arch = "x86_64")]
        let resolve: fn(&str) -> Option<usize> = if lib.guest() {
            arm::init();
            arm::resolve
        } else {
            bionic::resolve
        };
        #[cfg(not(target_arch = "x86_64"))]
        let resolve = bionic::resolve;
        lib.relocate(&mut |name| resolve(name)).map_err(|e| e.to_string())?;
        let has_onload = lib.lookup("JNI_OnLoad").map(|f| registry::callable(&lib, f));
        let how = if lib.guest() { "arm64-v8a, traducida" } else { HOST_ABI };
        let cname = std::ffi::CString::new(file.clone()).unwrap_or_default();
        let idx = {
            let mut libs = registry::LIBS.lock().unwrap_or_else(|e| e.into_inner());
            libs.push(Box::new(registry::Loaded { file: file.clone(), cname, lib, owner: (self.package_name.clone(), self.api_profile) }));
            libs.len() - 1
        };
        // Initializers run without the registry lock (they may dlopen).
        let lib_ptr = {
            let libs = registry::LIBS.lock().unwrap_or_else(|e| e.into_inner());
            &libs[idx].lib as *const linker::Library
        };
        // SAFETY: boxed entries of LIBS are never removed or moved.
        self.with_native(|_| unsafe { (*lib_ptr).run_init() });
        self.log_framework(format!("JNI: {file} cargada con el enlazador de Rust ({how}, código nativo real)"));
        if let Some(onload) = has_onload {
            let vm_ptr = jnienv::java_vm_ptr() as u64;
            let mut a = call::Args::default();
            a.int(vm_ptr).map_err(|e| e.to_string())?;
            a.int(0).map_err(|e| e.to_string())?;
            let (ver, pending) = self.with_native(|_| unsafe { call::call_int(onload, &a) } as u32 as i32);
            if let Some(h) = pending {
                return Err(format!("JNI_OnLoad de {file} lanzó {}", self.describe_exception(h)));
            }
            if ver < 0 {
                return Err(format!("JNI_OnLoad de {file} falló ({ver})"));
            }
        }
        Ok(true)
    }

    /// Run `f` with this VM as the JNI target; returns its result and
    /// the exception native code left pending, if any.
    fn with_native<R>(&mut self, f: impl FnOnce(&mut Vm) -> R) -> (R, Option<u32>) {
        // The VM stays reachable for native threads after this call.
        registry::CURRENT.store(self as *mut Vm, Ordering::Release);
        let prev_pending = registry::PENDING.swap(0, Ordering::AcqRel);
        let roots = self.local_roots.len();
        let (id, top) = ((self.package_name.clone(), self.api_profile), self.top_activity());
        let outer = gil::set_identity(Some(id.clone()));
        let r = if self.on_worker() {
            // A Java worker thread: native code may block for long (event
            // loops, waits on other native threads), so it runs without
            // the baton, as a blocking call; other Java threads go on.
            let me = self as *mut Vm;
            gil::set_detached(true);
            // SAFETY: while detached, `f` reaches the VM only through JNI,
            // which takes the VM lock.
            let r = self.blocking(|| f(unsafe { &mut *me }));
            gil::set_detached(false);
            let tid = crate::native::thread_id();
            registry::THREAD_LOCALS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(t, _)| *t != tid);
            r
        } else if gil::is_guest() {
            // Un hilo nativo que llamó a Java y vuelve a código nativo: el
            // estado que apartó al entrar tiene que volver a su dueño.
            let me = self.turn_key();
            let vm = self as *mut Vm;
            self.park(me);
            // SAFETY: como arriba.
            let r = f(unsafe { &mut *vm });
            gil::back_in_jni();
            self.unpark(me);
            r
        } else {
            let depth = gil::release_all();
            let r = f(self);
            gil::reacquire(depth);
            // Mientras, otros hilos corrieron como otras apps.
            match self.activity_stack.last().filter(|t| t.handle != top).map(|t| t.package.clone()) {
                Some(p) => { let profile = self.package_profile(&p); self.adopt(Some(p), profile) }
                None => self.adopt(id.0, id.1),
            }
            r
        };
        gil::set_identity(None);
        if outer.is_some() { gil::set_identity(outer); }
        self.local_roots.truncate(roots);
        let pending = registry::PENDING.swap(prev_pending, Ordering::AcqRel);
        (r, (pending != 0).then_some(pending))
    }

    /// Call a `native` method implemented in a loaded library (bound by
    /// RegisterNatives or exported as Java_...). None: not bound.
    pub(crate) fn native_invoke(
        &mut self,
        class: &str,
        name: &str,
        sig: &str,
        is_static: bool,
        args: &[u32],
    ) -> Option<Result<Outcome, VmError>> {
        let f = registry::binding(class, name, sig).or_else(|| {
            let [short, long] = jni_symbols(class, name, sig);
            let f = registry::callable_global(&long).or_else(|| registry::callable_global(&short))?;
            registry::bind(class, name, sig, f);
            Some(f)
        })?;
        Some(self.native_call(f, class, sig, is_static, args))
    }

    fn native_call(&mut self, f: usize, class: &str, sig: &str, is_static: bool, args: &[u32]) -> Result<Outcome, VmError> {
        let (params, ret) = jnienv::sig_types(sig);
        let this = if is_static { self.class_object_for(class)? } else { args.first().copied().unwrap_or(0) };
        let mut a = call::Args::default();
        let err = |e: String| VmError::Runtime(format!("JNI: {e}"));
        a.int(jnienv::env_ptr() as u64).map_err(err)?;
        a.int(this as u64).map_err(err)?;
        let mut i = if is_static { 0 } else { 1 };
        for t in &params {
            let w = |k: usize| args.get(k).copied().unwrap_or(0);
            match t {
                'J' => {
                    a.int(w(i) as u64 | (w(i + 1) as u64) << 32).map_err(err)?;
                    i += 2;
                }
                'D' => {
                    a.f64(f64::from_bits(w(i) as u64 | (w(i + 1) as u64) << 32)).map_err(err)?;
                    i += 2;
                }
                'F' => {
                    a.f32(f32::from_bits(w(i))).map_err(err)?;
                    i += 1;
                }
                'Z' | 'B' | 'C' | 'S' | 'I' => {
                    a.int(w(i) as i32 as i64 as u64).map_err(err)?;
                    i += 1;
                }
                _ => {
                    a.int(w(i) as u64).map_err(err)?;
                    i += 1;
                }
            }
        }
        // Arguments stay reachable while native code runs.
        let live: Vec<u32> = args.iter().copied().filter(|h| *h != 0 && self.object(*h).is_some()).collect();
        self.local_roots.extend(live);
        self.local_roots.push(this);
        let (raw, pending) = self.with_native(|_| unsafe {
            if ret == 'F' || ret == 'D' { call::call_fp(f, &a) } else { call::call_int(f, &a) }
        });
        if let Some(h) = pending {
            return Err(VmError::UncaughtException(h));
        }
        Ok(match ret {
            'V' => Outcome::ReturnVoid,
            'Z' => Outcome::ReturnInt((raw as u8 != 0) as i32),
            'B' => Outcome::ReturnInt(raw as u8 as i8 as i32),
            'C' => Outcome::ReturnInt(raw as u16 as i32),
            'S' => Outcome::ReturnInt(raw as u16 as i16 as i32),
            'I' | 'F' => Outcome::ReturnInt(raw as u32 as i32),
            'J' | 'D' => Outcome::ReturnWide(raw as i64),
            _ => Outcome::ReturnObject(raw as u32),
        })
    }

    /// Publish system properties to native code.
    pub(crate) fn native_properties(&self) {
        *bionic::PATHS.lock().unwrap_or_else(|e| e.into_inner()) = Some(bionic::PathMap {
            data: self.data_root(),
            app_data: self.app_data_root(),
            storage: self.storage_root(),
            apks: self.package_apks.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            cpuinfo: self.arm_cpuinfo_file(),
        });
        if self.api_profile == crate::profile::ApiProfile::Android17 {
            if let Err(e) = system_files::install(&self.data_root().join("system")) { eprintln!("framework: /system/fonts: {e}"); }
        }
        let sdk = self.api_profile.sdk_int().to_string();
        if let Some(pkg) = &self.package_name {
            let mut g = bionic_abi::PROGNAME.lock().unwrap_or_else(|e| e.into_inner());
            if g.is_none() {
                *g = std::ffi::CString::new(pkg.clone()).ok();
            }
        }
        bionic::set_property("ro.build.version.sdk", &sdk);
        bionic::set_property("ro.build.version.release", self.api_profile.release());
        bionic::set_property("ro.product.cpu.abi", self.app_abi);
        bionic::set_property("ro.product.model", "asteroid-rust");
        bionic::set_property("ro.product.manufacturer", "rdr-retro");
        bionic::set_property("ro.product.brand", "asteroid-rust");
        bionic::set_property("ro.hardware", "asteroid");
        bionic::set_property("ro.debuggable", "0");
        bionic::set_property("ro.kernel.qemu", "0");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jni_names() {
        let [s, l] = jni_symbols("Lcom/foo_bar/Baz;", "do_it", "(I[Ljava/lang/String;)V");
        assert_eq!(s, "Java_com_foo_1bar_Baz_do_1it");
        assert_eq!(l, "Java_com_foo_1bar_Baz_do_1it__I_3Ljava_lang_String_2");
    }
}

/// End-to-end: an NDK-built JNI library (crates/vm/tests/native) loaded
/// by the Rust linker, JNI_OnLoad + RegisterNatives, calls both ways.
#[cfg(test)]
mod e2e {
    use crate::object::{ClassInfo, MethodInfo, MethodKind};
    use crate::{Outcome, Vm, VmError};

    fn empty_dex() -> asteroid_dex::DexFile {
        asteroid_dex::DexFile {
            header: asteroid_dex::Header {
                file_size: 0, header_size: 0, endian_tag: 0, string_ids_size: 0, string_ids_off: 0,
                type_ids_size: 0, type_ids_off: 0, proto_ids_size: 0, proto_ids_off: 0, field_ids_size: 0,
                field_ids_off: 0, method_ids_size: 0, method_ids_off: 0, class_defs_size: 0,
                class_defs_off: 0, data_size: 0, data_off: 0,
            },
            strings: Default::default(), types: Default::default(), protos: Default::default(), fields: Default::default(),
            methods: Default::default(), classes: Default::default(), raw: None,
        }
    }

    fn native(name: &str, sig: &str) -> MethodInfo {
        MethodInfo { name: name.into(), signature: sig.into(), access_flags: 0x0109, kind: MethodKind::Abstract }
    }

    fn fixture(abi: &str) -> Option<std::path::PathBuf> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/native").join(abi).join("libnativetest.so");
        p.exists().then_some(p)
    }

    /// Las librerías son globales y se llaman igual: un proceso por ABI.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn arm64_library_runs_translated() {
        if std::env::var_os("ASTEROID_ARM_E2E").is_some() { return; }
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "native::e2e::ndk_library_runs_through_rust_linker_and_jni", "--nocapture"])
            .env("ASTEROID_ARM_E2E", "1").output().unwrap();
        assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn ndk_library_runs_through_rust_linker_and_jni() {
        let abi = if std::env::var_os("ASTEROID_ARM_E2E").is_some() { "arm64-v8a" } else { super::HOST_ABI };
        let Some(lib) = fixture(abi) else { return };
        let mut vm = Vm::new(empty_dex());
        vm.classes.insert("Lasteroid/NativeTest;".into(), ClassInfo {
            descriptor: "Lasteroid/NativeTest;".into(),
            superclass: Some("Ljava/lang/Object;".into()),
            static_fields: Default::default(),
            instance_fields: Default::default(),
            methods: vec![
                native("add", "(II)I"), native("mul", "(II)I"),
                native("hello", "(Ljava/lang/String;)Ljava/lang/String;"),
                native("sum", "([I)I"), native("jlength", "(Ljava/lang/String;)I"),
                native("mix", "(IDJFIIIIDF)D"), native("max3", "(III)I"),
                native("thread", "(I)I"), native("fail", "(Ljava/lang/String;)V"),
            ],
        });
        assert!(vm.native_load(lib.to_str().unwrap()).expect("load"), "cargada");
        let c = "Lasteroid/NativeTest;";
        let call = |vm: &mut Vm, name: &str, sig: &str, args: &[u32]| vm.call_static_sig(c, name, sig, args);
        assert_eq!(call(&mut vm, "add", "(II)I", &[40, 2]).unwrap(), Outcome::ReturnInt(42));
        assert_eq!(call(&mut vm, "mul", "(II)I", &[6, 7]).unwrap(), Outcome::ReturnInt(42), "Java_ export");
        let who = vm.alloc_string("Raúl");
        let Outcome::ReturnObject(s) = call(&mut vm, "hello", "(Ljava/lang/String;)Ljava/lang/String;", &[who]).unwrap() else { panic!() };
        assert_eq!(vm.string_value(s), Some("hola Raúl desde C (42)"));
        let arr = vm.alloc_array("[I", 4).unwrap();
        for i in 0..4 { vm.array_set_at(arr, i, (i + 1) as u64).unwrap(); }
        assert_eq!(call(&mut vm, "sum", "([I)I", &[arr]).unwrap(), Outcome::ReturnInt(10));
        assert_eq!(vm.array_get_at(arr, 3).unwrap(), 8, "copia de vuelta al liberar");
        let txt = vm.alloc_string("cinco");
        assert_eq!(call(&mut vm, "jlength", "(Ljava/lang/String;)I", &[txt]).unwrap(), Outcome::ReturnInt(5));
        assert_eq!(call(&mut vm, "max3", "(III)I", &[3, 9, 4]).unwrap(), Outcome::ReturnInt(9));
        // mix(1, 2.5, 3L, 4.5f, 5, 6, 7, 8, 9.25, 10.5f)
        let d = |v: f64| { let b = v.to_bits(); [b as u32, (b >> 32) as u32] };
        let mut a = vec![1u32];
        a.extend(d(2.5)); a.extend([3, 0]); a.push(4.5f32.to_bits());
        a.extend([5, 6, 7, 8]); a.extend(d(9.25)); a.push(10.5f32.to_bits());
        match call(&mut vm, "mix", "(IDJFIIIIDF)D", &a).unwrap() {
            Outcome::ReturnWide(w) => assert_eq!(f64::from_bits(w as u64), 1.0 + 2.5 + 3.0 + 4.5 + 5.0 + 6.0 + 7.0 + 8.0 + 9.25 + 10.5),
            o => panic!("{o:?}"),
        }
        assert_eq!(call(&mut vm, "thread", "(I)I", &[7]).unwrap(), Outcome::ReturnInt(21));
        let m = vm.alloc_string("de C a Java");
        match call(&mut vm, "fail", "(Ljava/lang/String;)V", &[m]) {
            Err(VmError::UncaughtException(h)) => {
                let d = vm.describe_exception(h);
                assert!(d.contains("IllegalStateException") && d.contains("de C a Java"), "{d}");
            }
            o => panic!("{o:?}"),
        }
    }

    /// El mismo C++ en x86-64 y en ARM64 traducido: mismo resultado.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn translated_code_matches_native() {
        let run = |abi: &str| {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "native::e2e::cputest_child", "--nocapture"])
                .env("ASTEROID_CPUTEST", abi).output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(out.status.success(), "{abi}: {text}{}", String::from_utf8_lossy(&out.stderr));
            if std::env::var_os("ASTEROID_BENCH").is_some() { eprintln!("{text}"); }
            text.split("<<<").nth(1).and_then(|t| t.split(">>>").next()).expect("resultado").to_string()
        };
        assert_eq!(run("arm64-v8a"), run("x86_64"));
    }

    #[test]
    fn cputest_child() {
        let Ok(abi) = std::env::var("ASTEROID_CPUTEST") else { return };
        let lib = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/native").join(abi).join("libcputest.so");
        let mut vm = Vm::new(empty_dex());
        let c = "Lasteroid/CpuTest;";
        vm.classes.insert(c.into(), ClassInfo {
            descriptor: c.into(),
            superclass: Some("Ljava/lang/Object;".into()),
            static_fields: Default::default(),
            instance_fields: Default::default(),
            methods: vec![native("run", "()Ljava/lang/String;"), native("bench", "(I)I")],
        });
        assert!(vm.native_load(lib.to_str().unwrap()).expect("load"));
        let Outcome::ReturnObject(s) = vm.call_static_sig(c, "run", "()Ljava/lang/String;", &[]).unwrap() else { panic!() };
        println!("<<<{}>>>", vm.string_value(s).unwrap());
        for k in 0..3 {
            let t = std::time::Instant::now();
            let r = vm.call_static_sig(c, "bench", "(I)I", &[k]).unwrap();
            println!("bench {k}: {r:?} {:?}", t.elapsed());
        }
    }
}
