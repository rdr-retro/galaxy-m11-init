//! Vector shapes: `<shape>` XML drawables and `GradientDrawable`,
//! drawn at the real size of the view they decorate (rounded corners,
//! strokes and gradients stay crisp at any size, like Android) instead
//! of stretching a pre-rendered bitmap.
//!
//! Semantics follow Android 2.x `GradientDrawable`: the fill and the
//! stroke share the bounds inset by half the stroke width; linear
//! gradients go along one of 8 orientations given by `angle`
//! (multiples of 45, 0 = left→right, 90 = bottom→top); a centre colour
//! sits at `centerX` (or `centerY` when centerX is the default 0.5);
//! radial gradients use `gradientRadius`; rings use the
//! inner-radius/thickness ratios of the width.

use crate::gui::{
    Canvas2D, FillType, GuiImage, PaintData, PaintStyle, PathData, PathEffectKind, RegionOp, Shader,
    ShaderKind, TileMode,
};

#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
    Rect,
    Oval,
    Line,
    Ring {
        inner_radius: Option<f32>,
        inner_radius_ratio: f32,
        thickness: Option<f32>,
        thickness_ratio: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GradientKind {
    Linear,
    Radial,
    Sweep,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GradientSpec {
    pub kind: GradientKind,
    /// start, [center], end.
    pub colors: Vec<u32>,
    pub angle: i32,
    pub center_x: f32,
    pub center_y: f32,
    /// Radial radius in px (or fraction of the smaller side when
    /// `radius_fraction`).
    pub radius: f32,
    pub radius_fraction: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StrokeSpec {
    pub width: f32,
    pub color: u32,
    pub dash_width: f32,
    pub dash_gap: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapeSpec {
    pub kind: ShapeKind,
    pub solid: Option<u32>,
    pub gradient: Option<GradientSpec>,
    /// Corner radii in px: top-left, top-right, bottom-right, bottom-left.
    pub radii: [f32; 4],
    pub stroke: Option<StrokeSpec>,
    /// `<padding>` in px: left, top, right, bottom.
    pub padding: Option<[i32; 4]>,
    /// `<size>` in px (intrinsic size), if declared.
    pub size: Option<(i32, i32)>,
    /// layer-list / inset: drawables (bitmap, nine-patch or shape)
    /// drawn in order at the bounds inset by (left, top, right,
    /// bottom) px. When present the shape fields above are unused.
    pub layers: Vec<([f32; 4], GuiImage)>,
}

impl Default for ShapeSpec {
    fn default() -> Self {
        ShapeSpec {
            kind: ShapeKind::Rect,
            solid: None,
            gradient: None,
            radii: [0.0; 4],
            stroke: None,
            padding: None,
            size: None,
            layers: Vec::new(),
        }
    }
}

/// Round rectangle with one radius per corner (tl, tr, br, bl),
/// clamped so opposite corners never overlap.
pub fn round_rect_path(rect: (f32, f32, f32, f32), radii: [f32; 4]) -> PathData {
    let (l, t, r, b) = rect;
    let (w, h) = ((r - l).max(0.0), (b - t).max(0.0));
    let mut rad = radii.map(|v| v.max(0.0));
    // Android scales all radii down together when they do not fit.
    let mut scale: f32 = 1.0;
    for (a, c, side) in [(0, 1, w), (3, 2, w), (0, 3, h), (1, 2, h)] {
        let sum = rad[a] + rad[c];
        if sum > side && sum > 0.0 {
            scale = scale.min(side / sum);
        }
    }
    if scale < 1.0 {
        for v in &mut rad {
            *v *= scale;
        }
    }
    let [tl, tr, br, bl] = rad;
    let mut p = PathData::new();
    if rad.iter().all(|v| *v <= 0.0) {
        p.add_rect(l, t, r, b, false);
        return p;
    }
    p.move_to(l + tl, t);
    p.line_to(r - tr, t);
    if tr > 0.0 {
        p.arc_to((r - 2.0 * tr, t, r, t + 2.0 * tr), -90.0, 90.0, false);
    }
    p.line_to(r, b - br);
    if br > 0.0 {
        p.arc_to((r - 2.0 * br, b - 2.0 * br, r, b), 0.0, 90.0, false);
    }
    p.line_to(l + bl, b);
    if bl > 0.0 {
        p.arc_to((l, b - 2.0 * bl, l + 2.0 * bl, b), 90.0, 90.0, false);
    }
    p.line_to(l, t + tl);
    if tl > 0.0 {
        p.arc_to((l, t, l + 2.0 * tl, t + 2.0 * tl), 180.0, 90.0, false);
    }
    p.close();
    p
}

impl GradientSpec {
    fn shader(&self, rect: (f32, f32, f32, f32)) -> Option<Shader> {
        let (l, t, r, b) = rect;
        if self.colors.is_empty() {
            return None;
        }
        let positions = if self.colors.len() == 3 {
            let mid = if (self.center_x - 0.5).abs() > f32::EPSILON { self.center_x } else { self.center_y };
            vec![0.0, mid.clamp(0.0, 1.0), 1.0]
        } else {
            Vec::new()
        };
        let colors = self.colors.clone();
        let kind = match self.kind {
            GradientKind::Linear => {
                let ((x0, y0), (x1, y1)) = match self.angle.rem_euclid(360) {
                    0 => ((l, t), (r, t)),       // LEFT_RIGHT
                    45 => ((l, b), (r, t)),      // BL_TR
                    90 => ((l, b), (l, t)),      // BOTTOM_TOP
                    135 => ((r, b), (l, t)),     // BR_TL
                    180 => ((r, t), (l, t)),     // RIGHT_LEFT
                    225 => ((r, t), (l, b)),     // TR_BL
                    315 => ((l, t), (r, b)),     // TL_BR
                    _ => ((l, t), (l, b)),       // 270 TOP_BOTTOM (default)
                };
                ShaderKind::Linear { x0, y0, x1, y1, colors, positions, tile: TileMode::Clamp }
            }
            GradientKind::Radial => {
                let cx = l + (r - l) * self.center_x;
                let cy = t + (b - t) * self.center_y;
                let mut radius = if self.radius_fraction {
                    self.radius * (r - l).min(b - t)
                } else {
                    self.radius
                };
                if radius <= 0.0 {
                    radius = ((r - l).max(b - t) / 2.0).max(1.0);
                }
                ShaderKind::Radial { cx, cy, radius, colors, positions, tile: TileMode::Clamp }
            }
            GradientKind::Sweep => {
                let cx = l + (r - l) * self.center_x;
                let cy = t + (b - t) * self.center_y;
                ShaderKind::Sweep { cx, cy, colors, positions }
            }
        };
        Some(Shader::new(kind))
    }
}

impl ShapeSpec {
    /// Intrinsic size (the `<size>` tag), 0 when undeclared — like
    /// GradientDrawable's -1: the shape takes the view's bounds.
    pub fn intrinsic(&self) -> (usize, usize) {
        self.size.map(|(w, h)| (w.max(0) as usize, h.max(0) as usize)).unwrap_or((0, 0))
    }

    /// An image carrying this shape (pixels rasterised at the
    /// intrinsic size for code that reads pixels; `blit` draws the
    /// vector at the destination size).
    pub fn into_image(self) -> GuiImage {
        let (w, h) = self.intrinsic();
        let mut img = GuiImage::new(w, h, 0);
        if w > 0 && h > 0 {
            self.draw(&mut img, (0, 0, w as i32, h as i32), (0.0, 0.0, w as f32, h as f32));
        }
        img.shape = Some(std::sync::Arc::new(self));
        img
    }

    /// Lo mismo en una pantalla anotada: un rectángulo o un óvalo lisos los
    /// hace la GPU; lo demás se pinta una vez por tamaño y queda de imagen.
    pub(crate) fn record(self: &std::sync::Arc<Self>, fb: &mut crate::gui::Framebuffer, clip: (i32, i32, i32, i32), at: (i32, i32, i32, i32)) {
        let (x, y, w, h) = at;
        let bounds = (x as f32, y as f32, (x + w) as f32, (y + h) as f32);
        if !self.layers.is_empty() {
            for (ins, img) in &self.layers {
                let (l, t) = ((bounds.0 + ins[0]).round() as i32, (bounds.1 + ins[1]).round() as i32);
                let (r, b) = ((bounds.2 - ins[2]).round() as i32, (bounds.3 - ins[3]).round() as i32);
                img.blit(fb, clip, l, t, r - l, b - t);
            }
            return;
        }
        let even = self.radii.iter().all(|r| *r == self.radii[0]);
        let circle = matches!(self.kind, ShapeKind::Oval) && w == h;
        if self.gradient.is_none() && self.stroke.is_none() && (circle || matches!(self.kind, ShapeKind::Rect) && even) {
            let rad = if circle { w as f32 / 2.0 } else { self.radii[0] };
            fb.rec_round(clip, bounds, rad, self.solid.unwrap_or(0));
            return;
        }
        // Algo enorme (contenido desplazable) se pinta solo por donde se ve.
        const BIG: i64 = 4 << 20;
        let whole = (0, 0, fb.width as i32, fb.height as i32);
        let seen = (x.max(clip.0).max(0), y.max(clip.1).max(0), (x + w).min(clip.0 + clip.2).min(whole.2), (y + h).min(clip.1 + clip.3).min(whole.3));
        if seen.0 >= seen.2 || seen.1 >= seen.3 { return; }
        let ptr = std::sync::Arc::as_ptr(self) as usize;
        if w as i64 * h as i64 > BIG {
            let part = (seen.0, seen.1, seen.2 - seen.0, seen.3 - seen.1);
            return fb.picture_alive(crate::record::key(&(ptr, w, h, x - part.0, y - part.1)), part, Some(self), |img, dx, dy| {
                self.draw(img, (0, 0, part.2, part.3), (bounds.0 + dx, bounds.1 + dy, bounds.2 + dx, bounds.3 + dy));
            });
        }
        let tex = fb.shape_texture(crate::record::key(&(ptr, w, h)), self, (w, h));
        fb.rec_image(tex, clip, at);
    }

    /// Draw into `target` within `bounds` (px), clipped to `clip`
    /// (x, y, w, h).
    pub fn draw(&self, target: &mut GuiImage, clip: (i32, i32, i32, i32), bounds: (f32, f32, f32, f32)) {
        if !self.layers.is_empty() {
            let mut fb = crate::gui::Framebuffer {
                width: target.width,
                height: target.height,
                pixels: std::mem::take(&mut target.pixels), rec: None,
            };
            for (ins, img) in &self.layers {
                let (l, t) = ((bounds.0 + ins[0]).round() as i32, (bounds.1 + ins[1]).round() as i32);
                let (r, b) = ((bounds.2 - ins[2]).round() as i32, (bounds.3 - ins[3]).round() as i32);
                img.blit(&mut fb, clip, l, t, r - l, b - t);
            }
            target.pixels = fb.pixels;
            return;
        }
        let mut canvas = Canvas2D::new();
        canvas.clip_rect(
            clip.0 as f32,
            clip.1 as f32,
            (clip.0 + clip.2) as f32,
            (clip.1 + clip.3) as f32,
            RegionOp::Intersect,
        );
        let half = self.stroke.as_ref().map(|s| s.width / 2.0).unwrap_or(0.0);
        let (l, t, r, b) = bounds;
        let rect = (l + half, t + half, r - half, b - half);
        if rect.2 <= rect.0 && rect.3 <= rect.1 && !matches!(self.kind, ShapeKind::Line) {
            return;
        }
        let mut fill = PaintData { anti_alias: true, ..PaintData::default() };
        let has_fill = if let Some(g) = &self.gradient {
            fill.color = 0xff00_0000;
            fill.shader = g.shader(rect);
            fill.shader.is_some()
        } else if let Some(c) = self.solid {
            fill.color = c;
            c >> 24 != 0
        } else {
            false
        };
        let stroke_paint = self.stroke.as_ref().filter(|s| s.width > 0.0 && s.color >> 24 != 0).map(|s| {
            let mut p = PaintData {
                anti_alias: true,
                color: s.color,
                style: PaintStyle::Stroke,
                stroke_width: s.width,
                ..PaintData::default()
            };
            if s.dash_width > 0.0 {
                p.path_effect = Some(PathEffectKind::Dash { intervals: vec![s.dash_width, s.dash_gap.max(0.0)], phase: 0.0 });
            }
            p
        });
        match &self.kind {
            ShapeKind::Rect | ShapeKind::Oval => {
                let path = if matches!(self.kind, ShapeKind::Oval) {
                    let mut p = PathData::new();
                    p.add_oval(rect, false);
                    p
                } else {
                    round_rect_path(rect, self.radii)
                };
                if has_fill {
                    canvas.draw_path(target, &path, &fill);
                }
                if let Some(sp) = &stroke_paint {
                    canvas.draw_path(target, &path, sp);
                }
            }
            ShapeKind::Line => {
                if let Some(sp) = &stroke_paint {
                    let y = (t + b) / 2.0;
                    let mut p = PathData::new();
                    p.move_to(l, y);
                    p.line_to(r, y);
                    canvas.draw_path(target, &p, sp);
                }
            }
            ShapeKind::Ring { inner_radius, inner_radius_ratio, thickness, thickness_ratio } => {
                let w = r - l;
                let thick = thickness.unwrap_or(w / thickness_ratio.max(0.01));
                let inner = inner_radius.unwrap_or(w / inner_radius_ratio.max(0.01));
                let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
                let mut p = PathData::new();
                p.add_circle(cx, cy, inner + thick, false);
                p.add_circle(cx, cy, inner, true);
                p.fill_type = FillType::EvenOdd;
                if has_fill {
                    canvas.draw_path(target, &p, &fill);
                }
                if let Some(sp) = &stroke_paint {
                    canvas.draw_path(target, &p, sp);
                }
            }
        }
    }
}

impl GuiImage {
    /// Content padding of a `<shape>` (its `<padding>` tag).
    pub fn shape_padding(&self) -> Option<[i32; 4]> {
        self.shape.as_ref().and_then(|s| s.padding)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(img: &GuiImage, x: usize, y: usize) -> u32 {
        img.pixels[y * img.width + x]
    }

    #[test]
    fn rounded_rect_corners_stay_round_at_any_size() {
        let spec = ShapeSpec { solid: Some(0xff00_00ff), radii: [10.0; 4], ..ShapeSpec::default() };
        for (w, h) in [(40usize, 40usize), (400, 60)] {
            let mut img = GuiImage::new(w, h, 0);
            spec.draw(&mut img, (0, 0, w as i32, h as i32), (0.0, 0.0, w as f32, h as f32));
            assert_eq!(px(&img, 0, 0) >> 24, 0, "corner must be transparent at {w}x{h}");
            assert_eq!(px(&img, w / 2, h / 2), 0xff00_00ff);
            // Straight edge right next to the corner arc is filled.
            assert_eq!(px(&img, 12, 0) >> 24, 0xff);
            assert_eq!(px(&img, w - 1, h / 2) >> 24, 0xff);
        }
    }

    #[test]
    fn stroke_is_one_width_on_every_side() {
        let spec = ShapeSpec {
            solid: Some(0xffff_ffff),
            stroke: Some(StrokeSpec { width: 2.0, color: 0xff00_0000, dash_width: 0.0, dash_gap: 0.0 }),
            ..ShapeSpec::default()
        };
        let mut img = GuiImage::new(300, 50, 0);
        spec.draw(&mut img, (0, 0, 300, 50), (0.0, 0.0, 300.0, 50.0));
        assert_eq!(px(&img, 150, 0), 0xff00_0000);
        assert_eq!(px(&img, 150, 2), 0xffff_ffff);
        assert_eq!(px(&img, 0, 25), 0xff00_0000);
        assert_eq!(px(&img, 2, 25), 0xffff_ffff);
        assert_eq!(px(&img, 299, 25), 0xff00_0000);
    }

    #[test]
    fn linear_gradient_follows_angle() {
        let g = |angle| ShapeSpec {
            gradient: Some(GradientSpec {
                kind: GradientKind::Linear,
                colors: vec![0xffff_0000, 0xff00_00ff],
                angle,
                center_x: 0.5,
                center_y: 0.5,
                radius: 0.0,
                radius_fraction: false,
            }),
            ..ShapeSpec::default()
        };
        let mut img = GuiImage::new(100, 100, 0);
        g(270).draw(&mut img, (0, 0, 100, 100), (0.0, 0.0, 100.0, 100.0));
        assert!(px(&img, 50, 1) >> 16 & 0xff > 200, "top is start colour");
        assert!(px(&img, 50, 98) & 0xff > 200, "bottom is end colour");
        let mut img = GuiImage::new(100, 100, 0);
        g(0).draw(&mut img, (0, 0, 100, 100), (0.0, 0.0, 100.0, 100.0));
        assert!(px(&img, 1, 50) >> 16 & 0xff > 200, "left is start colour");
        assert!(px(&img, 98, 50) & 0xff > 200, "right is end colour");
    }

    #[test]
    fn oval_and_per_corner_radii() {
        let oval = ShapeSpec { kind: ShapeKind::Oval, solid: Some(0xff00_ff00), ..ShapeSpec::default() };
        let mut img = GuiImage::new(50, 50, 0);
        oval.draw(&mut img, (0, 0, 50, 50), (0.0, 0.0, 50.0, 50.0));
        assert_eq!(px(&img, 2, 2) >> 24, 0);
        assert_eq!(px(&img, 25, 25), 0xff00_ff00);
        // Only top corners rounded (tab shape).
        let tab = ShapeSpec { solid: Some(0xff00_ff00), radii: [12.0, 12.0, 0.0, 0.0], ..ShapeSpec::default() };
        let mut img = GuiImage::new(60, 40, 0);
        tab.draw(&mut img, (0, 0, 60, 40), (0.0, 0.0, 60.0, 40.0));
        assert_eq!(px(&img, 0, 0) >> 24, 0);
        assert_eq!(px(&img, 0, 39), 0xff00_ff00);
    }
}
