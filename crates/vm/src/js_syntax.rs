//! Syntax tree for classic scripts. Never execute while parsing an expression.
use std::rc::Rc;
type Parse<T> = Result<T, usize>;
pub(super) type Tree = Rc<Node>;
#[derive(Debug)]
pub(super) enum Node {
    Empty,
    Block(Vec<Tree>),
    Name(String),
    Text(String),
    Pattern(String),
    Num(f64),
    Object(Vec<(String, Tree)>),
    Array(Vec<Tree>),
    Fn(
        String,
        Vec<String>,
        Tree,
        bool,
        Rc<str>,
        std::ops::Range<usize>,
    ),
    Get(Tree, Tree),
    Call(Tree, Vec<Tree>),
    Unary(String, Tree),
    Binary(String, Tree, Tree),
    Cond(Tree, Tree, Tree),
    Decl(String, Vec<(String, Tree)>),
    Return(Tree),
    Throw(Tree),
    Loop(Tree, Tree, Tree, Tree),
    Do(Tree, Tree),
    Label(String, Tree),
    Break(String),
    Continue,
    ForIn(String, Tree, Tree),
    ForOf(Vec<(String, String)>, Tree, Tree),
    Spread(Tree),
    Switch(Tree, Vec<(Option<Tree>, Vec<Tree>)>),
    Try(Tree, String, Tree, Tree),
}
use Node::*;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Id,
    String,
    Number,
    Punct,
    Regex,
    Template,
    End,
}
struct Token {
    kind: Kind,
    text: String,
    offset: usize,
    newline: bool,
}

/// Decodifica un escape de template literal; devuelve el carácter y
/// cuántos caracteres de entrada consumió tras la barra.
fn template_escape(chars: &[char]) -> (char, usize) {
    match chars.first() {
        Some('n') => ('\n', 1),
        Some('t') => ('\t', 1),
        Some('r') => ('\r', 1),
        Some('b') => ('\u{8}', 1),
        Some('f') => ('\u{c}', 1),
        Some('v') => ('\u{b}', 1),
        Some('0') => ('\0', 1),
        Some(x @ ('x' | 'u')) => {
            if *x == 'u' && chars.get(1) == Some(&'{') {
                let mut code = 0u32;
                let mut used = 2;
                while let Some(d) = chars.get(used).and_then(|c| c.to_digit(16)) {
                    code = code.saturating_mul(16).saturating_add(d);
                    used += 1;
                }
                if chars.get(used) == Some(&'}') {
                    if let Some(c) = char::from_u32(code) {
                        return (c, used + 1);
                    }
                }
                return ('u', 1);
            }
            let digits = if *x == 'x' { 2 } else { 4 };
            let mut code = 0u32;
            for k in 0..digits {
                match chars.get(1 + k).and_then(|c| c.to_digit(16)) {
                    Some(d) => code = code * 16 + d,
                    None => return (*x, 1),
                }
            }
            (char::from_u32(code).unwrap_or(*x), 1 + digits)
        }
        Some(c) => (*c, 1),
        None => ('\\', 0),
    }
}

fn quoted(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, delimiter: char) -> Option<String> {
    let mut result = Vec::new();
    while let Some(mut c) = chars.next() {
        if c == delimiter {
            return Some(String::from_utf16_lossy(&result));
        }
        if c == '\n' || c == '\r' {
            return None;
        }
        if c == '\\' {
            c = match chars.next()? {
                '\n' => continue,
                '\r' => {
                    chars.next_if_eq(&'\n');
                    continue;
                }
                't' => '\t',
                'n' => '\n',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'r' => '\r',
                'v' => '\u{b}',
                '0' => '\0',
                x @ ('x' | 'u') => {
                    let mut code = 0;
                    for _ in 0..if x == 'x' { 2 } else { 4 } {
                        code = code * 16 + chars.next()?.to_digit(16)?;
                    }
                    result.push(code as u16);
                    continue;
                }
                x => x,
            }
        }
        result.extend_from_slice(c.encode_utf16(&mut [0; 2]));
    }
    None
}

