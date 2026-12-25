//! `java.nio.Buffer` y sus siete tipos: `ByteBuffer`, `IntBuffer`,
//! `FloatBuffer`… Los bytes están en un `SharedBytes` compartido por todas
//! las vistas; un buffer hecho con `wrap(tabla)` lee y escribe además la
//! tabla de Java, que es la que manda.
use super::*;
use crate::bytes::SharedBytes;

const BYTE_BUFFER: &str = "Ljava/nio/ByteBuffer;";
/// Tipos de buffer con el tipo de su elemento, su ancho y su nombre.
const KINDS: [(&str, char, usize, &str); 7] = [
    (BYTE_BUFFER, 'B', 1, ""),
    ("Ljava/nio/CharBuffer;", 'C', 2, "Char"),
    ("Ljava/nio/ShortBuffer;", 'S', 2, "Short"),
    ("Ljava/nio/IntBuffer;", 'I', 4, "Int"),
    ("Ljava/nio/LongBuffer;", 'J', 8, "Long"),
    ("Ljava/nio/FloatBuffer;", 'F', 4, "Float"),
    ("Ljava/nio/DoubleBuffer;", 'D', 8, "Double"),
];

fn throw(class: &str) -> VmError {
    VmError::Throw(format!("Ljava/nio/{class};"), String::new())
}

fn index_error(i: i32) -> VmError {
    VmError::IndexOutOfBounds(format!("index {i} out of bounds"))
}

/// `off..off+len` dentro de `size`.
fn check(off: i32, len: i32, size: usize) -> Result<(usize, usize), VmError> {
    if off < 0 || len < 0 || off as usize + len as usize > size {
        return Err(VmError::IndexOutOfBounds(format!("off={off} len={len} out of bounds (size={size})")));
    }
    Ok((off as usize, len as usize))
}

fn element(kind: char, v: u64) -> Outcome {
    match kind {
        'B' => Outcome::ReturnInt(v as i8 as i32),
        'S' => Outcome::ReturnInt(v as i16 as i32),
        'C' => Outcome::ReturnInt(v as u16 as i32),
        'J' | 'D' => Outcome::ReturnWide(v as i64),
        _ => Outcome::ReturnInt(v as i32),
    }
}

/// Un buffer ya leído del montículo. `pos` y `limit` van en elementos.
struct Buf {
    h: u32,
    data: SharedBytes,
    pos: usize,
    limit: usize,
    le: bool,
    scale: usize,
}

impl Buf {
    fn cap(&self) -> usize { self.data.len() / self.scale }
    fn left(&self) -> usize { self.limit.saturating_sub(self.pos) }
}

