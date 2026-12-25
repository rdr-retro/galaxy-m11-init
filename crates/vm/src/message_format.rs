//! `MessageFormat`: el de java.text (`{0}`) y el de ICU, con argumentos
//! por nombre, `plural`, `selectordinal` y `select`.

use super::*;

pub(crate) const ICU: &str = "Landroid/icu/text/MessageFormat;";
pub(crate) const JAVA: &str = "Ljava/text/MessageFormat;";
const STR: &str = "Ljava/lang/String;";

#[derive(Debug, PartialEq)]
enum Part {
    Text(String),
    /// `#` dentro de un plural: el número menos su `offset`.
    Number,
    Arg { name: String, kind: String, style: String },
    Choice { name: String, plural: bool, offset: f64, cases: Vec<(String, Vec<Part>)> },
}

struct Parser<'a> { chars: std::iter::Peekable<std::str::Chars<'a>>, icu: bool }

impl Parser<'_> {
    /// Texto hasta la `}` que cierra este nivel (o el final).
    fn message(&mut self, depth: usize, plural: bool) -> Result<Vec<Part>, String> {
        if depth > 32 { return Err("Too many nested messages".into()); }
        let (mut out, mut text) = (Vec::new(), String::new());
        while let Some(&c) = self.chars.peek() {
            if c == '}' && depth > 0 { break; }
            self.chars.next();
            match c {
                '\'' => match self.chars.peek().copied() {
                    Some('\'') => { self.chars.next(); text.push('\''); }
                    // ICU solo cita ante una llave (o # en plurales).
                    n if self.icu && !matches!(n, Some('{' | '}')) && !(plural && n == Some('#')) => text.push('\''),
                    _ => while let Some(q) = self.chars.next() {
                        if q != '\'' { text.push(q); continue; }
                        if self.chars.peek() != Some(&'\'') { break; }
                        self.chars.next();
                        text.push('\'');
                    },
                },
                '#' if plural => { out.push(Part::Text(std::mem::take(&mut text))); out.push(Part::Number); }
                '{' => { out.push(Part::Text(std::mem::take(&mut text))); out.push(self.argument(depth, plural)?); }
                _ => text.push(c),
            }
        }
        out.push(Part::Text(text));
        out.retain(|p| *p != Part::Text(String::new()));
        Ok(out)
    }

    fn until(&mut self, stop: &[char]) -> String {
        let mut s = String::new();
        while let Some(c) = self.chars.next_if(|c| !stop.contains(c)) { s.push(c); }
        s.trim().to_string()
    }

    fn argument(&mut self, depth: usize, in_plural: bool) -> Result<Part, String> {
        let bad = || "Unmatched braces in the pattern.".to_string();
        let name = self.until(&[',', '}']);
        if name.is_empty() { return Err("can't parse argument number: ".into()); }
        if self.chars.next().ok_or_else(bad)? == '}' {
            return Ok(Part::Arg { name, kind: String::new(), style: String::new() });
        }
        let kind = self.until(&[',', '}']);
        if self.chars.next().ok_or_else(bad)? == '}' {
            return Ok(Part::Arg { name, kind, style: String::new() });
        }
        if !self.icu || !matches!(kind.as_str(), "plural" | "selectordinal" | "select") {
            let (mut style, mut level) = (String::new(), 0);
            loop {
                match self.chars.next().ok_or_else(bad)? {
                    '}' if level == 0 => break,
                    c => { level += (c == '{') as i32 - (c == '}') as i32; style.push(c); }
                }
            }
            return Ok(Part::Arg { name, kind, style: style.trim().into() });
        }
        let plural = kind != "select";
        let (mut offset, mut cases) = (0.0, Vec::new());
        loop {
            while self.chars.next_if(|c| c.is_whitespace()).is_some() {}
            if self.chars.next_if_eq(&'}').is_some() { break; }
            let mut key = String::new();
            while let Some(c) = self.chars.next_if(|c| !c.is_whitespace() && *c != '{' && *c != '}') {
                key.push(c);
                if key == "offset:" { break; }
            }
            if key == "offset:" {
                while self.chars.next_if(|c| c.is_whitespace()).is_some() {}
                let mut n = String::new();
                while let Some(c) = self.chars.next_if(|c| !c.is_whitespace() && *c != '{') { n.push(c); }
                offset = n.parse().map_err(|_| format!("Bad offset: {n}"))?;
                continue;
            }
            while self.chars.next_if(|c| c.is_whitespace()).is_some() {}
            if key.is_empty() || self.chars.next() != Some('{') { return Err(bad()); }
            let body = self.message(depth + 1, plural || in_plural)?;
            if self.chars.next() != Some('}') { return Err(bad()); }
            cases.push((key, body));
        }
        if !cases.iter().any(|(k, _)| k == "other") {
            return Err(format!("Missing 'other' keyword in {kind} pattern"));
        }
        Ok(Part::Choice { name, plural, offset, cases })
    }
}

