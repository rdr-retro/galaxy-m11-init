//! Modern drawable formats rendered to plain bitmaps, so launchers and
//! widgets from Android 2 can show them:
//! - WebP files (lossy and lossless),
//! - `<vector>` (VectorDrawable: groups, paths, clip paths, gradients),
//! - `<adaptive-icon>` (API 26): background + foreground layers turned
//!   into a classic 48dp launcher icon.

use super::*;
use tiny_skia::{
    FillRule, GradientStop, LinearGradient, Mask, Paint, PathBuilder, Pixmap, Point,
    RadialGradient, Shader, SpreadMode, Stroke, Transform,
};

/// WebP bytes -> ARGB image.
pub(crate) fn decode_webp(bytes: &[u8]) -> Result<GuiImage, String> {
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("webp: {e}"))?;
    let (w, h) = dec.dimensions();
    let size = dec.output_buffer_size().ok_or("webp: imagen demasiado grande")?;
    let mut buf = vec![0u8; size];
    dec.read_image(&mut buf).map_err(|e| format!("webp: {e}"))?;
    let (w, h) = (w as usize, h as usize);
    let channels = if dec.has_alpha() { 4 } else { 3 };
    let pixels = buf
        .chunks_exact(channels)
        .take(w * h)
        .map(|p| {
            let a = if channels == 4 { p[3] } else { 0xff } as u32;
            (a << 24) | ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32
        })
        .collect();
    Ok(GuiImage { width: w, height: h, pixels, nine_patch: false, shape: None })
}

/// Premultiplied RGBA pixmap -> straight ARGB image.
fn pixmap_to_image(pix: &Pixmap) -> GuiImage {
    let pixels = pix
        .pixels()
        .iter()
        .map(|p| {
            let c = p.demultiply();
            ((c.alpha() as u32) << 24) | ((c.red() as u32) << 16) | ((c.green() as u32) << 8) | c.blue() as u32
        })
        .collect();
    GuiImage { width: pix.width() as usize, height: pix.height() as usize, pixels, nine_patch: false, shape: None }
}

fn argb_color(c: u32, alpha: f32) -> tiny_skia::Color {
    let a = ((c >> 24) & 0xff) as f32 / 255.0 * alpha.clamp(0.0, 1.0);
    tiny_skia::Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, (a * 255.0).round() as u8)
}

/// Fill of a vector path: flat color or gradient (`<gradient>` XML
/// reached through a reference, also how aapt compiles inline
/// `<aapt:attr>` gradients).
enum VecFill {
    Color(u32),
    Gradient(Element),
}

impl ApkResources {
    fn vec_fill(&self, el: &Element, name: &str) -> Option<VecFill> {
        let a = el.attr(name)?;
        if let Some(c) = a.as_color() {
            return Some(VecFill::Color(c));
        }
        let r = a.as_reference()?;
        let v = self.resolve_value(r)?;
        if let Some(c) = typed_color(&v) {
            return Some(VecFill::Color(c));
        }
        let path = v.string?;
        let bytes = self.entry_bytes(&path)?;
        let (root, _) = res::parse_axml(&bytes).ok()?;
        match root.name.as_str() {
            "gradient" => Some(VecFill::Gradient(root)),
            // Color state list: its default (stateless or first) item.
            "selector" => self.color_states(r).into_iter().next().map(|(_, c)| VecFill::Color(c)),
            _ => None,
        }
    }

    fn float_attr(&self, el: &Element, name: &str) -> Option<f32> {
        let a = el.attr(name)?;
        match a.data_type {
            0x04 => Some(f32::from_bits(a.data)),
            0x10 | 0x11 => Some(a.data as i32 as f32),
            0x05 => a.as_dimension_px_density(1.0),
            _ => a.as_reference().and_then(|r| self.resolve_value(r)).and_then(|v| match v.data_type {
                0x04 => Some(f32::from_bits(v.data)),
                0x10 | 0x11 => Some(v.data as i32 as f32),
                0x05 => Some(res::complex_dimension_px(v.data, 1.0)),
                _ => None,
            }),
        }
    }

    pub(super) fn string_attr(&self, el: &Element, name: &str, pool: &StringPool) -> Option<String> {
        let a = el.attr(name)?;
        a.as_string(pool)
            .or_else(|| a.raw_value.clone())
            .or_else(|| a.as_reference().and_then(|r| self.resolve_value(r)).and_then(|v| v.string))
    }

