//! Binary Android XML (AXML) and `resources.arsc` parsing, Android 2.x era.
//! Formats per AOSP `frameworks/base/include/utils/ResourceTypes.h`
//! (android-2.0_r1): ResChunk_header, ResStringPool, ResXMLTree,
//! ResTable. Only what opening an APK needs; unknown chunks are skipped,
//! malformed ones are errors, never silently faked.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResError {
    Truncated { what: &'static str, offset: usize },
    BadChunkType { expected: u16, got: u16 },
    BadStringPool(&'static str),
    StringIndexOutOfBounds(u32),
}

impl std::fmt::Display for ResError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ResError::Truncated { what, offset } => {
                write!(f, "{what} truncated at offset {offset}")
            }
            ResError::BadChunkType { expected, got } => {
                write!(f, "expected chunk type 0x{expected:04x}, got 0x{got:04x}")
            }
            ResError::BadStringPool(why) => write!(f, "bad string pool: {why}"),
            ResError::StringIndexOutOfBounds(i) => write!(f, "string index {i} out of bounds"),
        }
    }
}
impl std::error::Error for ResError {}

pub(crate) fn u16le(d: &[u8], off: usize, what: &'static str) -> Result<u16, ResError> {
    let b = d
        .get(off..off + 2)
        .ok_or(ResError::Truncated { what, offset: off })?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}
pub(crate) fn u32le(d: &[u8], off: usize, what: &'static str) -> Result<u32, ResError> {
    let b = d
        .get(off..off + 4)
        .ok_or(ResError::Truncated { what, offset: off })?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub const RES_STRING_POOL_TYPE: u16 = 0x0001;
pub const RES_TABLE_TYPE: u16 = 0x0002;
pub const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
const RES_XML_CDATA_TYPE: u16 = 0x0104;
const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;
const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
const RES_TABLE_TYPE_TYPE: u16 = 0x0201;
const RES_TABLE_TYPE_SPEC_TYPE: u16 = 0x0202;

const UTF8_FLAG: u32 = 1 << 8;
pub const NO_INDEX: u32 = 0xFFFF_FFFF;

/// ResStringPool: UTF-16 or UTF-8 strings, as written by aapt of the era.
#[derive(Debug, Clone, Default)]
pub struct StringPool {
    pub strings: Vec<String>,
}

impl StringPool {
    pub fn parse(data: &[u8], off: usize) -> Result<(StringPool, usize), ResError> {
        let chunk_type = u16le(data, off, "string pool header")?;
        if chunk_type != RES_STRING_POOL_TYPE {
            return Err(ResError::BadChunkType {
                expected: RES_STRING_POOL_TYPE,
                got: chunk_type,
            });
        }
        let header_size = u16le(data, off + 2, "string pool header")? as usize;
        let size = u32le(data, off + 4, "string pool header")? as usize;
        let count = u32le(data, off + 8, "string pool")? as usize;
        let flags = u32le(data, off + 16, "string pool")?;
        let strings_start = u32le(data, off + 20, "string pool")? as usize;
        if header_size < 28 || size < header_size || off + size > data.len() {
            return Err(ResError::BadStringPool("header/size out of range"));
        }
        let utf8 = flags & UTF8_FLAG != 0;
        let mut strings = Vec::with_capacity(count);
        for i in 0..count {
            let rel = u32le(data, off + header_size + i * 4, "string offsets")? as usize;
            let pos = off + strings_start + rel;
            strings.push(if utf8 {
                decode_utf8_string(data, pos)?
            } else {
                decode_utf16_string(data, pos)?
            });
        }
        Ok((StringPool { strings }, size))
    }

    pub fn get(&self, idx: u32) -> Result<Option<&str>, ResError> {
        if idx == NO_INDEX {
            return Ok(None);
        }
        self.strings
            .get(idx as usize)
            .map(|s| Some(s.as_str()))
            .ok_or(ResError::StringIndexOutOfBounds(idx))
    }
}

/// La misma tabla sin copiarla: cada texto se descodifica al pedirlo. Una
/// consulta de recursos usa uno o ninguno, y las tablas tienen miles.
#[derive(Clone, Copy, Default)]
struct PoolView<'a> { data: &'a [u8], offsets: usize, strings: usize, count: usize, utf8: bool }

