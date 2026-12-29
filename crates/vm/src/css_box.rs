//! Box properties shared by the VM and desktop. Keep relative dimensions
//! separate until the host measures the containing block.
use super::{
    css_values::{color, length, split},
    Align, Display, Element, Float, Style,
};
#[derive(Clone, Debug)]
pub(crate) struct Geometry {
    pub width_pct: Option<f32>,
    pub height_pct: Option<f32>,
    pub min_width: f32,
    pub min_height: f32,
    pub nowrap: bool,
    pub max_width: Option<f32>,
    pub max_pct: Option<f32>,
    pub radius: f32,
    pub line: Option<f32>,
    pub border_box: bool,
    pub auto_margin: [bool; 4],
    pub column: bool,
    pub gap: f32,
    pub justify: u8,
    pub items: u8,
    pub valign: u8,
    pub fill: Option<u32>,
    pub italic: bool,
    pub pre: bool,
    /// 0 static, 1 relative, 2 absolute, 3 fixed, 4 sticky.
    pub position: u8,
    /// top, right, bottom, left en px de dispositivo (None = auto).
    pub inset: [Option<f32>; 4],
    pub inset_pct: [Option<f32>; 4],
    pub opacity: f32,
    pub hidden: bool,
    pub overflow_hidden: bool,
    pub max_height: Option<f32>,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub align_self: u8,
    pub order: i32,
    pub z_index: i32,
    /// dx, dy, blur, color de la primera sombra.
    pub shadow: Option<(f32, f32, f32, u32)>,
    /// translate en px y en % del propio tamaño.
    pub translate: (f32, f32),
    pub translate_pct: (f32, f32),
    /// rotate en grados y origen como fracción del propio tamaño.
    pub rotate: f32,
    pub origin: (f32, f32),
    pub wrap: bool,
    pub min_pct: Option<f32>,
    pub bg_image: String,
    /// text-transform heredado: 0 none, 1 uppercase, 2 lowercase, 3 capitalize.
    pub text_transform: u8,
}
impl Default for Geometry {
    fn default() -> Self {
        Self {
            width_pct: None, height_pct: None, min_width: 0., min_height: 0.,
            nowrap: false, max_width: None, max_pct: None, radius: 0.,
            line: None, border_box: false, auto_margin: [false; 4],
            column: false, gap: 0., justify: 0, items: 0, valign: 0,
            fill: None, italic: false, pre: false, position: 0,
            inset: [None; 4], inset_pct: [None; 4], opacity: 1.,
            hidden: false, overflow_hidden: false, max_height: None,
            flex_grow: 0., flex_shrink: 1., align_self: 0, order: 0,
            z_index: 0, shadow: None, translate: (0., 0.),
            translate_pct: (0., 0.), rotate: 0., origin: (0.5, 0.5), wrap: false, min_pct: None, bg_image: String::new(),
            text_transform: 0,
        }
    }
}
fn quad<T: Copy>(v: &[T]) -> Option<[T; 4]> {
    match v {
        [a] => Some([*a; 4]),
        [a, b] => Some([*a, *b, *a, *b]),
        [a, b, c] => Some([*a, *b, *c, *b]),
        [a, b, c, d] => Some([*a, *b, *c, *d]),
        _ => None,
    }
}
fn placement(v: &str) -> u8 {
    match v {
        "center" | "middle" => 1,
        "right" | "end" | "flex-end" | "bottom" => 2,
        "space-between" => 3,
        "space-evenly" => 4,
        "space-around" => 5,
        _ => 0,
    }
}
fn pct(v: &str) -> Option<f32> {
    v.strip_suffix('%')?
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.)
}
/// inset/translate percentages may be negative (centering overlays).
fn pct_signed(v: &str) -> Option<f32> {
    v.strip_suffix('%')?
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
}
impl Style {
    pub(super) fn initial_box(&mut self, el: &Element, d: f32) {
        let t = el.tag.as_str();
        let g = &mut self.layout;
        if el.attr("hidden").is_some() || (t == "dialog" && el.attr("open").is_none()) {
            self.display = Display::None;
            self.display_none = true;
        }
        match t {
            "center" => self.align = Align::Center,
            "body" => self.margin = [8. * d; 4],
            "p" | "ul" | "ol" | "pre" | "blockquote" => {
                self.margin = [self.size, 0., self.size, 0.];
                if matches!(t, "ol" | "ul" | "blockquote") {
                    self.padding[3] = 40. * d
                }
                g.pre |= t == "pre";
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.margin = [self.size * 0.67, 0., self.size * 0.67, 0.]
            }
            "i" | "em" => g.italic = true,
            "hr" => {
                self.height = Some(d);
                self.background = Some(0xffcbd1d9);
                self.margin = [8. * d, 0., 8. * d, 0.]
            }
            "input" | "button" | "textarea" | "select" => {
                let btn =
                    t == "button" || matches!(el.attr("type"), Some("submit" | "button" | "reset"));
                self.display = Display::InlineBlock;
                self.size = 14. * d;
                self.color = 0xff202732;
                self.background = Some(if btn { 0xfff3f5f8 } else { 0xffffffff });
                self.border_style = true;
                self.border_width = d;
                self.border_widths = [d; 4];
                self.border_color = 0xffc0c8d3;
                // UA fiel: botón 1px 6px, campo 1px 2px, radio pequeño.
                self.padding = if btn {
                    [d, 6. * d, d, 6. * d]
                } else {
                    [d, 2. * d, d, 2. * d]
                };
                g.radius = 2. * d;
                g.border_box = btn || el.attr("type") == Some("search");
                g.line = None;
                if !btn && t != "select" {
                    let cols = el
                        .attr("size")
                        .or_else(|| el.attr("cols"))
                        .and_then(|n| n.parse::<u16>().ok())
                        .unwrap_or(20);
                    self.width = Some(cols as f32 * self.size * 0.55);
                }
            }
            "svg" | "img" => self.display = Display::InlineBlock,
            "table" => self.display = Display::Table,
            "tr" => self.display = Display::Row,
            "th" | "td" => {
                self.display = Display::Cell;
                self.padding = [d; 4];
                if t == "th" {
                    self.bold = true;
                }
            }
            _ => {}
        }
        if let Some(a) = el.attr("align") {
            self.align = match a.to_ascii_lowercase().as_str() {
                "center" => Align::Center,
                "left" => Align::Left,
                "right" => Align::Right,
                _ => self.align,
            };
        }
        g.valign = placement(el.attr("valign").unwrap_or(""));
        if let Some(bg) = el.attr("bgcolor").and_then(color) {
            self.background = Some(bg);
        }
        g.fill = el.attr("fill").and_then(color).or(g.fill);
        for (attr, px, percent) in [
            ("width", &mut self.width, &mut g.width_pct),
            ("height", &mut self.height, &mut g.height_pct),
        ] {
            if let Some(v) = el.attr(attr) {
                if let Ok(n) = v.parse::<u32>() {
                    *px = Some(n as f32 * d);
                } else if let Some(n) = pct(v) {
                    *percent = Some(n);
                    *px = None;
                }
            }
        }
    }

