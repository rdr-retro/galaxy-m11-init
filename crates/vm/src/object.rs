use super::*;
use crate::elems::Elems;

/// One central-directory entry of a parsed ZIP archive (compressed data
/// retained until its entry becomes current).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipRawEntry {
    pub name: String,
    pub method: u16,
    pub crc: u32,
    pub comp: Vec<u8>,
}

/// Metadata of an entry already written by a `ZipOutputStream` stub,
/// for the trailing central directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipOutEntry {
    pub name: String,
    pub crc: u32,
    pub size: u32,
    pub comp_size: u32,
    pub method: u16,
    pub offset: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapKind {
    UnmodifiableCollection,
    UnmodifiableList,
    UnmodifiableRandomAccessList,
    UnmodifiableSet,
    UnmodifiableMap,
    SynchronizedCollection,
    SynchronizedList,
    SynchronizedRandomAccessList,
    SynchronizedSet,
    SynchronizedMap,
}


/// Raw `ResStringPool` chunk backing the `android.content.res.StringBlock`
/// natives: the copied chunk bytes plus its parsed header fields. The
/// validation `ResStringPool::setTo` performs at construction has already
/// passed; per-string extent checks happen lazily in the accessors,
/// exactly where the C code performs them.
#[derive(Debug, Clone, PartialEq)]
pub struct RustStringPoolData {
    pub data: Vec<u8>,
    pub header_size: u32,
    pub chunk_size: u32,
    pub string_count: u32,
    pub style_count: u32,
    pub flags: u32,
    pub strings_start: u32,
    pub styles_start: u32,
}

