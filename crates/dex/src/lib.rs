//! Minimal parser for Dalvik DEX (035 Android 2 y 037-041 moderno),
//! following `dalvik/libdex/DexFile.h` from AOSP `android-2.0_r1`.
//!
//! This is the first component of the Rust port: every APK ships a
//! `classes.dex`, so a future Rust Dalvik VM must start by reading these files
//! exactly as `libdex` does.

use std::fmt;
use std::sync::Arc;

mod annotations;
mod lazy;
pub use annotations::{Annotation, AnnotationValue, ClassAnnotations};
pub use lazy::{slice_bytes, DexBytes, RawDex, Table};

pub mod opcode;

pub const HEADER_SIZE: usize = 112;
pub const ENDIAN_TAG: u32 = 0x1234_5678;
/// `NO_INDEX` in the DEX format: index field meaning "none".
pub const NO_INDEX: u32 = 0xFFFF_FFFF;
pub const ACC_PUBLIC: u32 = 0x0000_0001;
pub const ACC_PRIVATE: u32 = 0x0000_0002;
pub const ACC_PROTECTED: u32 = 0x0000_0004;
pub const ACC_STATIC: u32 = 0x0000_0008;
pub const ACC_FINAL: u32 = 0x0000_0010;

/// DEX `DexHeader` (dalvik/libdex/DexFile.h:194), the `u4` fields after the
/// magic/checksum/signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub file_size: u32,
    pub header_size: u32,
    pub endian_tag: u32,
    pub string_ids_size: u32,
    pub string_ids_off: u32,
    pub type_ids_size: u32,
    pub type_ids_off: u32,
    pub proto_ids_size: u32,
    pub proto_ids_off: u32,
    pub field_ids_size: u32,
    pub field_ids_off: u32,
    pub method_ids_size: u32,
    pub method_ids_off: u32,
    pub class_defs_size: u32,
    pub class_defs_off: u32,
    pub data_size: u32,
    pub data_off: u32,
}

/// `proto_id_item` resolved: shorty/return descriptors are strings, parameters
/// are type descriptors from the `type_list` at `parametersOff` (empty if 0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proto {
    pub shorty: String,
    pub return_type: String,
    pub parameters: Vec<String>,
}

/// `field_id_item` resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldRef {
    pub class_type: String,
    pub field_type: String,
    pub name: String,
}

/// `method_id_item` resolved; `proto_index` indexes `DexFile::protos`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodRef {
    pub class_type: String,
    pub name: String,
    pub proto_index: usize,
}

/// One entry of `class_data_item`: absolute index into `field_ids`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedField {
    pub field_index: usize,
    pub access_flags: u32,
}

/// One entry of `class_data_item`: absolute index into `method_ids`.
/// `code` is `None` for abstract/native methods (`code_off == 0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedMethod {
    pub method_index: usize,
    pub access_flags: u32,
    pub code: Option<CodeItem>,
}

/// `class_data_item`: static/instance fields and direct/virtual methods.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClassData {
    pub static_fields: Vec<EncodedField>,
    pub instance_fields: Vec<EncodedField>,
    pub direct_methods: Vec<EncodedMethod>,
    pub virtual_methods: Vec<EncodedMethod>,
}

/// `try_item` inside a `code_item`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TryItem {
    pub start_addr: u32,
    pub insn_count: u16,
    pub handler_off: u16,
}

/// One typed entry of an encoded catch handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatchEntry {
    pub type_idx: u32,
    pub address: u32,
}

/// One `encoded_catch_handler_item`: typed entries plus an optional
/// catch-all handler address (present when the signed count was <= 0).
/// `offset` is the byte offset from the start of the encoded catch
/// handler list, matching `TryItem::handler_off` semantics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatchHandler {
    pub offset: u32,
    pub entries: Vec<CatchEntry>,
    pub catch_all: Option<u32>,
}

