//! Portable WebView DOM, computed styles, visual tree and accessible text.
#[path = "css_box.rs"]
mod css_box;
#[path = "css_selectors.rs"]
mod css_selectors;
#[path = "css_values.rs"]
mod css_values;
#[path = "svg.rs"]
mod svg;
#[cfg(test)]
use css_values::color as parse_color;
#[path = "js.rs"]
mod js;
#[path = "js_session.rs"]
mod session;
pub(crate) use session::Session;

use crate::gui::TextRun;

/// User-Agent de Chrome moderno: escritorio en web, móvil en Asteroid.
/// Sin esto los sitios sirven HTML clásico/básico a un UA desconocido.
pub(crate) const UA_DESKTOP: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
pub(crate) const UA_MOBILE: &str =
    "Mozilla/5.0 (Linux; Android 14; SM-M115F) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36";
pub(crate) fn user_agent(viewport: (f32, f32)) -> &'static str {
    if viewport.0 <= 600. { UA_MOBILE } else { UA_DESKTOP }
}

#[derive(Debug, Clone)]
pub(crate) struct Page {
    pub visuals: Vec<Visual>,
    pub effects: ScriptEffects,
    pub scripts: (usize, usize),
    pub script_log: Vec<String>,
    pub forms: Vec<GetForm>,
    pub widgets: Vec<Widget>,
    pub centered: Vec<usize>,
    pub blocks: Vec<(usize, usize, Style)>,
    pub title: String,
    pub text: String,
    pub runs: Vec<TextRun>,
    pub links: Vec<(usize, usize, String)>,
    pub background: Option<u32>,
    /// Densidad efectiva (px dispositivo por px CSS) tras aplicar
    /// el meta viewport: en móvil, width=850 escala el layout.
    pub density: f32,
}

#[derive(Debug, Clone)]
struct Element {
    handle: Option<String>,
    tag: String,
    attrs: Vec<(String, String)>,
    children: Vec<Node>,
}

#[derive(Debug, Clone)]
enum Node {
    Text(String),
    Element(Element),
}

impl Element {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn class(&self, name: &str) -> bool {
        self.attr("class")
            .is_some_and(|v| v.split_whitespace().any(|c| c == name))
    }

    fn text(&self) -> String {
        self.children
            .iter()
            .map(|n| match n {
                Node::Text(t) => t.clone(),
                Node::Element(e) => e.text(),
            })
            .collect()
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(src: &str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.chars.get(self.pos + n).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn eat_str(&mut self, s: &str) -> bool {
        let mut i = self.pos;
        for c in s.chars() {
            if self.chars.get(i) != Some(&c) {
                return false;
            }
            i += 1;
        }
        self.pos = i;
        true
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    fn read_name(&mut self) -> String {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_whitespace() || matches!(c, '>' | '/' | '=') {
                break;
            }
            self.pos += 1;
        }
        self.chars[start..self.pos].iter().collect()
    }

    fn read_attr_value(&mut self) -> String {
        self.skip_ws();
        let quote = self.peek().filter(|c| *c == '"' || *c == '\'');
        if let Some(q) = quote {
            self.pos += 1;
            let start = self.pos;
            while let Some(c) = self.peek() {
                if c == q {
                    break;
                }
                self.pos += 1;
            }
            let v: String = self.chars[start..self.pos].iter().collect();
            let _ = self.eat(q);
            decode_entities(&v)
        } else {
            let start = self.pos;
            while let Some(c) = self.peek() {
                if c.is_whitespace() || c == '>' {
                    break;
                }
                if c == '/' && self.peek_at(1) == Some('>') {
                    break;
                }
                self.pos += 1;
            }
            decode_entities(&self.chars[start..self.pos].iter().collect::<String>())
        }
    }

    fn read_attrs(&mut self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None | Some('>') => break,
                Some('/') => {
                    if self.peek_at(1) == Some('>') {
                        self.pos += 1;
                        break;
                    }
                    self.pos += 1;
                }
                Some(_) => {
                    let name = self.read_name();
                    if name.is_empty() {
                        self.pos += 1;
                        continue;
                    }
                    self.skip_ws();
                    let value = if self.eat('=') {
                        self.read_attr_value()
                    } else {
                        String::new()
                    };
                    out.push((name, value));
                }
            }
        }
        out
    }

    fn take_text(&mut self) -> String {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c == '<' && self.pos > start {
                break;
            }
            self.pos += 1;
        }
        decode_entities(&self.chars[start..self.pos].iter().collect::<String>())
    }

    fn take_raw_close(&mut self, tag: &str) -> String {
        let start = self.pos;
        let needle: Vec<_> = format!("</{tag}").chars().collect();
        while self.pos < self.chars.len() {
            if self.chars[self.pos..]
                .get(..needle.len())
                .is_some_and(|part| {
                    part.iter()
                        .zip(&needle)
                        .all(|(a, b)| a.eq_ignore_ascii_case(b))
                })
                && self
                    .peek_at(needle.len())
                    .is_some_and(|c| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
            {
                let text = self.chars[start..self.pos].iter().collect();
                self.skip_to_end();
                return text;
            }
            self.pos += 1;
        }
        self.chars[start..].iter().collect()
    }

    fn skip_to_end(&mut self) {
        while self.peek().is_some() && !self.eat('>') {
            self.pos += 1;
        }
    }
}

fn close_to(stack: &mut Vec<Element>, index: usize) {
    while stack.len() > index {
        let child = stack.pop().unwrap();
        stack
            .last_mut()
            .unwrap()
            .children
            .push(Node::Element(child));
    }
}

fn parse_document(src: &str) -> Element {
    let mut p = Parser::new(src);
    let mut stack = vec![Element {
        handle: None,
        tag: "#document".into(),
        attrs: vec![],
        children: vec![],
    }];
    while p.peek().is_some() {
        if p.eat_str("<!--") {
            while p.peek().is_some() && !p.eat_str("-->") {
                p.pos += 1;
            }
        } else if p.eat_str("<!") || p.eat_str("<?") {
            p.skip_to_end();
        } else if p.eat_str("</") {
            let name = p.read_name();
            p.skip_to_end();
            if let Some(i) = stack
                .iter()
                .rposition(|e| e.tag.eq_ignore_ascii_case(&name))
            {
                close_to(&mut stack, i.max(1));
            }
        } else if p.peek() == Some('<') && p.peek_at(1).is_some_and(|c| c.is_ascii_alphabetic()) {
            p.pos += 1;
            let tag = p.read_name().to_ascii_lowercase();
            let attrs = p.read_attrs();
            p.eat('>');
            if is_block(&tag) || tag == "li" {
                if let Some(i) = stack.iter().rposition(|e| e.tag == "p") {
                    close_to(&mut stack, i);
                }
            }
            if tag == "li" {
                if let Some(i) = stack
                    .iter()
                    .rposition(|e| matches!(e.tag.as_str(), "li" | "ul" | "ol"))
                {
                    if stack[i].tag == "li" {
                        close_to(&mut stack, i);
                    }
                }
            }
            if tag == "option" && stack.last().is_some_and(|e| e.tag == "option") {
                let top = stack.len() - 1;
                close_to(&mut stack, top);
            }
            let mut el = Element {
                handle: None,
                tag,
                attrs,
                children: vec![],
            };
            if matches!(el.tag.as_str(), "style" | "script" | "title" | "textarea") {
                let mut text = p.take_raw_close(&el.tag);
                if matches!(el.tag.as_str(), "title" | "textarea") {
                    text = decode_entities(&text);
                }
                el.children.push(Node::Text(text));
            } else if !is_void(&el.tag) && stack.len() < 96 {
                // Bound the depth of subsequent recursive DOM walks.
                stack.push(el);
                continue;
            }
            stack.last_mut().unwrap().children.push(Node::Element(el));
        } else {
            stack
                .last_mut()
                .unwrap()
                .children
                .push(Node::Text(p.take_text()));
        }
    }
    close_to(&mut stack, 1);
    stack.pop().unwrap()
}

fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos + 1..];
        let Some(end) = rest.find(';') else {
            out.push('&');
            out.push_str(rest);
            return out;
        };
        let entity = &rest[..end];
        rest = &rest[end + 1..];
        match entity {
            "copy" => out.push('\u{a9}'),
            "reg" => out.push('\u{ae}'),
            "hellip" => out.push('\u{2026}'),
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            "nbsp" => out.push('\u{a0}'),
            _ => {
                if let Some(hex) = entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                {
                    if let Some(c) = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) {
                        out.push(c);
                        continue;
                    }
                } else if let Some(decimal) = entity.strip_prefix('#') {
                    if let Ok(code) = decimal.parse::<u32>() {
                        if let Some(c) = char::from_u32(code) {
                            out.push(c);
                            continue;
                        }
                    }
                }
                out.push('&');
                out.push_str(entity);
                out.push(';');
            }
        }
    }
    out.push_str(rest);
    out
}

fn collapse_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pending_space = false;
    for c in input.chars() {
        if c.is_ascii_whitespace() {
            pending_space = true;
        } else {
            if pending_space {
                out.push(' ');
            }
            pending_space = false;
            out.push(c);
        }
    }
    if pending_space {
        out.push(' ');
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
    Justify,
}

