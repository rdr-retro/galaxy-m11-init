//! `org.w3c.dom`, `javax.xml.parsers`, `javax.xml.transform` y
//! `javax.xml.xpath`: documentos XML en memoria.
//!
//! Cada nodo es un objeto Java cuyos campos guardan nombre, valor, padre e
//! hijos, así que la recolección de basura los sigue como a cualquier otro.
use super::*;
use std::collections::HashMap;

type Reply = Option<Result<Outcome, VmError>>;
const S: &str = "Ljava/lang/String;";
const OBJ: &str = "Ljava/lang/Object;";
const NODE: &str = "Lorg/w3c/dom/Node;";
const DOC: &str = "Lorg/w3c/dom/Document;";
const ELEMENT: &str = "Lorg/w3c/dom/Element;";
const ATTR: &str = "Lorg/w3c/dom/Attr;";
const TEXT: &str = "Lorg/w3c/dom/Text;";
const CDATA: &str = "Lorg/w3c/dom/CDATASection;";
const COMMENT: &str = "Lorg/w3c/dom/Comment;";
const PI: &str = "Lorg/w3c/dom/ProcessingInstruction;";
const FRAGMENT: &str = "Lorg/w3c/dom/DocumentFragment;";
const LIST: &str = "Lorg/w3c/dom/NodeList;";
const MAP: &str = "Lorg/w3c/dom/NamedNodeMap;";
const XNODES: [&str; 9] = [NODE, DOC, ELEMENT, ATTR, TEXT, CDATA, COMMENT, PI, FRAGMENT];
const ANY_NS: &str = "*";

fn node_type(class: &str) -> i32 {
    match class { ELEMENT => 1, ATTR => 2, TEXT => 3, CDATA => 4, PI => 7, COMMENT => 8, DOC => 9, FRAGMENT => 11, _ => 0 }
}

fn dom_error(code: i32, msg: &str) -> VmError {
    let name = match code { 3 => "HIERARCHY_REQUEST_ERR", 5 => "INVALID_CHARACTER_ERR", 8 => "NOT_FOUND_ERR", 10 => "INUSE_ATTRIBUTE_ERR", _ => "NOT_SUPPORTED_ERR" };
    VmError::Throw("Lorg/w3c/dom/DOMException;".into(), format!("{name}: {msg}"))
}

fn is_name(s: &str) -> bool {
    let start = |c: char| c.is_alphabetic() || c == '_' || c == ':';
    s.chars().next().is_some_and(start) && s.chars().all(|c| start(c) || c.is_alphanumeric() || matches!(c, '-' | '.' | '\u{b7}'))
}

// ---- lectura ----

#[derive(Debug, PartialEq, Clone)]
pub(crate) enum Ev {
    Start(String, Vec<(String, String)>),
    End,
    Text(String, bool),
    Comment(String),
    Pi(String, String),
}

pub(crate) struct XmlError { pub line: usize, pub column: usize, pub msg: String }

struct Reader<'a> { s: &'a str, at: usize, entities: HashMap<String, String> }

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str { &self.s[self.at..] }
    fn fail<T>(&self, msg: impl Into<String>) -> Result<T, XmlError> {
        let before = &self.s[..self.at.min(self.s.len())];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        Err(XmlError { line, column, msg: msg.into() })
    }
    fn eat(&mut self, t: &str) -> bool { let ok = self.rest().starts_with(t); if ok { self.at += t.len(); } ok }
    fn space(&mut self) { self.at += self.rest().len() - self.rest().trim_start_matches([' ', '\t', '\n', '\r']).len(); }
    fn until(&mut self, t: &str) -> Result<&'a str, XmlError> {
        let Some(n) = self.rest().find(t) else { return self.fail(format!("falta \"{t}\"")) };
        let r = &self.rest()[..n];
        self.at += n + t.len();
        Ok(r)
    }
    fn name(&mut self) -> Result<String, XmlError> {
        let n = self.rest().find(|c: char| c.is_whitespace() || matches!(c, '=' | '/' | '>' | '<' | '?' | '"' | '\'' | '[')).unwrap_or(self.rest().len());
        let r = &self.rest()[..n];
        if !is_name(r) { return self.fail(format!("nombre no válido: \"{r}\"")); }
        self.at += n;
        Ok(r.to_string())
    }
    fn unescape(&self, t: &str, attr: bool) -> Result<String, XmlError> {
        let mut out = String::with_capacity(t.len());
        let mut rest = t;
        let plain = |s: &str| if attr { s.replace(['\t', '\n'], " ") } else { s.to_string() };
        while let Some(i) = rest.find('&') {
            out += &plain(&rest[..i]);
            rest = &rest[i + 1..];
            let Some(j) = rest.find(';') else { return self.fail("referencia de entidad sin terminar") };
            let e = &rest[..j];
            rest = &rest[j + 1..];
            match e {
                "lt" => out.push('<'), "gt" => out.push('>'), "amp" => out.push('&'), "quot" => out.push('"'), "apos" => out.push('\''),
                _ => {
                    let code = e.strip_prefix("#x").map(|h| u32::from_str_radix(h, 16)).or_else(|| e.strip_prefix('#').map(|d| d.parse()));
                    match code {
                        Some(c) => match c.ok().and_then(char::from_u32) { Some(c) => out.push(c), None => return self.fail(format!("carácter no válido: &{e};")) },
                        None => match self.entities.get(e) { Some(v) => out += v, None => return self.fail(format!("entidad desconocida: &{e};")) },
                    }
                }
            }
        }
        out += &plain(rest);
        Ok(out)
    }
    fn doctype(&mut self) -> Result<(), XmlError> {
        // Solo interesan las entidades internas: <!ENTITY nombre "valor">.
        let (mut quote, mut depth) = (None, 0);
        let start = self.at;
        for (i, c) in self.rest().char_indices() {
            match (quote, c) {
                (Some(q), _) => if c == q { quote = None },
                (None, '"' | '\'') => quote = Some(c),
                (None, '[' | '<') => depth += 1,
                (None, ']') => depth -= 1,
                (None, '>') if depth == 0 => {
                    let body = &self.s[start..start + i];
                    self.at = start + i + 1;
                    for d in body.split("<!ENTITY").skip(1) {
                        let d = d.trim_start();
                        let Some((n, v)) = d.split_once(char::is_whitespace) else { continue };
                        let v = v.trim_start();
                        let Some(q) = v.chars().next().filter(|c| matches!(c, '"' | '\'')) else { continue };
                        if let Some((v, _)) = v[1..].split_once(q) { self.entities.entry(n.into()).or_insert(v.into()); }
                    }
                    return Ok(());
                }
                (None, '>') => depth -= 1,
                _ => {}
            }
        }
        self.fail("DOCTYPE sin terminar")
    }
}

/// Convierte el texto de un documento en sucesos; comprueba que está bien formado.
pub(crate) fn read_xml(src: &str) -> Result<Vec<Ev>, XmlError> {
    let text = src.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut r = Reader { s: &text, at: 0, entities: HashMap::new() };
    let mut out = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let mut root = false;
    while r.at < text.len() {
        if !r.rest().starts_with('<') {
            let n = r.rest().find('<').unwrap_or(r.rest().len());
            let raw = &r.rest()[..n];
            if open.is_empty() {
                if !raw.trim().is_empty() { return r.fail("texto fuera del elemento raíz"); }
            } else {
                let t = r.unescape(raw, false)?;
                out.push(Ev::Text(t, false));
            }
            r.at += n;
        } else if r.eat("<!--") {
            let c = r.until("-->")?.to_string();
            out.push(Ev::Comment(c));
        } else if r.eat("<![CDATA[") {
            if open.is_empty() { return r.fail("CDATA fuera del elemento raíz"); }
            let c = r.until("]]>")?.to_string();
            out.push(Ev::Text(c, true));
        } else if r.eat("<?") {
            let body = r.until("?>")?;
            let (t, d) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
            if t != "xml" { out.push(Ev::Pi(t.into(), d.trim_start().into())); }
        } else if r.eat("<!DOCTYPE") {
            r.doctype()?;
        } else if r.eat("</") {
            let n = r.name()?;
            r.space();
            if !r.eat(">") { return r.fail("falta \">\""); }
            match open.pop() {
                Some(o) if o == n => out.push(Ev::End),
                Some(o) => return r.fail(format!("se esperaba </{o}> y hay </{n}>")),
                None => return r.fail(format!("</{n}> sin abrir")),
            }
        } else {
            r.at += 1;
            if open.is_empty() && root { return r.fail("hay más de un elemento raíz"); }
            root = true;
            let n = r.name()?;
            let mut attrs: Vec<(String, String)> = Vec::new();
            let empty = loop {
                let before = r.at;
                r.space();
                if r.eat("/>") { break true; }
                if r.eat(">") { break false; }
                if r.at == before || r.at >= text.len() { return r.fail(format!("etiqueta <{n}> mal formada")); }
                let k = r.name()?;
                r.space();
                if !r.eat("=") { return r.fail(format!("al atributo {k} le falta el valor")); }
                r.space();
                let q = if r.eat("\"") { "\"" } else if r.eat("'") { "'" } else { return r.fail(format!("el valor de {k} va entre comillas")) };
                let raw = r.until(q)?;
                if raw.contains('<') { return r.fail(format!("\"<\" en el atributo {k}")); }
                let v = r.unescape(raw, true)?;
                if attrs.iter().any(|(a, _)| *a == k) { return r.fail(format!("atributo {k} repetido")); }
                attrs.push((k, v));
            };
            out.push(Ev::Start(n.clone(), attrs));
            if empty { out.push(Ev::End); } else { open.push(n); }
        }
    }
    if let Some(o) = open.last() { return r.fail(format!("<{o}> sin cerrar")); }
    if !root { return r.fail("no hay elemento raíz"); }
    Ok(out)
}

/// Bytes de un documento a texto, según su BOM o su declaración.
pub(crate) fn decode_xml(b: &[u8]) -> String {
    let utf16 = |b: &[u8], big: bool| {
        let u: Vec<u16> = b.chunks_exact(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&u)
    };
    if b.starts_with(&[0xfe, 0xff]) { return utf16(&b[2..], true); }
    if b.starts_with(&[0xff, 0xfe]) { return utf16(&b[2..], false); }
    let head = String::from_utf8_lossy(&b[..b.len().min(200)]).to_ascii_lowercase();
    let decl = head.split("?>").next().unwrap_or("");
    if decl.contains("iso-8859-1") || decl.contains("latin1") || decl.contains("windows-1252") {
        return b.iter().map(|c| *c as char).collect();
    }
    String::from_utf8_lossy(b).into_owned()
}

pub(crate) fn escape(t: &str, attr: bool, out: &mut String) {
    for c in t.chars() {
        match c {
            '&' => *out += "&amp;",
            '<' => *out += "&lt;",
            '>' => *out += "&gt;",
            '"' if attr => *out += "&quot;",
            '\n' if attr => *out += "&#10;",
            '\t' if attr => *out += "&#9;",
            '\r' => *out += "&#13;",
            c => out.push(c),
        }
    }
}

// ---- XPath ----