/// `code_item` (`DexCode`): header plus the Dalvik instruction stream
/// (`insns`, in 16-bit code units; opcode in the low byte of each unit),
/// tries and their decoded catch handlers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeItem {
    pub registers_size: u16,
    pub ins_size: u16,
    pub outs_size: u16,
    pub tries_size: u16,
    pub debug_info_off: u32,
    pub insns: Vec<u16>,
    pub tries: Vec<TryItem>,
    pub handlers: Vec<CatchHandler>,
    /// `(address, line)` pairs decoded from `debug_info` (special opcodes
    /// only, addresses ascending), as emitted by `dexDecodeDebugInfo`.
    pub line_table: Vec<(u32, i32)>,
    /// String index from the last `DBG_SET_FILE` in `debug_info`, if any.
    pub debug_file: Option<u32>,
}

/// `class_def_item` resolved against strings/types.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassDef {
    pub class_descriptor: String,
    pub access_flags: u32,
    pub superclass: Option<String>,
    pub interfaces: Vec<String>,
    pub source_file: Option<String>,
    pub annotations_off: u32,
    pub class_data: Option<ClassData>,
    pub static_values_off: u32,
    /// Decoded `static_values` encoded array, in static-field order.
    pub static_values: Vec<EncodedValue>,
}

/// One `encoded_value` from a DEX encoded array (static_values).
#[derive(Debug, Clone, PartialEq)]
pub enum EncodedValue {
    Int(i64),
    Float(f32),
    Double(f64),
    String(String),
    Type(String),
    Null,
    Bool(bool),
    Array(Vec<EncodedValue>),
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DexError {
    TooShort,
    BadMagic,
    UnsupportedVersion(u8),
    BadEndianTag(u32),
    BadHeaderSize(u32),
    Truncated { what: &'static str, offset: usize, needed: usize },
    StringIndexOutOfBounds(u32),
    IndexOutOfBounds { what: &'static str, index: u32 },
    InvalidUleb128,
    InvalidModifiedUtf8,
}

impl fmt::Display for DexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DexError::TooShort => write!(f, "file shorter than a DEX header"),
            DexError::BadMagic => write!(f, "bad DEX magic"),
            DexError::UnsupportedVersion(v) => write!(f, "unsupported DEX version {v:03}"),
            DexError::BadEndianTag(t) => write!(f, "bad endian tag 0x{t:08x}"),
            DexError::BadHeaderSize(s) => write!(f, "bad header size {s}"),
            DexError::Truncated { what, offset, needed } => {
                write!(f, "{what} truncated at offset {offset} (needs {needed} bytes)")
            }
            DexError::StringIndexOutOfBounds(i) => write!(f, "string index {i} out of bounds"),
            DexError::IndexOutOfBounds { what, index } => {
                write!(f, "{what} index {index} out of bounds")
            }
            DexError::InvalidUleb128 => write!(f, "invalid uleb128"),
            DexError::InvalidModifiedUtf8 => write!(f, "invalid modified UTF-8 in string data"),
        }
    }
}
impl std::error::Error for DexError {}

#[derive(Clone)]
pub struct DexFile {
    pub header: Header,
    /// All `string_ids`, decoded from modified UTF-8.
    pub strings: Table<String>,
    /// Type descriptors (`type_ids`), e.g. `Ljava/lang/String;`.
    pub types: Table<String>,
    /// Resolved `proto_ids`.
    pub protos: Table<Proto>,
    /// Resolved `field_ids`.
    pub fields: Table<FieldRef>,
    /// Resolved `method_ids`.
    pub methods: Table<MethodRef>,
    /// Resolved `class_defs`.
    pub classes: Table<ClassDef>,
    /// Bytes sin decodificar; `None` en los DEX construidos a mano.
    pub raw: Option<Arc<RawDex>>,
}

impl fmt::Debug for DexFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DexFile({} clases, {} métodos)", self.classes.len(), self.methods.len())
    }
}
impl PartialEq for DexFile {
    fn eq(&self, o: &DexFile) -> bool {
        self.header == o.header && self.strings == o.strings && self.types == o.types && self.protos == o.protos
            && self.fields == o.fields && self.methods == o.methods && self.classes == o.classes
    }
}

