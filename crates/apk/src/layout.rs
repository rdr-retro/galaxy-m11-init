//! Layout inflation: binary layout XML (AXML) from the APK ->
//! generic `asteroid_vm::gui::ViewNode` tree, resolving strings,
//! colors, dimensions and PNG drawables through resources.arsc.
//! Unknown elements/attributes become warnings on the node, never
//! silently faked; android: framework resources that are not in the
//! APK are reported unresolved.

use crate::png::decode_png;
use crate::res::{self, Attribute, Element, StringPool, TypedValue};
use crate::{zip_extract, Apk, ZipEntry};
use asteroid_vm::gui::{framework_string, GuiImage, ResourceProvider, TextShadow, ViewNode, XmlEvent};

mod modern_icon;
mod platform_icon;

/// Host resources handed to the VM (owns a copy of the APK bytes).
pub struct ApkResources {
    data: asteroid_dex::DexBytes,
    entries: std::sync::Arc<Vec<ZipEntry>>,
    arsc_bytes: Option<asteroid_dex::DexBytes>,
    manifest: crate::Manifest,
    /// Display density for dp/sp -> px during inflation and
    /// drawable density scaling. 1.0 mdpi default; VM sets it
    /// (M11: 2.0) before apps boot.
    density: f32,
    /// Only launcher icons opt into display-specific source selection.
    preferred_dpi: u16,
    /// Parsed style bags (parent, items) by resource id: theme lookups
    /// walk 10+ parents per attribute and must not rescan the arsc.
    bag_cache: std::sync::Mutex<std::collections::HashMap<(u32, bool, (u16, u16)), Option<BagEntry>>>,
    /// Valores ya resueltos: cada consulta recorría la tabla entera.
    value_cache: std::sync::Mutex<std::collections::HashMap<(u32, u16, u16, u16, bool), Option<TypedValue>>>,
    /// Theme of the context resolving attributes right now: the base
    /// theme then the styles applied with Theme.applyStyle (later wins),
    /// as a Resources.Theme holds them. Empty: the manifest theme.
    theme_chain: std::sync::Mutex<Vec<u32>>,
    /// Android 17 profile app: resources are selected with AOSP's
    /// configuration rules (see res::ResConfig).
    modern: bool,
    /// Bloqueo y launcher propios: tema del equipo e idioma del sistema.
    lock_app: bool,
}

type BagEntry = std::sync::Arc<(u32, Vec<(u32, res::TypedValue)>)>;

impl ApkResources {
    pub fn from_apk(apk: &Apk) -> ApkResources {
        ApkResources {
            data: apk.data.clone(),
            entries: apk.entries.clone(),
            arsc_bytes: apk.arsc_bytes.clone(),
            manifest: apk.manifest.clone(),
            density: 1.0,
            preferred_dpi: 160,
            bag_cache: Default::default(),
            value_cache: Default::default(),
            theme_chain: Default::default(),
            lock_app: asteroid_vm::follows_system_theme(&apk.manifest.package),
            modern: asteroid_vm::ApiProfile::for_app(apk.manifest.min_sdk, apk.manifest.target_sdk)
                == asteroid_vm::ApiProfile::Android17,
        }
    }

    /// Configuration plain values resolve against.
    fn value_cfg(&self) -> res::ResConfig {
        if self.modern {
            res::ResConfig {
                modern: true,
                dpi: (self.density * 160.0).round() as u16,
                sdk: asteroid_vm::ApiProfile::Android17.sdk_int() as u16,
                night: asteroid_vm::gui::lock_dark(),
                spanish: self.lock_app,
            }
        } else {
            res::ResConfig::legacy(self.preferred_dpi)
        }
    }

    pub(crate) fn launcher_icon(mut self, res_id: u32, density: f32) -> Option<GuiImage> {
        self.set_density(density);
        self.preferred_dpi = (self.density * 160.0).round() as u16;
        self.drawable_image(res_id)
    }

    /// Is the launcher icon in a format old launchers cannot read
    /// (WebP, `<vector>`, `<adaptive-icon>`)? Those get converted to a
    /// classic bitmap and cached at install time.
    pub(crate) fn launcher_icon_is_modern(mut self, res_id: u32, density: f32) -> bool {
        self.set_density(density);
        self.preferred_dpi = (self.density * 160.0).round() as u16;
        let Some(path) = self.resolve_value(res_id).and_then(|v| v.string) else { return false };
        if path.ends_with(".webp") {
            return true;
        }
        path.ends_with(".xml")
            && self.entry_bytes(&path)
                .and_then(|b| res::parse_axml(&b).ok())
                .is_some_and(|(root, _)| matches!(root.name.as_str(), "vector" | "adaptive-icon"))
    }

    /// dp -> px at this provider's density.
    fn dp(&self, v: f32) -> i32 {
        (v * self.density).round() as i32
    }

    fn entry_bytes(&self, name: &str) -> Option<Vec<u8>> {
        let entry = self.entries.iter().find(|e| e.name == name)?;
        zip_extract((*self.data).as_ref(), entry).ok()
    }

    /// Decoded drawable image for a resource id, if it is an image.
    pub fn drawable_image(&self, res_id: u32) -> Option<GuiImage> {
        match self.drawable(res_id) {
            Ok(Drawable::States(states)) => states.iter().find(|(st,_,_)| st.is_empty())
                .or_else(|| states.first()).and_then(|(_,c,img)| img.clone().or_else(|| c.map(|col| GuiImage::new(self.dp(48.0) as usize, self.dp(48.0) as usize, col)))),
            Ok(Drawable::Image(img)) => Some(img),
            Ok(Drawable::Color(color)) => {
                let mut img = GuiImage::new(self.dp(48.0) as usize, self.dp(48.0) as usize, color);
                img.nine_patch = false;
                Some(img)
            }
            Err(_) => None,
        }
    }

    fn attr_color(&self, el: &Element, name: &str) -> Option<u32> {
        el.attr(name).and_then(|a| {
            a.as_color()
                .or_else(|| a.as_reference().and_then(|r| self.resolve_value(r)).and_then(|v| typed_color(&v)))
                .or_else(|| a.as_attribute().filter(|_| self.modern).and_then(|t| self.theme_color(t).or_else(|| platform_theme_color(t))))
        })
    }

    /// Dimension in px (inline or @dimen reference).
    fn attr_dim(&self, el: &Element, name: &str) -> Option<f32> {
        let a = el.attr(name)?;
        if let Some(v) = a.as_dimension_px_density(self.density) {
            return Some(v);
        }
        if let Some(r) = a.as_reference() {
            let v = self.resolve_value(r)?;
            if v.data_type == 0x05 {
                return Some(res::complex_dimension_px(v.data, self.density));
            }
        }
        if let Some(t) = a.as_attribute().filter(|_| self.modern) {
            let v = self.theme_attribute(t).and_then(|v| if v.data_type == 0x01 { self.resolve_value(v.data) } else { Some(v) });
            return match v {
                Some(v) if v.data_type == 0x05 => Some(res::complex_dimension_px(v.data, self.density)),
                // listPreferredItemPadding{Left,Right,Start,End} de Material.
                None if matches!(t, 0x0101_03a3 | 0x0101_03a4 | 0x0101_03bd | 0x0101_03be) => Some(16.0 * self.density),
                _ => None,
            };
        }
        match a.data_type {
            0x10 | 0x11 => Some(a.data as i32 as f32),
            0x04 => Some(f32::from_bits(a.data)),
            _ => None,
        }
    }

    /// Float or fraction attribute: (value, is_fraction).
    fn attr_float(&self, el: &Element, name: &str) -> Option<(f32, bool)> {
        let a = el.attr(name)?;
        match a.data_type {
            0x04 => Some((f32::from_bits(a.data), false)),
            0x06 => Some((res::complex_to_float(a.data & !0xf), true)),
            0x05 => a.as_dimension_px_density(self.density).map(|v| (v, false)),
            0x10 | 0x11 => Some((a.data as i32 as f32, false)),
            _ => None,
        }
    }

    /// `<shape>` -> vector ShapeSpec (drawn at the view's size).
    fn shape_spec(&self, el: &Element) -> asteroid_vm::shape::ShapeSpec {
        use asteroid_vm::shape::*;
        let int_attr = |e: &Element, n: &str| e.attr(n).and_then(|a| a.as_int());
        let kind = match int_attr(el, "shape").unwrap_or(0) {
            1 => ShapeKind::Oval,
            2 => ShapeKind::Line,
            3 => ShapeKind::Ring {
                inner_radius: self.attr_dim(el, "innerRadius"),
                inner_radius_ratio: self.attr_float(el, "innerRadiusRatio").map(|v| v.0).unwrap_or(3.0),
                thickness: self.attr_dim(el, "thickness"),
                thickness_ratio: self.attr_float(el, "thicknessRatio").map(|v| v.0).unwrap_or(9.0),
            },
            _ => ShapeKind::Rect,
        };
        let mut spec = ShapeSpec { kind, ..ShapeSpec::default() };
        for child in &el.children {
            match child.name.as_str() {
                "solid" => spec.solid = self.attr_color(child, "color"),
                "gradient" => {
                    let mut colors = Vec::new();
                    let start = self.attr_color(child, "startColor");
                    let center = self.attr_color(child, "centerColor");
                    let end = self.attr_color(child, "endColor");
                    colors.push(start.unwrap_or(0));
                    if let Some(c) = center {
                        colors.push(c);
                    }
                    colors.push(end.unwrap_or(0));
                    let kind = match int_attr(child, "type").unwrap_or(0) {
                        1 => GradientKind::Radial,
                        2 => GradientKind::Sweep,
                        _ => GradientKind::Linear,
                    };
                    let (radius, radius_fraction) = self.attr_float(child, "gradientRadius").unwrap_or((0.0, false));
                    let frac = |n: &str| self.attr_float(child, n).map(|v| v.0).unwrap_or(0.5);
                    spec.gradient = Some(GradientSpec {
                        kind,
                        colors,
                        angle: self.attr_float(child, "angle").map(|v| v.0 as i32).unwrap_or(0),
                        center_x: frac("centerX"),
                        center_y: frac("centerY"),
                        radius,
                        radius_fraction,
                    });
                }
                "corners" => {
                    let r = self.attr_dim(child, "radius").unwrap_or(0.0);
                    let c = |n: &str| self.attr_dim(child, n).unwrap_or(r);
                    spec.radii = [c("topLeftRadius"), c("topRightRadius"), c("bottomRightRadius"), c("bottomLeftRadius")];
                }
                "stroke" => {
                    spec.stroke = Some(StrokeSpec {
                        width: self.attr_dim(child, "width").unwrap_or(0.0),
                        color: self.attr_color(child, "color").unwrap_or(0),
                        dash_width: self.attr_dim(child, "dashWidth").unwrap_or(0.0),
                        dash_gap: self.attr_dim(child, "dashGap").unwrap_or(0.0),
                    });
                }
                "padding" => {
                    let p = |n: &str| self.attr_dim(child, n).unwrap_or(0.0).round() as i32;
                    spec.padding = Some([p("left"), p("top"), p("right"), p("bottom")]);
                }
                "size" => {
                    let w = self.attr_dim(child, "width").map(|v| v.round() as i32).unwrap_or(0);
                    let h = self.attr_dim(child, "height").map(|v| v.round() as i32).unwrap_or(0);
                    spec.size = Some((w, h));
                }
                _ => {}
            }
        }
        spec
    }