fn parse(pattern: &str, icu: bool) -> Result<Vec<Part>, String> {
    Parser { chars: pattern.chars().peekable(), icu }.message(0, false)
}

/// El valor de un argumento: su texto y, si es un número, cuánto vale.
#[derive(Clone)]
pub(crate) struct Value { text: String, number: Option<f64> }

/// Español e inglés comparten la regla del singular: exactamente 1.
fn plural_case<'a>(cases: &'a [(String, Vec<Part>)], n: f64, offset: f64) -> &'a [Part] {
    let find = |k: &dyn Fn(&str) -> bool| cases.iter().find(|(c, _)| k(c)).map(|(_, b)| b.as_slice());
    find(&|c| c.strip_prefix('=').and_then(|v| v.parse::<f64>().ok()) == Some(n))
        .or_else(|| if n - offset == 1.0 { find(&|c| c == "one") } else { None })
        .or_else(|| find(&|c| c == "other")).unwrap_or(&[])
}

fn number_text(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

fn render(parts: &[Part], number: f64, get: &mut dyn FnMut(&str, &str, &str) -> Result<Option<Value>, VmError>) -> Result<String, VmError> {
    let mut out = String::new();
    for p in parts {
        match p {
            Part::Text(t) => out.push_str(t),
            Part::Number => out.push_str(&number_text(number)),
            Part::Arg { name, kind, style } => match get(name, kind, style)? {
                Some(v) => out.push_str(&v.text),
                None => out.push_str(&format!("{{{name}}}")),
            },
            Part::Choice { name, plural, offset, cases } => {
                let v = get(name, "", "")?.unwrap_or(Value { text: String::new(), number: None });
                if *plural {
                    let n = v.number.ok_or_else(|| VmError::IllegalArgument(format!("'{}' is not a Number", v.text)))?;
                    out.push_str(&render(plural_case(cases, n, *offset), n - offset, get)?);
                } else {
                    let body = cases.iter().find(|(k, _)| *k == v.text).or_else(|| cases.iter().find(|(k, _)| k == "other"));
                    if let Some((_, body)) = body { out.push_str(&render(body, number, get)?); }
                }
            }
        }
    }
    Ok(out)
}

impl Vm {
    pub(crate) fn register_message_format(&mut self) {
        use crate::android::{cls, nm};
        for class in [ICU, JAVA] {
            self.classes.insert(class.into(), cls(class, Some("Ljava/text/Format;"), vec![], vec![
                nm("<init>", "(Ljava/lang/String;)V"), nm("<init>", "(Ljava/lang/String;Ljava/util/Locale;)V"),
                nm("applyPattern", "(Ljava/lang/String;)V"), nm("toPattern", "()Ljava/lang/String;"),
                nm("format", "(Ljava/lang/Object;)Ljava/lang/String;"), nm("format", "(Ljava/util/Map;)Ljava/lang/String;"),
                nm("format", "([Ljava/lang/Object;)Ljava/lang/String;"),
                nm("format", "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;"),
                nm("format", "(Ljava/lang/String;Ljava/util/Map;)Ljava/lang/String;"),
            ]));
        }
    }

    pub(crate) fn message_format_call(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let stat = name == "format" && sig.starts_with("(Ljava/lang/String;");
        // La clase real manda: `format` puede venir declarado en Format.
        let class = if stat { "" } else { self.object_class(a(0))? };
        let icu = if stat { sig.contains("Map") } else {
            if !class.ends_with("/text/MessageFormat;") { return None; }
            class == ICU
        };
        let owner = if icu { ICU } else { JAVA };
        match name {
            "<init>" | "applyPattern" => {
                let pattern = self.string_value(a(1)).unwrap_or("").to_string();
                if a(1) == 0 { return Some(Err(VmError::NullPointer { pc: 0 })); }
                if let Err(e) = parse(&pattern, icu) { return Some(Err(VmError::IllegalArgument(e))); }
                self.set_obj_field(a(0), owner, "pattern", STR, a(1));
                Some(Ok(Outcome::ReturnVoid))
            }
            "toPattern" => Some(Ok(Outcome::ReturnObject(self.obj_field(a(0), owner, "pattern", STR)))),
            "format" if sig.ends_with(")Ljava/lang/String;") => {
                let pattern = if stat { a(0) } else { self.obj_field(a(0), owner, "pattern", STR) };
                let pattern = self.string_value(pattern).unwrap_or("").to_string();
                Some(self.message_format(&pattern, icu, a(1)))
            }
            _ => None,
        }
    }

    fn message_format(&mut self, pattern: &str, icu: bool, values: u32) -> Result<Outcome, VmError> {
        let parts = parse(pattern, icu).map_err(VmError::IllegalArgument)?;
        let array = self.array_len(values);
        let text = render(&parts, 0.0, &mut |name, kind, style| {
            let v = if values == 0 { return Ok(None) } else if let Some(len) = array {
                match name.parse::<usize>() {
                    Ok(i) if i < len => self.array_get(values, i as i32, 0)? as u32,
                    Ok(_) => return Ok(None),
                    Err(_) => return Err(VmError::IllegalArgument(format!("can't parse argument number: {name}"))),
                }
            } else {
                let key = self.alloc_string(name);
                match self.call_instance(values, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[values, key])? {
                    Outcome::ReturnObject(0) if icu => return Ok(None),
                    Outcome::ReturnObject(v) => v,
                    _ => 0,
                }
            };
            self.message_value(v, kind, style).map(Some)
        })?;
        Ok(Outcome::ReturnObject(self.alloc_string(&text)))
    }

    fn message_value(&mut self, v: u32, kind: &str, style: &str) -> Result<Value, VmError> {
        if v == 0 { return Ok(Value { text: "null".into(), number: None }); }
        let number = self.boxed_int64(v).map(|n| n as f64).or_else(|| match self.object(v).map(|o| &o.kind) {
            Some(ObjectKind::BoxedFloat(b)) => Some(f32::from_bits(*b) as f64),
            Some(ObjectKind::BoxedDouble(b)) => Some(f64::from_bits(*b)),
            _ => None,
        });
        // Un carácter o una fecha no son números, aunque tengan valor.
        let number = number.filter(|_| !matches!(self.object(v).map(|o| &o.kind), Some(ObjectKind::BoxedChar(_) | ObjectKind::RustDate(_))));
        let text = if let Some(n) = number {
            let (pattern, n) = match style {
                "percent" if kind == "number" => ("#,##0%", n),
                "integer" => ("#,##0", n.round()),
                "" | "currency" => ("#,##0.###", n),
                s => (s, n),
            };
            let format = self.alloc_object("Ljava/text/DecimalFormat;")?;
            let mark = self.local_roots.len();
            self.local_roots.push(format);
            let r = (|| {
                let p = self.alloc_string(pattern);
                self.call_instance(format, "<init>", "(Ljava/lang/String;)V", &[format, p])?;
                let bits = n.to_bits();
                self.call_instance(format, "format", "(D)Ljava/lang/String;", &[format, bits as u32, (bits >> 32) as u32])
            })();
            self.local_roots.truncate(mark);
            match r? { Outcome::ReturnObject(h) => self.string_value(h).unwrap_or("").to_string(), _ => number_text(n) }
        } else {
            match self.call_instance(v, "toString", "()Ljava/lang/String;", &[v])? {
                Outcome::ReturnObject(h) => self.string_value(h).unwrap_or("null").to_string(),
                _ => String::new(),
            }
        };
        Ok(Value { text, number })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pattern: &str, icu: bool, vals: &[(&str, &str, Option<f64>)]) -> String {
        render(&parse(pattern, icu).unwrap(), 0.0, &mut |n, _, _| {
            Ok(vals.iter().find(|v| v.0 == n).map(|v| Value { text: v.1.into(), number: v.2 }))
        }).unwrap()
    }

    #[test]
    fn icu_plurals_and_select() {
        let p = "{count, plural, offset:2 =0 {Ninguno} =1 {{m} activo} one {{m} y # más} other {{m} y # más.}}";
        let go = |n: f64| run(p, true, &[("count", "", Some(n)), ("m", "Dormir", None)]);
        assert_eq!([go(0.0), go(1.0), go(3.0), go(5.0)], ["Ninguno", "Dormir activo", "Dormir y 1 más", "Dormir y 3 más."]);
        assert_eq!(run("{g, select, f {Ella} other {Elle}} viene", true, &[("g", "x", None)]), "Elle viene");
        assert_eq!(run("It's '{'{a}'}' #", true, &[("a", "1", None)]), "It's {1} #");
        for bad in ["{a", "{a, plural, one {x}}", "{}", "{a, plural, one x}"] { assert!(parse(bad, true).is_err(), "{bad}"); }
        assert!(parse(&"{a,select,other{".repeat(5000), true).is_err());
    }

    #[test]
    fn java_patterns() {
        assert_eq!(run("{0} de {1}: ''{2}'' '{0}' {3}", false, &[("0", "a", None), ("1", "b", None), ("2", "c", None)]), "a de b: 'c' {0} {3}");
    }
}
