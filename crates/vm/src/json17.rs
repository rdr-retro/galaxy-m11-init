//! `android.util.JsonReader` y `JsonWriter`, por piezas como en Android.
use super::*;

const R: &str = "Landroid/util/JsonReader;";
const W: &str = "Landroid/util/JsonWriter;";
const TOKEN: &str = "Landroid/util/JsonToken;";
const STR: &str = "Ljava/lang/String;";
type Reply = Option<Result<Outcome, VmError>>;

fn state(msg: impl Into<String>) -> VmError { VmError::Throw("Ljava/lang/IllegalStateException;".into(), msg.into()) }
fn malformed(at: usize) -> VmError { VmError::Throw("Landroid/util/MalformedJsonException;".into(), format!("Malformed JSON at offset {at}")) }

/// Lector sobre el texto entero. `stack`: `[`/`{` recién abiertos; `,`/`;`
/// tras un elemento de lista u objeto; `:` cuando toca el valor de una clave.
struct Reader<'a> { s: &'a str, at: usize, stack: String }

impl<'a> Reader<'a> {
    fn byte(&self) -> u8 { self.s.as_bytes().get(self.at).copied().unwrap_or(0) }
    fn space(&mut self) { while matches!(self.byte(), b' ' | b'\n' | b'\r' | b'\t') { self.at += 1; } }
    /// Coloca el cursor en el siguiente elemento y da su primer byte
    /// (0 al final; `]` o `}` si la lista o el objeto acaba).
    fn next(&mut self) -> Result<u8, VmError> {
        self.space();
        let c = self.byte();
        match self.stack.as_bytes().last() {
            Some(b',' | b';') if c == b',' => {
                self.at += 1;
                self.space();
                let open = if self.stack.pop() == Some(',') { '[' } else { '{' };
                self.stack.push(open);
                match self.byte() { b']' | b'}' | b',' | 0 => Err(malformed(self.at)), c => Ok(c) }
            }
            Some(b',') if c != b']' => Err(malformed(self.at)),
            Some(b';') if c != b'}' => Err(malformed(self.at)),
            _ => Ok(c),
        }
    }
    /// Un valor terminado: anota que ahora toca coma o cierre.
    fn done(&mut self) {
        if let Some(c) = self.stack.pop() { self.stack.push(match c { '[' | ',' => ',', _ => ';' }); }
    }
    fn string(&mut self) -> Result<String, VmError> {
        if self.byte() != b'"' { return Err(malformed(self.at)); }
        self.at += 1;
        let mut units: Vec<u16> = Vec::new();
        let mut run = self.at;
        loop {
            match self.byte() {
                b'"' => { units.extend(self.s[run..self.at].encode_utf16()); self.at += 1; return Ok(String::from_utf16_lossy(&units)); }
                b'\\' => {
                    units.extend(self.s[run..self.at].encode_utf16());
                    self.at += 2;
                    match self.s.as_bytes().get(self.at - 1) {
                        Some(b'u') => {
                            let hex = self.s.get(self.at..self.at + 4).and_then(|h| u16::from_str_radix(h, 16).ok()).ok_or_else(|| malformed(self.at))?;
                            units.push(hex);
                            self.at += 4;
                        }
                        Some(c) if c.is_ascii() => units.push(match c { b'n' => 10, b't' => 9, b'r' => 13, b'b' => 8, b'f' => 12, c => *c as u16 }),
                        _ => return Err(malformed(self.at)),
                    }
                    run = self.at;
                }
                0 if self.at >= self.s.len() => return Err(malformed(self.at)),
                _ => self.at += 1,
            }
        }
    }
    /// Texto de un valor simple: cadena, número, true, false o null.
    fn literal(&mut self) -> Result<String, VmError> {
        let v = if self.byte() == b'"' { self.string()? } else {
            let from = self.at;
            while matches!(self.byte(), b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b'+' | b'-' | b'.') { self.at += 1; }
            if from == self.at { return Err(malformed(from)); }
            self.s[from..self.at].to_string()
        };
        self.done();
        Ok(v)
    }
    fn name(&mut self) -> Result<String, VmError> {
        let c = self.next()?;
        if self.stack.as_bytes().last() != Some(&b'{') || c != b'"' { return Err(state(format!("Expected a name at offset {}", self.at))); }
        let n = self.string()?;
        self.space();
        if self.byte() != b':' { return Err(malformed(self.at)); }
        self.at += 1;
        self.stack.pop();
        self.stack.push(':');
        Ok(n)
    }
    fn open(&mut self, c: u8) -> Result<(), VmError> {
        if self.next()? != c || self.stack.as_bytes().last() == Some(&b'{') { return Err(state(format!("Expected {} at offset {}", c as char, self.at))); }
        self.at += 1;
        self.stack.push(c as char);
        Ok(())
    }
    fn close(&mut self, c: u8) -> Result<(), VmError> {
        let fits = matches!((c, self.stack.as_bytes().last()), (b']', Some(b'[' | b',')) | (b'}', Some(b'{' | b';')));
        if self.next()? != c || !fits { return Err(state(format!("Expected {} at offset {}", c as char, self.at))); }
        self.at += 1;
        self.stack.pop();
        self.done();
        Ok(())
    }
    fn skip(&mut self) -> Result<(), VmError> {
        let depth = self.stack.len();
        loop {
            match self.next()? {
                b'[' => self.open(b'[')?,
                b'{' => self.open(b'{')?,
                b']' => self.close(b']')?,
                b'}' => self.close(b'}')?,
                _ if self.stack.as_bytes().last() == Some(&b'{') => { self.name()?; continue; }
                _ => { self.literal()?; }
            }
            if self.stack.len() <= depth { return Ok(()); }
        }
    }
    fn token(&mut self) -> Result<&'static str, VmError> {
        let c = self.next()?;
        Ok(match c {
            0 if self.at >= self.s.len() => "END_DOCUMENT",
            b'"' if self.stack.as_bytes().last() == Some(&b'{') => "NAME",
            b'[' => "BEGIN_ARRAY", b'{' => "BEGIN_OBJECT", b']' => "END_ARRAY", b'}' => "END_OBJECT",
            b'"' => "STRING", b't' | b'f' => "BOOLEAN", b'n' => "NULL",
            b'-' | b'0'..=b'9' => "NUMBER",
            _ => return Err(malformed(self.at)),
        })
    }
}

