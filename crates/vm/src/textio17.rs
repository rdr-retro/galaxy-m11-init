//! Lectores y escritores de texto de Android 17: `InputStreamReader`,
//! `BufferedReader`, `OutputStreamWriter` y `BufferedWriter` con su
//! codificación. Los de Android 2 siguen en `natives.rs`.
use crate::nio::{decode_some, encode_units, Cs};
use crate::*;
use std::collections::VecDeque;

const WRITER: &str = "Ljava/io/Writer;";
const STRING_WRITER: &str = "(Ljava/lang/String;)V";
const CHUNK: usize = 8192;

/// Lo leído y no entregado de un lector, o lo pendiente de un escritor.
#[derive(Default)]
pub(crate) struct TextIo {
    cs: Cs,
    bytes: Vec<u8>,
    chars: VecDeque<u16>,
    skip_lf: bool,
    /// `mark`: lo entregado desde entonces, y cuánto se guarda.
    marked: Option<(Vec<u16>, usize)>,
}

fn closed() -> VmError { VmError::Io("Stream closed".into()) }

impl Vm {
    pub(crate) fn register_textio17(&mut self) {
        let cs = "Ljava/nio/charset/Charset;";
        let add: [(&str, NativeFn, Vec<(&str, String)>); 7] = [
            ("Ljava/io/InputStreamReader;", NativeFn::InputStreamReaderInit, vec![("<init>", format!("(Ljava/io/InputStream;{cs})V")), ("<init>", "(Ljava/io/InputStream;Ljava/nio/charset/CharsetDecoder;)V".into())]),
            ("Ljava/io/OutputStreamWriter;", NativeFn::OutputStreamWriterInit, vec![("<init>", format!("(Ljava/io/OutputStream;{cs})V")), ("<init>", "(Ljava/io/OutputStream;Ljava/nio/charset/CharsetEncoder;)V".into())]),
            ("Ljava/io/FileReader;", NativeFn::InputStreamReaderInit, vec![("<init>", format!("(Ljava/lang/String;{cs})V")), ("<init>", format!("(Ljava/io/File;{cs})V"))]),
            ("Ljava/io/FileWriter;", NativeFn::OutputStreamWriterInit, vec![("<init>", "(Ljava/lang/String;Z)V".into()), ("<init>", "(Ljava/io/File;Z)V".into())]),
            ("Ljava/io/BufferedReader;", NativeFn::BufferedReaderFn, vec![("skip", "(J)J".into())]),
            ("Ljava/io/BufferedWriter;", NativeFn::BufferedWriterInit, vec![("<init>", "(Ljava/io/Writer;I)V".into())]),
            (WRITER, NativeFn::AndroidFrameworkFn, [("<init>", "()V"), ("write", "(I)V"), ("write", "([C)V"), ("write", STRING_WRITER), ("write", "(Ljava/lang/String;II)V"),
                ("append", "(C)Ljava/io/Writer;"), ("append", "(Ljava/lang/CharSequence;)Ljava/io/Writer;"), ("append", "(Ljava/lang/CharSequence;II)Ljava/io/Writer;")]
                .map(|(n, s)| (n, s.to_string())).to_vec()),
        ];
        for (class, native, methods) in add {
            let Some(info) = self.classes.get_mut(class) else { continue };
            for (n, s) in methods {
                if info.methods.iter().any(|m| m.name == n && m.signature == s) { continue; }
                info.methods.push(MethodInfo { name: n.into(), access_flags: 1, signature: s, kind: MethodKind::Native(native.clone()) });
            }
        }
    }

    /// Codificación pedida al crear un lector o escritor: nombre o Charset.
    fn text_charset(&mut self, h: u32) -> Cs {
        if h == 0 { return Cs::default(); }
        if let Some(name) = self.string_value(h) { return Cs::of(name); }
        let class = self.object_class(h).unwrap_or("").to_string();
        if !class.contains("CharsetDecoder") && !class.contains("CharsetEncoder") { return self.charset_of(h); }
        match self.call_instance(h, "charset", "()Ljava/nio/charset/Charset;", &[h]) {
            Ok(Outcome::ReturnObject(c)) if c != 0 => self.charset_of(c),
            _ => Cs::default(),
        }
    }

    /// Lector o escritor recién creado; `with` es su codificación, si la trae.
    pub(crate) fn text_start(&mut self, h: u32, with: u32) {
        if self.api_profile != ApiProfile::Android17 { return; }
        let given = self.string_value(with).is_some() || self.object_class(with).is_some_and(|c| c.contains("Charset"));
        let cs = if given { self.text_charset(with) } else { Cs::default() };
        self.text_io.insert(h, TextIo { cs, ..Default::default() });
    }