    fn shape_image(&self, el: &Element, _pool: &StringPool) -> Option<GuiImage> {
        Some(self.shape_spec(el).into_image())
    }

    /// Any drawable as one image (selectors: their resting state).
    fn drawable_as_image(&self, d: Drawable) -> Option<GuiImage> {
        match d {
            Drawable::Image(i) => Some(i),
            Drawable::Color(c) => Some(asteroid_vm::shape::ShapeSpec { solid: Some(c), ..Default::default() }.into_image()),
            Drawable::States(st) => {
                let pick = st.iter().position(|(s, _, _)| s.is_empty()).unwrap_or(0);
                st.into_iter().nth(pick).and_then(|(_, c, i)| {
                    i.or_else(|| c.map(|c| asteroid_vm::shape::ShapeSpec { solid: Some(c), ..Default::default() }.into_image()))
                })
            }
        }
    }

    /// Drawable of an `<item>`/wrapper element: `drawable=` reference
    /// or an inline child drawable.
    fn item_drawable(&self, item: &Element, pool: &StringPool, path: &str) -> Option<GuiImage> {
        if let Some(reference) = item.attr("drawable").and_then(|a| a.as_reference()) {
            return self.drawable(reference).ok().and_then(|d| self.drawable_as_image(d));
        }
        item.children
            .iter()
            .find_map(|child| self.drawable_xml(child, pool, path).ok().and_then(|d| self.drawable_as_image(d)))
    }

    /// Capas de un layer-list o ripple: id, márgenes (izquierda, arriba,
    /// derecha, abajo) y dibujo. Una capa con tamaño propio y sin gravedad
    /// se queda arriba al inicio, como en LayerDrawable.
    fn layer_items(&self, root: &Element, pool: &StringPool, path: &str) -> Vec<(u32, [f32; 4], Option<GuiImage>)> {
        let mut out: Vec<(u32, [f32; 4], Option<GuiImage>)> = Vec::new();
        let mut sizes = Vec::new();
        for item in root.children.iter().filter(|i| i.name == "item") {
            let d = |n: &str| self.attr_dim(item, n);
            let ins = [d("start").or(d("left")).unwrap_or(0.0), d("top").unwrap_or(0.0), d("end").or(d("right")).unwrap_or(0.0), d("bottom").unwrap_or(0.0)];
            let img = self.item_drawable(item, pool, path);
            let own = if self.modern { [d("width"), d("height")] } else { [None, None] };
            let gravity = item.attr("gravity").map_or(0, |a| a.data);
            let id = item.attr("id").and_then(|a| a.as_reference()).unwrap_or(0);
            sizes.push((own, gravity, img.as_ref().map_or([0.0; 2], |i| [i.width as f32, i.height as f32])));
            out.push((id, ins, img));
        }
        for axis in 0..2 {
            let total = out.iter().zip(&sizes).map(|((_, ins, _), (own, _, img))| ins[axis] + ins[axis + 2] + own[axis].unwrap_or(img[axis])).fold(0.0, f32::max);
            for ((_, ins, _), (own, gravity, _)) in out.iter_mut().zip(&sizes) {
                let Some(v) = own[axis] else { continue };
                let free = (total - ins[axis] - ins[axis + 2] - v).max(0.0);
                // LayerDrawable: lo que sobra va según la gravedad de la capa.
                let before = match if axis == 0 { gravity & 7 } else { gravity >> 4 & 7 } { 1 => free / 2.0, 5 => free, _ => 0.0 };
                ins[axis] += before;
                ins[axis + 2] += free - before;
            }
        }
        out
    }

    /// Dibujos definidos por una clase de la app: un envoltorio que tiñe otro
    /// dibujo, o la forma de los iconos del sistema (un círculo) en un color.
    fn class_drawable(&self, root: &Element, pool: &StringPool, path: &str) -> Option<Drawable> {
        if root.attr("drawable").is_some() {
            let mut img = self.item_drawable(root, pool, path)?;
            if let (Some(t), None) = (self.attr_color(root, "tint"), &img.shape) {
                for p in &mut img.pixels { *p = ((*p >> 24) * (t >> 24) / 255) << 24 | (t & 0x00ff_ffff); }
            }
            return Some(Drawable::Image(img));
        }
        if !root.name.ends_with("ShapeDrawable") { return None; }
        let (w, h) = (self.attr_dim(root, "width")?, self.attr_dim(root, "height")?);
        Some(Drawable::Image(asteroid_vm::shape::ShapeSpec {
            solid: Some(self.attr_color(root, "color")?), radii: [w.max(h) / 2.0; 4],
            size: Some((w.round() as i32, h.round() as i32)), ..Default::default()
        }.into_image()))
    }

