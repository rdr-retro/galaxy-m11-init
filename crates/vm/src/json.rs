//! org.json completo: JSONObject y JSONArray mutables con objetos Java
//! dentro, JSONTokener con la tolerancia de Android y salida idéntica
//! a la de JSONStringer.

use super::*;

const JOBJ: &str = "Lorg/json/JSONObject;";
const JARR: &str = "Lorg/json/JSONArray;";
const JTOK: &str = "Lorg/json/JSONTokener;";
const JNULL: &str = "Lorg/json/JSONObject$1;";
const JEXC: &str = "Lorg/json/JSONException;";
const STR: &str = "Ljava/lang/String;";
const OBJ: &str = "Ljava/lang/Object;";

fn jerr(msg: impl Into<String>) -> VmError {
    VmError::Throw(JEXC.into(), msg.into())
}

/// Texto y posición de un JSONTokener.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Tokens {
    text: Vec<char>,
    pos: usize,
}

impl Tokens {
    fn new(s: &str) -> Self {
        let s = s.strip_prefix('\u{feff}').unwrap_or(s);
        Tokens { text: s.chars().collect(), pos: 0 }
    }

    fn error(&self, msg: &str) -> VmError {
        jerr(format!("{msg} at character {} of {}", self.pos, self.text.iter().collect::<String>()))
    }

    /// Siguiente carácter útil, saltando blancos y comentarios.
    fn clean(&mut self) -> Result<Option<char>, VmError> {
        while let Some(&c) = self.text.get(self.pos) {
            self.pos += 1;
            match c {
                '\t' | ' ' | '\n' | '\r' => {}
                '/' => match self.text.get(self.pos) {
                    Some('*') => {
                        self.pos += 1;
                        let end = (self.pos..self.text.len().saturating_sub(1)).find(|i| self.text[*i] == '*' && self.text[i + 1] == '/');
                        let Some(end) = end else { return Err(self.error("Unterminated comment")) };
                        self.pos = end + 2;
                    }
                    Some('/') => self.skip_line(),
                    _ => return Ok(Some(c)),
                },
                '#' => self.skip_line(),
                _ => return Ok(Some(c)),
            }
        }
        Ok(None)
    }

    fn skip_line(&mut self) {
        while let Some(&c) = self.text.get(self.pos) {
            self.pos += 1;
            if c == '\n' || c == '\r' { break; }
        }
    }

    fn string(&mut self, quote: char) -> Result<String, VmError> {
        let mut units: Vec<u16> = Vec::new();
        let mut buf = [0u16; 2];
        while let Some(&c) = self.text.get(self.pos) {
            self.pos += 1;
            if c == quote {
                return Ok(String::from_utf16_lossy(&units));
            }
            if c != '\\' {
                units.extend_from_slice(c.encode_utf16(&mut buf));
                continue;
            }
            let Some(&e) = self.text.get(self.pos) else { return Err(self.error("Unterminated escape sequence")) };
            self.pos += 1;
            let out = match e {
                'u' => {
                    if self.pos + 4 > self.text.len() { return Err(self.error("Unterminated escape sequence")); }
                    let hex: String = self.text[self.pos..self.pos + 4].iter().collect();
                    self.pos += 4;
                    match u16::from_str_radix(&hex, 16) {
                        Ok(u) => { units.push(u); continue; }
                        Err(_) => return Err(self.error(&format!("Invalid escape sequence: {hex}"))),
                    }
                }
                't' => '\t', 'b' => '\u{8}', 'n' => '\n', 'r' => '\r', 'f' => '\u{c}',
                other => other,
            };
            units.extend_from_slice(out.encode_utf16(&mut buf));
        }
        Err(self.error("Unterminated string"))
    }
}

pub(crate) fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' | '\\' | '/' => { out.push('\\'); out.push(c); }
            '\t' => out.push_str("\\t"), '\u{8}' => out.push_str("\\b"), '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"), '\u{c}' => out.push_str("\\f"),
            c if c <= '\u{1f}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[derive(Clone, Copy)]
enum Num { Int(i64), Real(f64) }