impl Vm {
    pub(crate) fn register_buffers(&mut self) {
        let method = |name: &str, sig: String, flags: u32| MethodInfo {
            name: name.into(), access_flags: flags, signature: sig, kind: MethodKind::Native(NativeFn::ByteBufferFn),
        };
        for (desc, e, _, _) in KINDS {
            let mut v = Vec::new();
            for (name, sig) in [("allocate", format!("(I){desc}")), ("wrap", format!("([{e}){desc}")), ("wrap", format!("([{e}II){desc}"))] {
                v.push(method(name, sig, 0x9));
            }
            for (name, sig) in [
                ("get", format!("(){e}")), ("get", format!("(I){e}")), ("put", format!("({e}){desc}")), ("put", format!("(I{e}){desc}")),
                ("put", format!("({desc}){desc}")), ("put", format!("(I{desc}II){desc}")),
                ("get", format!("([{e}){desc}")), ("get", format!("([{e}II){desc}")), ("put", format!("([{e}){desc}")), ("put", format!("([{e}II){desc}")),
                ("get", format!("(I[{e}){desc}")), ("get", format!("(I[{e}II){desc}")), ("put", format!("(I[{e}){desc}")), ("put", format!("(I[{e}II){desc}")),
                ("compareTo", format!("({desc})I")), ("compareTo", "(Ljava/lang/Object;)I".into()), ("mismatch", format!("({desc})I")), ("array", format!("()[{e}")),
                ("slice", format!("(II){desc}")), ("position", format!("(I){desc}")), ("limit", format!("(I){desc}")),
                ("position", "()I".into()), ("limit", "()I".into()), ("capacity", "()I".into()), ("remaining", "()I".into()),
                ("arrayOffset", "()I".into()), ("hashCode", "()I".into()), ("hasRemaining", "()Z".into()), ("hasArray", "()Z".into()),
                ("isReadOnly", "()Z".into()), ("isDirect", "()Z".into()), ("equals", "(Ljava/lang/Object;)Z".into()),
                ("toString", "()Ljava/lang/String;".into()), ("order", "()Ljava/nio/ByteOrder;".into()),
            ] {
                v.push(method(name, sig, 0x1));
            }
            for name in ["flip", "clear", "rewind", "mark", "reset", "duplicate", "slice", "compact", "asReadOnlyBuffer"] {
                v.push(method(name, format!("(){desc}"), 0x1));
            }
            if e == 'B' {
                v.push(method("allocateDirect", format!("(I){desc}"), 0x9));
                v.push(method("order", format!("(Ljava/nio/ByteOrder;){desc}"), 0x1));
                for (view, t, _, name) in &KINDS[1..] {
                    v.push(method(&format!("as{name}Buffer"), format!("(){view}"), 0x1));
                    v.push(method(&format!("get{name}"), format!("(){t}"), 0x1));
                    v.push(method(&format!("get{name}"), format!("(I){t}"), 0x1));
                    v.push(method(&format!("put{name}"), format!("({t}){desc}"), 0x1));
                    v.push(method(&format!("put{name}"), format!("(I{t}){desc}"), 0x1));
                }
            }
            // Lo que CharBuffer y MappedByteBuffer tienen propio se queda.
            let own = |m: &MethodInfo| !matches!(m.kind, MethodKind::Native(NativeFn::ByteBufferFn));
            let info = self.classes.entry(desc.into()).or_insert_with(|| ClassInfo {
                descriptor: desc.into(), superclass: Some(if e == 'B' { "Ljava/lang/Object;" } else { BYTE_BUFFER }.into()), static_fields: Vec::new(), instance_fields: Vec::new(), methods: Vec::new(),
            });
            info.methods.retain(own);
            let params = |s: &str| s[..s.find(')').unwrap_or(0)].to_string();
            v.retain(|m| !info.methods.iter().any(|o| o.name == m.name && params(&o.signature) == params(&m.signature)));
            info.methods.append(&mut v);
        }
        for (class, sup) in [("InvalidMarkException", "Ljava/lang/IllegalStateException;"), ("ReadOnlyBufferException", "Ljava/lang/UnsupportedOperationException;")] {
            let desc = format!("Ljava/nio/{class};");
            if !self.classes.contains_key(&desc) {
                self.classes.insert(desc.clone(), ClassInfo {
                    descriptor: desc, superclass: Some(sup.into()), static_fields: Vec::new(), instance_fields: Vec::new(), methods: Vec::new(),
                });
            }
        }
    }

    fn buf_field(&self, h: u32, name: &str) -> u32 {
        self.obj_field(h, BYTE_BUFFER, name, if name == "a2:backing" { "[B" } else { "I" })
    }

    fn set_buf_field(&mut self, h: u32, name: &str, v: u32) {
        self.set_obj_field(h, BYTE_BUFFER, name, if name == "a2:backing" { "[B" } else { "I" }, v);
    }

    /// Tabla de Java de un buffer hecho con `wrap`: la tabla, su primer
    /// elemento visible y el ancho de cada uno. La memoria directa manda
    /// sobre su tabla, porque el código nativo escribe en ella.
    fn backing(&self, h: u32, data: &SharedBytes) -> Option<(u32, usize, usize)> {
        let arr = self.buf_field(h, "a2:backing");
        (arr != 0 && !data.direct).then(|| (arr, self.buf_field(h, "a2:arrayOffset") as usize, self.buf_field(h, "a2:arrayWidth").max(1) as usize))
    }