#[inline]
fn u16le(data: &[u8], off: usize, what: &'static str) -> Result<u16, DexError> {
    let end = off.checked_add(2).ok_or(DexError::TooShort)?;
    let bytes = data
        .get(off..end)
        .ok_or(DexError::Truncated { what, offset: off, needed: 2 })?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

#[inline]
fn u32le(data: &[u8], off: usize, what: &'static str) -> Result<u32, DexError> {
    let end = off.checked_add(4).ok_or(DexError::TooShort)?;
    let bytes = data
        .get(off..end)
        .ok_or(DexError::Truncated { what, offset: off, needed: 4 })?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

#[inline]
fn uleb128(data: &[u8], mut pos: usize) -> Result<(u32, usize), DexError> {
    let mut result: u32 = 0;
    let mut shift = 0;
    loop {
        let byte = *data
            .get(pos)
            .ok_or(DexError::Truncated { what: "uleb128", offset: pos, needed: 1 })?;
        pos += 1;
        result |= ((byte & 0x7f) as u32) << shift;
        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 28 {
            return Err(DexError::InvalidUleb128);
        }
    }
    Ok((result, pos))
}

fn sleb128(data: &[u8], mut pos: usize) -> Result<(i32, usize), DexError> {
    let mut result: i64 = 0;
    let mut shift = 0u32;
    loop {
        let byte = *data
            .get(pos)
            .ok_or(DexError::Truncated { what: "sleb128", offset: pos, needed: 1 })?;
        pos += 1;
        result |= ((byte & 0x7f) as i64) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            if shift < 64 && byte & 0x40 != 0 {
                result |= -1i64 << shift;
            }
            break;
        }
        if shift > 28 {
            return Err(DexError::InvalidUleb128);
        }
    }
    Ok((result as i32, pos))
}

/// Decode DEX modified UTF-8 into a String.
///
/// Differences from standard UTF-8: U+0000 is encoded as `0xC0 0x80`, and
/// supplementary characters appear as CESU-8 surrogate pairs, so we decode
/// into UTF-16 code units first.
fn decode_modified_utf8(bytes: &[u8]) -> Result<String, DexError> {
    if bytes.is_ascii() {
        return String::from_utf8(bytes.to_vec()).map_err(|_| DexError::InvalidModifiedUtf8);
    }
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == 0xc0 && bytes.get(i + 1) == Some(&0x80) {
            units.push(0);
            i += 2;
        } else if b < 0x80 {
            units.push(b as u16);
            i += 1;
        } else if b & 0xe0 == 0xc0 && i + 1 < bytes.len() {
            let unit = (((b & 0x1f) as u16) << 6) | (bytes[i + 1] & 0x3f) as u16;
            units.push(unit);
            i += 2;
        } else if b & 0xf0 == 0xe0 && i + 2 < bytes.len() {
            let unit = (((b & 0x0f) as u16) << 12)
                | (((bytes[i + 1] & 0x3f) as u16) << 6)
                | (bytes[i + 2] & 0x3f) as u16;
            units.push(unit);
            i += 3;
        } else {
            return Err(DexError::InvalidModifiedUtf8);
        }
    }
    String::from_utf16(&units).map_err(|_| DexError::InvalidModifiedUtf8)
}

type Lookup<'a> = &'a dyn Fn(u32) -> Result<String, DexError>;