/// Texto entre comillas con los escapes de Android.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => { out.push('\\'); out.push(c); }
            '\n' => out.push_str("\\n"), '\r' => out.push_str("\\r"), '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"), '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || matches!(c, '\u{2028}' | '\u{2029}') => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Vm {
    /// Todo el texto de un `java.io.Reader`.
    pub(crate) fn read_all_text(&mut self, reader: u32) -> Result<String, VmError> {
        let buf = self.alloc_array("[C", 4096)?;
        let mut units: Vec<u16> = Vec::new();
        while let Outcome::ReturnInt(n) = self.call_instance(reader, "read", "([CII)I", &[reader, buf, 0, 4096])? {
            if n < 0 { break; }
            for i in 0..n as usize { units.push(self.array_get_at(buf, i)? as u16); }
        }
        Ok(String::from_utf16_lossy(&units))
    }

    fn field_text(&self, h: u32, class: &str, name: &str) -> String {
        self.string_value(self.obj_field(h, class, name, STR)).unwrap_or("").to_string()
    }
    fn set_field_text(&mut self, h: u32, class: &str, name: &str, v: &str) {
        let s = self.alloc_string(v);
        self.set_obj_field(h, class, name, STR, s);
    }

    pub(crate) fn json17_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Reply {
        match declaring { R => self.json_reader(args, name).transpose(), W => self.json_writer(args, sig, name).transpose(), _ => None }
    }

    fn json_reader(&mut self, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let me = args[0];
        match name {
            "<init>" => { self.set_obj_field(me, R, "in", "Ljava/io/Reader;", args[1]); return Ok(Some(Outcome::ReturnVoid)); }
            "setLenient" => return Ok(Some(Outcome::ReturnVoid)),
            "isLenient" => return Ok(Some(Outcome::ReturnInt(0))),
            "close" => {
                let r = self.obj_field(me, R, "in", "Ljava/io/Reader;");
                self.call_instance(r, "close", "()V", &[r])?;
                return Ok(Some(Outcome::ReturnVoid));
            }
            _ => {}
        }
        if self.obj_field(me, R, "text", STR) == 0 {
            let r = self.obj_field(me, R, "in", "Ljava/io/Reader;");
            let text = self.read_all_text(r)?;
            self.set_field_text(me, R, "text", &text);
        }
        let stack = self.field_text(me, R, "stack");
        let text = self.field_text(me, R, "text");
        let mut j = Reader { s: &text, at: self.obj_field(me, R, "at", "I") as usize, stack };
        let number = |s: &str| s.parse::<f64>().map_err(|_| VmError::NumberFormat(s.to_string()));
        let mut out = Outcome::ReturnVoid;
        match name {
            "beginArray" => j.open(b'[')?,
            "beginObject" => j.open(b'{')?,
            "endArray" => j.close(b']')?,
            "endObject" => j.close(b'}')?,
            "hasNext" => out = Outcome::ReturnInt(!matches!(j.token()?, "END_ARRAY" | "END_OBJECT" | "END_DOCUMENT") as i32),
            "peek" => {
                let t = j.token()?;
                out = Outcome::ReturnObject(self.statics.get(&(TOKEN.into(), t.into(), TOKEN.into())).copied().unwrap_or(0));
            }
            "nextName" => { let n = j.name()?; out = Outcome::ReturnObject(self.alloc_string(&n)); }
            "skipValue" => if j.token()? == "NAME" { j.name()?; } else { j.skip()? },
            "nextString" | "nextInt" | "nextLong" | "nextDouble" | "nextBoolean" | "nextNull" => {
                let t = j.token()?;
                let fits = match name {
                    "nextBoolean" => t == "BOOLEAN", "nextNull" => t == "NULL",
                    _ => matches!(t, "STRING" | "NUMBER"),
                };
                if !fits { return Err(state(format!("Expected a value for {name} but was {t}"))); }
                let v = j.literal()?;
                out = match name {
                    "nextString" => Outcome::ReturnObject(self.alloc_string(&v)),
                    "nextBoolean" => Outcome::ReturnInt((v == "true") as i32),
                    "nextNull" => Outcome::ReturnVoid,
                    "nextDouble" => Outcome::ReturnWide(number(&v)?.to_bits() as i64),
                    _ => {
                        let n = match v.parse::<i64>() { Ok(n) => n, Err(_) => {
                            let d = number(&v)?;
                            if d as i64 as f64 != d { return Err(VmError::NumberFormat(v)); }
                            d as i64
                        } };
                        if name == "nextLong" { Outcome::ReturnWide(n) } else { Outcome::ReturnInt(i32::try_from(n).map_err(|_| VmError::NumberFormat(v))?) }
                    }
                };
            }
            _ => return Ok(None),
        }
        let (at, stack) = (j.at, j.stack);
        self.set_obj_field(me, R, "at", "I", at as u32);
        self.set_field_text(me, R, "stack", &stack);
        Ok(Some(out))
    }

    fn json_writer(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let me = args[0];
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let out = self.obj_field(me, W, "out", "Ljava/io/Writer;");
        let mut stack = self.field_text(me, W, "stack");
        let indent = self.field_text(me, W, "indent");
        // Separador antes de un valor: coma, dos puntos o salto con sangría.
        let mut text = String::new();
        let before = |stack: &mut String, text: &mut String, is_name: bool| -> Result<(), VmError> {
            let top = stack.pop();
            match (top, is_name) {
                (Some('['), false) => stack.push(','),
                (Some(','), false) => { text.push(','); stack.push(','); }
                (Some(':'), false) => { text.push_str(if indent.is_empty() { ":" } else { ": " }); stack.push(';'); return Ok(()); }
                (Some('{'), true) => stack.push(':'),
                (Some(';'), true) => { text.push(','); stack.push(':'); }
                (None, false) => return Ok(()),
                _ => return Err(state("Nesting problem")),
            }
            if !indent.is_empty() { text.push('\n'); text.push_str(&indent.repeat(stack.len())); }
            Ok(())
        };
        let result = Outcome::ReturnObject(me);
        match name {
            "<init>" => { self.set_obj_field(me, W, "out", "Ljava/io/Writer;", a(1)); return Ok(Some(Outcome::ReturnVoid)); }
            "setIndent" => { let s = self.string_value(a(1)).unwrap_or("").to_string(); self.set_field_text(me, W, "indent", &s); return Ok(Some(Outcome::ReturnVoid)); }
            "setLenient" => return Ok(Some(Outcome::ReturnVoid)),
            "isLenient" => return Ok(Some(Outcome::ReturnInt(0))),
            "flush" | "close" => { self.call_instance(out, name, "()V", &[out])?; return Ok(Some(Outcome::ReturnVoid)); }
            "beginArray" | "beginObject" => {
                before(&mut stack, &mut text, false)?;
                let c = if name == "beginArray" { '[' } else { '{' };
                text.push(c);
                stack.push(c);
            }
            "endArray" | "endObject" => {
                let top = stack.pop();
                let (c, fits) = if name == "endArray" { (']', matches!(top, Some('[' | ','))) } else { ('}', matches!(top, Some('{' | ';'))) };
                if !fits { return Err(state("Nesting problem")); }
                if !indent.is_empty() && matches!(top, Some(',' | ';')) { text.push('\n'); text.push_str(&indent.repeat(stack.len())); }
                text.push(c);
            }
            "name" => {
                let n = self.string_value(a(1)).ok_or(VmError::NullPointer { pc: 0 })?.to_string();
                before(&mut stack, &mut text, true)?;
                text.push_str(&quote(&n));
            }
            "nullValue" | "value" => {
                let v = match sig.split(')').next().unwrap_or("") {
                    "(Z" => if a(1) != 0 { "true".into() } else { "false".into() },
                    "(J" => wide_arg(args, 1).to_string(),
                    "(Ljava/lang/String;" => self.string_value(a(1)).map_or("null".into(), quote),
                    "(D" | "(Ljava/lang/Number;" if a(1) != 0 || sig.starts_with("(D") => {
                        let s = if sig.starts_with("(D") {
                            self.call_static_sig("Ljava/lang/Double;", "toString", "(D)Ljava/lang/String;", &args[1..3])?
                        } else { self.call_instance(a(1), "toString", "()Ljava/lang/String;", &[a(1)])? };
                        let Outcome::ReturnObject(s) = s else { return Ok(None) };
                        let s = self.string_value(s).unwrap_or("").to_string();
                        if s.contains("NaN") || s.contains("Infinity") { return Err(VmError::IllegalArgument(format!("Numeric values must be finite, but was {s}"))); }
                        s
                    }
                    _ => "null".into(),
                };
                before(&mut stack, &mut text, false)?;
                text.push_str(&v);
            }
            _ => return Ok(None),
        }
        self.set_field_text(me, W, "stack", &stack);
        let s = self.alloc_string(&text);
        self.call_instance(out, "write", "(Ljava/lang/String;)V", &[out, s])?;
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_values() {
        let mut r = Reader { s: r#" {"a": [1, "x\u00e9\n"], "b": {"c": null}, "d": true} "#, at: 0, stack: String::new() };
        r.open(b'{').unwrap();
        assert_eq!(r.name().unwrap(), "a");
        r.open(b'[').unwrap();
        assert_eq!(r.literal().unwrap(), "1");
        assert_eq!(r.token().unwrap(), "STRING");
        assert_eq!(r.literal().unwrap(), "xé\n");
        assert_eq!(r.token().unwrap(), "END_ARRAY");
        r.close(b']').unwrap();
        assert_eq!(r.token().unwrap(), "NAME");
        assert_eq!(r.name().unwrap(), "b");
        r.skip().unwrap();
        assert_eq!(r.name().unwrap(), "d");
        assert_eq!((r.token().unwrap(), r.literal().unwrap().as_str()), ("BOOLEAN", "true"));
        r.close(b'}').unwrap();
        assert_eq!(r.token().unwrap(), "END_DOCUMENT");
    }

    #[test]
    fn rejects_broken_json() {
        for s in ["[1 2]", "[1,]", "[\"a", "[\"\\u12\"]", "[\\", "[}"] {
            let mut r = Reader { s, at: 0, stack: String::new() };
            r.open(b'[').unwrap();
            let bad = loop {
                match r.token() { Err(_) => break true, Ok("END_ARRAY") => break r.close(b']').is_err(), Ok("END_DOCUMENT") => break false, Ok(_) => if r.skip().is_err() { break true; } }
            };
            assert!(bad, "{s}");
        }
    }
}