impl<'a> PoolView<'a> {
    fn new(data: &'a [u8], off: usize) -> Option<PoolView<'a>> {
        if u16le(data, off, "string pool header").ok()? != RES_STRING_POOL_TYPE { return None; }
        let header_size = u16le(data, off + 2, "string pool header").ok()? as usize;
        let size = u32le(data, off + 4, "string pool header").ok()? as usize;
        if header_size < 28 || size < header_size || off + size > data.len() { return None; }
        Some(PoolView {
            data,
            offsets: off + header_size,
            strings: off + u32le(data, off + 20, "string pool").ok()? as usize,
            count: u32le(data, off + 8, "string pool").ok()? as usize,
            utf8: u32le(data, off + 16, "string pool").ok()? & UTF8_FLAG != 0,
        })
    }

    fn get(&self, idx: usize) -> Option<String> {
        if idx >= self.count { return None; }
        let pos = self.strings + u32le(self.data, self.offsets + idx * 4, "string offsets").ok()? as usize;
        if self.utf8 { decode_utf8_string(self.data, pos) } else { decode_utf16_string(self.data, pos) }.ok()
    }
}

fn decode_utf16_string(data: &[u8], mut pos: usize) -> Result<String, ResError> {
    // Length in UTF-16 code units; high bit set means a second u16 follows.
    let first = u16le(data, pos, "utf16 string length")? as usize;
    pos += 2;
    let len = if first & 0x8000 != 0 {
        let second = u16le(data, pos, "utf16 string length")? as usize;
        pos += 2;
        ((first & 0x7fff) << 16) | second
    } else {
        first
    };
    let mut units = Vec::with_capacity(len);
    for i in 0..len {
        units.push(u16le(data, pos + i * 2, "utf16 string")?);
    }
    Ok(String::from_utf16_lossy(&units))
}

fn decode_utf8_string(data: &[u8], mut pos: usize) -> Result<String, ResError> {
    // Two lengths (UTF-16 units, then UTF-8 bytes), each 1 or 2 bytes.
    let read_len = |data: &[u8], pos: &mut usize| -> Result<usize, ResError> {
        let first = *data.get(*pos).ok_or(ResError::Truncated {
            what: "utf8 string length",
            offset: *pos,
        })? as usize;
        *pos += 1;
        if first & 0x80 != 0 {
            let second = *data.get(*pos).ok_or(ResError::Truncated {
                what: "utf8 string length",
                offset: *pos,
            })? as usize;
            *pos += 1;
            Ok(((first & 0x7f) << 8) | second)
        } else {
            Ok(first)
        }
    };
    let _utf16_len = read_len(data, &mut pos)?;
    let byte_len = read_len(data, &mut pos)?;
    let bytes = data.get(pos..pos + byte_len).ok_or(ResError::Truncated {
        what: "utf8 string",
        offset: pos,
    })?;
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

/// One XML attribute with its typed value (Res_value).
#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    pub namespace: Option<String>,
    pub name: String,
    /// Resource id from the resource map, when the name maps to android.R.attr.
    pub resource_id: Option<u32>,
    pub raw_value: Option<String>,
    pub data_type: u8,
    pub data: u32,
}

impl Attribute {
    /// String value: raw string if present, else typed string pool index.
    pub fn as_string(&self, pool: &StringPool) -> Option<String> {
        if let Some(raw) = &self.raw_value {
            return Some(raw.clone());
        }
        if self.data_type == 0x03 {
            // TYPE_STRING
            return pool.get(self.data).ok().flatten().map(|s| s.to_string());
        }
        None
    }
    pub fn as_int(&self) -> Option<i32> {
        match self.data_type {
            0x10 | 0x11 => Some(self.data as i32), // int dec / hex
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        if self.data_type == 0x12 {
            Some(self.data != 0)
        } else {
            None
        }
    }
    /// Dimension in px at density 1 (dp/sp/pt/in/mm converted, px as-is).
    pub fn as_dimension_px(&self) -> Option<f32> {
        self.as_dimension_px_density(1.0)
    }
    /// Dimension in px at `density`: dp/sp scale with density,
    /// pt/in/mm via xdpi = density*160, px as-is.
    pub fn as_dimension_px_density(&self, density: f32) -> Option<f32> {
        if self.data_type != 0x05 {
            return None;
        }
        Some(complex_to_float(self.data) * dimension_unit_scale(self.data & 0x0f, density))
    }
    /// Raw dimension value + unit (0 px, 1 dp, 2 sp, 3 pt, 4 in,
    /// 5 mm), for textSize where sp must stay sp in the node.
    pub fn as_dimension_raw(&self) -> Option<(f32, u32)> {
        if self.data_type != 0x05 {
            return None;
        }
        Some((complex_to_float(self.data), self.data & 0x0f))
    }
    pub fn as_float(&self) -> Option<f32> {
        if self.data_type == 0x04 {
            Some(f32::from_bits(self.data))
        } else {
            None
        }
    }
    /// Color value (TYPE_INT_COLOR_*), normalized to ARGB.
    pub fn as_color(&self) -> Option<u32> {
        match self.data_type {
            0x1c | 0x1d => Some(self.data),
            0x1e => Some(0xff00_0000 | self.data),
            0x1f => {
                let a = (self.data >> 12) & 0xf;
                let r = (self.data >> 8) & 0xf;
                let g = (self.data >> 4) & 0xf;
                let b = self.data & 0xf;
                Some((a * 17) << 24 | (r * 17) << 16 | (g * 17) << 8 | (b * 17))
            }
            _ => None,
        }
    }
    pub fn as_reference(&self) -> Option<u32> {
        if self.data_type == 0x01 {
            Some(self.data)
        } else {
            None
        }
    }
    /// Theme attribute reference (?attr/...), TYPE_ATTRIBUTE.
    pub fn as_attribute(&self) -> Option<u32> {
        if self.data_type == 0x02 {
            Some(self.data)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub name: String,
    pub attributes: Vec<Attribute>,
    pub children: Vec<Element>,
    /// Text content (CDATA chunk) directly inside this element.
    pub text: Option<String>,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&Attribute> {
        self.attributes.iter().find(|a| a.name == name)
    }
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }
}

/// Parse a binary XML document (AndroidManifest.xml inside an APK).
/// Returns the root element and the document string pool.
pub fn parse_axml(data: &[u8]) -> Result<(Element, StringPool), ResError> {
    let chunk_type = u16le(data, 0, "xml header")?;
    if chunk_type != RES_XML_TYPE {
        return Err(ResError::BadChunkType {
            expected: RES_XML_TYPE,
            got: chunk_type,
        });
    }
    let header_size = u16le(data, 2, "xml header")? as usize;
    let total_size = u32le(data, 4, "xml header")? as usize;
    let end = total_size.min(data.len());
    let mut pos = header_size;
    let mut pool = StringPool::default();
    let mut resource_map: Vec<u32> = Vec::new();
    let mut stack: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;

    while pos + 8 <= end {
        let ctype = u16le(data, pos, "xml chunk")?;
        let cheader = u16le(data, pos + 2, "xml chunk")? as usize;
        let csize = u32le(data, pos + 4, "xml chunk")? as usize;
        if csize < 8 || pos + csize > data.len() {
            return Err(ResError::Truncated {
                what: "xml chunk",
                offset: pos,
            });
        }
        match ctype {
            RES_STRING_POOL_TYPE => {
                let (p, _) = StringPool::parse(data, pos)?;
                pool = p;
            }
            RES_XML_RESOURCE_MAP_TYPE => {
                let count = (csize - cheader) / 4;
                resource_map.clear();
                for i in 0..count {
                    resource_map.push(u32le(data, pos + cheader + i * 4, "resource map")?);
                }
            }
            RES_XML_START_ELEMENT_TYPE => {
                // ResXMLTree_node (16) + ResXMLTree_attrExt (20)
                let name_idx = u32le(data, pos + 20, "start element")?;
                let name = pool
                    .get(name_idx)?
                    .ok_or(ResError::BadStringPool("element without name"))?
                    .to_string();
                let attribute_start = u16le(data, pos + 24, "start element")? as usize;
                let attribute_size = u16le(data, pos + 26, "start element")? as usize;
                let attribute_count = u16le(data, pos + 28, "start element")? as usize;
                let attrs_base = pos + 16 + attribute_start;
                let mut attributes = Vec::with_capacity(attribute_count);
                for i in 0..attribute_count {
                    let aoff = attrs_base + i * attribute_size;
                    let ns_idx = u32le(data, aoff, "attribute")?;
                    let aname_idx = u32le(data, aoff + 4, "attribute")?;
                    let raw_idx = u32le(data, aoff + 8, "attribute")?;
                    // Res_value at +12: size u16, res0 u8, dataType u8, data u32
                    let data_type = *data.get(aoff + 15).ok_or(ResError::Truncated {
                        what: "attribute value",
                        offset: aoff,
                    })?;
                    let adata = u32le(data, aoff + 16, "attribute value")?;
                    let resource_id = resource_map.get(aname_idx as usize).copied();
                    let mut aname = pool
                        .get(aname_idx)?
                        .ok_or(ResError::BadStringPool("attribute without name"))?
                        .to_string();
                    // Shrunk APKs drop attribute names and keep only the
                    // resource map: recover android:* names from the id.
                    if aname.is_empty() {
                        if let Some(n) = resource_id.and_then(crate::android_attrs::android_attr_by_id) {
                            aname = n.to_string();
                        }
                    }
                    attributes.push(Attribute {
                        namespace: pool.get(ns_idx)?.map(|s| s.to_string()),
                        name: aname,
                        resource_id,
                        raw_value: pool.get(raw_idx)?.map(|s| s.to_string()),
                        data_type,
                        data: adata,
                    });
                }
                stack.push(Element {
                    name,
                    attributes,
                    children: Vec::new(),
                    text: None,
                });
            }
            RES_XML_END_ELEMENT_TYPE => {
                if let Some(done) = stack.pop() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(done);
                    } else {
                        root = Some(done);
                    }
                }
            }
            RES_XML_CDATA_TYPE => {
                // ResXMLTree_node (16) + ResXMLTree_cdataExt: data string
                // index at +16, then a Res_value. This is the element's
                // text content (e.g. <int name="x">123</int> in
                // mms_config.xml); XmlPullParser reports it as TEXT.
                let idx = u32le(data, pos + 16, "cdata")?;
                if let Some(text) = pool.get(idx)? {
                    if let Some(top) = stack.last_mut() {
                        top.text = Some(text.to_string());
                    }
                }
            }
            _ => {} // namespaces: not needed to open an APK
        }
        pos += csize;
    }
    let root = root.ok_or(ResError::BadStringPool("no root element"))?;
    Ok((root, pool))
}

/// Minimal `resources.arsc`: global string pool plus package/type/entry
/// counts, and string-resource resolution by id (0xPPTTEEEE) for the
/// common case of a plain string value. Complex (bag) values return None.
#[derive(Debug, Clone, Default)]
pub struct ResourceTable {
    pub global_strings: Vec<String>,
    pub packages: Vec<PackageInfo>,
}

#[derive(Debug, Clone, Default)]
pub struct PackageInfo {
    pub id: u32,
    pub name: String,
    pub type_count: usize,
    pub entry_count: usize,
}

pub fn parse_arsc(data: &[u8]) -> Result<ResourceTable, ResError> {
    let chunk_type = u16le(data, 0, "arsc header")?;
    if chunk_type != RES_TABLE_TYPE {
        return Err(ResError::BadChunkType {
            expected: RES_TABLE_TYPE,
            got: chunk_type,
        });
    }
    let header_size = u16le(data, 2, "arsc header")? as usize;
    let total_size = (u32le(data, 4, "arsc header")? as usize).min(data.len());
    let mut table = ResourceTable::default();
    let mut pos = header_size;
    while pos + 8 <= total_size {
        let ctype = u16le(data, pos, "arsc chunk")?;
        let csize = u32le(data, pos + 4, "arsc chunk")? as usize;
        if csize < 8 || pos + csize > data.len() {
            return Err(ResError::Truncated {
                what: "arsc chunk",
                offset: pos,
            });
        }
        match ctype {
            RES_STRING_POOL_TYPE => {
                let (pool, _) = StringPool::parse(data, pos)?;
                table.global_strings = pool.strings;
            }
            RES_TABLE_PACKAGE_TYPE => {
                table.packages.push(parse_package(data, pos, csize)?);
            }
            _ => {}
        }
        pos += csize;
    }
    Ok(table)
}

fn parse_package(data: &[u8], off: usize, size: usize) -> Result<PackageInfo, ResError> {
    // ResTable_package: header(8) id u32, name char16[128], typeStrings u32,
    // lastPublicType u32, keyStrings u32, lastPublicKey u32
    let header_size = u16le(data, off + 2, "package header")? as usize;
    let id = u32le(data, off + 8, "package id")?;
    let mut name_units = Vec::new();
    for i in 0..128 {
        let u = u16le(data, off + 12 + i * 2, "package name")?;
        if u == 0 {
            break;
        }
        name_units.push(u);
    }
    let mut info = PackageInfo {
        id,
        name: String::from_utf16_lossy(&name_units),
        ..Default::default()
    };
    let mut pos = off + header_size;
    let end = off + size;
    while pos + 8 <= end {
        let ctype = u16le(data, pos, "package chunk")?;
        let csize = u32le(data, pos + 4, "package chunk")? as usize;
        if csize < 8 || pos + csize > data.len() {
            return Err(ResError::Truncated {
                what: "package chunk",
                offset: pos,
            });
        }
        match ctype {
            RES_TABLE_TYPE_SPEC_TYPE => info.type_count += 1,
            RES_TABLE_TYPE_TYPE => {
                // ResTable_type: header(8) id u8 flags u8 reserved u16
                // entryCount u32 entriesStart u32 config...
                let entry_count = u32le(data, pos + 12, "type entry count")? as usize;
                info.entry_count += entry_count;
            }
            _ => {}
        }
        pos += csize;
    }
    Ok(info)
}

/// A typed resource value from resources.arsc (Res_value), with the
/// string resolved when the type is TYPE_STRING.
#[derive(Debug, Clone, PartialEq)]
pub struct TypedValue {
    /// Densidad (dpi) de la carpeta de la que sale: 0 = sin indicar.
    pub density: u16,
    pub data_type: u8,
    pub data: u32,
    pub string: Option<String>,
}

/// Resolve a plain string resource (id 0xPPTTEEEE) from raw arsc bytes.
pub fn resolve_string_in(data: &[u8], res_id: u32) -> Option<String> {
    let mut id = res_id;
    // Un texto puede apuntar a otro (`<string name="a">@string/b</string>`).
    for _ in 0..8 {
        let v = resolve_value_in(data, id)?;
        if v.string.is_some() || v.data_type != 0x01 || v.data == 0 {
            return v.string;
        }
        id = v.data;
    }
    None
}

/// Resolve any plain (non-bag) typed resource value by id.
/// Walks package -> type chunks -> entry offsets. Returns None for
/// bags, missing ids, or malformed tables (never guesses).
pub fn resolve_value_in(data: &[u8], res_id: u32) -> Option<TypedValue> {
    resolve_value_for_dpi(data, res_id, 160)
}

/// Device configuration resources are selected for.
/// Legacy (Android 2-4 apps) keeps the historical mdpi-leaning score;
/// modern apps (Android 17 profile) use AOSP's ResTable_config rules:
/// qualifiers that do not fit the device are rejected and the most
/// specific remaining config wins (sw/w/h dp, -vNN, density...).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResConfig {
    pub modern: bool,
    pub dpi: u16,
    pub sdk: u16,
    /// Modo oscuro (recursos -night).
    pub night: bool,
    /// Idioma español; si no, inglés.
    pub spanish: bool,
}