    fn px(&self, v: &str, em: f32, d: f32, relative: f32) -> Option<f32> {
        length(v, em / d, 16., relative / d, self.viewport)
            .map(|p| (p * d).clamp(-100000., 100000.))
    }
    fn line_height(&mut self, v: &str, d: f32) {
        self.layout.line = v
            .parse::<f32>()
            .ok()
            .map(|n| n * self.size)
            .or_else(|| self.px(v, self.size, d, self.size))
            .filter(|n| n.is_finite() && *n >= 0.);
    }
    pub(super) fn property(&mut self, k: &str, v: &str, d: f32, parent: f32) {
        // La URL de background-image conserva mayúsculas: las rutas
        // son sensibles a ellas (Speedometer3.0/resources/gauge@2x.png).
        let original = v;
        let s = v.to_ascii_lowercase();
        let v = s.as_str();
        let words = || {
            split(v, ' ')
                .into_iter()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        let px = |p: &str| self.px(p, self.size, d, self.viewport.0 * d);
        let positive = |p: &str| px(p).filter(|n| *n >= 0.);
        match k {
            "color" => {
                if let Some(c) = color(v) {
                    self.color = c
                }
            }
            "fill" => {
                self.layout.fill = if v == "currentcolor" {
                    Some(self.color)
                } else {
                    color(v)
                }
            }
            "background" | "background-color" | "background-image" => {
                if let Some(start) = v.find("url(") {
                    let rest = &original[start + 4..];
                    if let Some(end) = rest.find(')') {
                        self.layout.bg_image = rest[..end]
                            .trim()
                            .trim_matches(|c| c == '"' || c == '\'')
                            .to_owned();
                    }
                } else if k == "background-image" {
                    self.layout.bg_image.clear();
                }
                if let Some(c) = words().find_map(color) {
                    self.background = Some(c)
                } else if k == "background" && v.contains("url(") {
                    self.background = None
                }
            }
            "font-size" => {
                if let Some(n) = self.px(v, parent, d, parent).filter(|n| *n >= 0.) {
                    self.size = n
                }
            }
            "font-style" => self.layout.italic = matches!(v, "italic" | "oblique"),
            "line-height" => self.line_height(v, d),
            "font-weight" => {
                self.bold =
                    matches!(v, "bold" | "bolder") || v.parse::<u16>().is_ok_and(|w| w >= 600)
            }
            "font" => {
                let mut bold = false;
                let mut italic = false;
                for part in words() {
                    let (sz, line) = part.split_once('/').unwrap_or((part, "normal"));
                    if let Some(n) = self.px(sz, parent, d, parent).filter(|n| *n >= 0.) {
                        self.size = n;
                        self.bold = bold;
                        self.layout.italic = italic;
                        self.line_height(line, d);
                        break;
                    }
                    bold |= part == "bold" || part.parse::<u16>().is_ok_and(|w| w >= 600);
                    italic |= matches!(part, "italic" | "oblique");
                }
            }
            "white-space" => {
                self.layout.pre = matches!(v, "pre" | "pre-wrap" | "break-spaces");
                self.layout.nowrap = v == "nowrap";
            }
            "text-decoration" | "text-decoration-line" => {
                self.underline = v.contains("underline");
                self.strike = v.contains("line-through");
            }
            "text-transform" => {
                self.layout.text_transform = match v {
                    "uppercase" => 1,
                    "lowercase" => 2,
                    "capitalize" => 3,
                    _ => 0,
                }
            }
            "text-align" => {
                self.align = match v {
                    "center" => Align::Center,
                    "right" | "end" => Align::Right,
                    "justify" => Align::Justify,
                    _ => Align::Left,
                }
            }
            "display" => {
                self.display = match v {
                    "none" => Display::None,
                    "block" | "list-item" | "flow-root" => Display::Block,
                    "grid" => Display::Grid,
                    "inline-block" | "inline-grid" => Display::InlineBlock,
                    "inline-flex" => Display::InlineFlex,
                    "flex" => Display::Flex,
                    "table" => Display::Table,
                    "table-row" => Display::Row,
                    "table-cell" => Display::Cell,
                    "inline" => Display::Inline,
                    _ => return,
                };
                self.display_none = self.display == Display::None;
            }
            "float" => {
                self.float = match v {
                    "left" => Float::Left,
                    "right" => Float::Right,
                    _ => Float::None,
                }
            }
            "box-sizing" => self.layout.border_box = v == "border-box",
            "align-items" => self.layout.items = placement(v),
            "justify-content" => self.layout.justify = placement(v),
            "vertical-align" => self.layout.valign = placement(v),
            "flex-direction" | "flex-flow" => self.layout.column = v.starts_with("column"),
            "gap" | "column-gap" | "row-gap" => {
                if let Some(n) = words().find_map(positive) {
                    self.layout.gap = n
                }
            }
            "margin" | "padding" | "margin-top" | "margin-left" | "margin-right"
            | "margin-bottom" | "padding-top" | "padding-left" | "padding-right"
            | "padding-bottom" => {
                let margin = k.starts_with("margin");
                let Some(values) = quad(&words().take(5).collect::<Vec<_>>()) else {
                    return;
                };
                let side = k.split_once('-').map(|(_, side)| match side {
                    "top" => 0,
                    "right" => 1,
                    "bottom" => 2,
                    _ => 3,
                });
                let mut sizes = [0.; 4];
                for (i, p) in values.iter().enumerate() {
                    if margin && *p == "auto" {
                        continue;
                    }
                    let Some(n) = px(p).filter(|n| margin || *n >= 0.) else {
                        return;
                    };
                    sizes[i] = n;
                }
                for i in 0..4 {
                    if side.is_some_and(|s| s != i) {
                        continue;
                    }
                    if margin {
                        self.margin[i] = sizes[i];
                        self.layout.auto_margin[i] = values[i] == "auto";
                    } else {
                        self.padding[i] = sizes[i];
                    }
                }
            }
            "border-radius" => {
                if let Some(p) = words().next() {
                    if let Some(n) = pct(p) {
                        self.layout.radius = if n >= 50. {
                            100000.
                        } else {
                            self.size * n / 100.
                        };
                    } else if let Some(n) = positive(p) {
                        self.layout.radius = n;
                    }
                }
            }
            "border" | "border-width" | "border-style" | "border-color"
            | "border-top" | "border-right" | "border-bottom" | "border-left"
            | "border-top-width" | "border-right-width" | "border-bottom-width"
            | "border-left-width" => {
                // border-width admite shorthand de 1-4 valores por lado
                // (12px 0 en el textarea de Google: vertical sí,
                // horizontal no); el resto toma el primer ancho.
                let side = match k {
                    "border-top" | "border-top-width" => Some(0),
                    "border-right" | "border-right-width" => Some(1),
                    "border-bottom" | "border-bottom-width" => Some(2),
                    "border-left" | "border-left-width" => Some(3),
                    _ => None,
                };
                let widths: Vec<f32> = words()
                    .filter_map(|a| match a {
                        "thin" => Some(d),
                        "medium" => Some(3. * d),
                        "thick" => Some(5. * d),
                        _ => positive(a),
                    })
                    .collect();
                let w = widths.first().copied();
                if let Some(c) = words().find_map(color) {
                    self.border_color = c
                } else if k == "border" {
                    self.border_color = self.color
                }
                if k == "border-width" {
                    if let Some(values) = quad(&widths) {
                        self.border_widths = values;
                    }
                } else if let (Some(i), Some(n)) = (side, w) {
                    self.border_widths[i] = n;
                } else if let Some(n) = w {
                    self.border_widths = [n; 4];
                }
                self.border_width = self
                    .border_widths
                    .into_iter()
                    .fold(0., f32::max);
                if matches!(k, "border" | "border-style")
                    || side.is_some() && !k.ends_with("-width")
                {
                    self.border_style = words().any(|a| {
                        matches!(
                            a,
                            "solid" | "dashed" | "dotted" | "inset" | "outset" | "double"
                        )
                    });
                    if self.border_style && w.is_none() && self.border_width == 0. {
                        self.border_width = 3. * d;
                        self.border_widths = [3. * d; 4];
                    }
                }
            }
            "position" => {
                self.layout.position = match v {
                    "relative" => 1,
                    "absolute" => 2,
                    "fixed" => 3,
                    "sticky" => 4,
                    _ => 0,
                }
            }
            "top" | "right" | "bottom" | "left" | "inset" | "inset-block-start"
            | "inset-block-end" | "inset-inline-start" | "inset-inline-end" => {
                let sides: &[usize] = match k {
                    "top" | "inset-block-start" => &[0],
                    "right" | "inset-inline-end" => &[1],
                    "bottom" | "inset-block-end" => &[2],
                    "left" | "inset-inline-start" => &[3],
                    _ => &[0, 1, 2, 3],
                };
                let values: Vec<&str> = words().take(4).collect();
                let quad_v = if sides.len() == 4 {
                    quad(&values)
                } else {
                    values.first().map(|a| [*a; 4])
                };
                if let Some(values) = quad_v {
                    for &i in sides {
                        let rel = if i % 2 == 0 { self.viewport.1 * d } else { self.viewport.0 * d };
                        self.layout.inset_pct[i] = pct_signed(values[i]);
                        // Percentages resolve against the containing
                        // block in the painters; storing them also as
                        // viewport px placed overlays off-box.
                        self.layout.inset[i] = if values[i] == "auto"
                            || self.layout.inset_pct[i].is_some()
                        {
                            None
                        } else {
                            self.px(values[i], self.size, d, rel)
                        };
                    }
                }
            }
            "opacity" => {
                if let Ok(n) = v.parse::<f32>() {
                    self.layout.opacity = n.clamp(0., 1.);
                }
            }
            "visibility" => self.layout.hidden = matches!(v, "hidden" | "collapse"),
            "overflow" | "overflow-x" | "overflow-y" => {
                self.layout.overflow_hidden = matches!(v, "hidden" | "clip")
            }
            "flex-wrap" => self.layout.wrap = v.starts_with("wrap"),
            "flex-flow" => {
                self.layout.column = v.contains("column");
                self.layout.wrap = v.contains("wrap") && !v.contains("nowrap");
            }
            "flex-grow" => self.layout.flex_grow = v.parse().unwrap_or(0.),
            "flex-shrink" => self.layout.flex_shrink = v.parse().unwrap_or(1.),
            "flex" => {
                let parts: Vec<&str> = words().collect();
                match parts.as_slice() {
                    ["none"] => { self.layout.flex_grow = 0.; self.layout.flex_shrink = 0.; }
                    ["auto"] => { self.layout.flex_grow = 1.; self.layout.flex_shrink = 1.; }
                    [g, ..] => {
                        self.layout.flex_grow = g.parse().unwrap_or(0.);
                        self.layout.flex_shrink = parts.get(1).and_then(|x| x.parse().ok()).unwrap_or(1.);
                    }
                    _ => {}
                }
            }
            "align-self" => self.layout.align_self = placement(v),
            "justify-items" => self.layout.items = placement(v),
            "order" => self.layout.order = v.parse().unwrap_or(0),
            "z-index" => self.layout.z_index = v.parse().unwrap_or(0),
            "box-shadow" => {
                if v != "none" {
                    let nums: Vec<f32> = words().filter_map(|w| positive(w).or_else(|| px(w))).collect();
                    let col = words().find_map(color).unwrap_or(0x40000000);
                    if nums.len() >= 2 {
                        self.layout.shadow = Some((nums[0], nums[1], nums.get(2).copied().unwrap_or(0.), col));
                    }
                }
            }
            "transform" => {
                // Solo translate/translateX/translateY: lo que usa el
                // layout de portadas (centrados y desplazamientos).
                let mut rest = v;
                while let Some(open) = rest.find('(') {
                    let name = rest[..open].trim().rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '-').next().unwrap_or("");
                    let Some(close) = rest[open..].find(')') else { break };
                    let args = &rest[open + 1..open + close];
                    let vals: Vec<&str> = args.split(',').map(str::trim).collect();
                    let set = |g: &mut Geometry, axis: usize, val: &str, size: f32, vp: (f32, f32)| {
                        if let Some(p) = pct_signed(val) {
                            if axis == 0 { g.translate_pct.0 = p; } else { g.translate_pct.1 = p; }
                        } else if let Some(n) = length(val, size / d, 16., vp.0, vp) {
                            let n = n * d;
                            if axis == 0 { g.translate.0 = n; } else { g.translate.1 = n; }
                        }
                    };
                    match name {
                        "translate" => {
                            if let Some(a) = vals.first() { set(&mut self.layout, 0, a, self.size, self.viewport); }
                            if let Some(a) = vals.get(1) { set(&mut self.layout, 1, a, self.size, self.viewport); }
                        }
                        "translatex" => if let Some(a) = vals.first() { set(&mut self.layout, 0, a, self.size, self.viewport); },
                        "translatey" => if let Some(a) = vals.first() { set(&mut self.layout, 1, a, self.size, self.viewport); },
                        "rotate" => {
                            if let Some(a) = vals.first() {
                                let a = a.trim();
                                let deg = if let Some(n) = a.strip_suffix("deg") {
                                    n.parse::<f32>().ok()
                                } else if let Some(n) = a.strip_suffix("rad") {
                                    n.parse::<f32>().ok().map(|r| r.to_degrees())
                                } else if let Some(n) = a.strip_suffix("turn") {
                                    n.parse::<f32>().ok().map(|t| t * 360.)
                                } else {
                                    a.parse::<f32>().ok()
                                };
                                if let Some(deg) = deg.filter(|n| n.is_finite()) {
                                    self.layout.rotate = deg;
                                }
                            }
                        }
                        _ => {}
                    }
                    rest = &rest[open + close + 1..];
                }
            }
            "transform-origin" => {
                // Fracciones del propio tamaño: left/center/right,
                // top/center/bottom o porcentajes.
                let parts: Vec<&str> = words().collect();
                let frac = |w: &str, axis: usize| -> Option<f32> {
                    match w {
                        "left" | "top" => Some(0.),
                        "center" => Some(0.5),
                        "right" | "bottom" => Some(1.),
                        _ => w.strip_suffix('%')
                            .and_then(|n| n.parse::<f32>().ok())
                            .map(|n| n / 100.)
                            .or_else(|| {
                                let _ = axis;
                                None
                            }),
                    }
                };
                match parts.as_slice() {
                    [a] => {
                        if matches!(*a, "top" | "bottom") {
                            if let Some(y) = frac(a, 1) { self.layout.origin.1 = y; }
                        } else if let Some(x) = frac(a, 0) {
                            self.layout.origin.0 = x;
                        }
                    }
                    [a, b, ..] => {
                        if matches!(*a, "top" | "bottom") {
                            if let Some(y) = frac(a, 1) { self.layout.origin.1 = y; }
                            if let Some(x) = frac(b, 0) { self.layout.origin.0 = x; }
                        } else {
                            if let Some(x) = frac(a, 0) { self.layout.origin.0 = x; }
                            if let Some(y) = frac(b, 1) { self.layout.origin.1 = y; }
                        }
                    }
                    _ => {}
                }
            }
            "width" | "height" | "max-width" | "min-width" | "min-height" | "max-height" => {
                let vertical = matches!(k, "height" | "min-height" | "max-height");
                let n = if vertical {
                    self.px(v, self.size, d, self.viewport.1 * d).filter(|n| *n >= 0.)
                } else {
                    positive(v)
                };
                let rel = pct(v);
                if n.is_none()
                    && rel.is_none()
                    && !matches!(v, "auto" | "none" | "fit-content" | "max-content")
                {
                    return;
                }
                let fixed = if rel.is_none() { n } else { None };
                match k {
                    "width" => {
                        self.width = fixed;
                        self.layout.width_pct = rel;
                    }
                    "height" => {
                        self.height = fixed;
                        self.layout.height_pct = rel;
                    }
                    "max-width" => {
                        self.layout.max_width = fixed;
                        self.layout.max_pct = rel;
                    }
                    "min-width" => {
                        self.layout.min_width = n.unwrap_or(0.);
                        self.layout.min_pct = rel;
                    }
                    "max-height" => {
                        self.layout.max_height = if let Some(p) = rel {
                            Some(self.viewport.1 * d * p / 100.)
                        } else {
                            n
                        }
                    }
                    _ => {
                        self.layout.min_height = if let Some(p) = rel {
                            self.viewport.1 * d * p / 100.
                        } else {
                            n.unwrap_or(0.)
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