    fn drawable_xml(&self, root: &Element, pool: &StringPool, path: &str) -> Result<Drawable, String> {
        match root.name.as_str() {
            "selector" => {
                let mut states = Vec::new();
                for item in &root.children {
                    let st = state_attrs(item);
                    let mut color = None; let mut image = None;
                    if let Some(reference) = item.attr("drawable").and_then(|a| a.as_reference()) {
                        match self.drawable(reference) {
                            Ok(Drawable::Color(c)) => color = Some(c),
                            Ok(Drawable::Image(img)) => image = Some(img),
                            Ok(Drawable::States(inner)) => {
                                if let Some((_,c,img)) = inner.into_iter().next() { color=c; image=img; }
                            }
                            Err(_) => {}
                        }
                    }
                    if color.is_none() && image.is_none() {
                        // Inline child drawable of any kind (shape,
                        // layer-list, inset, bitmap, nested selector).
                        image = item.children.iter().find_map(|child| {
                            self.drawable_xml(child, pool, path).ok().and_then(|d| self.drawable_as_image(d))
                        });
                        if image.is_none() { color = shape_solid_color(item, pool, self); }
                    }
                    states.push((st, color, image));
                }
                if states.is_empty() { return Err(format!("selector {path} vacío")); }
                Ok(Drawable::States(states))
            }
            "shape" => self.shape_image(root, pool).map(Drawable::Image)
                .or_else(|| shape_solid_color(root, pool, self).map(Drawable::Color))
                .ok_or_else(|| format!("shape {path} sin solid/gradient")),
            "layer-list" => {
                // Layers keep their own kind (bitmap, nine-patch,
                // shape) and are drawn at the view size, inset by
                // their left/top/right/bottom.
                let mut spec = asteroid_vm::shape::ShapeSpec::default();
                spec.layers = self.layer_items(root, pool, path).into_iter().filter_map(|(_, ins, img)| Some((ins, img?))).collect();
                if spec.layers.is_empty() { return Err(format!("layer-list {path} sin capas")); }
                let (w, h) = spec.layers.iter().fold((0usize, 0usize), |(w, h), (ins, img)| {
                    (w.max(img.width + (ins[0] + ins[2]) as usize), h.max(img.height + (ins[1] + ins[3]) as usize))
                });
                spec.size = Some((w as i32, h as i32));
                Ok(Drawable::Image(spec.into_image()))
            }
            // En reposo se ve su contenido; la capa máscara solo recorta la onda.
            "ripple" => {
                const MASK: u32 = 0x0102_002e;
                let layers: Vec<_> = self.layer_items(root, pool, path).into_iter()
                    .filter(|l| l.0 != MASK).filter_map(|(_, ins, img)| Some((ins, img?))).collect();
                if layers.is_empty() { return Err(format!("ripple {path} sin contenido")); }
                let size = layers.iter().fold((0, 0), |(w, h), (i, img)| {
                    (w.max(img.width as i32 + (i[0] + i[2]) as i32), h.max(img.height as i32 + (i[1] + i[3]) as i32))
                });
                let p = |n: &str, rel: &str| self.attr_dim(root, rel).or_else(|| self.attr_dim(root, n)).map(|v| v.round() as i32);
                let pad = [p("paddingLeft", "paddingStart"), p("paddingTop", "paddingTop"), p("paddingRight", "paddingEnd"), p("paddingBottom", "paddingBottom")];
                let padding = pad.iter().any(Option::is_some).then(|| pad.map(|v| v.unwrap_or(0)));
                Ok(Drawable::Image(asteroid_vm::shape::ShapeSpec { layers, padding, size: Some(size), ..Default::default() }.into_image()))
            }
            "inset" => {
                let d = |n: &str| self.attr_dim(root, n).unwrap_or(0.0);
                let Some(img) = self.item_drawable(root, pool, path) else {
                    return Err(format!("inset {path} sin drawable"));
                };
                let ins = [d("insetLeft"), d("insetTop"), d("insetRight"), d("insetBottom")];
                let size = ((img.width as f32 + ins[0] + ins[2]) as i32, (img.height as f32 + ins[1] + ins[3]) as i32);
                let mut spec = asteroid_vm::shape::ShapeSpec { size: Some(size), ..Default::default() };
                spec.layers.push((ins, img));
                Ok(Drawable::Image(spec.into_image()))
            }
            "bitmap" | "level-list" | "transition" | "animation-list" | "clip" | "scale" | "rotate" => {
                let items: Vec<&Element> = if root.children.is_empty() { vec![root] } else { root.children.iter().collect() };
                let chosen = items.iter().find(|i| state_attrs(i).is_empty()).or_else(|| items.first())
                    .ok_or_else(|| format!("{} {path} vacío", root.name))?;
                if let Some(reference) = chosen.attr("drawable").and_then(|a| a.as_reference())
                    .or_else(|| chosen.attr("src").and_then(|a| a.as_reference())) {
                    return self.drawable(reference);
                }
                for child in &chosen.children {
                    if child.name == "shape" {
                        if let Some(img) = self.shape_image(child, pool) { return Ok(Drawable::Image(img)); }
                    }
                }
                shape_solid_color(chosen, pool, self).map(Drawable::Color)
                    .ok_or_else(|| format!("{} {path} sin drawable", root.name))
            }
            "vector" => self.vector_image(root, pool).map(Drawable::Image)
                .ok_or_else(|| format!("vector {path} sin tamaño/viewport")),
            "adaptive-icon" => self.adaptive_icon(root, pool, path).map(Drawable::Image)
                .ok_or_else(|| format!("adaptive-icon {path} sin capas")),
            "color" => self.attr_color(root, "color").map(Drawable::Color)
                .ok_or_else(|| format!("color {path} sin valor")),
            // DrawableInflater: la etiqueta es una clase de la app.
            class if self.modern && class.contains('.') => self.class_drawable(root, pool, path)
                .ok_or_else(|| format!("drawable xml {path} (<{class}>) no soportado")),
            _ => Err(format!("drawable xml {path} (<{}>) no soportado", root.name)),
        }
    }
    fn color_states(&self, res_id: u32) -> Vec<(Vec<(String,bool)>, u32)> {
        let Some(value) = self.resolve_value(res_id) else { return Vec::new() };
        if let Some(c) = typed_color(&value) { return vec![(Vec::new(), c)]; }
        let Some(path) = value.string else { return Vec::new() };
        let Some(bytes) = self.entry_bytes(&path) else { return Vec::new() };
        let Ok((root, _pool)) = res::parse_axml(&bytes) else { return Vec::new() };
        let mut out = Vec::new();
        for item in &root.children {
            let mut color = item.attr("color").and_then(|a| a.as_color()
                .or_else(|| a.as_reference().and_then(|r| self.resolve_value(r)).and_then(|v| typed_color(&v))));
            if self.modern {
                if let (None, Some(a)) = (color, item.attr("color")) {
                    // ?attr/x o @color/selector: color en reposo.
                    let target = a.as_attribute().and_then(|t| self.theme_attribute(t));
                    color = target.as_ref().and_then(typed_color).or_else(|| {
                        let id = target.filter(|v| v.data_type == 0x01).map(|v| v.data).or(a.as_reference())?;
                        if id == res_id { return None; }
                        let states = self.color_states(id);
                        states.iter().find(|s| s.0.is_empty()).or(states.last()).map(|s| s.1)
                    });
                }
                let alpha = item.attr("alpha").and_then(|a| match a.as_reference() {
                    Some(r) => self.resolve_value(r).filter(|v| v.data_type == 0x04).map(|v| f32::from_bits(v.data)),
                    None => (a.data_type == 0x04).then(|| f32::from_bits(a.data)),
                });
                if let (Some(c), Some(al)) = (color, alpha) {
                    let v = ((c >> 24) as f32 * al.clamp(0.0, 1.0)).round() as u32;
                    color = Some(v << 24 | (c & 0x00ff_ffff));
                }
            }
            if let Some(c) = color { out.push((state_attrs(item), c)); }
        }
        out
    }
    fn resolve_value(&self, res_id: u32) -> Option<TypedValue> {
        // La configuración elegida forma parte de la clave.
        let cfg = self.value_cfg();
        let screen = res::screen_dp();
        let key = (res_id, cfg.dpi, screen.0, screen.1, cfg.night);
        if let Some(hit) = self.value_cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
            return hit;
        }
        let mut value = self.resolve_value_uncached(res_id);
        // Los Ajustes de AOSP son los del emulador; esto no lo es.
        if self.manifest.package == "com.android.settings" {
            if let Some(text) = value.as_mut().and_then(|v| v.string.as_mut()).filter(|t| *t == "About emulated device") {
                *text = "About device".into();
            }
        }
        if let Ok(mut c) = self.value_cache.lock() {
            c.insert(key, value.clone());
        }
        value
    }

    fn resolve_value_uncached(&self, res_id: u32) -> Option<TypedValue> {
        if self.modern && res_id >> 24 == 1 {
            return framework_value(res_id, self.value_cfg().night);
        }
        let bytes: &[u8] = (**self.arsc_bytes.as_ref()?).as_ref();
        let cfg = self.value_cfg();
        let mut v = res::resolve_value_cfg(bytes, res_id, &cfg)?;
        // Follow @references (TYPE_REFERENCE) as AssetManager does; apps
        // alias values across types (e.g. a "dimen" pointing at a string).
        for _ in 0..8 {
            if self.modern && v.data_type == 0x01 && v.data >> 24 == 1 {
                return self.resolve_value_uncached(v.data).or(Some(v));
            }
            if v.data_type != 0x01 || v.data == 0 || v.data >> 24 != res_id >> 24 {
                break;
            }
            match res::resolve_value_cfg(bytes, v.data, &cfg) {
                Some(next) => v = next,
                None => break,
            }
        }
        Some(v)
    }

    fn resolve_string(&self, res_id: u32) -> Option<String> {
        self.resolve_value(res_id)
            .and_then(|v| v.string)
            .or_else(|| framework_string(res_id).map(|s| s.to_string()))
    }

    /// Drawable resource -> decoded image or solid color.
    fn drawable(&self, res_id: u32) -> Result<Drawable, String> {
        if res_id >> 24 == 0x01 {
            return framework_drawable(res_id).ok_or_else(|| {
                format!("drawable del framework android: 0x{res_id:08x} no implementado todavía")
            });
        }
        let value = self
            .resolve_value(res_id)
            .ok_or_else(|| format!("recurso 0x{res_id:08x} no resuelto en resources.arsc"))?;
        if let Some(color) = typed_color(&value) {
            return Ok(Drawable::Color(color));
        }
        // De mdpi, hdpi… a la pantalla, como hace Android. Lo dice la tabla: las
        // apps reducidas cambian la ruta por `res/x.png`, sin carpeta.
        let factor = match value.density {
            0xfffe | 0xffff => 1.0,
            0 => self.density,
            d => self.density * 160.0 / d as f32,
        };
        let path = value
            .string
            .ok_or_else(|| format!("recurso 0x{res_id:08x} sin ruta de archivo"))?;
        let bytes = self
            .entry_bytes(&path)
            .ok_or_else(|| format!("drawable {path} no está en el APK"))?;
        if path.ends_with(".png") {
            let img = decode_png(&bytes)?;
            // Compiled nine-patches (aapt) carry their stretch/padding
            // data in npTc instead of the 1px marker border.
            let base = match &img.nine_patch {
                Some(np) => {
                    let (width, height, pixels) = asteroid_vm::png::with_nine_patch_border(&img, np);
                    GuiImage { width, height, pixels, nine_patch: true, shape: None }
                }
                None => GuiImage { width: img.width, height: img.height, pixels: img.pixels, nine_patch: path.ends_with(".9.png"), shape: None },
            };
            // Scale from the artwork's density bucket to the
            // display density (mdpi icon on M11 x2 = 96px), like
            // Android. Nine-patch borders must not be resampled
            // naively; they stretch to bounds at draw time and
            // their content padding scales in convert().
            return Ok(Drawable::Image(if base.nine_patch { base } else { scale_image_factor(base, factor) }));
        }
        if path.ends_with(".webp") {
            let img = modern_icon::decode_webp(&bytes)?;
            return Ok(Drawable::Image(scale_image_factor(img, factor)));
        }
        if path.ends_with(".xml") {
            let (root, pool) = res::parse_axml(&bytes)
                .map_err(|e| format!("drawable xml {path}: {e}"))?;
            return self.drawable_xml(&root, &pool, &path);
        }
        Err(format!("drawable {path}: formato no soportado"))
    }
}

enum Drawable {
    Color(u32),
    Image(GuiImage),
    States(Vec<(Vec<(String,bool)>, Option<u32>, Option<GuiImage>)>),
}
fn scale_image_factor(img: GuiImage, factor: f32) -> GuiImage {
    if (factor - 1.0).abs() < 0.001 || img.width == 0 { return img; }
    let w = ((img.width as f32 * factor).round() as usize).max(1);
    let h = ((img.height as f32 * factor).round() as usize).max(1);
    // Bilinear/area filtering like Android's density scaling; the old
    // nearest-neighbour pick made hdpi artwork look jagged at mdpi.
    img.resized(w, h)
}
fn state_attrs(el: &Element) -> Vec<(String,bool)> {
    el.attributes.iter().filter(|a| a.name.starts_with("state_"))
        .map(|a| (a.name.clone(), a.as_bool().unwrap_or(true))).collect()
}

fn typed_color(value: &TypedValue) -> Option<u32> {
    let attr = Attribute {
        namespace: None,
        name: String::new(),
        resource_id: None,
        raw_value: None,
        data_type: value.data_type,
        data: value.data,
    };
    attr.as_color()
}

fn shape_solid_color(root: &Element, pool: &StringPool, res: &ApkResources) -> Option<u32> {
    fn walk(el: &Element, pool: &StringPool, res: &ApkResources) -> Option<u32> {
        if el.name == "solid" {
            if let Some(attr) = el.attr("color") {
                if let Some(c) = attr.as_color() {
                    return Some(c);
                }
                if let Some(reference) = attr.as_reference() {
                    if let Some(value) = res.resolve_value(reference) {
                        return typed_color(&value);
                    }
                }
                let _ = pool;
            }
        }
        el.children.iter().find_map(|c| walk(c, pool, res))
    }
    walk(root, pool, res)
}

impl ResourceProvider for ApkResources {
    fn inflate_layout(&self, res_id: u32) -> Result<ViewNode, String> {
        let value = self
            .resolve_value(res_id)
            .ok_or_else(|| format!("layout 0x{res_id:08x} no resuelto en resources.arsc"))?;
        let path = value
            .string
            .ok_or_else(|| format!("layout 0x{res_id:08x} sin ruta de archivo"))?;
        let bytes = self
            .entry_bytes(&path)
            .ok_or_else(|| format!("layout {path} no está en el APK"))?;
        let (root, pool) =
            res::parse_axml(&bytes).map_err(|e| format!("layout {path}: {e}"))?;
        let mut node = self.convert(&root, &pool);
        // Default text color from the theme (Theme.Light = dark
        // text, like Froyo). The window background itself is NOT
        // painted here: inflate_layout also builds rows/dialogs/
        // sections, and stamping windowBackground on each root
        // covered the app's own background (ES light skin hidden
        // under AppCompat ff303030). The VM applies it once, to
        // the activity content root, via window_background_color.
        if let Some((_bg, text)) = self.window_theme_colors() {
            fn apply_text(node: &mut ViewNode, text: u32) {
                if node.text_color.is_none()
                    && node.text_color_states.is_empty()
                    && matches!(node.simple_name(), "TextView" | "Button" | "CheckBox" | "RadioButton" | "ToggleButton")
                {
                    node.text_color = Some(text);
                }
                for child in &mut node.children {
                    apply_text(child, text);
                }
            }
            apply_text(&mut node, text);
        }
        Ok(node)
    }

    fn string(&self, res_id: u32) -> Option<String> {
        self.resolve_string(res_id)
    }

    fn asset(&self, name: &str) -> Option<Vec<u8>> {
        self.entry_bytes(&format!("assets/{name}"))
    }

    fn raw_resource(&self, res_id: u32) -> Option<Vec<u8>> {
        let value = self.resolve_value(res_id)?;
        let path = value.string?;
        self.entry_bytes(&path)
    }