    fn buf(&self, h: u32, pc: usize) -> Result<Buf, VmError> {
        if h == 0 { return Err(VmError::NullPointer { pc }); }
        match self.object(h).map(|o| &o.kind) {
            Some(ObjectKind::RustByteBuffer { data, pos, limit, le, scale }) =>
                Ok(Buf { h, data: data.clone(), pos: *pos, limit: *limit, le: *le, scale: (*scale).max(1) }),
            _ => Err(VmError::BadHandle { handle: h, pc }),
        }
    }

    fn set_cursor(&mut self, h: u32, p: usize, l: usize) {
        if let Some(ObjectKind::RustByteBuffer { pos, limit, .. }) = self.heap.get_mut(h.wrapping_sub(1) as usize).map(|o| &mut o.kind) {
            (*pos, *limit) = (p, l);
        }
    }

    /// Bytes `at..at+n` del buffer.
    fn buf_read(&self, b: &Buf, at: usize, n: usize) -> Vec<u8> {
        if let Some((arr, off, w)) = self.backing(b.h, &b.data) {
            if let Some(ObjectKind::Array { elems, .. }) = self.object(arr).map(|o| &o.kind) {
                let from = off + at / w;
                return elems.read_le(from, n / w, w);
            }
        }
        b.data.get(at..at + n).unwrap_or(&[]).to_vec()
    }

    fn buf_write(&mut self, b: &mut Buf, at: usize, bytes: &[u8]) {
        if let Some(d) = b.data.get_mut(at..at + bytes.len()) { d.copy_from_slice(bytes); }
        let arr = self.buf_field(b.h, "a2:backing");
        if arr == 0 { return; }
        let (off, w) = (self.buf_field(b.h, "a2:arrayOffset") as usize, self.buf_field(b.h, "a2:arrayWidth").max(1) as usize);
        if let Some(ObjectKind::Array { elems, .. }) = self.heap.get_mut(arr.wrapping_sub(1) as usize).map(|o| &mut o.kind) {
            if w == 1 { return elems.write_bytes(off + at, bytes); }
            for (i, c) in bytes.chunks_exact(w).enumerate() { if !elems.set(off + at / w + i, read_u(c, 0, w, true)) { break; } }
        }
    }