    /// Deja de apuntar a lo que hay debajo: ya está cerrado.
    pub(crate) fn text_detach(&mut self, h: u32) {
        self.text_io.remove(&h);
        let Some(o) = self.heap.get_mut(h.wrapping_sub(1) as usize) else { return };
        match &mut o.kind {
            ObjectKind::RustInputStreamReader(i) | ObjectKind::RustOutputStreamWriter(i) => *i = 0,
            ObjectKind::RustBufferedReader { inner, .. } | ObjectKind::RustBufferedWriter { inner, .. } => *inner = 0,
            _ => {}
        }
    }

    pub(crate) fn text_close(&mut self, h: u32, inner: u32) -> Result<Outcome, VmError> {
        self.text_detach(h);
        if inner != 0 { self.call_instance(inner, "close", "()V", &[inner])?; }
        Ok(Outcome::ReturnVoid)
    }

    fn text(&mut self, h: u32) -> &mut TextIo { self.text_io.entry(h).or_default() }

    /// Pide más texto a lo que haya debajo. Falso si se ha acabado.
    fn text_fill(&mut self, h: u32, inner: u32, bytes: bool) -> Result<bool, VmError> {
        let mark = self.local_roots.len();
        let r = (|| loop {
            let arr = self.alloc_array(if bytes { "[B" } else { "[C" }, CHUNK)?;
            self.local_roots.push(arr);
            let sig = if bytes { "([BII)I" } else { "([CII)I" };
            let n = match self.call_instance(inner, "read", sig, &[inner, arr, 0, CHUNK as u32])? { Outcome::ReturnInt(n) => n, _ => -1 };
            let end = n < 0;
            let units: Vec<u16> = (0..n.max(0) as usize).filter_map(|i| self.array_get_at(arr, i).ok()).map(|v| v as u16).collect();
            let t = self.text(h);
            if bytes {
                t.bytes.extend(units.iter().map(|u| *u as u8));
                let (chars, used) = decode_some(t.cs, &t.bytes, end);
                t.bytes.drain(..used);
                t.chars.extend(chars);
            } else { t.chars.extend(units); }
            if !t.chars.is_empty() { return Ok(true); }
            if end { return Ok(false); }
        })();
        self.local_roots.truncate(mark);
        r
    }

    /// Hasta `max` letras; None al final.
    fn text_take(&mut self, h: u32, inner: u32, bytes: bool, max: usize) -> Result<Option<Vec<u16>>, VmError> {
        if inner == 0 { return Err(closed()); }
        if max == 0 { return Ok(Some(vec![])); }
        loop {
            if self.text(h).chars.is_empty() && !self.text_fill(h, inner, bytes)? { return Ok(None); }
            let t = self.text(h);
            if std::mem::take(&mut t.skip_lf) && t.chars.front() == Some(&10) { t.chars.pop_front(); continue; }
            let n = max.min(t.chars.len());
            let out: Vec<u16> = t.chars.drain(..n).collect();
            if let Some((seen, limit)) = &mut t.marked {
                seen.extend(&out);
                if seen.len() > (*limit).max(CHUNK) { t.marked = None; }
            }
            return Ok(Some(out));
        }
    }

