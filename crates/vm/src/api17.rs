//! Comportamiento de API modernas que las clases registradas solo declaraban:
//! se consulta antes que el resto del framework, solo en el perfil Android 17.
use crate::gui::{dp, PathData, ViewNode};
use crate::object::Outcome;
use crate::{Vm, VmError};

type Reply = Option<Result<Outcome, VmError>>;
const OBJ: &str = "Ljava/lang/Object;";
const RULES: [&str; 22] = [
    "layout_toLeftOf", "layout_toRightOf", "layout_above", "layout_below", "layout_alignBaseline",
    "layout_alignLeft", "layout_alignTop", "layout_alignRight", "layout_alignBottom",
    "layout_alignParentLeft", "layout_alignParentTop", "layout_alignParentRight", "layout_alignParentBottom",
    "layout_centerInParent", "layout_centerHorizontal", "layout_centerVertical",
    "layout_toLeftOf", "layout_toRightOf", "layout_alignLeft", "layout_alignRight",
    "layout_alignParentLeft", "layout_alignParentRight",
];

fn int(v: i32) -> Reply { Some(Ok(Outcome::ReturnInt(v))) }
fn obj(h: u32) -> Reply { Some(Ok(Outcome::ReturnObject(h))) }
fn void() -> Reply { Some(Ok(Outcome::ReturnVoid)) }

/// Límites de BreakIterator en unidades UTF-16. mode: 0 carácter, 1 palabra,
/// 2 línea, 3 frase.
fn boundaries(text: &[u16], mode: u32) -> Vec<usize> {
    let chars: Vec<(usize, char)> = {
        let mut at = 0;
        char::decode_utf16(text.iter().copied()).map(|c| {
            let c = c.unwrap_or('\u{fffd}');
            let p = at;
            at += c.len_utf16();
            (p, c)
        }).collect()
    };
    let class = |c: char| if c.is_alphanumeric() || c == '_' { 0 } else if c.is_whitespace() { 1 } else { 2 };
    let cjk = |c: char| matches!(c as u32, 0x2e80..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff);
    let mut out = vec![0];
    for pair in chars.windows(2) {
        let (a, (p, b)) = (pair[0].1, pair[1]);
        let cut = match mode {
            0 => !matches!(b as u32, 0x300..=0x36f | 0x200d | 0xfe00..=0xfe0f | 0x1f3fb..=0x1f3ff) && a != '\u{200d}',
            1 => class(a) != class(b) || class(b) == 2 || cjk(b),
            2 => a == '\n' || (a.is_whitespace() && a != '\u{a0}' && !b.is_whitespace())
                || (a == '-' && b.is_alphabetic()) || (cjk(a) && !b.is_whitespace()) || (cjk(b) && !a.is_whitespace()),
            _ => a == '\n' || (a.is_whitespace() && b.is_uppercase()),
        };
        if cut { out.push(p); }
    }
    if !text.is_empty() { out.push(text.len()); }
    out
}

/// Primer texto no vacío de una fila.
fn first_text(n: &crate::gui::ViewNode) -> Option<String> {
    if !n.text.is_empty() { return Some(n.text.clone()); }
    n.children.iter().find_map(first_text)
}