fn parse_encoded_value(
    data: &[u8],
    mut pos: usize,
    strings: Lookup,
    types: Lookup,
) -> Result<(EncodedValue, usize), DexError> {
    let header = *data.get(pos).ok_or(DexError::Truncated { what: "encoded_value", offset: pos, needed: 1 })?;
    pos += 1;
    let ty = header & 0x1f;
    let arg = (header >> 5) as usize;
    let size = arg + 1;
    let bytes = |pos: usize, n: usize| -> Result<&[u8], DexError> {
        data.get(pos..pos + n).ok_or(DexError::Truncated { what: "encoded_value", offset: pos, needed: n })
    };
    let value = match ty {
        0x00 | 0x02 | 0x03 | 0x04 | 0x06 => {
            let b = bytes(pos, size)?;
            let mut v: i64 = 0;
            for (i, byte) in b.iter().enumerate() { v |= (*byte as i64) << (8 * i); }
            // Sign-extend except char (0x03).
            if ty != 0x03 && size < 8 && b[size - 1] & 0x80 != 0 {
                v |= -1i64 << (8 * size);
            }
            pos += size;
            EncodedValue::Int(v)
        }
        0x10 => {
            let b = bytes(pos, size)?;
            let mut bits: u32 = 0;
            for (i, byte) in b.iter().enumerate() { bits |= (*byte as u32) << (8 * (4 - size + i)); }
            pos += size;
            EncodedValue::Float(f32::from_bits(bits))
        }
        0x11 => {
            let b = bytes(pos, size)?;
            let mut bits: u64 = 0;
            for (i, byte) in b.iter().enumerate() { bits |= (*byte as u64) << (8 * (8 - size + i)); }
            pos += size;
            EncodedValue::Double(f64::from_bits(bits))
        }
        0x17 => {
            let b = bytes(pos, size)?;
            let mut idx: u32 = 0;
            for (i, byte) in b.iter().enumerate() { idx |= (*byte as u32) << (8 * i); }
            pos += size;
            EncodedValue::String(strings(idx)?)
        }
        0x18 => {
            let b = bytes(pos, size)?;
            let mut idx: u32 = 0;
            for (i, byte) in b.iter().enumerate() { idx |= (*byte as u32) << (8 * i); }
            pos += size;
            EncodedValue::Type(types(idx)?)
        }
        0x1c => {
            let (count, p) = uleb128(data, pos)?;
            pos = p;
            let mut items = Vec::with_capacity(count as usize);
            for _ in 0..count {
                let (v, p) = parse_encoded_value(data, pos, strings, types)?;
                pos = p;
                items.push(v);
            }
            EncodedValue::Array(items)
        }
        0x1d => {
            // encoded_annotation: type_idx, size, name/value pairs.
            let (_, p) = uleb128(data, pos)?; pos = p;
            let (count, p) = uleb128(data, pos)?; pos = p;
            for _ in 0..count {
                let (_, p) = uleb128(data, pos)?; pos = p;
                let (_, p) = parse_encoded_value(data, pos, strings, types)?; pos = p;
            }
            EncodedValue::Other
        }
        0x1e => EncodedValue::Null,
        0x1f => EncodedValue::Bool(arg != 0),
        _ => {
            // field/method/enum indexes and anything else: skip payload.
            pos += size;
            EncodedValue::Other
        }
    };
    Ok((value, pos))
}

fn parse_encoded_array(
    data: &[u8],
    off: usize,
    strings: Lookup,
    types: Lookup,
) -> Result<Vec<EncodedValue>, DexError> {
    let (count, mut pos) = uleb128(data, off)?;
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let (v, p) = parse_encoded_value(data, pos, strings, types)?;
        pos = p;
        out.push(v);
    }
    Ok(out)
}