    fn resolve_activity(&self, action: &str, mime_type: &str) -> Option<String> {
        self.manifest
            .activities
            .iter()
            .find(|a| {
                (action.is_empty() || a.intent_actions.iter().any(|x| x == action))
                    && (mime_type.is_empty()
                        || a.intent_mime_types.iter().any(|x| x == mime_type))
                    && (!action.is_empty() || !mime_type.is_empty())
            })
            .map(|a| format!("L{};", self.manifest.qualified(a).replace('.', "/")))
    }

    fn identifier(&self, name: &str, def_type: &str, def_package: &str) -> Option<u32> {
        self.arsc_bytes.as_ref().map(|b| -> &[u8] { (**b).as_ref() })
            .and_then(|data| res::identifier_in(data, name, def_type, def_package))
    }

    fn resource_name(&self, res_id: u32) -> Option<(String, String, String)> {
        self.arsc_bytes.as_ref().map(|b| -> &[u8] { (**b).as_ref() })
            .and_then(|data| res::resource_name_in(data, res_id))
    }

    fn window_background_color(&self) -> Option<u32> {
        self.window_theme_colors().map(|(bg, _text)| bg)
    }

    fn quantity_string(&self, res_id: u32, quantity: i32) -> Option<String> {
        // Claves de <plurals> en el arsc: 4 = other, 6 = one.
        const OTHER: u32 = 0x0100_0004;
        const ONE: u32 = 0x0100_0006;
        let bytes: &[u8] = (**self.arsc_bytes.as_ref()?).as_ref();
        let (_, items) = res::resolve_bag_entries_cfg(bytes, res_id, &self.value_cfg())?;
        let get = |key: u32| {
            let v = items.iter().find(|(k, _)| *k == key).map(|(_, v)| v)?;
            v.string.clone().or_else(|| (v.data_type == 0x01).then(|| self.resolve_string(v.data)).flatten())
        };
        if quantity == 1 { get(ONE).or_else(|| get(OTHER)) } else { get(OTHER) }
    }

    fn array_values(&self, res_id: u32) -> Vec<(u8, u32, Option<String>)> {
        self.arsc_bytes.as_ref().map(|b| -> &[u8] { (**b).as_ref() })
            .and_then(|bytes| {
                if self.modern {
                    res::resolve_bag_entries_cfg(bytes, res_id, &self.value_cfg())
                        .map(|(_, items)| items.into_iter().map(|(_, v)| v).collect())
                } else {
                    res::resolve_bag_in(bytes, res_id)
                }
            })
            .map(|vals| vals.into_iter().map(|v| (v.data_type, v.data, v.string)).collect())
            .unwrap_or_default()
    }

    fn drawable_image(&self, res_id: u32) -> Option<GuiImage> {
        ApkResources::drawable_image(self, res_id)
    }

    fn drawable_states(&self, res_id: u32) -> Vec<(Vec<(String, bool)>, Option<u32>, Option<GuiImage>)> {
        match self.drawable(res_id) {
            Ok(Drawable::States(states)) => states,
            _ => Vec::new(),
        }
    }

    fn typed_value(&self, res_id: u32) -> Option<(u8, u32)> {
        self.resolve_value(res_id).map(|v| (v.data_type, v.data))
    }

    fn color_state_list(&self, res_id: u32) -> Vec<(Vec<(String, bool)>, u32)> {
        self.color_states(res_id)
    }

    fn set_density(&mut self, density: f32) {
        if density > 0.0 && density.is_finite() {
            self.density = density;
        }
    }

    fn set_theme_chain(&self, chain: &[u32]) {
        if let Ok(mut c) = self.theme_chain.lock() {
            if c.as_slice() != chain {
                *c = chain.to_vec();
            }
        }
    }

    fn activity_theme(&self, descriptor: &str) -> Option<u32> {
        let dotted = descriptor.trim_start_matches('L').trim_end_matches(';').replace('/', ".");
        self.manifest
            .activities
            .iter()
            .find(|a| self.manifest.qualified(a) == dotted)
            .and_then(|a| a.theme)
            .or(self.manifest.application_theme)
    }

    fn application_theme(&self) -> Option<u32> {
        self.manifest.application_theme
    }

    fn style_platform(&self, style_id: u32) -> u32 {
        let mut style = style_id;
        for _ in 0..32 {
            if style == 0 || style >> 24 == 0x01 { return style; }
            let Some(bag) = self.bag(style) else { return 0 };
            style = bag.0;
        }
        0
    }

    fn style_has(&self, style_id: u32, attr_id: u32) -> bool {
        let mut style = style_id;
        for _ in 0..32 {
            if style == 0 || style >> 24 == 0x01 { return false; }
            let Some(bag) = self.bag(style) else { return false };
            if bag.1.iter().any(|(k, _)| *k == attr_id) { return true; }
            style = bag.0;
        }
        false
    }

    fn style_value(&self, style_id: u32, attr_id: u32) -> Option<(u8, u32, Option<String>)> {
        fn lookup(res: &ApkResources, style_id: u32, attr_id: u32, depth: usize) -> Option<res::TypedValue> {
            if depth > 32 || style_id == 0 || style_id >> 24 == 0x01 {
                return None;
            }
            let bag = res.bag(style_id)?;
            let (parent, items) = (bag.0, &bag.1);
            if let Some((_, v)) = items.iter().find(|(k, _)| *k == attr_id) {
                return Some(v.clone());
            }
            lookup(res, parent, attr_id, depth + 1)
        }
        let mut v = if style_id == 0 {
            match self.theme_attribute(attr_id) {
                Some(v) => v,
                // El tema de la plataforma siempre define textAppearance.
                None if self.modern && attr_id == 0x0101_0034 => return Some((0x01, 0x0103_003e, None)),
                None => return None,
            }
        } else {
            lookup(self, style_id, attr_id, 0)?
        };
        // ?attr/x inside a style: the theme's value for x.
        let mut hops = 0;
        while v.data_type == 0x02 && hops < 8 {
            v = self.theme_attribute(v.data)?;
            hops += 1;
        }
        if v.data_type == 0x00 {
            return None;
        }
        Some((v.data_type, v.data, v.string))
    }

    fn drawable_layers(&self, res_id: u32) -> Vec<(u32, [f32; 4], GuiImage)> {
        let Some(path) = self.resolve_value(res_id).and_then(|v| v.string).filter(|p| p.ends_with(".xml")) else { return Vec::new() };
        let Some((root, pool)) = self.entry_bytes(&path).and_then(|b| res::parse_axml(&b).ok()) else { return Vec::new() };
        if root.name != "layer-list" && root.name != "ripple" { return Vec::new(); }
        // Una capa sin dibujo conserva su sitio: la app la rellena luego.
        let empty = || asteroid_vm::shape::ShapeSpec { solid: Some(0), ..Default::default() }.into_image();
        self.layer_items(&root, &pool, &path).into_iter().map(|(id, ins, img)| (id, ins, img.unwrap_or_else(empty))).collect()
    }

    fn xml_root_name(&self, res_id: u32) -> Option<String> {
        let path = self.resolve_value(res_id)?.string?;
        if !path.ends_with(".xml") {
            return None;
        }
        let bytes = self.entry_bytes(&path)?;
        res::parse_axml(&bytes).ok().map(|(root, _)| root.name)
    }

    fn xml_events(&self, res_id: u32) -> Vec<XmlEvent> {
        let Some(value) = self.resolve_value(res_id) else {
            return Vec::new();
        };
        let Some(path) = value.string else {
            return Vec::new();
        };
        let Some(bytes) = self.entry_bytes(&path) else {
            return Vec::new();
        };
        let Ok((root, pool)) = res::parse_axml(&bytes) else {
            return Vec::new();
        };
        fn walk(el: &Element, pool: &StringPool, depth: i32, out: &mut Vec<XmlEvent>) {
            let attributes = el
                .attributes
                .iter()
                .map(|a| {
                    let value = a
                        .as_string(pool)
                        .or_else(|| a.as_reference().map(|r| format!("@{r:08x}")))
                        .or_else(|| a.as_bool().map(|b| b.to_string()))
                        .or_else(|| a.as_int().map(|i| i.to_string()))
                        .or_else(|| a.as_dimension_px().map(|d| format!("{d}")))
                        .or_else(|| a.as_color().map(|c| format!("#{c:08x}")))
                        .unwrap_or_default();
                    (
                        a.namespace.clone().unwrap_or_default(),
                        a.name.clone(),
                        value,
                        a.data_type,
                        a.data,
                        a.resource_id.unwrap_or(0),
                    )
                })
                .collect();
            out.push(XmlEvent {
                event_type: 2,
                name: el.name.clone(),
                depth,
                attributes,
            });
            if let Some(text) = &el.text {
                out.push(XmlEvent {
                    event_type: 4, // XmlPullParser.TEXT
                    name: text.clone(),
                    depth: depth + 1,
                    attributes: Vec::new(),
                });
            }
            for child in &el.children {
                walk(child, pool, depth + 1, out);
            }
            out.push(XmlEvent {
                event_type: 3,
                name: el.name.clone(),
                depth,
                attributes: Vec::new(),
            });
        }
        let mut out = Vec::new();
        walk(&root, &pool, 1, &mut out);
        if self.manifest.package == "com.android.settings" && path.ends_with("/my_device_info.xml") && asteroid_vm::update::offered() {
            add_updates_entry(&mut out);
        }
        out
    }

