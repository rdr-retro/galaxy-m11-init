//! Lectura perezosa de un DEX, como hace ART: los bytes se quedan donde
//! están (memoria o fichero mapeado) y cada cadena, tipo, campo, método o
//! clase se decodifica la primera vez que se usa.

use super::*;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Bytes del DEX: en memoria o un fichero mapeado.
pub type DexBytes = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// Un DEX sin decodificar: cabecera y bytes.
pub struct RawDex {
    pub header: Header,
    bytes: DexBytes,
    /// Tipos que aquí se llaman de otra forma (aislamiento entre apps).
    renames: OnceLock<HashMap<String, String>>,
}

impl RawDex {
    pub(crate) fn new(header: Header, bytes: DexBytes) -> Arc<RawDex> { Arc::new(RawDex { header, bytes, renames: OnceLock::new() }) }
    pub(crate) fn data(&self) -> &[u8] { (*self.bytes).as_ref() }

    pub fn string(&self, n: usize) -> Result<String, DexError> {
        let (h, data) = (&self.header, self.data());
        if n >= h.string_ids_size as usize { return Err(DexError::StringIndexOutOfBounds(n as u32)); }
        let str_off = u32le(data, h.string_ids_off as usize + n * 4, "string_ids")? as usize;
        let (_, start) = uleb128(data, str_off)?;
        let rest = data.get(start..).unwrap_or(&[]);
        let text = std::ffi::CStr::from_bytes_until_nul(rest)
            .map_err(|_| DexError::Truncated { what: "string_data", offset: start, needed: 1 })?;
        decode_modified_utf8(text.to_bytes())
    }

    /// Nombre con el que este DEX conoce aquí a un tipo.
    pub fn renamed(&self, desc: &str) -> String {
        self.renames.get().and_then(|m| m.get(desc)).cloned().unwrap_or_else(|| desc.to_string())
    }

    pub fn ty(&self, n: usize) -> Result<String, DexError> {
        let h = &self.header;
        if n >= h.type_ids_size as usize { return Err(DexError::IndexOutOfBounds { what: "type", index: n as u32 }); }
        let name = self.string(u32le(self.data(), h.type_ids_off as usize + n * 4, "type_ids")? as usize)?;
        let Some(map) = self.renames.get() else { return Ok(name) };
        let core = name.trim_start_matches('[');
        Ok(match map.get(core) {
            Some(new) => format!("{}{new}", &name[..name.len() - core.len()]),
            None => name,
        })
    }

    fn type_list(&self, off: usize) -> Result<Vec<String>, DexError> {
        if off == 0 { return Ok(Vec::new()); }
        let data = self.data();
        let size = u32le(data, off, "type_list")? as usize;
        (0..size).map(|n| self.ty(u16le(data, off + 4 + n * 2, "type_list")? as usize)).collect()
    }

    pub fn proto(&self, n: usize) -> Result<Proto, DexError> {
        let (data, off) = (self.data(), self.header.proto_ids_off as usize + n * 12);
        Ok(Proto {
            shorty: self.string(u32le(data, off, "proto_ids")? as usize)?,
            return_type: self.ty(u32le(data, off + 4, "proto_ids")? as usize)?,
            parameters: self.type_list(u32le(data, off + 8, "proto_ids")? as usize)?,
        })
    }

    pub fn field(&self, n: usize) -> Result<FieldRef, DexError> {
        let (data, off) = (self.data(), self.header.field_ids_off as usize + n * 8);
        Ok(FieldRef {
            class_type: self.ty(u16le(data, off, "field_ids")? as usize)?,
            field_type: self.ty(u16le(data, off + 2, "field_ids")? as usize)?,
            name: self.string(u32le(data, off + 4, "field_ids")? as usize)?,
        })
    }

    /// Índices de tipo (clase), proto y nombre de un `method_id`.
    pub fn method_ids(&self, n: usize) -> Result<(usize, usize, usize), DexError> {
        let (data, off) = (self.data(), self.header.method_ids_off as usize + n * 8);
        let proto = u16le(data, off + 2, "method_ids")? as usize;
        if proto >= self.header.proto_ids_size as usize && self.header.proto_ids_size > 0 {
            return Err(DexError::IndexOutOfBounds { what: "proto", index: proto as u32 });
        }
        Ok((u16le(data, off, "method_ids")? as usize, proto, u32le(data, off + 4, "method_ids")? as usize))
    }

    pub fn method(&self, n: usize) -> Result<MethodRef, DexError> {
        let (class, proto_index, name) = self.method_ids(n)?;
        Ok(MethodRef { class_type: self.ty(class)?, name: self.string(name)?, proto_index })
    }

    /// Descriptor y superclase de una clase.
    /// Índice del tipo que declara un campo, sin decodificar textos.
    pub fn field_class(&self, n: usize) -> Option<usize> {
        u16le(self.data(), self.header.field_ids_off as usize + n * 8, "field_ids").ok().map(usize::from)
    }