impl Vm {
    /// `android.util.Property` y sus variantes numéricas.
    fn property_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        const P: &str = "Landroid/util/Property;";
        const S: &str = "Ljava/lang/String;";
        const C: &str = "Ljava/lang/Class;";
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        Ok(Some(match (name, sig) {
            ("<init>", "(Ljava/lang/Class;Ljava/lang/String;)V") => {
                self.set_obj_field(recv, P, "mType", C, a(1));
                self.set_obj_field(recv, P, "mName", S, a(2));
                Outcome::ReturnVoid
            }
            ("<init>", "(Ljava/lang/String;)V") => {
                let ty = self.alloc_class_object(if declaring.contains("Float") { "Ljava/lang/Float;" } else { "Ljava/lang/Integer;" })?;
                self.set_obj_field(recv, P, "mType", C, ty);
                self.set_obj_field(recv, P, "mName", S, a(1));
                Outcome::ReturnVoid
            }
            ("getName", _) => Outcome::ReturnObject(self.obj_field(recv, P, "mName", S)),
            ("getType", _) => Outcome::ReturnObject(self.obj_field(recv, P, "mType", C)),
            ("isReadOnly", _) => Outcome::ReturnInt(0),
            // set(T, Float) desempaqueta y llama a setValue(T, float).
            ("set", _) if declaring != P => {
                let (get, prim) = if declaring.contains("Float") { ("floatValue", "F") } else { ("intValue", "I") };
                if a(2) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                let v = match self.call_instance(a(2), get, &format!("(){prim}"), &[a(2)])? { Outcome::ReturnInt(v) => v as u32, _ => 0 };
                self.call_instance(recv, "setValue", &format!("(Ljava/lang/Object;{prim})V"), &[recv, a(1), v])?
            }
            ("set", _) => return Err(VmError::Throw("Ljava/lang/UnsupportedOperationException;".into(), "Property is read-only".into())),
            _ => return Ok(None),
        }))
    }

    pub(crate) fn api17_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Reply {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if let Some(r) = self.theme_call(declaring, recv, args, sig, name) { return r; }
        if declaring == "Ljava/lang/Class;" || declaring.starts_with("Ljava/lang/reflect/") {
            if let Some(r) = self.reflect_call(args, sig, name) { return Some(r); }
        }
        if declaring == "Landroid/text/format/DateFormat;" {
            if let Some(r) = self.date_format_call(args, sig, name) { return Some(r); }
        }
        if matches!(declaring, "Landroid/util/Property;" | "Landroid/util/FloatProperty;" | "Landroid/util/IntProperty;") {
            return self.property_call(declaring, recv, args, sig, name).transpose();
        }
        // Menú de opciones: `Activity` lo reparte a los métodos de la app.
        if recv != 0 && matches!(name, "onCreatePanelMenu" | "onPreparePanel" | "onPanelClosed") && declaring == "Landroid/app/Activity;" {
            const M: &str = "(Landroid/view/Menu;)";
            let options = a(1) == 0; // FEATURE_OPTIONS_PANEL
            return Some(match name {
                "onCreatePanelMenu" if options => self.call_instance(recv, "onCreateOptionsMenu", &format!("{M}Z"), &[recv, a(2)]),
                "onCreatePanelMenu" => Ok(Outcome::ReturnInt(0)),
                "onPreparePanel" if options => self.call_instance(recv, "onPrepareOptionsMenu", &format!("{M}Z"), &[recv, a(3)]),
                "onPreparePanel" => Ok(Outcome::ReturnInt(1)),
                _ if options => self.call_instance(recv, "onOptionsMenuClosed", &format!("{M}V"), &[recv, a(2)]),
                _ => Ok(Outcome::ReturnVoid),
            });
        }
        if declaring == "Landroid/database/Observable;" && name == "<init>" {
            const L: &str = "Ljava/util/ArrayList;";
            let list = match self.alloc_object(L) { Ok(h) => h, Err(e) => return Some(Err(e)) };
            if let Err(e) = self.call_instance(list, "<init>", "()V", &[list]) { return Some(Err(e)); }
            self.set_obj_field(recv, declaring, "mObservers", L, list);
            return void();
        }
        if name == "<init>" && sig.starts_with("(Landroid/") && sig.ends_with("LayoutParams;)V") && sig.matches(';').count() == 1 {
            // Constructor de copia: conserva lo que ambos tipos comparten.
            const VLP: &str = "Landroid/view/ViewGroup$LayoutParams;";
            let class = self.object_class(recv).unwrap_or(VLP).to_string();
            let from = self.object_class(a(1)).unwrap_or(VLP).to_string();
            for (k, t) in [("width", "I"), ("height", "I"), ("weight", "F"), ("gravity", "I"), ("leftMargin", "I"), ("topMargin", "I"), ("rightMargin", "I"), ("bottomMargin", "I")] {
                let v = self.obj_field_loose(a(1), &from, k, t);
                if v != 0 || k == "width" || k == "height" { self.set_obj_field(recv, &class, k, t, v); }
            }
            return void();
        }
        if name.contains("Margin") && recv != 0 {
            const MARGINS: &str = "Landroid/view/ViewGroup$MarginLayoutParams;";
            // Solo de izquierda a derecha: el principio es la izquierda.
            let set: &[&str] = match (name, sig) {
                ("setMargins" | "setMarginsRelative", "(IIII)V") => &["leftMargin", "topMargin", "rightMargin", "bottomMargin"],
                ("setMarginStart", "(I)V") => &["leftMargin"],
                ("setMarginEnd", "(I)V") => &["rightMargin"],
                _ => &[],
            };
            let get = match (name, sig) { ("getMarginStart", "()I") => "leftMargin", ("getMarginEnd", "()I") => "rightMargin", _ => "" };
            let class = self.object_class(recv).unwrap_or("").to_string();
            if (!set.is_empty() || !get.is_empty()) && self.class_is(&class, MARGINS) {
                if !get.is_empty() { return int(self.obj_field_loose(recv, &class, get, "I") as i32); }
                for (i, field) in set.iter().enumerate() { self.set_obj_field(recv, &class, field, "I", a(i + 1)); }
                return void();
            }
        }
        if name == "addView" && recv != 0 && a(1) != 0 {
            // ViewGroup reduce todas las variantes a addView(view, index, params).
            const FULL: &str = "(Landroid/view/View;ILandroid/view/ViewGroup$LayoutParams;)V";
            const LP: &str = "Landroid/view/ViewGroup$LayoutParams;";
            let class = self.object_class(recv).unwrap_or("").to_string();
            let own = sig != FULL && self.find_method_declaring(&class, "addView", FULL)
                .is_some_and(|(d, m)| !crate::spaces::system_class(&d) && matches!(m.kind, crate::object::MethodKind::Code { .. }));
            if own {
                let (index, mut lp) = match sig {
                    "(Landroid/view/View;)V" => (u32::MAX, 0),
                    "(Landroid/view/View;I)V" => (a(2), 0),
                    "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V" => (u32::MAX, a(2)),
                    "(Landroid/view/View;II)V" => (u32::MAX, 0),
                    _ => return None,
                };
                if lp == 0 {
                    let child = self.object_class(a(1)).unwrap_or("").to_string();
                    if sig != "(Landroid/view/View;II)V" { lp = self.obj_field(a(1), &child, "mLayoutParams", LP); }
                    if lp == 0 {
                        lp = match self.call_instance(recv, "generateDefaultLayoutParams", &format!("(){LP}"), &[recv]) {
                            Ok(Outcome::ReturnObject(h)) => h,
                            Ok(_) => 0,
                            Err(e) => return Some(Err(e)),
                        };
                    }
                    if lp != 0 && sig == "(Landroid/view/View;II)V" {
                        let c = self.object_class(lp).unwrap_or(LP).to_string();
                        self.set_obj_field(lp, &c, "width", "I", a(2));
                        self.set_obj_field(lp, &c, "height", "I", a(3));
                    }
                }
                return Some(self.call_instance(recv, "addView", FULL, &[recv, a(1), index, lp]).map(|_| Outcome::ReturnVoid));
            }
        }
        match declaring {
            "Ljava/text/BreakIterator;" => return self.break_iterator(recv, args, sig, name),
            "Landroid/graphics/Color;" if name == "luminance" && sig == "(I)F" => {
                let ch = |s: u32| {
                    let v = ((a(0) >> s) & 0xff) as f32 / 255.0;
                    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
                };
                return int((0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)).to_bits() as i32);
            }
            "Landroid/content/res/Resources$Theme;" if name == "resolveAttribute" => return self.resolve_theme_attribute(a(1), a(2), a(3) != 0),
            // GridLayout.LayoutParams(): WRAP_CONTENT en los dos ejes.
            "Landroid/widget/GridLayout$LayoutParams;" if name == "<init>" && !sig.starts_with("(Landroid/content") && !sig.starts_with("(Landroid/view") => {
                self.set_obj_field(recv, declaring, "width", "I", -2i32 as u32);
                self.set_obj_field(recv, declaring, "height", "I", -2i32 as u32);
                if sig.starts_with("(Landroid/widget/GridLayout$Spec;") {
                    self.set_obj_field(recv, declaring, "rowSpec", "Landroid/widget/GridLayout$Spec;", a(1));
                    self.set_obj_field(recv, declaring, "columnSpec", "Landroid/widget/GridLayout$Spec;", a(2));
                }
                return void();
            }
            "Landroid/view/View;" if name == "generateViewId" => {
                let id = self.obj_field_static_counter();
                return int(id);
            }
            "Landroid/graphics/RectF;" if sig.starts_with("(Landroid/graphics/Rect;)") && matches!(name, "set" | "<init>") => {
                for k in ["left", "top", "right", "bottom"] {
                    let v = self.obj_field(a(1), "Landroid/graphics/Rect;", k, "I") as i32 as f32;
                    self.set_obj_field(recv, declaring, k, "F", v.to_bits());
                }
                return void();
            }
            "Landroid/view/Gravity;" => return self.gravity_call(args, sig, name),
            "Landroid/content/res/TypedArray;" => return self.typed_number(recv, args, name),
            "Landroid/graphics/Path;" if name == "op" => return self.path_op(args, sig),
            "Landroid/graphics/Outline;" => {
                let shape = match name {
                    "setRect" | "setRoundRect" if sig.starts_with("(Landroid/graphics/Rect;") => {
                        const R: &str = "Landroid/graphics/Rect;";
                        let g = |k: &str| self.obj_field(a(1), R, k, "I");
                        vec![g("left"), g("top"), g("right"), g("bottom"), if name == "setRoundRect" { a(2) } else { 0 }]
                    }
                    "setRect" | "setRoundRect" if sig.starts_with("(IIII") => {
                        [a(1), a(2), a(3), a(4), if name == "setRoundRect" { a(5) } else { 0 }].to_vec()
                    }
                    "setPath" | "setConvexPath" => {
                        // Rectángulo redondeado: el radio es lo que recorre la
                        // primera curva en horizontal.
                        let p = self.paths.get(&a(1));
                        let b = p.and_then(|p| p.bounds()).unwrap_or((0.0, 0.0, 0.0, 0.0));
                        let rad = p.map_or(0.0, |p| p.corner_radius());
                        vec![b.0.round() as i32 as u32, b.1.round() as i32 as u32, b.2.round() as i32 as u32, b.3.round() as i32 as u32, rad.to_bits()]
                    }
                    "setEmpty" | "setOval" => vec![0; 5],
                    _ => return None,
                };
                for (i, v) in shape.iter().enumerate() {
                    self.set_obj_field(recv, declaring, &format!("a2:shape{i}"), "I", *v);
                }
                return None;
            }
            "Landroid/graphics/RenderNode;" => {
                match name {
                    // El Outline se reutiliza: se copia como en el dispositivo.
                    "setOutline" => for i in 0..5 {
                        let key = format!("a2:shape{i}");
                        let v = if a(1) != 0 { self.obj_field(a(1), "Landroid/graphics/Outline;", &key, "I") } else { 0 };
                        self.set_obj_field(recv, declaring, &key, "I", v);
                    },
                    "setClipToOutline" => self.set_obj_field(recv, declaring, "a2:clipOutline", "I", a(1)),
                    _ => {}
                }
                return None;
            }
            _ => {}
        }
        if declaring == "Landroid/util/TypedValue;" && matches!(name, "getFraction" | "complexToFraction") {
            let data = if name == "getFraction" { self.obj_field(recv, declaring, "data", "I") } else { a(0) };
            let mant = ((data as i32) >> 8) as f32;
            let v = mant * [1.0, 1.0 / 128.0, 1.0 / 32768.0, 1.0 / 8388608.0][((data >> 4) & 3) as usize];
            let base = f32::from_bits(if data & 0xf == 1 { a(2) } else { a(1) });
            return int((v * base).to_bits() as i32);
        }
        if declaring == "Landroid/graphics/Rect;" && name == "isEmpty" {
            let g = |k: &str| self.obj_field(recv, declaring, k, "I") as i32;
            return int((g("left") >= g("right") || g("top") >= g("bottom")) as i32);
        }
        if declaring == "Landroid/graphics/RectF;" && name == "isEmpty" {
            let g = |k: &str| f32::from_bits(self.obj_field(recv, declaring, k, "F"));
            return int((g("left") >= g("right") || g("top") >= g("bottom")) as i32);
        }
        // ViewGroup.checkLayoutParams: cualquiera que no sea null.
        if name == "checkLayoutParams" && declaring == "Landroid/view/ViewGroup;" { return int((a(1) != 0) as i32); }
        if declaring == "Landroid/util/StateSet;" {
            let list = |vm: &Self, h: u32| (0..vm.array_len(h).unwrap_or(0)).filter_map(|i| vm.array_get_at(h, i).ok().map(|v| v as i32)).collect::<Vec<_>>();
            match name {
                "trimStateSet" => {
                    let all = list(self, a(0));
                    let n = (a(1) as usize).min(all.len());
                    return Some(self.alloc_array("[I", n).map(|h| {
                        for (i, v) in all[..n].iter().enumerate() { let _ = self.array_set_at(h, i, *v as u32 as u64); }
                        Outcome::ReturnObject(h)
                    }));
                }
                "stateSetMatches" => {
                    let have = if sig == "([I[I)Z" { list(self, a(1)) } else { vec![a(1) as i32] };
                    let ok = list(self, a(0)).iter().take_while(|s| **s != 0)
                        .all(|&s| if s > 0 { have.contains(&s) } else { !have.contains(&-s) });
                    return int(ok as i32);
                }
                "isWildCard" => return int(list(self, a(0)).first().is_none_or(|s| *s == 0) as i32),
                _ => {}
            }
        }
        if matches!(name, "getAttributeNameResource" | "getAttributeBooleanValue") && recv != 0 && (name == "getAttributeNameResource" || sig == "(IZ)Z") {
            // Atributo por posición del evento actual del lector XML.
            let c = self.object_class(recv).unwrap_or("").to_string();
            let ev = self.obj_field(recv, &c, "xml:index", "I") as i32;
            if c.contains("Xml") && ev >= 0 {
                let g = |k: &str| self.obj_field(recv, &c, &format!("xml:ev{ev}:attr{}:{k}", a(1)), "I");
                if name == "getAttributeNameResource" { return int(g("resid") as i32); }
                return int(if g("datatype") == 0x12 { (g("data") != 0) as i32 } else { a(2) as i32 });
            }
        }
        if name == "mergeDrawableStates" && sig == "([I[I)[I" {
            // Añade detrás del último estado distinto de cero.
            let list = |vm: &Self, h: u32| (0..vm.array_len(h).unwrap_or(0)).filter_map(|i| vm.array_get_at(h, i).ok()).collect::<Vec<_>>();
            let at = list(self, a(0)).iter().rposition(|v| *v != 0).map_or(0, |i| i + 1);
            for (i, v) in list(self, a(1)).into_iter().enumerate() { let _ = self.array_set_at(a(0), at + i, v as u64); }
            return obj(a(0));
        }
        if name == "spec" && declaring == "Landroid/widget/GridLayout;" {
            // spec(start[, size][, alignment][, weight])
            let Ok(h) = self.alloc_object("Landroid/widget/GridLayout$Spec;") else { return None };
            let c = "Landroid/widget/GridLayout$Spec;";
            self.set_obj_field(h, c, "a2:start", "I", a(0));
            if sig.starts_with("(II") { self.set_obj_field(h, c, "a2:size", "I", a(1)); }
            if sig.contains("F)") { self.set_obj_field(h, c, "a2:weight", "F", *args.last().unwrap_or(&0)); }
            return obj(h);
        }
        if recv == 0 { return None; }
        let class = self.object_class(recv)?.to_string();
        match name {
            "getConstantState" if self.class_is(&class, "Landroid/graphics/drawable/Drawable;") => {
                const CS: &str = "Landroid/graphics/drawable/Drawable$ConstantState;";
                return Some(self.alloc_object(CS).map(|h| {
                    self.set_obj_field(h, CS, "a2:drawable", OBJ, recv);
                    Outcome::ReturnObject(h)
                }));
            }
            "newDrawable" if self.class_is(&class, "Landroid/graphics/drawable/Drawable$ConstantState;") => {
                let d = self.obj_field(recv, "Landroid/graphics/drawable/Drawable$ConstantState;", "a2:drawable", OBJ);
                if d == 0 && sig != "()Landroid/graphics/drawable/Drawable;" {
                    // newDrawable(Resources) delega en newDrawable().
                    return Some(self.call_instance(recv, "newDrawable", "()Landroid/graphics/drawable/Drawable;", &[recv]));
                }
                return obj(d);
            }
            "getDrawable" if sig == "()Landroid/graphics/drawable/Drawable;" && class == "Landroid/graphics/drawable/InsetDrawable;" => {
                let arr = self.obj_field(recv, "Landroid/graphics/drawable/LayerDrawable;", "a2:layers", "[Landroid/graphics/drawable/Drawable;");
                return obj(self.array_get_at(arr, 0).unwrap_or(0) as u32);
            }
            "draw" if sig == "(Landroid/graphics/Canvas;)V" && matches!(self.framework_drawable_class(recv).as_str(), "Landroid/graphics/drawable/LayerDrawable;"
                | "Landroid/graphics/drawable/InsetDrawable;" | "Landroid/graphics/drawable/RippleDrawable;") => {
                const D: &str = "Landroid/graphics/drawable/Drawable;";
                const L: &str = "Landroid/graphics/drawable/LayerDrawable;";
                let b = ["boundsLeft", "boundsTop", "boundsRight", "boundsBottom"].map(|k| self.obj_field(recv, D, k, "I") as i32);
                let arr = self.obj_field(recv, L, "a2:layers", "[Landroid/graphics/drawable/Drawable;");
                let mut layers: Vec<(u32, [i32; 4])> = (0..self.array_len(arr).unwrap_or(0)).map(|i| {
                    let d = self.array_get_at(arr, i).unwrap_or(0) as u32;
                    (d, [0, 1, 2, 3].map(|e| self.obj_field(recv, L, &format!("a2:inset{i}_{e}"), "I") as i32))
                }).collect();
                layers.push((self.obj_field(recv, "Landroid/graphics/drawable/RippleDrawable;", "a2:content", D), [0; 4]));
                if layers.iter().all(|l| l.0 == 0) { return None; }
                for (d, i) in layers.into_iter().filter(|l| l.0 != 0) {
                    let r = [b[0] + i[0], b[1] + i[1], b[2] - i[2], b[3] - i[3]].map(|v| v as u32);
                    let _ = self.call_instance(d, "setBounds", "(IIII)V", &[d, r[0], r[1], r[2], r[3]]);
                    if let Err(e) = self.call_instance(d, "draw", sig, &[d, a(1)]) { return Some(Err(e)); }
                }
                return void();
            }
            "getDrawable" | "getNumberOfLayers" if self.framework_drawable_class(recv) == "Landroid/graphics/drawable/RippleDrawable;" => {
                const R: &str = "Landroid/graphics/drawable/RippleDrawable;";
                let content = self.obj_field(recv, R, "a2:content", "Landroid/graphics/drawable/Drawable;");
                return if name == "getNumberOfLayers" { int((content != 0) as i32) } else { obj(if a(1) == 0 { content } else { 0 }) };
            }
            "getState" if sig == "()[I" && self.class_is(&class, "Landroid/graphics/drawable/Drawable;") => {
                let h = self.obj_field(recv, &class, "a2:state", "[I");
                if h != 0 { return obj(h); }
                return Some(self.alloc_array("[I", 0).map(|h| {
                    self.set_obj_field(recv, &class, "a2:state", "[I", h);
                    Outcome::ReturnObject(h)
                }));
            }
            "setState" if sig == "([I)Z" && self.class_is(&class, "Landroid/graphics/drawable/Drawable;") => {
                let old = self.obj_field(recv, &class, "a2:state", "[I");
                let list = |vm: &Self, h: u32| (0..vm.array_len(h).unwrap_or(0)).filter_map(|i| vm.array_get_at(h, i).ok()).collect::<Vec<_>>();
                if old != 0 && list(self, old) == list(self, a(1)) { return int(0); }
                self.set_obj_field(recv, &class, "a2:state", "[I", a(1));
                // Los contenedores reparten el estado entre sus capas.
                const D: &str = "Landroid/graphics/drawable/Drawable;";
                let layers = self.obj_field(recv, "Landroid/graphics/drawable/LayerDrawable;", "a2:layers", "[Landroid/graphics/drawable/Drawable;");
                let mut inner = list(self, layers).into_iter().map(|v| v as u32).collect::<Vec<_>>();
                inner.push(self.obj_field(recv, "Landroid/graphics/drawable/RippleDrawable;", "a2:content", D));
                for d in inner.into_iter().filter(|d| *d != 0) {
                    let _ = self.call_instance(d, "setState", "([I)Z", &[d, a(1)]);
                }
                let java = self.find_method_declaring(&class, "onStateChange", "([I)Z")
                    .is_some_and(|(_, m)| matches!(m.kind, crate::object::MethodKind::Code { .. }));
                return if java { Some(self.call_instance(recv, "onStateChange", "([I)Z", &[recv, a(1)])) } else { None };
            }
            "addRule" | "removeRule" if class.contains("LayoutParams") => {
                let value = if name == "removeRule" { 0 } else if sig == "(I)V" { u32::MAX } else { a(2) };
                self.set_obj_field(recv, &class, &format!("a2:rule{}", a(1)), "I", value);
                return void();
            }
            _ => {}
        }
        if !self.class_is(&class, "Landroid/view/View;") { return None; }
        match name {
            "draw" if sig == "(Landroid/graphics/Canvas;)V" => {
                // View.draw: el fondo y los hijos salen del árbol; aquí,
                // onDraw y después dispatchDraw, si la vista los tiene.
                let mut drawn = false;
                for step in ["onDraw", "dispatchDraw"] {
                    let own = self.find_method_declaring(&class, step, sig)
                        .is_some_and(|(d, m)| !crate::spaces::system_class(&d) && matches!(m.kind, crate::object::MethodKind::Code { .. }));
                    if !own { continue; }
                    if let Err(e) = self.call_instance(recv, step, sig, &[recv, a(1)]) { return Some(Err(e)); }
                    drawn = true;
                }
                return drawn.then_some(Ok(Outcome::ReturnVoid));
            }
            "check" | "clearCheck" if self.class_is(&class, "Landroid/widget/RadioGroup;") => {
                let want = if name == "check" { a(1) as i32 } else { -1 };
                fn radios(n: &ViewNode, out: &mut Vec<(u32, i32, bool)>) {
                    for c in &n.children { out.push((c.handle, c.id, c.checked)); radios(c, out); }
                }
                let mut all = Vec::new();
                if let Some(n) = self.find_view_node_mut(recv) { radios(n, &mut all); }
                for (h, id, on) in all {
                    let c = self.object_class(h).unwrap_or("").to_string();
                    if h == 0 || on == (id == want) || !self.class_is(&c, "Landroid/widget/CompoundButton;") { continue; }
                    if let Err(e) = self.call_instance(h, "setChecked", "(Z)V", &[h, (id == want) as u32]) { return Some(Err(e)); }
                }
                return None;
            }
            "getDrawableState" => return Some(self.call_instance(recv, "onCreateDrawableState", "(I)[I", &[recv, 0])),
            "onCreateDrawableState" => {
                let mut st = Vec::new();
                let compound = self.class_is(&class, "Landroid/widget/CompoundButton;") || self.class_is(&class, "Landroid/widget/CheckedTextView;");
                if let Some(n) = self.find_view_node_mut(recv) {
                    if n.pressed { st.push(0x0101_00a7); }
                    if n.focused { st.push(0x0101_009c); }
                    if n.selected { st.push(0x0101_00a1); }
                    if n.enabled { st.push(0x0101_009e); }
                    if n.checked && compound { st.push(0x0101_00a0); }
                } else { st.push(0x0101_009e); }
                st.push(0x0101_009d);
                let total = st.len() + a(1) as usize;
                return Some(self.alloc_array("[I", total).map(|h| {
                    for (i, v) in st.into_iter().enumerate() { let _ = self.array_set_at(h, i, v as u64); }
                    Outcome::ReturnObject(h)
                }));
            }
            "refreshDrawableState" => return Some(self.call_instance(recv, "drawableStateChanged", "()V", &[recv])),
            "setTextColor" if sig == "(Landroid/content/res/ColorStateList;)V" && !self.theme_busy => {
                self.theme_busy = true;
                let r = self.native_android_framework_fn(declaring, args, sig, name, 0);
                self.theme_busy = false;
                self.sync_text_color(recv);
                return Some(r);
            }
            "setChecked" | "setEnabled" | "setSelected" | "setPressed" | "setActivated" | "toggle" if !self.state_busy => {
                // El cambio de estado repinta fondo, iconos y texto.
                self.state_busy = true;
                let r = self.native_android_framework_fn(declaring, args, sig, name, 0);
                self.state_busy = false;
                if r.is_ok() { let _ = self.call_instance(recv, "refreshDrawableState", "()V", &[recv]); }
                return Some(r);
            }
            "drawableStateChanged" => {
                self.sync_text_color(recv);
                self.sync_extra_states(recv);
                if let Some(n) = self.find_view_node_mut(recv) { if n.java_bg_size != (0, 0) { n.java_bg_size = (-1, -1); } }
                self.force_render = true;
                return void();
            }
            "generateDefaultLayoutParams" if sig.starts_with("()") && sig.ends_with("LayoutParams;") => {
                let lp = self.layout_params_class(&class);
                let base = self.framework_view_class(&class);
                let (w, h): (i32, i32) = match base.as_str() {
                    "Landroid/widget/FrameLayout;" => (-1, -1),
                    "Landroid/widget/LinearLayout;" if self.find_view_node_mut(recv).is_some_and(|n| n.orientation_vertical) => (-1, -2),
                    _ => (-2, -2),
                };
                return Some(self.alloc_object(&lp).map(|o| {
                    self.set_obj_field(o, &lp, "width", "I", w as u32);
                    self.set_obj_field(o, &lp, "height", "I", h as u32);
                    self.set_obj_field(o, &lp, "gravity", "I", u32::MAX);
                    Outcome::ReturnObject(o)
                }));
            }
            _ => {}
        }
        match name {
            "setLayoutParams" if a(1) != 0 => { self.params_to_node(recv, a(1)); None }
            "addView" => {
                let params = args.iter().skip(2).copied()
                    .find(|h| *h != 0 && self.object_class(*h).is_some_and(|c| c.contains("LayoutParams")));
                if let Some(p) = params {
                    self.params_to_node(a(1), p);
                    // addViewInner → setLayoutParams → resolveLayoutParams,
                    // antes de que el padre mida.
                    let vclass = self.object_class(a(1)).unwrap_or("Landroid/view/View;").to_string();
                    self.set_obj_field(a(1), &vclass, "mLayoutParams", "Landroid/view/ViewGroup$LayoutParams;", p);
                    self.resolve_layout_params_direction(a(1));
                }
                None
            }
            "setColumnCount" | "setRowCount" => {
                let key = if name == "setRowCount" { "rowCount" } else { "columnCount" };
                if let Some(n) = self.ensure_view_node(recv) {
                    n.relative_rules.retain(|r| r.0 != key);
                    n.relative_rules.push((key.into(), a(1) as i32));
                }
                void()
            }
            "setText" if sig.contains("CharSequence;") => {
                let runs = self.styled_runs(recv, a(1));
                if let Some(n) = self.ensure_view_node(recv) { n.text_runs = runs; }
                None
            }
            "setHeight" | "setWidth" if sig == "(I)V" => {
                // TextView: tamaño exacto = mínimo y máximo a la vez.
                let v = a(1) as i32;
                if let Some(n) = self.ensure_view_node(recv) {
                    if name == "setWidth" { n.min_width = v; } else { n.min_height = v; }
                }
                void()
            }
            "setMinWidth" | "setMinimumWidth" | "setMinHeight" | "setMinimumHeight" => {
                let v = a(1) as i32;
                if let Some(n) = self.ensure_view_node(recv) {
                    if name.ends_with("Width") { n.min_width = v; } else { n.min_height = v; }
                }
                None
            }
            "setTextAppearance" if self.class_is(&class, "Landroid/widget/TextView;") => {
                self.apply_text_appearance(recv, if sig == "(I)V" { a(1) } else { a(2) });
                void()
            }
            "setClipToOutline" | "setOutlineProvider" | "invalidateOutline" => {
                match name {
                    "setClipToOutline" => self.set_obj_field(recv, &class, "a2:clipToOutline", "Z", a(1)),
                    "setOutlineProvider" => self.set_obj_field(recv, &class, "a2:outlineProvider", OBJ, a(1)),
                    _ => {}
                }
                self.set_obj_field(recv, &class, "a2:outlineFor", "I", 0);
                self.force_render = true;
                void()
            }
            "getClipToOutline" => int(self.obj_field(recv, &class, "a2:clipToOutline", "Z") as i32),
            "getOutlineProvider" => obj(self.obj_field(recv, &class, "a2:outlineProvider", OBJ)),
            "setElevation" => {
                let v = f32::from_bits(a(1));
                if let Some(n) = self.ensure_view_node(recv) { n.elevation = v; }
                self.set_obj_field(recv, &class, "a2:elevation", "F", a(1));
                None
            }
            "getElevation" => int(self.obj_field(recv, &class, "a2:elevation", "F") as i32),
            "setStretchAllColumns" => {
                if let Some(n) = self.ensure_view_node(recv) { n.stretch_columns = if a(1) != 0 { vec![-1] } else { vec![] }; }
                void()
            }
            "setProgress" | "setSecondaryProgress" | "setMax" => {
                self.set_obj_field(recv, &class, name, "I", a(1));
                // ProgressBar.doRefreshProgress: el dibujo recibe el nivel (0..10000).
                let bar = self.obj_field(recv, &class, "progress:drawable", "Landroid/graphics/drawable/Drawable;");
                if bar != 0 && name != "setSecondaryProgress" {
                    let max = match self.obj_field(recv, &class, "setMax", "I") as i32 { m if m > 0 => m, _ => 100 };
                    let at = self.obj_field(recv, &class, "setProgress", "I") as i32;
                    let level = (at.clamp(0, max) as i64 * 10_000 / max as i64) as u32;
                    if let Err(e) = self.call_instance(bar, "setLevel", "(I)Z", &[bar, level]) { return Some(Err(e)); }
                }
                if name == "setProgress" {
                    let l = self.obj_field(recv, &class, "a2:seekListener", OBJ);
                    if l != 0 {
                        let _ = self.call_instance(l, "onProgressChanged", "(Landroid/widget/SeekBar;IZ)V", &[l, recv, a(1), 0]);
                    }
                }
                self.force_render = true;
                void()
            }
            "setOnSeekBarChangeListener" => { self.set_obj_field(recv, &class, "a2:seekListener", OBJ, a(1)); None }
            "getProgress" | "getSecondaryProgress" | "getMax" => {
                let key = format!("s{}", &name[1..]);
                let v = self.obj_field(recv, &class, &key, "I") as i32;
                int(if name == "getMax" && v == 0 { 100 } else { v })
            }
            "isIndeterminate" => {
                let v = self.obj_field(recv, &class, "a2:indeterminate", "I") != 0;
                let bar = self.obj_field(recv, &class, "view:defStyle", "I") != 0;
                int((v || (class == "Landroid/widget/ProgressBar;" && !bar)) as i32)
            }
            "getRating" => int(self.obj_field(recv, &class, "a2:rating", "F") as i32),
            // Las sugerencias van en una ventana aparte, no como hijas del campo.
            "setAdapter" | "getAdapter" if self.class_is(&class, "Landroid/widget/AutoCompleteTextView;") => {
                if name == "getAdapter" { return obj(self.obj_field(recv, &class, "a2:adapter", OBJ)); }
                self.set_obj_field(recv, &class, "a2:adapter", OBJ, a(1));
                void()
            }
            "setAdapter" | "setSelection" | "setOnItemSelectedListener" | "getSelectedItemPosition" | "getSelectedItem"
                if self.class_is(&class, "Landroid/widget/Spinner;") =>
            {
                match name {
                    "setAdapter" => self.set_obj_field(recv, &class, "a2:adapter", OBJ, a(1)),
                    "setSelection" => self.set_obj_field(recv, &class, "a2:selected", "I", a(1)),
                    "setOnItemSelectedListener" => self.set_obj_field(recv, &class, "a2:itemListener", OBJ, a(1)),
                    "getSelectedItemPosition" => return int(self.obj_field(recv, &class, "a2:selected", "I") as i32),
                    _ => {
                        let ad = self.obj_field(recv, &class, "a2:adapter", OBJ);
                        let at = self.obj_field(recv, &class, "a2:selected", "I");
                        if ad == 0 { return obj(0); }
                        return Some(self.call_instance(ad, "getItem", "(I)Ljava/lang/Object;", &[ad, at]));
                    }
                }
                self.set_obj_field(recv, &class, "a2:selectionDirty", "I", 1);
                self.force_render = true;
                void()
            }
            _ => None,
        }
    }

    /// Recorte de las vistas con clipToOutline: contorno del proveedor de la
    /// app o, sin él, el del fondo.
    pub(crate) fn sync_outline_clips(&mut self) -> bool {
        if !crate::gui::modern() { return false; }
        let mut changed = false;
        fn collect(n: &ViewNode, out: &mut Vec<(u32, i32, i32)>) {
            if n.visibility != 0 { return; }
            if n.handle != 0 && n.bounds.2 > 0 && n.bounds.3 > 0 { out.push((n.handle, n.bounds.2, n.bounds.3)); }
            n.children.iter().for_each(|c| collect(c, out));
        }
        let mut views = Vec::new();
        if let Some(root) = self.content_view.as_ref() { collect(root, &mut views); }
        const O: &str = "Landroid/graphics/Outline;";
        const SIG: &str = "(Landroid/view/View;Landroid/graphics/Outline;)V";
        for (h, w, tall) in views {
            let class = self.object_class(h).unwrap_or("").to_string();
            let clip = self.obj_field(h, &class, "a2:clipToOutline", "Z") != 0;
            let provider = self.obj_field(h, &class, "a2:outlineProvider", OBJ);
            if !clip && provider == 0 { continue; }
            let key = (w as u32) << 16 | (tall as u32 & 0xffff);
            if self.obj_field(h, &class, "a2:outlineFor", "I") == key { continue; }
            self.set_obj_field(h, &class, "a2:outlineFor", "I", key);
            let java = provider != 0 && self.object_class(provider).map(str::to_string).is_some_and(|c| {
                self.find_method_declaring(&c, "getOutline", SIG).is_some_and(|(_, m)| matches!(m.kind, crate::object::MethodKind::Code { .. }))
            });
            let mut shape = None;
            if java {
                let Ok(o) = self.alloc_object(O) else { continue };
                if self.call_instance(provider, "getOutline", SIG, &[provider, h, o]).is_err() { continue; }
                let g = |i: usize| self.obj_field(o, O, &format!("a2:shape{i}"), "I");
                let r = [g(0) as i32, g(1) as i32, g(2) as i32, g(3) as i32];
                if r[2] > r[0] && r[3] > r[1] { shape = Some((r, f32::from_bits(g(4)))); }
            }
            // Sin proveedor propio: el contorno es el del fondo.
            let bg = self.obj_field(h, &class, "mBackground", "Landroid/graphics/drawable/Drawable;");
            if shape.is_none() && !java && bg != 0 {
                const G: &str = "Landroid/graphics/drawable/GradientDrawable;";
                if self.framework_drawable_class(bg) == G {
                    let rad = f32::from_bits(self.obj_field(bg, G, "a2:radius", "F"));
                    shape = Some(([0, 0, w, tall], rad));
                }
            }
            let Some(n) = self.find_view_node_mut(h) else { continue };
            let shape = shape.or(n.outline.map(|o| (o, n.outline_radius)));
            changed |= n.clip_outline != if clip { shape } else { None };
            if let Some((r, rad)) = shape { n.outline = Some(r); n.outline_radius = rad; }
            n.clip_outline = if clip { shape } else { None };
        }
        changed
    }

    /// LinearLayout.onMeasure, segunda pasada: los hijos con peso se miden con
    /// su parte exacta del espacio libre.
    /// Sin tamaño exacto cada uno mide su contenido y se devuelve la suma.
    pub(crate) fn measure_weighted_children(&mut self, recv: u32, ws: u32, hs: u32) -> Option<(bool, i32)> {
        let class = self.object_class(recv).unwrap_or("").to_string();
        if !self.class_is(&class, "Landroid/widget/LinearLayout;") { return None; }
        let n = self.find_view_node_mut(recv)?;
        let vertical = n.orientation_vertical;
        let main = if vertical { hs } else { ws };
        let exact_main = main & 0xc000_0000 == 0x4000_0000;
        let pad = n.padding;
        let kids: Vec<_> = n.children.iter().filter(|c| c.visibility != 8 && c.handle != 0)
            .map(|c| (c.handle, c.weight, c.layout_width, c.layout_height, c.margin)).collect();
        let total: f32 = kids.iter().map(|k| k.1.max(0.0)).sum();
        if total <= 0.0 { return None; }
        let get = |vm: &mut Self, h: u32, m: &str| match vm.call_instance(h, m, "()I", &[h]) { Ok(Outcome::ReturnInt(v)) => v, _ => 0 };
        let mut free = (main & 0x3fff_ffff) as i32 - if vertical { pad[1] + pad[3] } else { pad[0] + pad[2] };
        let mut base = Vec::new();
        for k in &kids {
            let size = if vertical { k.3 } else { k.2 };
            if !exact_main && k.1 > 0.0 && size == 0 {
                let room = if main == 0 { 0 } else { 0x8000_0000 | free.max(0) as u32 };
                let cross = |spec: u32, lp: i32, around: i32| {
                    let left = ((spec & 0x3fff_ffff) as i32 - around).max(0) as u32;
                    match (lp, spec & 0xc000_0000) {
                        (v, _) if v >= 0 => 0x4000_0000 | v as u32,
                        (-1, 0x4000_0000) => 0x4000_0000 | left,
                        (_, 0) => 0,
                        _ => 0x8000_0000 | left,
                    }
                };
                let (w, h) = if vertical { (cross(ws, k.2, pad[0] + pad[2] + k.4[0] + k.4[2]), room) }
                    else { (room, cross(hs, k.3, pad[1] + pad[3] + k.4[1] + k.4[3])) };
                let _ = self.call_instance(k.0, "measure", "(II)V", &[k.0, w, h]);
            }
            let used = if exact_main && k.1 > 0.0 && size == 0 { 0 } else { get(self, k.0, if vertical { "getMeasuredHeight" } else { "getMeasuredWidth" }) };
            free -= used + if vertical { k.4[1] + k.4[3] } else { k.4[0] + k.4[2] };
            base.push(used);
        }
        if !exact_main {
            let around: i32 = kids.iter().map(|k| if vertical { k.4[1] + k.4[3] } else { k.4[0] + k.4[2] }).sum();
            return Some((vertical, base.iter().sum::<i32>() + around + if vertical { pad[1] + pad[3] } else { pad[0] + pad[2] }));
        }
        for (k, used) in kids.iter().zip(base) {
            if k.1 <= 0.0 { continue; }
            let share = (used + (free as f32 * k.1 / total) as i32).max(0) as u32;
            let (spec, size, around) = if vertical { (ws, k.2, pad[0] + pad[2] + k.4[0] + k.4[2]) } else { (hs, k.3, pad[1] + pad[3] + k.4[1] + k.4[3]) };
            let room = ((spec & 0x3fff_ffff) as i32 - around).max(0) as u32;
            let cross = match (size, spec & 0xc000_0000) {
                (v, _) if v >= 0 => 0x4000_0000 | v as u32,
                (-1, 0x4000_0000) => 0x4000_0000 | room,
                (_, 0) => 0,
                _ => 0x8000_0000 | room,
            };
            let exact = 0x4000_0000 | share;
            let (w, h) = if vertical { (cross, exact) } else { (exact, cross) };
            let _ = self.call_instance(k.0, "measure", "(II)V", &[k.0, w, h]);
        }
        None
    }

    /// TextView.updateTextColors: color de la lista para el estado actual.
    fn sync_text_color(&mut self, recv: u32) {
        const CSL: &str = "Landroid/content/res/ColorStateList;";
        let list = self.obj_field(recv, "Landroid/widget/TextView;", "view:textColors", CSL);
        if list == 0 { return; }
        let Ok(Outcome::ReturnObject(st)) = self.call_instance(recv, "getDrawableState", "()[I", &[recv]) else { return };
        let Ok(Outcome::ReturnInt(c)) = self.call_instance(list, "getColorForState", "([II)I", &[list, st, 0]) else { return };
        if let Some(n) = self.find_view_node_mut(recv) {
            n.text_color = Some(c as u32);
            n.text_color_states.clear();
        }
    }

    /// Temas por contexto: Resources.Theme guarda la lista de estilos aplicados
    /// y cada consulta usa la del contexto que la hace.
    fn theme_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Reply> {
        const T: &str = "Landroid/content/res/Resources$Theme;";
        const TA: &str = "Landroid/content/res/TypedArray;";
        const CTW: &str = "Landroid/view/ContextThemeWrapper;";
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        const CW: &str = "Landroid/content/ContextWrapper;";
        const CTX: &str = "Landroid/content/Context;";
        if recv != 0 && (name == "attachBaseContext" || name == "<init>" && declaring == CW && sig == "(Landroid/content/Context;)V") {
            self.set_obj_field(recv, CW, "mBase", CTX, a(1));
        }
        if name == "getBaseContext" && recv != 0 {
            let own = self.obj_field(recv, CTW, "a2:base", OBJ);
            let base = if own != 0 { own } else { self.obj_field(recv, CW, "mBase", CTX) };
            if base != 0 { return Some(obj(base)); }
        }
        let themed = matches!(name, "obtainStyledAttributes" | "resolveAttribute" | "getColorStateList" | "getColor" | "getDrawable"
            | "loadDrawable" | "inflate" | "setContentView" | "getTheme" | "applyStyle" | "setTo" | "newTheme" | "setTheme")
            || name == "<init>" && sig.starts_with("(Landroid/content/Context;");
        if !themed || self.theme_busy { return None; }
        if declaring == T {
            match name {
                "applyStyle" => {
                    let mut c = self.theme_chain_of(recv);
                    // force=false: no pisa lo que el tema ya define.
                    if a(2) != 0 || c.is_empty() { c.retain(|t| *t != a(1)); c.push(a(1)); } else if !c.contains(&a(1)) { c.insert(0, a(1)); }
                    self.store_theme_chain(recv, &c);
                    return Some(void());
                }
                "setTo" => {
                    let c = self.theme_chain_of(a(1));
                    self.store_theme_chain(recv, &c);
                    return Some(void());
                }
                _ => {}
            }
        }
        if name == "newTheme" {
            return Some(Some(self.alloc_object(T).map(Outcome::ReturnObject)));
        }
        if declaring == CTW && name == "<init>" {
            self.set_obj_field(recv, CTW, "a2:base", OBJ, a(1));
            if sig == "(Landroid/content/Context;I)V" { self.set_obj_field(recv, CTW, "a2:themeRes", "I", a(2)); }
            if sig.ends_with("Theme;)V") { self.set_obj_field(recv, CTW, "a2:theme", T, a(2)); }
            return None;
        }
        if recv == 0 { return None; }
        let class = self.object_class(recv)?.to_string();
        let is_context = self.class_is(&class, "Landroid/content/Context;");
        if name == "setTheme" && is_context {
            self.set_obj_field(recv, CTW, "a2:themeRes", "I", a(1));
            self.set_obj_field(recv, CTW, "a2:theme", T, 0);
            return None;
        }
        if name == "getTheme" && is_context {
            let mut h = self.obj_field(recv, CTW, "a2:theme", T);
            if h == 0 {
                h = match self.alloc_object(T) { Ok(h) => h, Err(e) => return Some(Some(Err(e))) };
                self.set_obj_field(recv, CTW, "a2:theme", T, h);
                let base = self.obj_field(recv, CTW, "a2:base", OBJ);
                let base = if base != 0 { base } else { self.obj_field(recv, "Landroid/content/ContextWrapper;", "mBase", "Landroid/content/Context;") };
                let mut chain = if base != 0 && base != recv { self.context_chain(base) } else { self.base_chain() };
                let mut own = self.obj_field(recv, CTW, "a2:themeRes", "I");
                // ActivityThread llama a setTheme() con el tema del manifiesto
                // antes de onCreate, aunque la aplicación no declare ninguno.
                if own == 0 && self.class_is(&class, "Landroid/app/Activity;") {
                    own = self.own_resources().and_then(|p| p.activity_theme(&class)).unwrap_or(0);
                }
                if own != 0 && chain.last() != Some(&own) { chain.push(own); }
                self.store_theme_chain(h, &chain);
            }
            return Some(obj(h));
        }
        // Un contexto a medio construir aún no conoce su tema.
        if name == "<init>" && is_context { return None; }
        let chain = if class == T {
            self.theme_chain_of(recv)
        } else if is_context {
            self.context_chain(recv)
        } else if class == TA {
            let t = self.obj_field(recv, TA, "a2:theme", T);
            if t != 0 { self.theme_chain_of(t) } else { self.base_chain() }
        } else if name == "<init>" {
            self.context_chain(a(1))
        } else if let Some(t) = args.iter().skip(1).copied().find(|h| self.object_class(*h) == Some(T)) {
            self.theme_chain_of(t)
        } else if name == "inflate" {
            let c = self.obj_field(recv, "Landroid/view/LayoutInflater;", "mContext", "Landroid/content/Context;");
            if c != 0 { self.context_chain(c) } else { self.base_chain() }
        } else {
            self.base_chain()
        };
        if let Some(p) = self.own_resources() { p.set_theme_chain(&chain); }
        if name == "inflate" && crate::env_set!("A2_TRACE_THEME") { eprintln!("tema de 0x{:x}: {chain:x?}", a(1)); }
        if crate::env_set!("A2_TRACE_THEME") { eprintln!("[theme] {class}.{name} {chain:08x?}"); }
        if name == "obtainStyledAttributes" {
            self.theme_busy = true;
            let r = self.native_android_framework_fn(declaring, args, sig, name, 0);
            self.theme_busy = false;
            if let Ok(Outcome::ReturnObject(h)) = &r {
                let h = *h;
                // @null es «sin valor»: hasValue() devuelve false.
                for i in 0..self.obj_field(h, TA, "typedarray:len", "I") {
                    let key = format!("typedarray:type:{i}");
                    if self.obj_field(h, TA, &key, "I") == 1 && self.obj_field(h, TA, &format!("typedarray:value:{i}"), "I") == 0 {
                        self.set_obj_field(h, TA, &key, "I", 0);
                    }
                }
                if let Ok(t) = self.alloc_object(T) {
                    self.store_theme_chain(t, &chain);
                    self.set_obj_field(h, TA, "a2:theme", T, t);
                }
            }
            return Some(Some(r));
        }
        // Color o ColorStateList por referencia: el color en reposo.
        if name == "getColor" && (sig == "(I)I" || sig == "(II)I" || sig == "(ILandroid/content/res/Resources$Theme;)I") {
            let id = if class == TA {
                let v = self.obj_field(recv, TA, &format!("typedarray:value:{}", a(1)), "I");
                match self.obj_field(recv, TA, &format!("typedarray:type:{}", a(1)), "I") {
                    1 | 3 => v,
                    0x10..=0x1f => return Some(int(v as i32)),
                    _ => return Some(int(a(2) as i32)),
                }
            } else { a(1) };
            let p = self.own_resources()?;
            if let Some((0x1c..=0x1f, c)) = p.typed_value(id) { return Some(int(c as i32)); }
            let states = p.color_state_list(id);
            let c = states.iter().find(|s| s.0.is_empty()).or(states.last())?.1;
            return Some(int(c as i32));
        }
        None
    }

    /// Estados propios de la vista (primera, última… de un grupo) para
    /// elegir el fondo de un selector.
    fn sync_extra_states(&mut self, view: u32) {
        const SIG: &str = "(I)[I";
        let Some(class) = self.object_class(view).map(str::to_string) else { return };
        let own = self.find_method_declaring(&class, "onCreateDrawableState", SIG)
            .is_some_and(|(_, m)| matches!(m.kind, crate::object::MethodKind::Code { .. }));
        if !own { return; }
        let Ok(Outcome::ReturnObject(arr)) = self.call_instance(view, "onCreateDrawableState", SIG, &[view, 0]) else { return };
        let ids: Vec<i32> = (0..self.array_len(arr).unwrap_or(0) as i32).filter_map(|i| self.array_get(arr, i, 0).ok()).map(|v| v as i32).collect();
        let states: Vec<_> = ids.into_iter().filter(|v| *v > 0).filter_map(Self::state_attr_name)
            .filter(|s| matches!(*s, "state_first" | "state_middle" | "state_last" | "state_single" | "state_expanded")).collect();
        if let Some(n) = self.find_view_node_mut(view) { n.extra_states = states; }
    }

    /// Contexto con el `android:theme` del elemento (ContextThemeWrapper).
    pub(crate) fn themed_context(&mut self, context: u32, theme: u32) -> u32 {
        if theme == 0 || context == 0 || self.api_profile != crate::profile::ApiProfile::Android17 { return context; }
        let Ok(h) = self.alloc_object("Landroid/view/ContextThemeWrapper;") else { return context };
        let roots = self.extra_gc_roots.len();
        self.extra_gc_roots.push(h);
        let ok = self.call_instance(h, "<init>", "(Landroid/content/Context;I)V", &[h, context, theme]).is_ok();
        self.extra_gc_roots.truncate(roots);
        if ok { h } else { context }
    }

    fn base_chain(&self) -> Vec<u32> {
        let Some(p) = self.own_resources() else { return Vec::new() };
        p.application_theme().into_iter().collect()
    }

    pub(crate) fn context_chain(&mut self, ctx: u32) -> Vec<u32> {
        const SIG: &str = "()Landroid/content/res/Resources$Theme;";
        if ctx == 0 { return self.base_chain(); }
        match self.call_instance(ctx, "getTheme", SIG, &[ctx]) {
            Ok(Outcome::ReturnObject(t)) if t != 0 => self.theme_chain_of(t),
            _ => self.base_chain(),
        }
    }

    fn theme_chain_of(&self, theme: u32) -> Vec<u32> {
        const T: &str = "Landroid/content/res/Resources$Theme;";
        (0..self.obj_field(theme, T, "a2:n", "I")).map(|i| self.obj_field(theme, T, &format!("a2:t{i}"), "I")).collect()
    }

    fn store_theme_chain(&mut self, theme: u32, chain: &[u32]) {
        const T: &str = "Landroid/content/res/Resources$Theme;";
        self.set_obj_field(theme, T, "a2:n", "I", chain.len() as u32);
        for (i, s) in chain.iter().enumerate() { self.set_obj_field(theme, T, &format!("a2:t{i}"), "I", *s); }
    }

    /// ColorDrawable.setAlpha/getAlpha y OnScrollChangedListener: las barras
    /// que aparecen al desplazar usan los dos.
    pub(crate) fn scroll_and_alpha_call(&mut self, declaring: &str, args: &[u32], name: &str) -> Reply {
        const C: &str = "Landroid/graphics/drawable/ColorDrawable;";
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        if declaring == "Landroid/view/ViewTreeObserver;" {
            if !matches!(name, "addOnScrollChangedListener" | "removeOnScrollChangedListener") { return None; }
            self.services.tree_observers.retain(|(k, l)| k != "scroll" || *l != a(1));
            if name.starts_with("add") && a(1) != 0 { self.add_tree_observer("scroll", a(1)); }
            return Some(Ok(Outcome::ReturnVoid));
        }
        // Barras de una View: cuánto hay, cuánto se ve y cuánto se ha pasado.
        if let Some(rest) = name.strip_prefix("computeVerticalScroll").map(|r| (true, r)).or_else(|| name.strip_prefix("computeHorizontalScroll").map(|r| (false, r))) {
            if args.len() != 1 || !self.object_class(recv).map(str::to_string).is_some_and(|c| self.class_is(&c, "Landroid/view/View;")) { return None; }
            let getter = match rest { (true, "Offset") => "getScrollY", (false, "Offset") => "getScrollX", (true, "Range" | "Extent") => "getHeight", (false, "Range" | "Extent") => "getWidth", _ => return None };
            return Some(self.call_instance(recv, getter, "()I", &[recv]));
        }
        if !matches!(name, "setAlpha" | "getAlpha" | "setColor" | "getColor" | "invalidate") { return None; }
        let class = self.object_class(recv).unwrap_or("").to_string();
        if class == C {
            let get = |vm: &Self, k: &str| vm.obj_field(recv, C, k, "I");
            // El color base solo se guarda aparte cuando hay un alfa propio.
            let base = if get(self, "a2:hasAlpha") != 0 { get(self, "a2:baseColor") } else { get(self, "mColor") };
            return match name {
                "setAlpha" => {
                    let alpha = a(1) & 0xff;
                    let used = ((base >> 24) * (alpha + (alpha >> 7))) >> 8;
                    for (k, v) in [("a2:hasAlpha", 1), ("a2:baseColor", base), ("mColor", used << 24 | (base & 0x00ff_ffff))] {
                        self.set_obj_field(recv, C, k, "I", v);
                    }
                    Some(Ok(Outcome::ReturnVoid))
                }
                "getAlpha" => int((get(self, "mColor") >> 24) as i32),
                "setColor" => {
                    for (k, v) in [("a2:hasAlpha", 0), ("mColor", a(1))] { self.set_obj_field(recv, C, k, "I", v); }
                    Some(Ok(Outcome::ReturnVoid))
                }
                _ => None,
            };
        }
        if name == "invalidate" && self.class_is(&class, "Landroid/view/View;") {
            // El fondo pudo cambiar de alfa sin pasar por setBackground.
            let bg = self.obj_field(recv, &class, "mBackground", "Landroid/graphics/drawable/Drawable;");
            if bg != 0 && self.object_class(bg) == Some(C) && self.obj_field(bg, C, "a2:hasAlpha", "I") != 0 {
                let img = self.drawable_image_of(bg);
                if let Some(n) = self.find_view_node_mut(recv) {
                    n.background = None;
                    n.background_image = img;
                }
                self.force_render = true;
            }
        }
        None
    }

    /// Drawable.getOutline de un drawable de Java: rectángulo y radio.
    pub(crate) fn drawable_outline(&mut self, d: u32) -> Option<([i32; 4], f32)> {
        const O: &str = "Landroid/graphics/Outline;";
        let mut d = d;
        // LayerDrawable: el contorno de su primera capa con forma propia.
        if self.object_class(d) == Some("Landroid/graphics/drawable/LayerDrawable;") {
            let arr = self.obj_field(d, "Landroid/graphics/drawable/LayerDrawable;", "a2:layers", "[Landroid/graphics/drawable/Drawable;");
            d = self.array_get_at(arr, 0).ok()? as u32;
        }
        let class = self.object_class(d)?.to_string();
        let java = self.find_method_declaring(&class, "getOutline", "(Landroid/graphics/Outline;)V")
            .is_some_and(|(_, m)| matches!(m.kind, crate::object::MethodKind::Code { .. }));
        if !java { return None; }
        let o = self.alloc_object(O).ok()?;
        self.call_instance(d, "getOutline", "(Landroid/graphics/Outline;)V", &[d, o]).ok()?;
        let g = |i: usize| self.obj_field(o, O, &format!("a2:shape{i}"), "I");
        let r = [g(0) as i32, g(1) as i32, g(2) as i32, g(3) as i32];
        (r[2] > r[0] && r[3] > r[1]).then(|| (r, f32::from_bits(g(4))))
    }

    /// android.view.Gravity (AOSP): cada eje se coloca o se estira según sus bits.
    pub(crate) fn gravity_call(&mut self, args: &[u32], sig: &str, name: &str) -> Reply {
        const R: &str = "Landroid/graphics/Rect;";
        let a = |i: usize| args.get(i).copied().unwrap_or(0) as i32;
        let absolute = |g: i32, rtl: bool| {
            if g & 0x0080_0000 == 0 { return g; }
            let h = match g & 0x0080_0007 {
                0x0080_0003 => if rtl { 5 } else { 3 },
                0x0080_0005 => if rtl { 3 } else { 5 },
                other => other & 7,
            };
            (g & !0x0080_0007) | h
        };
        match name {
            "getAbsoluteGravity" => int(absolute(a(0), a(1) == 1)),
            "isVertical" => int((a(0) > 0 && a(0) & 0x70 != 0) as i32),
            "isHorizontal" => int((a(0) > 0 && a(0) & 0x0080_0007 != 0) as i32),
            "apply" => {
                // (gravity, w, h, container[, xAdj, yAdj], out[, layoutDirection])
                let adj = sig.starts_with("(IIILandroid/graphics/Rect;II");
                let (box_h, out, dir) = if adj { (a(3), a(6), a(7)) } else { (a(3), a(4), a(5)) };
                let (dx, dy) = if adj { (a(4), a(5)) } else { (0, 0) };
                let g = absolute(a(0), dir == 1);
                let get = |k: &str| self.obj_field(box_h as u32, R, k, "I") as i32;
                let axis = |bits: i32, size: i32, lo: i32, hi: i32, d: i32| -> (i32, i32) {
                    let (mut s, mut e) = match bits & 6 {
                        0 => { let s = lo + (hi - lo - size) / 2 + d; (s, s + size) }
                        2 => (lo + d, lo + d + size),
                        4 => (hi - d - size, hi - d),
                        _ => (lo + d, hi + d),
                    };
                    if bits & 8 != 0 { s = s.max(lo); e = e.min(hi); }
                    (s, e)
                };
                let (l, r) = axis(g & 0xf, a(1), get("left"), get("right"), dx);
                let (t, b) = axis((g >> 4) & 0xf, a(2), get("top"), get("bottom"), dy);
                for (k, v) in [("left", l), ("top", t), ("right", r), ("bottom", b)] {
                    self.set_obj_field(out as u32, R, k, "I", v as u32);
                }
                void()
            }
            _ => None,
        }
    }

    /// Lectores numéricos de TypedArray cuando el atributo es una referencia
    /// (@dimen, @integer, @bool): se sigue hasta el valor.
    fn typed_number(&mut self, recv: u32, args: &[u32], name: &str) -> Reply {
        const C: &str = "Landroid/content/res/TypedArray;";
        if !matches!(name, "getDimension" | "getDimensionPixelSize" | "getDimensionPixelOffset" | "getLayoutDimension"
            | "getFloat" | "getInt" | "getInteger" | "getBoolean") { return None; }
        let index = args.get(1).copied().unwrap_or(0);
        let own = self.obj_field(recv, C, &format!("typedarray:type:{index}"), "I");
        if own != 0x01 {
            // «getInteger» también es de Resources: aquí el argumento es un índice.
            if !matches!(name, "getInt" | "getInteger") { return None; }
            let v = self.obj_field(recv, C, &format!("typedarray:value:{index}"), "I");
            return int(if matches!(own, 0x10..=0x1f) { v } else { args.last().copied().unwrap_or(0) } as i32);
        }
        let id = self.obj_field(recv, C, &format!("typedarray:value:{index}"), "I");
        let (ty, data) = self.own_resources()?.typed_value(id)?;
        let px = crate::android::complex_to_dimension(data, crate::gui::density());
        let size = |v: f32| if v == 0.0 { 0 } else if v.abs() < 1.0 { v.signum() as i32 } else { v.round() as i32 };
        int(match (ty, name) {
            (0x05, "getDimension" | "getFloat") => px.to_bits() as i32,
            (0x05, "getDimensionPixelOffset") => px as i32,
            (0x05, _) => size(px),
            (0x10 | 0x11, "getFloat") => (data as i32 as f32).to_bits() as i32,
            (0x12, "getBoolean") => (data != 0) as i32,
            (0x04 | 0x10..=0x1f, _) => data as i32,
            _ => args.last().copied().unwrap_or(0) as i32,
        })
    }

    /// View.generateViewId: por debajo del rango de aapt (0x00FFFFFF).
    fn obj_field_static_counter(&mut self) -> i32 {
        static NEXT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(1);
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) & 0x00ff_ffff
    }

    /// Path.op para formas anidadas o disjuntas, que es como se construyen
    /// bordes y recortes: la diferencia deja hueco el segundo contorno.
    fn path_op(&mut self, args: &[u32], sig: &str) -> Reply {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let (p, q, op) = if sig.starts_with("(Landroid/graphics/Path;Landroid/graphics/Path;") { (a(1), a(2), a(3)) } else { (a(0), a(1), a(2)) };
        let op = self.obj_field(op, "Ljava/lang/Enum;", "ordinal", "I");
        let mut left = self.paths.get(&p).cloned().unwrap_or_default();
        let mut right = self.paths.get(&q).cloned().unwrap_or_default();
        if op == 4 { std::mem::swap(&mut left, &mut right); }
        let bounds = |p: &PathData| p.flatten().iter().flat_map(|s| s.0.iter().copied()).fold(
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, (x, y)| (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y)));
        let result = match op {
            0 | 3 | 4 => {
                left.cmds.extend(right.cmds);
                left.fill_type = crate::gui::FillType::EvenOdd;
                left
            }
            2 => { left.cmds.extend(right.cmds); left }
            _ => {
                // Intersección: el contorno contenido en el otro.
                let (l, r) = (bounds(&left), bounds(&right));
                if (r.2 - r.0) * (r.3 - r.1) < (l.2 - l.0) * (l.3 - l.1) { right } else { left }
            }
        };
        self.paths.insert(a(0), result);
        int(1)
    }

    /// Primera clase del framework en la jerarquía de una vista.
    pub(crate) fn framework_view_class(&self, class: &str) -> String {
        let mut cur = class.to_string();
        for _ in 0..24 {
            if crate::spaces::system_class(&cur) { break; }
            let Some(sup) = self.classes.get(&cur).and_then(|c| c.superclass.clone()) else { break };
            cur = sup;
        }
        cur
    }

    /// TextView.setTextAppearance: solo cambia lo que el estilo define.
    fn apply_text_appearance(&mut self, recv: u32, style: u32) {
        let Some(p) = self.own_resources() else { return };
        let value = |id: u32| -> Option<(u8, u32, u32)> {
            if !p.style_has(style, id) { return None; }
            let (ty, data, _) = p.style_value(style, id)?;
            if ty != 0x01 { return Some((ty, data, 0)); }
            Some(p.typed_value(data).map_or((ty, data, data), |(t, d)| (t, d, data)))
        };
        let density = crate::gui::density();
        let size = value(0x0101_0095).filter(|v| v.0 == 0x05).map(|v| crate::android::complex_to_dimension(v.1, density) / density);
        let bold = value(0x0101_0097).map(|v| v.1 & 1 != 0);
        let caps = value(0x0101_038c).map(|v| v.1 != 0);
        let family = p.style_value(style, 0x0101_03ac).and_then(|v| v.2).map(|f| crate::gui::font_family(&f));
        let states = value(0x0101_0098).map(|v| if (0x1c..=0x1f).contains(&v.0) { vec![(Vec::new(), v.1)] } else { p.color_state_list(v.2) });
        let Some(node) = self.ensure_view_node(recv) else { return };
        if let Some(v) = size { node.text_size_sp = v; }
        if let Some(v) = bold { node.bold = v; }
        if let Some(v) = family { node.family = v; }
        if let Some(v) = caps { node.all_caps = v; }
        if let Some(states) = states.filter(|s| !s.is_empty()) {
            if let Ok(list) = self.make_color_state_list(&states) {
                let _ = self.call_instance(recv, "setTextColor", "(Landroid/content/res/ColorStateList;)V", &[recv, list]);
            }
        }
        self.force_render = true;
    }

    /// Estilo por defecto (defStyleAttr / defStyleRes de la app) de una
    /// subclase: lo que haría el constructor de View y TextView. Los atributos
    /// escritos en el XML tienen prioridad.
    pub(crate) fn apply_default_style(&mut self, recv: u32, class: &str, attr: u32, res: u32) {
        if crate::spaces::system_class(&class) { return; }
        let base = self.framework_view_class(class);
        let style = {
            let Some(p) = self.own_resources() else { return };
            let from_attr = if attr != 0 { p.style_value(0, attr).filter(|v| v.0 == 0x01).map(|v| v.1).filter(|s| s >> 24 == 0x7f) } else { None };
            from_attr.or((res >> 24 == 0x7f).then_some(res))
        };
        let Some(node) = self.ensure_view_node(recv) else { return };
        if node.widget.is_none() {
            let pad = (node.padding, node.min_width, node.min_height, node.gravity);
            crate::material::init_node_as(node, &base);
            if !node.raw_attrs.is_empty() && pad.0 != [0; 4] { node.padding = pad.0; }
        }
        let Some(style) = style else { return };
        let explicit: Vec<u32> = node.raw_attrs.iter().map(|r| r.0).collect();
        let Some(p) = self.own_resources() else { return };
        // Valor final: sigue la referencia a recurso.
        let value = |style: u32, id: u32| -> Option<(u8, u32, u32)> {
            let (mut ty, mut data, _) = p.style_value(style, id)?;
            let mut res = 0;
            if ty == 0x01 {
                res = data;
                if let Some((t, d)) = p.typed_value(res) { (ty, data) = (t, d); }
            }
            Some((ty, data, res))
        };
        let density = crate::gui::density();
        let get = |id: u32| if explicit.contains(&id) { None } else { value(style, id) };
        let dim = |id: u32| get(id).filter(|v| v.0 == 0x05).map(|v| crate::android::complex_to_dimension(v.1, density).round() as i32);
        let color = |v: (u8, u32, u32)| match v.0 {
            0x1c..=0x1f => Some(v.1),
            _ if v.2 != 0 => {
                let states = p.color_state_list(v.2);
                states.iter().find(|s| s.0.iter().all(|(n, on)| if n.contains("enabled") { *on } else { !*on })).or(states.last()).map(|s| s.1)
            }
            _ => None,
        };
        let look = value(style, 0x0101_0034).map(|v| if v.2 != 0 { v.2 } else { v.1 });
        let text_value = |id: u32| get(id).or_else(|| look.and_then(|s| value(s, id)));
        let all = dim(0x0101_00d5);
        let pads = [
            dim(0x0101_00d6).or(dim(0x0101_03b3)).or(all), dim(0x0101_00d7).or(all),
            dim(0x0101_00d8).or(dim(0x0101_03b4)).or(all), dim(0x0101_00d9).or(all),
        ];
        let (min_w, min_h) = (dim(0x0101_013f), dim(0x0101_0140));
        let gravity = get(0x0101_00af).map(|v| v.1 as i32);
        let caps = text_value(0x0101_038c).map(|v| v.1 != 0);
        let size = text_value(0x0101_0095).filter(|v| v.0 == 0x05).map(|v| crate::android::complex_to_dimension(v.1, density) / density);
        let ink = text_value(0x0101_0098).and_then(color);
        let bold = text_value(0x0101_0097).map(|v| v.1 & 1 != 0);
        let has_bg = p.style_has(style, 0x0101_00d4);
        let fill = get(0x0101_00d4).and_then(color);
        let is_button = base == "Landroid/widget/Button;";
        // Widget.Material.Button.Colored y .Borderless.Colored: el aspecto lo pone la
        // plataforma con el color de acento de la app.
        let platform = if is_button && !has_bg { p.style_platform(style) } else { 0 };
        let accent = p.style_value(0, 0x0101_0435).and_then(|(t, d, _)| color((t, d, if t == 1 { d } else { 0 })))
            .or_else(|| p.style_value(0, 0x0101_0435).and_then(|v| p.typed_value(v.1)).filter(|v| (0x1c..=0x1f).contains(&v.0)).map(|v| v.1));
        let (tint, ink) = match platform {
            0x0103_02d3 => (accent, ink.or(Some(0xffff_ffff))),
            0x0103_025a => (None, ink.or(accent)),
            _ => (None, ink),
        };
        // android:src del estilo (botón de más opciones, flecha de volver).
        let src = get(0x0101_0119).map(|v| v.2).filter(|r| *r != 0 && base.starts_with("Landroid/widget/Image"));
        let Some(node) = self.find_view_node_mut(recv) else { return };
        for (i, v) in pads.into_iter().enumerate() { if let Some(v) = v { node.padding[i] = v; } }
        if let Some(v) = min_w { node.min_width = v; }
        if let Some(v) = min_h { node.min_height = v; }
        if let Some(v) = gravity { node.gravity = v; }
        node.all_caps = caps.unwrap_or(false);
        if let Some(v) = size { node.text_size_sp = v; }
        if let Some(v) = ink { if node.text_color.is_none() { node.text_color = Some(v); } }
        if let Some(v) = bold { node.bold = v; }
        if let Some(w) = node.widget.as_mut() {
            w.own_background |= has_bg || is_button && tint.is_none() && !matches!(platform, 0x0103_0258 | 0x0103_025c..=0x0103_025e);
            if tint.is_some() { w.tint = tint; }
        }
        // android:background del estilo: solo color; lo demás lo pone la app.
        let plain = node.widget.is_none();
        if let Some(r) = src { let _ = self.call_instance(recv, "setImageResource", "(I)V", &[recv, r]); }
        // El fondo del propio elemento gana al del estilo por defecto.
        let own = { let c = self.object_class(recv).unwrap_or("").to_string(); self.obj_field(recv, &c, "mBackground", "Landroid/graphics/drawable/Drawable;") != 0 };
        if let (Some(c), true, false) = (fill, plain, own) {
            const D: &str = "Landroid/graphics/drawable/ColorDrawable;";
            if let Ok(d) = self.alloc_object(D) {
                let _ = self.call_instance(d, "<init>", "(I)V", &[d, c]);
                let _ = self.call_instance(recv, "setBackgroundDrawable", "(Landroid/graphics/drawable/Drawable;)V", &[recv, d]);
            }
        }
    }

    /// LayerDrawable de Java: cada capa se dibuja con su propio draw(Canvas).
    pub(crate) fn rasterize_layers(&mut self, d: u32, w: i32, h: i32, inset: [i32; 4]) -> crate::gui::GuiImage {
        const C: &str = "Landroid/graphics/drawable/LayerDrawable;";
        let mut out = crate::gui::GuiImage::new(w as usize, h as usize, 0);
        let mut todo = vec![(d, inset)];
        let mut budget = 32;
        while let Some((d, ins)) = todo.pop() {
            budget -= 1;
            if budget == 0 { break; }
            let class = self.object_class(d).unwrap_or("").to_string();
            let kind = self.framework_drawable_class(d);
            if class == kind && matches!(kind.as_str(), "Landroid/graphics/drawable/LayerDrawable;" | "Landroid/graphics/drawable/InsetDrawable;") {
                let arr = self.obj_field(d, C, "a2:layers", "[Landroid/graphics/drawable/Drawable;");
                for i in (0..self.array_len(arr).unwrap_or(0)).rev() {
                    let layer = self.array_get_at(arr, i).unwrap_or(0) as u32;
                    if layer == 0 { continue; }
                    let mut sub = ins;
                    for (e, v) in sub.iter_mut().enumerate() { *v += self.obj_field(d, C, &format!("a2:inset{i}_{e}"), "I") as i32; }
                    todo.push((layer, sub));
                }
                continue;
            }
            if class == kind && kind == "Landroid/graphics/drawable/RippleDrawable;" {
                let c = self.obj_field(d, &kind, "a2:content", "Landroid/graphics/drawable/Drawable;");
                if c != 0 { todo.push((c, ins)); }
                continue;
            }
            let (l, t) = (ins[0].max(0), ins[1].max(0));
            let (r, b) = ((w - ins[2].max(0)).max(l + 1), (h - ins[3].max(0)).max(t + 1));
            let _ = self.call_instance(d, "setBounds", "(IIII)V", &[d, l as u32, t as u32, r as u32, b as u32]);
            let Some(img) = self.draw_custom_canvas(d, &class, "draw", w as usize, h as usize) else { continue };
            for (dst, src) in out.pixels.iter_mut().zip(&img.pixels) {
                let sa = src >> 24;
                if sa == 0 { continue; }
                let da = *dst >> 24;
                let oa = sa + da * (255 - sa) / 255;
                let ch = |s: u32| ((((src >> s) & 0xff) * sa + ((*dst >> s) & 0xff) * da * (255 - sa) / 255) / oa.max(1)).min(255) << s;
                *dst = oa << 24 | ch(16) | ch(8) | ch(0);
            }
        }
        out
    }

    /// Theme.resolveAttribute: valor del tema; con resolveRefs sigue la
    /// referencia hasta el recurso final (un estilo se queda en referencia).
    fn resolve_theme_attribute(&mut self, attr: u32, tv: u32, follow: bool) -> Reply {
        let p = self.own_resources()?;
        let Some((mut ty, mut data, mut text)) = p.style_value(0, attr) else { return int(0) };
        let mut id = 0;
        if ty == 0x01 {
            id = data;
            if follow {
                if let Some((t, d)) = p.typed_value(id) { (ty, data) = (t, d); }
                if ty == 0x03 { text = self.resolve_string_id(id); }
            }
        }
        if tv == 0 { return int(1); }
        let c = "Landroid/util/TypedValue;";
        for (k, v) in [("type", ty as u32), ("data", data), ("resourceId", id), ("assetCookie", 1)] {
            self.set_obj_field(tv, c, k, "I", v);
        }
        let s = match text { Some(t) if ty == 0x03 => self.alloc_string(&t), _ => 0 };
        self.set_obj_field(tv, c, "string", "Ljava/lang/CharSequence;", s);
        int(1)
    }

    /// Texto del Spinner y onItemSelected tras un cambio (AOSP lo hace en layout).
    pub(crate) fn sync_spinner(&mut self, h: u32, class: &str) {
        if self.obj_field(h, class, "a2:selectionDirty", "I") == 0 { return; }
        self.set_obj_field(h, class, "a2:selectionDirty", "I", 0);
        let adapter = self.obj_field(h, class, "a2:adapter", OBJ);
        let at = self.obj_field(h, class, "a2:selected", "I");
        if adapter == 0 { return; }
        let item = match self.call_instance(adapter, "getItem", "(I)Ljava/lang/Object;", &[adapter, at]) {
            Ok(Outcome::ReturnObject(i)) if i != 0 => i,
            _ => return,
        };
        // Una app con su propio getView decide qué se lee, no el toString().
        const VIEW: &str = "(ILandroid/view/View;Landroid/view/ViewGroup;)Landroid/view/View;";
        let own = self.object_class(adapter).map(str::to_string).is_some_and(|c|
            self.find_method_declaring(&c, "getView", VIEW).is_some_and(|(_, m)| matches!(m.kind, crate::object::MethodKind::Code { .. })));
        let shown = if own {
            match self.call_instance(adapter, "getView", VIEW, &[adapter, at, 0, h]) {
                Ok(Outcome::ReturnObject(v)) if v != 0 => self.find_view_node_mut(v).and_then(|n| first_text(n)),
                _ => None,
            }
        } else { None };
        let text = match shown.or_else(|| self.string_value(item).map(str::to_string)) {
            Some(s) => s,
            None => match self.call_instance(item, "toString", "()Ljava/lang/String;", &[item]) {
                Ok(Outcome::ReturnObject(s)) => self.string_value(s).unwrap_or("").to_string(),
                _ => String::new(),
            },
        };
        if let Some(n) = self.find_view_node_mut(h) { n.text = text; }
        let l = self.obj_field(h, class, "a2:itemListener", OBJ);
        if l != 0 {
            let _ = self.call_instance(l, "onItemSelected", "(Landroid/widget/AdapterView;Landroid/view/View;IJ)V", &[l, h, 0, at, at, 0]);
        }
    }

    /// LayoutParams creados en Java → atributos del nodo de layout.
    fn params_to_node(&mut self, view: u32, params: u32) {
        let Some(class) = self.object_class(params).map(str::to_string) else { return };
        let get = |vm: &Self, k: &str| vm.obj_field(params, &class, k, "I") as i32;
        let margin = [get(self, "leftMargin"), get(self, "topMargin"), get(self, "rightMargin"), get(self, "bottomMargin")];
        let mut rules: Vec<(String, i32)> = (0..RULES.len())
            .filter_map(|i| match get(self, &format!("a2:rule{i}")) { 0 => None, -1 => Some((RULES[i].into(), 1)), v => Some((RULES[i].into(), v)) })
            .collect();
        const SPEC: &str = "Landroid/widget/GridLayout$Spec;";
        for (field, axis) in [("columnSpec", "column"), ("rowSpec", "row")] {
            let s = self.obj_field(params, &class, field, SPEC);
            if s == 0 { continue; }
            let (start, size) = (self.obj_field(s, SPEC, "a2:start", "I") as i32, self.obj_field(s, SPEC, "a2:size", "I") as i32);
            if start >= 0 { rules.push((format!("layout_{axis}"), start)); }
            if size > 1 { rules.push((format!("layout_{axis}Span"), size)); }
            if f32::from_bits(self.obj_field(s, SPEC, "a2:weight", "F")) > 0.0 { rules.push((format!("layout_{axis}Weight"), 1)); }
        }
        let (w, h) = (get(self, "width"), get(self, "height"));
        let grid = class.starts_with("Landroid/widget/GridLayout$");
        let linear = self.class_is(&class, "Landroid/widget/LinearLayout$LayoutParams;")
            .then(|| f32::from_bits(self.obj_field(params, &class, "weight", "F")));
        let Some(node) = self.ensure_view_node(view) else { return };
        if margin != [0; 4] { node.margin = margin; }
        if !rules.is_empty() {
            node.relative_rules.retain(|r| !r.0.starts_with("layout_"));
            node.relative_rules.extend(rules);
        }
        if !grid { node.layout_width = w; node.layout_height = h; }
        if let Some(weight) = linear { node.weight = weight; }
    }

    /// Recorte redondeado del RenderNode (setClipToOutline).
    pub(crate) fn render_node_clip(&self, node: u32) -> Option<PathData> {
        const RN: &str = "Landroid/graphics/RenderNode;";
        if self.obj_field(node, RN, "a2:clipOutline", "I") == 0 { return None; }
        let g = |i: usize| self.obj_field(node, RN, &format!("a2:shape{i}"), "I");
        let r = (g(0) as i32 as f32, g(1) as i32 as f32, g(2) as i32 as f32, g(3) as i32 as f32);
        if r.2 <= r.0 || r.3 <= r.1 { return None; }
        let rad = f32::from_bits(g(4)).min((r.2 - r.0) / 2.0).min((r.3 - r.1) / 2.0);
        let mut path = PathData::new();
        if rad > 0.0 { path.add_round_rect(r, rad, rad, false); } else { path.add_rect(r.0, r.1, r.2, r.3, false); }
        Some(path)
    }

    fn break_iterator(&mut self, recv: u32, args: &[u32], sig: &str, name: &str) -> Reply {
        const C: &str = "Ljava/text/BreakIterator;";
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let mode = match name {
            "getCharacterInstance" => 0, "getWordInstance" => 1, "getLineInstance" => 2, "getSentenceInstance" => 3,
            _ => u32::MAX,
        };
        if mode != u32::MAX {
            return Some(self.alloc_object(C).map(|h| {
                self.set_obj_field(h, C, "a2:mode", "I", mode);
                Outcome::ReturnObject(h)
            }));
        }
        if recv == 0 { return None; }
        let class = self.object_class(recv)?.to_string();
        if class != C { return None; }
        if name == "setText" {
            let (text, base) = if sig.contains("Ljava/lang/String;") {
                (a(1), 0)
            } else {
                // CharacterIterator: se recorre con first()/next() hasta DONE.
                let it = a(1);
                let call = |vm: &mut Self, m: &str, s: &str| match vm.call_instance(it, m, s, &[it]) {
                    Ok(Outcome::ReturnInt(v)) => v, _ => 0,
                };
                let (from, to) = (call(self, "getBeginIndex", "()I"), call(self, "getEndIndex", "()I"));
                let mut units = Vec::new();
                let mut c = call(self, "first", "()C");
                for _ in from..to { units.push(c as u16); c = call(self, "next", "()C"); }
                (self.alloc_string(&String::from_utf16_lossy(&units)), from as u32)
            };
            self.set_obj_field(recv, C, "a2:text", "Ljava/lang/String;", text);
            self.set_obj_field(recv, C, "a2:base", "I", base);
            self.set_obj_field(recv, C, "a2:pos", "I", base);
            return void();
        }
        let text = self.obj_field(recv, C, "a2:text", "Ljava/lang/String;");
        let units: Vec<u16> = self.string_value(text).unwrap_or("").encode_utf16().collect();
        let base = self.obj_field(recv, C, "a2:base", "I") as i32;
        let pos = self.obj_field(recv, C, "a2:pos", "I") as i32;
        let cuts: Vec<i32> = boundaries(&units, self.obj_field(recv, C, "a2:mode", "I")).iter().map(|c| *c as i32 + base).collect();
        let at = a(1) as i32;
        let after = |p: i32| cuts.iter().copied().find(|c| *c > p);
        let before = |p: i32| cuts.iter().rev().copied().find(|c| *c < p);
        let found = match name {
            "first" => cuts.first().copied(),
            "last" => cuts.last().copied(),
            "current" => return int(pos),
            "next" if sig == "()I" => after(pos),
            "next" => {
                let mut p = Some(pos);
                for _ in 0..at.unsigned_abs() { p = p.and_then(|v| if at > 0 { after(v) } else { before(v) }); }
                p
            }
            "previous" => before(pos),
            "following" => after(at),
            "preceding" => before(at),
            "isBoundary" => return int(cuts.contains(&at) as i32),
            _ => return None,
        };
        if let Some(p) = found { self.set_obj_field(recv, C, "a2:pos", "I", p as u32); }
        int(found.unwrap_or(-1))
    }
}