    fn asset_list(&self, dir: &str) -> Vec<String> {
        let prefix = if dir.is_empty() {
            "assets/".to_string()
        } else {
            format!("assets/{dir}/")
        };
        let mut names: Vec<String> = self
            .entries
            .iter()
            .filter_map(|e| e.name.strip_prefix(&prefix))
            .filter_map(|rest| rest.split('/').next())
            .map(|s| s.to_string())
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

/// Ajustes > About device > Updates: la entrada que AOSP pone en «Sistema»,
/// al final del primer grupo.
fn add_updates_entry(events: &mut Vec<XmlEvent>) {
    let Some(at) = events.iter().position(|e| e.event_type == 3 && e.name == "PreferenceCategory") else { return };
    let depth = events[at].depth + 1;
    let text = |name: &str, id: u32, value: &str| ("http://schemas.android.com/apk/res/android".to_string(), name.to_string(), value.to_string(), 3u8, 0u32, id);
    let event = |event_type, name: &str, depth, attributes| XmlEvent { event_type, name: name.into(), depth, attributes };
    events.splice(at..at, [
        event(2, "Preference", depth, vec![
            text("key", 0x0101_01e8, "asteroid_updates"),
            text("title", 0x0101_01e1, "Updates"),
            text("summary", 0x0101_01e9, "ASTEROID"),
        ]),
        event(2, "intent", depth + 1, vec![text("action", 0x0101_002d, "android.settings.SYSTEM_UPDATE_SETTINGS")]),
        event(3, "intent", depth + 1, Vec::new()),
        event(3, "Preference", depth, Vec::new()),
    ]);
}

fn class_descriptor(element_name: &str) -> (String, Option<String>) {
    if element_name.contains('.') {
        return (format!("L{};", element_name.replace('.', "/")), None);
    }
    let desc = match element_name {
        // PhoneLayoutInflater: android.view.* first for these tags.
        "View" | "ViewGroup" | "SurfaceView" | "TextureView" | "ViewStub" => {
            format!("Landroid/view/{element_name};")
        }
        "WebView" => "Landroid/webkit/WebView;".to_string(),
        _ => format!("Landroid/widget/{element_name};"),
    };
    (desc, None)
}

/// Temas de la plataforma con fondo claro (android.R.style.Theme.*Light*).
fn light_platform_theme(id: u32) -> bool {
    matches!(id & 0xffff,
        0x000c..=0x000e | 0x005a | 0x0062 | 0x006e | 0x0073..=0x0076 | 0x0079 | 0x007a | 0x007c | 0x00f0 | 0x00f1 | 0x0119
        | 0x012b..=0x012d | 0x0132..=0x0135 | 0x0138 | 0x0139 | 0x013b | 0x013f | 0x01de | 0x01e0 | 0x01e2 | 0x01e4
        | 0x0237..=0x0246 | 0x02d2 | 0x02d5 | 0x02d8 | 0x0418..=0x0420 | 0x0446..=0x044c | 0x045c..=0x0461)
}

impl ApkResources {
    fn theme_id(&self) -> Option<u32> {
        self.manifest
            .entry_activity()
            .and_then(|a| a.theme)
            .or(self.manifest.application_theme)
    }

    fn bag(&self, res_id: u32) -> Option<BagEntry> {
        let key = (res_id, self.value_cfg().night, res::screen_dp());
        if let Some(hit) = self.bag_cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
            return hit;
        }
        let bag = self
            .arsc_bytes.as_ref().map(|b| -> &[u8] { (**b).as_ref() })
            .and_then(|bytes| {
                if self.modern {
                    res::resolve_bag_entries_cfg(bytes, res_id, &self.value_cfg())
                } else {
                    res::resolve_bag_entries_in(bytes, res_id)
                }
            })
            .map(std::sync::Arc::new);
        if let Ok(mut c) = self.bag_cache.lock() {
            c.insert(key, bag.clone());
        }
        bag
    }

    /// Style/theme bag as attributes, parent first (explicit
    /// attributes in the layout override these, as in Android).
    /// Framework (android:) parents contribute no attributes here:
    /// the port's Android 2 widget defaults already cover them.
    fn style_attributes(&self, style_id: u32, depth: usize) -> Vec<Attribute> {
        if depth > 32 || style_id >> 24 == 0x01 {
            return Vec::new();
        }
        let Some(bag) = self.bag(style_id) else {
            return Vec::new();
        };
        let (parent, items) = (bag.0, bag.1.clone());
        let mut out = if parent != 0 {
            self.style_attributes(parent, depth + 1)
        } else {
            Vec::new()
        };
        for (key, value) in items {
            let Some(name) = android_attr_name(key) else {
                continue; // app-private attr (AppCompat etc.): no generic meaning yet
            };
            out.push(Attribute {
                namespace: Some("http://schemas.android.com/apk/res/android".into()),
                name: name.to_string(),
                resource_id: Some(key),
                raw_value: value.string.clone(),
                data_type: value.data_type,
                data: value.data,
            });
        }
        out
    }

    /// Resolve ?attr/... against the manifest theme bag (and its
    /// parents). Returns the typed value the theme assigns.
    fn theme_attribute(&self, attr_id: u32) -> Option<res::TypedValue> {
        fn lookup(
            res: &ApkResources,
            style_id: u32,
            attr_id: u32,
            depth: usize,
        ) -> Option<res::TypedValue> {
            if depth > 32 || style_id >> 24 == 0x01 {
                return None;
            }
            let bag = res.bag(style_id)?;
            let (parent, items) = (bag.0, &bag.1);
            for (key, value) in items {
                if *key == attr_id {
                    if value.data_type == 0x02 {
                        return lookup(res, style_id, value.data, depth + 1);
                    }
                    return Some(value.clone());
                }
            }
            if parent != 0 {
                return lookup(res, parent, attr_id, depth + 1);
            }
            None
        }
        let chain = self.theme_chain.lock().map(|c| c.clone()).unwrap_or_default();
        if !chain.is_empty() {
            // Un ?attr dentro de una capa puede estar definido en otra:
            // cada salto vuelve a recorrer la pila entera.
            fn raw(res: &ApkResources, style: u32, attr: u32, depth: usize) -> Option<res::TypedValue> {
                if depth > 32 || style == 0 || style >> 24 == 0x01 { return None; }
                let bag = res.bag(style)?;
                if let Some((_, v)) = bag.1.iter().find(|(k, _)| *k == attr) { return Some(v.clone()); }
                raw(res, bag.0, attr, depth + 1)
            }
            let mut attr = attr_id;
            for _ in 0..16 {
                let v = chain.iter().rev().find_map(|&t| raw(self, t, attr, 0))?;
                if v.data_type != 0x02 { return Some(v); }
                attr = v.data;
            }
            return None;
        }
        self.theme_id()
            .and_then(|theme| lookup(self, theme, attr_id, 0))
    }

    /// Window background from the manifest theme: explicit
    /// android:windowBackground / colorBackground in the theme bag,
    /// else the Froyo framework parent (Theme.Light and variants
    /// are white with dark text; Theme/Black/Wallpaper stay dark).
    /// Returns (background, default text color).
    /// Theme attribute as a color, following references: AppCompat
    /// themes assign e.g. windowBackground=@color/background_material_dark
    /// (a TYPE_REFERENCE, not a color literal) and
    /// textColorPrimary=@color/abc_primary_text_material_dark (a
    /// color-state-list XML). Checking only typed_color() on the
    /// bag value missed both, leaving the black window default.
    fn theme_color(&self, attr_id: u32) -> Option<u32> {
        let value = self.theme_attribute(attr_id)?;
        if let Some(color) = typed_color(&value) {
            return Some(color);
        }
        if value.data_type == 0x01 {
            // Reference to a color, color state list, or drawable.
            let states = self.color_states(value.data);
            if let Some((_, color)) = states.iter().find(|(st, _)| st.is_empty()) {
                return Some(*color);
            }
            if let Some(referenced) = self.resolve_value(value.data) {
                if let Some(color) = typed_color(&referenced) {
                    return Some(color);
                }
            }
            if let Ok(Drawable::Color(color)) = self.drawable(value.data) {
                return Some(color);
            }
            if let Ok(Drawable::States(states)) = self.drawable(value.data) {
                if let Some((_, Some(color), _)) =
                    states.iter().find(|(st, _, _)| st.is_empty())
                {
                    return Some(*color);
                }
            }
        }
        None
    }

    fn window_theme_colors(&self) -> Option<(u32, u32)> {
        // Explicit theme attributes win.
        let mut clear = false;
        for attr_id in [0x0101_0054u32, 0x0101_0031] {
            if let Some(color) = self.theme_color(attr_id) {
                // Transparent windowBackground (Wallpaper themes)
                // means wallpaper shows through, not white.
                if color >> 24 == 0 {
                    clear = true;
                    continue;
                }
                // android:textColorPrimary, else colorForeground,
                // else a luminance guess from the background.
                let text = self
                    .theme_color(0x0101_0036)
                    .or_else(|| self.theme_color(0x0101_0030))
                    .filter(|c| c >> 24 != 0)
                    .unwrap_or_else(|| {
                        let lum = ((color >> 16) & 0xff) * 3
                            + ((color >> 8) & 0xff) * 6
                            + (color & 0xff);
                        if lum > 1270 { 0xff00_0000 } else { 0xffff_ffff }
                    });
                return Some((color | 0xff00_0000, text));
            }
        }
        if self.modern {
            let chain = self.theme_chain.lock().map(|c| c.clone()).unwrap_or_default();
            let light = chain.iter().rev().copied().chain(self.theme_id())
                .map(|t| asteroid_vm::gui::ResourceProvider::style_platform(self, t)).find(|t| *t != 0).is_some_and(|t| light_platform_theme(t) || !clear && matches!(t & 0xffff, 0x02e3 | 0x0411) && !self.value_cfg().night);
            if light { return Some((0xfffa_fafa, 0xff00_0000)); }
            // Theme.DeviceDefault oscuro: background_device_default_dark.
            if !clear && self.value_cfg().night { return Some((0xff1a_1b20, 0xffe4_e5f0)); }
        }
        // Walk the theme parent chain to a framework theme.
        let mut cur = self.theme_id()?;
        for _ in 0..8 {
            match cur {
                // Theme.Light, .NoTitleBar, .NoTitleBar.Fullscreen,
                // Theme.Light.Panel (framework-res Android 2.2).
                0x0103_000c | 0x0103_000d | 0x0103_000e | 0x0103_005a => {
                    return Some((0xffff_ffff, 0xff00_0000));
                }
                _ if cur >> 24 == 0x01 => return None,
                _ => {}
            }
            let parent = self.bag(cur)?.0;
            if parent == 0 {
                return None;
            }
            cur = parent;
        }
        None
    }

    /// Effective attribute: ?attr resolved through the theme.
    fn deref_attr(&self, attr: &Attribute) -> Attribute {
        if let Some(attr_id) = attr.as_attribute() {
            if let Some(value) = self.theme_attribute(attr_id) {
                return Attribute {
                    namespace: attr.namespace.clone(),
                    name: attr.name.clone(),
                    resource_id: attr.resource_id,
                    raw_value: value.string.clone(),
                    data_type: value.data_type,
                    data: value.data,
                };
            }
        }
        attr.clone()
    }

    /// Número con decimales, también por referencia (`@dimen/…`, `@integer/…`).
    fn float(&self, attr: &Attribute) -> Option<f32> {
        let Some(reference) = attr.as_reference() else { return attr.as_float() };
        let value = self.resolve_value(reference)?;
        match value.data_type {
            0x04 => Some(f32::from_bits(value.data)),
            0x10 | 0x11 => Some(value.data as i32 as f32),
            _ => None,
        }
    }

    fn dimension(&self, attr: &Attribute) -> Option<i32> {
        if let Some(px) = attr.as_dimension_px_density(self.density) {
            return Some(px.round() as i32);
        }
        if let Some(reference) = attr.as_reference() {
            if let Some(value) = self.resolve_value(reference) {
                if value.data_type == 0x05 {
                    return Some(res::complex_dimension_px(value.data, self.density).round() as i32);
                }
            }
        }
        attr.as_int()
    }

    fn text_value(&self, attr: &Attribute, pool: &StringPool, node: &mut ViewNode) -> String {
        if let Some(s) = attr.as_string(pool) {
            return s;
        }
        if let Some(reference) = attr.as_reference() {
            if let Some(s) = self.resolve_string(reference) {
                return s;
            }
            node.warnings.push(format!(
                "string 0x{reference:08x} no resuelto (¿recurso del framework?)"
            ));
        }
        String::new()
    }

    /// Hijos de un elemento. Un `<include>` de un `<merge>` aporta los suyos
    /// directamente, sin caja intermedia (LayoutInflater.parseInclude).
    fn convert_children(&self, el: &Element, pool: &StringPool) -> Vec<ViewNode> {
        let mut out = Vec::with_capacity(el.children.len());
        for child in &el.children {
            let node = self.convert(child, pool);
            if self.modern && node.is_merge && child.name == "include" {
                out.extend(node.children);
            } else {
                out.push(node);
            }
        }
        out
    }

    /// `android:theme` (estilo o `?attr`) vale para el elemento y todo lo que
    /// lleva dentro, también lo que incluye (LayoutInflater.createViewFromTag).
    fn convert(&self, el: &Element, pool: &StringPool) -> ViewNode {
        let overlay = el.attr("theme").filter(|_| self.modern)
            .and_then(|a| self.deref_attr(a).as_reference()).filter(|t| *t != 0);
        let Some(overlay) = overlay else { return self.convert_themed(el, pool) };
        let before = self.theme_chain.lock().map(|c| c.clone()).unwrap_or_default();
        let mut chain = before.clone();
        if chain.is_empty() { chain.extend(self.theme_id()); }
        chain.push(overlay);
        self.set_theme_chain(&chain);
        let mut node = self.convert_themed(el, pool);
        node.theme_res = overlay;
        self.set_theme_chain(&before);
        node
    }

    /// Estilo del elemento: `@style/…` o `?attr/…` del tema.
    fn style_of(&self, el: &Element) -> Option<u32> {
        el.attr("style").and_then(|a| self.deref_attr(a).as_reference()).filter(|s| *s != 0)
    }

    fn convert_themed(&self, el: &Element, pool: &StringPool) -> ViewNode {
        if el.name == "include" {
            // <include layout="@layout/..."/>: inflate the referenced
            // layout for real; id/visibility overrides honored.
            if let Some(reference) = el.attr("layout").and_then(|a| a.as_reference()) {
                match self.inflate_layout(reference) {
                    Ok(mut included) => {
                        if let Some(id) = el.attr("id").and_then(|a| a.as_reference()) {
                            included.id = id as i32;
                        }
                        if let Some(v) = el.attr("visibility").and_then(|a| a.as_int()) {
                            included.visibility = match v {
                                1 => 4,
                                2 => 8,
                                _ => 0,
                            };
                        }
                        // <include> layout params override the included
                        // root's own params (Android semantics).
                        if let Some(attr) = el.attr("layout_width") {
                            if let Some(v) = attr.as_int().or_else(|| self.dimension(attr)) {
                                included.layout_width = v;
                            }
                        }
                        if let Some(attr) = el.attr("layout_height") {
                            if let Some(v) = attr.as_int().or_else(|| self.dimension(attr)) {
                                included.layout_height = v;
                            }
                        }
                        if let Some(w) = el.attr("layout_weight").and_then(|a| self.float(a)) {
                            included.weight = w;
                        }
                        if let Some(g) = el.attr("layout_gravity").and_then(|a| a.as_int()) {
                            included.layout_gravity = g;
                        }
                        if let Some(attr) = el.attr("layout_margin") {
                            if let Some(v) = self.dimension(attr) {
                                included.margin = [v; 4];
                            }
                        }
                        // LayoutInflater.parseInclude: con ancho y alto propios, todos
                        // los LayoutParams (márgenes, reglas) salen del <include>.
                        if self.modern && el.attr("layout_width").is_some() && el.attr("layout_height").is_some() {
                            let own = Element {
                                name: "View".into(),
                                attributes: el.attributes.iter().filter(|a| a.name.starts_with("layout_")).cloned().collect(),
                                children: Vec::new(),
                                text: None,
                            };
                            let params = self.convert_themed(&own, pool);
                            included.margin = params.margin;
                            included.weight = params.weight;
                            included.layout_gravity = params.layout_gravity;
                            included.relative_rules.retain(|r| !r.0.starts_with("layout_"));
                            included.relative_rules.extend(params.relative_rules);
                            included.raw_attrs.retain(|a| !android_attr_name(a.0).is_some_and(|n| n.starts_with("layout_"))
                                && !params.raw_attrs.iter().any(|b| b.0 == a.0));
                            included.raw_attrs.extend(params.raw_attrs);
                        }
                        return included;
                    }
                    Err(e) => {
                        let mut node = ViewNode::new("Landroid/view/View;");
                        node.warnings.push(format!("include 0x{reference:08x}: {e}"));
                        return node;
                    }
                }
            }
            let mut node = ViewNode::new("Landroid/view/View;");
            node.warnings.push("include sin layout= resuelto".into());
            return node;
        }
        if el.name == "merge" {
            // <merge> root: children in a vertical container.
            let mut node = ViewNode::new("Landroid/widget/LinearLayout;");
            node.is_merge = true;
            node.layout_width = asteroid_vm::gui::MATCH_PARENT;
            node.layout_height = asteroid_vm::gui::MATCH_PARENT;
            node.children = self.convert_children(el, pool);
            return node;
        }
        // <view class="android.widget.ImageButton" .../> form.
        let element_class = if el.name == "view" {
            el.attr("class")
                .and_then(|a| a.as_string(pool))
                .unwrap_or_else(|| el.name.clone())
        } else {
            el.name.clone()
        };
        let (descriptor, _) = class_descriptor(&element_class);
        let mut node = ViewNode::new(&descriptor);
        node.raw_attrs = el
            .attributes
            .iter()
            .filter_map(|a| a.resource_id.map(|id| (id, a.data as i32, a.data_type)))
            .collect();
        node.raw_strings = el
            .attributes
            .iter()
            .filter(|a| a.data_type == 0x03)
            .filter_map(|a| Some((a.resource_id?, a.as_string(pool)?)))
            .collect();
        node.style_res = self.style_of(el).unwrap_or(0);
        // Android 2 defaults: buttons/edit texts are clickable.
        if matches!(
            el.name.as_str(),
            "Button" | "ImageButton" | "CheckBox" | "RadioButton" | "ToggleButton" | "EditText"
                | "AutoCompleteTextView"
        ) {
            node.clickable = true;
        }
        asteroid_vm::material::init_node(&mut node);
        if let Some(widget) = node.widget.as_mut() {
            widget.own_background = el.attr("background").is_some();
            // El fondo propio trae su relleno; el de por defecto se pierde.
            if widget.own_background { node.padding = [0; 4]; }
            if let Some(a) = el.attr("backgroundTint") {
                let a = self.deref_attr(a);
                widget.tint = a.as_reference().and_then(|r| self.resolve_value(r)).and_then(|v| typed_color(&v))
                    .or_else(|| self.attr_color(el, "backgroundTint"));
            }
        }
        if let Some(a) = el.attr("textAllCaps") { node.all_caps = a.as_int().unwrap_or(0) != 0; }
        // Style first, explicit layout attributes override it.
        let mut effective: Vec<Attribute> = Vec::new();
        if let Some(style_id) = self.style_of(el) {
            effective.extend(self.style_attributes(style_id, 0));
        }
        // textAppearance is a style applied to text attributes.
        if let Some(style_id) = el.attr("textAppearance").and_then(|a| a.as_reference()) {
            effective.extend(self.style_attributes(style_id, 0));
        }
        effective.extend(
            el.attributes
                .iter()
                .filter(|a| a.name != "style" && a.name != "textAppearance")
                .cloned(),
        );
        let effective: Vec<Attribute> =
            effective.iter().map(|a| self.deref_attr(a)).collect();
        for attr in &effective {
            match attr.name.as_str() {
                "id" => {
                    if let Some(reference) = attr.as_reference() {
                        node.id = reference as i32;
                    }
                }
                "layout_width" => {
                    if let Some(v) = attr.as_int().or_else(|| self.dimension(attr)) {
                        node.layout_width = v;
                    }
                }
                "layout_height" => {
                    if let Some(v) = attr.as_int().or_else(|| self.dimension(attr)) {
                        node.layout_height = v;
                    }
                }
                "layout_weight" => {
                    if let Some(w) = self.float(attr) {
                        node.weight = w;
                    }
                }
                "orientation" => {
                    node.orientation_vertical = attr.as_int().unwrap_or(1) == 1;
                }
                "gravity" => node.gravity = attr.as_int().unwrap_or(0),
                "textAlignment" => node.text_alignment = attr.as_int().unwrap_or(0),
                "layout_gravity" => node.layout_gravity = attr.as_int().unwrap_or(-1),
                "padding" => {
                    if let Some(v) = self.dimension(attr) {
                        node.padding = [v; 4];
                    }
                }
                "paddingHorizontal" => { let v = self.dimension(attr).unwrap_or(0); node.padding[0] = v; node.padding[2] = v; }
                "paddingVertical" => { let v = self.dimension(attr).unwrap_or(0); node.padding[1] = v; node.padding[3] = v; }
                "paddingStart" => node.padding[0] = self.dimension(attr).unwrap_or(0),
                "paddingEnd" => node.padding[2] = self.dimension(attr).unwrap_or(0),
                "paddingLeft" => node.padding[0] = self.dimension(attr).unwrap_or(0),
                "paddingTop" => node.padding[1] = self.dimension(attr).unwrap_or(0),
                "paddingRight" => node.padding[2] = self.dimension(attr).unwrap_or(0),
                "paddingBottom" => node.padding[3] = self.dimension(attr).unwrap_or(0),
                "layout_margin" => {
                    if let Some(v) = self.dimension(attr) {
                        node.margin = [v; 4];
                    }
                }
                "layout_marginHorizontal" => { let v = self.dimension(attr).unwrap_or(0); node.margin[0] = v; node.margin[2] = v; }
                "layout_marginVertical" => { let v = self.dimension(attr).unwrap_or(0); node.margin[1] = v; node.margin[3] = v; }
                "layout_marginStart" => node.margin[0] = self.dimension(attr).unwrap_or(0),
                "layout_marginEnd" => node.margin[2] = self.dimension(attr).unwrap_or(0),
                "layout_marginLeft" => node.margin[0] = self.dimension(attr).unwrap_or(0),
                "layout_marginTop" => node.margin[1] = self.dimension(attr).unwrap_or(0),
                "layout_marginRight" => node.margin[2] = self.dimension(attr).unwrap_or(0),
                "layout_marginBottom" => node.margin[3] = self.dimension(attr).unwrap_or(0),
                "text" => node.text = self.text_value(attr, pool, &mut node),
                "tag" => node.tag = self.text_value(attr, pool, &mut node),
                "spacing" => node.gallery_spacing = self.dimension(attr).unwrap_or(0),
                "numColumns" => node.num_columns = attr.as_int().unwrap_or(0),
                "hint" => node.hint = self.text_value(attr, pool, &mut node),
                "textSize" => {
                    // Node stores sp; render scales by density.
                    // sp/dp values are already sp, px converts back.
                    if let Some((value, unit)) = attr.as_dimension_raw() {
                        node.text_size_sp = match unit {
                            0 => value / self.density, // px -> sp
                            3 => value * 160.0 / 72.0,
                            4 => value * 160.0,
                            5 => value * 160.0 / 25.4,
                            _ => value, // dp/sp
                        };
                    } else if let Some(reference) = attr.as_reference() {
                        if let Some(value) = self.resolve_value(reference) {
                            if value.data_type == 0x05 {
                                let px = res::complex_dimension_px(value.data, self.density);
                                node.text_size_sp = px / self.density;
                            }
                        }
                    }
                }
                "textColor" => {
                    if let Some(c) = attr.as_color() {
                        node.text_color = Some(c);
                    } else if let Some(reference) = attr.as_reference() {
                        let states = self.color_states(reference);
                        if !states.is_empty() {
                            node.text_color = states.iter().find(|(st,_)| st.is_empty()).map(|(_,c)| *c);
                            node.text_color_states = states;
                        } else if let Some(value) = self.resolve_value(reference) {
                            node.text_color = typed_color(&value);
                        }
                    }
                }
                "textStyle" => {
                    node.bold = attr.as_int().unwrap_or(0) & 1 != 0;
                }
                "shadowColor" => {
                    let c = attr.as_color().or_else(|| {
                        attr.as_reference()
                            .and_then(|r| self.resolve_value(r))
                            .and_then(|v| typed_color(&v))
                    });
                    if let Some(c) = c {
                        node.text_shadow.get_or_insert(TextShadow { radius: 0.0, dx: 0.0, dy: 0.0, color: 0 }).color = c;
                    }
                }
                "shadowDx" => {
                    let v = attr.as_float().map(|f| f * self.density).or_else(|| attr.as_dimension_px_density(self.density)).unwrap_or(0.0);
                    node.text_shadow.get_or_insert(TextShadow { radius: 0.0, dx: 0.0, dy: 0.0, color: 0xff00_0000 }).dx = v;
                }
                "shadowDy" => {
                    let v = attr.as_float().map(|f| f * self.density).or_else(|| attr.as_dimension_px_density(self.density)).unwrap_or(0.0);
                    node.text_shadow.get_or_insert(TextShadow { radius: 0.0, dx: 0.0, dy: 0.0, color: 0xff00_0000 }).dy = v;
                }
                "shadowRadius" => {
                    let v = attr.as_float().map(|f| f * self.density).or_else(|| attr.as_dimension_px_density(self.density)).unwrap_or(0.0);
                    node.text_shadow.get_or_insert(TextShadow { radius: 0.0, dx: 0.0, dy: 0.0, color: 0xff00_0000 }).radius = v;
                }
                "visibility" => {
                    // Attr enum: 0 visible, 1 invisible, 2 gone.
                    node.visibility = match attr.as_int().unwrap_or(0) {
                        1 => 4,
                        2 => 8,
                        _ => 0,
                    };
                }
                "enabled" => node.enabled = attr.as_bool().unwrap_or(true),
                "layout" => {
                    if let Some(r) = attr.as_reference() {
                        node.stub_layout = r;
                    }
                }
                "inflatedId" => {
                    if let Some(r) = attr.as_reference() {
                        node.stub_inflated_id = r as i32;
                    }
                }
                "clickable" => node.clickable = attr.as_bool().unwrap_or(false),
                "background" => {
                    if let Some(c) = attr.as_color() {
                        node.background = Some(c);
                    } else if let Some(reference) = attr.as_reference() {
                        node.background_res = reference;
                        match self.drawable(reference) {
                            Ok(Drawable::Color(c)) => node.background = Some(c),
                            Ok(Drawable::Image(img)) => node.background_image = Some(img),
                            Ok(Drawable::States(states)) => {
                                if let Some((_,c,img)) = states.iter().find(|(st,_,_)| st.is_empty()) {
                                    node.background = *c;
                                    node.background_image = img.clone();
                                }
                                node.background_states = states;
                            }
                            Err(e) => node.warnings.push(format!("background: {e}")),
                        }
                    }
                }
                hand @ ("hand_hour" | "hand_minute") => {
                    if let Some(reference) = attr.as_reference() {
                        match self.drawable(reference) {
                            Ok(Drawable::Image(img)) => node.clock_hands[usize::from(hand == "hand_minute")] = Some(img),
                            _ => node.warnings.push(format!("{hand}: expected bitmap")),
                        }
                    }
                }
                // srcCompat: la misma imagen, leída por la biblioteca de la app.
                "src" | "srcCompat" | "dial" => {
                    if let Some(reference) = attr.as_reference() {
                        match self.drawable(reference) {
                            Ok(Drawable::Image(img)) => node.src_image = Some(img),
                            Ok(Drawable::Color(c)) => node.background = Some(c),
                            Ok(Drawable::States(states)) => {
                                if let Some((_,c,img)) = states.iter().find(|(st,_,_)| st.is_empty()).or_else(|| states.first()) {
                                    node.src_image = img.clone();
                                    if node.src_image.is_none() { node.background = *c; }
                                }
                                node.background_states = states;
                            }
                            Err(e) => node.warnings.push(format!("src: {e}")),
                        }
                    }
                }
                "stretchColumns" => {
                    node.stretch_columns = parse_column_list(attr, pool);
                }
                "shrinkColumns" => {
                    node.shrink_columns = parse_column_list(attr, pool);
                }
                "layout_span" => {
                    node.layout_span = attr.as_int().unwrap_or(1).max(1);
                }
                "minWidth" => node.min_width = self.dimension(attr).unwrap_or(0),
                "minHeight" => node.min_height = self.dimension(attr).unwrap_or(0),
                "singleLine" => node.single_line = attr.as_bool().unwrap_or(false),
                "maxLines" | "lines" => node.max_lines = attr.as_int().unwrap_or(0),
                "ellipsize" => node.ellipsize = attr.as_int().unwrap_or(0),
                "checked" => node.checked = attr.as_bool().unwrap_or(false),
                "selected" => node.selected = attr.as_bool().unwrap_or(false),
                "scaleType" => node.scale_type = attr.as_int().unwrap_or(3),
                "dividerHeight" => node.divider_height = self.dimension(attr).unwrap_or(1),
                "divider" => {
                    if let Some(c) = attr.as_color() { node.divider_color = Some(c); }
                    else if let Some(reference) = attr.as_reference() {
                        match self.drawable(reference) {
                            Ok(Drawable::Color(c)) => node.divider_color = Some(c),
                            Ok(Drawable::Image(img)) => {
                                if let Some(px) = img.pixels.iter().find(|p| **p != 0) { node.divider_color = Some(*px); }
                            }
                            Ok(Drawable::States(st)) => {
                                if let Some((_,Some(c),_)) = st.first() { node.divider_color = Some(*c); }
                            }
                            Err(e) => node.warnings.push(format!("divider: {e}")),
                        }
                    }
                }
                "drawablePadding" => node.compound_padding = self.dimension(attr).unwrap_or(0),
                "drawableLeft" | "drawableTop" | "drawableRight" | "drawableBottom" => {
                    let idx = match attr.name.as_str() { "drawableLeft"=>0, "drawableTop"=>1, "drawableRight"=>2, _=>3 };
                    if let Some(reference) = attr.as_reference() {
                        if let Ok(Drawable::Image(img)) = self.drawable(reference) {
                            node.compound_drawables[idx] = Some(img);
                        }
                    }
                }
                "ems" | "minEms" | "maxEms" | "columnCount" | "rowCount" => {
                    // GridLayout counts and TextView ems, read by the
                    // layout engine from the rule list.
                    if let Some(v) = attr.as_int() {
                        node.relative_rules.push((attr.name.to_string(), v));
                    }
                }
                "inputType" => node.secret = ViewNode::secret_input(attr.as_int().unwrap_or(0)),
                "scrollbars" | "focusable" | "focusableInTouchMode"
                | "maxLength" | "cursorVisible" | "selectAllOnFocus" => {}
                name if name.starts_with("layout_") && name != "layout_width" => {
                    // RelativeLayout rules: bool parent rules and
                    // sibling anchors by id reference.
                    let value = attr.as_reference().map(|r| r as i32)
                        .or_else(|| attr.as_bool().map(|b| b as i32))
                        .or_else(|| attr.as_int());
                    match value {
                        // Inicio y fin, con escritura de izquierda a derecha.
                        Some(v) => node.relative_rules.push((match name {
                            "layout_toStartOf" => "layout_toLeftOf",
                            "layout_toEndOf" => "layout_toRightOf",
                            "layout_alignStart" => "layout_alignLeft",
                            "layout_alignEnd" => "layout_alignRight",
                            "layout_alignParentStart" => "layout_alignParentLeft",
                            "layout_alignParentEnd" => "layout_alignParentRight",
                            n => n,
                        }.to_string(), v)),
                        None => node.warnings.push(format!(
                            "{name}= regla de layout no aplicada todavía"
                        )),
                    }
                }
                _ => {}
            }
        }
        // Nine-patch background padding: Android applies the
        // drawable's content padding when the layout does not set
        // padding explicitly (View.setBackgroundDrawable).
        let explicit_padding = effective.iter().any(|a| {
            matches!(a.name.as_str(), "padding" | "paddingLeft" | "paddingTop" | "paddingRight" | "paddingBottom"
                | "paddingStart" | "paddingEnd" | "paddingHorizontal" | "paddingVertical")
        });
        if !explicit_padding {
            let density = self.density;
            if let Some(pad) = node.background_image.as_ref().and_then(|img| {
                // Nine-patch marks are in source px; <shape> padding
                // is already resolved to px.
                img.nine_patch_padding()
                    .map(|p| p.map(|v| (v as f32 * density).round() as i32))
                    .or_else(|| img.shape_padding())
            }) {
                node.padding = pad;
            }
        }
        // La del elemento; si no, la del estilo o textAppearance (el último gana).
        let family = self.string_attr(el, "fontFamily", pool)
            .or_else(|| effective.iter().rev().find(|a| a.name == "fontFamily").and_then(|a| a.raw_value.clone()));
        if let Some(family) = family { node.family = asteroid_vm::gui::font_family(&family); }
        // android:tint (SRC_ATOP) de ImageView.
        if asteroid_vm::gui::modern() && el.name.starts_with("Image") {
            if let (Some(t), Some(img)) = (self.attr_color(el, "tint"), node.src_image.as_mut()) {
                img.pixels.iter_mut().for_each(|p| *p = (*p & 0xff00_0000) | (t & 0x00ff_ffff));
            }
        }
        if el.name == "WebView" {
            node.warnings
                .push("WebView sin motor web: se dibuja vacío".into());
        }
        node.children = self.convert_children(el, pool);
        node
    }
}

/// android.R.drawable icons drawn with our own pixels (generic
/// Android 2 glyphs, not copied assets). Unknown ids stay errors.
fn framework_drawable(res_id: u32) -> Option<Drawable> {
    if let Some(icon) = platform_icon::platform_icon(res_id) {
        return Some(Drawable::Image(icon));
    }
    // Common Android 2 framework drawables as solid/selector colors
    // matching Froyo defaults (own values, not copied assets).
    match res_id {
        0x0106_000b => return Some(Drawable::Color(0xff00_0000)), // list_selector_background base
        0x0108_0279 | 0x0108_02a1 | 0x0108_02a2 => {
            // progress indeterminate spinner ring
            let size = 32usize;
            let mut pixels = vec![0u32; size*size];
            for i in 0..12 {
                let a = i as f32 * std::f32::consts::TAU / 12.0;
                let cx = 16 + (a.cos()*11.0) as i32;
                let cy = 16 + (a.sin()*11.0) as i32;
                let alpha = 60 + i as u32 * 195 / 11;
                for dy in -2..=2 { for dx in -2..=2 {
                    let x = cx+dx; let y = cy+dy;
                    if x>=0 && y>=0 && (x as usize)<size && (y as usize)<size {
                        pixels[y as usize*size+x as usize] = (alpha<<24)|0x00ff_ffff;
                    }
                }}
            }
            return Some(Drawable::Image(GuiImage{width:size,height:size,pixels,nine_patch:false, shape: None}));
        }
        _ => {}
    }
    if res_id != 0x0108_004f {
        return None;
    }
    let size = 32usize;
    let mut pixels = vec![0u32; size * size];
    let ink = 0xffff_ffffu32;
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            // Ring centered (13,13) r=8..11, handle to (27,27).
            let dx = x - 13;
            let dy = y - 13;
            let dist2 = dx * dx + dy * dy;
            let ring = (64..=121).contains(&dist2);
            let handle = x >= 19 && y >= 19 && (x - y).abs() <= 2 && x <= 28;
            if ring || handle {
                pixels[y as usize * size + x as usize] = ink;
            }
        }
    }
    Some(Drawable::Image(GuiImage { nine_patch: false,
        width: size,
        height: size,
        pixels, shape: None
    }))
}