#[derive(Debug, Clone, PartialEq)]
enum Tok { Name(String), Str(String), Num(f64), Op(&'static str) }

fn xpath_tokens(s: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let mut r = s;
    'next: loop {
        r = r.trim_start();
        let Some(c) = r.chars().next() else { return Ok(out) };
        for op in ["//", "..", "::", "!=", "<=", ">=", "/", "[", "]", "(", ")", "@", ",", "|", "+", "-", "=", "<", ">", "*", "."] {
            if op == "." && r[1..].starts_with(|c: char| c.is_ascii_digit()) { continue; }
            if let Some(t) = r.strip_prefix(op) { out.push(Tok::Op(op)); r = t; continue 'next; }
        }
        if c == '"' || c == '\'' {
            let Some((v, t)) = r[1..].split_once(c) else { return Err("texto sin cerrar".into()) };
            out.push(Tok::Str(v.into()));
            r = t;
        } else if c.is_ascii_digit() || c == '.' {
            let n = r.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(r.len());
            out.push(Tok::Num(r[..n].parse().map_err(|_| format!("número no válido: {}", &r[..n]))?));
            r = &r[n..];
        } else if c.is_alphabetic() || c == '_' {
            let mut n = 0;
            for (i, c) in r.char_indices() {
                // "a::b" es un eje; "p:b", un nombre con prefijo.
                if c == ':' && r[i..].starts_with("::") { break; }
                if !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')) { break; }
                n = i + c.len_utf8();
            }
            out.push(Tok::Name(r[..n].into()));
            r = &r[n..];
        } else {
            return Err(format!("carácter inesperado: {c}"));
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Test { Any, Name(String), Text, Comment, Node }

#[derive(Debug, Clone, PartialEq)]
struct Step { axis: String, test: Test, preds: Vec<Expr> }

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Or(Box<Expr>, Box<Expr>), And(Box<Expr>, Box<Expr>), Cmp(&'static str, Box<Expr>, Box<Expr>),
    Math(String, Box<Expr>, Box<Expr>), Neg(Box<Expr>), Union(Box<Expr>, Box<Expr>),
    Str(String), Num(f64), Call(String, Vec<Expr>),
    /// Origen (None = contexto), absoluta, pasos.
    Path(Option<Box<Expr>>, bool, Vec<Step>),
    Filter(Box<Expr>, Vec<Expr>),
}

struct Parser { t: Vec<Tok>, i: usize }

impl Parser {
    fn op(&mut self, o: &'static str) -> bool { let ok = self.t.get(self.i) == Some(&Tok::Op(o)); if ok { self.i += 1; } ok }
    fn word(&mut self, w: &str) -> bool { let ok = matches!(self.t.get(self.i), Some(Tok::Name(n)) if n == w); if ok { self.i += 1; } ok }
    fn need(&mut self, o: &'static str) -> Result<(), String> { if self.op(o) { Ok(()) } else { Err(format!("falta \"{o}\"")) } }
    fn or(&mut self) -> Result<Expr, String> {
        let mut e = self.and()?;
        while self.word("or") { e = Expr::Or(e.into(), self.and()?.into()); }
        Ok(e)
    }
    fn and(&mut self) -> Result<Expr, String> {
        let mut e = self.cmp(0)?;
        while self.word("and") { e = Expr::And(e.into(), self.cmp(0)?.into()); }
        Ok(e)
    }
    fn cmp(&mut self, level: usize) -> Result<Expr, String> {
        let ops: &[&'static str] = if level == 0 { &["=", "!="] } else { &["<=", ">=", "<", ">"] };
        let mut e = if level == 0 { self.cmp(1)? } else { self.sum()? };
        while let Some(o) = ops.iter().copied().find(|o| self.op(o)) {
            let r = if level == 0 { self.cmp(1)? } else { self.sum()? };
            e = Expr::Cmp(o, e.into(), r.into());
        }
        Ok(e)
    }
    fn sum(&mut self) -> Result<Expr, String> {
        let mut e = self.product()?;
        loop {
            let o = if self.op("+") { "+" } else if self.op("-") { "-" } else { return Ok(e) };
            e = Expr::Math(o.into(), e.into(), self.product()?.into());
        }
    }
    fn product(&mut self) -> Result<Expr, String> {
        let mut e = self.unary()?;
        loop {
            let o = if self.op("*") { "*" } else if self.word("div") { "div" } else if self.word("mod") { "mod" } else { return Ok(e) };
            e = Expr::Math(o.into(), e.into(), self.unary()?.into());
        }
    }
    fn unary(&mut self) -> Result<Expr, String> {
        if self.op("-") { return Ok(Expr::Neg(self.unary()?.into())); }
        let mut e = self.path()?;
        while self.op("|") { e = Expr::Union(e.into(), self.path()?.into()); }
        Ok(e)
    }
    fn preds(&mut self) -> Result<Vec<Expr>, String> {
        let mut out = Vec::new();
        while self.op("[") { out.push(self.or()?); self.need("]")?; }
        Ok(out)
    }
    fn path(&mut self) -> Result<Expr, String> {
        let next_is_call = matches!((self.t.get(self.i), self.t.get(self.i + 1)), (Some(Tok::Name(n)), Some(Tok::Op("("))) if !matches!(n.as_str(), "text" | "node" | "comment"));
        let primary = match self.t.get(self.i).cloned() {
            Some(Tok::Str(s)) => { self.i += 1; Some(Expr::Str(s)) }
            Some(Tok::Num(n)) => { self.i += 1; Some(Expr::Num(n)) }
            Some(Tok::Op("(")) => { self.i += 1; let e = self.or()?; self.need(")")?; Some(e) }
            Some(Tok::Name(n)) if next_is_call => {
                self.i += 2;
                let mut args = Vec::new();
                if !self.op(")") {
                    loop { args.push(self.or()?); if self.op(")") { break; } self.need(",")?; }
                }
                Some(Expr::Call(n, args))
            }
            _ => None,
        };
        if let Some(p) = primary {
            let preds = self.preds()?;
            let p = if preds.is_empty() { p } else { Expr::Filter(p.into(), preds) };
            let deep = if self.op("//") { true } else if self.op("/") { false } else { return Ok(p) };
            let steps = self.steps(deep)?;
            return Ok(Expr::Path(Some(p.into()), false, steps));
        }
        let (abs, deep) = if self.op("//") { (true, true) } else if self.op("/") { (true, false) } else { (false, false) };
        if abs && !deep && !matches!(self.t.get(self.i), Some(Tok::Name(_)) | Some(Tok::Op("*" | "@" | "." | ".."))) {
            return Ok(Expr::Path(None, true, vec![]));
        }
        Ok(Expr::Path(None, abs, self.steps(deep)?))
    }
    fn steps(&mut self, mut deep: bool) -> Result<Vec<Step>, String> {
        let mut out = Vec::new();
        loop {
            if deep { out.push(Step { axis: "descendant-or-self".into(), test: Test::Node, preds: vec![] }); }
            out.push(self.step()?);
            deep = if self.op("//") { true } else if self.op("/") { false } else { return Ok(out) };
        }
    }
    fn step(&mut self) -> Result<Step, String> {
        if self.op("..") { return Ok(Step { axis: "parent".into(), test: Test::Node, preds: vec![] }); }
        if self.op(".") { return Ok(Step { axis: "self".into(), test: Test::Node, preds: vec![] }); }
        let mut axis = "child".to_string();
        if self.op("@") { axis = "attribute".into(); }
        else if let (Some(Tok::Name(n)), Some(Tok::Op("::"))) = (self.t.get(self.i).cloned(), self.t.get(self.i + 1)) { axis = n; self.i += 2; }
        let test = if self.op("*") { Test::Any } else {
            let Some(Tok::Name(n)) = self.t.get(self.i).cloned() else { return Err("falta el nombre de un paso".into()) };
            self.i += 1;
            if self.op("(") {
                self.need(")")?;
                match n.as_str() { "text" => Test::Text, "comment" => Test::Comment, _ => Test::Node }
            } else { Test::Name(n) }
        };
        Ok(Step { axis, test, preds: self.preds()? })
    }
}

fn xpath_parse(s: &str) -> Result<Expr, String> {
    let mut p = Parser { t: xpath_tokens(s)?, i: 0 };
    let e = p.or()?;
    if p.i < p.t.len() { return Err(format!("sobra {:?}", p.t[p.i])); }
    Ok(e)
}

enum Value { Nodes(Vec<u32>), Str(String), Num(f64), Bool(bool) }

fn number(s: &str) -> f64 { s.trim().parse().unwrap_or(f64::NAN) }
fn number_text(n: f64) -> String { if n.is_infinite() { if n > 0.0 { "Infinity".into() } else { "-Infinity".into() } } else { n.to_string() } }

// ---- nodos ----

impl Vm {
    fn dn(&self, h: u32, f: &str) -> u32 { self.obj_field(h, NODE, f, OBJ) }
    fn set_dn(&mut self, h: u32, f: &str, v: u32) { self.set_obj_field(h, NODE, f, OBJ, v); }
    fn dtext(&self, h: u32, f: &str) -> String { self.string_value(self.dn(h, f)).unwrap_or("").to_string() }
    fn set_dtext(&mut self, h: u32, f: &str, v: &str) { let s = self.alloc_string(v); self.set_dn(h, f, s); }
    fn dtype(&self, h: u32) -> i32 { node_type(self.object_class(h).unwrap_or("")) }
    fn ditems(&self, h: u32, f: &str) -> &[u32] {
        match self.object(self.dn(h, f)).map(|o| &o.kind) { Some(ObjectKind::RustArrayList(v)) => v, _ => &[] }
    }
    fn dkids(&self, h: u32) -> &[u32] { self.ditems(h, "kids") }
    /// Lista `f` del nodo, creada la primera vez que se modifica.
    fn dlist(&mut self, h: u32, f: &str) -> Result<&mut Vec<u32>, VmError> {
        let mut l = self.dn(h, f);
        if l == 0 { l = self.new_list(&[])?; self.set_dn(h, f, l); }
        match self.heap.get_mut(l.wrapping_sub(1) as usize).map(|o| &mut o.kind) {
            Some(ObjectKind::RustArrayList(v)) => Ok(v),
            _ => Err(VmError::BadHandle { handle: l, pc: 0 }),
        }
    }
    fn ddoc(&self, h: u32) -> u32 { if self.dtype(h) == 9 { h } else { self.dn(h, "doc") } }
    fn dtouch(&mut self, h: u32) {
        let d = self.ddoc(h);
        let v = self.obj_field(d, NODE, "ver", "I");
        self.set_obj_field(d, NODE, "ver", "I", v.wrapping_add(1));
    }
    fn dnew(&mut self, doc: u32, class: &str, name: &str, value: Option<&str>) -> Result<u32, VmError> {
        let h = self.alloc_object(class)?;
        self.set_dtext(h, "name", name);
        if let Some(v) = value { self.set_dtext(h, "value", v); }
        self.set_dn(h, "doc", doc);
        Ok(h)
    }
    /// Elemento o atributo con espacio de nombres.
    fn dnew_ns(&mut self, doc: u32, class: &str, ns: Option<&str>, qname: &str) -> Result<u32, VmError> {
        let h = self.dnew(doc, class, qname, (class == ATTR).then_some(""))?;
        if let Some(ns) = ns { self.set_dtext(h, "ns", ns); }
        self.set_dtext(h, "local", qname.rsplit(':').next().unwrap_or(qname));
        Ok(h)
    }
    fn dboxed(&mut self, class: &str, kind: ObjectKind) -> Result<u32, VmError> {
        let h = self.alloc_object(class)?;
        if let Some(o) = self.heap.get_mut(h.wrapping_sub(1) as usize) { o.kind = kind; }
        Ok(h)
    }
    fn new_document(&mut self) -> Result<u32, VmError> {
        let d = self.alloc_object(DOC)?;
        self.set_dtext(d, "name", "#document");
        Ok(d)
    }

    fn ddetach(&mut self, h: u32) -> Result<(), VmError> {
        let p = self.dn(h, "parent");
        if p != 0 {
            self.dlist(p, "kids")?.retain(|k| *k != h);
            self.set_dn(h, "parent", 0);
            self.dtouch(p);
        }
        Ok(())
    }
    /// Pone `h` en `parent`, delante de `before` (0 = al final).
    fn dinsert(&mut self, parent: u32, h: u32, before: u32) -> Result<(), VmError> {
        if h == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let (pt, t) = (self.dtype(parent), self.dtype(h));
        if self.ddoc(parent) != self.ddoc(h) { return Err(VmError::Throw("Lorg/w3c/dom/DOMException;".into(), "WRONG_DOCUMENT_ERR: el nodo es de otro documento".into())); }
        let mut up = parent;
        while up != 0 { if up == h { return Err(dom_error(3, "un nodo no puede ir dentro de sí mismo")); } up = self.dn(up, "parent"); }
        if t == 11 {
            for k in self.dkids(h).to_vec() { self.dinsert(parent, k, before)?; }
            return Ok(());
        }
        let ok = match pt { 1 | 11 => matches!(t, 1 | 3 | 4 | 7 | 8), 2 => t == 3, 9 => matches!(t, 1 | 7 | 8), _ => false };
        if !ok { return Err(dom_error(3, "ese nodo no puede ir ahí")); }
        if pt == 9 && t == 1 && self.dkids(parent).iter().any(|k| *k != h && self.dtype(*k) == 1) {
            return Err(dom_error(3, "Only one root element allowed"));
        }
        if before == h { return Ok(()); }
        self.ddetach(h)?;
        let kids = self.dlist(parent, "kids")?;
        let at = if before == 0 { kids.len() } else {
            match kids.iter().position(|k| *k == before) { Some(i) => i, None => return Err(dom_error(8, "el nodo de referencia no es hijo de este")) }
        };
        kids.insert(at, h);
        self.set_dn(h, "parent", parent);
        self.dtouch(parent);
        Ok(())
    }

    fn dcontent(&self, h: u32, out: &mut String) {
        match self.dtype(h) {
            2 | 3 | 4 | 7 | 8 => *out += &self.dtext(h, "value"),
            _ => for k in self.dkids(h) { if !matches!(self.dtype(*k), 7 | 8) { self.dcontent(*k, out); } },
        }
    }
    fn dstring(&self, h: u32) -> String { let mut s = String::new(); self.dcontent(h, &mut s); s }

    fn dattr(&self, h: u32, name: &str) -> u32 {
        self.ditems(h, "attrs").iter().copied().find(|a| self.string_value(self.dn(*a, "name")) == Some(name)).unwrap_or(0)
    }
    fn dattr_ns(&self, h: u32, ns: &str, local: &str) -> u32 {
        self.ditems(h, "attrs").iter().copied().find(|a| self.dtext(*a, "ns") == ns && self.string_value(self.dn(*a, "local")) == Some(local)).unwrap_or(0)
    }
    /// Pone el atributo `a`; devuelve el que había con su nombre.
    fn dset_attr(&mut self, h: u32, a: u32, ns: bool) -> Result<u32, VmError> {
        if a == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let owner = self.dn(a, "owner");
        if owner == h { return Ok(a); }
        if owner != 0 { return Err(dom_error(10, "el atributo ya es de otro elemento")); }
        let old = if ns && self.dn(a, "local") != 0 { self.dattr_ns(h, &self.dtext(a, "ns"), &self.dtext(a, "local")) } else { self.dattr(h, &self.dtext(a, "name")) };
        let list = self.dlist(h, "attrs")?;
        match list.iter().position(|x| *x == old) { Some(i) => list[i] = a, None => list.push(a) }
        if old != 0 { self.set_dn(old, "owner", 0); }
        self.set_dn(a, "owner", h);
        self.dtouch(h);
        Ok(old)
    }
    fn ddrop_attr(&mut self, h: u32, a: u32) -> Result<(), VmError> {
        if a != 0 {
            self.dlist(h, "attrs")?.retain(|x| *x != a);
            self.set_dn(a, "owner", 0);
            self.dtouch(h);
        }
        Ok(())
    }

    fn dclone(&mut self, h: u32, deep: bool, doc: u32) -> Result<u32, VmError> {
        let class = self.object_class(h).unwrap_or(NODE).to_string();
        let c = self.alloc_object(&class)?;
        for f in ["name", "value", "ns", "local"] { let v = self.dn(h, f); if v != 0 { self.set_dn(c, f, v); } }
        let doc = if self.dtype(h) == 9 { c } else { self.set_dn(c, "doc", doc); doc };
        for a in self.ditems(h, "attrs").to_vec() {
            let b = self.dclone(a, true, doc)?;
            self.set_dn(b, "owner", c);
            self.dlist(c, "attrs")?.push(b);
        }
        if deep {
            for k in self.dkids(h).to_vec() {
                let b = self.dclone(k, true, doc)?;
                self.set_dn(b, "parent", c);
                self.dlist(c, "kids")?.push(b);
            }
        }
        Ok(c)
    }
    fn dadopt(&mut self, h: u32, doc: u32) {
        self.set_dn(h, "doc", doc);
        for k in [self.dkids(h), self.ditems(h, "attrs")].concat() { self.dadopt(k, doc); }
    }
    fn dnormalize(&mut self, h: u32) -> Result<(), VmError> {
        let mut last = 0;
        for k in self.dkids(h).to_vec() {
            if self.dtype(k) != 3 { last = 0; self.dnormalize(k)?; continue; }
            let t = self.dtext(k, "value");
            if t.is_empty() { self.ddetach(k)?; }
            else if last != 0 { let all = self.dtext(last, "value") + &t; self.set_dtext(last, "value", &all); self.ddetach(k)?; }
            else { last = k; }
        }
        Ok(())
    }

    /// Elementos de debajo de `h`, en orden, con ese nombre ("*" = todos).
    fn dfind(&self, h: u32, ns: Option<&str>, name: &str, out: &mut Vec<u32>) {
        for &k in self.dkids(h) {
            if self.dtype(k) != 1 { continue; }
            let ok = match ns {
                None => name == "*" || self.string_value(self.dn(k, "name")) == Some(name),
                Some(ns) => (ns == ANY_NS || self.dtext(k, "ns") == ns) && (name == "*" || self.string_value(self.dn(k, "local")) == Some(name)),
            };
            if ok { out.push(k); }
            self.dfind(k, ns, name, out);
        }
    }
    fn dnode_list(&mut self, items: &[u32]) -> Result<u32, VmError> {
        let l = self.new_list(items)?;
        let h = self.alloc_object(LIST)?;
        self.set_dn(h, "kids", l);
        Ok(h)
    }
    /// `getElementsByTagName`: la lista sigue los cambios del documento.
    fn dlive_list(&mut self, root: u32, ns: Option<String>, name: &str) -> Result<u32, VmError> {
        let h = self.dnode_list(&[])?;
        self.set_dn(h, "root", root);
        self.set_dtext(h, "name", name);
        if let Some(ns) = ns { self.set_dtext(h, "ns", &ns); }
        self.set_obj_field(h, NODE, "ver", "I", u32::MAX);
        Ok(h)
    }
    fn drefresh(&mut self, l: u32) -> Result<(), VmError> {
        let root = self.dn(l, "root");
        if root == 0 { return Ok(()); }
        let ver = self.obj_field(self.ddoc(root), NODE, "ver", "I");
        if self.obj_field(l, NODE, "ver", "I") == ver { return Ok(()); }
        let ns = (self.dn(l, "ns") != 0).then(|| self.dtext(l, "ns"));
        let mut out = Vec::new();
        self.dfind(root, ns.as_deref(), &self.dtext(l, "name"), &mut out);
        *self.dlist(l, "kids")? = out;
        self.set_obj_field(l, NODE, "ver", "I", ver);
        Ok(())
    }

    // ---- escritura ----

    fn dwrite(&self, h: u32, indent: Option<usize>, depth: usize, out: &mut String) {
        match self.dtype(h) {
            1 => {
                let name = self.dtext(h, "name");
                *out += "<"; *out += &name;
                for a in self.ditems(h, "attrs") {
                    *out += " "; *out += &self.dtext(*a, "name"); *out += "=\"";
                    escape(&self.dtext(*a, "value"), true, out);
                    *out += "\"";
                }
                let kids = self.dkids(h);
                if kids.is_empty() { *out += "/>"; return; }
                *out += ">";
                // Con texto dentro no se añaden espacios: cambiarían el contenido.
                let nice = indent.filter(|_| kids.iter().all(|k| !matches!(self.dtype(*k), 3 | 4)));
                for k in kids {
                    if let Some(n) = nice { out.push('\n'); *out += &" ".repeat(n * (depth + 1)); }
                    self.dwrite(*k, nice, depth + 1, out);
                }
                if let Some(n) = nice { out.push('\n'); *out += &" ".repeat(n * depth); }
                *out += "</"; *out += &name; *out += ">";
            }
            3 => escape(&self.dtext(h, "value"), false, out),
            4 => { *out += "<![CDATA["; *out += &self.dtext(h, "value").replace("]]>", "]]]]><![CDATA[>"); *out += "]]>"; }
            7 => { *out += "<?"; *out += &self.dtext(h, "name"); *out += " "; *out += &self.dtext(h, "value"); *out += "?>"; }
            8 => { *out += "<!--"; *out += &self.dtext(h, "value"); *out += "-->"; }
            9 | 11 => for (i, k) in self.dkids(h).iter().enumerate() {
                if i > 0 && indent.is_some() { out.push('\n'); }
                self.dwrite(*k, indent, depth, out);
            },
            _ => {}
        }
    }

    // ---- lectura a nodos ----

    fn dbuild(&mut self, src: &str, aware: bool, coalesce: bool, no_comments: bool) -> Result<u32, VmError> {
        let events = read_xml(src).map_err(|e| VmError::Throw("Lorg/xml/sax/SAXParseException;".into(), format!("{} (position: {}:{})", e.msg, e.line, e.column)))?;
        let doc = self.new_document()?;
        let mut at = doc;
        let mut scopes: Vec<HashMap<String, String>> = vec![HashMap::from([("xml".into(), "http://www.w3.org/XML/1998/namespace".into())])];
        let link = |vm: &mut Vm, at: u32, h: u32| -> Result<(), VmError> { vm.dlist(at, "kids")?.push(h); vm.set_dn(h, "parent", at); Ok(()) };
        for ev in events {
            match ev {
                Ev::Start(name, attrs) => {
                    let mut scope = scopes.last().cloned().unwrap_or_default();
                    let split = |q: &str| q.split_once(':').map_or((String::new(), q.to_string()), |(p, l)| (p.into(), l.into()));
                    if aware {
                        for (k, v) in &attrs {
                            if k == "xmlns" { scope.insert(String::new(), v.clone()); }
                            else if let Some(p) = k.strip_prefix("xmlns:") { scope.insert(p.into(), v.clone()); }
                        }
                    }
                    let bad = |p: &str| VmError::Throw("Lorg/xml/sax/SAXParseException;".into(), format!("Undefined namespace prefix {p}"));
                    let el = self.dnew(doc, ELEMENT, &name, None)?;
                    if aware {
                        let (p, l) = split(&name);
                        self.set_dtext(el, "local", &l);
                        match scope.get(&p) { Some(ns) if !ns.is_empty() => { let ns = ns.clone(); self.set_dtext(el, "ns", &ns) } None if !p.is_empty() => return Err(bad(&p)), _ => {} }
                    }
                    for (k, v) in attrs {
                        let a = self.dnew(doc, ATTR, &k, Some(&v))?;
                        if aware {
                            let (p, l) = split(&k);
                            self.set_dtext(a, "local", &l);
                            if k == "xmlns" || p == "xmlns" { self.set_dtext(a, "ns", "http://www.w3.org/2000/xmlns/"); }
                            else if !p.is_empty() { let Some(ns) = scope.get(&p).cloned() else { return Err(bad(&p)) }; self.set_dtext(a, "ns", &ns); }
                        }
                        self.set_dn(a, "owner", el);
                        self.dlist(el, "attrs")?.push(a);
                    }
                    link(self, at, el)?;
                    at = el;
                    scopes.push(scope);
                }
                Ev::End => { at = self.dn(at, "parent"); scopes.pop(); }
                Ev::Text(t, cdata) => {
                    let last = self.dkids(at).last().copied().unwrap_or(0);
                    let cdata = cdata && !coalesce;
                    if !cdata && last != 0 && self.dtype(last) == 3 {
                        let all = self.dtext(last, "value") + &t;
                        self.set_dtext(last, "value", &all);
                    } else if !t.is_empty() || cdata {
                        let h = if cdata { self.dnew(doc, CDATA, "#cdata-section", Some(&t))? } else { self.dnew(doc, TEXT, "#text", Some(&t))? };
                        link(self, at, h)?;
                    }
                }
                Ev::Comment(t) => if !no_comments { let h = self.dnew(doc, COMMENT, "#comment", Some(&t))?; link(self, at, h)?; },
                Ev::Pi(n, d) => { let h = self.dnew(doc, PI, &n, Some(&d))?; link(self, at, h)?; }
            }
        }
        Ok(doc)
    }

    // ---- XPath sobre nodos ----

    fn xstr(&self, v: &Value) -> String {
        match v {
            Value::Nodes(n) => n.first().map_or(String::new(), |h| self.dstring(*h)),
            Value::Str(s) => s.clone(), Value::Num(n) => number_text(*n), Value::Bool(b) => b.to_string(),
        }
    }
    fn xnum(&self, v: &Value) -> f64 { match v { Value::Num(n) => *n, Value::Bool(b) => *b as i32 as f64, v => number(&self.xstr(v)) } }
    fn xbool(&self, v: &Value) -> bool { match v { Value::Nodes(n) => !n.is_empty(), Value::Str(s) => !s.is_empty(), Value::Num(n) => *n != 0.0 && !n.is_nan(), Value::Bool(b) => *b } }

    fn xcmp(&self, op: &str, a: &Value, b: &Value) -> bool {
        if let Value::Nodes(n) = a {
            if matches!(b, Value::Bool(_)) { return self.xcmp(op, &Value::Bool(!n.is_empty()), b); }
            return n.iter().any(|h| self.xcmp(op, &Value::Str(self.dstring(*h)), b));
        }
        if let Value::Nodes(n) = b {
            if matches!(a, Value::Bool(_)) { return self.xcmp(op, a, &Value::Bool(!n.is_empty())); }
            return n.iter().any(|h| self.xcmp(op, a, &Value::Str(self.dstring(*h))));
        }
        let eq = match (a, b) {
            (Value::Bool(_), _) | (_, Value::Bool(_)) => self.xbool(a) == self.xbool(b),
            (Value::Num(_), _) | (_, Value::Num(_)) => self.xnum(a) == self.xnum(b),
            _ => self.xstr(a) == self.xstr(b),
        };
        let (x, y) = (self.xnum(a), self.xnum(b));
        match op { "=" => eq, "!=" => !eq, "<" => x < y, "<=" => x <= y, ">" => x > y, _ => x >= y }
    }

    fn xaxis(&self, h: u32, axis: &str) -> Result<Vec<u32>, String> {
        fn below(vm: &Vm, h: u32, out: &mut Vec<u32>) { for &k in vm.dkids(h) { out.push(k); below(vm, k, out); } }
        let parent = |h: u32| if self.dtype(h) == 2 { self.dn(h, "owner") } else { self.dn(h, "parent") };
        let mut out = Vec::new();
        match axis {
            "child" => out.extend(self.dkids(h)),
            "self" => out.push(h),
            "attribute" => out.extend(self.ditems(h, "attrs")),
            "parent" => out.extend(Some(parent(h)).filter(|p| *p != 0)),
            "descendant" => below(self, h, &mut out),
            "descendant-or-self" => { out.push(h); below(self, h, &mut out); }
            "ancestor" | "ancestor-or-self" => {
                if axis == "ancestor-or-self" { out.push(h); }
                let mut p = parent(h);
                while p != 0 { out.push(p); p = parent(p); }
            }
            "following-sibling" | "preceding-sibling" => {
                let sib = self.dkids(self.dn(h, "parent"));
                if let Some(i) = sib.iter().position(|k| *k == h) {
                    if axis == "following-sibling" { out.extend(&sib[i + 1..]); } else { out.extend(sib[..i].iter().rev()); }
                }
            }
            _ => return Err(format!("eje no admitido: {axis}")),
        }
        Ok(out)
    }

    fn xstep(&self, from: &[u32], step: &Step) -> Result<Vec<u32>, String> {
        let mut out: Vec<u32> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for &h in from {
            let main = if step.axis == "attribute" { 2 } else { 1 };
            let set: Vec<u32> = self.xaxis(h, &step.axis)?.into_iter().filter(|&k| {
                let t = self.dtype(k);
                match &step.test {
                    Test::Node => true,
                    Test::Text => matches!(t, 3 | 4),
                    Test::Comment => t == 8,
                    Test::Any => t == main,
                    Test::Name(n) => t == main && self.string_value(self.dn(k, "name")) == Some(n),
                }
            }).collect();
            for k in self.xfilter(set, &step.preds)? { if seen.insert(k) { out.push(k); } }
        }
        Ok(out)
    }
    fn xfilter(&self, mut set: Vec<u32>, preds: &[Expr]) -> Result<Vec<u32>, String> {
        for p in preds {
            let n = set.len();
            let mut kept = Vec::new();
            for (i, h) in set.into_iter().enumerate() {
                let ok = match self.xeval(p, h, i + 1, n)? { Value::Num(x) => x == (i + 1) as f64, v => self.xbool(&v) };
                if ok { kept.push(h); }
            }
            set = kept;
        }
        Ok(set)
    }

    fn xeval(&self, e: &Expr, node: u32, pos: usize, len: usize) -> Result<Value, String> {
        let ev = |e: &Expr| self.xeval(e, node, pos, len);
        Ok(match e {
            Expr::Str(s) => Value::Str(s.clone()),
            Expr::Num(n) => Value::Num(*n),
            Expr::Or(a, b) => Value::Bool(self.xbool(&ev(a)?) || self.xbool(&ev(b)?)),
            Expr::And(a, b) => Value::Bool(self.xbool(&ev(a)?) && self.xbool(&ev(b)?)),
            Expr::Cmp(o, a, b) => Value::Bool(self.xcmp(o, &ev(a)?, &ev(b)?)),
            Expr::Neg(a) => Value::Num(-self.xnum(&ev(a)?)),
            Expr::Math(o, a, b) => {
                let (x, y) = (self.xnum(&ev(a)?), self.xnum(&ev(b)?));
                Value::Num(match o.as_str() { "+" => x + y, "-" => x - y, "*" => x * y, "div" => x / y, _ => x % y })
            }
            Expr::Union(a, b) => {
                let (Value::Nodes(mut x), Value::Nodes(y)) = (ev(a)?, ev(b)?) else { return Err("\"|\" solo une nodos".into()) };
                for h in y { if !x.contains(&h) { x.push(h); } }
                // En orden de documento.
                let mut order = Vec::new();
                let mut root = node;
                loop { let p = if self.dtype(root) == 2 { self.dn(root, "owner") } else { self.dn(root, "parent") }; if p == 0 { break; } root = p; }
                fn walk(vm: &Vm, h: u32, out: &mut Vec<u32>) { out.push(h); out.extend(vm.ditems(h, "attrs")); for &k in vm.dkids(h) { walk(vm, k, out); } }
                walk(self, root, &mut order);
                let place: HashMap<u32, usize> = order.into_iter().enumerate().map(|(i, h)| (h, i)).collect();
                x.sort_by_key(|h| place.get(h).copied().unwrap_or(usize::MAX));
                Value::Nodes(x)
            }
            Expr::Filter(a, p) => { let Value::Nodes(n) = ev(a)? else { return Err("un predicado necesita nodos".into()) }; Value::Nodes(self.xfilter(n, p)?) }
            Expr::Path(from, abs, steps) => {
                let mut set = match from {
                    Some(f) => { let Value::Nodes(n) = ev(f)? else { return Err("una ruta necesita nodos".into()) }; n }
                    None if *abs => vec![self.ddoc(node)],
                    None => vec![node],
                };
                for s in steps { set = self.xstep(&set, s)?; }
                Value::Nodes(set)
            }
            Expr::Call(f, args) => {
                let v: Vec<Value> = args.iter().map(ev).collect::<Result<_, _>>()?;
                let s = |i: usize| v.get(i).map_or_else(|| self.dstring(node), |x| self.xstr(x));
                let first = || match v.first() { Some(Value::Nodes(n)) => n.first().copied(), None => Some(node), _ => None };
                match (f.as_str(), v.len()) {
                    ("last", 0) => Value::Num(len as f64), ("position", 0) => Value::Num(pos as f64),
                    ("true", 0) => Value::Bool(true), ("false", 0) => Value::Bool(false),
                    ("not", 1) => Value::Bool(!self.xbool(&v[0])), ("boolean", 1) => Value::Bool(self.xbool(&v[0])),
                    ("number", 0 | 1) => Value::Num(v.first().map_or_else(|| number(&self.dstring(node)), |x| self.xnum(x))),
                    ("string", 0 | 1) => Value::Str(s(0)),
                    ("count", 1) => { let Value::Nodes(n) = &v[0] else { return Err("count() necesita nodos".into()) }; Value::Num(n.len() as f64) }
                    ("sum", 1) => { let Value::Nodes(n) = &v[0] else { return Err("sum() necesita nodos".into()) }; Value::Num(n.iter().map(|h| number(&self.dstring(*h))).sum()) }
                    ("name", 0 | 1) => Value::Str(first().map_or(String::new(), |h| if matches!(self.dtype(h), 1 | 2 | 7) { self.dtext(h, "name") } else { String::new() })),
                    ("local-name", 0 | 1) => Value::Str(first().map_or(String::new(), |h| if matches!(self.dtype(h), 1 | 2) { self.dtext(h, "name").rsplit(':').next().unwrap_or("").into() } else { String::new() })),
                    ("namespace-uri", 0 | 1) => Value::Str(first().map_or(String::new(), |h| self.dtext(h, "ns"))),
                    ("concat", 2..) => Value::Str(v.iter().map(|x| self.xstr(x)).collect()),
                    ("contains", 2) => Value::Bool(s(0).contains(&s(1))),
                    ("starts-with", 2) => Value::Bool(s(0).starts_with(&s(1))),
                    ("substring-before", 2) => Value::Str(s(0).split_once(&s(1)).map_or(String::new(), |(a, _)| a.into())),
                    ("substring-after", 2) => Value::Str(s(0).split_once(&s(1)).map_or(String::new(), |(_, b)| b.into())),
                    ("substring", 2 | 3) => {
                        let from = (self.xnum(&v[1]) + 0.5).floor();
                        let to = v.get(2).map_or(f64::INFINITY, |x| from + (self.xnum(x) + 0.5).floor());
                        Value::Str(s(0).chars().enumerate().filter(|(i, _)| { let p = (*i + 1) as f64; p >= from && p < to }).map(|(_, c)| c).collect())
                    }
                    ("string-length", 0 | 1) => Value::Num(s(0).chars().count() as f64),
                    ("normalize-space", 0 | 1) => Value::Str(s(0).split_whitespace().collect::<Vec<_>>().join(" ")),
                    ("translate", 3) => { let (from, to) = (s(1), s(2)); let to: Vec<char> = to.chars().collect(); Value::Str(s(0).chars().filter_map(|c| match from.chars().position(|f| f == c) { Some(i) => to.get(i).copied(), None => Some(c) }).collect()) }
                    ("floor", 1) => Value::Num(self.xnum(&v[0]).floor()), ("ceiling", 1) => Value::Num(self.xnum(&v[0]).ceil()),
                    ("round", 1) => Value::Num((self.xnum(&v[0]) + 0.5).floor()),
                    (n, k) => return Err(format!("función no admitida: {n}() con {k} argumentos")),
                }
            }
        })
    }

    // ---- llamadas desde Java ----

    pub(crate) fn dom_call(&mut self, args: &[u32], sig: &str, name: &str, declaring: &str) -> Reply {
        let class = args.first().and_then(|h| self.object_class(*h)).unwrap_or("").to_string();
        if declaring.starts_with("Lorg/w3c/dom/") {
            return match class.as_str() {
                LIST | MAP => self.dom_list_call(args, name, &class).transpose(),
                c if XNODES.contains(&c) => self.dom_node_call(args, sig, name).transpose(),
                _ => None,
            };
        }
        self.dom_tools_call(args, sig, name, declaring).transpose()
    }

    fn dom_list_call(&mut self, args: &[u32], name: &str, class: &str) -> Result<Option<Outcome>, VmError> {
        let me = args[0];
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let map = class == MAP;
        let owner = self.dn(me, "root");
        if !map { self.drefresh(me)?; }
        let items = if map { self.ditems(owner, "attrs") } else { self.dkids(me) };
        Ok(Some(Outcome::ReturnObject(match name {
            "getLength" => return Ok(Some(Outcome::ReturnInt(items.len() as i32))),
            "item" => items.get(a(1) as usize).copied().unwrap_or(0),
            _ if !map => return Ok(None),
            "getNamedItem" => self.dattr(owner, self.string_value(a(1)).unwrap_or("")),
            "getNamedItemNS" => self.dattr_ns(owner, self.string_value(a(1)).unwrap_or(""), self.string_value(a(2)).unwrap_or("")),
            "setNamedItem" | "setNamedItemNS" => self.dset_attr(owner, a(1), name.ends_with("NS"))?,
            "removeNamedItem" | "removeNamedItemNS" => {
                let h = if name.ends_with("NS") { self.dattr_ns(owner, self.string_value(a(1)).unwrap_or(""), self.string_value(a(2)).unwrap_or("")) } else { self.dattr(owner, self.string_value(a(1)).unwrap_or("")) };
                if h == 0 { return Err(dom_error(8, "no hay ese atributo")); }
                self.ddrop_attr(owner, h)?;
                h
            }
            _ => return Ok(None),
        })))
    }

    fn dom_node_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let me = args[0];
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let s = |vm: &Vm, i: usize| vm.string_value(a(i)).unwrap_or("").to_string();
        let (t, doc) = (self.dtype(me), self.ddoc(me));
        let obj = |h: u32| Ok(Some(Outcome::ReturnObject(h)));
        let flag = |b: bool| Ok(Some(Outcome::ReturnInt(b as i32)));
        const VOID: Result<Option<Outcome>, VmError> = Ok(Some(Outcome::ReturnVoid));
        let text_node = matches!(t, 3 | 4 | 8);
        match name {
            "getNodeName" => obj(self.dn(me, "name")),
            "getNodeType" => Ok(Some(Outcome::ReturnInt(t))),
            "getNodeValue" => obj(if matches!(t, 1 | 9 | 11) { 0 } else { self.dn(me, "value") }),
            "getParentNode" => obj(self.dn(me, "parent")),
            "getOwnerDocument" => obj(if t == 9 { 0 } else { doc }),
            "getNamespaceURI" => obj(self.dn(me, "ns")),
            "getLocalName" => obj(self.dn(me, "local")),
            "getPrefix" => {
                let n = self.dtext(me, "name");
                match n.split_once(':') { Some((p, _)) if self.dn(me, "local") != 0 => { let h = self.alloc_string(p); obj(h) } _ => obj(0) }
            }
            "getBaseURI" | "getDocumentURI" | "getDoctype" | "getInputEncoding" => obj(0),
            "getFirstChild" => obj(self.dkids(me).first().copied().unwrap_or(0)),
            "getLastChild" => obj(self.dkids(me).last().copied().unwrap_or(0)),
            "getNextSibling" | "getPreviousSibling" => {
                let sib = self.dkids(self.dn(me, "parent"));
                let i = sib.iter().position(|k| *k == me);
                obj(i.and_then(|i| if name == "getNextSibling" { sib.get(i + 1) } else { i.checked_sub(1).and_then(|i| sib.get(i)) }).copied().unwrap_or(0))
            }
            "getChildNodes" => {
                self.dlist(me, "kids")?;
                let l = self.dn(me, "kids");
                let h = self.alloc_object(LIST)?;
                self.set_dn(h, "kids", l);
                obj(h)
            }
            "getAttributes" => {
                if t != 1 { return obj(0); }
                let h = self.alloc_object(MAP)?;
                self.set_dn(h, "root", me);
                obj(h)
            }
            "hasChildNodes" => flag(!self.dkids(me).is_empty()),
            "hasAttributes" => flag(!self.ditems(me, "attrs").is_empty()),
            "isSameNode" => flag(me == a(1)),
            "isEqualNode" => { let (mut x, mut y) = (String::new(), String::new()); self.dwrite(me, None, 0, &mut x); if a(1) != 0 { self.dwrite(a(1), None, 0, &mut y); } flag(a(1) != 0 && t == self.dtype(a(1)) && x == y) }
            "isSupported" => flag(false),
            "appendChild" => { self.dinsert(me, a(1), 0)?; obj(a(1)) }
            "insertBefore" => { self.dinsert(me, a(1), a(2))?; obj(a(1)) }
            "removeChild" | "replaceChild" => {
                let old = if name == "removeChild" { a(1) } else { a(2) };
                if old == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                if self.dn(old, "parent") != me { return Err(dom_error(8, "ese nodo no es hijo de este")); }
                if name == "replaceChild" && a(1) != old {
                    let next = { let k = self.dkids(me); k.iter().position(|x| *x == old).and_then(|i| k.get(i + 1)).copied().filter(|n| *n != a(1)).unwrap_or(0) };
                    self.ddetach(old)?;
                    self.dinsert(me, a(1), next)?;
                } else if name == "removeChild" { self.ddetach(old)?; }
                obj(old)
            }
            "cloneNode" => { let h = self.dclone(me, a(1) != 0, doc)?; obj(h) }
            "normalize" | "normalizeDocument" => { self.dnormalize(me)?; VOID }
            "getTextContent" => { if t == 9 { return obj(0); } let v = self.dstring(me); let h = self.alloc_string(&v); obj(h) }
            "setTextContent" | "setNodeValue" => {
                if matches!(t, 1 | 11) {
                    if name == "setNodeValue" { return VOID; }
                    for k in self.dkids(me).to_vec() { self.ddetach(k)?; }
                    let v = s(self, 1);
                    if !v.is_empty() { let h = self.dnew(doc, TEXT, "#text", Some(&v))?; self.dinsert(me, h, 0)?; }
                } else if t != 9 { let v = s(self, 1); self.set_dtext(me, "value", &v); }
                VOID
            }
            // Text, Comment, CDATASection, ProcessingInstruction
            "getData" | "getWholeText" if text_node || t == 7 => obj(self.dn(me, "value")),
            "setData" if text_node || t == 7 => { let v = s(self, 1); self.set_dtext(me, "value", &v); VOID }
            "getTarget" if t == 7 => obj(self.dn(me, "name")),
            "appendData" if text_node => { let v = self.dtext(me, "value") + &s(self, 1); self.set_dtext(me, "value", &v); VOID }
            "getLength" if text_node => Ok(Some(Outcome::ReturnInt(self.dtext(me, "value").encode_utf16().count() as i32))),
            "isElementContentWhitespace" if text_node => flag(self.dtext(me, "value").trim().is_empty()),
            // Attr
            "getName" if t == 2 => obj(self.dn(me, "name")),
            "getValue" if t == 2 => obj(self.dn(me, "value")),
            "setValue" if t == 2 => { let v = s(self, 1); self.set_dtext(me, "value", &v); VOID }
            "getOwnerElement" if t == 2 => obj(self.dn(me, "owner")),
            "getSpecified" if t == 2 => flag(true),
            "isId" if t == 2 => flag(false),
            // Element
            "getTagName" if t == 1 => obj(self.dn(me, "name")),
            "getElementsByTagName" if matches!(t, 1 | 9) => { let n = s(self, 1); let h = self.dlive_list(me, None, &n)?; obj(h) }
            "getElementsByTagNameNS" if matches!(t, 1 | 9) => { let (n, l) = (s(self, 1), s(self, 2)); let h = self.dlive_list(me, Some(n), &l)?; obj(h) }
            "hasAttribute" | "getAttribute" | "getAttributeNode" | "removeAttribute" | "hasAttributeNS" | "getAttributeNS" | "getAttributeNodeNS" | "removeAttributeNS" if t == 1 => {
                let (base, ns) = match name.strip_suffix("NS") { Some(b) => (b, true), None => (name, false) };
                let h = if ns { self.dattr_ns(me, &s(self, 1), &s(self, 2)) } else { self.dattr(me, &s(self, 1)) };
                match base {
                    "hasAttribute" => flag(h != 0),
                    "getAttributeNode" => obj(h),
                    "removeAttribute" => { self.ddrop_attr(me, h)?; VOID }
                    _ if h == 0 => { let e = self.alloc_string(""); obj(e) }
                    _ => obj(self.dn(h, "value")),
                }
            }
            "setAttribute" if t == 1 => {
                let (n, v) = (s(self, 1), s(self, 2));
                let old = self.dattr(me, &n);
                if old != 0 { self.set_dtext(old, "value", &v); return VOID; }
                if !is_name(&n) { return Err(dom_error(5, &n)); }
                let h = self.dnew(doc, ATTR, &n, Some(&v))?;
                self.dset_attr(me, h, false)?;
                VOID
            }
            "setAttributeNS" if t == 1 => {
                let (ns, q, v) = (s(self, 1), s(self, 2), s(self, 3));
                let h = self.dnew_ns(doc, ATTR, (a(1) != 0).then_some(ns.as_str()), &q)?;
                self.set_dtext(h, "value", &v);
                self.dset_attr(me, h, true)?;
                VOID
            }
            "setAttributeNode" | "setAttributeNodeNS" if t == 1 => { let h = self.dset_attr(me, a(1), name.ends_with("NS"))?; obj(if h == a(1) { 0 } else { h }) }
            "removeAttributeNode" if t == 1 => { if self.dn(a(1), "owner") != me { return Err(dom_error(8, "ese atributo no es de este elemento")); } self.ddrop_attr(me, a(1))?; obj(a(1)) }
            "setIdAttribute" | "setIdAttributeNode" | "setIdAttributeNS" if t == 1 => VOID,
            // Document
            "getDocumentElement" if t == 9 => obj(self.dkids(me).iter().copied().find(|k| self.dtype(*k) == 1).unwrap_or(0)),
            "createElement" | "createAttribute" if t == 9 => {
                let n = s(self, 1);
                if !is_name(&n) { return Err(dom_error(5, &n)); }
                let el = name == "createElement";
                let h = self.dnew(me, if el { ELEMENT } else { ATTR }, &n, if el { None } else { Some("") })?;
                obj(h)
            }
            "createElementNS" | "createAttributeNS" if t == 9 => {
                let (ns, q) = (s(self, 1), s(self, 2));
                if !is_name(&q) { return Err(dom_error(5, &q)); }
                let h = self.dnew_ns(me, if name == "createElementNS" { ELEMENT } else { ATTR }, (a(1) != 0).then_some(ns.as_str()), &q)?;
                obj(h)
            }
            "createTextNode" | "createComment" | "createCDATASection" if t == 9 => {
                let v = s(self, 1);
                let (c, n) = match name { "createTextNode" => (TEXT, "#text"), "createComment" => (COMMENT, "#comment"), _ => (CDATA, "#cdata-section") };
                let h = self.dnew(me, c, n, Some(&v))?;
                obj(h)
            }
            "createProcessingInstruction" if t == 9 => { let (n, v) = (s(self, 1), s(self, 2)); let h = self.dnew(me, PI, &n, Some(&v))?; obj(h) }
            "createDocumentFragment" if t == 9 => { let h = self.dnew(me, FRAGMENT, "#document-fragment", None)?; obj(h) }
            "importNode" if t == 9 => { let h = self.dclone(a(1), a(2) != 0, me)?; obj(h) }
            "adoptNode" if t == 9 => { self.ddetach(a(1))?; self.dadopt(a(1), me); obj(a(1)) }
            "getElementById" if t == 9 => {
                let id = s(self, 1);
                let mut all = Vec::new();
                self.dfind(me, None, "*", &mut all);
                obj(all.into_iter().find(|e| { let i = self.dattr(*e, "id"); i != 0 && self.dtext(i, "value") == id }).unwrap_or(0))
            }
            "setXmlStandalone" => { self.set_obj_field(me, NODE, "alone", "I", a(1)); VOID }
            "getXmlStandalone" => flag(self.obj_field(me, NODE, "alone", "I") != 0),
            "setXmlVersion" | "setDocumentURI" | "setStrictErrorChecking" | "setPrefix" => VOID,
            "getXmlVersion" => { let h = self.alloc_string("1.0"); obj(h) }
            "getXmlEncoding" => obj(0),
            "toString" => {
                let v = if matches!(t, 1 | 9) { format!("[{}: null]", self.dtext(me, "name")) } else { format!("[{}: {}]", self.dtext(me, "name"), self.dtext(me, "value")) };
                let h = self.alloc_string(&v);
                obj(h)
            }
            _ => { let _ = sig; Ok(None) }
        }
    }

    /// Texto del XML que se pasa a `DocumentBuilder.parse`.
    fn dom_source(&mut self, h: u32, sig: &str) -> Result<String, VmError> {
        const IN: &str = "Lorg/xml/sax/InputSource;";
        if h == 0 { return Err(VmError::IllegalArgument("source == null".into())); }
        let stream = |vm: &mut Vm, h: u32| vm.read_stream_bytes(h, 0).map(|b| decode_xml(&b));
        if sig.starts_with("(Lorg/xml/sax/InputSource;") {
            let r = self.obj_field(h, IN, "in", OBJ);
            let (cls, id) = (self.object_class(r).unwrap_or("").to_string(), self.obj_field(h, IN, "id", OBJ));
            if r == 0 && id == 0 { return Err(VmError::Throw("Ljava/net/MalformedURLException;".into(), "InputSource vacío".into())); }
            if r == 0 { let p = self.string_value(id).unwrap_or("").to_string(); return self.dom_file(&p); }
            return if self.class_is(&cls, "Ljava/io/Reader;") { self.read_all_text(r) } else { stream(self, r) };
        }
        if sig.starts_with("(Ljava/io/InputStream;") { return stream(self, h); }
        let p = if sig.starts_with("(Ljava/io/File;") {
            match self.call_instance(h, "getPath", "()Ljava/lang/String;", &[h])? { Outcome::ReturnObject(p) => self.string_value(p).unwrap_or("").to_string(), _ => String::new() }
        } else { self.string_value(h).unwrap_or("").to_string() };
        self.dom_file(&p)
    }
    fn dom_file(&mut self, uri: &str) -> Result<String, VmError> {
        let p = uri.strip_prefix("file://").unwrap_or(uri).to_string();
        std::fs::read(self.host_path_for(&p)).map(|b| decode_xml(&b)).map_err(|_| VmError::FileNotFound(p))
    }

    fn dom_tools_call(&mut self, args: &[u32], sig: &str, name: &str, declaring: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = a(0);
        let obj = |h: u32| Ok(Some(Outcome::ReturnObject(h)));
        const VOID: Result<Option<Outcome>, VmError> = Ok(Some(Outcome::ReturnVoid));
        // Propiedades sencillas: setX(boolean) / isX().
        let get = |vm: &Vm, f: &str| vm.obj_field(me, declaring, f, "Z") != 0;
        match (declaring, name) {
            ("Lorg/xml/sax/InputSource;", _) => {
                const IN: &str = "Lorg/xml/sax/InputSource;";
                let field = match name {
                    "<init>" if sig == "()V" => return VOID,
                    "<init>" => if sig == "(Ljava/lang/String;)V" { "id" } else { "in" },
                    "setSystemId" | "getSystemId" => "id", "setPublicId" | "getPublicId" => "public", "setEncoding" | "getEncoding" => "encoding",
                    "setByteStream" | "setCharacterStream" | "getByteStream" | "getCharacterStream" => "in",
                    _ => return Ok(None),
                };
                if name.starts_with("get") {
                    let h = self.obj_field(me, IN, field, OBJ);
                    if field == "in" && h != 0 {
                        let cls = self.object_class(h).unwrap_or("").to_string();
                        if self.class_is(&cls, "Ljava/io/Reader;") != (name == "getCharacterStream") { return obj(0); }
                    }
                    return obj(h);
                }
                self.set_obj_field(me, IN, field, OBJ, a(1));
                VOID
            }
            (_, "newInstance") if declaring.ends_with("Factory;") => { let h = self.alloc_object(declaring)?; obj(h) }
            ("Ljavax/xml/parsers/DocumentBuilderFactory;", "newDocumentBuilder") => {
                const B: &str = "Ljavax/xml/parsers/DocumentBuilder;";
                let h = self.alloc_object(B)?;
                for f in ["NamespaceAware", "Coalescing", "IgnoringComments", "Validating"] { let v = get(self, f) as u32; self.set_obj_field(h, B, f, "Z", v); }
                obj(h)
            }
            ("Ljavax/xml/parsers/DocumentBuilderFactory;" | "Ljavax/xml/transform/TransformerFactory;" | "Ljavax/xml/xpath/XPathFactory;", "setFeature") => {
                let f = self.string_value(a(1)).unwrap_or("").to_string();
                if f.is_empty() { return Err(VmError::NullPointer { pc: 0 }); }
                let secure = f == "http://javax.xml.XMLConstants/feature/secure-processing";
                match (declaring, f.as_str()) {
                    ("Ljavax/xml/parsers/DocumentBuilderFactory;", "http://xml.org/sax/features/namespaces") => self.set_obj_field(me, declaring, "NamespaceAware", "Z", a(2)),
                    ("Ljavax/xml/parsers/DocumentBuilderFactory;", "http://xml.org/sax/features/validation") => {}
                    ("Ljavax/xml/parsers/DocumentBuilderFactory;", _) => return Err(VmError::Throw("Ljavax/xml/parsers/ParserConfigurationException;".into(), f)),
                    _ if secure => {}
                    ("Ljavax/xml/transform/TransformerFactory;", _) => return Err(VmError::Throw("Ljavax/xml/transform/TransformerConfigurationException;".into(), f)),
                    _ => return Err(VmError::Throw("Ljavax/xml/xpath/XPathFactoryConfigurationException;".into(), f)),
                }
                VOID
            }
            ("Ljavax/xml/parsers/DocumentBuilderFactory;" | "Ljavax/xml/parsers/DocumentBuilder;", _) if name.starts_with("set") => {
                if sig == "(Z)V" { self.set_obj_field(me, declaring, &name[3..], "Z", a(1)); }
                VOID
            }
            ("Ljavax/xml/parsers/DocumentBuilderFactory;" | "Ljavax/xml/parsers/DocumentBuilder;", _) if name.starts_with("is") => Ok(Some(Outcome::ReturnInt(get(self, &name[2..]) as i32))),
            ("Ljavax/xml/parsers/DocumentBuilder;", "newDocument") => { let h = self.new_document()?; obj(h) }
            ("Ljavax/xml/parsers/DocumentBuilder;", "reset") => VOID,
            ("Ljavax/xml/parsers/DocumentBuilder;", "parse") => {
                let text = self.dom_source(a(1), sig)?;
                let (n, c, i) = (get(self, "NamespaceAware"), get(self, "Coalescing"), get(self, "IgnoringComments"));
                let h = self.dbuild(&text, n, c, i)?;
                obj(h)
            }
            ("Ljavax/xml/transform/TransformerFactory;", "newTransformer") => { let h = self.alloc_object("Ljavax/xml/transform/Transformer;")?; obj(h) }
            ("Ljavax/xml/transform/TransformerFactory;", "setAttribute") => {
                let k = self.string_value(a(1)).unwrap_or("").to_string();
                if k != "indent-number" { return Err(VmError::IllegalArgument(format!("Not supported: {k}"))); }
                VOID
            }
            ("Ljavax/xml/transform/Transformer;", "setOutputProperty") => { let k = format!("out:{}", self.string_value(a(1)).unwrap_or("")); self.set_obj_field(me, declaring, &k, OBJ, a(2)); VOID }
            ("Ljavax/xml/transform/Transformer;", "getOutputProperty") => { let k = format!("out:{}", self.string_value(a(1)).unwrap_or("")); obj(self.obj_field(me, declaring, &k, OBJ)) }
            ("Ljavax/xml/transform/Transformer;", "transform") => { self.dom_transform(me, a(1), a(2))?; VOID }
            ("Ljavax/xml/transform/Transformer;", "setParameter" | "clearParameters" | "reset" | "setErrorListener" | "setURIResolver") => VOID,
            ("Ljavax/xml/transform/dom/DOMSource;" | "Ljavax/xml/transform/dom/DOMResult;", "<init>" | "setNode" | "getNode") => {
                if name == "getNode" { return obj(self.obj_field(me, NODE, "node", OBJ)); }
                if args.len() > 1 { self.set_obj_field(me, NODE, "node", OBJ, a(1)); }
                VOID
            }
            ("Ljavax/xml/transform/stream/StreamResult;" | "Ljavax/xml/transform/stream/StreamSource;", "<init>") => {
                let f = match sig { "()V" => return VOID, "(Ljava/lang/String;)V" => "id", "(Ljava/io/File;)V" => "file", "(Ljava/io/Writer;)V" | "(Ljava/io/Reader;)V" => "chars", _ => "bytes" };
                self.set_obj_field(me, NODE, f, OBJ, a(1));
                VOID
            }
            ("Ljavax/xml/transform/stream/StreamResult;" | "Ljavax/xml/transform/stream/StreamSource;", _) => {
                let f = match name { "getWriter" | "setWriter" | "getReader" | "setReader" => "chars", "getOutputStream" | "setOutputStream" | "getInputStream" | "setInputStream" => "bytes", "getSystemId" | "setSystemId" => "id", _ => return Ok(None) };
                if name.starts_with("get") { return obj(self.obj_field(me, NODE, f, OBJ)); }
                self.set_obj_field(me, NODE, f, OBJ, a(1));
                VOID
            }
            ("Ljavax/xml/xpath/XPathFactory;", "newXPath") => { let h = self.alloc_object("Ljavax/xml/xpath/XPath;")?; obj(h) }
            ("Ljavax/xml/xpath/XPath;", "compile") => {
                let e = self.string_value(a(1)).unwrap_or("").to_string();
                xpath_parse(&e).map_err(|m| xpath_error(&e, &m))?;
                let h = self.alloc_object("Ljavax/xml/xpath/XPathExpression;")?;
                self.set_obj_field(h, NODE, "expr", OBJ, a(1));
                obj(h)
            }
            ("Ljavax/xml/xpath/XPath;" | "Ljavax/xml/xpath/XPathExpression;", "evaluate") => {
                let (e, item, kind) = if declaring.ends_with("XPath;") { (a(1), a(2), a(3)) } else { (self.obj_field(me, NODE, "expr", OBJ), a(1), a(2)) };
                let e = self.string_value(e).unwrap_or("").to_string();
                let item = if sig.contains("InputSource;") { let t = self.dom_source(item, "(Lorg/xml/sax/InputSource;")?; self.dbuild(&t, true, false, false)? } else { item };
                let kind = if sig.contains("QName;") { self.obj_field(kind, "Ljavax/xml/namespace/QName;", "local", S) } else { 0 };
                let kind = self.string_value(kind).unwrap_or("string").to_string();
                if item == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                let v = xpath_parse(&e).and_then(|x| self.xeval(&x, item, 1, 1)).map_err(|m| xpath_error(&e, &m))?;
                let h = match kind.as_str() {
                    "NODESET" | "NODE" => {
                        let Value::Nodes(n) = v else { return Err(xpath_error(&e, "el resultado no son nodos")) };
                        if kind == "NODE" { n.first().copied().unwrap_or(0) } else { self.dnode_list(&n)? }
                    }
                    "NUMBER" => { let n = self.xnum(&v); self.dboxed("Ljava/lang/Double;", ObjectKind::BoxedDouble(n.to_bits()))? }
                    "BOOLEAN" => { let b = self.xbool(&v); self.dboxed("Ljava/lang/Boolean;", ObjectKind::BoxedBool(b))? }
                    _ => { let t = self.xstr(&v); self.alloc_string(&t) }
                };
                obj(h)
            }
            ("Ljavax/xml/xpath/XPath;", _) if name.starts_with("set") || name == "reset" => VOID,
            ("Ljavax/xml/namespace/QName;", _) => self.qname_call(args, sig, name),
            _ => Ok(None),
        }
    }

    fn qname_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        const Q: &str = "Ljavax/xml/namespace/QName;";
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = a(0);
        let text = |vm: &Vm, h: u32| {
            let f = |n: &str| vm.string_value(vm.obj_field(h, Q, n, S)).unwrap_or("").to_string();
            let (ns, l) = (f("ns"), f("local"));
            if ns.is_empty() { l } else { format!("{{{ns}}}{l}") }
        };
        let h = match name {
            "<init>" | "valueOf" => {
                let (h, ns, local, prefix) = if name == "valueOf" {
                    let v = self.string_value(a(0)).unwrap_or("").to_string();
                    let (ns, l) = v.strip_prefix('{').and_then(|r| r.split_once('}')).map_or(("", v.as_str()), |(n, l)| (n, l));
                    let (ns, l) = (self.alloc_string(ns), self.alloc_string(l));
                    (self.alloc_object(Q)?, ns, l, 0)
                } else if sig == "(Ljava/lang/String;)V" { (me, 0, a(1), 0) } else { (me, a(1), a(2), a(3)) };
                for (f, v) in [("ns", ns), ("local", local), ("prefix", prefix)] {
                    let v = if v == 0 { self.alloc_string("") } else { v };
                    self.set_obj_field(h, Q, f, S, v);
                }
                if name == "<init>" { return Ok(Some(Outcome::ReturnVoid)); }
                h
            }
            "getLocalPart" => self.obj_field(me, Q, "local", S),
            "getNamespaceURI" => self.obj_field(me, Q, "ns", S),
            "getPrefix" => self.obj_field(me, Q, "prefix", S),
            "toString" => { let t = text(self, me); self.alloc_string(&t) }
            "equals" => return Ok(Some(Outcome::ReturnInt((self.object_class(a(1)) == Some(Q) && text(self, me) == text(self, a(1))) as i32))),
            "hashCode" => return Ok(Some(Outcome::ReturnInt(text(self, me).encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))))),
            _ => return Ok(None),
        };
        Ok(Some(Outcome::ReturnObject(h)))
    }

    fn dom_transform(&mut self, t: u32, source: u32, result: u32) -> Result<(), VmError> {
        const T: &str = "Ljavax/xml/transform/Transformer;";
        let prop = |vm: &Vm, k: &str| vm.string_value(vm.obj_field(t, T, &format!("out:{k}"), OBJ)).map(|s| s.to_string());
        let node = if self.object_class(source) == Some("Ljavax/xml/transform/stream/StreamSource;") {
            let (c, b) = (self.obj_field(source, NODE, "chars", OBJ), self.obj_field(source, NODE, "bytes", OBJ));
            let text = if c != 0 { self.read_all_text(c)? } else { let b = self.read_stream_bytes(b, 0)?; decode_xml(&b) };
            self.dbuild(&text, true, false, false)?
        } else { self.obj_field(source, NODE, "node", OBJ) };
        if self.object_class(result) == Some("Ljavax/xml/transform/dom/DOMResult;") { self.set_obj_field(result, NODE, "node", OBJ, node); return Ok(()); }
        let method = prop(self, "method").unwrap_or_else(|| "xml".into());
        let encoding = prop(self, "encoding").unwrap_or_else(|| "UTF-8".into());
        let mut out = String::new();
        if method == "text" { out = if node != 0 { self.dstring(node) } else { out }; } else {
            if method == "xml" && prop(self, "omit-xml-declaration").as_deref() != Some("yes") {
                out = format!("<?xml version=\"1.0\" encoding=\"{encoding}\"");
                if let Some(s) = prop(self, "standalone") { out += &format!(" standalone=\"{s}\""); }
                out += "?>";
            }
            if let Some(sys) = prop(self, "doctype-system") {
                let root = if self.dtype(node) == 9 { self.dkids(node).iter().copied().find(|k| self.dtype(*k) == 1).unwrap_or(0) } else { node };
                let public = prop(self, "doctype-public").map_or("SYSTEM".to_string(), |p| format!("PUBLIC \"{p}\""));
                out += &format!("<!DOCTYPE {} {public} \"{sys}\">", self.dtext(root, "name"));
            }
            let indent = (prop(self, "indent").as_deref() == Some("yes"))
                .then(|| prop(self, "{http://xml.apache.org/xslt}indent-amount").or_else(|| prop(self, "{http://xml.apache.org/xalan}indent-amount")).and_then(|n| n.parse().ok()).unwrap_or(0));
            if indent.is_some() && !out.is_empty() { out.push('\n'); }
            if node != 0 { self.dwrite(node, indent, 0, &mut out); }
            if indent.is_some() { out.push('\n'); }
        }
        let (chars, bytes, file, id) = (self.obj_field(result, NODE, "chars", OBJ), self.obj_field(result, NODE, "bytes", OBJ), self.obj_field(result, NODE, "file", OBJ), self.obj_field(result, NODE, "id", OBJ));
        if chars != 0 {
            let h = self.alloc_string(&out);
            self.call_instance(chars, "write", "(Ljava/lang/String;)V", &[chars, h])?;
            self.call_instance(chars, "flush", "()V", &[chars])?;
            return Ok(());
        }
        let latin = matches!(encoding.to_ascii_uppercase().as_str(), "ISO-8859-1" | "US-ASCII" | "LATIN1");
        let max = if encoding.eq_ignore_ascii_case("US-ASCII") { 0x7f } else { 0xff };
        let data: Vec<u8> = if latin {
            out.chars().flat_map(|c| if c as u32 <= max { vec![c as u8] } else { format!("&#{};", c as u32).into_bytes() }).collect()
        } else if encoding.to_ascii_uppercase().starts_with("UTF-16") {
            [0xfe, 0xff].into_iter().chain(out.encode_utf16().flat_map(|u| u.to_be_bytes())).collect()
        } else { out.into_bytes() };
        if bytes != 0 {
            let h = self.alloc_byte_array(&data);
            self.call_instance(bytes, "write", "([B)V", &[bytes, h])?;
            self.call_instance(bytes, "flush", "()V", &[bytes])?;
        } else if file != 0 || id != 0 {
            let p = if file != 0 {
                match self.call_instance(file, "getPath", "()Ljava/lang/String;", &[file])? { Outcome::ReturnObject(p) => p, _ => 0 }
            } else { id };
            let p = self.string_value(p).unwrap_or("").to_string();
            let p = p.strip_prefix("file://").unwrap_or(&p).to_string();
            std::fs::write(self.host_path_for(&p), data).map_err(|e| VmError::Throw("Ljavax/xml/transform/TransformerException;".into(), format!("{p}: {e}")))?;
        } else {
            return Err(VmError::Throw("Ljavax/xml/transform/TransformerException;".into(), "el resultado no tiene destino".into()));
        }
        Ok(())
    }

    pub(super) fn register_dom(&mut self) {
        let nm = |name: &str, sig: &str| MethodInfo { name: name.into(), access_flags: if matches!(name, "newInstance" | "valueOf") { 9 } else { 1 }, signature: sig.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) };
        // Abreviaturas de los tipos: N nodo, E elemento, A atributo, D documento, L lista, S texto.
        let expand = |t: &str| -> String {
            let mut out = String::new();
            for c in t.chars() {
                match c { 'n' => out += NODE, 'e' => out += ELEMENT, 'a' => out += ATTR, 'd' => out += DOC, 'l' => out += LIST, 'm' => out += MAP, 's' => out += S, 't' => out += TEXT, 'x' => out += COMMENT, 'k' => out += CDATA, 'p' => out += PI, 'f' => out += FRAGMENT, 'o' => out += OBJ, c => out.push(c) }
            }
            out
        };
        let table = |t: &str| -> Vec<MethodInfo> {
            t.split_whitespace().flat_map(|e| { let (names, sig) = e.split_once(':').unwrap_or((e, "()V")); names.split(',').map(|n| nm(n, &expand(sig))).collect::<Vec<_>>() }).collect()
        };
        let mut classes: Vec<(&str, &str, Vec<MethodInfo>)> = vec![
            (NODE, OBJ, table("getNodeName,getNodeValue,getNamespaceURI,getPrefix,getLocalName,getBaseURI,getTextContent,toString:()s getNodeType:()S \
                getParentNode,getFirstChild,getLastChild,getPreviousSibling,getNextSibling:()n getChildNodes:()l getAttributes:()m getOwnerDocument:()d \
                insertBefore,replaceChild:(nn)n removeChild,appendChild:(n)n hasChildNodes,hasAttributes:()Z cloneNode:(Z)n normalize:()V \
                isSupported:(ss)Z setNodeValue,setPrefix,setTextContent:(s)V isSameNode,isEqualNode:(n)Z")),
            (LIST, OBJ, table("getLength:()I item:(I)n")),
            (MAP, OBJ, table("getLength:()I item:(I)n getNamedItem,removeNamedItem:(s)n setNamedItem,setNamedItemNS:(n)n getNamedItemNS,removeNamedItemNS:(ss)n")),
            (DOC, NODE, table("getDocumentElement:()e createElement:(s)e createElementNS:(ss)e createTextNode:(s)t createComment:(s)x createCDATASection:(s)k \
                createProcessingInstruction:(ss)p createAttribute:(s)a createAttributeNS:(ss)a createDocumentFragment:()f getElementsByTagName:(s)l getElementsByTagNameNS:(ss)l \
                getElementById:(s)e importNode:(nZ)n adoptNode:(n)n setXmlStandalone,setStrictErrorChecking:(Z)V getXmlStandalone:()Z setXmlVersion,setDocumentURI:(s)V \
                getXmlVersion,getXmlEncoding,getDocumentURI,getInputEncoding:()s getDoctype:()Lorg/w3c/dom/DocumentType; normalizeDocument:()V")),
            (ELEMENT, NODE, table("getTagName:()s getAttribute:(s)s setAttribute:(ss)V removeAttribute:(s)V getAttributeNode:(s)a setAttributeNode,removeAttributeNode,setAttributeNodeNS:(a)a \
                hasAttribute:(s)Z getAttributeNS:(ss)s setAttributeNS:(sss)V removeAttributeNS:(ss)V getAttributeNodeNS:(ss)a hasAttributeNS:(ss)Z \
                getElementsByTagName:(s)l getElementsByTagNameNS:(ss)l setIdAttribute:(sZ)V setIdAttributeNode:(aZ)V setIdAttributeNS:(ssZ)V")),
            (ATTR, NODE, table("getName,getValue:()s setValue:(s)V getSpecified,isId:()Z getOwnerElement:()e")),
            ("Lorg/w3c/dom/CharacterData;", NODE, table("getData:()s setData,appendData:(s)V getLength:()I")),
            (TEXT, "Lorg/w3c/dom/CharacterData;", table("getWholeText:()s isElementContentWhitespace:()Z")),
            (CDATA, TEXT, vec![]),
            (COMMENT, "Lorg/w3c/dom/CharacterData;", vec![]),
            (PI, NODE, table("getTarget,getData:()s setData:(s)V")),
            (FRAGMENT, NODE, vec![]),
        ];
        const IN: &str = "(Lorg/xml/sax/InputSource;)";
        let builder = "Ljavax/xml/parsers/DocumentBuilder;";
        let factory = "Ljavax/xml/parsers/DocumentBuilderFactory;";
        let flags = ["Validating", "NamespaceAware", "IgnoringElementContentWhitespace", "ExpandEntityReferences", "IgnoringComments", "Coalescing", "XIncludeAware"];
        let mut f = vec![nm("newInstance", &format!("(){factory}")), nm("newDocumentBuilder", &format!("(){builder}")), nm("setFeature", "(Ljava/lang/String;Z)V"), nm("setAttribute", "(Ljava/lang/String;Ljava/lang/Object;)V")];
        for x in flags { f.push(nm(&format!("set{x}"), "(Z)V")); f.push(nm(&format!("is{x}"), "()Z")); }
        classes.push((factory, OBJ, f));
        classes.push((builder, OBJ, {
            let mut m = table("newDocument:()d reset:()V isNamespaceAware,isValidating,isXIncludeAware:()Z parse:(s)d parse:(Ljava/io/File;)d parse:(Ljava/io/InputStream;)d");
            m.extend([nm("parse", &format!("(Ljava/io/InputStream;Ljava/lang/String;){DOC}")), nm("parse", &format!("{IN}{DOC}")), nm("setErrorHandler", "(Lorg/xml/sax/ErrorHandler;)V"), nm("setEntityResolver", "(Lorg/xml/sax/EntityResolver;)V")]);
            m
        }));
        classes.push(("Lorg/xml/sax/InputSource;", OBJ, {
            let mut m = table("<init>:()V <init>,setSystemId,setPublicId,setEncoding:(s)V getSystemId,getPublicId,getEncoding:()s");
            for n in ["<init>", "setByteStream"] { m.push(nm(n, "(Ljava/io/InputStream;)V")); }
            for n in ["<init>", "setCharacterStream"] { m.push(nm(n, "(Ljava/io/Reader;)V")); }
            m.extend([nm("getByteStream", "()Ljava/io/InputStream;"), nm("getCharacterStream", "()Ljava/io/Reader;")]);
            m
        }));
        let (tf, tr) = ("Ljavax/xml/transform/TransformerFactory;", "Ljavax/xml/transform/Transformer;");
        classes.push((tf, OBJ, vec![nm("newInstance", &format!("(){tf}")), nm("newTransformer", &format!("(){tr}")), nm("setFeature", "(Ljava/lang/String;Z)V"), nm("setAttribute", "(Ljava/lang/String;Ljava/lang/Object;)V")]));
        classes.push((tr, OBJ, vec![nm("setOutputProperty", "(Ljava/lang/String;Ljava/lang/String;)V"), nm("getOutputProperty", "(Ljava/lang/String;)Ljava/lang/String;"), nm("transform", "(Ljavax/xml/transform/Source;Ljavax/xml/transform/Result;)V"),
            nm("setParameter", "(Ljava/lang/String;Ljava/lang/Object;)V"), nm("clearParameters", "()V"), nm("reset", "()V"), nm("setErrorListener", "(Ljavax/xml/transform/ErrorListener;)V"), nm("setURIResolver", "(Ljavax/xml/transform/URIResolver;)V")]));
        for (c, sup) in [("Ljavax/xml/transform/dom/DOMSource;", "Ljavax/xml/transform/Source;"), ("Ljavax/xml/transform/dom/DOMResult;", "Ljavax/xml/transform/Result;")] {
            classes.push((c, sup, table("<init>:()V <init>,setNode:(n)V <init>:(ns)V getNode:()n")));
        }
        for (c, sup, bytes, chars, b, r) in [("Ljavax/xml/transform/stream/StreamResult;", "Ljavax/xml/transform/Result;", "Ljava/io/OutputStream;", "Ljava/io/Writer;", "OutputStream", "Writer"),
            ("Ljavax/xml/transform/stream/StreamSource;", "Ljavax/xml/transform/Source;", "Ljava/io/InputStream;", "Ljava/io/Reader;", "InputStream", "Reader")] {
            let mut m = table("<init>:()V <init>,setSystemId:(s)V <init>:(Ljava/io/File;)V getSystemId:()s");
            for (n, t) in [(b, bytes), (r, chars)] { m.extend([nm("<init>", &format!("({t})V")), nm(&format!("set{n}"), &format!("({t})V")), nm(&format!("get{n}"), &format!("(){t}"))]); }
            classes.push((c, sup, m));
        }
        classes.push(("Ljavax/xml/transform/Source;", OBJ, vec![]));
        classes.push(("Ljavax/xml/transform/Result;", OBJ, vec![]));
        let (xf, xp, xe, q) = ("Ljavax/xml/xpath/XPathFactory;", "Ljavax/xml/xpath/XPath;", "Ljavax/xml/xpath/XPathExpression;", "Ljavax/xml/namespace/QName;");
        classes.push((xf, OBJ, vec![nm("newInstance", &format!("(){xf}")), nm("newXPath", &format!("(){xp}")), nm("setFeature", "(Ljava/lang/String;Z)V")]));
        classes.push((xp, OBJ, vec![nm("compile", &format!("({S}){xe}")), nm("evaluate", &format!("({S}{OBJ}{q}){OBJ}")), nm("evaluate", &format!("({S}{OBJ}){S}")), nm("evaluate", &format!("({S}Lorg/xml/sax/InputSource;{q}){OBJ}")), nm("evaluate", &format!("({S}Lorg/xml/sax/InputSource;){S}")),
            nm("reset", "()V"), nm("setNamespaceContext", "(Ljavax/xml/namespace/NamespaceContext;)V")]));
        classes.push((xe, OBJ, vec![nm("evaluate", &format!("({OBJ}{q}){OBJ}")), nm("evaluate", &format!("({OBJ}){S}")), nm("evaluate", &format!("(Lorg/xml/sax/InputSource;{q}){OBJ}")), nm("evaluate", &format!("(Lorg/xml/sax/InputSource;){S}"))]));
        classes.push((q, OBJ, vec![nm("<init>", &format!("({S})V")), nm("<init>", &format!("({S}{S})V")), nm("<init>", &format!("({S}{S}{S})V")), nm("valueOf", &format!("({S}){q}")), nm("getLocalPart", "()Ljava/lang/String;"), nm("getNamespaceURI", "()Ljava/lang/String;"), nm("getPrefix", "()Ljava/lang/String;"), nm("toString", "()Ljava/lang/String;"), nm("equals", "(Ljava/lang/Object;)Z"), nm("hashCode", "()I")]));
        const EX: &str = "Ljava/lang/Exception;";
        for (c, sup) in [("Lorg/w3c/dom/DOMException;", "Ljava/lang/RuntimeException;"), ("Lorg/xml/sax/SAXException;", EX), ("Lorg/xml/sax/SAXParseException;", "Lorg/xml/sax/SAXException;"), ("Ljavax/xml/parsers/ParserConfigurationException;", EX),
            ("Ljavax/xml/transform/TransformerException;", EX), ("Ljavax/xml/transform/TransformerConfigurationException;", "Ljavax/xml/transform/TransformerException;"),
            ("Ljavax/xml/xpath/XPathException;", EX), ("Ljavax/xml/xpath/XPathExpressionException;", "Ljavax/xml/xpath/XPathException;"), ("Ljavax/xml/xpath/XPathFactoryConfigurationException;", "Ljavax/xml/xpath/XPathException;")] {
            self.classes.entry(c.into()).or_insert_with(|| ClassInfo { descriptor: c.into(), superclass: Some(sup.into()), static_fields: vec![], instance_fields: vec![], methods: vec![] });
        }
        for (desc, sup, methods) in classes {
            self.classes.insert(desc.into(), ClassInfo { descriptor: desc.into(), superclass: Some(sup.into()), static_fields: vec![], instance_fields: vec![], methods });
        }
        for k in ["NUMBER", "STRING", "BOOLEAN", "NODESET", "NODE"] {
            // Una sola vez: las apps las comparan por identidad.
            if self.statics.contains_key(&("Ljavax/xml/xpath/XPathConstants;".into(), k.into(), q.into())) { continue; }
            let Ok(h) = self.alloc_object(q) else { continue };
            for (f, v) in [("ns", "http://www.w3.org/1999/XSL/Transform"), ("local", k), ("prefix", "")] { let s = self.alloc_string(v); self.set_obj_field(h, q, f, S, s); }
            self.statics.insert(("Ljavax/xml/xpath/XPathConstants;".into(), k.into(), q.into()), h);
        }
    }
}

fn xpath_error(e: &str, m: &str) -> VmError {
    VmError::Throw("Ljavax/xml/xpath/XPathExpressionException;".into(), format!("{e}: {m}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vm() -> Vm { let mut vm = Vm::empty(); vm.register_dom(); vm }
    fn doc(vm: &mut Vm, s: &str) -> u32 { vm.dbuild(s, false, false, false).unwrap() }
    fn write(vm: &Vm, h: u32, indent: Option<usize>) -> String { let mut o = String::new(); vm.dwrite(h, indent, 0, &mut o); o }
    fn xpath(vm: &Vm, d: u32, e: &str) -> String {
        match vm.xeval(&xpath_parse(e).unwrap(), d, 1, 1).unwrap() { Value::Nodes(n) => n.iter().map(|h| vm.dstring(*h)).collect::<Vec<_>>().join(","), v => vm.xstr(&v) }
    }

    #[test]
    fn reads_entities_cdata_and_checks_nesting() {
        let e = read_xml("<?xml version='1.0'?><!DOCTYPE a [<!ENTITY yo \"ASTEROID\">]><a x='1 &amp; 2'>&lt;&#65;&yo;<![CDATA[<b>]]><c/></a>").ok().unwrap();
        assert_eq!(e[0], Ev::Start("a".into(), vec![("x".into(), "1 & 2".into())]));
        assert_eq!(e[1], Ev::Text("<AASTEROID".into(), false));
        assert_eq!(e[2], Ev::Text("<b>".into(), true));
        for bad in ["<a><b></a></b>", "<a>", "", "<a/><b/>", "<a x=1/>", "<a x='1' x='2'/>", "<a>&nada;</a>", "<a", "texto<a/>"] {
            assert!(read_xml(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn round_trips_and_indents() {
        let mut vm = vm();
        let s = "<a x=\"&quot;1&lt;\"><b>t &amp; u</b><!--c--><d/></a>";
        let d = doc(&mut vm, s);
        assert_eq!(write(&vm, d, None), s);
        assert_eq!(write(&vm, d, Some(2)), "<a x=\"&quot;1&lt;\">\n  <b>t &amp; u</b>\n  <!--c-->\n  <d/>\n</a>");
    }

    #[test]
    fn tree_edits_keep_parents_and_reject_cycles() {
        let mut vm = vm();
        let d = doc(&mut vm, "<a><b/><c/></a>");
        let a = vm.dkids(d)[0];
        let (b, c) = (vm.dkids(a)[0], vm.dkids(a)[1]);
        vm.dinsert(a, c, b).unwrap();
        assert_eq!(write(&vm, d, None), "<a><c/><b/></a>");
        vm.dinsert(b, c, 0).unwrap();
        assert_eq!(write(&vm, d, None), "<a><b><c/></b></a>");
        assert!(vm.dinsert(c, a, 0).is_err());
        let live = vm.dlive_list(d, None, "c").unwrap();
        vm.drefresh(live).unwrap();
        assert_eq!(vm.dkids(live).len(), 1);
        vm.ddetach(c).unwrap();
        vm.drefresh(live).unwrap();
        assert_eq!(vm.dkids(live).len(), 0);
    }

    #[test]
    fn namespaces_are_resolved() {
        let mut vm = vm();
        let d = vm.dbuild("<a xmlns='u' xmlns:p='v'><p:b p:z='1'/></a>", true, false, false).unwrap();
        let b = vm.dkids(vm.dkids(d)[0])[0];
        assert_eq!((vm.dtext(b, "ns"), vm.dtext(b, "local")), ("v".into(), "b".into()));
        assert_ne!(vm.dattr_ns(b, "v", "z"), 0);
        assert!(vm.dbuild("<q:a/>", true, false, false).is_err());
    }

    #[test]
    fn xpath_paths_predicates_and_functions() {
        let mut vm = vm();
        let d = doc(&mut vm, "<r><s i='1'><name>uno</name><v>5</v></s><s i='2'><name>dos</name><v>7</v></s><t><v>9</v></t></r>");
        for (e, want) in [
            ("/r/s/name", "uno,dos"), ("//v", "5,7,9"), ("/r/s[name='dos']/v", "7"), ("/r/s/name[text()=\"uno\"]", "uno"), ("/r/s[@i='2']/@i", "2"),
            ("/r/s[last()]/name", "dos"), ("/r/s[1]/v", "5"), ("/r/*/v", "5,7,9"), ("count(//s)", "2"), ("//v[. > 6 and . < 9]", "7"), ("//v/../name", "uno,dos"),
            ("/r/t/v | /r/s/v", "5,7,9"), ("sum(//v) div 3", "7"), ("concat('a', 'b')", "ab"), ("//s[not(@i='1')]/name", "dos"), ("//name/following-sibling::v", "5,7"),
        ] {
            assert_eq!(xpath(&vm, d, e), want, "{e}");
        }
        assert!(xpath_parse("/r[").is_err());
    }
}
