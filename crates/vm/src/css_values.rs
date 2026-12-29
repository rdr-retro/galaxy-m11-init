//! Value parsing shared by the style cascade and the desktop painter.
//! Lengths are in CSS pixels. Device density is applied by the caller.

/// Split only at the top level, preserving empty fields and all original bytes.
pub(super) fn split(input: &str, delim: char) -> Vec<&str> {
    let mut fields = Vec::new();
    let mut start = 0;
    let mut chars = input.char_indices().peekable();
    let (mut quote, mut parens, mut brackets) = (None, 0usize, 0usize);
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if matches!(c, '\'' | '"') {
            quote = Some(c);
        } else if c == '/' && chars.next_if(|&(_, v)| v == '*').is_some() {
            while let Some((_, v)) = chars.next() {
                if v == '*' && chars.next_if(|&(_, v)| v == '/').is_some() {
                    break;
                }
            }
        } else if c == delim && parens == 0 && brackets == 0 {
            fields.push(&input[start..i]);
            start = i + c.len_utf8();
        } else {
            match c {
                '(' => parens += 1,
                ')' => parens = parens.saturating_sub(1),
                '[' => brackets += 1,
                ']' => brackets = brackets.saturating_sub(1),
                _ => {}
            }
        }
    }
    fields.push(&input[start..]);
    fields
}