/// android.R.attr id -> attribute name for the attributes the
/// generic inflater understands (ids from AOSP R.attr, stable
/// since Android 2). Unknown ids return None.
fn android_attr_name(id: u32) -> Option<&'static str> {
    Some(match id {
        0x0101_0034 => "textAppearance",
        0x0101_0095 => "textSize",
        0x0101_0096 => "typeface",
        0x0101_0097 => "textStyle",
        0x0101_0098 => "textColor",
        0x0101_00ab => "ellipsize",
        0x0101_03ac => "fontFamily",
        0x0101_00af => "gravity",
        0x0101_03b1 => "textAlignment",
        0x0101_00b3 => "layout_gravity",
        0x0101_00c4 => "orientation",
        0x0101_00d0 => "id",
        0x0101_00d1 => "tag",
        0x0101_00d4 => "background",
        0x0101_00d5 => "padding",
        0x0101_00d6 => "paddingLeft",
        0x0101_00d7 => "paddingTop",
        0x0101_00d8 => "paddingRight",
        0x0101_00d9 => "paddingBottom",
        0x0101_00da => "focusable",
        0x0101_00dc => "visibility",
        0x0101_00e5 => "clickable",
        0x0101_00f2 => "layout",
        0x0101_00f3 => "inflatedId",
        0x0101_00f4 => "layout_width",
        0x0101_00f5 => "layout_height",
        0x0101_00f6 => "layout_margin",
        0x0101_00f7 => "layout_marginLeft",
        0x0101_00f8 => "layout_marginTop",
        0x0101_00f9 => "layout_marginRight",
        0x0101_00fa => "layout_marginBottom",
        0x0101_0106 => "checked",
        0x0101_0118 => "numColumns",
        0x0101_0119 => "src",
        0x0101_0102 => "dial",
        0x0101_0103 => "hand_hour",
        0x0101_0104 => "hand_minute",
        0x0101_013f => "minWidth",
        0x0101_0140 => "minHeight",
        0x0101_0149 => "stretchColumns",
        0x0101_014a => "shrinkColumns",
        0x0101_014d => "layout_span",
        0x0101_014f => "text",
        0x0101_0150 => "hint",
        0x0101_0153 => "maxLines",
        0x0101_015d => "singleLine",
        0x0101_017f => "layout_x",
        0x0101_0180 => "layout_y",
        0x0101_0181 => "layout_weight",
        0x0101_0182 => "layout_toLeftOf",
        0x0101_0183 => "layout_toRightOf",
        0x0101_0184 => "layout_above",
        0x0101_0185 => "layout_below",
        0x0101_0187 => "layout_alignLeft",
        0x0101_0188 => "layout_alignTop",
        0x0101_0189 => "layout_alignRight",
        0x0101_018a => "layout_alignBottom",
        0x0101_018b => "layout_alignParentLeft",
        0x0101_018c => "layout_alignParentTop",
        0x0101_018d => "layout_alignParentRight",
        0x0101_018e => "layout_alignParentBottom",
        0x0101_018f => "layout_centerInParent",
        0x0101_0190 => "layout_centerHorizontal",
        0x0101_0191 => "layout_centerVertical",
        // Verified against android.R.attr constant values.
        0x0101_011d => "scaleType",
        0x0101_0129 => "divider",
        0x0101_012a => "dividerHeight",
        0x0101_0101 => "cacheColorHint",
        0x0101_0161 => "shadowColor",
        0x0101_0162 => "shadowDx",
        0x0101_0163 => "shadowDy",
        0x0101_0164 => "shadowRadius",
        0x0101_016f => "drawableLeft",
        0x0101_016d => "drawableTop",
        0x0101_0170 => "drawableRight",
        0x0101_016e => "drawableBottom",
        0x0101_0171 => "drawablePadding",
        0x0101_000e => "enabled",
        0x0101_0154 => "lines",
        0x0101_03b3 => "paddingStart",
        0x0101_03b4 => "paddingEnd",
        0x0101_03b5 => "layout_marginStart",
        0x0101_03b6 => "layout_marginEnd",
        0x0101_03b7 => "layout_toStartOf",
        0x0101_03b8 => "layout_toEndOf",
        0x0101_03b9 => "layout_alignStart",
        0x0101_03ba => "layout_alignEnd",
        0x0101_03bb => "layout_alignParentStart",
        0x0101_03bc => "layout_alignParentEnd",
        0x0101_053b => "layout_marginHorizontal",
        0x0101_053c => "layout_marginVertical",
        0x0101_053d => "paddingHorizontal",
        0x0101_053e => "paddingVertical",
        _ => return None,
    })
}

