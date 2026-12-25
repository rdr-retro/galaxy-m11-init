//! `annotations_directory_item`: anotaciones de una clase, sus campos,
//! métodos y parámetros. Se leen al pedirlas y no se guardan aquí.
use super::*;
use crate::lazy::RawDex;

#[derive(Debug, Clone, PartialEq)]
pub enum AnnotationValue {
    Plain(EncodedValue),
    /// Constante enum: clase y nombre.
    Enum(String, String),
    Nested(Annotation),
    Array(Vec<AnnotationValue>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    /// 0 compilación, 1 ejecución, 2 sistema.
    pub visibility: u8,
    pub class_type: String,
    pub elements: Vec<(String, AnnotationValue)>,
}

/// Anotaciones de una clase. Los métodos van con su firma completa.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClassAnnotations {
    pub class: Vec<Annotation>,
    pub fields: Vec<(FieldRef, Vec<Annotation>)>,
    pub methods: Vec<(String, String, Vec<Annotation>)>,
    pub parameters: Vec<(String, String, Vec<Vec<Annotation>>)>,
}

impl RawDex {
    fn encoded_annotation(&self, visibility: u8, pos: usize, depth: u32) -> Result<(Annotation, usize), DexError> {
        let data = self.data();
        let (ty, p) = uleb128(data, pos)?;
        let (count, mut pos) = uleb128(data, p)?;
        let mut elements = Vec::new();
        for _ in 0..count {
            let (name, p) = uleb128(data, pos)?;
            let (value, p) = self.annotation_value(p, depth + 1)?;
            pos = p;
            elements.push((self.string(name as usize)?, value));
        }
        Ok((Annotation { visibility, class_type: self.ty(ty as usize)?, elements }, pos))
    }

    fn annotation_value(&self, pos: usize, depth: u32) -> Result<(AnnotationValue, usize), DexError> {
        let data = self.data();
        let cut = DexError::Truncated { what: "annotation", offset: pos, needed: 1 };
        // Un DEX manipulado podría anidar sin fin.
        if depth > 32 { return Err(cut); }
        let header = *data.get(pos).ok_or(cut.clone())?;
        match header & 0x1f {
            0x1b => {
                let n = (header >> 5) as usize + 1;
                let raw = data.get(pos + 1..pos + 1 + n).ok_or(cut)?;
                let index = raw.iter().rev().fold(0usize, |v, b| v << 8 | *b as usize);
                let f = self.field(index)?;
                Ok((AnnotationValue::Enum(f.class_type, f.name), pos + 1 + n))
            }
            0x1c => {
                let (count, mut p) = uleb128(data, pos + 1)?;
                let mut items = Vec::new();
                for _ in 0..count {
                    let (v, next) = self.annotation_value(p, depth + 1)?;
                    items.push(v);
                    p = next;
                }
                Ok((AnnotationValue::Array(items), p))
            }
            0x1d => self.encoded_annotation(1, pos + 1, depth).map(|(a, p)| (AnnotationValue::Nested(a), p)),
            _ => {
                let (v, p) = parse_encoded_value(data, pos, &|i| self.string(i as usize), &|i| self.ty(i as usize))?;
                Ok((AnnotationValue::Plain(v), p))
            }
        }
    }

    fn annotation_set(&self, off: usize) -> Result<Vec<Annotation>, DexError> {
        if off == 0 { return Ok(Vec::new()); }
        let data = self.data();
        let count = u32le(data, off, "annotation_set")? as usize;
        (0..count).map(|n| {
            let item = u32le(data, off + 4 + n * 4, "annotation_set")? as usize;
            let visibility = *data.get(item).ok_or(DexError::Truncated { what: "annotation_item", offset: item, needed: 1 })?;
            Ok(self.encoded_annotation(visibility, item + 1, 0)?.0)
        }).collect()
    }

    /// Anotaciones de la clase número `n` del DEX.
    pub fn annotations(&self, n: usize) -> Result<ClassAnnotations, DexError> {
        let off = self.class_word(n, 5)? as usize;
        let mut out = ClassAnnotations::default();
        if off == 0 { return Ok(out); }
        let data = self.data();
        let word = |at: usize| u32le(data, at, "annotations_directory").map(|v| v as usize);
        out.class = self.annotation_set(word(off)?)?;
        let mut at = off + 16;
        for _ in 0..word(off + 4)? {
            out.fields.push((self.field(word(at)?)?, self.annotation_set(word(at + 4)?)?));
            at += 8;
        }
        let method = |at: usize| -> Result<(String, String), DexError> {
            let m = self.method(word(at)?)?;
            let proto = self.proto(m.proto_index)?;
            Ok((m.name, format!("({}){}", proto.parameters.concat(), proto.return_type)))
        };
        for _ in 0..word(off + 8)? {
            let (name, sig) = method(at)?;
            out.methods.push((name, sig, self.annotation_set(word(at + 4)?)?));
            at += 8;
        }
        for _ in 0..word(off + 12)? {
            let (name, sig) = method(at)?;
            let list = word(at + 4)?;
            let sets = (0..word(list)?).map(|k| self.annotation_set(word(list + 4 + k * 4)?)).collect::<Result<_, _>>()?;
            out.parameters.push((name, sig, sets));
            at += 8;
        }
        Ok(out)
    }
}
