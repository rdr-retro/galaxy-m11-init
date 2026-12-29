//! Small, bounded matcher for JavaScript string operations. Indices returned to
//! the caller are byte boundaries in the original UTF-8 input.
type Result<T> = std::result::Result<T, &'static str>;
#[derive(Clone)]
enum Item {
    Literal(char),
    Range(char, char),
    Escape(char),
}
enum Atom {
    Set(bool, Vec<Item>),
    Any,
    Start,
    End,
    Group(Option<usize>, Alternatives),
    Look(bool, Alternatives),
    Boundary(bool),
    Backref(usize),
}
struct Part {
    atom: Atom,
    min: usize,
    max: usize,
    lazy: bool,
}
type Alternatives = Vec<Vec<Part>>;
struct Parser {
    chars: Vec<char>,
    pos: usize,
    groups: usize,
}
impl Parser {
    fn take(&mut self, c: char) -> bool {
        if self.chars.get(self.pos) == Some(&c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn next(&mut self) -> Result<char> {
        let c = *self.chars.get(self.pos).ok_or("truncated regex")?;
        self.pos += 1;
        Ok(c)
    }
    fn item(&mut self) -> Result<Item> {
        if !self.take('\\') {
            return Ok(Item::Literal(self.next()?));
        }
        Ok(match self.next()? {
            c @ ('s' | 'w' | 'd' | 'S' | 'W' | 'D') => Item::Escape(c),
            'n' => Item::Literal('\n'),
            'r' => Item::Literal('\r'),
            't' => Item::Literal('\t'),
            'f' => Item::Literal('\u{c}'),
            'v' => Item::Literal('\u{b}'),
            '0' => Item::Literal('\0'),
            'b' => Item::Literal('\u{8}'),
            'x' => {
                let mut value = 0u32;
                for _ in 0..2 {
                    value = value * 16
                        + self.next()?.to_digit(16).ok_or("invalid regex escape")?;
                }
                Item::Literal(char::from_u32(value).ok_or("invalid regex escape")?)
            }
            'u' => {
                let mut value = 0u32;
                if self.take('{') {
                    let mut digits = 0;
                    while !self.take('}') {
                        value = value * 16
                            + self.next()?.to_digit(16).ok_or("invalid regex escape")?;
                        digits += 1;
                        if digits > 6 {
                            return Err("invalid regex escape");
                        }
                    }
                } else {
                    for _ in 0..4 {
                        value = value * 16
                            + self.next()?.to_digit(16).ok_or("invalid regex escape")?;
                    }
                }
                Item::Literal(char::from_u32(value).unwrap_or('\u{fffd}'))
            }
            c => Item::Literal(c),
        })
    }
    fn count(&mut self) -> Result<usize> {
        let start = self.pos;
        while self.chars.get(self.pos).is_some_and(char::is_ascii_digit) {
            self.pos += 1
        }
        self.chars[start..self.pos]
            .iter()
            .collect::<String>()
            .parse()
            .map_err(|_| "invalid repetition")
    }
    fn group(&mut self, depth: usize) -> Result<Alternatives> {
        if depth > 12 {
            return Err("regex depth");
        }
        let mut branches = vec![];
        let mut seq = vec![];
        while self.pos < self.chars.len() && self.chars[self.pos] != ')' {
            if self.take('|') {
                branches.push(seq);
                seq = vec![];
                continue;
            }
            let atom = if self.take('(') {
                let mut look = None;
                let id = if self.take('?') {
                    if self.take('!') {
                        look = Some(false)
                    } else if self.take('=') {
                        look = Some(true)
                    } else if !self.take(':') {
                        return Err("regex group");
                    }
                    None
                } else {
                    self.groups += 1;
                    if self.groups > 9 {
                        return Err("regex captures");
                    }
                    Some(self.groups - 1)
                };
                let inner = self.group(depth + 1)?;
                if !self.take(')') {
                    return Err("regex group");
                }
                if let Some(positive) = look {
                    Atom::Look(positive, inner)
                } else {
                    Atom::Group(id, inner)
                }
            } else if self.take('[') {
                let invert = self.take('^');
                let mut items = vec![];
                while !self.take(']') {
                    let start = self.item()?;
                    if self.chars.get(self.pos + 1) != Some(&']') && self.take('-') {
                        let (Item::Literal(a), Item::Literal(b)) = (start, self.item()?) else {
                            return Err("regex range");
                        };
                        items.push(Item::Range(a, b))
                    } else {
                        items.push(start)
                    }
                }
                Atom::Set(invert, items)
            } else if self.take('.') {
                Atom::Any
            } else if self.take('^') {
                Atom::Start
            } else if self.take('$') {
                Atom::End
            } else if self.chars.get(self.pos) == Some(&'\\')
                && matches!(self.chars.get(self.pos + 1), Some('b' | 'B' | '1'..='9'))
            {
                self.pos += 1;
                match self.next()? {
                    'b' => Atom::Boundary(true),
                    'B' => Atom::Boundary(false),
                    digit => Atom::Backref(digit as usize - '1' as usize),
                }
            } else {
                Atom::Set(false, vec![self.item()?])
            };
            let (min, max) = if self.take('*') {
                (0, usize::MAX)
            } else if self.take('+') {
                (1, usize::MAX)
            } else if self.take('?') {
                (0, 1)
            } else if self.take('{') {
                let n = self.count()?;
                let m = if self.take(',') {
                    if self.chars.get(self.pos) == Some(&'}') {
                        usize::MAX
                    } else {
                        self.count()?
                    }
                } else {
                    n
                };
                if !self.take('}') || m < n {
                    return Err("regex repetition");
                }
                (n, m)
            } else {
                (1, 1)
            };
            let lazy = self.take('?');
            seq.push(Part {
                atom,
                min,
                max,
                lazy,
            });
        }
        branches.push(seq);
        Ok(branches)
    }
}
#[derive(Clone, Default)]
struct Cursor {
    pos: usize,
    groups: [Option<(usize, usize)>; 9],
}
pub(super) struct Hit {
    pub start: usize,
    pub end: usize,
    pub groups: [Option<(usize, usize)>; 9],
}
struct Matcher<'a> {
    input: &'a str,
    insensitive: bool,
    budget: usize,
}
impl Matcher<'_> {
    fn spend(&mut self) -> Result<()> {
        self.budget = self.budget.checked_sub(1).ok_or("regex step budget")?;
        Ok(())
    }
    fn matches(&self, item: &Item, c: char) -> bool {
        let norm = |c: char| {
            if self.insensitive {
                c.to_ascii_lowercase()
            } else {
                c
            }
        };
        match *item {
            Item::Literal(a) => norm(c) == norm(a),
            Item::Range(a, b) => (norm(a)..=norm(b)).contains(&norm(c)),
            Item::Escape(t) => {
                t.is_lowercase()
                    == match t.to_ascii_lowercase() {
                        's' => c.is_whitespace(),
                        'd' => c.is_ascii_digit(),
                        _ => c.is_ascii_alphanumeric() || c == '_',
                    }
            }
        }
    }
    fn step(&mut self, atom: &Atom, mut cursor: Cursor) -> Result<Vec<Cursor>> {
        self.spend()?;
        let i = cursor.pos;
        match atom {
            Atom::Start => {
                if i != 0 {
                    return Ok(vec![]);
                }
            }
            Atom::End => {
                if i != self.input.len() {
                    return Ok(vec![]);
                }
            }
            Atom::Boundary(want) => {
                let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
                let before = self.input[..i].chars().next_back().is_some_and(word);
                let after = self.input[i..].chars().next().is_some_and(word);
                if (before != after) != *want {
                    return Ok(vec![]);
                }
            }
            Atom::Backref(n) => {
                if let Some((start, end)) = cursor.groups.get(*n).copied().flatten() {
                    let text = &self.input[start..end];
                    let rest = &self.input[i..];
                    let matched = if self.insensitive {
                        rest.get(..text.len())
                            .is_some_and(|head| head.eq_ignore_ascii_case(text))
                    } else {
                        rest.starts_with(text)
                    };
                    if !matched {
                        return Ok(vec![]);
                    }
                    cursor.pos += text.len();
                }
            }
            Atom::Look(positive, inner) => {
                if self.apply(inner, &cursor)?.is_empty() == *positive {
                    return Ok(vec![]);
                }
            }
            Atom::Group(id, inner) => {
                let mut found = self.apply(inner, &cursor)?;
                if let Some(n) = id {
                    for c in &mut found {
                        c.groups[*n] = Some((i, c.pos))
                    }
                }
                return Ok(found);
            }
            _ => {
                let Some(ch) = self.input[i..].chars().next() else {
                    return Ok(vec![]);
                };
                let yes = match atom {
                    Atom::Set(invert, items) => {
                        items.iter().any(|t| self.matches(t, ch)) != *invert
                    }
                    _ => ch != '\n' && ch != '\r',
                };
                if !yes {
                    return Ok(vec![]);
                }
                cursor.pos += ch.len_utf8();
            }
        }
        Ok(vec![cursor])
    }
    fn apply(&mut self, alts: &Alternatives, start: &Cursor) -> Result<Vec<Cursor>> {
        let mut result = vec![];
        for branch in alts {
            self.spend()?;
            let mut active = vec![start.clone()];
            for part in branch {
                let mut next = vec![];
                for c in active {
                    let mut layer = vec![c];
                    let mut ends = vec![];
                    for n in 0..=part.max {
                        if n >= part.min {
                            ends.push(layer.clone())
                        }
                        if n == part.max {
                            break;
                        }
                        let mut more = vec![];
                        for cur in layer {
                            let before = cur.pos;
                            for after in self.step(&part.atom, cur)? {
                                if after.pos != before || part.max == 1 {
                                    more.push(after)
                                }
                            }
                        }
                        if more.is_empty() {
                            break;
                        }
                        layer = more;
                        if ends.len() + layer.len() > 8192 {
                            return Err("regex state budget");
                        }
                    }
                    if !part.lazy {
                        ends.reverse()
                    }
                    next.extend(ends.into_iter().flatten());
                    if next.len() > 8192 {
                        return Err("regex state budget");
                    }
                }
                active = next;
                if active.is_empty() {
                    break;
                }
            }
            result.extend(active);
            if result.len() > 8192 {
                return Err("regex state budget");
            }
        }
        Ok(result)
    }
}
pub(super) fn find(input: &str, pattern: &str, flags: &str) -> Result<Vec<Hit>> {
    if pattern.len() > 2048
        || !flags
            .chars()
            .all(|c| matches!(c, 'i' | 'g' | 'u' | 'm' | 's' | 'y' | 'd'))
    {
        return Err("unsupported regex flags or length");
    }
    let mut parser = Parser {
        chars: pattern.chars().collect(),
        pos: 0,
        groups: 0,
    };
    let tree = parser.group(0)?;
    if parser.pos != parser.chars.len() {
        return Err("invalid regex");
    }
    let mut m = Matcher {
        input,
        insensitive: flags.contains('i'),
        budget: 100000,
    };
    let mut hits = vec![];
    let mut pos = 0;
    for start in input.char_indices().map(|(i, _)| i).chain([input.len()]) {
        if start < pos {
            continue;
        }
        let cursor = Cursor {
            pos: start,
            ..Default::default()
        };
        if let Some(c) = m.apply(&tree, &cursor)?.first() {
            hits.push(Hit {
                start,
                end: c.pos,
                groups: c.groups,
            });
            if !flags.contains('g') {
                break;
            }
            if hits.len() > 4096 {
                return Err("regex hit budget");
            }
            pos = c.pos;
        }
    }
    Ok(hits)
}
#[test]
fn captures_and_ranges() {
    let s = "abc-42 XYZ-6";
    let hits = find(s, r"([a-z]+)-\d+", "gi").unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[1].groups[0], Some((7, 10)));
    assert_eq!(
        find("same", r"^(?!other)(same|more)$", "").unwrap().len(),
        1
    );
    assert!(find("abc", "[", "").is_err());
}