/// `code_item` at `off`. Catch-handler bodies after the tries are not decoded.
fn parse_code(data: &[u8], off: usize) -> Result<CodeItem, DexError> {
    let registers_size = u16le(data, off, "code_item")?;
    let ins_size = u16le(data, off + 2, "code_item")?;
    let outs_size = u16le(data, off + 4, "code_item")?;
    let tries_size = u16le(data, off + 6, "code_item")?;
    let debug_info_off = u32le(data, off + 8, "code_item")?;
    let insns_size = u32le(data, off + 12, "code_item")? as usize;
    let mut insns = Vec::with_capacity(insns_size);
    for n in 0..insns_size {
        insns.push(u16le(data, off + 16 + n * 2, "code_item insns")?);
    }
    // Tries follow the insns, preceded by one padding u2 if insns_size is odd.
    let mut pos = off + 16 + insns_size * 2;
    if insns_size % 2 == 1 {
        pos += 2;
    }
    let mut tries = Vec::with_capacity(tries_size as usize);
    for _ in 0..tries_size {
        tries.push(TryItem {
            start_addr: u32le(data, pos, "try_item")?,
            insn_count: u16le(data, pos + 4, "try_item")?,
            handler_off: u16le(data, pos + 6, "try_item")?,
        });
        pos += 8;
    }
    // Encoded catch handler list follows the tries (only when tries exist):
    // uleb128 handler count, then items of sleb128 count (<=0 means a
    // catch-all entry follows the typed ones), uleb128 type/address pairs.
    let mut handlers = Vec::new();
    if tries_size > 0 {
        let list_start = pos;
        let (num_handlers, p) = uleb128(data, pos)?;
        pos = p;
        for _ in 0..num_handlers {
            let offset = (pos - list_start) as u32;
            let (count, p) = sleb128(data, pos)?;
            pos = p;
            let catches_all = count <= 0;
            let typed = count.unsigned_abs();
            let mut entries = Vec::with_capacity(typed as usize);
            for _ in 0..typed {
                let (type_idx, p) = uleb128(data, pos)?;
                pos = p;
                let (address, p) = uleb128(data, pos)?;
                pos = p;
                entries.push(CatchEntry { type_idx, address });
            }
            let catch_all = if catches_all {
                let (addr, p) = uleb128(data, pos)?;
                pos = p;
                Some(addr)
            } else {
                None
            };
            handlers.push(CatchHandler { offset, entries, catch_all });
        }
    }
    let (line_table, debug_file) = if debug_info_off == 0 {
        (Vec::new(), None)
    } else {
        decode_debug_info(data, debug_info_off as usize)
    };
    Ok(CodeItem {
        registers_size,
        ins_size,
        outs_size,
        tries_size,
        debug_info_off,
        insns,
        tries,
        handlers,
        line_table,
        debug_file,
    })
}

/// Decode a `debug_info_item` state machine (DexFile.c
/// `dexDecodeDebugInfo`, position callback only): returns the
/// `(address, line)` pairs emitted by special opcodes plus the last
/// `DBG_SET_FILE` string index. Lenient like the C decoder: a truncated
/// or invalid stream yields whatever was collected before the error.
/// (AOSP 2.0's decoder does not consume the `DBG_SET_FILE` operand; the
/// format-correct behavior is to consume it.)
fn decode_debug_info(data: &[u8], off: usize) -> (Vec<(u32, i32)>, Option<u32>) {
    let mut entries = Vec::new();
    let mut file_idx: Option<u32> = None;
    let Ok((line_start, mut pos)) = uleb128(data, off) else { return (entries, file_idx) };
    let Ok((params_size, p)) = uleb128(data, pos) else { return (entries, file_idx) };
    pos = p;
    for _ in 0..params_size {
        match uleb128(data, pos) {
            Ok((_, p)) => pos = p,
            Err(_) => return (entries, file_idx),
        }
    }
    let mut address: u32 = 0;
    let mut line: i64 = line_start as i64;
    while let Some(&opcode) = data.get(pos) {
        pos += 1;
        match opcode {
            0x00 => break,
            0x01 => match uleb128(data, pos) {
                Ok((delta, p)) => {
                    address = address.wrapping_add(delta);
                    pos = p;
                }
                Err(_) => break,
            },
            0x02 => match sleb128(data, pos) {
                Ok((delta, p)) => {
                    line += delta as i64;
                    pos = p;
                }
                Err(_) => break,
            },
            0x03 => match skip_n_uleb128(data, pos, 3) {
                Some(p) => pos = p,
                None => break,
            },
            0x04 => match skip_n_uleb128(data, pos, 4) {
                Some(p) => pos = p,
                None => break,
            },
            0x05 | 0x06 => match skip_n_uleb128(data, pos, 1) {
                Some(p) => pos = p,
                None => break,
            },
            0x07 | 0x08 => {}
            0x09 => match uleb128(data, pos) {
                Ok((idx, p)) => {
                    file_idx = Some(idx);
                    pos = p;
                }
                Err(_) => break,
            },
            _ => {
                let adj = (opcode - 0x0a) as u32;
                address += adj / 15;
                line += -4 + (adj % 15) as i64;
                entries.push((address, line as i32));
            }
        }
    }
    (entries, file_idx)
}