impl ResConfig {
    pub const fn legacy(dpi: u16) -> ResConfig {
        ResConfig { modern: false, dpi, sdk: 8, night: false, spanish: false }
    }
}

/// Screen size in dp (width, height of the app area), shared by every
/// package of the process: values-h600dp / layout-sw360dp selection.
static SCREEN_DP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_screen_dp(width_dp: u16, height_dp: u16) {
    SCREEN_DP.store(((width_dp as u32) << 16) | height_dp as u32, std::sync::atomic::Ordering::Relaxed);
}

pub fn screen_dp() -> (u16, u16) {
    let v = SCREEN_DP.load(std::sync::atomic::Ordering::Relaxed);
    if v == 0 { (360, 640) } else { ((v >> 16) as u16, v as u16) }
}

/// AOSP-style preference key of a config for the device, or None
/// when one of its qualifiers does not match (ResTable_config::match).
/// Keys compare lexicographically, bigger = better, following the
/// precedence of ResTable_config::isBetterThan.
fn config_key_modern(data: &[u8], pos: usize, cfg: &ResConfig) -> Option<[i64; 12]> {
    let c = pos + 20;
    let size = u32le(data, c, "config size").ok()? as usize;
    let b = |o: usize| -> u8 { if o < size { *data.get(c + o).unwrap_or(&0) } else { 0 } };
    let w = |o: usize| -> u16 { if o + 1 < size { u16le(data, c + o, "cfg").unwrap_or(0) } else { 0 } };
    let (scr_w, scr_h) = screen_dp();
    let dev_sw = scr_w.min(scr_h);
    // mcc/mnc: no SIM.
    if w(4) != 0 || w(6) != 0 {
        return None;
    }
    // Locale: the device speaks English; other languages are only a
    // last resort (never chosen over the default).
    let lang = [b(8), b(9)];
    // Otra región del inglés (en-GB, o los idiomas de prueba en-XA y ar-XB)
    // no sustituye al texto por defecto.
    let locale = match (&lang, &[b(10), b(11)]) {
        ([0, 0], _) => 1,
        (b"es", [0, 0]) if cfg.spanish => 2,
        (b"en", [0, 0]) if !cfg.spanish => 2,
        (b"en", b"US") if !cfg.spanish => 3,
        _ => return None,
    };
    let orientation = b(12);
    if orientation != 0 && orientation != if scr_w > scr_h { 2 } else { 1 } {
        return None;
    }
    let touch = b(13);
    if touch == 1 {
        return None;
    }
    let keyboard = b(16);
    if keyboard > 1 {
        return None;
    }
    let navigation = b(17);
    if navigation > 1 {
        return None;
    }
    let sdk = w(24);
    if sdk > cfg.sdk {
        return None;
    }
    let layout = b(28);
    let layout_size = layout & 0x0f;
    // DisplayContent.reduceConfigLayout: normal, large o xlarge.
    let dev_size = match (dev_sw, scr_w.max(scr_h)) {
        (720.., 960..) => 4,
        (480.., 640..) => 3,
        _ => 2,
    };
    if layout_size > dev_size {
        return None;
    }
    let layout_long = (layout & 0x30) >> 4; // 0 any, 1 notlong, 2 long
    if (layout & 0xc0) == 0x80 {
        return None; // ldrtl
    }
    let ui = b(29);
    let ui_type = ui & 0x0f;
    if ui_type > 1 {
        return None; // desk/car/tv/appliance/watch/vr
    }
    let night = (ui & 0x30) >> 4;
    if night == if cfg.night { 1 } else { 2 } {
        return None;
    }
    let sw = w(30);
    if sw > dev_sw {
        return None;
    }
    let wdp = w(32);
    let hdp = w(34);
    if wdp > scr_w || hdp > scr_h {
        return None;
    }
    let layout2 = b(48);
    if layout2 & 0x03 == 2 {
        return None; // round
    }
    let color = b(49);
    if color & 0x03 == 2 || color & 0x0c == 8 {
        return None; // wide color gamut / HDR
    }
    let density = w(14);
    let req = cfg.dpi.max(1) as i64;
    let d = if density == 0 { 160 } else { density as i64 };
    let density_key = match density {
        0xfffe => 3_000_000,               // anydpi (vector): always best
        0xffff => 999_999,                 // nodpi: matches, rarely preferred
        _ if d == req => 2_500_000,
        _ if d > req => 2_000_000 - (d - req), // scale down from the closest higher
        _ => 1_000_000 + d,                // else the highest lower one
    };
    Some([
        locale,
        sw as i64,
        wdp as i64,
        hdp as i64,
        layout_size as i64,
        if layout_long == 2 { 1 } else { 0 },
        orientation as i64,
        ui_type as i64,
        night as i64,
        density_key,
        touch as i64,
        sdk as i64,
    ])
}