fn tokenize(source: &str) -> Parse<Vec<Token>> {
    let mut s = source;
    let mut out = vec![];
    let mut newline = false;
    loop {
        let before = s;
        s = s.trim_start();
        newline |= before[..before.len() - s.len()].contains(['\r', '\n']);
        let offset = source.len() - s.len();
        if out.len() >= 2_000_000 {
            return Err(offset);
        }
        let Some(c) = s.chars().next() else {
            out.push(Token {
                kind: Kind::End,
                text: String::new(),
                offset,
                newline,
            });
            return Ok(out);
        };
        if s.starts_with("//") {
            s = s.find(['\r', '\n']).map_or("", |i| &s[i..]);
            newline = true;
            continue;
        }
        if let Some(t) = s.strip_prefix("/*") {
            let (comment, tail) = t.split_once("*/").ok_or(offset)?;
            newline |= comment.contains(['\r', '\n']);
            s = tail;
            continue;
        }
        let regex_context = out.last().is_none_or(|t| match t.kind {
            Kind::Punct => !matches!(t.text.as_str(), ")" | "]" | "}" | "++" | "--"),
            Kind::Id => matches!(
                t.text.as_str(),
                "return" | "throw" | "case" | "typeof" | "void"
            ),
            _ => false,
        });
        let (kind, n) = if c == '/' && regex_context {
            let mut in_set = false;
            let mut escaped = false;
            let mut end = None;
            for (i, ch) in s.char_indices().skip(1) {
                if matches!(ch, '\r' | '\n') {
                    return Err(offset);
                }
                if escaped {
                    escaped = false;
                    continue;
                }
                match ch {
                    '\\' => escaped = true,
                    '[' => in_set = true,
                    ']' => in_set = false,
                    '/' if !in_set => {
                        end = Some(i + 1);
                        break;
                    }
                    _ => {}
                }
            }
            let n = end.ok_or(offset)?;
            (
                Kind::Regex,
                n + s[n..].bytes().take_while(u8::is_ascii_alphabetic).count(),
            )
        } else if c == '\'' || c == '"' {
            let mut chars = s[1..].chars().peekable();
            let text = quoted(&mut chars, c).ok_or(offset)?;
            // Scan the source length separately from the decoded UTF-16 value.
            let mut escape = false;
            let end = s[1..]
                .char_indices()
                .find(|&(_, ch)| {
                    if escape {
                        escape = false;
                        return false;
                    }
                    if ch == '\\' {
                        escape = true;
                    }
                    ch == c
                })
                .ok_or(offset)?
                .0
                + 2;
            out.push(Token {
                kind: Kind::String,
                text,
                offset,
                newline,
            });
            newline = false;
            s = &s[end..];
            continue;
        } else if c == '`' {
            // Template literal: raw inner text; ${...} se parsea luego.
            let mut depth = 0usize;
            let mut escaped = false;
            let mut end = None;
            let b = s.as_bytes();
            let mut i = 1;
            while i < b.len() {
                let ch = b[i] as char;
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if depth == 0 && ch == '`' {
                    end = Some(i);
                    break;
                } else if ch == '$' && b.get(i + 1) == Some(&b'{') {
                    depth += 1;
                    i += 1;
                } else if depth > 0 && ch == '{' {
                    depth += 1;
                } else if depth > 0 && ch == '}' {
                    depth -= 1;
                }
                i += 1;
            }
            let end = end.ok_or(offset)?;
            out.push(Token {
                kind: Kind::Template,
                text: s[1..end].into(),
                offset,
                newline,
            });
            newline = false;
            s = &s[end + 1..];
            continue;
        } else if c.is_alphabetic() || c == '_' || c == '$' || s.starts_with("\\u") {
            // Identifiers may contain Unicode escapes anywhere, e.g.
            // `h.id.\u0275prov` in minified bundles; decode them so the
            // escaped and literal spellings name the same property.
            let mut text = String::new();
            let mut rest = s;
            loop {
                if let Some(after) = rest.strip_prefix("\\u") {
                    let (digits, tail) = if let Some(braced) = after.strip_prefix('{') {
                        let end = braced.find('}').ok_or(offset)?;
                        (&braced[..end], &braced[end + 1..])
                    } else {
                        if after.len() < 4 || !after[..4].bytes().all(|b| b.is_ascii_hexdigit()) {
                            return Err(offset);
                        }
                        (&after[..4], &after[4..])
                    };
                    let code = u32::from_str_radix(digits, 16).map_err(|_| offset)?;
                    let ch = char::from_u32(code).ok_or(offset)?;
                    if !(ch.is_alphanumeric() || ch == '_' || ch == '$') {
                        return Err(offset);
                    }
                    text.push(ch);
                    rest = tail;
                } else if let Some(ch) = rest.chars().next() {
                    if ch.is_alphanumeric() || ch == '_' || ch == '$' {
                        text.push(ch);
                        rest = &rest[ch.len_utf8()..];
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            if text.is_empty()
                || text.chars().next().is_some_and(|ch| ch.is_ascii_digit())
            {
                return Err(offset);
            }
            out.push(Token {
                kind: Kind::Id,
                text,
                offset,
                newline,
            });
            newline = false;
            s = rest;
            continue;
        } else if c.is_ascii_digit()
            || c == '.' && s.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
        {
            let mut n = 0;
            let b = s.as_bytes();
            if s.starts_with("0x") || s.starts_with("0X") {
                n = 2;
                while b.get(n).is_some_and(u8::is_ascii_hexdigit) {
                    n += 1;
                }
            } else {
                while b.get(n).is_some_and(u8::is_ascii_digit) {
                    n += 1;
                }
                if b.get(n) == Some(&b'.') {
                    n += 1;
                    while b.get(n).is_some_and(u8::is_ascii_digit) {
                        n += 1;
                    }
                }
                if matches!(b.get(n), Some(b'e' | b'E')) {
                    n += 1;
                    if matches!(b.get(n), Some(b'+' | b'-')) {
                        n += 1;
                    }
                    while b.get(n).is_some_and(u8::is_ascii_digit) {
                        n += 1;
                    }
                }
            }
            (Kind::Number, n)
        } else {
            let op = [
                ">>>=", "===", "!==", ">>>", "<<=", ">>=", "**=", "||=", "&&=", "??=", "=>", "&&",
                "||", "??", "?.", "...", "==",
                "!=", "<=", ">=", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<",
                ">>", "**",
            ]
            .into_iter()
            .find(|x| {
                s.starts_with(x)
                    // a ? .5 : .6 is a ternary, not optional chaining.
                    && !(*x == "?." && s.as_bytes().get(2).is_some_and(u8::is_ascii_digit))
            });
            (Kind::Punct, op.map_or(c.len_utf8(), str::len))
        };
        out.push(Token {
            kind,
            text: s[..n].into(),
            offset,
            newline,
        });
        newline = false;
        s = &s[n..];
    }
}

struct Parser {
    source: Rc<str>,
    tokens: Vec<Token>,
    i: usize,
    depth: usize,
    temp: usize,
}
pub(super) fn parse(s: &str) -> Parse<Tree> {
    let mut p = Parser {
        source: Rc::from(s),
        tokens: tokenize(s)?,
        i: 0,
        depth: 0,
        temp: 0,
    };
    let mut body = vec![];
    while p.t().kind != Kind::End {
        body.push(p.statement()?);
    }
    Ok(Rc::new(Block(body)))
}

impl Parser {
    fn t(&self) -> &Token {
        &self.tokens[self.i]
    }
    fn op(&self) -> &str {
        if matches!(self.t().kind, Kind::Id | Kind::Punct) {
            &self.t().text
        } else {
            ""
        }
    }
    fn eat(&mut self, op: &str) -> bool {
        if self.op() == op {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn need(&mut self, op: &str) -> Parse<()> {
        if self.eat(op) {
            Ok(())
        } else {
            Err(self.t().offset)
        }
    }
    fn id(&mut self) -> Parse<String> {
        if self.t().kind != Kind::Id {
            return Err(self.t().offset);
        }
        self.i += 1;
        Ok(self.tokens[self.i - 1].text.clone())
    }
    fn end(&mut self) -> Parse<()> {
        if self.eat(";") || self.t().newline || self.op() == "}" || self.t().kind == Kind::End {
            Ok(())
        } else {
            Err(self.t().offset)
        }
    }
    fn enter(&mut self) -> Parse<()> {
        if self.depth >= 512 {
            return Err(self.t().offset);
        }
        self.depth += 1;
        Ok(())
    }
    fn statement(&mut self) -> Parse<Tree> {
        self.enter()?;
        let node = self.stmt()?;
        self.depth -= 1;
        Ok(node)
    }
    fn block(&mut self) -> Parse<Tree> {
        if self.op() != "{" {
            return Err(self.t().offset);
        }
        self.statement()
    }
    fn destructure(
        &mut self,
        entries: &mut Vec<(String, Tree)>,
        value: Tree,
    ) -> Parse<()> {
        // Pattern: [a,,b=def,...rest] / {x, y:z, [k]:v, nested:{w}, ...rest}
        let array = self.eat("[");
        if !array {
            self.need("{")?;
        }
        self.temp += 1;
        let temp = format!("__destruct{}", self.temp);
        entries.push((temp.clone(), value));
        let mut index = 0usize;
        loop {
            if self.eat(if array { "]" } else { "}" }) {
                break;
            }
            if array && self.eat(",") {
                index += 1;
                continue;
            }
            if self.eat("...") {
                if array {
                    let name = self.id()?;
                    let part = Rc::new(Call(
                        Rc::new(Get(
                            Rc::new(Get(
                                Rc::new(Name("Array".into())),
                                Rc::new(Text("prototype".into())),
                            )),
                            Rc::new(Text("slice".into())),
                        )),
                        vec![
                            Rc::new(Name(temp.clone())),
                            Rc::new(Num(index as f64)),
                        ],
                    ));
                    entries.push((name, part));
                } else {
                    // Object rest: copy own keys (approximation via assign).
                    let name = self.id()?;
                    let part = Rc::new(Call(
                        Rc::new(Get(
                            Rc::new(Name("Object".into())),
                            Rc::new(Text("assign".into())),
                        )),
                        vec![
                            Rc::new(Object(vec![])),
                            Rc::new(Name(temp.clone())),
                        ],
                    ));
                    entries.push((name, part));
                }
            } else {
                let key: Tree = if array {
                    let k = Rc::new(Num(index as f64));
                    index += 1;
                    k
                } else if self.eat("[") {
                    let k = self.expr(1)?;
                    self.need("]")?;
                    self.need(":")?;
                    k
                } else if self.t().kind == Kind::String {
                    let k = self.t().text.clone();
                    self.i += 1;
                    self.need(":")?;
                    Rc::new(Text(k))
                } else {
                    let name = self.id()?;
                    if self.eat(":") {
                        Rc::new(Text(name))
                    } else {
                        // {x} or {x = default}
                        let part = Rc::new(Get(
                            Rc::new(Name(temp.clone())),
                            Rc::new(Text(name.clone())),
                        ));
                        let part = if self.eat("=") {
                            let fallback = self.expr(2)?;
                            Rc::new(Cond(
                                Rc::new(Binary(
                                    "===".into(),
                                    part.clone(),
                                    Rc::new(Name("undefined".into())),
                                )),
                                fallback,
                                part,
                            ))
                        } else {
                            part
                        };
                        entries.push((name, part));
                        if self.eat("}") {
                            break;
                        }
                        self.need(",")?;
                        continue;
                    }
                };
                let part = Rc::new(Get(Rc::new(Name(temp.clone())), key));
                if matches!(self.op(), "[" | "{") {
                    self.destructure(entries, part)?;
                } else {
                    let name = self.id()?;
                    let part = if self.eat("=") {
                        let fallback = self.expr(2)?;
                        Rc::new(Cond(
                            Rc::new(Binary(
                                "===".into(),
                                part.clone(),
                                Rc::new(Name("undefined".into())),
                            )),
                            fallback,
                            part,
                        ))
                    } else {
                        part
                    };
                    entries.push((name, part));
                }
            }
            if self.eat(if array { "]" } else { "}" }) {
                break;
            }
            self.need(",")?;
        }
        Ok(())
    }
    fn declarations(&mut self) -> Parse<Node> {
        let kind = self.id()?;
        let mut entries = vec![];
        loop {
            if matches!(self.op(), "[" | "{") {
                // Parse the pattern first into a placeholder, then bind the
                // initializer: destructure needs the value tree, so collect
                // pattern entries with a sentinel and rewrite after "=".
                let save = self.i;
                let mut probe = vec![];
                self.destructure(&mut probe, Rc::new(Name("__pattern_value".into())))?;
                self.need("=")?;
                let value = self.expr(2)?;
                let _ = save;
                // First probe entry is the temp bound to the sentinel.
                let mut first = true;
                for (name, tree) in probe {
                    if first {
                        entries.push((name, value.clone()));
                        first = false;
                    } else {
                        entries.push((name, tree));
                    }
                }
            } else {
                let k = self.id()?;
                let value = if self.eat("=") {
                    self.expr(2)?
                } else if kind == "const" {
                    return Err(self.t().offset);
                } else {
                    Rc::new(Empty)
                };
                entries.push((k, value));
            }
            if !self.eat(",") {
                break;
            }
        }
        Ok(Decl(kind, entries))
    }
    fn stmt(&mut self) -> Parse<Tree> {
        if self.t().kind == Kind::Id
            && self.tokens[self.i + 1].text == ":"
            && self.tokens[self.i + 1].kind == Kind::Punct
        {
            let label = self.id()?;
            self.need(":")?;
            return Ok(Rc::new(Label(label, self.statement()?)));
        }
        if self.eat("switch") {
            self.need("(")?;
            let value = self.expr(1)?;
            self.need(")")?;
            self.need("{")?;
            let mut cases = Vec::new();
            while !self.eat("}") {
                let key = if self.eat("default") {
                    None
                } else {
                    self.need("case")?;
                    Some(self.expr(1)?)
                };
                self.need(":")?;
                let mut statements = vec![];
                while !matches!(self.op(), "case" | "default" | "}") {
                    statements.push(self.statement()?);
                }
                cases.push((key, statements));
            }
            return Ok(Rc::new(Switch(value, cases)));
        }
        if self.eat(";") {
            return Ok(Rc::new(Empty));
        }
        if self.eat("{") {
            let mut body = vec![];
            while !self.eat("}") {
                body.push(self.statement()?);
            }
            return Ok(Rc::new(Block(body)));
        }
        if self.op() == "async" && self.tokens[self.i + 1].text == "function" {
            self.i += 1;
        }
        if self.eat("function") {
            let name = self.id()?;
            let fun = self.function(name.clone(), self.tokens[self.i - 2].offset)?;
            return Ok(Rc::new(Decl("function".into(), vec![(name, fun)])));
        }
        if self.op() == "class" && self.tokens[self.i + 1].kind == Kind::Id {
            let start = self.t().offset;
            let name = self.tokens[self.i + 1].text.clone();
            self.i += 1; // consume "class"; class_expr lee el nombre
            let class = self.class_expr(start)?;
            return Ok(Rc::new(Decl("let".into(), vec![(name, class)])));
        }
        if self.eat("if") {
            self.need("(")?;
            let cond = self.expr(1)?;
            self.need(")")?;
            let yes = self.statement()?;
            let no = if self.eat("else") {
                self.statement()?
            } else {
                Rc::new(Empty)
            };
            return Ok(Rc::new(Cond(cond, yes, no)));
        }
        if self.eat("try") {
            let body = self.block()?;
            let (name, catch) = if self.eat("catch") {
                let k = if self.eat("(") {
                    let k = self.id()?;
                    self.need(")")?;
                    k
                } else {
                    // catch sin binding: catch { ... }
                    "__catch".to_string()
                };
                (k, self.block()?)
            } else {
                (String::new(), Rc::new(Empty))
            };
            let finally = if self.eat("finally") {
                self.block()?
            } else if name.is_empty() {
                return Err(self.t().offset);
            } else {
                Rc::new(Empty)
            };
            return Ok(Rc::new(Try(body, name, catch, finally)));
        }
        if self.eat("do") {
            let body = self.statement()?;
            self.need("while")?;
            self.need("(")?;
            let cond = self.expr(1)?;
            self.need(")")?;
            self.eat(";");
            return Ok(Rc::new(Do(body, cond)));
        }
        let for_loop = self.eat("for");
        if for_loop || self.eat("while") {
            self.need("(")?;
            if for_loop {
                let save = self.i;
                if matches!(self.op(), "var" | "let" | "const") {
                    self.i += 1
                }
                let mut pattern_entries: Vec<(String, Tree)> = vec![];
                let names = if matches!(self.op(), "[" | "{") {
                    self.temp += 1;
                    let temp = format!("__forof{}", self.temp);
                    match self.destructure(
                        &mut pattern_entries,
                        Rc::new(Name(temp.clone())),
                    ) {
                        Ok(()) => Some(vec![(String::new(), temp)]),
                        Err(_) => None,
                    }
                } else if let Ok(name) = self.id() {
                    Some(vec![(String::new(), name)])
                } else {
                    None
                };
                if let Some(names) = names {
                    if self.eat("in") && names.len() == 1 {
                        let object = self.expr(1)?;
                        self.need(")")?;
                        return Ok(Rc::new(ForIn(
                            names.into_iter().next().unwrap().1,
                            object,
                            self.statement()?,
                        )));
                    }
                    if self.eat("of") {
                        let object = self.expr(1)?;
                        self.need(")")?;
                        let body = self.statement()?;
                        let body = if pattern_entries.is_empty() {
                            body
                        } else {
                            Rc::new(Block(vec![
                                Rc::new(Decl("let".into(), pattern_entries)),
                                body,
                            ]))
                        };
                        return Ok(Rc::new(ForOf(names, object, body)));
                    }
                }
                self.i = save;
            }
            let init = if !for_loop || self.op() == ";" {
                Rc::new(Empty)
            } else if matches!(self.op(), "var" | "let" | "const") {
                Rc::new(self.declarations()?)
            } else {
                self.expr(1)?
            };
            if for_loop {
                self.need(";")?;
            }
            let cond = if for_loop && self.op() == ";" {
                Rc::new(Num(1.))
            } else {
                self.expr(1)?
            };
            if for_loop {
                self.need(";")?;
            }
            let next = if !for_loop || self.op() == ")" {
                Rc::new(Empty)
            } else {
                self.expr(1)?
            };
            self.need(")")?;
            return Ok(Rc::new(Loop(init, cond, next, self.statement()?)));
        }
        let st = if matches!(self.op(), "const" | "var" | "let") {
            self.declarations()?
        } else if self.eat("return") {
            Return(
                if self.t().newline || matches!(self.op(), ";" | "}") || self.t().kind == Kind::End
                {
                    Rc::new(Empty)
                } else {
                    self.expr(1)?
                },
            )
        } else if self.eat("throw") {
            Throw(self.expr(1)?)
        } else if self.eat("break") {
            Break(if self.t().kind == Kind::Id && !self.t().newline {
                self.id()?
            } else {
                String::new()
            })
        } else if self.eat("continue") {
            Continue
        } else {
            let expr = self.expr(1)?;
            self.end()?;
            return Ok(expr);
        };
        self.end()?;
        Ok(Rc::new(st))
    }
    fn params(&mut self) -> Parse<(Vec<String>, Vec<Tree>)> {
        // Parámetros con valor por defecto: se desazucaran a
        // `if (p === undefined) p = expr;` al principio del cuerpo.
        let mut args = vec![];
        let mut defaults = vec![];
        if !self.eat(")") {
            loop {
                if self.eat("...") {
                    let name = self.id()?;
                    let index = args.len();
                    defaults.push(Rc::new(Binary(
                        "=".into(),
                        Rc::new(Name(name.clone())),
                        Rc::new(Call(
                            Rc::new(Get(
                                Rc::new(Get(
                                    Rc::new(Name("Array".into())),
                                    Rc::new(Text("prototype".into())),
                                )),
                                Rc::new(Text("slice".into())),
                            )),
                            vec![
                                Rc::new(Name("arguments".into())),
                                Rc::new(Num(index as f64)),
                            ],
                        )),
                    )));
                    args.push(name);
                    self.need(")")?;
                    break;
                }
                if matches!(self.op(), "[" | "{") {
                    self.temp += 1;
                    let temp = format!("__param{}", self.temp);
                    let mut entries = vec![];
                    self.destructure(&mut entries, Rc::new(Name(temp.clone())))?;
                    defaults.push(Rc::new(Decl("let".into(), entries)));
                    if self.eat("=") {
                        let _ = self.expr(2)?;
                    }
                    args.push(temp);
                    if self.eat(")") {
                        break;
                    }
                    self.need(",")?;
                    continue;
                }
                let name = self.id()?;
                if self.eat("=") {
                    let value = self.expr(2)?;
                    defaults.push(Rc::new(Cond(
                        Rc::new(Binary(
                            "===".into(),
                            Rc::new(Name(name.clone())),
                            Rc::new(Name("undefined".into())),
                        )),
                        Rc::new(Binary("=".into(), Rc::new(Name(name.clone())), value)),
                        Rc::new(Empty),
                    )));
                }
                args.push(name);
                if self.eat(")") {
                    break;
                }
                self.need(",")?;
            }
        }
        Ok((args, defaults))
    }
    fn with_defaults(&self, defaults: Vec<Tree>, body: Tree) -> Tree {
        if defaults.is_empty() {
            return body;
        }
        let mut all = defaults;
        match body.as_ref() {
            Block(stmts) => all.extend(stmts.iter().cloned()),
            _ => all.push(body),
        }
        Rc::new(Block(all))
    }
    fn function(&mut self, name: String, start: usize) -> Parse<Tree> {
        self.need("(")?;
        let (params, defaults) = self.params()?;
        let raw_body = self.block()?;
        let body = self.with_defaults(defaults, raw_body);
        Ok(Rc::new(Fn(
            name,
            params,
            body,
            false,
            self.source.clone(),
            start..self.tokens[self.i - 1].offset + 1,
        )))
    }
    fn arrow(&mut self, params: (Vec<String>, Vec<Tree>), start: usize) -> Parse<Tree> {
        let (params, defaults) = params;
        let body = if self.op() == "{" {
            self.block()?
        } else {
            Rc::new(Return(self.expr(2)?))
        };
        let body = self.with_defaults(defaults, body);
        Ok(Rc::new(Fn(
            String::new(),
            params,
            body,
            true,
            self.source.clone(),
            start..self.t().offset,
        )))
    }
    fn template(&mut self, raw: &str, offset: usize) -> Parse<Tree> {
        // `a${expr}b` -> "a" + (expr) + "b"
        let mut parts: Vec<Tree> = vec![];
        let mut text = String::new();
        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '\\' if i + 1 < chars.len() => {
                    // Escapes completos: la aguja de Speedometer
                    // escribe `\u00B1 ${...}` y debe salir «±».
                    let (c, used) = template_escape(&chars[i + 1..]);
                    text.push(c);
                    i += 1 + used;
                }
                '$' if chars.get(i + 1) == Some(&'{') => {
                    if !text.is_empty() {
                        parts.push(Rc::new(Text(std::mem::take(&mut text))));
                    }
                    let mut depth = 1usize;
                    let mut j = i + 2;
                    while j < chars.len() && depth > 0 {
                        match chars[j] {
                            '{' => depth += 1,
                            '}' => depth -= 1,
                            _ => {}
                        }
                        j += 1;
                    }
                    if depth > 0 {
                        return Err(offset);
                    }
                    let src: String = chars[i + 2..j - 1].iter().collect();
                    let mut sub = Parser {
                        source: Rc::from(src.as_str()),
                        tokens: tokenize(&src)?,
                        i: 0,
                        depth: self.depth,
                        temp: 0,
                    };
                    parts.push(sub.expr(1)?);
                    i = j;
                }
                c => {
                    text.push(c);
                    i += 1;
                }
            }
        }
        if !text.is_empty() || parts.is_empty() {
            parts.push(Rc::new(Text(text)));
        }
        Ok(parts
            .into_iter()
            .reduce(|a, b| Rc::new(Binary("+".into(), a, b)))
            .unwrap())
    }
    fn tagged_template(&mut self, raw: &str, tag: Tree, offset: usize) -> Parse<Tree> {
        // tag`a${x}b` -> tag(["a","b"], x)
        let mut strings: Vec<Tree> = vec![];
        let mut values: Vec<Tree> = vec![];
        let mut text = String::new();
        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '\\' if i + 1 < chars.len() => {
                    // Escapes completos: la aguja de Speedometer
                    // escribe `\u00B1 ${...}` y debe salir «±».
                    let (c, used) = template_escape(&chars[i + 1..]);
                    text.push(c);
                    i += 1 + used;
                }
                '$' if chars.get(i + 1) == Some(&'{') => {
                    strings.push(Rc::new(Text(std::mem::take(&mut text))));
                    let mut depth = 1usize;
                    let mut j = i + 2;
                    while j < chars.len() && depth > 0 {
                        match chars[j] {
                            '{' => depth += 1,
                            '}' => depth -= 1,
                            _ => {}
                        }
                        j += 1;
                    }
                    if depth > 0 {
                        return Err(offset);
                    }
                    let src: String = chars[i + 2..j - 1].iter().collect();
                    let mut sub = Parser {
                        source: Rc::from(src.as_str()),
                        tokens: tokenize(&src)?,
                        i: 0,
                        depth: self.depth,
                        temp: 0,
                    };
                    values.push(sub.expr(1)?);
                    i = j;
                }
                c => {
                    text.push(c);
                    i += 1;
                }
            }
        }
        strings.push(Rc::new(Text(text)));
        let mut args = vec![Rc::new(Array(strings))];
        args.extend(values);
        Ok(Rc::new(Call(tag, args)))
    }
// Rewrite super(...) / super.method(...) inside a derived class to calls
// on the base constructor / its prototype, bound to `this`. Nested
// non-arrow functions (including nested classes, already desugared) keep
// their own super binding.
fn rewrite_super(tree: &Tree, base: &Tree, is_static: bool) -> Tree {
    let this = || Rc::new(Name("this".into()));
    let super_target = || {
        if is_static {
            base.clone()
        } else {
            Rc::new(Get(base.clone(), Rc::new(Text("prototype".into()))))
        }
    };
    match tree.as_ref() {
        Call(callee, args) => {
            let mut rewritten_args: Vec<Tree> =
                args.iter().map(|arg| Self::rewrite_super(arg, base, is_static)).collect();
            match callee.as_ref() {
                Name(name) if name == "__super" => {
                    let mut call_args = vec![this()];
                    call_args.append(&mut rewritten_args);
                    Rc::new(Call(
                        Rc::new(Get(base.clone(), Rc::new(Text("call".into())))),
                        call_args,
                    ))
                }
                Get(object, key)
                    if matches!(object.as_ref(), Name(name) if name == "__super") =>
                {
                    let mut call_args = vec![this()];
                    call_args.append(&mut rewritten_args);
                    Rc::new(Call(
                        Rc::new(Get(
                            Rc::new(Get(super_target(), key.clone())),
                            Rc::new(Text("call".into())),
                        )),
                        call_args,
                    ))
                }
                _ => Rc::new(Call(
                    Self::rewrite_super(callee, base, is_static),
                    rewritten_args,
                )),
            }
        }
        Get(object, key)
            if matches!(object.as_ref(), Name(name) if name == "__super") =>
        {
            Rc::new(Get(super_target(), key.clone()))
        }
        Name(name) if name == "__super" => base.clone(),
        Fn(name, params, body, arrow, source, range) => {
            if *arrow {
                Rc::new(Fn(
                    name.clone(),
                    params.clone(),
                    Self::rewrite_super(body, base, is_static),
                    *arrow,
                    source.clone(),
                    range.clone(),
                ))
            } else {
                tree.clone()
            }
        }
        Block(items) => Rc::new(Block(
            items
                .iter()
                .map(|item| Self::rewrite_super(item, base, is_static))
                .collect(),
        )),
        Object(items) => Rc::new(Object(
            items
                .iter()
                .map(|(key, value)| {
                    (key.clone(), Self::rewrite_super(value, base, is_static))
                })
                .collect(),
        )),
        Array(items) => Rc::new(Array(
            items
                .iter()
                .map(|item| Self::rewrite_super(item, base, is_static))
                .collect(),
        )),
        Get(object, key) => Rc::new(Get(
            Self::rewrite_super(object, base, is_static),
            Self::rewrite_super(key, base, is_static),
        )),
        Unary(op, value) => Rc::new(Unary(
            op.clone(),
            Self::rewrite_super(value, base, is_static),
        )),
        Binary(op, left, right) => Rc::new(Binary(
            op.clone(),
            Self::rewrite_super(left, base, is_static),
            Self::rewrite_super(right, base, is_static),
        )),
        Cond(condition, yes, no) => Rc::new(Cond(
            Self::rewrite_super(condition, base, is_static),
            Self::rewrite_super(yes, base, is_static),
            Self::rewrite_super(no, base, is_static),
        )),
        Decl(kind, entries) => Rc::new(Decl(
            kind.clone(),
            entries
                .iter()
                .map(|(key, value)| {
                    (key.clone(), Self::rewrite_super(value, base, is_static))
                })
                .collect(),
        )),
        Return(value) => {
            Rc::new(Return(Self::rewrite_super(value, base, is_static)))
        }
        Throw(value) => Rc::new(Throw(Self::rewrite_super(value, base, is_static))),
        Loop(init, condition, next, body) => Rc::new(Loop(
            Self::rewrite_super(init, base, is_static),
            Self::rewrite_super(condition, base, is_static),
            Self::rewrite_super(next, base, is_static),
            Self::rewrite_super(body, base, is_static),
        )),
        Do(body, condition) => Rc::new(Do(
            Self::rewrite_super(body, base, is_static),
            Self::rewrite_super(condition, base, is_static),
        )),
        Label(label, body) => Rc::new(Label(
            label.clone(),
            Self::rewrite_super(body, base, is_static),
        )),
        ForIn(key, value, body) => Rc::new(ForIn(
            key.clone(),
            Self::rewrite_super(value, base, is_static),
            Self::rewrite_super(body, base, is_static),
        )),
        ForOf(names, value, body) => Rc::new(ForOf(
            names.clone(),
            Self::rewrite_super(value, base, is_static),
            Self::rewrite_super(body, base, is_static),
        )),
        Spread(value) => {
            Rc::new(Spread(Self::rewrite_super(value, base, is_static)))
        }
        Switch(value, cases) => Rc::new(Switch(
            Self::rewrite_super(value, base, is_static),
            cases
                .iter()
                .map(|(key, body)| {
                    (
                        key.as_ref()
                            .map(|key| Self::rewrite_super(key, base, is_static)),
                        body.iter()
                            .map(|item| Self::rewrite_super(item, base, is_static))
                            .collect(),
                    )
                })
                .collect(),
        )),
        Try(body, name, catch, finally) => Rc::new(Try(
            Self::rewrite_super(body, base, is_static),
            name.clone(),
            Self::rewrite_super(catch, base, is_static),
            Self::rewrite_super(finally, base, is_static),
        )),
        _ => tree.clone(),
    }
}
    fn rewrite_fn_super(fun: &Tree, base: &Tree, is_static: bool) -> Tree {
        // The constructor/method itself is a non-arrow Fn: rewrite its
        // body even though nested non-arrow functions keep their own super.
        match fun.as_ref() {
            Fn(name, params, body, arrow, source, range) => Rc::new(Fn(
                name.clone(),
                params.clone(),
                Self::rewrite_super(body, base, is_static),
                *arrow,
                source.clone(),
                range.clone(),
            )),
            _ => Self::rewrite_super(fun, base, is_static),
        }
    }
    fn class_expr(&mut self, start: usize) -> Parse<Tree> {
        // class [Name] [extends Base] { constructor(){} m(){} static s(){} }
        // Desazucarado: función constructora + métodos en prototype,
        // envuelto en una IIFE que devuelve la clase.
        let name = if self.t().kind == Kind::Id && self.op() != "extends" {
            self.id()?
        } else {
            "AnonymousClass".to_string()
        };
        let base = if self.eat("extends") {
            Some(self.expr(17)?)
        } else {
            None
        };
        self.need("{")?;
        let mut ctor: Option<Tree> = None;
        let mut methods: Vec<(Tree, Tree, bool)> = vec![];
        let mut extra: Vec<Tree> = vec![];
        let mut fields: Vec<(Tree, Option<Tree>, bool)> = vec![];
        while !self.eat("}") {
            if self.eat(";") {
                continue;
            }
            let is_static = self.eat("static");
            if is_static && self.op() == "{" {
                extra.push(self.statement()?);
                continue;
            }
            loop {
                let next = self.tokens.get(self.i + 1);
                let prefix = matches!(self.op(), "async" | "get" | "set")
                    && next.is_some_and(|t| {
                        t.kind == Kind::Id || t.kind == Kind::String || t.text == "["
                    });
                if prefix {
                    self.i += 1;
                    continue;
                }
                if self.eat("*") {
                    continue;
                }
                break;
            }
            let key: Tree = if self.eat("[") {
                let k = self.expr(1)?;
                self.need("]")?;
                k
            } else if self.eat("#") {
                Rc::new(Text(format!("#{}", self.id()?)))
            } else if self.t().kind == Kind::String {
                let k = self.t().text.clone();
                self.i += 1;
                Rc::new(Text(k))
            } else {
                Rc::new(Text(self.id()?))
            };
            if self.op() != "(" {
                let init = if self.eat("=") {
                    Some(self.expr(2)?)
                } else {
                    None
                };
                self.eat(";");
                fields.push((key, init, is_static));
                continue;
            }
            let key_name = match key.as_ref() {
                Text(k) => k.clone(),
                _ => String::new(),
            };
            let fun = self.function(key_name.clone(), start)?;
            if key_name == "constructor" && !is_static {
                ctor = Some(fun);
            } else {
                methods.push((key, fun, is_static));
            }
        }
        let ctor = match (ctor, &base) {
            (Some(ctor), Some(base_tree)) => {
                Self::rewrite_fn_super(&ctor, base_tree, false)
            }
            (Some(ctor), None) => ctor,
            (None, Some(base_tree)) => Rc::new(Fn(
                name.clone(),
                vec![],
                Rc::new(Block(vec![Rc::new(Call(
                    Rc::new(Get(
                        base_tree.clone(),
                        Rc::new(Text("call".into())),
                    )),
                    vec![
                        Rc::new(Name("this".into())),
                        Rc::new(Spread(Rc::new(Name("arguments".into())))),
                    ],
                ))])),
                false,
                self.source.clone(),
                start..start,
            )),
            (None, None) => Rc::new(Fn(
                name.clone(),
                vec![],
                Rc::new(Block(vec![])),
                false,
                self.source.clone(),
                start..start,
            )),
        };
        let methods: Vec<(Tree, Tree, bool)> = match &base {
            Some(base_tree) => methods
                .into_iter()
                .map(|(key, fun, is_static)| {
                    (key, Self::rewrite_fn_super(&fun, base_tree, is_static), is_static)
                })
                .collect(),
            None => methods,
        };
        // Instance fields initialise at construction, in declaration order,
        // before the constructor body runs (super() approximation aside).
        let instance_fields: Vec<Tree> = fields
            .iter()
            .filter(|(_, _, is_static)| !is_static)
            .map(|(key, init, _)| {
                Rc::new(Binary(
                    "=".into(),
                    Rc::new(Get(Rc::new(Name("this".into())), key.clone())),
                    init.clone()
                        .unwrap_or_else(|| Rc::new(Name("undefined".into()))),
                ))
            })
            .collect();
        let ctor = if instance_fields.is_empty() {
            ctor
        } else if let Fn(fname, params, body, flag, source, range) = ctor.as_ref() {
            let mut statements = instance_fields;
            statements.push(body.clone());
            Rc::new(Fn(
                fname.clone(),
                params.clone(),
                Rc::new(Block(statements)),
                *flag,
                source.clone(),
                range.clone(),
            ))
        } else {
            ctor
        };
        for (key, init, is_static) in &fields {
            if *is_static {
                extra.push(Rc::new(Binary(
                    "=".into(),
                    Rc::new(Get(Rc::new(Name(name.clone())), key.clone())),
                    init.clone()
                        .unwrap_or_else(|| Rc::new(Name("undefined".into()))),
                )));
            }
        }
        let mut body: Vec<Tree> = vec![Rc::new(Decl(
            "function".into(),
            vec![(name.clone(), ctor)],
        ))];
        if let Some(base) = base {
            // Name.prototype = Object.create(Base.prototype);
            body.push(Rc::new(Binary(
                "=".into(),
                Rc::new(Get(
                    Rc::new(Name(name.clone())),
                    Rc::new(Text("prototype".into())),
                )),
                Rc::new(Call(
                    Rc::new(Get(
                        Rc::new(Name("Object".into())),
                        Rc::new(Text("create".into())),
                    )),
                    vec![Rc::new(Get(
                        base.clone(),
                        Rc::new(Text("prototype".into())),
                    ))],
                )),
            )));
            body.push(Rc::new(Binary(
                "=".into(),
                Rc::new(Get(
                    Rc::new(Get(
                        Rc::new(Name(name.clone())),
                        Rc::new(Text("prototype".into())),
                    )),
                    Rc::new(Text("constructor".into())),
                )),
                Rc::new(Name(name.clone())),
            )));
            body.push(Rc::new(Call(
                Rc::new(Get(
                    Rc::new(Name("Object".into())),
                    Rc::new(Text("setPrototypeOf".into())),
                )),
                vec![Rc::new(Name(name.clone())), base],
            )));
        }
        for (key, fun, is_static) in methods {
            let target = if is_static {
                Rc::new(Name(name.clone()))
            } else {
                Rc::new(Get(
                    Rc::new(Name(name.clone())),
                    Rc::new(Text("prototype".into())),
                ))
            };
            body.push(Rc::new(Binary(
                "=".into(),
                Rc::new(Get(target, key)),
                fun,
            )));
        }
        body.extend(extra);
        body.push(Rc::new(Return(Rc::new(Name(name)))));
        let iife = Rc::new(Fn(
            String::new(),
            vec![],
            Rc::new(Block(body)),
            false,
            self.source.clone(),
            start..self.t().offset,
        ));
        Ok(Rc::new(Call(iife, vec![])))
    }
    fn atom(&mut self) -> Parse<Tree> {
        let start = self.t().offset;
        if self.eat("(") {
            let save = self.i;
            if let Ok(params) = self.params() {
                if self.eat("=>") {
                    return self.arrow(params, start);
                }
            }
            self.i = save;
            let x = self.expr(1)?;
            self.need(")")?;
            return Ok(x);
        }
        if self.eat("function") {
            self.eat("*");
            let name = if self.t().kind == Kind::Id {
                self.id()?
            } else {
                String::new()
            };
            return self.function(name, start);
        }
        if self.eat("class") {
            return self.class_expr(start);
        }
        if self.op() == "async"
            && matches!(self.tokens[self.i + 1].text.as_str(), "function" | "(")
            || self.op() == "async"
                && self.tokens[self.i + 1].kind == Kind::Id
                && self.tokens[self.i + 2].text == "=>"
        {
            // async se desazucara a función normal: el runtime tiene
            // Promise síncrona y await es identidad sobre ella.
            self.i += 1;
            return self.atom();
        }
        if (self.op() == "new" || self.op() == "import")
            && self.tokens.get(self.i + 1).is_some_and(|t| t.text == ".")
            && self
                .tokens
                .get(self.i + 2)
                .is_some_and(|t| matches!(t.text.as_str(), "target" | "meta"))
        {
            self.i += 3;
            return Ok(Rc::new(Object(vec![(
                "prototype".into(),
                Rc::new(Object(vec![])),
            )])));
        }
        if self.t().kind == Kind::Template {
            let raw = self.t().text.clone();
            self.i += 1;
            return self.template(&raw, start);
        }
        if self.eat("[") {
            let mut elems = vec![];
            while !self.eat("]") {
                if self.eat(",") {
                    elems.push(Rc::new(Empty));
                    continue;
                }
                if self.eat("...") {
                    elems.push(Rc::new(Spread(self.expr(2)?)));
                } else {
                    elems.push(self.expr(2)?);
                }
                if self.eat("]") {
                    break;
                }
                self.need(",")?;
            }
            return Ok(Rc::new(Array(elems)));
        }
        if self.eat("{") {
            let mut fields = vec![];
            while !self.eat("}") {
                if self.eat("...") {
                    fields.push((String::new(), Rc::new(Spread(self.expr(2)?))));
                    if self.eat("}") {
                        break;
                    }
                    self.need(",")?;
                    continue;
                }
                // get/set/async/generator prefixes when a name follows.
                loop {
                    let next = self.tokens.get(self.i + 1);
                    let prefix = matches!(self.op(), "async" | "get" | "set")
                        && next.is_some_and(|t| {
                            t.kind == Kind::Id || t.kind == Kind::String || t.text == "["
                        });
                    if prefix {
                        self.i += 1;
                        continue;
                    }
                    if self.eat("*") {
                        continue;
                    }
                    break;
                }
                if self.eat("[") {
                    // Clave computada {[expr]: valor} o método
                    // {[expr]() {}}: se guarda con marca y el runtime
                    // evalúa la clave (Symbol.dispose, observables...).
                    let key_expr = self.expr(1)?;
                    self.need("]")?;
                    let val = if self.op() == "(" {
                        self.function(String::new(), start)?
                    } else {
                        self.need(":")?;
                        self.expr(2)?
                    };
                    fields.push((
                        "\0computed".into(),
                        Rc::new(Array(vec![key_expr, val])),
                    ));
                    if self.eat("}") {
                        break;
                    }
                    self.need(",")?;
                    continue;
                }
                if !matches!(self.t().kind, Kind::Id | Kind::String | Kind::Number) {
                    return Err(self.t().offset);
                }
                let key = self.t().text.clone();
                self.i += 1;
                // Método abreviado {m() {}} y get/set
                let val = if self.op() == "(" {
                    self.function(key.clone(), start)?
                } else if self.eat(":") {
                    self.expr(2)?
                } else {
                    Rc::new(Name(key.clone()))
                };
                fields.push((key, val));
                if self.eat("}") {
                    break;
                }
                self.need(",")?;
            }
            return Ok(Rc::new(Object(fields)));
        }
        if matches!(
            self.op(),
            "!" | "~" | "-" | "+" | "++" | "--" | "typeof" | "void" | "delete" | "new"
            | "await" | "yield"
        ) {
            let op = self.op().to_owned();
            self.i += 1;
            if op == "yield" {
                // yield* delegation: approximated as yield of the
                // iterable, like the generator support itself.
                self.eat("*");
            }
            let min = if op == "new" { 17 } else { 16 };
            return Ok(Rc::new(Unary(op, self.expr(min)?)));
        }
        let text = self.t().text.clone();
        let kind = self.t().kind;
        if kind == Kind::End {
            return Err(start);
        }
        self.i += 1;
        Ok(Rc::new(match kind {
            Kind::Number => Num(if text.starts_with("0x") || text.starts_with("0X") {
                u64::from_str_radix(&text[2..], 16).map_err(|_| start)? as f64
            } else {
                text.parse().map_err(|_| start)?
            }),
            Kind::String => Text(text),
            Kind::Regex => Pattern(text),
            Kind::Id if self.eat("=>") => return self.arrow((vec![text], vec![]), start),
            Kind::Id if text == "super" => Name("__super".into()),
            Kind::Id => Name(text),
            _ => return Err(start),
        }))
    }
    fn expr(&mut self, min: u8) -> Parse<Tree> {
        self.enter()?;
        let mut x = self.atom()?;
        for _ in 0..1_000_000 {
            if self.eat(".") {
                let key = if self.eat("#") {
                    format!("#{}", self.id()?)
                } else {
                    self.id()?
                };
                x = Rc::new(Get(x, Rc::new(Text(key))));
                continue;
            }
            if self.eat("?.") {
                // a?.b / a?.[k] / a?.() : null/undefined -> undefined
                let guard = Rc::new(Binary(
                    "==".into(),
                    x.clone(),
                    Rc::new(Name("null".into())),
                ));
                if self.eat("(") {
                    let mut args = vec![];
                    if !self.eat(")") {
                        loop {
                            if self.eat("...") {
                                args.push(Rc::new(Spread(self.expr(2)?)));
                            } else {
                                args.push(self.expr(2)?);
                            }
                            if self.eat(")") {
                                break;
                            }
                            self.need(",")?;
                        }
                    }
                    x = Rc::new(Cond(
                        guard,
                        Rc::new(Name("undefined".into())),
                        Rc::new(Call(x, args)),
                    ));
                } else if self.eat("[") {
                    let key = self.expr(1)?;
                    self.need("]")?;
                    x = Rc::new(Cond(
                        guard,
                        Rc::new(Name("undefined".into())),
                        Rc::new(Get(x, key)),
                    ));
                } else {
                    let key = self.id()?;
                    let member = Rc::new(Get(x, Rc::new(Text(key))));
                    // a?.b(args): keep the receiver inside the guard, or the
                    // call would run with the global object as `this`.
                    let value = if self.eat("(") {
                        let mut args = vec![];
                        if !self.eat(")") {
                            loop {
                                if self.eat("...") {
                                    args.push(Rc::new(Spread(self.expr(2)?)));
                                } else {
                                    args.push(self.expr(2)?);
                                }
                                if self.eat(")") {
                                    break;
                                }
                                self.need(",")?;
                            }
                        }
                        Rc::new(Call(member, args))
                    } else {
                        member
                    };
                    x = Rc::new(Cond(
                        guard,
                        Rc::new(Name("undefined".into())),
                        value,
                    ));
                }
                continue;
            }
            if self.eat("[") {
                let key = self.expr(1)?;
                self.need("]")?;
                x = Rc::new(Get(x, key));
                continue;
            }
            if self.eat("(") {
                let mut args = vec![];
                if !self.eat(")") {
                    loop {
                        if self.eat("...") {
                            args.push(Rc::new(Spread(self.expr(2)?)));
                        } else {
                            args.push(self.expr(2)?);
                        }
                        if self.eat(")") {
                            break;
                        }
                        self.need(",")?;
                    }
                }
                x = Rc::new(Call(x, args));
                if min == 17 {
                    self.depth -= 1;
                    return Ok(x);
                }
                continue;
            }
            if self.t().kind == Kind::Template {
                let raw = self.t().text.clone();
                let offset = self.t().offset;
                self.i += 1;
                x = self.tagged_template(&raw, x, offset)?;
                continue;
            }
            if !self.t().newline && matches!(self.op(), "++" | "--") {
                let op = format!("post{}", self.op());
                self.i += 1;
                x = Rc::new(Unary(op, x));
                continue;
            }
            let prec = match self.op() {
                "," => 1,
                "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>="
                | ">>>=" | "||=" | "&&=" | "??=" => 2,
                "?" => 3,
                "||" | "??" => 4,
                "&&" => 5,
                "|" => 6,
                "^" => 7,
                "&" => 8,
                "==" | "!=" | "===" | "!==" => 9,
                "<" | ">" | "<=" | ">=" | "in" | "instanceof" => 10,
                "<<" | ">>" | ">>>" => 11,
                "+" | "-" => 12,
                "*" | "/" | "%" => 13,
                "**" => 14,
                _ => 0,
            };
            if prec < min {
                self.depth -= 1;
                return Ok(x);
            }
            let op = self.op().to_owned();
            self.i += 1;
            if op == "?" {
                let yes = self.expr(2)?;
                self.need(":")?;
                let no = self.expr(2)?;
                x = Rc::new(Cond(x, yes, no));
            } else {
                let rhs = self.expr(if matches!(prec, 2 | 14) {
                    prec
                } else {
                    prec + 1
                })?;
                x = if matches!(op.as_str(), "||=" | "&&=" | "??=") {
                    // a ||= b  ==  a || (a = b); same shape for &&= and ??=.
                    let assign = Rc::new(Binary("=".into(), x.clone(), rhs));
                    Rc::new(Binary(op[..2].to_string(), x, assign))
                } else {
                    Rc::new(Binary(op, x, rhs))
                };
            }
        }
        Err(self.t().offset)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_expressions() {
        for script in [
            "(function(){var yes=false;(function(){yes&&run('a',2E3);}).call(this);})();",
            "function f(x){return x?{n:x+1}:null} const a=[1,2].map(n=>n*2);",
            "try { for(let n=0;n<3;n++) f(n) } catch(e) { throw e; }",
            r#"document.title='\u00f1' + "\x41"; // comment"#,
        ] {
            parse(script).unwrap();
        }
    }
    #[test]
    fn reject_invalid() {
        for script in [
            "if(x){",
            "/*",
            "let x=;",
            "x 'text'",
            "a(,)",
            "const x;",
            "function x( {",
        ] {
            assert!(parse(script).is_err(), "{script}");
        }
        assert!(parse(&"(".repeat(2000)).is_err());
    }
}