fn finite(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn fraction(s: &str, scale: f64) -> Option<f64> {
    let n = if let Some(s) = s.strip_suffix('%') {
        finite(s)? / 100.
    } else {
        finite(s)? / scale
    };
    Some(n.clamp(0., 1.))
}

fn hue(s: &str) -> Option<f64> {
    let degrees = if let Some(n) = s.strip_suffix("grad") {
        finite(n)? * 0.9
    } else if let Some(n) = s.strip_suffix("rad") {
        finite(n)?.to_degrees()
    } else if let Some(n) = s.strip_suffix("turn") {
        finite(n)? * 360.
    } else {
        finite(s.strip_suffix("deg").unwrap_or(s))?
    };
    degrees.is_finite().then(|| degrees.rem_euclid(360.))
}

/// Return an unpremultiplied AARRGGBB value for CSS color syntax.
pub(super) fn color(input: &str) -> Option<u32> {
    let s = input.trim();
    if s.len() > 1024 {
        return None;
    }
    if let Some(raw) = s.strip_prefix('#') {
        if !raw.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let hex = u32::from_str_radix(raw, 16).ok()?;
        return match raw.len() {
            3 | 4 => {
                let rgb = if raw.len() == 4 { hex >> 4 } else { hex };
                let a = if raw.len() == 4 { hex & 15 } else { 15 };
                Some(17 * ((a << 24) | ((rgb & 0xf00) << 8) | ((rgb & 0xf0) << 4) | (rgb & 15)))
            }
            6 => Some(hex | 0xff000000),
            8 => Some(hex.rotate_right(8)),
            _ => None,
        };
    }
    let lower = s.to_ascii_lowercase();
    let Some((func, tail)) = lower.split_once('(') else {
        if lower == "transparent" {
            return Some(0);
        }
        return named(&lower).map(|rgb| rgb | 0xff000000);
    };
    if !matches!(func, "rgb" | "rgba" | "hsl" | "hsla") {
        return None;
    }
    let args = tail.strip_suffix(')')?;
    let legacy = args.contains(',');
    let (parts, alpha) = if legacy {
        let mut list: Vec<_> = args.split(',').map(str::trim).collect();
        let a = if list.len() == 4 { list.pop() } else { None };
        (list, a)
    } else {
        let (values, a) = args
            .split_once('/')
            .map_or((args, None), |(s, a)| (s, Some(a.trim())));
        (values.split_ascii_whitespace().collect::<Vec<_>>(), a)
    };
    let &[x, y, z] = parts.as_slice() else {
        return None;
    };
    let alpha = fraction(alpha.unwrap_or("1"), 1.)?;
    let [r, g, b] = if func.starts_with('r') {
        if legacy && (x.ends_with('%') != y.ends_with('%') || x.ends_with('%') != z.ends_with('%'))
        {
            return None;
        }
        [fraction(x, 255.)?, fraction(y, 255.)?, fraction(z, 255.)?]
    } else {
        let h = hue(x)? / 30.;
        if !y.ends_with('%') || !z.ends_with('%') {
            return None;
        }
        let (sat, light) = (fraction(y, 100.)?, fraction(z, 100.)?);
        let chroma = sat * light.min(1. - light);
        let channel = |sector: f64| {
            let k = (sector + h) % 12.;
            light - chroma * (k - 3.).min(9. - k).clamp(-1., 1.)
        };
        [channel(0.), channel(8.), channel(4.)]
    };
    Some(u32::from_be_bytes(
        [alpha, r, g, b].map(|c| (c * 255.).round() as u8),
    ))
}

fn named(s: &str) -> Option<u32> {
    Some(match s {
        "aliceblue" => 0xf0f8ff,
        "antiquewhite" => 0xfaebd7,
        "aqua" | "cyan" => 0x00ffff,
        "aquamarine" => 0x7fffd4,
        "azure" => 0xf0ffff,
        "beige" => 0xf5f5dc,
        "bisque" => 0xffe4c4,
        "black" => 0x000000,
        "blanchedalmond" => 0xffebcd,
        "blue" => 0x0000ff,
        "blueviolet" => 0x8a2be2,
        "brown" => 0xa52a2a,
        "burlywood" => 0xdeb887,
        "cadetblue" => 0x5f9ea0,
        "chartreuse" => 0x7fff00,
        "chocolate" => 0xd2691e,
        "coral" => 0xff7f50,
        "cornflowerblue" => 0x6495ed,
        "cornsilk" => 0xfff8dc,
        "crimson" => 0xdc143c,
        "darkblue" => 0x00008b,
        "darkcyan" => 0x008b8b,
        "darkgoldenrod" => 0xb8860b,
        "darkgray" | "darkgrey" => 0xa9a9a9,
        "darkgreen" => 0x006400,
        "darkkhaki" => 0xbdb76b,
        "darkmagenta" => 0x8b008b,
        "darkolivegreen" => 0x556b2f,
        "darkorange" => 0xff8c00,
        "darkorchid" => 0x9932cc,
        "darkred" => 0x8b0000,
        "darksalmon" => 0xe9967a,
        "darkseagreen" => 0x8fbc8f,
        "darkslateblue" => 0x483d8b,
        "darkslategray" | "darkslategrey" => 0x2f4f4f,
        "darkturquoise" => 0x00ced1,
        "darkviolet" => 0x9400d3,
        "deeppink" => 0xff1493,
        "deepskyblue" => 0x00bfff,
        "dimgray" | "dimgrey" => 0x696969,
        "dodgerblue" => 0x1e90ff,
        "firebrick" => 0xb22222,
        "floralwhite" => 0xfffaf0,
        "forestgreen" => 0x228b22,
        "fuchsia" | "magenta" => 0xff00ff,
        "gainsboro" => 0xdcdcdc,
        "ghostwhite" => 0xf8f8ff,
        "gold" => 0xffd700,
        "goldenrod" => 0xdaa520,
        "gray" | "grey" => 0x808080,
        "green" => 0x008000,
        "greenyellow" => 0xadff2f,
        "honeydew" => 0xf0fff0,
        "hotpink" => 0xff69b4,
        "indianred" => 0xcd5c5c,
        "indigo" => 0x4b0082,
        "ivory" => 0xfffff0,
        "khaki" => 0xf0e68c,
        "lavender" => 0xe6e6fa,
        "lavenderblush" => 0xfff0f5,
        "lawngreen" => 0x7cfc00,
        "lemonchiffon" => 0xfffacd,
        "lightblue" => 0xadd8e6,
        "lightcoral" => 0xf08080,
        "lightcyan" => 0xe0ffff,
        "lightgoldenrodyellow" => 0xfafad2,
        "lightgray" | "lightgrey" => 0xd3d3d3,
        "lightgreen" => 0x90ee90,
        "lightpink" => 0xffb6c1,
        "lightsalmon" => 0xffa07a,
        "lightseagreen" => 0x20b2aa,
        "lightskyblue" => 0x87cefa,
        "lightslategray" | "lightslategrey" => 0x778899,
        "lightsteelblue" => 0xb0c4de,
        "lightyellow" => 0xffffe0,
        "lime" => 0x00ff00,
        "limegreen" => 0x32cd32,
        "linen" => 0xfaf0e6,
        "maroon" => 0x800000,
        "mediumaquamarine" => 0x66cdaa,
        "mediumblue" => 0x0000cd,
        "mediumorchid" => 0xba55d3,
        "mediumpurple" => 0x9370db,
        "mediumseagreen" => 0x3cb371,
        "mediumslateblue" => 0x7b68ee,
        "mediumspringgreen" => 0x00fa9a,
        "mediumturquoise" => 0x48d1cc,
        "mediumvioletred" => 0xc71585,
        "midnightblue" => 0x191970,
        "mintcream" => 0xf5fffa,
        "mistyrose" => 0xffe4e1,
        "moccasin" => 0xffe4b5,
        "navajowhite" => 0xffdead,
        "navy" => 0x000080,
        "oldlace" => 0xfdf5e6,
        "olive" => 0x808000,
        "olivedrab" => 0x6b8e23,
        "orange" => 0xffa500,
        "orangered" => 0xff4500,
        "orchid" => 0xda70d6,
        "palegoldenrod" => 0xeee8aa,
        "palegreen" => 0x98fb98,
        "paleturquoise" => 0xafeeee,
        "palevioletred" => 0xdb7093,
        "papayawhip" => 0xffefd5,
        "peachpuff" => 0xffdab9,
        "peru" => 0xcd853f,
        "pink" => 0xffc0cb,
        "plum" => 0xdda0dd,
        "powderblue" => 0xb0e0e6,
        "purple" => 0x800080,
        "rebeccapurple" => 0x663399,
        "red" => 0xff0000,
        "rosybrown" => 0xbc8f8f,
        "royalblue" => 0x4169e1,
        "saddlebrown" => 0x8b4513,
        "salmon" => 0xfa8072,
        "sandybrown" => 0xf4a460,
        "seagreen" => 0x2e8b57,
        "seashell" => 0xfff5ee,
        "sienna" => 0xa0522d,
        "silver" => 0xc0c0c0,
        "skyblue" => 0x87ceeb,
        "slateblue" => 0x6a5acd,
        "slategray" | "slategrey" => 0x708090,
        "snow" => 0xfffafa,
        "springgreen" => 0x00ff7f,
        "steelblue" => 0x4682b4,
        "tan" => 0xd2b48c,
        "teal" => 0x008080,
        "thistle" => 0xd8bfd8,
        "tomato" => 0xff6347,
        "turquoise" => 0x40e0d0,
        "violet" => 0xee82ee,
        "wheat" => 0xf5deb3,
        "white" => 0xffffff,
        "whitesmoke" => 0xf5f5f5,
        "yellow" => 0xffff00,
        "yellowgreen" => 0x9acd32,
        _ => return None,
    })
}

/// A scalar can scale a length, but two lengths cannot be multiplied.
#[derive(Clone, Copy)]
struct Value {
    n: f64,
    dimension: bool,
}
struct Math<'a> {
    s: &'a str,
    em: f64,
    rem: f64,
    relative: f64,
    w: f64,
    h: f64,
}
impl Math<'_> {
    fn take(&mut self, c: char) -> bool {
        if let Some(tail) = self.s.strip_prefix(c) {
            self.s = tail;
            true
        } else {
            false
        }
    }
    fn skip(&mut self) {
        self.s = self.s.trim_start();
    }
    fn expr(&mut self, d: u8) -> Option<Value> {
        let mut v = self.product(d)?;
        loop {
            self.skip();
            let sign = if self.take('+') {
                1.
            } else if self.take('-') {
                -1.
            } else {
                break;
            };
            let b = self.product(d)?;
            if b.dimension != v.dimension {
                return None;
            }
            v.n += sign * b.n;
            if !v.n.is_finite() {
                return None;
            }
        }
        Some(v)
    }
    fn product(&mut self, d: u8) -> Option<Value> {
        let mut v = self.atom(d)?;
        loop {
            self.skip();
            let div = if self.take('/') {
                true
            } else if self.take('*') {
                false
            } else {
                break;
            };
            let b = self.atom(d)?;
            if div {
                if b.n == 0. || (b.dimension && !v.dimension) {
                    return None;
                }
                v.n /= b.n;
                v.dimension &= !b.dimension;
            } else {
                if b.dimension && v.dimension {
                    return None;
                }
                v.n *= b.n;
                v.dimension |= b.dimension;
            }
            if !v.n.is_finite() {
                return None;
            }
        }
        Some(v)
    }
    fn atom(&mut self, d: u8) -> Option<Value> {
        if d >= 24 {
            return None;
        }
        self.skip();
        if self
            .s
            .starts_with(|c: char| c.is_ascii_alphabetic() || c == '(')
        {
            let (f, tail) = self.s.split_once('(')?;
            if !(matches!(f, "calc" | "min" | "max" | "clamp") || (d > 0 && f.is_empty())) {
                return None;
            }
            self.s = tail;
            let mut v = self.expr(d + 1)?;
            if f == "clamp" {
                if !self.take(',') {
                    return None;
                }
                let pref = self.expr(d + 1)?;
                if !self.take(',') {
                    return None;
                }
                let high = self.expr(d + 1)?;
                if v.dimension != pref.dimension || v.dimension != high.dimension {
                    return None;
                }
                v.n = v.n.max(pref.n.min(high.n));
            } else if matches!(f, "min" | "max") {
                while self.take(',') {
                    let other = self.expr(d + 1)?;
                    if v.dimension != other.dimension {
                        return None;
                    }
                    v.n = if f == "min" {
                        v.n.min(other.n)
                    } else {
                        v.n.max(other.n)
                    };
                }
            }
            return self.take(')').then_some(v);
        }
        let bytes = self.s.as_bytes();
        let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
        let digits = |i: &mut usize| {
            while bytes.get(*i).is_some_and(u8::is_ascii_digit) {
                *i += 1;
            }
        };
        digits(&mut end);
        if bytes.get(end) == Some(&b'.') {
            end += 1;
            if !bytes.get(end).is_some_and(u8::is_ascii_digit) {
                return None;
            }
            digits(&mut end);
        }
        if bytes.get(end) == Some(&b'e') {
            let start = end;
            end += 1;
            if matches!(bytes.get(end), Some(b'+' | b'-')) {
                end += 1
            }
            if bytes.get(end).is_some_and(u8::is_ascii_digit) {
                digits(&mut end)
            } else {
                end = start
            }
        }
        let n = finite(&self.s[..end])?;
        self.s = &self.s[end..];
        let k = self
            .s
            .bytes()
            .take_while(|c| c.is_ascii_alphabetic() || *c == b'%')
            .count();
        let (unit, rest) = self.s.split_at(k);
        self.s = rest;
        let scale = match unit {
            "" | "px" => 1.,
            "em" => self.em,
            "rem" => self.rem,
            "%" => self.relative / 100.,
            "vw" => self.w / 100.,
            "vh" => self.h / 100.,
            "vmin" => self.w.min(self.h) / 100.,
            "vmax" => self.w.max(self.h) / 100.,
            "in" => 96.,
            "cm" => 96. / 2.54,
            "mm" => 96. / 25.4,
            "q" => 96. / 101.6,
            "pc" => 16.,
            "pt" => 96. / 72.,
            _ => return None,
        };
        let n = n * scale;
        n.is_finite().then_some(Value {
            n,
            dimension: !unit.is_empty(),
        })
    }
}
pub(super) fn length(
    value: &str,
    em: f32,
    rem: f32,
    relative: f32,
    viewport: (f32, f32),
) -> Option<f32> {
    if value.len() > 8192 {
        return None;
    }
    let s = value.trim().to_ascii_lowercase();
    let mut p = Math {
        s: &s,
        em: em.into(),
        rem: rem.into(),
        relative: relative.into(),
        w: viewport.0.into(),
        h: viewport.1.into(),
    };
    let v = p.atom(0)?;
    let result = v.n as f32;
    (p.s.is_empty() && (v.dimension || v.n == 0.) && result.is_finite()).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separators() {
        let s = r#"a[x=";"];url(a;b);'u;v';x\;y;/*;*/z;"#;
        assert_eq!(
            split(s, ';'),
            [r#"a[x=";"]"#, "url(a;b)", "'u;v'", r"x\;y", "/*;*/z", ""]
        );
        assert_eq!(
            split("x\u{e1},:is(a,b),[a,b]", ','),
            ["x\u{e1}", ":is(a,b)", "[a,b]"]
        );
    }
    #[test]
    fn rgba() {
        for (src, want) in [
            ("#af0", 0xffaaff00),
            ("#abcd", 0xddaabbcc),
            ("#aabbccdd", 0xddaabbcc),
            ("RGB(100%,0%,50%)", 0xffff0080),
            ("rgba(10,20,30,.5)", 0x800a141e),
            ("rgb(-2 300 0/25%)", 0x4000ff00),
            ("transparent", 0),
            ("HSL(-120deg 100% 50%)", 0xff0000ff),
            ("hsla(.5turn,100%,50%,.5)", 0x8000ffff),
            ("RebeccaPurple", 0xff663399),
        ] {
            assert_eq!(color(src), Some(want), "{src}")
        }
        for s in [
            "#abcxx",
            "rgb(1 2)",
            "rgb(1,2,3/2)",
            "hsl(NaN 100% 20%)",
            "rgb(2 2 inf)",
        ] {
            assert_eq!(color(s), None, "{s}")
        }
    }
    #[test]
    fn geometry() {
        let px = |s: &str| length(s, 12., 16., 300., (1000., 600.));
        for (s, n) in [
            ("0", 0.),
            ("1e2px", 100.),
            ("12pt", 16.),
            ("-.5EM", -6.),
            ("25%", 75.),
            ("2rem", 32.),
            ("calc((100% - 2em) / 2)", 138.),
            ("clamp(10px, 6vw, 55px)", 55.),
            ("calc(min(10vh, 30vw) + max(3vmin, 1vmax) * 2)", 96.),
            ("clamp(9px, 1px, 2px)", 9.),
        ] {
            assert_eq!(px(s), Some(n), "{s}")
        }
        for s in [
            "12",
            "auto",
            "calc(2px * 3px)",
            "inf",
            "1e999px",
            "min(0px,)",
            "calc(2px/0)",
            "calc(1px + 1)",
            "1px 2px",
        ] {
            assert_eq!(px(s), None, "{s}")
        }
        assert_eq!(
            px(&format!("{}1px{}", "calc(".repeat(60), ")".repeat(60))),
            None
        );
    }
}