/// Score of a config for `cfg` (bigger is better); i64::MIN = no match.
fn config_rank(data: &[u8], pos: usize, cfg: &ResConfig) -> Option<[i64; 12]> {
    if cfg.modern {
        config_key_modern(data, pos, cfg)
    } else {
        let mut k = [0i64; 12];
        k[0] = config_score(data, pos, cfg.dpi) as i64;
        Some(k)
    }
}

pub(crate) fn resolve_value_for_dpi(data: &[u8], res_id: u32, dpi: u16) -> Option<TypedValue> {
    resolve_value_cfg(data, res_id, &ResConfig::legacy(dpi))
}

pub(crate) fn resolve_value_cfg(data: &[u8], res_id: u32, cfg: &ResConfig) -> Option<TypedValue> {
    let pkg_id = res_id >> 24;
    let type_id = ((res_id >> 16) & 0xff) as u8;
    let entry_idx = (res_id & 0xffff) as usize;
    let header_size = u16le(data, 2, "arsc").ok()? as usize;
    let total = (u32le(data, 4, "arsc").ok()? as usize).min(data.len());
    let mut global = PoolView::default();
    let mut pos = header_size;
    while pos + 8 <= total {
        let ctype = u16le(data, pos, "arsc chunk").ok()?;
        let csize = u32le(data, pos + 4, "arsc chunk").ok()? as usize;
        if csize < 8 || pos + csize > data.len() {
            return None;
        }
        match ctype {
            RES_STRING_POOL_TYPE => {
                global = PoolView::new(data, pos)?;
            }
            RES_TABLE_PACKAGE_TYPE if u32le(data, pos + 8, "package id").ok()? == pkg_id => {
                if let Some(v) = resolve_in_package(data, pos, csize, type_id, entry_idx, &global, cfg) {
                    return Some(v);
                }
            }
            _ => {}
        }
        pos += csize;
    }
    None
}