    fn gradient_shader(&self, g: &Element, alpha: f32) -> Option<Shader<'static>> {
        let col = |n: &str| self.attr_color(g, n);
        let mut stops: Vec<GradientStop> = Vec::new();
        for item in g.children.iter().filter(|c| c.name == "item") {
            let off = self.float_attr(item, "offset").unwrap_or(0.0);
            if let Some(c) = self.attr_color(item, "color") {
                stops.push(GradientStop::new(off, argb_color(c, alpha)));
            }
        }
        if stops.is_empty() {
            let start = col("startColor").unwrap_or(0);
            let end = col("endColor").unwrap_or(0);
            stops.push(GradientStop::new(0.0, argb_color(start, alpha)));
            if let Some(c) = col("centerColor") {
                stops.push(GradientStop::new(0.5, argb_color(c, alpha)));
            }
            stops.push(GradientStop::new(1.0, argb_color(end, alpha)));
        }
        let f = |n: &str| self.float_attr(g, n).unwrap_or(0.0);
        let mode = match g.attr("tileMode").and_then(|a| a.as_int()).unwrap_or(0) {
            1 => SpreadMode::Repeat,
            2 => SpreadMode::Reflect,
            _ => SpreadMode::Pad,
        };
        match g.attr("type").and_then(|a| a.as_int()).unwrap_or(0) {
            1 => RadialGradient::new(
                Point::from_xy(f("centerX"), f("centerY")),
                Point::from_xy(f("centerX"), f("centerY")),
                f("gradientRadius").max(0.01),
                stops,
                mode,
                Transform::identity(),
            ),
            // Sweep gradients have no tiny-skia shader: linear fallback
            // across the bounds keeps the colours.
            _ => LinearGradient::new(
                Point::from_xy(f("startX"), f("startY")),
                Point::from_xy(f("endX"), f("endY")),
                stops,
                mode,
                Transform::identity(),
            ),
        }
    }

    /// `<vector>` root -> image at its intrinsic size (dp * density).
    pub(crate) fn vector_image(&self, root: &Element, pool: &StringPool) -> Option<GuiImage> {
        let w = self.attr_dim(root, "width")?.max(1.0);
        let h = self.attr_dim(root, "height")?.max(1.0);
        self.vector_image_sized(root, pool, w.round() as u32, h.round() as u32)
    }

    pub(crate) fn vector_image_sized(&self, root: &Element, pool: &StringPool, pw: u32, ph: u32) -> Option<GuiImage> {
        let vw = self.float_attr(root, "viewportWidth").filter(|v| *v > 0.0)?;
        let vh = self.float_attr(root, "viewportHeight").filter(|v| *v > 0.0)?;
        let mut pix = Pixmap::new(pw.max(1), ph.max(1))?;
        let base = Transform::from_scale(pw as f32 / vw, ph as f32 / vh);
        self.vector_children(&root.children, base, &mut pix, None, pool, 0);
        let mut img = pixmap_to_image(&pix);
        let alpha = self.float_attr(root, "alpha").unwrap_or(1.0).clamp(0.0, 1.0);
        let tint = self.attr_color(root, "tint");
        if tint.is_some() || alpha < 1.0 {
            for p in img.pixels.iter_mut() {
                let mut a = ((*p >> 24) as f32 * alpha) as u32;
                let rgb = match tint {
                    // SRC_IN (default tint mode): tint colour, shape alpha.
                    Some(t) => {
                        a = a * (t >> 24) / 255;
                        t & 0x00ff_ffff
                    }
                    None => *p & 0x00ff_ffff,
                };
                *p = (a.min(255) << 24) | rgb;
            }
        }
        Some(img)
    }

    fn vector_children(
        &self,
        children: &[Element],
        tf: Transform,
        pix: &mut Pixmap,
        clip: Option<&Mask>,
        pool: &StringPool,
        depth: usize,
    ) {
        if depth > 32 {
            return;
        }
        let mut clip_mask: Option<Mask> = clip.cloned();
        for el in children {
            match el.name.as_str() {
                "group" => {
                    let f = |n: &str, d: f32| self.float_attr(el, n).unwrap_or(d);
                    let (px, py) = (f("pivotX", 0.0), f("pivotY", 0.0));
                    let local = Transform::from_translate(-px, -py)
                        .post_scale(f("scaleX", 1.0), f("scaleY", 1.0))
                        .post_concat(Transform::from_rotate(f("rotation", 0.0)))
                        .post_translate(f("translateX", 0.0) + px, f("translateY", 0.0) + py);
                    self.vector_children(&el.children, tf.pre_concat(local), pix, clip_mask.as_ref(), pool, depth + 1);
                }
                "clip-path" => {
                    let Some(data) = self.string_attr(el, "pathData", pool) else { continue };
                    let Some(path) = parse_path_data(&data) else { continue };
                    match clip_mask.as_mut() {
                        Some(m) => m.intersect_path(&path, FillRule::Winding, true, tf),
                        None => {
                            if let Some(mut m) = Mask::new(pix.width(), pix.height()) {
                                m.fill_path(&path, FillRule::Winding, true, tf);
                                clip_mask = Some(m);
                            }
                        }
                    }
                }
                "path" => {
                    let Some(data) = self.string_attr(el, "pathData", pool) else { continue };
                    let Some(path) = parse_path_data(&data) else { continue };
                    let rule = if el.attr("fillType").and_then(|a| a.as_int()) == Some(1) {
                        FillRule::EvenOdd
                    } else {
                        FillRule::Winding
                    };
                    if let Some(fill) = self.vec_fill(el, "fillColor") {
                        let alpha = self.float_attr(el, "fillAlpha").unwrap_or(1.0);
                        if let Some(paint) = self.vec_paint(fill, alpha) {
                            pix.fill_path(&path, &paint, rule, tf, clip_mask.as_ref());
                        }
                    }
                    if let Some(fill) = self.vec_fill(el, "strokeColor") {
                        let width = self.float_attr(el, "strokeWidth").unwrap_or(0.0);
                        if width > 0.0 {
                            let alpha = self.float_attr(el, "strokeAlpha").unwrap_or(1.0);
                            if let Some(paint) = self.vec_paint(fill, alpha) {
                                let mut stroke = Stroke { width, ..Default::default() };
                                stroke.line_cap = match el.attr("strokeLineCap").and_then(|a| a.as_int()) {
                                    Some(1) => tiny_skia::LineCap::Round,
                                    Some(2) => tiny_skia::LineCap::Square,
                                    _ => tiny_skia::LineCap::Butt,
                                };
                                stroke.line_join = match el.attr("strokeLineJoin").and_then(|a| a.as_int()) {
                                    Some(1) => tiny_skia::LineJoin::Round,
                                    Some(2) => tiny_skia::LineJoin::Bevel,
                                    _ => tiny_skia::LineJoin::Miter,
                                };
                                if let Some(m) = self.float_attr(el, "strokeMiterLimit") {
                                    stroke.miter_limit = m;
                                }
                                pix.stroke_path(&path, &paint, &stroke, tf, clip_mask.as_ref());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn vec_paint(&self, fill: VecFill, alpha: f32) -> Option<Paint<'static>> {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        match fill {
            VecFill::Color(c) => {
                if c >> 24 == 0 {
                    return None;
                }
                paint.set_color(argb_color(c, alpha));
            }
            VecFill::Gradient(g) => paint.shader = self.gradient_shader(&g, alpha)?,
        }
        Some(paint)
    }

    /// Layer of an adaptive icon (`<background>`/`<foreground>`)
    /// rendered to `size`x`size`: drawable= reference or inline child
    /// (`<inset>` with fraction insets, `<vector>`, ...).
    fn adaptive_layer(&self, layer: &Element, pool: &StringPool, path: &str, size: u32) -> Option<GuiImage> {
        let render_ref = |r: u32, s: u32| -> Option<GuiImage> {
            if let Some(v) = self.resolve_value(r) {
                if let Some(c) = typed_color(&v) {
                    return Some(GuiImage::new(s as usize, s as usize, c));
                }
                if let Some(p) = v.string.as_deref().filter(|p| p.ends_with(".xml")) {
                    if let Some((root, pool)) = self.entry_bytes(p).and_then(|b| res::parse_axml(&b).ok()) {
                        if root.name == "vector" {
                            return self.vector_image_sized(&root, &pool, s, s);
                        }
                    }
                }
            }
            let img = self.drawable(r).ok().and_then(|d| self.drawable_as_image(d))?;
            Some(img.resized(s as usize, s as usize))
        };
        if let Some(r) = layer.attr("drawable").and_then(|a| a.as_reference()) {
            return render_ref(r, size);
        }
        let child = layer.children.first()?;
        match child.name.as_str() {
            "inset" => {
                // Fraction insets (aapt "1%") or dimensions, all sides.
                let frac = |n: &str| -> f32 {
                    match self.attr_float(child, n) {
                        Some((v, true)) => v * size as f32,
                        Some((v, false)) => v,
                        None => 0.0,
                    }
                };
                let all = frac("inset");
                let ins = [
                    child.attr("insetLeft").map(|_| frac("insetLeft")).unwrap_or(all),
                    child.attr("insetTop").map(|_| frac("insetTop")).unwrap_or(all),
                    child.attr("insetRight").map(|_| frac("insetRight")).unwrap_or(all),
                    child.attr("insetBottom").map(|_| frac("insetBottom")).unwrap_or(all),
                ];
                let iw = (size as f32 - ins[0] - ins[2]).round().max(1.0) as u32;
                let ih = (size as f32 - ins[1] - ins[3]).round().max(1.0) as u32;
                let inner = match child.attr("drawable").and_then(|a| a.as_reference()) {
                    Some(r) => render_ref(r, iw.max(ih))?.resized(iw as usize, ih as usize),
                    None => {
                        let g = child.children.first()?;
                        if g.name == "vector" {
                            self.vector_image_sized(g, pool, iw, ih)?
                        } else {
                            self.drawable_xml(g, pool, path).ok().and_then(|d| self.drawable_as_image(d))?
                                .resized(iw as usize, ih as usize)
                        }
                    }
                };
                let mut out = GuiImage::new(size as usize, size as usize, 0);
                blend_into(&mut out, &inner, ins[0].round() as i64, ins[1].round() as i64);
                Some(out)
            }
            "vector" => self.vector_image_sized(child, pool, size, size),
            _ => self
                .drawable_xml(child, pool, path)
                .ok()
                .and_then(|d| self.drawable_as_image(d))
                .map(|i| i.resized(size as usize, size as usize)),
        }
    }

    /// `<adaptive-icon>` -> classic launcher icon (48dp). Layers are
    /// 108dp; the visible part is the central 72dp, cut with a rounded
    /// square mask like a launcher would, then placed in the 48dp
    /// canvas with the small margin legacy icons have.
    pub(crate) fn adaptive_icon(&self, root: &Element, pool: &StringPool, path: &str) -> Option<GuiImage> {
        let out_size = self.dp(48.0).max(16) as u32;
        let content = (out_size as f32 * 44.0 / 48.0).round() as u32;
        // Layers rendered so that their central 72/108 fills `content`.
        let layer_size = (content as f32 * 108.0 / 72.0).round() as u32;
        let mut full = GuiImage::new(layer_size as usize, layer_size as usize, 0);
        let mut any = false;
        for name in ["background", "foreground"] {
            if let Some(layer) = root.children.iter().find(|c| c.name == name) {
                if let Some(img) = self.adaptive_layer(layer, pool, path, layer_size) {
                    blend_into(&mut full, &img, 0, 0);
                    any = true;
                }
            }
        }
        if !any {
            return None;
        }
        let off = ((layer_size - content) / 2) as usize;
        let mut out = GuiImage::new(out_size as usize, out_size as usize, 0);
        let pad = ((out_size - content) / 2) as usize;
        let radius = content as f32 * 0.24;
        for y in 0..content as usize {
            for x in 0..content as usize {
                let src = full.pixels[(y + off) * full.width + (x + off)];
                let cov = rounded_rect_coverage(x as f32 + 0.5, y as f32 + 0.5, content as f32, radius);
                if cov <= 0.0 {
                    continue;
                }
                let a = ((src >> 24) as f32 * cov).round() as u32;
                out.pixels[(y + pad) * out.width + (x + pad)] = (a << 24) | (src & 0x00ff_ffff);
            }
        }
        Some(out)
    }
}

/// Anti-aliased coverage of a rounded square of side `size`.
fn rounded_rect_coverage(x: f32, y: f32, size: f32, r: f32) -> f32 {
    let cx = if x < r { r - x } else if x > size - r { x - (size - r) } else { 0.0 };
    let cy = if y < r { r - y } else if y > size - r { y - (size - r) } else { 0.0 };
    if cx == 0.0 || cy == 0.0 {
        return 1.0;
    }
    let d = (cx * cx + cy * cy).sqrt();
    (r - d + 0.5).clamp(0.0, 1.0)
}

/// Source-over blend of `src` into `dst` at (ox, oy).
pub(crate) fn blend_into(dst: &mut GuiImage, src: &GuiImage, ox: i64, oy: i64) {
    for y in 0..src.height {
        let dy = oy + y as i64;
        if dy < 0 || dy >= dst.height as i64 {
            continue;
        }
        for x in 0..src.width {
            let dx = ox + x as i64;
            if dx < 0 || dx >= dst.width as i64 {
                continue;
            }
            let s = src.pixels[y * src.width + x];
            let sa = s >> 24;
            if sa == 0 {
                continue;
            }
            let i = dy as usize * dst.width + dx as usize;
            let d = dst.pixels[i];
            if sa == 255 {
                dst.pixels[i] = s;
                continue;
            }
            let da = d >> 24;
            let out_a = sa + da * (255 - sa) / 255;
            if out_a == 0 {
                continue;
            }
            let ch = |sh: u32| {
                let sc = (s >> sh) & 0xff;
                let dc = (d >> sh) & 0xff;
                ((sc * sa + dc * da * (255 - sa) / 255) / out_a).min(255)
            };
            dst.pixels[i] = (out_a << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0);
        }
    }
}

/// SVG/VectorDrawable path data -> tiny-skia path.
pub(crate) fn parse_path_data(d: &str) -> Option<tiny_skia::Path> {
    let b = d.as_bytes();
    let mut i = 0usize;
    let mut pb = PathBuilder::new();
    let (mut cx, mut cy) = (0f32, 0f32);
    let (mut sx, mut sy) = (0f32, 0f32);
    // Last control point for S/T reflection.
    let (mut lcx, mut lcy) = (0f32, 0f32);
    let mut last_cmd = b' ';
    let mut cmd = b' ';
    let skip_sep = |i: &mut usize| {
        while *i < b.len() && (b[*i].is_ascii_whitespace() || b[*i] == b',') {
            *i += 1;
        }
    };
    let number = |i: &mut usize| -> Option<f32> {
        skip_sep(i);
        let start = *i;
        if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
            *i += 1;
        }
        let mut dot = false;
        let mut digits = false;
        while *i < b.len() {
            let c = b[*i];
            if c.is_ascii_digit() {
                digits = true;
                *i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                *i += 1;
            } else if (c == b'e' || c == b'E') && digits {
                *i += 1;
                if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
                    *i += 1;
                }
            } else {
                break;
            }
        }
        if !digits {
            *i = start;
            return None;
        }
        d[start..*i].parse().ok()
    };
    let flag = |i: &mut usize| -> Option<bool> {
        skip_sep(i);
        let c = *b.get(*i)?;
        if c == b'0' || c == b'1' {
            *i += 1;
            Some(c == b'1')
        } else {
            None
        }
    };
    let mut open = false;
    loop {
        skip_sep(&mut i);
        if i >= b.len() {
            break;
        }
        if b[i].is_ascii_alphabetic() {
            cmd = b[i];
            i += 1;
        } else if cmd == b' ' {
            return None;
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            b'Z' => {
                if open {
                    pb.close();
                }
                cx = sx;
                cy = sy;
                open = false;
                last_cmd = b'Z';
                // Z takes no arguments: next token must be a command.
                skip_sep(&mut i);
                if i < b.len() && !b[i].is_ascii_alphabetic() {
                    cmd = if rel { b'l' } else { b'L' };
                }
                continue;
            }
            b'M' => {
                let x = number(&mut i)? + ox;
                let y = number(&mut i)? + oy;
                pb.move_to(x, y);
                open = true;
                cx = x;
                cy = y;
                sx = x;
                sy = y;
                // Further pairs after M are implicit L.
                cmd = if rel { b'l' } else { b'L' };
                last_cmd = b'M';
                continue;
            }
            b'L' => {
                let x = number(&mut i)? + ox;
                let y = number(&mut i)? + oy;
                if !open { pb.move_to(cx, cy); open = true; }
                pb.line_to(x, y);
                cx = x;
                cy = y;
            }
            b'H' => {
                let x = number(&mut i)? + ox;
                if !open { pb.move_to(cx, cy); open = true; }
                pb.line_to(x, cy);
                cx = x;
            }
            b'V' => {
                let y = number(&mut i)? + oy;
                if !open { pb.move_to(cx, cy); open = true; }
                pb.line_to(cx, y);
                cy = y;
            }
            b'C' => {
                let x1 = number(&mut i)? + ox;
                let y1 = number(&mut i)? + oy;
                let x2 = number(&mut i)? + ox;
                let y2 = number(&mut i)? + oy;
                let x = number(&mut i)? + ox;
                let y = number(&mut i)? + oy;
                if !open { pb.move_to(cx, cy); open = true; }
                pb.cubic_to(x1, y1, x2, y2, x, y);
                lcx = x2;
                lcy = y2;
                cx = x;
                cy = y;
            }
            b'S' => {
                let (x1, y1) = if matches!(last_cmd, b'C' | b'S') { (2.0 * cx - lcx, 2.0 * cy - lcy) } else { (cx, cy) };
                let x2 = number(&mut i)? + ox;
                let y2 = number(&mut i)? + oy;
                let x = number(&mut i)? + ox;
                let y = number(&mut i)? + oy;
                if !open { pb.move_to(cx, cy); open = true; }
                pb.cubic_to(x1, y1, x2, y2, x, y);
                lcx = x2;
                lcy = y2;
                cx = x;
                cy = y;
            }
            b'Q' => {
                let x1 = number(&mut i)? + ox;
                let y1 = number(&mut i)? + oy;
                let x = number(&mut i)? + ox;
                let y = number(&mut i)? + oy;
                if !open { pb.move_to(cx, cy); open = true; }
                pb.quad_to(x1, y1, x, y);
                lcx = x1;
                lcy = y1;
                cx = x;
                cy = y;
            }
            b'T' => {
                let (x1, y1) = if matches!(last_cmd, b'Q' | b'T') { (2.0 * cx - lcx, 2.0 * cy - lcy) } else { (cx, cy) };
                let x = number(&mut i)? + ox;
                let y = number(&mut i)? + oy;
                if !open { pb.move_to(cx, cy); open = true; }
                pb.quad_to(x1, y1, x, y);
                lcx = x1;
                lcy = y1;
                cx = x;
                cy = y;
            }
            b'A' => {
                let rx = number(&mut i)?.abs();
                let ry = number(&mut i)?.abs();
                let rot = number(&mut i)?;
                let large = flag(&mut i)?;
                let sweep = flag(&mut i)?;
                let x = number(&mut i)? + ox;
                let y = number(&mut i)? + oy;
                if !open { pb.move_to(cx, cy); open = true; }
                arc_to(&mut pb, cx, cy, rx, ry, rot, large, sweep, x, y);
                cx = x;
                cy = y;
            }
            _ => return None,
        }
        last_cmd = cmd.to_ascii_uppercase();
    }
    pb.finish()
}

/// Endpoint-parameterised elliptical arc as cubic Béziers (SVG F.6).
#[allow(clippy::too_many_arguments)]
fn arc_to(pb: &mut PathBuilder, x1: f32, y1: f32, mut rx: f32, mut ry: f32, rot_deg: f32, large: bool, sweep: bool, x2: f32, y2: f32) {
    if (x1 - x2).abs() < 1e-6 && (y1 - y2).abs() < 1e-6 {
        return;
    }
    if rx < 1e-6 || ry < 1e-6 {
        pb.line_to(x2, y2);
        return;
    }
    let phi = rot_deg.to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx = (x1 - x2) / 2.0;
    let dy = (y1 - y2) / 2.0;
    let x1p = cos_p * dx + sin_p * dy;
    let y1p = -sin_p * dx + cos_p * dy;
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = if den == 0.0 { 0.0 } else { (num / den).max(0.0).sqrt() };
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1p / ry;
    let cyp = -coef * ry * x1p / rx;
    let cx = cos_p * cxp - sin_p * cyp + (x1 + x2) / 2.0;
    let cy = sin_p * cxp + cos_p * cyp + (y1 + y2) / 2.0;
    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let mut a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            a = -a;
        }
        a
    };
    let theta1 = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dtheta = angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }
    let segs = (dtheta.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let delta = dtheta / segs as f32;
    let t = 4.0 / 3.0 * (delta / 4.0).tan();
    let point = |a: f32| -> (f32, f32) {
        let (s, c) = a.sin_cos();
        (cx + rx * c * cos_p - ry * s * sin_p, cy + rx * c * sin_p + ry * s * cos_p)
    };
    let deriv = |a: f32| -> (f32, f32) {
        let (s, c) = a.sin_cos();
        (-rx * s * cos_p - ry * c * sin_p, -rx * s * sin_p + ry * c * cos_p)
    };
    let mut a0 = theta1;
    for _ in 0..segs {
        let a1 = a0 + delta;
        let (p0x, p0y) = point(a0);
        let (p1x, p1y) = point(a1);
        let (d0x, d0y) = deriv(a0);
        let (d1x, d1y) = deriv(a1);
        pb.cubic_to(p0x + t * d0x, p0y + t * d0y, p1x - t * d1x, p1y - t * d1y, p1x, p1y);
        a0 = a1;
    }
}