impl Vm {
    pub(crate) fn register_json(&mut self) {
        use crate::android::{cls, nm};
        let o = JOBJ; let a = JARR;
        let mut sets: Vec<(&str, Vec<(&str, String)>)> = vec![
            (JOBJ, vec![
                ("<init>", format!("({o}[{STR})V")), ("<init>", format!("({JTOK})V")),
                ("putOpt", format!("({STR}{OBJ}){o}")), ("accumulate", format!("({STR}{OBJ}){o}")), ("append", format!("({STR}{OBJ}){o}")),
                ("remove", format!("({STR}){OBJ}")), ("keySet", "()Ljava/util/Set;".into()), ("toJSONArray", format!("({a}){a}")),
                ("wrap", format!("({OBJ}){OBJ}")), ("numberToString", format!("(Ljava/lang/Number;){STR}")),
            ]),
            (JARR, vec![
                ("<init>", format!("({JTOK})V")), ("<init>", format!("({OBJ})V")), ("remove", format!("(I){OBJ}")),
                ("put", format!("(II){a}")), ("put", format!("(IJ){a}")), ("put", format!("(ID){a}")), ("put", format!("(IZ){a}")),
                ("join", format!("({STR}){STR}")), ("toJSONObject", format!("({a}){o}")), ("isNull", "(I)Z".into()),
                ("equals", format!("({OBJ})Z")), ("hashCode", "()I".into()),
            ]),
            (JTOK, vec![
                ("<init>", format!("({STR})V")), ("nextValue", format!("(){OBJ}")), ("nextClean", "()C".into()), ("next", "()C".into()),
                ("more", "()Z".into()), ("back", "()V".into()), ("nextString", format!("(C){STR}")), ("syntaxError", format!("({STR}){JEXC}")),
            ]),
            (JNULL, vec![("toString", format!("(){STR}")), ("equals", format!("({OBJ})Z")), ("hashCode", "()I".into())]),
        ];
        for (d, k) in [(JOBJ, STR), (JARR, "I")] {
            let mut v = vec![];
            for (n, r) in [("Boolean", "Z"), ("Int", "I"), ("Long", "J"), ("Double", "D"), ("String", STR)] {
                v.push((n, r));
            }
            let mut m: Vec<(&str, String)> = vec![("get", format!("({k}){OBJ}")), ("opt", format!("({k}){OBJ}"))];
            for (n, r) in v {
                let (g, op): (&str, &str) = match n {
                    "Boolean" => ("getBoolean", "optBoolean"), "Int" => ("getInt", "optInt"), "Long" => ("getLong", "optLong"),
                    "Double" => ("getDouble", "optDouble"), _ => ("getString", "optString"),
                };
                m.push((g, format!("({k}){r}")));
                m.push((op, format!("({k}){r}")));
                m.push((op, format!("({k}{r}){r}")));
            }
            for (g, op, r) in [("getJSONObject", "optJSONObject", JOBJ), ("getJSONArray", "optJSONArray", JARR)] {
                m.push((g, format!("({k}){r}")));
                m.push((op, format!("({k}){r}")));
            }
            sets.push((d, m));
        }
        for (desc, methods) in sets {
            let info = self.classes.entry(desc.to_string()).or_insert_with(|| cls(desc, Some(OBJ), vec![], vec![]));
            for (n, s) in methods {
                if !info.methods.iter().any(|m| m.name == n && m.signature == s) {
                    let mut m = nm(n, &s);
                    if matches!(n, "wrap" | "numberToString") { m.access_flags |= 0x0008; }
                    info.methods.push(m);
                }
            }
        }
    }

    pub(crate) fn json_null(&mut self) -> u32 {
        let key: FieldKey = (JOBJ.into(), "NULL".into(), OBJ.into());
        if let Some(h) = self.statics.get(&key).copied() {
            if self.object_class(h) == Some(JNULL) { return h; }
        }
        let h = self.alloc_object(JNULL).unwrap_or(0);
        self.statics.insert(key, h);
        h
    }

    fn jbox(&mut self, class: &str, kind: ObjectKind) -> u32 {
        self.push_object(Object { class: class.into(), fields: Default::default(), kind, marked: false })
    }

    fn jnew(&mut self, class: &str, kind: ObjectKind) -> Result<u32, VmError> {
        let h = self.alloc_object(class)?;
        self.heap[(h - 1) as usize].kind = kind;
        Ok(h)
    }

    fn jset(&mut self, h: u32, kind: ObjectKind) -> Result<(), VmError> {
        self.heap.get_mut(h.wrapping_sub(1) as usize).ok_or(VmError::NullPointer { pc: 0 })?.kind = kind;
        Ok(())
    }

    fn jfields(&self, h: u32) -> &[(String, u32)] {
        match self.object(h).map(|o| &o.kind) { Some(ObjectKind::RustJsonObject(v)) => v, _ => &[] }
    }

    fn jitems(&self, h: u32) -> &[u32] {
        match self.object(h).map(|o| &o.kind) { Some(ObjectKind::RustJsonArray(v)) => v, _ => &[] }
    }

    fn jput(&mut self, h: u32, name: String, value: u32) {
        let Some(o) = self.heap.get_mut(h.wrapping_sub(1) as usize) else { return };
        if !matches!(o.kind, ObjectKind::RustJsonObject(_)) { o.kind = ObjectKind::RustJsonObject(vec![]); }
        let ObjectKind::RustJsonObject(v) = &mut o.kind else { return };
        let at = v.iter().position(|(k, _)| *k == name);
        match (at, value) {
            (Some(i), 0) => { v.remove(i); }
            (Some(i), _) => v[i].1 = value,
            (None, 0) => {}
            (None, _) => v.push((name, value)),
        }
    }