fn skip_n_uleb128(data: &[u8], mut pos: usize, n: usize) -> Option<usize> {
    for _ in 0..n {
        let (_, p) = uleb128(data, pos).ok()?;
        pos = p;
    }
    Some(pos)
}

/// `class_data_item` at `off`: four uleb128 sizes, then encoded fields and
/// methods whose indexes are cumulative deltas from the previous entry.
fn parse_class_data(
    data: &[u8],
    off: usize,
    num_fields: usize,
    num_methods: usize,
    with_code: bool,
) -> Result<ClassData, DexError> {
    let mut pos = off;
    let (v, p) = uleb128(data, pos)?;
    pos = p;
    let static_size = v as usize;
    let (v, p) = uleb128(data, pos)?;
    pos = p;
    let instance_size = v as usize;
    let (v, p) = uleb128(data, pos)?;
    pos = p;
    let direct_size = v as usize;
    let (v, p) = uleb128(data, pos)?;
    pos = p;
    let virtual_size = v as usize;

    let read_fields = |count: usize, pos: &mut usize| -> Result<Vec<EncodedField>, DexError> {
        let mut out = Vec::with_capacity(count);
        let mut idx: u32 = 0;
        for n in 0..count {
            let (diff, p) = uleb128(data, *pos)?;
            *pos = p;
            let (flags, p) = uleb128(data, *pos)?;
            *pos = p;
            idx = if n == 0 { diff } else { idx + diff };
            if idx as usize >= num_fields {
                return Err(DexError::IndexOutOfBounds { what: "field", index: idx });
            }
            out.push(EncodedField { field_index: idx as usize, access_flags: flags });
        }
        Ok(out)
    };
    let read_methods =
        |count: usize, pos: &mut usize| -> Result<Vec<EncodedMethod>, DexError> {
            let mut out = Vec::with_capacity(count);
            let mut idx: u32 = 0;
            for n in 0..count {
                let (diff, p) = uleb128(data, *pos)?;
                *pos = p;
                let (flags, p) = uleb128(data, *pos)?;
                *pos = p;
                let (code_off, p) = uleb128(data, *pos)?;
                *pos = p;
                idx = if n == 0 { diff } else { idx + diff };
                if idx as usize >= num_methods {
                    return Err(DexError::IndexOutOfBounds { what: "method", index: idx });
                }
                let code = if code_off == 0 || !with_code {
                    None
                } else {
                    Some(parse_code(data, code_off as usize)?)
                };
                out.push(EncodedMethod { method_index: idx as usize, access_flags: flags, code });
            }
            Ok(out)
        };

    Ok(ClassData {
        static_fields: read_fields(static_size, &mut pos)?,
        instance_fields: read_fields(instance_size, &mut pos)?,
        direct_methods: read_methods(direct_size, &mut pos)?,
        virtual_methods: read_methods(virtual_size, &mut pos)?,
    })
}

impl DexFile {
    /// Empty placeholder for metadata-only APK opens (manifest +
    /// resources without parsing classes.dex yet). Never loaded
    /// into a VM: the real DEX is parsed before registration.
    pub fn empty() -> DexFile {
        DexFile {
            header: Header {
                file_size: 0, header_size: 0, endian_tag: 0,
                string_ids_size: 0, string_ids_off: 0,
                type_ids_size: 0, type_ids_off: 0,
                proto_ids_size: 0, proto_ids_off: 0,
                field_ids_size: 0, field_ids_off: 0,
                method_ids_size: 0, method_ids_off: 0,
                class_defs_size: 0, class_defs_off: 0,
                data_size: 0, data_off: 0,
            },
            strings: Table::default(), types: Table::default(), protos: Table::default(),
            fields: Table::default(), methods: Table::default(), classes: Table::default(), raw: None,
        }
    }