    pub(crate) fn bb_take(&self, handle: u32, pc: usize) -> Result<(SharedBytes, usize, usize, bool, usize), VmError> {
        let b = self.buf(handle, pc)?;
        let data = if self.backing(handle, &b.data).is_some() { self.buf_read(&b, 0, b.data.len()).into() } else { b.data };
        Ok((data, b.pos, b.limit, b.le, b.scale))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bb_store(&mut self, handle: u32, data: SharedBytes, pos: usize, limit: usize, _le: bool, _scale: usize, pc: usize) -> Result<(), VmError> {
        let mut b = self.buf(handle, pc)?;
        // Sin tabla, `data` es la propia memoria del buffer.
        if data.as_ptr() != b.data.as_ptr() { self.buf_write(&mut b, 0, &data); }
        self.set_cursor(handle, pos, limit);
        Ok(())
    }

    /// Otra vista de la misma memoria desde el byte `start`.
    fn buf_view(&mut self, b: &Buf, class: &str, bytes: std::ops::Range<usize>, cursor: (usize, usize), le: bool, scale: usize) -> u32 {
        let start = bytes.start;
        let h = self.new_byte_buffer(class, b.data.view(bytes), cursor.0, cursor.1, le, scale);
        let arr = self.buf_field(b.h, "a2:backing");
        if arr != 0 {
            let w = self.buf_field(b.h, "a2:arrayWidth").max(1);
            let off = self.buf_field(b.h, "a2:arrayOffset") + start as u32 / w;
            self.set_buf_field(h, "a2:backing", arr);
            self.set_buf_field(h, "a2:arrayOffset", off);
            self.set_buf_field(h, "a2:arrayWidth", w);
        }
        if self.buf_field(b.h, "a2:readOnly") != 0 { self.set_buf_field(h, "a2:readOnly", 1); }
        h
    }

    /// Los elementos que quedan, de `pos` a `limit`.
    fn buf_rest(&self, b: &Buf) -> Vec<u64> {
        self.buf_read(b, b.pos * b.scale, b.left() * b.scale).chunks_exact(b.scale).map(|c| read_u(c, 0, b.scale, b.le)).collect()
    }

    pub(super) fn native_byte_buffer_fn(&mut self, args: &[u32], name: &str, sig: &str, pc: usize) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let close = sig.find(')').unwrap_or(0);
        let (params, ret) = (&sig[1..close.max(1)], &sig[close + 1..]);
        if matches!(name, "allocate" | "allocateDirect" | "wrap") {
            let (class, e, w, _) = KINDS.iter().copied().find(|k| k.0 == ret).unwrap_or(KINDS[0]);
            // Los buffers de tablas usan el orden de la máquina; los de bytes, el de red.
            let le = e != 'B';
            if name != "wrap" {
                let n = a(0) as i32;
                if n < 0 { return Err(VmError::IllegalArgument(format!("capacity < 0: ({n} < 0)"))); }
                let mut data = SharedBytes::from(vec![0; n as usize * w]);
                data.direct = name == "allocateDirect";
                return Ok(Outcome::ReturnObject(self.new_byte_buffer(class, data, 0, n as usize, le, w)));
            }
            let len = self.array_len_checked(a(0), pc)?;
            let (off, n) = if params.ends_with("II") { check(a(1) as i32, a(2) as i32, len)? } else { (0, len) };
            let h = self.new_byte_buffer(class, vec![0; len * w], off, off + n, le, w);
            self.set_buf_field(h, "a2:backing", a(0));
            self.set_buf_field(h, "a2:arrayWidth", w as u32);
            return Ok(Outcome::ReturnObject(h));
        }

        let me = a(0);
        let mut b = self.buf(me, pc)?;
        let class = self.object(me).map_or_else(String::new, |o| o.class.to_string());
        let kind = KINDS.iter().find(|k| k.0 == class).map_or('B', |k| k.1);
        let view_class = if kind == 'B' { BYTE_BUFFER } else { class.as_str() };
        let (cap, scale) = (b.cap(), b.scale);
        let this = Ok(Outcome::ReturnObject(me));
        let mark = self.buf_field(me, "a2:mark") as usize;
        if (name.starts_with("put") || name == "compact") && self.buf_field(me, "a2:readOnly") != 0 { return Err(throw("ReadOnlyBufferException")); }

        // getInt/putLong… de ByteBuffer, y get/put de un elemento.
        let bulk = params.contains('[') || params.contains("Buffer;");
        if let Some(what) = name.strip_prefix("get").or_else(|| name.strip_prefix("put")).filter(|_| !bulk) {
            let (e, w) = if what.is_empty() { (kind, scale) } else { KINDS.iter().find(|k| k.3 == what).map(|k| (k.1, k.2)).ok_or_else(|| VmError::NoSuchMethod(format!("ByteBuffer.{name}")))? };
            let put = name.starts_with("put");
            let absolute = params.starts_with('I') && params.len() == 1 + put as usize;
            let (at, step) = (if absolute { a(1) as i32 } else { b.pos as i32 }, w / scale);
            if at < 0 || at as usize + step > b.limit {
                return Err(if absolute { index_error(at) } else if put { VmError::BufferOverflow } else { VmError::BufferUnderflow });
            }
            let at = at as usize;
            if !absolute { self.set_cursor(me, b.pos + step, b.limit); }
            if !put {
                let bytes = self.buf_read(&b, at * scale, w);
                return Ok(element(e, read_u(&bytes, 0, w, b.le)));
            }
            let i = 1 + absolute as usize;
            let v = if w == 8 { wide_arg(args, i) as u64 } else { a(i) as u64 };
            let mut bytes = [0u8; 8];
            write_u(&mut bytes, 0, w, b.le, v);
            self.buf_write(&mut b, at * scale, &bytes[..w]);
            return this;
        }

        match name {
            "get" | "put" => {
                let absolute = params.starts_with('I');
                let i = 1 + absolute as usize;
                let from = if absolute { a(1) as i32 } else { b.pos as i32 };
                let put = name == "put";
                let room = |n: usize| -> Result<usize, VmError> {
                    if absolute { return check(from, n as i32, b.limit).map(|r| r.0); }
                    if n > b.left() { return Err(if put { VmError::BufferOverflow } else { VmError::BufferUnderflow }); }
                    Ok(b.pos)
                };
                let n;
                if params.contains("Buffer;") {
                    // put(otro) y put(índice, otro, desde, n)
                    let src = self.buf(a(i), pc)?;
                    if !absolute && src.h == me { return Err(VmError::IllegalArgument("The source buffer is this buffer".into())); }
                    let (s, c) = if absolute { check(a(i + 1) as i32, a(i + 2) as i32, src.limit)? } else { (src.pos, src.left()) };
                    n = c;
                    let at = room(n)?;
                    let mut bytes = self.buf_read(&src, s * src.scale, n * src.scale);
                    if src.le != b.le && scale > 1 { bytes.chunks_exact_mut(scale).for_each(|c| c.reverse()); }
                    self.buf_write(&mut b, at * scale, &bytes);
                    if !absolute { self.set_cursor(src.h, src.limit, src.limit); }
                } else {
                    let arr = a(i);
                    let len = self.array_len_checked(arr, pc)?;
                    let (off, c) = if params.ends_with("II") { check(a(i + 1) as i32, a(i + 2) as i32, len)? } else { (0, len) };
                    n = c;
                    let at = room(n)?;
                    if put {
                        let mut bytes = vec![0u8; n * scale];
                        if let Some(ObjectKind::Array { elems, .. }) = self.object(arr).map(|o| &o.kind) {
                            if scale == 1 { bytes = elems.read_le(off, n, 1); }
                            else { for (i, d) in bytes.chunks_exact_mut(scale).enumerate() { write_u(d, 0, scale, b.le, elems.get(off + i).unwrap_or(0)); } }
                        }
                        self.buf_write(&mut b, at * scale, &bytes);
                    } else {
                        let bytes = self.buf_read(&b, at * scale, n * scale);
                        if let Some(ObjectKind::Array { elems, .. }) = self.heap.get_mut(arr.wrapping_sub(1) as usize).map(|o| &mut o.kind) {
                            if scale == 1 { elems.write_bytes(off, &bytes); }
                            else { for (i, s) in bytes.chunks_exact(scale).enumerate() { elems.set(off + i, read_u(s, 0, scale, b.le)); } }
                        }
                    }
                }
                if !absolute { self.set_cursor(me, b.pos + n, b.limit); }
                this
            }
            "position" | "limit" if params.is_empty() => Ok(Outcome::ReturnInt(if name == "limit" { b.limit } else { b.pos } as i32)),
            "position" => {
                let n = a(1) as i32;
                if n < 0 || n as usize > b.limit { return Err(VmError::IllegalArgument(if n < 0 { format!("newPosition < 0: ({n} < 0)") } else { format!("newPosition > limit: ({n} > {})", b.limit) })); }
                if mark > n as usize + 1 { self.set_buf_field(me, "a2:mark", 0); }
                self.set_cursor(me, n as usize, b.limit);
                this
            }
            "limit" => {
                let n = a(1) as i32;
                if n < 0 || n as usize > cap { return Err(VmError::IllegalArgument(if n < 0 { format!("newLimit < 0: ({n} < 0)") } else { format!("newLimit > capacity: ({n} > {cap})") })); }
                if mark > n as usize + 1 { self.set_buf_field(me, "a2:mark", 0); }
                self.set_cursor(me, b.pos.min(n as usize), n as usize);
                this
            }
            "mark" => { self.set_buf_field(me, "a2:mark", b.pos as u32 + 1); this }
            "reset" => {
                if mark == 0 { return Err(throw("InvalidMarkException")); }
                self.set_cursor(me, mark - 1, b.limit);
                this
            }
            "flip" | "clear" | "rewind" => {
                self.set_cursor(me, 0, match name { "flip" => b.pos, "clear" => cap, _ => b.limit });
                if mark != 0 { self.set_buf_field(me, "a2:mark", 0); }
                this
            }
            "compact" => {
                let rest = self.buf_read(&b, b.pos * scale, b.left() * scale);
                let left = b.left();
                self.buf_write(&mut b, 0, &rest);
                if mark != 0 { self.set_buf_field(me, "a2:mark", 0); }
                self.set_cursor(me, left, cap);
                this
            }
            "capacity" => Ok(Outcome::ReturnInt(cap as i32)),
            "remaining" => Ok(Outcome::ReturnInt(b.left() as i32)),
            "hasRemaining" => Ok(Outcome::ReturnInt((b.pos < b.limit) as i32)),
            "isDirect" => Ok(Outcome::ReturnInt(b.data.direct as i32)),
            "isReadOnly" => Ok(Outcome::ReturnInt(self.buf_field(me, "a2:readOnly") as i32)),
            "hasArray" | "array" | "arrayOffset" => {
                // Un IntBuffer que es vista de bytes no tiene tabla propia.
                let arr = self.buf_field(me, "a2:backing");
                let foreign = b.data.is_foreign() || arr != 0 && self.buf_field(me, "a2:arrayWidth").max(1) as usize != scale || arr == 0 && b.data.direct && kind != 'B';
                let read_only = self.buf_field(me, "a2:readOnly") != 0;
                // La tabla de la memoria directa es una copia: lo que se escribe
                // en ella no llega al buffer. Quien pregunta usa otro camino.
                if name == "hasArray" { return Ok(Outcome::ReturnInt((!foreign && !read_only && !b.data.direct) as i32)); }
                if read_only { return Err(throw("ReadOnlyBufferException")); }
                if foreign { return Err(VmError::Throw("Ljava/lang/UnsupportedOperationException;".into(), String::new())); }
                if name == "arrayOffset" { return Ok(Outcome::ReturnInt(self.buf_field(me, "a2:arrayOffset") as i32)); }
                if arr != 0 { return Ok(Outcome::ReturnObject(arr)); }
                let h = self.alloc_array(&format!("[{kind}"), cap)?;
                let bytes = self.buf_read(&b, 0, cap * scale);
                if let Some(ObjectKind::Array { elems, .. }) = self.heap.get_mut(h.wrapping_sub(1) as usize).map(|o| &mut o.kind) {
                    for (i, s) in bytes.chunks_exact(scale).enumerate() { elems.set(i, read_u(s, 0, scale, b.le)); }
                }
                self.set_buf_field(me, "a2:backing", h);
                self.set_buf_field(me, "a2:arrayWidth", scale as u32);
                Ok(Outcome::ReturnObject(h))
            }
            // La constante: las apps la comparan con `==`.
            "order" if params.is_empty() => {
                let class = "Ljava/nio/ByteOrder;".to_string();
                let key = (class.clone(), if b.le { "LITTLE_ENDIAN" } else { "BIG_ENDIAN" }.to_string(), class);
                Ok(Outcome::ReturnObject(self.statics.get(&key).copied().unwrap_or(0)))
            }
            "order" => {
                let new = matches!(self.object(a(1)).map(|o| &o.kind), Some(ObjectKind::RustByteOrder(true)));
                if let Some(ObjectKind::RustByteBuffer { le, .. }) = self.heap.get_mut(me.wrapping_sub(1) as usize).map(|o| &mut o.kind) { *le = new; }
                this
            }
            // Una vista nueva de bytes vuelve al orden de red.
            "duplicate" | "asReadOnlyBuffer" => {
                let h = self.buf_view(&b, view_class, 0..b.data.len(), (b.pos, b.limit), b.le && kind != 'B', scale);
                self.set_buf_field(h, "a2:mark", mark as u32);
                if name == "asReadOnlyBuffer" { self.set_buf_field(h, "a2:readOnly", 1); }
                Ok(Outcome::ReturnObject(h))
            }
            "slice" => {
                let (from, n) = if params.is_empty() { (b.pos, b.left()) } else { check(a(1) as i32, a(2) as i32, b.limit)? };
                Ok(Outcome::ReturnObject(self.buf_view(&b, view_class, from * scale..(from + n) * scale, (0, n), b.le && kind != 'B', scale)))
            }
            _ if name.starts_with("as") => {
                let Some(k) = KINDS.iter().find(|k| k.0 == ret) else { return Err(VmError::NoSuchMethod(format!("ByteBuffer.{name}"))) };
                let n = b.left() * scale / k.2;
                let start = b.pos * scale;
                Ok(Outcome::ReturnObject(self.buf_view(&b, k.0, start..start + n * k.2, (0, n), b.le, k.2)))
            }
            "hashCode" => Ok(Outcome::ReturnInt(self.buf_rest(&b).iter().rev().fold(1i32, |h, v| {
                h.wrapping_mul(31).wrapping_add(match element(kind, *v) { Outcome::ReturnInt(i) => i, _ => *v as i32 })
            }))),
            "equals" => {
                let same = self.object_class(a(1)).is_some_and(|c| KINDS.iter().find(|k| k.0 == c).map_or('B', |k| k.1) == kind);
                Ok(Outcome::ReturnInt(match self.buf(a(1), pc) { Ok(o) if same => self.buf_rest(&b) == self.buf_rest(&o), _ => false } as i32))
            }
            "compareTo" | "mismatch" => {
                let o = self.buf(a(1), pc)?;
                let (x, y) = (self.buf_rest(&b), self.buf_rest(&o));
                let at = x.iter().zip(&y).position(|(p, q)| p != q);
                if name == "mismatch" {
                    return Ok(Outcome::ReturnInt(at.map_or(if x.len() == y.len() { -1 } else { x.len().min(y.len()) as i32 }, |i| i as i32)));
                }
                let Some(i) = at else { return Ok(Outcome::ReturnInt(x.len() as i32 - y.len() as i32)) };
                Ok(Outcome::ReturnInt(match (kind, element(kind, x[i]), element(kind, y[i])) {
                    ('F', ..) => f32::from_bits(x[i] as u32).total_cmp(&f32::from_bits(y[i] as u32)) as i32,
                    ('D', ..) => f64::from_bits(x[i]).total_cmp(&f64::from_bits(y[i])) as i32,
                    ('B' | 'S' | 'C', Outcome::ReturnInt(p), Outcome::ReturnInt(q)) => p - q,
                    (_, Outcome::ReturnInt(p), Outcome::ReturnInt(q)) => p.cmp(&q) as i32,
                    _ => (x[i] as i64).cmp(&(y[i] as i64)) as i32,
                }))
            }
            "toString" => {
                let text = format!("{}[pos={} lim={} cap={cap}]", crate::spaces::java_name(&class), b.pos, b.limit);
                Ok(Outcome::ReturnObject(self.alloc_string(&text)))
            }
            _ => Err(VmError::NoSuchMethod(format!("ByteBuffer.{name}{sig}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(vm: &mut Vm, name: &str, sig: &str, args: &[u32]) -> i64 {
        match vm.native_byte_buffer_fn(args, name, sig, 0) {
            Ok(Outcome::ReturnObject(h)) => h as i64,
            Ok(Outcome::ReturnInt(i)) => i as i64,
            Ok(Outcome::ReturnWide(w)) => w,
            Ok(_) => 0,
            Err(e) => panic!("{name}{sig}: {e:?}"),
        }
    }

    #[test]
    fn views_see_each_other() {
        let mut vm = Vm::empty();
        let b = call(&mut vm, "allocateDirect", "(I)Ljava/nio/ByteBuffer;", &[16]) as u32;
        call(&mut vm, "position", "(I)Ljava/nio/ByteBuffer;", &[b, 8]);
        let s = call(&mut vm, "slice", "()Ljava/nio/ByteBuffer;", &[b]) as u32;
        call(&mut vm, "putInt", "(II)Ljava/nio/ByteBuffer;", &[s, 0, 0x0102_0304]);
        assert_eq!(call(&mut vm, "getInt", "(I)I", &[b, 8]), 0x0102_0304);
        assert_eq!(call(&mut vm, "get", "(I)B", &[b, 11]), 4);
        let i = call(&mut vm, "asIntBuffer", "()Ljava/nio/IntBuffer;", &[b]) as u32;
        assert_eq!(call(&mut vm, "get", "()I", &[i]), 0x0102_0304);
        assert_eq!(call(&mut vm, "remaining", "()I", &[i]), 1);
        assert_eq!(call(&mut vm, "isDirect", "()Z", &[i]), 1);
        assert_eq!(call(&mut vm, "hasArray", "()Z", &[b]), 0);
    }

    #[test]
    fn wrapped_arrays_are_shared() {
        let mut vm = Vm::empty();
        let arr = vm.alloc_array("[F", 4).unwrap();
        let f = call(&mut vm, "wrap", "([F)Ljava/nio/FloatBuffer;", &[arr]) as u32;
        call(&mut vm, "put", "(IF)Ljava/nio/FloatBuffer;", &[f, 2, 1.5f32.to_bits()]);
        assert_eq!(vm.array_get_at(arr, 2).unwrap() as u32, 1.5f32.to_bits());
        vm.array_set_at(arr, 3, 2.5f32.to_bits() as u64).unwrap();
        assert_eq!(call(&mut vm, "get", "(I)F", &[f, 3]) as u32, 2.5f32.to_bits());

        let bytes = vm.alloc_byte_array(&[1, 2, 3, 4, 5]);
        let b = call(&mut vm, "wrap", "([BII)Ljava/nio/ByteBuffer;", &[bytes, 1, 3]) as u32;
        let s = call(&mut vm, "slice", "()Ljava/nio/ByteBuffer;", &[b]) as u32;
        assert_eq!(call(&mut vm, "arrayOffset", "()I", &[s]), 1);
        call(&mut vm, "put", "(B)Ljava/nio/ByteBuffer;", &[s, 9]);
        assert_eq!(vm.read_byte_array(bytes), [1, 9, 3, 4, 5]);
    }

    #[test]
    fn bulk_copies_and_compact() {
        let mut vm = Vm::empty();
        let src = vm.alloc_byte_array(&[1, 2, 3, 4]);
        let from = call(&mut vm, "wrap", "([B)Ljava/nio/ByteBuffer;", &[src]) as u32;
        let to = call(&mut vm, "allocate", "(I)Ljava/nio/ByteBuffer;", &[6]) as u32;
        call(&mut vm, "put", "(Ljava/nio/ByteBuffer;)Ljava/nio/ByteBuffer;", &[to, from]);
        assert_eq!(call(&mut vm, "hasRemaining", "()Z", &[from]), 0);
        call(&mut vm, "flip", "()Ljava/nio/ByteBuffer;", &[to]);
        call(&mut vm, "get", "()B", &[to]);
        call(&mut vm, "compact", "()Ljava/nio/ByteBuffer;", &[to]);
        assert_eq!(call(&mut vm, "position", "()I", &[to]), 3);
        assert_eq!(call(&mut vm, "get", "(I)B", &[to, 0]), 2);
        assert!(matches!(vm.native_byte_buffer_fn(&[to, from, 0], "put", "(ILjava/nio/ByteBuffer;II)Ljava/nio/ByteBuffer;", 0), Err(_)));
        let ro = call(&mut vm, "asReadOnlyBuffer", "()Ljava/nio/ByteBuffer;", &[to]) as u32;
        assert!(matches!(vm.native_byte_buffer_fn(&[ro, 1], "put", "(B)Ljava/nio/ByteBuffer;", 0), Err(VmError::Throw(..))));
        assert!(matches!(vm.native_byte_buffer_fn(&[to], "reset", "()Ljava/nio/ByteBuffer;", 0), Err(VmError::Throw(..))));
    }
}