    fn jpush(&mut self, h: u32, value: u32) {
        let Some(o) = self.heap.get_mut(h.wrapping_sub(1) as usize) else { return };
        if !matches!(o.kind, ObjectKind::RustJsonArray(_)) { o.kind = ObjectKind::RustJsonArray(vec![]); }
        if let ObjectKind::RustJsonArray(v) = &mut o.kind { v.push(value); }
    }

    fn jnum(&self, h: u32) -> Option<Num> {
        Some(match self.object(h).map(|o| &o.kind)? {
            ObjectKind::BoxedInt(v) => Num::Int(*v as i64),
            ObjectKind::BoxedLong(v) => Num::Int(*v),
            ObjectKind::BoxedShort(v) => Num::Int(*v as i64),
            ObjectKind::BoxedByte(v) => Num::Int(*v as i64),
            ObjectKind::BoxedFloat(b) => Num::Real(f32::from_bits(*b) as f64),
            ObjectKind::BoxedDouble(b) => Num::Real(f64::from_bits(*b)),
            _ => return None,
        })
    }

    fn jtext(&mut self, h: u32) -> Result<String, VmError> {
        if let Some(s) = self.string_value(h) { return Ok(s.to_string()); }
        match self.call_instance(h, "toString", "()Ljava/lang/String;", &[h])? {
            Outcome::ReturnObject(s) => Ok(self.string_value(s).unwrap_or("null").to_string()),
            _ => Ok("null".into()),
        }
    }

    fn jcheck(&self, h: u32) -> Result<(), VmError> {
        match self.jnum(h) {
            Some(Num::Real(f)) if !f.is_finite() => Err(jerr(format!("Forbidden numeric value: {}", if f.is_nan() { "NaN" } else if f > 0.0 { "Infinity" } else { "-Infinity" }))),
            _ => Ok(()),
        }
    }

    fn jnumber(&mut self, h: u32) -> Result<String, VmError> {
        self.jcheck(h)?;
        match self.jnum(h) {
            Some(Num::Real(f)) if f == 0.0 && f.is_sign_negative() => Ok("-0".into()),
            Some(Num::Real(f)) if f == (f as i64) as f64 => Ok((f as i64).to_string()),
            _ => self.jtext(h),
        }
    }

    fn jwrite(&mut self, h: u32, indent: usize, depth: usize, out: &mut String) -> Result<(), VmError> {
        if depth > 500 { return Err(jerr("Nesting problem")); }
        let nl = |out: &mut String, d: usize| if indent > 0 { out.push('\n'); out.push_str(&" ".repeat(indent * d)); };
        let class = self.object_class(h).unwrap_or("").to_string();
        if h == 0 || class == JNULL {
            out.push_str("null");
        } else if matches!(self.object(h).map(|o| &o.kind), Some(ObjectKind::RustJsonObject(_))) || self.class_is(&class, JOBJ) {
            let f = self.jfields(h).to_vec();
            out.push('{');
            for (i, (k, v)) in f.iter().enumerate() {
                if i > 0 { out.push(','); }
                nl(out, depth + 1);
                out.push_str(&quote(k));
                out.push_str(if indent > 0 { ": " } else { ":" });
                self.jwrite(*v, indent, depth + 1, out)?;
            }
            if !f.is_empty() { nl(out, depth); }
            out.push('}');
        } else if self.class_is(&class, JARR) {
            let f = self.jitems(h).to_vec();
            out.push('[');
            for (i, v) in f.iter().enumerate() {
                if i > 0 { out.push(','); }
                nl(out, depth + 1);
                self.jwrite(*v, indent, depth + 1, out)?;
            }
            if !f.is_empty() { nl(out, depth); }
            out.push(']');
        } else if let Some(ObjectKind::BoxedBool(b)) = self.object(h).map(|o| &o.kind) {
            out.push_str(if *b { "true" } else { "false" });
        } else if self.jnum(h).is_some() || self.class_is(&class, "Ljava/lang/Number;") {
            let s = self.jnumber(h)?;
            out.push_str(&s);
        } else {
            let s = self.jtext(h)?;
            out.push_str(&quote(&s));
        }
        Ok(())
    }