/// Score a ResTable_type config for our device: mdpi (160) by default,
/// portrait, 320x480, SDK 8 (Froyo), default locale. Higher wins.
/// Config layout after ResTable_type header fields: config starts
/// at +20, size u32, then mcc/mnc, language, country, orientation,
/// touchscreen, density u16 at config+14, keyboard etc., sdkVersion
/// u16 at config+24 (when config size allows).
fn config_score(data: &[u8], pos: usize, dpi: u16) -> i32 {
    let cfg = pos + 20;
    let size = u32le(data, cfg, "config size").unwrap_or(0) as usize;
    if size < 28 { return 0; }
    let mut score = 0i32;
    let lang = data.get(cfg+8..cfg+10).unwrap_or(&[]);
    if lang == [0,0] { score += 40; } else if lang == b"es" { score += 30; } else if lang == b"en" { score += 20; } else { score -= 50; }
    let orientation = *data.get(cfg+12).unwrap_or(&0);
    if orientation == 0 { score += 10; } else if orientation == 1 { score += 30; } else { score -= 60; }
    let density = u16le(data, cfg+14, "density").unwrap_or(0);
    // Prefer exact icon artwork, retaining the existing fallback order.
    score += match density {
        d if d == dpi => 50,
        160 => 40, 120 => 35, 240 => 30, 0 => 20, 320 => 10, 480 => 0,
        _ => 5,
    };
    if size >= 32 {
        let sdk = u16le(data, cfg+24, "sdk").unwrap_or(0);
        if sdk == 0 { score += 10; } else if sdk <= 8 { score += 20; } else if sdk <= 10 { score += 5; } else { score -= 40; }
    }
    score
}