    pub fn class_head(&self, n: usize) -> Result<(String, Option<String>), DexError> {
        let sup = self.class_word(n, 2)?;
        Ok((self.ty(self.class_word(n, 0)? as usize)?, if sup == NO_INDEX { None } else { Some(self.ty(sup as usize)?) }))
    }

    pub(crate) fn class_word(&self, n: usize, k: usize) -> Result<u32, DexError> {
        u32le(self.data(), self.header.class_defs_off as usize + n * 32 + k * 4, "class_defs")
    }

    fn data_of(&self, n: usize, code: bool) -> Result<Option<ClassData>, DexError> {
        let off = self.class_word(n, 6)? as usize;
        if off == 0 { return Ok(None); }
        parse_class_data(self.data(), off, self.header.field_ids_size as usize, self.header.method_ids_size as usize, code).map(Some)
    }

    /// Clase completa. Con `code` a false los métodos llegan sin su código
    /// (para mirar la estructura sin gastar memoria).
    pub fn class(&self, n: usize, code: bool) -> Result<ClassDef, DexError> {
        let opt = |i: u32| (i != NO_INDEX).then_some(i as usize);
        let statics = self.class_word(n, 7)?;
        let value_string = |i: u32| self.string(i as usize);
        let value_type = |i: u32| self.ty(i as usize);
        Ok(ClassDef {
            class_descriptor: self.ty(self.class_word(n, 0)? as usize)?,
            access_flags: self.class_word(n, 1)?,
            superclass: opt(self.class_word(n, 2)?).map(|i| self.ty(i)).transpose()?,
            interfaces: self.type_list(self.class_word(n, 3)? as usize)?,
            source_file: opt(self.class_word(n, 4)?).map(|i| self.string(i)).transpose()?,
            annotations_off: self.class_word(n, 5)?,
            class_data: self.data_of(n, code)?,
            static_values_off: statics,
            static_values: if statics == 0 { Vec::new() }
                else { parse_encoded_array(self.data(), statics as usize, &value_string, &value_type)? },
        })
    }
}

/// Lecturas sueltas: no dejan nada guardado en las tablas.
impl DexFile {
    /// Da otro nombre a los tipos de `map` en todo este DEX. Solo antes de
    /// decodificar nada: después devuelve `false` y no cambia nada.
    pub fn rename_types(&self, map: HashMap<String, String>) -> bool {
        self.raw.as_ref().is_some_and(|r| r.renames.set(map).is_ok())
    }
    pub fn peek_type(&self, n: usize) -> Option<String> {
        match &self.raw { Some(r) => r.ty(n).ok(), None => self.types.get(n).cloned() }
    }
    pub fn peek_proto(&self, n: usize) -> Option<Proto> {
        match &self.raw { Some(r) => r.proto(n).ok(), None => self.protos.get(n).cloned() }
    }
    pub fn peek_field(&self, n: usize) -> Option<FieldRef> {
        match &self.raw { Some(r) => r.field(n).ok(), None => self.fields.get(n).cloned() }
    }
    pub fn peek_method(&self, n: usize) -> Option<MethodRef> {
        match &self.raw { Some(r) => r.method(n).ok(), None => self.methods.get(n).cloned() }
    }
    pub fn peek_class(&self, n: usize, code: bool) -> Result<ClassDef, DexError> {
        match &self.raw {
            Some(r) => r.class(n, code),
            None => self.classes.get(n).cloned().ok_or(DexError::IndexOutOfBounds { what: "class", index: n as u32 }),
        }
    }
    pub fn peek_class_name(&self, n: usize) -> Option<String> {
        match &self.raw {
            Some(r) => r.ty(r.class_word(n, 0).ok()? as usize).ok(),
            None => self.classes.get(n).map(|c| c.class_descriptor.clone()),
        }
    }
    pub fn peek_class_head(&self, n: usize) -> Option<(String, Option<String>)> {
        match &self.raw {
            Some(r) => r.class_head(n).ok(),
            None => self.classes.get(n).map(|c| (c.class_descriptor.clone(), c.superclass.clone())),
        }
    }
    /// Fichero fuente de la clase, para las trazas.
    pub fn peek_source_file(&self, n: usize) -> Option<String> {
        match &self.raw {
            Some(r) => match r.class_word(n, 4).ok()? { NO_INDEX => None, i => r.string(i as usize).ok() },
            None => self.classes.get(n)?.source_file.clone(),
        }
    }
    /// Índices de método que define la clase.
    pub fn class_methods(&self, n: usize) -> Vec<usize> {
        self.peek_class(n, false).ok().and_then(|c| c.class_data).map_or(Vec::new(), |d| {
            d.direct_methods.iter().chain(&d.virtual_methods).map(|m| m.method_index).collect()
        })
    }
}