    fn jparse(&mut self, t: &mut Tokens, depth: usize) -> Result<u32, VmError> {
        if depth > 1000 { return Err(VmError::Throw("Ljava/lang/StackOverflowError;".into(), String::new())); }
        match t.clean()? {
            None => Err(t.error("End of input")),
            Some('{') => {
                let mut v: Vec<(String, u32)> = vec![];
                let mut at: HashMap<String, usize> = HashMap::new();
                match t.clean()? { Some('}') => return self.jnew(JOBJ, ObjectKind::RustJsonObject(v)), Some(_) => t.pos -= 1, None => {} }
                loop {
                    let n = self.jparse(t, depth + 1)?;
                    let Some(name) = self.string_value(n).map(str::to_string) else {
                        if self.object_class(n) == Some(JNULL) { return Err(t.error("Names cannot be null")); }
                        let c = self.object_class(n).unwrap_or("").trim_matches(['L', ';']).replace('/', ".");
                        let s = self.jtext(n)?;
                        return Err(t.error(&format!("Names must be strings, but {s} is of type {c}")));
                    };
                    match t.clean()? {
                        Some(':') => {}
                        Some('=') => if t.text.get(t.pos) == Some(&'>') { t.pos += 1; },
                        _ => return Err(t.error(&format!("Expected ':' after {name}"))),
                    }
                    let value = self.jparse(t, depth + 1)?;
                    self.jcheck(value)?;
                    match at.get(&name) {
                        Some(i) => v[*i].1 = value,
                        None => { at.insert(name.clone(), v.len()); v.push((name, value)); }
                    }
                    match t.clean()? {
                        Some('}') => return self.jnew(JOBJ, ObjectKind::RustJsonObject(v)),
                        Some(',' | ';') => {}
                        _ => return Err(t.error("Unterminated object")),
                    }
                }
            }
            Some('[') => {
                let mut v = vec![];
                let mut trailing = false;
                loop {
                    match t.clean()? {
                        None => return Err(t.error("Unterminated array")),
                        Some(']') => {
                            if trailing { v.push(0); }
                            return self.jnew(JARR, ObjectKind::RustJsonArray(v));
                        }
                        Some(',' | ';') => { v.push(0); trailing = true; continue; }
                        Some(_) => t.pos -= 1,
                    }
                    let x = self.jparse(t, depth + 1)?;
                    v.push(x);
                    match t.clean()? {
                        Some(']') => return self.jnew(JARR, ObjectKind::RustJsonArray(v)),
                        Some(',' | ';') => trailing = true,
                        _ => return Err(t.error("Unterminated array")),
                    }
                }
            }
            Some(q @ ('"' | '\'')) => { let s = t.string(q)?; Ok(self.alloc_string(&s)) }
            Some(_) => {
                t.pos -= 1;
                let start = t.pos;
                while t.text.get(t.pos).is_some_and(|c| *c != '\r' && *c != '\n' && !"{}[]/\\:,=;# \t\u{c}".contains(*c)) { t.pos += 1; }
                let lit: String = t.text[start..t.pos].iter().collect();
                if lit.is_empty() { return Err(t.error("Expected literal value")); }
                Ok(self.jliteral(&lit))
            }
        }
    }

    fn jliteral(&mut self, lit: &str) -> u32 {
        if lit.eq_ignore_ascii_case("null") { return self.json_null(); }
        for b in [true, false] {
            if lit.eq_ignore_ascii_case(if b { "true" } else { "false" }) {
                return self.jbox("Ljava/lang/Boolean;", ObjectKind::BoxedBool(b));
            }
        }
        if !lit.contains('.') {
            let (digits, radix) = if let Some(h) = lit.strip_prefix("0x").or_else(|| lit.strip_prefix("0X")) { (h, 16) }
                else if lit.len() > 1 && lit.starts_with('0') { (&lit[1..], 8) } else { (lit, 10) };
            if let Ok(n) = i64::from_str_radix(digits, radix) {
                return match i32::try_from(n) {
                    Ok(i) => self.jbox("Ljava/lang/Integer;", ObjectKind::BoxedInt(i)),
                    Err(_) => self.jbox("Ljava/lang/Long;", ObjectKind::BoxedLong(n)),
                };
            }
        }
        match jdouble(lit) {
            Some(f) => self.jbox("Ljava/lang/Double;", ObjectKind::BoxedDouble(f.to_bits())),
            None => self.alloc_string(lit),
        }
    }

    fn jmismatch(&mut self, at: Option<&str>, h: u32, want: &str) -> VmError {
        let text = self.jtext(h).unwrap_or_default();
        let class = crate::spaces::java_name(self.object_class(h).unwrap_or("?"));
        if h == 0 { return jerr("Value is null."); }
        match at {
            Some(k) => jerr(format!("Value {text} at {k} of type {class} cannot be converted to {want}")),
            None => jerr(format!("Value {text} of type {class} cannot be converted to {want}")),
        }
    }

    /// Lee un texto entero como `class` y lo deja en `recv`.
    fn jinit(&mut self, recv: u32, class: &str, t: &mut Tokens) -> Result<(), VmError> {
        let h = self.jparse(t, 0)?;
        if self.object_class(h) != Some(class) {
            return Err(self.jmismatch(None, h, class.trim_start_matches("Lorg/json/").trim_end_matches(';')));
        }
        let kind = self.heap[(h - 1) as usize].kind.clone();
        self.jset(recv, kind)
    }