    /// Decodifica y valida el DEX entero.
    pub fn parse(data: &[u8]) -> Result<DexFile, DexError> {
        let dex = DexFile::open(Arc::new(data.to_vec()))?;
        dex.strings.force_all()?;
        dex.types.force_all()?;
        dex.protos.force_all()?;
        dex.fields.force_all()?;
        dex.methods.force_all()?;
        dex.classes.force_all()?;
        Ok(dex)
    }

    /// Abre el DEX sin decodificarlo: cada parte se lee al usarla.
    pub fn open(bytes: DexBytes) -> Result<DexFile, DexError> {
        let data: &[u8] = (*bytes).as_ref();
        if data.len() < HEADER_SIZE {
            return Err(DexError::TooShort);
        }
        if &data[0..4] != b"dex\n" || data[7] != 0 {
            return Err(DexError::BadMagic);
        }
        // Version is three ASCII digits in the magic, e.g. "035".
        let digit = |i: usize| data[i].checked_sub(b'0');
        let version = match (digit(4), digit(5), digit(6)) {
            (Some(a), Some(b), Some(c)) => a * 100 + b * 10 + c,
            _ => return Err(DexError::BadMagic),
        };
        // 035 = Android 2; 037-041 = DEX moderno (Android 7-17).
        // La cabecera y tablas base no cambian; call_site/method_handle
        // se ignoran al parsear y sus opcodes fallan claro al ejecutar
        // hasta portar invoke-custom/invoke-polymorphic.
        if !matches!(version, 35 | 37 | 38 | 39 | 40 | 41) {
            return Err(DexError::UnsupportedVersion(version));
        }
        let header = Header {
            file_size: u32le(data, 32, "header")?,
            header_size: u32le(data, 36, "header")?,
            endian_tag: u32le(data, 40, "header")?,
            string_ids_size: u32le(data, 56, "header")?,
            string_ids_off: u32le(data, 60, "header")?,
            type_ids_size: u32le(data, 64, "header")?,
            type_ids_off: u32le(data, 68, "header")?,
            proto_ids_size: u32le(data, 72, "header")?,
            proto_ids_off: u32le(data, 76, "header")?,
            field_ids_size: u32le(data, 80, "header")?,
            field_ids_off: u32le(data, 84, "header")?,
            method_ids_size: u32le(data, 88, "header")?,
            method_ids_off: u32le(data, 92, "header")?,
            class_defs_size: u32le(data, 96, "header")?,
            class_defs_off: u32le(data, 100, "header")?,
            data_size: u32le(data, 104, "header")?,
            data_off: u32le(data, 108, "header")?,
        };
        if header.endian_tag != ENDIAN_TAG {
            return Err(DexError::BadEndianTag(header.endian_tag));
        }
        if header.header_size as usize != HEADER_SIZE {
            return Err(DexError::BadHeaderSize(header.header_size));
        }

        for (what, off, size, item) in [
            ("string_ids", header.string_ids_off, header.string_ids_size, 4u64),
            ("type_ids", header.type_ids_off, header.type_ids_size, 4),
            ("proto_ids", header.proto_ids_off, header.proto_ids_size, 12),
            ("field_ids", header.field_ids_off, header.field_ids_size, 8),
            ("method_ids", header.method_ids_off, header.method_ids_size, 8),
            ("class_defs", header.class_defs_off, header.class_defs_size, 32),
        ] {
            let needed = size as u64 * item;
            if size > 0 && off as u64 + needed > data.len() as u64 {
                return Err(DexError::Truncated { what, offset: off as usize, needed: needed as usize });
            }
        }
        let raw = RawDex::new(header.clone(), bytes);
        Ok(DexFile {
            strings: Table::lazy(&raw, header.string_ids_size, RawDex::string),
            types: Table::lazy(&raw, header.type_ids_size, RawDex::ty),
            protos: Table::lazy(&raw, header.proto_ids_size, RawDex::proto),
            fields: Table::lazy(&raw, header.field_ids_size, RawDex::field),
            methods: Table::lazy(&raw, header.method_ids_size, RawDex::method),
            classes: Table::lazy(&raw, header.class_defs_size, |r, n| r.class(n, true)),
            header,
            raw: Some(raw),
        })
    }
}