/// stretchColumns/shrinkColumns: "*" (all, stored as -1) or a
/// comma-separated list of column indexes.
fn parse_column_list(attr: &Attribute, pool: &StringPool) -> Vec<i32> {
    let Some(text) = attr.as_string(pool) else {
        return Vec::new();
    };
    if text.trim() == "*" {
        return vec![-1];
    }
    text.split(',')
        .filter_map(|t| t.trim().parse::<i32>().ok())
        .collect()
}

/// Valores públicos de android.R que las apps modernas piden por referencia.
/// Colores de Theme.DeviceDefault.Light, el padre de los temas de las apps.
fn platform_theme_color(attr: u32) -> Option<u32> {
    let night = asteroid_vm::gui::lock_dark();
    // Los de Theme.DeviceDefault (oscuro) o Theme.DeviceDefault.Light.
    let id = match (attr, night) {
        (0x0101_0429 | 0x0101_0038, false) => 0x0106_0076, // system_on_surface_variant_light
        (0x0101_0429 | 0x0101_0038, true) => 0x0106_00a1,
        (0x0101_0435, false) => 0x0106_00ed, // accent_device_default_light
        (0x0101_0435, true) => 0x0106_00ec,
        (0x0101_042c, false) => return Some(0x1f00_0000),
        (0x0101_042c, true) => return Some(0x33ff_ffff),
        _ => return None,
    };
    framework_value(id, night).as_ref().and_then(typed_color)
}