    fn jwrap(&mut self, h: u32) -> Result<u32, VmError> {
        if h == 0 { return Ok(self.json_null()); }
        let class = self.object_class(h).unwrap_or("").to_string();
        if class == JNULL || self.class_is(&class, JOBJ) || self.class_is(&class, JARR) || self.string_value(h).is_some()
            || self.jnum(h).is_some() || matches!(self.object(h).map(|o| &o.kind), Some(ObjectKind::BoxedBool(_) | ObjectKind::BoxedChar(_))) {
            return Ok(h);
        }
        if class.starts_with('[') || self.is_instance(h, "Ljava/util/Collection;") {
            let a = self.jnew(JARR, ObjectKind::RustJsonArray(vec![]))?;
            self.jfill_array(a, h)?;
            return Ok(a);
        }
        if self.is_instance(h, "Ljava/util/Map;") {
            let o = self.jnew(JOBJ, ObjectKind::RustJsonObject(vec![]))?;
            self.jfill_map(o, h)?;
            return Ok(o);
        }
        if class.starts_with("Ljava/") { let s = self.jtext(h)?; return Ok(self.alloc_string(&s)); }
        Ok(0)
    }

    fn jeach(&mut self, coll: u32, mut f: impl FnMut(&mut Vm, u32) -> Result<(), VmError>) -> Result<(), VmError> {
        let Outcome::ReturnObject(it) = self.call_instance(coll, "iterator", "()Ljava/util/Iterator;", &[coll])? else { return Ok(()) };
        while matches!(self.call_instance(it, "hasNext", "()Z", &[it])?, Outcome::ReturnInt(v) if v != 0) {
            if let Outcome::ReturnObject(x) = self.call_instance(it, "next", "()Ljava/lang/Object;", &[it])? { f(self, x)?; }
        }
        Ok(())
    }

    fn jfill_array(&mut self, a: u32, src: u32) -> Result<(), VmError> {
        if let Some(n) = self.array_len(src) {
            let ty = self.object_class(src).unwrap_or("[I")[1..].to_string();
            for i in 0..n {
                let w = self.array_get_at(src, i)?;
                let v = match ty.as_str() {
                    "J" => self.jbox("Ljava/lang/Long;", ObjectKind::BoxedLong(w as i64)),
                    "D" => self.jbox("Ljava/lang/Double;", ObjectKind::BoxedDouble(w)),
                    t if t.len() == 1 => self.box_for_type(w as u32, t),
                    _ => self.jwrap(w as u32)?,
                };
                self.jpush(a, v);
            }
            return Ok(());
        }
        self.jeach(src, |vm, x| { let v = vm.jwrap(x)?; vm.jpush(a, v); Ok(()) })
    }

    fn jfill_map(&mut self, o: u32, map: u32) -> Result<(), VmError> {
        let Outcome::ReturnObject(keys) = self.call_instance(map, "keySet", "()Ljava/util/Set;", &[map])? else { return Ok(()) };
        self.jeach(keys, |vm, k| {
            if k == 0 { return Err(VmError::Throw("Ljava/lang/NullPointerException;".into(), "key == null".into())); }
            let name = vm.jtext(k)?;
            if let Outcome::ReturnObject(v) = vm.call_instance(map, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[map, k])? {
                let v = vm.jwrap(v)?;
                vm.jput(o, name, v);
            }
            Ok(())
        })
    }