/// Live TCP socket shared by a `java.net.Socket` and its
/// input/output stream objects.
#[derive(Clone)]
pub struct TcpSocketHandle(pub std::sync::Arc<std::sync::Mutex<Option<std::net::TcpStream>>>);
impl std::fmt::Debug for TcpSocketHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TcpSocketHandle")
    }
}
impl PartialEq for TcpSocketHandle {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ObjectKind {
    /// Live TCP connection (Socket + its streams share the handle).
    TcpSocket(TcpSocketHandle),
    /// java.util.zip.Deflater / Inflater.
    Zlib(crate::zlib::ZHandle),
    Ordinary,
    RustString(String),
    /// Lo que MessageDigest o Mac han recibido hasta ahora.
    DigestInput(Vec<u8>),
    PrintStream,
    ClassObject(String),
    /// Array object: element class/primitive descriptor (without the
    /// leading `[`) plus its elements, stored at their own width.
    Array { elem_type: String, elems: Elems },
    /// In-memory byte stream backing `java.io.InputStream` stubs
    /// (resource/classpath streams).
    InputStream { data: Vec<u8>, pos: usize },
    /// Growable byte buffer backing `java.io.ByteArrayOutputStream` stubs.
    ByteArrayOutputStream(Vec<u8>),
    /// Mutable character buffer backing `java.lang.StringBuilder` stubs.
    RustStringBuilder(String),
    RustAtomicInt(i32),
    RustAtomicLong(i64),
    RustAtomicBool(bool),
    /// Accumulated input bytes backing the `android.security`
    /// Md5/Sha1MessageDigest native contexts (the JNI heap ctx).
    RustMd5Digest(Vec<u8>),
    RustSha1Digest(Vec<u8>),
    /// Owned `ResStringPool` chunk behind a `StringBlock` native token
    /// (the JNI `ResStringPool*`); the token is this object's handle and
    /// stays reachable through the Java `mNative` int field, which the
    /// GC scans like any other field word.
    RustStringPool(RustStringPoolData),
    RustBlockingQueue(Vec<u32>),
    RustCountDownLatch(i32),
    RustScanner { text: String, delim: String, pos: usize },
    RustPriorityQueue(Vec<u32>),
    RustStringTokenizer { text: String, delimiters: String, return_delims: bool, pos: usize },
    /// 64-bit words plus Harmony `actualArrayLength` backing
    /// `java.util.BitSet` stubs (`words.len()` is the capacity).
    RustBitSet { words: Vec<u64>, actual: usize },
    /// Sorted key/value pairs plus comparator handle (0 = natural
    /// ordering) backing `java.util.TreeMap` stubs.
    RustTreeMap { entries: Vec<(u32, u32)>, comparator: u32 },
    /// Sorted deduped elements plus comparator handle (0 = natural
    /// ordering) backing `java.util.TreeSet` stubs.
    RustTreeSet { elems: Vec<u32>, comparator: u32 },
    /// Wrapped comparator handle (0 = natural) backing the
    /// `Collections$ReverseComparator[WithComparator]` stubs.
    RustReverseComparator(u32),
    /// org.json: valores Java en orden de inserción.
    RustJsonObject(Vec<(String, u32)>),
    RustJsonArray(Vec<u32>),
    RustJsonTokener(crate::json::Tokens),
    /// Ordinal-sorted entries plus the enum key type descriptor
    /// backing `java.util.EnumMap` stubs.
    RustEnumMap { key_type: String, entries: Vec<(u32, u32)> },
    /// Ordinal-sorted elements plus the enum element type descriptor
    /// backing `java.util.EnumSet` stubs.
    RustEnumSet { element_type: String, elems: Vec<u32> },
    /// Observer handles plus changed flag backing
    /// `java.util.Observable` stubs.
    RustObservable { observers: Vec<u32>, changed: bool },
    /// Output target + locale + closed flag backing
    /// `java.util.Formatter` stubs.
    RustFormatter { target: u32, locale: u32, closed: bool, last_io: u32 },
    RustMatrix([u32; 9]),
    /// SkPath backing store for the `android.graphics.Path` dex-native
    /// overlay: verbs (0=Move, 1=Line, 2=Quad, 3=Cubic, 4=Close) and
    /// points stored as `(f32 bits x, f32 bits y)` pairs so the kind
    /// stays `Eq`. `fill_type` is the Skia fill type (0=Winding).
    RustPath { verbs: Vec<u8>, pts: Vec<(u32, u32)>, fill_type: i32 },
    /// Canonical disjoint rect list backing `android.graphics.Region`
    /// `[left, top, right, bottom)` tuples sorted by (top, left),
    /// vertically merged over bands with identical x-spans.
    RustRegion(Vec<[i32; 4]>),
    /// Snapshot iterator state for `android.graphics.RegionIterator`.
    RustRegionIter { rects: Vec<[i32; 4]>, index: usize },
    /// Snapshot of the measured path (verbs + point bits, like
    /// `RustPath`) plus contour state backing the
    /// `android.graphics.PathMeasure` dex-native overlay. Segments are
    /// recomputed from the snapshot on each call, mirroring
    /// `SkPathMeasure`'s lazy per-contour build.
    RustPathMeasure { verbs: Vec<u8>, pts: Vec<(u32, u32)>, force_closed: bool, contour: usize },
    /// `SkPaint` backing store for the `android.graphics.Paint`
    /// dex-native overlay. Float fields are kept as bits so the kind
    /// stays `Eq`; handle fields hold the native-instance ints of the
    /// referenced shader/filter/effect objects (0 = none).
    RustPaint(PaintBits),
    /// `SkColorFilter` backing store for the `android.graphics.*ColorFilter`
    /// dex-native overlays; exactly one payload is present. Matrix entries
    /// are f32 bits so the kind stays `Eq`.
    RustColorFilter(ColorFilterBits),
    /// `SkShader` backing store for the gradient shader overlays
    /// (Linear/Radial/Sweep). Geometry floats are f32 bits; `local` is the
    /// SkShader local matrix, present only when non-identity (Skia stores
    /// a pointer only in that case).
    RustShader(ShaderBits),
    /// `SkXfermode` backing store: kind 0 = PorterDuff(mode in `a`),
    /// 1 = PixelXor(opColor in `a`), 2 = AvoidXfermode(color, tolerance,
    /// mode in `a`/`b`/`c`).
    RustXfermode { kind: i32, a: i32, b: i32, c: i32 },
    /// `SkPathEffect` backing store for the `android.graphics.*PathEffect`
    /// dex-native overlays. Floats are f32 bits; the PathDash shape is a
    /// snapshot of the source path (verbs + point bits), as Skia copies it.
    RustPathEffect(PathEffectBits),
    /// `SkMaskFilter` backing store for `BlurMaskFilter`/`EmbossMaskFilter`.
    /// Emboss direction is stored normalized and ambient/specular clamped
    /// to bytes, mirroring `SkEmbossMaskFilter::Light`.
    RustMaskFilter(MaskFilterBits),
    /// `SkLayerRasterizer` backing store: one `(paint snapshot, dx, dy)`
    /// entry per `addLayer` call (Skia copies the paint's mask fields).
    RustLayerRasterizer(Vec<(PaintBits, u32, u32)>),
    /// `SkPaintFlagsDrawFilter` backing store (flags already masked with
    /// `SkPaint::kAllFlags` by the JNI glue).
    RustDrawFilter { clear: i32, set: i32 },
    /// `Sk3DView` backing store for `android.graphics.Camera`: a stack of
    /// `SkMatrix3D` transforms (row-major 3x4, f32 bits) for save/restore.
    RustCamera(Vec<[u32; 12]>),
    /// `SkTypeface` handle backing store: family name (None = default),
    /// style bits (BOLD=1, ITALIC=2) and source file/asset path if any.
    RustTypeface { family: Option<String>, style: i32, file: Option<String> },
    /// `SkInterpolator` backing store: key frames (times/blends/values as
    /// bits), repeat count and mirror flag.
    RustInterpolator { elem: usize, frames: Vec<InterpFrame>, repeat: u32, mirror: bool },
    /// `SkBitmap` backing store for `android.graphics.Bitmap`: raw storage
    /// words per config (premultiplied ARGB_8888, packed RGB_565 /
    /// ARGB_4444, alpha bytes for ALPHA_8/Index8).
    RustBitmap(BitmapBits),
    RustCanvas(CanvasBits),
    RustPicture(PictureBits),
    /// `SkGIFMovie` backing store for `android.graphics.Movie`: parsed
    /// GIF frames (delays, transparency, raster indices in file order)
    /// plus `SkMovie` time state. `broken` mirrors a NULL `GifFileType*`
    /// (stamp matched but slurp failed): info reads as zeroes.
    RustMovie(MovieBits),
    /// `(observable, data)` pairs recorded by the `java.util.Observer`
    /// recording stub (test observers allocated as the bootstrap
    /// interface class itself; real dex observers dispatch to their
    /// own `update` implementations instead).
    RustObserverLog(Vec<(u32, u32)>),
    RustStringReader { text: String, pos: usize, mark: usize },
    /// UTF-16 units + cursor backing `java.io.CharArrayReader`.
    RustCharArrayReader { buf: Vec<u16>, pos: usize, count: usize, mark: Option<usize>, closed: bool },
    /// UTF-16 units backing `java.io.CharArrayWriter`.
    RustCharArrayWriter { buf: Vec<u16> },
    /// Drained inner bytes + pushback stack backing
    /// `java.io.PushbackInputStream` (`pb` pops from the end).
    RustPushbackInput { inner: u32, data: Vec<u8>, pos: usize, pb: Vec<u8>, cap: usize, closed: bool },
    /// Drained inner chars + pushback stack backing
    /// `java.io.PushbackReader`.
    RustPushbackReader { inner: u32, data: Vec<u32>, pos: usize, pb: Vec<u32>, cap: usize, closed: bool },
    RustInputStreamReader(u32),
    RustOutputStreamWriter(u32),
    RustBufferedReader { inner: u32, buf: Vec<char>, pos: usize },
    RustBufferedWriter { inner: u32, buf: Vec<u8> },
    RustRandomAccessFile { path: String, data: Vec<u8>, pos: usize },
    /// Boxed int backing `java.lang.Integer` stubs.
    BoxedInt(i32),
    /// Boxed byte backing `java.lang.Byte` stubs.
    BoxedByte(i8),
    /// Boxed short backing `java.lang.Short` stubs.
    BoxedShort(i16),
    /// Boxed long backing `java.lang.Long` stubs.
    BoxedLong(i64),
    /// Boxed boolean backing `java.lang.Boolean` stubs.
    BoxedBool(bool),
    /// Boxed float bits backing `java.lang.Float` stubs.
    BoxedFloat(u32),
    /// Boxed double bits backing `java.lang.Double` stubs.
    BoxedDouble(u64),
    /// Boxed char backing `java.lang.Character` stubs.
    BoxedChar(u16),
    /// Filesystem path backing `java.io.File` stubs (stored as given).
    RustFilePath(String),
    /// Host file backing `java.io.FileOutputStream` stubs (path only;
    /// bytes are appended to the real file on each write).
    HostFileOutput(std::path::PathBuf),
    RustDataOutputStream(u32),
    RustDataInputStream(u32),
    /// Element handles backing `java.util.ArrayList` stubs.
    RustArrayList(Vec<u32>),
    RustVector { elems: Vec<u32>, capacity: usize, increment: i32 },
    /// Deduped-by-`key_equals` element list backing `java.util.HashSet`.
    RustHashSet(Vec<u32>),
    /// Write-through view of a `[Ljava/lang/Object;` backing
    /// `java.util.Arrays$ArrayList` (the handle of the array).
    RustAsListArray(u32),
    /// Key/value handle pairs (insertion order) backing
    /// `java.util.HashMap` stubs.
    RustHashMap(Vec<(u32, u32)>),
    RustIdentityHashMap(Vec<(u32, u32)>),
    /// Snapshot cursor backing `java.util.Iterator` stubs.
    RustIterator { items: Vec<u32>, pos: usize, parent: Option<u32>, last: Option<usize>, unmodifiable: bool },
    /// Snapshot entries backing `java.util.HashMap$EntrySet` stubs.
    RustEntrySet(Vec<(u32, u32)>),
    /// Single entry backing `java.util.HashMap$Entry` stubs.
    RustMapEntry { key: u32, value: u32 },
    /// Buffering wrapper backing `java.io.BufferedOutputStream` stubs:
    /// bytes accumulate here and flush to the inner stream handle.
    RustBufferedOutput { inner: u32, buf: Vec<u8> },
    /// Target handle backing `java.io.PrintWriter` stubs.
    RustPrintWriter(u32),
    /// Entry backing `java.util.zip.ZipEntry` stubs.
    RustZipEntry {
        name: String,
        size: usize,
        comp_size: usize,
        crc: u32,
        method: u16,
    },
    /// Sequential reader backing `java.util.zip.ZipInputStream` stubs:
    /// parsed central directory plus the decompressed current entry.
    RustZipInput {
        entries: Vec<ZipRawEntry>,
        current: Option<usize>,
        data: Vec<u8>,
        pos: usize,
    },
    /// Writer backing `java.util.zip.ZipOutputStream` stubs: whole
    /// archive buffered until finish/close flush; the current entry
    /// keeps its ZipEntry method (0 stored, 8 deflated at close).
    RustZipOutput {
        inner: u32,
        out: Vec<u8>,
        entries: Vec<ZipOutEntry>,
        current: Option<(String, Vec<u8>, u16)>,
        finished: bool,
    },
    /// Running CRC32 state (pre-inversion) for `java.util.zip.CRC32`.
    RustCrc32(u32),
    /// Packed Adler-32 checksum for `java.util.zip.Adler32`.
    RustAdler32(u32),
    /// Decompressed bytes + cursor backing `java.util.zip.GZIPInputStream`.
    RustGzipInput { data: Vec<u8>, pos: usize },
    /// Buffered writer backing `java.util.zip.GZIPOutputStream`: plain
    /// bytes accumulate until finish/close emits header + raw deflate +
    /// CRC32/ISIZE trailer to the inner stream in one write.
    RustGzipOutput { inner: u32, buf: Vec<u8>, crc: u32, finished: bool },
    /// Epoch milliseconds backing `java.util.Date` stubs.
    RustDate(i64),
    /// Compiled regex backing `java.util.regex.Pattern` stubs.
    RustPattern { source: String, prog: RxProg },
    /// Match state backing `java.util.regex.Matcher` stubs.
    RustMatcher {
        /// Where `appendReplacement` resumes copying the input.
        append_pos: usize,
        prog: RxProg,
        text: Vec<char>,
        matched: Option<(usize, usize)>,
        next_search: usize,
    },
    /// Referent handle backing `java.lang.ref.WeakReference` stubs
    /// (no GC: the referent stays alive until clear()).
    RustWeakRef(u32),
    /// Per-instance value backing `java.lang.ThreadLocal` stubs
    /// (single-threaded model: one slot per ThreadLocal object).
    /// java.lang.ThreadLocal: (thread id, value) per thread that set or
    /// initialised it; a missing entry means initialValue() is due.
    RustThreadLocal(Vec<(u32, u32)>),
    /// Snapshot elements backing `HashMap$KeySet`/`HashMap$Values` views.
    RustCollectionView(Vec<u32>),
    /// Byte buffer + cursor backing the `android.os.Parcel` native
    /// overlay; `pos`/`size` are byte offsets (4-byte aligned writes).
    RustParcel {
        data: Vec<u8>,
        pos: usize,
        size: usize,
        capacity: usize,
        has_objects: bool,
        has_fds: bool,
    },
    /// Language/country/variant backing `java.util.Locale` stubs.
    RustLocale {
        lang: String,
        country: String,
        variant: String,
    },
    /// Epoch millis + zone offset backing `java.util.Calendar` stubs.
    RustCalendar { millis: i64, offset_min: i32 },
    /// Fixed-offset zone backing `java.util.TimeZone` stubs.
    RustTimeZone { id: String, offset_min: i32 },
    /// Bytes plus cursor backing `java.nio.ByteBuffer` and its typed
    /// views; `pos`/`limit` are in element units (`scale` bytes each).
    RustByteBuffer {
        data: crate::bytes::SharedBytes,
        pos: usize,
        limit: usize,
        le: bool,
        scale: usize,
    },
    /// Endianness backing `java.nio.ByteOrder` stubs.
    RustByteOrder(bool),
    /// Method/constructor identity backing `java.lang.reflect` stubs.
    RustReflectMethod {
        class_desc: String,
        name: String,
        sig: String,
        is_ctor: bool,
    },
    /// Field identity backing `java.lang.reflect.Field` stubs.
    RustReflectField {
        class_desc: String,
        name: String,
        type_desc: String,
    },
    RustRandom { seed: u64, gauss_spare: Option<u64> },
    RustUuid { msb: u64, lsb: u64 },
    RustBigInteger(crate::bigint::BigInt),
    RustCertificate(Box<crate::x509::X509Cert>),
    RustPublicKey(crate::x509::PublicKeyData),
    RustX500Principal { der: Vec<u8>, name: String },
    RustWrappedCollection { target: u32, kind: WrapKind },
    /// Invocation handler and interfaces backing `java.lang.reflect.Proxy` stubs.
    RustProxy { handler: u32, interfaces: Vec<u32> },
    /// java.time value storages: LocalDate = epoch day, LocalTime =
    /// nano-of-day, LocalDateTime = (epoch day, nano-of-day),
    /// Instant = (epoch second, nano), Duration = (seconds, nano),
    /// Period = (years, months, days).
    RustLocalDate(i64),
    RustLocalTime(i64),
    RustLocalDateTime(i64, i64),
    RustInstant(i64, i32),
    RustDuration(i64, i32),
    RustPeriod(i32, i32, i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaintBits {
    pub color: i32,
    pub flags: i32,
    pub style: i32,
    pub cap: i32,
    pub join: i32,
    pub align: i32,
    pub stroke_width: u32,
    pub miter: u32,
    pub text_size: u32,
    pub scale_x: u32,
    pub skew_x: u32,
    pub shader: u32,
    pub color_filter: u32,
    pub xfermode: u32,
    pub path_effect: u32,
    pub mask_filter: u32,
    pub typeface: u32,
    pub rasterizer: u32,
    pub shadow_radius: u32,
    pub shadow_dx: u32,
    pub shadow_dy: u32,
    pub shadow_color: i32,
}

impl PaintBits {
    pub fn new() -> Self {
        PaintBits {
            color: 0xff00_0000u32 as i32,
            flags: 0,
            style: 0,
            cap: 0,
            join: 0,
            align: 0,
            stroke_width: 0.0f32.to_bits(),
            miter: 4.0f32.to_bits(),
            text_size: 12.0f32.to_bits(),
            scale_x: 1.0f32.to_bits(),
            skew_x: 0.0f32.to_bits(),
            shader: 0,
            color_filter: 0,
            xfermode: 0,
            path_effect: 0,
            mask_filter: 0,
            typeface: 0,
            rasterizer: 0,
            shadow_radius: 0.0f32.to_bits(),
            shadow_dx: 0.0f32.to_bits(),
            shadow_dy: 0.0f32.to_bits(),
            shadow_color: 0,
        }
    }
}

impl Default for PaintBits {
    fn default() -> Self {
        PaintBits::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorFilterBits {
    pub matrix: Option<[u32; 20]>,
    pub mul_add: Option<(i32, i32)>,
    pub porter_duff: Option<(i32, i32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShaderGeom {
    Linear { x0: u32, y0: u32, x1: u32, y1: u32 },
    Radial { x: u32, y: u32, radius: u32 },
    Sweep { x: u32, y: u32 },
    /// `SkComposeShader`: shader handles plus either an xfermode handle
    /// (`porter_duff = -1`) or a PorterDuff mode int (`xfermode = 0`).
    Compose { shader_a: u32, shader_b: u32, xfermode: i32, porter_duff: i32 },
    /// `SkBitmapShader`: snapshot of the source bitmap pixels plus the
    /// per-axis tile modes (CLAMP=0, REPEAT=1, MIRROR=2).
    Bitmap { bits: BitmapBits, tile_x: i32, tile_y: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderBits {
    pub geom: ShaderGeom,
    pub colors: Vec<i32>,
    pub positions: Vec<u32>,
    pub tile: i32,
    pub local: Option<[u32; 9]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathEffectBits {
    Corner { radius: u32 },
    Dash { intervals: Vec<u32>, phase: u32 },
    Discrete { length: u32, deviation: u32 },
    Compose { outer: u32, inner: u32 },
    Sum { first: u32, second: u32 },
    PathDash { verbs: Vec<u8>, pts: Vec<(u32, u32)>, advance: u32, phase: u32, style: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaskFilterBits {
    Blur { radius: u32, style: i32 },
    Emboss { direction: [u32; 3], ambient: u32, specular: u32, blur_radius: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterpFrame {
    pub time: i32,
    pub blend: [u32; 4],
    pub values: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitmapBits {
    pub width: u32,
    pub height: u32,
    pub config: i32,
    pub opaque: bool,
    pub pixels: Vec<u32>,
}

/// Backing store for a raster `Canvas` native handle: the target bitmap
/// object (a `RustBitmap` handle, 0 for none), the current transform
/// (row-major 3x3, Skia layout), the clip as device-space rects
/// `[left, top, right, bottom)`, and the save stack of (ctm, clip) pairs.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasBits {
    pub bitmap: u32,
    /// `RustPicture` handle when this canvas is recording into a
    /// picture (0 for a direct raster target).
    pub picture: u32,
    pub ctm: [f32; 9],
    pub clip: Vec<[i32; 4]>,
    pub stack: Vec<([f32; 9], Vec<[i32; 4]>)>,
}

/// Snapshot of the paint state a recorded draw op needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintSnap {
    pub color: i32,
    pub style: i32,
    pub stroke_width: u32,
    /// PorterDuff mode int (SRC_OVER = 3 when the paint has no xfermode).
    pub mode: i32,
}

/// One recorded canvas draw operation (`Picture` playback replays these).
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasOp {
    pub ctm: [f32; 9],
    pub clip: Vec<[i32; 4]>,
    pub kind: CanvasOpKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CanvasOpKind {
    Fill { color: u32, mode: i32 },
    Paint { paint: PaintSnap },
    Rect { l: f32, t: f32, r: f32, b: f32, paint: PaintSnap },
    RoundRect { rect: [f32; 4], rx: f32, ry: f32, paint: PaintSnap },
    Circle { cx: f32, cy: f32, rad: f32, paint: PaintSnap },
    Oval { rect: [f32; 4], paint: PaintSnap },
    Arc { rect: [f32; 4], start: f32, sweep: f32, paint: PaintSnap },
    Line { x1: f32, y1: f32, x2: f32, y2: f32, paint: PaintSnap },
    Segments { segs: Vec<((f32, f32), (f32, f32))>, paint: PaintSnap },
    Path { subs: Vec<Vec<(f32, f32)>>, fill_type: i32, paint: PaintSnap },
    BitmapPoint { src: BitmapBits, x: f32, y: f32, mode: i32 },
    BitmapRect { src: BitmapBits, src_rect: [i32; 4], dst_rect: [f32; 4], mode: i32 },
    BitmapArray { colors: Vec<u32>, w: i32, h: i32, x: f32, y: f32, mode: i32 },
    BitmapMatrix { src: BitmapBits, matrix: [f32; 9], mode: i32 },
    NinePatch {
        src: BitmapBits,
        xdivs: Vec<i32>,
        ydivs: Vec<i32>,
        colors: Vec<u32>,
        dst: [f32; 4],
        paint: PaintSnap,
    },
    Picture { pic: PictureBits },
}

/// Backing store for a `Picture` native handle: recorded dimensions
/// and draw ops in picture space.
#[derive(Debug, Clone, PartialEq)]
pub struct PictureBits {
    pub width: i32,
    pub height: i32,
    pub ops: Vec<CanvasOp>,
    pub recording: bool,
}

/// One decoded GIF frame (`SavedImage`): delay in ms (first GCE),
/// transparency index (last GCE with the flag set, as in SkMovie),
/// interlace flag and palette indices in file (interlaced) row order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifFrameBits {
    pub delay_ms: i32,
    pub transparent: Option<u8>,
    pub interlace: bool,
    pub local_cmap: Vec<[u8; 3]>,
    pub raster: Vec<u8>,
}

/// `SkGIFMovie` state: logical screen size, global color map, frames
/// and the `SkMovie` current-time/frame selection state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovieBits {
    pub width: i32,
    pub height: i32,
    pub duration: i32,
    pub broken: bool,
    pub global_cmap: Vec<[u8; 3]>,
    pub frames: Vec<GifFrameBits>,
    pub curr: Option<usize>,
    /// `u32::MAX` = uninitialized sentinel (`UNINITIALIZED_MSEC`).
    pub curr_time: u32,
}

impl MovieBits {
    pub fn broken() -> Self {
        MovieBits {
            width: 0,
            height: 0,
            duration: 0,
            broken: true,
            global_cmap: Vec::new(),
            frames: Vec::new(),
            curr: None,
            curr_time: u32::MAX,
        }
    }

    /// `SkMovie::setTime` + `SkGIFMovie::onSetTime`: clamp to the
    /// duration, then pick the first frame whose cumulative delay
    /// reaches the time; report whether the frame changed. Running
    /// past the end always reports a change (the C++ post-loop path).
    pub fn set_time(&mut self, time: u32) -> bool {
        let t = time.min(self.duration as u32);
        if t == self.curr_time {
            return false;
        }
        self.curr_time = t;
        if self.broken {
            return false;
        }
        let mut acc: u32 = 0;
        for (i, f) in self.frames.iter().enumerate() {
            acc += f.delay_ms as u32;
            if acc >= t {
                let changed = self.curr != Some(i);
                self.curr = Some(i);
                return changed;
            }
        }
        self.curr = if self.frames.is_empty() {
            None
        } else {
            Some(self.frames.len() - 1)
        };
        true
    }

    /// `SkGIFMovie::onGetBitmap` reduced to drawable pixels: an
    /// ARGB_8888 `BitmapBits` (config 6; opaque entries are identical
    /// premultiplied/straight, the transparent index maps to 0).
    /// Returns None where Skia would fail and reset the bitmap.
    pub fn frame_bitmap(&mut self) -> Option<BitmapBits> {
        if self.curr_time == u32::MAX {
            self.set_time(0);
        }
        if self.broken || self.frames.is_empty() {
            return None;
        }
        let frame = self.frames[self.curr?].clone();
        // SkMovie prefers the global color map even when the frame
        // carries a local one.
        let cmap: &[[u8; 3]] = if !self.global_cmap.is_empty() {
            &self.global_cmap
        } else {
            &frame.local_cmap
        };
        if cmap.is_empty() {
            return None;
        }
        let (w, h) = (self.width.max(0) as usize, self.height.max(0) as usize);
        let mut indices = vec![0u8; w * h];
        let n = frame.raster.len().min(w * h);
        indices[..n].copy_from_slice(&frame.raster[..n]);
        // SkMovie deinterlaces based on gif->Image.Interlace, which
        // after DGifSlurp holds the LAST frame's flag.
        if self.frames.last().map(|f| f.interlace) == Some(true) {
            let src = indices.clone();
            let mut inp = 0usize;
            for &(start, step) in &[(0usize, 8usize), (4, 8), (2, 4), (1, 2)] {
                let mut row = start;
                while row < h {
                    indices[row * w..row * w + w].copy_from_slice(&src[inp..inp + w]);
                    inp += w;
                    row += step;
                }
            }
        }
        let pixels: Vec<u32> = indices
            .iter()
            .map(|&i| {
                if frame.transparent == Some(i) {
                    0
                } else {
                    match cmap.get(i as usize) {
                        Some([r, g, b]) => {
                            0xFF00_0000 | ((*r as u32) << 16) | ((*g as u32) << 8) | (*b as u32)
                        }
                        None => 0,
                    }
                }
            })
            .collect();
        Some(BitmapBits {
            width: self.width as u32,
            height: self.height as u32,
            config: 6,
            opaque: false,
            pixels,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub class: ClassName,
    pub fields: FieldMap,
    pub kind: ObjectKind,
    pub marked: bool,
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeFn {
    AndroidFrameworkFn,
    /// ASTEROID Éclair compatibility classes (eclair.rs).
    EclairFn,
    /// Package installation (installer.rs).
    InstallerFn,
    PrintStreamPrint,
    PrintStreamPrintln,
    PrintStreamFormat,
    ClassGetResourceAsStream,
    InputStreamRead,
    AtomicIntegerFn,
    AtomicLongFn,
    AtomicBooleanFn,
    UnsafeFn,
    AtomicRefFn,
    /// AtomicMarkableReference y AtomicStampedReference.
    AtomicPairFn,
    AtomicArrayFn,
    AtomicUpdaterFn,
    CountDownLatchInit,
    CountDownLatchFn,
    BlockingQueueInit,
    BlockingQueueFn,
    ExecutorFn,
    TimeUnitFn,
    LocalDateFn,
    LocalTimeFn,
    LocalDateTimeFn,
    InstantFn,
    DurationFn,
    PeriodFn,
    ScannerInit,
    ScannerFn,
    RuntimeFn,
    StackTraceElementFn,
    PriorityQueueInit,
    PriorityQueueFn,
    StringTokenizerInit,
    StringTokenizerFn,
    BitSetInit,
    BitSetFn,
    TreeMapInit,
    TreeMapFn,
    MapConditionalFn,
    TreeSetInit,
    TreeSetFn,
    ReverseComparatorFn,
    EnumMapInit,
    EnumMapFn,
    EnumSetFn,
    ClassGetEnumConstants,
    ObservableInit,
    ObservableFn,
    ObserverUpdate,
    FormatterInit,
    FormatterFn,
    ColorNativeFn,
    MatrixNativeFn,
    PathNativeFn,
    RegionNativeFn,
    RegionIterNativeFn,
    PathMeasureNativeFn,
    PaintNativeFn,
    PaintStaticNativeFn,
    ColorFilterNativeFn,
    ShaderNativeFn,
    XfermodeNativeFn,
    PathEffectNativeFn,
    ComposePathEffectNativeFn,
    SumPathEffectNativeFn,
    MaskFilterNativeFn,
    RasterizerNativeFn,
    DrawFilterNativeFn,
    CameraNativeFn,
    TypefaceNativeFn,
    InterpolatorNativeFn,
    BitmapNativeFn,
    BitmapFactoryNativeFn,
    PixelFormatNativeFn,
    Base64NativeFn,
    StatFsNativeFn,
    EventLogNativeFn,
    FileUtilsNativeFn,
    MessageDigestNativeFn,
    ProcessNativeFn,
    AndroidCharacterNativeFn,
    DebugNativeFn,
    VisibilityNativeFn,
    StringBlockNativeFn,
    GLUtilsNativeFn,
    SQLiteDebugNativeFn,
    ExecNativeFn,
    FileObserverNativeFn,
    CanvasNativeFn,
    NinePatchNativeFn,
    PictureNativeFn,
    MovieNativeFn,
    StringReaderInit,
    StringReaderFn,
    CharArrayReaderInit,
    CharArrayReaderFn,
    CharArrayWriterFn,
    PushbackInputInit,
    PushbackInputFn,
    PushbackReaderInit,
    PushbackReaderFn,
    InputStreamReaderInit,
    InputStreamReaderFn,
    OutputStreamWriterInit,
    OutputStreamWriterFn,
    FilterInputInit,
    FilterInputFn,
    FilterOutputInit,
    FilterOutputFn,
    BufferedReaderInit,
    BufferedReaderFn,
    BufferedWriterInit,
    BufferedWriterFn,
    DataInputStreamInit,
    DataInputStreamRead,
    DataInputStreamReadInt,
    DataInputStreamReadLong,
    DataInputStreamReadShort,
    DataInputStreamReadSmall,
    DataInputStreamReadUnsignedShort,
    DataInputStreamReadFloat,
    DataInputStreamReadDouble,
    DataInputStreamReadUTF,
    DataInputStreamReadFully,
    DataInputStreamAvailable,
    DataInputStreamClose,
    RandomAccessFileInit,
    RandomAccessFileRead,
    RandomAccessFileReadByte,
    RandomAccessFileWrite,
    RandomAccessFileLength,
    RandomAccessFileSetLength,
    RandomAccessFileClose,
    DataOutputStreamInit,
    DataOutputStreamWrite,
    DataOutputStreamWriteShort,
    DataOutputStreamWriteInt,
    DataOutputStreamWriteLong,
    DataOutputStreamWriteUTF,
    DataOutputStreamFlush,
    DataOutputStreamClose,
    ByteArrayOutputStreamInit,
    OutputStreamWriteArray,
    ByteArrayOutputStreamWrite,
    ByteArrayOutputStreamToString,
    ByteArrayOutputStreamToByteArray,
    ByteArrayOutputStreamSize,
    ByteArrayOutputStreamReset,
    ByteArrayOutputStreamWriteTo,
    StringLength,
    StringCharAt,
    StringEquals,
    StringIndexOf,
    StringSubstring,
    StringCodePointFn,
    StringConcat,
    StringToString,
    ObjectToString,
    StringBuilderInit,
    StringBuilderAppend,
    StringBuilderAppendChar,
    StringBuilderAppendInt,
    StringBuilderAppendBool,
    StringBuilderAppendObject,
    StringBuilderToString,
    ObjectInit,
    IntegerToString,
    IntegerValueOf,
    IntegerIntValue,
    LongToString,
    LongValueOf,
    LongLongValue,
    MathAbs,
    MathMin,
    MathMax,
    MathFloor,
    MathCeil,
    MathSqrt,
    FileInputStreamInit,
    FileOutputStreamInit,
    FileOutputStreamWrite,
    StreamClose,
    SystemArraycopy,
    ArrayListInit,
    ArrayListAdd,
    ArrayListAddAt,
    ArrayListGet,
    ArrayListSet,
    ArrayListRemoveAt,
    ArrayListRemoveObject,
    ArrayListContains,
    CollectionSize,
    CollectionIsEmpty,
    CollectionClear,
    HashMapInit,
    HashMapPut,
    HashMapGet,
    HashMapContainsKey,
    HashMapRemoveObject,
    IteratorHasNext,
    IteratorNext,
    IteratorRemove,
    ListIteratorFn,
    ListIteratorInit,
    ArrayListIterator,
    HashMapEntrySet,
    EntrySetIterator,
    MapEntryGetKey,
    MapEntryGetValue,
    MapEntrySetValue,
    BufferedInputInit,
    BufferedInputFn,
    BufferedOutputInit,
    BufferedOutputWrite,
    BufferedOutputFlush,
    BufferedOutputClose,
    MathTrig,
    MathNextFn,
    MathScaleFn,
    ObjectGetClass,
    ObjectHashCode,
    ObjectEquals,
    ClassForName,
    ClassGetName,
    SystemCurrentTimeMillis,
    SystemNanoTime,
    SystemIdentityHashCode,
    MathRandom,
    IntegerParseInt,
    IntegerValueOfString,
    LongParseLong,
    LongValueOfString,
    DoubleParseDouble,
    FloatParseFloat,
    BooleanValueOf,
    BooleanBooleanValue,
    BooleanToStringStatic,
    FloatValueOf,
    FloatFloatValue,
    DoubleValueOf,
    DoubleDoubleValue,
    BoxedInit,
    BoxedInstanceToString,
    BoxedStaticToString,
    ByteValueOf,
    ByteByteValue,
    ByteParseByte,
    ByteParseRadix,
    ByteValueOfString,
    ByteDecode,
    ShortValueOf,
    ShortShortValue,
    ShortParseShort,
    ShortParseRadix,
    ShortValueOfString,
    ShortDecode,
    NumberValue,
    BoxedStringInit,
    BoxedEquals,
    BoxedHashCode,
    BoxedStaticHashCode,
    BooleanParseString,
    BooleanLogicalFn,
    ByteShortCompareFn,
    StringGetBytes,
    StringInitBytes,
    StringInitString,
    StringInitChars,
    StringGetChars,
    StringLastIndexOf,
    StringBuilderAppendFloat,
    StringBuilderAppendLong,
    StringBuilderAppendDouble,
    StringBuilderAppendCharArray,
    StringBuilderAppendCharSequenceRange,
    StringBuilderLength,
    ByteArrayInputStreamInit,
    ArraysSort,
    ArraysBinarySearch,
    ArraysEquals,
    ArraysToString,
    ArraysHashCode,
    ArraysDeepToString,
    ArraysDeepHashCodeFn,
    ArraysCompareUnsignedFn,
    BoxedCompareTo,
    StringCompareTo,
    ZipEntryInit,
    ZipEntryGetName,
    ZipEntryGetSize,
    ZipEntryGetCompressedSize,
    ZipEntryGetCrc,
    ZipEntryIsDirectory,
    ZipEntryGetMethod,
    ZipEntrySetMethod,
    ZipInputInit,
    ZipGetNextEntry,
    ZipRead,
    ZipReadSingle,
    ZipCloseEntry,
    ZipOutputInit,
    ZipOutputPutNextEntry,
    ZipOutputWrite,
    ZipOutputCloseEntry,
    ZipOutputFinish,
    ZipOutputClose,
    Crc32Init,
    Crc32Update,
    Crc32GetValue,
    Crc32Reset,
    AdlerInit,
    AdlerUpdate,
    AdlerGetValue,
    AdlerReset,
    GzipInputInit,
    GzipRead,
    GzipReadSingle,
    GzipOutputInit,
    GzipWrite,
    GzipFinish,
    GzipOutputClose,
    LogPrintln,
    LogIsLoggable,
    FloatMathFn,
    FloatDoubleBitsFn,
    EnumInit,
    EnumName,
    EnumOrdinal,
    EnumToString,
    EnumValueOf,
    ArrayClone,
    ObjectClone,
    ObjectWait,
    ObjectNotify,
    ObjectNotifyAll,
    ThreadCurrentThread,
    ThreadSleep,
    ThreadYield,
    ThreadStart,
    ThreadJoin,
    SystemGc,
    ClassGetSuperclass,
    ClassIsInstance,
    StringValueOf,
    StringToCharArray,
    StringIntern,
    StringReplace,
    StringTrim,
    StringToLowerCase,
    StringToUpperCase,
    StringEqualsIgnoreCase,
    StringCompareToIgnoreCase,
    StringIsEmpty,
    StringContains,
    StringContentEquals,
    StringStartsWith,
    StringEndsWith,
    MathRound,
    RadixToString,
    StringBuilderSetCharAt,
    StringBuilderSetLength,
    StringBuilderCharAt,
    StringBuilderSubstring,
    StringBuilderInsert,
    StringBuilderDelete,
    StringBuilderDeleteCharAt,
    StringBuilderReverse,
    StringBuilderEnsureCapacity,
    StringBuilderGetChars,
    StringBuilderIndexOf,
    StringBuilderLastIndexOf,
    StringBuilderReplace,
    StringBuilderCapacity,
    StringHashCode,
    ArraysAsList,
    ArraysFill,
    ArraysCopyOf,
    ArraysCopyOfRange,
    ArraysDeepEquals,
    ArraysCompare,
    ArraysMismatch,
    ArraysListGet,
    ArraysListSet,
    ArraysListContains,
    ArraysListIterator,
    ArrayListToArray,
    ArrayListAddAll,
    ArrayListIndexOf,
    ArrayListLastIndexOf,
    HashSetInit,
    HashSetInitCollection,
    LinkedHashMapInit,
    IdentityHashMapInit,
    IdentityHashMapFn,
    LinkedHashMapFn,
    HashSetAdd,
    HashSetContains,
    HashSetRemove,
    HashSetIterator,
    HashSetRemoveAll,
    HashSetContainsAll,
    HashSetRetainAll,
    HashSetEquals,
    HashSetHashCode,
    CharInit,
    CharacterValueOf,
    CharacterFn,
    OptionalFn,
    FileInit,
    FileFn,
    StringSplit,
    PatternSyntaxInit,
    ThrowableInit,
    ThrowableFn,
    ParcelFn,
    MemoryFileNativeFn,
    BinderFn,
    StringWriterFn,
    PrintWriterFn,
    PairFn,
    CollectionsFn,
    SystemClockFn,
    SystemPropertiesFn,
    DateInit,
    DateFn,
    LinkedListFn,
    VectorFn,
    StackFn,
    ListInitFrom,
    MapInitFrom,
    MapKeysIterator,
    PropertiesFn,
    MapValuesIterator,
    HashtableContainsValue,
    CollectionContains,
    CollectionIterator,
    CollectionIndexOf,
    CollectionLastIndexOf,
    CollectionToArray,
    CollectionRemoveObject,
    StringReplaceAll,
    StringMatches,
    StringRegionMatches,
    StringFormat,
    StringFormattedFn,
    StringJoin,
    PatternFn,
    MatcherFn,
    SystemGetProperty,
    SystemSetProperty,
    SystemGetenv,
    SystemExit,
    SystemLoadLibrary,
    SystemSetOut,
    SystemSetErr,
    SystemGetSecurityManager,
    ThreadInit,
    ThreadFn,
    WeakRefInit,
    WeakRefFn,
    ThreadLocalFn,
    StreamAvailable,
    StreamReset,
    StreamMark,
    HashMapKeySet,
    HashMapValues,
    MapViewFn,
    HashMapPutAll,
    ObjectFinalize,
    LocaleInit,
    LocaleFn,
    CalendarFn,
    TimeZoneFn,
    ByteBufferFn,
    ByteOrderFn,
    ClassReflectFn,
    ReflectArrayFn,
    ReflectInvokeFn,
    ReflectFieldFn,
    UnsupportedOperation,
    AbstractAddAll,
    AbstractListAdd,
    AbstractListAddAll,
    RandomInit,
    RandomFn,
    UuidInit,
    UuidFn,
    SecureRandomFn,
    AccessControllerFn,
    BigIntegerFn,
    CertificateFn,
    MathSignumUlp,
    IntBitOps,
    LongBitOps,
    IntegerLongFn,
    RadixParseInt,
    RadixParseLong,
    IntegerDecode,
    LongDecode,
    WrappedCollectionFn,
    SubListFn,
    ZygoteInitMain,
    ZygoteInitPreload,
    ZygoteInitRunSelectLoop,
    ZygoteInitRegisterSocket,
    ServiceManagerGetService,
    ServiceManagerCheckService,
    ServiceManagerAddService,
    ServiceManagerListService,
    ThreadGroupInit,
    ThreadGroupGetParent,
    ThreadGroupGetName,
    ThreadGroupActiveCount,
    ThreadGroupEnumerate,
    ThreadGroupDestroy,
    ThreadGroupUncaught,
    BlockingDequeFn,
    ThreadGroupIsDestroyed,
    ArrayDequeFn,
    ProxyNewProxyInstance,
    ProxyGetInvocationHandler,
    InvocationHandlerInvoke,
    PackageFn,
    SecurityManagerFn,
    ClassLoaderFn,
    ProcessBuilderFn,
    RuntimePermissionFn,
    ReflectPermissionFn,
    ShutdownFn,
    ObjectStreamClassFn,
    ServiceLoaderFn,
    ObjectsRequireNonNullFn,
    ObjectsRequireNonNullMsgFn,
    ObjectsIsNullFn,
    ObjectsNonNullFn,
    ObjectsEqualsFn,
    ObjectsHashCodeFn,
    ObjectsToStringFn,
    ObjectsToStringDefaultFn,
    ObjectsRequireNonNullElseFn,
    ObjectsCheckIndexFn,
    ObjectsCheckFromIndexSizeFn,
    ObjectsCheckFromToIndexFn,
    ObjectsHashFn,
    StringRepeat,
    StringIsBlank,
    StringStrip,
    StringStripLeading,
    StringStripTrailing,
    StringIndent,
    StringStripIndent,
    StringTranslateEscapes,
    MathExactFn,
    TextUtilsFn,
    LogFn,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MethodKind {
    /// DEX bytecode plus index of the DEX it came from (multi-app:
    /// each installed package brings its own DEX; references in the
    /// bytecode resolve against that DEX, not the first app's).
    Code { code: std::sync::Arc<CodeItem>, dex: usize },
    Native(NativeFn),
    /// Declared in DEX without code (abstract or native); not yet backed.
    Abstract,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldInfo {
    pub name: String,
    pub type_desc: String,
    pub access_flags: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodInfo {
    pub name: String,
    pub signature: String,
    pub access_flags: u32,
    pub kind: MethodKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassInfo {
    pub descriptor: String,
    pub superclass: Option<String>,
    pub static_fields: Vec<FieldInfo>,
    pub instance_fields: Vec<FieldInfo>,
    pub methods: Vec<MethodInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    ReturnVoid,
    ReturnInt(i32),
    ReturnWide(i64),
    ReturnObject(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VmError {
    Decode(DecodeError),
    PcOutOfBounds { pc: usize, len: usize },
    RegisterOutOfBounds { reg: usize, pc: usize, regs: usize },
    BranchOutOfBounds { from: usize, offset: i32, target: i64 },
    BadIncomingCount { expected: usize, got: usize },
    Arithmetic(&'static str),
    UnsupportedOpcode { opcode: u8, pc: usize },
    StepLimitExceeded { limit: u64 },
    Dex(DexError),
    UnknownClass(String),
    NoSuchMethod(String),
    UnsatisfiedLink(String),
    NullPointer { pc: usize },
    BadHandle { handle: u32, pc: usize },
    ClassCast(String),
    NegativeArraySize(i32),
    ArrayIndexOutOfBounds { index: i32, len: usize, pc: usize },
    BadArrayDescriptor(String),
    UncaughtException(u32),
    FileNotFound(String),
    Io(String),
    NoSuchElement,
    NumberFormat(String),
    IllegalMonitorState,
    Interrupted,
    ClassNotFound(String),
    IllegalArgument(String),
    Runtime(String),
    PatternSyntax(String),
    EmptyStack,
    IllegalState(String),
    IndexOutOfBounds(String),
    Exit(i32),
    NoSuchField(String),
    Instantiation(String),
    IllegalAccess(String),
    BufferUnderflow,
    BufferOverflow,
    UnsupportedOperation,
    Security(String),
    FormatterClosed,
    /// Cooperative thread model: an inline worker thread called
    /// Object.wait() with no timeout and no work; it parks here and
    /// Thread.start unwinds it instead of spinning forever.
    ThreadParked,
    /// A framework native throws a checked/specific Java exception
    /// (descriptor, message), e.g. URISyntaxException or
    /// SQLiteDoneException, catchable by the app like on Dalvik.
    Throw(String, String),
}

impl From<DexError> for VmError {
    fn from(e: DexError) -> Self {
        VmError::Dex(e)
    }
}

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VmError::Decode(e) => write!(f, "decode error: {e}"),
            VmError::PcOutOfBounds { pc, len } => {
                write!(f, "pc {pc} out of bounds (code length {len})")
            }
            VmError::RegisterOutOfBounds { reg, pc, regs } => {
                write!(f, "register v{reg} at pc {pc} out of bounds (frame has {regs} registers)")
            }
            VmError::BranchOutOfBounds { from, offset, target } => {
                write!(f, "branch at {from} by {offset} -> {target} out of bounds")
            }
            VmError::BadIncomingCount { expected, got } => {
                write!(f, "expected {expected} incoming registers, got {got}")
            }
            VmError::Arithmetic(what) => write!(f, "java.lang.ArithmeticException: {what}"),
            VmError::UnsupportedOpcode { opcode, pc } => {
                write!(f, "unsupported opcode {} (0x{opcode:02x}) at pc {pc}", mnemonic(*opcode))
            }
            VmError::StepLimitExceeded { limit } => write!(f, "step limit {limit} exceeded"),
            VmError::Dex(e) => write!(f, "dex error: {e}"),
            VmError::UnknownClass(c) => write!(f, "unknown class {c}"),
            VmError::UnsatisfiedLink(m) => write!(f, "unsatisfied link: {m}"),
            VmError::NoSuchMethod(m) => write!(f, "no such method {m}"),
            VmError::NullPointer { pc } => write!(f, "null pointer dereference at pc {pc}"),
            VmError::BadHandle { handle, pc } => write!(f, "bad object handle {handle} at pc {pc}"),
            VmError::ClassCast(m) => write!(f, "java.lang.ClassCastException: {m}"),
            VmError::NegativeArraySize(n) => {
                write!(f, "java.lang.NegativeArraySizeException: {n}")
            }
            VmError::ArrayIndexOutOfBounds { index, len, pc } => {
                write!(f, "java.lang.ArrayIndexOutOfBoundsException: index {index} length {len} at pc {pc}")
            }
            VmError::BadArrayDescriptor(d) => write!(f, "bad array descriptor {d}"),
            VmError::UncaughtException(h) => write!(f, "uncaught exception (object #{h})"),
            VmError::FileNotFound(path) => write!(f, "java.io.FileNotFoundException: {path}"),
            VmError::Io(what) => write!(f, "java.io.IOException: {what}"),
            VmError::NoSuchElement => {
                write!(f, "java.util.NoSuchElementException")
            }
            VmError::NumberFormat(s) => {
                write!(f, "java.lang.NumberFormatException: {s}")
            }
            VmError::IllegalMonitorState => {
                write!(f, "java.lang.IllegalMonitorStateException")
            }
            VmError::Interrupted => {
                write!(f, "java.lang.InterruptedException")
            }
            VmError::ClassNotFound(n) => {
                write!(f, "java.lang.ClassNotFoundException: {n}")
            }
            VmError::IllegalArgument(s) => {
                write!(f, "java.lang.IllegalArgumentException: {s}")
            }
            VmError::Runtime(s) => {
                write!(f, "java.lang.RuntimeException: {s}")
            }
            VmError::PatternSyntax(s) => {
                write!(f, "java.util.regex.PatternSyntaxException: {s}")
            }
            VmError::EmptyStack => {
                write!(f, "java.util.EmptyStackException")
            }
            VmError::IllegalState(s) => {
                write!(f, "java.lang.IllegalStateException: {s}")
            }
            VmError::IndexOutOfBounds(s) => {
                write!(f, "java.lang.IndexOutOfBoundsException: {s}")
            }
            VmError::Exit(code) => {
                write!(f, "System.exit({code})")
            }
            VmError::BufferUnderflow => {
                write!(f, "java.nio.BufferUnderflowException")
            }
            VmError::BufferOverflow => {
                write!(f, "java.nio.BufferOverflowException")
            }
            VmError::UnsupportedOperation => {
                write!(f, "java.lang.UnsupportedOperationException")
            }
            VmError::NoSuchField(s) => {
                write!(f, "java.lang.NoSuchFieldException: {s}")
            }
            VmError::Instantiation(s) => {
                write!(f, "java.lang.InstantiationException: {s}")
            }
            VmError::IllegalAccess(s) => {
                write!(f, "java.lang.IllegalAccessException: {s}")
            }
            VmError::Security(s) => {
                write!(f, "java.lang.SecurityException: {s}")
            }
            VmError::ThreadParked => {
                write!(f, "inline worker thread parked in Object.wait() (cooperative model)")
            }
            VmError::FormatterClosed => {
                write!(f, "java.util.FormatterClosedException")
            }
            VmError::Throw(class, msg) => {
                let name = crate::spaces::java_name(&class);
                write!(f, "{name}: {msg}")
            }
        }
    }
}
impl std::error::Error for VmError {}

/// One activation frame. `result`/`result_wide` are where an invoke would
/// leave its return value (consumed by move-result*); `exception` backs
/// move-exception once exceptions are thrown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub regs: Vec<u32>,
    pub pc: usize,
    pub result: u32,
    pub result_wide: u64,
    pub exception: u32,
    pub code_len: usize,
}

impl Frame {
    pub fn new(code: &CodeItem, incoming: &[u32]) -> Result<Frame, VmError> {
        let n_regs = code.registers_size as usize;
        let n_ins = code.ins_size as usize;
        if incoming.len() != n_ins {
            return Err(VmError::BadIncomingCount { expected: n_ins, got: incoming.len() });
        }
        if n_ins > n_regs {
            return Err(VmError::BadIncomingCount { expected: n_regs, got: n_ins });
        }
        let mut regs = vec![0u32; n_regs];
        regs[n_regs - n_ins..].copy_from_slice(incoming);
        Ok(Frame { regs, pc: 0, result: 0, result_wide: 0, exception: 0, code_len: 0 })
    }

    pub fn get(&self, reg: usize, pc: usize) -> Result<u32, VmError> {
        self.regs.get(reg).copied().ok_or(VmError::RegisterOutOfBounds {
            reg,
            pc,
            regs: self.regs.len(),
        })
    }
    pub fn set(&mut self, reg: usize, val: u32, pc: usize) -> Result<(), VmError> {
        let n_regs = self.regs.len();
        let slot = self.regs.get_mut(reg).ok_or(VmError::RegisterOutOfBounds {
            reg,
            pc,
            regs: n_regs,
        })?;
        *slot = val;
        Ok(())
    }
    pub fn get_int(&self, reg: usize, pc: usize) -> Result<i32, VmError> {
        Ok(self.get(reg, pc)? as i32)
    }
    pub fn set_int(&mut self, reg: usize, val: i32, pc: usize) -> Result<(), VmError> {
        self.set(reg, val as u32, pc)
    }
    pub fn get_wide(&self, reg: usize, pc: usize) -> Result<i64, VmError> {
        let lo = self.get(reg, pc)? as u64;
        let hi = self.get(reg + 1, pc)? as u64;
        Ok(((hi << 32) | lo) as i64)
    }
    pub fn set_wide(&mut self, reg: usize, val: i64, pc: usize) -> Result<(), VmError> {
        self.set(reg, val as u32, pc)?;
        self.set(reg + 1, (val >> 32) as u32, pc)
    }
    pub fn get_float(&self, reg: usize, pc: usize) -> Result<f32, VmError> {
        Ok(f32::from_bits(self.get(reg, pc)?))
    }
    pub fn set_float(&mut self, reg: usize, val: f32, pc: usize) -> Result<(), VmError> {
        self.set(reg, val.to_bits(), pc)
    }
    pub fn get_double(&self, reg: usize, pc: usize) -> Result<f64, VmError> {
        Ok(f64::from_bits(self.get_wide(reg, pc)? as u64))
    }
    pub fn set_double(&mut self, reg: usize, val: f64, pc: usize) -> Result<(), VmError> {
        self.set_wide(reg, val.to_bits() as i64, pc)
    }
    pub fn branch(&mut self, from: usize, offset: i32) -> Result<(), VmError> {
        let target = from as i64 + offset as i64;
        if target < 0 || target > self.code_len as i64 {
            return Err(VmError::BranchOutOfBounds { from, offset, target });
        }
        self.pc = target as usize;
        Ok(())
    }
}

/// Field identity: (defining class, name, type descriptor).
pub type FieldKey = (String, String, String);

/// FxHash (rustc's hasher): the VM's internal tables are keyed by its
/// own handles and descriptors, so SipHash's flooding protection only
/// cost time on every field access.
#[derive(Default, Clone, Copy)]
pub struct FxHasher {
    hash: u64,
}

const FX_SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

impl FxHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(FX_SEED);
    }
}

impl std::hash::Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            self.add(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let rest = chunks.remainder();
        if !rest.is_empty() {
            let mut buf = [0u8; 8];
            buf[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(buf));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) { self.add(i as u64); }
    #[inline]
    fn write_u32(&mut self, i: u32) { self.add(i as u64); }
    #[inline]
    fn write_u64(&mut self, i: u64) { self.add(i); }
    #[inline]
    fn write_usize(&mut self, i: usize) { self.add(i as u64); }
    #[inline]
    // Los bits bajos eligen el hueco y tras multiplicar solo dependen de las
    // primeras letras: con miles de nombres cortos («LX/0aB;») chocarían todos.
    fn finish(&self) -> u64 { self.hash ^ self.hash >> 32 }
}

pub type FxBuild = std::hash::BuildHasherDefault<FxHasher>;
pub type FxMap<K, V> = HashMap<K, V, FxBuild>;
pub use crate::fields::{ClassName, FieldMap};


