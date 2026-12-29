//! Dalvik VM interpreter (phase 2/3 of the Android 2.0 → Rust port).
//!
//! Registers are real 32-bit Dalvik words: wide values occupy a register
//! pair. Incoming arguments (`ins`) are placed at the end of the frame,
//! as in Dalvik's calling convention. Implemented: const/move (incl.
//! wide), int/long/float/double arithmetic (plain, /2addr, lit16/lit8
//! for int), all numeric conversions, cmp for int/long/float/double
//! (with Java NaN rules), branches (including packed/sparse switch
//! payloads), returns, monitor-enter/exit with per-object reentrant
//! hold counts (single-threaded model; exiting an unlocked monitor
//! raises catchable `IllegalMonitorStateException`),
//! plus a minimal
//! heap/object model — `const-string/class`, `new-instance`,
//! static/instance field access, `check-cast`/`instance-of`, invokes
//! (35c and range) with virtual/interface dispatch from the receiver
//! and super/direct/static resolution from the method ref, dispatching
//! to DEX code or to Rust native stubs (`PrintStream.print/println/format`,
//! `Class.getResourceAsStream`, `InputStream.read`,
//! `ByteArrayOutputStream.<init>/write/toString`,
//! `String.length/charAt/equals/indexOf/substring/concat/toString`,
//! `StringBuilder.<init>/append/toString`, `Object.<init>/toString`,
//! `Integer/Long.toString/valueOf/*Value` plus bit utilities
//! (`bitCount`, `highestOneBit`, `rotate*`, `reverse*`, `signum`),
//! radix `parseInt`/`parseLong`/`valueOf` and `decode`, the
//! `Integer`/`Long` `MIN_VALUE`/`MAX_VALUE`/`SIZE` statics and
//! `Math.PI`/`E` (wide statics have real 64-bit storage), `Math.abs/min/max/floor/ceil/sqrt` plus trig/`pow`/`exp`/`log`/`hypot`,
//! `FileInputStream/FileOutputStream` over host files (with catchable
//! `FileNotFoundException`), `OutputStream.close/flush` no-op stubs,
//! `System.arraycopy`, `ArrayList`/`HashMap` bootstrap collections
//! with Java key equality for Strings and boxed numbers,
//! `Iterator.hasNext/next/remove` plus bootstrap `ListIterator`
//! (`previous`/`nextIndex`/`previousIndex`/`add`/`set`) via
//! `ArrayList.iterator`/`HashMap.entrySet`
//! (+`Entry.getKey/getValue/setValue`), `BufferedInputStream`/
//! `BufferedOutputStream` wrappers over the host streams,
//! `Object.getClass/hashCode/equals` (identity), `Class.forName/getName`,
//! `System.currentTimeMillis/nanoTime/identityHashCode`, `Math.random`,
//! numeric parsing and boxing (`Integer/Long/Float/Double/Boolean`
//! `parse*/valueOf/*Value/toString/compareTo`, catchable
//! `NumberFormatException`), `String.getBytes` + `String([B)` ctors +
//! `String.lastIndexOf`, `StringBuilder` float/long/double appends +
//! `length`, `StringBuffer`, `ByteArrayInputStream`, and
//! `java.util.Arrays` primitive/Object `sort`/`binarySearch`/`equals`/
//! `toString` (Object ordering through `Comparable.compareTo`),
//! `java.util.zip` `ZipInputStream`/`ZipEntry` (stored + deflate via a
//! Rust inflate) and `ZipOutputStream` (stored + deflated via a Rust
//! fixed-Huffman deflate; `ZipEntry.setMethod`), `CRC32`,
//! `java.lang.Enum`, lazy `<clinit>` initialization on first active
//! class use, and array `clone()`, plus
//! post-load overlays backing the dex-native `android.util.Log`
//! `println`/`isLoggable` and `android.util.FloatMath` functions),
//! `Object.clone/wait/notify` (single-threaded stubs), `Thread`
//! current/sleep/yield stubs, `Class.getSuperclass/isInstance`,
//! `String.valueOf` overloads and case/trim/replace family, `Math.round`
//! and the extended `Math` (`cbrt`/`expm1`/`log1p`/`rint` half-even/
//! `IEEEremainder`/`signum`/`ulp`),
//! remaining `String.indexOf` overloads, `Integer`/`Long` radix
//! rendering, `StringBuilder` mutators, `Arrays.asList`/`fill`,
//! `ArrayList.toArray`/`addAll`, bootstrap `HashSet` and `Character`,
//! host-backed `java.io.File`, `String.split` over a Rust mini-regex
//! (Pike VM: classes, escapes, greedy/lazy quantifiers, groups,
//! alternation, anchors, `(?i)`/`(?s)` flags; invalid patterns raise
//! catchable `PatternSyntaxException`), bootstrap `java.util.Date`
//! (epoch-millis, plus `toString` in the deterministic GMT zone and
//! the deprecated getters/lenient setters), and
//! `LinkedList`/`Vector`/`Stack`/`Hashtable`
//! bootstraps (sharing the `ArrayList`/`HashMap` storage; `Vector`/
//! `Stack` track real capacity/increment with the original doubling
//! growth, `ensureCapacity` and `trimToSize`; `Hashtable` rejects null
//! keys/values with catchable NPE) with generic
//! `AbstractCollection`/`AbstractList` snapshot methods whose original
//! mutators (`add`/`add(int,*)`/`set`/`remove(int)`, and `addAll` once it
//! reaches a first element) raise catchable
//! `UnsupportedOperationException`, and catchable
//! `EmptyStackException`, `java.util.regex.Pattern`/`Matcher` APIs
//! (`compile`/`matcher`/`find`/`matches`/`lookingAt`/`group`/`start`/
//! `end`/`replaceAll`/`split` with `$0`/`$$` expansion — no capturing
//! groups, so `group(1)` raises `IndexOutOfBoundsException` and
//! match-state misuse raises `IllegalStateException`), plus
//! `String.replaceAll`/`matches`/`regionMatches`/`format` (printf
//! `%s %d %x %o %f %e %g %c %b %h %t` with flags/width/precision and
//! explicit argument indexes), `System.getProperty`/`setProperty`/
//! `getenv`/`loadLibrary` and `System.exit` (non-capturable
//! `VmError::Exit`), `Thread` construction/name/start/run/join stubs
//! on the single-threaded model, `WeakReference` get/clear,
//! `HashMap.keySet`/`values` snapshot views and `putAll`, and
//! `InputStream.available`/`reset`/`mark` over the in-memory streams,
//! `Throwable` constructors in all four arities inherited by the whole
//! exception/Error hierarchy (`getMessage`/`getCause`/`toString`/
//! `fillInStackTrace`), overlays for the dex-native
//! `android.os.SystemClock` (monotonic elapsed/uptime from a boot
//! instant) and `android.os.SystemProperties` (`native_get`/`native_set`
//! backed by the `System` property store), plus the `String([C)`/
//! `String([CII)` constructors and `String.getChars` — enough for the
//! real `org.apache.http.util.CharArrayBuffer`/`ByteArrayBuffer`
//! classes to execute their bytecode end to end, an overlay for the
//! 34 dex-native `android.os.Parcel` methods (Android wire format:
//! 4-byte-aligned little-endian words, UTF-16 strings with terminator
//! and padding, flat binder/file-descriptor objects; `enforceInterface`
//! raises catchable `SecurityException`) so the real `Parcel` pooling
//! and `Bundle` write/read paths run unmodified, bootstrap
//! `java.util.Collections` unmodifiable/synchronized wrappers
//! (collection/list/set/map plus RandomAccess-aware list variants:
//! live delegating views, mutators raise catchable
//! `UnsupportedOperationException`, `subList` and map views re-wrapped),
//! interface-aware `check-cast`/`instance-of` for the
//! bootstrap classes, overlays for local `android.os.Binder` (the
//! Java `transact`/`onTransact`/`queryLocalInterface` machinery runs
//! as-is; only `init`/`destroy` and the calling-identity statics are
//! native), and the `String(String)` copy constructor — together
//! enough to execute the real `Binder`, `Message` pooling, `Intent`
//! extras plus parcel round-trips and `Uri.parse` from the framework
//! dex, bootstrap `java.lang.ThreadLocal` (one slot per instance,
//! single-threaded model) — which with the existing `Object.wait`/
//! `notify` stubs unlocks the real `Looper.prepare`/`loop`,
//! `MessageQueue` (2.0 is pure Java over synchronized/wait) and
//! `Handler` send/dispatch paths; an idle `loop()` spins until the
//! step limit because no second thread can notify it — plus bootstrap
//! `java.io.StringWriter`/`java.io.PrintWriter` (with
//! `Throwable.printStackTrace(PrintWriter)` writing only the header line),
//! bootstrap `android.util.Pair` (`first`/`second`, `create`, `equals`/
//! `hashCode` with the original NPE-on-null behavior), so the real
//! `android.text.TextUtils` helpers beyond `isEmpty`/`join`/`equals`
//! (`indexOf` char forms, `split`, `htmlEncode` including its API-5
//! backslash bug, `isDigitsOnly`, `writeToParcel`), the real
//! `android.util.Log` wrappers, and the real `android.os.Build`/
//! `android.os.Environment` statics execute unmodified — plus bootstrap
//! `java.util.Locale` (language/country/variant parts,
//! predefined constants, cached default, ISO lists), `java.util.Calendar`
//! with `java.util.TimeZone` (civil-date field math in UTC/fixed offsets,
//! `add`/`roll`/`set` in both arities, leap-year and bounds helpers),
//! `java.nio.ByteBuffer`/`ByteOrder` (allocate/wrap, relative + absolute
//! typed access honoring endianness, cursor ops, `BufferUnderflow`/
//! `BufferOverflow` as catchable exceptions, scaled typed views),
//! bootstrap `java.util.BitSet` (64-bit-word capacity growth, range
//! set/clear/flip, subrange `get`, Harmony `hashCode` fold, catchable
//! `IndexOutOfBoundsException`), bootstrap `java.util.TreeMap`/
//! `java.util.TreeSet` (comparator or natural ordering, range snapshot
//! views, `Collections.reverseOrder()`), bootstrap `java.util.EnumMap`/
//! `java.util.EnumSet` + `Class.getEnumConstants()`/`isEnum()`, bootstrap
//! `java.util.Observable`/`java.util.Observer`, bootstrap
//! `java.util.Formatter` (all ctors, closed-state exceptions), and `java.lang.Class` reflection (`newInstance`, `isPrimitive`,
//! `isAssignableFrom`, `getMethod(s)`/`getConstructor(s)`/`getField(s)`
//! with `Method.invoke`/`Constructor.newInstance`/`Field` get/set —
//! primitive results stay unboxed `Outcome` words rather than boxed
//! objects), bootstrap `java.util.Random` (the exact 48-bit LCG, so
//! seeded sequences match the reference implementation bit for bit,
//! plus polar-method `nextGaussian`), bootstrap `java.util.UUID`
//! (RFC 4122 formatting/parsing, v3 name-based UUIDs via a Rust MD5,
//! v4 random UUIDs from the VM rng, v1 field accessors) and
//! `java.security.SecureRandom` (inherits the `Random` LCG; its
//! `nextBytes` is driven by the VM rng), plus dex-native graphics overlays
//! (`Color`, `Matrix`, `Path`, `Region`, `PathMeasure`, `Paint` with
//! stroking, `Shader`/gradient subclasses with local matrices,
//! `ComposeShader`, `*ColorFilter`s, `*Xfermode`s, the Paint accessories
//! `*PathEffect`/`*MaskFilter`/`LayerRasterizer`/`PaintFlagsDrawFilter`,
//! `Camera` (Sk3DView stack), `Typeface`, `Interpolator` (SkInterpolator
//! key-frame engine), `Bitmap` (per-config pixel storage, PNG compress,
//! parcel round-trip), `BitmapFactory` (PNG decode), `BitmapShader`,
//! a raster `Canvas` subset (CTM/clip/save-restore state plus
//! point-sampled draw ops with PorterDuff blending), `NinePatch`
//! (chunk parsing and segment-mapped draws sharing the Canvas raster
//! path) and `Picture` (structured op recording replayed under the
//! target CTM/clip, with a serialized stream form),
//! whose native handles are heap objects
//! mirroring the Skia stores), plus
//! arrays and exception dispatch: `throw` plus VM-raised exceptions
//! (arithmetic, NPE, array bounds, cast, negative size) converted to
//! Java objects (`java.lang.ArithmeticException` etc., with
//! `Throwable.detailMessage`) and dispatched through tries/catch
//! handlers in the current frame, propagating across frames as
//! `UncaughtException(handle)` until caught or reaching the host.
//! GC and full libcore are still ahead.

use asteroid_dex::opcode::{decode, mnemonic, DecodeError};
use asteroid_dex::{CodeItem, DexError, DexFile, EncodedValue, ACC_STATIC};
pub use asteroid_binder::{Binder, BinderDriver, FlatBinderObject, Parcel, ServiceManager};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

/// Instructions one method activation may run before the VM reports
/// StepLimitExceeded (runaway-loop guard; Dalvik has none). 1M broke
/// real work such as Market 2's Java TLS handshake and catalogue
/// parse in AsyncTask. ANDROID2_STEP_LIMIT overrides it.
pub const DEFAULT_STEP_LIMIT: u64 = 100_000_000;

#[inline]
fn step_limit() -> u64 {
    static LIMIT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *LIMIT.get_or_init(|| {
        std::env::var("ANDROID2_STEP_LIMIT")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|v| *v > 0)
            .unwrap_or(DEFAULT_STEP_LIMIT)
    })
}

mod bigint;
mod bigdec;
mod java_math;
mod nio;
mod zipfile;
mod localtime;
pub use localtime::{tz_value, use_local_time};
mod jni;

/// Sleep on the VM thread without holding the VM lock, so that native
/// threads of the app waiting to call into Java can run meanwhile.
/// A2_ALLOW_PTRACE=1: let a debugger attach without being the parent
/// (sampling native stacks with `gdb -p` when perf is not allowed).
/// Map keys resolved for one iget/iput field reference.
pub(crate) struct ResolvedFieldKeys {
    exact: object::FieldKey,
    owner: Option<object::FieldKey>,
}

pub fn allow_debugger_attach() {
    if crate::env_set!("A2_ALLOW_PTRACE") {
        #[cfg(target_os = "linux")]
        unsafe {
            libc::prctl(libc::PR_SET_PTRACER, libc::PR_SET_PTRACER_ANY as libc::c_ulong, 0, 0, 0);
        }
    }
}

/// Run host code that waits (touch input...) without holding the VM lock:
/// native threads of the apps keep calling into Java meanwhile.
pub fn unlocked<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
    return native::gil::unlocked(f);
    #[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
    f()
}

pub fn idle_sleep(d: std::time::Duration) {
    #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
    native::gil::idle_sleep(d);
    #[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
    std::thread::sleep(d);
}
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
pub(crate) mod native;
#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
pub(crate) mod native {
    //! Stubs armv7 (S3 mini): sin enlazador nativo todavia; las apps
    //! Java funcionan igual y el codigo nativo no se finge.
    pub(crate) mod bionic_abi { pub(crate) fn release_flocks() -> usize { 0 } }
    pub(crate) mod gil { pub fn is_vm_thread() -> bool { true } }
    pub fn mutf8(units: &[u16]) -> Vec<u8> {
        let mut out = Vec::new();
        for &u in units {
            if u == 0 { out.extend_from_slice(&[0xC0, 0x80]); }
            else if u < 0x80 { out.push(u as u8); }
            else if u < 0x800 { out.push(0xC0 | (u >> 6) as u8); out.push(0x80 | (u & 0x3F) as u8); }
            else { out.push(0xE0 | (u >> 12) as u8); out.push(0x80 | ((u >> 6) & 0x3F) as u8); out.push(0x80 | (u & 0x3F) as u8); }
        }
        out
    }
}
#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
impl Vm {
    pub(crate) fn ndk_main_thread(&self) {}
    pub(crate) fn ndk_tick(&mut self) -> bool { false }
    pub(crate) fn surface_ready(&mut self, _holder: u32) -> bool { true }
    pub(crate) fn native_activity_lifecycle(&mut self, _act: u32, _method: &str) -> Result<(), VmError> { Ok(()) }
    pub(crate) fn native_touch(&mut self, _phase: u8, _x: i32, _y: i32) -> bool { false }
}

mod x509;
mod object;
pub use object::*;

mod android;
#[cfg(feature = "sqlite")]
mod sqlite;
mod api17;
mod calls17;
mod lock;
pub mod pool;
pub mod record;
pub mod phone;
pub mod wifi;
mod wifi17;
pub mod update;
/// ¿Está puesta esta variable de pruebas? Se mira una vez: buscarla en el
/// entorno en cada llamada se notaba en el móvil.
#[macro_export]
macro_rules! env_set {
    ($name:literal) => {{
        static SET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *SET.get_or_init(|| std::env::var_os($name).is_some())
    }};
}

mod background;
pub mod brightness17;
pub mod crash;
pub mod elems;
mod gestures17;
pub mod camera;
mod liquid;
pub mod shade_glass;
mod dialogs17;
mod layoutwatch17;
mod photos17;
pub(crate) mod pictures17;
mod animators17;
mod intent_xml;
pub mod profiler;
pub mod power;
mod screen;
pub use lock::{DIALER_PACKAGE, LOCK_PACKAGE};
mod home;
pub use home::{follows_system_theme, HOME_PACKAGE, BROWSER_PACKAGE};
mod sysapps;
pub mod spaces;
pub mod web17;
pub(crate) mod web;
pub(crate) mod compat;
mod sparse;
mod trust;
mod apksig;
mod digest;
mod broadcasts17;
mod values17;
mod loopers17;
mod textio17;
mod lrucache;
mod providers17;
pub use providers17::ProviderDecl;
mod extras;
mod pending17;
mod serial17;
mod users17;
mod intents17;
mod services17;
mod signatures17;
pub use services17::ServiceState;
pub mod accounts17;
mod asynctask;
mod forms;
mod sync17;
mod buffers;
mod bytes;
mod platform17;
mod rects;
mod display17;
mod keys17;
mod streams17;
mod tint17;
mod background17;
mod toolbar17;
mod storage17;
mod helpers17;
mod media17;
mod touch17;
pub mod mapped;
mod api37;
pub mod material;
mod modern;
mod eclair;
mod installer;
mod sched;
mod jlocks;
mod netmon;
mod sockets;
mod messages;
mod classmap;
mod spans;
mod zlib;
mod json;
mod crypto;
pub mod shape;
pub use installer::{ApkSummary, PackageHost};
pub mod profile;

/// One app opening with its load times, for the ASTEROID bridge
/// (load-time testing on the Galaxy M11 and on the desktop).
#[derive(Debug, Clone)]
pub struct LaunchRecord {
    pub package: String,
    pub activity: String,
    /// Restored from a parked task (no onCreate).
    pub warm: bool,
    /// onCreate..onResume (or the restore path), ms.
    pub lifecycle_ms: f64,
    /// From the launch request to its first frame drawn, ms.
    pub first_frame_ms: Option<f64>,
    pub error: Option<String>,
    pub at_unix_ms: u64,
    pub started: std::time::Instant,
}
pub use profile::ApiProfile;
#[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64"))]
mod gpu;
pub mod gui;
pub mod inflate;
mod fast;
mod fields;
pub mod png;
mod bootstrap;
mod natives;
mod thread;
mod executor17;
mod fd17;
mod uri17;

fn clear_dirty(node: &mut gui::ViewNode) {
    node.dirty_rect = None;
    for child in &mut node.children { clear_dirty(child); }
}

/// Las pruebas que cambian el perfil, global en el proceso, van por turnos.
#[cfg(test)]
pub(crate) fn profile_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

mod cpu_abi;
mod dom;
mod message_format;
pub mod http;
mod java17;
mod velocity;
mod json17;
mod nio17;
#[cfg(feature = "tls")]
mod tls17;
mod reflect;
mod timefmt;
mod unicode_data;
pub use thread::{MonitorRegistry, MonitorState, ThreadRegistry, JavaThread};

// types moved to object module
/// Per-thread execution context (stack frames, registers, current thread ID).
/// Each Java thread has its own execution context.
#[derive(Debug)]
pub struct ThreadContext {
    /// Current thread ID (handle to java.lang.Thread object).
    pub current_thread: u32,
    /// Stack frames for this thread, used as GC roots.
    pub(crate) frame_roots: Vec<FrameRoot>,
    /// Pending exception for this thread.
    pub exception: u32,
    /// Result of last method call (for return value passing).
    pub result: u32,
    /// Wide result for long/double returns.
    pub result_wide: i64,
}

impl ThreadContext {
    pub fn new(current_thread: u32) -> Self {
        Self {
            current_thread,
            frame_roots: Vec::new(),
            exception: 0,
            result: 0,
            result_wide: 0,
        }
    }
}

/// Registros vivos de una llamada en curso, para el recolector.
#[derive(Debug)]
pub(crate) struct FrameRoot { regs: *const u32, len: usize, exception: u32 }
// SAFETY: solo se lee con el turno de la VM, y `Unroot` lo quita antes de
// que el banco de registros se libere.
unsafe impl Send for FrameRoot {}
unsafe impl Sync for FrameRoot {}

impl FrameRoot {
    fn handles(&self) -> impl Iterator<Item = u32> + '_ {
        // SAFETY: ver arriba; el banco no cambia de sitio durante la llamada.
        (0..self.len).map(|i| unsafe { self.regs.add(i).read() }).chain(Some(self.exception))
    }
}

/// Quita la raíz de una llamada al salir, también si acaba en pánico.
struct Unroot { vm: *mut Vm, thread: u32, slot: usize }
impl Drop for Unroot {
    fn drop(&mut self) {
        // SAFETY: vive dentro de `execute_code_inner`, que tiene el `&mut Vm`.
        let vm = unsafe { &mut *self.vm };
        if let Some(ctx) = vm.thread_contexts.get_mut(&self.thread) {
            if self.slot < ctx.frame_roots.len() { ctx.frame_roots.swap_remove(self.slot); }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct TraceFrame { method: &'static fields::MethodName, pc: u32 }

impl TraceFrame {
    fn new(class: &str, name: &str, signature: &str) -> TraceFrame {
        TraceFrame { method: fields::MethodName::new(class, name, signature), pc: 0 }
    }
    pub(crate) fn class_name(&self) -> &str { &self.method.class }
    pub(crate) fn method_name(&self) -> &str { &self.method.name }
}

/// Shared VM state (heap, classes, monitors, thread registry).
/// This is the global state shared across all threads.
/// One installed package known to PackageManager.
/// One AppWidget provider declared by an installed package
/// (receiver with APPWIDGET_UPDATE + android.appwidget.provider
/// meta-data; sizes/layout from its appwidget-provider XML).
#[derive(Debug, Clone)]
pub struct WidgetProvider {
    pub class_name: String,
    pub label: String,
    pub min_width: i32,
    pub min_height: i32,
    pub initial_layout: u32,
}

/// Typed `<meta-data android:value|android:resource>` of a manifest.
#[derive(Debug, Clone, PartialEq)]
pub enum MetaValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    Str(String),
    /// `android:resource`: el identificador tal cual.
    Res(u32),
    /// `android:value="@…"`: Android entrega el valor del recurso.
    Ref(u32),
}

#[derive(Debug, Clone)]
pub struct InstalledPackage {
    pub package: String,
    pub label: String,
    /// Real launcher icon pixels decoded from the APK, if any.
    pub icon: Option<gui::GuiImage>,
    /// Fully qualified LAUNCHER activity class, if any.
    pub launcher_activity: Option<String>,
    /// Fully qualified HOME activity class, if any.
    pub home_activity: Option<String>,
    pub widget_providers: Vec<WidgetProvider>,
    /// minSdkVersion del manifiesto (None = no declarado).
    pub min_sdk: Option<i32>,
    /// targetSdkVersion del manifiesto (None = no declarado).
    pub target_sdk: Option<i32>,
}

impl InstalledPackage {
    /// Perfil con el que el sistema abre esta app, automático
    /// desde su manifiesto. El usuario no elige nada.
    pub fn api_profile(&self) -> ApiProfile {
        ApiProfile::for_app(self.min_sdk, self.target_sdk)
    }
}

/// A notification posted by an app through NotificationManager,
/// held by the SystemUI of the port until cancelled/cleared.
#[derive(Debug, Clone)]
pub(crate) struct PostedNotification {
    pub tag: String,
    pub id: i32,
    pub package: String,
    pub item: gui::NotificationItem,
    pub content_intent: u32,
    pub delete_intent: u32,
    pub flags: i32,
}

/// Dialog currently shown (AlertDialog/ProgressDialog drawn by the
/// port; button/item listeners are the app's own objects).
#[derive(Debug, Clone)]
pub(crate) struct ActiveDialog {
    pub handle: u32,
    /// Actividad dueña: el diálogo solo se ve cuando está delante.
    pub owner: u32,
    pub item: gui::DialogItem,
    /// (which, DialogInterface.OnClickListener handle) per button.
    pub button_listeners: Vec<(i32, u32)>,
    pub item_listener: u32,
    pub cancelable: bool,
    pub dismiss_listener: u32,
    pub cancel_listener: u32,
}

/// Activity history, most recent first. Entries can outlive parked instances.
#[derive(Debug, Clone)]
pub(crate) struct RecentTask {
    pub package: String,
    pub descriptor: String,
    pub label: String,
    pub preview: Option<std::sync::Arc<gui::GuiImage>>,
}

/// Options/context menu currently open.
#[derive(Debug, Clone)]
pub(crate) struct ActiveMenu {
    pub panel: gui::MenuPanel,
    pub item_handles: Vec<u32>,
    pub activity: u32,
}

/// One cell of a real cursor row (SQLite / MatrixCursor / provider).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CursorCell {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

/// Rows behind a Cursor object handle.
#[derive(Debug, Clone)]
pub(crate) struct CursorData {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<CursorCell>>,
    pub pos: i32,
}

/// Open SQLite database behind a SQLiteDatabase handle.
#[cfg(feature = "sqlite")]
pub(crate) struct DbHandle {
    pub conn: rusqlite::Connection,
    pub path: String,
    /// Objeto cuyo monitor da el turno de escritura.
    pub lock: u32,
    /// Transacciones abiertas, la exterior primero.
    pub tx: Vec<sqlite::TxFrame>,
    /// Aperturas vivas de la misma ruta.
    pub opens: u32,
    pub wal: bool,
    pub read_only: bool,
}

/// One activity declared by an installed package (manifest data the
/// host registered): descriptor plus intent-filter surface used by
/// ActivityManager resolution across packages.
#[derive(Debug, Clone)]
pub struct PackageActivity {
    pub descriptor: String,
    pub actions: Vec<String>,
    pub categories: Vec<String>,
    pub mime_types: Vec<String>,
}

/// Runtime of one installed package: its DEX (already loaded into
/// the VM), Application class, activities and resources. Resources
/// move in/out as its activities become foreground/background.
pub(crate) struct PackageRuntime {
    /// Perfil de la VM para esta app, fijado al instalarla
    /// desde minSdk/targetSdk; se aplica al abrirla/volver a ella.
    pub profile: ApiProfile,
    pub dex_id: usize,
    pub application: String,
    pub activities: Vec<PackageActivity>,
    pub services: Vec<PackageActivity>,
    pub resources: Option<Box<dyn gui::ResourceProvider>>,
    pub app_handle: u32,
}

/// One entry of the activity stack (ActivityManager). The foreground
/// record's content view/title/resources live in the Vm fields; a
/// background record keeps its own saved copies here.
pub(crate) struct ActivityStackRecord {
    pub handle: u32,
    pub package: String,
    pub descriptor: String,
    pub content_view: Option<gui::ViewNode>,
    /// Its own android.view.Window, DecorView and content frame
    /// (each Activity has its own window in Android).
    pub window: [u32; 3],
    pub window_title: String,
    pub resources: Option<Box<dyn gui::ResourceProvider>>,
    pub request_code: i32,
    pub result_code: i32,
    pub result_data: u32,
    pub finishing: bool,
    /// La tarea a la que pertenece mientras está guardada: el objeto de su
    /// primera pantalla. Al volver a la app vuelve la tarea entera.
    pub task: u32,
    /// Tema con el que se creó; si ha cambiado, se rehace al volver a verla.
    pub night: bool,
}

/// State behind the system services (getSystemService). Declared
/// fixed values where the port has no hardware; real storage where
/// the service is pure software (clipboard, volumes, alarms...).
#[derive(Debug, Clone, Default)]
pub(crate) struct SystemServices {
    pub clipboard_text: String,
    pub audio_volumes: std::collections::HashMap<i32, i32>,
    pub audio_mode: i32,
    pub ringer_mode: i32,
    pub alarms: Vec<(i32, i64, u32)>, // (type, trigger_ms, pending_intent)
    pub wakelocks_held: i32,
    pub last_render_height: i32,
    pub media_players: std::collections::HashMap<u32, MediaPlayerState>,
    pub wallpaper_dims: (i32, i32),
    pub expandable_expanded: std::collections::HashMap<u32, Vec<i32>>,
    /// Running bound/started services: "package/descriptor" ->
    /// (service handle, binder handle).
    pub running_services: std::collections::HashMap<String, (u32, u32)>,
    /// Registered broadcast receivers: (receiver, actions).
    pub receivers: Vec<(u32, Vec<String>)>,
    /// Delayed Handler messages: (due, handler, message, runnable).
    /// Exactly one of message/runnable is non-zero.
    pub message_queue: Vec<(std::time::Instant, u32, u32, u32)>,
    pub net: netmon::NetState,
    /// AsyncTasks queued by execute(): (task, params). One runs
    /// per poll_system_services call so the UI paints and touch
    /// is processed between tasks instead of freezing for the
    /// whole batch (Market 2 icon/catalogue downloads on M11).
    pub async_tasks: Vec<(u32, u32)>,
    /// Last AsyncTask run, for 100 ms pacing between tasks.
    pub async_last_run: Option<std::time::Instant>,
    /// A view called requestLayout(): next render runs a layout
    /// pass (onLayout) even if bounds did not change.
    pub layout_requested: bool,
    /// Pasadas de disposición pendientes tras cambiar el tamaño de la pantalla.
    pub resize_passes: u8,
    /// Handles that called requestLayout()/addView/removeView:
    /// only these get a forced onLayout pass, not every custom
    /// view in the tree (global forcing made ES rebind forever).
    pub layout_dirty: Vec<u32>,
    /// ViewTreeObserver listeners: (kind, listener handle).
    pub tree_observers: Vec<(String, u32)>,
    /// App que registró cada observador: solo se avisa a la que se ve.
    pub tree_observer_app: std::collections::HashMap<u32, String>,
    pub dispatching_tree_observers: bool,
    /// Algo se desplazó: toca avisar a los OnScrollChangedListener.
    pub tree_scrolled: bool,
    /// SurfaceHolder callbacks pending surfaceCreated dispatch
    /// (after onResume, like Android): (callback, holder).
    pub surface_callbacks: Vec<(u32, u32)>,
    /// BackupManager.dataChanged() calls, package names in call
    /// order. No backup transport exists in the port, so the
    /// request is recorded and declared, never restored from.
    pub backup_data_changed: Vec<String>,
    /// DropBoxManager entries, append-only in arrival order.
    pub dropbox_entries: Vec<DropBoxEntryState>,
    /// DownloadManager registry: enqueued downloads stay
    /// STATUS_PENDING (no download engine runs them yet, and
    /// that is declared in the framework log at enqueue time).
    pub downloads: Vec<DownloadState>,
    pub next_download_id: i64,
}

/// One DropBoxManager entry (addText/addData/addFile).
#[derive(Debug, Clone, Default)]
pub(crate) struct DropBoxEntryState {
    pub tag: String,
    pub time_ms: i64,
    pub data: Vec<u8>,
    pub flags: i32,
}

/// One DownloadManager registry row (enqueue/query/remove).
#[derive(Debug, Clone, Default)]
pub(crate) struct DownloadState {
    pub id: i64,
    pub uri: String,
    pub title: String,
    pub description: String,
    pub mime_type: String,
    pub status: i32,
    pub reason: i32,
    pub total_bytes: i64,
    pub downloaded_bytes: i64,
    pub last_modified_ms: i64,
    pub local_uri: String,
}

#[derive(Debug, Clone)]
pub(crate) struct MediaPlayerState {
    pub path: String,
    pub duration_ms: i32,
    pub playing: bool,
    pub started_at: Option<std::time::Instant>,
    pub base_position_ms: i32,
    pub prepared: bool,
    pub completion_listener: u32,
    pub prepared_listener: u32,
    pub error_listener: u32,
    pub looping: bool,
}

thread_local! { static TRACE_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

#[derive(Clone, Copy)]
struct DrawerDrag {
    owner: u32,
    grab: i32,
    top: i32,
    bottom: i32,
}

pub struct Vm {
    drawer_drag: Option<DrawerDrag>,
    /// Custom canvas of the moving drawer content, scoped to one drag.
    drawer_canvas: Option<(u32, gui::GuiImage)>,
    dex: Arc<DexFile>,
    /// Every DEX loaded into this VM (index 0 = first app). Classes
    /// from later packages resolve references against their own DEX.
    dexes: Vec<Arc<DexFile>>,
    /// Heap of all objects. Handles are 1-based indices into this vec
    /// (0 = null); GC sweeps in place (`<freed>` slots) instead of
    /// compacting so handles stay valid.
    heap: Vec<Object>,
    /// Handle of the `java.lang.Thread` object for the thread currently
    /// executing on this VM (single-threaded model; 0 = none set).
    current_thread: u32,
    /// In-process service manager backed by a binder driver: maps service
    /// names to exported binder handles, and routes `android.os.Binder.transact`
    /// to local binder objects and proxy handles (Phase 4 binder integration).
    service_manager: ServiceManager,
    /// Per-thread execution state (register frames as GC roots, pending
    /// exception, move-result values). Keyed by Java thread id. The thread
    /// identified by `current_thread` is the one whose frames are active.
    thread_contexts: object::FxMap<u32, ThreadContext>,
    classes: classmap::ClassMap,
    /// Clases de app cuyas constantes estáticas ya están puestas.
    statics_ready: std::collections::HashSet<String, object::FxBuild>,
    statics: fields::StaticMap<u32>,
    statics_wide: fields::StaticMap<u64>,
    fast: fast::Caches,
    /// Clases de los DEX que ya ponía el framework: (DEX, índice).
    shadowed: object::FxMap<String, (usize, usize)>,
    /// Lo que cada DEX nombra del framework, por orden de carga.
    /// DEX ya mirados en `register_modern_auto_refs`.
    auto_refs_seen: usize,
    /// Primera constante de cada tipo y cuántas había al buscarla.
    first_constants: HashMap<String, (usize, Option<(String, String, String)>)>,
    /// Lo que nombran las apps y aún no es del framework.
    auto_refs_left: modern::FrameworkRefs,
    /// Lo que esperan ahora mismo los hilos parados (`sched::wake_polls`).
    polling: Vec<u32>,
    /// `is_instance` ya resueltos (clase, tipo) y su generación.
    assignable: std::cell::RefCell<(u64, object::FxMap<(usize, usize), bool>)>,
    /// Forma de los objetos de cada clase, con la generación en que se hizo.
    class_shapes: object::FxMap<usize, (u64, &'static fields::Shape)>,
    class_objects: object::FxMap<String, u32>,
    output: String,
    resources: HashMap<String, Vec<u8>>,
    resource_roots: Vec<std::path::PathBuf>,
    monitors: MonitorRegistry,
    thread_registry: ThreadRegistry,
    rng_state: u64,
    runtime: u32,
    initialized: std::collections::HashSet<String, object::FxBuild>,
    /// Clase -> hilo (`monitor_tid`) que está ejecutando su `<clinit>`.
    initializing: std::collections::HashMap<String, u32, object::FxBuild>,
    /// Hilo -> clase cuya inicialización, en otro hilo, está esperando.
    init_waits: std::collections::HashMap<u32, String, object::FxBuild>,
    /// Hilo (monitor_tid) → monitor que espera.
    monitor_waits: std::collections::HashMap<u32, u32>,
    system_props: HashMap<String, String>,
    default_locale: u32,
    boot_instant: std::time::Instant,
    headless: bool,
    /// In-memory `/dev/log/events` ring: complete logger_entry +
    /// payload records in write order (see native_event_log_fn).
    event_log: Vec<Vec<u8>>,
    trace_frames: Vec<TraceFrame>,
    /// Java call depth guard: recursion must raise a catchable
    /// error, never overflow the native Rust stack.
    pending_trace: Option<TraceFrame>,
    /// Ordered record of Android framework calls the app made that the
    /// host handled or refused (setContentView, Log, missing GUI...).
    /// Evidence, not decoration: milestone reports quote this verbatim.
    framework_log: Vec<String>,
    /// Resolved-method cache: (class,name,sig) -> (declaring, method).
    /// Invoke is the interpreter hot path; walking the superclass
    /// chain with linear method scans per call made app opens take
    /// seconds on the M11.
    /// Por cada DEX, el primero de su app (ver spaces.rs).
    dex_groups: Vec<usize>,
    method_cache: std::cell::RefCell<object::FxMap<u64, Vec<((String, String, String), Option<(String, MethodInfo)>)>>>,
    /// DEX-declared interfaces by class (is_instance / default methods).
    dex_interfaces: object::FxMap<String, Vec<String>>,
    /// Parked tasks (multitasking): activities kept alive after
    /// Home, keyed by package, restored without onCreate.
    parked_tasks: Vec<ActivityStackRecord>,
    /// Calling Java threads suspended by nested cooperative Thread.start.
    inline_thread_parents: Vec<u32>,
    /// Exception currently being raised/unwound (GC root).
    pending_exception: u32,
    /// Most recently allocated object (GC root until the caller
    /// stores it somewhere reachable). Separate from
    /// pending_exception: overwriting that on every allocation
    /// swept the real exception being unwound, so errors
    /// described themselves as <freed> (ES SwitchCompat).
    last_alloc: u32,
    /// Ring of recently allocated handles, GC roots: host code
    /// holds fresh objects in Rust locals while filling them
    /// (File.listFiles array, String.split array, HashMap in
    /// SharedPreferences.getAll) and the next allocation's GC
    /// swept them before they reached a Java register/field.
    /// Bounded: older entries roll off once stored reachable.
    recent_allocs: Vec<u32>,
    spurious_waits: u32,
    /// Bound appWidgetId -> (package, provider class).
    app_widgets: std::collections::HashMap<i32, (String, String)>,
    /// sun.misc.Unsafe field offsets: offset = index+1 into this registry
    /// (real field keys, so CAS/volatile access hits the actual field).
    unsafe_offsets: Vec<FieldKey>,
    /// appWidgetId -> (host view handle, provider package): where
    /// AppWidgetManager.updateAppWidget applies RemoteViews.
    widget_hosts: std::collections::HashMap<i32, (u32, String)>,
    /// View.animate() animators waiting for the next frame.
    pending_view_animators: Vec<u32>,
    /// Package of the app being run (set by the host from the manifest).
    package_name: Option<String>,
    /// Packages installed on this system (host-registered from real
    /// APK manifests). PackageManager answers from this registry;
    /// empty means only the running package is known.
    installed_packages: Vec<InstalledPackage>,
    /// Host APK file of each package: ApplicationInfo.sourceDir
    /// ("/data/app/<pkg>/base.apk") resolves here, and split APKs
    /// (split_*.apk) beside it become splitSourceDirs.
    package_apks: HashMap<String, std::path::PathBuf>,
    /// ABI de cada paquete ya mirado y la de la app en primer plano.
    package_abis: HashMap<String, &'static str>,
    app_abi: &'static str,
    /// package -> (component class, "" = <application>) -> meta-data.
    /// Estado que cada servicio declara en su manifiesto.
    pub(crate) service_states: HashMap<String, HashMap<String, ServiceState>>,
    pub(crate) component_meta: HashMap<String, Vec<(String, String, MetaValue)>>,
    /// Hay motor web y su capa de Android 17 está cargada.
    pub(crate) web_layer: bool,
    /// Los DEX que se están cargando usan esa capa.
    pub(crate) web_apps: bool,
    /// Lo mismo con las cuentas (`accounts17`).
    pub(crate) account_layer: bool,
    pub(crate) account_apps: bool,
    /// Y con la cámara (`camera`).
    pub(crate) camera_layer: bool,
    pub(crate) camera_apps: bool,
    /// App que tiene la cámara y desde cuándo no se la ve.
    pub(crate) camera_owner: Option<(String, Option<std::time::Instant>)>,
    pub(crate) background: background::Background,
    /// Vistas con posición, escala, giro o transparencia propios.
    pub(crate) moved_views: std::collections::HashSet<u32>,
    pub(crate) authenticators: HashMap<String, Vec<accounts17::Authenticator>>,
    /// Certificados que firman cada app, ya comprobados.
    pub(crate) package_signers: HashMap<String, Vec<Vec<u8>>>,
    pub(crate) app_uids: Vec<(String, u32)>,
    screen: screen::Screen,
    /// (class, name, type) of an instance-field reference -> declaring
    /// app class (see app_field_owner).
    field_owner_cache: std::cell::RefCell<object::FxMap<(String, String, String), Option<String>>>,
    /// iget/iput resolution per (dex, field index, high half): the map
    /// keys of the declaring class and of the referenced class, built
    /// once instead of on every executed instruction.
    field_key_cache: std::cell::RefCell<object::FxMap<(usize, u32, bool), Arc<ResolvedFieldKeys>>>,
    /// Hash index of large java.util.HashMap objects (handle -> index),
    /// see natives::MapIndex. Dropped on any mutation but put.
    pub(crate) map_index: object::FxMap<u32, natives::MapIndex>,
    /// Pre-decoded bytecode per method body: (insns address, length) ->
    /// (copy of the insns to validate the address, instruction at each
    /// code unit). Decoding every executed instruction again was a
    /// quarter of the interpreter's time.
    decoded_code: object::FxMap<usize, Arc<fast::Code>>,
    /// java.util.zip.ZipFile archives, read once per host path.
    zip_archives: HashMap<std::path::PathBuf, std::sync::Arc<zipfile::ZipArchive>>,
    /// Host APK resources (layout inflation, strings) for the GUI.
    resource_provider: Option<Box<dyn gui::ResourceProvider>>,
    /// Inflated content view tree (setContentView), if any.
    content_view: Option<gui::ViewNode>,
    /// Window title set by the Activity / host.
    window_title: String,
    status_bar: bool,
    /// Perfil de API efectivo de la app en primer plano. No
    /// hay interruptor visible: el sistema lo aplica solo al
    /// abrir/volver a cada app según su manifiesto.
    api_profile: ApiProfile,
    /// Apps que han creado objetos del framework (ver `stamp_owner`).
    owner_ids: Vec<String>,
    /// Declared battery/signal/wifi levels for the original Froyo
    /// status icons (no radio/battery hardware behind them yet).
    status_state: gui::StatusBarState,
    /// Ya se sabe si el cargador está puesto (ver power.rs).
    power_known: bool,
    charge_anim: Option<gui::ChargeAnim>,
    /// El menú de apagado en pantalla; sigue un momento al cerrarse.
    power_panel: Option<gui::PowerPanel>,
    /// Notifications posted by apps (NotificationManager), in
    /// posting order; drawn in the classic white status bar/shade.
    notifications: Vec<PostedNotification>,
    /// Notification shade (cortina) currently pulled down.
    shade_open: bool,
    /// Cuánto ha bajado la cortina (0 cerrada, 1 hasta abajo): sigue
    /// al dedo durante el arrastre y se asienta al soltar.
    shade_fraction: f32,
    /// Arrastre de la cortina: (x, y de inicio, fracción inicial,
    /// gesto ya capturado, última y, último instante, velocidad px/s).
    shade_drag: Option<(i32, i32, f32, bool, i32, std::time::Instant, f32)>,
    /// Asentamiento tras soltar: (desde, hasta, inicio).
    shade_anim: Option<(f32, f32, std::time::Instant)>,
    /// El dedo tiene cogida la barra de brillo.
    brightness_held: bool,
    /// White navigation bar at the bottom (SystemUI, v15):
    /// back/home/recents, content laid out above it.
    nav_bar: bool,
    /// Navigation button under the finger: (button, press time,
    /// long press already fired).
    nav_press: Option<(gui::NavButton, std::time::Instant, bool)>,
    /// Dónde se puso el dedo en la zona de gestos.
    nav_press_at: (i32, i32),
    /// Recents panel currently open above the navigation bar.
    recents_open: bool,
    /// Android 2 power menu (long press on Power) and its choice.
    power_menu: bool,
    power_action: Option<gui::PowerAction>,
    /// Android 2.2 lock screen while shown, and its last frame key.
    keyguard: Option<gui::Keyguard>,
    keyguard_key: u64,
    /// La app de bloqueo mientras se ve (ver lock.rs).
    lock_app: Option<lock::LockApp>,
    lock_app_broken: bool,
    /// Llamada que ya se ha enseñado.
    call_seen: Option<(u8, phone::CallState)>,
    ongoing_call: Option<calls17::Ongoing>,
    /// Vista del launcher que tiene el dedo, y si le falta saber el tema.
    home_target: u32,
    /// Vista que lleva el dedo arrastrado y las que tiene por encima.
    drag_target: (u32, Vec<u32>),
    /// Vistas a las que se ha pedido no quitar el dedo durante este gesto.
    drag_kept: HashSet<u32>,
    gestures: HashMap<u32, gestures17::Gesture>,
    /// Vista web que tiene el dedo encima, dónde estaba y cuándo bajó.
    web_target: u32,
    /// Vista que recibe el texto con su propia conexión.
    text_served: u32,
    web_last: (i32, i32),
    touch_down_at: i64,
    home_theme_changed: bool,
    /// App tocada en el launcher cuyo código aún se está cargando.
    launch_when_ready: Option<String>,
    /// Nombre en español de las apps que lo traen (paquete -> nombre).
    pub(crate) labels_es: HashMap<String, String>,
    lock_pending: Vec<lock::PendingStart>,
    /// Recent activities, most recent first (recents panel).
    recent_tasks: Vec<RecentTask>,
    pub(crate) active_dialog: Option<ActiveDialog>,
    /// Diálogos de actividades que no están delante.
    pub(crate) hidden_dialogs: Vec<ActiveDialog>,
    /// Diálogos con contenido propio (`dialogs17`).
    pub(crate) windows: Vec<dialogs17::Window>,
    /// Vistas con `OnLayoutChangeListener`.
    pub(crate) layout_watch: Vec<u32>,
    /// Animadores en marcha: cuándo empezaron y cuánto duran (ms).
    pub(crate) animators17: std::collections::HashMap<u32, (std::time::Instant, u64)>,
    pub(crate) active_menu: Option<ActiveMenu>,
    pub(crate) keyboard_open: bool,
    /// System search dialog (Activity.onSearchRequested):
    /// (searchable activity handle, query being typed).
    pub(crate) search_dialog: Option<(u32, String)>,
    /// Menu items collected while onCreateOptionsMenu runs: (item handle, id, title).
    pub(crate) building_menu: Option<Vec<(u32, i32, String)>>,
    pub(crate) main_looper: u32,
    /// Last rendered framebuffer width (shade hit-testing).
    last_render_width: i32,
    /// Display size in px and density (v13). Default host
    /// 320x480 density 1.0 (mdpi); Galaxy M11 set_display
    /// (720, 1560, 2.0) before boot so Display/DisplayMetrics,
    /// dimens and inflation all agree. 360x780dp logical.
    display_width: i32,
    display_height: i32,
    density: f32,
    /// Fingerprint of the last rendered frame + its size/density;
    /// render_gui_if_needed skips the full render when nothing
    /// visible changed (idle desktop cost ~0 instead of a full
    /// 720x1560 software render every 16ms).
    last_frame_fingerprint: Option<u64>,
    last_frame_size: (usize, usize, u32),
    force_render: bool,
    /// Último fotograma pintado en CPU por llevar cristal visible:
    /// si el modo cambia, hay que redibujar aunque la huella no.
    last_glass_cpu: bool,
    /// Cortina de cristal: lo preparado y la huella de la app de debajo.
    shade_glass: shade_glass::ShadeGlass,
    shade_base_print: u64,
    /// La app de debajo ya vale para lo que queda de gesto.
    shade_base_ready: bool,
    /// Se está dibujando la app sin cortina, para ponerla debajo.
    shade_base_pass: bool,
    /// Huella de la app en `last_frame`, si es una pantalla limpia.
    plain_frame_print: Option<u64>,
    shade_frames: Vec<Arc<gui::Framebuffer>>,
    /// `postInvalidateOnAnimation` dentro de `onDraw`: otro fotograma
    /// después del que se está dibujando.
    next_frame: bool,
    /// Last presented frame (system transition snapshot source).
    last_frame: Option<std::sync::Arc<gui::Framebuffer>>,
    fade_base: Option<Option<std::sync::Arc<gui::Framebuffer>>>,
    /// Píxeles de un fotograma anterior que ya nadie usa.
    /// Fotogramas ya sustituidos: cuando la pantalla los suelta se reutilizan.
    old_frames: Vec<Arc<gui::Framebuffer>>,
    /// Lienzos de onDraw para reutilizar.
    canvas_pool: Vec<Vec<u32>>,
    /// Canales y grupos de notificación: (paquete, clase, id).
    channels: HashMap<(String, &'static str, String), u32>,
    /// android:label de cada paquete cuando es un recurso.
    label_resources: HashMap<String, u32>,
    /// versionCode y versionName del manifiesto de cada paquete.
    package_versions: HashMap<String, (i32, String)>,
    /// Foreground descriptor at last frame; a change starts the
    /// Android 2 activity transition (slide/fade, 220ms).
    last_foreground: String,
    /// Activity launch being timed until its first frame.
    pending_launch: Option<LaunchRecord>,
    /// Last app launches with their load times (newest last).
    launch_records: std::collections::VecDeque<LaunchRecord>,
    /// Last frame render times (ms), for the bridge's perf report.
    frame_times: std::collections::VecDeque<f32>,
    transition: Option<(std::sync::Arc<gui::Framebuffer>, std::time::Instant, bool)>,
    /// Overlay (dialog/menu/shade/recents/keyboard) entry anim.
    overlay_key: String,
    overlay_since: Option<std::time::Instant>,
    /// Toast text currently shown, if any.
    toast_text: Option<String>,
    /// Qué Toast es y cuándo se va.
    toast_until: Option<(u32, std::time::Instant)>,
    /// Singleton android.content.res.Resources object handle.
    resources_object: u32,
    /// Inflated trees not attached to the content view (adapter
    /// rows before attachment, dialogs). Kept so findViewById /
    /// setText on row children work before the row is attached.
    detached_views: Vec<gui::ViewNode>,
    /// Handle of the focused EditText (host typing target), 0 = none.
    focused_view: u32,
    /// Reentrancy guard while adapter getView calls run app code.
    refreshing_adapters: bool,
    /// Handles held only by Rust locals during a host operation
    /// (adapter rows pulled out of the list while getView runs):
    /// GC roots for the duration, else a collection triggered by
    /// app code inside getView sweeps live convertView rows (ES
    /// drawer rows became <freed>).
    extra_gc_roots: Vec<u32>,
    /// Every handle ever assigned to a ViewNode. Inflated trees
    /// spend time only in Rust locals (finish_inflate, adapter
    /// rows, windows not yet added to the switcher) where the
    /// content/detached tree roots cannot see them; a GC there
    /// swept live views (<freed> ESViewStub) and the ES file
    /// window died mid-load. Detached trees are already kept
    /// for the session, so rooting view handles matches the
    /// existing lifetime model.
    view_handle_roots: Vec<u32>,
    /// Heap length at the last collection: GC runs on growth,
    /// not on every allocation past the threshold.
    last_gc_heap_len: usize,
    /// Bytes de imágenes y matrices pedidos desde la última recogida, y los
    /// que quedaron vivos en ella: pocas imágenes grandes no se ven al contar objetos.
    pub(crate) bytes_since_gc: usize,
    last_gc_bytes: usize,
    /// JNI-style local references: handles that Rust code (natives
    /// and host entry points) holds in locals. Each native call
    /// truncates back to its mark on return, so the collector can
    /// free unreachable arrays and collections safely.
    local_roots: Vec<u32>,
    /// Modificadores y anotaciones de clases de app ya consultadas.
    /// Ficheros abiertos por `RandomAccessFile`.
    raf_files: HashMap<u32, std::fs::File>,
    /// Movimientos seguidos por cada `VelocityTracker`.
    velocity: HashMap<u32, velocity::Tracker>,
    /// Sesiones TLS por SSLSocket.
    #[cfg(feature = "tls")]
    tls_sessions: HashMap<u32, tls17::TlsInfo>,
    /// Propiedades del sistema que la app ha cambiado.
    changed_props: HashSet<String>,
    class_meta: HashMap<String, (usize, Arc<reflect::ClassMeta>)>,
    /// True while the innermost activation is Rust (a native or the
    /// host), false while bytecode runs (its registers are rooted).
    rust_context: bool,
    /// Freed heap slots ready for reuse (handles are indices).
    free_slots: Vec<u32>,
    native_depth: u32,
    /// Nested startActivity depth guard.
    activity_depth: i32,
    /// Spans of Spannable text objects: text → (span, start, end, flags).
    /// Consulta de tema en curso (evita reentrar en theme_call).
    pub(crate) theme_busy: bool,
    /// setChecked/setEnabled… en curso, para refrescar una sola vez.
    pub(crate) state_busy: bool,
    pub(crate) text_spans: HashMap<u32, Vec<(u32, i32, i32, i32)>>,
    /// Singleton android.view.Window for the running Activity.
    window_object: u32,
    /// Modern profile: stable DecorView + android.R.id.content frame.
    decor_view: u32,
    content_frame: u32,
    /// Views already dispatched onAttachedToWindow (modern profile).
    attached_views: std::collections::HashSet<u32>,
    /// Choreographer frame callbacks: (due, callback handle).
    frame_callbacks: Vec<(std::time::Instant, u32)>,
    /// Framework methods auto-registered from DEX refs (Android 17).
    modern_auto_methods: HashSet<(String, String, String)>,
    /// Singleton LayoutInflater (AppCompat installs its factory here).
    layout_inflater_object: u32,
    /// Real bitmap pixels behind Bitmap handles (Canvas raster).
    #[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64"))]
    gl_surfaces: HashMap<u32, gpu::Surface>,
    pub(crate) bitmaps: HashMap<u32, gui::GuiImage>,
    /// Reusable Java handles only. Pixel storage and Canvas state are
    /// detached after every custom draw, including failed callbacks.
    draw_handles: Option<(u32, u32)>,
    /// Canvas handle -> target Bitmap handle.
    canvas_targets: HashMap<u32, u32>,
    /// Canvas handle -> matrix/clip/save stack (gui::Canvas2D).
    canvas_states: HashMap<u32, gui::Canvas2D>,
    /// El próximo lienzo de una vista se anota en vez de pintarse.
    record_canvas: bool,
    /// Path handle -> path commands/fill type.
    paths: HashMap<u32, gui::PathData>,
    /// Shader handle -> shader definition.
    shaders: HashMap<u32, gui::Shader>,
    /// ColorFilter / PathEffect / MaskFilter / Xfermode handles.
    color_filters: HashMap<u32, gui::ColorFilterKind>,
    path_effects: HashMap<u32, gui::PathEffectKind>,
    mask_filters: HashMap<u32, gui::MaskFilterKind>,
    xfermodes: HashMap<u32, gui::PorterDuffMode>,
    /// Matrix handle -> affine matrix.
    matrices: HashMap<u32, gui::Matrix2D>,
    /// Region handle -> clip region parts.
    regions: HashMap<u32, gui::ClipRegion>,
    /// Cursor rows behind Cursor handles.
    cursors: HashMap<u32, CursorData>,
    /// Parsed java.net.URI components by object handle.
    uri_parts: HashMap<u32, eclair::UriParts>,
    /// Host installer behind PackageManager.installPackage.
    package_host: Option<Box<dyn installer::PackageHost + Send>>,
    /// PackageParser results by Android path of the archive.
    archive_summaries: HashMap<String, installer::ApkSummary>,
    // ---- real Java threads (sched.rs) ----
    sched: Option<std::sync::Arc<sched::Sched>>,
    /// Per-thread fields of threads not holding the baton (key 0 =
    /// UI thread, else worker id). GC roots.
    parked: sched::ParkedMap,
    turn_keys: u32,
    worker_jobs: HashMap<u32, sched::Job>,
    /// Hilos con cola de mensajes propia.
    loopers: Vec<loopers17::LooperThread>,
    /// Finished AsyncTasks (task, result, ok) for the UI thread.
    async_done: Vec<(u32, u32, bool)>,
    /// Preferencias de sincronización de cada cuenta (Android 17).
    sync_choices: sync17::Choices,
    /// AsyncTasks waiting for a pool thread (task, params).
    async_queue: std::collections::VecDeque<(u32, u32)>,
    async_last_hidden: Option<std::time::Instant>,
    async_running: usize,
    /// publishProgress from workers (task, values) for the UI thread.
    async_progress: Vec<(u32, u32)>,
    /// IntentService con trabajo: intents por atender de cada uno.
    intent_queue: HashMap<u32, std::collections::VecDeque<u32>>,
    /// IntentService que ya acabaron, pendientes de onDestroy.
    intent_finished: Vec<u32>,
    /// Actividades dentro de onCreate/onStart/onResume ahora mismo.
    starting_depth: u32,
    /// startActivity y finish() pedidos entretanto (perfil Android 17):
    /// paquete, clase, intent, contexto y código; y actividades a cerrar.
    later_starts: Vec<(String, String, [u32; 2], i32)>,
    serial_readers: std::collections::HashSet<String>,
    pending_intents: Vec<u32>,
    /// Último startId de cada servicio.
    start_ids: HashMap<String, u32>,
    text_io: HashMap<u32, textio17::TextIo>,
    /// Proveedores del manifiesto de cada paquete y los que ya están creados.
    provider_decls: HashMap<String, Vec<ProviderDecl>>,
    providers: HashMap<(String, String), providers17::Running>,
    observers: Vec<providers17::Observing>,
    /// `DisplayManager.registerDisplayListener`.
    display_listeners: Vec<u32>,
    /// Permisos que pide y que define cada paquete, estos con su nivel.
    package_permissions: HashMap<String, (std::collections::HashSet<String>, Vec<(String, u32)>)>,
    /// Quién llama al código que corre en este hilo, si es otra app.
    binder_caller: Option<String>,
    broadcasts: std::collections::VecDeque<broadcasts17::Broadcast>,
    /// Receptores del manifiesto de cada paquete, con su estado.
    manifest_receivers: HashMap<String, Vec<(PackageActivity, ServiceState)>>,
    later_finishes: Vec<u32>,
    /// 0 on the UI thread, else the worker running (per thread).
    worker_id: u32,
    slice_deadline: Option<std::time::Instant>,
    /// Monitor owner id of the running thread (UI thread = 1).
    monitor_tid: u32,
    /// Estado de los candados de java.util.concurrent.
    jlocks: HashMap<u32, jlocks::JLock>,
    /// javax.crypto.Cipher inicializados.
    ciphers: HashMap<u32, crypto::CipherState>,
    yield_tick: u32,
    /// UI thread inside Object.wait(handle): (handle, notified).
    ui_waiting: Option<(u32, bool)>,
    /// LockSupport permits: Thread objects that were unparked and have
    /// not consumed the permit yet.
    park_permits: HashSet<u32>,
    /// Char-index caches of large strings (see natives::StrIndex).
    str_index: Vec<natives::StrIndex>,
    /// (owner activity or 0 = Application, ActivityLifecycleCallbacks).
    pub(crate) activity_callbacks: Vec<(u32, u32)>,
    /// BroadcastReceiver.getResultCode of the broadcast being delivered.
    broadcast_result_code: i32,
    /// Open SQLite databases behind SQLiteDatabase handles.
    #[cfg(feature = "sqlite")]
    databases: HashMap<u32, DbHandle>,
    /// SQLiteStatement y SQLiteQuery vivos.
    #[cfg(feature = "sqlite")]
    sql_programs: HashMap<u32, sqlite::Program>,
    /// Launcher favourites rows when built without the SQLite
    /// engine (Galaxy M11 init: no C cross toolchain for the
    /// bundled amalgamation). Same schema/seed as launcher.db,
    /// persisted as text under the data dir; None = not loaded.
    #[cfg(not(feature = "sqlite"))]
    favorites_store: Option<Vec<Vec<CursorCell>>>,
    /// Directory scanned as external media storage (MediaStore).
    media_dir: Option<std::path::PathBuf>,
    /// Data directory for databases/preferences (persistent).
    data_dir: Option<std::path::PathBuf>,
    storage_dir: Option<std::path::PathBuf>,
    /// ContentValues entries behind ContentValues handles.
    content_values: HashMap<u32, Vec<(String, CursorCell)>>,
    /// Runtime per installed package (cross-package startActivity).
    package_runtimes: HashMap<String, PackageRuntime>,
    /// Activity stack, foreground last (ActivityManager).
    activity_stack: Vec<ActivityStackRecord>,
    /// System-service state (clipboard, audio, alarms, ...).
    services: SystemServices,
}

impl std::fmt::Debug for Vm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vm")
            .field("heap_objects", &self.heap.len())
            .field("package_name", &self.package_name)
            .finish_non_exhaustive()
    }
}

/// Clases cuyos campos de instancia se nombran con holgura.
pub(crate) fn is_framework_name(c: &str) -> bool {
    ["Landroid/", "Ljava/", "Ljavax/", "Ldalvik/", "Lcom/android/", "Lorg/apache/", "Lorg/json/", "Lorg/xml/", "Lorg/w3c/", "Llibcore/", "Lsun/"]
        .iter()
        .any(|p| c.starts_with(p))
}

/// `f` sobre cada DEX, repartidos entre los núcleos.
pub(crate) fn each_dex<D: Sync, T: Send>(dexes: &[D], f: impl Fn(usize, &D) -> T + Sync) -> Vec<T> {
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(dexes.len());
    if workers < 2 { return dexes.iter().enumerate().map(|(i, d)| f(i, d)).collect(); }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<std::sync::Mutex<Option<T>>> = dexes.iter().map(|_| Default::default()).collect();
    std::thread::scope(|scope| {
        let (f, next, done) = (&f, &next, &done);
        for _ in 0..workers {
            scope.spawn(move || loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(d) = dexes.get(i) else { break };
                *done[i].lock().unwrap() = Some(f(i, d));
            });
        }
    });
    done.into_iter().map(|v| v.into_inner().unwrap().expect("DEX sin procesar")).collect()
}

fn signature(params: &[String], ret: &str) -> String {
    format!("({}){}", params.join(""), ret)
}

/// Result of render_gui_if_needed: a fresh frame, proof nothing
/// visible changed since the last frame (host keeps presenting
/// the previous one; no blit/commit needed), or no content view.
pub enum FrameState {
    Drawn(std::sync::Arc<gui::Framebuffer>),
    Unchanged,
    NoContent,
}

impl Vm {
    pub fn new(dex: DexFile) -> Vm {
        let dex_arc = Arc::new(dex);
        let mut vm = Vm {
            dex: dex_arc.clone(),
            dexes: vec![dex_arc],
            heap: Vec::new(),
            current_thread: 0,
            service_manager: ServiceManager::new(),
            thread_contexts: Default::default(),
            classes: Default::default(),
            statics_ready: Default::default(),
            statics: Default::default(),
            fast: Default::default(),
            shadowed: Default::default(),
            auto_refs_seen: 0,
            first_constants: HashMap::new(),
            auto_refs_left: Default::default(),
            polling: Vec::new(),
            assignable: Default::default(),
            class_shapes: Default::default(),
            statics_wide: Default::default(),
            class_objects: Default::default(),
            output: String::new(),
            resources: Default::default(),
            resource_roots: Vec::new(),
            monitors: MonitorRegistry::new(),
            thread_registry: ThreadRegistry::new(),
            rng_state: (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| (d.as_nanos() as u64) ^ 0x9E3779B97F4A7C15)
                .unwrap_or(0x2545F4914F6CDD1D))
                 | 1,
            runtime: 0,
            initialized: Default::default(),
            initializing: Default::default(),
            init_waits: Default::default(),
            monitor_waits: Default::default(),
            system_props: Default::default(),
            default_locale: 0,
            boot_instant: kernel_boot(),
            headless: false,
            event_log: Vec::new(),
            trace_frames: Vec::new(),
            pending_trace: None,
            framework_log: Vec::new(),
            dex_groups: Vec::new(),
            method_cache: Default::default(),
            dex_interfaces: Default::default(),
            parked_tasks: Vec::new(),
            inline_thread_parents: Vec::new(),
            pending_exception: 0,
            last_alloc: 0,
            recent_allocs: Vec::new(),
            spurious_waits: 0,
            app_widgets: std::collections::HashMap::new(),
            unsafe_offsets: Vec::new(),
            widget_hosts: std::collections::HashMap::new(),
            pending_view_animators: Vec::new(),
            package_name: None,
            installed_packages: Vec::new(),
            package_apks: HashMap::new(),
            package_abis: HashMap::new(),
            app_abi: if cfg!(target_arch = "x86_64") { "x86_64" } else { "arm64-v8a" },
            service_states: HashMap::new(),
            component_meta: HashMap::new(),
            web_layer: false,
            web_apps: false,
            account_layer: false,
            account_apps: false,
            camera_layer: false,
            camera_apps: false,
            camera_owner: None,
            background: Default::default(),
            moved_views: Default::default(),
            authenticators: HashMap::new(),
            package_signers: HashMap::new(),
            app_uids: Vec::new(),
            screen: Default::default(),
            field_owner_cache: Default::default(),
            field_key_cache: Default::default(),
            map_index: Default::default(),
            decoded_code: Default::default(),
            zip_archives: HashMap::new(),
            resource_provider: None,
            content_view: None,
            window_title: String::new(),
            status_bar: false,
            api_profile: ApiProfile::Android2,
            owner_ids: Vec::new(),
            status_state: gui::StatusBarState::default(),
            power_known: false,
            charge_anim: None,
            power_panel: None,
            notifications: Vec::new(),
            shade_open: false,
            shade_fraction: 0.0,
            shade_drag: None,
            shade_anim: None,
            brightness_held: false,
            nav_bar: false,
            nav_press: None,
            nav_press_at: (0, 0),
            recents_open: false,
            power_menu: false,
            power_action: None,
            keyguard: None,
            keyguard_key: 0,
            lock_app: None,
            lock_app_broken: false,
            call_seen: None,
            ongoing_call: None,
            home_target: 0,
            drag_target: Default::default(),
            drag_kept: Default::default(),
            gestures: Default::default(),
            web_target: 0,
            text_served: 0,
            web_last: (0, 0),
            touch_down_at: 0,
            home_theme_changed: false,
            launch_when_ready: None,
            labels_es: HashMap::new(),
            lock_pending: Vec::new(),
            recent_tasks: Vec::new(),
            active_dialog: None,
            hidden_dialogs: Vec::new(),
            windows: Vec::new(),
            layout_watch: Vec::new(),
            animators17: Default::default(),
            active_menu: None,
            keyboard_open: false,
            search_dialog: None,
            building_menu: None,
            main_looper: 0,
            last_render_width: 320,
            display_width: 320,
            display_height: 480,
            density: 1.0,
            last_frame_fingerprint: None,
            last_frame_size: (0, 0, 0),
            drawer_drag: None,
            drawer_canvas: None,
            force_render: true,
            last_glass_cpu: false,
            shade_glass: Default::default(),
            shade_base_print: 0,
            shade_base_ready: false,
            shade_base_pass: false,
            plain_frame_print: None,
            shade_frames: Vec::new(),
            next_frame: false,
            last_frame: None,
            fade_base: None,
            old_frames: Vec::new(),
            canvas_pool: Vec::new(),
            channels: HashMap::new(),
            label_resources: HashMap::new(),
            package_versions: HashMap::new(),
            last_foreground: String::new(),
            pending_launch: None,
            launch_records: std::collections::VecDeque::new(),
            frame_times: std::collections::VecDeque::new(),
            transition: None,
            overlay_key: String::new(),
            overlay_since: None,
            toast_text: None,
            toast_until: None,
            resources_object: 0,
            detached_views: Vec::new(),
            focused_view: 0,
            refreshing_adapters: false,
            extra_gc_roots: Vec::new(),
            view_handle_roots: Vec::new(),
            last_gc_heap_len: 0,
            bytes_since_gc: 0,
            last_gc_bytes: 0,
            local_roots: Vec::new(),
            class_meta: HashMap::new(),
            raf_files: HashMap::new(),
            velocity: HashMap::new(),
            #[cfg(feature = "tls")]
            tls_sessions: HashMap::new(),
            changed_props: HashSet::new(),
            rust_context: true,
            free_slots: Vec::new(),
            native_depth: 0,
            activity_depth: 0,
            theme_busy: false,
            state_busy: false,
            text_spans: HashMap::new(),
            window_object: 0,
            decor_view: 0,
            content_frame: 0,
            attached_views: Default::default(),
            frame_callbacks: Vec::new(),
            modern_auto_methods: HashSet::new(),
            layout_inflater_object: 0,
            #[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64"))]
            gl_surfaces: HashMap::new(),
            bitmaps: HashMap::new(),
            draw_handles: None,
            canvas_targets: HashMap::new(),
            canvas_states: HashMap::new(),
            record_canvas: false,
            paths: HashMap::new(),
            shaders: HashMap::new(),
            color_filters: HashMap::new(),
            path_effects: HashMap::new(),
            mask_filters: HashMap::new(),
            xfermodes: HashMap::new(),
            matrices: HashMap::new(),
            regions: HashMap::new(),
            cursors: HashMap::new(),
            uri_parts: HashMap::new(),
            package_host: None,
            archive_summaries: HashMap::new(),
            broadcast_result_code: 0,
            sched: None,
            parked: HashMap::new(),
            turn_keys: 0,
            worker_jobs: HashMap::new(),
            loopers: Vec::new(),
            async_done: Vec::new(),
            sync_choices: Default::default(),
            async_queue: std::collections::VecDeque::new(),
            async_last_hidden: None,
            async_running: 0,
            async_progress: Vec::new(),
            intent_queue: HashMap::new(),
            intent_finished: Vec::new(),
            starting_depth: 0,
            later_starts: Vec::new(),
            serial_readers: Default::default(),
            pending_intents: Vec::new(),
            start_ids: HashMap::new(),
            text_io: HashMap::new(),
            provider_decls: HashMap::new(),
            providers: HashMap::new(),
            observers: Vec::new(),
            display_listeners: Vec::new(),
            package_permissions: HashMap::new(),
            binder_caller: None,
            broadcasts: Default::default(),
            manifest_receivers: HashMap::new(),
            later_finishes: Vec::new(),
            worker_id: 0,
            slice_deadline: None,
            monitor_tid: 1,
            jlocks: HashMap::new(),
            ciphers: HashMap::new(),
            yield_tick: 0,
            ui_waiting: None,
            park_permits: HashSet::new(),
            str_index: Vec::new(),
            activity_callbacks: Vec::new(),
            #[cfg(feature = "sqlite")]
            databases: HashMap::new(),
            #[cfg(feature = "sqlite")]
            sql_programs: HashMap::new(),
            #[cfg(not(feature = "sqlite"))]
            favorites_store: None,
            media_dir: None,
            data_dir: None,
            storage_dir: None,
            content_values: HashMap::new(),
            package_runtimes: HashMap::new(),
            activity_stack: Vec::new(),
            // AudioManager.RINGER_MODE_NORMAL (2) like a fresh phone; 0
            // (SILENT) made every app and the lock screen see it muted.
            services: SystemServices { ringer_mode: 2, ..SystemServices::default() },
        };
        for (k, v) in [
            ("line.separator", "\n"),
            ("file.separator", "/"),
            ("path.separator", ":"),
            ("os.name", "Linux"),
            ("os.arch", std::env::consts::ARCH),
            ("os.version", "2.6"),
            ("java.version", "1.5"),
            ("user.name", ""),
        ] {
            vm.system_props.insert(k.to_string(), v.to_string());
        }
        if let Ok(cwd) = std::env::current_dir() {
            let dir = cwd.to_string_lossy().into_owned();
            vm.system_props.insert("user.dir".into(), dir);
        }
        vm.register_bootstraps();
        vm.register_android_framework();
        vm.register_nio();
        vm.register_buffers();
        vm.register_rects();
        vm.register_zipfile();
        vm.register_jni();
        vm.register_java_math();
        vm.register_eclair_compat();
        vm.register_installer();
        vm.load_classes();
        vm.overlay_dex_natives();
        vm.thread_contexts.insert(0, ThreadContext::new(0));
        vm
    }

    /// VM with an empty DEX, used by the legacy headless `execute()`.
    pub fn empty() -> Vm {
        use asteroid_dex::Header;
        let dex = DexFile {
            header: Header {
                file_size: 0,
                header_size: 0,
                endian_tag: 0,
                string_ids_size: 0,
                string_ids_off: 0,
                type_ids_size: 0,
                type_ids_off: 0,
                proto_ids_size: 0,
                proto_ids_off: 0,
                field_ids_size: 0,
                field_ids_off: 0,
                method_ids_size: 0,
                method_ids_off: 0,
                class_defs_size: 0,
                class_defs_off: 0,
                data_size: 0,
                data_off: 0,
            },
            strings: Default::default(),
            types: Default::default(),
            protos: Default::default(),
            fields: Default::default(),
            methods: Default::default(),
            classes: Default::default(),
            raw: None,
        };
        let mut vm = Vm::new(dex);
        vm.headless = true;
        vm
    }

    fn load_classes(&mut self) {
        let dex = self.dex.clone();
        self.load_classes_from(&dex, 0);
    }

    /// Register every class defined by `dex` (index `dex_id`).
    /// Existing registrations win: framework/bootstrap stubs and
    /// classes from an earlier package are not replaced by a later
    /// package defining the same descriptor (shared-library model).
    fn load_classes_from(&mut self, dex: &Arc<DexFile>, dex_id: usize) {
        self.load_all_classes(std::slice::from_ref(dex), dex_id);
    }

    /// Registra las clases de varios DEX (el primero es el `first`). Los
    /// nombres se decodifican en paralelo; el alta es en orden.
    fn load_all_classes(&mut self, dexes: &[Arc<DexFile>], first: usize) {
        let names = each_dex(dexes, |_, dex| {
            let helpers: Vec<String> = (0..dex.types.len()).filter_map(|n| dex.peek_type(n)).filter(|t| eclair::is_collect_helper(t)).collect();
            let classes: Vec<Option<String>> = (0..dex.classes.len()).map(|n| dex.peek_class_name(n)).collect();
            (helpers, classes)
        });
        self.classes.reserve(names.iter().map(|n| n.1.len()).sum());
        for (i, (dex, (helpers, classes))) in dexes.iter().zip(names).enumerate() {
            for t in &helpers { self.register_collect_helper(t); }
            for (n, descriptor) in classes.into_iter().enumerate() {
                let Some(descriptor) = descriptor else { continue };
                if self.classes.contains_key(&descriptor) {
                    // Ya la pone el framework u otra app: solo cuentan sus
                    // interfaces y constantes.
                    if self.classes.origin(&descriptor).is_none() { self.shadowed.entry(descriptor.clone()).or_insert((first + i, n)); }
                    if let Ok(c) = dex.peek_class(n, false) {
                        if !c.interfaces.is_empty() {
                            self.dex_interfaces.entry(descriptor).or_insert(c.interfaces);
                        }
                    }
                    self.load_statics(dex, n);
                    continue;
                }
                // El resto se monta al usarla (como ClassLinker::DefineClass).
                let ready = self.initialized.contains(&descriptor).then(|| descriptor.clone());
                self.classes.insert_lazy(descriptor, dex, n, first + i);
                if let Some(d) = ready { self.ensure_statics(&d); }
            }
        }
    }

    /// Interfaces que declara una clase de app en su DEX.
    fn interfaces_in_dex(&self, class: &str) -> Option<Vec<String>> {
        if let Some(v) = self.dex_interfaces.get(class) { return Some(v.clone()); }
        self.classes.interfaces(class).filter(|v| !v.is_empty()).map(|v| v.to_vec())
    }

    /// Pone los campos estáticos de una clase de app antes de su primer uso.
    pub(crate) fn ensure_statics(&mut self, class: &str) {
        if self.statics_ready.contains(class) { return; }
        self.statics_ready.insert(class.to_string());
        if let Some((dex, n)) = self.classes.origin(class).map(|(d, n)| (d.clone(), n)) {
            self.load_statics(&dex, n);
        }
    }

    fn load_statics(&mut self, dex: &Arc<DexFile>, n: usize) {
        let Ok(cdef) = dex.peek_class(n, false) else { return };
        let Some(cd) = &cdef.class_data else { return };
        for ef in &cd.static_fields {
            if let Some(f) = dex.peek_field(ef.field_index) {
                self.statics.entry((cdef.class_descriptor.clone(), f.name, f.field_type)).or_insert(0);
            }
        }
        // Encoded static_values (R.string/R.id constants in modern APKs
        // have no <clinit>).
        for (ef, value) in cd.static_fields.iter().zip(cdef.static_values.iter()) {
            let Some(f) = dex.peek_field(ef.field_index) else { continue };
            let key = (cdef.class_descriptor.clone(), f.name.clone(), f.field_type.clone());
            match value {
                EncodedValue::Int(v) => {
                    self.statics.insert(key.clone(), *v as u32);
                    self.statics_wide.insert(key, *v as u64);
                }
                EncodedValue::Bool(b) => { self.statics.insert(key, *b as u32); }
                EncodedValue::Float(v) => { self.statics.insert(key, v.to_bits()); }
                EncodedValue::Double(v) => {
                    self.statics.insert(key.clone(), v.to_bits() as u32);
                    self.statics_wide.insert(key, v.to_bits());
                }
                EncodedValue::String(text) => {
                    let h = self.alloc_string(text);
                    self.statics.insert(key, h);
                }
                EncodedValue::Array(items) => {
                    if let Ok(arr) = self.alloc_array(&f.field_type, items.len()) {
                        for (i, item) in items.iter().enumerate() {
                            let v: u64 = match item {
                                EncodedValue::Int(v) => *v as u64,
                                EncodedValue::Bool(b) => *b as u64,
                                EncodedValue::Float(v) => v.to_bits() as u64,
                                EncodedValue::String(text) => self.alloc_string(text) as u64,
                                _ => 0,
                            };
                            let _ = self.array_set(arr, i as i32, v, 0);
                        }
                        self.statics.insert(key, arr);
                    }
                }
                EncodedValue::Null => { self.statics.insert(key, 0); }
                EncodedValue::Type(_) | EncodedValue::Other => {}
            }
        }
    }

    fn push_object(&mut self, mut obj: Object) -> u32 {
        obj.marked = false;
        match &obj.kind {
            ObjectKind::Array { elems, .. } => self.bytes_since_gc += elems.size(),
            ObjectKind::InputStream { data, .. } => self.bytes_since_gc += data.len(),
            _ => {}
        }
        let h = match self.free_slots.pop() {
            Some(h) => {
                self.heap[(h - 1) as usize] = obj;
                h
            }
            None => {
                self.heap.push(obj);
                self.heap.len() as u32
            }
        };
        if self.rust_context {
            self.local_roots.push(h);
        }
        // The just-allocated object is only in a Rust local until
        // the caller stores it; root it across the GC this very
        // allocation may trigger, or it is swept instantly.
        self.last_alloc = h;
        self.recent_allocs.push(h);
        if self.recent_allocs.len() > 256 {
            self.recent_allocs.drain(..128);
        }
        self.maybe_gc();
        h
    }

    fn maybe_gc(&mut self) {
        // Diagnostic escape hatch: ANDROID2_NO_GC=1 disables
        // collection (heap grows; correctness over memory).
        if gc_flags().no_gc {
            return;
        }
        const GC_THRESHOLD: usize = 10_000;
        // Collect on doubling, not every 2k allocations: a full
        // mark is O(heap), so fixed small growth made large
        // parses (Market 2 catalogue, ~1M objects) quadratic.
        // last_gc_heap_len holds the live count after the previous
        // collection; reused slots count as growth too.
        let live = self.heap.len() - self.free_slots.len();
        let growth = (self.last_gc_heap_len / 2).max(2_000);
        const GC_BYTES: usize = 96 << 20;
        let heavy = self.bytes_since_gc >= GC_BYTES.max(self.last_gc_bytes / 2);
        if heavy || live > GC_THRESHOLD && live >= self.last_gc_heap_len + growth {
            self.gc();
            self.last_gc_heap_len = self.heap.len() - self.free_slots.len();
            self.bytes_since_gc = 0;
            self.last_gc_bytes = self.bitmaps.values().map(|b| b.pixels.len() * 4).sum::<usize>()
                + self.heap.iter().map(|o| if let ObjectKind::Array { elems, .. } = &o.kind { elems.size() } else { 0 }).sum::<usize>();
        }
    }

    pub fn gc(&mut self) {
        let gc_started = std::time::Instant::now();
        self.gc_inner();
        // Freed map handles may be reused by new objects.
        let heap = &self.heap;
        self.map_index.retain(|h, _| matches!(
            heap.get(h.wrapping_sub(1) as usize).map(|o| &o.kind),
            Some(object::ObjectKind::RustHashMap(_))));
        self.profile("gc", gc_started);
        let left = format!("({} objetos)", self.heap.len() - self.free_slots.len());
        self.note_slow("limpiar memoria", &left, gc_started);
    }

    fn gc_inner(&mut self) {
        // Mark roots: statics, class objects, current_thread, default_locale,
        // monitor keys, and all object fields/array elements/kinds.
        for o in &mut self.heap { o.marked = false; }
        let mut roots: Vec<u32> = Vec::new();
        roots.extend(self.statics.values().copied());
        // statics_wide not object refs
        roots.extend(self.class_objects.values().copied());
        if self.current_thread != 0 { roots.push(self.current_thread); }
        roots.extend(self.inline_thread_parents.iter().copied());
        if self.default_locale != 0 { roots.push(self.default_locale); }
        roots.extend(self.monitors.keys());
        for ctx in self.thread_contexts.values() {
            for frame in &ctx.frame_roots {
                roots.extend(frame.handles());
            }
        }
        roots.push(self.runtime);
        roots.extend(self.extra_gc_roots.iter().copied());
        roots.extend(self.view_handle_roots.iter().copied());
        // Handles held only by Rust-side service registries.
        for (_, _, pi) in &self.services.alarms { roots.push(*pi); }
        roots.extend(self.services.media_players.keys().copied());
        for (svc, binder) in self.services.running_services.values() {
            roots.push(*svc); roots.push(*binder);
        }
        for (receiver, _) in &self.services.receivers { roots.push(*receiver); }
        for (_, listener) in &self.services.tree_observers { roots.push(*listener); }
        for (cb, holder) in &self.services.surface_callbacks {
            roots.push(*cb); roots.push(*holder);
        }
        roots.extend(self.services.expandable_expanded.keys().copied());
        for m in self.services.media_players.values() {
            roots.extend([m.completion_listener, m.prepared_listener, m.error_listener]);
        }
        for (owner, cb) in &self.activity_callbacks { roots.extend([*owner, *cb]); }
        roots.extend(self.frame_callbacks.iter().map(|(_, cb)| *cb));
        roots.extend(self.pending_view_animators.iter().copied());
        roots.extend(self.widget_hosts.values().map(|(h, _)| *h));
        if let Some((h, _)) = &self.search_dialog { roots.push(*h); }
        if self.pending_exception != 0 { roots.push(self.pending_exception); }
        if self.last_alloc != 0 { roots.push(self.last_alloc); }
        roots.extend(self.recent_allocs.iter().copied());
        roots.extend(self.fast.roots());
        roots.extend(self.local_roots.iter().copied());
        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
        roots.extend(native::gc_roots());
        sched::sched_roots(self, &mut roots);
        for (t, v) in &self.async_progress { roots.push(*t); roots.push(*v); }
        for (s, q) in &self.intent_queue { roots.push(*s); roots.extend(q.iter().copied()); }
        roots.extend(self.intent_finished.iter().copied());
        for (_, _, h, _) in &self.later_starts { roots.extend(h); }
        roots.extend(&self.pending_intents);
        for b in &self.broadcasts { roots.extend(b.roots()); }
        roots.extend(self.providers.values().map(|p| p.handle));
        roots.extend(self.observers.iter().map(|o| o.observer));
        roots.extend(&self.display_listeners);
        roots.extend(self.later_finishes.iter().copied());
        // GUI tree handles are live roots (children may only be
        // reachable through the host view tree, not Java fields).
        fn view_roots(node: &gui::ViewNode, roots: &mut Vec<u32>) {
            // Listeners/adapters live only in the host tree; without
            // rooting them GC freed live click handlers (ES).
            for h in [node.handle, node.adapter_handle, node.on_click_listener,
                      node.on_touch_listener, node.on_item_click_listener] {
                if h != 0 { roots.push(h); }
            }
            for child in &node.children { view_roots(child, roots); }
        }
        if let Some(root) = &self.content_view { view_roots(root, &mut roots); }
        for node in &self.detached_views { view_roots(node, &mut roots); }
        for (intent, context, _) in &self.lock_pending { roots.extend([*intent, *context]); }
        // Handles held only by Rust-side system state are roots too.
        for record in &self.activity_stack {
            roots.push(record.handle);
            roots.push(record.result_data);
            if let Some(root) = &record.content_view { view_roots(root, &mut roots); }
            roots.extend(record.window);
        }
        for record in &self.parked_tasks {
            roots.push(record.handle);
            roots.push(record.result_data);
            if let Some(root) = &record.content_view { view_roots(root, &mut roots); }
            roots.extend(record.window);
        }
        for runtime in self.package_runtimes.values() { roots.push(runtime.app_handle); }
        for (text, spans) in &self.text_spans {
            roots.push(*text);
            roots.extend(spans.iter().map(|s| s.0));
        }
        for n in &self.notifications {
            roots.push(n.content_intent);
            roots.push(n.delete_intent);
        }
        for d in self.active_dialog.iter().chain(&self.hidden_dialogs) {
            roots.push(d.handle);
            roots.push(d.item_listener);
            roots.push(d.dismiss_listener);
            roots.push(d.cancel_listener);
            roots.extend(d.button_listeners.iter().map(|(_, h)| *h));
        }
        roots.extend(self.windows.iter().map(|w| w.dialog));
        if let Some(m) = &self.active_menu {
            roots.push(m.activity);
            roots.extend(m.item_handles.iter().copied());
        }
        if let Some(items) = &self.building_menu {
            roots.extend(items.iter().map(|(h, _, _)| *h));
        }
        let conservative = gc_flags().conservative;
        if conservative { roots.extend(self.cursors.keys().copied()); }
        roots.extend(self.services.net.roots());
        for l in &self.loopers { roots.extend([l.looper, l.thread]); }
        for (_, handler, msg, runnable) in &self.services.message_queue {
            roots.push(*handler); roots.push(*msg); roots.push(*runnable);
        }
        for (task, params) in &self.services.async_tasks {
            roots.push(*task); roots.push(*params);
        }
        if conservative {
            roots.extend(self.content_values.keys().copied());
            roots.extend(self.bitmaps.keys().copied());
        }
        if let Some((canvas, bitmap)) = self.draw_handles {
            roots.extend([canvas, bitmap]);
        }
        // A canvas keeps its target bitmap alive (edge, not a root
        // of the canvas itself). Side tables of graphics objects are
        // purged with their owners after marking.
        roots.extend(self.canvas_targets.values().copied());
        roots.extend(self.channels.values().copied());
        if conservative {
            roots.extend(self.canvas_targets.keys().copied());
            roots.extend(self.canvas_states.keys().copied());
            roots.extend(self.paths.keys().copied());
            roots.extend(self.shaders.keys().copied());
            roots.extend(self.color_filters.keys().copied());
            roots.extend(self.path_effects.keys().copied());
            roots.extend(self.mask_filters.keys().copied());
            roots.extend(self.xfermodes.keys().copied());
            roots.extend(self.matrices.keys().copied());
            roots.extend(self.regions.keys().copied());
        }
        #[cfg(feature = "sqlite")]
        for (h, d) in &self.databases {
            roots.push(*h);
            roots.push(d.lock);
            roots.extend(d.tx.iter().filter_map(|t| t.root()));
        }
        #[cfg(feature = "sqlite")]
        roots.extend(self.sql_programs.values().map(|p| p.root()));
        for h in [self.resources_object, self.focused_view, self.main_looper,
                  self.window_object, self.decor_view, self.content_frame, self.layout_inflater_object] {
            if h != 0 { roots.push(h); }
        }
        // Conservative container roots: arrays/collections/iterators
        // held only by Rust-side natives across allocations (sort,
        // toArray, entry iteration in large parses like the Market 2
        // catalogue) were swept while live. Containers are never
        // collected; their contents stay reachable through them.
        // Trade-off declared: discarded containers leak their kind
        // data (the heap vec already never shrinks).
        for (i, obj) in self.heap.iter().enumerate().filter(|_| conservative) {
            if matches!(obj.kind,
                ObjectKind::Array { .. }
                | ObjectKind::RustArrayList(_)
                | ObjectKind::RustHashMap(_)
                | ObjectKind::RustEntrySet(_)
                | ObjectKind::RustIdentityHashMap(_)
                | ObjectKind::RustHashSet(_)
                | ObjectKind::RustIterator { .. }
                | ObjectKind::RustMapEntry { .. }
                | ObjectKind::RustTreeMap { .. }
                | ObjectKind::RustTreeSet { .. }
                | ObjectKind::RustVector { .. })
            {
                roots.push(i as u32 + 1);
            }
        }
        let mut stack = roots;
        while let Some(h) = stack.pop() {
            if h == 0 { continue; }
            let idx = (h - 1) as usize;
            let Some(obj) = self.heap.get_mut(idx) else { continue; };
            if obj.marked { continue; }
            obj.marked = true;
            for v in obj.fields.values() { if *v != 0 { stack.push(*v); } }
            match &obj.kind {
                ObjectKind::Array { elems, elem_type } if elem_type.starts_with('L') || elem_type.starts_with('[') => {
                    if let Some(all) = elems.words() { stack.extend(all.iter().copied().filter(|v| *v != 0)); }
                }
                ObjectKind::Array { .. } => {}
                ObjectKind::RustArrayList(v) | ObjectKind::RustHashSet(v) | ObjectKind::RustBlockingQueue(v) | ObjectKind::RustPriorityQueue(v) => {
                    for e in v { if *e != 0 { stack.push(*e); } }
                }
                ObjectKind::RustVector { elems, .. } => { for e in elems { if *e != 0 { stack.push(*e); } } }
                ObjectKind::RustHashMap(entries) | ObjectKind::RustEntrySet(entries) | ObjectKind::RustIdentityHashMap(entries) => {
                    for (k,v) in entries {
                        if *k != 0 { stack.push(*k); }
                        if *v != 0 { stack.push(*v); }
                    }
                }
                ObjectKind::RustTreeMap { entries, comparator } => {
                    if *comparator != 0 { stack.push(*comparator); }
                    for (k, v) in entries {
                        if *k != 0 { stack.push(*k); }
                        if *v != 0 { stack.push(*v); }
                    }
                }
                ObjectKind::RustTreeSet { elems, comparator } => {
                    if *comparator != 0 { stack.push(*comparator); }
                    for e in elems { if *e != 0 { stack.push(*e); } }
                }
                ObjectKind::RustJsonObject(v) => { for (_, h) in v { if *h != 0 { stack.push(*h); } } }
                ObjectKind::RustJsonArray(v) => { for h in v { if *h != 0 { stack.push(*h); } } }
                ObjectKind::RustReverseComparator(inner) => {
                    if *inner != 0 { stack.push(*inner); }
                }
                ObjectKind::RustProxy { handler, interfaces } => {
                    stack.push(*handler);
                    stack.extend(interfaces);
                }
                ObjectKind::RustCollectionView(v) => stack.extend(v),
                ObjectKind::RustEnumMap { entries, .. } => {
                    for (k, v) in entries {
                        if *k != 0 { stack.push(*k); }
                        if *v != 0 { stack.push(*v); }
                    }
                }
                ObjectKind::RustEnumSet { elems, .. } => {
                    for e in elems { if *e != 0 { stack.push(*e); } }
                }
                ObjectKind::RustObservable { observers, .. } => {
                    for e in observers { if *e != 0 { stack.push(*e); } }
                }
                ObjectKind::RustFormatter { target, locale, last_io, .. } => {
                    if *target != 0 { stack.push(*target); }
                    if *locale != 0 { stack.push(*locale); }
                    if *last_io != 0 { stack.push(*last_io); }
                }
                ObjectKind::RustObserverLog(pairs) => {
                    for (o, d) in pairs {
                        if *o != 0 { stack.push(*o); }
                        if *d != 0 { stack.push(*d); }
                    }
                }
                ObjectKind::RustMapEntry { key, value } => {
                    if *key != 0 { stack.push(*key); }
                    if *value != 0 { stack.push(*value); }
                }
                ObjectKind::RustThreadLocal(values) => {
                    for (_, v) in values { if *v != 0 { stack.push(*v); } }
                }
                ObjectKind::RustIterator { items, parent, .. } => { for e in items { if *e!=0{stack.push(*e);} } if let Some(p)=parent { if *p!=0{stack.push(*p);} } }
                ObjectKind::RustBufferedOutput { inner, .. } | ObjectKind::RustPrintWriter(inner) | ObjectKind::RustInputStreamReader(inner) | ObjectKind::RustOutputStreamWriter(inner) | ObjectKind::RustDataOutputStream(inner) | ObjectKind::RustDataInputStream(inner) | ObjectKind::RustAsListArray(inner) | ObjectKind::RustWrappedCollection { target: inner, .. } => { if *inner!=0{stack.push(*inner);} }
                ObjectKind::RustBufferedReader { inner, .. } | ObjectKind::RustBufferedWriter { inner, .. } => { if *inner!=0{stack.push(*inner);} }
                ObjectKind::RustZipOutput { inner, .. } | ObjectKind::RustGzipOutput { inner, .. } | ObjectKind::RustPushbackInput { inner, .. } | ObjectKind::RustPushbackReader { inner, .. } if *inner != 0 => {
                    stack.push(*inner);
                }
                ObjectKind::RustCanvas(b) if b.bitmap != 0 || b.picture != 0 => {
                    if b.bitmap != 0 { stack.push(b.bitmap); }
                    if b.picture != 0 { stack.push(b.picture); }
                }
                _ => {}
            }
        }
        // WeakReference: clear refs whose referent was not marked (collected),
        // so get() returns null after GC and the referent can be reclaimed.
        let to_clear: Vec<usize> = self.heap
            .iter()
            .enumerate()
            .filter_map(|(i, obj)| {
                if let ObjectKind::RustWeakRef(inner) = &obj.kind {
                    if *inner != 0 {
                        let idx = (*inner - 1) as usize;
                        let referent_marked = self.heap.get(idx).is_some_and(|o| o.marked);
                        if !referent_marked {
                            return Some(i);
                        }
                    }
                }
                None
            })
            .collect();
        for i in to_clear {
            if let ObjectKind::RustWeakRef(inner) = &mut self.heap[i].kind {
                *inner = 0;
            }
        }
        {
            let heap = &self.heap;
            let live = |h: &u32| *h != 0 && heap.get((*h - 1) as usize).is_some_and(|o| o.marked);
            self.uri_parts.retain(|h, _| live(h));
            self.raf_files.retain(|h, _| live(h));
            self.velocity.retain(|h, _| live(h));
            #[cfg(feature = "tls")]
            self.tls_sessions.retain(|h, _| live(h));
            if !conservative {
                self.cursors.retain(|h, _| live(h));
                self.jlocks.retain(|h, _| live(h));
                self.ciphers.retain(|h, _| live(h));
                #[cfg(feature = "sqlite")]
                self.sql_programs.retain(|h, _| live(h));
                self.content_values.retain(|h, _| live(h));
                self.text_io.retain(|h, _| live(h));
                self.bitmaps.retain(|h, _| live(h));
                self.canvas_targets.retain(|h, _| live(h));
                self.canvas_states.retain(|h, _| live(h));
                self.paths.retain(|h, _| live(h));
                self.shaders.retain(|h, _| live(h));
                self.color_filters.retain(|h, _| live(h));
                self.path_effects.retain(|h, _| live(h));
                self.mask_filters.retain(|h, _| live(h));
                self.xfermodes.retain(|h, _| live(h));
                self.matrices.retain(|h, _| live(h));
                self.regions.retain(|h, _| live(h));
            }
        }
        #[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64"))]
        self.gl_surfaces.retain(|gl, _| self.heap.get((*gl - 1) as usize).is_some_and(|o| o.marked));
        // Sweep: we cannot compact because handles are indices. Null out unmarked slots.
        let reuse = !conservative;
        if reuse { self.free_slots.clear(); }
        let log = gc_flags().log;
        for (i, obj) in self.heap.iter_mut().enumerate() {
            if !obj.marked && obj.class == "<freed>" {
                if reuse { self.free_slots.push(i as u32 + 1); }
                continue;
            }
            if !obj.marked {
                if log
                    && !matches!(obj.class.as_str(), "Ljava/lang/String;" | "Ljava/lang/Integer;" | "Ljava/lang/Long;")
                {
                    eprintln!("[gc] sweep #{} {}", i + 1, obj.class);
                }
                obj.class = "<freed>".into();
                // Release the memory, not only the contents.
                obj.fields = Default::default();
                obj.kind = ObjectKind::Ordinary;
                obj.marked = false;
                if reuse { self.free_slots.push(i as u32 + 1); }
            }
        }
        // Lowest handles first: keeps the live heap dense at the front.
        self.free_slots.sort_unstable_by(|a, b| b.cmp(a));
        // Trailing free slots are returned to the allocator.
        if reuse {
            while self.heap.last().is_some_and(|o| o.class == "<freed>") {
                self.heap.pop();
            }
            let len = self.heap.len() as u32;
            self.free_slots.retain(|h| *h <= len);
            if self.heap.capacity() > self.heap.len() * 2 + 1024 {
                self.heap.shrink_to(self.heap.len() + self.heap.len() / 4);
            }
        }
        // Host-level locals (no Rust frame below) are bounded: keep
        // the newest so a long host session does not pin everything.
        if self.local_roots.len() > 1 << 20 {
            let cut = self.local_roots.len() / 2;
            self.local_roots.drain(..cut);
        }
    }

    /// Heap accounting for benches and leak checks: (slots in the
    /// handle table, live objects, free slots awaiting reuse).
    pub fn heap_stats(&self) -> (usize, usize, usize) {
        let free = self.heap.iter().filter(|o| o.class == "<freed>").count();
        (self.heap.len(), self.heap.len() - free, free)
    }

    pub fn alloc_string(&mut self, s: &str) -> u32 {
        self.push_object(Object {
            class: "Ljava/lang/String;".into(),
            fields: Default::default(),
            kind: ObjectKind::RustString(s.to_string()),
            marked: false,
        })
    }

    pub fn alloc_class_object(&mut self, descriptor: &str) -> Result<u32, VmError> {
        if let Some(h) = self.class_objects.get(descriptor) {
            return Ok(*h);
        }
        // Array classes (int[].class, from Java or JNI) have no ClassInfo.
        if descriptor.starts_with('[') {
            return self.class_object_for(descriptor);
        }
        if !self.classes.contains_key(descriptor) && !self.adopt_platform_class(descriptor) {
            return Err(VmError::UnknownClass(descriptor.to_string()));
        }
        let h = self.push_object(Object {
            class: "Ljava/lang/Class;".into(),
            fields: Default::default(),
            kind: ObjectKind::ClassObject(descriptor.to_string()),
            marked: false,
        });
        self.class_objects.insert(descriptor.to_string(), h);
        Ok(h)
    }

    /// Run the class's own `<clinit>()V` (exact-class methods only, no
    /// superclass walk) the first time the class is actively used, as
    /// the JVM/Dalvik linking model requires. No-op when already
    /// initialized or being initialized by this same thread (recursive
    /// request from within `<clinit>` itself), when the class is unknown, or when
    /// the class declares no `<clinit>` code.
    pub fn ensure_initialized(&mut self, class: &str) -> Result<(), VmError> {
        if self.initialized.contains(class) {
            return Ok(());
        }
        if let Some(&owner) = self.initializing.get(class) {
            if owner == self.monitor_tid {
                return Ok(());
            }
            self.wait_class_init(class, owner);
            if self.initialized.contains(class) || self.initializing.contains_key(class) {
                return Ok(());
            }
            // Falló en el otro hilo: se intenta aquí.
        }
        self.ensure_statics(class);
        // JVM linking: the superclass initializes first. Without
        // this, inherited static fields set by a superclass
        // <clinit> (e.g. BouncyCastle TlsProtocol's
        // EXT_RenegotiationInfo, read through TlsClientProtocol)
        // stay null.
        if let Some(superclass) = self
            .classes
            .get(class)
            .and_then(|info| info.superclass.clone())
        {
            if superclass != "Ljava/lang/Object;" {
                self.ensure_initialized(&superclass)?;
            }
        }
        let code = match self.classes.get(class) {
            Some(info) => info
                .methods
                .iter()
                .find(|m| m.name == "<clinit>" && m.signature == "()V")
                .and_then(|m| match &m.kind {
                    MethodKind::Code { code, dex } => Some((code.clone(), *dex)),
                    _ => None,
                }),
            None => None,
        };
        let Some((code, dex_id)) = code else {
            self.initialized.insert(class.to_string());
            return Ok(());
        };
        self.initializing.insert(class.to_string(), self.monitor_tid);
        self.pending_trace = Some(TraceFrame::new(&class, &"<clinit>", &"()V"));
        let result = self.run_item(&code, &[], dex_id);
        self.initializing.remove(class);
        if !self.init_waits.is_empty() { self.wake_polls(crate::sched::CLASS_READY); }
        result?;
        self.initialized.insert(class.to_string());
        Ok(())
    }

    /// Otro hilo (`owner`) está a mitad del `<clinit>` de `class`: sus
    /// campos estáticos aún pueden estar a null, así que se espera a que
    /// termine (JLS 12.4.2). Si él espera a su vez una clase que inicializa
    /// este hilo, se sigue sin esperar en vez de bloquear a los dos.
    fn wait_class_init(&mut self, class: &str, owner: u32) {
        let me = self.monitor_tid;
        let mut other = owner;
        for _ in 0..=self.init_waits.len() {
            let Some(next) = self.init_waits.get(&other).and_then(|c| self.initializing.get(c)) else { break };
            if *next == me {
                return;
            }
            other = *next;
        }
        self.init_waits.insert(me, class.to_string());
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
        if !self.blocking_wait_on(crate::sched::CLASS_READY, Some(limit), |vm| vm.initializing.get(class) != Some(&owner)) {
            self.log_framework(format!("{class}: su inicialización en otro hilo no termina, se sigue sin ella"));
        }
        self.init_waits.remove(&me);
    }

    /// The class that actually declares a static field, walking
    /// superclasses: DEX references may name a subclass
    /// (TlsClientProtocol.EXT_RenegotiationInfo is declared in
    /// TlsProtocol), and the storage key must be the declaring
    /// class or sget reads null while sput wrote elsewhere.
    fn resolve_static_field_class(&self, class: &str, name: &str, field_type: &str) -> String {
        let mut cur = Some(class.to_string());
        while let Some(cname) = cur {
            let Some(info) = self.classes.get(&cname) else { break };
            if info
                .static_fields
                .iter()
                .any(|f| f.name == name && f.type_desc == field_type)
            {
                return cname;
            }
            // Constantes heredadas de una interfaz (JLS 8.3).
            let mut queue = self.interfaces_in_dex(&cname).unwrap_or_default();
            let mut at = 0;
            while let Some(iface) = queue.get(at).cloned() {
                at += 1;
                if self.classes.get(&iface).is_some_and(|i| i.static_fields.iter().any(|f| f.name == name && f.type_desc == field_type)) {
                    return iface;
                }
                for i in self.interfaces_in_dex(&iface).unwrap_or_default() {
                    if !queue.contains(&i) { queue.push(i); }
                }
            }
            cur = info.superclass.clone();
        }
        class.to_string()
    }

    /// Host-side static field read (0 when unset).
    pub fn get_static(&self, class: &str, name: &str, field_type: &str) -> u32 {
        self.statics
            .get(&(class.to_string(), name.to_string(), field_type.to_string()))
            .copied()
            .unwrap_or(0)
    }

    pub fn get_static_wide(&self, class: &str, name: &str, field_type: &str) -> u64 {
        let key = (class.to_string(), name.to_string(), field_type.to_string());
        self.statics_wide
            .get(&key)
            .copied()
            .unwrap_or_else(|| self.statics.get(&key).copied().unwrap_or(0) as u64)
    }

    pub fn set_static(&mut self, class: &str, name: &str, field_type: &str, handle: u32) {
        self.ensure_statics(class);
        self.statics.insert(
            (class.to_string(), name.to_string(), field_type.to_string()),
            handle,
        );
    }

    pub fn alloc_object(&mut self, class: &str) -> Result<u32, VmError> {
        if !self.classes.contains_key(class) && !self.adopt_platform_class(class) {
            return Err(VmError::UnknownClass(class.to_string()));
        }
        self.ensure_initialized(class)?;
        // Instance fields are sparse: absent reads as 0/null, which
        // is exactly the Java default. Pre-populating every field
        // of the hierarchy cloned three Strings per field per
        // allocation and dominated large parses (Peek Brand.json).
        let class = ClassName::new(class);
        let shape = self.class_shape(class);
        Ok(self.push_object(Object {
            class,
            fields: FieldMap::with_shape(shape),
            kind: ObjectKind::Ordinary,
            marked: false,
        }))
    }

    pub fn alloc_array(&mut self, array_descriptor: &str, len: usize) -> Result<u32, VmError> {
        let elem_type = array_descriptor
            .strip_prefix('[')
            .ok_or_else(|| VmError::BadArrayDescriptor(array_descriptor.to_string()))?;
        Ok(self.push_object(Object {
            class: array_descriptor.into(),
            fields: Default::default(),
            kind: ObjectKind::Array {
                elem_type: elem_type.to_string(),
                elems: crate::elems::Elems::new(elem_type, len),
            },
                    marked: false,
        }))
    }

    pub(crate) fn read_byte_array(&self, handle: u32) -> Vec<u8> {
        match self.object(handle).map(|o| &o.kind) {
            Some(ObjectKind::Array { elems, .. }) => elems.read_le(0, elems.len(), 1),
            _ => Vec::new(),
        }
    }

    /// `n` bytes de un array desde `at`; falla si se sale, como leerlos uno a uno.
    pub(crate) fn bytes_of(&self, handle: u32, at: usize, n: usize) -> Result<Vec<u8>, VmError> {
        let len = self.array_len_checked(handle, 0)?;
        if n > 0 && at.saturating_add(n) > len { return Err(VmError::ArrayIndexOutOfBounds { index: at.max(len) as i32, len, pc: 0 }); }
        match self.object(handle).map(|o| &o.kind) {
            Some(ObjectKind::Array { elems, .. }) => Ok(elems.read_le(at, n, 1)),
            _ => Err(VmError::BadHandle { handle, pc: 0 }),
        }
    }

    /// Escribe `bytes` en un array desde `at`; lo que no cabe se ignora.
    pub(crate) fn write_byte_array(&mut self, handle: u32, at: usize, bytes: &[u8]) {
        if let Some(ObjectKind::Array { elems, .. }) = self.heap.get_mut(handle.wrapping_sub(1) as usize).map(|o| &mut o.kind) { elems.write_bytes(at, bytes); }
    }

    pub fn array_len(&self, handle: u32) -> Option<usize> {
        match self.object(handle).map(|o| &o.kind) {
            Some(ObjectKind::Array { elems, .. }) => Some(elems.len()),
            _ => None,
        }
    }

    /// Host-side element write (e.g. building a `String[] args` array to
    /// pass to a `main` method).
    pub fn array_set_at(&mut self, handle: u32, index: usize, value: u64) -> Result<(), VmError> {
        self.array_set(handle, index as i32, value, 0)
    }

    /// Host-side element read (counterpart of `array_set_at`).
    pub fn array_get_at(&self, handle: u32, index: usize) -> Result<u64, VmError> {
        self.array_get(handle, index as i32, 0)
    }

    fn array_len_checked(&self, handle: u32, pc: usize) -> Result<usize, VmError> {
        if handle == 0 {
            return Err(VmError::NullPointer { pc });
        }
        self.array_len(handle)
            .ok_or(VmError::BadHandle { handle, pc })
    }

    fn array_get(&self, handle: u32, index: i32, pc: usize) -> Result<u64, VmError> {
        let len = self.array_len_checked(handle, pc)?;
        if index < 0 || index as usize >= len {
            return Err(VmError::ArrayIndexOutOfBounds { index, len, pc });
        }
        match self.object(handle).map(|o| &o.kind) {
            Some(ObjectKind::Array { elems, .. }) => Ok(elems.get(index as usize).unwrap_or(0)),
            _ => Err(VmError::BadHandle { handle, pc }),
        }
    }

    fn array_set(
        &mut self,
        handle: u32,
        index: i32,
        value: u64,
        pc: usize,
    ) -> Result<(), VmError> {
        let len = self.array_len_checked(handle, pc)?;
        if index < 0 || index as usize >= len {
            return Err(VmError::ArrayIndexOutOfBounds { index, len, pc });
        }
        let obj = self
            .heap
            .get_mut((handle - 1) as usize)
            .ok_or(VmError::BadHandle { handle, pc })?;
        match &mut obj.kind {
            ObjectKind::Array { elems, .. } => {
                elems.set(index as usize, value);
                Ok(())
            }
            _ => Err(VmError::BadHandle { handle, pc }),
        }
    }

    /// Find a catch handler address for an exception thrown at `pc`.
    fn find_handler(
        &self,
        dex: &DexFile,
        code: &CodeItem,
        pc: usize,
        exc_handle: u32,
    ) -> Option<usize> {
        for try_item in &code.tries {
            let start = try_item.start_addr as usize;
            let end = start + try_item.insn_count as usize;
            if pc < start || pc >= end {
                continue;
            }
            let handler = code
                .handlers
                .iter()
                .find(|h| h.offset == try_item.handler_off as u32)?;
            for entry in &handler.entries {
                if let Some(target) = dex.types.get(entry.type_idx as usize) {
                    if self.is_instance(exc_handle, target) {
                        return Some(entry.address as usize);
                    }
                }
            }
            if let Some(addr) = handler.catch_all {
                return Some(addr as usize);
            }
        }
        None
    }

    pub fn object(&self, handle: u32) -> Option<&Object> {
        if handle == 0 {
            return None;
        }
        self.heap.get((handle - 1) as usize)
    }

    pub fn object_class(&self, handle: u32) -> Option<&str> {
        self.object(handle).map(|o| o.class.as_str())
    }

    pub fn string_value(&self, handle: u32) -> Option<&str> {
        match self.object(handle).map(|o| &o.kind) {
            Some(ObjectKind::RustString(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Everything written by PrintStream stubs so far.
    pub fn set_package_name(&mut self, package: &str) {
        self.package_name = Some(package.to_string());
    }

    /// Register a real installed package (from its APK manifest) so
    /// PackageManager can list/resolve it, e.g. the home screen
    /// listing the corpus apps. Re-registering replaces the entry.
    pub fn install_package(&mut self, mut pkg: InstalledPackage) {
        // Launcher icons are mdpi artwork; at density 2 their
        // intrinsic size is 96px (48dp), like Android scaling a
        // drawable-mdpi bitmap on an xhdpi screen.
        if self.density != 1.0 {
            if let Some(icon) = &pkg.icon {
                if !icon.nine_patch {
                    pkg.icon = Some(icon.resized(
                        ((icon.width as f32 * self.density).round() as usize).max(1),
                        ((icon.height as f32 * self.density).round() as usize).max(1),
                    ));
                }
            }
        }
        self.install_package_with_display_icon(pkg);
    }

    /// Register a package whose icon is already in display pixels.
    pub fn install_package_with_display_icon(&mut self, pkg: InstalledPackage) {
        let profile = pkg.api_profile();
        let (package, min_sdk, target_sdk) = (pkg.package.clone(), pkg.min_sdk, pkg.target_sdk);
        self.installed_packages.retain(|p| p.package != pkg.package);
        self.installed_packages.push(pkg);
        if let Some(runtime) = self.package_runtimes.get_mut(&package) {
            runtime.profile = profile;
        }
        self.log_framework(format!(
            "ActivityManager: {package} instalada con perfil automático {} (minSdk {min_sdk:?}, targetSdk {target_sdk:?})",
            profile.label()
        ));
        // App raíz que el host está arrancando: su perfil entra
        // antes de Application.onCreate, sin que se note.
        if self.activity_stack.is_empty()
            && self.package_name.as_deref() == Some(package.as_str())
        {
            self.apply_profile_for_package(&package);
        }
    }

    /// Perfil que toca a un paquete: el fijado en su runtime al
    /// instalarlo, o el de su manifiesto si aún no hay runtime.
    pub fn package_profile(&self, package: &str) -> ApiProfile {
        if let Some(runtime) = self.package_runtimes.get(package) {
            return runtime.profile;
        }
        self.installed_packages
            .iter()
            .find(|p| p.package == package)
            .map(|p| p.api_profile())
            .unwrap_or(ApiProfile::Android2)
    }

    /// Aplica solo, sin interruptor, el perfil de la app que
    /// pasa a primer plano. Cada app vive en su generación y
    /// volver a ella restaura la suya.
    pub(crate) fn apply_profile_for_package(&mut self, package: &str) {
        let profile = self.package_profile(package);
        if profile != self.api_profile {
            self.switch_api_profile(profile);
            self.log_framework(format!(
                "perfil automático: {package} se abre con {} (API {})",
                profile.label(),
                profile.sdk_int()
            ));
        }
        self.apply_package_abi(package);
    }

    /// Register the runtime of an installed package so the system
    /// can actually open it (cross-package startActivity from the
    /// Launcher): loads its DEX into this VM and keeps its
    /// Application class, manifest activities and resources.
    /// `dex: None` for the first/foreground package, whose DEX is
    /// already DEX 0 and whose resources are already current.
    pub fn register_package_runtime(
        &mut self,
        package: &str,
        dex: Option<DexFile>,
        application_descriptor: &str,
        activities: Vec<PackageActivity>,
        resources: Option<Box<dyn gui::ResourceProvider>>,
    ) {
        self.register_package_runtime_services(package, dex.into_iter().collect(), application_descriptor, activities, Vec::new(), resources);
    }

    pub fn register_package_runtime_services(
        &mut self,
        package: &str,
        dexes: Vec<DexFile>,
        application_descriptor: &str,
        activities: Vec<PackageActivity>,
        services: Vec<PackageActivity>,
        resources: Option<Box<dyn gui::ResourceProvider>>,
    ) {
        self.web_apps = self.web_layer && self.package_profile(package) == ApiProfile::Android17;
        self.account_apps = self.account_layer && self.package_profile(package) == ApiProfile::Android17;
        self.camera_apps = self.camera_layer && self.package_profile(package) == ApiProfile::Android17;
        self.package_signers.remove(package);
        let dex_id = if dexes.is_empty() { 0 } else { self.load_dexes(dexes) };
        self.web_apps = false;
        self.account_apps = false;
        self.camera_apps = false;
        let mut resources = resources;
        if let Some(provider) = resources.as_mut() {
            provider.set_density(self.density);
        }
        // La Toolbar de AppCompat 21+ llama a la API moderna aunque la app
        // declare un `target` antiguo (ES Explorador: 19).
        let toolbar = self.dexes.get(dex_id).is_some_and(|dex| {
            (0..dex.classes.len())
                .filter_map(|i| dex.peek_class_head(i))
                .any(|(name, _)| name == "Landroid/support/v7/widget/Toolbar;")
        });
        let profile = if toolbar { ApiProfile::Android17 } else { self.package_profile(package) };
        self.package_runtimes.insert(
            package.to_string(),
            PackageRuntime {
                profile,
                dex_id,
                application: application_descriptor.to_string(),
                activities,
                services,
                resources,
                app_handle: 0,
            },
        );
        self.log_framework(format!(
            "ActivityManager: runtime registrado para {package} (dex #{dex_id})"
        ));
    }

    /// Record the host-created Application for a package so
    /// ensure_application does not create a second one (which
    /// recursed when Application.onCreate bound a service).
    pub fn set_application_handle(&mut self, package: &str, handle: u32) {
        if let Some(runtime) = self.package_runtimes.get_mut(package) {
            runtime.app_handle = handle;
        }
    }

    /// Record the host-started root activity on the stack (the
    /// Launcher or single app apk-run booted), so back/home and
    /// cross-package launches have a foreground to return to.
    pub fn push_root_activity(&mut self, handle: u32, package: &str, descriptor: &str) {
        if self.activity_stack.iter().any(|r| r.handle == handle) {
            return;
        }
        self.activity_stack.push(ActivityStackRecord {
            handle,
            package: package.to_string(),
            descriptor: descriptor.to_string(),
            content_view: None,
            window: [0; 3],
            window_title: String::new(),
            resources: None,
            request_code: -1,
            result_code: 0,
            result_data: 0,
            finishing: false,
            task: 0,
            night: gui::lock_dark(),
        });
        self.apply_profile_for_package(package);
        self.log_framework(format!(
            "ActivityManager: actividad raíz {descriptor} ({package}) en la pila"
        ));
    }

    /// Foreground activity descriptor, if the stack is known.
    fn tree_has_unattached_views(&self) -> bool {
        fn any(node: &gui::ViewNode, seen: &std::collections::HashSet<u32>) -> bool {
            (node.handle != 0 && !seen.contains(&node.handle))
                || node.children.iter().any(|c| any(c, seen))
        }
        self.content_view.as_ref().is_some_and(|root| any(root, &self.attached_views))
    }

    pub fn foreground_activity(&self) -> Option<&str> {
        self.activity_stack.last().map(|r| r.descriptor.as_str())
    }

    /// Activity stack depth (1 = only the root/Launcher).
    pub fn activity_stack_depth(&self) -> usize {
        self.activity_stack.len()
    }

    /// Directory treated as external storage for MediaStore scans.
    pub fn set_media_dir(&mut self, dir: std::path::PathBuf) {
        self.media_dir = Some(dir);
    }
    /// Persistent data directory (databases live under it).
    /// Record the host APK of `package` (see `package_apks`).
    /// Manifest `<meta-data>` of a package's components (class name,
    /// fully qualified; "" for `<application>`), for
    /// PackageManager.GET_META_DATA.
    pub fn set_component_meta(&mut self, package: &str, meta: Vec<(String, String, MetaValue)>) {
        self.component_meta.insert(package.to_string(), meta);
    }

    pub fn set_package_apk(&mut self, package: &str, apk: std::path::PathBuf) {
        let apk = apk.canonicalize().unwrap_or(apk);
        self.package_apks.insert(package.to_string(), apk);
    }

    /// Split APKs installed with `package` (split_*.apk next to its
    /// base APK), sorted by name.
    pub(crate) fn package_splits(&self, package: &str) -> Vec<std::path::PathBuf> {
        let Some(base) = self.package_apks.get(package) else { return Vec::new() };
        let Some(dir) = base.parent() else { return Vec::new() };
        let mut out: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| {
                        let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        n.starts_with("split_") && n.ends_with(".apk")
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    pub fn set_data_dir(&mut self, dir: std::path::PathBuf) {
        self.data_dir = Some(dir);
        if let Some(theme) = self.lock_theme_file().and_then(|f| std::fs::read_to_string(f).ok()) {
            gui::set_lock_dark(theme.trim() == "oscuro");
        }
        self.load_brightness();
    }

    /// Declared external-storage root (the port's SD card): a real
    /// host directory whose files apps list through Environment /
    /// StorageManager. Default: <data-dir>/sdcard.
    pub fn set_storage_dir(&mut self, dir: std::path::PathBuf) {
        self.storage_dir = Some(dir);
    }

    /// Framework calls recorded while running app code, in order.
    pub fn framework_log(&self) -> &[String] {
        &self.framework_log
    }

    /// Registered bootstrap/framework API surface, sorted:
    /// (class descriptor, superclass, [(method name, signature)]).
    /// Audit tooling compares this against the real Android 2
    /// framework/core DEX instead of guessing coverage from source.
    pub fn registered_api(&self) -> Vec<(String, Option<String>, Vec<(String, String)>)> {
        let mut out: Vec<_> = self
            .classes
            .values()
            .map(|c| {
                let mut methods: Vec<_> = c
                    .methods
                    .iter()
                    .map(|m| (m.name.clone(), m.signature.clone()))
                    .collect();
                methods.sort();
                methods.dedup();
                (c.descriptor.clone(), c.superclass.clone(), methods)
            })
            .collect();
        out.sort();
        out
    }

    pub(crate) fn log_framework(&mut self, line: String) {
        static LOG_ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *LOG_ON.get_or_init(|| crate::env_set!("A2_LOG")) {
            eprintln!("framework: {line}");
        }
        // Bounded evidence ring: unbounded growth slowed long runs.
        if self.framework_log.len() >= 8192 {
            self.framework_log.drain(..4096);
        }
        self.framework_log.push(line);
    }

    /// Phase timing for app-open profiling (A2_PROFILE=1): stderr
    /// only, zero cost when off beyond one env check per phase.
    pub(crate) fn profile(&self, phase: &str, started: std::time::Instant) {
        static PROFILE_ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *PROFILE_ON.get_or_init(|| crate::env_set!("A2_PROFILE")) {
            eprintln!("profile: {phase} {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        }
    }

    /// Give the VM the host's APK resources so setContentView can
    /// inflate real layouts and getString can resolve real strings.
    pub fn set_resource_provider(&mut self, mut provider: Box<dyn gui::ResourceProvider>) {
        provider.set_density(self.density);
        self.resource_provider = Some(provider);
    }

    /// Configure the display before booting apps: px size +
    /// density (M11: 720x1560 @ 2.0 = 320dpi, 360x780dp; host
    /// default 320x480 @ 1.0). Propagates to resource providers
    /// already registered (inflation dp->px, drawable scaling)
    /// and to Display/DisplayMetrics/dimens answers. Layouts
    /// inflated before a density change keep their px sizes.
    pub fn set_display(&mut self, width: i32, height: i32, density: f32) {
        if width > 0 { self.display_width = width; }
        if height > 0 { self.display_height = height; }
        if density > 0.0 && density.is_finite() { self.density = density; }
        self.last_render_width = self.display_width;
        self.services.last_render_height = self.display_height;
        gui::set_density(self.density);
        if let Some(provider) = self.resource_provider.as_mut() {
            provider.set_density(self.density);
        }
        for runtime in self.package_runtimes.values_mut() {
            if let Some(provider) = runtime.resources.as_mut() {
                provider.set_density(self.density);
            }
        }
        self.force_render = true;
    }

    /// La ventana del host ha cambiado de tamaño: misma densidad, más o menos
    /// sitio. Las vistas vivas se vuelven a colocar en el próximo fotograma.
    pub fn resize_display(&mut self, width: i32, height: i32) {
        if (width, height) == (self.display_width, self.display_height) { return; }
        self.set_display(width, height, self.density);
        // Restos del tamaño anterior.
        self.drawer_canvas = None;
        self.drawer_drag = None;
        self.transition = None;
        self.last_frame = None;
        self.services.layout_requested = true;
        self.services.resize_passes = if self.api_profile == ApiProfile::Android17 { 3 } else { 0 };
    }

    pub fn display_size(&self) -> (i32, i32) {
        (self.display_width, self.display_height)
    }

    pub fn density(&self) -> f32 {
        self.density
    }

    /// dp -> px at the display density (framework-constructed
    /// rows/padding in android.rs are dp design values).
    pub(crate) fn dp(&self, v: f32) -> i32 {
        (v * self.density).round() as i32
    }

    /// densityDpi for DisplayMetrics (density * 160).
    pub fn density_dpi(&self) -> i32 {
        (self.density * 160.0).round() as i32
    }

    /// Mark the next render_gui_if_needed as needed regardless of
    /// the fingerprint (host input, external state change).
    pub fn invalidate_render(&mut self) {
        self.drawer_canvas = None;
        self.force_render = true;
    }

    pub fn set_window_title(&mut self, title: &str) {
        self.window_title = title.to_string();
        self.force_render = true;
    }

    pub fn set_status_bar(&mut self, on: bool) {
        self.status_bar = on;
        self.force_render = true;
    }

    pub fn api_profile(&self) -> ApiProfile {
        self.api_profile
    }

    /// Cambio interno de perfil (lo usa la selección
    /// automática por app; el host lo conserva solo como
    /// diagnóstico). Cambia la identidad que ve la app en
    /// primer plano (Build.VERSION, propiedades) y ofrece la
    /// API del perfil sin reiniciar ni perder apps vivas.
    pub fn switch_api_profile(&mut self, profile: ApiProfile) -> String {
        if self.api_profile == profile {
            return format!("perfil {} ya activo", profile.label());
        }
        self.api_profile = profile;
        gui::set_modern(profile == ApiProfile::Android17);
        if profile != ApiProfile::Android2 {
            self.register_honeycomb_framework();
        }
        if matches!(profile, ApiProfile::Android4 | ApiProfile::Android17) {
            self.register_ics_framework();
        }
        if profile == ApiProfile::Android17 {
            self.register_android17_framework();
        }
        self.apply_profile_identity();
        self.method_cache.borrow_mut().clear();
        self.force_render = true;
        let msg = format!(
            "perfil cambiado a {} (API {}) en tiempo real",
            profile.label(),
            profile.sdk_int()
        );
        self.log_framework(msg.clone());
        msg
    }

    pub fn toggle_api_profile(&mut self) -> String {
        self.switch_api_profile(self.api_profile.other())
    }

    /// Enable gesture navigation: a line floating over the app at the
    /// bottom, hidden on the launcher. It reserves no space.
    pub fn set_nav_bar(&mut self, on: bool) {
        self.nav_bar = on;
        if !on {
            self.recents_open = false;
        }
        self.force_render = true;
    }

    pub fn nav_bar(&self) -> bool {
        self.nav_bar
    }

    /// Sitio que se deja abajo a la línea de gestos: solo bajo el teclado.
    pub(crate) fn nav_inset(&self) -> i32 {
        if self.nav_bar && self.keyboard_open() { gui::nav_bar_h() } else { 0 }
    }

    pub fn recents_open(&self) -> bool {
        self.recents_open
    }

    /// Record an activity the user opened for the recents panel
    /// (most recent first, one entry per activity).
    pub(crate) fn record_recent(&mut self, package: &str, descriptor: &str, label: &str) {
        self.recent_tasks
            .retain(|r| !(r.package == package && r.descriptor == descriptor));
        self.recent_tasks.insert(
            0,
            RecentTask {
                package: package.to_string(),
                descriptor: descriptor.to_string(),
                label: label.to_string(),
                preview: None,
            },
        );
        self.recent_tasks.truncate(12);
    }

    /// Recents panel items, most recent first, with the real
    /// package icon/label when the package is installed.
    pub fn recent_items(&self) -> Vec<gui::RecentItem> {
        let fg = self.activity_stack.last();
        self.recent_tasks
            .iter()
            .map(|r| {
                let installed = self.installed_packages.iter().find(|p| p.package == r.package);
                gui::RecentItem {
                    label: if r.label.is_empty() {
                        installed.map(|p| p.label.clone()).unwrap_or_else(|| r.package.clone())
                    } else {
                        r.label.clone()
                    },
                    detail: r.package.clone(),
                    icon: installed.and_then(|p| p.icon.clone()),
                    preview: r.preview.clone(),
                    foreground: fg
                        .map(|f| f.package == r.package && f.descriptor == r.descriptor)
                        .unwrap_or(false),
                }
            })
            .collect()
    }

    /// Recents button: toggle the recents panel.
    /// Tap on a navigation button.
    pub fn press_nav_button(&mut self, btn: gui::NavButton) -> Result<String, VmError> {
        Ok(match btn {
            gui::NavButton::Back => self.press_back()?,
            gui::NavButton::Home => self.press_home()?,
            gui::NavButton::Menu => self.press_menu()?,
        })
    }

    /// Finger down: true when it landed on the navigation bar
    /// (the host then sends nav_touch_poll / nav_touch_up instead
    /// of a click). The button shows pressed while held.
    pub fn nav_touch_down(&mut self, x: i32, y: i32) -> bool {
        self.peek_bars(y);
        if !self.nav_bar || self.power_menu {
            return false;
        }
        let height = if self.services.last_render_height > 0 {
            self.services.last_render_height
        } else {
            self.display_height
        };
        match gui::nav_hit(x, y, self.last_render_width, height) {
            Some(btn) => {
                self.nav_press = Some((btn, std::time::Instant::now(), false));
                self.nav_press_at = (x, y);
                self.force_render = true;
                true
            }
            None => false,
        }
    }

    pub fn nav_gesture_up(&mut self, start_y:i32, end_x:i32, end_y:i32, elapsed_ms:u128) -> Result<String,VmError> {
        self.nav_press=None;
        self.force_render=true;
        let dy=start_y-end_y;
        if dy>gui::dp(85.0) && elapsed_ms>=280 {
            return Ok(if self.recents_open { "recientes: abiertas".into() } else { self.press_recents() });
        }
        if dy>gui::dp(35.0) { return self.press_home(); }
        if end_x<gui::dp(55.0) && end_y<start_y-gui::dp(15.0) { return self.press_back(); }
        self.press_home()
    }

    /// While held: Home kept down 500 ms opens the recent apps,
    /// like Android 2.x (PhoneWindowManager long-press HOME).
    pub fn nav_touch_poll(&mut self) -> Option<String> {
        let (btn, since, fired) = self.nav_press?;
        if fired || btn != gui::NavButton::Home || since.elapsed() < std::time::Duration::from_millis(500) {
            return None;
        }
        self.nav_press = Some((btn, since, true));
        if !self.recents_open {
            self.press_recents();
        }
        Some(format!("inicio mantenido: recientes ({} apps)", self.recent_tasks.len()))
    }

    /// Finger up without a swipe: the line floats over the app, so
    /// the tap belongs to whatever is underneath.
    pub fn nav_touch_up(&mut self) -> Result<Option<String>, VmError> {
        let Some((_, _, fired)) = self.nav_press.take() else {
            return Ok(None);
        };
        self.force_render = true;
        if fired {
            return Ok(Some("inicio mantenido: soltado".into()));
        }
        let (x, y) = self.nav_press_at;
        self.click_at(x, y)
    }

    /// Close the pending launch timing once a frame was drawn.
    pub(crate) fn finish_launch_timing(&mut self) {
        if let Some(mut rec) = self.pending_launch.take() {
            if rec.error.is_none() {
                rec.first_frame_ms = Some(rec.started.elapsed().as_secs_f64() * 1000.0);
            }
            self.log_framework(format!(
                "tiempo de carga {}/{}: ciclo {:.1} ms, primer fotograma {} ({})",
                rec.package,
                rec.activity,
                rec.lifecycle_ms,
                rec.first_frame_ms.map(|v| format!("{v:.1} ms")).unwrap_or_else(|| "-".into()),
                if rec.warm { "en caliente" } else { "en frío" }
            ));
            if self.launch_records.len() >= 64 {
                self.launch_records.pop_front();
            }
            self.launch_records.push_back(rec);
        }
    }

    /// Installed apps as (package, label, launcher activity).
    pub fn installed_apps(&self) -> Vec<(String, String, Option<String>)> {
        self.installed_packages
            .iter()
            .map(|p| (p.package.clone(), p.label.clone(), p.launcher_activity.clone()))
            .collect()
    }

    /// Open an installed app by package, like a Launcher tap:
    /// startActivity(MAIN/LAUNCHER) to its launcher activity. A
    /// parked task comes back warm, as from the Launcher.
    pub fn launch_package(&mut self, package: &str) -> Result<String, VmError> {
        let Some(activity) = self
            .installed_packages
            .iter()
            .find(|p| p.package == package)
            .and_then(|p| p.launcher_activity.clone())
        else {
            return Err(VmError::Runtime(format!("{package}: no instalado o sin actividad LAUNCHER")));
        };
        self.force_render = true;
        self.recents_open = false;
        // Like a person: Home first (parks the current app), then the
        // icon. Reopening an app that is still alive restores it
        // instead of stacking a second instance on top of the other app.
        if self.activity_stack.len() > 1 {
            self.press_home()?;
        }
        let class = if activity.starts_with('.') { format!("{package}{activity}") } else { activity };
        let descriptor = format!("L{};", class.replace('.', "/"));
        let intent = self.alloc_object("Landroid/content/Intent;")?;
        let action = self.alloc_string("android.intent.action.MAIN");
        self.set_obj_field(intent, "Landroid/content/Intent;", "mAction", "Ljava/lang/String;", action);
        let comp = self.alloc_string(&descriptor);
        self.set_obj_field(intent, "Landroid/content/Intent;", "mComponent", "Ljava/lang/String;", comp);
        let pkg = self.alloc_string(package);
        self.set_obj_field(intent, "Landroid/content/Intent;", "mPackage", "Ljava/lang/String;", pkg);
        let context = self.activity_stack.last().map(|r| r.handle).unwrap_or(0);
        self.start_activity_intent(intent, context)
    }

    /// App launches with load times, oldest first.
    pub fn launch_records(&self) -> Vec<LaunchRecord> {
        self.launch_records.iter().cloned().collect()
    }

    /// Record one frame's render time (hosts call it per frame).
    pub fn note_frame_time(&mut self, ms: f32) {
        if self.frame_times.len() >= 240 {
            self.frame_times.pop_front();
        }
        self.frame_times.push_back(ms);
    }

    pub fn frame_times(&self) -> Vec<f32> {
        self.frame_times.iter().copied().collect()
    }

    /// Last framework log lines (newest last).
    pub fn framework_log_tail(&self, n: usize) -> Vec<String> {
        let len = self.framework_log.len();
        self.framework_log[len.saturating_sub(n)..].to_vec()
    }

    /// Bloquea la pantalla (botón de encendido): la app de bloqueo o, si
    /// no se puede abrir, la que dibuja el sistema.
    pub fn lock_screen(&mut self) {
        if !self.is_locked() {
            if !self.open_lock_app() {
                self.keyguard = Some(gui::Keyguard::new());
                self.keyguard_key = 0;
            }
            self.force_render = true;
            self.power_menu = false;
            self.power_panel = None;
            self.recents_open = false;
            self.set_shade_open(false);
            self.log_framework(format!("pantalla de bloqueo ({})", if gui::lock_dark() { "oscura" } else { "clara" }));
        }
    }

    pub fn is_locked(&self) -> bool {
        self.keyguard.is_some() || self.lock_app_shown()
    }

    pub fn silent_mode(&self) -> bool {
        self.services.ringer_mode != 2
    }

    /// Touch on the lock screen (phase 0 down, 1 move, 2 up). Returns
    /// what happened ("desbloqueado"...) or None; unlocking
    /// brings back the app that was in front.
    pub fn keyguard_touch(&mut self, phase: u8, x: i32, y: i32) -> Option<String> {
        let (w, h) = (self.last_render_width.max(1), self.services.last_render_height.max(1));
        gui::set_density(self.density);
        if self.lock_app.is_some() { return self.lock_app_touch(phase, x, y); }
        let kg = self.keyguard.as_mut()?;
        let event = kg.touch(phase, x, y, w, h, self.notifications.len());
        if event == gui::KeyguardEvent::None { return None; }
        self.keyguard = None;
        self.force_render = true;
        self.last_frame_fingerprint = None;
        self.log_framework("pantalla de bloqueo: desbloqueado".into());
        let gui::KeyguardEvent::Open(i) = event else { return Some("desbloqueado".into()) };
        match self.open_notification(i) {
            Ok(what) => Some(format!("desbloqueado; {}", what.unwrap_or_default())),
            Err(e) => Some(format!("desbloqueado; la notificación falló: {}", self.describe_error(&e))),
        }
    }

    /// Lo que enseña el bloqueo de cada notificación.
    fn lock_cards(&self) -> Vec<gui::LockCard> {
        self.notifications.iter().map(|n| gui::LockCard {
            item: n.item.clone(),
            icon: self.installed_packages.iter().find(|p| p.package == n.package).and_then(|p| p.icon.clone()),
        }).collect()
    }

    /// Tema del bloqueo: del equipo entero, no de una versión de Android.
    fn lock_theme_file(&self) -> Option<std::path::PathBuf> {
        Some(self.data_dir.as_ref()?.join("system").join("tema-bloqueo"))
    }

    pub fn set_lock_dark(&mut self, dark: bool) {
        gui::set_lock_dark(dark);
        self.home_theme_changed = true;
        self.force_render = true;
        if let Some(file) = self.lock_theme_file() {
            let _ = file.parent().map(std::fs::create_dir_all);
            if let Err(e) = std::fs::write(&file, if dark { "oscuro" } else { "claro" }) {
                self.log_framework(format!("tema del bloqueo sin guardar: {e}"));
            }
        }
    }

    /// Menú de apagado: el anfitrión lo abre al mantener el botón.
    pub fn open_power_menu(&mut self) {
        self.power_menu = true;
        self.power_panel = Some(gui::PowerPanel::default());
        self.recents_open = false;
        self.force_render = true;
        self.log_framework("menú de apagado abierto".into());
    }

    pub fn power_menu_open(&self) -> bool {
        self.power_menu
    }

    pub fn close_power_menu(&mut self) {
        if self.power_menu {
            self.power_menu = false;
            self.force_render = true;
        }
    }

    /// The action chosen in the power menu, once (the host does it:
    /// power off, restart, restart into recovery).
    pub fn take_power_action(&mut self) -> Option<gui::PowerAction> {
        self.power_action.take()
    }

    pub fn press_recents(&mut self) -> String {
        self.force_render = true;
        self.recents_open = !self.recents_open;
        if self.recents_open {
            if let (Some(frame), Some(fg)) = (self.last_frame.as_ref(), self.activity_stack.last()) {
                if frame.pixels.len() == frame.width*frame.height && frame.width>0 && frame.height>0 {
                if let Some(task)=self.recent_tasks.iter_mut().find(|r|r.package==fg.package && r.descriptor==fg.descriptor) {
                    let (tw,th)=(180usize,390usize);
                    let mut img=gui::GuiImage::new(tw,th,0xff00_0000);
                    for y in 0..th { for x in 0..tw { img.pixels[y*tw+x]=frame.pixels[(y*frame.height/th)*frame.width+x*frame.width/tw]; } }
                    task.preview=Some(std::sync::Arc::new(img));
                }
                }
            }
            self.set_shade_open(false);
        }
        let n = self.recent_tasks.len();
        self.log_framework(format!(
            "recientes: panel {} ({n} apps)",
            if self.recents_open { "abierto" } else { "cerrado" }
        ));
        if self.recents_open {
            format!("recientes: {n} apps")
        } else {
            "recientes: cerrado".into()
        }
    }

    /// Return to a live activity or launch it again after eviction.
    pub fn switch_to_recent(&mut self, idx: usize) -> Result<String, VmError> {
        self.force_render = true;
        self.recents_open = false;
        let Some(task) = self.recent_tasks.get(idx).cloned() else {
            return Ok("recientes: sin esa app".into());
        };
        if self
            .activity_stack
            .last()
            .map(|f| f.package == task.package && f.descriptor == task.descriptor)
            .unwrap_or(false)
        {
            return Ok(format!("recientes: {} ya en primer plano", task.label));
        }
        if let Some(pos) = self
            .activity_stack
            .iter()
            .rposition(|r| r.package == task.package && r.descriptor == task.descriptor)
        {
            // Keep independent apps alive. Preserve the existing back
            // path for internal navigation and startActivityForResult.
            if self.activity_stack[pos + 1..].iter().all(|r| {
                r.package != task.package && r.request_code < 0
            }) {
                self.park_above(pos + 1);
            } else {
                while self.activity_stack.len() > pos + 1 {
                    self.finish_top_activity()?;
                }
            }
            self.record_recent(&task.package, &task.descriptor, &task.label);
            self.log_framework(format!(
                "recientes: vuelta a {} (seguía en la pila)",
                task.descriptor
            ));
            return Ok(format!("recientes: vuelta a {}", task.label));
        }
        // La tarea guardada en la que está, entera; si ya no vive, se abre de nuevo.
        if let Some(parked) = self.parked_tasks.iter().rev().find(|r| r.package == task.package && r.descriptor == task.descriptor).map(|r| r.task) {
            self.park_above(1);
            self.bring_task(parked);
            return Ok(format!("recientes: vuelta a {}", task.label));
        }
        let intent = self.alloc_object("Landroid/content/Intent;")?;
        let comp = self.alloc_string(&task.descriptor);
        self.set_obj_field(intent, "Landroid/content/Intent;", "mComponent", "Ljava/lang/String;", comp);
        let pkg = self.alloc_string(&task.package);
        self.set_obj_field(intent, "Landroid/content/Intent;", "mPackage", "Ljava/lang/String;", pkg);
        let context = self.activity_stack.last().map(|r| r.handle).unwrap_or(0);
        let desc = self.start_activity_intent(intent, context)?;
        self.log_framework(format!("recientes: relanzada {desc}"));
        Ok(format!("recientes: relanzada {}", task.label))
    }

    /// Declared battery/signal/wifi state shown by the original
    /// Froyo status icons; changing it changes the icon drawn.
    pub fn set_status_bar_state(&mut self, state: gui::StatusBarState) {
        let old = std::mem::replace(&mut self.status_state, state);
        self.note_power(old);
        self.force_render = true;
    }

    pub fn status_bar_state(&self) -> gui::StatusBarState {
        self.status_state
    }

    pub fn window_title(&self) -> &str {
        &self.window_title
    }

    /// Pixels behind a Bitmap handle (host/tests).
    pub fn bitmap_image(&self, handle: u32) -> Option<gui::GuiImage> {
        self.bitmaps.get(&handle).cloned()
    }

    pub fn content_view(&self) -> Option<&gui::ViewNode> {
        self.content_view.as_ref()
    }

    pub(crate) fn clear_toast(&mut self) { (self.toast_text, self.toast_until) = (None, None); }

    pub fn toast_text(&self) -> Option<&str> {
        self.toast_text.as_deref()
    }

    /// Fingerprint of everything visible in a frame: view tree
    /// (class/text/state/layout params/images sampled), title,
    /// toast, shade, notifications, dialog/menu/keyboard, status
    /// state and the status-bar clock minute (second while the
    /// battery charge animation runs). Cheap walk, no drawing:
    /// this is what lets an idle desktop skip rendering entirely
    /// instead of repainting 720x1560 every 16ms on the M11.
    fn frame_fingerprints(&self) -> (u64, u64) { self.fingerprints(true) }

    /// `dirty`: si cuenta también lo que se ha pedido repintar.
    fn fingerprints(&self, dirty: bool) -> (u64, u64) {
        fn mix(h: &mut u64, v: u64) {
            *h ^= v.wrapping_add(0x9e37_79b9_7f4a_7c15);
            *h = (*h).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            *h ^= *h >> 27;
        }
        fn mix_str(h: &mut u64, s: &str) {
            mix(h, s.len() as u64);
            let mut words = s.as_bytes().chunks_exact(8);
            for w in &mut words { mix(h, u64::from_le_bytes(w.try_into().unwrap())); }
            for b in words.remainder() { mix(h, *b as u64); }
        }
        fn mix_img(h: &mut u64, img: &Option<gui::GuiImage>) {
            match img {
                None => mix(h, 0),
                Some(img) => {
                    mix(h, img.width as u64);
                    mix(h, img.height as u64);
                    mix(h, img.nine_patch as u64);
                    // Sampled checksum: full hash of a wallpaper-
                    // sized bitmap would cost more than it saves; only
                    // tiny icons are hashed fully.
                    // Paso impar: que no caiga siempre en las mismas columnas.
                    let step = if img.pixels.len() <= 1024 { 1 } else { (img.pixels.len() / 1024) | 1 };
                    let mut lanes = [0u64; 4];
                    if step == 1 {
                        // Un icono: dos píxeles por vuelta en cada carril.
                        let two = |b: &[u32], i: usize| b[i] as u64 | (b[i + 1] as u64) << 32;
                        let mut chunks = img.pixels.chunks_exact(8);
                        for b in &mut chunks {
                            for (n, lane) in lanes.iter_mut().enumerate() { *lane = (lane.rotate_left(23) ^ two(b, n * 2)).wrapping_mul(0xbf58_476d_1ce4_e5b9); }
                        }
                        for lane in lanes { mix(h, lane); }
                        for &p in chunks.remainder() { mix(h, p as u64); }
                        return;
                    }
                    let mut chunks = img.pixels.chunks_exact(4 * step);
                    for block in &mut chunks {
                        mix(&mut lanes[0], block[0] as u64);
                        mix(&mut lanes[1], block[step] as u64);
                        mix(&mut lanes[2], block[2 * step] as u64);
                        mix(&mut lanes[3], block[3 * step] as u64);
                    }
                    for lane in lanes { mix(h, lane); }
                    for &p in chunks.remainder().iter().step_by(step) { mix(h, p as u64); }
                    if let Some(last) = img.pixels.last() { mix(h, *last as u64); }
                }
            }
        }
        fn walk(h: &mut u64, node: &gui::ViewNode, dirty: bool) {
            mix_str(h, &node.class);
            for v in [
                node.id, node.visibility, node.layout_width, node.layout_height,
                node.gravity, node.layout_gravity, node.min_width, node.min_height,
                node.scroll_offset, node.scroll_x, node.scroll_y, node.displayed_child, node.current_tab,
                node.item_position, node.adapter_handle as i32, node.handle as i32,
                node.on_click_listener as i32, node.ellipsize, node.max_lines,
                node.divider_height, node.scale_type, node.compound_padding,
                node.cell_x, node.cell_y, node.cell_span_x, node.cell_span_y,
                node.selection_start, node.selection_end,
            ] { mix(h, v as i64 as u64); }
            for v in node.padding.iter().chain(node.margin.iter()) { mix(h, *v as i64 as u64); }
            for b in [node.enabled, node.clickable, node.bold, node.orientation_vertical,
                      node.focused, node.pressed, node.selected, node.checked,
                      node.single_line, node.manual_bounds, node.custom_on_draw] {
                mix(h, b as u64);
            }
            if node.manual_bounds {
                for v in [node.bounds.0, node.bounds.1, node.bounds.2, node.bounds.3] {
                    mix(h, v as i64 as u64);
                }
            }
            mix(h, node.text_size_sp.to_bits() as u64);
            mix(h, node.weight.to_bits() as u64);
            mix(h, node.background.map(|c| c as u64).unwrap_or(0));
            mix(h, node.text_color.map(|c| c as u64).unwrap_or(0));
            mix(h, node.divider_color.map(|c| c as u64).unwrap_or(0));
            mix_str(h, &node.text);
            mix_str(h, &node.hint);
            mix(h, node.secret as u64);
            mix_str(h, &node.tag);
            for t in &node.tabs { mix_str(h, t); }
            if let Some((l, t, r, b)) = node.dirty_rect.filter(|_| dirty) {
                for v in [l, t, r, b] { mix(h, v as i64 as u64); }
            }
            if let Some(t) = &node.turn {
                for v in [t.alpha, t.dx, t.dy, t.sx, t.sy, t.degrees, t.px, t.py] { mix(h, v.to_bits() as u64); }
            }
            for v in [node.anim_alpha, node.anim_dx, node.anim_dy, node.anim_sx,
                      node.anim_sy, node.anim_rotate_deg] {
                mix(h, v.to_bits() as u64);
            }
            mix_img(h, &node.background_image);
            mix_img(h, &node.src_image);
            mix_img(h, &node.surface_image);
            if let Some(l) = &node.live {
                mix(h, l.frame as u64 + 1);
                for v in l.matrix { mix(h, v.to_bits() as u64); }
            }
            for img in &node.compound_drawables { mix_img(h, img); }
            mix(h, node.children.len() as u64);
            for child in &node.children { walk(h, child, dirty); }
        }
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        mix_str(&mut h, &self.window_title);
        mix_str(&mut h, self.toast_text.as_deref().unwrap_or(""));
        for b in [self.status_bar, self.keyboard_open, self.nav_bar, self.recents_open] { mix(&mut h, b as u64); }
        mix(&mut h, self.recent_tasks.len() as u64);
        for r in &self.recent_tasks {
            mix_str(&mut h, &r.package);
            mix_str(&mut h, &r.descriptor);
            mix_str(&mut h, &r.label);
        }
        mix(&mut h, self.focused_view as u64);
        mix(&mut h, self.status_state.battery_percent as u64);
        mix(&mut h, self.status_state.charging as u64);
        mix(&mut h, self.status_state.battery_unknown as u64);
        mix(&mut h, self.status_state.signal_level as u64);
        mix(&mut h, self.status_state.wifi_level.map(|v| v as u64 + 1).unwrap_or(0));
        // Status clock: one render per minute idle (per second
        // while charging, for the charge animation frames).
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        mix(&mut h, secs / 60);
        mix(&mut h, self.notifications.len() as u64);
        for n in &self.notifications {
            mix_str(&mut h, &n.item.app_label);
            mix_str(&mut h, &n.item.title);
            mix_str(&mut h, &n.item.text);
            mix_str(&mut h, &n.item.ticker);
            mix_str(&mut h, &n.item.when_label);
            mix(&mut h, n.item.ongoing as u64);
        }
        if let Some(d) = &self.active_dialog {
            mix_str(&mut h, &d.item.title);
            mix_str(&mut h, &d.item.message);
            for i in &d.item.items { mix_str(&mut h, i); }
            for b in &d.item.buttons { mix_str(&mut h, &b.label); }
            mix(&mut h, d.item.progress as i64 as u64);
            mix(&mut h, d.item.indeterminate as u64);
        }
        if let Some(m) = &self.active_menu {
            mix_str(&mut h, &m.panel.title);
            for i in &m.panel.items { mix_str(&mut h, i); }
        }
        if let Some(root) = &self.content_view { walk(&mut h, root, dirty); }
        let app = h;
        mix(&mut h, self.shade_open as u64);
        mix(&mut h, self.shade_fraction.to_bits() as u64);
        (app, h)
    }

    fn frame_fingerprint(&self) -> u64 { self.frame_fingerprints().1 }

    /// Fotograma con la cortina a la vista. La app de debajo se dibuja una
    /// vez al empezar el gesto; abierta del todo ni se ve. `None`: que lo
    /// haga el camino general.
    fn shade_frame(&mut self, width: usize, height: usize, app: u64, print: u64, locked: bool) -> Option<FrameState> {
        if self.shade_base_pass { return None; }
        if self.shade_fraction <= 0.001 || !self.status_bar || locked || self.recents_open || self.power_menu
            || self.active_dialog.is_some() || self.active_menu.is_some() || self.search_dialog.is_some() || self.keyboard_open()
            || self.transition.is_some() || self.overlay_since.is_some() || gui::software_dim() || !liquid::shade_glass_on()
            || !self.shade_glass.prepare(width, height, self.density)
        {
            self.shade_base_ready = false;
            return None;
        }
        let open = self.shade_fraction >= 0.9999;
        if open {
            self.shade_base_ready = false;
            // La app ha cambiado sin verse: ya se dibujará al subir.
            if self.services.layout_requested { self.shade_base(width, height); }
            if self.tree_has_dirty_rect() {
                self.shade_glass.forget_base();
                if let Some(root) = self.content_view.as_mut() { clear_dirty(root); }
            }
        } else if !self.shade_base_ready || !self.shade_glass.has_base() {
            if !self.shade_glass.has_base() || self.shade_base_print != app {
                let ready = self.last_frame.clone().filter(|f| self.plain_frame_print == Some(app)
                    && (f.width, f.height) == (width, height) && f.pixels.len() == width * height);
                match ready {
                    Some(frame) => self.shade_glass.set_base(frame, self.density),
                    None => if !self.shade_base(width, height) { return None; },
                }
                self.shade_base_print = app;
            }
            self.shade_base_ready = true;
        }
        let items: Vec<gui::NotificationItem> = self.notifications.iter().map(|n| n.item.clone()).collect();
        let spare = self.shade_frames.iter().position(|f| Arc::strong_count(f) == 1)
            .and_then(|i| Arc::into_inner(self.shade_frames.swap_remove(i))).map_or_else(Vec::new, |f| f.pixels);
        let mut fb = gui::draw_shade_glass(&mut self.shade_glass, spare, width, height, &items, &self.status_state, self.shade_fraction);
        fb.seal();
        let fb = Arc::new(fb);
        if self.shade_frames.len() == 3 { self.shade_frames.remove(0); }
        self.shade_frames.push(fb.clone());
        self.last_frame_fingerprint = Some(print);
        self.last_frame_size = (width, height, self.density.to_bits());
        self.force_render = std::mem::take(&mut self.next_frame);
        Some(FrameState::Drawn(fb))
    }

    /// Dibuja la app como si no hubiera cortina y la deja debajo del cristal.
    fn shade_base(&mut self, width: usize, height: usize) -> bool {
        let kept = (self.shade_fraction, self.shade_open, self.shade_anim.take());
        (self.shade_fraction, self.shade_open, self.shade_base_pass) = (0.0, false, true);
        let out = self.render_gui_inner_timed(width, height, true);
        self.shade_base_pass = false;
        (self.shade_fraction, self.shade_open, self.shade_anim) = kept;
        crate::record::set_glass_cpu_frame(true);
        self.last_glass_cpu = true;
        match out {
            FrameState::Drawn(fb) if fb.pixels.len() == width * height => { self.shade_glass.set_base(fb, self.density); true }
            _ => false,
        }
    }

    fn tree_has_dirty_rect(&self) -> bool {
        fn walk(node: &gui::ViewNode) -> bool {
            node.dirty_rect.is_some() || node.children.iter().any(walk)
        }
        self.content_view.as_ref().map(|r| walk(r)).unwrap_or(false)
    }

    /// Render the current content view (title bar + tree + toast)
    /// into a software framebuffer. None until setContentView.
    /// Always renders; hosts in a frame loop should prefer
    /// render_gui_if_needed so an idle screen costs ~nothing.
    /// True while a system animation (activity transition or
    /// overlay entry) is running: hosts must keep presenting.
    pub fn has_system_animation(&self) -> bool {
        let t = self.transition.as_ref().map(|(_, since, _)| since.elapsed().as_millis() < 220).unwrap_or(false);
        let o = self.overlay_since.map(|since| since.elapsed().as_millis() < 180).unwrap_or(false);
        t || o || self.shade_anim.is_some()
    }

    pub fn render_gui(&mut self, width: usize, height: usize) -> Option<gui::Framebuffer> {
        match self.render_gui_inner(width, height, true) {
            FrameState::Drawn(fb) => Some(std::sync::Arc::unwrap_or_clone(fb)),
            _ => None,
        }
    }

    /// Render only when something visible changed since the last
    /// frame: host input (invalidate_render), due Handler/alarm
    /// work, invalidate()/requestLayout, a running animation or
    /// GLSurfaceView, the clock minute, or any fingerprint change
    /// in the tree/SystemUI state. Unchanged means the previous
    /// frame is still exact: skip blit and commit too.
    pub fn render_gui_if_needed(&mut self, width: usize, height: usize) -> FrameState {
        self.render_gui_inner(width, height, false)
    }

    /// El siguiente fotograma se dibuja aunque nada haya cambiado.
    pub fn redraw(&mut self) { self.force_render = true; }

    fn render_gui_inner(&mut self, width: usize, height: usize, force: bool) -> FrameState {
        let render_started = std::time::Instant::now();
        let prev_glass_cpu = crate::record::glass_cpu_frame();
        let out = if !force && (self.power_covers(width, height) || self.charging_covers(width, height)) { FrameState::Unchanged }
            else { self.render_gui_inner_timed(width, height, force) };
        crate::record::set_glass_cpu_frame(prev_glass_cpu);
        let out = self.overlay_charging(out);
        let out = self.overlay_power(out);
        self.profile("render_gui", render_started);
        // Frame times for the bridge's perf report (drawn frames
        // only: an unchanged screen costs almost nothing).
        if matches!(out, FrameState::Drawn(_)) {
            self.note_frame_time((render_started.elapsed().as_secs_f64() * 1000.0) as f32);
        }
        out
    }

    fn render_gui_inner_timed(&mut self, width: usize, height: usize, force: bool) -> FrameState {
        // Frame boundary with nothing below on the Rust stack: the
        // host-level local references of the previous frame are dead.
        if java_depth() == 0 && self.native_depth == 0 {
            self.local_roots.clear();
        }
        gui::set_density(self.density);
        self.advance_shade();
        if self.keyguard.is_some() {
            // Bloqueo de reserva con cristal (reloj y tirador): CPU.
            crate::record::set_glass_cpu_frame(true);
            if !self.last_glass_cpu { self.force_render = true; self.last_glass_cpu = true; }
            // Lock screen over everything; background work keeps going.
            let _ = self.poll_system_services();
            self.last_render_width = width as i32;
            self.services.last_render_height = height as i32;
            let kg = self.keyguard.as_ref().unwrap();
            let (cards, dark) = (self.lock_cards(), gui::lock_dark());
            let key = kg.frame_key(&self.status_state, &cards, dark, width, height);
            if !force && !self.force_render && key == self.keyguard_key {
                return FrameState::Unchanged;
            }
            let mut fb = gui::render_keyguard(width, height, kg, &self.status_state, &cards, dark);
            if let Some(line) = liquid::take_lock_log() {
                self.log_framework(line);
            }
            fb.seal();
            self.keyguard_key = key;
            self.force_render = false;
            return FrameState::Drawn(std::sync::Arc::new(fb));
        }
        let t=std::time::Instant::now(); let executed = self.poll_system_services(); self.profile("render poll_services",t);
        self.sync_lock_app();
        self.lock_app_tick();
        self.home_tick();
        self.theme_tick();
        // Una app sin versión oscura sigue clara, y sus controles también.
        material::set_dark(gui::lock_dark() && self.resource_provider.as_ref().and_then(|p| p.window_background_color())
            .is_some_and(|c| (c >> 16 & 0xff) + (c >> 8 & 0xff) + (c & 0xff) < 384));
        self.sync_screen();
        // Cristal visible (dock, cortina, bloqueo, llamada, demo):
        // este fotograma se pinta en CPU con píxeles y se presenta
        // como imagen; sin cristal, la ruta GPU de órdenes de
        // siempre, sin coste. En el M11 v97 el cristal se saltaba
        // en grabación y el dock desaparecía (Raúl, 2026-12-28).
        let glass_cpu = self.shade_base_pass || self.shade_fraction > 0.001 || liquid::tree_has_glass(self);
        crate::record::set_glass_cpu_frame(glass_cpu);
        if glass_cpu != self.last_glass_cpu {
            self.last_glass_cpu = glass_cpu;
            self.force_render = true;
        }
        // Si la pantalla acaba de girar, el tamaño del anfitrión es el de antes.
        let (width, height) = if self.screen_rotated() { (self.display_width as usize, self.display_height as usize) } else { (width, height) };
        let locked = self.lock_app_shown();
        self.last_render_width = width as i32;
        self.services.last_render_height = height as i32;
        if self.content_view.is_none() {
            // Dead foreground (trampoline that finished without
            // setContentView, or a launch that left no view): pop
            // it and restore the previous activity instead of
            // leaving the host on a permanent error screen. Only
            // the root may legitimately report NoContent.
            // Una actividad viva sin contenido no está muerta: se ve su
            // ventana vacía (p. ej. mientras otro hilo prepara su resultado).
            self.show_empty_window();
            while self.content_view.is_none() && self.activity_stack.len() > 1 {
                let dead = self
                    .activity_stack
                    .last()
                    .map(|r| r.descriptor.clone())
                    .unwrap_or_default();
                self.log_framework(format!(
                    "render sin content view en {dead}: actividad muerta fuera, vuelta a la anterior"
                ));
                if self.finish_top_activity().is_err() {
                    break;
                }
            }
            if self.content_view.is_none() {
                return FrameState::NoContent;
            }
        }
        self.sync_windows();
        self.sync_view_visibility();
        let t=std::time::Instant::now(); let (app_print, fingerprint) = self.frame_fingerprints(); self.profile("render fingerprint",t);
        let size_key = (width, height, self.density.to_bits());
        if self.drawer_canvas.is_some() && (self.drawer_drag.is_none() || executed
            || self.services.layout_requested || self.tree_has_dirty_rect()
            || self.has_active_animation_or_gl() || self.last_frame_size != size_key
            || self.last_frame_fingerprint != Some(fingerprint))
        {
            self.drawer_canvas = None;
        }
        if !force
            && !self.force_render
            && !executed
            && !self.services.layout_requested
            && !self.tree_has_dirty_rect()
            && !self.has_active_animation_or_gl()
            && self.transition.is_none() && self.overlay_since.is_none()
            && self.last_frame_size == size_key
            && self.last_frame_fingerprint == Some(fingerprint)
        {
            return FrameState::Unchanged;
        }
        if let Some(frame) = self.shade_frame(width, height, app_print, fingerprint, locked) { return frame; }
        // Modern themes (AppCompat/Material, android:windowNoTitle)
        // have no framework title bar: the app draws its own toolbar.
        // "\u{0}" tells the renderer: no title bar, but not the HOME
        // wallpaper either.
        let title = if self.api_profile == ApiProfile::Android17 && !self.window_title.is_empty() {
            "\u{0}".to_string()
        } else {
            self.window_title.clone()
        };
        let toast = self.toast_text.clone();
        let items: Vec<gui::NotificationItem> =
            self.notifications.iter().map(|n| n.item.clone()).collect();
        let shade = self.shade_fraction;
        let status_bar = self.status_bar;
        let nav_bar = self.nav_bar && !locked;
        let recents_items = if self.recents_open {
            Some(self.recent_items())
        } else {
            None
        };
        let status_state = self.status_state;
        self.sync_dialogs();
        let dialog_item = self.active_dialog.as_ref().map(|d| d.item.clone());
        let menu_panel = self.active_menu.as_ref().map(|m| m.panel.clone());
        let keyboard = self.keyboard_open && (self.focused_view != 0 || self.search_dialog.is_some());
        let search_query = self.search_dialog.as_ref().map(|(_, q)| q.clone());
        // View animations advance on the animation clock and
        // GLSurfaceView renderers draw their frame
        // before the tree renders.
        self.sync_animations();
        self.sync_material_widgets();
        self.dispatch_gl_frames(width, height);
        // Views added after setContentView (addView, ViewStub, fragments)
        // get onAttachedToWindow like on a device (Lottie's autoplay
        // starts there).
        if self.api_profile == ApiProfile::Android17 && self.tree_has_unattached_views() {
            self.dispatch_attach();
        }
        self.java_measure_pass();
        self.rasterize_java_backgrounds();
        self.sync_outline_clips();
        self.rasterize_java_src_drawables();
        // Primero se mide y se llama a la app; se dibuja una sola vez, con
        // el árbol ya definitivo y lo que pintó cada vista en su sitio.
        let place = |vm: &mut Self| {
            if let Some(root) = vm.content_view.as_mut() {
                gui::layout_system(root, width, height, &title, status_bar);
            }
        };
        let t=std::time::Instant::now(); place(self); self.profile("render layout",t);
        // Custom parents lay out children in onLayout; that can
        // move/hide views, so measure again after dispatching.
        let t=std::time::Instant::now();
        self.dispatch_compute_scroll();
        let mut custom_layout = self.dispatch_custom_layout();
        // Tras cambiar el tamaño, todas las pasadas antes de dibujar: que no
        // se vea ningún fotograma a medio colocar.
        while self.services.resize_passes > 0 {
            self.java_measure_pass();
            place(self);
            custom_layout |= self.dispatch_custom_layout();
        }
        self.profile("render custom_layout",t);
        if custom_layout && self.frame_fingerprint() != fingerprint {
            place(self);
        }
        // Quien esperaba su tamaño puede recolocar otras vistas: antes de dibujar.
        for _ in 0..2 {
            if !self.dispatch_layout_changes() { break; }
            self.java_measure_pass();
            place(self);
            if self.dispatch_custom_layout() { place(self); }
        }
        self.dispatch_tree_observers();
        // La primera disposición da las medidas que faltaban a los contornos.
        if self.sync_outline_clips() {
            place(self);
        }
        // Custom views draw themselves / advance scroll state in
        // onDraw; if that changed the tree, ask them once more.
        let t=std::time::Instant::now();
        let screen = (width as i32, height as i32);
        // Lo que una vista pide repintar mientras se dibuja es para el
        // fotograma siguiente: solo se repite si ha cambiado el árbol.
        let before = self.fingerprints(false).0;
        let (custom_draw, mut canvases) = self.dispatch_custom_on_draw(screen);
        if custom_draw && self.fingerprints(false).0 != before {
            self.drawer_canvas = None;
            place(self);
            self.recycle_canvases(canvases);
            canvases = self.dispatch_custom_on_draw(screen).1;
        }
        self.profile("render custom_on_draw",t);
        let t=std::time::Instant::now();
        let spare = self.old_frames.iter().position(|f| Arc::strong_count(f) == 1)
            .and_then(|i| Arc::into_inner(self.old_frames.swap_remove(i))).map_or_else(Vec::new, |f| f.pixels);
        // Iconos fg (píldoras de bloqueo): fuera de la primera
        // pasada para que el cristal muestree el fondo real, sin
        // disco limpiado que se veía como sombra difuminada bajo
        // el icono (Raúl, 2026-12-28). Se restauran tras pintar;
        // el compositor los redibuja por encima del cristal.
        let fg_src = liquid::take_fg_src(self);
        let Some(root) = self.content_view.as_ref() else {
            liquid::restore_fg_src(self, fg_src);
            return FrameState::NoContent;
        };
        let mut fb = gui::draw_system(
            root, width, height, &title, toast.as_deref(),
            status_bar, &items, shade, &status_state,
            recents_items.as_deref(), &mut canvases, spare,
        );
        liquid::restore_fg_src(self, fg_src);
        if let Some(d) = self.drawer_drag {
            let content = self.obj_field(d.owner, "Landroid/widget/SlidingDrawer;", "mContent", "Landroid/view/View;");
            if let Some(img) = canvases.remove(&content).filter(|img| img.pixels.len() <= Self::MAX_DRAWER_CANVAS) {
                self.drawer_canvas = Some((content, img));
            }
        }
        self.profile("render tree",t);
        // Liquid Glass interno: el sistema rellena los elementos que la
        // app marcó (setTag "asteroid:liquid-glass") sobre el fondo ya
        // dibujado, antes de los overlays del sistema. Los lienzos
        // propios se reciclan después: la máscara de la forma que
        // morfea (llamada) sale del alfa de su lienzo de este frame.
        let shade_reveal = if status_bar && shade > 0.001 {
            (shade.clamp(0.0, 1.0) * height as f32).round() as i32
        } else {
            0
        };
        let t=std::time::Instant::now();
        liquid::composite(self, &mut fb, fingerprint, shade_reveal, &canvases);
        self.profile("render glass",t);
        self.recycle_canvases(canvases);
        if let Some(line) = liquid::take_shade_log() {
            self.log_framework(line);
        }
        gui::draw_overlays_inset(
            &mut fb,
            dialog_item.as_ref(),
            menu_panel.as_ref(),
            keyboard,
            if nav_bar { self.nav_inset() } else { 0 },
        );
        if let Some(q) = &search_query {
            gui::draw_search_bar(&mut fb, q);
        }
        // Recents + navigation bar always on top: custom onDraw
        // views paint over the whole frame, panel included.
        if let Some(items) = &recents_items {
            gui::draw_recents(&mut fb, items);
        }
        // En el inicio no se ve, para no molestar al dock; con la cortina
        // tampoco, que tiene su propio tirador abajo.
        if nav_bar && shade <= 0.001 && (!self.home_on_top() || self.recents_open) {
            gui::draw_nav_bar(&mut fb, self.nav_press.map(|(b, _, _)| b));
        }
        if locked {
            let color = if self.window_object == 0 { 0 } else { self.obj_field(self.window_object, "Landroid/view/Window;", "a2:statusBarColor", "I") };
            gui::draw_lock_bar(&mut fb, &status_state, gui::lock_dark(), color);
        }
        gui::apply_brightness(&mut fb);
        // ---- System animations (Android 2) ----
        // Activity change: previous frame slides/fades out while
        // the new one slides in (open: from right; close/home:
        // new from left). Overlay entry: fade+rise over 180ms.
        let fg = self.activity_stack.last().map(|r| format!("{}/{}", r.package, r.descriptor)).unwrap_or_default();
        if !self.last_foreground.is_empty() && fg != self.last_foreground {
            if let Some(prev) = self.last_frame.take() {
                if prev.width == width && prev.height == height {
                    if prev.pixels.len() == width*height && width>0 && height>0 {
                    if let Some(task) = self.recent_tasks.iter_mut().find(|r| format!("{}/{}",r.package,r.descriptor)==self.last_foreground) {
                        let (tw, th) = (180usize, 390usize);
                        let mut img=gui::GuiImage::new(tw,th,0xff00_0000);
                        for y in 0..th { for x in 0..tw {
                            img.pixels[y*tw+x]=prev.pixels[(y*prev.height/th)*prev.width+x*prev.width/tw];
                        }}
                        task.preview=Some(std::sync::Arc::new(img));
                    }
                    }
                    let opening = self.activity_stack.len() > 1;
                    self.transition = Some((prev, std::time::Instant::now(), opening));
                }
            }
        }
        self.last_foreground = fg;
        self.finish_launch_timing();
        let overlay_now = format!("d{}m{}s{}r{}k{}",
            dialog_item.is_some() as u8, menu_panel.is_some() as u8,
            0, recents_items.is_some() as u8, keyboard as u8);
        if overlay_now != self.overlay_key {
            let was_none = self.overlay_key.is_empty() || self.overlay_key == "d0m0s0r0k0";
            self.overlay_key = overlay_now;
            if !was_none || dialog_item.is_some() || menu_panel.is_some() || recents_items.is_some() || keyboard {
                if self.last_frame.is_some() {
                    self.overlay_since = Some(std::time::Instant::now());
                }
            }
        }
        let ease = |t: f32| 1.0 - (1.0 - t).powi(3);
        if let Some((prev, since, opening)) = self.transition.take() {
            let t = (since.elapsed().as_millis() as f32 / 220.0).clamp(0.0, 1.0);
            if t < 1.0 && prev.width == width && prev.height == height {
                let e = ease(t);
                let shift = ((1.0 - e) * width as f32) as i32;
                gui::slide_over(&mut fb, &prev, if opening { shift } else { -shift }, e);
                self.transition = Some((prev, since, opening));
            }
        } else if let Some(since) = self.overlay_since {
            let t = (since.elapsed().as_millis() as f32 / 180.0).clamp(0.0, 1.0);
            if t < 1.0 {
                // Anotado, siempre desde el mismo punto: si no, cada fotograma
                // llevaría dentro todos los anteriores.
                let from = if fb.recorded() { self.fade_base.get_or_insert_with(|| self.last_frame.clone()) } else { &self.last_frame };
                if let Some(prev) = from {
                    if prev.width == width && prev.height == height {
                        let e = ease(t);
                        gui::fade_from(&mut fb, prev, e);
                    }
                }
            } else {
                self.overlay_since = None;
            }
        }
        if self.overlay_since.is_none() { self.fade_base = None; }
        fb.seal();
        // Lo que ya está en pantalla vale de fondo si baja la cortina.
        self.plain_frame_print = (shade <= 0.001 && !fb.recorded() && self.transition.is_none() && self.overlay_since.is_none())
            .then_some(app_print);
        let fb = std::sync::Arc::new(fb);
        if let Some(old) = self.last_frame.replace(fb.clone()) {
            if self.old_frames.len() == 4 { self.old_frames.remove(0); }
            self.old_frames.push(old);
        }
        if self.drawer_canvas.is_some() && self.tree_has_dirty_rect() {
            self.drawer_canvas = None;
        }
        // The frame honoured every invalidate(): dirty rects clear.
        if let Some(root) = self.content_view.as_mut() {
            clear_dirty(root);
        }
        // Store the pre-render fingerprint: state changed by
        // onLayout/onDraw during this frame differs from it and
        // correctly triggers one more frame next time.
        self.last_frame_fingerprint = Some(fingerprint);
        self.last_frame_size = size_key;
        self.force_render = std::mem::take(&mut self.next_frame);
        FrameState::Drawn(fb)
    }

    /// Notifications currently posted, oldest first.
    pub fn notification_items(&self) -> Vec<gui::NotificationItem> {
        self.notifications.iter().map(|n| n.item.clone()).collect()
    }

    pub fn shade_open(&self) -> bool {
        self.shade_open
    }

    /// Apertura/cierre programático, al instante (capturas, --shade,
    /// cerrar al abrir Ajustes o una notificación).
    pub fn set_shade_open(&mut self, open: bool) {
        self.shade_drag = None;
        self.shade_anim = None;
        self.shade_fraction = if open { 1.0 } else { 0.0 };
        if self.shade_open != open {
            self.shade_open = open;
            self.log_framework(format!(
                "cortina de notificaciones {}",
                if open { "desplegada" } else { "cerrada" }
            ));
        }
        self.force_render = true;
    }

    pub fn shade_fraction(&self) -> f32 {
        self.shade_fraction
    }

    fn shade_height_px(&self) -> i32 {
        self.display_height.max(1)
    }

    /// Asentarse abierta o cerrada desde donde esté (al soltar el dedo
    /// o al tocar la barra): 220 ms, sin bajar de golpe.
    fn animate_shade(&mut self, open: bool) {
        let to = if open { 1.0 } else { 0.0 };
        if (self.shade_fraction - to).abs() < 0.001 {
            self.set_shade_open(open);
            return;
        }
        self.shade_open = true;
        self.shade_anim = Some((self.shade_fraction, to, std::time::Instant::now()));
        self.force_render = true;
        self.log_framework(format!(
            "cortina de notificaciones {}",
            if open { "desplegada" } else { "cerrada" }
        ));
    }

    fn advance_shade(&mut self) {
        let Some((from, to, since)) = self.shade_anim else { return };
        let t = (since.elapsed().as_millis() as f32 / 220.0).clamp(0.0, 1.0);
        let e = 1.0 - (1.0 - t).powi(3);
        self.shade_fraction = from + (to - from) * e;
        if t >= 1.0 {
            self.shade_anim = None;
            self.shade_fraction = to;
            self.shade_open = to > 0.5;
        }
        self.force_render = true;
    }

    /// Dedo en la cortina (0 baja, 1 se mueve, 2 se levanta), como el
    /// brillo: al arrastrar, la cortina sigue al dedo píxel a píxel;
    /// al soltar se asienta abierta o cerrada. `true` si el gesto es
    /// suyo; un toque sin arrastre no lo captura (vale el clic).
    pub fn shade_touch(&mut self, phase: u8, x: i32, y: i32) -> bool {
        gui::set_density(self.density);
        if !self.status_bar || self.is_locked() || self.power_menu || self.recents_open {
            if phase == 2 { self.shade_drag = None; }
            return false;
        }
        match phase {
            0 => {
                if self.brightness_held { return false; }
                // Cerrada, solo se coge desde la barra de estado;
                // abierta o a medias, desde cualquier sitio de ella.
                if self.shade_fraction <= 0.001 && y >= gui::status_bar_h() { return false; }
                self.shade_anim = None;
                self.shade_drag = Some((x, y, self.shade_fraction, false, y, std::time::Instant::now(), 0.0));
                false
            }
            1 => {
                let Some((x0, y0, start, captured, last_y, last_at, vel)) = self.shade_drag else { return false };
                let now = std::time::Instant::now();
                let dt = now.duration_since(last_at).as_secs_f32();
                let vel = if dt > 0.001 { vel * 0.7 + 0.3 * (y - last_y) as f32 / dt } else { vel };
                let (dx, dy) = (x - x0, y - y0);
                let captured = captured || (dy.abs() > gui::dp(12.0) && dy.abs() >= dx.abs());
                if captured {
                    self.shade_open = true;
                    self.shade_fraction = (start + dy as f32 / self.shade_height_px() as f32).clamp(0.0, 1.0);
                    self.force_render = true;
                }
                self.shade_drag = Some((x0, y0, start, captured, y, now, vel));
                captured
            }
            _ => {
                let Some((_, y0, start, captured, _, _, vel)) = self.shade_drag.take() else { return false };
                if !captured { return false; }
                let dy = y - y0;
                let fling = gui::dp(400.0) as f32;
                let open = if vel > fling {
                    true
                } else if vel < -fling {
                    false
                } else if start <= 0.001 {
                    dy > gui::dp(24.0)
                } else if start >= 0.999 {
                    dy >= -gui::dp(24.0)
                } else {
                    self.shade_fraction > 0.5
                };
                self.animate_shade(open);
                true
            }
        }
    }

    /// Android 17 Quick Settings tile tap: flips the setting. Wifi and
    /// airplane mode change the status bar icons; the flashlight drives
    /// the rear flash LED when the kernel exposes it (Galaxy M11).
    pub fn toggle_qs_tile(&mut self, i: usize) -> String {
        let mut qs = gui::qs_state();
        let label = gui::QS_TILE_LABELS.get(i).copied().unwrap_or("?");
        let on = match i {
            0 if crate::wifi::state().available => {
                let on = crate::wifi::state().link == crate::wifi::Link::Off;
                crate::wifi::send(crate::wifi::Command::Enable(on)) && on
            }
            0 => {
                self.status_state.wifi_level = if self.status_state.wifi_level.is_some() { None } else { Some(4) };
                self.status_state.wifi_level.is_some()
            }
            1 => { qs.bluetooth = !qs.bluetooth; qs.bluetooth }
            2 => {
                qs.flashlight = !qs.flashlight;
                let led = write_torch(qs.flashlight);
                self.log_framework(format!("linterna: LED {}", if led { "del kernel" } else { "no disponible en este equipo" }));
                qs.flashlight
            }
            3 => {
                qs.dnd = !qs.dnd;
                // DND silences the ringer like AudioManager.RINGER_MODE_SILENT.
                self.services.ringer_mode = if qs.dnd { 0 } else { 2 };
                qs.dnd
            }
            4 => { qs.auto_rotate = !qs.auto_rotate; qs.auto_rotate }
            5 => {
                qs.airplane = !qs.airplane;
                self.status_state.wifi_level = if qs.airplane { None } else { Some(4) };
                qs.airplane
            }
            6 => { qs.battery_saver = !qs.battery_saver; qs.battery_saver }
            _ => { qs.location = !qs.location; qs.location }
        };
        gui::set_qs_state(qs);
        self.force_render = true;
        let what = format!("{label} {}", if on { "activado" } else { "desactivado" });
        self.log_framework(format!("SystemUI 17: {what}"));
        what
    }

    /// Finish a Gallery gesture without dispatching an item click.
    pub fn swipe_gallery(&mut self, x: i32, y: i32, end_x: i32, end_y: i32) -> Result<Option<i32>, VmError> {
        if self.shade_open || self.recents_open || self.active_menu.is_some()
            || self.active_dialog.is_some() || self.search_dialog.is_some()
            || x.abs_diff(end_x) < 8 || x.abs_diff(end_x) <= y.abs_diff(end_y)
        {
            return Ok(None);
        }
        let Some((gallery, position)) = self.content_view.as_ref()
            .and_then(|root| root.gallery_target(x, y, end_x.saturating_sub(x)))
        else { return Ok(None); };
        self.call_instance(gallery, "setSelection", "(IZ)V", &[gallery, position as u32, 0])?;
        self.force_render = true;
        Ok(Some(position))
    }

    /// Vertical swipe on the status bar / shade (host drag):
    /// pulling down from the bar opens the shade, pushing up
    /// closes it, like the original.
    /// A touch that belongs to the status bar/shade (starts on the
    /// bar, or the shade is open): the content underneath must not
    /// scroll or drag with it.
    pub fn touch_is_shade_gesture(&self, from_y: i32) -> bool {
        gui::set_density(self.density);
        self.status_bar && (self.shade_open || self.shade_fraction > 0.001 || from_y < gui::status_bar_h())
    }

    pub fn swipe_vertical(&mut self, from_y: i32, to_y: i32) -> bool {
        gui::set_density(self.density);
        if !self.status_bar {
            return false;
        }
        if self.shade_fraction < 0.5 && from_y < gui::status_bar_h() && to_y - from_y > gui::dp(24.0) {
            self.animate_shade(true);
            return true;
        }
        if self.shade_fraction >= 0.5 && from_y - to_y > gui::dp(24.0) {
            self.animate_shade(false);
            return true;
        }
        false
    }

    /// Toque en una notificación, en la cortina o en el bloqueo.
    fn open_notification(&mut self, i: usize) -> Result<Option<String>, VmError> {
        let Some(n) = self.notifications.get(i).cloned() else {
            return Ok(None);
        };
        self.set_shade_open(false);
        let mut what = format!("notificación {:?} pulsada", n.item.title);
        if n.content_intent != 0 {
            match self.send_pending_intent(n.content_intent) {
                Ok(desc) => what = format!("{what} -> PendingIntent {desc}"),
                Err(e) => {
                    self.log_framework(format!(
                        "PendingIntent de la notificación falló: {e:?}"
                    ));
                    return Err(e);
                }
            }
        } else {
            self.log_framework(
                "notificación pulsada sin contentIntent (nada que lanzar)".into(),
            );
        }
        // FLAG_AUTO_CANCEL: tapping removes it.
        if n.flags & 0x10 != 0 {
            self.notifications
                .retain(|m| !(m.tag == n.tag && m.id == n.id && m.package == n.package));
            self.log_framework("notificación auto-cancelada tras el clic".into());
        }
        Ok(Some(what))
    }

    /// SystemUI click handling: status bar toggles the shade; with
    /// the shade open, row clicks fire the notification's
    /// PendingIntent, Clear removes clearable notifications, and
    /// tapping the dimmed area closes it. None = not SystemUI.
    fn system_ui_click(&mut self, x: i32, y: i32) -> Result<Option<String>, VmError> {
        if !self.status_bar {
            return Ok(None);
        }
        if y < gui::status_bar_h() {
            let open = self.shade_fraction < 0.5;
            self.animate_shade(open);
            return Ok(Some(format!(
                "barra de estado: cortina {}",
                if open { "desplegada" } else { "cerrada" }
            )));
        }
        if !self.shade_open {
            return Ok(None);
        }
        if self.shade_fraction < 0.999 {
            return Ok(Some("cortina en movimiento".into()));
        }
        match gui::shade_hit(x, y, self.last_render_width, self.notifications.len()) {
            Some(gui::ShadeHit::Tile(i)) => Ok(Some(self.toggle_qs_tile(i))),
            Some(gui::ShadeHit::Brightness(level)) => {
                self.move_brightness(level as f32 / 255.0);
                let level = gui::qs_state().brightness.to_string();
                self.settings_put("system", "screen_brightness", &level);
                self.brightness_changed();
                Ok(Some(format!("brillo {level}")))
            }
            Some(gui::ShadeHit::Settings) => {
                self.set_shade_open(false);
                match self.launch_package("com.android.settings") {
                    Ok(d) => Ok(Some(format!("Ajustes: {d}"))),
                    Err(e) => {
                        self.log_framework(format!("SystemUI 17: Ajustes no disponible: {e:?}"));
                        Ok(Some("Ajustes no instalado".into()))
                    }
                }
            }
            Some(gui::ShadeHit::Power) => {
                self.set_shade_open(false);
                self.open_power_menu();
                Ok(Some("menú de apagado".into()))
            }
            Some(gui::ShadeHit::Close) => {
                self.set_shade_open(false);
                Ok(Some("cortina cerrada".into()))
            }
            Some(gui::ShadeHit::Clear) => {
                let before = self.notifications.len();
                // Ongoing notifications (FLAG_ONGOING_EVENT) survive
                // Clear, like Android; the rest are removed and
                // their deleteIntents fired.
                let mut kept = Vec::new();
                let mut deleted = Vec::new();
                for n in self.notifications.drain(..) {
                    if n.flags & 0x2 != 0 {
                        kept.push(n);
                    } else {
                        deleted.push(n);
                    }
                }
                self.notifications = kept;
                for n in &deleted {
                    if n.delete_intent != 0 {
                        let _ = self.send_pending_intent(n.delete_intent);
                    }
                }
                self.set_shade_open(false);
                self.log_framework(format!(
                    "cortina: Clear borró {} notificaciones ({} ongoing quedan)",
                    deleted.len(),
                    self.notifications.len()
                ));
                let _ = before;
                Ok(Some(format!("Clear: {} notificaciones borradas", deleted.len())))
            }
            Some(gui::ShadeHit::Theme) => {
                let dark = !gui::lock_dark();
                self.set_lock_dark(dark);
                Ok(Some(format!("pantalla de bloqueo {}", if dark { "oscura" } else { "clara" })))
            }
            Some(gui::ShadeHit::Row(i)) => self.open_notification(i),
            None => Ok(Some("cortina: zona no clicable".into())),
        }
    }

    /// Scroll the deepest scrollable view (ListView/GridView/
    /// ScrollView) at (x,y) by dy px (positive = content moves up,
    /// like dragging up / wheel down). Clamped to content height.
    pub fn scroll_at(&mut self, x: i32, y: i32, dy: i32) -> Option<String> {
        gui::set_density(self.density);
        if self.scroll_app_view(x, y, dy) { return Some("lista de la app".into()); }
        fn max_scroll(node: &gui::ViewNode) -> i32 {
            if node.simple_name() == "HorizontalScrollView" {
                (node.content_width - node.bounds.2).max(0)
            } else {
                (node.content_height - node.bounds.3).max(0)
            }
        }
        fn find(node: &mut gui::ViewNode, x: i32, y: i32, dy: i32, movable_only: bool) -> Option<&mut gui::ViewNode> {
            if node.visibility != 0 { return None; }
            let (bx, by, bw, bh) = node.bounds;
            if x < bx || y < by || x >= bx + bw || y >= by + bh { return None; }
            let scrollable = node.adapter_view || matches!(node.simple_name(), "ListView" | "GridView" | "ExpandableListView" | "ScrollView" | "HorizontalScrollView");
            // Deepest movable scrollable wins: an inner container
            // already at its end (or with no overflow) must not
            // swallow the drag — the outer list still moves,
            // like Android nested scrolling.
            let mut found_child = false;
            for child in node.children.iter_mut().rev() {
                if find(child, x, y, dy, movable_only).is_some() { found_child = true; break; }
            }
            if found_child {
                // Re-find to return the reference (borrow checker).
                for child in node.children.iter_mut().rev() {
                    if let Some(n) = find(child, x, y, dy, movable_only) { return Some(n); }
                }
                return None;
            }
            if scrollable {
                if !movable_only {
                    return Some(node);
                }
                let max = max_scroll(node);
                if (dy > 0 && node.scroll_offset < max) || (dy < 0 && node.scroll_offset > 0) {
                    return Some(node);
                }
            }
            None
        }
        let root = self.content_view.as_mut()?;
        let node = match find(root, x, y, dy, true) {
            Some(n) => n,
            None => {
                let root = self.content_view.as_mut()?;
                find(root, x, y, dy, false)?
            }
        };
        let max = max_scroll(node);
        let old = node.scroll_offset;
        node.scroll_offset = old.saturating_add(dy).clamp(0, max);
        if node.scroll_offset == old { return None; }
        self.services.tree_scrolled = true;
        let what = format!("{} scroll {} -> {} (max {})", node.simple_name(), old, node.scroll_offset, max);
        self.force_render = true;
        self.log_framework(what.clone());
        Some(what)
    }

    /// Dialog/menu/keyboard overlay clicks take priority, like
    /// Android windows above the activity.
    fn overlay_click(&mut self, x: i32, y: i32) -> Result<Option<String>, VmError> {
        let width = self.last_render_width;
        let full_height = if self.services.last_render_height > 0 {
            self.services.last_render_height
        } else {
            self.display_height
        };
        // Con el teclado abierto, las teclas dejan sitio a la línea de gestos.
        let height = full_height - self.nav_inset();
        if self.search_dialog.is_some() {
            if gui::search_go_hit(x, y, width) {
                return self.submit_search();
            }
            let (_, top, _, h) = gui::search_bar_rect(width);
            if y >= top && y < top + h {
                return Ok(Some("búsqueda: barra".into()));
            }
        }
        self.sync_dialogs();
        if let Some(dialog) = self.active_dialog.clone() {
            match gui::dialog_hit(x, y, width, height, &dialog.item) {
                gui::DialogHit::Button(i) => {
                    let (which, listener) = dialog.button_listeners.get(i).copied().unwrap_or((0, 0));
                    self.active_dialog = None;
                    if listener != 0 {
                        self.call_instance(listener, "onClick", "(Landroid/content/DialogInterface;I)V", &[listener, dialog.handle, which as u32])?;
                    }
                    if dialog.dismiss_listener != 0 {
                        let _ = self.call_instance(dialog.dismiss_listener, "onDismiss", "(Landroid/content/DialogInterface;)V", &[dialog.dismiss_listener, dialog.handle]);
                    }
                    self.log_framework(format!("diálogo: botón {which} pulsado"));
                    return Ok(Some(format!("diálogo botón {which}")));
                }
                gui::DialogHit::Item(i) => {
                    let listener = dialog.item_listener;
                    self.active_dialog = None;
                    if listener != 0 {
                        self.call_instance(listener, "onClick", "(Landroid/content/DialogInterface;I)V", &[listener, dialog.handle, i as u32])?;
                    }
                    self.log_framework(format!("diálogo: item {i} pulsado"));
                    return Ok(Some(format!("diálogo item {i}")));
                }
                gui::DialogHit::Outside => {
                    if dialog.cancelable {
                        self.active_dialog = None;
                        if dialog.cancel_listener != 0 {
                            let _ = self.call_instance(dialog.cancel_listener, "onCancel", "(Landroid/content/DialogInterface;)V", &[dialog.cancel_listener, dialog.handle]);
                        }
                        return Ok(Some("diálogo cancelado (fuera)".into()));
                    }
                    return Ok(Some("diálogo modal: clic fuera ignorado".into()));
                }
            }
        }
        if let Some(menu) = self.active_menu.clone() {
            match gui::menu_hit(x, y, width, height, &menu.panel) {
                Some(i) => {
                    let item = menu.item_handles.get(i).copied().unwrap_or(0);
                    let activity = menu.activity;
                    self.active_menu = None;
                    let mut handled = false;
                    if activity != 0 && item != 0 {
                        if let Ok(Outcome::ReturnInt(v)) = self.call_instance(activity, "onOptionsItemSelected", "(Landroid/view/MenuItem;)Z", &[activity, item]) {
                            handled = v != 0;
                        }
                    }
                    self.log_framework(format!("menú: item {i} pulsado, onOptionsItemSelected={handled}"));
                    return Ok(Some(format!("menú item {i}")));
                }
                None => {
                    self.active_menu = None;
                    return Ok(Some("menú cerrado".into()));
                }
            }
        }
        if self.keyboard_open && (self.focused_view != 0 || self.search_dialog.is_some()) {
            if let Some(key) = gui::keyboard_hit(x, y, width, height) {
                gui::turn_key_page(key);
                self.force_render = true;
                // Lo que se escribe puede ser una contraseña: no se cuenta.
                return match key {
                    gui::KeyHit::Shift | gui::KeyHit::Symbols => Ok(Some("teclado: otra página".into())),
                    gui::KeyHit::Char(c) => Ok(self.type_text(&c.to_string())?.map(|_| "teclado: tecla".into())),
                    gui::KeyHit::Space => Ok(self.type_text(" ")?.map(|_| "teclado: espacio".into())),
                    gui::KeyHit::Backspace => Ok(self.backspace_text()?.map(|_| "teclado: borrar".into())),
                    gui::KeyHit::Enter => {
                        if self.search_dialog.is_some() {
                            self.submit_search()
                        } else {
                            self.enter_text().map(|_| Some("teclado: Enter".into()))
                        }
                    }
                    gui::KeyHit::Hide => { self.keyboard_open = false; Ok(Some("teclado oculto".into())) }
                };
            }
        }
        Ok(None)
    }

    /// Cada diálogo es una ventana de su actividad: se esconde con ella,
    /// vuelve con ella y desaparece si se destruye.
    pub(crate) fn sync_dialogs(&mut self) {
        if self.active_dialog.is_none() && self.hidden_dialogs.is_empty() { return; }
        let Some(top) = self.activity_stack.last().map(|r| r.handle) else { return };
        if self.active_dialog.as_ref().is_some_and(|d| d.owner != 0 && d.owner != top) {
            self.hidden_dialogs.extend(self.active_dialog.take());
            self.force_render = true;
        }
        let alive: Vec<u32> = self.activity_stack.iter().chain(&self.parked_tasks).map(|r| r.handle).collect();
        self.hidden_dialogs.retain(|d| alive.contains(&d.owner));
        if self.active_dialog.is_none() {
            if let Some(i) = self.hidden_dialogs.iter().rposition(|d| d.owner == top) {
                self.active_dialog = Some(self.hidden_dialogs.remove(i));
                self.force_render = true;
            }
        }
    }

    pub fn dialog_open(&self) -> bool { self.active_dialog.is_some() }
    pub fn menu_open(&self) -> bool { self.active_menu.is_some() }
    pub fn keyboard_open(&self) -> bool {
        self.keyboard_open && (self.focused_view != 0 || self.search_dialog.is_some())
    }

    /// Open the Android 2 system search dialog for an activity.
    pub(crate) fn open_search_dialog(&mut self, activity: u32, initial: &str) {
        self.search_dialog = Some((activity, initial.to_string()));
        self.keyboard_open = true;
        self.force_render = true;
        self.log_framework(format!("búsqueda del sistema abierta (inicial {initial:?})"));
    }

    /// Submit the search dialog: ACTION_SEARCH intent with the
    /// query extra delivered to the searchable activity, like
    /// Android (setIntent + onNewIntent for singleTop).
    pub(crate) fn submit_search(&mut self) -> Result<Option<String>, VmError> {
        let Some((activity, query)) = self.search_dialog.take() else {
            return Ok(None);
        };
        self.keyboard_open = false;
        self.force_render = true;
        let intent = self.alloc_object("Landroid/content/Intent;")?;
        let action = self.alloc_string("android.intent.action.SEARCH");
        self.set_obj_field(intent, "Landroid/content/Intent;", "mAction", "Ljava/lang/String;", action);
        let q = self.alloc_string(&query);
        self.set_obj_field(intent, "Landroid/content/Intent;", "extra:query", "Ljava/lang/Object;", q);
        self.set_obj_field(activity, "Landroid/app/Activity;", "mIntent", "Landroid/content/Intent;", intent);
        self.log_framework(format!("búsqueda enviada: {query:?}"));
        self.call_instance(activity, "onNewIntent", "(Landroid/content/Intent;)V", &[activity, intent])?;
        Ok(Some(format!("búsqueda {query:?}")))
    }

    /// Dispatch a host mouse click at framebuffer coordinates to the
    /// deepest clickable view: calls its OnClickListener.onClick(view)
    /// in the VM when one is set. Returns what was hit, if anything.
    pub fn click_at(&mut self, x: i32, y: i32) -> Result<Option<String>, VmError> {
        gui::set_density(self.density);
        self.force_render = true;
        // Power menu is modal over everything, nav bar included.
        if self.power_menu {
            let height = if self.services.last_render_height > 0 {
                self.services.last_render_height
            } else {
                self.display_height
            };
            return Ok(Some(match gui::power_menu_hit(x, y, self.last_render_width, height) {
                Some(gui::PowerMenuHit::Item(action)) => {
                    self.power_menu = false;
                    self.power_action = Some(action);
                    let label = gui::POWER_MENU.iter().find(|(a, _)| *a == action).map(|(_, l)| *l).unwrap_or("");
                    self.log_framework(format!("menú de apagado: {label}"));
                    format!("menú de apagado: {label}")
                }
                Some(gui::PowerMenuHit::Close) => {
                    self.power_menu = false;
                    "menú de apagado: cerrado".to_string()
                }
                None => "menú de apagado: título".to_string(),
            }));
        }
        // La zona de gestos no se queda los toques: ver nav_touch_up.
        if self.nav_bar {
            let height = if self.services.last_render_height > 0 {
                self.services.last_render_height
            } else {
                self.display_height
            };
            if self.recents_open {
                match gui::recents_hit(x, y, self.last_render_width, height, self.recent_tasks.len()) {
                    Some(gui::RecentsHit::Row(i)) => {
                        return Ok(Some(self.switch_to_recent(i)?));
                    }
                    Some(gui::RecentsHit::Close) => {
                        self.recents_open = false;
                        return Ok(Some("recientes: cerrado".into()));
                    }
                    None => return Ok(Some("recientes: zona no clicable".into())),
                }
            }
        }
        if let Some(what) = self.overlay_click(x, y)? {
            return Ok(Some(what));
        }
        if let Some(what) = self.system_ui_click(x, y)? {
            return Ok(Some(what));
        }
        if let Some(r) = self.window_click(x, y) { return r.map(Some); }
        if self.home_touch(0, x, y) {
            self.home_touch(2, x, y);
            return Ok(Some("launcher: toque".into()));
        }
        // Listeners live on the View objects; nodes synthesised,
        // cloned or moved between trees can miss the mirror.
        // Re-sync from the object fields before hit-testing, or
        // ES home categories (listener set while detached, then
        // rebuilt) look non-clickable and the scroll parent's
        // OnTouchListener swallows the tap.
        {
            fn collect(node: &gui::ViewNode, out: &mut Vec<u32>) {
                if node.handle != 0 {
                    out.push(node.handle);
                }
                for c in &node.children {
                    collect(c, out);
                }
            }
            let mut handles = Vec::new();
            if let Some(root) = self.content_view.as_ref() {
                collect(root, &mut handles);
            }
            let mut sync: Vec<(u32, u32, u32)> = Vec::new();
            for h in handles {
                let click = self.obj_field(
                    h,
                    "Landroid/view/View;",
                    "mOnClickListener",
                    "Landroid/view/View$OnClickListener;",
                );
                let touch = self.obj_field(
                    h,
                    "Landroid/view/View;",
                    "mOnTouchListener",
                    "Landroid/view/View$OnTouchListener;",
                );
                // setClickable antes de entrar en el árbol (constructor
                // de una vista propia) también cuenta: sin esto, la
                // píldora de la cámara no recibía el toque en el M11.
                let hclass = self.object_class(h).unwrap_or("Landroid/view/View;").to_string();
                let clickable = self.obj_field(h, &hclass, "view:clickable", "I");
                if click != 0 || touch != 0 || clickable != 0 {
                    sync.push((h, click, touch));
                }
            }
            for (h, click, touch) in sync {
                if let Some(node) = self.find_view_node_mut(h) {
                    node.clickable = true;
                    if click != 0 {
                        node.on_click_listener = click;
                    }
                    if touch != 0 {
                        node.on_touch_listener = touch;
                    }
                }
            }
        }
        let hit = match self.content_view.as_ref() {
            Some(root) => gui::hit_test_full(root, x, y),
            None => None,
        };
        let Some(hit) = hit else {
            return Ok(None);
        };
        let class = self
            .object_class(hit.view)
            .unwrap_or("Landroid/view/View;")
            .to_string();
        let drawer = "Landroid/widget/SlidingDrawer;";
        let owner = self.obj_field(hit.view, drawer, "owner", drawer);
        if owner != 0 {
            if self.obj_field(owner, drawer, "locked", "Z") != 0 { return Ok(None); }
            let open = self.obj_field(owner, drawer, "opened", "Z") == 0;
            self.set_drawer_open(owner, open)?;
            return Ok(Some(format!("SlidingDrawer open={open}")));
        }
        // Focus: clicking an EditText focuses it (typing target);
        // clicking elsewhere clears focus, like Android touch mode.
        let is_edit = class.contains("EditText") || class.contains("AutoComplete");
        self.focused_view = if is_edit { hit.view } else { 0 };
        self.keyboard_open = is_edit;
        // Quien pinta su propio `onDraw` ya enseña que está pulsado.
        let paints = self.find_method_declaring(&class, "onDraw", "(Landroid/graphics/Canvas;)V")
            .is_some_and(|(_, m)| matches!(m.kind, object::MethodKind::Code { .. }));
        if let Some(root) = self.content_view.as_mut() {
            fn set_pressed(node: &mut gui::ViewNode, handle: u32, paints: bool) {
                node.pressed = handle != 0 && node.handle == handle;
                if node.pressed && paints { node.custom_on_draw = true; }
                for child in &mut node.children { set_pressed(child, handle, paints); }
            }
            set_pressed(root, hit.view, paints);
        }
        if let Some(root) = self.content_view.as_mut() {
            fn set_focus(node: &mut gui::ViewNode, handle: u32) {
                node.focused = handle != 0 && node.handle == handle;
                for child in &mut node.children {
                    set_focus(child, handle);
                }
            }
            set_focus(root, self.focused_view);
        }
        // Preference row click: open its declared intent.
        fn tag_of(node: &gui::ViewNode, handle: u32) -> Option<String> {
            if node.handle == handle { return Some(node.tag.clone()); }
            node.children.iter().find_map(|c| tag_of(c, handle))
        }
        let pref_tag = self.content_view.as_ref()
            .and_then(|r| tag_of(r, hit.view))
            .unwrap_or_default();
        if let Some(key) = pref_tag.strip_prefix("pref-check:") {
            // CheckBoxPreference row: toggle persisted value and
            // the drawn checkbox, like Froyo Settings.
            let prefs = self.prefs_default()?;
            let has = self
                .object(prefs)
                .map(|o| {
                    o.fields.contains_key(&(
                        "Landroid/content/SharedPreferences;".to_string(),
                        format!("extra:{key}"),
                        "Ljava/lang/Object;".to_string(),
                    ))
                })
                .unwrap_or(false);
            let current = if has {
                self.obj_field(
                    prefs,
                    "Landroid/content/SharedPreferences;",
                    &format!("extra:{key}"),
                    "Ljava/lang/Object;",
                ) != 0
            } else {
                // No persisted value yet: current drawn state.
                fn drawn(node: &gui::ViewNode, handle: u32) -> Option<bool> {
                    if node.handle == handle {
                        return node
                            .children
                            .iter()
                            .find(|c| c.simple_name() == "CheckBox")
                            .map(|c| c.checked);
                    }
                    node.children.iter().find_map(|c| drawn(c, handle))
                }
                self.content_view
                    .as_ref()
                    .and_then(|r| drawn(r, hit.view))
                    .unwrap_or(false)
            };
            let next = !current;
            self.set_obj_field(
                prefs,
                "Landroid/content/SharedPreferences;",
                &format!("extra:{key}"),
                "Ljava/lang/Object;",
                u32::from(next),
            );
            let ty_handle = self.alloc_string("b");
            self.set_obj_field(
                prefs,
                "Landroid/content/SharedPreferences;",
                &format!("extra-type:{key}"),
                "Ljava/lang/String;",
                ty_handle,
            );
            self.prefs_save(prefs);
            if let Some(root) = self.content_view.as_mut() {
                fn flip(node: &mut gui::ViewNode, handle: u32, next: bool) {
                    if node.handle == handle {
                        for child in &mut node.children {
                            if child.simple_name() == "CheckBox" {
                                child.checked = next;
                            }
                        }
                    }
                    for child in &mut node.children {
                        flip(child, handle, next);
                    }
                }
                flip(root, hit.view, next);
            }
            self.log_framework(format!(
                "click en preferencia {key} -> {next} (persistido)"
            ));
            return Ok(Some(format!("preferencia {key}={next}")));
        }
        if let Some(spec) = pref_tag.strip_prefix("pref-intent:") {
            let parts: Vec<&str> = spec.split('|').collect();
            let (action, pkg, cls) = (parts.first().copied().unwrap_or(""), parts.get(1).copied().unwrap_or(""), parts.get(2).copied().unwrap_or(""));
            let intent = self.alloc_object("Landroid/content/Intent;")?;
            if !action.is_empty() {
                let h = self.alloc_string(action);
                self.set_obj_field(intent, "Landroid/content/Intent;", "mAction", "Ljava/lang/String;", h);
            }
            if !pkg.is_empty() {
                let h = self.alloc_string(pkg);
                self.set_obj_field(intent, "Landroid/content/Intent;", "mPackage", "Ljava/lang/String;", h);
            }
            if !cls.is_empty() {
                let desc = format!("L{};", cls.replace('.', "/"));
                let h = self.alloc_string(&desc);
                self.set_obj_field(intent, "Landroid/content/Intent;", "mComponent", "Ljava/lang/String;", h);
            }
            let activity = self.activity_stack.last().map(|r| r.handle).unwrap_or(hit.view);
            match self.start_activity_intent(intent, activity) {
                Ok(desc) => {
                    self.log_framework(format!("click en preferencia -> startActivity {desc}"));
                    return Ok(Some(format!("preferencia -> {desc}")));
                }
                Err(e) => {
                    self.log_framework(format!("click en preferencia sin resolver: {e:?}"));
                    return Ok(Some("preferencia sin resolver".into()));
                }
            }
        }
        if hit.on_touch_listener != 0 {
            // Android order: OnTouchListener DOWN/UP first; a
            // consumed touch suppresses the click.
            let mut consumed = false;
            // El evento va en coordenadas de la vista, no de la pantalla:
            // con la barra de estado encima, un botón abajo recibía el
            // toque desplazado y no acertaba (cámara: píldora y rojo).
            let (lx, ly) = self.content_view.as_ref()
                .and_then(|root| gui::point_in(root, hit.view, x, y)).unwrap_or((x, y));
            for action in [0u32, 1u32] {
                let ev = self.alloc_object("Landroid/view/MotionEvent;")?;
                self.set_obj_field(ev, "Landroid/view/MotionEvent;", "mAction", "I", action);
                self.set_obj_field(ev, "Landroid/view/MotionEvent;", "mX", "F", (lx as f32).to_bits());
                self.set_obj_field(ev, "Landroid/view/MotionEvent;", "mY", "F", (ly as f32).to_bits());
                let out = self.call_instance(
                    hit.on_touch_listener,
                    "onTouch",
                    "(Landroid/view/View;Landroid/view/MotionEvent;)Z",
                    &[hit.on_touch_listener, hit.view, ev],
                )?;
                if matches!(out, Outcome::ReturnInt(v) if v != 0) {
                    consumed = true;
                }
            }
            self.log_framework(format!("click en {class} -> OnTouchListener.onTouch consumido={consumed}"));
            if consumed {
                return Ok(Some(format!("{class} onTouch")));
            }
        }
        // Un clic es View.performClick(): si la vista lo redefine (las
        // pestañas de Material), manda ella; su `super` avisa al listener.
        let own_code = |vm: &Vm, name: &str, sig: &str| vm.find_method_declaring(&class, name, sig)
            .is_some_and(|(_, m)| matches!(m.kind, MethodKind::Code { .. }));
        if hit.view != 0 && own_code(self, "performClick", "()Z") && !own_code(self, "onTouchEvent", "(Landroid/view/MotionEvent;)Z") {
            self.call_instance(hit.view, "performClick", "()Z", &[hit.view])?;
            self.log_framework(format!("click en {class} -> performClick"));
            return Ok(Some(format!("{class} performClick")));
        }
        if hit.on_click_listener == 0 && hit.on_touch_listener == 0 {
            // Custom views that handle taps in onTouchEvent
            // (ES home sections, gesture panels): dispatch
            // DOWN/UP deepest-first to overrides, stop on consume.
            for &target in hit.path.iter().rev() {
                if target == 0 { continue; }
                let tclass = self.object_class(target).unwrap_or("").to_string();
                let overrides = self.classes.get(&tclass).map(|info| {
                    info.methods.iter().any(|m| m.name == "onTouchEvent"
                        && matches!(m.kind, MethodKind::Code { .. }))
                }).unwrap_or(false);
                if !overrides { continue; }
                let mut consumed = false;
                let (lx, ly) = self.content_view.as_ref()
                    .and_then(|root| gui::point_in(root, target, x, y)).unwrap_or((x, y));
                for action in [0u32, 1u32] {
                    let ev = self.alloc_object("Landroid/view/MotionEvent;")?;
                    self.set_obj_field(ev, "Landroid/view/MotionEvent;", "mAction", "I", action);
                    self.set_obj_field(ev, "Landroid/view/MotionEvent;", "mX", "F", (lx as f32).to_bits());
                    self.set_obj_field(ev, "Landroid/view/MotionEvent;", "mY", "F", (ly as f32).to_bits());
                    let out = self.call_instance(target, "onTouchEvent",
                        "(Landroid/view/MotionEvent;)Z", &[target, ev])?;
                    if matches!(out, Outcome::ReturnInt(v) if v != 0) { consumed = true; }
                }
                self.log_framework(format!("click -> {tclass}.onTouchEvent consumido={consumed}"));
                if consumed {
                    return Ok(Some(format!("{tclass} onTouchEvent")));
                }
            }
        }
        if hit.on_click_listener != 0 {
            self.call_instance(
                hit.on_click_listener,
                "onClick",
                "(Landroid/view/View;)V",
                &[hit.on_click_listener, hit.view],
            )?;
            self.log_framework(format!("click en {class} -> OnClickListener.onClick ({})", self.object_class(hit.on_click_listener).unwrap_or("?")));
            return Ok(Some(format!("{class} onClick")));
        }
        if hit.group_position >= 0 && hit.list != 0 {
            let list_class = self.object_class(hit.list).unwrap_or("").to_string();
            if self.class_is(&list_class, "Landroid/widget/ExpandableListView;") {
                return self.expandable_click(&hit);
            }
        }
        if hit.item_position >= 0 && hit.on_item_click_listener != 0 {
            // AdapterView.OnItemClickListener.onItemClick(parent, view, position, id)
            let id = self
                .adapter_item_id(hit.list, hit.item_position)
                .unwrap_or(hit.item_position as i64);
            self.call_instance(
                hit.on_item_click_listener,
                "onItemClick",
                "(Landroid/widget/AdapterView;Landroid/view/View;IJ)V",
                &[
                    hit.on_item_click_listener,
                    hit.list,
                    hit.view,
                    hit.item_position as u32,
                    (id as u64 & 0xffff_ffff) as u32,
                    ((id as u64) >> 32) as u32,
                ],
            )?;
            self.log_framework(format!(
                "click en fila {} -> OnItemClickListener.onItemClick",
                hit.item_position
            ));
            return Ok(Some(format!("fila {} onItemClick", hit.item_position)));
        }
        if hit.item_position >= 0 {
            // ListActivity.onListItemClick override (no listener).
            if let Some(activity) = self.activity_stack.last().map(|r| r.handle) {
                let id = self
                    .adapter_item_id(hit.list, hit.item_position)
                    .unwrap_or(hit.item_position as i64);
                self.call_instance(
                    activity,
                    "onListItemClick",
                    "(Landroid/widget/ListView;Landroid/view/View;IJ)V",
                    &[
                        activity,
                        hit.list,
                        hit.view,
                        hit.item_position as u32,
                        (id as u64 & 0xffff_ffff) as u32,
                        ((id as u64) >> 32) as u32,
                    ],
                )?;
                self.log_framework(format!(
                    "click en fila {} -> Activity.onListItemClick",
                    hit.item_position
                ));
                return Ok(Some(format!("fila {} onListItemClick", hit.item_position)));
            }
        }
        if is_edit {
            self.log_framework(format!("click en {class} -> foco de edición"));
            return Ok(Some(format!("{class} foco")));
        }
        self.log_framework(format!("click en {class} sin OnClickListener"));
        Ok(Some(format!("{class} sin listener")))
    }

    /// Type text into the focused EditText (host keyboard / --type).
    /// Appends at the end (no selection model yet), updates the node
    /// text the app reads via getText, and fires TextWatcher
    /// callbacks the app registered. Returns the new text.
    pub fn type_text(&mut self, text: &str) -> Result<Option<String>, VmError> {
        self.force_render = true;
        if let Some((_, query)) = &mut self.search_dialog {
            if text == "\u{8}" {
                query.pop();
            } else {
                query.push_str(text);
            }
            return Ok(Some(query.clone()));
        }
        if let Some(t) = self.web_text(text) { return Ok(Some(t)); }
        if self.focused_view == 0 {
            // Focus the first EditText in the tree, like tapping it.
            fn first_edit(node: &gui::ViewNode) -> Option<u32> {
                if (node.simple_name().contains("EditText") || node.simple_name().contains("AutoComplete")) && node.handle != 0 {
                    return Some(node.handle);
                }
                node.children.iter().find_map(first_edit)
            }
            if let Some(handle) = self.content_view.as_ref().and_then(first_edit) {
                self.focused_view = handle;
                if let Some(root) = self.content_view.as_mut() {
                    if let Some(node) = root.find_by_handle(handle) {
                        node.focused = true;
                    }
                }
            }
        }
        let handle = self.focused_view;
        if handle == 0 {
            return Ok(None);
        }
        let (old, new) = {
            let Some(root) = self.content_view.as_mut() else {
                return Ok(None);
            };
            let Some(node) = root.find_by_handle(handle) else {
                return Ok(None);
            };
            let old = node.text.clone();
            if text == "\u{8}" {
                node.text.pop();
            } else {
                node.text.push_str(text);
            }
            (old, node.text.clone())
        };
        let th = self.alloc_string(&new);
        self.set_obj_field(
            handle,
            "Landroid/widget/TextView;",
            "mText",
            "Ljava/lang/CharSequence;",
            th,
        );
        self.log_framework(format!("teclear en EditText: {} -> {} letras", old.chars().count(), new.chars().count()));
        // TextWatcher callbacks registered via addTextChangedListener.
        let watchers: Vec<u32> = self
            .object(handle)
            .map(|o| {
                o.fields
                    .iter()
                    .filter(|(k, _)| k.1.starts_with("textwatcher:"))
                    .map(|(_, v)| *v)
                    .collect()
            })
            .unwrap_or_default();
        for watcher in watchers {
            if watcher == 0 {
                continue;
            }
            let editable = self.alloc_object("Landroid/text/SpannableStringBuilder;")?;
            let eth = self.alloc_string(&new);
            self.set_obj_field(
                editable,
                "Landroid/text/SpannableStringBuilder;",
                "mText",
                "Ljava/lang/String;",
                eth,
            );
            // beforeTextChanged(s, start, count, after) /
            // onTextChanged(s, start, before, count) / afterTextChanged(s)
            let _ = self.call_instance(
                watcher,
                "beforeTextChanged",
                "(Ljava/lang/CharSequence;III)V",
                &[watcher, th, old.chars().count() as u32, 0, text.chars().count() as u32],
            );
            let _ = self.call_instance(
                watcher,
                "onTextChanged",
                "(Ljava/lang/CharSequence;III)V",
                &[watcher, th, old.chars().count() as u32, 0, text.chars().count() as u32],
            );
            self.call_instance(
                watcher,
                "afterTextChanged",
                "(Landroid/text/Editable;)V",
                &[watcher, editable],
            )?;
        }
        Ok(Some(new))
    }

    pub fn backspace_text(&mut self) -> Result<Option<String>, VmError> {
        self.type_text("\u{8}")
    }

    pub fn focused_view(&self) -> u32 {
        self.focused_view
    }

    pub fn output(&self) -> &str {
        &self.output
    }

    /// Mutable reference to the in-process binder driver, used by tests and
    /// by DEX-native overlays to `transact` to locally exported binder objects.
    pub fn binder_driver_mut(&mut self) -> &mut BinderDriver {
        self.service_manager.driver()
    }

    /// Register an in-memory classpath resource (e.g. the JAR entry
    /// `dalvikExecTest/myResource`) served by `Class.getResourceAsStream`.
    pub fn add_resource(&mut self, path: &str, data: impl Into<Vec<u8>>) {
        self.resources.insert(path.to_string(), data.into());
    }

    /// Add a directory searched, classpath-style, by getResourceAsStream.
    pub fn add_resource_root(&mut self, root: impl Into<std::path::PathBuf>) {
        self.resource_roots.push(root.into());
    }

    /// Find a method by name+signature starting at `class` and walking up
    /// the superclass chain. On an exact miss, falls back to name+parameter
    /// types ignoring the return type (covariant returns: a dex invoke
    /// against `Buffer.position(I)Ljava/nio/Buffer;` must find the
    /// bootstrap `ByteBuffer.position(I)Ljava/nio/ByteBuffer;`).
    fn find_method(&self, class: &str, name: &str, sig: &str) -> Option<MethodInfo> {
        self.find_method_declaring(class, name, sig).map(|(_, m)| m)
    }

    /// Método virtual que ejecuta `receiver` al llamar a `named`.name, con
    /// las reglas de acceso de Java (ClassLinker::LinkVirtualMethods).
    fn overriding_method(&self, receiver: &str, named: &str, name: &str, sig: &str) -> Option<(String, MethodInfo)> {
        fn package(class: &str) -> &str { class.rsplit_once('/').map_or("", |p| p.0) }
        let base = self.find_method_declaring(named, name, sig)?;
        let open = base.1.access_flags & 0x5 != 0;
        let mut cur = Some(receiver.to_string());
        while let Some(class) = cur {
            if class == base.0 { break; }
            let info = self.classes.get(&class)?;
            if let Some(m) = info.methods.iter().find(|m| m.name == name && m.signature == sig) {
                if m.access_flags & 0x2 == 0 && (open || package(&class) == package(&base.0)) {
                    return Some((class, m.clone()));
                }
            }
            cur = info.superclass.clone();
        }
        Some(base)
    }

    fn find_method_declaring(
        &self,
        class: &str,
        name: &str,
        sig: &str,
    ) -> Option<(String, MethodInfo)> {
        fn hash3(a: &str, b: &str, c: &str) -> u64 {
            // FNV-1a over the three parts with separators.
            let mut h: u64 = 0xcbf29ce484222325;
            for part in [a, b, c] {
                for byte in part.bytes() {
                    h ^= byte as u64;
                    h = h.wrapping_mul(0x100000001b3);
                }
                h ^= 0xff;
                h = h.wrapping_mul(0x100000001b3);
            }
            h
        }
        let hash = hash3(class, name, sig);
        if let Some(bucket) = self.method_cache.borrow().get(&hash) {
            for ((c, n, s), hit) in bucket {
                if c == class && n == name && s == sig {
                    return hit.clone();
                }
            }
        }
        let found = self.find_method_declaring_uncached(class, name, sig);
        let mut cache = self.method_cache.borrow_mut();
        if cache.len() > 65536 { cache.clear(); }
        cache.entry(hash).or_default()
            .push(((class.to_string(), name.to_string(), sig.to_string()), found.clone()));
        found
    }

    fn find_method_declaring_uncached(
        &self,
        class: &str,
        name: &str,
        sig: &str,
    ) -> Option<(String, MethodInfo)> {
        fn params_of(s: &str) -> &str {
            match s.find(')') {
                Some(end) => &s[..=end],
                None => s,
            }
        }
        let want_params = params_of(sig);
        let mut cur = Some(class.to_string());
        while let Some(cname) = cur {
            let info = self.classes.get(&cname)?;
            if let Some(m) = info.methods.iter().find(|m| m.name == name && m.signature == sig) {
                return Some((cname.clone(), m.clone()));
            }
            cur = info.superclass.clone();
        }
        let mut cur = Some(class.to_string());
        while let Some(cname) = cur {
            let info = self.classes.get(&cname)?;
            if let Some(m) = info
                .methods
                .iter()
                .find(|m| m.name == name && params_of(&m.signature) == want_params)
            {
                return Some((cname.clone(), m.clone()));
            }
            cur = info.superclass.clone();
        }
        // Default interface methods (Kotlin/Compose rely on them:
        // CoroutineContext.Element.getKey and friends). Search the
        // interfaces of the class and its superclasses, transitively,
        // for a concrete implementation.
        let mut queue: Vec<String> = Vec::new();
        let mut cur = Some(class.to_string());
        while let Some(cname) = cur {
            for iface in Self::declared_interfaces(&cname) {
                queue.push((*iface).to_string());
            }
            if let Some(ifaces) = self.interfaces_in_dex(&cname) {
                queue.extend(ifaces.iter().cloned());
            }
            cur = self.classes.get(&cname).and_then(|i| i.superclass.clone());
        }
        let mut visited: HashSet<String> = HashSet::new();
        let mut idx = 0;
        while idx < queue.len() {
            let iface = queue[idx].clone();
            idx += 1;
            if !visited.insert(iface.clone()) { continue; }
            if let Some(info) = self.classes.get(&iface) {
                if let Some(m) = info.methods.iter().find(|m| {
                    m.name == name && m.signature == sig
                        && !matches!(m.kind, MethodKind::Abstract)
                }) {
                    return Some((iface.clone(), m.clone()));
                }
                if let Some(sup) = &info.superclass {
                    if sup != "Ljava/lang/Object;" { queue.push(sup.clone()); }
                }
            }
            for parent in Self::declared_interfaces(&iface) {
                queue.push((*parent).to_string());
            }
            if let Some(ifaces) = self.interfaces_in_dex(&iface) {
                queue.extend(ifaces.iter().cloned());
            }
        }
        None
    }

    fn declared_interfaces(class: &str) -> &'static [&'static str] {
        // Interfaces the bootstrap classes (and the JDK interfaces
        // themselves) declare, for check-cast/instance-of: ClassInfo
        // tracks superclasses only, so this table supplies the rest.
        match class {
            forms::PAIR => &[forms::NAME_VALUE],
            "Ljava/util/concurrent/ExecutorService;" => &["Ljava/util/concurrent/Executor;"],
            "Ljava/util/concurrent/AbstractExecutorService;" | "Ljava/util/concurrent/ThreadPoolExecutor;" => {
                &["Ljava/util/concurrent/ExecutorService;", "Ljava/util/concurrent/Executor;"]
            }
            "Ljava/util/concurrent/ScheduledThreadPoolExecutor;" => &[
                "Ljava/util/concurrent/ScheduledExecutorService;",
                "Ljava/util/concurrent/ExecutorService;",
                "Ljava/util/concurrent/Executor;",
            ],
            "Lasteroid/vm/ExecutorWorker;" => &["Ljava/lang/Runnable;"],
            "Ljava/util/concurrent/locks/ReentrantLock;" => &["Ljava/util/concurrent/locks/Lock;", "Ljava/io/Serializable;"],
            "Ljava/util/concurrent/locks/ReentrantReadWriteLock;" => &["Ljava/util/concurrent/locks/ReadWriteLock;", "Ljava/io/Serializable;"],
            "Ljava/util/concurrent/locks/ReentrantReadWriteLock$ReadLock;"
            | "Ljava/util/concurrent/locks/ReentrantReadWriteLock$WriteLock;" => &["Ljava/util/concurrent/locks/Lock;"],
            "Ljava/util/concurrent/ConcurrentHashMap;" => &["Ljava/util/concurrent/ConcurrentMap;", "Ljava/util/Map;"],
            "Ljava/util/concurrent/LinkedBlockingQueue;" | "Ljava/util/concurrent/ArrayBlockingQueue;"
            | "Ljava/util/concurrent/LinkedBlockingDeque;" | "Ljava/util/concurrent/PriorityBlockingQueue;" => &[
                "Ljava/util/concurrent/BlockingQueue;",
                "Ljava/util/Queue;",
                "Ljava/util/Collection;",
                "Ljava/lang/Iterable;",
            ],
            "Ljava/nio/channels/FileChannel;" | "Ljava/nio/channels/Channels$StreamChannel;" => &[
                "Ljava/nio/channels/SeekableByteChannel;",
                "Ljava/nio/channels/ByteChannel;",
                "Ljava/nio/channels/ReadableByteChannel;",
                "Ljava/nio/channels/WritableByteChannel;",
                "Ljava/nio/channels/Channel;",
                "Ljava/io/Closeable;",
                "Ljava/lang/AutoCloseable;",
            ],
            "Ljava/util/concurrent/FutureTask;" => &[
                "Ljava/util/concurrent/RunnableFuture;",
                "Ljava/util/concurrent/Future;",
                "Ljava/lang/Runnable;",
            ],
            "Ljava/util/concurrent/ScheduledThreadPoolExecutor$ScheduledFutureTask;" => &[
                "Ljava/util/concurrent/RunnableScheduledFuture;",
                "Ljava/util/concurrent/ScheduledFuture;",
                "Ljava/util/concurrent/Delayed;",
                "Ljava/lang/Comparable;",
            ],
            "Ljava/util/concurrent/ScheduledExecutorService;" => {
                &["Ljava/util/concurrent/ExecutorService;", "Ljava/util/concurrent/Executor;"]
            }
            "Landroid/security/keystore2/AndroidKeyStoreSecretKey;" => &["Ljavax/crypto/SecretKey;", "Ljava/security/Key;"],
            "Ljavax/crypto/spec/GCMParameterSpec;" | "Landroid/security/keystore/KeyGenParameterSpec;" => &["Ljava/security/spec/AlgorithmParameterSpec;"],
            "Ljavax/crypto/spec/PBEKeySpec;" => &["Ljava/security/spec/KeySpec;"],
            "Ljava/security/KeyStore$SecretKeyEntry;" => &["Ljava/security/KeyStore$Entry;"],
            "Landroid/database/sqlite/SQLiteDirectCursorDriver;" => &["Landroid/database/sqlite/SQLiteCursorDriver;"],
            "Landroid/database/sqlite/SQLiteClosable;" => &["Ljava/io/Closeable;", "Ljava/lang/AutoCloseable;"],
            "Landroid/database/CursorWrapper;"
            | "Landroid/database/AbstractCursor;"
            | "Landroid/database/MatrixCursor;"
            | "Landroid/database/sqlite/SQLiteCursor;" => &["Landroid/database/Cursor;", "Ljava/io/Closeable;", "Ljava/lang/AutoCloseable;"],
            "Ljava/lang/String;" => &[
                "Ljava/lang/CharSequence;",
                "Ljava/lang/Comparable;",
                "Ljava/io/Serializable;",
            ],
            "Ljava/lang/StringBuilder;" | "Ljava/lang/StringBuffer;" => {
                &["Ljava/lang/CharSequence;"]
            }
            "Ljava/lang/Integer;" | "Ljava/lang/Long;" | "Ljava/lang/Double;"
            | "Ljava/lang/Float;" | "Ljava/lang/Character;" | "Ljava/lang/Boolean;"
            | "Ljava/lang/Byte;" | "Ljava/lang/Short;" => {
                &["Ljava/lang/Comparable;", "Ljava/io/Serializable;"]
            }
            "Ljava/util/UUID;" => &["Ljava/lang/Comparable;", "Ljava/io/Serializable;"],
            "Ljava/util/Random;" => &["Ljava/io/Serializable;"],
            "Ljava/util/GregorianCalendar;" => &["Ljava/util/Calendar;", "Ljava/io/Serializable;", "Ljava/lang/Cloneable;"],
            "Ljava/util/Date;" => &[
                "Ljava/lang/Comparable;",
                "Ljava/lang/Cloneable;",
                "Ljava/io/Serializable;",
            ],
             "Ljava/util/ArrayList;" => &[
                "Ljava/util/List;",
                "Ljava/util/RandomAccess;",
                "Ljava/util/Collection;",
                "Ljava/lang/Iterable;",
                "Ljava/lang/Cloneable;",
                "Ljava/io/Serializable;",
            ],
            "Ljava/util/HashMap;" | "Ljava/util/LinkedHashMap;" | "Ljava/util/Hashtable;" | "Ljava/util/WeakHashMap;" => &[
                "Ljava/util/Map;",
                "Ljava/lang/Cloneable;",
                "Ljava/io/Serializable;",
            ],
            "Ljava/util/Arrays$ArrayList;" => &[
                "Ljava/util/List;",
                "Ljava/util/RandomAccess;",
                "Ljava/util/Collection;",
                "Ljava/lang/Iterable;",
            ],
            "Ljava/util/LinkedList;" => &[
                "Ljava/util/List;",
                "Ljava/util/Deque;",
                "Ljava/util/Queue;",
                "Ljava/util/Collection;",
                "Ljava/lang/Iterable;",
                "Ljava/lang/Cloneable;",
                "Ljava/io/Serializable;",
            ],
            "Ljava/util/ArrayDeque;"
            | "Ljava/util/concurrent/ConcurrentLinkedDeque;"
            | "Ljava/util/concurrent/LinkedBlockingDeque;" => &[
                "Ljava/util/Deque;",
                "Ljava/util/Queue;",
                "Ljava/util/Collection;",
                "Ljava/lang/Iterable;",
                "Ljava/io/Serializable;",
            ],
            "Ljava/util/concurrent/ConcurrentLinkedQueue;" => &[
                "Ljava/util/Queue;",
                "Ljava/util/Collection;",
                "Ljava/lang/Iterable;",
                "Ljava/io/Serializable;",
            ],
            "Ljava/util/Vector;" | "Ljava/util/Stack;" => &[
                "Ljava/util/List;",
                "Ljava/util/RandomAccess;",
                "Ljava/util/Collection;",
                "Ljava/lang/Iterable;",
            ],
            "Ljava/util/AbstractList;" => {
                &["Ljava/util/List;", "Ljava/util/Collection;", "Ljava/lang/Iterable;"]
            }
            "Ljava/util/AbstractList$SubList;" => {
                &["Ljava/util/List;", "Ljava/util/RandomAccess;", "Ljava/util/Collection;", "Ljava/lang/Iterable;"]
            }
            "Ljava/util/List;" => &["Ljava/util/Collection;", "Ljava/lang/Iterable;"],
            "Ljava/util/HashSet;" => &["Ljava/util/Set;", "Ljava/util/Collection;"],
            "Ljava/util/Set;" => &["Ljava/util/Collection;", "Ljava/lang/Iterable;"],
            "Ljava/util/Collection;" => &["Ljava/lang/Iterable;"],
            "Ljava/util/AbstractCollection;" => {
                &["Ljava/util/Collection;", "Ljava/lang/Iterable;"]
            }
            "Ljava/util/Collections$UnmodifiableCollection;"
            | "Ljava/util/Collections$SynchronizedCollection;" => {
                &["Ljava/util/Collection;", "Ljava/lang/Iterable;"]
            }
            "Ljava/util/Collections$UnmodifiableList;"
            | "Ljava/util/Collections$SynchronizedList;" => {
                &["Ljava/util/List;", "Ljava/util/Collection;", "Ljava/lang/Iterable;"]
            }
            "Ljava/util/Collections$UnmodifiableRandomAccessList;"
            | "Ljava/util/Collections$SynchronizedRandomAccessList;" => &[
                "Ljava/util/List;",
                "Ljava/util/RandomAccess;",
                "Ljava/util/Collection;",
                "Ljava/lang/Iterable;",
            ],
            "Ljava/util/Collections$UnmodifiableSet;"
            | "Ljava/util/Collections$SynchronizedSet;" => {
                &["Ljava/util/Set;", "Ljava/util/Collection;", "Ljava/lang/Iterable;"]
            }
            "Ljava/util/Collections$UnmodifiableMap;"
            | "Ljava/util/Collections$SynchronizedMap;" => &["Ljava/util/Map;"],
            "Ljava/util/HashMap$Entry;" => &["Ljava/util/Map$Entry;"],
            "Ljava/util/HashMap$EntrySet;" | "Ljava/util/HashMap$KeySet;"
            | "Ljava/util/IdentityHashMap$KeySet;" | "Ljava/util/IdentityHashMap$EntrySet;" => {
                &["Ljava/util/Set;", "Ljava/util/Collection;", "Ljava/lang/Iterable;"]
            }
            // Map.values() views: a Collection (Iterable), not a Set.
            "Ljava/util/HashMap$Values;" | "Ljava/util/IdentityHashMap$Values;" => {
                &["Ljava/util/Collection;", "Ljava/lang/Iterable;"]
            }
            "Ljava/util/concurrent/ConcurrentSkipListMap;" => &[
                "Ljava/util/concurrent/ConcurrentNavigableMap;",
                "Ljava/util/concurrent/ConcurrentMap;",
                "Ljava/util/NavigableMap;",
                "Ljava/util/SortedMap;",
                "Ljava/util/Map;",
            ],
            "Ljava/util/concurrent/ConcurrentSkipListSet;" => &[
                "Ljava/util/NavigableSet;", "Ljava/util/SortedSet;", "Ljava/util/Set;",
                "Ljava/util/Collection;", "Ljava/lang/Iterable;",
            ],
            "Ljava/util/TreeMap;" => &[
                "Ljava/util/NavigableMap;",
                "Ljava/util/SortedMap;",
                "Ljava/util/Map;",
                "Ljava/lang/Cloneable;",
                "Ljava/io/Serializable;",
            ],
            "Ljava/util/SortedMap;" => &["Ljava/util/Map;"],
            "Ljava/util/TreeSet;" => &[
                "Ljava/util/SortedSet;",
                "Ljava/util/Set;",
                "Ljava/util/Collection;",
                "Ljava/lang/Iterable;",
                "Ljava/lang/Cloneable;",
                "Ljava/io/Serializable;",
            ],
            "Ljava/util/SortedSet;" => &["Ljava/util/Set;"],
            "Ljava/util/Collections$ReverseComparator;"
            | "Ljava/lang/String$CaseInsensitiveComparator;"
            | "Ljava/util/Collections$ReverseComparatorWithComparator;" => {
                &["Ljava/util/Comparator;", "Ljava/io/Serializable;"]
            }
            "Ljava/util/EnumMap;" => &[
                "Ljava/util/Map;",
                "Ljava/lang/Cloneable;",
                "Ljava/io/Serializable;",
            ],
            "Ljava/util/EnumSet;" => &[
                "Ljava/util/Set;",
                "Ljava/util/Collection;",
                "Ljava/lang/Iterable;",
                "Ljava/lang/Cloneable;",
                "Ljava/io/Serializable;",
            ],
            "Landroid/content/res/XmlResourceParser;" => &[
                "Lorg/xmlpull/v1/XmlPullParser;",
                "Landroid/util/AttributeSet;",
                "Ljava/io/Closeable;",
            ],
            "Landroid/graphics/drawable/AnimationDrawable;" => &["Landroid/graphics/drawable/Animatable;"],
            "Landroid/graphics/drawable/BitmapDrawable;" => &["Landroid/graphics/drawable/Drawable;"],
            "Landroid/content/res/Resources;" => &[],
            _ => &[],
        }
    }

    pub(crate) fn is_instance(&self, handle: u32, target: &str) -> bool {
        // A java.lang.reflect.Proxy is an instance of every interface
        // it was created with.
        if let Some(ObjectKind::RustProxy { interfaces, .. }) =
            self.object(handle).map(|o| &o.kind)
        {
            for iface_handle in interfaces {
                if let Some(ObjectKind::ClassObject(desc)) =
                    self.object(*iface_handle).map(|o| &o.kind)
                {
                    if desc == target || self.class_assignable(desc, target) {
                        return true;
                    }
                }
            }
        }
        match self.object_class(handle) {
            Some(_) => {
                let class = self.object(handle).unwrap().class;
                let key = (class.id(), ClassName::new(target).id());
                let mut known = self.assignable.borrow_mut();
                if known.0 != self.classes.generation {
                    known.0 = self.classes.generation;
                    known.1.clear();
                }
                *known.1.entry(key).or_insert_with(|| self.class_assignable(class.as_str(), target))
            }
            None => false,
        }
    }

    /// JLS 5.2 assignability of class descriptor `from` to `target`,
    /// including array covariance: S[] is a T[] when S is a T
    /// (references only), and every array is an Object, Cloneable and
    /// Serializable.
    fn class_assignable(&self, from: &str, target: &str) -> bool {
        if from == target {
            return true;
        }
        if let Some(elem) = from.strip_prefix('[') {
            if matches!(target, "Ljava/lang/Object;" | "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;") {
                return true;
            }
            let Some(telem) = target.strip_prefix('[') else { return false };
            let is_ref = |d: &str| d.starts_with('L') || d.starts_with('[');
            return is_ref(elem) && is_ref(telem) && self.class_assignable(elem, telem);
        }
        let mut queue: Vec<String> = vec![from.to_string()];
        let mut visited: HashSet<String> = HashSet::new();
        while let Some(cname) = queue.pop() {
            if cname == target {
                return true;
            }
            if !visited.insert(cname.clone()) {
                continue;
            }
            if let Some(sup) = self.classes.get(&cname).and_then(|i| i.superclass.clone()) {
                queue.push(sup);
            }
            for iface in Self::declared_interfaces(&cname) {
                queue.push((*iface).to_string());
            }
            // libcore supertypes of collections the VM implements in
            // Rust: for type checks only (method lookup must keep
            // reaching the Rust implementations, not the abstract bases).
            let extra: &[&str] = match cname.as_str() {
                "Ljava/util/HashSet;" | "Ljava/util/LinkedHashSet;" | "Ljava/util/TreeSet;" => {
                    &["Ljava/util/AbstractSet;", "Ljava/util/AbstractCollection;"]
                }
                "Ljava/util/AbstractSet;" => &["Ljava/util/AbstractCollection;", "Ljava/util/Set;"],
                "Ljava/util/ArrayList;" | "Ljava/util/Vector;" => {
                    &["Ljava/util/AbstractList;", "Ljava/util/List;", "Ljava/util/RandomAccess;"]
                }
                "Ljava/util/LinkedList;" => &["Ljava/util/AbstractSequentialList;", "Ljava/util/List;", "Ljava/util/Deque;"],
                "Ljava/util/AbstractSequentialList;" => &["Ljava/util/AbstractList;"],
                "Ljava/util/concurrent/CopyOnWriteArrayList;" => &["Ljava/util/List;", "Ljava/util/RandomAccess;"],
                "Ljava/util/AbstractList;" => &["Ljava/util/AbstractCollection;", "Ljava/util/List;"],
                "Ljava/util/AbstractQueue;" => &["Ljava/util/Queue;"],
                "Ljava/util/ArrayDeque;" | "Ljava/util/PriorityQueue;" => &["Ljava/util/AbstractCollection;"],
                "Ljava/util/concurrent/ConcurrentHashMap;" | "Ljava/util/WeakHashMap;" | "Ljava/util/IdentityHashMap;" => &["Ljava/util/AbstractMap;"],
                "Ljava/util/HashMap;" | "Ljava/util/TreeMap;" | "Ljava/util/LinkedHashMap;" => &["Ljava/util/AbstractMap;"],
                _ => &[],
            };
            queue.extend(extra.iter().map(|s| s.to_string()));
            // Interfaces declared by app classes in the DEX itself.
            if let Some(ifaces) = self.interfaces_in_dex(&cname) {
                for iface in ifaces {
                    queue.push(iface.clone());
                }
            } else if self.api_profile == ApiProfile::Android17 {
                if let Some(t) = api37::api_type(&cname) {
                    queue.push(format!("L{};", t.superclass));
                    queue.extend(t.interfaces.iter().map(|i| format!("L{i};")));
                }
            }
        }
        false
    }

    fn check_class_registered(&mut self, class: &str) -> Result<(), VmError> {
        if self.classes.contains_key(class) || self.adopt_platform_class(class) {
            Ok(())
        } else {
            Err(VmError::UnknownClass(class.to_string()))
        }
    }

    /// Declaring class of an instance field of app (dex) code, walking
    /// the superclass chain from the referenced class as the JVM does.
    /// None for framework classes (the port's own field model keys
    /// those loosely) and unknown classes.
    fn app_field_owner(&self, field: &asteroid_dex::FieldRef) -> Option<String> {
        let key = (field.class_type.clone(), field.name.clone(), field.field_type.clone());
        if let Some(v) = self.field_owner_cache.borrow().get(&key) {
            return v.clone();
        }
        let mut owner = None;
        let mut cur = Some(field.class_type.clone());
        let mut depth = 0;
        while let Some(c) = cur {
            depth += 1;
            if depth > 64 || is_framework_name(&c) {
                break;
            }
            let Some(class) = self.classes.get(&c) else {
                // Not loaded yet: answer without caching.
                return None;
            };
            let base = field.name.strip_suffix("#hi").unwrap_or(&field.name);
            if class
                .instance_fields
                .iter()
                .any(|f| f.name == base && f.type_desc == field.field_type)
            {
                owner = Some(c);
                break;
            }
            cur = class.superclass.clone();
        }
        self.field_owner_cache.borrow_mut().insert(key, owner.clone());
        owner
    }

    /// Map keys for an iget/iput of field `index` of `dex` (`hi`: the
    /// high half of a wide field). Cached when the owner lookup is
    /// final (the referenced class chain is loaded).
    fn field_keys(&self, dex: &Arc<DexFile>, index: usize, hi: bool) -> Option<Arc<ResolvedFieldKeys>> {
        let cache_key = (Arc::as_ptr(dex) as usize, index as u32, hi);
        if let Some(r) = self.field_key_cache.borrow().get(&cache_key) {
            return Some(r.clone());
        }
        let mut field = dex.fields.get(index)?.clone();
        if hi {
            field.name.push_str("#hi");
        }
        let owner = self.app_field_owner(&field);
        let cacheable = self.field_owner_cache.borrow().contains_key(&(
            field.class_type.clone(), field.name.clone(), field.field_type.clone()));
        let keys = Arc::new(ResolvedFieldKeys {
            owner: owner.map(|o| (o, field.name.clone(), field.field_type.clone())),
            exact: (field.class_type, field.name, field.field_type),
        });
        if cacheable {
            self.field_key_cache.borrow_mut().insert(cache_key, keys.clone());
        }
        Some(keys)
    }

    fn get_field_by_keys(&self, handle: u32, keys: &ResolvedFieldKeys, pc: usize) -> Result<u32, VmError> {
        let obj = self.object(handle).ok_or(VmError::BadHandle { handle, pc })?;
        if let Some(owner) = &keys.owner {
            return Ok(obj.fields.get(owner).or_else(|| obj.fields.get(&keys.exact)).copied().unwrap_or(0));
        }
        if let Some(v) = obj.fields.get(&keys.exact) {
            return Ok(*v);
        }
        for ((_, name, ty), v) in &obj.fields {
            if *name == keys.exact.1 && *ty == keys.exact.2 {
                return Ok(*v);
            }
        }
        Ok(0)
    }

    fn set_field_by_keys(&mut self, handle: u32, keys: &ResolvedFieldKeys, value: u32, pc: usize) -> Result<(), VmError> {
        let obj = self
            .heap
            .get_mut(handle.wrapping_sub(1) as usize)
            .ok_or(VmError::BadHandle { handle, pc })?;
        if let Some(owner) = &keys.owner {
            if let Some(slot) = obj.fields.get_mut(owner) {
                *slot = value;
            } else {
                obj.fields.insert(owner.clone(), value);
            }
            return Ok(());
        }
        if let Some(slot) = obj.fields.get_mut(&keys.exact) {
            *slot = value;
            return Ok(());
        }
        let found = obj.fields.keys().find(|(_, n, t)| *n == keys.exact.1 && *t == keys.exact.2).cloned();
        obj.fields.insert(found.unwrap_or_else(|| keys.exact.clone()), value);
        Ok(())
    }

    fn get_instance_field(
        &self,
        handle: u32,
        field: &asteroid_dex::FieldRef,
        pc: usize,
    ) -> Result<u32, VmError> {
        let obj = self
            .object(handle)
            .ok_or(VmError::BadHandle { handle, pc })?;
        let exact = (field.class_type.clone(), field.name.clone(), field.field_type.clone());
        if let Some(owner) = self.app_field_owner(field) {
            // JVM field resolution: the declaring class found walking up
            // from the referenced class. Obfuscated apps reuse one name
            // and type in several classes of a hierarchy.
            let key = (owner, field.name.clone(), field.field_type.clone());
            return Ok(obj.fields.get(&key).or_else(|| obj.fields.get(&exact)).copied().unwrap_or(0));
        }
        if let Some(v) = obj.fields.get(&exact) {
            return Ok(*v);
        }
        for ((_, name, ty), v) in &obj.fields {
            if *name == field.name && *ty == field.field_type {
                return Ok(*v);
            }
        }
        Ok(0)
    }

    fn set_instance_field(
        &mut self,
        handle: u32,
        field: &asteroid_dex::FieldRef,
        value: u32,
        pc: usize,
    ) -> Result<(), VmError> {
        let exact = (field.class_type.clone(), field.name.clone(), field.field_type.clone());
        if let Some(owner) = self.app_field_owner(field) {
            let obj = self
                .heap
                .get_mut((handle.wrapping_sub(1)) as usize)
                .ok_or(VmError::BadHandle { handle, pc })?;
            obj.fields.insert((owner, field.name.clone(), field.field_type.clone()), value);
            return Ok(());
        }
        let obj = self
            .heap
            .get_mut((handle.wrapping_sub(1)) as usize)
            .ok_or(VmError::BadHandle { handle, pc })?;
        if let Some(slot) = obj.fields.get_mut(&exact) {
            *slot = value;
            return Ok(());
        }
        let found = obj
            .fields
            .keys()
            .find(|(_, n, t)| *n == field.name && *t == field.field_type)
            .cloned();
        match found {
            Some(k) => {
                obj.fields.insert(k, value);
            }
            None => {
                obj.fields.insert(exact, value);
            }
        }
        Ok(())
    }

    /// Human-readable form of an exception object: class, detailMessage
    /// and first stack frames when present. Host-side diagnostics only.
    /// Texto de un error para una persona: la excepción de Java con su
    /// mensaje y traza, no su número de objeto.
    pub fn describe_error(&self, e: &VmError) -> String {
        match e {
            VmError::UncaughtException(h) => self.describe_exception(*h),
            other => format!("{other:?}"),
        }
    }

    pub fn describe_exception(&self, handle: u32) -> String {
        let mut out = self.describe_one_exception(handle);
        let mut at = handle;
        for _ in 0..4 {
            let key = ("Ljava/lang/Throwable;".to_string(), "cause".to_string(), "Ljava/lang/Throwable;".to_string());
            let cause = self.object(at).and_then(|o| o.fields.get(&key)).copied().unwrap_or(0);
            if cause == 0 || cause == at || cause == handle { break; }
            out.push_str("\n  causa: ");
            out.push_str(&self.describe_one_exception(cause));
            at = cause;
        }
        out
    }

    fn describe_one_exception(&self, handle: u32) -> String {
        let class = self.object_class(handle).unwrap_or("<sin clase>").to_string();
        let field = |obj: u32, class: &str, name: &str, ty: &str| -> u32 {
            self.object(obj)
                .and_then(|o| o.fields.get(&(class.to_string(), name.to_string(), ty.to_string())))
                .copied()
                .unwrap_or(0)
        };
        let msg_handle = field(handle, "Ljava/lang/Throwable;", "detailMessage", "Ljava/lang/String;");
        let mut out = match self.string_value(msg_handle) {
            Some(m) if !m.is_empty() => format!("{class}: {m}"),
            _ => class,
        };
        let arr = field(handle, "Ljava/lang/Throwable;", "stackTrace", "Ljava/lang/Object;");
        if let Some(n) = self.array_len(arr) {
            for i in 0..n.min(8) {
                let Ok(elem) = self.array_get_at(arr, i) else { break };
                let elem = elem as u32;
                let get = |name: &str| -> String {
                    let h = field(elem, "Ljava/lang/StackTraceElement;", name, "Ljava/lang/String;");
                    self.string_value(h).unwrap_or("?").to_string()
                };
                out.push_str(&format!(
                    "\n    en {}.{}({})",
                    get("declaringClass"),
                    get("methodName"),
                    get("fileName")
                ));
            }
        }
        out
    }

    /// Host-side instance field write (e.g. seeding fields before calling
    /// a method like `Point.toString`).
    pub fn set_field(
        &mut self,
        handle: u32,
        field: &asteroid_dex::FieldRef,
        value: u32,
    ) -> Result<(), VmError> {
        self.set_instance_field(handle, field, value, 0)
    }

    /// Wide (64-bit) instance fields are stored as two words in the
    /// u32 field map: the low word under the field's own key and the
    /// high word under a synthetic `<name>#hi` key of the same type
    /// (statics already have a proper wide map; instance fields do
    /// not). `iget-wide`/`iput-wide` go through these helpers.
    fn get_instance_field_wide(
        &self,
        handle: u32,
        field: &asteroid_dex::FieldRef,
        pc: usize,
    ) -> Result<i64, VmError> {
        let lo = self.get_instance_field(handle, field, pc)? as u64;
        let mut hi_field = field.clone();
        hi_field.name.push_str("#hi");
        let hi = self.get_instance_field(handle, &hi_field, pc)? as u64;
        Ok(((hi << 32) | lo) as i64)
    }

    fn set_instance_field_wide(
        &mut self,
        handle: u32,
        field: &asteroid_dex::FieldRef,
        value: i64,
        pc: usize,
    ) -> Result<(), VmError> {
        self.set_instance_field(handle, field, value as u32, pc)?;
        let mut hi_field = field.clone();
        hi_field.name.push_str("#hi");
        self.set_instance_field(handle, &hi_field, (value >> 32) as u32, pc)
    }

    fn invoke(
        &mut self,
        site: &fast::Code,
        method_idx: u32,
        args: &[u32],
        pc: usize,
        opcode: u8,
    ) -> Result<Outcome, VmError> {
        let dex = &*site.dex;
        let mref = dex
            .methods
            .get(method_idx as usize)
            .ok_or(DexError::IndexOutOfBounds { what: "method", index: method_idx })?;
        let proto = dex
            .protos
            .get(mref.proto_index)
            .ok_or(DexError::IndexOutOfBounds { what: "proto", index: mref.proto_index as u32 })?;
        let sig = signature(&proto.parameters, &proto.return_type);
        if matches!(opcode, 0x71 | 0x77) {
            self.ensure_initialized(&mref.class_type)?;
        }
        let is_virtual = matches!(opcode, 0x6e | 0x72 | 0x74 | 0x78);
        let receiver_class = if is_virtual {
            args.first()
                .and_then(|h| self.object_class(*h))
                .map(|s| s.to_string())
        } else {
            None
        };
        if is_virtual && mref.name == "clone" && sig == "()Ljava/lang/Object;" {
            if let Some(rc) = &receiver_class {
                if rc.starts_with('[') {
                    let h = args.first().copied().unwrap_or(0);
                    return self.native_array_clone(h, pc);
                }
            }
        }
        // java.lang.reflect.Proxy: interface methods route to the
        // InvocationHandler, as on Android.
        if is_virtual {
            if let Some(receiver) = args.first().copied() {
                let handler = match self.object(receiver).map(|o| &o.kind) {
                    Some(ObjectKind::RustProxy { handler, .. }) => Some(*handler),
                    _ => None,
                };
                if let Some(handler) = handler {
                    if self.api_profile == crate::profile::ApiProfile::Android17 {
                        if let Some(r) = self.proxy_call(receiver, handler, &mref.class_type, &mref.name, &sig, args) { return r; }
                    } else if !matches!(mref.name.as_str(), "hashCode" | "equals" | "toString") {
                        let method_obj =
                            self.alloc_reflect_method(&mref.class_type, &mref.name, &sig, false);
                        let params = &proto.parameters;
                        let arr = self.alloc_array("[Ljava/lang/Object;", params.len())?;
                        for (i, _) in params.iter().enumerate() {
                            let value = args.get(1 + i).copied().unwrap_or(0);
                            self.array_set(arr, i as i32, value as u64, pc)?;
                        }
                        return self.call_instance(
                            handler,
                            "invoke",
                            "(Ljava/lang/Object;Ljava/lang/reflect/Method;[Ljava/lang/Object;)Ljava/lang/Object;",
                            &[handler, receiver, method_obj, arr],
                        );
                    }
                }
            }
        }
        let found = receiver_class
            .as_deref()
            .and_then(|c| self.find_method_declaring(c, &mref.name, &sig))
            .or_else(|| self.find_method_declaring(&mref.class_type, &mref.name, &sig));
        // Un método privado, o de paquete en otro paquete, no redefine al
        // que nombra la llamada aunque se llame igual.
        let found = match (&receiver_class, found) {
            (Some(rc), Some((d, m))) if m.access_flags & 0x5 == 0 && d != mref.class_type && matches!(m.kind, MethodKind::Code { .. }) =>
                Some(self.overriding_method(rc, &mref.class_type, &mref.name, &sig).unwrap_or((d, m))),
            (_, found) => found,
        };
        let (declaring, method) = match found {
            Some(x) => x,
            None => {
                return Err(if !self.classes.contains_key(&mref.class_type)
                    && receiver_class.is_none()
                {
                    VmError::UnknownClass(mref.class_type.clone())
                } else {
                    VmError::NoSuchMethod(format!("{}->{}{}", mref.class_type, mref.name, sig))
                })
            }
        };
        self.call_resolved(site, method_idx, args, pc, opcode, declaring, method, sig)
    }

    /// Un valor para la traza A2_TRACE_ONLY: texto, constante de enum o clase.
    fn trace_shown(&mut self, h: u32) -> String {
        if let Some(v) = self.string_value(h) {
            return format!("{h}:{:?}", v.chars().take(400).collect::<String>());
        }
        let Some(class) = self.object_class(h).filter(|_| h > 4096).map(str::to_string) else { return h.to_string() };
        let short = class.rsplit('/').next().unwrap_or(&class).trim_end_matches(';').to_string();
        if self.class_is(&class, "Ljava/lang/Enum;") {
            if let Ok(Outcome::ReturnObject(n)) = self.call_instance(h, "name", "()Ljava/lang/String;", &[h]) {
                return format!("{h}:{short}.{}", self.string_value(n).unwrap_or("?"));
            }
        }
        format!("{h}:{short}")
    }

    /// Execute a resolved method: DEX code or a Rust native stub.
    fn exec_method(
        &mut self,
        declaring: &str,
        method: &MethodInfo,
        sig: &str,
        args: &[u32],
        pc: usize,
    ) -> Result<Outcome, VmError> {
        static TRACE_ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        // A2_TRACE_ONLY="Lfoo;->bar,Lbaz;": only calls whose
        // "class->method" contains one of the patterns (with return
        // value and time), cheap enough to keep the app at speed.
        static TRACE_ONLY: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        let only = TRACE_ONLY.get_or_init(|| std::env::var("A2_TRACE_ONLY").map(|v| v.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect()).unwrap_or_default());
        let picked = !only.is_empty() && {
            let key = format!("{declaring}->{}", method.name);
            only.iter().any(|p| key.contains(p.as_str()))
        };
        let picked_start = picked.then(std::time::Instant::now);
        if picked {
            let shown: Vec<String> = args.iter().take(6).map(|a| self.trace_shown(*a)).collect();
            eprintln!("only:{declaring}->{}{} args=[{}] t={:?}", method.name, sig, shown.join(", "), self.boot_instant.elapsed());
            // A2_TRACE_CALLERS=N: also the N calling frames.
            static CALLERS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
            let n = *CALLERS.get_or_init(|| std::env::var("A2_TRACE_CALLERS").ok().and_then(|v| v.parse().ok()).unwrap_or(0));
            for f in self.trace_frames.iter().rev().take(n) {
                eprintln!("only:    desde {}.{}", f.class_name(), f.method_name());
            }
        }
        let trace = *TRACE_ON.get_or_init(|| crate::env_set!("A2_TRACE"));
        if trace {
            let shown: Vec<String> = args.iter().map(|a| match self.string_value(*a) {
                Some(v) => format!("{a}:{v:?}"),
                None => a.to_string(),
            }).collect();
            let depth = TRACE_DEPTH.with(|d| { let v = d.get(); d.set(v + 1); v });
            eprintln!("exec:{}{declaring}->{}{} args=[{}]", "  ".repeat(depth.min(40)), method.name, sig, shown.join(", "));
        }
        if hang::SAMPLE_LEFT.load(std::sync::atomic::Ordering::Relaxed) > 0 {
            hang::record(declaring, &method.name, java_depth());
        }
        if hang::aborting() {
            return Err(VmError::Runtime("ANR: la app no respondía y el sistema la ha parado".into()));
        }
        let prof = method_profile_enabled();
        if prof { method_profile_enter(); }
        let is_native = matches!(method.kind, MethodKind::Native(_));
        let local_mark = self.local_roots.len();
        let caller_rust = if is_native { std::mem::replace(&mut self.rust_context, true) } else { self.rust_context };
        if is_native { self.native_depth += 1; }
        let timed = is_native && background::watching();
        if timed { background::native_began(); }
        let result = self.exec_method_kind(declaring, method, sig, args, pc);
        if timed { background::native_ended(|| format!("{declaring}->{}{sig}", method.name)); }
        if is_native {
            self.native_depth -= 1;
            self.local_roots.truncate(local_mark.min(self.local_roots.len()));
            self.rust_context = caller_rust;
            if caller_rust {
                if let Ok(Outcome::ReturnObject(h)) = &result {
                    if *h != 0 { self.local_roots.push(*h); }
                }
            }
        }
        if let Err(e @ VmError::BadHandle { .. }) = &result {
            // Fallo nuestro, no de la app: por dónde pasa.
            self.log_framework(format!("{e:?} en {declaring}->{}", method.name));
        }
        if prof { method_profile_exit(declaring, &method.name, is_native); }
        if let Some(t0) = picked_start {
            let r = match &result {
                Ok(Outcome::ReturnInt(v)) => format!("int {v}"),
                Ok(Outcome::ReturnObject(h)) => format!("obj {}", self.trace_shown(*h)),
                Ok(Outcome::ReturnWide(v)) => format!("wide {v}"),
                Ok(_) => "void/otro".into(),
                Err(VmError::UncaughtException(h)) => format!("EXCEPCIÓN {}", self.describe_exception(*h)),
                Err(e) => format!("ERROR {e:?}"),
            };
            eprintln!("only:<- {declaring}->{} = {r} ({:?})", method.name, t0.elapsed());
        }
        if trace {
            TRACE_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
            if let Ok(Outcome::ReturnInt(v)) = result {
                eprintln!("ret: {declaring}->{}{} = {v}", method.name, sig);
            }
        }
        result
    }

    fn exec_method_kind(
        &mut self,
        declaring: &str,
        method: &MethodInfo,
        sig: &str,
        args: &[u32],
        pc: usize,
    ) -> Result<Outcome, VmError> {
        if matches!(method.kind, MethodKind::Native(_)) {
            if let Some(&recv) = args.first() { self.refresh_view(recv); }
        }
        let result = match method.kind.clone() {
            MethodKind::Native(NativeFn::AndroidFrameworkFn) => {
                let r = self.native_android_framework_fn(declaring, args, sig, &method.name, pc);
                // Fluent API (Notification.Builder.setColor returns the
                // builder): a shared arm that answered "void" for an
                // instance method declared to return the receiver's own
                // type hands back the receiver, as the real setter does.
                match r {
                    Ok(Outcome::ReturnVoid) if method.access_flags & 0x0008 == 0 && !sig.ends_with(")V") => {
                        let ret = sig.rsplit(')').next().unwrap_or("");
                        let recv = args.first().copied().unwrap_or(0);
                        let own = self.object_class(recv).map(|c| c.to_string());
                        match own {
                            Some(c) if ret.starts_with('L') && (c == ret || self.class_is(&c, ret)) => Ok(Outcome::ReturnObject(recv)),
                            _ => r,
                        }
                    }
                    other => other,
                }
            }
            MethodKind::Native(NativeFn::EclairFn) => {
                self.native_eclair_fn(declaring, args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::InstallerFn) => {
                self.native_installer_fn(declaring, args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::PrintStreamPrintln) => {
                self.native_print(args, true, pc)?;
                Ok(Outcome::ReturnVoid)
            }
            MethodKind::Native(NativeFn::PrintStreamPrint) => {
                self.native_print(args, false, pc)?;
                Ok(Outcome::ReturnVoid)
            }
            MethodKind::Native(NativeFn::PrintStreamFormat) => self.native_format(args, pc),
            MethodKind::Native(NativeFn::ClassGetResourceAsStream) => {
                self.native_get_resource_as_stream(args, pc)
            }
            // InputStream.read(byte[]) delegates to the virtual bulk read.
            MethodKind::Native(NativeFn::InputStreamRead) if sig == "([B)I" => {
                let len = self.array_len_checked(args[1], pc)? as u32;
                self.call_instance(args[0], "read", "([BII)I", &[args[0], args[1], 0, len])
            }
            MethodKind::Native(NativeFn::InputStreamRead) => self.native_input_read(args, pc),
            MethodKind::Native(NativeFn::AtomicIntegerFn) => self.native_atomic_int_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::AtomicLongFn) => self.native_atomic_long_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::AtomicBooleanFn) => self.native_atomic_bool_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::UnsafeFn) => self.native_unsafe_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::AtomicRefFn) => self.native_atomic_ref_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::AtomicPairFn) => self.native_atomic_pair_fn(args, &method.name),
            MethodKind::Native(NativeFn::AtomicArrayFn) => self.native_atomic_array_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::AtomicUpdaterFn) => self.native_atomic_updater_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::CountDownLatchInit) => self.native_cdl_init(args, pc),
            MethodKind::Native(NativeFn::CountDownLatchFn) => self.native_cdl_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::BlockingQueueInit) => self.native_bq_init(args, pc),
            MethodKind::Native(NativeFn::BlockingQueueFn) => self.native_bq_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::BlockingDequeFn) => self.native_blocking_deque_fn(args, &method.name, sig, pc),
            MethodKind::Native(NativeFn::ExecutorFn) => {
                if let Some(r) = self.executor17_call(args, sig, &method.name) { return r; }
                self.native_executor_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::TimeUnitFn) => self.native_timeunit_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::LocalDateFn) => self.native_time_fn("Ljava/time/LocalDate;", args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::LocalTimeFn) => self.native_time_fn("Ljava/time/LocalTime;", args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::LocalDateTimeFn) => self.native_time_fn("Ljava/time/LocalDateTime;", args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::InstantFn) => self.native_time_fn("Ljava/time/Instant;", args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::DurationFn) => self.native_time_fn("Ljava/time/Duration;", args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::PeriodFn) => self.native_time_fn("Ljava/time/Period;", args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::ScannerInit) => self.native_scanner_init(args, pc),
            MethodKind::Native(NativeFn::ScannerFn) => self.native_scanner_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::RuntimeFn) => self.native_runtime_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::StackTraceElementFn) => self.native_ste_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::PriorityQueueInit) => self.native_pq_init(args, &method.signature, pc),
            MethodKind::Native(NativeFn::PriorityQueueFn) => self.native_pq_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::StringTokenizerInit) => self.native_st_init(args, pc),
            MethodKind::Native(NativeFn::StringTokenizerFn) => self.native_st_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::BitSetInit) => self.native_bitset_init(args, sig, pc),
            MethodKind::Native(NativeFn::BitSetFn) => self.native_bitset_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::TreeMapInit) => self.native_treemap_init(args, sig, pc),
            MethodKind::Native(NativeFn::TreeMapFn) => self.native_treemap_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::TreeSetInit) => self.native_treeset_init(args, sig, pc),
            MethodKind::Native(NativeFn::TreeSetFn) => self.native_treeset_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::ReverseComparatorFn) => self.native_reverse_comparator_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::EnumMapInit) => self.native_enummap_init(args, sig, pc),
            MethodKind::Native(NativeFn::EnumMapFn) => self.native_enummap_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::EnumSetFn) => self.native_enumset_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::ClassGetEnumConstants) => self.native_class_get_enum_constants(args, &method.name, pc),
            MethodKind::Native(NativeFn::ObservableInit) => self.native_observable_init(args, pc),
            MethodKind::Native(NativeFn::ObservableFn) => self.native_observable_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::ObserverUpdate) => self.native_observer_update(args, pc),
            MethodKind::Native(NativeFn::FormatterInit) => self.native_formatter_init(args, sig, pc),
            MethodKind::Native(NativeFn::FormatterFn) => self.native_formatter_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::ColorNativeFn) => self.native_color_native_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::MatrixNativeFn) => self.native_matrix_native_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::PathNativeFn) => self.native_path_native_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::RegionNativeFn) => self.native_region_native_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::RegionIterNativeFn) => self.native_region_iter_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::PathMeasureNativeFn) => self.native_path_measure_native_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::PaintNativeFn) => self.native_paint_native_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::PaintStaticNativeFn) => self.native_paint_static_native_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::ColorFilterNativeFn) => self.native_color_filter_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::ShaderNativeFn) => self.native_shader_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::XfermodeNativeFn) => self.native_xfermode_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::PathEffectNativeFn) => self.native_path_effect_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::ComposePathEffectNativeFn) => self.native_compose_path_effect_fn(args, pc),
            MethodKind::Native(NativeFn::SumPathEffectNativeFn) => self.native_sum_path_effect_fn(args, pc),
            MethodKind::Native(NativeFn::MaskFilterNativeFn) => self.native_mask_filter_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::RasterizerNativeFn) => self.native_rasterizer_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::DrawFilterNativeFn) => self.native_draw_filter_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::CameraNativeFn) => self.native_camera_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::TypefaceNativeFn) => self.native_typeface_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::InterpolatorNativeFn) => self.native_interpolator_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::BitmapNativeFn) => self.native_bitmap_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::BitmapFactoryNativeFn) => self.native_bitmap_factory_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::PixelFormatNativeFn) => self.native_pixel_format_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::Base64NativeFn) => self.native_base64_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::StatFsNativeFn) => self.native_statfs_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::EventLogNativeFn) => self.native_event_log_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::FileUtilsNativeFn) => self.native_file_utils_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::MessageDigestNativeFn) => self.native_message_digest_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::ProcessNativeFn) => self.native_process_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::AndroidCharacterNativeFn) => self.native_android_character_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::DebugNativeFn) => self.native_debug_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::VisibilityNativeFn) => self.native_visibility_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::StringBlockNativeFn) => self.native_string_block_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::GLUtilsNativeFn) => self.native_glutils_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::SQLiteDebugNativeFn) => self.native_sqlite_debug_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::ExecNativeFn) => self.native_exec_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::FileObserverNativeFn) => self.native_file_observer_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::CanvasNativeFn) => self.native_canvas_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::NinePatchNativeFn) => self.native_ninepatch_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::PictureNativeFn) => self.native_picture_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::MovieNativeFn) => self.native_movie_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::StringReaderInit) => self.native_string_reader_init(args, pc),
            MethodKind::Native(NativeFn::StringReaderFn) => self.native_string_reader_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::CharArrayReaderInit) => {
                self.native_char_array_reader_init(args, sig, pc)
            }
            MethodKind::Native(NativeFn::CharArrayReaderFn) => {
                self.native_char_array_reader_fn(args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::CharArrayWriterFn) => {
                self.native_char_array_writer_fn(args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::PushbackInputInit) => {
                self.native_pushback_input_init(args, sig, pc)
            }
            MethodKind::Native(NativeFn::PushbackInputFn) => {
                self.native_pushback_input_fn(args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::PushbackReaderInit) => {
                self.native_pushback_reader_init(args, sig, pc)
            }
            MethodKind::Native(NativeFn::PushbackReaderFn) => {
                self.native_pushback_reader_fn(args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::InputStreamReaderInit) => self.native_isr_init(args, pc),
            MethodKind::Native(NativeFn::InputStreamReaderFn) => self.native_isr_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::OutputStreamWriterInit) => self.native_osw_init(args, pc),
            MethodKind::Native(NativeFn::OutputStreamWriterFn) => self.native_osw_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::FilterInputInit) => self.native_filter_input_init(args, pc),
            MethodKind::Native(NativeFn::FilterInputFn) => self.native_filter_input_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::FilterOutputInit) => self.native_filter_output_init(args, pc),
            MethodKind::Native(NativeFn::FilterOutputFn) => self.native_filter_output_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::BufferedReaderInit) => self.native_br_init(args, pc),
            MethodKind::Native(NativeFn::BufferedReaderFn) => self.native_br_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::BufferedWriterInit) => self.native_bw_init(args, pc),
            MethodKind::Native(NativeFn::BufferedWriterFn) => self.native_bw_fn(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::DataOutputStreamInit) => self.native_dos_init(args, pc),
            MethodKind::Native(NativeFn::DataOutputStreamWrite) => self.native_dos_write(args, sig, pc),
            MethodKind::Native(NativeFn::DataOutputStreamWriteShort) => self.native_dos_write_short(args, pc),
            MethodKind::Native(NativeFn::DataOutputStreamWriteInt) => self.native_dos_write_int(args, pc),
            MethodKind::Native(NativeFn::DataOutputStreamWriteLong) => self.native_dos_write_long(args, pc),
            MethodKind::Native(NativeFn::DataOutputStreamWriteUTF) => self.native_dos_write_utf(args, pc),
            MethodKind::Native(NativeFn::DataOutputStreamFlush) => self.native_dos_flush(args, pc),
            MethodKind::Native(NativeFn::DataOutputStreamClose) => self.native_dos_close(args, pc),
            MethodKind::Native(NativeFn::DataInputStreamInit) => self.native_dis_init(args, pc),
            MethodKind::Native(NativeFn::DataInputStreamRead) => self.native_dis_read(args, sig, pc),
            MethodKind::Native(NativeFn::DataInputStreamReadInt) => self.native_dis_read_int(args, pc),
            MethodKind::Native(NativeFn::DataInputStreamReadLong) => self.native_dis_read_long(args, pc),
            MethodKind::Native(NativeFn::DataInputStreamReadShort) => self.native_dis_read_short(args, pc),
            MethodKind::Native(NativeFn::DataInputStreamReadSmall) => self.native_dis_read_small(args, &method.name, pc),
            MethodKind::Native(NativeFn::DataInputStreamReadUnsignedShort) => self.native_dis_read_unsigned_short(args, pc),
            MethodKind::Native(NativeFn::DataInputStreamReadFloat) => self.native_dis_read_float(args, pc),
            MethodKind::Native(NativeFn::DataInputStreamReadDouble) => self.native_dis_read_double(args, pc),
            MethodKind::Native(NativeFn::DataInputStreamReadUTF) => self.native_dis_read_utf(args, pc),
            MethodKind::Native(NativeFn::DataInputStreamReadFully) => self.native_dis_read_fully(args, sig, pc),
            MethodKind::Native(NativeFn::DataInputStreamAvailable) => self.native_dis_available(args, pc),
            MethodKind::Native(NativeFn::DataInputStreamClose) => self.native_dis_close(args, pc),
            MethodKind::Native(NativeFn::RandomAccessFileInit) => self.native_raf_init(args, pc),
            MethodKind::Native(NativeFn::RandomAccessFileRead) => self.native_raf_read(args, pc),
            MethodKind::Native(NativeFn::RandomAccessFileReadByte) => self.native_raf_read_byte(args, pc),
            MethodKind::Native(NativeFn::RandomAccessFileWrite) => self.native_raf_write(args, pc),
            MethodKind::Native(NativeFn::RandomAccessFileLength) => self.native_raf_length(args, pc),
            MethodKind::Native(NativeFn::RandomAccessFileSetLength) => self.native_raf_set_length(args, pc),
            MethodKind::Native(NativeFn::RandomAccessFileClose) => self.native_raf_close(args, pc),
            MethodKind::Native(NativeFn::ByteArrayOutputStreamInit) => {
                self.native_baos_init(args, pc)
            }
            MethodKind::Native(NativeFn::OutputStreamWriteArray) => {
                // OutputStream.write(byte[]) calls the virtual three-argument
                // overload. A DEX subclass need not override both methods.
                let len = self.array_len_checked(args[1], pc)? as u32;
                self.call_instance(args[0], "write", "([BII)V", &[args[0], args[1], 0, len])
            }
            MethodKind::Native(NativeFn::ByteArrayOutputStreamWrite) => {
                self.native_baos_write(args, sig, pc)
            }
            MethodKind::Native(NativeFn::ByteArrayOutputStreamToString) => {
                self.native_baos_to_string(args, pc)
            }
            MethodKind::Native(NativeFn::ByteArrayOutputStreamToByteArray) => {
                self.native_baos_to_byte_array(args, pc)
            }
            MethodKind::Native(NativeFn::ByteArrayOutputStreamSize) => {
                self.native_baos_size(args, pc)
            }
            MethodKind::Native(NativeFn::ByteArrayOutputStreamReset) => {
                self.native_baos_reset(args, pc)
            }
            MethodKind::Native(NativeFn::ByteArrayOutputStreamWriteTo) => {
                self.native_baos_write_to(args, pc)
            }
            MethodKind::Native(NativeFn::StringLength) => self.native_string_length(args, pc),
            MethodKind::Native(NativeFn::StringCharAt) => self.native_string_char_at(args, pc),
            MethodKind::Native(NativeFn::StringEquals) => self.native_string_equals(args, pc),
            MethodKind::Native(NativeFn::StringIndexOf) => {
                self.native_string_index_of(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StringSubstring) => {
                self.native_string_substring(args, pc)
            }
            MethodKind::Native(NativeFn::StringCodePointFn) => {
                self.native_string_codepoint(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::StringConcat) => self.native_string_concat(args, pc),
            MethodKind::Native(NativeFn::StringToString) => {
                Ok(Outcome::ReturnObject(args.first().copied().unwrap_or(0)))
            }
            MethodKind::Native(NativeFn::ObjectToString) => self.native_object_to_string(args, pc),
            MethodKind::Native(NativeFn::StringBuilderInit) => {
                // (I)V es la capacidad, no un objeto.
                self.native_string_builder_init(if sig == "(I)V" { &args[..1] } else { args }, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderAppend) => {
                self.native_string_builder_append(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderAppendChar) => {
                self.native_string_builder_append_char(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderAppendInt) => {
                self.native_string_builder_append_int(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderAppendBool) => {
                self.native_string_builder_append_bool(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderAppendObject) => {
                self.native_string_builder_append_object(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderToString) => {
                self.native_string_builder_to_string(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectInit) => Ok(Outcome::ReturnVoid),
            MethodKind::Native(NativeFn::IntegerToString) => {
                let v = args.first().copied().unwrap_or(0) as i32;
                let h = self.alloc_string(&v.to_string());
                Ok(Outcome::ReturnObject(h))
            }
            MethodKind::Native(NativeFn::IntegerValueOf) => {
                let v = args.first().copied().unwrap_or(0) as i32;
                let h = self.push_object(Object {
                    class: "Ljava/lang/Integer;".into(),
                    fields: Default::default(),
                    kind: ObjectKind::BoxedInt(v),
                                    marked: false,
                });
                Ok(Outcome::ReturnObject(h))
            }
            MethodKind::Native(NativeFn::IntegerIntValue) => {
                let receiver = args.first().copied().unwrap_or(0);
                match self.object(receiver).map(|o| &o.kind) {
                    Some(ObjectKind::BoxedInt(v)) => Ok(Outcome::ReturnInt(*v)),
                    _ => Err(VmError::NoSuchMethod(
                        "intValue called on non-Integer receiver".into(),
                    )),
                }
            }
            MethodKind::Native(NativeFn::LongToString) => {
                let v = wide_arg(args, 0);
                let h = self.alloc_string(&v.to_string());
                Ok(Outcome::ReturnObject(h))
            }
            MethodKind::Native(NativeFn::LongValueOf) => {
                let v = wide_arg(args, 0);
                let h = self.push_object(Object {
                    class: "Ljava/lang/Long;".into(),
                    fields: Default::default(),
                    kind: ObjectKind::BoxedLong(v),
                                    marked: false,
                });
                Ok(Outcome::ReturnObject(h))
            }
            MethodKind::Native(NativeFn::LongLongValue) => {
                let receiver = args.first().copied().unwrap_or(0);
                match self.object(receiver).map(|o| &o.kind) {
                    Some(ObjectKind::BoxedLong(v)) => Ok(Outcome::ReturnWide(*v)),
                    _ => Err(VmError::NoSuchMethod(
                        "longValue called on non-Long receiver".into(),
                    )),
                }
            }
            MethodKind::Native(NativeFn::MathAbs) => self.native_math_abs(args, sig),
            MethodKind::Native(NativeFn::MathMin) => self.native_math_minmax(args, sig, true),
            MethodKind::Native(NativeFn::MathMax) => self.native_math_minmax(args, sig, false),
            MethodKind::Native(NativeFn::MathFloor) => {
                Ok(Outcome::ReturnWide(wide_double_arg(args, 0).floor().to_bits() as i64))
            }
            MethodKind::Native(NativeFn::MathCeil) => {
                Ok(Outcome::ReturnWide(wide_double_arg(args, 0).ceil().to_bits() as i64))
            }
            MethodKind::Native(NativeFn::MathSqrt) => {
                Ok(Outcome::ReturnWide(wide_double_arg(args, 0).sqrt().to_bits() as i64))
            }
            MethodKind::Native(NativeFn::FileInputStreamInit) => {
                self.native_file_input_stream_init(args, pc)
            }
            MethodKind::Native(NativeFn::FileOutputStreamInit) => {
                self.native_file_output_stream_init(args, pc)
            }
            MethodKind::Native(NativeFn::FileOutputStreamWrite) => {
                self.native_file_output_stream_write(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StreamClose) => Ok(Outcome::ReturnVoid),
            MethodKind::Native(NativeFn::SystemArraycopy) => self.native_system_arraycopy(args, pc),
            MethodKind::Native(NativeFn::ArrayListInit) => self.native_arraylist_init(args, pc),
            MethodKind::Native(NativeFn::ArrayListAdd) => self.native_arraylist_add(args, pc),
            MethodKind::Native(NativeFn::ArrayListAddAt) => self.native_arraylist_add_at(args, pc),
            MethodKind::Native(NativeFn::ArrayListGet) => self.native_arraylist_get(args, pc),
            MethodKind::Native(NativeFn::ArrayListSet) => self.native_arraylist_set(args, pc),
            MethodKind::Native(NativeFn::ArrayListRemoveAt) => {
                self.native_arraylist_remove_at(args, pc)
            }
            MethodKind::Native(NativeFn::ArrayListRemoveObject) => {
                self.native_arraylist_remove_object(args, pc)
            }
            MethodKind::Native(NativeFn::ArrayListContains) => {
                self.native_arraylist_contains(args, pc)
            }
            MethodKind::Native(NativeFn::CollectionSize) => self.native_collection_size(args, pc),
            MethodKind::Native(NativeFn::CollectionIsEmpty) => {
                self.native_collection_is_empty(args, pc)
            }
            MethodKind::Native(NativeFn::CollectionClear) => self.native_collection_clear(args, pc),
            MethodKind::Native(NativeFn::HashMapInit) => self.native_hashmap_init(args, sig, pc),
            MethodKind::Native(NativeFn::LinkedHashMapInit) => self.native_linked_hashmap_init(args, sig, pc),
            MethodKind::Native(NativeFn::IdentityHashMapInit) => self.native_identity_hashmap_init(args, sig, pc),
            MethodKind::Native(NativeFn::IdentityHashMapFn) => self.native_identity_hashmap_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::LinkedHashMapFn) => self.native_linked_hashmap_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::MapConditionalFn) => self.native_map_conditional(args, sig, &method.name, pc),
            MethodKind::Native(NativeFn::HashMapPut) => self.native_hashmap_put(args, pc),
            MethodKind::Native(NativeFn::HashMapGet) => self.native_hashmap_get(args, pc),
            MethodKind::Native(NativeFn::HashMapContainsKey) => {
                self.native_hashmap_contains_key(args, pc)
            }
            MethodKind::Native(NativeFn::HashMapRemoveObject) => {
                self.native_hashmap_remove(args, pc)
            }
            MethodKind::Native(NativeFn::IteratorHasNext) => self.native_iterator_has_next(args, pc),
            MethodKind::Native(NativeFn::IteratorNext) => self.native_iterator_next(args, pc),
            MethodKind::Native(NativeFn::IteratorRemove) => self.native_iterator_remove(args, pc),
            MethodKind::Native(NativeFn::ListIteratorFn) => {
                self.native_list_iterator_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ListIteratorInit) => {
                self.native_list_iterator_init(args, sig, pc)
            }
            MethodKind::Native(NativeFn::ArrayListIterator) => {
                self.native_arraylist_iterator(args, pc)
            }
            MethodKind::Native(NativeFn::HashMapEntrySet) => {
                self.native_hashmap_entry_set(args, pc)
            }
            MethodKind::Native(NativeFn::EntrySetIterator) => {
                self.native_entry_set_iterator(args, pc)
            }
            MethodKind::Native(NativeFn::MapEntryGetKey) => self.native_map_entry_get_key(args, pc),
            MethodKind::Native(NativeFn::MapEntryGetValue) => {
                self.native_map_entry_get_value(args, pc)
            }
            MethodKind::Native(NativeFn::MapEntrySetValue) => {
                self.native_map_entry_set_value(args, pc)
            }
            MethodKind::Native(NativeFn::BufferedInputInit) => {
                self.native_buffered_input_init(args, pc)
            }
            MethodKind::Native(NativeFn::BufferedInputFn) => {
                self.native_buffered_input_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::BufferedOutputInit) => {
                self.native_buffered_output_init(args, pc)
            }
            MethodKind::Native(NativeFn::BufferedOutputWrite) => {
                self.native_buffered_output_write(args, pc)
            }
            MethodKind::Native(NativeFn::BufferedOutputFlush) => {
                self.native_buffered_output_flush(args, pc)
            }
            MethodKind::Native(NativeFn::BufferedOutputClose) => {
                self.native_buffered_output_close(args, pc)
            }
            MethodKind::Native(NativeFn::MathTrig) => self.native_math_trig(args, &method.name, pc),
            MethodKind::Native(NativeFn::MathNextFn) => self.native_math_next(args, &method.name, sig, pc),
            MethodKind::Native(NativeFn::MathScaleFn) => self.native_math_scale(args, &method.name, sig, pc),
            MethodKind::Native(NativeFn::ObjectGetClass) => self.native_object_get_class(args, pc),
            MethodKind::Native(NativeFn::ObjectHashCode) => self.native_object_hash_code(args, pc),
            MethodKind::Native(NativeFn::ObjectEquals) => self.native_object_equals(args, pc),
            MethodKind::Native(NativeFn::ClassForName) => self.native_class_for_name(args, pc),
            MethodKind::Native(NativeFn::ClassGetName) => self.native_class_get_name(args, pc),
            MethodKind::Native(NativeFn::SystemCurrentTimeMillis) => {
                self.native_system_current_time_millis(args, pc)
            }
            MethodKind::Native(NativeFn::SystemNanoTime) => self.native_system_nano_time(args, pc),
            MethodKind::Native(NativeFn::SystemIdentityHashCode) => {
                self.native_system_identity_hash_code(args, pc)
            }
            MethodKind::Native(NativeFn::MathRandom) => self.native_math_random(args, pc),
            MethodKind::Native(NativeFn::IntegerParseInt) => self.native_integer_parse_int(args, pc),
            MethodKind::Native(NativeFn::IntegerValueOfString) => {
                self.native_integer_value_of_string(args, pc)
            }
            MethodKind::Native(NativeFn::LongParseLong) => self.native_long_parse_long(args, pc),
            MethodKind::Native(NativeFn::LongValueOfString) => {
                self.native_long_value_of_string(args, pc)
            }
            MethodKind::Native(NativeFn::DoubleParseDouble) => {
                self.native_double_parse_double(args, pc)
            }
            MethodKind::Native(NativeFn::FloatParseFloat) => self.native_float_parse_float(args, pc),
            MethodKind::Native(NativeFn::BooleanValueOf) => self.native_boolean_value_of(args, pc),
            MethodKind::Native(NativeFn::BooleanBooleanValue) => {
                self.native_boolean_boolean_value(args, pc)
            }
            MethodKind::Native(NativeFn::BooleanToStringStatic) => {
                self.native_boolean_to_string_static(args, pc)
            }
            MethodKind::Native(NativeFn::FloatValueOf) => self.native_float_value_of(args, pc),
            MethodKind::Native(NativeFn::FloatFloatValue) => self.native_float_float_value(args, pc),
            MethodKind::Native(NativeFn::DoubleValueOf) => self.native_double_value_of(args, pc),
            MethodKind::Native(NativeFn::DoubleDoubleValue) => {
                self.native_double_double_value(args, pc)
            }
            MethodKind::Native(NativeFn::ByteValueOf) => self.native_byte_value_of(args, pc),
            MethodKind::Native(NativeFn::ByteByteValue) => self.native_byte_byte_value(args, pc),
            MethodKind::Native(NativeFn::ByteParseByte) => self.native_byte_parse_byte(args, pc),
            MethodKind::Native(NativeFn::ByteParseRadix) => {
                self.native_byte_parse_radix(args, sig, pc)
            }
            MethodKind::Native(NativeFn::ByteValueOfString) => {
                self.native_byte_value_of_string(args, pc)
            }
            MethodKind::Native(NativeFn::ByteDecode) => self.native_byte_decode(args, pc),
            MethodKind::Native(NativeFn::ShortValueOf) => self.native_short_value_of(args, pc),
            MethodKind::Native(NativeFn::ShortShortValue) => {
                self.native_short_short_value(args, pc)
            }
            MethodKind::Native(NativeFn::ShortParseShort) => {
                self.native_short_parse_short(args, pc)
            }
            MethodKind::Native(NativeFn::ShortParseRadix) => {
                self.native_short_parse_radix(args, sig, pc)
            }
            MethodKind::Native(NativeFn::ShortValueOfString) => {
                self.native_short_value_of_string(args, pc)
            }
            MethodKind::Native(NativeFn::ShortDecode) => self.native_short_decode(args, pc),
            MethodKind::Native(NativeFn::NumberValue) => {
                self.native_number_value(args, sig, pc)
            }
            MethodKind::Native(NativeFn::BoxedStringInit) => {
                self.native_boxed_string_init(args, pc)
            }
            MethodKind::Native(NativeFn::BooleanParseString) => {
                self.native_boolean_parse_string(args, sig, pc)
            }
            MethodKind::Native(NativeFn::BooleanLogicalFn) => {
                self.native_boolean_logical(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ByteShortCompareFn) => {
                self.native_byte_short_compare(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::BoxedEquals) => {
                self.native_boxed_equals(args, pc)
            }
            MethodKind::Native(NativeFn::BoxedHashCode) => {
                self.native_boxed_hash_code(args, pc)
            }
            MethodKind::Native(NativeFn::BoxedStaticHashCode) => {
                self.native_boxed_static_hash_code(args, sig)
            }
            MethodKind::Native(NativeFn::BoxedInit) => self.native_boxed_init(args, sig, pc),
            MethodKind::Native(NativeFn::BoxedInstanceToString) => {
                self.native_boxed_instance_to_string(args, pc)
            }
            MethodKind::Native(NativeFn::BoxedStaticToString) => {
                self.native_boxed_static_to_string(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StringGetBytes) => self.native_string_get_bytes(args, pc),
            MethodKind::Native(NativeFn::StringInitBytes) => {
                // (byte[], int hibyte, int offset, int count): el byte alto va el tercero.
                if method.signature == "([BIII)V" {
                    self.native_string_init_hibyte(args, pc)
                } else {
                    self.native_string_init_bytes(args, pc)
                }
            },
            MethodKind::Native(NativeFn::StringInitString) => {
                let receiver = args.first().copied().unwrap_or(0);
                let text = match args.get(1) { Some(&h) => self.receiver_string(h, pc)?, None => String::new().into() };
                let obj = self
                    .heap
                    .get_mut(receiver.wrapping_sub(1) as usize)
                    .ok_or(VmError::BadHandle { handle: receiver, pc })?;
                obj.kind = ObjectKind::RustString(text);
                Ok(Outcome::ReturnVoid)
            }
            MethodKind::Native(NativeFn::StringInitChars) => self.native_string_init_chars(args, pc),
            MethodKind::Native(NativeFn::StringGetChars) => self.native_string_get_chars(args, pc),
            MethodKind::Native(NativeFn::StringLastIndexOf) => {
                self.native_string_last_index_of(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderAppendFloat) => {
                self.native_string_builder_append_float(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderAppendLong) => {
                self.native_string_builder_append_long(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderAppendDouble) => {
                self.native_string_builder_append_double(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderAppendCharArray) => {
                self.native_string_builder_append_char_array(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderAppendCharSequenceRange) => {
                self.native_string_builder_append_char_sequence_range(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderLength) => {
                self.native_string_builder_length(args, pc)
            }
            MethodKind::Native(NativeFn::ByteArrayInputStreamInit) => {
                self.native_byte_array_input_stream_init(args, pc)
            }
            MethodKind::Native(NativeFn::ArraysSort) => self.native_arrays_sort(args, sig, pc),
            MethodKind::Native(NativeFn::ArraysBinarySearch) => {
                self.native_arrays_binary_search(args, sig, pc)
            }
            MethodKind::Native(NativeFn::ArraysEquals) => self.native_arrays_equals(args, sig, pc),
            MethodKind::Native(NativeFn::ArraysCopyOf) => self.native_arrays_copy_of(args, sig, pc),
            MethodKind::Native(NativeFn::ArraysCopyOfRange) => self.native_arrays_copy_of_range(args, sig, pc),
            MethodKind::Native(NativeFn::ArraysDeepEquals) => self.native_arrays_deep_equals(args, sig, pc),
            MethodKind::Native(NativeFn::ArraysCompare) => self.native_arrays_compare(args, sig, pc),
            MethodKind::Native(NativeFn::ArraysMismatch) => self.native_arrays_mismatch(args, sig, pc),
            MethodKind::Native(NativeFn::ArraysToString) => {
                self.native_arrays_to_string(args, sig, pc)
            }
            MethodKind::Native(NativeFn::ArraysHashCode) => self.native_arrays_hash_code(args, sig, pc),
            MethodKind::Native(NativeFn::ArraysDeepHashCodeFn) => self.native_arrays_deep_hash_code(args, pc),
            MethodKind::Native(NativeFn::ArraysCompareUnsignedFn) => self.native_arrays_compare_unsigned(args, sig, pc),
            MethodKind::Native(NativeFn::ArraysDeepToString) => self.native_arrays_deep_to_string(args, pc),
            MethodKind::Native(NativeFn::BoxedCompareTo) => {
                self.native_boxed_compare_to(args, pc)
            }
            MethodKind::Native(NativeFn::StringCompareTo) => {
                self.native_string_compare_to(args, pc)
            }
            MethodKind::Native(NativeFn::ZipEntryInit) => self.native_zip_entry_init(args, pc),
            MethodKind::Native(NativeFn::ZipEntryGetName) => self.native_zip_entry_get_name(args, pc),
            MethodKind::Native(NativeFn::ZipEntryGetSize) => self.native_zip_entry_get_size(args, pc),
            MethodKind::Native(NativeFn::ZipEntryGetCompressedSize) => {
                self.native_zip_entry_get_compressed_size(args, pc)
            }
            MethodKind::Native(NativeFn::ZipEntryGetCrc) => self.native_zip_entry_get_crc(args, pc),
            MethodKind::Native(NativeFn::ZipEntryGetMethod) => self.native_zip_entry_get_method(args, pc),
            MethodKind::Native(NativeFn::ZipEntrySetMethod) => self.native_zip_entry_set_method(args, pc),
            MethodKind::Native(NativeFn::ZipEntryIsDirectory) => {
                self.native_zip_entry_is_directory(args, pc)
            }
            MethodKind::Native(NativeFn::ZipInputInit) => self.native_zip_input_init(args, pc),
            MethodKind::Native(NativeFn::ZipGetNextEntry) => self.native_zip_get_next_entry(args, pc),
            MethodKind::Native(NativeFn::ZipRead) => self.native_zip_read(args, pc),
            MethodKind::Native(NativeFn::ZipReadSingle) => self.native_zip_read_single(args, pc),
            MethodKind::Native(NativeFn::ZipCloseEntry) => self.native_zip_close_entry(args, pc),
            MethodKind::Native(NativeFn::ZipOutputInit) => self.native_zip_output_init(args, pc),
            MethodKind::Native(NativeFn::ZipOutputPutNextEntry) => {
                self.native_zip_output_put_next_entry(args, pc)
            }
            MethodKind::Native(NativeFn::ZipOutputWrite) => self.native_zip_output_write(args, sig, pc),
            MethodKind::Native(NativeFn::ZipOutputCloseEntry) => {
                self.native_zip_output_close_entry(args, pc)
            }
            MethodKind::Native(NativeFn::ZipOutputFinish) => self.native_zip_output_finish(args, pc),
            MethodKind::Native(NativeFn::ZipOutputClose) => self.native_zip_output_close(args, pc),
            MethodKind::Native(NativeFn::Crc32Init) => self.native_crc32_init(args, pc),
            MethodKind::Native(NativeFn::Crc32Update) => self.native_crc32_update(args, sig, pc),
            MethodKind::Native(NativeFn::Crc32GetValue) => self.native_crc32_get_value(args, pc),
            MethodKind::Native(NativeFn::Crc32Reset) => self.native_crc32_reset(args, pc),
            MethodKind::Native(NativeFn::AdlerInit) => self.native_adler_init(args, pc),
            MethodKind::Native(NativeFn::AdlerUpdate) => self.native_adler_update(args, sig, pc),
            MethodKind::Native(NativeFn::AdlerGetValue) => self.native_adler_get_value(args, pc),
            MethodKind::Native(NativeFn::AdlerReset) => self.native_adler_reset(args, pc),
            MethodKind::Native(NativeFn::GzipInputInit) => self.native_gzip_input_init(args, pc),
            MethodKind::Native(NativeFn::GzipRead) => self.native_gzip_read(args, pc),
            MethodKind::Native(NativeFn::GzipReadSingle) => {
                self.native_gzip_read_single(args, pc)
            }
            MethodKind::Native(NativeFn::GzipOutputInit) => {
                self.native_gzip_output_init(args, pc)
            }
            MethodKind::Native(NativeFn::GzipWrite) => self.native_gzip_write(args, sig, pc),
            MethodKind::Native(NativeFn::GzipFinish) => self.native_gzip_finish(args, pc),
            MethodKind::Native(NativeFn::GzipOutputClose) => {
                self.native_gzip_output_close(args, pc)
            }
            MethodKind::Native(NativeFn::LogPrintln) => self.native_log_println(args, pc),
            MethodKind::Native(NativeFn::LogIsLoggable) => self.native_log_is_loggable(args, pc),
            MethodKind::Native(NativeFn::FloatMathFn) => {
                self.native_float_math_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::FloatDoubleBitsFn) => {
                self.native_float_double_bits(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::ObjectClone) => self.native_object_clone(args, pc),
            MethodKind::Native(NativeFn::ObjectWait) => self.native_object_wait(args, pc),
            MethodKind::Native(NativeFn::ObjectNotify) => self.native_object_notify(args, pc),
            MethodKind::Native(NativeFn::ObjectNotifyAll) => self.native_object_notify_all(args, pc),
            MethodKind::Native(NativeFn::ThreadCurrentThread) => {
                self.native_thread_current(args, pc)
            }
            MethodKind::Native(NativeFn::ThreadSleep) => self.native_thread_sleep(args, pc),
            MethodKind::Native(NativeFn::ThreadYield) => self.native_thread_yield(args, pc),
            MethodKind::Native(NativeFn::SystemGc) => {
                self.gc();
                Ok(Outcome::ReturnVoid)
            }
            MethodKind::Native(NativeFn::ClassGetSuperclass) => {
                if let Some(r) = self.reflect_call(args, sig, &method.name) { return r; }
                self.native_class_get_superclass(args, pc)
            }
            MethodKind::Native(NativeFn::ClassIsInstance) if method.name == "cast" => self.native_class_cast(args, pc),
            MethodKind::Native(NativeFn::ClassIsInstance) => self.native_class_is_instance(args, pc),
            MethodKind::Native(NativeFn::StringValueOf) => {
                self.native_string_value_of(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StringToCharArray) => {
                self.native_string_to_char_array(args, pc)
            }
            MethodKind::Native(NativeFn::StringIntern) => {
                Ok(Outcome::ReturnObject(args.first().copied().unwrap_or(0)))
            }
            MethodKind::Native(NativeFn::StringReplace) => self.native_string_replace(args, sig, pc),
            MethodKind::Native(NativeFn::StringTrim) => self.native_string_trim(args, pc),
            MethodKind::Native(NativeFn::StringToLowerCase) => {
                self.native_string_lower(args, pc)
            }
            MethodKind::Native(NativeFn::StringToUpperCase) => {
                self.native_string_upper(args, pc)
            }
            MethodKind::Native(NativeFn::StringEqualsIgnoreCase) => {
                self.native_string_equals_ignore_case(args, pc)
            }
            MethodKind::Native(NativeFn::StringCompareToIgnoreCase) => {
                self.native_string_compare_to_ignore_case(args, pc)
            }
            MethodKind::Native(NativeFn::StringIsEmpty) => {
                self.native_string_is_empty(args, pc)
            }
            MethodKind::Native(NativeFn::StringContains) => {
                self.native_string_contains(args, pc)
            }
            MethodKind::Native(NativeFn::StringContentEquals) => {
                self.native_string_content_equals(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StringStartsWith) => {
                self.native_string_starts_with(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StringEndsWith) => {
                self.native_string_ends_with(args, pc)
            }
            MethodKind::Native(NativeFn::MathRound) => self.native_math_round(args, sig, pc),
            MethodKind::Native(NativeFn::MathSignumUlp) => {
                self.native_math_signum_ulp(args, &method.name, sig)
            }
            MethodKind::Native(NativeFn::IntBitOps) => {
                self.native_int_bit_ops(args, &method.name)
            }
            MethodKind::Native(NativeFn::LongBitOps) => {
                self.native_long_bit_ops(args, &method.name)
            }
            MethodKind::Native(NativeFn::RadixParseInt) => {
                self.native_radix_parse_int(args, sig, pc)
            }
            MethodKind::Native(NativeFn::RadixParseLong) => {
                self.native_radix_parse_long(args, sig, pc)
            }
            MethodKind::Native(NativeFn::IntegerDecode) => {
                self.native_integer_decode(args, pc)
            }
            MethodKind::Native(NativeFn::LongDecode) => self.native_long_decode(args, pc),
            MethodKind::Native(NativeFn::RadixToString) => {
                self.native_radix_to_string(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderSetCharAt) => {
                self.native_sb_set_char_at(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderSetLength) => {
                self.native_sb_set_length(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderCharAt) => {
                self.native_sb_char_at(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderSubstring) => {
                self.native_sb_substring(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderInsert) => {
                self.native_sb_insert(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderDelete) => {
                self.native_sb_delete(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderDeleteCharAt) => {
                self.native_sb_delete_char_at(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderReverse) => {
                self.native_sb_reverse(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderEnsureCapacity) => {
                Ok(Outcome::ReturnVoid)
            }
            MethodKind::Native(NativeFn::StringBuilderGetChars) => {
                self.native_sb_get_chars(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderIndexOf) => {
                self.native_sb_index_of(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderLastIndexOf) => {
                self.native_sb_last_index_of(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderReplace) => {
                self.native_sb_replace(args, pc)
            }
            MethodKind::Native(NativeFn::StringBuilderCapacity) => {
                self.native_sb_capacity(args, pc)
            }
            MethodKind::Native(NativeFn::StringHashCode) => self.native_string_hash_code(args, pc),
            MethodKind::Native(NativeFn::ArraysAsList) => self.native_arrays_as_list(args, pc),
            MethodKind::Native(NativeFn::ArraysFill) => self.native_arrays_fill(args, sig, pc),
            MethodKind::Native(NativeFn::ArraysListGet) => self.native_arrays_list_get(args, pc),
            MethodKind::Native(NativeFn::ArraysListSet) => self.native_arrays_list_set(args, pc),
            MethodKind::Native(NativeFn::ArraysListContains) => {
                self.native_arrays_list_contains(args, pc)
            }
            MethodKind::Native(NativeFn::ArraysListIterator) => {
                self.native_arrays_list_iterator(args, pc)
            }
            MethodKind::Native(NativeFn::ArrayListToArray) => {
                self.native_arraylist_to_array(args, sig, pc)
            }
            MethodKind::Native(NativeFn::ArrayListAddAll) => {
                self.native_arraylist_add_all(args, sig, pc)
            }
            MethodKind::Native(NativeFn::ArrayListIndexOf) => {
                self.native_arraylist_index_of(args, pc, false)
            }
            MethodKind::Native(NativeFn::ArrayListLastIndexOf) => {
                self.native_arraylist_index_of(args, pc, true)
            }
            MethodKind::Native(NativeFn::HashSetInit) => self.native_hashset_init(args, pc),
            MethodKind::Native(NativeFn::HashSetInitCollection) => self.native_hashset_init_collection(args, pc),
            MethodKind::Native(NativeFn::HashSetAdd) => self.native_hashset_add(args, pc),
            MethodKind::Native(NativeFn::HashSetContains) => {
                self.native_hashset_contains(args, pc)
            }
            MethodKind::Native(NativeFn::HashSetRemove) => self.native_hashset_remove(args, pc),
            MethodKind::Native(NativeFn::HashSetIterator) => self.native_hashset_iterator(args, pc),
            MethodKind::Native(NativeFn::HashSetRemoveAll) => {
                self.native_hashset_remove_all(args, pc)
            }
            MethodKind::Native(NativeFn::HashSetContainsAll) => self.native_hashset_contains_retain_all(args, pc, false),
            MethodKind::Native(NativeFn::HashSetRetainAll) => self.native_hashset_contains_retain_all(args, pc, true),
            MethodKind::Native(NativeFn::HashSetEquals) => self.native_hashset_equals(args, pc),
            MethodKind::Native(NativeFn::HashSetHashCode) => {
                self.native_hashset_hash_code(args, pc)
            }
            MethodKind::Native(NativeFn::CharInit) => self.native_char_init(args, pc),
            MethodKind::Native(NativeFn::CharacterValueOf) => {
                self.native_character_value_of(args, pc)
            }
            MethodKind::Native(NativeFn::CharacterFn) => {
                self.native_character_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::OptionalFn) => {
                self.native_optional_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::FileInit) => self.native_file_init(args, sig, pc),
            MethodKind::Native(NativeFn::FileFn) => {
                self.native_file_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::StringSplit) => {
                self.native_string_split(args, sig, pc)
            }
            MethodKind::Native(NativeFn::PatternSyntaxInit) => Ok(Outcome::ReturnVoid),
            MethodKind::Native(NativeFn::ThrowableInit) => {
                self.native_throwable_init(args, sig, pc)
            }
            MethodKind::Native(NativeFn::ThrowableFn) => {
                self.native_throwable_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::SystemClockFn) => {
                self.native_system_clock_fn(args, &method.name)
            }
            MethodKind::Native(NativeFn::SystemPropertiesFn) => {
                self.native_system_properties_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::ParcelFn) => {
                self.native_parcel_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::MemoryFileNativeFn) => {
                self.native_memory_file_fn(args, &method.name)
            }
            MethodKind::Native(NativeFn::BinderFn) => {
                self.native_binder_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::StringWriterFn) => {
                self.native_string_writer_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::PrintWriterFn) => {
                self.native_print_writer_fn(args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::PairFn) => self.native_pair_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::CollectionsFn) => {
                self.native_collections_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::IntegerLongFn) => {
                self.native_integer_long_fn(args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::WrappedCollectionFn) => {
                self.native_wrapped_collection_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::SubListFn) => {
                self.native_sublist_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::DateInit) => self.native_date_init(args, sig, pc),
            MethodKind::Native(NativeFn::DateFn) => self.native_date_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::RandomInit) => self.native_random_init(args, sig, pc),
            MethodKind::Native(NativeFn::RandomFn) => {
                self.native_random_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::UuidInit) => self.native_uuid_init(args, pc),
            MethodKind::Native(NativeFn::UuidFn) => self.native_uuid_fn(args, &method.name, pc),
            MethodKind::Native(NativeFn::SecureRandomFn) => {
                self.native_secure_random_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::AccessControllerFn) => {
                self.native_access_controller_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::BigIntegerFn) => {
                self.native_big_integer_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::CertificateFn) => {
                self.native_certificate_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::LinkedListFn) => {
                self.native_linkedlist_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::VectorFn) => {
                self.native_vector_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::StackFn) => {
                self.native_stack_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ListInitFrom) => {
                self.native_list_init_from(args, sig, pc)
            }
            MethodKind::Native(NativeFn::MapInitFrom) => self.native_map_init_from(args, pc),
            MethodKind::Native(NativeFn::MapKeysIterator) => {
                self.native_map_keys_iterator(args, pc)
            }
            MethodKind::Native(NativeFn::PropertiesFn) => {
                self.native_properties_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::MapValuesIterator) => {
                self.native_map_values_iterator(args, pc)
            }
            MethodKind::Native(NativeFn::HashtableContainsValue) => {
                self.native_hashtable_contains_value(args, pc)
            }
            MethodKind::Native(NativeFn::CollectionContains) => {
                self.native_collection_contains(args, pc)
            }
            MethodKind::Native(NativeFn::CollectionIterator) => {
                self.native_collection_iterator(args, pc)
            }
            MethodKind::Native(NativeFn::CollectionIndexOf) => {
                self.native_collection_index_of(args, pc, false)
            }
            MethodKind::Native(NativeFn::CollectionLastIndexOf) => {
                self.native_collection_index_of(args, pc, true)
            }
            MethodKind::Native(NativeFn::CollectionToArray) => {
                self.native_collection_to_array(args, sig, pc)
            }
            MethodKind::Native(NativeFn::CollectionRemoveObject) => {
                self.native_collection_remove_object(args, pc)
            }
            MethodKind::Native(NativeFn::UnsupportedOperation) => {
                Err(VmError::UnsupportedOperation)
            }
            MethodKind::Native(NativeFn::AbstractAddAll) => {
                self.native_abstract_add_all(args, pc)
            }
            MethodKind::Native(NativeFn::AbstractListAdd) => {
                self.native_abstract_list_add(args, pc)
            }
            MethodKind::Native(NativeFn::AbstractListAddAll) => {
                self.native_abstract_list_add_all(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StringReplaceAll) => {
                self.native_string_replace_all(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::StringMatches) => self.native_string_matches(args, pc),
            MethodKind::Native(NativeFn::StringRegionMatches) => {
                self.native_string_region_matches(args, sig, pc)
            }
            MethodKind::Native(NativeFn::StringFormat) => self.native_string_format(args, sig, pc),
            MethodKind::Native(NativeFn::StringFormattedFn) => self.native_string_formatted(args, pc),
            MethodKind::Native(NativeFn::StringJoin) => self.native_string_join(args, sig, pc),
            MethodKind::Native(NativeFn::PatternFn) => {
                self.native_pattern_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::MatcherFn) => {
                self.native_matcher_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::SystemGetProperty) => {
                self.native_system_get_property(args, sig, pc)
            }
            MethodKind::Native(NativeFn::SystemSetProperty) => {
                self.native_system_set_property(args, pc)
            }
            MethodKind::Native(NativeFn::SystemGetenv) => self.native_system_getenv(args, pc),
            MethodKind::Native(NativeFn::SystemExit) => {
                Err(VmError::Exit(args.first().copied().unwrap_or(0) as i32))
            }
            MethodKind::Native(NativeFn::SystemLoadLibrary) => {
                let handle = args.first().copied().unwrap_or(0);
                if handle == 0 {
                    return Err(VmError::NullPointer { pc });
                }
                let name = self.string_value(handle).ok_or(VmError::BadHandle { handle, pc })?.to_string();
                self.jni_load_library(&name)
            }
            MethodKind::Native(NativeFn::SystemSetOut) => {
                let v = args.get(1).copied().unwrap_or(0);
                self.statics.insert(("Ljava/lang/System;".into(), "out".into(), "Ljava/io/PrintStream;".into()), v);
                Ok(Outcome::ReturnVoid)
            }
            MethodKind::Native(NativeFn::SystemSetErr) => {
                let v = args.get(1).copied().unwrap_or(0);
                self.statics.insert(("Ljava/lang/System;".into(), "err".into(), "Ljava/io/PrintStream;".into()), v);
                Ok(Outcome::ReturnVoid)
            }
            MethodKind::Native(NativeFn::SystemGetSecurityManager) => Ok(Outcome::ReturnObject(0)),
            MethodKind::Native(NativeFn::ZygoteInitMain) => {
                self.native_zygote_init_main(args, pc)
            }
            MethodKind::Native(NativeFn::ZygoteInitPreload) => {
                self.native_zygote_init_preload(args, pc)
            }
            MethodKind::Native(NativeFn::ZygoteInitRunSelectLoop) => {
                self.native_zygote_init_run_select_loop(args, pc)
            }
            MethodKind::Native(NativeFn::ZygoteInitRegisterSocket) => {
                self.native_zygote_init_register_socket(args, pc)
            }
            MethodKind::Native(NativeFn::ServiceManagerGetService) => {
                self.native_service_manager_get_service(args, pc)
            }
            MethodKind::Native(NativeFn::ServiceManagerCheckService) => {
                self.native_service_manager_check_service(args, pc)
            }
            MethodKind::Native(NativeFn::ServiceManagerAddService) => {
                self.native_service_manager_add_service(args, pc)
            }
            MethodKind::Native(NativeFn::ServiceManagerListService) => {
                self.native_service_manager_list_service(args, pc)
            }
            MethodKind::Native(NativeFn::ThreadGroupInit) => {
                self.native_thread_group_init(args, pc)
            }
            MethodKind::Native(NativeFn::ThreadGroupGetParent) => {
                self.native_thread_group_get_parent(args, pc)
            }
            MethodKind::Native(NativeFn::ThreadGroupGetName) => {
                self.native_thread_group_get_name(args, pc)
            }
            MethodKind::Native(NativeFn::ThreadGroupActiveCount) => {
                self.native_thread_group_active_count(args, pc)
            }
            MethodKind::Native(NativeFn::ThreadGroupEnumerate) => {
                self.native_thread_group_enumerate(args, pc)
            }
            MethodKind::Native(NativeFn::ThreadGroupUncaught) => {
                self.native_thread_group_uncaught(args, pc)
            }
            MethodKind::Native(NativeFn::ThreadGroupDestroy) => {
                self.native_thread_group_destroy(args, pc)
            }
            MethodKind::Native(NativeFn::ThreadGroupIsDestroyed) => {
                self.native_thread_group_is_destroyed(args, pc)
            }
            MethodKind::Native(NativeFn::ArrayDequeFn) => {
                self.native_array_deque_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ProxyNewProxyInstance) => {
                self.native_proxy_new_proxy_instance(args, pc)
            }
            MethodKind::Native(NativeFn::ProxyGetInvocationHandler) => {
                self.native_proxy_get_invocation_handler(args, pc)
            }
            MethodKind::Native(NativeFn::InvocationHandlerInvoke) => {
                self.native_invocation_handler_invoke(args, pc)
            }
            MethodKind::Native(NativeFn::PackageFn) => {
                self.native_package_fn(args, pc)
            }
            MethodKind::Native(NativeFn::SecurityManagerFn) => {
                self.native_security_manager_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ClassLoaderFn) => {
                self.native_class_loader_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ProcessBuilderFn) => {
                self.native_process_builder_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::RuntimePermissionFn) => {
                self.native_runtime_permission_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ReflectPermissionFn) => {
                self.native_reflect_permission_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ShutdownFn) => {
                self.native_shutdown_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectStreamClassFn) => {
                self.native_object_stream_class_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ServiceLoaderFn) => {
                self.native_service_loader_fn(args, &method.name.clone(), pc)
            }
            MethodKind::Native(NativeFn::ObjectsRequireNonNullFn) => {
                self.native_objects_require_non_null_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsRequireNonNullMsgFn) => {
                self.native_objects_require_non_null_msg_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsIsNullFn) => {
                self.native_objects_is_null_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsNonNullFn) => {
                self.native_objects_non_null_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsEqualsFn) => {
                self.native_objects_equals_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsHashCodeFn) => {
                self.native_objects_hash_code_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsToStringFn) => {
                self.native_objects_to_string_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsToStringDefaultFn) => {
                self.native_objects_to_string_default_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsRequireNonNullElseFn) => {
                self.native_objects_require_non_null_else_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsCheckIndexFn) => {
                self.native_objects_check_index_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsCheckFromIndexSizeFn) => {
                self.native_objects_check_from_index_size_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsCheckFromToIndexFn) => {
                self.native_objects_check_from_to_index_fn(args, pc)
            }
            MethodKind::Native(NativeFn::ObjectsHashFn) => {
                self.native_objects_hash_fn(args, pc)
            }
            MethodKind::Native(NativeFn::StringRepeat) => {
                self.native_string_repeat(args, pc)
            }
            MethodKind::Native(NativeFn::StringIsBlank) => {
                self.native_string_is_blank(args, pc)
            }
            MethodKind::Native(NativeFn::StringStrip) => {
                self.native_string_strip(args, pc)
            }
            MethodKind::Native(NativeFn::StringStripLeading) => {
                self.native_string_strip_leading(args, pc)
            }
            MethodKind::Native(NativeFn::StringStripTrailing) => {
                self.native_string_strip_trailing(args, pc)
            }
            MethodKind::Native(NativeFn::StringIndent) => {
                self.native_string_indent(args, pc)
            }
            MethodKind::Native(NativeFn::StringStripIndent) => {
                self.native_string_strip_indent(args, pc)
            }
            MethodKind::Native(NativeFn::StringTranslateEscapes) => {
                self.native_string_translate_escapes(args, pc)
            }
            MethodKind::Native(NativeFn::MathExactFn) => {
                self.native_math_exact_fn(args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::TextUtilsFn) => {
                self.native_text_utils_fn(args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ThreadInit) => self.native_thread_init(args, pc),
            MethodKind::Native(NativeFn::ThreadFn) => {
                self.native_thread_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ThreadLocalFn) => {
                self.native_threadlocal_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::WeakRefInit) => self.native_weakref_init(args, pc),
            MethodKind::Native(NativeFn::WeakRefFn) => {
                self.native_weakref_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::StreamAvailable) => self.native_stream_available(args, pc),
            MethodKind::Native(NativeFn::StreamReset) => self.native_stream_reset(args, pc),
            MethodKind::Native(NativeFn::StreamMark) => {
                self.native_stream_mark(args, &method.name)
            }
            MethodKind::Native(NativeFn::HashMapKeySet) => self.native_hashmap_key_set(args, pc),
            MethodKind::Native(NativeFn::HashMapValues) => self.native_hashmap_values(args, pc),
            MethodKind::Native(NativeFn::MapViewFn) => self.native_map_view_fn(args, &method.name.clone(), sig, pc),
            MethodKind::Native(NativeFn::HashMapPutAll) => self.native_hashmap_put_all(args, pc),
            MethodKind::Native(NativeFn::ObjectFinalize) => Ok(Outcome::ReturnVoid),
            MethodKind::Native(NativeFn::LocaleInit) => self.native_locale_init(args, pc),
            MethodKind::Native(NativeFn::LocaleFn) => {
                self.native_locale_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::CalendarFn) => {
                self.native_calendar_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::TimeZoneFn) => {
                self.native_timezone_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ByteBufferFn) => {
                self.native_byte_buffer_fn(args, &method.name, sig, pc)
            }
            MethodKind::Native(NativeFn::ByteOrderFn) => {
                self.native_byte_order_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ClassReflectFn) => {
                if let Some(r) = self.reflect_call(args, sig, &method.name) { return r; }
                self.native_class_reflect_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ReflectArrayFn) => {
                self.native_reflect_array_fn(args, sig, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ReflectInvokeFn) => {
                if let Some(r) = self.reflect_call(args, sig, &method.name) { return r; }
                self.native_reflect_invoke_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::ReflectFieldFn) => {
                if let Some(r) = self.reflect_call(args, sig, &method.name) { return r; }
                self.native_reflect_field_fn(args, &method.name, pc)
            }
            MethodKind::Native(NativeFn::EnumInit) => self.native_enum_init(args, pc),
            MethodKind::Native(NativeFn::EnumName) => self.native_enum_name(args, pc),
            MethodKind::Native(NativeFn::EnumOrdinal) if method.name != "ordinal" => self.native_enum_extra(&method.name, args, pc),
            MethodKind::Native(NativeFn::EnumOrdinal) => self.native_enum_ordinal(args, pc),
            MethodKind::Native(NativeFn::EnumToString) => self.native_enum_name(args, pc),
            MethodKind::Native(NativeFn::EnumValueOf) => self.native_enum_value_of(args, pc),
            MethodKind::Native(NativeFn::ArrayClone) => {
                self.native_array_clone(args.first().copied().unwrap_or(0), pc)
            }
            MethodKind::Native(NativeFn::ThreadStart) => self.native_thread_fn(args, "start", pc),
            MethodKind::Native(NativeFn::ThreadJoin) => self.native_thread_fn(args, "join", pc),
            MethodKind::Native(NativeFn::LogFn) => self.native_log_fn(args, &method.name, pc),
            MethodKind::Code { code, dex } => {
                if !traced_methods().is_empty() {
                    self.trace_method(declaring, &method.name, args);
                }
                self.run_item(&code, args, dex)
            }
            MethodKind::Abstract if method.access_flags & 0x0100 != 0 => {
                self.jni_call(declaring, &method.name, sig, method.access_flags, args)
            }
            // Llamar a una interfaz con null es un NullPointerException.
            MethodKind::Abstract if method.access_flags & 0x0008 == 0 && args.first() == Some(&0) => Err(VmError::NullPointer { pc }),
            MethodKind::Abstract => Err(VmError::NoSuchMethod(format!(
                "abstract/no-code method {declaring}->{}{} (receptor {})",
                method.name, sig, args.first().and_then(|h| self.object_class(*h)).unwrap_or("?")
            ))),
        };
        result
    }

    /// Host-side method call by name+signature, searching from the
    /// receiver's class hierarchy upward. `args` follows the invoke
    /// convention: args[0] is the receiver for instance methods.
    pub fn call_instance(
        &mut self,
        receiver: u32,
        name: &str,
        sig: &str,
        args: &[u32],
    ) -> Result<Outcome, VmError> {
        let class = self
            .object_class(receiver)
            .ok_or(VmError::BadHandle { handle: receiver, pc: 0 })?
            .to_string();
        if class.starts_with('[') && name == "clone" && sig == "()Ljava/lang/Object;" {
            return self.native_array_clone(receiver, 0);
        }
        let (declaring, method) = self
            .find_method_declaring(&class, name, sig)
            .or_else(|| {
                // Arrays have no registered class; Object natives
                // (getClass/hashCode/equals/toString) still apply.
                if class.starts_with('[') {
                    self.find_method_declaring("Ljava/lang/Object;", name, sig)
                } else {
                    None
                }
            })
            .ok_or_else(|| VmError::NoSuchMethod(format!("{class}->{name}{sig}")))?;
        if matches!(method.kind, MethodKind::Code { .. }) {
            self.pending_trace = Some(TraceFrame::new(&declaring, &name, &sig));
        }
        self.exec_method(&declaring, &method, sig, args, 0)
    }
    /// Map a VM-internal error to a Java exception object and dispatch to
    /// a matching catch handler in the current frame, if any. Returns
    /// `Ok(true)` when handled (frame.pc already redirected); otherwise
    /// propagates `UncaughtException(handle)` (or the original error when
    /// it has no Java-exception mapping).
    /// The Java Throwable for a VM error (class + detail message, stack
    /// captured), set as the pending exception. `UncaughtException`
    /// already is one. Errors with no Java equivalent are returned.
    pub(crate) fn error_to_throwable(&mut self, err: &VmError, pc: usize) -> Result<u32, VmError> {
        if let VmError::UncaughtException(h) = err {
            self.pending_exception = *h;
            return Ok(*h);
        }
        let (class, msg): (&str, String) = match err {
            VmError::UnsatisfiedLink(m) => ("Ljava/lang/UnsatisfiedLinkError;", m.clone()),
            VmError::Arithmetic(m) => ("Ljava/lang/ArithmeticException;", m.to_string()),
            // Operar sobre el objeto 0 es usar null.
            VmError::NullPointer { .. } | VmError::BadHandle { handle: 0, .. } => {
                ("Ljava/lang/NullPointerException;", String::new())
            }
            VmError::ArrayIndexOutOfBounds { index, len, .. } => (
                "Ljava/lang/ArrayIndexOutOfBoundsException;",
                format!("length={len}; index={index}"),
            ),
            VmError::ClassCast(m) => ("Ljava/lang/ClassCastException;", m.clone()),
            VmError::NegativeArraySize(n) => {
                ("Ljava/lang/NegativeArraySizeException;", n.to_string())
            }
            VmError::FileNotFound(path) => ("Ljava/io/FileNotFoundException;", path.clone()),
            VmError::Io(what) => ("Ljava/io/IOException;", what.clone()),
            VmError::NoSuchElement => {
                ("Ljava/util/NoSuchElementException;", String::new())
            }
            VmError::NumberFormat(s) => {
                ("Ljava/lang/NumberFormatException;", s.clone())
            }
            VmError::IllegalMonitorState => {
                ("Ljava/lang/IllegalMonitorStateException;", String::new())
            }
            VmError::Interrupted => {
                ("Ljava/lang/InterruptedException;", String::new())
            }
            VmError::ClassNotFound(n) => {
                ("Ljava/lang/ClassNotFoundException;", n.clone())
            }
            // A class the app links against but nobody provides:
            // NoClassDefFoundError, which apps catch when probing
            // optional APIs (androidx.window sidecar/extensions).
            VmError::UnknownClass(n) => {
                self.log_framework(format!("falta la clase {n}"));
                ("Ljava/lang/NoClassDefFoundError;", crate::spaces::java_name(n))
            }
            VmError::IllegalArgument(s) => {
                ("Ljava/lang/IllegalArgumentException;", s.clone())
            }
            VmError::Runtime(s) => {
                ("Ljava/lang/RuntimeException;", s.clone())
            }
            VmError::PatternSyntax(s) => {
                ("Ljava/util/regex/PatternSyntaxException;", s.clone())
            }
            VmError::EmptyStack => {
                ("Ljava/util/EmptyStackException;", String::new())
            }
            VmError::IllegalState(s) => {
                ("Ljava/lang/IllegalStateException;", s.clone())
            }
            VmError::IndexOutOfBounds(s) => {
                ("Ljava/lang/IndexOutOfBoundsException;", s.clone())
            }
            VmError::BufferUnderflow => {
                ("Ljava/nio/BufferUnderflowException;", String::new())
            }
            VmError::BufferOverflow => {
                ("Ljava/nio/BufferOverflowException;", String::new())
            }
            VmError::UnsupportedOperation => {
                ("Ljava/lang/UnsupportedOperationException;", String::new())
            }
            VmError::NoSuchMethod(s) => {
                ("Ljava/lang/NoSuchMethodException;", s.clone())
            }
            VmError::NoSuchField(s) => {
                ("Ljava/lang/NoSuchFieldException;", s.clone())
            }
            VmError::Instantiation(s) => {
                ("Ljava/lang/InstantiationException;", s.clone())
            }
            VmError::IllegalAccess(s) => {
                ("Ljava/lang/IllegalAccessException;", s.clone())
            }
            VmError::Security(s) => {
                ("Ljava/lang/SecurityException;", s.clone())
            }
            VmError::FormatterClosed => {
                ("Ljava/util/FormatterClosedException;", String::new())
            }
            VmError::Throw(c, m) => (c.as_str(), m.clone()),
            other => return Err(other.clone()),
        };
        let class = class.to_string();
        let class = if self.classes.contains_key(&class) { class.as_str() } else { "Ljava/lang/RuntimeException;" };
        let h = self.alloc_object(class)?;
        self.pending_exception = h;
        if !msg.is_empty() {
            let mh = self.alloc_string(&msg);
            let field = asteroid_dex::FieldRef {
                class_type: "Ljava/lang/Throwable;".into(),
                name: "detailMessage".into(),
                field_type: "Ljava/lang/String;".into(),
            };
            let _ = self.set_instance_field(h, &field, mh, pc);
        }
        self.capture_stack_trace(h);
        if crate::env_set!("A2_TRACE_EXC") {
            eprintln!("[exc] {}", self.describe_exception(h));
        }
        Ok(h)
    }

    fn raise_at(
        &mut self,
        dex: &DexFile,
        code: &CodeItem,
        frame: &mut Frame,
        pc: usize,
        err: &VmError,
    ) -> Result<bool, VmError> {
        let h = self.error_to_throwable(err, pc)?;
        if crate::env_set!("A2_TRACE_EXC") { eprintln!("  en pc {pc:04x}"); }
        frame.exception = h;
        match self.find_handler(dex, code, pc, h) {
            Some(addr) => {
                frame.pc = addr;
                Ok(true)
            }
            None => Err(VmError::UncaughtException(h)),
        }
    }

    /// Call a static method by class/name (first match), e.g. a `main`.
    /// `args` are the parameter words (`this` is not included).
    pub fn call_static(
        &mut self,
        class: &str,
        name: &str,
        args: &[u32],
    ) -> Result<Outcome, VmError> {
        self.call_static_sig(class, name, "", args)
    }

    /// Like `call_static` but selects the overload by exact signature
    /// (empty `sig` matches the first method with that name), e.g. for
    /// host-side `java.util.Arrays.sort([F)V` calls.
    pub fn call_static_sig(
        &mut self,
        class: &str,
        name: &str,
        sig: &str,
        args: &[u32],
    ) -> Result<Outcome, VmError> {
        let info = self
            .classes
            .get(class)
            .ok_or_else(|| VmError::UnknownClass(class.to_string()))?;
        let method = info
            .methods
            .iter()
            .find(|m| m.name == name && (sig.is_empty() || m.signature == sig))
            .cloned()
            .ok_or_else(|| VmError::NoSuchMethod(format!("{class}->{name}{sig}")))?;
        if name != "<clinit>" {
            self.ensure_initialized(class)?;
        }
        match method.kind {
            MethodKind::Code { code, dex } => {
                self.pending_trace = Some(TraceFrame::new(&class, &method.name, &method.signature));
                self.run_item(&code, args, dex)
            }
            MethodKind::Native(_) => self.exec_method(class, &method, &method.signature, args, 0),
            MethodKind::Abstract if method.access_flags & 0x0100 != 0 => {
                self.jni_call(class, &method.name, &method.signature, method.access_flags, args)
            }
            MethodKind::Abstract => Err(VmError::NoSuchMethod(format!(
                "method {class}->{name} is abstract"
            ))),
        }
    }

    /// Execute code from this VM's DEX (default step limit).
    pub fn execute_code(&mut self, code: &CodeItem, incoming: &[u32]) -> Result<Outcome, VmError> {
        self.execute_code_with_limit(code, incoming, step_limit())
    }

    /// Execute bytecode resolving references against DEX `dex_id`.
    pub fn execute_code_in_dex(
        &mut self,
        code: &CodeItem,
        incoming: &[u32],
        dex_id: usize,
    ) -> Result<Outcome, VmError> {
        self.execute_code_with_limit_in_dex(code, incoming, step_limit(), dex_id)
    }

    /// Código de un método registrado, ya decodificado de otras veces.
    fn run_item(&mut self, item: &Arc<CodeItem>, incoming: &[u32], dex_id: usize) -> Result<Outcome, VmError> {
        let code = self.predecoded(item.clone(), dex_id);
        let name = self.pending_trace.take().map(|t| t.method);
        self.run_code(&code, incoming, step_limit(), name)
    }

    /// Load another package's DEX into this VM (multi-app system:
    /// Launcher + the apps it opens share one VM, each with its own
    /// DEX). Returns the DEX index. Classes already registered win.
    pub fn load_dex(&mut self, dex: DexFile) -> usize {
        self.load_dexes(vec![dex])
    }

    /// Carga todos los DEX de una app (multidex) y devuelve el índice
    /// del primero.
    pub fn load_dexes(&mut self, dexes: Vec<DexFile>) -> usize {
        let group = self.dexes.len();
        self.load_dexes_of(group, dexes)
    }

    /// DEX adicionales de la app arrancada con `Vm::new` (multidex).
    pub fn load_main_dexes(&mut self, dexes: Vec<DexFile>) {
        self.load_dexes_of(0, dexes);
    }

    fn load_dexes_of(&mut self, group: usize, dexes: Vec<DexFile>) -> usize {
        self.method_cache.borrow_mut().clear();
        let id = self.dexes.len();
        self.isolate_dexes(&dexes, group);
        self.dex_groups.resize(id, 0);
        self.dex_groups.resize(id + dexes.len(), group);
        self.dexes.extend(dexes.into_iter().map(Arc::new));
        self.load_all_classes(&self.dexes[id..].to_vec(), id);
        if self.api_profile == ApiProfile::Android17 {
            self.register_modern_auto_refs();
        }
        id
    }

    /// Number of DEX files loaded (1 = single app).
    pub fn dex_count(&self) -> usize {
        self.dexes.len()
    }

    /// Replace a registered method's body with crafted DEX code.
    /// Returns false when the class or method is not registered.
    pub fn register_code(&mut self, class: &str, name: &str, sig: &str, code: CodeItem) -> bool {
        if let Some(info) = self.classes.get_mut(class) {
            if let Some(m) = info.methods.iter_mut().find(|m| m.name == name && m.signature == sig) {
                m.kind = MethodKind::Code { code: std::sync::Arc::new(code), dex: 0 };
                self.method_cache.borrow_mut().clear();
                return true;
            }
        }
        false
    }

    fn class_is_throwable(&self, desc: &str) -> bool {
        let mut cur = Some(desc);
        let mut guard = 0;
        while let Some(c) = cur {
            if c == "Ljava/lang/Throwable;" {
                return true;
            }
            guard += 1;
            if guard > 64 {
                return false;
            }
            cur = self.classes.get(c).and_then(|i| i.superclass.as_deref());
        }
        false
    }

    fn trace_line_for(&self, f: &TraceFrame) -> i32 {
        let Some(info) = self.classes.get(f.class_name()) else {
            return -1;
        };
        let Some(m) = info
            .methods
            .iter()
            .find(|m| m.name == f.method.name && m.signature == f.method.signature)
        else {
            return -1;
        };
        let MethodKind::Code { code, .. } = &m.kind else {
            return -1;
        };
        let mut line = -1;
        for (addr, n) in &code.line_table {
            if *addr <= f.pc {
                line = *n;
            } else {
                break;
            }
        }
        line
    }

    /// Snapshot the live interpreter frames into the receiver's
    /// `stackTrace` field as a `StackTraceElement[]`, skipping any
    /// innermost `Throwable` frames (constructors on the way up).
    fn capture_stack_trace(&mut self, receiver: u32) {
        if receiver == 0 {
            return;
        }
        let arr = self.capture_stack_trace_array();
        if arr == 0 {
            return;
        }
        if let Some(obj) = self.heap.get_mut(receiver.wrapping_sub(1) as usize) {
            obj.fields.insert(
                (
                    "Ljava/lang/Throwable;".to_string(),
                    "stackTrace".to_string(),
                    "Ljava/lang/Object;".to_string(),
                ),
                arr,
            );
        }
    }

    pub(crate) fn capture_stack_trace_array(&mut self) -> u32 {
        let mut frames: Vec<TraceFrame> = self
            .trace_frames
            .iter()
            .filter(|f| !f.class_name().is_empty())
            .copied()
            .collect();
        while matches!(frames.last(), Some(f) if self.class_is_throwable(f.class_name())) {
            frames.pop();
        }
        frames.reverse();
        let mut elems: Vec<u32> = Vec::with_capacity(frames.len());
        for f in &frames {
            let line = self.trace_line_for(f);
            let class = f.class_name();
            let dot = class
                .strip_prefix('L')
                .and_then(|s| s.strip_suffix(';'))
                .map(crate::spaces::java_name)
                .unwrap_or_else(|| class.to_string());
            let file_str = self.classes.origin(class).and_then(|(dex, n)| dex.peek_source_file(n));
            let Ok(ste) = self.alloc_object("Ljava/lang/StackTraceElement;") else {
                continue;
            };
            let cn = self.alloc_string(&dot);
            let mn = self.alloc_string(f.method_name());
            let fh = match &file_str {
                Some(s) => self.alloc_string(s),
                None => 0,
            };
            if let Some(obj) = self.heap.get_mut(ste.wrapping_sub(1) as usize) {
                let base = "Ljava/lang/StackTraceElement;";
                obj.fields.insert(
                    (base.to_string(), "declaringClass".to_string(), "Ljava/lang/String;".to_string()),
                    cn,
                );
                obj.fields.insert(
                    (base.to_string(), "methodName".to_string(), "Ljava/lang/String;".to_string()),
                    mn,
                );
                obj.fields.insert(
                    (base.to_string(), "fileName".to_string(), "Ljava/lang/String;".to_string()),
                    fh,
                );
                obj.fields.insert(
                    (base.to_string(), "lineNumber".to_string(), "I".to_string()),
                    line as u32,
                );
            }
            elems.push(ste);
        }
        let Ok(arr) = self.alloc_array("[Ljava/lang/StackTraceElement;", elems.len()) else {
            return 0;
        };
        for (i, e) in elems.iter().enumerate() {
            let _ = self.array_set_at(arr, i, *e as u64);
        }
        arr
    }
}

/// Read a little-endian i32 stored as two code units at `addr`.
fn payload_i32(insns: &[u16], addr: usize) -> Option<i32> {
    let lo = *insns.get(addr)? as u32;
    let hi = *insns.get(addr + 1)? as u32;
    Some((lo | (hi << 16)) as i32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CivilFields {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    min: u32,
    sec: u32,
    ms: u32,
}

fn java_parse_radix(s: &str, radix: i32, max_pos: u64, max_neg: u64) -> Result<i64, ()> {
    if !(2..=36).contains(&radix) {
        return Err(());
    }
    let (neg, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    if digits.is_empty() {
        return Err(());
    }
    let limit = if neg { max_neg } else { max_pos };
    let mut value: u64 = 0;
    for ch in digits.chars() {
        let d = ch.to_digit(radix as u32).ok_or(())? as u64;
        value = value
            .checked_mul(radix as u64)
            .and_then(|v| v.checked_add(d))
            .ok_or(())?;
        if value > limit {
            return Err(());
        }
    }
    Ok(if neg {
        (value as i128).wrapping_neg() as i64
    } else {
        value as i64
    })
}

fn java_decode(s: &str, max_pos: u64, max_neg: u64) -> Result<i64, VmError> {
    let (neg, rest) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (radix, digits) = if let Some(d) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        (16, d)
    } else if let Some(d) = rest.strip_prefix('#') {
        (16, d)
    } else if rest.len() > 1 && rest.starts_with('0') {
        (8, &rest[1..])
    } else {
        (10, rest)
    };
    let rebuilt = format!("{}{}", if neg { "-" } else { "" }, digits);
    java_parse_radix(&rebuilt, radix, max_pos, max_neg)
        .map_err(|_| VmError::NumberFormat(s.to_string()))
}

pub(crate) fn md5_digest(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];
    let mut msg = data.to_vec();
    let bitlen = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_le_bytes());
    let (mut a0, mut b0, mut c0, mut d0): (u32, u32, u32, u32) =
        (0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476);
    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let tmp = b.wrapping_add(
                f.wrapping_add(a)
                    .wrapping_add(K[i])
                    .wrapping_add(m[g])
                    .rotate_left(S[i]),
            );
            a = d;
            d = c;
            c = b;
            b = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    out[..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..].copy_from_slice(&d0.to_le_bytes());
    out
}

pub(crate) fn sha1_digest(data: &[u8]) -> [u8; 20] {
    // FIPS 180-1 SHA-1, matching the OpenSSL SHA1_* calls the AOSP
    // JNI layer (android_message_digest_sha1.cpp) drives.
    let mut msg = data.to_vec();
    let bitlen = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    let (mut h0, mut h1, mut h2, mut h3, mut h4): (u32, u32, u32, u32, u32) =
        (0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0);
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for t in 16..80 {
            w[t] = (w[t - 3] ^ w[t - 8] ^ w[t - 14] ^ w[t - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (t, &wt) in w.iter().enumerate() {
            let (f, k) = match t {
                0..=19 => ((b & c) | (!b & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wt);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }
    let mut out = [0u8; 20];
    out[..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..].copy_from_slice(&h4.to_be_bytes());
    out
}

/// SHA-256 for the VM and for checking the M11's LP metadata without TLS.
pub fn sha256_digest(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
        0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
        0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
        0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
        0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
        0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
        0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
        0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
    let mut msg = data.to_vec();
    let bitlen = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i*4], chunk[i*4+1], chunk[i*4+2], chunk[i*4+3]]);
        }
        for i in 16..64 {
            let s0 = w[i-15].rotate_right(7) ^ w[i-15].rotate_right(18) ^ (w[i-15] >> 3);
            let s1 = w[i-2].rotate_right(17) ^ w[i-2].rotate_right(19) ^ (w[i-2] >> 10);
            w[i] = w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        for (i, v) in [a,b,c,d,e,f,g,hh].iter().enumerate() {
            h[i] = h[i].wrapping_add(*v);
        }
    }
    let mut out = [0u8; 32];
    for i in 0..8 { out[i*4..i*4+4].copy_from_slice(&h[i].to_be_bytes()); }
    out
}

pub(crate) fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn sha512_digest(data: &[u8]) -> [u8; 64] {
    sha512_family(data, false)
}

pub(crate) fn sha384_digest(data: &[u8]) -> [u8; 48] {
    let full = sha512_family(data, true);
    let mut out = [0u8; 48];
    out.copy_from_slice(&full[..48]);
    out
}

fn sha512_family(data: &[u8], is384: bool) -> [u8; 64] {
    const K: [u64; 80] = [
        0x428a2f98d728ae22,0x7137449123ef65cd,0xb5c0fbcfec4d3b2f,0xe9b5dba58189dbbc,
        0x3956c25bf348b538,0x59f111f1b605d019,0x923f82a4af194f9b,0xab1c5ed5da6d8118,
        0xd807aa98a3030242,0x12835b0145706fbe,0x243185be4ee4b28c,0x550c7dc3d5ffb4e2,
        0x72be5d74f27b896f,0x80deb1fe3b1696b1,0x9bdc06a725c71235,0xc19bf174cf692694,
        0xe49b69c19ef14ad2,0xefbe4786384f25e3,0x0fc19dc68b8cd5b5,0x240ca1cc77ac9c65,
        0x2de92c6f592b0275,0x4a7484aa6ea6e483,0x5cb0a9dcbd41fbd4,0x76f988da831153b5,
        0x983e5152ee66dfab,0xa831c66d2db43210,0xb00327c898fb213f,0xbf597fc7beef0ee4,
        0xc6e00bf33da88fc2,0xd5a79147930aa725,0x06ca6351e003826f,0x142929670a0e6e70,
        0x27b70a8546d22ffc,0x2e1b21385c26c926,0x4d2c6dfc5ac42aed,0x53380d139d95b3df,
        0x650a73548baf63de,0x766a0abb3c77b2a8,0x81c2c92e47edaee6,0x92722c851482353b,
        0xa2bfe8a14cf10364,0xa81a664bbc423001,0xc24b8b70d0f89791,0xc76c51a30654be30,
        0xd192e819d6ef5218,0xd69906245565a910,0xf40e35855771202a,0x106aa07032bbd1b8,
        0x19a4c116b8d2d0c8,0x1e376c085141ab53,0x2748774cdf8eeb99,0x34b0bcb5e19b48a8,
        0x391c0cb3c5c95a63,0x4ed8aa4ae3418acb,0x5b9cca4f7763e373,0x682e6ff3d6b2b8a3,
        0x748f82ee5defb2fc,0x78a5636f43172f60,0x84c87814a1f0ab72,0x8cc702081a6439ec,
        0x90befffa23631e28,0xa4506cebde82bde9,0xbef9a3f7b2c67915,0xc67178f2e372532b,
        0xca273eceea26619c,0xd186b8c721c0c207,0xeada7dd6cde0eb1e,0xf57d4f7fee6ed178,
        0x06f067aa72176fba,0x0a637dc5a2c898a6,0x113f9804bef90dae,0x1b710b35131c471b,
        0x28db77f523047d84,0x32caab7b40c72493,0x3c9ebe0a15c9bebc,0x431d67c49c100d4c,
        0x4cc5d4becb3e42b6,0x597f299cfc657e2a,0x5fcb6fab3ad6faec,0x6c44198c4a475817,
    ];
    let mut h: [u64; 8] = if is384 {
        [0xcbbb9d5dc1059ed8,0x629a292a367cd507,0x9159015a3070dd17,0x152fecd8f70e5939,
         0x67332667ffc00b31,0x8eb44a8768581511,0xdb0c2e0d64f98fa7,0x47b5481dbefa4fa4]
    } else {
        [0x6a09e667f3bcc908,0xbb67ae8584caa73b,0x3c6ef372fe94f82b,0xa54ff53a5f1d36f1,
         0x510e527fade682d1,0x9b05688c2b3e6c1f,0x1f83d9abfb41bd6b,0x5be0cd19137e2179]
    };
    let mut msg = data.to_vec();
    let bitlen = (data.len() as u128) * 8;
    msg.push(0x80);
    while msg.len() % 128 != 112 { msg.push(0); }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for chunk in msg.chunks_exact(128) {
        let mut w = [0u64; 80];
        for i in 0..16 {
            w[i] = u64::from_be_bytes(chunk[i*8..i*8+8].try_into().unwrap());
        }
        for i in 16..80 {
            let s0 = w[i-15].rotate_right(1) ^ w[i-15].rotate_right(8) ^ (w[i-15] >> 7);
            let s1 = w[i-2].rotate_right(19) ^ w[i-2].rotate_right(61) ^ (w[i-2] >> 6);
            w[i] = w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        for (i, v) in [a,b,c,d,e,f,g,hh].iter().enumerate() {
            h[i] = h[i].wrapping_add(*v);
        }
    }
    let mut out = [0u8; 64];
    for i in 0..8 { out[i*8..i*8+8].copy_from_slice(&h[i].to_be_bytes()); }
    out
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z0: i64) -> (i64, u32, u32) {
    let z = z0 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    (y, m as u32, d as u32)
}

fn civil_is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn civil_days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if civil_is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn civil_of(local_ms: i64) -> CivilFields {
    let days = local_ms.div_euclid(86_400_000);
    let rem = local_ms.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    CivilFields {
        year,
        month,
        day,
        hour: (rem / 3_600_000) as u32,
        min: ((rem / 60_000) % 60) as u32,
        sec: ((rem / 1_000) % 60) as u32,
        ms: (rem % 1_000) as u32,
    }
}

fn millis_of(c: &CivilFields) -> i64 {
    days_from_civil(c.year, c.month as i64, c.day as i64) * 86_400_000
        + c.hour as i64 * 3_600_000
        + c.min as i64 * 60_000
        + c.sec as i64 * 1_000
        + c.ms as i64
}

fn day_of_year(c: &CivilFields) -> i64 {
    days_from_civil(c.year, c.month as i64, c.day as i64) - days_from_civil(c.year, 1, 1) + 1
}

fn tz_parse_offset(id: &str) -> i32 {
    let rest = id
        .strip_prefix("GMT")
        .or_else(|| id.strip_prefix("UTC"))
        .unwrap_or("");
    if rest.len() < 2 {
        return 0;
    }
    let sign = match rest.as_bytes()[0] {
        b'-' => -1i64,
        b'+' => 1,
        _ => return 0,
    };
    let body = &rest[1..];
    let (hpart, mpart) = match body.split_once(':') {
        Some((h, m)) => (h, m),
        None => (body, "0"),
    };
    let h: i64 = hpart.parse().unwrap_or(0);
    let mi: i64 = mpart.parse().unwrap_or(0);
    (sign * (h * 60 + mi)) as i32
}

fn read_u(bytes: &[u8], at: usize, n: usize, le: bool) -> u64 {
    let mut v: u64 = 0;
    if le {
        for i in (at..at + n).rev() {
            v = (v << 8) | bytes.get(i).copied().unwrap_or(0) as u64;
        }
    } else {
        for i in at..at + n {
            v = (v << 8) | bytes.get(i).copied().unwrap_or(0) as u64;
        }
    }
    v
}

fn write_u(bytes: &mut [u8], at: usize, n: usize, le: bool, v: u64) {
    if le {
        for (k, slot) in bytes.iter_mut().skip(at).take(n).enumerate() {
            *slot = (v >> (8 * k)) as u8;
        }
    } else {
        for (k, slot) in bytes.iter_mut().skip(at).take(n).enumerate() {
            *slot = (v >> (8 * (n - 1 - k))) as u8;
        }
    }
}

fn sig_param_descs(sig: &str) -> Vec<String> {
    let inner = sig
        .strip_prefix('(')
        .and_then(|s| s.split(')').next())
        .unwrap_or("");
    let bytes: Vec<char> = inner.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let start = i;
        while i < bytes.len() && bytes[i] == '[' {
            i += 1;
        }
        if i < bytes.len() {
            if bytes[i] == 'L' {
                while i < bytes.len() && bytes[i] != ';' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        out.push(bytes[start..i].iter().collect());
    }
    out
}

fn sig_return_desc(sig: &str) -> String {
    match sig.split(')').nth(1) {
        Some(r) if !r.is_empty() => r.to_string(),
        _ => "V".to_string(),
    }
}

fn dotted_class_name(desc: &str) -> String {
    let core = desc.trim_start_matches('[');
    let dims = desc.len() - core.len();
    let name = crate::spaces::java_name(core);
    let mut s: String = name.chars().map(|c| if c == '/' { '.' } else { c }).collect();
    for _ in 0..dims {
        s.push_str("[]");
    }
    s
}

fn java_str_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for u in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(u as i32);
    }
    h
}

/// A2_TRACE_METHODS="Lpkg/Clase;.metodo,Lpkg/Otra;." imprime cada
/// llamada a esos métodos de la app con sus argumentos.
fn traced_methods() -> &'static [String] {
    static LIST: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| std::env::var("A2_TRACE_METHODS").ok()
        .map(|v| v.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect())
        .unwrap_or_default())
}

impl Vm {
    fn trace_method(&self, declaring: &str, name: &str, args: &[u32]) {
        let full = format!("{declaring}.{name}");
        if !traced_methods().iter().any(|p| if p.ends_with('.') { full.starts_with(p.as_str()) } else { full == *p }) {
            return;
        }
        let shown: Vec<String> = args.iter().map(|a| match self.string_value(*a) {
            Some(s) => format!("{:?}", s.chars().take(300).collect::<String>()),
            None => self.object_class(*a).map(|c| format!("{c}@{a:x}")).unwrap_or_else(|| (*a as i32).to_string()),
        }).collect();
        eprintln!("[app] {full}({})", shown.join(", "));
    }
}

/// Combine two invoke argument words (lo, hi) into a wide value.
fn wide_arg(args: &[u32], idx: usize) -> i64 {
    ((args.get(idx + 1).copied().unwrap_or(0) as u64) << 32
        | args.get(idx).copied().unwrap_or(0) as u64) as i64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RxAssert {
    StartText,
    /// `^` and `$` under MULTILINE.
    StartLine,
    EndLine,
    EndText,
    EndTextOrFinalNl,
    WordBoundary,
    NotWordBoundary,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RxClass {
    /// Sorted, non-overlapping (see `rx_normalize`).
    ranges: Vec<(char, char)>,
    negated_sets: Vec<Vec<(char, char)>>,
    negated: bool,
    ci: bool,
    /// Nested classes `[a[b]]` (union).
    nested: Vec<RxClass>,
    /// `[A&&B]`: every one of these must also match.
    intersect: Vec<RxClass>,
}

/// Sort and merge ranges so membership is a binary search.
fn rx_normalize(mut r: Vec<(char, char)>) -> Vec<(char, char)> {
    r.sort_unstable();
    let mut out: Vec<(char, char)> = Vec::with_capacity(r.len());
    for (lo, hi) in r {
        if let Some(last) = out.last_mut() {
            if (lo as u32) <= (last.1 as u32).saturating_add(1) {
                if hi > last.1 {
                    last.1 = hi;
                }
                continue;
            }
        }
        out.push((lo, hi));
    }
    out
}

fn rx_in_ranges(r: &[(char, char)], ch: char) -> bool {
    match r.binary_search_by(|(lo, hi)| {
        if *hi < ch { std::cmp::Ordering::Less } else if *lo > ch { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal }
    }) {
        Ok(_) => true,
        Err(_) => false,
    }
}

impl RxClass {
    fn simple(ranges: Vec<(char, char)>, negated: bool, ci: bool) -> RxClass {
        RxClass { ranges: rx_normalize(ranges), negated_sets: Vec::new(), negated, ci, nested: Vec::new(), intersect: Vec::new() }
    }

    fn contains(&self, c: char) -> bool {
        let inside = |ch: char| {
            rx_in_ranges(&self.ranges, ch)
                || self.negated_sets.iter().any(|s| !rx_in_ranges(s, ch))
                || self.nested.iter().any(|n| n.contains(ch))
        };
        let mut m = inside(c);
        if !m && self.ci {
            for v in c.to_lowercase().chain(c.to_uppercase()) {
                if inside(v) {
                    m = true;
                    break;
                }
            }
        }
        if m && !self.intersect.iter().all(|k| k.contains(c)) {
            m = false;
        }
        m ^ self.negated
    }
}

/// Code points of a Unicode/Java character property (`\p{name}`).
/// Java's POSIX names are ASCII-only (as in java.util.regex without
/// UNICODE_CHARACTER_CLASS); `java*` names follow java.lang.Character;
/// the rest (categories, scripts, binary properties) come from the
/// Unicode tables of regex-syntax.
fn rx_unicode_property(name: &str) -> Result<Vec<(char, char)>, String> {
    let posix = match name {
        "Lower" => Some("lower"), "Upper" => Some("upper"), "Alpha" => Some("alpha"),
        "Digit" => Some("digit"), "Alnum" => Some("alnum"), "Punct" => Some("punct"),
        "Graph" => Some("graph"), "Print" => Some("print"), "Cntrl" => Some("cntrl"),
        "XDigit" => Some("xdigit"), "Space" => Some("space"),
        _ => None,
    };
    if let Some(p) = posix {
        return rx_posix_ranges(p).ok_or_else(|| format!("Unknown character property name {{{name}}}"));
    }
    match name {
        "ASCII" => return Ok(vec![('\0', '\u{7f}')]),
        "Blank" => return Ok(vec![(' ', ' '), ('\t', '\t')]),
        "javaWhitespace" => {
            // Character.isWhitespace: Zs/Zl/Zp minus no-break spaces,
            // plus \t \n \x0B \f \r and \x1C-\x1F.
            let mut r = rx_unicode_property("Z")?;
            r.retain(|_| true);
            let mut out = Vec::new();
            for (lo, hi) in r {
                let mut s = lo as u32;
                for nb in [0xA0u32, 0x2007, 0x202F] {
                    if nb >= s && nb <= hi as u32 {
                        if nb > s { out.push((char::from_u32(s).unwrap(), char::from_u32(nb - 1).unwrap())); }
                        s = nb + 1;
                    }
                }
                if s <= hi as u32 { out.push((char::from_u32(s).unwrap(), hi)); }
            }
            out.extend([('\t', '\r'), ('\u{1c}', '\u{1f}')]);
            return Ok(out);
        }
        _ => {}
    }
    let mapped = match name {
        "javaLowerCase" => "Lowercase", "javaUpperCase" => "Uppercase", "javaTitleCase" => "Lt",
        "javaAlphabetic" => "Alphabetic", "javaIdeographic" => "Ideographic", "javaLetter" => "L",
        "javaDigit" => "Nd", "javaSpaceChar" => "Z", "javaMirrored" => "Bidi_Mirrored",
        "javaLetterOrDigit" => {
            let mut r = rx_unicode_property("L")?;
            r.extend(rx_unicode_property("Nd")?);
            return Ok(r);
        }
        n if n.starts_with("In") && n.len() > 2 => {
            // Bloques que usan las apps, por nombre sin espacios ni guiones.
            let key: String = n[2..].chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
            let block = match key.as_str() {
                "basiclatin" => ('\0', '\u{7f}'), "latin1supplement" => ('\u{80}', '\u{ff}'),
                "latinextendeda" => ('\u{100}', '\u{17f}'), "latinextendedb" => ('\u{180}', '\u{24f}'),
                "combiningdiacriticalmarks" => ('\u{300}', '\u{36f}'), "greek" | "greekandcoptic" => ('\u{370}', '\u{3ff}'),
                "cyrillic" => ('\u{400}', '\u{4ff}'), "hebrew" => ('\u{590}', '\u{5ff}'), "arabic" => ('\u{600}', '\u{6ff}'),
                "thai" => ('\u{e00}', '\u{e7f}'), "generalpunctuation" => ('\u{2000}', '\u{206f}'),
                "hiragana" => ('\u{3040}', '\u{309f}'), "katakana" => ('\u{30a0}', '\u{30ff}'),
                "cjkunifiedideographs" => ('\u{4e00}', '\u{9fff}'), "hangulsyllables" => ('\u{ac00}', '\u{d7af}'),
                _ => return Err(format!("Unicode block not supported: {{{n}}}")),
            };
            return Ok(vec![block]);
        }
        n => n.strip_prefix("Is").filter(|s| !s.is_empty()).unwrap_or(n),
    };
    let pat = format!("\\p{{{mapped}}}");
    let hir = regex_syntax::ParserBuilder::new()
        .unicode(true)
        .build()
        .parse(&pat)
        .map_err(|_| format!("Unknown character property name {{{name}}}"))?;
    match hir.kind() {
        regex_syntax::hir::HirKind::Class(regex_syntax::hir::Class::Unicode(c)) => {
            Ok(c.ranges().iter().map(|r| (r.start(), r.end())).collect())
        }
        _ => Err(format!("Unknown character property name {{{name}}}")),
    }
}

enum RxNode {
    Empty,
    Char(char, bool),
    Any(bool),
    Class(RxClass),
    Assert(RxAssert),
    Concat(Vec<RxNode>),
    Alt(Vec<RxNode>),
    /// Capturing group n (1-based).
    Group(usize, Box<RxNode>),
    /// Lookaround: (?=X) (?!X) (?<=X) (?<!X).
    Look { behind: bool, negate: bool, node: Box<RxNode> },
    Repeat {
        node: Box<RxNode>,
        min: u32,
        max: Option<u32>,
        greedy: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RxInst {
    Char(char, bool),
    Any(bool),
    Class(RxClass),
    Split(usize, usize),
    Jmp(usize),
    Assert(RxAssert),
    /// Record the current position in capture slot n (2g = start,
    /// 2g+1 = end of group g).
    Save(usize),
    /// Zero-width lookaround with its own program; `max` bounds a
    /// lookbehind's length (Java requires an obvious maximum).
    Look { behind: bool, negate: bool, max: usize, prog: std::sync::Arc<Vec<RxInst>> },
    Match,
}

#[derive(Clone, Copy)]
struct RxFlags {
    i: bool,
    s: bool,
    m: bool,
}

struct RxParser {
    chars: Vec<char>,
    pos: usize,
    flags: RxFlags,
    groups: usize,
    group_names: Vec<(String, usize)>,
}

fn rx_digit_ranges() -> Vec<(char, char)> {
    vec![('0', '9')]
}

fn rx_space_ranges() -> Vec<(char, char)> {
    vec![
        (' ', ' '),
        ('\t', '\t'),
        ('\n', '\n'),
        ('\u{b}', '\u{b}'),
        ('\u{c}', '\u{c}'),
        ('\r', '\r'),
    ]
}

fn rx_word_ranges() -> Vec<(char, char)> {
    vec![('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')]
}

fn rx_posix_ranges(name: &str) -> Option<Vec<(char, char)>> {
    Some(match name {
        "alpha" => vec![('A', 'Z'), ('a', 'z')],
        "digit" => rx_digit_ranges(),
        "alnum" => vec![('0', '9'), ('A', 'Z'), ('a', 'z')],
        "space" => rx_space_ranges(),
        "upper" => vec![('A', 'Z')],
        "lower" => vec![('a', 'z')],
        "xdigit" => vec![('0', '9'), ('A', 'F'), ('a', 'f')],
        "punct" => vec![('!', '/'), (':', '@'), ('[', '`'), ('{', '~')],
        "cntrl" => vec![('\0', '\u{1f}'), ('\u{7f}', '\u{7f}')],
        "graph" => vec![('!', '~')],
        "print" => vec![(' ', '~')],
        _ => return None,
    })
}

impl RxParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek2(&self) -> Option<char> {
        self.chars.get(self.pos + 1).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn parse_hex(&mut self, n: usize) -> Result<char, String> {
        let mut v: u32 = 0;
        for _ in 0..n {
            let c = self.bump().ok_or_else(|| "Truncated hex escape".to_string())?;
            let d = c
                .to_digit(16)
                .ok_or_else(|| format!("Invalid hex digit \\{c}"))?;
            v = v * 16 + d;
        }
        char::from_u32(v).ok_or_else(|| "Invalid unicode codepoint".to_string())
    }

    /// After `\x`: `hh` or Java's `{h...h}` (any code point).
    fn parse_hex_x(&mut self) -> Result<char, String> {
        if !self.eat('{') {
            return self.parse_hex(2);
        }
        let mut v: u32 = 0;
        let mut digits = 0;
        loop {
            let c = self.bump().ok_or_else(|| "Unclosed hexadecimal escape sequence".to_string())?;
            if c == '}' {
                break;
            }
            let d = c.to_digit(16).ok_or_else(|| "Illegal hexadecimal escape sequence".to_string())?;
            v = v.checked_mul(16).and_then(|v| v.checked_add(d))
                .filter(|v| *v <= 0x10FFFF)
                .ok_or_else(|| "Hexadecimal codepoint is too big".to_string())?;
            digits += 1;
        }
        if digits == 0 {
            return Err("Illegal hexadecimal escape sequence".into());
        }
        char::from_u32(v).ok_or_else(|| "Invalid unicode codepoint".to_string())
    }

    fn parse_alt(&mut self) -> Result<RxNode, String> {
        let mut branches = Vec::new();
        loop {
            branches.push(self.parse_concat()?);
            if self.eat('|') {
                continue;
            }
            break;
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap())
        } else {
            Ok(RxNode::Alt(branches))
        }
    }

    fn parse_concat(&mut self) -> Result<RxNode, String> {
        let mut nodes = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let mut atom = self.parse_atom()?;
            if matches!(atom, RxNode::Assert(_) | RxNode::Look { .. }) {
                if matches!(self.peek(), Some('*' | '+' | '?')) {
                    return Err("Dangling meta character (repetition over assertion)".into());
                }
            } else if let Some(q) = self.peek() {
                let mut quant: Option<(u32, Option<u32>)> = None;
                match q {
                    '*' => {
                        self.bump();
                        quant = Some((0, None));
                    }
                    '+' => {
                        self.bump();
                        quant = Some((1, None));
                    }
                    '?' => {
                        self.bump();
                        quant = Some((0, Some(1)));
                    }
                    '{' => {
                        if let Some((mn, mx)) = self.try_brace_quantifier()? {
                            quant = Some((mn, mx));
                        }
                    }
                    _ => {}
                }
                if let Some((min, max)) = quant {
                    if min > 10_000 || max.is_some_and(|m| m > 10_000) {
                        return Err("Repetition too large".into());
                    }
                    let mut greedy = true;
                    if self.peek() == Some('?') {
                        self.bump();
                        greedy = false;
                    } else if self.peek() == Some('+') {
                        self.bump();
                    }
                    atom = RxNode::Repeat {
                        node: Box::new(atom),
                        min,
                        max,
                        greedy,
                    };
                }
            }
            nodes.push(atom);
        }
        Ok(match nodes.len() {
            0 => RxNode::Empty,
            1 => nodes.pop().unwrap(),
            _ => RxNode::Concat(nodes),
        })
    }

    fn try_brace_quantifier(&mut self) -> Result<Option<(u32, Option<u32>)>, String> {
        let save = self.pos;
        self.bump();
        let mut min_s = String::new();
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            min_s.push(self.bump().unwrap());
        }
        if min_s.is_empty() {
            self.pos = save;
            return Ok(None);
        }
        let min: u32 = min_s.parse().map_err(|_| "Bad repetition".to_string())?;
        if self.eat('}') {
            return Ok(Some((min, Some(min))));
        }
        if !self.eat(',') {
            self.pos = save;
            return Ok(None);
        }
        let mut max_s = String::new();
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            max_s.push(self.bump().unwrap());
        }
        if !self.eat('}') {
            self.pos = save;
            return Ok(None);
        }
        let max = if max_s.is_empty() {
            None
        } else {
            Some(max_s.parse().map_err(|_| "Bad repetition".to_string())?)
        };
        if let Some(mx) = max {
            if mx < min {
                return Err("Illegal repetition range".into());
            }
        }
        Ok(Some((min, max)))
    }

    fn apply_flags(&mut self, spec: &[char]) {
        let mut neg = false;
        for &c in spec {
            match c {
                '-' => neg = true,
                'i' => self.flags.i = !neg,
                's' => self.flags.s = !neg,
                'm' => self.flags.m = !neg,
                _ => {}
            }
        }
    }

    fn expect_group_close(&mut self) -> Result<(), String> {
        if self.eat(')') {
            Ok(())
        } else {
            Err("Unclosed group".into())
        }
    }

    fn parse_atom(&mut self) -> Result<RxNode, String> {
        let c = self.bump().ok_or_else(|| "Unexpected end of pattern".to_string())?;
        match c {
            '(' => {
                if self.eat('?') {
                    match self.peek() {
                        Some(':') => {
                            self.bump();
                            let saved = self.flags;
                            let node = self.parse_alt()?;
                            self.expect_group_close()?;
                            self.flags = saved;
                            return Ok(node);
                        }
                        Some('=') | Some('!') => {
                            let negate = self.bump() == Some('!');
                            let saved = self.flags;
                            let node = self.parse_alt()?;
                            self.expect_group_close()?;
                            self.flags = saved;
                            return Ok(RxNode::Look { behind: false, negate, node: Box::new(node) });
                        }
                        Some('<') if matches!(self.peek2(), Some('=') | Some('!')) => {
                            self.bump();
                            let negate = self.bump() == Some('!');
                            let saved = self.flags;
                            let node = self.parse_alt()?;
                            self.expect_group_close()?;
                            self.flags = saved;
                            return Ok(RxNode::Look { behind: true, negate, node: Box::new(node) });
                        }
                        Some('<') => {
                            // Java named group (?<name>X): a numbered
                            // capturing group as well.
                            self.bump();
                            let mut name = String::new();
                            loop {
                                match self.bump() {
                                    Some('>') => break,
                                    Some(ch) if ch.is_ascii_alphanumeric() => name.push(ch),
                                    _ => return Err("named capturing group is missing trailing '>'".into()),
                                }
                            }
                            if name.is_empty() || !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
                                return Err("capturing group name does not start with a Latin letter".into());
                            }
                            self.groups += 1;
                            let idx = self.groups;
                            self.group_names.push((name, idx));
                            let node = self.parse_alt()?;
                            self.expect_group_close()?;
                            return Ok(RxNode::Group(idx, Box::new(node)));
                        }
                        Some('P') => {
                            self.bump();
                            if !self.eat('<') {
                                return Err("Malformed named group".into());
                            }
                            while let Some(ch) = self.bump() {
                                if ch == '>' {
                                    break;
                                }
                            }
                            self.groups += 1;
                            let idx = self.groups;
                            let node = self.parse_alt()?;
                            self.expect_group_close()?;
                            return Ok(RxNode::Group(idx, Box::new(node)));
                        }
                        _ => {
                            let mut spec = Vec::new();
                            while let Some(ch) = self.peek() {
                                if ch == ':' || ch == ')' {
                                    break;
                                }
                                if !ch.is_ascii_alphabetic() && ch != '-' {
                                    return Err("Malformed group".into());
                                }
                                spec.push(ch);
                                self.bump();
                            }
                            if self.eat(':') {
                                let saved = self.flags;
                                self.apply_flags(&spec);
                                let node = self.parse_alt()?;
                                self.expect_group_close()?;
                                self.flags = saved;
                                return Ok(node);
                            }
                            if self.eat(')') {
                                self.apply_flags(&spec);
                                return Ok(RxNode::Empty);
                            }
                            return Err("Malformed group".into());
                        }
                    }
                }
                self.groups += 1;
                let idx = self.groups;
                let node = self.parse_alt()?;
                self.expect_group_close()?;
                Ok(RxNode::Group(idx, Box::new(node)))
            }
            '[' => self.parse_class(),
            '.' => Ok(RxNode::Any(self.flags.s)),
            '^' if self.flags.m => Ok(RxNode::Assert(RxAssert::StartLine)),
            '$' if self.flags.m => Ok(RxNode::Assert(RxAssert::EndLine)),
            '^' => Ok(RxNode::Assert(RxAssert::StartText)),
            '$' => Ok(RxNode::Assert(RxAssert::EndTextOrFinalNl)),
            '*' | '+' | '?' => Err(format!("Dangling meta character '{c}'")),
            ')' => Err("Unmatched closing ')'".into()),
            '\\' => self.parse_escape(false),
            other => Ok(RxNode::Char(other, self.flags.i)),
        }
    }

    fn class_escape_char(&mut self) -> Result<char, String> {
        let c = self.bump().ok_or_else(|| "Trailing backslash".to_string())?;
        Ok(match c {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'f' => '\u{c}',
            'v' => '\u{b}',
            'a' => '\u{7}',
            'b' => '\u{8}',
            'x' => self.parse_hex_x()?,
            'u' => self.parse_hex(4)?,
            '0' => {
                let mut v: u32 = 0;
                while matches!(self.peek(), Some(d) if ('0'..='7').contains(&d)) {
                    v = v * 8 + self.bump().unwrap().to_digit(8).unwrap();
                }
                char::from_u32(v).unwrap_or('\0')
            }
            _ if c.is_ascii_alphabetic() => {
                return Err(format!("Invalid escape in class \\{c}"));
            }
            other => other,
        })
    }

    fn parse_class(&mut self) -> Result<RxNode, String> {
        let negated = self.eat('^');
        Ok(RxNode::Class(self.parse_class_body(negated, true)?))
    }

    /// Class contents up to and including the closing ']'.
    fn parse_class_body(&mut self, negated: bool, first_literal: bool) -> Result<RxClass, String> {
        let mut ranges = Vec::new();
        let mut negated_sets = Vec::new();
        let mut nested = Vec::new();
        let mut intersect = Vec::new();
        let mut first = first_literal;
        loop {
            let c = self.bump().ok_or_else(|| "Unclosed character class".to_string())?;
            if c == ']' && !first {
                break;
            }
            first = false;
            // [A&&B]: intersect what came before with the rest.
            if c == '&' && self.peek() == Some('&') {
                self.bump();
                intersect.push(self.parse_class_body(false, false)?);
                break;
            }
            // Nested class [a[b-c]] (union); '[:' is POSIX below.
            if c == '[' && self.peek() != Some(':') {
                let neg = self.eat('^');
                nested.push(self.parse_class_body(neg, true)?);
                continue;
            }
            if c == '\\' && matches!(self.peek(), Some('p') | Some('P')) {
                let neg = self.bump() == Some('P');
                let r = rx_normalize(self.parse_property()?);
                if neg { negated_sets.push(r); } else { ranges.extend(r); }
                continue;
            }
            if c == '[' && self.peek() == Some(':') {
                self.bump();
                let mut name = String::new();
                let mut closed = false;
                while let Some(ch) = self.bump() {
                    if ch == ':' {
                        if self.eat(']') {
                            closed = true;
                        }
                        break;
                    }
                    name.push(ch);
                }
                if !closed {
                    return Err("Unclosed POSIX character class".into());
                }
                let neg_posix = name.starts_with('^');
                let key = if neg_posix { &name[1..] } else { &name[..] };
                let pr = rx_posix_ranges(key).ok_or_else(|| "Unknown POSIX class".to_string())?;
                if neg_posix {
                    negated_sets.push(pr);
                } else {
                    ranges.extend(pr);
                }
                continue;
            }
            let lo: char = if c == '\\' {
                match self.peek() {
                    Some('d') => {
                        self.bump();
                        ranges.extend(rx_digit_ranges());
                        continue;
                    }
                    Some('D') => {
                        self.bump();
                        negated_sets.push(rx_digit_ranges());
                        continue;
                    }
                    Some('s') => {
                        self.bump();
                        ranges.extend(rx_space_ranges());
                        continue;
                    }
                    Some('S') => {
                        self.bump();
                        negated_sets.push(rx_space_ranges());
                        continue;
                    }
                    Some('w') => {
                        self.bump();
                        ranges.extend(rx_word_ranges());
                        continue;
                    }
                    Some('W') => {
                        self.bump();
                        negated_sets.push(rx_word_ranges());
                        continue;
                    }
                    _ => self.class_escape_char()?,
                }
            } else {
                c
            };
            if self.peek() == Some('-') && !matches!(self.peek2(), None | Some(']')) {
                self.bump();
                let hi = if self.peek() == Some('\\') {
                    self.bump();
                    self.class_escape_char()?
                } else {
                    self.bump().ok_or_else(|| "Unclosed character class".to_string())?
                };
                if hi < lo {
                    return Err("Illegal character range".into());
                }
                ranges.push((lo, hi));
            } else {
                ranges.push((lo, lo));
            }
        }
        Ok(RxClass {
            ranges: rx_normalize(ranges),
            negated_sets: negated_sets.into_iter().map(rx_normalize).collect(),
            negated,
            ci: self.flags.i,
            nested,
            intersect,
        })
    }

    /// After `\p` / `\P`: `{Name}` or a one-letter category (`\pL`).
    fn parse_property(&mut self) -> Result<Vec<(char, char)>, String> {
        let name = if self.eat('{') {
            let mut n = String::new();
            loop {
                match self.bump() {
                    Some('}') => break,
                    Some(ch) => n.push(ch),
                    None => return Err("Unclosed character family".into()),
                }
            }
            n
        } else {
            self.bump().ok_or_else(|| "Illegal character family".to_string())?.to_string()
        };
        rx_unicode_property(&name)
    }

    fn parse_escape(&mut self, _in_class: bool) -> Result<RxNode, String> {
        let c = self.bump().ok_or_else(|| "Trailing backslash".to_string())?;
        let ci = self.flags.i;
        let class_node = |ranges: Vec<(char, char)>, negated: bool| RxNode::Class(RxClass::simple(ranges, negated, ci));
        Ok(match c {
            'd' => class_node(rx_digit_ranges(), false),
            'D' => class_node(rx_digit_ranges(), true),
            's' => class_node(rx_space_ranges(), false),
            'S' => class_node(rx_space_ranges(), true),
            'w' => class_node(rx_word_ranges(), false),
            'W' => class_node(rx_word_ranges(), true),
            'b' => RxNode::Assert(RxAssert::WordBoundary),
            'B' => RxNode::Assert(RxAssert::NotWordBoundary),
            'A' => RxNode::Assert(RxAssert::StartText),
            'z' => RxNode::Assert(RxAssert::EndText),
            'Z' => RxNode::Assert(RxAssert::EndTextOrFinalNl),
            'G' => RxNode::Assert(RxAssert::StartText),
            'n' => RxNode::Char('\n', self.flags.i),
            'r' => RxNode::Char('\r', self.flags.i),
            't' => RxNode::Char('\t', self.flags.i),
            'f' => RxNode::Char('\u{c}', self.flags.i),
            'v' => RxNode::Char('\u{b}', self.flags.i),
            'a' => RxNode::Char('\u{7}', self.flags.i),
            'e' => RxNode::Char('\u{1b}', self.flags.i),
            'x' => RxNode::Char(self.parse_hex_x()?, self.flags.i),
            'u' => RxNode::Char(self.parse_hex(4)?, self.flags.i),
            'Q' => {
                let mut lit = Vec::new();
                while let Some(ch) = self.bump() {
                    if ch == '\\' && self.peek() == Some('E') {
                        self.bump();
                        break;
                    }
                    lit.push(RxNode::Char(ch, self.flags.i));
                }
                RxNode::Concat(lit)
            }
            'p' | 'P' => {
                let r = self.parse_property()?;
                class_node(r, c == 'P')
            }
            '1'..='9' => return Err("Backreference not supported".into()),
            '0' => {
                let mut v: u32 = 0;
                while matches!(self.peek(), Some(d) if ('0'..='7').contains(&d)) {
                    v = v * 8 + self.bump().unwrap().to_digit(8).unwrap();
                }
                RxNode::Char(char::from_u32(v).unwrap_or('\0'), self.flags.i)
            }
            _ if c.is_ascii_alphanumeric() => {
                return Err(format!("Invalid escape \\{c}"));
            }
            other => RxNode::Char(other, self.flags.i),
        })
    }
}

fn rx_emit(node: &RxNode, prog: &mut Vec<RxInst>) -> Result<(), String> {
    if prog.len() > 100_000 {
        return Err("Compiled pattern too large".into());
    }
    match node {
        RxNode::Empty => Ok(()),
        RxNode::Char(c, ci) => {
            prog.push(RxInst::Char(*c, *ci));
            Ok(())
        }
        RxNode::Any(dotall) => {
            prog.push(RxInst::Any(*dotall));
            Ok(())
        }
        RxNode::Class(cls) => {
            prog.push(RxInst::Class(cls.clone()));
            Ok(())
        }
        RxNode::Assert(a) => {
            prog.push(RxInst::Assert(*a));
            Ok(())
        }
        RxNode::Concat(nodes) => {
            for n in nodes {
                rx_emit(n, prog)?;
            }
            Ok(())
        }
        RxNode::Group(idx, inner) => {
            prog.push(RxInst::Save(2 * idx));
            rx_emit(inner, prog)?;
            prog.push(RxInst::Save(2 * idx + 1));
            Ok(())
        }
        RxNode::Look { behind, negate, node } => {
            let max = if *behind {
                rx_max_len(node).ok_or_else(|| "Look-behind group does not have an obvious maximum length".to_string())?
            } else {
                0
            };
            let mut sub = Vec::new();
            rx_emit(node, &mut sub)?;
            sub.push(RxInst::Match);
            prog.push(RxInst::Look { behind: *behind, negate: *negate, max, prog: std::sync::Arc::new(sub) });
            Ok(())
        }
        RxNode::Alt(branches) => {
            let mut jumps = Vec::new();
            for (i, branch) in branches.iter().enumerate() {
                if i + 1 < branches.len() {
                    let split_pos = prog.len();
                    prog.push(RxInst::Split(0, 0));
                    rx_emit(branch, prog)?;
                    let jmp_pos = prog.len();
                    prog.push(RxInst::Jmp(0));
                    jumps.push(jmp_pos);
                    let next_start = prog.len();
                    prog[split_pos] = RxInst::Split(split_pos + 1, next_start);
                } else {
                    rx_emit(branch, prog)?;
                }
            }
            let end = prog.len();
            for j in jumps {
                prog[j] = RxInst::Jmp(end);
            }
            Ok(())
        }
        RxNode::Repeat {
            node,
            min,
            max,
            greedy,
        } => {
            for _ in 0..*min {
                rx_emit(node, prog)?;
            }
            match max {
                None => {
                    let split_pos = prog.len();
                    prog.push(RxInst::Split(0, 0));
                    let body_start = prog.len();
                    rx_emit(node, prog)?;
                    prog.push(RxInst::Jmp(split_pos));
                    let next = prog.len();
                    prog[split_pos] = if *greedy {
                        RxInst::Split(body_start, next)
                    } else {
                        RxInst::Split(next, body_start)
                    };
                }
                Some(mx) => {
                    for _ in *min..*mx {
                        let split_pos = prog.len();
                        prog.push(RxInst::Split(0, 0));
                        let body_start = prog.len();
                        rx_emit(node, prog)?;
                        let next = prog.len();
                        prog[split_pos] = if *greedy {
                            RxInst::Split(body_start, next)
                        } else {
                            RxInst::Split(next, body_start)
                        };
                    }
                }
            }
            Ok(())
        }
    }
}

/// Longest text a node can match (None = unbounded).
fn rx_max_len(node: &RxNode) -> Option<usize> {
    match node {
        RxNode::Empty | RxNode::Assert(_) | RxNode::Look { .. } => Some(0),
        RxNode::Char(..) | RxNode::Any(_) | RxNode::Class(_) => Some(1),
        RxNode::Concat(v) => v.iter().try_fold(0usize, |a, n| rx_max_len(n).map(|m| a + m)),
        RxNode::Alt(v) => v.iter().try_fold(0usize, |a, n| rx_max_len(n).map(|m| a.max(m))),
        RxNode::Group(_, n) => rx_max_len(n),
        RxNode::Repeat { node, max, .. } => {
            let m = (*max)? as usize;
            rx_max_len(node).map(|l| l * m)
        }
    }
}

/// Does the lookaround at `pos` hold?
fn rx_look_holds(behind: bool, negate: bool, max: usize, sub: &[RxInst], text: &[char], pos: usize) -> bool {
    let found = if behind {
        let lo = pos.saturating_sub(max);
        (lo..=pos).rev().any(|s| rx_match_between(sub, text, s, pos))
    } else {
        rx_anchored(sub, text, pos).is_some()
    };
    found != negate
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RxProg {
    pub prog: Vec<RxInst>,
    /// Number of capturing groups.
    pub groups: usize,
    /// Java named groups `(?<name>X)` -> group number.
    pub group_names: Vec<(String, usize)>,
}

impl RxProg {
    fn compile(pattern: &str) -> Result<RxProg, String> {
        Self::compile_flags(pattern, 0)
    }

    /// `Pattern.compile(regex, flags)`: CASE_INSENSITIVE, MULTILINE, DOTALL
    /// and LITERAL.
    fn compile_flags(pattern: &str, flags: i32) -> Result<RxProg, String> {
        let chars = if flags & 0x10 != 0 {
            format!("\\Q{}\\E", pattern.replace("\\E", "\\E\\\\E\\Q")).chars().collect()
        } else {
            pattern.chars().collect()
        };
        let mut parser = RxParser {
            chars,
            pos: 0,
            flags: RxFlags { i: flags & 0x02 != 0, s: flags & 0x20 != 0, m: flags & 0x08 != 0 },
            groups: 0,
            group_names: Vec::new(),
        };
        let node = parser.parse_alt()?;
        if parser.pos != parser.chars.len() {
            return Err("Unmatched closing ')'".into());
        }
        let mut prog = Vec::new();
        rx_emit(&node, &mut prog)?;
        prog.push(RxInst::Match);
        Ok(RxProg { prog, groups: parser.groups, group_names: parser.group_names })
    }
}

fn rx_is_newline(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn rx_is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn rx_assert_holds(kind: RxAssert, pos: usize, text: &[char]) -> bool {
    match kind {
        RxAssert::StartText => pos == 0,
        // As in Java, `^` does not match after a terminator that ends the input.
        RxAssert::StartLine => {
            pos == 0
                || (pos < text.len()
                    && rx_is_newline(text[pos - 1])
                    && !(text[pos - 1] == '\r' && text[pos] == '\n'))
        }
        RxAssert::EndLine => {
            pos == text.len()
                || (rx_is_newline(text[pos]) && !(pos > 0 && text[pos - 1] == '\r' && text[pos] == '\n'))
        }
        RxAssert::EndText => pos == text.len(),
        RxAssert::EndTextOrFinalNl => {
            pos == text.len()
                || (pos + 1 == text.len() && text[pos] == '\n')
                || (pos + 2 == text.len() && text[pos] == '\r' && text[pos + 1] == '\n')
        }
        RxAssert::WordBoundary | RxAssert::NotWordBoundary => {
            let before = pos > 0 && rx_is_word(text[pos - 1]);
            let after = pos < text.len() && rx_is_word(text[pos]);
            let b = before != after;
            if kind == RxAssert::WordBoundary { b } else { !b }
        }
    }
}

fn rx_add(
    list: &mut Vec<usize>,
    visited: &mut [u32],
    gen: u32,
    prog: &[RxInst],
    pc: usize,
    text: &[char],
    pos: usize,
) {
    if pc >= prog.len() || visited[pc] == gen {
        return;
    }
    visited[pc] = gen;
    match prog[pc] {
        RxInst::Jmp(x) => rx_add(list, visited, gen, prog, x, text, pos),
        RxInst::Save(_) => rx_add(list, visited, gen, prog, pc + 1, text, pos),
        RxInst::Look { behind, negate, max, prog: ref sub } => {
            if rx_look_holds(behind, negate, max, sub, text, pos) {
                rx_add(list, visited, gen, prog, pc + 1, text, pos);
            }
        }
        RxInst::Split(a, b) => {
            rx_add(list, visited, gen, prog, a, text, pos);
            rx_add(list, visited, gen, prog, b, text, pos);
        }
        RxInst::Assert(kind) => {
            if rx_assert_holds(kind, pos, text) {
                rx_add(list, visited, gen, prog, pc + 1, text, pos);
            }
        }
        _ => list.push(pc),
    }
}

fn rx_char_eq(a: char, b: char, ci: bool) -> bool {
    a == b || (ci && a.to_lowercase().eq(b.to_lowercase()))
}

fn rx_anchored(prog: &[RxInst], text: &[char], start: usize) -> Option<usize> {
    let mut visited = vec![0u32; prog.len()];
    let mut gen = 1u32;
    let mut clist: Vec<usize> = Vec::new();
    rx_add(&mut clist, &mut visited, gen, prog, 0, text, start);
    let mut matched: Option<usize> = None;
    let mut pos = start;
    loop {
        if clist.is_empty() {
            break;
        }
        gen += 1;
        let mut nlist: Vec<usize> = Vec::new();
        for &pc in &clist {
            match &prog[pc] {
                RxInst::Match => {
                    matched = Some(pos);
                    break;
                }
                RxInst::Char(c, ci) => {
                    if pos < text.len() && rx_char_eq(text[pos], *c, *ci) {
                        rx_add(&mut nlist, &mut visited, gen, prog, pc + 1, text, pos + 1);
                    }
                }
                RxInst::Any(dotall) => {
                    if pos < text.len()
                        && (*dotall
                            || !matches!(text[pos], '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'))
                    {
                        rx_add(&mut nlist, &mut visited, gen, prog, pc + 1, text, pos + 1);
                    }
                }
                RxInst::Class(cls) if pos < text.len() && cls.contains(text[pos]) => {
                    rx_add(&mut nlist, &mut visited, gen, prog, pc + 1, text, pos + 1);
                }
                _ => {}
            }
        }
        if pos >= text.len() {
            break;
        }
        clist = nlist;
        pos += 1;
    }
    matched
}

/// Pike VM like `rx_anchored` (same thread priority and match cut, so
/// it picks the same match) but each thread carries its capture slots.
/// Returns the slots of the match starting at `start`: slot 2g/2g+1 are
/// the start/end of group g (group 0 = whole match).
fn rx_captures(prog: &[RxInst], groups: usize, text: &[char], start: usize) -> Option<Vec<Option<usize>>> {
    type Caps = Vec<Option<usize>>;
    #[allow(clippy::too_many_arguments)]
    fn add(list: &mut Vec<(usize, Caps)>, visited: &mut [u32], gen: u32, prog: &[RxInst], pc: usize, text: &[char], pos: usize, caps: Caps) {
        if pc >= prog.len() || visited[pc] == gen {
            return;
        }
        visited[pc] = gen;
        match prog[pc] {
            RxInst::Jmp(x) => add(list, visited, gen, prog, x, text, pos, caps),
            RxInst::Split(a, b) => {
                add(list, visited, gen, prog, a, text, pos, caps.clone());
                add(list, visited, gen, prog, b, text, pos, caps);
            }
            RxInst::Assert(kind) => {
                if rx_assert_holds(kind, pos, text) {
                    add(list, visited, gen, prog, pc + 1, text, pos, caps);
                }
            }
            RxInst::Save(n) => {
                let mut caps = caps;
                if n < caps.len() {
                    caps[n] = Some(pos);
                }
                add(list, visited, gen, prog, pc + 1, text, pos, caps);
            }
            RxInst::Look { behind, negate, max, prog: ref sub } => {
                if rx_look_holds(behind, negate, max, sub, text, pos) {
                    add(list, visited, gen, prog, pc + 1, text, pos, caps);
                }
            }
            _ => list.push((pc, caps)),
        }
    }
    let nslots = 2 * (groups + 1);
    let mut visited = vec![0u32; prog.len()];
    let mut gen = 1u32;
    let mut clist = Vec::new();
    let mut init: Caps = vec![None; nslots];
    init[0] = Some(start);
    add(&mut clist, &mut visited, gen, prog, 0, text, start, init);
    let mut matched: Option<Caps> = None;
    let mut pos = start;
    while !clist.is_empty() {
        gen += 1;
        let mut nlist = Vec::new();
        for (pc, caps) in clist {
            let step = match &prog[pc] {
                RxInst::Match => {
                    let mut c = caps;
                    c[1] = Some(pos);
                    matched = Some(c);
                    break;
                }
                RxInst::Char(c, ci) => pos < text.len() && rx_char_eq(text[pos], *c, *ci),
                RxInst::Any(dotall) => {
                    pos < text.len()
                        && (*dotall || !matches!(text[pos], '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'))
                }
                RxInst::Class(cls) => pos < text.len() && cls.contains(text[pos]),
                _ => false,
            };
            if step {
                add(&mut nlist, &mut visited, gen, prog, pc + 1, text, pos + 1, caps);
            }
        }
        if pos >= text.len() {
            break;
        }
        clist = nlist;
        pos += 1;
    }
    matched
}

fn rx_find_from(text: &[char], prog: &[RxInst], from: usize) -> Option<(usize, usize)> {
    let mut s = from;
    while s <= text.len() {
        if let Some(e) = rx_anchored(prog, text, s) {
            return Some((s, e));
        }
        s += 1;
    }
    None
}

enum RxReplaceErr {
    NoGroup(usize),
    IllegalArgument(String),
}

/// Expand a replacement against the match that starts at `start`, as
/// `Matcher.appendReplacement` does: `\\x` is a literal `x`, `$n` takes as
/// many digits as still name an existing group, `${name}` a named one, and
/// a group that took no part in the match contributes nothing.
fn rx_expand_repl(
    out: &mut String,
    repl: &str,
    prog: &RxProg,
    text: &[char],
    start: usize,
    end: usize,
) -> Result<(), RxReplaceErr> {
    let bad = |m: &str| RxReplaceErr::IllegalArgument(m.to_string());
    let r: Vec<char> = repl.chars().collect();
    let mut caps: Option<Vec<Option<usize>>> = None;
    let mut i = 0;
    while i < r.len() {
        let c = r[i];
        i += 1;
        if c == '\\' {
            out.push(*r.get(i).ok_or_else(|| bad("character to be escaped is missing"))?);
            i += 1;
            continue;
        }
        if c != '$' {
            out.push(c);
            continue;
        }
        let group = match r.get(i) {
            None => return Err(bad("Illegal group reference: group index is missing")),
            Some('{') => {
                let close = r[i..]
                    .iter()
                    .position(|c| *c == '}')
                    .ok_or_else(|| bad("named capturing group is missing trailing '}'"))?;
                let name: String = r[i + 1..i + close].iter().collect();
                i += close + 1;
                prog.group_names
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, g)| *g)
                    .ok_or_else(|| bad(&format!("No group with name {{{name}}}")))?
            }
            Some(d) if d.is_ascii_digit() => {
                let mut g = d.to_digit(10).unwrap() as usize;
                i += 1;
                if g > prog.groups {
                    return Err(RxReplaceErr::NoGroup(g));
                }
                while let Some(d) = r.get(i).and_then(|c| c.to_digit(10)) {
                    let wider = g * 10 + d as usize;
                    if wider > prog.groups {
                        break;
                    }
                    g = wider;
                    i += 1;
                }
                g
            }
            Some(_) => return Err(bad("Illegal group reference")),
        };
        if group == 0 {
            out.extend(text[start..end].iter());
            continue;
        }
        let caps = caps
            .get_or_insert_with(|| rx_captures(&prog.prog, prog.groups, text, start).unwrap_or_default());
        if let (Some(Some(a)), Some(Some(b))) = (caps.get(2 * group), caps.get(2 * group + 1)) {
            if a <= b {
                out.extend(text[*a..*b].iter());
            }
        }
    }
    Ok(())
}

/// `replaceAll`, or `replaceFirst` when `first_only`.
fn rx_replace(
    text: &[char],
    prog: &RxProg,
    repl: &str,
    first_only: bool,
) -> Result<String, RxReplaceErr> {
    let mut out = String::new();
    let mut last = 0usize;
    let mut search = 0usize;
    while search <= text.len() {
        let Some((s, e)) = rx_find_from(text, &prog.prog, search) else {
            break;
        };
        out.extend(text[last..s].iter());
        rx_expand_repl(&mut out, repl, prog, text, s, e)?;
        last = e;
        if first_only {
            break;
        }
        search = if e == s { s + 1 } else { e };
    }
    out.extend(text[last..].iter());
    Ok(out)
}

/// True when some NFA path consumes the entire input (subset
/// simulation without the greedy match cut used by `rx_anchored`).
fn rx_matches_full(text: &[char], prog: &[RxInst]) -> bool {
    rx_match_between(prog, text, 0, text.len())
}

/// Some NFA path consumes exactly text[start..end] (assertions and
/// lookarounds still see the whole text).
fn rx_match_between(prog: &[RxInst], text: &[char], start: usize, end: usize) -> bool {
    let mut visited = vec![0u32; prog.len()];
    let mut gen = 1u32;
    let mut clist: Vec<usize> = Vec::new();
    rx_add(&mut clist, &mut visited, gen, prog, 0, text, start);
    let mut pos = start;
    loop {
        if pos == end {
            return clist.iter().any(|&pc| matches!(prog[pc], RxInst::Match));
        }
        if clist.is_empty() {
            return false;
        }
        gen += 1;
        let mut nlist: Vec<usize> = Vec::new();
        for &pc in &clist {
            match &prog[pc] {
                RxInst::Char(c, ci) => {
                    if rx_char_eq(text[pos], *c, *ci) {
                        rx_add(&mut nlist, &mut visited, gen, prog, pc + 1, text, pos + 1);
                    }
                }
                RxInst::Any(dotall) => {
                    if *dotall
                        || !matches!(text[pos], '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
                    {
                        rx_add(&mut nlist, &mut visited, gen, prog, pc + 1, text, pos + 1);
                    }
                }
                RxInst::Class(cls) if cls.contains(text[pos]) => {
                    rx_add(&mut nlist, &mut visited, gen, prog, pc + 1, text, pos + 1);
                }
                _ => {}
            }
        }
        clist = nlist;
        pos += 1;
    }
}

fn rx_split(text: &[char], prog: &RxProg, limit: i32) -> Vec<String> {
    if limit == 1 {
        return vec![text.iter().collect()];
    }
    let mut pieces: Vec<String> = Vec::new();
    let mut last = 0usize;
    let mut search = 0usize;
    let mut prev_end: Option<usize> = None;
    let mut matched_any = false;
    while search <= text.len() {
        let Some((s, e)) = rx_find_from(text, &prog.prog, search) else {
            break;
        };
        if s == 0 && e == 0 && last == 0 && pieces.is_empty() && prev_end.is_none() {
            prev_end = Some(0);
            search = 1;
            continue;
        }
        if s == e && prev_end == Some(s) {
            if s >= text.len() {
                break;
            }
            search = s + 1;
            continue;
        }
        if limit > 0 && pieces.len() >= limit as usize - 1 {
            break;
        }
        pieces.push(text[last..s].iter().collect());
        matched_any = true;
        prev_end = Some(e);
        last = e;
        search = e;
    }
    pieces.push(text[last..].iter().collect());
    if limit == 0 && matched_any {
        while matches!(pieces.last(), Some(p) if p.is_empty()) {
            pieces.pop();
        }
    }
    pieces
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

fn adler32_update(adler: u32, data: &[u8]) -> u32 {
    let mut a = adler & 0xFFFF;
    let mut b = (adler >> 16) & 0xFFFF;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// Parse one gzip member (RFC 1952), verifying the CRC32 and ISIZE
/// trailer against the decompressed data. Like Harmony's
/// `GZIPInputStream`, only the first member is consumed.
fn gunzip(data: &[u8]) -> Result<Vec<u8>, VmError> {
    let bad = |msg: &str| VmError::Io(msg.to_string());
    if data.len() < 18 || data[0] != 0x1f || data[1] != 0x8b || data[2] != 8 {
        return Err(bad("Not in GZIP format"));
    }
    let flg = data[3];
    let mut p = 10usize;
    if flg & 0x04 != 0 {
        if p + 2 > data.len() {
            return Err(bad("Not in GZIP format"));
        }
        let xlen = u16::from_le_bytes([data[p], data[p + 1]]) as usize;
        p += 2 + xlen;
    }
    if flg & 0x08 != 0 {
        while p < data.len() && data[p] != 0 {
            p += 1;
        }
        p += 1;
    }
    if flg & 0x10 != 0 {
        while p < data.len() && data[p] != 0 {
            p += 1;
        }
        p += 1;
    }
    if flg & 0x02 != 0 {
        p += 2;
    }
    if p > data.len().saturating_sub(8) {
        return Err(bad("Not in GZIP format"));
    }
    let member = inflate(&data[p..data.len() - 8])?;
    let trailer = &data[data.len() - 8..];
    let crc_want = u32::from_le_bytes(trailer[0..4].try_into().unwrap());
    let isize_want = u32::from_le_bytes(trailer[4..8].try_into().unwrap());
    let crc_got = crc32_update(0xFFFF_FFFF, &member) ^ 0xFFFF_FFFF;
    if crc_got != crc_want {
        return Err(bad("CRC mismatch in GZIP trailer"));
    }
    if member.len() as u32 != isize_want {
        return Err(bad("ISIZE mismatch in GZIP trailer"));
    }
    Ok(member)
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    avail: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader {
            data,
            pos: 0,
            bit: 0,
            avail: 0,
        }
    }

    fn bits(&mut self, n: u32) -> Result<u32, VmError> {
        let mut v = 0u32;
        let mut shift = 0u32;
        while shift < n {
            if self.avail == 0 {
                if self.pos >= self.data.len() {
                    return Err(VmError::Io("invalid deflate stream".into()));
                }
                self.bit = self.data[self.pos] as u32;
                self.pos += 1;
                self.avail = 8;
            }
            let take = (n - shift).min(self.avail);
            let mask = (1u32 << take) - 1;
            v |= (self.bit & mask) << shift;
            self.bit >>= take;
            self.avail -= take;
            shift += take;
        }
        Ok(v)
    }

    fn align_byte(&mut self) {
        self.avail = 0;
    }
}

struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

fn huffman_build(lengths: &[u8]) -> Huffman {
    let mut counts = [0u16; 16];
    for &l in lengths {
        counts[l as usize] += 1;
    }
    counts[0] = 0;
    let mut offs = [0u16; 16];
    for i in 1..16 {
        offs[i] = offs[i - 1] + counts[i - 1];
    }
    let total: usize = lengths.iter().filter(|&&l| l > 0).count();
    let mut symbols = vec![0u16; total];
    for (sym, &l) in lengths.iter().enumerate() {
        if l != 0 {
            symbols[offs[l as usize] as usize] = sym as u16;
            offs[l as usize] += 1;
        }
    }
    Huffman { counts, symbols }
}

fn huffman_decode(r: &mut BitReader, h: &Huffman) -> Result<u16, VmError> {
    let mut code: i32 = 0;
    let mut first: i32 = 0;
    let mut index: i32 = 0;
    for len in 1..16 {
        code |= r.bits(1)? as i32;
        let count = h.counts[len] as i32;
        if code - first < count {
            return Ok(h.symbols[(index + (code - first)) as usize]);
        }
        index += count;
        first = (first + count) << 1;
        code <<= 1;
    }
    Err(VmError::Io("invalid deflate stream".into()))
}

struct BitWriter {
    out: Vec<u8>,
    buf: u32,
    cnt: u32,
}

impl BitWriter {
    fn new() -> Self {
        BitWriter { out: Vec::new(), buf: 0, cnt: 0 }
    }
    fn bits(&mut self, value: u32, len: u32) {
        self.buf |= value << self.cnt;
        self.cnt += len;
        while self.cnt >= 8 {
            self.out.push((self.buf & 0xff) as u8);
            self.buf >>= 8;
            self.cnt -= 8;
        }
    }
    /// Huffman codes are packed starting with their most-significant
    /// bit, so the code bits must be reversed before the LSB-first write.
    fn code(&mut self, code: u32, len: u32) {
        let mut rev: u32 = 0;
        for i in 0..len {
            rev = (rev << 1) | ((code >> i) & 1);
        }
        self.bits(rev, len);
    }
    fn finish(mut self) -> Vec<u8> {
        if self.cnt > 0 {
            self.out.push((self.buf & 0xff) as u8);
        }
        self.out
    }
}

/// RFC 1951 fixed-Huffman compression: one final block (BTYPE=01),
/// greedy LZ77 with a 3-byte hash table over a 32 KiB window.
fn deflate_fixed(data: &[u8]) -> Vec<u8> {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
        115, 131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
        1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u32; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12,
        12, 13, 13,
    ];
    fn litlen_code(sym: u32) -> (u32, u32) {
        match sym {
            0..=143 => (0x30 + sym, 8),
            144..=255 => (0x190 + (sym - 144), 9),
            256..=279 => (sym - 256, 7),
            _ => (0xC0 + (sym - 280), 8),
        }
    }
    fn hash3(data: &[u8], i: usize) -> usize {
        (((data[i] as usize) << 10) ^ ((data[i + 1] as usize) << 5) ^ data[i + 2] as usize) & 32767
    }
    let mut w = BitWriter::new();
    w.bits(1, 1); // BFINAL
    w.bits(1, 2); // BTYPE = fixed Huffman
    let mut table: Vec<i32> = vec![-1; 32768];
    let mut i: usize = 0;
    while i < data.len() {
        let mut best_len: usize = 0;
        let mut best_dist: usize = 0;
        if i + 2 < data.len() {
            let h = hash3(data, i);
            let cand = table[h];
            table[h] = i as i32;
            if cand >= 0 {
                let c = cand as usize;
                let dist = i - c;
                if dist <= 32768 && dist > 0 {
                    let max = (data.len() - i).min(258);
                    let mut l: usize = 0;
                    while l < max && data[c + l] == data[i + l] {
                        l += 1;
                    }
                    if l >= 3 {
                        best_len = l;
                        best_dist = dist;
                    }
                }
            }
        }
        if best_len >= 3 {
            let len = best_len;
            let mut li: usize = 28;
            while (LEN_BASE[li] as usize) > len {
                li -= 1;
            }
            let (code, clen) = litlen_code(257 + li as u32);
            w.code(code, clen);
            if LEN_EXTRA[li] > 0 {
                w.bits((len as u32) - (LEN_BASE[li] as u32), LEN_EXTRA[li]);
            }
            let mut di: usize = 29;
            while (DIST_BASE[di] as usize) > best_dist {
                di -= 1;
            }
            w.code(di as u32, 5);
            if DIST_EXTRA[di] > 0 {
                w.bits((best_dist as u32) - (DIST_BASE[di] as u32), DIST_EXTRA[di]);
            }
            // Index every position covered by the match for later reuse.
            let end = (i + len).min(data.len());
            let mut j = i + 1;
            while j + 2 < end && j + 2 < data.len() {
                let h = hash3(data, j);
                table[h] = j as i32;
                j += 1;
            }
            i += len;
        } else {
            let (code, clen) = litlen_code(data[i] as u32);
            w.code(code, clen);
            i += 1;
        }
    }
    let (code, clen) = litlen_code(256);
    w.code(code, clen);
    w.finish()
}

/// Minimal RFC 1951 inflate (stored, fixed and dynamic Huffman blocks),
/// enough for ZIP entries produced by standard tools.
fn inflate(data: &[u8]) -> Result<Vec<u8>, VmError> {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
        115, 131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
        1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u32; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12,
        12, 13, 13,
    ];
    let invalid = || VmError::Io("invalid deflate stream".into());
    let mut r = BitReader::new(data);
    let mut out: Vec<u8> = Vec::new();
    loop {
        let bfinal = r.bits(1)?;
        let btype = r.bits(2)?;
        match btype {
            0 => {
                r.align_byte();
                let len = r.bits(8)? | (r.bits(8)? << 8);
                let nlen = r.bits(8)? | (r.bits(8)? << 8);
                if len ^ 0xFFFF != nlen {
                    return Err(invalid());
                }
                for _ in 0..len {
                    out.push(r.bits(8)? as u8);
                }
            }
            1 | 2 => {
                let (lit_h, dist_h) = if btype == 1 {
                    let mut lit_len = [0u8; 288];
                    for (i, slot) in lit_len.iter_mut().enumerate() {
                        *slot = match i {
                            0..=143 => 8,
                            144..=255 => 9,
                            256..=279 => 7,
                            _ => 8,
                        };
                    }
                    (huffman_build(&lit_len), huffman_build(&[5u8; 30]))
                } else {
                    let hlit = r.bits(5)? as usize + 257;
                    let hdist = r.bits(5)? as usize + 1;
                    let hclen = r.bits(4)? as usize + 4;
                    const ORDER: [usize; 19] = [
                        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                    ];
                    let mut code_len = [0u8; 19];
                    for i in 0..hclen {
                        code_len[ORDER[i]] = r.bits(3)? as u8;
                    }
                    let code_h = huffman_build(&code_len);
                    let mut lengths = vec![0u8; hlit + hdist];
                    let mut i = 0usize;
                    while i < lengths.len() {
                        let sym = huffman_decode(&mut r, &code_h)?;
                        match sym {
                            0..=15 => {
                                lengths[i] = sym as u8;
                                i += 1;
                            }
                            16 => {
                                if i == 0 {
                                    return Err(invalid());
                                }
                                let prev = lengths[i - 1];
                                let rep = 3 + r.bits(2)? as usize;
                                if i + rep > lengths.len() {
                                    return Err(invalid());
                                }
                                for _ in 0..rep {
                                    lengths[i] = prev;
                                    i += 1;
                                }
                            }
                            17 => {
                                let rep = 3 + r.bits(3)? as usize;
                                if i + rep > lengths.len() {
                                    return Err(invalid());
                                }
                                i += rep;
                            }
                            18 => {
                                let rep = 11 + r.bits(7)? as usize;
                                if i + rep > lengths.len() {
                                    return Err(invalid());
                                }
                                i += rep;
                            }
                            _ => return Err(invalid()),
                        }
                    }
                    (
                        huffman_build(&lengths[..hlit]),
                        huffman_build(&lengths[hlit..]),
                    )
                };
                loop {
                    let sym = huffman_decode(&mut r, &lit_h)?;
                    match sym {
                        0..=255 => out.push(sym as u8),
                        256 => break,
                        257..=285 => {
                            let li = (sym - 257) as usize;
                            let len =
                                LEN_BASE[li] as usize + r.bits(LEN_EXTRA[li])? as usize;
                            let dsym = huffman_decode(&mut r, &dist_h)? as usize;
                            if dsym >= 30 {
                                return Err(invalid());
                            }
                            let dist = DIST_BASE[dsym] as usize
                                + r.bits(DIST_EXTRA[dsym])? as usize;
                            if dist == 0 || dist > out.len() {
                                return Err(invalid());
                            }
                            let start = out.len() - dist;
                            for k in 0..len {
                                let b = out[start + k];
                                out.push(b);
                            }
                        }
                        _ => return Err(invalid()),
                    }
                }
            }
            _ => return Err(invalid()),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok(out)
}

fn u16le(data: &[u8], off: usize) -> Option<u16> {
    data.get(off..off + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32le(data: &[u8], off: usize) -> Option<u32> {
    data.get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Parse a ZIP archive through its End Of Central Directory record,
/// retaining each entry's compressed bytes for lazy decompression.
fn zip_parse(data: &[u8]) -> Result<Vec<ZipRawEntry>, VmError> {
    let invalid = || VmError::Io("invalid zip archive".into());
    if data.len() < 22 {
        return Err(invalid());
    }
    let scan_start = data.len().saturating_sub(22 + 65536);
    let mut eocd: Option<usize> = None;
    let mut i = data.len() - 22;
    loop {
        if u32le(data, i) == Some(0x0605_4B50) {
            eocd = Some(i);
            break;
        }
        if i == scan_start {
            break;
        }
        i -= 1;
    }
    let eocd = eocd.ok_or_else(invalid)?;
    let total = u16le(data, eocd + 10).ok_or_else(invalid)? as usize;
    let mut off = u32le(data, eocd + 16).ok_or_else(invalid)? as usize;
    let mut entries = Vec::new();
    for _ in 0..total {
        if u32le(data, off) != Some(0x0201_4B50) {
            return Err(invalid());
        }
        let method = u16le(data, off + 10).ok_or_else(invalid)?;
        let crc = u32le(data, off + 16).ok_or_else(invalid)?;
        let comp_size = u32le(data, off + 20).ok_or_else(invalid)? as usize;
        let name_len = u16le(data, off + 28).ok_or_else(invalid)? as usize;
        let extra_len = u16le(data, off + 30).ok_or_else(invalid)? as usize;
        let comment_len = u16le(data, off + 32).ok_or_else(invalid)? as usize;
        let local_off = u32le(data, off + 42).ok_or_else(invalid)? as usize;
        let name_bytes = data
            .get(off + 46..off + 46 + name_len)
            .ok_or_else(invalid)?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        if u32le(data, local_off) != Some(0x0403_4B50) {
            return Err(invalid());
        }
        let lname = u16le(data, local_off + 26).ok_or_else(invalid)? as usize;
        let lextra = u16le(data, local_off + 28).ok_or_else(invalid)? as usize;
        let data_start = local_off + 30 + lname + lextra;
        let comp = data
            .get(data_start..data_start + comp_size)
            .ok_or_else(invalid)?
            .to_vec();
        entries.push(ZipRawEntry {
            name,
            method,
            crc,
            comp,
        });
        off += 46 + name_len + extra_len + comment_len;
    }
    Ok(entries)
}

fn zip_decompress(entry: &ZipRawEntry) -> Result<Vec<u8>, VmError> {
    match entry.method {
        0 => Ok(entry.comp.clone()),
        8 => inflate(&entry.comp),
        m => Err(VmError::Io(format!(
            "unsupported zip compression method {m}"
        ))),
    }
}

fn wide_double_arg(args: &[u32], idx: usize) -> f64 {
    f64::from_bits(wide_arg(args, idx) as u64)
}

/// Approximate `Float.toString` / `Double.toString`: Java uses plain
/// notation in [1e-3, 1e7) and scientific notation outside it, always
/// with a fractional part (`1.0`, `1.0E7`).
fn java_f64_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let ax = x.abs();
    if ax != 0.0 && (ax >= 1e7 || ax < 1e-3) {
        let s = format!("{x:e}");
        let (mant, exp) = s.split_once('e').unwrap();
        let mant = if mant.contains('.') {
            mant.to_string()
        } else {
            format!("{mant}.0")
        };
        format!("{mant}E{exp}")
    } else {
        let s = format!("{x}");
        if s.contains('.') || s.contains('e') {
            s
        } else {
            format!("{s}.0")
        }
    }
}

fn java_f32_to_string(x: f32) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let ax = x.abs();
    if ax != 0.0 && (ax >= 1e7f32 || ax < 1e-3f32) {
        let s = format!("{x:e}");
        let (mant, exp) = s.split_once('e').unwrap();
        let mant = if mant.contains('.') {
            mant.to_string()
        } else {
            format!("{mant}.0")
        };
        format!("{mant}E{exp}")
    } else {
        let s = format!("{x}");
        if s.contains('.') || s.contains('e') {
            s
        } else {
            format!("{s}.0")
        }
    }
}

/// Java `Math.min(float,float)`: NaN propagates; -0.0 is less than 0.0.
fn java_min_f32(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a < b || (a == b && a.is_sign_negative()) {
        a
    } else {
        b
    }
}

fn java_max_f32(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a > b || (a == b && !a.is_sign_negative()) {
        a
    } else {
        b
    }
}

fn java_min_f64(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b || (a == b && a.is_sign_negative()) {
        a
    } else {
        b
    }
}

fn java_max_f64(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b || (a == b && !a.is_sign_negative()) {
        a
    } else {
        b
    }
}

fn store_outcome(frame: &mut Frame, outcome: &Outcome) {
    match outcome {
        Outcome::ReturnVoid => {
            frame.result = 0;
            frame.result_wide = 0;
        }
        Outcome::ReturnInt(v) => frame.result = *v as u32,
        Outcome::ReturnWide(v) => frame.result_wide = *v as u64,
        Outcome::ReturnObject(h) => frame.result = *h,
    }
}

fn eval_int_binop(base: u8, lhs: i32, rhs: i32) -> Result<i32, VmError> {
    Ok(match base {
        0x90 => lhs.wrapping_add(rhs),
        0x91 => lhs.wrapping_sub(rhs),
        0x92 => lhs.wrapping_mul(rhs),
        0x93 => {
            if rhs == 0 {
                return Err(VmError::Arithmetic("/ by zero"));
            }
            lhs.wrapping_div(rhs)
        }
        0x94 => {
            if rhs == 0 {
                return Err(VmError::Arithmetic("/ by zero"));
            }
            lhs.wrapping_rem(rhs)
        }
        0x95 => lhs & rhs,
        0x96 => lhs | rhs,
        0x97 => lhs ^ rhs,
        0x98 => lhs.wrapping_shl((rhs & 31) as u32),
        0x99 => lhs.wrapping_shr((rhs & 31) as u32),
        0x9a => ((lhs as u32).wrapping_shr((rhs & 31) as u32)) as i32,
        _ => unreachable!("not an int binop base {base:#x}"),
    })
}

fn eval_long_binop(base: u8, lhs: i64, rhs: i64) -> Result<i64, VmError> {
    Ok(match base {
        0x9b => lhs.wrapping_add(rhs),
        0x9c => lhs.wrapping_sub(rhs),
        0x9d => lhs.wrapping_mul(rhs),
        0x9e => {
            if rhs == 0 {
                return Err(VmError::Arithmetic("/ by zero"));
            }
            lhs.wrapping_div(rhs)
        }
        0x9f => {
            if rhs == 0 {
                return Err(VmError::Arithmetic("/ by zero"));
            }
            lhs.wrapping_rem(rhs)
        }
        0xa0 => lhs & rhs,
        0xa1 => lhs | rhs,
        0xa2 => lhs ^ rhs,
        0xa3 => lhs.wrapping_shl((rhs & 63) as u32),
        0xa4 => lhs.wrapping_shr((rhs & 63) as u32),
        0xa5 => ((lhs as u64).wrapping_shr((rhs & 63) as u32)) as i64,
        _ => unreachable!("not a long binop base {base:#x}"),
    })
}

fn eval_float_binop(base: u8, lhs: f32, rhs: f32) -> f32 {
    match base {
        0xa6 => lhs + rhs,
        0xa7 => lhs - rhs,
        0xa8 => lhs * rhs,
        0xa9 => lhs / rhs,
        0xaa => lhs % rhs,
        _ => unreachable!("not a float binop base {base:#x}"),
    }
}

fn eval_double_binop(base: u8, lhs: f64, rhs: f64) -> f64 {
    match base {
        0xab => lhs + rhs,
        0xac => lhs - rhs,
        0xad => lhs * rhs,
        0xae => lhs / rhs,
        0xaf => lhs % rhs,
        _ => unreachable!("not a double binop base {base:#x}"),
    }
}

/// Java compare semantics: NaN handling depends on cmpg (NaN counts as
/// greater than everything, result +1) vs cmpl (result -1).
fn cmp_floats(lhs: f32, rhs: f32, nan_greater: bool) -> i32 {
    if lhs.is_nan() || rhs.is_nan() {
        if nan_greater { 1 } else { -1 }
    } else if lhs < rhs {
        -1
    } else if lhs > rhs {
        1
    } else {
        0
    }
}

fn cmp_doubles(lhs: f64, rhs: f64, nan_greater: bool) -> i32 {
    if lhs.is_nan() || rhs.is_nan() {
        if nan_greater { 1 } else { -1 }
    } else if lhs < rhs {
        -1
    } else if lhs > rhs {
        1
    } else {
        0
    }
}

fn lit16_base(op: u8) -> u8 {
    match op {
        0xd0 => 0x90,
        0xd2 => 0x92,
        0xd3 => 0x93,
        0xd4 => 0x94,
        0xd5 => 0x95,
        0xd6 => 0x96,
        0xd7 => 0x97,
        _ => unreachable!(),
    }
}

fn lit8_base(op: u8) -> u8 {
    match op {
        0xd8 => 0x90,
        0xda => 0x92,
        0xdb => 0x93,
        0xdc => 0x94,
        0xdd => 0x95,
        0xde => 0x96,
        0xdf => 0x97,
        0xe0 => 0x98,
        0xe1 => 0x99,
        0xe2 => 0x9a,
        _ => unreachable!(),
    }
}

thread_local! {
    /// Java frames nested on this OS thread's stack. The overflow
    /// guard protects that native stack, so the count belongs to the
    /// OS thread: app pthreads entering through JNI start at zero and
    /// interleaved threads cannot corrupt each other's count.
    static JAVA_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Pila nativa de los hilos que ejecutan Java y profundidad que admite. La
/// memoria solo se ocupa al usarse; en 32 bits el espacio de direcciones manda.
#[cfg(target_pointer_width = "64")]
pub const JAVA_STACK_BYTES: usize = 256 * 1024 * 1024;
#[cfg(not(target_pointer_width = "64"))]
pub const JAVA_STACK_BYTES: usize = 64 * 1024 * 1024;
/// Misma reserva por nivel que con 64 MB y 384 niveles.
pub const JAVA_CALL_DEPTH: usize = JAVA_STACK_BYTES / (64 * 1024 * 1024) * 384;

pub(crate) fn java_depth() -> usize {
    JAVA_DEPTH.with(|d| d.get())
}

/// Estado del hilo antes de un código que puede acabar en pánico.
pub(crate) struct PanicGuard {
    depth: usize,
    frames: usize,
    rust_context: bool,
    held: Vec<(u32, u32, u32)>,
}

impl Vm {
    pub(crate) fn panic_guard(&self) -> PanicGuard {
        PanicGuard {
            depth: java_depth(),
            frames: self.trace_frames.len(),
            rust_context: self.rust_context,
            held: self.monitors.held(),
        }
    }

    /// Deja el hilo como en `guard`: el pánico se saltó las salidas de
    /// método, así que se sueltan los monitores cogidos desde entonces.
    pub(crate) fn recover_panic(&mut self, guard: PanicGuard) {
        JAVA_DEPTH.with(|d| d.set(guard.depth));
        self.trace_frames.truncate(guard.frames);
        self.rust_context = guard.rust_context;
        self.pending_trace = None;
        let me = self.monitor_tid;
        for (h, owner, count) in self.monitors.held() {
            let before = guard.held.iter().find(|x| x.0 == h && x.1 == me).map_or(0, |x| x.2);
            if owner == me {
                for _ in before..count {
                    let _ = self.monitors.get_or_create(h).exit(me);
                    self.wake_polls(h);
                }
            }
        }
        // Las clases a medio inicializar se podrán volver a intentar.
        self.initializing.retain(|_, tid| *tid != me);
    }

    /// Execute a code item with the given incoming registers (the `ins`
    /// tail of the frame), up to `step_limit` instructions.
    pub fn execute_code_with_limit(
        &mut self,
        code: &CodeItem,
        incoming: &[u32],
        step_limit: u64,
    ) -> Result<Outcome, VmError> {
        self.execute_code_with_limit_in_dex(code, incoming, step_limit, 0)
    }

    pub fn execute_code_with_limit_in_dex(
        &mut self,
        code: &CodeItem,
        incoming: &[u32],
        step_limit: u64,
        dex_id: usize,
    ) -> Result<Outcome, VmError> {
        let dex = self.dexes.get(dex_id).cloned().unwrap_or_else(|| self.dex.clone());
        let code = fast::Code::new(Arc::new(code.clone()), dex, dex_id);
        let name = self.pending_trace.take().map(|t| t.method);
        self.run_code(&code, incoming, step_limit, name)
    }

    pub(crate) fn run_code(
        &mut self,
        code: &fast::Code,
        incoming: &[u32],
        step_limit: u64,
        name: Option<&'static fields::MethodName>,
    ) -> Result<Outcome, VmError> {
        const MAX_CALL_DEPTH: usize = JAVA_CALL_DEPTH;
        if java_depth() >= MAX_CALL_DEPTH {
            if crate::env_set!("A2_TRACE_EXC") {
                let names: Vec<String> = self.trace_frames.iter().rev().take(24)
                    .map(|f| format!("{}.{}", f.class_name(), f.method_name())).collect();
                let frames = self.thread_contexts.get(&self.current_thread).map(|c| c.frame_roots.len()).unwrap_or(0);
                eprintln!("[overflow] hilo {} nativo={} marcos reales={} últimos: {}", self.current_thread,
                    !crate::native::gil::is_vm_thread(), frames, names.join(" <- "));
            }
            return Err(VmError::Runtime(format!(
                "java.lang.StackOverflowError: profundidad Java {MAX_CALL_DEPTH} (guarda del port, pila nativa protegida)"
            )));
        }
        JAVA_DEPTH.with(|d| d.set(d.get() + 1));
        let caller_rust = std::mem::replace(&mut self.rust_context, false);
        let mut held = Vec::new();
        let result = self.execute_code_inner(code, incoming, step_limit, name, &mut held);
        // A method that ends by an error its handlers could not see must
        // not keep its monitors: every other thread would wait forever.
        for h in held {
            let _ = self.monitors.get_or_create(h).exit(self.monitor_tid);
            self.wake_polls(h);
        }
        self.rust_context = caller_rust;
        JAVA_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
        if caller_rust {
            // Rust caller receives the object in a local: root it.
            if let Ok(Outcome::ReturnObject(h)) = &result {
                if *h != 0 { self.local_roots.push(*h); }
            }
        }
        result
    }

    fn execute_code_inner(
        &mut self,
        ready: &fast::Code,
        incoming: &[u32],
        step_limit: u64,
        name: Option<&'static fields::MethodName>,
        held: &mut Vec<u32>,
    ) -> Result<Outcome, VmError> {
    let dex = &ready.dex;
    let code: &CodeItem = &ready.item;
    let mut frame = self.fast.frame(code, incoming)?;
    let len = code.insns.len();
    let mut steps: u64 = 0;
    // Capture the context key at entry: Thread.currentThread()
    // may re-key current_thread mid-frame, and updating roots
    // under the new key orphaned every caller frame (GC then
    // swept live objects in large parses, e.g. Market 2).
    let frame_ctx = self.current_thread;
    let frame_slot = {
        let ctx = self.thread_contexts.entry(frame_ctx).or_insert_with(|| ThreadContext::new(frame_ctx));
        // El recolector lee los registros en su sitio: siempre al día.
        ctx.frame_roots.push(FrameRoot { regs: frame.regs.as_ptr(), len: frame.regs.len(), exception: 0 });
        ctx.frame_roots.len() - 1
    };
    let unroot = Unroot { vm: self, thread: frame_ctx, slot: frame_slot };
    let traced = name.is_some();
    if let Some(method) = name { self.trace_frames.push(TraceFrame { method, pc: 0 }); }
    let exec_result = (|| -> Result<Outcome, VmError> {
    'exec: loop {
        if !self.headless { self.run_fast(ready, &mut frame, &mut steps, step_limit); }
        if steps >= step_limit {
            return Err(VmError::StepLimitExceeded { limit: step_limit });
        }
        if frame.pc >= len {
            return Err(VmError::PcOutOfBounds { pc: frame.pc, len });
        }
        let pc = frame.pc;
        if traced {
            if let Some(top) = self.trace_frames.last_mut() {
                top.pc = pc as u32;
            }
        }
        if hang::aborting() {
            return Err(VmError::Runtime("ANR: la app no respondía y el sistema la ha parado".into()));
        }
        if frame.exception != 0 {
            // Pending exception is a root too: it lives outside
            // regs until move-exception, and GC during unwind
            // freed it, hiding the real error as "<freed>".
            if let Some(root) = self.thread_contexts.get_mut(&frame_ctx).and_then(|c| c.frame_roots.get_mut(frame_slot)) {
                root.exception = frame.exception;
            }
        }
        // Worker slice over: let the UI thread (and other workers) run.
        self.maybe_preempt();
        steps += 1;
        let insn = ready.any(pc);
        let invoked = match insn.op {
            0x6e..=0x72 | 0xf0 if insn.w != 0 && insn.a <= 5 => {
                let mut args = [0u32; 5];
                let args = &mut args[..insn.a as usize];
                for (n, v) in args.iter_mut().enumerate() { *v = frame.get(insn.arg(n), pc)?; }
                Some(self.invoke_site(ready, insn.b, args, pc, insn.op))
            }
            0x74..=0x78 if insn.w != 0 => {
                // invoke-*/range (3rc): arguments are a contiguous register range
                let (first, count) = (insn.c as usize, insn.a as usize);
                let mut few = [0u32; 16];
                let many: Vec<u32>;
                let from = frame.regs.get(first..first + count)
                    .ok_or(VmError::RegisterOutOfBounds { reg: first + count, pc, regs: frame.regs.len() })?;
                let args = if count <= 16 { few[..count].copy_from_slice(from); &few[..count] } else { many = from.to_vec(); &many[..] };
                Some(self.invoke_site(ready, insn.b, args, pc, insn.op))
            }
            _ => None,
        };
        if let Some(result) = invoked {
            frame.pc += insn.w as usize;
            match result {
                Ok(o) => store_outcome(&mut frame, &o),
                Err(VmError::UncaughtException(h)) => {
                    frame.exception = h;
                    self.pending_exception = h;
                    match self.find_handler(dex, code, pc, h) {
                        Some(addr) => frame.pc = addr,
                        None => return Err(VmError::UncaughtException(h)),
                    }
                }
                Err(e) => { self.raise_at(dex, code, &mut frame, pc, &e)?; }
            }
            continue 'exec;
        }
        let dec = ready.full(pc)?;
        frame.pc += dec.width();
        if self.headless
            && matches!(
                dec.opcode,
                0x1a | 0x1b | 0x1c | 0x1f | 0x20 | 0x21 | 0x22 | 0x23 | 0x24 | 0x25 | 0x26
                | 0x27 | 0x44..=0x6d | 0x6e..=0x72 | 0x74..=0x78
            )
        {
            return Err(VmError::UnsupportedOpcode { opcode: dec.opcode, pc });
        }
        let (a, b, c) = (dec.v_a as usize, dec.v_b as usize, dec.v_c as usize);
        match dec.opcode {
            0x00 => {} // nop
            // move / move-object (12x, 22x, 32x differ only in operand decoding)
            0x01 | 0x07 => frame.set(a, frame.get(b, pc)?, pc)?,
            0x02 | 0x08 => frame.set(a, frame.get(b, pc)?, pc)?,
            0x03 | 0x09 => frame.set(a, frame.get(b, pc)?, pc)?,
            // move-wide (pair copies)
            0x04..=0x06 => {
                let v = frame.get_wide(b, pc)?;
                frame.set_wide(a, v, pc)?;
            }
            0x0a | 0x0c => frame.set(a, frame.result, pc)?,
            0x0b => frame.set_wide(a, frame.result_wide as i64, pc)?,
            0x0d => frame.set(a, frame.exception, pc)?,
            0x1d | 0x1e => {
                // monitor-enter/exit vAA: reentrant hold counts per object
                // using real Mutex + Condvar. NPE on a null ref; exiting an
                // unlocked monitor raises IllegalMonitorStateException.
                let h = frame.get(a, pc)?;
                if h == 0 {
                    let e = VmError::NullPointer { pc };
                    if self.raise_at(dex, code, &mut frame, pc, &e)? {
                        continue 'exec;
                    }
                } else {
                    // Cooperative single execution: monitor owner is
                    // constant, else currentThread() materialising the
                    // main Thread object changes identity mid-run and
                    // a later monitor-enter waits forever on itself
                    // (ES Baidu StatService declared-synchronized).
                    // With real threads each thread has its own id
                    // and a contended enter lets the holder run.
                    let thread_id = self.monitor_tid;
                    let monitor = self.monitors.get_or_create(h);
                    if dec.opcode == 0x1d && self.sched.is_some() {
                        self.monitor_enter_blocking(h, thread_id, 1);
                        held.push(h);
                    } else if dec.opcode == 0x1d {
                        // monitor-enter
                        monitor.enter(thread_id);
                        held.push(h);
                    } else {
                        // monitor-exit
                        match monitor.exit(thread_id) {
                            Ok(released) => {
                                if released { self.wake_polls(h); }
                                if let Some(i) = held.iter().rposition(|m| *m == h) { held.remove(i); }
                            }
                            Err(e) => {
                                if self.raise_at(dex, code, &mut frame, pc, &e)? {
                                    continue 'exec;
                                }
                            }
                        }
                    }
                }
            }
            0x0e => return Ok(Outcome::ReturnVoid),
            0x0f => return Ok(Outcome::ReturnInt(frame.get_int(a, pc)?)),
            0x10 => return Ok(Outcome::ReturnWide(frame.get_wide(a, pc)?)),
            0x11 => return Ok(Outcome::ReturnObject(frame.get(a, pc)?)),
            0x12..=0x15 => {
                let v = if dec.opcode == 0x15 { dec.v_b << 16 } else { dec.v_b };
                frame.set(a, v, pc)?;
            }
            0x16 => frame.set_wide(a, dec.v_b as i32 as i64, pc)?,
            0x17 => frame.set_wide(a, dec.v_b as i32 as i64, pc)?,
            0x18 => frame.set_wide(a, dec.v_b_wide as i64, pc)?,
            0x19 => frame.set_wide(a, ((dec.v_b as u64) << 48) as i64, pc)?,
            0x28..=0x2a => frame.branch(pc, dec.v_a as i32)?,
            0x2b => {
                // packed-switch vAA, payload@+BBBB (31t)
                let value = frame.get_int(a, pc)?;
                let payload_addr = pc as i64 + dec.v_b as i32 as i64;
                if payload_addr < 0 || payload_addr as usize >= len {
                    return Err(VmError::PcOutOfBounds {
                        pc: payload_addr.max(0) as usize,
                        len,
                    });
                }
                let p = payload_addr as usize;
                if code.insns[p] != 0x0100 {
                    return Err(VmError::BadHandle { handle: value as u32, pc });
                }
                let size = code.insns.get(p + 1).copied().unwrap_or(0) as usize;
                let first_key = payload_i32(&code.insns, p + 2).unwrap_or(0);
                let idx = value.wrapping_sub(first_key);
                if idx >= 0 && (idx as usize) < size {
                    let target_off =
                        payload_i32(&code.insns, p + 4 + 2 * idx as usize).ok_or(
                            VmError::PcOutOfBounds { pc: p + 4 + 2 * idx as usize, len },
                        )?;
                    frame.branch(pc, target_off)?;
                }
            }
            0x2c => {
                // sparse-switch vAA, payload@+BBBB (31t)
                let value = frame.get_int(a, pc)?;
                let payload_addr = pc as i64 + dec.v_b as i32 as i64;
                if payload_addr < 0 || payload_addr as usize >= len {
                    return Err(VmError::PcOutOfBounds {
                        pc: payload_addr.max(0) as usize,
                        len,
                    });
                }
                let p = payload_addr as usize;
                if code.insns[p] != 0x0200 {
                    return Err(VmError::BadHandle { handle: value as u32, pc });
                }
                let size = code.insns.get(p + 1).copied().unwrap_or(0) as usize;
                let mut lo = 0usize;
                let mut hi = size;
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let key = payload_i32(&code.insns, p + 2 + 2 * mid).ok_or(
                        VmError::PcOutOfBounds { pc: p + 2 + 2 * mid, len },
                    )?;
                    if key < value {
                        lo = mid + 1;
                    } else if key > value {
                        hi = mid;
                    } else {
                        let target_off =
                            payload_i32(&code.insns, p + 2 + 2 * size + 2 * mid).ok_or(
                                VmError::PcOutOfBounds {
                                    pc: p + 2 + 2 * size + 2 * mid,
                                    len,
                                },
                            )?;
                        frame.branch(pc, target_off)?;
                        break;
                    }
                }
            }
            0x2d..=0x30 => {
                // cmpg-float / cmpl-float / cmpg-double / cmpl-double (23x)
                let nan_greater = dec.opcode == 0x2d || dec.opcode == 0x2f;
                let v = if dec.opcode <= 0x2e {
                    cmp_floats(frame.get_float(b, pc)?, frame.get_float(c, pc)?, nan_greater)
                } else {
                    cmp_doubles(frame.get_double(b, pc)?, frame.get_double(c, pc)?, nan_greater)
                };
                frame.set_int(a, v, pc)?;
            }
            0x31 => {
                let lhs = frame.get_wide(b, pc)?;
                let rhs = frame.get_wide(c, pc)?;
                frame.set_int(a, (lhs > rhs) as i32 - (lhs < rhs) as i32, pc)?;
            }
            0x32..=0x37 => {
                let lhs = frame.get_int(a, pc)?;
                let rhs = frame.get_int(b, pc)?;
                let cond = match dec.opcode {
                    0x32 => lhs == rhs,
                    0x33 => lhs != rhs,
                    0x34 => lhs < rhs,
                    0x35 => lhs >= rhs,
                    0x36 => lhs > rhs,
                    _ => lhs <= rhs,
                };
                if cond {
                    frame.branch(pc, dec.v_c as i32)?;
                }
            }
            0x38..=0x3d => {
                let lhs = frame.get_int(a, pc)?;
                let cond = match dec.opcode {
                    0x38 => lhs == 0,
                    0x39 => lhs != 0,
                    0x3a => lhs < 0,
                    0x3b => lhs >= 0,
                    0x3c => lhs > 0,
                    _ => lhs <= 0,
                };
                if cond {
                    frame.branch(pc, dec.v_b as i32)?;
                }
            }
            0x7b => frame.set_int(a, frame.get_int(b, pc)?.wrapping_neg(), pc)?,
            0x7c => frame.set_int(a, !frame.get_int(b, pc)?, pc)?,
            0x7d => frame.set_wide(a, frame.get_wide(b, pc)?.wrapping_neg(), pc)?,
            0x7e => frame.set_wide(a, !frame.get_wide(b, pc)?, pc)?,
            0x7f => frame.set_float(a, -frame.get_float(b, pc)?, pc)?,
            0x80 => frame.set_double(a, -frame.get_double(b, pc)?, pc)?,
            0x81 => frame.set_wide(a, frame.get_int(b, pc)? as i64, pc)?,
            0x82 => frame.set_float(a, frame.get_int(b, pc)? as f32, pc)?,
            0x83 => frame.set_double(a, frame.get_int(b, pc)? as f64, pc)?,
            0x84 => frame.set_int(a, frame.get_wide(b, pc)? as i32, pc)?,
            0x85 => frame.set_float(a, frame.get_wide(b, pc)? as f32, pc)?,
            0x86 => frame.set_double(a, frame.get_wide(b, pc)? as f64, pc)?,
            0x87 => frame.set_int(a, frame.get_float(b, pc)? as i32, pc)?,
            0x88 => frame.set_wide(a, frame.get_float(b, pc)? as i64, pc)?,
            0x89 => frame.set_double(a, frame.get_float(b, pc)? as f64, pc)?,
            0x8a => frame.set_int(a, frame.get_double(b, pc)? as i32, pc)?,
            0x8b => frame.set_wide(a, frame.get_double(b, pc)? as i64, pc)?,
            0x8c => frame.set_float(a, frame.get_double(b, pc)? as f32, pc)?,
            0x8d => frame.set_int(a, frame.get_int(b, pc)? as i8 as i32, pc)?,
            0x8e => frame.set_int(a, frame.get_int(b, pc)? as u16 as i32, pc)?,
            0x8f => frame.set_int(a, frame.get_int(b, pc)? as i16 as i32, pc)?,
            0x90..=0x9a => {
                let v = match eval_int_binop(dec.opcode, frame.get_int(b, pc)?, frame.get_int(c, pc)?) { Ok(v) => v, Err(e) => { if self.raise_at(dex, code, &mut frame, pc, &e)? { continue 'exec; } unreachable!() } };
                frame.set_int(a, v, pc)?;
            }
            0xb0..=0xba => {
                let lhs = frame.get_int(a, pc)?;
                let rhs = frame.get_int(b, pc)?;
                let v = match eval_int_binop(dec.opcode - 0x20, lhs, rhs) { Ok(v) => v, Err(e) => { if self.raise_at(dex, code, &mut frame, pc, &e)? { continue 'exec; } unreachable!() } };
                frame.set_int(a, v, pc)?;
            }
            0xd0..=0xd7 => {
                let src = frame.get_int(b, pc)?;
                let lit = dec.v_c as i32;
                let v = if dec.opcode == 0xd1 {
                    lit.wrapping_sub(src) // rsub-int: literal - register
                } else {
                    match eval_int_binop(lit16_base(dec.opcode), src, lit) { Ok(v) => v, Err(e) => { if self.raise_at(dex, code, &mut frame, pc, &e)? { continue 'exec; } unreachable!() } }
                };
                frame.set_int(a, v, pc)?;
            }
            0xd8..=0xe2 => {
                let src = frame.get_int(b, pc)?;
                let lit = dec.v_c as i32;
                let v = if dec.opcode == 0xd9 {
                    lit.wrapping_sub(src)
                } else {
                    match eval_int_binop(lit8_base(dec.opcode), src, lit) { Ok(v) => v, Err(e) => { if self.raise_at(dex, code, &mut frame, pc, &e)? { continue 'exec; } unreachable!() } }
                };
                frame.set_int(a, v, pc)?;
            }
            0x9b..=0xa5 => {
                let lhs = frame.get_wide(b, pc)?;
                let rhs = if dec.opcode >= 0xa3 {
                    frame.get_int(c, pc)? as i64 // shifts take an int register
                } else {
                    frame.get_wide(c, pc)?
                };
                let v = match eval_long_binop(dec.opcode, lhs, rhs) { Ok(v) => v, Err(e) => { if self.raise_at(dex, code, &mut frame, pc, &e)? { continue 'exec; } unreachable!() } };
                frame.set_wide(a, v, pc)?;
            }
            0xa6..=0xaa => {
                let v = eval_float_binop(
                    dec.opcode,
                    frame.get_float(b, pc)?,
                    frame.get_float(c, pc)?,
                );
                frame.set_float(a, v, pc)?;
            }
            0xab..=0xaf => {
                let v = eval_double_binop(
                    dec.opcode,
                    frame.get_double(b, pc)?,
                    frame.get_double(c, pc)?,
                );
                frame.set_double(a, v, pc)?;
            }
            0xbb..=0xc5 => {
                let base = dec.opcode - 0x20;
                let lhs = frame.get_wide(a, pc)?;
                let rhs = if base >= 0xa3 {
                    frame.get_int(b, pc)? as i64
                } else {
                    frame.get_wide(b, pc)?
                };
                let v = match eval_long_binop(base, lhs, rhs) { Ok(v) => v, Err(e) => { if self.raise_at(dex, code, &mut frame, pc, &e)? { continue 'exec; } unreachable!() } };
                frame.set_wide(a, v, pc)?;
            }
            0xc6..=0xca => {
                let v = eval_float_binop(
                    dec.opcode - 0x20,
                    frame.get_float(a, pc)?,
                    frame.get_float(b, pc)?,
                );
                frame.set_float(a, v, pc)?;
            }
            0xcb..=0xcf => {
                let v = eval_double_binop(
                    dec.opcode - 0x20,
                    frame.get_double(a, pc)?,
                    frame.get_double(b, pc)?,
                );
                frame.set_double(a, v, pc)?;
            }
            0x1a | 0x1b => {
                let h = self.literal(ready, dec.v_b)?;
                frame.set(a, h, pc)?;
            }
            0x1c => {
                let desc = dex
                    .types
                    .get(b)
                    .ok_or(DexError::IndexOutOfBounds { what: "type", index: dec.v_b })?;
                let h = self.alloc_class_object(desc)?;
                frame.set(a, h, pc)?;
            }
            0x1f => {
                let h = frame.get(a, pc)?;
                if h != 0 {
                    if !self.is_type(ready, dec.v_b, h)? {
                        let target = &dex.types[b];
                        let actual = self.object_class(h).unwrap_or("?").to_string();
                        let e = VmError::ClassCast(format!("{actual}#{h} no es {target}"));
                        if self.raise_at(dex, code, &mut frame, pc, &e)? {
                            continue 'exec;
                        }
                    }
                }
            }
            0x20 => {
                let h = frame.get(b, pc)?;
                let v = (h != 0 && self.is_type(ready, dec.v_c, h)?) as i32;
                frame.set_int(a, v, pc)?;
            }
            0x22 => {
                let h = self.new_instance(ready, dec.v_b)?;
                frame.set(a, h, pc)?;
            }
            0x60..=0x66 => {
                // sget* (21c: field index is BBBB in vB)
                let field = dex
                    .fields
                    .get(b)
                    .cloned()
                    .ok_or(DexError::IndexOutOfBounds { what: "field", index: dec.v_b })?;
                self.check_class_registered(&field.class_type)?;
                let declaring = self.resolve_static_field_class(
                    &field.class_type,
                    &field.name,
                    &field.field_type,
                );
                self.ensure_initialized(&declaring)?;
                let key: FieldKey = (declaring, field.name.clone(), field.field_type.clone());
                self.learn_static(ready, dec.v_b, &key);
                if dec.opcode == 0x61 {
                    let v = self.statics_wide.get(&key).copied().unwrap_or_else(|| {
                        self.statics.get(&key).copied().unwrap_or(0) as u64
                    });
                    frame.set_wide(a, v as i64, pc)?;
                } else {
                    let v = *self.statics.entry(key).or_insert(0);
                    frame.set(a, v, pc)?;
                }
            }
            0x67..=0x6d => {
                // sput* (21c: field index is BBBB in vB)
                let field = dex
                    .fields
                    .get(b)
                    .cloned()
                    .ok_or(DexError::IndexOutOfBounds { what: "field", index: dec.v_b })?;
                self.check_class_registered(&field.class_type)?;
                let declaring = self.resolve_static_field_class(
                    &field.class_type,
                    &field.name,
                    &field.field_type,
                );
                self.ensure_initialized(&declaring)?;
                let key: FieldKey = (declaring, field.name.clone(), field.field_type.clone());
                self.learn_static(ready, dec.v_b, &key);
                if dec.opcode == 0x68 {
                    let v = frame.get_wide(a, pc)? as u64;
                    self.statics_wide.insert(key.clone(), v);
                    self.statics.insert(key, v as u32);
                } else {
                    let v = frame.get(a, pc)?;
                    self.statics.insert(key, v);
                }
            }
            0x52..=0x58 => {
                // iget*
                let keys = self
                    .field_keys(dex, c, false)
                    .ok_or(DexError::IndexOutOfBounds { what: "field", index: dec.v_c })?;
                let h = frame.get(b, pc)?;
                if h == 0 {
                    let e = VmError::NullPointer { pc };
                    if self.raise_at(dex, code, &mut frame, pc, &e)? {
                        continue 'exec;
                    }
                }
                if dec.opcode == 0x53 {
                    // iget-wide
                    let hi_keys = self
                        .field_keys(dex, c, true)
                        .ok_or(DexError::IndexOutOfBounds { what: "field", index: dec.v_c })?;
                    let lo = self.get_field_by_keys(h, &keys, pc)? as u64;
                    let hi = self.get_field_by_keys(h, &hi_keys, pc)? as u64;
                    frame.set_wide(a, ((hi << 32) | lo) as i64, pc)?;
                } else {
                    let v = self.get_field_by_keys(h, &keys, pc)?;
                    frame.set(a, v, pc)?;
                }
            }
            0x59..=0x5f => {
                // iput*
                let keys = self
                    .field_keys(dex, c, false)
                    .ok_or(DexError::IndexOutOfBounds { what: "field", index: dec.v_c })?;
                let h = frame.get(b, pc)?;
                if h == 0 {
                    let e = VmError::NullPointer { pc };
                    if self.raise_at(dex, code, &mut frame, pc, &e)? {
                        continue 'exec;
                    }
                }
                if dec.opcode == 0x5a {
                    // iput-wide
                    let hi_keys = self
                        .field_keys(dex, c, true)
                        .ok_or(DexError::IndexOutOfBounds { what: "field", index: dec.v_c })?;
                    let v = frame.get_wide(a, pc)?;
                    self.set_field_by_keys(h, &keys, v as u32, pc)?;
                    self.set_field_by_keys(h, &hi_keys, (v >> 32) as u32, pc)?;
                } else {
                    let v = frame.get(a, pc)?;
                    self.set_field_by_keys(h, &keys, v, pc)?;
                }
            }
            0x21 => {
                // array-length vA, vB
                let h = frame.get(b, pc)?;
                let len = match self.array_len_checked(h, pc) { Ok(v) => v, Err(e) => { if self.raise_at(dex, code, &mut frame, pc, &e)? { continue 'exec; } unreachable!() } };
                frame.set_int(a, len as i32, pc)?;
            }
            0x23 => {
                // new-array vA(dest), vB(size), type@C
                let size = frame.get_int(b, pc)?;
                if size < 0 {
                    let e = VmError::NegativeArraySize(size);
                    if self.raise_at(dex, code, &mut frame, pc, &e)? {
                        continue 'exec;
                    }
                }
                let desc = dex
                    .types
                    .get(c)
                    .cloned()
                    .ok_or(DexError::IndexOutOfBounds { what: "type", index: dec.v_c })?;
                let h = self.alloc_array(&desc, size as usize)?;
                frame.set(a, h, pc)?;
            }
            0x24 => {
                // filled-new-array {regs}, type@B -> result register
                let count = dec.v_a as usize;
                if count > 5 {
                    return Err(VmError::UnsupportedOpcode { opcode: dec.opcode, pc });
                }
                let desc = dex
                    .types
                    .get(b)
                    .cloned()
                    .ok_or(DexError::IndexOutOfBounds { what: "type", index: dec.v_b })?;
                let mut elems = Vec::with_capacity(count);
                for i in 0..count {
                    elems.push(frame.get(dec.arg[i] as usize, pc)? as u64);
                }
                let h = self.alloc_array(&desc, count)?;
                if let Some(obj) = self.heap.get_mut((h - 1) as usize) {
                    if let ObjectKind::Array { elems: slot, .. } = &mut obj.kind {
                        slot.replace(&elems);
                    }
                }
                store_outcome(&mut frame, &Outcome::ReturnObject(h));
            }
            0x25 => {
                // filled-new-array/range {vC..}, type@B -> result register
                let count = dec.v_a as usize;
                let desc = dex
                    .types
                    .get(b)
                    .cloned()
                    .ok_or(DexError::IndexOutOfBounds { what: "type", index: dec.v_b })?;
                let mut elems = Vec::with_capacity(count);
                for i in 0..count {
                    elems.push(frame.get(c + i, pc)? as u64);
                }
                let h = self.alloc_array(&desc, count)?;
                if let Some(obj) = self.heap.get_mut((h - 1) as usize) {
                    if let ObjectKind::Array { elems: slot, .. } = &mut obj.kind {
                        slot.replace(&elems);
                    }
                }
                store_outcome(&mut frame, &Outcome::ReturnObject(h));
            }
            0x26 => {
                // fill-array-data vA, payload@+BBBB (31t)
                let h = frame.get(a, pc)?;
                let len = match self.array_len_checked(h, pc) { Ok(v) => v, Err(e) => { if self.raise_at(dex, code, &mut frame, pc, &e)? { continue 'exec; } unreachable!() } };
                let payload_addr = pc as i64 + dec.v_b as i32 as i64;
                if payload_addr < 0 || payload_addr as usize >= code.insns.len() {
                    return Err(VmError::PcOutOfBounds { pc: payload_addr.max(0) as usize, len: code.insns.len() });
                }
                let p = payload_addr as usize;
                if code.insns[p] != 0x0300 || p + 4 > code.insns.len() {
                    return Err(VmError::BadHandle { handle: h, pc });
                }
                let elem_width = code.insns[p + 1] as usize;
                let size = (code.insns[p + 2] as u32) | ((code.insns[p + 3] as u32) << 16);
                let desc = self.object_class(h).ok_or(VmError::BadHandle { handle: h, pc })?;
                let expected = match desc {
                    "[B" | "[Z" => 1,
                    "[C" | "[S" => 2,
                    "[I" | "[F" => 4,
                    "[J" | "[D" => 8,
                    _ => return Err(VmError::BadArrayDescriptor(desc.into())),
                };
                if elem_width != expected {
                    return Err(VmError::BadArrayDescriptor(format!("{desc} width {elem_width}")));
                }
                // Dalvik fills only the prefix. Check both bounds before the
                // first write, including the optional last padding byte.
                if size as usize > len {
                    let err = VmError::ArrayIndexOutOfBounds { index: len as i32, len, pc };
                    self.raise_at(dex, code, &mut frame, pc, &err)?;
                    continue 'exec;
                }
                let payload = &code.insns[p + 4..];
                let needed = (size as u64 * elem_width as u64 + 1) / 2;
                if needed > payload.len() as u64 {
                    return Err(VmError::PcOutOfBounds { pc: code.insns.len(), len: code.insns.len() });
                }
                for i in 0..size as usize {
                    let raw = if elem_width == 1 {
                        ((payload[i / 2] >> ((i % 2) * 8)) & 0xff) as u64
                    } else {
                        let words = elem_width / 2;
                        payload[i * words..(i + 1) * words].iter().rev()
                            .fold(0u64, |v, &word| (v << 16) | word as u64)
                    };
                    let value = match elem_width {
                        1 => raw as u8 as i8 as i64 as u64,
                        2 => raw as u16 as i16 as i64 as u64,
                        4 => raw as u32 as i32 as i64 as u64,
                        8 => raw,
                        _ => raw,
                    };
                    self.array_set(h, i as i32, value, pc)?;
                }
            }
            0x27 => {
                // throw vAA: dispatch to a catch handler if one matches
                let h = frame.get(a, pc)?;
                if h == 0 {
                    let e = VmError::NullPointer { pc };
                    if self.raise_at(dex, code, &mut frame, pc, &e)? {
                        continue 'exec;
                    }
                    unreachable!()
                }
                frame.exception = h;
                self.pending_exception = h;
                if crate::env_set!("A2_TRACE_EXC") {
                    eprintln!("[throw] {}", self.describe_exception(h));
                }
                match self.find_handler(dex, code, pc, h) {
                    Some(addr) => frame.pc = addr,
                    None => return Err(VmError::UncaughtException(h)),
                }
            }
            0x44..=0x4a => {
                // aget* vAA, vBB(array), vCC(index)   (23x)
                let h = frame.get(b, pc)?;
                let idx = frame.get_int(c, pc)?;
                let v = match self.array_get(h, idx, pc) { Ok(v) => v, Err(e) => { if self.raise_at(dex, code, &mut frame, pc, &e)? { continue 'exec; } unreachable!() } };
                match dec.opcode {
                    0x45 => frame.set_wide(a, v as i64, pc)?, // aget-wide
                    0x48 => frame.set_int(a, v as u8 as i8 as i32, pc)?,
                    0x49 => frame.set_int(a, v as u16 as i32, pc)?,
                    0x4a => frame.set_int(a, v as u16 as i16 as i32, pc)?,
                    _ => frame.set(a, v as u32, pc)?,
                }
            }
            0x4b..=0x51 => {
                // aput* vAA(value), vBB(array), vCC(index)   (23x)
                let h = frame.get(b, pc)?;
                let idx = frame.get_int(c, pc)?;
                let v: u64 = match dec.opcode {
                    0x4c => frame.get_wide(a, pc)? as u64,
                    0x4e => (frame.get(a, pc)? & 1) as u64,
                    0x4f => (frame.get(a, pc)? as u8) as u64,
                    0x50 | 0x51 => (frame.get(a, pc)? as u16) as u64,
                    _ => frame.get(a, pc)? as u64,
                };
                match self.array_set(h, idx, v, pc) { Ok(()) => {}, Err(e) => { if self.raise_at(dex, code, &mut frame, pc, &e)? { continue 'exec; } } }
            }
            _ => return Err(VmError::UnsupportedOpcode { opcode: dec.opcode, pc }),
        }
    }
    })();
    drop(unroot);
    self.fast.recycle(std::mem::take(&mut frame.regs));
    if traced {
        self.trace_frames.pop();
    }
    exec_result
    }
}

/// Legacy headless execution (no heap/invokes), kept for the arithmetic
/// skeleton tests: runs on an empty, headless VM.
pub fn execute_with_limit(
    code: &CodeItem,
    incoming: &[u32],
    step_limit: u64,
) -> Result<Outcome, VmError> {
    Vm::empty().execute_code_with_limit(code, incoming, step_limit)
}

/// Execute with the default step limit (headless; see `execute_with_limit`).
pub fn execute(code: &CodeItem, incoming: &[u32]) -> Result<Outcome, VmError> {
    execute_with_limit(code, incoming, DEFAULT_STEP_LIMIT)
}

#[cfg(test)]
mod recents_tests {
    use super::*;

    #[test]
    fn reopening_from_home_brings_the_screen_left_open() {
        let mut vm = Vm::empty();
        for (pkg, desc) in [("home", "Lhome;"), ("t", "Lt/Login;")] {
            let handle = vm.alloc_object("Landroid/app/Activity;").unwrap();
            vm.push_root_activity(handle, pkg, desc);
        }
        vm.install_package(InstalledPackage {
            package: "t".into(), label: "t".into(), icon: None, launcher_activity: Some("t.Main".into()), home_activity: None,
            widget_providers: Vec::new(), min_sdk: None, target_sdk: None,
        });
        vm.press_home().unwrap();
        // `t.Main` abrió `t.Login` y se cerró: vuelve la que se veía.
        assert_eq!(vm.launch_package("t").unwrap(), "Lt/Main;");
        assert_eq!(vm.foreground_activity(), Some("Lt/Login;"));
        assert_eq!((vm.activity_stack.len(), vm.parked_tasks.len()), (2, 0));
    }

    #[test]
    fn the_whole_task_comes_back_and_its_pages_are_never_mixed_up() {
        let mut vm = Vm::empty();
        let push = |vm: &mut Vm, pkg: &str, desc: &str| {
            let handle = vm.alloc_object("Landroid/app/Activity;").unwrap();
            vm.push_root_activity(handle, pkg, desc);
            handle
        };
        push(&mut vm, "home", "Lhome;");
        // Ajustes, su página «Acerca de» y la app de actualizaciones encima.
        let task = [("t", "Lt/Main;"), ("t", "Lt/Sub;"), ("u", "Lu/Updates;")].map(|(p, d)| push(&mut vm, p, d));
        for pkg in ["t", "u"] {
            vm.install_package(InstalledPackage {
                package: pkg.into(), label: pkg.into(), icon: None, launcher_activity: (pkg == "t").then(|| "t.Main".into()), home_activity: None,
                widget_providers: Vec::new(), min_sdk: None, target_sdk: None,
            });
        }
        vm.press_home().unwrap();
        vm.launch_package("t").unwrap();
        assert_eq!(vm.activity_stack[1..].iter().map(|r| r.handle).collect::<Vec<_>>(), task);
        assert_eq!(vm.foreground_activity(), Some("Lu/Updates;"));
        assert!(vm.parked_tasks.is_empty());
        // Dentro de la app, otra página de la misma clase no es la guardada.
        vm.press_home().unwrap();
        push(&mut vm, "t", "Lt/Main;");
        assert_eq!(vm.parked_to_reopen("t", "Lt/Sub;"), None);
    }

    #[test]
    fn home_keeps_the_newest_and_discards_pending_work() {
        let mut vm = Vm::empty();
        for pkg in ["home", "a", "b", "c", "d"] {
            let handle = vm.alloc_object("Landroid/app/Activity;").unwrap();
            vm.push_root_activity(handle, pkg, &format!("L{pkg};"));
        }
        vm.services.async_tasks.push((0, 0));
        vm.press_home().unwrap();
        assert_eq!(vm.foreground_activity(), Some("Lhome;"));
        assert!(vm.services.async_tasks.is_empty());
        let parked: Vec<_> = vm.parked_tasks.iter().map(|r| r.package.as_str()).collect();
        // Cuántas caben depende de la memoria del aparato, nunca menos de una.
        let limit = vm.parked_limit();
        assert!(limit >= 1);
        assert_eq!(parked, ["a", "b", "c", "d"][4usize.saturating_sub(limit)..]);
        vm.trim_parked(3);
        vm.last_gc_heap_len = usize::MAX;
        vm.trim_parked(vm.parked_limit());
        assert_eq!(vm.parked_tasks.iter().map(|r| r.package.as_str()).collect::<Vec<_>>(), ["d"]);
    }


    #[test]
    fn profile_switch_realtime_keeps_android2_identity_on_return() {
        let mut vm = Vm::empty();
        let sdk = |vm: &Vm| vm.statics.get(&(
            "Landroid/os/Build$VERSION;".into(), "SDK_INT".into(), "I".into(),
        )).copied();
        assert_eq!(vm.api_profile(), ApiProfile::Android2);
        assert_eq!(sdk(&vm), Some(10));
        assert!(!vm.classes.contains_key("Landroid/app/Fragment;"));
        vm.switch_api_profile(ApiProfile::Android3);
        assert_eq!(sdk(&vm), Some(13));
        assert!(vm.classes.contains_key("Landroid/app/Fragment;"));
        assert!(vm.classes.contains_key("Landroid/app/ActionBar;"));
        assert_eq!(vm.system_props.get("ro.build.version.release").map(|s| s.as_str()), Some("3.2"));
        vm.switch_api_profile(ApiProfile::Android2);
        assert_eq!(sdk(&vm), Some(10));
        assert_eq!(vm.system_props.get("ro.build.version.release").map(|s| s.as_str()), Some("2.3.3"));
    }

    #[test]
    fn profile_applies_automatically_per_app_without_switch() {
        let mut vm = Vm::empty();
        let sdk = |vm: &Vm| vm.statics.get(&(
            "Landroid/os/Build$VERSION;".into(), "SDK_INT".into(), "I".into(),
        )).copied();
        let pkg = |name: &str, min: i32, target: i32| InstalledPackage {
            package: name.into(), label: name.into(), icon: None,
            launcher_activity: None, home_activity: None,
            widget_providers: Vec::new(),
            min_sdk: Some(min), target_sdk: Some(target),
        };
        vm.install_package(pkg("home", 8, 10));
        vm.install_package(pkg("honey", 11, 13));
        assert_eq!(vm.package_profile("home"), ApiProfile::Android2);
        assert_eq!(vm.package_profile("honey"), ApiProfile::Android3);
        let home = vm.alloc_object("Landroid/app/Activity;").unwrap();
        vm.push_root_activity(home, "home", "LHome;");
        assert_eq!(sdk(&vm), Some(10));
        // Abrir la app Honeycomb: su perfil entra solo.
        vm.apply_profile_for_package("honey");
        assert_eq!(vm.api_profile(), ApiProfile::Android3);
        assert_eq!(sdk(&vm), Some(13));
        assert!(vm.classes.contains_key("Landroid/app/Fragment;"));
        // Volver a la app Android 2: identidad Froyo exacta.
        vm.apply_profile_for_package("home");
        assert_eq!(sdk(&vm), Some(10));
    }

    #[test]
    fn recents_preserves_both_activities_across_switches() {
        let mut vm = Vm::empty();
        let home = vm.alloc_object("Landroid/app/Activity;").unwrap();
        vm.push_root_activity(home, "home", "LHome;");
        // Synthetic stack records, without loading APKs.
        for (pkg, desc) in [("a", "LA;"), ("b", "LB;")] {
            let handle = vm.alloc_object("Landroid/app/Activity;").unwrap();
            let top = vm.activity_stack.last_mut().unwrap();
            top.content_view = vm.content_view.take();
            top.window_title = std::mem::take(&mut vm.window_title);
            vm.push_root_activity(handle, pkg, desc);
            vm.record_recent(pkg, desc, pkg);
            vm.window_title = format!("state {pkg}");
            vm.content_view = Some(gui::ViewNode::new("android.widget.TextView"));
        }
        let a = vm.activity_stack[1].handle;
        let b = vm.activity_stack[2].handle;
        for (pkg, handle) in [("a", a), ("b", b), ("a", a), ("b", b)] {
            let idx = vm.recent_tasks.iter().position(|t| t.package == pkg).unwrap();
            vm.switch_to_recent(idx).unwrap();
            vm.gc();
            assert_eq!(vm.activity_stack.last().unwrap().handle, handle);
            assert_eq!(vm.window_title, format!("state {pkg}"));
            assert!(vm.content_view.is_some());
            assert_eq!(vm.activity_stack.len() + vm.parked_tasks.len(), 3);
            assert_eq!(vm.recent_tasks[0].package, pkg);
        }
    }
}

/// Opcodes that only read and write registers: they never allocate,
/// throw, call out or block, so the interpreter skips GC-root and
/// interrupt bookkeeping for them. Division and remainder are left
/// out (ArithmeticException allocates).
#[inline]
/// goto, goto/16, goto/32 and the if-test opcodes (not the switches:
/// they read payloads but are as cheap; kept heavy for simplicity).
fn branch_opcode(op: u8) -> bool {
    matches!(op, 0x28..=0x2a | 0x32..=0x3d)
}

fn register_only_opcode(op: u8) -> bool {
    matches!(op,
        0x00..=0x0d            // nop, move*, move-result*, move-exception
        | 0x12..=0x19          // const literals (not const-string/class)
        | 0x2d..=0x31          // cmp*
        | 0x7b..=0x92          // neg/not, conversions, add/sub/mul-int
        | 0x95..=0x9d          // and/or/xor/shl/shr/ushr-int, add/sub/mul-long
        | 0xa0..=0xb2          // long bitwise, float/double ops, *-int/2addr
        | 0xb5..=0xbd          // int/2addr bitwise, long/2addr add/sub/mul
        | 0xc0..=0xd2          // long/2addr bitwise, float/double/2addr, lit16
        | 0xd5..=0xda          // lit16 bitwise, lit8 add/rsub/mul
        | 0xdd..=0xe2          // lit8 bitwise and shifts
    )
}

/// Diagnostic switches read once (env lookups per allocation were
/// measurable): ANDROID2_NO_GC, ANDROID2_GC_CONSERVATIVE, A2_GC_LOG.
pub(crate) struct GcFlags {
    pub no_gc: bool,
    pub conservative: bool,
    pub log: bool,
}

pub(crate) fn gc_flags() -> &'static GcFlags {
    static FLAGS: std::sync::OnceLock<GcFlags> = std::sync::OnceLock::new();
    FLAGS.get_or_init(|| GcFlags {
        no_gc: std::env::var_os("ANDROID2_NO_GC").is_some(),
        conservative: std::env::var_os("ANDROID2_GC_CONSERVATIVE").is_some(),
        log: crate::env_set!("A2_GC_LOG"),
    })
}

// ---- Hang probe and ANR (ASTEROID bridge / device watchdog) ----

/// Cross-thread view of a stuck UI thread. Another OS thread (the
/// USB bridge, the init's watchdog) can ask the interpreter to
/// record the Java calls it is making, or to stop the app code
/// running on it (Android's "app not responding"). Cost when idle:
/// one relaxed atomic load per call / non-trivial bytecode.
pub mod hang {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    pub(crate) static ABORT: AtomicBool = AtomicBool::new(false);
    static LAUNCHING: AtomicU32 = AtomicU32::new(0);
    pub(crate) static SAMPLE_LEFT: AtomicU32 = AtomicU32::new(0);
    static SAMPLES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Stop the app code running on the VM thread: the next call
    /// or bytecode fails with an ANR error that unwinds to the host.
    pub fn interrupt() {
        ABORT.store(true, Ordering::Relaxed);
    }

    /// An activity is being created (cold starts may take long).
    pub fn launching() -> bool {
        LAUNCHING.load(Ordering::Relaxed) > 0
    }

    pub(crate) struct Launching;
    impl Launching {
        pub(crate) fn enter() -> Launching {
            LAUNCHING.fetch_add(1, Ordering::Relaxed);
            Launching
        }
    }
    impl Drop for Launching {
        fn drop(&mut self) {
            LAUNCHING.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Host, after recovering: true if an ANR stop was pending.
    pub fn take_interrupt() -> bool {
        ABORT.swap(false, Ordering::Relaxed)
    }

    #[inline]
    pub(crate) fn aborting() -> bool {
        ABORT.load(Ordering::Relaxed)
    }

    pub(crate) fn record(declaring: &str, name: &str, depth: usize) {
        if let Ok(mut v) = SAMPLES.lock() {
            v.push(format!("{depth:>3} {declaring}->{name}"));
        }
        let _ = SAMPLE_LEFT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
    }

    /// From another thread: record the next `calls` method calls of
    /// the VM thread (waiting at most `wait`) and summarise them.
    pub fn sample(calls: u32, wait: Duration) -> String {
        if let Ok(mut v) = SAMPLES.lock() {
            v.clear();
        }
        SAMPLE_LEFT.store(calls, Ordering::Relaxed);
        let start = Instant::now();
        while SAMPLE_LEFT.load(Ordering::Relaxed) > 0 && start.elapsed() < wait {
            crate::idle_sleep(Duration::from_millis(20));
        }
        SAMPLE_LEFT.store(0, Ordering::Relaxed);
        let v = SAMPLES.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
        if v.is_empty() {
            return format!(
                "muestreo: ninguna llamada Java en {} ms (hilo en reposo, en código Rust o bloqueado en el sistema)",
                wait.as_millis()
            );
        }
        let mut counts: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
        for s in &v {
            *counts.entry(s[4..].trim_start()).or_default() += 1;
        }
        let mut top: Vec<_> = counts.into_iter().collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let mut out = format!(
            "muestreo: {} llamadas en {} ms\nmás llamados:\n",
            v.len(),
            start.elapsed().as_millis()
        );
        for (name, n) in top.iter().take(25) {
            out += &format!("{n:>6} {name}\n");
        }
        out += "últimas llamadas (profundidad, método):\n";
        for s in &v[v.len().saturating_sub(20)..] {
            out += s;
            out.push('\n');
        }
        out
    }
}

// ---- A2_METHOD_PROFILE: per-method self time (diagnostics) ----

fn method_profile_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::env_set!("A2_METHOD_PROFILE"))
}

#[derive(Default)]
struct MethodProfile {
    /// (start, child time) per active call.
    stack: Vec<(std::time::Instant, std::time::Duration)>,
}

/// key -> (calls, self time, native), summed over every thread (UI and
/// workers): Java threads are OS threads, so the stacks stay per thread.
static METHOD_PROFILE_TOTALS: std::sync::Mutex<Option<HashMap<String, (u64, std::time::Duration, bool)>>> =
    std::sync::Mutex::new(None);

thread_local! {
    static METHOD_PROFILE: std::cell::RefCell<MethodProfile> = std::cell::RefCell::new(MethodProfile::default());
}

fn method_profile_enter() {
    METHOD_PROFILE.with(|p| p.borrow_mut().stack.push((std::time::Instant::now(), std::time::Duration::ZERO)));
}

fn method_profile_exit(declaring: &str, name: &str, native: bool) {
    let self_time = METHOD_PROFILE.with(|p| {
        let mut p = p.borrow_mut();
        let (start, child) = p.stack.pop()?;
        let total = start.elapsed();
        if let Some(parent) = p.stack.last_mut() {
            parent.1 += total;
        }
        Some(total.saturating_sub(child))
    });
    let Some(self_time) = self_time else { return };
    let mut g = METHOD_PROFILE_TOTALS.lock().unwrap();
    let e = g
        .get_or_insert_with(HashMap::new)
        .entry(format!("{declaring}->{name}"))
        .or_insert((0, std::time::Duration::ZERO, native));
    e.0 += 1;
    e.1 += self_time;
}

/// Top methods by self time since start (A2_METHOD_PROFILE=1), all threads.
pub fn method_profile_report(top: usize) -> String {
    let g = METHOD_PROFILE_TOTALS.lock().unwrap();
    let empty = HashMap::new();
    let totals = g.as_ref().unwrap_or(&empty);
    let mut v: Vec<_> = totals.iter().collect();
    v.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
    let all: std::time::Duration = totals.values().map(|x| x.1).sum();
    let mut out = format!("perfil de métodos: {:.1} ms en total\n", all.as_secs_f64() * 1000.0);
    for (k, (calls, t, native)) in v.into_iter().take(top) {
        out.push_str(&format!("{:>9.1} ms {:>9} llamadas {} {k}\n", t.as_secs_f64() * 1000.0, calls, if *native { "N" } else { " " }));
    }
    out
}

#[cfg(test)]
mod rx_capture_tests {
    use super::*;

    fn caps(pat: &str, text: &str) -> Vec<Option<String>> {
        let p = RxProg::compile(pat).unwrap();
        let t: Vec<char> = text.chars().collect();
        let (s, _) = rx_find_from(&t, &p.prog, 0).unwrap();
        let c = rx_captures(&p.prog, p.groups, &t, s).unwrap();
        (0..=p.groups)
            .map(|g| match (c[2 * g], c[2 * g + 1]) {
                (Some(a), Some(b)) => Some(t[a..b].iter().collect()),
                _ => None,
            })
            .collect()
    }

    fn find(pat: &str, text: &str) -> Option<(usize, usize)> {
        let p = RxProg::compile(pat).unwrap();
        let t: Vec<char> = text.chars().collect();
        rx_find_from(&t, &p.prog, 0)
    }

    #[test]
    fn compile_flags() {
        let all = |pat: &str, flags: i32, text: &str| {
            let p = RxProg::compile_flags(pat, flags).unwrap();
            let t: Vec<char> = text.chars().collect();
            rx_replace(&t, &p, "_", false).ok().unwrap()
        };
        assert_eq!(all("ab", 0, "AB ab"), "AB _");
        assert_eq!(all("ab", 2, "AB ab"), "_ _");
        assert_eq!(all("^a$", 0, "a\na"), "a\na");
        assert_eq!(all("^a$", 8, "a\na\r\na"), "_\n_\r\n_");
        assert_eq!(all("a.b", 0x20, "a\nb"), "_");
        assert_eq!(all("a.b", 0x10, "a.b axb"), "_ axb");
        assert_eq!(all("(?m)^", 0, "a\nb\n"), "_a\n_b\n");
    }

    #[test]
    fn replacement_groups() {
        let rep = |pat: &str, text: &str, repl: &str, first: bool| {
            let p = RxProg::compile(pat).unwrap();
            let t: Vec<char> = text.chars().collect();
            rx_replace(&t, &p, repl, first).ok()
        };
        let ok = |s: &str| Some(s.to_string());
        assert_eq!(rep("(\\w+)@(\\w+)", "a@b c@d", "$2.$1", false), ok("b.a d.c"));
        assert_eq!(rep("(\\w+)@(\\w+)", "a@b c@d", "$2.$1", true), ok("b.a c@d"));
        // Only as many digits as there are groups.
        assert_eq!(rep("(x)", "x", "$12", false), ok("x2"));
        assert_eq!(rep("(?<n>x)", "x", "<${n}>", false), ok("<x>"));
        assert_eq!(rep("a(b)?", "a", "[$1]", false), ok("[]"));
        assert_eq!(rep("a", "a", "\\$1\\\\", false), ok("$1\\"));
        assert_eq!(rep("", "ab", "-", false), ok("-a-b-"));
        assert_eq!(rep("a", "a", "$1", false), None);
        assert_eq!(rep("a", "a", "$", false), None);
    }

    #[test]
    fn lookaround_intersection_and_properties() {
        // Lookahead / negative lookahead.
        assert_eq!(find("foo(?=bar)", "foobaz foobar"), Some((7, 10)));
        assert_eq!(find("foo(?!bar)", "foobar foobaz"), Some((7, 10)));
        // Lookbehind / negative lookbehind (bounded).
        assert_eq!(find("(?<=\\$)\\d+", "a1 $42"), Some((4, 6)));
        assert_eq!(find("(?<!\\r)\\n", "\r\n\n"), Some((2, 3)));
        assert!(RxProg::compile("(?<=a+)b").is_err());
        // Intersection and nested classes.
        assert_eq!(find("[a-z&&[^aeiou]]+", "aeixyz"), Some((3, 6)));
        assert_eq!(find("[\\w&&[^\\d]]+", "12ab3"), Some((2, 4)));
        assert_eq!(find("[x[0-9]]+", "-x9x-"), Some((1, 4)));
        // Unicode categories (combining marks Mn) and Java POSIX names.
        assert_eq!(find("\\p{Mn}", "e\u{301}"), Some((1, 2)));
        assert_eq!(find("\\P{L}", "ab1"), Some((2, 3)));
        assert_eq!(find("\\p{IsLatin}+", "\u{3b1}abc"), Some((1, 4)));
        assert_eq!(find("\\p{Alpha}+", "\u{e9}ab"), Some((1, 3)));
        assert_eq!(find("\\p{javaLowerCase}+", "ABc\u{e9}"), Some((2, 4)));
        // Named groups count as numbered groups.
        let p = RxProg::compile("(?<year>\\d{4})-(\\d\\d)").unwrap();
        assert_eq!(p.groups, 2);
        assert_eq!(p.group_names, vec![("year".to_string(), 1)]);
        // Peek's (kotlinx/ICU-style) Unicode word boundary pattern compiles
        // and finds the boundary before a word after a space.
        let w = "[\\w&&[^\\p{Mn}\\p{Me}\\p{Cf}\\x{FF9E}\\x{FF9F}\\x{1D16E}-\\x{1D172}]]";
        let m = format!("[\\p{{Mn}}\\p{{Me}}\\p{{Cf}}\\x{{FF9E}}\\x{{FF9F}}]");
        let pat = format!("(?:(?={w})(?<!{w}{m}*))");
        let _ = RxProg::compile(&pat).map_err(|e| e.to_string()).expect_err("unbounded lookbehind (Java rejects it too)");
        let pat = format!("(?:(?={w})(?<!{w}{m}{{0,8}}))");
        assert_eq!(find(&pat, "  hola"), Some((2, 2)));
    }

    #[test]
    fn groups_follow_java_semantics() {
        // ICS Browser UrlUtils.STRIP_URL_PATTERN (lazy group).
        assert_eq!(caps("^http://(.*?)/?$", "http://example.com/")[1].as_deref(), Some("example.com"));
        let c = caps("(?i)((?:http|https|file):\\/\\/|(?:inline|data|about|javascript):)(.*)", "HTTP://a.b/c");
        assert_eq!(c[1].as_deref(), Some("HTTP://"));
        assert_eq!(c[2].as_deref(), Some("a.b/c"));
        // Java \x{h...h} escapes, in and out of classes (Peek's y43).
        assert_eq!(caps("[\\t\\x{0B}\\x{2028}]+(\\x{41})", "\u{2028}\u{b}A")[1].as_deref(), Some("A"));
        assert!(RxProg::compile("\\x{}").is_err());
        // Unmatched optional group is null; non-capturing groups not counted.
        let c = caps("a(x)?(?:b)(c)", "abc");
        assert_eq!(RxProg::compile("a(x)?(?:b)(c)").unwrap().groups, 2);
        assert_eq!(c[1], None);
        assert_eq!(c[2].as_deref(), Some("c"));
    }
}

/// Rear flash LED as a torch (Samsung kernels expose
/// /sys/class/camera/flash/rear_flash; generic ones a torch LED).
fn write_torch(on: bool) -> bool {
    let v = if on { "1" } else { "0" };
    for p in ["/sys/class/camera/flash/rear_flash", "/sys/class/leds/torch-light0/brightness", "/sys/class/leds/flashlight/brightness"] {
        if std::fs::write(p, v).is_ok() {
            return true;
        }
    }
    false
}

/// Origen de `uptimeMillis`, `nanoTime` y compañía: el reloj monótono del
/// núcleo, como en Android. El código nativo de las apps lo lee directamente
/// y compara sus horas con las de Java; con un origen propio, una pulsación
/// parecía anterior a la página en la que se hizo.
fn kernel_boot() -> std::time::Instant {
    let now = std::time::Instant::now();
    #[cfg(unix)]
    {
        let mut t: libc::timespec = unsafe { std::mem::zeroed() };
        // SAFETY: `t` es memoria nuestra.
        if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) } == 0 {
            return now.checked_sub(std::time::Duration::new(t.tv_sec as u64, t.tv_nsec as u32)).unwrap_or(now);
        }
    }
    now
}