fn resolve_in_package(
    data: &[u8],
    off: usize,
    size: usize,
    type_id: u8,
    entry_idx: usize,
    global: &PoolView,
    cfg: &ResConfig,
) -> Option<TypedValue> {
    let header_size = u16le(data, off + 2, "package").ok()? as usize;
    let mut pos = off + header_size;
    let end = off + size;
    let mut best: Option<([i64; 12], TypedValue)> = None;
    while pos + 8 <= end {
        let ctype = u16le(data, pos, "package chunk").ok()?;
        let csize = u32le(data, pos + 4, "package chunk").ok()? as usize;
        if csize < 8 || pos + csize > data.len() {
            return best.map(|(_, v)| v);
        }
        if ctype == RES_TABLE_TYPE_TYPE {
            let id = *data.get(pos + 8)?;
            if id == type_id {
                let entries_start = u32le(data, pos + 16, "type").ok()? as usize;
                {
                    if let Some(rel) = type_entry_rel(data, pos, entry_idx) {
                        {
                            let eoff = pos + entries_start + rel;
                            if let Ok(eflags) = u16le(data, eoff + 2, "entry") {
                                if eflags & 0x0001 == 0 {
                                    // FLAG_COMPACT: type in the flags' high byte, data inline.
                                    let (dtype, ddata) = if eflags & 0x0008 != 0 {
                                        ((eflags >> 8) as u8 as u32, u32le(data, eoff + 4, "compact value"))
                                    } else {
                                        (data.get(eoff + 8 + 3).copied().map(|v| v as u32).unwrap_or(u32::MAX), u32le(data, eoff + 8 + 4, "entry value"))
                                    };
                                    if let (Some(dtype), Ok(ddata)) = ((dtype != u32::MAX).then_some(dtype as u8), ddata) {
                                        let Some(score) = config_rank(data, pos, cfg) else { pos += csize; continue; };
                                        if best.as_ref().map(|(bs, _)| score > *bs).unwrap_or(true) {
                                            best = Some((score, TypedValue {
                                                density: u16le(data, pos + 34, "density").unwrap_or(0),
                                                data_type: dtype,
                                                data: ddata,
                                                string: if dtype == 0x03 { global.get(ddata as usize) } else { None },
                                            }));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        pos += csize;
    }
    best.map(|(_, v)| v)
}

/// Offset of entry `entry_idx` relative to the type chunk's entries
/// start, honouring the Android 13+ type chunk flags aapt2 emits for
/// modern apps: FLAG_SPARSE (sorted (index, offset/4) u16 pairs) and
/// FLAG_OFFSET16 (u16 offset/4, 0xffff = absent). None = absent.
fn type_entry_rel(data: &[u8], pos: usize, entry_idx: usize) -> Option<usize> {
    let flags = *data.get(pos + 9)?;
    let theader = u16le(data, pos + 2, "type").ok()? as usize;
    let entry_count = u32le(data, pos + 12, "type").ok()? as usize;
    let table = pos + theader;
    if flags & 0x01 != 0 {
        let (mut lo, mut hi) = (0usize, entry_count);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let idx = u16le(data, table + mid * 4, "sparse idx").ok()? as usize;
            if idx == entry_idx {
                return Some(u16le(data, table + mid * 4 + 2, "sparse off").ok()? as usize * 4);
            }
            if idx < entry_idx { lo = mid + 1; } else { hi = mid; }
        }
        None
    } else if entry_idx >= entry_count {
        None
    } else if flags & 0x02 != 0 {
        let v = u16le(data, table + entry_idx * 2, "entry offset16").ok()?;
        (v != 0xffff).then_some(v as usize * 4)
    } else {
        let v = u32le(data, table + entry_idx * 4, "entry offset").ok()?;
        (v != NO_INDEX).then_some(v as usize)
    }
}

/// Every present (entry index, relative offset) of a type chunk.
fn type_entries(data: &[u8], pos: usize) -> Vec<(usize, usize)> {
    let flags = data.get(pos + 9).copied().unwrap_or(0);
    let entry_count = u32le(data, pos + 12, "type").map(|v| v as usize).unwrap_or(0);
    if flags & 0x01 != 0 {
        let theader = u16le(data, pos + 2, "type").map(|v| v as usize).unwrap_or(0);
        (0..entry_count)
            .filter_map(|i| Some((u16le(data, pos + theader + i * 4, "sparse idx").ok()? as usize,
                                  u16le(data, pos + theader + i * 4 + 2, "sparse off").ok()? as usize * 4)))
            .collect()
    } else {
        (0..entry_count).filter_map(|i| Some((i, type_entry_rel(data, pos, i)?))).collect()
    }
}

/// Key string index of an entry (FLAG_COMPACT entries keep it in
/// their first u16).
fn entry_key_index(data: &[u8], eoff: usize) -> Option<usize> {
    let eflags = u16le(data, eoff + 2, "entry").ok()?;
    if eflags & 0x0008 != 0 {
        Some(u16le(data, eoff, "compact key").ok()? as usize)
    } else {
        Some(u32le(data, eoff + 4, "entry key").ok()? as usize)
    }
}

/// Resolve a bag (array/style) resource: complex entry with
/// ResTable_map entries. Returns values ordered by map key.
pub fn resolve_bag_in(data: &[u8], res_id: u32) -> Option<Vec<TypedValue>> {
    resolve_bag_entries_in(data, res_id)
        .map(|(_, items)| items.into_iter().map(|(_, v)| v).collect())
}

/// Resolve a bag keeping its parent style id and the map keys
/// (attribute resource ids for styles/themes). Parent is 0 when
/// the style has no explicit parent.
pub fn resolve_bag_entries_in(
    data: &[u8],
    res_id: u32,
) -> Option<(u32, Vec<(u32, TypedValue)>)> {
    resolve_bag_entries_cfg(data, res_id, &ResConfig::legacy(160))
}

pub(crate) fn resolve_bag_entries_cfg(
    data: &[u8],
    res_id: u32,
    cfg: &ResConfig,
) -> Option<(u32, Vec<(u32, TypedValue)>)> {
    let pkg_id = res_id >> 24;
    let type_id = ((res_id >> 16) & 0xff) as u8;
    let entry_idx = (res_id & 0xffff) as usize;
    let header_size = u16le(data, 2, "arsc").ok()? as usize;
    let total = (u32le(data, 4, "arsc").ok()? as usize).min(data.len());
    let mut global = PoolView::default();
    let mut pos = header_size;
    while pos + 8 <= total {
        let ctype = u16le(data, pos, "arsc chunk").ok()?;
        let csize = u32le(data, pos + 4, "arsc chunk").ok()? as usize;
        if csize < 8 || pos + csize > data.len() { return None; }
        match ctype {
            RES_STRING_POOL_TYPE => { global = PoolView::new(data, pos)?; }
            RES_TABLE_PACKAGE_TYPE if u32le(data, pos + 8, "package id").ok()? == pkg_id => {
                if let Some(v) = bag_in_package(data, pos, csize, type_id, entry_idx, &global, cfg) {
                    return Some(v);
                }
            }
            _ => {}
        }
        pos += csize;
    }
    None
}

fn bag_in_package(data: &[u8], off: usize, size: usize, type_id: u8, entry_idx: usize, global: &PoolView, cfg: &ResConfig) -> Option<(u32, Vec<(u32, TypedValue)>)> {
    let header_size = u16le(data, off + 2, "package").ok()? as usize;
    let mut pos = off + header_size;
    let end = off + size;
    let mut best: Option<([i64; 12], (u32, Vec<(u32, TypedValue)>))> = None;
    while pos + 8 <= end {
        let ctype = u16le(data, pos, "package chunk").ok()?;
        let csize = u32le(data, pos + 4, "package chunk").ok()? as usize;
        if csize < 8 || pos + csize > data.len() { return None; }
        if ctype == RES_TABLE_TYPE_TYPE && *data.get(pos + 8)? == type_id {
            let entries_start = u32le(data, pos + 16, "type").ok()? as usize;
            {
                if let Some(rel) = type_entry_rel(data, pos, entry_idx) {
                    let eoff = pos + entries_start + rel;
                    let eflags = u16le(data, eoff + 2, "entry").ok()?;
                    if eflags & 0x0001 != 0 {
                        // ResTable_map_entry after 8-byte entry:
                        // parent u32, count u32, then maps.
                        let parent = u32le(data, eoff + 8, "bag parent").ok()?;
                        let count = u32le(data, eoff + 8 + 4, "bag count").ok()? as usize;
                        let mut items: Vec<(u32, TypedValue)> = Vec::new();
                        for i in 0..count {
                            let moff = eoff + 16 + i * 12;
                            let key = u32le(data, moff, "bag key").ok()?;
                            let dtype = *data.get(moff + 4 + 3)?;
                            let ddata = u32le(data, moff + 4 + 4, "bag value").ok()?;
                            items.push((key, TypedValue {
                                density: 0,
                                data_type: dtype,
                                data: ddata,
                                string: if dtype == 0x03 { global.get(ddata as usize) } else { None },
                            }));
                        }
                        items.sort_by_key(|(k, _)| *k);
                        if let Some(score) = config_rank(data, pos, cfg) {
                            if best.as_ref().map(|(bs, _)| score > *bs).unwrap_or(true) {
                                best = Some((score, (parent, items)));
                            }
                        }
                    }
                }
            }
        }
        pos += csize;
    }
    best.map(|(_, v)| v)
}

/// Resources.getIdentifier(name, defType, defPackage) against the
/// arsc type/key string pools. Returns the 0xPPTTEEEE id or None.
pub fn identifier_in(data: &[u8], name: &str, def_type: &str, def_package: &str) -> Option<u32> {
    let header_size = u16le(data, 2, "arsc").ok()? as usize;
    let total = (u32le(data, 4, "arsc").ok()? as usize).min(data.len());
    let mut pos = header_size;
    while pos + 8 <= total {
        let ctype = u16le(data, pos, "arsc chunk").ok()?;
        let csize = u32le(data, pos + 4, "arsc chunk").ok()? as usize;
        if csize < 8 || pos + csize > data.len() {
            return None;
        }
        if ctype == RES_TABLE_PACKAGE_TYPE {
            if let Some(id) = identifier_in_package(data, pos, csize, name, def_type, def_package) {
                return Some(id);
            }
        }
        pos += csize;
    }
    None
}

fn identifier_in_package(
    data: &[u8],
    off: usize,
    size: usize,
    name: &str,
    def_type: &str,
    def_package: &str,
) -> Option<u32> {
    let pkg_id = u32le(data, off + 8, "package id").ok()?;
    let mut name_units = Vec::new();
    for i in 0..128 {
        let u = u16le(data, off + 12 + i * 2, "package name").ok()?;
        if u == 0 {
            break;
        }
        name_units.push(u);
    }
    let pkg_name = String::from_utf16_lossy(&name_units);
    if !def_package.is_empty() && def_package != pkg_name {
        return None;
    }
    // ResTable_package: typeStrings/keyStrings offsets relative to
    // the package chunk start.
    let type_strings_off = u32le(data, off + 268, "typeStrings").ok()? as usize;
    let key_strings_off = u32le(data, off + 276, "keyStrings").ok()? as usize;
    let type_strings = StringPool::parse(data, off + type_strings_off).ok()?.0.strings;
    let key_strings = StringPool::parse(data, off + key_strings_off).ok()?.0.strings;
    let type_id = type_strings.iter().position(|s| s == def_type)? as u32 + 1;
    let header_size = u16le(data, off + 2, "package").ok()? as usize;
    let mut pos = off + header_size;
    let end = off + size;
    while pos + 8 <= end {
        let ctype = u16le(data, pos, "package chunk").ok()?;
        let csize = u32le(data, pos + 4, "package chunk").ok()? as usize;
        if csize < 8 || pos + csize > data.len() {
            return None;
        }
        if ctype == RES_TABLE_TYPE_TYPE && *data.get(pos + 8)? as u32 == type_id {
            let entries_start = u32le(data, pos + 16, "type").ok()? as usize;
            for (entry_idx, rel) in type_entries(data, pos) {
                let eoff = pos + entries_start + rel;
                let key_idx = entry_key_index(data, eoff)?;
                if key_strings.get(key_idx).map(|s| s.as_str()) == Some(name) {
                    return Some((pkg_id << 24) | (type_id << 16) | entry_idx as u32);
                }
            }
        }
        pos += csize;
    }
    None
}

/// Inverse of `identifier_in`: Resources.getResourceName /
/// getResourceEntryName / getResourceTypeName /
/// getResourcePackageName for an id 0xPPTTEEEE. Returns
/// (package, type, entry) from the arsc type/key string pools,
/// or None when the id is not in the table. Skin/theme code in
/// real apps (ES File Explorer's theme resolver) round-trips
/// id -> entry name -> getIdentifier(name, type, themePackage);
/// an empty entry name there resolves to id 0 (empty drawable /
/// black color), so this must return the real key string.
pub fn resource_name_in(data: &[u8], res_id: u32) -> Option<(String, String, String)> {
    let pkg_id = res_id >> 24;
    let type_id = (res_id >> 16) & 0xff;
    let entry_idx = (res_id & 0xffff) as usize;
    if pkg_id == 0 || type_id == 0 {
        return None;
    }
    let header_size = u16le(data, 2, "arsc").ok()? as usize;
    let total = (u32le(data, 4, "arsc").ok()? as usize).min(data.len());
    let mut pos = header_size;
    while pos + 8 <= total {
        let ctype = u16le(data, pos, "arsc chunk").ok()?;
        let csize = u32le(data, pos + 4, "arsc chunk").ok()? as usize;
        if csize < 8 || pos + csize > data.len() {
            return None;
        }
        if ctype == RES_TABLE_PACKAGE_TYPE
            && u32le(data, pos + 8, "package id").ok()? == pkg_id
        {
            if let Some(name) =
                resource_name_in_package(data, pos, csize, type_id, entry_idx)
            {
                return Some(name);
            }
        }
        pos += csize;
    }
    None
}

fn resource_name_in_package(
    data: &[u8],
    off: usize,
    size: usize,
    type_id: u32,
    entry_idx: usize,
) -> Option<(String, String, String)> {
    let mut name_units = Vec::new();
    for i in 0..128 {
        let u = u16le(data, off + 12 + i * 2, "package name").ok()?;
        if u == 0 {
            break;
        }
        name_units.push(u);
    }
    let pkg_name = String::from_utf16_lossy(&name_units);
    let type_strings_off = u32le(data, off + 268, "typeStrings").ok()? as usize;
    let key_strings_off = u32le(data, off + 276, "keyStrings").ok()? as usize;
    if type_strings_off == 0 || key_strings_off == 0 {
        return None;
    }
    let type_strings = PoolView::new(data, off + type_strings_off)?;
    let key_strings = PoolView::new(data, off + key_strings_off)?;
    let type_name = type_strings.get((type_id - 1) as usize)?;
    let header_size = u16le(data, off + 2, "package").ok()? as usize;
    let mut pos = off + header_size;
    let end = off + size;
    while pos + 8 <= end {
        let ctype = u16le(data, pos, "package chunk").ok()?;
        let csize = u32le(data, pos + 4, "package chunk").ok()? as usize;
        if csize < 8 || pos + csize > data.len() {
            return None;
        }
        if ctype == RES_TABLE_TYPE_TYPE && *data.get(pos + 8)? as u32 == type_id {
            let entries_start = u32le(data, pos + 16, "type").ok()? as usize;
            {
                // An entry may be absent in this configuration
                // (NO_INDEX); a later config chunk can carry it.
                if let Some(rel) = type_entry_rel(data, pos, entry_idx) {
                    {
                        let eoff = pos + entries_start + rel;
                        let key_idx = entry_key_index(data, eoff)?;
                        if let Some(entry) = key_strings.get(key_idx) {
                            return Some((pkg_name, type_name, entry));
                        }
                    }
                }
            }
        }
        pos += csize;
    }
    None
}

/// Res_value complex dimension: mantissa with radix bits 4-5.
pub fn complex_to_float(data: u32) -> f32 {
    let mantissa = (data & 0xffff_ff00) as i32;
    let radix = (data >> 4) & 0x3;
    let scale = [1.0f32 / 256.0, 1.0 / 32768.0, 1.0 / 8388608.0, 1.0 / 2147483648.0][radix as usize];
    mantissa as f32 * scale
}

fn dimension_unit_scale(unit: u32, density: f32) -> f32 {
    match unit {
        0 => 1.0,                    // px
        1 | 2 => density,            // dp, sp
        3 => density * 160.0 / 72.0, // pt
        4 => density * 160.0,        // in
        5 => density * 160.0 / 25.4, // mm
        _ => 1.0,
    }
}

/// Complex dimension data -> px at `density` (resources.arsc
/// dimension values referenced from layouts/code).
pub fn complex_dimension_px(data: u32, density: f32) -> f32 {
    complex_to_float(data) * dimension_unit_scale(data & 0x0f, density)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_view_reads_the_same_strings() {
        // Cabecera (28 bytes), 2 desplazamientos y los textos UTF-8 "a" y "ñu".
        let texts = [1u8, 1, b'a', 0, 2, 3, 0xc3, 0xb1, b'u', 0, 0, 0];
        let mut d = vec![1u8, 0, 28, 0];
        for v in [(36 + texts.len()) as u32, 2, 0, UTF8_FLAG, 36, 0, 0, 4] { d.extend(v.to_le_bytes()); }
        d.extend(texts);
        let (pool, _) = StringPool::parse(&d, 0).unwrap();
        let view = PoolView::new(&d, 0).unwrap();
        assert_eq!(pool.strings, ["a", "ñu"]);
        assert_eq!((view.get(0).as_deref(), view.get(1).as_deref(), view.get(2)), (Some("a"), Some("ñu"), None));
    }
}