    pub(crate) fn json_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        if !matches!(declaring, JOBJ | JARR | JTOK | JNULL) { return None; }
        Some(self.json_dispatch(declaring, args, sig, name))
    }

    /// Valor del argumento `i` como objeto, según la letra de su tipo.
    fn jarg(&mut self, args: &[u32], i: usize, ty: &str) -> Result<u32, VmError> {
        let h = match ty {
            "J" => self.jbox("Ljava/lang/Long;", ObjectKind::BoxedLong(wide_arg(args, i))),
            "D" => self.jbox("Ljava/lang/Double;", ObjectKind::BoxedDouble(wide_arg(args, i) as u64)),
            "I" | "Z" => self.box_for_type(args.get(i).copied().unwrap_or(0), ty),
            _ => args.get(i).copied().unwrap_or(0),
        };
        self.jcheck(h)?;
        Ok(h)
    }

    fn json_dispatch(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let recv = args.first().copied().unwrap_or(0);
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let params = &sig[1..sig.find(')').unwrap_or(1)];
        let obj = |h: u32| Ok(Outcome::ReturnObject(h));
        let int = |v: i32| Ok(Outcome::ReturnInt(v));
        let void = Ok(Outcome::ReturnVoid);
        let is_arr = declaring == JARR;
        if declaring == JNULL {
            return match name {
                "toString" => obj(self.alloc_string("null")),
                "equals" => int((a(1) == 0 || a(1) == recv) as i32),
                "hashCode" => int(0),
                _ => void,
            };
        }
        if declaring == JTOK {
            return self.jtokener(recv, args, name);
        }
        match name {
            "<init>" => {
                self.jset(recv, if is_arr { ObjectKind::RustJsonArray(vec![]) } else { ObjectKind::RustJsonObject(vec![]) })?;
                match params {
                    "" => {}
                    STR => {
                        let s = self.string_value(a(1)).ok_or(VmError::NullPointer { pc: 0 })?.to_string();
                        self.jinit(recv, declaring, &mut Tokens::new(&s))?;
                    }
                    JTOK => {
                        let Some(ObjectKind::RustJsonTokener(mut t)) = self.object(a(1)).map(|o| o.kind.clone()) else { return Err(VmError::NullPointer { pc: 0 }) };
                        let r = self.jinit(recv, declaring, &mut t);
                        self.jset(a(1), ObjectKind::RustJsonTokener(t))?;
                        r?;
                    }
                    "Ljava/util/Map;" => { if a(1) == 0 { return Err(VmError::NullPointer { pc: 0 }); } self.jfill_map(recv, a(1))? }
                    "Ljava/util/Collection;" => if a(1) != 0 { self.jfill_array(recv, a(1))? },
                    OBJ => {
                        if self.array_len(a(1)).is_none() { return Err(jerr(format!("Not a primitive array: {:?}", self.object_class(a(1))))); }
                        self.jfill_array(recv, a(1))?
                    }
                    _ => for n in self.string_array(a(2)) {
                        let v = self.jfields(a(1)).iter().find(|(k, _)| *k == n).map(|(_, v)| *v).unwrap_or(0);
                        self.jput(recv, n, v);
                    },
                }
                void
            }
            "quote" => { let s = self.string_value(recv).unwrap_or("").to_string(); obj(self.alloc_string(&quote(&s))) }
            "wrap" => obj(self.jwrap(recv)?),
            "numberToString" => {
                if recv == 0 { return Err(jerr("Number must be non-null")); }
                let s = self.jnumber(recv)?;
                obj(self.alloc_string(&s))
            }
            "length" => int(if is_arr { self.jitems(recv).len() } else { self.jfields(recv).len() } as i32),
            "toString" => {
                let indent = if params == "I" { a(1) as usize } else { 0 };
                let mut out = String::new();
                match self.jwrite(recv, indent, 0, &mut out) {
                    Ok(()) => obj(self.alloc_string(&out)),
                    // toString() sin argumentos devuelve null si falla.
                    Err(VmError::Throw(c, _)) if c == JEXC && params.is_empty() => obj(0),
                    Err(e) => Err(e),
                }
            }
            "put" | "putOpt" | "accumulate" | "append" if !is_arr => {
                let Some(key) = self.string_value(a(1)).map(str::to_string) else {
                    return if name == "putOpt" { obj(recv) } else { Err(jerr("Names must be non-null")) };
                };
                let ty = params.strip_prefix(STR).unwrap_or(OBJ);
                let v = self.jarg(args, 2, ty)?;
                let old = self.jfields(recv).iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or(0);
                match name {
                    "putOpt" if v == 0 => {}
                    "accumulate" if old != 0 && self.object_class(old) == Some(JARR) => self.jpush(old, v),
                    "accumulate" if old != 0 => { let arr = self.jnew(JARR, ObjectKind::RustJsonArray(vec![old, v]))?; self.jput(recv, key, arr); }
                    "append" if old != 0 => {
                        if self.object_class(old) != Some(JARR) { return Err(jerr(format!("Key {key} is not a JSONArray"))); }
                        self.jpush(old, v);
                    }
                    "append" => { let arr = self.jnew(JARR, ObjectKind::RustJsonArray(vec![v]))?; self.jput(recv, key, arr); }
                    _ => self.jput(recv, key, v),
                }
                obj(recv)
            }
            "put" => {
                // put(valor) o put(índice, valor).
                let indexed = params.len() > 1 && params.starts_with('I');
                let v = if indexed { self.jarg(args, 2, &params[1..])? } else { self.jarg(args, 1, params)? };
                if indexed {
                    let i = a(1) as i32;
                    if i < 0 { return Err(VmError::ArrayIndexOutOfBounds { index: i, len: self.jitems(recv).len(), pc: 0 }); }
                    while self.jitems(recv).len() <= i as usize { self.jpush(recv, 0); }
                    if let ObjectKind::RustJsonArray(l) = &mut self.heap[(recv - 1) as usize].kind { l[i as usize] = v; }
                } else {
                    self.jpush(recv, v);
                }
                obj(recv)
            }
            "has" => { let k = self.string_value(a(1)).unwrap_or("\0"); int(self.jfields(recv).iter().any(|(n, _)| n == k) as i32) }
            "keys" | "keySet" | "names" => {
                let names: Vec<String> = self.jfields(recv).iter().map(|(k, _)| k.clone()).collect();
                let hs: Vec<u32> = names.iter().map(|n| self.alloc_string(n)).collect();
                match name {
                    "keys" => obj(self.new_iterator_for(None, hs)),
                    "names" => if hs.is_empty() { obj(0) } else { obj(self.jnew(JARR, ObjectKind::RustJsonArray(hs))?) },
                    _ => {
                        let s = self.alloc_object("Ljava/util/LinkedHashSet;")?;
                        self.call_instance(s, "<init>", "()V", &[s])?;
                        for h in hs { self.call_instance(s, "add", "(Ljava/lang/Object;)Z", &[s, h])?; }
                        obj(s)
                    }
                }
            }
            "remove" => {
                let mut out = 0;
                if is_arr {
                    if let Some(ObjectKind::RustJsonArray(l)) = self.heap.get_mut((recv - 1) as usize).map(|o| &mut o.kind) {
                        if (a(1) as usize) < l.len() { out = l.remove(a(1) as usize); }
                    }
                } else {
                    let k = self.string_value(a(1)).unwrap_or("\0").to_string();
                    if let Some(ObjectKind::RustJsonObject(l)) = self.heap.get_mut((recv - 1) as usize).map(|o| &mut o.kind) {
                        if let Some(i) = l.iter().position(|(n, _)| *n == k) { out = l.remove(i).1; }
                    }
                }
                obj(out)
            }
            "join" => {
                let sep = self.string_value(a(1)).unwrap_or("null").to_string();
                let mut parts = vec![];
                for v in self.jitems(recv).to_vec() { let mut s = String::new(); self.jwrite(v, 0, 0, &mut s)?; parts.push(s); }
                obj(self.alloc_string(&parts.join(&sep)))
            }
            "toJSONObject" | "toJSONArray" => {
                let names = self.jitems(a(1)).to_vec();
                if names.is_empty() || (is_arr && self.jitems(recv).is_empty()) { return obj(0); }
                let mut keys = vec![];
                for n in names { keys.push(self.jtext(n)?); }
                if is_arr {
                    let vals = self.jitems(recv).to_vec();
                    let o = self.jnew(JOBJ, ObjectKind::RustJsonObject(vec![]))?;
                    for (k, v) in keys.into_iter().zip(vals) { self.jput(o, k, v); }
                    obj(o)
                } else {
                    let vals = keys.iter().map(|k| self.jfields(recv).iter().find(|(n, _)| n == k).map(|(_, v)| *v).unwrap_or(0)).collect();
                    obj(self.jnew(JARR, ObjectKind::RustJsonArray(vals))?)
                }
            }
            "equals" | "hashCode" if !is_arr => if name == "equals" { int((a(1) == recv) as i32) } else { int(recv as i32) },
            "equals" => {
                let (x, y) = (self.jitems(recv).to_vec(), self.jitems(a(1)).to_vec());
                if self.object_class(a(1)) != Some(JARR) || x.len() != y.len() { return int(0); }
                for (p, q) in x.into_iter().zip(y) {
                    if p == q { continue; }
                    if p == 0 || !matches!(self.call_instance(p, "equals", "(Ljava/lang/Object;)Z", &[p, q])?, Outcome::ReturnInt(v) if v != 0) { return int(0); }
                }
                int(1)
            }
            "hashCode" => {
                let mut h = 1i32;
                for v in self.jitems(recv).to_vec() {
                    let c = if v == 0 { 0 } else { match self.call_instance(v, "hashCode", "()I", &[v])? { Outcome::ReturnInt(c) => c, _ => 0 } };
                    h = h.wrapping_mul(31).wrapping_add(c);
                }
                int(h)
            }
            _ => self.jread(recv, args, is_arr, params, name),
        }
    }

    /// get*, opt* e isNull de los dos contenedores.
    fn jread(&mut self, recv: u32, args: &[u32], is_arr: bool, params: &str, name: &str) -> Result<Outcome, VmError> {
        let k = args.get(1).copied().unwrap_or(0);
        let (at, v) = if is_arr {
            (k.to_string(), self.jitems(recv).get(k as usize).copied().unwrap_or(0))
        } else {
            let key = self.string_value(k).map(str::to_string);
            let v = key.as_ref().and_then(|key| self.jfields(recv).iter().find(|(n, _)| n == key)).map(|(_, v)| *v).unwrap_or(0);
            (key.unwrap_or_else(|| "null".into()), v)
        };
        if name == "isNull" {
            return Ok(Outcome::ReturnInt((v == 0 || self.object_class(v) == Some(JNULL)) as i32));
        }
        let get = name.starts_with("get");
        let kind = &name[3..];
        if get && v == 0 {
            let n = self.jitems(recv).len();
            return Err(jerr(if !is_arr { format!("No value for {at}") }
                else if (k as usize) < n { format!("Value at {at} is null.") }
                else { format!("Index {} out of range [0..{n})", k as i32) }));
        }
        let num = match self.jnum(v) {
            Some(n) => Some(n),
            None => self.string_value(v).and_then(jdouble).map(Num::Real),
        };
        let as_long = |n: Num| match n { Num::Int(i) => i, Num::Real(f) => f as i64 };
        let has_fallback = params.len() > if is_arr { 1 } else { STR.len() };
        let fb = |i: usize| if has_fallback { args.get(i).copied().unwrap_or(0) } else { 0 };
        let found = match kind {
            "" => return Ok(Outcome::ReturnObject(v)),
            "Boolean" => match self.object(v).map(|o| &o.kind) {
                Some(ObjectKind::BoxedBool(b)) => Some(*b),
                _ => self.string_value(v).and_then(|s| if s.eq_ignore_ascii_case("true") { Some(true) } else if s.eq_ignore_ascii_case("false") { Some(false) } else { None }),
            }.map(|b| Outcome::ReturnInt(b as i32)),
            "Int" => num.map(|n| Outcome::ReturnInt(match n { Num::Int(i) => i as i32, Num::Real(f) => f as i32 })),
            "Long" => num.map(|n| Outcome::ReturnWide(as_long(n))),
            "Double" => num.map(|n| Outcome::ReturnWide(match n { Num::Int(i) => i as f64, Num::Real(f) => f }.to_bits() as i64)),
            "String" if v == 0 => None,
            "String" if self.string_value(v).is_some() => Some(Outcome::ReturnObject(v)),
            "String" => { let s = self.jtext(v)?; Some(Outcome::ReturnObject(self.alloc_string(&s))) }
            "JSONObject" | "JSONArray" => {
                let want = if kind == "JSONObject" { JOBJ } else { JARR };
                self.object_class(v).is_some_and(|c| self.class_is(c, want)).then_some(Outcome::ReturnObject(v))
            }
            _ => return Err(VmError::NoSuchMethod(format!("org.json.{name}({params})"))),
        };
        if let Some(r) = found { return Ok(r); }
        if get {
            let want = match kind { "Int" => "int", "Long" => "long", "Double" => "double", "Boolean" => "boolean", k => k };
            return Err(self.jmismatch(Some(&at), v, want));
        }
        Ok(match kind {
            "Boolean" | "Int" => Outcome::ReturnInt(fb(2) as i32),
            "Long" => Outcome::ReturnWide(if has_fallback { wide_arg(args, 2) } else { 0 }),
            "Double" => Outcome::ReturnWide(if has_fallback { wide_arg(args, 2) } else { f64::NAN.to_bits() as i64 }),
            "String" => Outcome::ReturnObject(if has_fallback { fb(2) } else { self.alloc_string("") }),
            _ => Outcome::ReturnObject(0),
        })
    }

    fn jtokener(&mut self, recv: u32, args: &[u32], name: &str) -> Result<Outcome, VmError> {
        let arg = args.get(1).copied().unwrap_or(0);
        if name == "<init>" {
            let t = Tokens::new(self.string_value(arg).unwrap_or(""));
            self.jset(recv, ObjectKind::RustJsonTokener(t))?;
            return Ok(Outcome::ReturnVoid);
        }
        let Some(ObjectKind::RustJsonTokener(mut t)) = self.object(recv).map(|o| o.kind.clone()) else { return Err(VmError::NullPointer { pc: 0 }) };
        let r = match name {
            "nextValue" => self.jparse(&mut t, 0).map(Outcome::ReturnObject),
            "nextClean" => t.clean().map(|c| Outcome::ReturnInt(c.unwrap_or('\0') as i32)),
            "next" => { let c = t.text.get(t.pos).copied(); t.pos += usize::from(c.is_some()); Ok(Outcome::ReturnInt(c.unwrap_or('\0') as i32)) }
            "more" => Ok(Outcome::ReturnInt((t.pos < t.text.len()) as i32)),
            "back" => { t.pos = t.pos.saturating_sub(1); Ok(Outcome::ReturnVoid) }
            "nextString" => t.string(char::from_u32(arg).unwrap_or('"')).map(|s| Outcome::ReturnObject(self.alloc_string(&s))),
            "syntaxError" => {
                let m = self.string_value(arg).unwrap_or("").to_string();
                let e = t.error(&m);
                self.error_to_throwable(&e, 0).map(Outcome::ReturnObject)
            }
            "toString" => { let s = format!(" at character {} of {}", t.pos, t.text.iter().collect::<String>()); Ok(Outcome::ReturnObject(self.alloc_string(&s))) }
            _ => Err(VmError::NoSuchMethod(format!("JSONTokener.{name}"))),
        };
        self.jset(recv, ObjectKind::RustJsonTokener(t))?;
        r
    }
}

/// Double.parseDouble: admite sufijo f/d y NaN/Infinity exactos.
fn jdouble(s: &str) -> Option<f64> {
    let t = s.trim();
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    if body == "NaN" { return Some(f64::NAN); }
    if body == "Infinity" { return Some(if t.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY }); }
    if !body.starts_with(|c: char| c.is_ascii_digit() || c == '.') { return None; }
    t.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(t).parse().ok()
}