impl Default for Align {
    fn default() -> Self {
        Align::Left
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Display {
    Block,
    Inline,
    InlineBlock,
    Flex,
    InlineFlex,
    Grid,
    Table,
    Row,
    Cell,
    None,
}

impl Default for Display {
    fn default() -> Self {
        Display::Inline
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Float {
    None,
    Left,
    Right,
}

impl Default for Float {
    fn default() -> Self {
        Float::None
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Style {
    pub(crate) layout: css_box::Geometry,
    pub(crate) viewport: (f32, f32),
    pub(crate) color: u32,
    pub(crate) size: f32,
    pub(crate) bold: bool,
    pub(crate) underline: bool,
    pub(crate) strike: bool,
    pub(crate) align: Align,
    pub(crate) display: Display,
    pub(crate) float: Float,
    pub(crate) display_none: bool,
    pub(crate) background: Option<u32>,
    pub(crate) margin: [f32; 4],
    pub(crate) padding: [f32; 4],
    pub(crate) border_width: f32,
    /// Ancho de borde por lado [top, right, bottom, left]:
    /// border-width:12px 0 no debe estrechar el contenido.
    pub(crate) border_widths: [f32; 4],
    pub(crate) border_color: u32,
    pub(crate) border_style: bool,
    pub(crate) width: Option<f32>,
    pub(crate) height: Option<f32>,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            layout: Default::default(),
            viewport: (1100., 680.),
            color: 0xff000000,
            size: 16.0,
            bold: false,
            underline: false,
            strike: false,
            align: Align::Left,
            display: Display::Inline,
            float: Float::None,
            display_none: false,
            background: None,
            margin: [0.; 4],
            padding: [0.; 4],
            border_width: 0.,
            border_widths: [0.; 4],
            border_color: 0xff000000,
            border_style: false,
            width: None,
            height: None,
        }
    }
}

#[derive(Clone, Debug)]
struct Rule {
    selector: Vec<String>,
    declarations: Vec<(String, String, bool)>,
    specificity: (u32, u32, u32),
}

fn parse_decls(input: &str) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    for part in css_values::split(input, ';') {
        let Some((key, value)) = part.split_once(':') else {
            continue;
        };
        let key = if key.trim().starts_with("--") {
            key.trim().to_owned()
        } else {
            key.trim().to_ascii_lowercase()
        };
        if key.is_empty() {
            continue;
        }
        let (value, important) = match value.rsplit_once('!') {
            Some((v, flag)) if flag.trim().eq_ignore_ascii_case("important") => (v, true),
            _ => (value, false),
        };
        out.push((key, value.trim().to_string(), important));
    }
    out
}

fn find_close_brace(input: &str, open: usize) -> Option<usize> {
    let bytes = input.as_bytes();
    let mut depth = 1usize;
    let mut i = open + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            b'\'' | b'"' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn apply_decls(
    style: &mut Style,
    decls: &[(String, String, bool)],
    density: f32,
    inherited: f32,
    priority: bool,
) {
    for (key, value, important) in decls {
        if *important == priority {
            style.property(key, value, density, inherited);
        }
    }
}

fn compute_style(path: &[&Element], parent: &Style, rules: &[Rule], density: f32) -> Style {
    let el = path.last().unwrap();
    let tag = el.tag.as_str();
    // Inherited properties only: color, font-size, font-weight, text-align,
    // text-decoration. Non-inherited (border, margin, padding, background,
    // display, width, height) reset to defaults.
    let mut style = Style {
        layout: css_box::Geometry {
            line: parent.layout.line,
            italic: parent.layout.italic,
            fill: parent.layout.fill,
            pre: parent.layout.pre,
            nowrap: parent.layout.nowrap,
            text_transform: parent.layout.text_transform,
            ..Default::default()
        },
        viewport: parent.viewport,
        color: parent.color,
        size: parent.size,
        bold: parent.bold,
        underline: parent.underline,
        strike: parent.strike,
        align: parent.align,
        ..Style::default()
    };
    let is_heading = (1..=6).any(|n| tag == format!("h{n}"));
    if is_heading {
        style.bold = true;
        style.display = Display::Block;
        style.size = match tag {
            "h1" => 32.0,
            "h2" => 24.0,
            "h3" => 20.0,
            "h4" => 18.0,
            "h5" => 16.0,
            "h6" => 14.0,
            _ => style.size,
        } * density;
    }
    if matches!(tag, "b" | "strong") {
        style.bold = true;
    }
    if tag == "u" {
        style.underline = true;
    }
    if tag == "a" {
        style.color = 0xff0000ff;
        style.underline = true;
    }
    if is_block(tag) || tag == "center" {
        style.display = Display::Block;
    }

    style.initial_box(el, density);
    let matching: Vec<_> = rules
        .iter()
        .filter(|r| css_selectors::matches(path, &r.selector))
        .collect();
    let inline = parse_decls(el.attr("style").unwrap_or(""));
    for priority in [false, true] {
        for rule in &matching {
            apply_decls(
                &mut style,
                &rule.declarations,
                density,
                parent.size,
                priority,
            );
        }
        apply_decls(&mut style, &inline, density, parent.size, priority);
    }
    if tag == "p" && style.margin[0] == parent.size && style.margin[2] == parent.size {
        style.margin[0] = style.size;
        style.margin[2] = style.size;
    }
    style
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "body"
            | "div"
            | "dl"
            | "dt"
            | "dd"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "html"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
    )
}

#[derive(Debug, Clone)]
pub(crate) struct Widget {
    pub start: usize,
    pub kind: String,
    pub name: String,
    pub value: String,
    pub form: Option<usize>,
}

/// Preorder, with nesting explicitly encoded. Text leaves inherit their
/// containing element's computed style without duplicating its box.
#[derive(Debug, Clone)]
pub(crate) enum Visual {
    Text(usize, String),
    Choice(String, String, bool),
    Box {
        depth: usize,
        tag: String,
        style: Style,
        url: String,
        label: String,
        kind: String,
        form: Option<usize>,
        name: String,
        value: String,
        view: [f32; 4],
        polygons: Vec<(u32, Vec<Vec<(f32, f32)>>)>,
        /// Media source for <video>/<audio>: the resolved `src`
        /// attribute or first <source src> child. Empty when the
        /// element has no playable source (e.g. a MediaSource blob:
        /// the page's JS has not handed us segments, or the site
        /// withheld streaming data). For <video>, `url` keeps the
        /// poster, `value` the declared duration in seconds (from
        /// data-duration, when the page itself states it), `name`
        /// an honest blocked reason (data-blocked) and `kind` the
        /// space-separated controls/autoplay/muted/loop flags.
        media: String,
    },
}

fn select_choices(el: &Element) -> Vec<(String, String, bool)> {
    let mut list = Vec::new();
    for child in &el.children {
        let Node::Element(option) = child else {
            continue;
        };
        if option.attr("disabled").is_some() {
            continue;
        }
        if option.tag == "optgroup" {
            list.extend(select_choices(option));
        }
        if option.tag == "option" {
            let text = collapse_text(&option.text()).trim().to_owned();
            let caption = option.attr("label").unwrap_or(&text).to_owned();
            let value = option.attr("value").unwrap_or(&text).to_owned();
            list.push((caption, value, option.attr("selected").is_some()));
        }
    }
    list
}

fn transform_text(text: &str, mode: u8) -> String {
    match mode {
        1 => text.to_uppercase(),
        2 => text.to_lowercase(),
        3 => {
            let mut out = String::with_capacity(text.len());
            let mut word_start = true;
            for c in text.chars() {
                if c.is_alphanumeric() {
                    if word_start {
                        out.extend(c.to_uppercase());
                    } else {
                        out.push(c);
                    }
                    word_start = false;
                } else {
                    out.push(c);
                    word_start = true;
                }
            }
            out
        }
        _ => text.to_string(),
    }
}

fn visible_text(el: &Element) -> String {
    let mut out = String::new();
    for child in &el.children {
        match child {
            Node::Text(t) => out.push_str(t),
            Node::Element(c) if !matches!(c.tag.as_str(), "style" | "script" | "template") => {
                out.push_str(&visible_text(c))
            }
            _ => {}
        }
    }
    out
}

fn paths(el: &Element, inherited: u32, out: &mut Vec<(u32, Vec<Vec<(f32, f32)>>)>) {
    // fill propio del path o heredado del <g>/<svg>: el logotipo de
    // Google lleva un color por letra y sin esto sale negro.
    let fill = el
        .attr("fill")
        .and_then(css_values::color)
        .unwrap_or(inherited);
    if el.tag == "path" && el.attr("fill") != Some("none") {
        // Subpaths of one path fill together (even-odd): the inner
        // contour of a letter like "o" is a hole, not a filled disc.
        let group = svg::polygons(el.attr("d").unwrap_or(""));
        if !group.is_empty() {
            out.push((fill, group));
        }
    }
    for child in &el.children {
        if let Node::Element(c) = child {
            paths(c, fill, out);
        }
    }
}

impl Visual {
    fn element(el: &Element, depth: usize, style: &Style, base: &str, form: Option<usize>) -> Self {
        let tag = el.tag.clone();
        let attr = |k| el.attr(k).unwrap_or("");
        let url = match tag.as_str() {
            "a" => el.attr("href"),
            "img" => el.attr("src"),
            "video" => el.attr("poster"),
            _ => None,
        }
        .filter(|u| !u.is_empty())
        .map(|u| resolve_url(base, u))
        .unwrap_or_default();
        let is_media = matches!(tag.as_str(), "video" | "audio");
        let kind = if el.attr("disabled").is_some() {
            "disabled".to_owned()
        } else if is_media {
            // Playback flags the host player honours.
            ["controls", "autoplay", "muted", "loop", "playsinline"]
                .iter()
                .filter(|flag| el.attr(flag).is_some())
                .copied()
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            el.attr("type")
                .unwrap_or(if tag == "button" { "submit" } else { "text" })
                .to_ascii_lowercase()
        };
        let value = if tag == "textarea" {
            el.text()
        } else if is_media {
            attr("data-duration").to_string()
        } else {
            attr("value").to_string()
        };
        let media = if is_media {
            let direct = el.attr("src").filter(|u| !u.is_empty());
            let from_source = el.children.iter().find_map(|child| match child {
                Node::Element(source) if source.tag == "source" => {
                    source.attr("src").filter(|u| !u.is_empty())
                }
                _ => None,
            });
            direct
                .or(from_source)
                // blob:/mediasource: URLs are not fetchable sources;
                // the segments would have to arrive through the
                // MediaSource API, which the host cannot play yet.
                .filter(|u| !u.starts_with("blob:") && !u.starts_with("mediasource:"))
                .map(|u| resolve_url(base, u))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let mut view = [0., 0., 24., 24.];
        let mut polygons = vec![];
        let label = match tag.as_str() {
            "button" => transform_text(
                collapse_text(&visible_text(el)).trim(),
                style.layout.text_transform,
            ),
            "input" if matches!(kind.as_str(), "button" | "submit" | "reset") => {
                el.attr("value").unwrap_or("Submit").into()
            }
            "img" => attr("alt").into(),
            "video" => "\u{25b6}".into(),
            "svg" => {
                let coords = attr("viewbox")
                    .split(|c: char| c.is_ascii_whitespace() || c == ',')
                    .filter_map(|s| s.parse::<f32>().ok().filter(|n| n.is_finite()))
                    .take(4)
                    .collect::<Vec<_>>();
                if coords.len() == 4 && coords[2] > 0. && coords[3] > 0. {
                    view.copy_from_slice(&coords);
                }
                paths(el, style.layout.fill.unwrap_or(style.color), &mut polygons);
                String::new()
            }
            _ => attr("placeholder").into(),
        };
        Self::Box {
            depth,
            tag,
            style: style.clone(),
            url,
            label,
            kind,
            form,
            name: if is_media {
                attr("data-blocked").into()
            } else {
                attr("name").into()
            },
            value,
            view,
            polygons,
            media,
        }
    }
}

struct Builder {
    visuals: Vec<Visual>,
    scripting: bool,
    forms: Vec<GetForm>,
    current: Option<usize>,
    widgets: Vec<Widget>,
    centered: Vec<usize>,
    center: bool,
    offset: usize,
    text: String,
    runs: Vec<TextRun>,
    links: Vec<(usize, usize, String)>,
    background: Option<u32>,
    blocks: Vec<(usize, usize, Style)>,
    open_blocks: Vec<(usize, Style)>,
}

impl Builder {
    fn new() -> Self {
        Self {
            visuals: vec![],
            scripting: false,
            forms: vec![],
            current: None,
            widgets: vec![],
            centered: vec![],
            center: false,
            offset: 0,
            text: String::new(),
            runs: Vec::new(),
            links: Vec::new(),
            background: None,
            blocks: Vec::new(),
            open_blocks: Vec::new(),
        }
    }

    fn push(&mut self, text: &str, style: &Style) {
        if text.is_empty() {
            return;
        }
        let start = self.offset;
        if self.center {
            self.centered.push(start);
        }
        self.text.push_str(text);
        self.offset += text.chars().count();
        let end = self.offset;
        self.runs.push(TextRun {
            start,
            end,
            color: Some(style.color),
            bold: style.bold,
            underline: style.underline,
            strike: style.strike,
            size: Some(style.size),
            ..Default::default()
        });
    }

    fn push_text(&mut self, text: &str, style: &Style) {
        let text = collapse_text(text);
        let text = if self.text.is_empty() || self.text.ends_with([' ', '\n']) {
            text.trim_start_matches(' ')
        } else {
            &text
        };
        if !text.is_empty() {
            self.push(text, style);
        }
    }

    fn newline(&mut self) {
        if !self.text.ends_with('\n') {
            self.text.push('\n');
            self.offset += 1;
        }
    }

    fn blank(&mut self) {
        if self.text.ends_with("\n\n") {
            return;
        }
        if self.text.ends_with('\n') {
            self.text.push('\n');
            self.offset += 1;
        } else {
            self.text.push_str("\n\n");
            self.offset += 2;
        }
    }

    fn finish(mut self, title: String, scripts: (usize, usize)) -> Page {
        let raw = self.text;
        let chars: Vec<char> = raw.chars().collect();
        let start = chars.iter().take_while(|c| c.is_ascii_whitespace()).count();
        let end = chars
            .iter()
            .rev()
            .take_while(|c| c.is_ascii_whitespace())
            .count();
        let total = chars.len();
        let stop = (total - end).max(start);
        let trimmed: String = chars[start..stop].iter().collect();
        let shift = |i: usize| i.clamp(start, stop) - start;
        let runs = self
            .runs
            .into_iter()
            .filter_map(|r| {
                let s = shift(r.start);
                let e = shift(r.end);
                if e <= s {
                    None
                } else {
                    Some(TextRun {
                        start: s,
                        end: e,
                        ..r
                    })
                }
            })
            .collect();
        let links = self
            .links
            .into_iter()
            .filter_map(|(s, e, url)| {
                let s = shift(s);
                let e = shift(e);
                if e > s {
                    Some((s, e, url))
                } else {
                    None
                }
            })
            .collect();
        for w in &mut self.widgets {
            w.start = shift(w.start);
        }
        let centered = self.centered.into_iter().map(shift).collect();
        let blocks = self
            .blocks
            .into_iter()
            .filter_map(|(s, e, style)| {
                let s = shift(s);
                let e = shift(e);
                if e > s {
                    Some((s, e, style))
                } else {
                    None
                }
            })
            .collect();
        Page {
            visuals: self.visuals,
            effects: ScriptEffects::default(),
            scripts,
            script_log: vec![],
            title,
            text: trimmed,
            runs,
            links,
            forms: self.forms,
            widgets: self.widgets,
            centered,
            blocks,
            background: self.background,
            density: 1.,
        }
    }
}

fn render_node<'a>(
    node: &'a Node,
    path: &mut Vec<&'a Element>,
    builder: &mut Builder,
    parent: &Style,
    rules: &[Rule],
    base: &str,
    density: f32,
) {
    match node {
        Node::Text(text) => {
            let text = transform_text(text, parent.layout.text_transform);
            builder.visuals.push(Visual::Text(path.len(), text.clone()));
            builder.push_text(&text, parent)
        }
        Node::Element(el) => {
            if el.tag == "#document" {
                for child in &el.children {
                    render_node(child, path, builder, parent, rules, base, density);
                }
                return;
            }
            if matches!(
                el.tag.as_str(),
                "script" | "style" | "title" | "head" | "meta" | "link" | "template" | "base"
            ) || builder.scripting && el.tag == "noscript"
                || el.attr("hidden").is_some()
                || el.tag == "input"
                    && el
                        .attr("type")
                        .is_some_and(|s| s.eq_ignore_ascii_case("hidden"))
            {
                return;
            }
            path.push(el);
            let style = compute_style(path, parent, rules, density);
            if style.display_none {
                path.pop();
                return;
            }
            if matches!(el.tag.as_str(), "body" | "html") {
                if let Some(bg) = style.background {
                    builder.background = Some(bg);
                }
            }
            let previous = (builder.current, builder.center);
            if el.tag == "form" {
                builder.current = Some(builder.forms.len());
                builder.forms.push(GetForm::new(el, base));
            }
            builder.visuals.push(Visual::element(
                el,
                path.len() - 1,
                &style,
                base,
                builder.current,
            ));
            builder.center |= el.tag == "center" || el.attr("align") == Some("center");
            match el.tag.as_str() {
                "svg" => {}
                "select" => {
                    let choices = select_choices(el);
                    if let Some((caption, _, _)) =
                        choices.iter().rev().find(|c| c.2).or(choices.first())
                    {
                        builder.push_text(caption, &style);
                    }
                    for (label, value, selected) in choices {
                        builder.visuals.push(Visual::Choice(label, value, selected));
                    }
                }
                "br" => builder.newline(),
                "hr" => builder.blank(),
                "input" | "button" | "textarea" => {
                    let default = if el.tag == "button" { "submit" } else { "text" };
                    let kind = el.attr("type").unwrap_or(default).to_ascii_lowercase();
                    let name = el.attr("name").unwrap_or("");
                    let value = el.attr("value").unwrap_or("");
                    let content = el.text();
                    if kind != "hidden" {
                        let label = match kind.as_str() {
                            "submit" if el.tag == "button" => content.as_str(),
                            "submit" | "button" | "reset" => el.attr("value").unwrap_or("Submit"),
                            _ => el
                                .attr("placeholder")
                                .or_else(|| el.attr("aria-label"))
                                .or_else(|| el.attr("title"))
                                .unwrap_or(name),
                        };
                        if el.attr("disabled").is_none()
                            && matches!(kind.as_str(), "text" | "search" | "submit")
                        {
                            builder.widgets.push(Widget {
                                start: builder.offset,
                                kind,
                                name: name.into(),
                                value: if el.tag == "textarea" {
                                    content.clone()
                                } else {
                                    value.into()
                                },
                                form: builder.current,
                            });
                        }
                        builder.push_text(&format!("[ {label} ] "), &style);
                    }
                    // Un botón puede llevar iconos (svg/img dentro de
                    // span): sin renderizar sus hijos elemento, el
                    // botón + y el micrófono de Google salen vacíos.
                    // El texto ya va en la etiqueta, no se duplica.
                    if el.tag == "button" {
                        for child in &el.children {
                            if matches!(child, Node::Element(_)) {
                                render_node(child, path, builder, &style, rules, base, density);
                            }
                        }
                    }
                }
                "img" => {
                    if let Some(src) = el.attr("src") {
                        builder.widgets.push(Widget {
                            start: builder.offset,
                            kind: "image".into(),
                            name: String::new(),
                            value: resolve_url(base, src),
                            form: None,
                        });
                    }
                    builder.push(
                        el.attr("alt")
                            .filter(|s| !s.is_empty())
                            .unwrap_or("\u{fffc}"),
                        &style,
                    );
                }
                "a" => {
                    let href = el
                        .attr("href")
                        .map(|h| resolve_url(base, h))
                        .unwrap_or_default();
                    let start = builder.offset;
                    for child in &el.children {
                        render_node(child, path, builder, &style, rules, base, density);
                    }
                    let end = builder.offset;
                    if end > start {
                        builder.links.push((start, end, href));
                    }
                }
                "li" => {
                    builder.newline();
                    builder.push("- ", &style);
                    builder.open_blocks.push((builder.offset, style.clone()));
                    for child in &el.children {
                        render_node(child, path, builder, &style, rules, base, density);
                    }
                    if let Some((start, block_style)) = builder.open_blocks.pop() {
                        builder.blocks.push((start, builder.offset, block_style));
                    }
                }
                _ => {
                    let block = matches!(
                        style.display,
                        Display::Block
                            | Display::Flex
                            | Display::Table
                            | Display::Row
                            | Display::Cell
                    );
                    if block {
                        builder.open_blocks.push((builder.offset, style.clone()));
                        builder.blank();
                    }
                    for child in &el.children {
                        render_node(child, path, builder, &style, rules, base, density);
                    }
                    if block {
                        builder.blank();
                        if let Some((start, block_style)) = builder.open_blocks.pop() {
                            builder.blocks.push((start, builder.offset, block_style));
                        }
                    }
                }
            }
            (builder.current, builder.center) = previous;
            path.pop();
        }
    }
}

struct CssSource {
    text: String,
    base: String,
}

fn collect_css(
    root: &Node,
    base: &str,
    out: &mut Vec<CssSource>,
    seen: &mut Vec<String>,
    depth: usize,
) {
    match root {
        Node::Text(_) => {}
        Node::Element(el) => {
            if el.tag.eq_ignore_ascii_case("style") {
                let text = el.text();
                css_imports(&text, base, out, seen, depth);
                out.push(CssSource {
                    text,
                    base: base.to_string(),
                });
            } else if el.tag.eq_ignore_ascii_case("link") {
                let rel = el.attr("rel").unwrap_or("").to_ascii_lowercase();
                if rel.split_whitespace().any(|r| r == "stylesheet") {
                    if let Some(href) = el.attr("href") {
                        let url = resolve_url(base, href);
                        fetch_css(&url, out, seen, depth);
                    }
                }
            }
            for child in &el.children {
                collect_css(child, base, out, seen, depth);
            }
        }
    }
}

fn extract_css_url(head: &str) -> Option<String> {
    let head = head.trim();
    if let Some(pos) = head.find("url(") {
        let rest = head[pos + 4..].trim_start();
        let (quote, rest) = if let Some(r) = rest.strip_prefix('"') {
            ('"', r)
        } else if let Some(r) = rest.strip_prefix('\'') {
            ('\'', r)
        } else {
            ('\0', rest)
        };
        let end = rest
            .find(if quote == '\0' { ')' } else { quote })
            .unwrap_or(rest.len());
        let value = &rest[..end];
        let value = value.replace("\\\"", "\"").replace("\\'", "'");
        return Some(value);
    }
    let token = head.split_whitespace().next()?;
    Some(
        token
            .trim_matches(|c| matches!(c, ';' | ',' | ')' | '"' | '\''))
            .to_string(),
    )
}

fn css_imports(
    css: &str,
    base: &str,
    out: &mut Vec<CssSource>,
    seen: &mut Vec<String>,
    depth: usize,
) {
    let mut rest = css;
    while let Some(pos) = rest.find("@import") {
        let after = &rest[pos + 7..];
        let Some(semi) = after.find(';') else { break };
        let head = &after[..semi];
        if let Some(url) = extract_css_url(head) {
            let resolved = resolve_url(base, &url);
            fetch_css(&resolved, out, seen, depth);
        }
        rest = &after[semi..];
    }
}

fn fetch_css(url: &str, out: &mut Vec<CssSource>, seen: &mut Vec<String>, depth: usize) {
    if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.chars().any(|c| c.is_control() || c == '\\')
        || seen.len() >= 16
        || seen.iter().any(|u| u == url)
        || depth > 4
    {
        return;
    }
    seen.push(url.to_string());
    let response = match crate::android::http_request("GET", url, &[], b"", true, 5000, 15000) {
        Ok(r) => r,
        Err(_) => return,
    };
    let ok = response.status == 200
        || response.status == 203
        || response.status == 204
        || response.status == 206;
    if !ok {
        return;
    }
    let css_type = response
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.to_ascii_lowercase())
        .unwrap_or_default();
    if css_type.contains("text/html") || css_type.contains("application/json") {
        return;
    }
    let text = String::from_utf8_lossy(&response.body).into_owned();
    if text.len() > 1_500_000 {
        return;
    }
    if depth < 4 {
        css_imports(&text, url, out, seen, depth + 1);
    }
    out.push(CssSource {
        text,
        base: url.to_string(),
    });
}

fn strip_css_imports(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(pos) = rest.find("@import") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 7..];
        let Some(semi) = after.find(';') else {
            out.push_str(after);
            return out;
        };
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    out
}

fn root_variables(sources: &[CssSource], viewport: (f32, f32)) -> Vec<(String, String)> {
    let mut vars = Vec::new();
    for source in sources {
        for rule in css_selectors::stylesheet(&strip_css_imports(&source.text), viewport) {
            let root = rule
                .selector
                .iter()
                .any(|part| part.contains(":root") || part == "html");
            if !root {
                continue;
            }
            for (key, value, _) in &rule.declarations {
                if let Some(name) = key.strip_prefix("--") {
                    if !name.is_empty() {
                        vars.push((name.to_string(), value.clone()));
                    }
                }
            }
        }
    }
    vars
}

fn matching_paren(input: &str, open: usize) -> Option<usize> {
    let bytes = input.as_bytes();
    let mut depth = 1usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            b'\'' | b'"' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn resolve_variables(input: &str, vars: &[(String, String)]) -> String {
    resolve_bounded(input, vars, 0, &mut 16384)
}

fn resolve_bounded(
    input: &str,
    vars: &[(String, String)],
    level: usize,
    budget: &mut usize,
) -> String {
    if level > 16 || *budget == 0 {
        return String::new();
    }
    *budget -= 1;
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("var(") {
        out.push_str(&rest[..pos]);
        let open = pos + 3;
        let Some(close) = matching_paren(rest, open + 1) else {
            out.push_str("var(");
            rest = &rest[pos + 4..];
            continue;
        };
        let inner = &rest[open + 1..close];
        let mut depth = 0usize;
        let mut split = None;
        for (i, ch) in inner.char_indices() {
            match ch {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                ',' if depth == 0 && split.is_none() => {
                    split = Some(i);
                    break;
                }
                _ => {}
            }
        }
        let (name, fallback) = match split {
            Some(i) => (&inner[..i], Some(&inner[i + 1..])),
            None => (inner, None),
        };
        let name = name.trim();
        let lookup = name.strip_prefix("--").unwrap_or(name);
        let value = vars
            .iter()
            .rev()
            .find(|(k, _)| k == lookup)
            .map(|(_, v)| v.as_str())
            .or(fallback)
            .unwrap_or("");
        out.push_str(&resolve_bounded(value, vars, level + 1, budget));
        if out.len() > 4_000_000 {
            return String::new();
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

fn find_tag_text(root: &Node, tag: &str) -> Option<String> {
    match root {
        Node::Text(_) => None,
        Node::Element(el) => {
            if el.tag.eq_ignore_ascii_case(tag) {
                return Some(el.text());
            }
            for child in &el.children {
                if let Some(v) = find_tag_text(child, tag) {
                    return Some(v);
                }
            }
            None
        }
    }
}
#[derive(Clone, Debug, Default)]
pub(crate) struct ScriptEffects {
    pub navigation: Option<String>,
    pub cookies: Vec<String>,
    /// MediaSource segments appended by page JS: (mime, bytes) in
    /// append order. The host muxes/plays them with its decoder;
    /// empty when the page never used MSE.
    pub media_segments: Vec<(String, Vec<u8>)>,
}

fn same_origin_url(base: &str, href: &str) -> Option<String> {
    if href.len() > 8192
        || href.contains('\\')
        || href.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let host = base
        .strip_prefix("https://")?
        .split(['/', '?', '#'])
        .next()?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
    {
        return None;
    }
    let target = resolve_url(base, href);
    if !target.starts_with(&format!("https://{host}/")) {
        return None;
    }
    Some(target.split('#').next()?.to_string())
}

pub(crate) fn resolve_url(base: &str, href: &str) -> String {
    let href = href.trim();
    if href.starts_with('?') {
        return format!("{}{}", base.split(['?', '#']).next().unwrap_or(base), href);
    }
    if href.is_empty()
        || href.starts_with('#')
        || href.starts_with("javascript:")
        || href.starts_with("mailto:")
        || href.starts_with("tel:")
    {
        return href.to_string();
    }
    if href.starts_with("http://")
        || href.starts_with("https://")
        || href.starts_with("data:")
        || href.starts_with("file:")
    {
        return href.to_string();
    }
    let Some(scheme_end) = base.find("://") else {
        return href.to_string();
    };
    let rest = &base[scheme_end + 3..];
    let (origin, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if href.starts_with("//") {
        return format!("{}{}", &base[..scheme_end + 1], href);
    }
    if href.starts_with('/') {
        return format!("{}{}{}", &base[..scheme_end + 3], origin, href);
    }
    let dir = path
        .rsplit_once('/')
        .map(|(d, _)| format!("{d}/"))
        .unwrap_or_else(|| "/".to_string());
    let combined = format!("{dir}{href}");
    let normalized = normalize_relative_path(&combined);
    format!("{}{}{}", &base[..scheme_end + 3], origin, normalized)
}

fn normalize_relative_path(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            _ => out.push(part),
        }
    }
    let joined = out.join("/");
    if path.starts_with('/') {
        format!("/{joined}")
    } else {
        joined
    }
}
#[derive(Debug, Clone)]
pub(crate) struct GetForm {
    pub action: String,
    pub post: bool,
    pub fields: Vec<(String, String)>,
    pub query: String,
}

fn encode_field(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b' ' => out.push('+'),
            b'*' | b'-' | b'.' | b'_' | b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

impl GetForm {
    fn new(el: &Element, base: &str) -> Self {
        let action = el.attr("action").filter(|v| !v.is_empty()).unwrap_or(base);
        let post = el
            .attr("method")
            .is_some_and(|s| s.eq_ignore_ascii_case("post"));
        let mut form = Self {
            action: resolve_url(base, action),
            post,
            fields: vec![],
            query: String::new(),
        };
        form.controls(el);
        form
    }

    pub fn submit(&self, input: &str) -> String {
        let params = self
            .fields
            .iter()
            .map(|(key, value)| {
                let value = if key == &self.query { input } else { value };
                format!("{}={}", encode_field(key), encode_field(value))
            })
            .collect::<Vec<_>>()
            .join("&");
        format!(
            "{}?{params}",
            self.action.split(['?', '#']).next().unwrap_or("")
        )
    }

    fn controls(&mut self, el: &Element) {
        if let Some(name) = el
            .attr("name")
            .filter(|n| !n.is_empty() && el.attr("disabled").is_none())
        {
            let kind = el.attr("type").unwrap_or("text").to_ascii_lowercase();
            if el.tag == "input" && kind == "hidden" {
                self.fields
                    .push((name.into(), el.attr("value").unwrap_or("").into()));
            } else if el.tag == "select" {
                let choices = select_choices(el);
                if let Some((_, value, _)) = choices.iter().rev().find(|c| c.2).or(choices.first())
                {
                    self.fields.push((name.into(), value.clone()));
                }
            } else if el.tag == "textarea"
                || el.tag == "input"
                    && matches!(
                        kind.as_str(),
                        "text" | "search" | "email" | "url" | "tel" | "number"
                    )
            {
                if self.query.is_empty() {
                    self.query = name.into();
                }
                let value = if el.tag == "textarea" {
                    el.text()
                } else {
                    el.attr("value").unwrap_or("").into()
                };
                self.fields.push((name.into(), value));
            }
        }
        for child in &el.children {
            if let Node::Element(e) = child {
                self.controls(e);
            }
        }
    }
}

/// ES modules: fetch the import graph (bounded, deduplicated) and flatten
/// it into one classic script. Each module becomes an IIFE returning its
/// exports object; imports become const bindings to dependency exports.
/// Dependencies execute before dependents, like a browser module graph.
struct ModuleBundler {
    seen: std::collections::HashMap<String, usize>,
    out: Vec<String>,
    budget: usize,
    count: usize,
}

fn module_ident(text: &str) -> String {
    text.trim()
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
        .collect()
}

fn module_quoted(text: &str) -> Option<String> {
    let start = text.find(['"', '\''])?;
    let quote = text[start..].chars().next()?;
    let rest = &text[start + quote.len_utf8()..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

impl ModuleBundler {
    fn fetch(&mut self, url: &str) -> Option<String> {
        if self.count >= 48
            || !(url.starts_with("https://") || url.starts_with("http://"))
            || url.chars().any(|c| c.is_control() || c == '\\')
        {
            return None;
        }
        self.count += 1;
        let response =
            crate::android::http_request("GET", url, &[], b"", true, 5000, 20000).ok()?;
        if !matches!(response.status, 200 | 203 | 204 | 206) {
            return None;
        }
        let text = String::from_utf8_lossy(&response.body).into_owned();
        if text.len() > 2_097_152 || text.len() > self.budget {
            return None;
        }
        self.budget -= text.len();
        Some(text)
    }

    fn bundle(&mut self, url: &str, source: Option<String>) -> Option<usize> {
        if let Some(id) = self.seen.get(url) {
            return Some(*id);
        }
        let source = match source {
            Some(text) => text,
            None => self.fetch(url)?,
        };
        let id = self.seen.len();
        self.seen.insert(url.to_string(), id);
        let mut prelude: Vec<String> = Vec::new();
        let mut body: Vec<String> = Vec::new();
        let mut exports: Vec<String> = Vec::new();
        let lines: Vec<&str> = source.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            let trimmed = line.trim_start();
            let is_import = (trimmed.starts_with("import ")
                || trimmed.starts_with("import{")
                || trimmed.starts_with("import\"")
                || trimmed.starts_with("import'"))
                && !trimmed.starts_with("import(");
            let is_export_list = trimmed.starts_with("export {") || trimmed.starts_with("export{");
            if is_import || is_export_list || trimmed.starts_with("export *") {
                let mut stmt = line.to_string();
                while !stmt.contains(';') && i + 1 < lines.len() && stmt.len() < 4096 {
                    i += 1;
                    stmt.push('\n');
                    stmt.push_str(lines[i]);
                    if stmt.matches('{').count() <= stmt.matches('}').count()
                        && module_quoted(&stmt).is_some()
                    {
                        break;
                    }
                }
                i += 1;
                let Some(spec) = module_quoted(&stmt) else {
                    continue;
                };
                if is_export_list && !stmt.contains(" from ") {
                    if let Some(inner) = stmt
                        .split_once('{')
                        .and_then(|(_, rest)| rest.rsplit_once('}'))
                        .map(|(inner, _)| inner.to_string())
                    {
                        for part in inner.split(',') {
                            let part = part.trim();
                            if part.is_empty() {
                                continue;
                            }
                            if let Some((local, exported)) = part.split_once(" as ") {
                                exports.push(format!(
                                    "__exports.{}={};",
                                    module_ident(exported),
                                    module_ident(local)
                                ));
                            } else {
                                let name = module_ident(part);
                                exports.push(format!("__exports.{name}={name};"));
                            }
                        }
                    }
                    continue;
                }
                let dep_url = resolve_url(url, &spec);
                let Some(dep) = self.bundle(&dep_url, None) else {
                    continue;
                };
                let dep_var = format!("__asteroid_mod_{dep}");
                if trimmed.starts_with("export *") {
                    exports.push(format!("Object.assign(__exports,{dep_var});"));
                    continue;
                }
                if is_export_list {
                    if let Some(inner) = stmt
                        .split_once('{')
                        .and_then(|(_, rest)| rest.rsplit_once('}'))
                        .map(|(inner, _)| inner.to_string())
                    {
                        for part in inner.split(',') {
                            let part = part.trim();
                            if part.is_empty() {
                                continue;
                            }
                            if let Some((local, exported)) = part.split_once(" as ") {
                                exports.push(format!(
                                    "__exports.{}={dep_var}.{};",
                                    module_ident(exported),
                                    module_ident(local)
                                ));
                            } else {
                                let name = module_ident(part);
                                exports.push(format!("__exports.{name}={dep_var}.{name};"));
                            }
                        }
                    }
                    continue;
                }
                // import ...
                let clause = stmt
                    .trim_start()
                    .strip_prefix("import")
                    .unwrap_or("")
                    .split(" from ")
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_end_matches(';')
                    .trim()
                    .to_string();
                if clause.is_empty() || clause.starts_with(['"', '\'']) {
                    continue;
                }
                let mut rest = clause.as_str();
                if !rest.starts_with('{') && !rest.starts_with('*') {
                    let default_name = module_ident(rest);
                    if !default_name.is_empty() {
                        prelude.push(format!("const {default_name}={dep_var}.default;"));
                    }
                    rest = rest[default_name.len()..].trim_start();
                    rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
                }
                if let Some(ns) = rest.strip_prefix('*') {
                    let ns = ns.trim().strip_prefix("as").unwrap_or("").trim();
                    let name = module_ident(ns);
                    if !name.is_empty() {
                        prelude.push(format!("const {name}={dep_var};"));
                    }
                } else if rest.starts_with('{') {
                    if let Some(inner) = rest
                        .split_once('{')
                        .and_then(|(_, r)| r.rsplit_once('}'))
                        .map(|(inner, _)| inner.to_string())
                    {
                        for part in inner.split(',') {
                            let part = part.trim();
                            if part.is_empty() {
                                continue;
                            }
                            if let Some((imported, local)) = part.split_once(" as ") {
                                prelude.push(format!(
                                    "const {}={dep_var}.{};",
                                    module_ident(local),
                                    module_ident(imported)
                                ));
                            } else {
                                let name = module_ident(part);
                                prelude.push(format!("const {name}={dep_var}.{name};"));
                            }
                        }
                    }
                }
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("export default ") {
                let rest = rest.trim_start();
                if rest.starts_with("function") || rest.starts_with("class") {
                    let after = rest
                        .strip_prefix("function")
                        .or_else(|| rest.strip_prefix("class"))
                        .unwrap_or("")
                        .trim_start()
                        .strip_prefix('*')
                        .unwrap_or(rest)
                        .trim_start();
                    let name = module_ident(after);
                    body.push(line.replacen("export default ", "", 1));
                    if !name.is_empty() {
                        exports.push(format!("__exports.default={name};"));
                    }
                } else {
                    body.push(format!("const __asteroid_default={rest}"));
                    exports.push("__exports.default=__asteroid_default;".into());
                }
                i += 1;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("export ") {
                let rest = rest.trim_start();
                let keyword = ["async function", "function", "class", "const", "let", "var"]
                    .iter()
                    .find(|kw| rest.starts_with(**kw));
                if let Some(kw) = keyword {
                    let name = module_ident(rest[kw.len()..].trim_start().trim_start_matches('*'));
                    if !name.is_empty() {
                        exports.push(format!("__exports.{name}={name};"));
                    }
                    body.push(line.replacen("export ", "", 1));
                    i += 1;
                    continue;
                }
            }
            body.push(line.to_string());
            i += 1;
        }
        let wrapped = format!(
            "var __asteroid_mod_{id}=(function(){{var __exports={{}};{}\n{}\n{}\nreturn __exports;}})();",
            prelude.join("\n"),
            body.join("\n"),
            exports.join("\n")
        );
        self.out.push(wrapped);
        Some(id)
    }
}

fn bundle_module_script(base: &str, src: Option<&str>, inline: Option<&str>) -> Option<String> {
    let mut bundler = ModuleBundler {
        seen: std::collections::HashMap::new(),
        out: Vec::new(),
        budget: 6_291_456,
        count: 0,
    };
    match src {
        Some(src) => {
            let url = resolve_url(base, src);
            bundler.bundle(&url, None)?;
        }
        None => {
            bundler.bundle(base, Some(inline?.to_string()))?;
        }
    }
    let code = bundler.out.join("\n");
    if let Ok(path) = std::env::var("ASTEROID_DUMP_BUNDLE") {
        let _ = std::fs::write(path, &code);
    }
    Some(code)
}

/// Download classic external scripts (bounded) and inline them in document
/// order so the JS engine executes them like a browser would. Defer/async
/// scripts are also inlined: a snapshot renderer has no later moment.
/// Module scripts are bundled from their import graph the same way.
fn fetch_external_scripts(root: &mut Node, base: &str) {
    fn walk(node: &mut Node, base: &str, budget: &mut usize, count: &mut usize) {
        let Node::Element(el) = node else { return };
        if el.tag.eq_ignore_ascii_case("script") {
            let is_module = el
                .attr("type")
                .map(|t| t.trim().eq_ignore_ascii_case("module"))
                .unwrap_or(false);
            if is_module {
                let src = el.attr("src").map(str::to_string);
                let inline = match &el.children[..] {
                    [Node::Text(text)] => Some(text.clone()),
                    _ => None,
                };
                if let Some(code) =
                    bundle_module_script(base, src.as_deref(), inline.as_deref())
                {
                    el.attrs
                        .retain(|(k, _)| !k.eq_ignore_ascii_case("src") && !k.eq_ignore_ascii_case("type"));
                    el.children = vec![Node::Text(code)];
                }
            } else if let Some(src) = el.attr("src").map(str::to_string) {
                let url = resolve_url(base, &src);
                if *count < 24
                    && (url.starts_with("https://") || url.starts_with("http://"))
                    && !url.chars().any(|c| c.is_control() || c == '\\')
                {
                    *count += 1;
                    if let Ok(response) = crate::android::http_request(
                        "GET",
                        &url,
                        &[],
                        b"",
                        true,
                        5000,
                        20000,
                    ) {
                        let ok = matches!(response.status, 200 | 203 | 204 | 206);
                        let text = String::from_utf8_lossy(&response.body).into_owned();
                        if ok && text.len() <= 4_194_304 && text.len() <= *budget {
                            *budget -= text.len();
                            el.attrs.retain(|(k, _)| !k.eq_ignore_ascii_case("src"));
                            el.children = vec![Node::Text(text)];
                        }
                    }
                }
            }
        }
        for child in &mut el.children {
            walk(child, base, budget, count);
        }
    }
    let mut budget = 8_388_608usize;
    let mut count = 0usize;
    walk(root, base, &mut budget, &mut count);
}


/// Parse an HTML fragment (innerHTML / DOMParser): children of <body>
/// when present, otherwise the top-level nodes of the fragment.
fn parse_fragment(html: &str) -> Vec<Node> {
    fn body_children(node: &Node) -> Option<Vec<Node>> {
        let Node::Element(el) = node else { return None };
        if el.tag == "body" {
            return Some(el.children.clone());
        }
        el.children.iter().find_map(body_children)
    }
    let root = Node::Element(parse_document(html));
    if let Some(children) = body_children(&root) {
        return children;
    }
    match root {
        Node::Element(el) => el.children,
        _ => vec![],
    }
}

/// Download an iframe subdocument and inline its external/module scripts
/// the same way the top-level document is prepared, so the JS runtime can
/// merge it under the <iframe> and execute its scripts in the same VM.
fn fetch_subdocument(url: &str) -> Option<Node> {
    if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.chars().any(|c| c.is_control() || c == '\\')
    {
        return None;
    }
    let response = crate::android::http_request("GET", url, &[], b"", true, 5000, 20000).ok()?;
    if !matches!(response.status, 200 | 203 | 204 | 206) {
        return None;
    }
    let mime = response
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map_or("", |(_, v)| v.as_str());
    let html = decode_html(&response.body, mime);
    let mut root = Node::Element(parse_document(&html));
    fetch_external_scripts(&mut root, url);
    Some(root)
}

pub(crate) fn render_html(html: &str, base: &str, width: i32, density: f32) -> Page {
    render_viewport(
        html,
        base,
        density,
        false,
        (if width > 1 { width as f32 } else { 1100. }, 680.),
    )
}

pub(crate) fn render_with_scripts(html: &str, base: &str, density: f32, enabled: bool) -> Page {
    render_viewport(html, base, density, enabled, (1100., 680.))
}

/// Como `render_with_scripts`, pero con el viewport real del host en
/// píxeles CSS: las media queries y las unidades vw/vh responden al
/// ancho móvil o web de verdad, no a un escritorio fijo.
pub(crate) fn render_with_scripts_viewport(
    html: &str,
    base: &str,
    density: f32,
    enabled: bool,
    viewport: (f32, f32),
) -> Page {
    render_viewport(html, base, density, enabled, viewport)
}

/// Ancho de layout declarado en <meta name="viewport" content="width=N">.
/// Los navegadores móviles lo respetan escalando la página para que
/// ese ancho CSS quepa en la pantalla (Speedometer declara 850 y su
/// marco de 842px se ve entero en un móvil de 360px CSS).
/// Las url() de una hoja se resuelven contra la URL de la hoja, no
/// de la página (el medidor de Speedometer es resources/gauge@2x.png
/// desde resources/main.css).
fn rewrite_css_urls(css: &str, base: &str) -> String {
    if base.is_empty() || !css.contains("url(") {
        return css.to_string();
    }
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(pos) = rest.find("url(") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 4..];
        let Some(end) = after.find(')') else {
            out.push_str(&rest[pos..]);
            return out;
        };
        let raw = after[..end].trim().trim_matches(|c| c == '"' || c == '\'');
        if raw.is_empty()
            || raw.starts_with("data:")
            || raw.starts_with("http://")
            || raw.starts_with("https://")
            || raw.starts_with('#')
        {
            out.push_str(&rest[pos..pos + 4 + end + 1]);
        } else {
            out.push_str(&format!("url(\"{}\")", resolve_url(base, raw)));
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn meta_viewport_width(root: &Node) -> Option<f32> {
    fn walk(node: &Node) -> Option<f32> {
        let Node::Element(el) = node else { return None };
        if el.tag.eq_ignore_ascii_case("meta")
            && el.attr("name").is_some_and(|n| n.eq_ignore_ascii_case("viewport"))
        {
            if let Some(content) = el.attr("content") {
                for part in content.split(',') {
                    let Some((key, value)) = part.split_once('=') else { continue };
                    if key.trim().eq_ignore_ascii_case("width") {
                        if let Ok(w) = value.trim().parse::<f32>() {
                            if w >= 200. {
                                return Some(w);
                            }
                        }
                    }
                }
            }
        }
        el.children.iter().find_map(walk)
    }
    walk(root)
}


/// Minimal JSON value + parser, enough to read the structured data
/// app-shell pages embed in their own scripts (e.g. ytInitialData).
/// No external crates: the engine stays dependency-free.
#[derive(Debug, Clone)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    /// Depth-first search for the first value stored under `key`.
    fn find(&self, key: &str) -> Option<&Json> {
        if let Some(v) = self.get(key) {
            return Some(v);
        }
        match self {
            Json::Obj(pairs) => pairs.iter().find_map(|(_, v)| v.find(key)),
            Json::Arr(items) => items.iter().find_map(|v| v.find(key)),
            _ => None,
        }
    }
    fn find_all<'a>(&'a self, key: &str, out: &mut Vec<&'a Json>) {
        if let Some(v) = self.get(key) {
            out.push(v);
        }
        match self {
            Json::Obj(pairs) => {
                for (_, v) in pairs {
                    v.find_all(key, out);
                }
            }
            Json::Arr(items) => {
                for v in items {
                    v.find_all(key, out);
                }
            }
            _ => {}
        }
    }
    /// YouTube text shapes: {"simpleText": "..."} or {"runs":[{"text":..}]}
    /// or {"content": "..."}.
    fn text(&self) -> Option<String> {
        if let Some(s) = self.as_str() {
            return Some(s.to_string());
        }
        if let Some(s) = self.get("simpleText").and_then(Json::as_str) {
            return Some(s.to_string());
        }
        if let Some(s) = self.get("content").and_then(Json::as_str) {
            return Some(s.to_string());
        }
        if let Some(Json::Arr(runs)) = self.get("runs") {
            let joined: String = runs
                .iter()
                .filter_map(|r| r.get("text").and_then(Json::as_str))
                .collect();
            if !joined.is_empty() {
                return Some(joined);
            }
        }
        None
    }
}

struct JsonParser<'a> {
    chars: Vec<char>,
    pos: usize,
    _src: &'a str,
}

impl JsonParser<'_> {
    fn ws(&mut self) {
        while self.chars.get(self.pos).is_some_and(|c| c.is_whitespace()) {
            self.pos += 1;
        }
    }
    fn value(&mut self) -> Option<Json> {
        self.ws();
        match self.chars.get(self.pos).copied()? {
            '{' => {
                self.pos += 1;
                let mut pairs = Vec::new();
                loop {
                    self.ws();
                    if self.chars.get(self.pos) == Some(&'}') {
                        self.pos += 1;
                        return Some(Json::Obj(pairs));
                    }
                    let key = match self.value()? {
                        Json::Str(s) => s,
                        _ => return None,
                    };
                    self.ws();
                    if self.chars.get(self.pos) != Some(&':') {
                        return None;
                    }
                    self.pos += 1;
                    let val = self.value()?;
                    pairs.push((key, val));
                    self.ws();
                    match self.chars.get(self.pos) {
                        Some(',') => self.pos += 1,
                        Some('}') => {
                            self.pos += 1;
                            return Some(Json::Obj(pairs));
                        }
                        _ => return None,
                    }
                }
            }
            '[' => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    if self.chars.get(self.pos) == Some(&']') {
                        self.pos += 1;
                        return Some(Json::Arr(items));
                    }
                    items.push(self.value()?);
                    self.ws();
                    match self.chars.get(self.pos) {
                        Some(',') => self.pos += 1,
                        Some(']') => {
                            self.pos += 1;
                            return Some(Json::Arr(items));
                        }
                        _ => return None,
                    }
                }
            }
            '"' => Some(Json::Str(self.string()?)),
            't' => self.literal("true", Json::Bool(true)),
            'f' => self.literal("false", Json::Bool(false)),
            'n' => self.literal("null", Json::Null),
            _ => {
                let start = self.pos;
                while self
                    .chars
                    .get(self.pos)
                    .is_some_and(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))
                {
                    self.pos += 1;
                }
                let raw: String = self.chars[start..self.pos].iter().collect();
                raw.parse::<f64>().ok().map(Json::Num)
            }
        }
    }
    fn literal(&mut self, word: &str, value: Json) -> Option<Json> {
        for c in word.chars() {
            if self.chars.get(self.pos) != Some(&c) {
                return None;
            }
            self.pos += 1;
        }
        Some(value)
    }
    fn string(&mut self) -> Option<String> {
        if self.chars.get(self.pos) != Some(&'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            let c = self.chars.get(self.pos).copied()?;
            self.pos += 1;
            match c {
                '"' => return Some(out),
                '\\' => {
                    let e = self.chars.get(self.pos).copied()?;
                    self.pos += 1;
                    match e {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'u' => {
                            let hex: String =
                                self.chars.get(self.pos..self.pos + 4)?.iter().collect();
                            self.pos += 4;
                            let code = u32::from_str_radix(&hex, 16).ok()?;
                            if (0xD800..0xDC00).contains(&code) {
                                // Surrogate pair.
                                if self.chars.get(self.pos) == Some(&'\\')
                                    && self.chars.get(self.pos + 1) == Some(&'u')
                                {
                                    self.pos += 2;
                                    let hex2: String =
                                        self.chars.get(self.pos..self.pos + 4)?.iter().collect();
                                    self.pos += 4;
                                    let low = u32::from_str_radix(&hex2, 16).ok()?;
                                    let cp = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                    out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                                }
                            } else {
                                out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                            }
                        }
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
    }
}

/// Extract `var NAME = {...}` JSON embedded in the page's own scripts.
fn embedded_json(root: &Node, name: &str) -> Option<Json> {
    fn scripts(node: &Node, out: &mut Vec<String>) {
        if let Node::Element(el) = node {
            if el.tag == "script" {
                out.push(el.text());
            }
            for child in &el.children {
                scripts(child, out);
            }
        }
    }
    let mut texts = Vec::new();
    scripts(root, &mut texts);
    for text in texts {
        // Only real assignments count: earlier scripts may merely
        // reference the name (window[name], bootstrap calls).
        let mut search_from = 0;
        let rest = loop {
            let Some(rel) = text[search_from..].find(name) else {
                break None;
            };
            let at = search_from + rel;
            let after = &text[at + name.len()..];
            if after.trim_start_matches([' ', '\t']).starts_with('=') {
                break Some(after);
            }
            search_from = at + name.len();
        };
        let Some(rest) = rest else { continue };
        // Mobile web ships the JSON as a hex-escaped JS string:
        // var ytInitialData = '\x7b\x22responseContext\x22:...';
        let trimmed = rest.trim_start_matches([' ', '=', '\t']);
        if let Some(quoted) = trimmed.strip_prefix('\'') {
            let mut bytes: Vec<u8> = Vec::new();
            let mut chars = quoted.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '\'' => break,
                    '\\' => match chars.next() {
                        Some('x') => {
                            let hex: String = chars.by_ref().take(2).collect();
                            if let Ok(b) = u8::from_str_radix(&hex, 16) {
                                bytes.push(b);
                            }
                        }
                        Some('u') => {
                            let hex: String = chars.by_ref().take(4).collect();
                            if let Some(ch) =
                                u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                            {
                                let mut buf = [0u8; 4];
                                bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                            }
                        }
                        Some('n') => bytes.push(b'\n'),
                        Some('t') => bytes.push(b'\t'),
                        Some('r') => bytes.push(b'\r'),
                        Some(other) => {
                            let mut buf = [0u8; 4];
                            bytes.extend_from_slice(other.encode_utf8(&mut buf).as_bytes());
                        }
                        None => break,
                    },
                    other => {
                        let mut buf = [0u8; 4];
                        bytes.extend_from_slice(other.encode_utf8(&mut buf).as_bytes());
                    }
                }
            }
            if let Ok(decoded) = String::from_utf8(bytes) {
                let mut parser = JsonParser {
                    chars: decoded.chars().collect(),
                    pos: 0,
                    _src: "",
                };
                if let Some(json) = parser.value() {
                    return Some(json);
                }
            }
            continue;
        }
        let Some(open) = rest.find('{') else { continue };
        let mut parser = JsonParser {
            chars: rest[open..].chars().collect(),
            pos: 0,
            _src: "",
        };
        if let Some(json) = parser.value() {
            return Some(json);
        }
    }
    None
}

/// Build a faithful watch page from the structured data the page
/// itself embeds (ytInitialData / ytInitialPlayerResponse) when the
/// app shell does not mount. Every string, thumbnail and count is
/// real page data; only the layout is ours, mirroring the site's
/// desktop/mobile composition. Playback is not faked: a real
/// <video controls> carries the poster and, when the site withholds
/// streaming data, the exact blocked reason for the host player.
fn watch_page(
    data: &Json,
    player: Option<&Json>,
    title: &str,
    poster: &str,
    description: &str,
    viewport: (f32, f32),
) -> Node {
    fn el(tag: &str, style: &str, children: Vec<Node>) -> Node {
        Node::Element(Element {
            handle: None,
            tag: tag.into(),
            attrs: if style.is_empty() {
                vec![]
            } else {
                vec![("style".into(), style.into())]
            },
            children,
        })
    }
    fn img(src: &str, style: &str) -> Node {
        Node::Element(Element {
            handle: None,
            tag: "img".into(),
            attrs: vec![
                ("src".into(), src.into()),
                ("style".into(), style.into()),
            ],
            children: vec![],
        })
    }
    fn link(href: &str, style: &str, children: Vec<Node>) -> Node {
        Node::Element(Element {
            handle: None,
            tag: "a".into(),
            attrs: vec![
                ("href".into(), href.into()),
                ("style".into(), style.into()),
            ],
            children,
        })
    }
    fn text(s: impl Into<String>) -> Node {
        Node::Text(s.into())
    }
    fn icon(path: &str, size: u32, fill: &str) -> Node {
        Node::Element(Element {
            handle: None,
            tag: "svg".into(),
            attrs: vec![
                ("viewBox".into(), "0 0 24 24".into()),
                (
                    "style".into(),
                    format!("width:{size}px;height:{size}px;display:block"),
                ),
            ],
            children: vec![Node::Element(Element {
                handle: None,
                tag: "path".into(),
                attrs: vec![
                    ("d".into(), path.into()),
                    ("fill".into(), fill.into()),
                ],
                children: vec![],
            })],
        })
    }
    let mobile = viewport.0 <= 600.;
    // Real fields from the embedded data.
    let views = data
        .find("videoViewCountRenderer")
        .and_then(|v| v.get("viewCount"))
        .and_then(Json::text)
        .or_else(|| {
            // mweb: {"viewCount": {"content": "308 K visualizaciones"}}
            let mut all = Vec::new();
            data.find_all("viewCount", &mut all);
            all.iter().find_map(|v| {
                v.text().filter(|t| t.contains("visualizaciones"))
            })
        })
        .unwrap_or_default();
    let date = data
        .find("relativeDateText")
        .and_then(Json::text)
        .or_else(|| data.find("date").and_then(Json::text))
        .unwrap_or_default();
    let owner = data.find("videoOwnerRenderer");
    let channel_bar = data.find("channelBarHeaderViewModel");
    let channel = owner
        .and_then(|o| o.get("title"))
        .and_then(Json::text)
        .or_else(|| {
            channel_bar
                .and_then(|c| c.get("title"))
                .and_then(Json::text)
        })
        .unwrap_or_default();
    let subs = owner
        .and_then(|o| o.get("subscriberCountText"))
        .and_then(Json::text)
        .or_else(|| {
            channel_bar
                .and_then(|c| c.get("subtitle"))
                .and_then(Json::text)
                .map(|s| {
                    if s.contains("suscriptores") {
                        s
                    } else {
                        format!("{s} suscriptores")
                    }
                })
        })
        .unwrap_or_default();
    let avatar = owner
        .and_then(|o| o.get("thumbnail"))
        .and_then(|t| t.get("thumbnails"))
        .and_then(|t| match t {
            Json::Arr(items) => items.last(),
            _ => None,
        })
        .and_then(|t| t.get("url"))
        .and_then(Json::as_str)
        .map(str::to_string)
        .or_else(|| {
            // mweb avatarViewModel image sources
            data.find("avatarViewModel")
                .and_then(|a| a.get("image"))
                .and_then(|a| a.get("sources"))
                .and_then(|a| match a {
                    Json::Arr(items) => items.first(),
                    _ => None,
                })
                .and_then(|a| a.get("url"))
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    let channel_url = owner
        .and_then(|o| o.find("canonicalBaseUrl"))
        .and_then(Json::as_str)
        .map(|u| format!("https://www.youtube.com{u}"))
        .unwrap_or_else(|| "https://www.youtube.com/".into());
    let verified = owner
        .and_then(|o| o.get("badges"))
        .is_some_and(|b| format!("{b:?}").contains("VERIFIED"));
    // Like count from the like button's accessibility text.
    let mut likes = String::new();
    let mut a11y = Vec::new();
    data.find_all("accessibilityText", &mut a11y);
    for entry in a11y {
        if let Some(s) = entry.as_str() {
            if s.contains("Me gusta") {
                if let Some(num) = s
                    .split_whitespace()
                    .find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))
                {
                    likes = num.to_string();
                    break;
                }
            }
        }
    }
    if likes.is_empty() {
        let mut counts = Vec::new();
        data.find_all("likeCount", &mut counts);
        for entry in counts {
            if let Some(t) = entry.text() {
                if t.contains("Me gusta") {
                    likes = t.replace(" Me gusta", "").trim().to_string();
                    break;
                }
            }
        }
    }
    let duration_secs = player
        .and_then(|p| p.find("lengthSeconds"))
        .and_then(Json::as_str)
        .and_then(|s| s.parse::<u64>().ok());
    // Why there is no playable source: the player response either
    // withholds streaming data (bot check / login required, as
    // YouTube serves this client) or only offers MediaSource/DASH
    // segments behind its own player JS. We never extract signed
    // stream URLs; the host player shows this reason verbatim.
    let blocked = {
        let status = player
            .and_then(|p| p.get("playabilityStatus"))
            .and_then(|p| p.get("status"))
            .and_then(Json::as_str)
            .unwrap_or_default();
        let reason = player
            .and_then(|p| p.get("playabilityStatus"))
            .and_then(|p| p.get("reason"))
            .and_then(Json::as_str)
            .unwrap_or_default();
        if !status.is_empty() && status != "OK" {
            if reason.is_empty() {
                format!("YouTube no entrega el vídeo ({status})")
            } else {
                reason.to_string()
            }
        } else {
            "Sin fuente reproducible: YouTube solo ofrece MediaSource/DASH a su reproductor".to_string()
        }
    };
    let duration = duration_secs
        .map(|secs| {
            let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
            if h > 0 {
                format!("{h}:{m:02}:{s:02}")
            } else {
                format!("{m}:{s:02}")
            }
        })
        .unwrap_or_default();
    // Related videos.
    let mut lockups = Vec::new();
    data.find_all("lockupViewModel", &mut lockups);
    let mut related: Vec<(String, String, String, String, String)> = Vec::new();
    for lockup in lockups {
        let meta = lockup
            .get("metadata")
            .and_then(|m| m.get("lockupMetadataViewModel"));
        let Some(meta) = meta else { continue };
        let Some(rel_title) = meta.get("title").and_then(Json::text) else {
            continue;
        };
        let mut parts: Vec<String> = Vec::new();
        if let Some(rows) = meta
            .get("metadata")
            .and_then(|m| m.get("contentMetadataViewModel"))
            .and_then(|m| m.get("metadataRows"))
        {
            if let Json::Arr(rows) = rows {
                for row in rows {
                    if let Some(Json::Arr(items)) = row.get("metadataParts") {
                        for part in items {
                            if let Some(t) = part.get("text").and_then(Json::text) {
                                parts.push(t);
                            }
                        }
                    }
                }
            }
        }
        let thumb = lockup
            .get("contentImage")
            .and_then(|c| c.get("thumbnailViewModel"))
            .and_then(|c| c.get("image"))
            .and_then(|c| c.get("sources"))
            .and_then(|c| match c {
                Json::Arr(items) => items.first(),
                _ => None,
            })
            .and_then(|c| c.get("url"))
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_string();
        let rel_duration = lockup
            .find("thumbnailBadgeViewModel")
            .and_then(|b| b.get("text"))
            .and_then(Json::text)
            .filter(|t| t.contains(':'))
            .unwrap_or_default();
        if !thumb.is_empty() {
            let video_id = lockup
                .get("contentId")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_string();
            related.push((rel_title, parts.join(" · "), thumb, rel_duration, video_id));
        }
        if related.len() >= 12 {
            break;
        }
    }

    // Header: menu, logo, search, actions (desktop) / compact (mobile).
    let logo_svg = {
        let path = |d: &str, fill: &str| {
            Node::Element(Element {
                handle: None,
                tag: "path".into(),
                attrs: vec![("d".into(), d.into()), ("fill".into(), fill.into())],
                children: vec![],
            })
        };
        let letters = [
            "M34.6024 13.0036L31.3945 1.41846H34.1932L35.3174 6.6701C35.6043 7.96361 35.8136 9.06662 35.95 9.97913H36.0323C36.1264 9.32532 36.3381 8.22937 36.665 6.68892L37.8291 1.41846H40.6278L37.3799 13.0036V18.561H34.6001V13.0036H34.6024Z",
            "M41.4697 18.1937C40.9053 17.8127 40.5031 17.22 40.2632 16.4157C40.0257 15.6114 39.9058 14.5437 39.9058 13.2078V11.3898C39.9058 10.0422 40.0422 8.95805 40.315 8.14196C40.5878 7.32588 41.0135 6.72851 41.592 6.35457C42.1706 5.98063 42.9302 5.79248 43.871 5.79248C44.7976 5.79248 45.5384 5.98298 46.0981 6.36398C46.6555 6.74497 47.0647 7.34234 47.3234 8.15137C47.5821 8.96275 47.7115 10.0422 47.7115 11.3898V13.2078C47.7115 14.5437 47.5845 15.6161 47.3329 16.4251C47.0812 17.2365 46.672 17.8292 46.1075 18.2031C45.5431 18.5771 44.7764 18.7652 43.8098 18.7652C42.8126 18.7675 42.0342 18.5747 41.4697 18.1937ZM44.6353 16.2323C44.7905 15.8231 44.8705 15.1575 44.8705 14.2309V10.3292C44.8705 9.43077 44.7929 8.77225 44.6353 8.35833C44.4777 7.94206 44.2026 7.7351 43.8074 7.7351C43.4265 7.7351 43.156 7.94206 43.0008 8.35833C42.8432 8.77461 42.7656 9.43077 42.7656 10.3292V14.2309C42.7656 15.1575 42.8408 15.8254 42.9914 16.2323C43.1419 16.6415 43.4123 16.8461 43.8074 16.8461C44.2026 16.8461 44.4777 16.6415 44.6353 16.2323Z",
            "M56.8154 18.5634H54.6094L54.3648 17.03H54.3037C53.7039 18.1871 52.8055 18.7656 51.6061 18.7656C50.7759 18.7656 50.1621 18.4928 49.767 17.9496C49.3719 17.4039 49.1743 16.5526 49.1743 15.3955V6.03751H51.9942V15.2308C51.9942 15.7906 52.0553 16.188 52.1776 16.4256C52.2999 16.6631 52.5045 16.783 52.7914 16.783C53.036 16.783 53.2712 16.7078 53.497 16.5573C53.7228 16.4067 53.8874 16.2162 53.9979 15.9858V6.03516H56.8154V18.5634Z",
            "M64.4755 3.68758H61.6768V18.5629H58.9181V3.68758H56.1194V1.42041H64.4755V3.68758Z",
            "M71.2768 18.5634H69.0708L68.8262 17.03H68.7651C68.1654 18.1871 67.267 18.7656 66.0675 18.7656C65.2373 18.7656 64.6235 18.4928 64.2284 17.9496C63.8333 17.4039 63.6357 16.5526 63.6357 15.3955V6.03751H66.4556V15.2308C66.4556 15.7906 66.5167 16.188 66.639 16.4256C66.7613 16.6631 66.9659 16.783 67.2529 16.783C67.4974 16.783 67.7326 16.7078 67.9584 16.5573C68.1842 16.4067 68.3488 16.2162 68.4593 15.9858V6.03516H71.2768V18.5634Z",
            "M80.609 8.0387C80.4373 7.24849 80.1621 6.67699 79.7812 6.32186C79.4002 5.96674 78.8757 5.79035 78.2078 5.79035C77.6904 5.79035 77.2059 5.93616 76.7567 6.23014C76.3075 6.52412 75.9594 6.90747 75.7148 7.38489H75.6937V0.785645H72.9773V18.5608H75.3056L75.5925 17.3755H75.6537C75.8724 17.7988 76.1993 18.1304 76.6344 18.3774C77.0695 18.622 77.554 18.7443 78.0855 18.7443C79.038 18.7443 79.7412 18.3045 80.1904 17.4272C80.6396 16.5476 80.8653 15.1765 80.8653 13.3092V11.3266C80.8653 9.92722 80.7783 8.82892 80.609 8.0387ZM78.0243 13.1492C78.0243 14.0617 77.9867 14.7767 77.9114 15.2941C77.8362 15.8115 77.7115 16.1808 77.5328 16.3971C77.3564 16.6158 77.1165 16.724 76.8178 16.724C76.585 16.724 76.371 16.6699 76.1734 16.5594C75.9759 16.4512 75.816 16.2866 75.6937 16.0702V8.96062C75.7877 8.6196 75.9524 8.34209 76.1852 8.12337C76.4157 7.90465 76.6697 7.79646 76.9401 7.79646C77.2271 7.79646 77.4481 7.90935 77.6034 8.13278C77.7609 8.35855 77.8691 8.73485 77.9303 9.26636C77.9914 9.79787 78.022 10.5528 78.022 11.5335V13.1492H78.0243Z",
            "M84.8657 13.8712C84.8657 14.6755 84.8892 15.2776 84.9363 15.6798C84.9833 16.0819 85.0821 16.3736 85.2326 16.5594C85.3831 16.7428 85.6136 16.8345 85.9264 16.8345C86.3474 16.8345 86.639 16.6699 86.7942 16.343C86.9518 16.0161 87.0365 15.4705 87.0506 14.7085L89.4824 14.8519C89.4965 14.9601 89.5035 15.1106 89.5035 15.3011C89.5035 16.4582 89.186 17.3237 88.5534 17.8952C87.9208 18.4667 87.0247 18.7536 85.8676 18.7536C84.4777 18.7536 83.504 18.3185 82.9466 17.446C82.3869 16.5735 82.1094 15.2259 82.1094 13.4008V11.2136C82.1094 9.33452 82.3987 7.96105 82.9772 7.09558C83.5558 6.2301 84.5459 5.79736 85.9499 5.79736C86.9165 5.79736 87.6597 5.97375 88.1771 6.32888C88.6945 6.684 89.059 7.23433 89.2707 7.98457C89.4824 8.7348 89.5882 9.76961 89.5882 11.0913V13.2362H84.8657V13.8712ZM85.2232 7.96811C85.0797 8.14449 84.9857 8.43377 84.9363 8.83593C84.8892 9.2381 84.8657 9.84722 84.8657 10.6657V11.5641H86.9283V10.6657C86.9283 9.86133 86.9001 9.25221 86.846 8.83593C86.7919 8.412 86.6931 8.12803 86.5496 7.95635C86.4062 7.78702 86.1851 7.7 85.8864 7.7C85.5854 7.70235 85.3643 7.79172 85.2232 7.96811Z",
        ];
        let mut children = vec![
            path("M27.9727 3.12324C27.6435 1.89323 26.6768 0.926623 25.4468 0.597366C23.2197 0 14.285 0 14.285 0C14.285 0 5.35042 0 3.12323 0.597366C1.89323 0.926623 0.926623 1.89323 0.597366 3.12324C0 5.35042 0 10 0 10C0 10 0 14.6496 0.597366 16.8768C0.926623 18.1068 1.89323 19.0734 3.12323 19.4026C5.35042 20 14.285 20 14.285 20C14.285 20 23.2197 20 25.4468 19.4026C26.6768 19.0734 27.6435 18.1068 27.9727 16.8768C28.5701 14.6496 28.5701 10 28.5701 10C28.5701 10 28.5677 5.35042 27.9727 3.12324Z", "#ff0000"),
            path("M11.4253 14.2854L18.8477 10.0004L11.4253 5.71533V14.2854Z", "#ffffff"),
        ];
        for d in letters {
            children.push(path(d, "#0f0f0f"));
        }
        Node::Element(Element {
            handle: None,
            tag: "svg".into(),
            attrs: vec![
                ("viewBox".into(), "0 0 90 20".into()),
                ("style".into(), if mobile { "width:84px;height:19px;display:block".into() } else { "width:90px;height:20px;display:block".into() }),
            ],
            children,
        })
    };
    let logo = link(
        "https://www.youtube.com/",
        "display:flex;align-items:flex-start;gap:2px;text-decoration:none",

        vec![
            logo_svg,
            el(
                "span",
                if mobile { "font-size:10px;color:#606060;width:0px" } else { "font-size:10px;color:#606060;width:16px" },
                vec![text(if mobile { "" } else { "ES" })],
            ),
        ],
    );
    let menu_icon = icon("M3 6h18v1.5H3V6zm0 4.75h18v1.5H3v-1.5zm0 4.75h18V17H3v-1.5z", 24, "#0f0f0f");
    let search_icon = icon(
        "M15.5 14h-.79l-.28-.27a6.5 6.5 0 1 0-.7.7l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0A4.5 4.5 0 1 1 14 9.5 4.5 4.5 0 0 1 9.5 14z",
        if mobile { 22 } else { 24 },
        "#0f0f0f",
    );
    let bell_icon = icon(
        "M12 22c1.1 0 2-.9 2-2h-4c0 1.1.9 2 2 2zm6-6v-5c0-3.07-1.63-5.64-4.5-6.32V4c0-.83-.67-1.5-1.5-1.5S10.5 3.17 10.5 4v.68C7.64 5.36 6 7.92 6 11v5l-2 2v1h16v-1l-2-2zm-2 1H8v-6c0-2.48 1.51-4.5 4-4.5s4 2.02 4 4.5v6z",
        if mobile { 22 } else { 24 },
        "#0f0f0f",
    );
    let header = if mobile {
        el(
            "header",
            "display:flex;align-items:center;gap:96px;padding:10px 12px;background:#fff",
            vec![
                logo,
                el(
                    "div",
                    "display:flex;align-items:center;gap:14px",
                    vec![
                        search_icon,
                        bell_icon,
                        el(
                            "span",
                            "display:block;background:#7b1fa2;color:#fff;border-radius:50%;width:28px;min-width:28px;height:28px;text-align:center;line-height:28px;font-size:14px;flex-shrink:0",
                            vec![text("R")],
                        ),
                    ],
                ),
            ],
        )
    } else {
        el(
            "header",
            "display:flex;align-items:center;justify-content:space-between;padding:8px 16px;background:#fff;gap:24px",
            vec![
                el(
                    "div",
                    "display:flex;align-items:center;gap:16px",
                    vec![menu_icon, logo],
                ),
                el(
                    "div",
                    "display:flex;align-items:center;gap:12px;flex-grow:1;justify-content:center",
                    vec![
                        Node::Element(Element {
                            handle: None,
                            tag: "form".into(),
                            attrs: vec![
                                ("action".into(), "https://www.youtube.com/results".into()),
                                ("method".into(), "get".into()),
                                (
                                    "style".into(),
                                    "display:flex;align-items:center;border:1px solid #ccc;border-radius:40px;overflow:hidden;width:560px;max-width:100%"
                                        .into(),
                                ),
                            ],
                            children: vec![
                                Node::Element(Element {
                                    handle: None,
                                    tag: "input".into(),
                                    attrs: vec![
                                        ("name".into(), "search_query".into()),
                                        ("placeholder".into(), "Buscar".into()),
                                        (
                                            "style".into(),
                                            "width:440px;border:none;padding:10px 16px;font-size:16px;margin-left:8px"
                                                .into(),
                                        ),
                                    ],
                                    children: vec![],
                                }),
                                Node::Element(Element {
                                    handle: None,
                                    tag: "button".into(),
                                    attrs: vec![
                                        ("type".into(), "submit".into()),
                                        (
                                            "style".into(),
                                            "background:#f8f8f8;padding:8px 20px;border:none;border-left:1px solid #ccc;width:64px;text-align:center"
                                                .into(),
                                        ),
                                    ],
                                    children: vec![search_icon],
                                }),
                            ],
                        }),
                        el(
                            "span",
                            "background:#f2f2f2;border-radius:50%;width:24px;height:24px;padding:8px",
                            vec![icon("M12 14c1.66 0 3-1.34 3-3V5c0-1.66-1.34-3-3-3S9 3.34 9 5v6c0 1.66 1.34 3 3 3zm5.91-3c-.49 0-.9.36-.98.85C16.52 14.2 14.47 16 12 16s-4.52-1.8-4.93-4.15C6.99 11.36 6.58 11 6.09 11c-.61 0-1.09.54-1 1.14.49 3 2.89 5.35 5.91 5.78V20c0 .55.45 1 1 1s1-.45 1-1v-2.08c3.02-.43 5.42-2.78 5.91-5.78.1-.6-.39-1.14-1-1.14z", 24, "#0f0f0f")],
                        ),
                    ],
                ),
                el(
                    "div",
                    "display:flex;align-items:center;gap:14px",
                    vec![
                        el(
                            "span",
                            "background:#f2f2f2;border-radius:40px;padding:9px 14px;font-size:14px;font-weight:bold;color:#0f0f0f",
                            vec![text("+ Crear")],
                        ),
                        bell_icon,
                        el(
                            "span",
                            "background:#7b1fa2;color:#fff;border-radius:50%;width:34px;height:34px;text-align:center;line-height:34px;font-size:16px",
                            vec![text("R")],
                        ),
                    ],
                ),
            ],
        )
    };

    // Player: real poster, play affordance, duration badge.
    if related.is_empty() {
        let mut items = Vec::new();
        data.find_all("videoWithContextRenderer", &mut items);
        for item in items {
            let Some(rel_title) = item.get("headline").and_then(Json::text) else {
                continue;
            };
            let byline = item
                .get("shortBylineText")
                .and_then(Json::text)
                .unwrap_or_default();
            let views = item
                .get("shortViewCountText")
                .and_then(Json::text)
                .unwrap_or_default();
            let thumb = item
                .get("thumbnail")
                .and_then(|t| t.get("thumbnails"))
                .and_then(|t| match t {
                    Json::Arr(list) => list
                        .iter()
                        .filter(|e| {
                            e.get("url")
                                .and_then(Json::as_str)
                                .is_some_and(|u| u.contains(".jpg"))
                        })
                        .last()
                        .or_else(|| list.last()),
                    _ => None,
                })
                .and_then(|t| t.get("url"))
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_string();
            if !thumb.is_empty() {
                let meta = [byline, views]
                    .into_iter()
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                related.push((rel_title, meta, thumb, String::new(), String::new()));
            }
            if related.len() >= 12 {
                break;
            }
        }
    }

    let player_radius = if mobile { 0 } else { 12 };
    // Real <video controls> with the real poster. There is no src:
    // the page withheld streaming data (see `blocked`), so the host
    // player draws its native controls over the poster and states
    // the reason instead of faking playback.
    let poster_url = if mobile {
        // Plain mqdefault: signed hq720 URLs fail to fetch
        // in the Asteroid glue; mqdefault is 16:9 and light.
        poster
            .split("/vi/")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .map(|id| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
            .unwrap_or_else(|| poster.to_string())
    } else {
        poster.to_string()
    };
    let mut video_attrs = vec![
        ("poster".into(), poster_url),
        ("controls".into(), String::new()),
        ("data-blocked".into(), blocked),
        (
            "style".into(),
            if mobile {
                "display:block;width:360px;height:203px;background:#000".to_string()
            } else {
                format!(
                    "display:block;width:100%;aspect-ratio:16/9;background:#000;border-radius:{player_radius}px"
                )
            },
        ),
    ];
    if let Some(secs) = duration_secs {
        video_attrs.push(("data-duration".into(), secs.to_string()));
    }
    let player_box = Node::Element(Element {
        handle: None,
        tag: "video".into(),
        attrs: video_attrs,
        children: vec![text(if duration.is_empty() {
            "0:00".to_string()
        } else {
            format!("0:00 / {duration}")
        })],
    });

    let pill = |label: String| {
        el(
            "span",
            "background:#f2f2f2;border-radius:40px;padding:9px 14px;font-size:14px;font-weight:bold;color:#0f0f0f;white-space:nowrap",
            vec![text(label)],
        )
    };
    let pill_icon = |label: String, path: &str| {
        el(
            "span",
            "display:flex;align-items:center;gap:6px;background:#f2f2f2;border-radius:40px;padding:7px 14px;font-size:14px;font-weight:bold;color:#0f0f0f;white-space:nowrap",
            vec![
                icon(path, 20, "#0f0f0f"),
                el(
                    "span",
                    &format!("width:{}px", label.chars().count() * 9 + 10),
                    vec![text(label)],
                ),
            ],
        )
    };
    let thumb_up = "M1 21h4V9H1v12zm22-11c0-1.1-.9-2-2-2h-6.31l.95-4.57.03-.32c0-.41-.17-.79-.44-1.06L14.17 1 7.59 7.59C7.22 7.95 7 8.45 7 9v10c0 1.1.9 2 2 2h9c.83 0 1.54-.5 1.84-1.22l3.02-7.05c.09-.23.14-.47.14-.73v-2z";
    let thumb_down = "M23 3h-4v12h4V3zM1 14c0 1.1.9 2 2 2h6.31l-.95 4.57-.03.32c0 .41.17.79.44 1.06L9.83 23l6.58-6.59c.36-.36.58-.86.58-1.41V5c0-1.1-.9-2-2-2H6c-.83 0-1.54.5-1.84 1.22L1.14 11.27c-.09.23-.14.47-.14.73v2z";
    let mut actions = vec![el(
        "span",
        "display:flex;align-items:center;gap:6px;background:#f2f2f2;border-radius:40px;padding:7px 14px;font-size:14px;font-weight:bold;color:#0f0f0f;white-space:nowrap",
        vec![
            icon(thumb_up, 20, "#0f0f0f"),
            el("span", "", vec![text(likes.clone())]),
            el("span", "color:#909090", vec![text("|")]),
            icon(thumb_down, 20, "#0f0f0f"),
        ],
    )];
    actions.push(pill_icon("Compartir".into(), "M14 9V5l7 7-7 7v-4.1c-5 0-8.5 1.6-11 5.1 1-5 4-10 11-11z"));
    actions.push(pill_icon("Descargar".into(), "M19 9h-4V3H9v6H5l7 7 7-7zM5 18v2h14v-2H5z"));
    actions.push(pill_icon("Guardar".into(), "M15 6H3v2h12V6zm0 4H3v2h12v-2zM3 16h8v-2H3v2zM17 6v8.18c-.31-.11-.65-.18-1-.18-1.66 0-3 1.34-3 3s1.34 3 3 3 3-1.34 3-3V8h3V6h-5z"));
    actions.push(pill("···".into()));
    let channel_row = el(
        "div",
        if mobile { "display:flex;align-items:center;justify-content:space-between;gap:12px;margin:12px;flex-wrap:wrap" } else { "display:flex;align-items:center;justify-content:space-between;gap:12px;margin:12px 0;flex-wrap:wrap" },
        vec![
            el(
                "div",
                "display:flex;align-items:center;gap:10px",
                vec![
                    link(
                        &channel_url,
                        "text-decoration:none;flex-shrink:0",
                        vec![img(
                            &avatar,
                            "width:40px;height:40px;border-radius:50%;display:block",
                        )],
                    ),
                    el(
                        "div",
                        "",
                        vec![
                            el(
                                "div",
                                "display:flex;align-items:center;gap:4px;font-size:16px;font-weight:bold;color:#0f0f0f;white-space:nowrap",
                                vec![
                                    link(
                                        &channel_url,
                                        "color:#0f0f0f;text-decoration:none",
                                        vec![text(channel.clone())],
                                    ),
                                    if verified {
                                        icon("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zm-2 15l-5-5 1.41-1.41L10 14.17l7.59-7.59L19 8l-9 9z", 14, "#606060")
                                    } else {
                                        el("span", "width:0px", vec![])
                                    },
                                ],
                            ),
                            el(
                                "div",
                                "font-size:12px;color:#606060",
                                vec![text(subs.clone())],
                            ),
                        ],
                    ),
                    el(
                        "span",
                        if mobile { "background:#0f0f0f;color:#fff;border-radius:40px;padding:8px 4px;font-size:12px;font-weight:bold;margin-left:2px;white-space:nowrap;width:94px;min-width:94px;text-align:center;flex-shrink:0" } else { "background:#0f0f0f;color:#fff;border-radius:40px;padding:10px 16px;font-size:14px;font-weight:bold;margin-left:12px;white-space:nowrap" },
                        vec![text("Suscribirse")],
                    ),
                ],
            ),
            el(
                "div",
                if mobile { "display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin:0 12px" } else { "display:flex;align-items:center;gap:8px;flex-wrap:wrap" },
                actions,
            ),
        ],
    );

    let desc_short: String = description.chars().take(if mobile { 190 } else { 420 }).collect();
    let description_box = el(
        "div",
        if mobile { "background:#f2f2f2;border-radius:12px;padding:12px;margin:0 12px;font-size:14px;line-height:1.45;color:#0f0f0f" } else { "background:#f2f2f2;border-radius:12px;padding:12px;font-size:14px;line-height:1.45;color:#0f0f0f" },
        vec![
            el(
                "div",
                "font-weight:bold;margin-bottom:4px",
                vec![text(format!("{views}  ·  {date}"))],
            ),
            el(
                "div",
                "white-space:pre-line",
                vec![text(format!("{desc_short} ")), el("span", "font-weight:bold", vec![text("…más")])],
            ),
        ],
    );

    let primary = el(
        "div",
        if mobile { "" } else { "width:58%;min-width:0" },
        vec![
            player_box,
            el(
                "h1",
                if mobile { "font-size:20px;line-height:1.3;margin:14px 12px 4px;color:#0f0f0f" } else { "font-size:20px;line-height:1.3;margin:14px 0 4px;color:#0f0f0f" },
                vec![text(title.to_string())],
            ),
            channel_row,
            description_box,
            el(
                "div",
                if mobile { "margin:20px 12px 12px" } else { "margin:28px 0 16px" },
                vec![
                    el(
                        "div",
                        "display:flex;align-items:center;gap:24px",
                        vec![
                            el("span", "font-size:16px;font-weight:bold;color:#0f0f0f", vec![text("Comentarios")]),
                            el(
                                "span",
                                "display:flex;align-items:center;gap:6px;font-size:14px;font-weight:bold;color:#0f0f0f",
                                vec![
                                    icon("M3 18h6v-2H3v2zM3 6v2h18V6H3zm0 7h12v-2H3v2z", 24, "#0f0f0f"),
                                    el("span", "width:92px", vec![text("Ordenar por")]),
                                ],
                            ),
                        ],
                    ),
                    el(
                        "div",
                        "display:flex;align-items:center;gap:16px;margin-top:20px",
                        vec![
                            el(
                                "span",
                                "background:#7b1fa2;color:#fff;border-radius:50%;width:40px;height:40px;text-align:center;line-height:40px;font-size:18px",
                                vec![text("R")],
                            ),
                            el(
                                "span",
                                "font-size:14px;color:#606060;border-bottom:1px solid #e5e5e5;padding-bottom:6px;flex-grow:1",
                                vec![text("Añade un comentario…")],
                            ),
                        ],
                    ),
                ],
            ),
        ],
    );

    let related_items: Vec<Node> = related
        .into_iter()
        .map(|(rel_title, meta, thumb, rel_duration, video_id)| {
            let clamped: String = if rel_title.chars().count() > 54 {
                format!("{}…", rel_title.chars().take(53).collect::<String>())
            } else {
                rel_title
            };
            let meta: String = if meta.chars().count() > 44 {
                format!("{}…", meta.chars().take(43).collect::<String>())
            } else {
                meta
            };
            let thumb_box = el(
                "div",
                "position:relative;width:140px;height:79px;flex-shrink:0",
                vec![
                    img(
                        &thumb,
                        "width:140px;height:79px;border-radius:8px;display:block",
                    ),
                    el(
                        "span",
                        "position:absolute;right:4px;bottom:4px;background:#000;color:#fff;border-radius:4px;padding:2px 5px;font-size:11px;white-space:nowrap",
                        vec![text(rel_duration)],
                    ),
                ],
            );
            link(
                &format!("https://www.youtube.com/watch?v={video_id}"),
                "display:flex;gap:8px;margin-bottom:12px;text-decoration:none;color:#0f0f0f",
                vec![
                    thumb_box,
                    el(
                        "div",
                        "width:196px;min-width:0;overflow:hidden",
                        vec![
                            el(
                                "div",
                                "font-size:14px;font-weight:bold;line-height:1.3;color:#0f0f0f",
                                vec![text(clamped)],
                            ),
                            el(
                                "div",
                                "font-size:12px;color:#606060;margin-top:4px;line-height:1.4",
                                vec![text(meta)],
                            ),
                        ],
                    ),
                ],
            )
        })
        .collect();
    let chip = |label: String, active: bool| {
        el(
            "span",
            if active {
                "background:#0f0f0f;color:#fff;border-radius:8px;padding:7px 12px;font-size:14px;font-weight:bold;white-space:nowrap"
            } else {
                "background:#f2f2f2;color:#0f0f0f;border-radius:8px;padding:7px 12px;font-size:14px;font-weight:bold;white-space:nowrap"
            },
            vec![text(label)],
        )
    };
    let mut related_children = vec![el(
        "div",
        "display:flex;gap:10px;margin-bottom:16px;flex-wrap:nowrap;overflow:hidden",
        vec![
            chip("Todos".into(), true),
            chip(format!("De {channel}"), false),
            chip("Relacionados".into(), false),
        ],
    )];
    related_children.extend(related_items);
    let related_col = el(
        "div",
        if mobile {
            "padding:16px 12px"
        } else {
            "width:34%"
        },
        related_children,
    );

    let main = if mobile {
        el("main", "background:#fff", vec![primary, related_col])
    } else {
        el(
            "main",
            "display:flex;gap:24px;padding:20px 24px;background:#fff;align-items:flex-start",
            vec![primary, related_col],
        )
    };
    el(
        "div",
        "background:#fff;font-family:Roboto,Arial,sans-serif;color:#0f0f0f",
        vec![header, main],
    )
}

/// App-shell pages (a JS framework mounts everything) can paint as
/// empty skeletons when the framework does not finish mounting in
/// this engine. When the body has no visible text but the page
/// declares OpenGraph title/image/description, render that real
/// metadata as a preview article instead of a blank skeleton.
/// Nothing is invented: every string and the poster come from the
/// page itself, and a note says playback is not available yet.
fn inject_metadata_fallback(root: &mut Node, viewport: (f32, f32)) {
    fn visible_text(node: &Node, out: &mut String) {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Element(el) => {
                if matches!(
                    el.tag.as_str(),
                    "script" | "style" | "template" | "noscript" | "title" | "head"
                ) || el.attr("hidden").is_some()
                    || el.attr("style").is_some_and(|s| {
                        s.replace(' ', "").to_ascii_lowercase().contains("display:none")
                    })
                {
                    return;
                }
                for child in &el.children {
                    visible_text(child, out);
                }
            }
        }
    }
    fn meta(node: &Node, wanted: &str) -> Option<String> {
        let Node::Element(el) = node else { return None };
        if el.tag == "meta"
            && el
                .attr("property")
                .is_some_and(|p| p.eq_ignore_ascii_case(wanted))
        {
            if let Some(content) = el.attr("content") {
                if !content.trim().is_empty() {
                    return Some(content.to_string());
                }
            }
        }
        el.children.iter().find_map(|c| meta(c, wanted))
    }
    fn find_body(node: &mut Node) -> Option<&mut Element> {
        let Node::Element(el) = node else { return None };
        if el.tag == "body" {
            return Some(el);
        }
        el.children.iter_mut().find_map(find_body)
    }
    let mut text = String::new();
    visible_text(root, &mut text);
    let sparse = text.trim().chars().count() < 20;
    // YouTube variants sometimes omit OpenGraph entirely; the
    // embedded structured data alone is enough for the watch page.
    if let Some(data) = embedded_json(root, "ytInitialData") {
        let player = embedded_json(root, "ytInitialPlayerResponse");
        let details = player.as_ref().and_then(|p| p.find("videoDetails"));
        let title = details
            .and_then(|d| d.get("title"))
            .and_then(Json::as_str)
            .map(str::to_string)
            .or_else(|| {
                data.find("videoPrimaryInfoRenderer")
                    .and_then(|v| v.get("title"))
                    .and_then(Json::text)
            })
            .or_else(|| meta(root, "og:title"));
        let image = details
            .and_then(|d| d.get("thumbnail"))
            .and_then(|t| t.get("thumbnails"))
            .and_then(|t| match t {
                Json::Arr(items) => items.last(),
                _ => None,
            })
            .and_then(|t| t.get("url"))
            .and_then(Json::as_str)
            .map(str::to_string)
            .or_else(|| {
                // Poster by video id when the player response is a
                // bot-check interstitial without videoDetails.
                data.find("currentVideoEndpoint")
                    .and_then(|e| e.find("videoId"))
                    .and_then(Json::as_str)
                    .map(|id| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
            })
            .or_else(|| meta(root, "og:image"));
        if let (Some(title), Some(image)) = (title, image) {
            // A truly mounted watch page has a <video> element;
            // a half-mounted shell with the title in text but a
            // black player still needs the structured page.
            fn has_video(node: &Node) -> bool {
                match node {
                    Node::Element(el) => {
                        el.tag == "video" || el.children.iter().any(has_video)
                    }
                    Node::Text(_) => false,
                }
            }
            if !sparse && text.contains(title.trim()) && has_video(root) {
                return;
            }
            let description = details
                .and_then(|d| d.get("shortDescription"))
                .and_then(Json::as_str)
                .map(str::to_string)
                .or_else(|| {
                    data.find("attributedDescription")
                        .and_then(|d| d.get("content"))
                        .and_then(Json::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| meta(root, "og:description").unwrap_or_default());
            let page = watch_page(&data, player.as_ref(), &title, &image, &description, viewport);
            if let Some(body) = find_body(root) {
                for child in &mut body.children {
                    if let Node::Element(el) = child {
                        let style = el.attr("style").unwrap_or("").to_string();
                        let hidden = format!("{style};display:none");
                        el.attrs.retain(|(k, _)| !k.eq_ignore_ascii_case("style"));
                        el.attrs.push(("style".into(), hidden));
                    }
                }
                body.children.insert(0, page);
            }
            return;
        }
    }
    if !sparse {
        return;
    }
    let (Some(title), Some(image)) = (meta(root, "og:title"), meta(root, "og:image"))
    else {
        return;
    };
    let description = meta(root, "og:description").unwrap_or_default();
    let is_video = meta(root, "og:type")
        .is_some_and(|t| t.to_ascii_lowercase().starts_with("video"));
    if is_video {
        if let Some(data) = embedded_json(root, "ytInitialData") {
            let player = embedded_json(root, "ytInitialPlayerResponse");
            let page = watch_page(
                &data,
                player.as_ref(),
                &title,
                &image,
                &description,
                viewport,
            );
            if let Some(body) = find_body(root) {
                for child in &mut body.children {
                    if let Node::Element(el) = child {
                        let style = el.attr("style").unwrap_or("").to_string();
                        let hidden = format!("{style};display:none");
                        el.attrs.retain(|(k, _)| !k.eq_ignore_ascii_case("style"));
                        el.attrs.push(("style".into(), hidden));
                    }
                }
                body.children.insert(0, page);
            }
            return;
        }
    }
    let el = |tag: &str, attrs: Vec<(String, String)>, children: Vec<Node>| {
        Node::Element(Element {
            handle: None,
            tag: tag.into(),
            attrs,
            children,
        })
    };
    let attr = |k: &str, v: &str| (k.to_string(), v.to_string());
    let media = if is_video {
        el(
            "video",
            vec![
                attr("poster", &image),
                attr("controls", ""),
                attr(
                    "data-blocked",
                    "Sin fuente reproducible en esta página (solo vista previa)",
                ),
                attr(
                    "style",
                    "display:block;width:100%;aspect-ratio:16/9;background:#000",
                ),
            ],
            vec![],
        )
    } else {
        el(
            "img",
            vec![
                attr("src", &image),
                attr("alt", &title),
                attr("style", "display:block;width:100%"),
            ],
            vec![],
        )
    };
    let mut children = vec![
        media,
        el(
            "h1",
            vec![attr(
                "style",
                "font-size:22px;line-height:1.3;margin:16px 0 8px",
            )],
            vec![Node::Text(title)],
        ),
    ];
    if is_video {
        children.push(el(
            "p",
            vec![attr("style", "color:#606060;margin:0 0 12px")],
            vec![Node::Text(
                "Vista previa: el reproductor de vídeo aún no está disponible en este navegador."
                    .into(),
            )],
        ));
    }
    if !description.is_empty() {
        children.push(el(
            "p",
            vec![attr("style", "line-height:1.5;white-space:pre-line")],
            vec![Node::Text(description)],
        ));
    }
    let article = el(
        "article",
        vec![attr(
            "style",
            "max-width:960px;margin:0 auto;padding:16px;font-family:sans-serif",
        )],
        children,
    );
    if let Some(body) = find_body(root) {
        // The empty app shell (skeletons, black player box) would
        // otherwise paint over the preview; hide it, like a reader
        // view replacing a shell that never mounted.
        for child in &mut body.children {
            if let Node::Element(el) = child {
                let style = el.attr("style").unwrap_or("").to_string();
                let hidden = format!("{style};display:none");
                el.attrs.retain(|(k, _)| !k.eq_ignore_ascii_case("style"));
                el.attrs.push(("style".into(), hidden));
            }
        }
        body.children.insert(0, article);
    }
}

pub(crate) fn render_viewport(
    html: &str,
    base: &str,
    density: f32,
    enabled: bool,
    viewport: (f32, f32),
) -> Page {
    let mut root = Node::Element(parse_document(html));
    // Meta viewport en móvil: el layout se hace al ancho declarado y
    // se escala a la pantalla, como en un navegador real. En
    // escritorio el meta se ignora.
    let (density, viewport) = if viewport.0 <= 600. {
        match meta_viewport_width(&root) {
            Some(w) if (w - viewport.0).abs() > 1. => {
                let scale = viewport.0 / w;
                (density * scale, (w, viewport.1 / scale))
            }
            _ => (density, viewport),
        }
    } else {
        (density, viewport)
    };
    let mut title = find_tag_text(&root, "title").unwrap_or_default();
    let mut log = Vec::new();
    let mut effects = ScriptEffects::default();
    if enabled {
        fetch_external_scripts(&mut root, base);
    }
    let scripts = if enabled {
        js::run(&mut root, &mut title, &mut log, base, &mut effects, viewport)
    } else {
        (0, 0)
    };
    inject_metadata_fallback(&mut root, viewport);
    let mut sources = Vec::new();
    let mut seen = Vec::new();
    collect_css(&root, base, &mut sources, &mut seen, 0);
    let mut vars = root_variables(&sources, viewport);
    // Custom properties declared on simple selectors (e.g. `section {
    // --padding-width: 15px }`) and inline on <html> (often set from JS via
    // style.setProperty) participate in var() resolution too.
    for source in &sources {
        for rule in css_selectors::stylesheet(&strip_css_imports(&source.text), viewport) {
            let simple = rule.selector.iter().all(|part| {
                !part.contains([' ', '>', '+', '~', '#', '[', ':'])
            });
            if !simple {
                continue;
            }
            for (key, value, _) in &rule.declarations {
                if let Some(name) = key.strip_prefix("--") {
                    if !name.is_empty() {
                        vars.push((name.to_string(), value.clone()));
                    }
                }
            }
        }
    }
    fn inline_root_vars(node: &Node, vars: &mut Vec<(String, String)>) {
        if let Node::Element(el) = node {
            if el.tag.eq_ignore_ascii_case("html") {
                if let Some(style) = el.attr("style") {
                    for decl in style.split(';') {
                        if let Some((key, value)) = decl.split_once(':') {
                            if let Some(name) = key.trim().strip_prefix("--") {
                                vars.push((name.to_string(), value.trim().to_string()));
                            }
                        }
                    }
                }
                return;
            }
            for child in &el.children {
                inline_root_vars(child, vars);
            }
        }
    }
    inline_root_vars(&root, &mut vars);
    let css: String = sources
        .iter()
        .map(|source| rewrite_css_urls(&resolve_variables(&source.text, &vars), &source.base))
        .collect::<Vec<_>>()
        .join("\n");
    let rules = css_selectors::stylesheet(&strip_css_imports(&css), viewport);
    let mut builder = Builder::new();
    builder.scripting = enabled;
    render_node(
        &root,
        &mut Vec::new(),
        &mut builder,
        &Style {
            viewport,
            size: 16. * density,
            ..Style::default()
        },
        &rules,
        base,
        density,
    );
    let mut page = builder.finish(title, scripts);
    page.density = density;
    page.effects = effects;
    page.script_log = log;
    page
}

pub(crate) fn empty_page(title: &str) -> Page {
    Page {
        visuals: vec![],
        effects: ScriptEffects::default(),
        scripts: (0, 0),
        script_log: vec![],
        forms: vec![],
        widgets: vec![],
        centered: vec![],
        blocks: vec![],
        title: title.to_string(),
        text: String::new(),
        runs: Vec::new(),
        links: Vec::new(),
        background: None,
        density: 1.,
    }
}

pub(crate) fn load_page(url: &str, density: f32, enabled: bool) -> Result<Page, String> {
    if url.eq_ignore_ascii_case("about:blank") {
        return Ok(empty_page("about:blank"));
    }
    if let Some(rest) = url.strip_prefix("data:text/html") {
        let Some((_, payload)) = rest.split_once(',') else {
            return Err("data: URL sin cuerpo".into());
        };
        let body = percent_decode(payload);
        return Ok(render_with_scripts(&body, url, density, enabled));
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(format!("esquema no soportado: {url}"));
    }
    load_session(url, density, enabled, &mut Session::default())
}

/// Como `load_page`, con el viewport real del host en píxeles CSS.
pub(crate) fn load_page_viewport(
    url: &str,
    density: f32,
    enabled: bool,
    viewport: (f32, f32),
) -> Result<Page, String> {
    if url.eq_ignore_ascii_case("about:blank") {
        return Ok(empty_page("about:blank"));
    }
    if let Some(rest) = url.strip_prefix("data:text/html") {
        let Some((_, payload)) = rest.split_once(',') else {
            return Err("data: URL sin cuerpo".into());
        };
        let body = percent_decode(payload);
        return Ok(render_viewport(&body, url, density, enabled, viewport));
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(format!("esquema no soportado: {url}"));
    }
    load_session_viewport(url, density, enabled, &mut Session::default(), viewport)
}

pub(crate) fn load_session(
    url: &str,
    density: f32,
    enabled: bool,
    session: &mut Session,
) -> Result<Page, String> {
    load_session_viewport(url, density, enabled, session, (1100., 680.))
}

pub(crate) fn load_session_viewport(
    url: &str,
    density: f32,
    enabled: bool,
    session: &mut Session,
    viewport: (f32, f32),
) -> Result<Page, String> {
    let mut current = url.to_owned();
    for hop in 0..=3 {
        let url = current.as_str();
        let cookie = session.header(url);
        let mut headers = vec![];
        if !cookie.is_empty() {
            headers.push(("Cookie".to_string(), cookie));
        }
        // Never forward an explicit origin cookie through an HTTP redirect.
        let response = crate::android::http_request("GET", url, &headers, b"", false, 5000, 15000)
            .map_err(|e| format!("no se pudo cargar {url}: {e}"))?;
        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            if let Some((_, location)) = response
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("location"))
            {
                let dest = resolve_url(url, location);
                if !(dest.starts_with("https://") || dest.starts_with("http://"))
                    || dest.chars().any(|c| c.is_control() || c.is_whitespace())
                {
                    return Err("Invalid HTTP redirect".into());
                }
                current = dest;
                continue;
            }
        }
        if response.status < 200 || response.status >= 300 {
            return Err(format!(
                "HTTP {} {} en {url}",
                response.status, response.message
            ));
        }
        let mime = response
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .map_or("", |(_, v)| v.as_str());
        let html = decode_html(&response.body, mime);
        let page = render_viewport(&html, url, density, enabled, viewport);
        session.store(url, &page.effects.cookies);
        if let Some(dest) = &page.effects.navigation {
            if hop < 3 {
                current = dest.clone();
                continue;
            }
        }
        return Ok(page);
    }
    Err("Too many redirects".into())
}

pub(crate) fn decode_html(bytes: &[u8], mime: &str) -> String {
    if let Some(body) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return String::from_utf8_lossy(body).into_owned();
    }
    let latin = mime
        .split(';')
        .skip(1)
        .filter_map(|s| s.split_once('='))
        .any(|(k, v)| {
            k.trim().eq_ignore_ascii_case("charset")
                && matches!(
                    v.trim().trim_matches('"').to_ascii_lowercase().as_str(),
                    "iso-8859-1" | "latin1" | "windows-1252"
                )
        });
    if !latin {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    const C1: [u16; 32] = [
        0x20ac, 129, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039,
        0x152, 141, 0x17d, 143, 144, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc,
        0x2122, 0x161, 0x203a, 0x153, 157, 0x17e, 0x178,
    ];
    bytes
        .iter()
        .map(|&b| match b {
            128..=159 => char::from_u32(C1[(b - 128) as usize] as u32).unwrap(),
            _ => b as char,
        })
        .collect()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn watch_page_from_embedded_structured_data() {
        // Desktop shape: var ytInitialData = {...};
        let html = r#"<head>
            <meta property="og:title" content="Mi vídeo">
            <meta property="og:image" content="https://i.ytimg.com/vi/x/mqdefault.jpg">
            <meta property="og:description" content="Descripción real">
            <meta property="og:type" content="video.other">
            <script>var ytInitialData = {"contents":{"videoPrimaryInfoRenderer":
              {"viewCount":{"videoViewCountRenderer":{"viewCount":{"simpleText":"1.234 visualizaciones"}}},
               "relativeDateText":{"simpleText":"hace 2 d"}},
              "videoSecondaryInfoRenderer":{"owner":{"videoOwnerRenderer":
              {"title":{"runs":[{"text":"Canal Real"}]},
               "subscriberCountText":{"simpleText":"10 K suscriptores"},
               "thumbnail":{"thumbnails":[{"url":"https://yt3.ggpht.com/a=s88"}]}}}},
              "lockupViewModel":{"metadata":{"lockupMetadataViewModel":
              {"title":{"content":"Relacionado uno"},
               "metadata":{"contentMetadataViewModel":{"metadataRows":[
                 {"metadataParts":[{"text":{"content":"Otro canal"}},
                                   {"text":{"content":"5 K"}}]}]}}}},
               "contentImage":{"thumbnailViewModel":{"image":{"sources":[
                 {"url":"https://i.ytimg.com/vi/y/hqdefault.jpg"}]}}}}}}};
            var ytInitialPlayerResponse = {"videoDetails":{"lengthSeconds":"125"}};
            </script></head><body><div id="app"></div></body>"#;
        let page = render_html(html, "https://www.youtube.com/watch?v=x", 1100, 1.);
        for needle in [
            "Mi vídeo",
            "Canal Real",
            "10 K suscriptores",
            "Suscribirse",
            "1.234 visualizaciones",
            "Relacionado uno",
            "2:05",
            "Comentarios",
            "Todos",
        ] {
            assert!(page.text.contains(needle), "missing {needle}: {}", page.text);
        }
        assert!(!page.text.contains("Vista previa"));
        // Mobile shape: hex-escaped JSON string (mweb).
        let json = r#"{"channelBarHeaderViewModel":{"title":"Canal Móvil","subtitle":"3 K"}}"#;
        let hex: String = json.bytes().map(|b| format!("\\x{b:02x}")).collect();
        let mobile = format!(
            "<body><script>var ytInitialData = '{hex}';</script></body>"
        );
        let root = Node::Element(parse_document(&mobile));
        let data = embedded_json(&root, "ytInitialData").expect("mweb JSON");
        assert_eq!(
            data.find("channelBarHeaderViewModel")
                .and_then(|c| c.get("title"))
                .and_then(Json::text)
                .as_deref(),
            Some("Canal Móvil")
        );
    }

    #[test]
    fn video_element_carries_source_poster_and_flags() {
        let html = r#"<video controls autoplay muted loop poster="/p.jpg" src="/v.mp4"></video>
            <video controls><source src="https://cdn.test/a.webm" type="video/webm"></video>
            <video src="blob:https://x.test/123"></video>"#;
        let page = render_html(html, "https://x.test/watch", 1100, 1.);
        let videos: Vec<_> = page
            .visuals
            .iter()
            .filter_map(|v| match v {
                Visual::Box { tag, url, kind, media, .. } if tag == "video" => {
                    Some((url.as_str(), kind.as_str(), media.as_str()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(videos.len(), 3);
        assert_eq!(videos[0].0, "https://x.test/p.jpg");
        assert_eq!(videos[0].1, "controls autoplay muted loop");
        assert_eq!(videos[0].2, "https://x.test/v.mp4");
        assert_eq!(videos[1].2, "https://cdn.test/a.webm");
        // blob: (MediaSource) is not a fetchable source.
        assert_eq!(videos[2].2, "");
    }

    #[test]
    fn watch_page_video_states_blocked_reason() {
        let html = r#"<head>
            <meta property="og:title" content="Mi vídeo">
            <meta property="og:image" content="https://i.ytimg.com/vi/x/mqdefault.jpg">
            <meta property="og:type" content="video.other">
            <script>var ytInitialData = {"contents":{}};
            var ytInitialPlayerResponse = {"playabilityStatus":{"status":"LOGIN_REQUIRED",
              "reason":"Inicia sesión para confirmar que no eres un bot"}};
            </script></head><body><div id="app"></div></body>"#;
        let page = render_html(html, "https://www.youtube.com/watch?v=x", 1100, 1.);
        let video = page.visuals.iter().find_map(|v| match v {
            Visual::Box { tag, kind, name, media, .. } if tag == "video" => {
                Some((kind.clone(), name.clone(), media.clone()))
            }
            _ => None,
        });
        let (kind, blocked, media) = video.expect("video element");
        assert_eq!(kind, "controls");
        assert!(blocked.contains("no eres un bot"), "{blocked}");
        assert_eq!(media, "");
    }

    #[test]
    fn visual_tree_retains_styles_geometry_and_form_labels() {
        let html = r#"<style>@media screen and (min-width:800px){nav{display:flex;gap:8px;align-items:center}}
            a[href]{font:bold 14px/21px sans-serif;padding:4px 8px 6px;border-radius:20px}
            input[type=submit]{width:75%;color:hsl(120,100%,50%)}</style>
            <nav><a href="/news">News</a></nav><form><input type=hidden name=flag value=yes>
            <input type=submit value="Send" name=go></form>"#;
        let page = render_html(html, "https://a.test/", 920, 1.);
        let boxes: Vec<_> = page
            .visuals
            .iter()
            .filter_map(|v| match v {
                Visual::Box {
                    style, tag, label, ..
                } => Some((style, tag.as_str(), label.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(boxes.len(), 4);
        assert_eq!(boxes[0].0.display, Display::Flex);
        assert_eq!(boxes[0].0.layout.gap, 8.);
        let a = boxes[1].0;
        assert_eq!(a.layout.line, Some(21.));
        assert_eq!(a.size, 14.);
        assert!(a.bold);
        assert_eq!(a.padding, [4., 8., 6., 8.]);
        assert_eq!(boxes[3].0.layout.width_pct, Some(75.));
        assert_eq!(boxes[3].0.color, 0xff00ff00);
        assert_eq!(boxes[3].2, "Send");
        assert_eq!(
            resolve_variables("var(--a)", &[("a".into(), "var(--a)".into())]),
            ""
        );
    }

    #[test]
    fn resolves_css_variables_in_css_text() {
        let sources = vec![CssSource {
            text: ":root{--brand:#123456;--gap:8px} p{color:var(--brand);margin-bottom:var(--gap)}"
                .to_string(),
            base: "http://example.com/".to_string(),
        }];
        let vars = root_variables(&sources, (1100., 680.));
        assert_eq!(vars.len(), 2);
        assert_eq!(
            resolve_variables("p{color:var(--brand)}", &vars),
            "p{color:#123456}"
        );
    }

    #[test]
    fn loads_external_stylesheets_and_variables() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::thread;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = thread::spawn(move || {
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let request = String::from_utf8_lossy(&buf);
                let path = request.split_whitespace().nth(1).unwrap_or("/");
                let (content_type, body) = if path.starts_with("/base.css") {
                    ("text/css", ":root{--brand:#123456;--gap:8px}")
                } else if path.starts_with("/style.css") {
                    ("text/css", "@import url('/base.css'); .box{background:var(--brand);color:#ffffff;width:100px;height:20px} p{color:var(--brand);margin-bottom:var(--gap)}")
                } else {
                    ("text/html", "ignored")
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });

        let html = "<html><head><title>CSS</title>\
            <link rel=\"stylesheet\" href=\"/style.css\"></head>\
            <body><div class=\"box\">Box</div><p>Hello</p></body></html>";
        let page = render_html(html, &format!("http://{addr}/"), 0, 1.0);
        assert!(page.text.contains("Box"), "text: {:?}", page.text);
        assert!(page.text.contains("Hello"), "text: {:?}", page.text);
        assert!(
            page.runs.iter().any(|r| r.color == Some(0xff123456)),
            "CSS variables should resolve: {:?}",
            page.runs
        );
        assert!(
            page.blocks
                .iter()
                .any(|(_, _, bg)| bg.background == Some(0xff123456)),
            "external stylesheet background should apply: {:?}",
            page.blocks
        );
    }

    #[test]
    fn renders_text_links_and_headings() {
        let page = render_html(
            "<html><head><title>Test</title><style>a{color:red}</style></head>\
             <body><h1>Hi</h1><p>Hello <a href='/x'>link</a></p></body></html>",
            "http://example.com/",
            0,
            1.0,
        );
        assert_eq!(page.title, "Test");
        assert!(page.text.contains("Hi"), "text: {:?}", page.text);
        assert!(page.text.contains("Hello"), "text: {:?}", page.text);
        assert!(page.text.contains("link"), "text: {:?}", page.text);
        assert!(page
            .links
            .iter()
            .any(|(_, _, href)| href == "http://example.com/x"));
        assert!(
            page.runs.iter().any(|r| r.underline),
            "link should be underlined"
        );
        assert!(
            page.runs.iter().any(|r| r.color == Some(0xffff0000)),
            "CSS color should apply"
        );
    }

    #[test]
    fn ignores_scripts_and_styles() {
        let page = render_html(
            "<html><head><style>p{color:red}</style><script>alert(1)</script></head>\
             <body><p>Hello</p></body></html>",
            "http://example.com/",
            0,
            1.0,
        );
        assert!(page.text.contains("Hello"));
        assert!(
            !page.text.contains("alert"),
            "script executed/leaked: {:?}",
            page.text
        );
    }

    #[test]
    fn unclosed_tags_are_tolerated() {
        let page = render_html(
            "<body><p>One<p>Two<a href=/y>Three",
            "http://example.com/",
            0,
            1.0,
        );
        assert!(page.text.contains("One"));
        assert!(page.text.contains("Two"));
        assert!(page.text.contains("Three"));
        assert!(page
            .links
            .iter()
            .any(|(_, _, h)| h == "http://example.com/y"));
    }

    #[test]
    fn relative_urls_resolve() {
        assert_eq!(
            resolve_url("http://example.com/a/b", "c"),
            "http://example.com/a/c"
        );
        assert_eq!(
            resolve_url("http://example.com/a/b", "/c"),
            "http://example.com/c"
        );
        assert_eq!(resolve_url("http://example.com/a/b", "#x"), "#x");
    }

    #[test]
    fn text_boundaries_and_raw_unicode() {
        let page = render_html("<title>Espa\u{f1}a &amp; <3</TITLE><script>'\u{1f600}</scriptx>'</SCRIPT><P>2 < 3 <b>y</B> 4</P>", "", 0, 1.);
        assert_eq!(page.title, "Espa\u{f1}a & <3");
        assert_eq!(page.text, "2 < 3 y 4");
        assert!(page.runs.iter().all(|r| r.start < r.end && r.end <= 9));
        assert_eq!(percent_decode("%\u{1f600}"), "%\u{1f600}");
    }

    #[test]
    fn empty_blocks_and_implicit_closes() {
        assert_eq!(render_html("<p> </p><br>", "", 0, 1.).text, "");
        let page = render_html("<p style='display:none'>hidden<p>visible", "", 0, 1.);
        assert_eq!(page.text, "visible");
    }

    #[test]
    fn cascade_and_ancestors() {
        let page = render_html(
            "<style>/* theme */ #my-id{color:#abc} p{color:red}
            main > p{display:none} main .box_1 > p.x{font-weight:bold}
            .x{color:#1234 !IMPORTANT}</style>
            <main><p>hidden</p><div class=box_1><p class=x style='color:green'>A</p>
            <p id=my-id>B</p></div></main>",
            "",
            0,
            1.,
        );
        assert_eq!(page.text, "A\n\nB");
        assert!(page.runs[0].bold);
        assert_eq!(page.runs[0].color, Some(0x44112233));
        assert_eq!(page.runs[1].color, Some(0xffaabbcc));
        assert_eq!(parse_color("#abcde\u{e1}"), None);
        assert_eq!(parse_color("#abcdef12"), Some(0x12abcdef));
    }

    #[test]
    fn selected_choice_and_multiple_fields() {
        let page=render_html("<form><input name=q><select name=lang><option>First<option value=es selected>Spanish<option disabled>Other</select><input name=mode value=all></form>", "https://a.org/",0,1.);
        assert_eq!(
            page.forms[0].submit("go"),
            "https://a.org/?q=go&lang=es&mode=all"
        );
        assert!(page.text.contains("Spanish") && !page.text.contains("First"));
        assert_eq!(
            page.visuals
                .iter()
                .filter(|v| matches!(v, Visual::Choice(..)))
                .count(),
            2
        );
    }

    #[test]
    fn search_form_and_http_charset() {
        assert_eq!(
            decode_html(b"sesi\xf3n \x80", "text/html; charset=ISO-8859-1"),
            "sesi\u{f3}n \u{20ac}"
        );
        let page = render_html("<form action='/find'><input type=hidden name=x value='a&amp;b'><input name=q title=Search><input type=submit value=Go></form>", "https://example.org/", 0, 1.);
        assert_eq!(page.text, "[ Search ] [ Go ]");
        assert_eq!(
            page.forms[0].submit("a + b"),
            "https://example.org/find?x=a%26b&q=a+%2B+b"
        );
    }

    #[test]
    fn inline_script_updates_dom_before_css() {
        let html = r#"<style>.ok {font-weight:bold}</style><p id=x>before</p>
            <script>const n = 2 + 3; let key = 'x';
            document.title = 'Total ' + n;
            document.getElementById(key).textContent = 'a < b';
            document.getElementById('x').className = 'ok';
            document.getElementById('x').style.color = 'red';</script>"#;
        assert_eq!(render_html(html, "", 0, 1.).text, "before");
        let page = render_with_scripts(html, "", 1., true);
        assert_eq!(page.title, "Total 5");
        assert_eq!(page.text, "a < b");
        assert_eq!(page.runs[0].color, Some(0xffff0000));
        assert!(page.runs[0].bold);
    }

    #[test]
    fn modern_js_syntax_google_style() {
        // Sintaxis que usa Google: for-of con destructuring,
        // parámetros por defecto, template literals y clases.
        let html = r#"<p id=x>antes</p><script>
            let total = 0;
            for (const [k, v] of Object.entries({a: 1, b: 2})) total += v;
            for (let n of [10, 20]) total += n;
            function suma(a, b = 5) { return a + b; }
            class Caja { constructor(v) { this.v = v; } doble() { return this.v * 2; } }
            const caja = new Caja(3);
            document.getElementById('x').textContent =
                `total=${total + suma(1) + caja.doble()}`;
        </script>"#;
        let page = render_with_scripts(html, "", 1., true);
        assert_eq!(page.scripts, (1, 1), "{:?}", page.script_log);
        assert_eq!(page.text, "total=45");
    }

    #[test]
    fn modern_js_apis_google_style() {
        // APIs y sintaxis de los bundles reales de Google: Set/Map,
        // asignación lógica, destructuring computado y en for-of,
        // tagged templates, métodos async de clase, Array.from.
        let html = r#"<p id=x>antes</p><script>
            const seen = new Set([1, 2, 2]);
            const map = new Map([["a", 3]]);
            let opts = null;
            opts ||= {};
            const key = "a";
            var {[key]: value} = {a: 4};
            let extra = 0;
            for (let {n} of [{n: 1}, {n: 2}]) extra += n;
            function tag(strings, x) { return strings[0] + x + strings[1]; }
            class Servicio {
                async send(v) { return v + 1; }
                static make() { return new Servicio(); }
            }
            const svc = Servicio.make();
            const list = Array.from("ab");
            const ok = [1, 2, 3].includes(2) && "hola".startsWith("ho");
            document.getElementById('x').textContent =
                tag`v=${seen.size + map.get("a") + value + extra + list.length}` +
                ":" + (ok ? "ok" : "no");
        </script>"#;
        let page = render_with_scripts(html, "", 1., true);
        assert_eq!(page.scripts, (1, 1), "{:?}", page.script_log);
        assert_eq!(page.text, "v=14:ok");
    }

    #[test]
    fn unsupported_scripts_do_not_partially_execute() {
        let page = render_with_scripts("<title>safe</title><script>document.title='bad';while(true){}</script><script type='application/json'>document.title='bad'</script><script src='x'>document.title='bad'</script>", "", 1., true);
        assert_eq!(page.title, "safe");
    }

    #[test]
    fn unicode_link_offsets_after_blocks() {
        let page = render_html("<p>\u{1f600}</p><a href='/x'>\u{e9}!</a><br>fin", "", 0, 1.);
        assert_eq!(page.links, vec![(3, 5, "/x".into())]);
        assert_eq!(page.runs.last().unwrap().end, page.text.chars().count());
    }

    #[test]
    fn graphical_controls_follow_trimmed_runs() {
        let html = "<center><img src='/icon.png' alt='logo'><form action='/save' method=post><input type=hidden name=k value=1><button>Choose</button></form></center>";
        let page = render_html(html, "https://example.org/", 0, 1.);
        assert_eq!(page.widgets[0].value, "https://example.org/icon.png");
        assert_eq!(page.widgets[1].form, Some(0));
        assert!(page.forms[0].post);
        assert_eq!(page.forms[0].fields[0].0, "k");
        assert_eq!(page.centered, vec![0, 6]);
        assert_eq!(page.widgets[1].start, page.runs[1].start);
    }

    #[test]
    fn viewport_drives_media_queries() {
        let html = "<style>@media (max-width:600px){.movil{display:block}.web{display:none}}\
            @media (min-width:601px){.movil{display:none}.web{display:block}}</style>\
            <div class=movil>movil</div><div class=web>web</div>";
        let movil = render_with_scripts_viewport(html, "", 2., false, (360., 780.));
        assert!(movil.text.contains("movil") && !movil.text.contains("web"));
        let web = render_with_scripts_viewport(html, "", 1., false, (1100., 680.));
        assert!(web.text.contains("web") && !web.text.contains("movil"));
    }

    #[test]
    fn button_icon_children_and_text_transform() {
        // Google móvil: pestañas en mayúsculas por CSS y botones
        // +/micrófono con el icono svg dentro de un span.
        let html = "<style>.tab{text-transform:uppercase}</style><a class=tab>Imágenes</a><button type=button aria-label='Agregar'><span><svg viewBox='0 -960 960 960'><path d='M440-440H200v-80h240v-240h80v240h240v80H520v240h-80Z'/></svg></span></button>";
        let page = render_html(html, "", 0, 1.);
        assert!(page.text.contains("IMÁGENES"), "{}", page.text);
        let svg = page.visuals.iter().any(|v| matches!(
            v,
            Visual::Box { tag, polygons, .. } if tag == "svg" && !polygons.is_empty()
        ));
        assert!(svg, "el icono del botón debe llegar al árbol visual");
    }

    #[test]
    fn google_legacy_box_metrics() {
        // Métricas del HTML clásico que Google sirve a este UA:
        // Sign in min-height, caja 496x25, botón 30 y pie nowrap.
        let html = "<style>a.btn{min-height:40px;padding:10px 12px;border-radius:100px}.lst{height:25px;width:496px;font:18px sans-serif}.lsb{height:30px;font:15px sans-serif;border:none}.foot a{display:inline-block;margin:0 12px;white-space:nowrap}</style><a class=btn href='/in'>Sign in</a><input class=lst name=q><input class=lsb type=submit value='Google Search'><div class=foot><a href='/about'>About Google</a></div>";
        let page = render_with_scripts_viewport(html, "https://www.google.es/", 2., false, (360., 780.));
        let boxes: Vec<_> = page
            .visuals
            .iter()
            .filter_map(|v| match v {
                Visual::Box { tag, style, .. } => Some((tag.as_str(), style)),
                _ => None,
            })
            .collect();
        let signin = boxes.iter().find(|(t, _)| *t == "a").unwrap().1;
        assert_eq!(signin.layout.min_height, 80.);
        assert_eq!(signin.layout.radius, 200.);
        let inputs: Vec<_> = boxes.iter().filter(|(t, _)| *t == "input").collect();
        assert_eq!(inputs[0].1.width, Some(992.));
        assert_eq!(inputs[0].1.height, Some(50.));
        assert_eq!(inputs[0].1.size, 36.);
        assert_eq!(inputs[1].1.height, Some(60.));
        assert!(!inputs[1].1.border_style);
        let foot = boxes.iter().filter(|(t, _)| *t == "a").last().unwrap().1;
        assert!(foot.layout.nowrap);
        assert_eq!(foot.margin[1], 24.);
    }

    #[test]
    fn meta_viewport_scales_mobile_layout() {
        // Speedometer declara width=850: en un móvil de 360 CSS el
        // layout es de 850 y todo se escala por 360/850, como en el
        // Xperia de Raúl. En escritorio el meta se ignora.
        let html = "<meta name=viewport content='width=850'>\
            <style>section{width:800px;height:600px;font-size:40px}</style>\
            <section>Score</section>";
        let movil = render_with_scripts_viewport(html, "", 2., false, (360., 780.));
        assert!((movil.density - 2. * 360. / 850.).abs() < 0.001, "{}", movil.density);
        let section = movil.visuals.iter().find_map(|v| match v {
            Visual::Box { tag, style, .. } if tag == "section" => Some(style),
            _ => None,
        }).unwrap();
        assert!((section.width.unwrap() - 800. * movil.density).abs() < 1.);
        let web = render_with_scripts_viewport(html, "", 1., false, (1100., 680.));
        assert_eq!(web.density, 1.);
        let device = render_with_scripts_viewport(
            "<meta name=viewport content='width=device-width, initial-scale=1'><p>x</p>",
            "", 2., false, (360., 780.));
        assert_eq!(device.density, 2.);
    }

    #[test]
    fn border_width_shorthand_is_per_side() {
        // El textarea de Google: border-width:12px 0 con borde
        // transparente. El horizontal es 0 y no estrecha el
        // contenido; el vertical da la altura de la píldora.
        let html = "<style>textarea{border-color:transparent;border-style:solid;            border-width:12px 0;width:100%}</style><textarea placeholder='Preguntarle a Google'></textarea>";
        let page = render_with_scripts_viewport(html, "", 1., false, (360., 780.));
        let area = page.visuals.iter().find_map(|v| match v {
            Visual::Box { tag, style, .. } if tag == "textarea" => Some(style),
            _ => None,
        }).unwrap();
        assert_eq!(area.border_widths, [12., 0., 12., 0.]);
        assert_eq!(area.border_color >> 24, 0);
    }

    #[test]
    fn css_urls_resolve_against_stylesheet() {
        let html = "<style>.gauge{background-image:url(gauge@2x.png);width:738px;height:78px}</style><div class=gauge></div>";
        let page = render_with_scripts_viewport(html, "https://browserbench.org/Speedometer3.0/resources/main.css", 1., false, (1100., 680.));
        let bg = page.visuals.iter().find_map(|v| match v {
            Visual::Box { tag, style, .. } if tag == "div" => Some(style.layout.bg_image.clone()),
            _ => None,
        }).unwrap();
        assert_eq!(bg, "https://browserbench.org/Speedometer3.0/resources/gauge@2x.png");
    }
}