/// Fila de android.R.layout.simple_list_item_* con el estilo Material.
pub(crate) fn style_list_row(node: &mut ViewNode, resource: u32) {
    if !crate::gui::modern() { return; }
    node.text_size_sp = 16.0;
    node.padding = [dp(16.0), dp(4.0), dp(16.0), dp(4.0)];
    node.min_height = dp(48.0);
    node.gravity = 0x13;
    crate::material::choice_row(node, resource);
}

/// android.R.attr de cada estado que usan los selectores.
pub(crate) fn state_attr(name: &str) -> Option<i32> {
    Some(match name {
        "state_focused" => 0x0101_009c,
        "state_window_focused" => 0x0101_009d,
        "state_enabled" => 0x0101_009e,
        "state_checkable" => 0x0101_009f,
        "state_checked" => 0x0101_00a0,
        "state_selected" => 0x0101_00a1,
        "state_active" => 0x0101_00a2,
        "state_single" => 0x0101_00a3,
        "state_first" => 0x0101_00a4,
        "state_middle" => 0x0101_00a5,
        "state_last" => 0x0101_00a6,
        "state_pressed" => 0x0101_00a7,
        "state_expanded" => 0x0101_00a8,
        "state_empty" => 0x0101_00a9,
        "state_activated" => 0x0101_02fe,
        "state_hovered" => 0x0101_0367,
        _ => return None,
    })
}
