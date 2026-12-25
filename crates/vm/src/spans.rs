//! Texto con estilo: android.text.style (herencia real, imágenes dentro
//! del texto, spans propios de la app) y android.text.TextUtils.

use super::*;
use crate::gui::TextRun;

const STYLE: &str = "Landroid/text/style/";
const OBJ: &str = "Ljava/lang/Object;";
const CS: &str = "Ljava/lang/CharSequence;";
const DRAWABLE: &str = "Landroid/graphics/drawable/Drawable;";
const PAINT: &str = "Landroid/text/TextPaint;";
const FAKE_BOLD: u32 = 32;
const UNDERLINE: u32 = 8;
const STRIKE: u32 = 16;

fn full(name: &str) -> String { format!("{STYLE}{name};") }

/// Posición UTF-16 (Java) → índice de carácter (dibujo).
pub(crate) fn char_index(text: &str, utf16: i32) -> usize {
    let (mut at, mut n) = (0i32, 0usize);
    for c in text.chars() {
        if at >= utf16 { break; }
        at += c.len_utf16() as i32;
        n += 1;
    }
    n
}

fn find_units(hay: &[u16], needle: &[u16], from: usize) -> i32 {
    if needle.is_empty() { return from.min(hay.len()) as i32; }
    (from..=hay.len().saturating_sub(needle.len()))
        .find(|&i| hay[i..].starts_with(needle)).map_or(-1, |i| i as i32)
}

impl Vm {
    pub(crate) fn register_spans(&mut self) {
        use crate::android::{cls, nm};
        for class in ["ReplacementSpan", "DynamicDrawableSpan"] {
            let desc = full(class);
            self.classes.entry(desc.clone()).or_insert_with(|| cls(&desc, Some(OBJ), vec![], vec![nm("<init>", "()V")]));
        }
        for (class, sup) in [
            ("MetricAffectingSpan", "CharacterStyle"), ("ReplacementSpan", "MetricAffectingSpan"),
            ("DynamicDrawableSpan", "ReplacementSpan"), ("ImageSpan", "DynamicDrawableSpan"),
            ("StyleSpan", "MetricAffectingSpan"), ("RelativeSizeSpan", "MetricAffectingSpan"),
            ("AbsoluteSizeSpan", "MetricAffectingSpan"), ("TypefaceSpan", "MetricAffectingSpan"),
            ("SuperscriptSpan", "MetricAffectingSpan"), ("SubscriptSpan", "MetricAffectingSpan"),
            ("TextAppearanceSpan", "MetricAffectingSpan"), ("ScaleXSpan", "MetricAffectingSpan"),
            ("ForegroundColorSpan", "CharacterStyle"), ("BackgroundColorSpan", "CharacterStyle"),
            ("UnderlineSpan", "CharacterStyle"), ("StrikethroughSpan", "CharacterStyle"),
            ("ClickableSpan", "CharacterStyle"), ("URLSpan", "ClickableSpan"),
        ] {
            if let Some(info) = self.classes.get_mut(&full(class)) {
                if info.superclass.as_deref() == Some(OBJ) { info.superclass = Some(full(sup)); }
            }
        }
        for (class, methods) in [
            ("CharacterStyle", vec![("updateDrawState", format!("({PAINT})V"))]),
            ("MetricAffectingSpan", vec![("updateMeasureState", format!("({PAINT})V"))]),
            ("DynamicDrawableSpan", vec![
                ("<init>", "()V".into()), ("<init>", "(I)V".into()), ("getDrawable", format!("(){DRAWABLE}")),
                ("getVerticalAlignment", "()I".into()),
                ("getSize", format!("(Landroid/graphics/Paint;{CS}IILandroid/graphics/Paint$FontMetricsInt;)I")),
                ("draw", format!("(Landroid/graphics/Canvas;{CS}IIFIIILandroid/graphics/Paint;)V")),
            ]),
            ("AbsoluteSizeSpan", vec![("<init>", "(IZ)V".into()), ("getSize", "()I".into()), ("getDip", "()Z".into())]),
            ("TypefaceSpan", vec![("<init>", "(Landroid/graphics/Typeface;)V".into())]),
        ] {
            let Some(info) = self.classes.get_mut(&full(class)) else { continue };
            for (n, s) in methods {
                if !info.methods.iter().any(|m| m.name == n && m.signature == s) {
                    let mut m = nm(n, &s);
                    m.access_flags = 1;
                    info.methods.push(m);
                }
            }
        }
    }

