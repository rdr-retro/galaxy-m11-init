//! Lo justo de JSON para las releases y el manifiesto.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

const DEPTH: usize = 32;

impl Json {
    pub fn parse(text: &str) -> Option<Json> {
        let mut p = Parser { s: text.as_bytes(), i: 0 };
        let v = p.value(0)?;
        p.space();
        (p.i == p.s.len()).then_some(v)
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self { Json::Object(o) => o.iter().find(|(k, _)| k == key).map(|(_, v)| v), _ => None }
    }

    pub fn text(&self) -> Option<&str> { match self { Json::Text(t) => Some(t), _ => None } }

    /// Entero exacto y sin signo.
    pub fn int(&self) -> Option<u64> {
        match self { Json::Number(n) if *n >= 0.0 && n.fract() == 0.0 && *n <= 9e15 => Some(*n as u64), _ => None }
    }

    pub fn list(&self) -> &[Json] { match self { Json::List(l) => l, _ => &[] } }
}

struct Parser<'a> { s: &'a [u8], i: usize }

impl Parser<'_> {
    fn space(&mut self) { while self.s.get(self.i).is_some_and(|c| b" \t\r\n".contains(c)) { self.i += 1; } }

    fn eat(&mut self, c: u8) -> Option<()> {
        self.space();
        (self.s.get(self.i) == Some(&c)).then(|| self.i += 1)
    }

    fn word(&mut self, w: &str, v: Json) -> Option<Json> {
        self.s[self.i..].starts_with(w.as_bytes()).then(|| { self.i += w.len(); v })
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > DEPTH { return None; }
        self.space();
        match *self.s.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut out: Vec<(String, Json)> = Vec::new();
                if self.eat(b'}').is_some() { return Some(Json::Object(out)); }
                loop {
                    self.space();
                    let key = self.string()?;
                    self.eat(b':')?;
                    // Una clave repetida se podría leer de dos maneras.
                    if out.iter().any(|(k, _)| *k == key) { return None; }
                    out.push((key, self.value(depth + 1)?));
                    if self.eat(b',').is_none() { break; }
                }
                self.eat(b'}').map(|_| Json::Object(out))
            }
            b'[' => {
                self.i += 1;
                let mut out = Vec::new();
                if self.eat(b']').is_some() { return Some(Json::List(out)); }
                loop {
                    out.push(self.value(depth + 1)?);
                    if self.eat(b',').is_none() { break; }
                }
                self.eat(b']').map(|_| Json::List(out))
            }
            b'"' => self.string().map(Json::Text),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'n' => self.word("null", Json::Null),
            _ => {
                let from = self.i;
                while self.s.get(self.i).is_some_and(|c| b"+-.eE0123456789".contains(c)) { self.i += 1; }
                std::str::from_utf8(&self.s[from..self.i]).ok()?.parse().ok().map(Json::Number)
            }
        }
    }

    fn hex(&mut self) -> Option<u32> {
        let v = u32::from_str_radix(std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?, 16).ok();
        self.i += 4;
        v
    }

    fn string(&mut self) -> Option<String> {
        if self.s.get(self.i) != Some(&b'"') { return None; }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'n' => '\n', b't' => '\t', b'r' => '\r', b'b' => '\u{8}', b'f' => '\u{c}',
                        b'"' | b'\\' | b'/' => e as char,
                        b'u' => {
                            let mut v = self.hex()?;
                            if (0xd800..0xdc00).contains(&v) && self.s.get(self.i..self.i + 2) == Some(b"\\u") {
                                self.i += 2;
                                v = 0x10000 + ((v - 0xd800) << 10) + self.hex()?.checked_sub(0xdc00)?;
                            }
                            char::from_u32(v).unwrap_or('\u{fffd}')
                        }
                        _ => return None,
                    };
                    out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                }
                _ => out.push(c),
            }
        }
    }
}

pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