/// Trozo de otros bytes (por ejemplo un DEX sin comprimir dentro del APK).
struct Slice(DexBytes, std::ops::Range<usize>);
impl AsRef<[u8]> for Slice { fn as_ref(&self) -> &[u8] { let all: &[u8] = (*self.0).as_ref(); &all[self.1.clone()] } }

/// `None` si el rango no cabe.
pub fn slice_bytes(bytes: &DexBytes, range: std::ops::Range<usize>) -> Option<DexBytes> {
    let all: &[u8] = (**bytes).as_ref();
    all.get(range.clone())?;
    Some(Arc::new(Slice(bytes.clone(), range)))
}

type Maker<T> = fn(&RawDex, usize) -> Result<T, DexError>;

const CHUNK: usize = 256;
type Chunk<T> = Box<[OnceLock<Box<T>>]>;

/// Tabla de un DEX que decodifica cada entrada la primera vez que se pide.
/// Va por bloques: los que nadie toca no ocupan memoria.
pub struct Table<T> {
    chunks: Vec<OnceLock<Chunk<T>>>,
    len: usize,
    source: Option<(Arc<RawDex>, Maker<T>)>,
}

impl<T> Table<T> {
    pub(crate) fn lazy(raw: &Arc<RawDex>, len: u32, make: Maker<T>) -> Table<T> {
        let len = len as usize;
        Table { chunks: (0..len.div_ceil(CHUNK)).map(|_| OnceLock::new()).collect(), len, source: Some((raw.clone(), make)) }
    }

    fn force(&self, n: usize) -> Result<Option<&T>, DexError> {
        if n >= self.len { return Ok(None); }
        let size = CHUNK.min(self.len - n / CHUNK * CHUNK);
        let chunk = self.chunks[n / CHUNK].get_or_init(|| (0..size).map(|_| OnceLock::new()).collect());
        let cell = &chunk[n % CHUNK];
        if let Some(v) = cell.get() { return Ok(Some(v)); }
        let Some((raw, make)) = &self.source else { return Ok(None) };
        let v = Box::new(make(raw, n)?);
        Ok(Some(cell.get_or_init(|| v)))
    }

    /// Decodifica todo: valida el DEX entero.
    pub(crate) fn force_all(&self) -> Result<(), DexError> {
        (0..self.len()).try_for_each(|n| self.force(n).map(|_| ()))
    }

    pub fn get(&self, n: usize) -> Option<&T> { self.force(n).ok().flatten() }
    pub fn len(&self) -> usize { self.len }
    pub fn is_empty(&self) -> bool { self.len == 0 }
    pub fn iter(&self) -> impl Iterator<Item = &T> + '_ { (0..self.len()).filter_map(|n| self.get(n)) }
}

impl<T> From<Vec<T>> for Table<T> {
    fn from(v: Vec<T>) -> Table<T> {
        let len = v.len();
        let mut items = v.into_iter().map(|x| OnceLock::from(Box::new(x)));
        let chunks = (0..len.div_ceil(CHUNK)).map(|_| OnceLock::from(items.by_ref().take(CHUNK).collect::<Chunk<T>>())).collect();
        Table { chunks, len, source: None }
    }
}
impl<T: PartialEq<U>, U> PartialEq<Vec<U>> for Table<T> {
    fn eq(&self, o: &Vec<U>) -> bool { self.len == o.len() && self.iter().zip(o).all(|(a, b)| a == b) }
}
impl<T> Default for Table<T> { fn default() -> Table<T> { Vec::new().into() } }
impl<T: Clone> Clone for Table<T> {
    fn clone(&self) -> Table<T> { Table { chunks: self.chunks.clone(), len: self.len, source: self.source.clone() } }
}
impl<T: PartialEq> PartialEq for Table<T> {
    fn eq(&self, o: &Table<T>) -> bool { self.len() == o.len() && self.iter().eq(o.iter()) }
}
impl<T: std::fmt::Debug> std::fmt::Debug for Table<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_list().entries(self.iter()).finish() }
}
impl<T> std::ops::Index<usize> for Table<T> {
    type Output = T;
    fn index(&self, n: usize) -> &T {
        match self.force(n) {
            Ok(Some(v)) => v,
            Ok(None) => panic!("índice DEX {n} fuera de rango ({})", self.len()),
            Err(e) => panic!("entrada DEX {n} dañada: {e}"),
        }
    }
}
impl<'a, T> IntoIterator for &'a Table<T> {
    type Item = &'a T;
    type IntoIter = Box<dyn Iterator<Item = &'a T> + 'a>;
    fn into_iter(self) -> Self::IntoIter { Box::new(self.iter()) }
}

impl<T> Table<T> {
    /// Añade una entrada (DEX construidos a mano).
    pub fn push(&mut self, v: T) {
        let mut items: Vec<T> = std::mem::take(&mut self.chunks).into_iter()
            .flat_map(|c| c.into_inner().into_iter().flat_map(Vec::from))
            .filter_map(|c| c.into_inner().map(|b| *b))
            .collect();
        items.push(v);
        *self = items.into();
    }
}
