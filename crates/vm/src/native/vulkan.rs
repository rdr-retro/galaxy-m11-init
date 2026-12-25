//! Vulkan para las apps: va directo al controlador del sistema, salvo lo que
//! en Android es distinto. La superficie es un `ANativeWindow` y la cadena de
//! imágenes (swapchain) es de aquí: imágenes normales que, al presentar, se
//! copian a la vista de la app, como hace EGL en `ndk`.
#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

use super::ndk::{self, Window};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::{null, null_mut};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

type Ptr = *const c_void;
type Res = i32;
const SUCCESS: Res = 0;
const NOT_READY: Res = 1;
const TIMEOUT: Res = 2;
const INCOMPLETE: Res = 5;
const NO_MEMORY: Res = -2;
const INIT_FAILED: Res = -3;
const DEVICE_LOST: Res = -4;
const NO_EXTENSION: Res = -7;
const SURFACE_LOST: Res = -1_000_000_000;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

// ---- controlador ----

fn lib() -> usize {
    static LIB: OnceLock<usize> = OnceLock::new();
    *LIB.get_or_init(|| {
        #[cfg(target_env = "gnu")]
        unsafe {
            // Los móviles leen texturas ETC2 y ASTC; donde el hardware no
            // las tiene, Mesa las descomprime si se le pide.
            libc::setenv(c"vk_require_etc2".as_ptr(), c"true".as_ptr(), 0);
            libc::setenv(c"vk_require_astc".as_ptr(), c"true".as_ptr(), 0);
            libc::dlopen(c"libvulkan.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) as usize
        }
        #[cfg(not(target_env = "gnu"))]
        0
    })
}

pub(crate) fn available() -> bool { lib() != 0 }

fn sym(name: &str) -> Option<usize> {
    if lib() == 0 { return None; }
    let c = CString::new(name).ok()?;
    let p = unsafe { libc::dlsym(lib() as *mut c_void, c.as_ptr()) } as usize;
    (p != 0).then_some(p)
}

/// Llama a la función `$f` (dirección) con argumentos de esos tipos.
macro_rules! call {
    ($f:expr, ($($a:expr => $t:ty),*) -> $r:ty) => {
        std::mem::transmute::<usize, unsafe extern "C" fn($($t),*) -> $r>($f)($($a),*)
    };
}

/// Función que el cargador exporta (Vulkan 1.0 y 1.1).
macro_rules! core {
    ($name:ident) => {{
        static F: OnceLock<usize> = OnceLock::new();
        *F.get_or_init(|| sym(stringify!($name)).unwrap_or(0))
    }};
}

// ---- extensiones ----

const SURFACE: &str = "VK_KHR_surface";
const ANDROID_SURFACE: &str = "VK_KHR_android_surface";
const CAPS2: &str = "VK_KHR_get_surface_capabilities2";
const SWAPCHAIN: &str = "VK_KHR_swapchain";

/// Las que atiende este módulo: el controlador no se entera.
fn ours(name: &str) -> bool { matches!(name, SURFACE | ANDROID_SURFACE | CAPS2 | SWAPCHAIN) }

/// Las del controlador que una app de Android no debe ver: otras ventanas,
/// variantes de presentación que no se hacen aquí y avisos de depuración
/// (llaman a funciones de la app guardadas en estructuras).
fn hidden(name: &str) -> bool {
    ["_surface", "_display", "swapchain", "present_id", "present_wait", "present_mode", "full_screen", "debug_utils", "debug_report",
     "device_memory_report", "display_timing", "surface_", "drm", "frame_boundary", "hdr_metadata", "validation", "layer_settings", "tooling_info"]
        .iter().any(|w| name.contains(w))
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Extension {
    name: [u8; 256],
    version: u32,
}

impl Extension {
    fn new(name: &str, version: u32) -> Extension {
        let mut e = Extension { name: [0; 256], version };
        e.name[..name.len()].copy_from_slice(name.as_bytes());
        e
    }
    fn as_str(&self) -> &str {
        let n = self.name.iter().position(|b| *b == 0).unwrap_or(256);
        std::str::from_utf8(&self.name[..n]).unwrap_or("")
    }
}

/// Listas de Vulkan: con `out` nulo se pide el número; si no caben,
/// VK_INCOMPLETE.
unsafe fn give<T: Copy>(all: &[T], count: *mut u32, out: *mut T) -> Res {
    if out.is_null() {
        *count = all.len() as u32;
        return SUCCESS;
    }
    let n = all.len().min(*count as usize);
    std::ptr::copy_nonoverlapping(all.as_ptr(), out, n);
    *count = n as u32;
    if n < all.len() { INCOMPLETE } else { SUCCESS }
}

/// Pide una lista al controlador, entera.
unsafe fn take<T: Copy>(f: impl Fn(*mut u32, *mut T) -> Res) -> Vec<T> {
    let mut n = 0u32;
    if f(&mut n, null_mut()) < 0 { return Vec::new(); }
    let mut v: Vec<T> = Vec::with_capacity(n as usize);
    if f(&mut n, v.as_mut_ptr()) < 0 { return Vec::new(); }
    v.set_len(n as usize);
    v
}

unsafe fn instance_extensions() -> Vec<Extension> {
    let f = core!(vkEnumerateInstanceExtensionProperties);
    let mut v = take(|n, p: *mut Extension| call!(f, (null() => Ptr, n => *mut u32, p => *mut Extension) -> Res));
    v.retain(|e| !hidden(e.as_str()) && !ours(e.as_str()));
    v.extend([Extension::new(SURFACE, 25), Extension::new(ANDROID_SURFACE, 6), Extension::new(CAPS2, 1)]);
    v
}

unsafe fn device_extensions(pd: usize) -> Vec<Extension> {
    let f = core!(vkEnumerateDeviceExtensionProperties);
    let mut v = take(|n, p: *mut Extension| call!(f, (pd => usize, null() => Ptr, n => *mut u32, p => *mut Extension) -> Res));
    v.retain(|e| !hidden(e.as_str()) && !ours(e.as_str()));
    v.push(Extension::new(SWAPCHAIN, 70));
    v
}

unsafe extern "C" fn enumerate_instance_extensions(layer: *const c_char, count: *mut u32, out: *mut Extension) -> Res {
    if !layer.is_null() { *count = 0; return SUCCESS; }
    give(&instance_extensions(), count, out)
}
unsafe extern "C" fn enumerate_device_extensions(pd: usize, layer: *const c_char, count: *mut u32, out: *mut Extension) -> Res {
    if !layer.is_null() { *count = 0; return SUCCESS; }
    give(&device_extensions(pd), count, out)
}
unsafe extern "C" fn no_instance_layers(count: *mut u32, _out: Ptr) -> Res { *count = 0; SUCCESS }
unsafe extern "C" fn no_device_layers(_pd: usize, count: *mut u32, _out: Ptr) -> Res { *count = 0; SUCCESS }

/// Las que hay que pasar al controlador, o None si la app pide una que no
/// se anuncia.
unsafe fn requested(names: *const *const c_char, n: u32, known: &[Extension]) -> Option<Vec<*const c_char>> {
    let mut v = Vec::new();
    for k in 0..n as usize {
        let p = *names.add(k);
        let name = CStr::from_ptr(p).to_str().unwrap_or("");
        if !known.iter().any(|e| e.as_str() == name) {
            println!("framework: Vulkan: extensión no disponible {name}");
            return None;
        }
        if !ours(name) { v.push(p); }
    }
    Some(v)
}

// ---- instancia y dispositivo ----

#[repr(C)]
#[derive(Clone, Copy)]
struct InstanceInfo {
    s_type: u32,
    next: Ptr,
    flags: u32,
    app: Ptr,
    layers: u32,
    layer_names: Ptr,
    extensions: u32,
    extension_names: *const *const c_char,
}

unsafe extern "C" fn create_instance(info: *const InstanceInfo, _alloc: Ptr, out: *mut usize) -> Res {
    let Some(ext) = requested((*info).extension_names, (*info).extensions, &instance_extensions()) else { return NO_EXTENSION };
    let i = InstanceInfo { layers: 0, layer_names: null(), extensions: ext.len() as u32, extension_names: ext.as_ptr(), ..*info };
    call!(core!(vkCreateInstance), (&i => *const InstanceInfo, null() => Ptr, out => *mut usize) -> Res)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DeviceInfo {
    s_type: u32,
    next: Ptr,
    flags: u32,
    queues: u32,
    queue_infos: *const QueueInfo,
    layers: u32,
    layer_names: Ptr,
    extensions: u32,
    extension_names: *const *const c_char,
    features: Ptr,
}

#[repr(C)]
struct QueueInfo {
    s_type: u32,
    next: Ptr,
    flags: u32,
    family: u32,
    count: u32,
    priorities: Ptr,
}

/// Funciones del controlador para un dispositivo.
macro_rules! device_fns {
    ($($field:ident = $name:literal),* $(,)?) => {
        #[allow(non_snake_case)]
        struct Fns { $($field: usize),* }
        impl Fns {
            unsafe fn load(dev: usize) -> Option<Fns> {
                let f = core!(vkGetDeviceProcAddr);
                Some(Fns { $($field: {
                    let p = call!(f, (dev => usize, $name.as_ptr() => *const c_char) -> usize);
                    if p == 0 { return None; }
                    p
                }),* })
            }
        }
    };
}
device_fns! {
    get_queue = c"vkGetDeviceQueue", submit = c"vkQueueSubmit",
    create_image = c"vkCreateImage", destroy_image = c"vkDestroyImage", image_memory = c"vkGetImageMemoryRequirements", bind_image = c"vkBindImageMemory",
    create_buffer = c"vkCreateBuffer", destroy_buffer = c"vkDestroyBuffer", buffer_memory = c"vkGetBufferMemoryRequirements", bind_buffer = c"vkBindBufferMemory",
    allocate = c"vkAllocateMemory", free = c"vkFreeMemory", map = c"vkMapMemory", invalidate = c"vkInvalidateMappedMemoryRanges",
    create_pool = c"vkCreateCommandPool", destroy_pool = c"vkDestroyCommandPool", allocate_cmd = c"vkAllocateCommandBuffers",
    begin = c"vkBeginCommandBuffer", end = c"vkEndCommandBuffer", barrier = c"vkCmdPipelineBarrier", copy = c"vkCmdCopyImageToBuffer",
    create_fence = c"vkCreateFence", destroy_fence = c"vkDestroyFence", reset_fences = c"vkResetFences", wait_fences = c"vkWaitForFences",
}

struct Device {
    handle: usize,
    physical: usize,
    f: Fns,
    /// Cola con la que avisar de que una imagen está lista.
    queue: usize,
}

/// Cola → su dispositivo, su familia y el cerrojo que pide Vulkan para usarla
/// desde dos hilos (aquí también se envía trabajo).
struct Queue {
    device: Arc<Device>,
    family: u32,
    busy: Mutex<()>,
}

static DEVICES: Mutex<Vec<Arc<Device>>> = Mutex::new(Vec::new());
static QUEUES: Mutex<Option<HashMap<usize, Arc<Queue>>>> = Mutex::new(None);

fn device(h: usize) -> Option<Arc<Device>> { lock(&DEVICES).iter().find(|d| d.handle == h).cloned() }
fn queue(h: usize) -> Option<Arc<Queue>> { lock(&QUEUES).as_ref()?.get(&h).cloned() }
fn know_queue(device: &Arc<Device>, h: usize, family: u32) {
    lock(&QUEUES).get_or_insert_with(HashMap::new).entry(h).or_insert_with(|| Arc::new(Queue { device: device.clone(), family, busy: Mutex::new(()) }));
}

unsafe extern "C" fn create_device(pd: usize, info: *const DeviceInfo, _alloc: Ptr, out: *mut usize) -> Res {
    let Some(ext) = requested((*info).extension_names, (*info).extensions, &device_extensions(pd)) else { return NO_EXTENSION };
    let i = DeviceInfo { layers: 0, layer_names: null(), extensions: ext.len() as u32, extension_names: ext.as_ptr(), ..*info };
    let r = call!(core!(vkCreateDevice), (pd => usize, &i => *const DeviceInfo, null() => Ptr, out => *mut usize) -> Res);
    if r != SUCCESS { return r; }
    let handle = *out;
    let Some(f) = Fns::load(handle) else { return INIT_FAILED };
    // La primera cola sin opciones raras (`vkGetDeviceQueue` solo da esas).
    let first = (0..(*info).queues as usize).map(|k| &*(*info).queue_infos.add(k)).find(|q| q.flags == 0).map(|q| q.family);
    let mut q = 0usize;
    if let Some(family) = first { call!(f.get_queue, (handle => usize, family => u32, 0 => u32, &mut q => *mut usize) -> ()); }
    let d = Arc::new(Device { handle, physical: pd, f, queue: q });
    if let (Some(family), true) = (first, q != 0) { know_queue(&d, q, family); }
    lock(&DEVICES).push(d);
    SUCCESS
}

unsafe extern "C" fn destroy_device(dev: usize, _alloc: Ptr) {
    if dev == 0 { return; }
    let gone: Vec<Arc<Chain>> = {
        let mut all = lock(&CHAINS);
        let (a, b) = std::mem::take(&mut *all).into_iter().partition(|c| c.device.handle == dev);
        *all = b;
        a
    };
    for c in gone { c.destroy(); }
    if let Some(q) = lock(&QUEUES).as_mut() { q.retain(|_, q| q.device.handle != dev); }
    lock(&DEVICES).retain(|d| d.handle != dev);
    call!(core!(vkDestroyDevice), (dev => usize, null() => Ptr) -> ())
}

unsafe extern "C" fn get_queue(dev: usize, family: u32, index: u32, out: *mut usize) {
    call!(core!(vkGetDeviceQueue), (dev => usize, family => u32, index => u32, out => *mut usize) -> ());
    if let (Some(d), true) = (device(dev), *out != 0) { know_queue(&d, *out, family); }
}

#[repr(C)]
struct QueueInfo2 {
    s_type: u32,
    next: Ptr,
    flags: u32,
    family: u32,
    index: u32,
}
unsafe extern "C" fn get_queue2(dev: usize, info: *const QueueInfo2, out: *mut usize) {
    let f = core!(vkGetDeviceQueue2);
    if f == 0 { *out = 0; return; }
    call!(f, (dev => usize, info => *const QueueInfo2, out => *mut usize) -> ());
    if let (Some(d), true) = (device(dev), *out != 0) { know_queue(&d, *out, (*info).family); }
}

/// Envíos de la app: iguales, con el cerrojo de la cola.
unsafe fn submit_with(name: &CStr, q: usize, n: u32, infos: Ptr, fence: u64) -> Res {
    let Some(k) = queue(q) else { return DEVICE_LOST };
    let f = if name == c"vkQueueSubmit" { k.device.f.submit } else {
        call!(core!(vkGetDeviceProcAddr), (k.device.handle => usize, name.as_ptr() => *const c_char) -> usize)
    };
    if f == 0 { return DEVICE_LOST; }
    let _busy = lock(&k.busy);
    call!(f, (q => usize, n => u32, infos => Ptr, fence => u64) -> Res)
}
unsafe extern "C" fn queue_submit(q: usize, n: u32, i: Ptr, f: u64) -> Res { submit_with(c"vkQueueSubmit", q, n, i, f) }
unsafe extern "C" fn queue_submit2(q: usize, n: u32, i: Ptr, f: u64) -> Res { submit_with(c"vkQueueSubmit2", q, n, i, f) }
unsafe extern "C" fn queue_submit2_khr(q: usize, n: u32, i: Ptr, f: u64) -> Res { submit_with(c"vkQueueSubmit2KHR", q, n, i, f) }
unsafe extern "C" fn queue_bind_sparse(q: usize, n: u32, i: Ptr, f: u64) -> Res { submit_with(c"vkQueueBindSparse", q, n, i, f) }

// ---- superficie ----

#[repr(C)]
struct AndroidSurfaceInfo {
    s_type: u32,
    next: Ptr,
    flags: u32,
    window: *const Window,
}

/// La superficie es la propia ventana, que no se libera nunca.
unsafe extern "C" fn create_surface(_i: usize, info: *const AndroidSurfaceInfo, _alloc: Ptr, out: *mut u64) -> Res {
    if ndk::window((*info).window).is_none() { return -1_000_000_001; } // NATIVE_WINDOW_IN_USE
    *out = (*info).window as u64;
    SUCCESS
}
unsafe extern "C" fn destroy_surface(_i: usize, _s: u64, _alloc: Ptr) {}

/// Presenta cualquier familia que sepa copiar imágenes (gráfica, cálculo o
/// transferencia).
unsafe extern "C" fn surface_support(pd: usize, family: u32, _s: u64, out: *mut u32) -> Res {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Family { flags: u32, count: u32, bits: u32, granularity: [u32; 3] }
    let f = core!(vkGetPhysicalDeviceQueueFamilyProperties);
    let all = take(|n, p: *mut Family| { call!(f, (pd => usize, n => *mut u32, p => *mut Family) -> ()); SUCCESS });
    *out = all.get(family as usize).is_some_and(|q| q.flags & 7 != 0) as u32;
    SUCCESS
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Caps {
    min_images: u32,
    max_images: u32,
    current: [u32; 2],
    min: [u32; 2],
    max: [u32; 2],
    layers: u32,
    transforms: u32,
    transform: u32,
    alpha: u32,
    usage: u32,
}
const MAX_IMAGES: u32 = 8;

fn caps(surface: u64) -> Result<Caps, Res> {
    let w = ndk::window(surface as *const Window).ok_or(SURFACE_LOST)?;
    let (x, y) = w.size();
    Ok(Caps {
        min_images: 2, max_images: MAX_IMAGES, current: [x.max(1) as u32, y.max(1) as u32], min: [1, 1], max: [8192, 8192],
        layers: 1, transforms: 1, transform: 1,
        // OPAQUE e INHERIT; copia, muestreo, almacenamiento, color y entrada.
        alpha: 1 | 8, usage: 0x9f,
    })
}
unsafe extern "C" fn surface_caps(_pd: usize, s: u64, out: *mut Caps) -> Res {
    match caps(s) { Ok(c) => { *out = c; SUCCESS } Err(e) => e }
}
#[repr(C)]
struct SurfaceInfo2 { s_type: u32, next: Ptr, surface: u64 }
#[repr(C)]
struct Caps2 { s_type: u32, next: Ptr, caps: Caps }
unsafe extern "C" fn surface_caps2(_pd: usize, i: *const SurfaceInfo2, out: *mut Caps2) -> Res {
    match caps((*i).surface) { Ok(c) => { (*out).caps = c; SUCCESS } Err(e) => e }
}

/// Formato y espacio de color: RGBA8 y su variante sRGB, como en un móvil.
const FORMATS: [[u32; 2]; 2] = [[37, 0], [43, 0]];
unsafe extern "C" fn surface_formats(_pd: usize, _s: u64, n: *mut u32, out: *mut [u32; 2]) -> Res { give(&FORMATS, n, out) }
#[repr(C)]
struct Format2 { s_type: u32, next: Ptr, format: [u32; 2] }
unsafe extern "C" fn surface_formats2(_pd: usize, _i: Ptr, n: *mut u32, out: *mut Format2) -> Res {
    if out.is_null() { *n = FORMATS.len() as u32; return SUCCESS; }
    let k = FORMATS.len().min(*n as usize);
    for (i, f) in FORMATS.iter().enumerate().take(k) { (*out.add(i)).format = *f; }
    *n = k as u32;
    if k < FORMATS.len() { INCOMPLETE } else { SUCCESS }
}
const FIFO: u32 = 2;
const FIFO_RELAXED: u32 = 3;
unsafe extern "C" fn present_modes(_pd: usize, _s: u64, n: *mut u32, out: *mut u32) -> Res { give(&[FIFO, 1], n, out) }
unsafe extern "C" fn present_rectangles(_pd: usize, s: u64, n: *mut u32, out: *mut [u32; 4]) -> Res {
    match caps(s) { Ok(c) => give(&[[0, 0, c.current[0], c.current[1]]], n, out), Err(e) => e }
}
unsafe extern "C" fn group_caps(_d: usize, out: *mut GroupCaps) -> Res {
    (*out).masks = [0; 32];
    (*out).masks[0] = 1;
    (*out).modes = 1;
    SUCCESS
}
#[repr(C)]
struct GroupCaps { s_type: u32, next: Ptr, masks: [u32; 32], modes: u32 }
unsafe extern "C" fn group_modes(_d: usize, _s: u64, out: *mut u32) -> Res { *out = 1; SUCCESS }

// ---- cadena de imágenes ----

#[repr(C)]
struct ChainInfo {
    s_type: u32,
    next: Ptr,
    flags: u32,
    surface: u64,
    min_images: u32,
    format: u32,
    color_space: u32,
    extent: [u32; 2],
    layers: u32,
    usage: u32,
    sharing: u32,
    families: u32,
    family_list: *const u32,
    transform: u32,
    alpha: u32,
    mode: u32,
    clipped: u32,
    old: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum State { Free, Acquired, Presenting }

/// Una imagen y lo que hace falta para llevarla a la pantalla.
#[derive(Default)]
struct Frame {
    image: u64,
    memory: u64,
    buffer: u64,
    buffer_memory: u64,
    pixels: usize,
    fence: u64,
}

struct Chain {
    device: Arc<Device>,
    window: &'static Window,
    size: [u32; 2],
    mode: u32,
    frames: Vec<Frame>,
    states: Mutex<Vec<State>>,
    changed: Condvar,
    /// Por familia de cola: su reserva y la orden de copia de cada imagen.
    commands: Mutex<Vec<(u32, u64, Vec<usize>)>>,
}

static CHAINS: Mutex<Vec<Arc<Chain>>> = Mutex::new(Vec::new());
fn chain(h: u64) -> Option<Arc<Chain>> { lock(&CHAINS).iter().find(|c| Arc::as_ptr(c) as u64 == h).cloned() }

/// `VkMemoryRequirements` y los tipos de memoria del dispositivo.
#[repr(C)]
#[derive(Default)]
struct Needs { size: u64, align: u64, types: u32 }
#[repr(C)]
struct MemoryTypes { count: u32, types: [[u32; 2]; 32], heaps: u32, heap: [[u64; 2]; 16] }

impl Device {
    /// Reserva memoria con las propiedades de la primera opción que haya.
    unsafe fn memory(&self, n: &Needs, wanted: &[u32]) -> Result<u64, Res> {
        let mut m: MemoryTypes = std::mem::zeroed();
        call!(core!(vkGetPhysicalDeviceMemoryProperties), (self.physical => usize, &mut m => *mut MemoryTypes) -> ());
        for want in wanted {
            for k in 0..m.count.min(32) {
                if n.types >> k & 1 == 0 || m.types[k as usize][0] & want != *want { continue; }
                #[repr(C)]
                struct Info { s_type: u32, next: Ptr, size: u64, kind: u32 }
                let i = Info { s_type: 5, next: null(), size: n.size, kind: k };
                let mut out = 0u64;
                if call!(self.f.allocate, (self.handle => usize, &i => *const Info, null() => Ptr, &mut out => *mut u64) -> Res) == SUCCESS { return Ok(out); }
            }
        }
        Err(NO_MEMORY)
    }

    unsafe fn frame(&self, c: &ChainInfo, fr: &mut Frame) -> Result<(), Res> {
        let ok = |r: Res| if r == SUCCESS { Ok(()) } else { Err(r) };
        #[repr(C)]
        struct Image {
            s_type: u32, next: Ptr, flags: u32, kind: u32, format: u32, extent: [u32; 3], mips: u32, layers: u32, samples: u32, tiling: u32,
            usage: u32, sharing: u32, families: u32, list: *const u32, layout: u32,
        }
        // MUTABLE_FORMAT de la cadena → MUTABLE_FORMAT y EXTENDED_USAGE. La
        // lista de formatos va en `pNext`, que solo entonces se conserva.
        let mutable = c.flags & 4 != 0;
        let i = Image {
            s_type: 14, next: if mutable { format_list(c.next) } else { null() }, flags: if mutable { 8 | 0x100 } else { 0 }, kind: 1, format: c.format,
            extent: [c.extent[0], c.extent[1], 1], mips: 1, layers: c.layers.max(1), samples: 1, tiling: 0, usage: c.usage | 1,
            sharing: c.sharing, families: c.families, list: c.family_list, layout: 0,
        };
        let h = self.handle;
        ok(call!(self.f.create_image, (h => usize, &i => *const Image, null() => Ptr, &mut fr.image => *mut u64) -> Res))?;
        let mut n = Needs::default();
        call!(self.f.image_memory, (h => usize, fr.image => u64, &mut n => *mut Needs) -> ());
        fr.memory = self.memory(&n, &[1, 0])?;
        ok(call!(self.f.bind_image, (h => usize, fr.image => u64, fr.memory => u64, 0 => u64) -> Res))?;

        #[repr(C)]
        struct Buffer { s_type: u32, next: Ptr, flags: u32, size: u64, usage: u32, sharing: u32, families: u32, list: *const u32 }
        let size = c.extent[0] as u64 * c.extent[1] as u64 * 4;
        let i = Buffer { s_type: 12, next: null(), flags: 0, size, usage: 2, sharing: 0, families: 0, list: null() };
        ok(call!(self.f.create_buffer, (h => usize, &i => *const Buffer, null() => Ptr, &mut fr.buffer => *mut u64) -> Res))?;
        let mut n = Needs::default();
        call!(self.f.buffer_memory, (h => usize, fr.buffer => u64, &mut n => *mut Needs) -> ());
        // Visible y en caché (leer sin caché es lentísimo); si no, visible.
        fr.buffer_memory = self.memory(&n, &[2 | 8, 2])?;
        ok(call!(self.f.bind_buffer, (h => usize, fr.buffer => u64, fr.buffer_memory => u64, 0 => u64) -> Res))?;
        ok(call!(self.f.map, (h => usize, fr.buffer_memory => u64, 0 => u64, u64::MAX => u64, 0 => u32, &mut fr.pixels => *mut usize) -> Res))?;

        #[repr(C)]
        struct Fence { s_type: u32, next: Ptr, flags: u32 }
        let i = Fence { s_type: 8, next: null(), flags: 0 };
        ok(call!(self.f.create_fence, (h => usize, &i => *const Fence, null() => Ptr, &mut fr.fence => *mut u64) -> Res))
    }

    unsafe fn drop_frame(&self, f: &Frame) {
        let h = self.handle;
        call!(self.f.destroy_fence, (h => usize, f.fence => u64, null() => Ptr) -> ());
        call!(self.f.destroy_buffer, (h => usize, f.buffer => u64, null() => Ptr) -> ());
        call!(self.f.free, (h => usize, f.buffer_memory => u64, null() => Ptr) -> ());
        call!(self.f.destroy_image, (h => usize, f.image => u64, null() => Ptr) -> ());
        call!(self.f.free, (h => usize, f.memory => u64, null() => Ptr) -> ());
    }
}

/// `VkImageFormatListCreateInfo` de la cadena `pNext`, si está.
unsafe fn format_list(mut p: Ptr) -> Ptr {
    #[repr(C)]
    struct List { s_type: u32, next: Ptr, count: u32, formats: *const u32 }
    while !p.is_null() {
        let l = p as *const List;
        if (*l).s_type == 1_000_147_000 {
            // Copia sin lo que siga, que es de la cadena y no de la imagen.
            thread_local!(static COPY: std::cell::UnsafeCell<List> = const { std::cell::UnsafeCell::new(List { s_type: 1_000_147_000, next: null(), count: 0, formats: null() }) });
            return COPY.with(|c| {
                *c.get() = List { s_type: 1_000_147_000, next: null(), count: (*l).count, formats: (*l).formats };
                c.get() as Ptr
            });
        }
        p = (*l).next;
    }
    null()
}

impl Chain {
    /// Orden de copia de la imagen `index` para la familia `family`.
    unsafe fn command(&self, family: u32, index: usize) -> Result<usize, Res> {
        let mut all = lock(&self.commands);
        if let Some((_, _, v)) = all.iter().find(|c| c.0 == family) { return Ok(v[index]); }
        let (h, f) = (self.device.handle, &self.device.f);
        #[repr(C)]
        struct Pool { s_type: u32, next: Ptr, flags: u32, family: u32 }
        let i = Pool { s_type: 39, next: null(), flags: 0, family };
        let mut pool = 0u64;
        let r = call!(f.create_pool, (h => usize, &i => *const Pool, null() => Ptr, &mut pool => *mut u64) -> Res);
        if r != SUCCESS { return Err(r); }
        #[repr(C)]
        struct Alloc { s_type: u32, next: Ptr, pool: u64, level: u32, count: u32 }
        let mut v = vec![0usize; self.frames.len()];
        let i = Alloc { s_type: 40, next: null(), pool, level: 0, count: v.len() as u32 };
        let mut r = call!(f.allocate_cmd, (h => usize, &i => *const Alloc, v.as_mut_ptr() => *mut usize) -> Res);
        for (cmd, fr) in v.iter().zip(&self.frames) {
            if r == SUCCESS { r = self.record(*cmd, fr); }
        }
        if r != SUCCESS {
            call!(f.destroy_pool, (h => usize, pool => u64, null() => Ptr) -> ());
            return Err(r);
        }
        let cmd = v[index];
        all.push((family, pool, v));
        Ok(cmd)
    }

    unsafe fn record(&self, cmd: usize, fr: &Frame) -> Res {
        let f = &self.device.f;
        #[repr(C)]
        struct Begin { s_type: u32, next: Ptr, flags: u32, inherit: Ptr }
        let r = call!(f.begin, (cmd => usize, &Begin { s_type: 42, next: null(), flags: 0, inherit: null() } => *const Begin) -> Res);
        if r != SUCCESS { return r; }
        #[repr(C)]
        struct ImageBarrier { s_type: u32, next: Ptr, from: u32, to: u32, old: u32, new: u32, src: u32, dst: u32, image: u64, range: [u32; 5] }
        #[repr(C)]
        struct BufferBarrier { s_type: u32, next: Ptr, from: u32, to: u32, src: u32, dst: u32, buffer: u64, offset: u64, size: u64 }
        const PRESENT: u32 = 1_000_001_002;
        const SOURCE: u32 = 6; // TRANSFER_SRC_OPTIMAL
        let image = |from, to, old, new| ImageBarrier { s_type: 45, next: null(), from, to, old, new, src: !0, dst: !0, image: fr.image, range: [1, 0, 1, 0, 1] };
        let barrier = |src: u32, dst: u32, b: Option<&BufferBarrier>, i: &ImageBarrier| {
            call!(f.barrier, (cmd => usize, src => u32, dst => u32, 0 => u32, 0 => u32, null() => Ptr, b.is_some() as u32 => u32,
                b.map_or(null(), |b| b as *const _) => *const BufferBarrier, 1 => u32, i => *const ImageBarrier) -> ())
        };
        // ALL_COMMANDS → TRANSFER, copia, y TRANSFER → HOST.
        barrier(0x10000, 0x1000, None, &image(0x10000, 0x800, PRESENT, SOURCE));
        #[repr(C)]
        struct Region { offset: u64, row: u32, height: u32, layer: [u32; 4], at: [i32; 3], extent: [u32; 3] }
        let region = Region { offset: 0, row: 0, height: 0, layer: [1, 0, 0, 1], at: [0; 3], extent: [self.size[0], self.size[1], 1] };
        call!(f.copy, (cmd => usize, fr.image => u64, SOURCE => u32, fr.buffer => u64, 1 => u32, &region => *const Region) -> ());
        let host = BufferBarrier { s_type: 44, next: null(), from: 0x1000, to: 0x2000, src: !0, dst: !0, buffer: fr.buffer, offset: 0, size: u64::MAX };
        barrier(0x1000, 0x4000 | 0x10000, Some(&host), &image(0x800, 0, SOURCE, PRESENT));
        call!(f.end, (cmd => usize) -> Res)
    }

    /// Espera a que la copia acabe y enseña el fotograma.
    unsafe fn show(&self, index: usize, last: &mut Instant) {
        let (h, f, fr) = (self.device.handle, &self.device.f, &self.frames[index]);
        let r = call!(f.wait_fences, (h => usize, 1 => u32, &fr.fence => *const u64, 1 => u32, 5_000_000_000 => u64) -> Res);
        if r == SUCCESS {
            #[repr(C)]
            struct Range { s_type: u32, next: Ptr, memory: u64, offset: u64, size: u64 }
            let i = Range { s_type: 6, next: null(), memory: fr.buffer_memory, offset: 0, size: u64::MAX };
            call!(f.invalidate, (h => usize, 1 => u32, &i => *const Range) -> Res);
            let n = self.size[0] as usize * self.size[1] as usize;
            let src = std::slice::from_raw_parts(fr.pixels as *const u32, n);
            // RGBA → ARGB; la ventana es opaca.
            let px = src.iter().map(|p| 0xff00_0000 | (p & 0xff) << 16 | p & 0xff00 | p >> 16 & 0xff).collect();
            self.window.post(self.size[0] as usize, self.size[1] as usize, px);
        }
        // FIFO va al ritmo de la pantalla: la imagen no vuelve antes.
        if matches!(self.mode, FIFO | FIFO_RELAXED) {
            let next = *last + Duration::from_nanos(16_666_667);
            let now = Instant::now();
            if next > now { std::thread::sleep(next - now); }
            *last = if now > next { now } else { next };
        }
        self.set(index, State::Free);
    }

    fn set(&self, index: usize, s: State) {
        lock(&self.states)[index] = s;
        self.changed.notify_all();
    }

    unsafe fn destroy(&self) {
        // Lo que ya se envió a la pantalla termina antes.
        let mut s = lock(&self.states);
        while s.contains(&State::Presenting) { s = self.changed.wait(s).unwrap_or_else(|e| e.into_inner()); }
        drop(s);
        for (_, pool, _) in lock(&self.commands).drain(..) {
            call!(self.device.f.destroy_pool, (self.device.handle => usize, pool => u64, null() => Ptr) -> ());
        }
        for f in &self.frames { self.device.drop_frame(f); }
    }
}

unsafe extern "C" fn create_swapchain(dev: usize, info: *const ChainInfo, _alloc: Ptr, out: *mut u64) -> Res {
    let i = &*info;
    let (Some(device), Some(window)) = (device(dev), ndk::window(i.surface as *const Window)) else { return SURFACE_LOST };
    if !FORMATS.iter().any(|f| f[0] == i.format) { return INIT_FAILED; }
    let mut frames = Vec::new();
    for _ in 0..i.min_images.clamp(2, MAX_IMAGES) {
        let mut f = Frame::default();
        let r = device.frame(i, &mut f);
        frames.push(f);
        if let Err(e) = r {
            for f in &frames { device.drop_frame(f); }
            return e;
        }
    }
    let c = Arc::new(Chain {
        states: Mutex::new(vec![State::Free; frames.len()]), device, window, size: i.extent, mode: i.mode, frames,
        changed: Condvar::new(), commands: Mutex::new(Vec::new()),
    });
    println!("framework: Vulkan: cadena de {} imágenes {}x{}", c.frames.len(), c.size[0], c.size[1]);
    *out = Arc::as_ptr(&c) as u64;
    lock(&CHAINS).push(c);
    SUCCESS
}

unsafe extern "C" fn destroy_swapchain(_dev: usize, h: u64, _alloc: Ptr) {
    let c = {
        let mut all = lock(&CHAINS);
        all.iter().position(|c| Arc::as_ptr(c) as u64 == h).map(|k| all.remove(k))
    };
    if let Some(c) = c { c.destroy(); }
}

unsafe extern "C" fn swapchain_images(_dev: usize, h: u64, n: *mut u32, out: *mut u64) -> Res {
    let Some(c) = chain(h) else { return SURFACE_LOST };
    let v: Vec<u64> = c.frames.iter().map(|f| f.image).collect();
    give(&v, n, out)
}
unsafe extern "C" fn swapchain_status(_dev: usize, _h: u64) -> Res { SUCCESS }

#[repr(C)]
struct Submit {
    s_type: u32,
    next: Ptr,
    waits: u32,
    wait: *const u64,
    stages: *const u32,
    commands: u32,
    command: *const usize,
    signals: u32,
    signal: *const u64,
}

unsafe extern "C" fn acquire(_dev: usize, h: u64, timeout: u64, semaphore: u64, fence: u64, index: *mut u32) -> Res {
    let Some(c) = chain(h) else { return SURFACE_LOST };
    let until = Instant::now().checked_add(Duration::from_nanos(timeout));
    let mut s = lock(&c.states);
    let k = loop {
        if let Some(k) = s.iter().position(|s| *s == State::Free) { break k; }
        if timeout == 0 { return NOT_READY; }
        let left = until.map_or(Duration::from_secs(3600), |u| u.saturating_duration_since(Instant::now()));
        if left.is_zero() { return TIMEOUT; }
        s = c.changed.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
    };
    s[k] = State::Acquired;
    drop(s);
    // La imagen ya está libre: solo falta avisar.
    if semaphore != 0 || fence != 0 {
        let i = Submit { s_type: 4, next: null(), waits: 0, wait: null(), stages: null(), commands: 0, command: null(), signals: (semaphore != 0) as u32, signal: &semaphore };
        let r = queue_submit(c.device.queue, 1, &i as *const Submit as Ptr, fence);
        if r != SUCCESS {
            c.set(k, State::Free);
            return r;
        }
    }
    *index = k as u32;
    SUCCESS
}

#[repr(C)]
struct AcquireInfo { s_type: u32, next: Ptr, chain: u64, timeout: u64, semaphore: u64, fence: u64, mask: u32 }
unsafe extern "C" fn acquire2(dev: usize, i: *const AcquireInfo, index: *mut u32) -> Res {
    acquire(dev, (*i).chain, (*i).timeout, (*i).semaphore, (*i).fence, index)
}

#[repr(C)]
struct PresentInfo {
    s_type: u32,
    next: Ptr,
    waits: u32,
    wait: *const u64,
    chains: u32,
    chain: *const u64,
    index: *const u32,
    results: *mut Res,
}

unsafe fn present_one(q: usize, k: &Queue, c: &Arc<Chain>, index: usize, waits: &[u64]) -> Res {
    if index >= c.frames.len() { return SURFACE_LOST; }
    let cmd = match c.command(k.family, index) { Ok(c) => c, Err(e) => return e };
    let fence = c.frames[index].fence;
    let r = call!(c.device.f.reset_fences, (c.device.handle => usize, 1 => u32, &fence => *const u64) -> Res);
    if r != SUCCESS { return r; }
    let stages = vec![0x10000u32; waits.len()];
    let i = Submit { s_type: 4, next: null(), waits: waits.len() as u32, wait: waits.as_ptr(), stages: stages.as_ptr(), commands: 1, command: &cmd, signals: 0, signal: null() };
    c.set(index, State::Presenting);
    let r = queue_submit(q, 1, &i as *const Submit as Ptr, fence);
    if r != SUCCESS {
        c.set(index, State::Free);
        return r;
    }
    static SCREEN: OnceLock<Mutex<mpsc::Sender<(Arc<Chain>, usize)>>> = OnceLock::new();
    let screen = SCREEN.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(Arc<Chain>, usize)>();
        let _ = std::thread::Builder::new().name("vulkan-pantalla".into()).spawn(move || {
            let mut last = Instant::now();
            for (c, k) in rx { c.show(k, &mut last); }
        });
        Mutex::new(tx)
    });
    if lock(screen).send((c.clone(), index)).is_err() { c.set(index, State::Free); }
    SUCCESS
}

unsafe extern "C" fn queue_present(q: usize, info: *const PresentInfo) -> Res {
    let i = &*info;
    let Some(k) = queue(q) else { return DEVICE_LOST };
    let mut waits: &[u64] = if i.waits == 0 { &[] } else { std::slice::from_raw_parts(i.wait, i.waits as usize) };
    let mut worst = SUCCESS;
    for n in 0..i.chains as usize {
        let r = match chain(*i.chain.add(n)) {
            // La primera espera por todas: van a la misma cola.
            Some(c) => present_one(q, &k, &c, *i.index.add(n) as usize, std::mem::take(&mut waits)),
            None => SURFACE_LOST,
        };
        if !i.results.is_null() { *i.results.add(n) = r; }
        worst = worst.min(r);
    }
    worst
}

// ---- tabla ----

fn intercept(name: &str) -> Option<usize> {
    Some(match name {
        "vkGetInstanceProcAddr" => instance_proc as usize,
        "vkGetDeviceProcAddr" => device_proc as usize,
        "vkEnumerateInstanceExtensionProperties" => enumerate_instance_extensions as usize,
        "vkEnumerateDeviceExtensionProperties" => enumerate_device_extensions as usize,
        "vkEnumerateInstanceLayerProperties" => no_instance_layers as usize,
        "vkEnumerateDeviceLayerProperties" => no_device_layers as usize,
        "vkCreateInstance" => create_instance as usize,
        "vkCreateDevice" => create_device as usize,
        "vkDestroyDevice" => destroy_device as usize,
        "vkGetDeviceQueue" => get_queue as usize,
        "vkGetDeviceQueue2" => get_queue2 as usize,
        "vkQueueSubmit" => queue_submit as usize,
        "vkQueueSubmit2" => queue_submit2 as usize,
        "vkQueueSubmit2KHR" => queue_submit2_khr as usize,
        "vkQueueBindSparse" => queue_bind_sparse as usize,
        "vkCreateAndroidSurfaceKHR" => create_surface as usize,
        "vkDestroySurfaceKHR" => destroy_surface as usize,
        "vkGetPhysicalDeviceSurfaceSupportKHR" => surface_support as usize,
        "vkGetPhysicalDeviceSurfaceCapabilitiesKHR" => surface_caps as usize,
        "vkGetPhysicalDeviceSurfaceCapabilities2KHR" => surface_caps2 as usize,
        "vkGetPhysicalDeviceSurfaceFormatsKHR" => surface_formats as usize,
        "vkGetPhysicalDeviceSurfaceFormats2KHR" => surface_formats2 as usize,
        "vkGetPhysicalDeviceSurfacePresentModesKHR" => present_modes as usize,
        "vkGetPhysicalDevicePresentRectanglesKHR" => present_rectangles as usize,
        "vkGetDeviceGroupPresentCapabilitiesKHR" => group_caps as usize,
        "vkGetDeviceGroupSurfacePresentModesKHR" => group_modes as usize,
        "vkCreateSwapchainKHR" => create_swapchain as usize,
        "vkDestroySwapchainKHR" => destroy_swapchain as usize,
        "vkGetSwapchainImagesKHR" => swapchain_images as usize,
        "vkGetSwapchainStatusKHR" => swapchain_status as usize,
        "vkAcquireNextImageKHR" => acquire as usize,
        "vkAcquireNextImage2KHR" => acquire2 as usize,
        "vkQueuePresentKHR" => queue_present as usize,
        _ => return None,
    })
}

unsafe extern "C" fn instance_proc(instance: usize, name: *const c_char) -> usize {
    let host = |n: *const c_char| call!(core!(vkGetInstanceProcAddr), (instance => usize, n => *const c_char) -> usize);
    let n = CStr::from_ptr(name).to_str().unwrap_or("");
    match intercept(n) {
        // Las que dependen de la versión solo existen si el controlador las da.
        Some(f) if !n.starts_with("vkQueueSubmit2") && n != "vkGetDeviceQueue2" => f,
        Some(f) if host(name) != 0 => f,
        Some(_) => 0,
        None => host(name),
    }
}

unsafe extern "C" fn device_proc(dev: usize, name: *const c_char) -> usize {
    let host = |n: *const c_char| call!(core!(vkGetDeviceProcAddr), (dev => usize, n => *const c_char) -> usize);
    let n = CStr::from_ptr(name).to_str().unwrap_or("");
    match intercept(n) {
        // Las de instancia no se piden a un dispositivo.
        Some(_) if n.contains("PhysicalDevice") || n.contains("Instance") || n.contains("Surface") && !n.contains("DeviceGroup") => 0,
        Some(f) if !n.starts_with("vkQueueSubmit2") && n != "vkGetDeviceQueue2" => f,
        Some(f) if host(name) != 0 => f,
        Some(_) => 0,
        None => host(name),
    }
}

/// Símbolo `name` de `libvulkan.so`.
pub(crate) fn shim(name: &str) -> Option<usize> {
    if !available() { return None; }
    intercept(name).or_else(|| sym(name))
}

/// Posición de `pAllocator` (como bit): el controlador no puede llamar a las
/// funciones ARM que lleva dentro, y es opcional.
pub(crate) fn allocator(name: &str) -> u8 {
    static AT: OnceLock<HashMap<&'static str, u8>> = OnceLock::new();
    AT.get_or_init(|| include_str!("vk_alloc.txt").lines().filter_map(|l| {
        let (n, k) = l.split_once(' ')?;
        Some((n, 1u8 << k.trim().parse::<u8>().ok()?))
    }).collect()).get(name).copied().unwrap_or(0)
}