    pub(crate) fn span_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        if !declaring.starts_with(STYLE) { return None; }
        self.span_call_inner(declaring, args, sig, name).transpose()
    }

    fn span_call_inner(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        let class = self.object_class(recv).unwrap_or("").to_string();
        let base = self.framework_view_class(&class);
        // Los campos viven bajo la clase concreta del objeto.
        let get = |vm: &Self, k: &str, t: &str| vm.obj_field(recv, &class, k, t);
        Ok(Some(match name {
            "<init>" => {
                if sig.starts_with(&format!("({DRAWABLE}")) {
                    self.set_obj_field(recv, &class, "a2:drawable", DRAWABLE, a(1));
                } else if sig.starts_with("(Landroid/content/Context;I") && base == full("ImageSpan") {
                    let d = match self.call_instance(a(1), "getDrawable", &format!("(I){DRAWABLE}"), &[a(1), a(2)])? {
                        Outcome::ReturnObject(d) => d,
                        _ => 0,
                    };
                    self.fit_drawable(d);
                    self.set_obj_field(recv, &class, "a2:drawable", DRAWABLE, d);
                } else if sig.starts_with("(Landroid/graphics/Typeface;") {
                    self.set_obj_field(recv, &class, "a2:typeface", "Landroid/graphics/Typeface;", a(1));
                } else if sig == "(Ljava/lang/String;)V" && base == full("URLSpan") {
                    return Ok(None);
                } else if sig == "(Ljava/lang/String;)V" {
                    self.set_obj_field(recv, &class, "a2:family", "Ljava/lang/String;", a(1));
                } else if sig.starts_with("(I") || sig == "(F)V" {
                    self.set_obj_field(recv, &class, "a2:value", "I", a(1));
                    if sig == "(IZ)V" { self.set_obj_field(recv, &class, "a2:dip", "I", a(2)); }
                } else if sig != "()V" {
                    return Ok(None);
                }
                Outcome::ReturnVoid
            }
            "getStyle" | "getForegroundColor" | "getBackgroundColor" | "getSizeChange" => Outcome::ReturnInt(get(self, "a2:value", "I") as i32),
            "getSize" if sig == "()I" => Outcome::ReturnInt(get(self, "a2:value", "I") as i32),
            "getDip" => Outcome::ReturnInt(get(self, "a2:dip", "I") as i32),
            "getFamily" => Outcome::ReturnObject(get(self, "a2:family", "Ljava/lang/String;")),
            "getDrawable" => Outcome::ReturnObject(get(self, "a2:drawable", DRAWABLE)),
            "getVerticalAlignment" => Outcome::ReturnInt(0),
            "getSize" => {
                let d = self.span_drawable(recv);
                Outcome::ReturnInt(self.drawable_size(d).0)
            }
            "draw" => {
                // DynamicDrawableSpan: el icono apoya su borde inferior en la línea.
                let d = self.span_drawable(recv);
                if d != 0 {
                    let (canvas, x, bottom) = (a(1), a(5), a(8) as i32);
                    let dy = (bottom - self.drawable_size(d).1) as f32;
                    self.call_instance(canvas, "save", "()I", &[canvas])?;
                    self.call_instance(canvas, "translate", "(FF)V", &[canvas, x, dy.to_bits()])?;
                    self.call_instance(d, "draw", "(Landroid/graphics/Canvas;)V", &[d, canvas])?;
                    self.call_instance(canvas, "restore", "()V", &[canvas])?;
                }
                Outcome::ReturnVoid
            }
            "updateDrawState" | "updateMeasureState" => {
                self.span_update_paint(recv, &class, declaring, a(1));
                Outcome::ReturnVoid
            }
            _ => return Ok(None),
        }))
    }

    /// Lo que cada span del sistema cambia en el pincel.
    fn span_update_paint(&mut self, span: u32, class: &str, declaring: &str, paint: u32) {
        let v = self.obj_field(span, class, "a2:value", "I");
        let or_flags = |vm: &mut Self, bit: u32| {
            let f = vm.paint_field(paint, "paintFlags", "I");
            vm.set_paint_field(paint, "paintFlags", "I", f | bit);
        };
        let color = |vm: &mut Self, c: u32| {
            vm.set_paint_field(paint, "paintColor", "I", c);
            vm.set_paint_field(paint, "paintColorSet", "I", 1);
        };
        match declaring.strip_prefix(STYLE).unwrap_or("") {
            "ForegroundColorSpan;" => color(self, v),
            "BackgroundColorSpan;" => self.set_obj_field(paint, PAINT, "bgColor", "I", v),
            "StyleSpan;" if v & 1 != 0 => or_flags(self, FAKE_BOLD),
            "UnderlineSpan;" => or_flags(self, UNDERLINE),
            "StrikethroughSpan;" => or_flags(self, STRIKE),
            "ClickableSpan;" | "URLSpan;" => {
                let link = self.obj_field(paint, PAINT, "linkColor", "I");
                color(self, link);
                or_flags(self, UNDERLINE);
            }
            "RelativeSizeSpan;" | "AbsoluteSizeSpan;" => {
                let size = f32::from_bits(self.paint_field(paint, "paintTextSize", "F"));
                let new = if declaring.contains("Relative") { size * f32::from_bits(v) }
                    else if self.obj_field(span, class, "a2:dip", "I") != 0 { gui::sp(v as i32 as f32) }
                    else { v as i32 as f32 };
                self.set_paint_field(paint, "paintTextSize", "F", new.to_bits());
            }
            "TypefaceSpan;" => {
                let tf = self.obj_field(span, class, "a2:typeface", "Landroid/graphics/Typeface;");
                if tf != 0 { self.set_paint_field(paint, "paintTypeface", "Landroid/graphics/Typeface;", tf); }
            }
            _ => {}
        }
    }

    fn span_drawable(&mut self, span: u32) -> u32 {
        match self.call_instance(span, "getDrawable", &format!("(){DRAWABLE}"), &[span]) {
            Ok(Outcome::ReturnObject(d)) => d,
            _ => 0,
        }
    }

    fn drawable_size(&mut self, d: u32) -> (i32, i32) {
        const R: &str = "Landroid/graphics/Rect;";
        if d == 0 { return (0, 0); }
        let Ok(Outcome::ReturnObject(r)) = self.call_instance(d, "getBounds", &format!("(){R}"), &[d]) else { return (0, 0) };
        let g = |k: &str| self.obj_field(r, R, k, "I") as i32;
        (g("right") - g("left"), g("bottom") - g("top"))
    }

    fn fit_drawable(&mut self, d: u32) {
        if d == 0 { return; }
        let mut size = [0u32; 2];
        for (v, m) in size.iter_mut().zip(["getIntrinsicWidth", "getIntrinsicHeight"]) {
            if let Ok(Outcome::ReturnInt(n)) = self.call_instance(d, m, "()I", &[d]) { *v = n.max(0) as u32; }
        }
        let _ = self.call_instance(d, "setBounds", "(IIII)V", &[d, 0, 0, size[0], size[1]]);
    }

    /// Spans de un CharSequence como tramos de dibujo. Cada span pinta su
    /// efecto en un TextPaint, así los de la app funcionan igual que los
    /// del sistema.
    pub(crate) fn styled_runs(&mut self, view: u32, text: u32) -> Vec<TextRun> {
        let Some(spans) = self.text_spans.get(&text).cloned() else { return Vec::new() };
        let s = self.resolve_text_arg("(Ljava/lang/CharSequence;)V", text);
        let link = self.obj_field(view, "Landroid/widget/TextView;", "a2:linkColor", "I");
        let link = if link != 0 { link } else { 0xff00_8577 };
        let size = self.find_view_node_mut(view).map_or(gui::sp(14.0), |n| gui::sp(n.text_size_sp));
        let mut out = Vec::new();
        for (span, start, end, _) in spans {
            let run = TextRun { start: char_index(&s, start), end: char_index(&s, end), ..Default::default() };
            if run.end <= run.start { continue; }
            let class = self.object_class(span).unwrap_or("").to_string();
            if !self.class_is(&class, &full("CharacterStyle")) { continue; }
            let Ok(paint) = self.alloc_object(PAINT) else { break };
            self.extra_gc_roots.push(paint);
            self.set_paint_field(paint, "paintTextSize", "F", size.to_bits());
            self.set_obj_field(paint, PAINT, "linkColor", "I", link);
            let run = if self.class_is(&class, &full("ReplacementSpan")) {
                self.replacement_run(run, span, &class, text, (start, end), paint)
            } else {
                self.painted_run(run, span, paint, size)
            };
            self.extra_gc_roots.pop();
            out.extend(run);
        }
        out
    }

    fn painted_run(&mut self, mut run: TextRun, span: u32, paint: u32, size: f32) -> Option<TextRun> {
        if let Err(e) = self.call_instance(span, "updateDrawState", &format!("({PAINT})V"), &[span, paint]) {
            self.log_framework(format!("updateDrawState bloqueado: {e}"));
            return None;
        }
        if self.paint_field(paint, "paintColorSet", "I") != 0 || self.paint_field(paint, "paintColor", "I") != 0 {
            run.color = Some(self.paint_field(paint, "paintColor", "I"));
        }
        run.back = Some(self.obj_field(paint, PAINT, "bgColor", "I")).filter(|c| *c != 0);
        let flags = self.paint_field(paint, "paintFlags", "I");
        run.underline = flags & UNDERLINE != 0;
        run.strike = flags & STRIKE != 0;
        run.bold = self.paint_data(paint).fake_bold;
        let new = f32::from_bits(self.paint_field(paint, "paintTextSize", "F"));
        if new > 0.0 && (new - size).abs() > 0.01 { run.size = Some(new); }
        (run != TextRun { start: run.start, end: run.end, ..Default::default() }).then_some(run)
    }

    /// ReplacementSpan: mide con getSize() y dibuja con su draw(Canvas).
    fn replacement_run(&mut self, mut run: TextRun, span: u32, class: &str, text: u32, (start, end): (i32, i32), paint: u32) -> Option<TextRun> {
        let size = f32::from_bits(self.paint_field(paint, "paintTextSize", "F"));
        let get = format!("(Landroid/graphics/Paint;{CS}IILandroid/graphics/Paint$FontMetricsInt;)I");
        let w = match self.call_instance(span, "getSize", &get, &[span, paint, text, start as u32, end as u32, 0]) {
            Ok(Outcome::ReturnInt(w)) if w > 0 => w.min(4096),
            other => {
                self.log_framework(format!("{class}.getSize sin ancho: {other:?}"));
                return None;
            }
        };
        let h = gui::line_height(size);
        let base = (h as f32 * 0.79).round() as u32;
        let draw = format!("(Landroid/graphics/Canvas;{CS}IIFIIILandroid/graphics/Paint;)V");
        let rest = [text, start as u32, end as u32, 0f32.to_bits(), 0, base, h as u32, paint];
        let img = self.draw_on_canvas(span, class, "draw", &draw, &rest, w as usize, h as usize)?;
        run.image = Some(std::sync::Arc::new(img));
        Some(run)
    }

    /// Texto de cualquier CharSequence (String, Spannable o clase de la app).
    pub(crate) fn cs_text(&mut self, h: u32) -> String {
        if h == 0 { return String::new(); }
        if let Some(s) = self.string_value(h) { return s.to_string(); }
        match self.call_instance(h, "toString", "()Ljava/lang/String;", &[h]) {
            Ok(Outcome::ReturnObject(s)) => self.string_value(s).unwrap_or("").to_string(),
            _ => self.resolve_text_arg("(Ljava/lang/CharSequence;)V", h),
        }
    }

    pub(crate) fn text_utils_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let int = |v: i32| Ok(Outcome::ReturnInt(v));
        match name {
            "isEmpty" => int(self.cs_text(a(0)).is_empty() as i32),
            "equals" => {
                let same = a(0) == a(1) || (a(0) != 0 && a(1) != 0 && self.cs_text(a(0)) == self.cs_text(a(1)));
                int(same as i32)
            }
            "isDigitsOnly" => int(self.cs_text(a(0)).chars().all(char::is_numeric) as i32),
            "getTrimmedLength" => int(self.cs_text(a(0)).trim_matches(|c| c <= ' ').encode_utf16().count() as i32),
            "indexOf" | "lastIndexOf" => {
                let hay: Vec<u16> = self.cs_text(a(0)).encode_utf16().collect();
                if sig.starts_with(&format!("({CS}C")) {
                    let c = a(1) as u16;
                    let at = if name == "indexOf" { hay.iter().position(|&u| u == c) } else { hay.iter().rposition(|&u| u == c) };
                    return int(at.map_or(-1, |i| i as i32));
                }
                let needle: Vec<u16> = self.cs_text(a(1)).encode_utf16().collect();
                int(find_units(&hay, &needle, if sig.contains(";I") { a(2) as i32 as usize } else { 0 }))
            }
            "join" => {
                let sep = self.cs_text(a(0));
                let mut parts = Vec::new();
                if sig.contains("[") {
                    for i in 0..self.array_len(a(1)).unwrap_or(0) {
                        let h = self.array_get_at(a(1), i).unwrap_or(0) as u32;
                        parts.push(if h == 0 { "null".into() } else { self.cs_text(h) });
                    }
                } else if a(1) != 0 {
                    let Outcome::ReturnObject(it) = self.call_instance(a(1), "iterator", "()Ljava/util/Iterator;", &[a(1)])? else {
                        return Err(VmError::Runtime("TextUtils.join: iterator()".into()));
                    };
                    self.extra_gc_roots.push(it);
                    let r = (|| -> Result<(), VmError> {
                        while let Outcome::ReturnInt(1) = self.call_instance(it, "hasNext", "()Z", &[it])? {
                            let Outcome::ReturnObject(h) = self.call_instance(it, "next", "()Ljava/lang/Object;", &[it])? else { break };
                            parts.push(if h == 0 { "null".into() } else { self.cs_text(h) });
                        }
                        Ok(())
                    })();
                    self.extra_gc_roots.pop();
                    r?;
                }
                Ok(Outcome::ReturnObject(self.alloc_string(&parts.join(&sep))))
            }
            "split" => {
                if self.cs_text(a(0)).is_empty() {
                    return Ok(Outcome::ReturnObject(self.alloc_array("[Ljava/lang/String;", 0)?));
                }
                self.call_instance(a(0), "split", "(Ljava/lang/String;I)[Ljava/lang/String;", &[a(0), a(1), -1i32 as u32])
            }
            "htmlEncode" => {
                let s = self.cs_text(a(0)).replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
                    .replace('\'', "&#39;").replace('"', "&quot;");
                Ok(Outcome::ReturnObject(self.alloc_string(&s)))
            }
            "concat" => {
                let n = self.array_len(a(0)).unwrap_or(0);
                let items: Vec<u32> = (0..n).map(|i| self.array_get_at(a(0), i).unwrap_or(0) as u32).collect();
                if n == 1 { return Ok(Outcome::ReturnObject(items[0])); }
                let (mut text, mut at, mut spans) = (String::new(), 0i32, Vec::new());
                for h in items {
                    let s = self.cs_text(h);
                    if let Some(l) = self.text_spans.get(&h) {
                        spans.extend(l.iter().map(|&(sp, st, en, f)| (sp, st + at, en + at, f)));
                    }
                    at += s.encode_utf16().count() as i32;
                    text.push_str(&s);
                }
                let sh = self.alloc_string(&text);
                if spans.is_empty() { return Ok(Outcome::ReturnObject(sh)); }
                self.extra_gc_roots.push(sh);
                let b = self.alloc_object("Landroid/text/SpannableStringBuilder;");
                self.extra_gc_roots.pop();
                let b = b?;
                self.set_obj_field(b, "Landroid/text/SpannableStringBuilder;", "mText", "Ljava/lang/String;", sh);
                self.text_spans.insert(b, spans);
                Ok(Outcome::ReturnObject(b))
            }
            "ellipsize" => {
                let s = self.cs_text(a(0));
                let (width, data) = (f32::from_bits(a(2)), self.paint_data(a(1)));
                if gui::measure_text_width(&s, data.text_size, data.fake_bold) <= width { return Ok(Outcome::ReturnObject(a(0))); }
                let mut cut: Vec<char> = s.chars().collect();
                while !cut.is_empty() {
                    cut.pop();
                    let t: String = cut.iter().chain(std::iter::once(&'…')).collect();
                    if gui::measure_text_width(&t, data.text_size, data.fake_bold) <= width {
                        return Ok(Outcome::ReturnObject(self.alloc_string(&t)));
                    }
                }
                Ok(Outcome::ReturnObject(self.alloc_string("")))
            }
            _ => Err(VmError::NoSuchMethod(name.into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions() {
        let u = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(find_units(&u("tap [icon] now"), &u("[icon]"), 0), 4);
        assert_eq!(find_units(&u("ab"), &u("abc"), 0), -1);
        assert_eq!(find_units(&u("aba"), &u("a"), 1), 2);
        assert_eq!(char_index("a😀b", 3), 2);
    }

    #[test]
    fn image_spans_are_character_styles() {
        let mut vm = Vm::empty();
        vm.register_android17_framework();
        for c in ["ImageSpan", "StyleSpan", "URLSpan"] {
            assert!(vm.class_is(&full(c), &full("CharacterStyle")), "{c}");
        }
        assert!(vm.class_is(&full("ImageSpan"), &full("ReplacementSpan")));
    }

    #[test]
    fn text_utils() {
        let mut vm = Vm::empty();
        let (h, n) = (vm.alloc_string("tap [icon] now"), vm.alloc_string("[icon]"));
        let sig = "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)I";
        assert!(matches!(vm.text_utils_call(&[h, n], sig, "indexOf"), Ok(Outcome::ReturnInt(4))));
        assert!(matches!(vm.text_utils_call(&[h], "(Ljava/lang/CharSequence;)Z", "isEmpty"), Ok(Outcome::ReturnInt(0))));
        assert!(matches!(vm.text_utils_call(&[0], "(Ljava/lang/CharSequence;)Z", "isEmpty"), Ok(Outcome::ReturnInt(1))));
    }
}