    /// `InputStreamReader` (sobre bytes) y `BufferedReader` (sobre otro lector).
    pub(crate) fn text_reader_call(&mut self, args: &[u32], sig: &str, name: &str, inner: u32, bytes: bool) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let h = a(0);
        Ok(match (name, sig) {
            ("read", "()I") => Outcome::ReturnInt(self.text_take(h, inner, bytes, 1)?.map_or(-1, |c| c[0] as i32)),
            ("read", _) => {
                if a(1) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                let size = self.array_len(a(1)).unwrap_or(0);
                let (off, len) = if sig == "([CII)I" { (a(2) as usize, a(3) as usize) } else { (0, size) };
                if off.checked_add(len).is_none_or(|e| e > size) { return Err(VmError::Throw("Ljava/lang/IndexOutOfBoundsException;".into(), String::new())); }
                let Some(c) = self.text_take(h, inner, bytes, len)? else { return Ok(Outcome::ReturnInt(-1)) };
                for (i, u) in c.iter().enumerate() { self.array_set_at(a(1), off + i, *u as u64)?; }
                Outcome::ReturnInt(c.len() as i32)
            }
            ("readLine", _) => {
                let mut line = Vec::new();
                let mut any = false;
                while let Some(c) = self.text_take(h, inner, bytes, 1)? {
                    any = true;
                    if c[0] == 13 { self.text(h).skip_lf = true; }
                    if c[0] == 10 || c[0] == 13 { break; }
                    line.push(c[0]);
                }
                Outcome::ReturnObject(if any { self.alloc_string(&String::from_utf16_lossy(&line)) } else { 0 })
            }
            ("skip", _) => {
                let want = (u64::from(a(1)) | u64::from(a(2)) << 32) as i64;
                if want < 0 { return Err(VmError::IllegalArgument("skip value is negative".into())); }
                let mut left = want as usize;
                while left > 0 {
                    let Some(c) = self.text_take(h, inner, bytes, left.min(CHUNK))? else { break };
                    left -= c.len();
                }
                Outcome::ReturnWide(want - left as i64)
            }
            ("ready", _) => {
                if inner == 0 { return Err(closed()); }
                if !self.text(h).chars.is_empty() { return Ok(Outcome::ReturnInt(1)); }
                let (n, s) = if bytes { ("available", "()I") } else { ("ready", "()Z") };
                let more = matches!(self.call_instance(inner, n, s, &[inner])?, Outcome::ReturnInt(n) if n > 0);
                Outcome::ReturnInt(more as i32)
            }
            ("mark", _) if !bytes => { self.text(h).marked = Some((vec![], a(1) as usize)); Outcome::ReturnVoid }
            ("reset", _) if !bytes => {
                let t = self.text(h);
                let Some((seen, _)) = &mut t.marked else { return Err(VmError::Io("Mark invalid".into())) };
                for u in std::mem::take(seen).into_iter().rev() { t.chars.push_front(u); }
                Outcome::ReturnVoid
            }
            ("mark" | "reset", _) => return Err(VmError::Io(format!("{name}() not supported"))),
            ("markSupported", _) => Outcome::ReturnInt(i32::from(!bytes)),
            _ => return Err(VmError::NoSuchMethod(format!("Reader.{name}"))),
        })
    }

    /// Letras que lleva una llamada a `write`.
    fn written(&mut self, args: &[u32], sig: &str) -> Result<Vec<u16>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if sig == "(I)V" { return Ok(vec![a(1) as u16]); }
        if a(1) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let all: Vec<u16> = if sig.starts_with("([C") {
            (0..self.array_len(a(1)).unwrap_or(0)).filter_map(|i| self.array_get_at(a(1), i).ok()).map(|v| v as u16).collect()
        } else { self.string_value(a(1)).unwrap_or("").encode_utf16().collect() };
        if !sig.ends_with("II)V") { return Ok(all); }
        let (off, len) = (a(2) as usize, a(3) as usize);
        off.checked_add(len).and_then(|e| all.get(off..e)).map(<[u16]>::to_vec)
            .ok_or_else(|| VmError::Throw("Ljava/lang/IndexOutOfBoundsException;".into(), String::new()))
    }

    fn pass_chars(&mut self, to: u32, units: &[u16]) -> Result<(), VmError> {
        let arr = self.alloc_array("[C", units.len())?;
        for (i, u) in units.iter().enumerate() { self.array_set_at(arr, i, *u as u64)?; }
        self.local_roots.push(arr);
        let r = self.call_instance(to, "write", "([CII)V", &[to, arr, 0, units.len() as u32]);
        self.local_roots.pop();
        r.map(|_| ())
    }

    /// `OutputStreamWriter` (a bytes) y `BufferedWriter` (a otro escritor).
    pub(crate) fn text_writer_call(&mut self, args: &[u32], sig: &str, name: &str, inner: u32, bytes: bool) -> Result<Outcome, VmError> {
        let h = args.first().copied().unwrap_or(0);
        if inner == 0 { return if name == "close" { Ok(Outcome::ReturnVoid) } else { Err(closed()) }; }
        if name == "write" || name == "newLine" {
            let units = if name == "newLine" { vec![10] } else { self.written(args, sig)? };
            let t = self.text(h);
            t.chars.extend(units);
            if !bytes && t.chars.len() < CHUNK { return Ok(Outcome::ReturnVoid); }
        } else if !matches!(name, "flush" | "close") { return Err(VmError::NoSuchMethod(format!("Writer.{name}"))); }
        let t = self.text(h);
        let units: Vec<u16> = t.chars.drain(..).collect();
        if !bytes {
            if !units.is_empty() { self.pass_chars(inner, &units)?; }
        } else {
            // Medio emoji espera a su otra mitad.
            let (out, used) = encode_units(t.cs, &units, name == "close");
            t.chars.extend(&units[used..]);
            if !out.is_empty() {
                let arr = self.alloc_array("[B", out.len())?;
                for (i, b) in out.iter().enumerate() { self.array_set_at(arr, i, *b as u64)?; }
                self.local_roots.push(arr);
                let r = self.call_instance(inner, "write", "([BII)V", &[inner, arr, 0, out.len() as u32]);
                self.local_roots.pop();
                r?;
            }
        }
        if name != "write" && name != "newLine" { self.call_instance(inner, name, "()V", &[inner])?; }
        Ok(Outcome::ReturnVoid)
    }

    /// `java.io.Writer`: todo acaba en el `write(char[], int, int)` de la app.
    pub(crate) fn writer_base(&mut self, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        Some(match name {
            "<init>" => Ok(Outcome::ReturnVoid),
            "write" => self.written(args, sig).and_then(|u| self.pass_chars(recv, &u)).map(|_| Outcome::ReturnVoid),
            "append" => (|| {
                if sig.starts_with("(C)") { self.call_instance(recv, "write", "(I)V", &[recv, a(1)])?; return Ok(Outcome::ReturnObject(recv)); }
                let mut text = if a(1) == 0 { "null".to_string() } else {
                    match self.call_instance(a(1), "toString", "()Ljava/lang/String;", &[a(1)])? { Outcome::ReturnObject(s) => self.string_value(s).unwrap_or("").to_string(), _ => String::new() }
                };
                if sig.starts_with("(Ljava/lang/CharSequence;II)") {
                    let u: Vec<u16> = text.encode_utf16().collect();
                    let part = u.get(a(2) as usize..a(3) as usize).ok_or_else(|| VmError::Throw("Ljava/lang/IndexOutOfBoundsException;".into(), String::new()))?;
                    text = String::from_utf16_lossy(part);
                }
                let s = self.alloc_string(&text);
                self.call_instance(recv, "write", STRING_WRITER, &[recv, s])?;
                Ok(Outcome::ReturnObject(recv))
            })(),
            _ => return None,
        })
    }

    /// `InputStream.read(byte[], …)` de una app que solo define `read()`.
    pub(crate) fn read_by_bytes(&mut self, recv: u32, buf: u32, off: usize, len: usize) -> Result<Outcome, VmError> {
        for i in 0..len {
            let b = match self.call_instance(recv, "read", "()I", &[recv]) {
                Ok(Outcome::ReturnInt(b)) if b >= 0 => b,
                // Un fallo a medias no pierde lo ya leído.
                Err(e) if i == 0 => return Err(e),
                _ => return Ok(Outcome::ReturnInt(if i == 0 { -1 } else { i as i32 })),
            };
            self.array_set_at(buf, off + i, b as u64 & 0xff)?;
        }
        Ok(Outcome::ReturnInt(len as i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_texto_conserva_tildes_y_emojis() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let out = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
        vm.call_instance(out, "<init>", "()V", &[out]).unwrap();
        let w = vm.alloc_object("Ljava/io/OutputStreamWriter;").unwrap();
        vm.call_instance(w, "<init>", "(Ljava/io/OutputStream;)V", &[w, out]).unwrap();
        let b = vm.alloc_object("Ljava/io/BufferedWriter;").unwrap();
        vm.call_instance(b, "<init>", "(Ljava/io/Writer;)V", &[b, w]).unwrap();
        let text = "Año nuevo 🎉\r\nfin";
        let s = vm.alloc_string(text);
        vm.call_instance(b, "write", STRING_WRITER, &[b, s]).unwrap();
        vm.call_instance(b, "close", "()V", &[b]).unwrap();
        let Outcome::ReturnObject(arr) = vm.call_instance(out, "toByteArray", "()[B", &[out]).unwrap() else { panic!() };
        let bytes: Vec<u8> = (0..vm.array_len(arr).unwrap()).map(|i| vm.array_get_at(arr, i).unwrap() as u8).collect();
        assert_eq!(bytes, text.as_bytes());

        let i = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
        vm.call_instance(i, "<init>", "([B)V", &[i, arr]).unwrap();
        let r = vm.alloc_object("Ljava/io/InputStreamReader;").unwrap();
        vm.call_instance(r, "<init>", "(Ljava/io/InputStream;)V", &[r, i]).unwrap();
        let b = vm.alloc_object("Ljava/io/BufferedReader;").unwrap();
        vm.call_instance(b, "<init>", "(Ljava/io/Reader;)V", &[b, r]).unwrap();
        for want in [Some("Año nuevo 🎉"), Some("fin"), None] {
            let Outcome::ReturnObject(l) = vm.call_instance(b, "readLine", "()Ljava/lang/String;", &[b]).unwrap() else { panic!() };
            assert_eq!(vm.string_value(l), want);
        }
    }

    #[test]
    fn una_letra_partida_espera_al_resto() {
        assert_eq!(decode_some(Cs::Utf8, &[b'a', 0xc3], false), (vec![97], 1));
        assert_eq!(decode_some(Cs::Utf8, &[0xc3, 0xb1], false), (vec![0xf1], 2));
        assert_eq!(decode_some(Cs::Utf8, &[b'a', 0xc3], true), (vec![97, 0xfffd], 2));
        assert_eq!(decode_some(Cs::Utf8, &[0xff, b'b'], false), (vec![0xfffd, 98], 2));
    }
}