/// `night`: los colores que cambian en modo oscuro (values-night).
fn framework_value(res_id: u32, night: bool) -> Option<TypedValue> {
    type Table = std::collections::HashMap<u32, TypedValue>;
    static DAY: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    static NIGHT: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    let read = |text: &str| -> Table {
        text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
            let mut parts = l.splitn(3, ' ');
            let id = u32::from_str_radix(parts.next()?, 16).ok()?;
            let data_type = u8::from_str_radix(parts.next()?, 16).ok()?;
            let value = parts.next()?;
            Some((id, if data_type == 0x03 {
                TypedValue { density: 0, data_type, data: 0, string: Some(value.to_string()) }
            } else {
                TypedValue { density: 0, data_type, data: u32::from_str_radix(value, 16).ok()?, string: None }
            }))
        }).collect()
    };
    let dark = night.then(|| NIGHT.get_or_init(|| read(include_str!("framework17_noche.txt"))).get(&res_id)).flatten();
    dark.or_else(|| DAY.get_or_init(|| read(include_str!("framework17_values.txt"))).get(&res_id)).cloned()
}

#[cfg(test)]
mod framework_value_tests {
    use super::*;

    #[test]
    fn public_values_have_their_type() {
        let get = |id| framework_value(id, false).unwrap();
        assert_eq!((get(0x0106_000b).data_type, get(0x0106_000b).data), (0x1c, 0xffff_ffff));
        assert_eq!(res::complex_dimension_px(get(0x0105_0000).data, 2.0), 96.0);
        assert_eq!(get(0x0104_000a).string.as_deref(), Some("OK"));
        assert_eq!(get(0x010e_0000).data, 200);
        assert!(framework_value(0x0106_0001, false).is_none());
        // De noche cambian los que tienen versión oscura; el resto, igual.
        let night = |id| framework_value(id, true).unwrap().data;
        assert!(night(0x0106_003b) != get(0x0106_003b).data && night(0x010e_0000) == 200);
    }
}
