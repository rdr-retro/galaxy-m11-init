//! Minimal real GUI for the Android 2.x port (milestone 3): a View
//! tree inflated from a binary layout, measure/layout passes, and a
//! software Canvas over an RGBA framebuffer. Generic Android 2
//! semantics (LinearLayout weights, gravity, padding/margin,
//! visibility), not per-app patches. What is not implemented
//! (RelativeLayout rules beyond parent alignment, nine-patch
//! stretching, animations) is recorded in node warnings / framework
//! log, never faked as drawn.


pub const MATCH_PARENT: i32 = -1;
pub const WRAP_CONTENT: i32 = -2;

// ---- Display density (v13) ----
//
// The view tree stores layout sizes/padding/margins in px (the
// inflater converts dp with the density it was given) and text
// sizes in sp. Everything the GUI itself hardcodes (status bar
// 25dp, shade rows, dialog/menu/keyboard geometry, icon size,
// intrinsic minimums, its own text) is in dp/sp and scaled here
// by the current density. Density 1.0 = mdpi host default
// (320x480); the Galaxy M11 runs 720x1560 at density 2.0
// (320dpi, 360x780dp logical). Thread-local because rendering
// is single-threaded per VM and tests run in parallel threads;
// the VM sets it before every render/click, so no state leaks
// between frames of different densities.
thread_local! {
    static DENSITY: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}
pub fn set_density(d: f32) {
    if d > 0.0 && d.is_finite() {
        DENSITY.with(|c| c.set(d));
    }
}
/// Perfil Android 17 activo: Roboto, textSize = em real y widgets
/// Material (material.rs). Los perfiles antiguos no cambian.
static MODERN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_modern(on: bool) { MODERN.store(on, std::sync::atomic::Ordering::Relaxed); }
pub fn modern() -> bool { MODERN.load(std::sync::atomic::Ordering::Relaxed) }
/// Bits de clave de caché: el mismo tamaño mide distinto en cada perfil.
fn size_key(size: f32) -> u32 { size.to_bits() ^ ((modern() as u32) << 31) ^ FAMILY.with(|f| f.get()) as u32 }

thread_local! {
    /// Familia del texto que se mide o dibuja: 0 sans, 1 serif, 2 monospace,
    /// 3 serif cursiva, 4 sans media (Roboto Medium), 5 Storopia.
    static FAMILY: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Letra del reloj de la pantalla de bloqueo.
pub(crate) const STOROPIA: u8 = 5;

/// Número de familia de un `android:fontFamily` (0: la de por defecto).
pub fn font_family(name: &str) -> u8 {
    match name {
        "serif" => 1,
        "monospace" | "sans-serif-monospace" => 2,
        "sans-serif-medium" => 4,
        "storopia" => STOROPIA,
        _ => 0,
    }
}

pub(crate) struct FamilyScope(u8);
impl FamilyScope {
    pub(crate) fn new(family: u8) -> Self { FamilyScope(FAMILY.with(|f| f.replace(family))) }
}
impl Drop for FamilyScope {
    fn drop(&mut self) { FAMILY.with(|f| f.set(self.0)); }
}

/// Tramo con estilo dentro del texto (índices de carácter).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextRun {
    pub start: usize,
    pub end: usize,
    pub color: Option<u32>,
    pub back: Option<u32>,
    pub bold: bool,
    pub underline: bool,
    pub strike: bool,
    /// Tamaño en px si el span lo cambia.
    pub size: Option<f32>,
    /// Imagen que sustituye al tramo entero (ReplacementSpan).
    pub image: Option<std::sync::Arc<GuiImage>>,
}

pub fn density() -> f32 {
    DENSITY.with(|c| c.get())
}
/// dp -> px at the current density (rounded, Android style).
pub fn dp(v: f32) -> i32 {
    (v * density()).round() as i32
}
/// sp -> px text size at the current density (fontScale 1).
pub fn sp(v: f32) -> f32 {
    v * density()
}
/// Status bar height in px at the current density (25dp).
pub fn status_bar_h() -> i32 {
    dp(STATUS_BAR_H as f32)
}

#[derive(Debug, Clone, PartialEq)]
pub struct GuiImage {
    pub width: usize,
    pub height: usize,
    /// ARGB pixels, row-major.
    pub pixels: Vec<u32>,
    /// True for `.9.png`: the 1px border holds stretch marks and is
    /// not drawn; content stretches in the marked segments.
    pub nine_patch: bool,
    /// Vector shape (`<shape>`/GradientDrawable): drawn at the
    /// destination size by `blit` instead of stretching `pixels`.
    pub shape: Option<std::sync::Arc<crate::shape::ShapeSpec>>,
}

impl GuiImage {
    pub fn new(width: usize, height: usize, fill: u32) -> GuiImage {
        GuiImage { width, height, pixels: vec![fill; width * height], nine_patch: false, shape: None }
    }
    pub fn pixel(&self, x: usize, y: usize) -> u32 {
        if x >= self.width || y >= self.height { 0 } else { self.pixels[y * self.width + x] }
    }
    /// Content padding declared by a nine-patch: black marks on the
    /// right and bottom 1px borders delimit the content box, as in
    /// Android's NinePatchDrawable.getPadding. Returns
    /// [left, top, right, bottom] in px, None for plain images or
    /// nine-patches without padding marks.
    pub fn nine_patch_padding(&self) -> Option<[i32; 4]> {
        if !self.nine_patch || self.width <= 2 || self.height <= 2 {
            return None;
        }
        // Right border marks the vertical content span, bottom
        // border the horizontal one (inner coordinates, border
        // excluded).
        let v: Vec<usize> = (1..self.height - 1)
            .filter(|&y| self.pixel(self.width - 1, y) >> 24 != 0)
            .collect();
        let h: Vec<usize> = (1..self.width - 1)
            .filter(|&x| self.pixel(x, self.height - 1) >> 24 != 0)
            .collect();
        if v.is_empty() && h.is_empty() {
            return None;
        }
        let left = h.first().map(|&x| x as i32 - 1).unwrap_or(0);
        let right = h.last().map(|&x| (self.width - 2 - x) as i32).unwrap_or(0);
        let top = v.first().map(|&y| y as i32 - 1).unwrap_or(0);
        let bottom = v.last().map(|&y| (self.height - 2 - y) as i32).unwrap_or(0);
        Some([left, top, right, bottom])
    }
    /// Bilinear sample at fractional source coordinates, in
    /// premultiplied alpha so transparent neighbours do not bleed
    /// their (meaningless) RGB into edges. Coordinates are pixel
    /// centres: (0,0) is the centre of the first pixel.
    pub fn sample_bilinear(&self, sx: f32, sy: f32) -> u32 {
        if self.width == 0 || self.height == 0 { return 0; }
        let (x0, y0) = (sx.floor(), sy.floor());
        let at = |v: f32, step: i32, max: usize| (v as i32 + step).clamp(0, max as i32 - 1) as usize;
        let (l, r) = (at(x0, 0, self.width), at(x0, 1, self.width));
        let (t, b) = (at(y0, 0, self.height), at(y0, 1, self.height));
        bilinear([self.pixel(l, t), self.pixel(l, b), self.pixel(r, t), self.pixel(r, b)], sx - x0, sy - y0)
    }
    /// Area-averaged sample over a source footprint (for downscaling,
    /// where a single bilinear tap aliases): supersamples the
    /// footprint on a grid and averages premultiplied.
    pub fn sample_area(&self, cx: f32, cy: f32, foot_w: f32, foot_h: f32) -> u32 {
        let nx = (foot_w.ceil() as i32).clamp(1, 4);
        let ny = (foot_h.ceil() as i32).clamp(1, 4);
        if nx == 1 && ny == 1 { return self.sample_bilinear(cx, cy); }
        let mut acc = [0f32; 4];
        for j in 0..ny {
            for i in 0..nx {
                let sx = cx + ((i as f32 + 0.5) / nx as f32 - 0.5) * foot_w;
                let sy = cy + ((j as f32 + 0.5) / ny as f32 - 0.5) * foot_h;
                let p = self.sample_bilinear(sx, sy);
                let a = (p >> 24) & 0xff;
                acc[0] += ((p >> 16) & 0xff) as f32 * a as f32 / 255.0;
                acc[1] += ((p >> 8) & 0xff) as f32 * a as f32 / 255.0;
                acc[2] += (p & 0xff) as f32 * a as f32 / 255.0;
                acc[3] += a as f32;
            }
        }
        let n = (nx * ny) as f32;
        let a = acc[3] / n;
        if a <= 0.5 { return 0; }
        let un = |v: f32| (((v / n) * 255.0 / a).round().clamp(0.0, 255.0)) as u32;
        ((a.round().clamp(0.0, 255.0) as u32) << 24)
            | (un(acc[0]) << 16) | (un(acc[1]) << 8) | un(acc[2])
    }
    /// Resize with bilinear/area filtering (density conversion).
    pub fn resized(&self, w: usize, h: usize) -> GuiImage {
        if w == 0 || h == 0 || (w == self.width && h == self.height) {
            return GuiImage { width: w, height: h, pixels: self.pixels.clone(), nine_patch: self.nine_patch, shape: None };
        }
        let foot_w = self.width as f32 / w as f32;
        let foot_h = self.height as f32 / h as f32;
        let mut pixels = vec![0u32; w * h];
        for y in 0..h {
            for x in 0..w {
                let cx = (x as f32 + 0.5) * foot_w - 0.5;
                let cy = (y as f32 + 0.5) * foot_h - 0.5;
                pixels[y * w + x] = self.sample_area(cx, cy, foot_w, foot_h);
            }
        }
        GuiImage { width: w, height: h, pixels, nine_patch: self.nine_patch, shape: None }
    }
    /// Blit scaled into rect (x,y,w,h) of a framebuffer, alpha-blended,
    /// clipped. Plain images are bilinear/area filtered like Android's
    /// Paint.FILTER_BITMAP_FLAG; nine-patch borders are honoured
    /// segment by segment.
    pub fn blit(&self, fb: &mut Framebuffer, clip: (i32,i32,i32,i32), x: i32, y: i32, w: i32, h: i32) {
        if let Some(shape) = &self.shape {
            // Vector shape: draw at the destination size (corners,
            // strokes and gradients keep their real dimensions).
            if w <= 0 || h <= 0 || fb.width == 0 || fb.height == 0 { return; }
            if fb.recorded() { return shape.record(fb, clip, (x, y, w, h)); }
            let mut target = GuiImage {
                width: fb.width,
                height: fb.height,
                pixels: std::mem::take(&mut fb.pixels),
                nine_patch: false,
                shape: None,
            };
            shape.draw(&mut target, clip, (x as f32, y as f32, (x + w) as f32, (y + h) as f32));
            fb.pixels = target.pixels;
            return;
        }
        if self.width == 0 || self.height == 0 || w <= 0 || h <= 0 { return; }
        // Skip invisible nine-patches before building either stretch map.
        let vx0 = x.max(clip.0).max(0);
        let vy0 = y.max(clip.1).max(0);
        let vx1 = x.saturating_add(w).min(clip.0.saturating_add(clip.2)).min(fb.width as i32);
        let vy1 = y.saturating_add(h).min(clip.1.saturating_add(clip.3)).min(fb.height as i32);
        if vx0 >= vx1 || vy0 >= vy1 { return; }
        if fb.recorded() { return fb.rec_blit(self, clip, (x, y, w, h)); }
        if !self.nine_patch {
            if w as usize == self.width && h as usize == self.height {
                let (width, len) = (fb.width, (vx1 - vx0) as usize);
                in_bands(&mut fb.pixels[vy0 as usize * width..vy1 as usize * width], width, |first, rows| {
                    for (n, row) in rows.chunks_exact_mut(width).enumerate() {
                        let src = ((vy0 - y) as usize + first + n) * self.width + (vx0 - x) as usize;
                        blend_row(&mut row[vx0 as usize..][..len], &self.pixels[src..src + len]);
                    }
                });
                return;
            }
            // Uniform rows/columns (shape gradients rasterise to
            // 96x96 with one colour per row): collapse to a strip
            // and take the fast path below instead of sampling
            // every destination pixel. Checking the source is
            // O(src), sampling was O(dst) with float area taps.
            if self.width > 1
                && self.pixels.chunks_exact(self.width).all(|row| row.iter().all(|&p| p == row[0]))
            {
                let strip = GuiImage {
                    width: 1,
                    height: self.height,
                    pixels: (0..self.height).map(|yy| self.pixels[yy * self.width]).collect(),
                    nine_patch: false,
                    shape: None,
                };
                strip.blit(fb, clip, x, y, w, h);
                return;
            }
            if self.height > 1
                && (0..self.width).all(|xx| (0..self.height).all(|yy| self.pixels[yy * self.width + xx] == self.pixels[xx]))
            {
                let strip = GuiImage {
                    width: self.width,
                    height: 1,
                    pixels: self.pixels[..self.width].to_vec(),
                    nine_patch: false,
                    shape: None,
                };
                strip.blit(fb, clip, x, y, w, h);
                return;
            }
            let foot_w = self.width as f32 / w as f32;
            let foot_h = self.height as f32 / h as f32;
            // Gradient strips (GradientDrawable rasterises to
            // 1x64) and solid 1x1 colours stretched over the whole
            // screen were sampled per pixel: Market 2's welcome
            // tree cost 180 ms/frame on host for 7 nodes, seconds
            // on the M11, freezing touch and the battery charge
            // animation. A 1-wide source has one colour per row:
            // sample once, fill the row slice.
            if self.width == 1 {
                for fy in vy0..vy1 {
                    let cy = ((fy - y) as f32 + 0.5) * foot_h - 0.5;
                    let p = self.sample_area(0.0, cy, foot_w, foot_h);
                    let dst = fy as usize * fb.width + vx0 as usize;
                    blend_row_color(&mut fb.pixels[dst..dst + (vx1 - vx0) as usize], p);
                }
                return;
            }
            if self.height == 1 {
                // One colour per column: sample the row once.
                let cols: Vec<u32> = (vx0..vx1)
                    .map(|fx| {
                        let cx = ((fx - x) as f32 + 0.5) * foot_w - 0.5;
                        self.sample_area(cx, 0.0, foot_w, foot_h)
                    })
                    .collect();
                for fy in vy0..vy1 {
                    fb.blend_span(vx0 as usize, fy as usize, &cols);
                }
                return;
            }
            for fy in vy0..vy1 {
                let cy = ((fy - y) as f32 + 0.5) * foot_h - 0.5;
                for fx in vx0..vx1 {
                    let cx = ((fx - x) as f32 + 0.5) * foot_w - 0.5;
                    fb.blend_pixel(fx, fy, self.sample_area(cx, cy, foot_w, foot_h));
                }
            }
            return;
        }
        let axis_map = |dst_len: i32, src_len: usize, marks: &[bool]| -> Vec<usize> {
            let mut out = Vec::with_capacity(dst_len.max(0) as usize);
            if marks.is_empty() {
                for d in 0..dst_len.max(0) {
                    out.push(((d as usize) * src_len / dst_len.max(1) as usize).min(src_len - 1));
                }
                return out;
            }
            let fixed = marks.iter().filter(|m| !**m).count() as i32;
            let stretch_src = marks.iter().filter(|m| **m).count() as i32;
            let stretch_dst = (dst_len - fixed).max(0);
            let mut sizes: Vec<i32> = marks.iter().map(|m| {
                if *m { if stretch_src > 0 { stretch_dst / stretch_src } else { 0 } } else { 1 }
            }).collect();
            // Remainder goes to the last stretch segment (or last fixed).
            let total: i32 = sizes.iter().sum();
            if total != dst_len {
                if let Some(i) = marks.iter().rposition(|m| *m).or_else(|| marks.len().checked_sub(1)) {
                    sizes[i] = (sizes[i] + (dst_len - total)).max(0);
                }
            }
            for (i, sz) in sizes.iter().enumerate() {
                for _ in 0..*sz { out.push(i); }
            }
            out.truncate(dst_len.max(0) as usize);
            while (out.len() as i32) < dst_len { out.push(src_len - 1); }
            out
        };
        let (x_marks, y_marks): (Vec<bool>, Vec<bool>) = if self.nine_patch && self.width > 2 && self.height > 2 {
            ((1..self.width-1).map(|i| self.pixel(i,0) >> 24 != 0).collect(),
             (1..self.height-1).map(|i| self.pixel(0,i) >> 24 != 0).collect())
        } else { (Vec::new(), Vec::new()) };
        let (src_w, src_h, off) = if x_marks.is_empty() { (self.width, self.height, 0usize) } else { (self.width-2, self.height-2, 1usize) };
        let x_map = axis_map(w, src_w, &x_marks);
        let y_map = axis_map(h, src_h, &y_marks);
        let x_map: Vec<usize> = x_map[(vx0 - x) as usize..(vx1 - x) as usize]
            .iter().map(|&sx| off + sx.min(src_w - 1)).collect();
        // Las filas que se estiran repiten origen: se componen una vez.
        let mut row = vec![0u32; x_map.len()];
        let mut row_y = usize::MAX;
        for fy in vy0..vy1 {
            let sy = off + y_map[(fy - y) as usize].min(src_h-1);
            if sy != row_y {
                let src = &self.pixels[sy * self.width..(sy + 1) * self.width];
                for (d, &sx) in row.iter_mut().zip(&x_map) { *d = src[sx]; }
                row_y = sy;
            }
            fb.blend_span(vx0 as usize, fy as usize, &row);
        }
    }
}

/// One posted notification as the SystemUI of the port draws it.
/// Strings come from the app's Notification object (tickerText and
/// the setLatestEventInfo title/text); nothing is invented here.
#[derive(Debug, Clone, PartialEq)]
pub struct NotificationItem {
    pub app_label: String,
    pub title: String,
    pub text: String,
    pub ticker: String,
    /// Short time label (HH:MM UTC) from Notification.when, "" if 0.
    pub when_label: String,
    pub ongoing: bool,
}

/// Radio/battery state the status bar icons reflect. On the M11
/// the init feeds battery_percent/charging from the real
/// /sys/class/power_supply (v24); host defaults stay declared
/// (75%, full signal/wifi). Graphics never change: only which
/// original Froyo icon is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusBarState {
    pub battery_percent: u8,
    pub charging: bool,
    /// No battery readable: original stat_sys_battery_unknown.
    pub battery_unknown: bool,
    /// GSM signal level 0..=4 (stat_sys_signal_N).
    pub signal_level: u8,
    /// Wifi level 0..=4, None hides the wifi icon like Froyo did
    /// when wifi was off.
    pub wifi_level: Option<u8>,
}

impl Default for StatusBarState {
    fn default() -> Self {
        StatusBarState { battery_percent: 75, charging: false, battery_unknown: false, signal_level: 4, wifi_level: Some(4) }
    }
}

/// One button/item row of a drawn AlertDialog (own Android 2 style
/// drawing; labels come from the app's Builder calls).
#[derive(Debug, Clone, PartialEq)]
pub struct DialogButton { pub label: String, pub which: i32 }

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DialogItem {
    pub title: String,
    pub message: String,
    pub items: Vec<String>,
    pub buttons: Vec<DialogButton>,
    /// ProgressDialog: -1 = not a progress dialog, else 0..=max.
    pub progress: i32,
    pub progress_max: i32,
    pub indeterminate: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DialogHit { Button(usize), Item(usize), Outside }

/// Dialog width in dp (280dp, Froyo phone dialog).
pub const DIALOG_W: i32 = 280;
pub fn dialog_width() -> i32 { dp(DIALOG_W as f32) }
pub fn dialog_height(d: &DialogItem) -> i32 {
    let mut h = dp(16.0);
    if !d.title.is_empty() { h += dp(34.0); }
    if !d.message.is_empty() { h += wrap_text(&d.message, dialog_width() - dp(32.0), sp(15.0), false).len() as i32 * line_height(sp(15.0)) + dp(10.0); }
    h += d.items.len().min(8) as i32 * dp(44.0);
    if d.progress >= 0 || d.indeterminate { h += dp(34.0); }
    if !d.buttons.is_empty() { h += dp(52.0); }
    h.max(dp(90.0))
}
pub fn dialog_rect(width: i32, height: i32, d: &DialogItem) -> (i32,i32,i32,i32) {
    let h = dialog_height(d);
    let dw = dialog_width().min(width);
    ((width - dw) / 2, ((height - h) / 2).max(dp(30.0)), dw, h)
}
pub fn dialog_hit(x: i32, y: i32, width: i32, height: i32, d: &DialogItem) -> DialogHit {
    let (dx, dy, dw, dh) = dialog_rect(width, height, d);
    if x < dx || y < dy || x >= dx + dw || y >= dy + dh { return DialogHit::Outside; }
    // Items area
    let mut cy = dy + dp(16.0);
    if !d.title.is_empty() { cy += dp(34.0); }
    if !d.message.is_empty() { cy += wrap_text(&d.message, dialog_width() - dp(32.0), sp(15.0), false).len() as i32 * line_height(sp(15.0)) + dp(10.0); }
    if !d.items.is_empty() && y >= cy && y < cy + d.items.len().min(8) as i32 * dp(44.0) {
        return DialogHit::Item(((y - cy) / dp(44.0)) as usize);
    }
    if !d.buttons.is_empty() && y >= dy + dh - dp(52.0) {
        let bw = dw / d.buttons.len() as i32;
        let idx = ((x - dx) / bw.max(1)) as usize;
        return DialogHit::Button(idx.min(d.buttons.len() - 1));
    }
    DialogHit::Outside
}

/// Options/context menu panel (classic Android 2 bottom panel).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MenuPanel { pub title: String, pub items: Vec<String> }
/// Menu row height in dp.
pub const MENU_ROW_H: i32 = 52;
pub fn menu_row_h() -> i32 { dp(MENU_ROW_H as f32) }
pub fn menu_height(m: &MenuPanel) -> i32 {
    let rows = (m.items.len() as i32).clamp(1, 6);
    let cols = if m.items.len() > 3 { 3 } else { m.items.len().max(1) as i32 };
    let grid_rows = (m.items.len() as i32 + cols - 1) / cols;
    let _ = rows;
    grid_rows.max(1) * menu_row_h() + if m.title.is_empty() { 0 } else { dp(30.0) }
}
pub fn menu_hit(x: i32, y: i32, width: i32, height: i32, m: &MenuPanel) -> Option<usize> {
    let mh = menu_height(m);
    let top = height - mh;
    if y < top { return None; }
    let mut cy = top;
    if !m.title.is_empty() { cy += dp(30.0); if y < cy { return None; } }
    let cols = if m.items.len() > 3 { 3 } else { m.items.len().max(1) as i32 };
    let col = (x * cols / width.max(1)).min(cols - 1);
    let row = (y - cy) / menu_row_h();
    let idx = (row * cols + col) as usize;
    if idx < m.items.len() { Some(idx) } else { None }
}

/// On-screen keyboard (basic QWERTY, Android 2 style dark keys).
/// Keyboard height in dp.
pub const KEYBOARD_H: i32 = 168;
pub fn keyboard_h() -> i32 { dp(KEYBOARD_H as f32) }
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum KeyHit { Char(char), Backspace, Enter, Space, Hide, Shift, Symbols }

/// Letras, mayúsculas y dos páginas de símbolos.
const KEY_PAGES: [[&str; 4]; 4] = [
    ["1234567890", "qwertyuiop", "asdfghjklñ", "zxcvbnm"],
    ["1234567890", "QWERTYUIOP", "ASDFGHJKLÑ", "ZXCVBNM"],
    ["1234567890", "@#€_&-+()/", "*\"':;!?=%$", ",.<>~^|"],
    ["1234567890", "[]{}\\`´¨·°", "áéíóúüçàè¿", "¡£¥§«»ª"],
];
static KEY_PAGE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Cambia de página tras pulsar `key`. La mayúscula vale para una letra.
pub(crate) fn turn_key_page(key: KeyHit) {
    use std::sync::atomic::Ordering::Relaxed;
    let page = KEY_PAGE.load(Relaxed);
    KEY_PAGE.store(match key {
        KeyHit::Shift => page ^ 1,
        KeyHit::Symbols => if page < 2 { 2 } else { 0 },
        KeyHit::Char(c) if page == 1 && c.is_alphabetic() => 0,
        KeyHit::Hide | KeyHit::Enter => 0,
        _ => page,
    }, Relaxed);
}

/// Las teclas con su sitio, en una pantalla que acaba en `height`.
fn keys(width: i32, height: i32) -> Vec<(KeyHit, String, (i32, i32, i32, i32))> {
    let page = KEY_PAGE.load(std::sync::atomic::Ordering::Relaxed);
    let (top, row_h) = (height - keyboard_h(), keyboard_h() / 5);
    let mut out = Vec::new();
    let mut row = |r: i32, keys: Vec<(KeyHit, String, i32)>| {
        let total: i32 = keys.iter().map(|k| k.2).sum();
        let mut at = 0;
        for (key, label, w) in keys {
            let x = width * at / total;
            at += w;
            out.push((key, label, (x, top + r * row_h, width * at / total - x, row_h)));
        }
    };
    let chars = |s: &str| s.chars().map(|c| (KeyHit::Char(c), c.to_string(), 2)).collect::<Vec<_>>();
    for (r, k) in KEY_PAGES[page][..3].iter().enumerate() { row(r as i32, chars(k)); }
    let shift = ["Aa", "AA", "1/2", "2/2"][page];
    let mut third = vec![(KeyHit::Shift, shift.to_string(), 3)];
    third.extend(chars(KEY_PAGES[page][3]));
    third.push((KeyHit::Backspace, "<x".into(), 3));
    row(3, third);
    row(4, vec![(KeyHit::Hide, "v".into(), 2), (KeyHit::Symbols, if page < 2 { "?123" } else { "abc" }.into(), 3), (KeyHit::Char('@'), "@".into(), 2),
        (KeyHit::Space, String::new(), 7), (KeyHit::Char('.'), ".".into(), 2), (KeyHit::Enter, "Enter".into(), 4)]);
    out
}

pub fn keyboard_hit(x: i32, y: i32, width: i32, height: i32) -> Option<KeyHit> {
    if y < height - keyboard_h() { return None; }
    let y = y.min(height - keyboard_h() + keyboard_h() / 5 * 5 - 1);
    keys(width, height).into_iter().find(|(_, _, (kx, ky, kw, kh))| x >= *kx && x < kx + kw && y >= *ky && y < ky + kh).map(|k| k.0)
}

/// Status bar height in dp. Classic Android 2 is 25dp; Raúl
/// asked for a wider UI bar (v26) with elements in proportion,
/// so 35dp (x1.4) and draw_status_bar scales icons/text to fit.
pub const STATUS_BAR_H: i32 = systemui17::STATUS_BAR_17_DP; // Android 17 SystemUI (was 35dp Froyo-style)
/// Margen lateral de la barra de estado (reloj/operador a la izquierda,
/// batería/wifi/señal a la derecha), también en la pantalla de bloqueo.
/// Raúl, 2026-12-25: con 16-18dp quedaban muy cerca de los bordes.
pub const STATUS_BAR_EDGE_DP: f32 = 28.0;
/// Desplazamiento hacia abajo del contenido de la barra (reloj/operador e
/// iconos), también en la pantalla de bloqueo. Raúl, 2026-12-25: «bajalo
/// un poquito más hacia abajo» tras aprobar el margen lateral, y después
/// «un poco más» dos veces (3dp → 5dp → 6dp; la barra pasó de 28dp a
/// 30dp para que el contenido no toque el borde inferior).
pub const STATUS_BAR_DROP_DP: f32 = 6.0;
pub const SHADE_HEADER_H: i32 = 30;
pub const SHADE_ROW_H: i32 = 58;
pub const SHADE_CLEAR_H: i32 = 38;
pub fn shade_header_h() -> i32 { dp(SHADE_HEADER_H as f32) }
pub fn shade_row_h() -> i32 { dp(SHADE_ROW_H as f32) }
pub fn shade_clear_h() -> i32 { dp(SHADE_CLEAR_H as f32) }

/// Height of the notification shade panel below the status bar.
pub fn shade_height(count: usize) -> i32 {
    let rows = (count.max(1)) as i32 * shade_row_h();
    let clear = if count > 0 { shade_clear_h() } else { 0 };
    shade_header_h() + rows + clear
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShadeHit {
    Row(usize),
    Clear,
    /// Android 17 Quick Settings tile (index into QS_TILE_LABELS).
    Tile(usize),
    /// Brightness slider tapped at this place (0..=255, left to right).
    Brightness(u8),
    Settings,
    Power,
    /// Tema claro u oscuro de la pantalla de bloqueo.
    Theme,
    /// Tap on the dimmed area below the panel: close the shade.
    Close,
}

/// Hit-test the open shade at framebuffer coordinates.
pub fn shade_hit(x: i32, y: i32, width: i32, count: usize) -> Option<ShadeHit> {
    systemui17::shade_hit_17(x, y, width, count)
}

#[allow(dead_code)]
fn shade_hit_android2(x: i32, y: i32, width: i32, count: usize) -> Option<ShadeHit> {
    if y < status_bar_h() {
        return None;
    }
    let panel_h = shade_height(count);
    if y >= status_bar_h() + panel_h {
        return Some(ShadeHit::Close);
    }
    let rows_y = status_bar_h() + shade_header_h();
    if y < rows_y {
        return None; // header: date/carrier area, not clickable
    }
    let rel = y - rows_y;
    let row = (rel / shade_row_h()) as usize;
    if row < count {
        return Some(ShadeHit::Row(row));
    }
    // Clear button, centred, below the rows.
    let clear_y = rows_y + count as i32 * shade_row_h();
    if count > 0 && y >= clear_y && y < clear_y + shade_clear_h() {
        let bw = dp(130.0);
        let bx = (width - bw) / 2;
        if x >= bx && x < bx + bw {
            return Some(ShadeHit::Clear);
        }
        return None;
    }
    None
}


/// Navigation bar (SystemUI of the port, v15): white bar at the
/// bottom with black back / home / recents buttons, like the
/// Galaxy M11 stock bar Raúl asked for (curved arrow, house,
/// overlapping rectangles). It is NOT a system APK: the port has
/// no system-APK/SystemUI process, so it lives here next to the
/// status bar/shade and the host (galaxy-m11-init) enables it.
/// Desde el 2026-12-29 (orden de Raúl) no hay barra: es solo la zona
/// de gestos. La app ocupa toda la pantalla y la línea flota encima.
pub const NAV_BAR_H: i32 = systemui17::NAV_BAR_17_DP;
pub fn nav_bar_h() -> i32 {
    dp(NAV_BAR_H as f32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavButton {
    Back,
    Home,
    /// Classic Android MENU key (KEYCODE_MENU); recent apps open
    /// with a long press on Home.
    Menu,
}

/// Hit-test the navigation bar: three equal zones, back left,
/// home centre, recents right. None above the bar.
pub fn nav_hit(x: i32, y: i32, width: i32, height: i32) -> Option<NavButton> {
    if width<=0 || x<0 || x>=width || y<height-nav_bar_h() || y>=height {return None;}
    Some(NavButton::Home)
}

/// One entry of the recents panel: a real activity the user
/// opened (label/icon from its installed package), most recent
/// first. Tapping it brings that activity back to the front.
#[derive(Debug, Clone, PartialEq)]
pub struct RecentItem {
    pub label: String,
    /// Secondary line: package / activity, as recorded.
    pub detail: String,
    pub icon: Option<GuiImage>,
    pub preview: Option<std::sync::Arc<GuiImage>>,
    /// True for the activity currently in the foreground.
    pub foreground: bool,
}

pub const RECENTS_HEADER_H: i32 = 44;
pub const RECENTS_ROW_H: i32 = 64;
pub fn recents_header_h() -> i32 {
    dp(RECENTS_HEADER_H as f32)
}
pub fn recents_row_h() -> i32 {
    dp(RECENTS_ROW_H as f32)
}
/// Panel height for `count` recents (capped so it never covers
/// the status bar; extra entries are not shown).
pub fn recents_panel_h(count: usize, height: i32) -> i32 {
    let rows = count.clamp(1, 8) as i32;
    let want = recents_header_h() + rows * recents_row_h() + dp(8.0);
    want.min((height - nav_bar_h() - status_bar_h()).max(dp(80.0)))
}
pub fn recents_visible_rows(count: usize, height: i32) -> usize {
    let panel = recents_panel_h(count, height);
    let rows = (panel - recents_header_h() - dp(8.0)) / recents_row_h().max(1);
    (rows.max(0) as usize).min(count)
}

mod charging;
mod keyguard;
mod power_menu;
mod systemui17;
pub use charging::ChargeAnim;
pub use power_menu::{power_menu_hit, PowerAction, PowerMenuHit, PowerPanel, POWER_MENU};
pub use systemui17::{apply_brightness, brightness_position, draw_nav_bar_17, draw_shade_17, draw_shade_17_content, draw_status_bar_17, draw_status_bar_17_glass, parse_path_data, qs_state, set_lock_dark, lock_dark, set_qs_state, shade_layout, QsState, QS_TILES, QS_TILE_LABELS};
#[cfg(test)]
pub(crate) use systemui17::draw_vector;
pub(crate) use systemui17::{fill_round, software_dim};
pub use keyguard::{draw_lock_bar, render_keyguard, Keyguard, KeyguardEvent, LockCard};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RecentsHit {
    Row(usize),
    /// Tap on the dimmed area above the panel: close it.
    Close,
}

/// Hit-test the open recents panel at framebuffer coordinates.
/// The navigation bar itself is not part of the panel (nav_hit
/// wins there, so recents toggles and back/home still work).
pub fn recents_hit(x: i32, y: i32, width: i32, height: i32, count: usize) -> Option<RecentsHit> {
    if y >= height-nav_bar_h() { return None; }
    let n=count.min(3) as i32;
    if n==0 { return Some(RecentsHit::Close); }
    let gap=dp(8.0); let margin=dp(12.0);
    let cw=(width-2*margin-gap*(n-1))/n;
    let top=status_bar_h()+dp(50.0);
    let ch=(height-nav_bar_h()-status_bar_h()-dp(115.0)).max(dp(150.0));
    if y<top || y>=top+ch { return Some(RecentsHit::Close); }
    for i in 0..n { let left=margin+i*(cw+gap); if x>=left && x<left+cw { return Some(RecentsHit::Row(i as usize)); } }
    Some(RecentsHit::Close)
}

/// Paint/TextView shadow layer: blurred copy of the text alpha
/// mask offset by (dx, dy), as Android's setShadowLayer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextShadow {
    pub radius: f32,
    pub dx: f32,
    pub dy: f32,
    pub color: u32,
}

/// `setTranslation`, `setScale`, `setRotation` y `setAlpha` de una vista:
/// cambian dónde y cómo se dibuja (y dónde se toca), no lo que ocupa.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn { pub alpha: f32, pub dx: f32, pub dy: f32, pub sx: f32, pub sy: f32, pub degrees: f32, pub px: f32, pub py: f32 }

impl Turn {
    fn moves_only(&self) -> bool { self.sx == 1.0 && self.sy == 1.0 && self.degrees == 0.0 }
    /// Del sitio que ocupa al que se ve; `at` es su esquina.
    fn matrix(&self, at: (f32, f32)) -> Matrix2D {
        let (x, y) = (at.0 + self.px, at.1 + self.py);
        Matrix2D::translate(x + self.dx, y + self.dy).multiply(Matrix2D::rotate_deg(self.degrees))
            .multiply(Matrix2D::scale(self.sx, self.sy)).multiply(Matrix2D::translate(-x, -y))
    }
}

#[derive(Debug, Clone)]
pub struct ViewNode {
    /// Java descriptor, e.g. `Landroid/widget/TextView;`.
    pub class: String,
    pub id: i32,
    pub text: String,
    pub hint: String,
    /// Contraseña: se dibujan puntos (PasswordTransformationMethod).
    pub secret: bool,
    pub text_size_sp: f32,
    pub text_color: Option<u32>,
    pub bold: bool,
    pub orientation_vertical: bool,
    pub layout_width: i32,
    pub layout_height: i32,
    pub weight: f32,
    pub gravity: i32,
    /// View.setTextAlignment (0 = según gravity).
    pub text_alignment: i32,
    pub layout_gravity: i32,
    pub padding: [i32; 4], // left, top, right, bottom (px, density 1)
    pub margin: [i32; 4],
    pub background: Option<u32>,
    pub background_image: Option<GuiImage>,
    pub src_image: Option<GuiImage>,
    /// AnalogClock drawables in paint order (hour, minute).
    pub clock_hands: [Option<GuiImage>; 2],
    /// View visibility constants: 0 visible, 4 invisible, 8 gone.
    pub visibility: i32,
    pub enabled: bool,
    pub clickable: bool,
    pub children: Vec<ViewNode>,
    pub warnings: Vec<String>,
    /// VM object handle mirroring this node (0 = not yet created).
    pub handle: u32,
    /// VM handle of the OnClickListener, if the app set one.
    pub on_click_listener: u32,
    pub on_touch_listener: u32,
    /// VM handle of the adapter set on a ListView/GridView (0 = none).
    pub adapter_handle: u32,
    /// VM handle of AdapterView.OnItemClickListener (0 = none).
    pub on_item_click_listener: u32,
    /// Adapter position when this node is a list/grid row (-1 = not a row).
    pub item_position: i32,
    /// ExpandableListView group position (-1 = not expandable row).
    pub group_position: i32,
    /// ExpandableListView child position (-1 = group row).
    pub child_position: i32,
    /// EditText focus (cursor drawn, host typing goes here).
    pub focused: bool,
    pub pressed: bool,
    pub selected: bool,
    pub checked: bool,
    /// GridView columns (0 = auto, we use 2).
    pub num_columns: i32,
    pub drawer_y: Option<i32>,
    pub gallery_position: i32,
    pub gallery_spacing: i32,
    /// TableLayout stretchColumns (column indexes; -1 = all).
    pub stretch_columns: Vec<i32>,
    /// TableLayout shrinkColumns (column indexes; -1 = all).
    pub shrink_columns: Vec<i32>,
    /// TableRow child layout_span (columns occupied).
    pub layout_span: i32,
    pub min_width: i32,
    pub min_height: i32,
    /// True when the class extends ViewAnimator (set by the VM):
    /// only the displayed child is laid out/drawn/hit.
    pub view_animator: bool,
    /// True when the class extends ListView/GridView/
    /// ExpandableListView (set by the VM from the superclass
    /// chain): subclasses such as ES NaviListView keep adapter
    /// rows and onItemClick routing.
    pub adapter_view: bool,
    /// True when the class extends ExpandableListView.
    pub expandable_list: bool,
    pub displayed_child: i32,
    /// EditText selection (char indexes, -1 = none yet).
    pub selection_start: i32,
    pub selection_end: i32,
    /// Bounds set explicitly via View.layout() by a custom
    /// parent's onLayout; the tree layout must not overwrite.
    pub manual_bounds: bool,
    /// ViewStub: layout resource to inflate on inflate().
    pub stub_layout: u32,
    pub stub_inflated_id: i32,
    /// Raw layout attributes: (resource id, typed data, data type).
    pub raw_attrs: Vec<(u32, i32, u8)>,
    /// `android:theme` del elemento, ya resuelto: su contexto lleva ese tema.
    pub theme_res: u32,
    /// Estados que añade la propia vista (onCreateDrawableState).
    pub extra_states: Vec<&'static str>,
    /// String values of raw attributes (literal strings in the XML).
    pub raw_strings: Vec<(u32, String)>,
    /// The element's style="@style/..." (0 when absent).
    pub style_res: u32,
    /// RelativeLayout rules: (rule name, anchor id or bool as 0/1).
    pub relative_rules: Vec<(String, i32)>,
    pub tag: String,
    /// True when the view class extends RelativeLayout (custom
    /// subclasses included, set by the VM at handle assignment).
    pub relative_layout: bool,
    /// True when the view class extends LinearLayout (ES bottom
    /// toolbar is a custom subclass; without this its weighted
    /// children stacked full-width on top of each other).
    pub linear_layout: bool,
    /// Computed bounds (x, y, w, h) after layout.
    pub bounds: (i32, i32, i32, i32),
    /// Vertical scroll offset px (ListView/GridView/ScrollView).
    pub scroll_offset: i32,
    /// View.scrollTo offset: children are drawn/hit shifted
    /// by (-scroll_x, -scroll_y), as in Android (ES pager
    /// pages sit at x=width,2*width and scroll brings the
    /// current one on screen).
    pub scroll_x: i32,
    pub scroll_y: i32,
    /// Total content height px after layout (for scroll clamping).
    pub content_height: i32,
    /// Total content width px after layout (HorizontalScrollView).
    pub content_width: i32,
    /// CellLayout cell coordinates (-1 = unset).
    pub cell_x: i32,
    pub cell_y: i32,
    pub cell_span_x: i32,
    pub cell_span_y: i32,
    pub compound_padding: i32,
    pub compound_drawables: [Option<GuiImage>; 4],
    pub ellipsize: i32,
    pub single_line: bool,
    pub max_lines: i32,
    pub divider_color: Option<u32>,
    pub divider_height: i32,
    pub scale_type: i32,
    pub background_states: Vec<(Vec<(String,bool)>, Option<u32>, Option<GuiImage>)>,
    /// Recurso del que salió el fondo (0: ninguno).
    pub background_res: u32,
    pub text_color_states: Vec<(Vec<(String,bool)>, u32)>,
    /// TabHost/TabWidget indicator labels + current tab.
    pub tabs: Vec<String>,
    pub current_tab: i32,
    /// TextView shadow layer (android:shadow* attrs), if declared.
    pub text_shadow: Option<TextShadow>,
    pub text_runs: Vec<TextRun>,
    pub family: u8,
    /// Sombra de elevación (px) y contorno relativo con su radio.
    pub elevation: f32,
    pub outline: Option<[i32; 4]>,
    pub outline_radius: f32,
    /// clipToOutline: rectángulo relativo y radio del recorte.
    pub clip_outline: Option<([i32; 4], f32)>,
    /// Running view animation transform, synced from the Java
    /// Animation object before render (alpha/translate/scale/
    /// rotate about pivot offset from bounds origin).
    pub anim_alpha: f32,
    pub turn: Option<Turn>,
    pub anim_dx: f32,
    pub anim_dy: f32,
    pub anim_sx: f32,
    pub anim_sy: f32,
    pub anim_rotate_deg: f32,
    pub anim_pivot_x: f32,
    pub anim_pivot_y: f32,
    /// Dirty rect from View.invalidate(Rect), in view coords;
    /// cleared after the frame that honours it is rendered.
    pub dirty_rect: Option<(i32, i32, i32, i32)>,
    /// SurfaceView/GLSurfaceView posted frame, drawn stretched
    /// into bounds (software surface bitmap).
    pub surface_image: Option<GuiImage>,
    /// La cámara en directo (TextureView).
    pub live: Option<crate::camera::Live>,
    /// App class overrides onDraw/draw in its DEX (set by the VM):
    /// it paints itself, so the tree renderer must not also draw
    /// the node's text underneath (double glyph, offset).
    pub custom_on_draw: bool,
    /// Framework widget a custom class extends, for drawing:
    /// 0 none/unknown, 1 TextView (not a Button), 2 Button.
    pub widget_base: u8,
    /// Size the Java background drawable was last rasterized at.
    pub java_bg_size: (i32, i32),
    /// Size the app's own src Drawable (ImageView) was last
    /// rasterized at; (0, 0) = not yet.
    pub java_src_size: (i32, i32),
    /// Root of an inflated `<merge>`: its children belong to the
    /// parent it is inflated into.
    pub is_merge: bool,
    /// Size the view's own Java onMeasure gave (modern profile):
    /// the tree layout uses it instead of estimating.
    pub java_measured: Option<(i32, i32)>,
    /// Widget del framework con aspecto Material (perfil Android 17).
    pub widget: Option<Box<crate::material::Widget>>,
    pub all_caps: bool,
}

impl ViewNode {
    pub(crate) fn drawer_limits(&self, handle_height: i32) -> (i32, i32) {
        let offset = |key| self.raw_attrs.iter().find(|a| a.0 == key)
            .map_or(0, |a| crate::android::complex_to_dimension(a.1 as u32, density()) as i32);
        let top = self.bounds.1 + self.padding[1] + offset(0x01010258);
        let bottom = self.bounds.1 + self.bounds.3 - self.padding[3] - handle_height + offset(0x01010257);
        (top, bottom.max(top))
    }

    /// Select the child nearest the center after a horizontal drag.
    pub fn gallery_target(&self, x: i32, y: i32, dx: i32) -> Option<(u32, i32)> {
        if self.visibility != 0 || !in_clip(self.bounds, x, y) {
            return None;
        }
        if self.simple_name() != "Gallery" {
            return self.children.iter().rev().find_map(|c| c.gallery_target(x, y, dx));
        }
        let center = i64::from(self.bounds.0) + i64::from(self.bounds.2) / 2 - i64::from(dx);
        self.children.iter()
            .filter(|c| c.visibility == 0 && c.bounds.2 > 0 && c.item_position >= 0)
            .min_by_key(|c| (i64::from(c.bounds.0) + i64::from(c.bounds.2) / 2 - center).abs())
            .map(|c| (self.handle, c.item_position))
    }

    pub fn new(class: &str) -> ViewNode {
        ViewNode {
            class: class.to_string(),
            id: -1,
            text: String::new(),
            hint: String::new(),
            secret: false,
            text_size_sp: 14.0,
            text_color: None,
            bold: false,
            orientation_vertical: false, // LinearLayout default is horizontal
            layout_width: WRAP_CONTENT,
            layout_height: WRAP_CONTENT,
            weight: 0.0,
            gravity: 0,
            text_alignment: 0,
            layout_gravity: -1,
            padding: [0; 4],
            margin: [0; 4],
            background: None,
            background_image: None,
            src_image: None,
            clock_hands: [None, None],
            visibility: 0,
            enabled: true,
            clickable: false,
            children: Vec::new(),
            warnings: Vec::new(),
            handle: 0,
            on_click_listener: 0,
            on_touch_listener: 0,
            adapter_handle: 0,
            on_item_click_listener: 0,
            item_position: -1,
            group_position: -1,
            child_position: -1,
            focused: false,
            pressed: false,
            selected: false,
            checked: false,
            num_columns: 0,
            drawer_y: None,
            gallery_position: -1,
            gallery_spacing: 0,
            stretch_columns: Vec::new(),
            shrink_columns: Vec::new(),
            layout_span: 1,
            min_width: 0,
            min_height: 0,
            view_animator: false,
            displayed_child: 0,
            selection_start: -1,
            selection_end: -1,
            manual_bounds: false,
            stub_layout: 0,
            stub_inflated_id: -1,
            raw_attrs: Vec::new(),
            theme_res: 0,
            extra_states: Vec::new(),
            raw_strings: Vec::new(),
            style_res: 0,
            relative_rules: Vec::new(),
            tag: String::new(),
            relative_layout: false,
            linear_layout: false,
            bounds: (0, 0, 0, 0),
            scroll_offset: 0,
            scroll_x: 0,
            scroll_y: 0,
            content_height: 0,
            content_width: 0,
            cell_x: -1,
            cell_y: -1,
            cell_span_x: 1,
            cell_span_y: 1,
            compound_padding: 0,
            compound_drawables: [None, None, None, None],
            ellipsize: 0,
            single_line: false,
            max_lines: 0,
            divider_color: None,
            divider_height: 1,
            scale_type: 3,
            background_states: Vec::new(),
            background_res: 0,
            text_color_states: Vec::new(),
            tabs: Vec::new(),
            current_tab: 0,
            text_shadow: None,
            text_runs: Vec::new(),
            family: 0,
            elevation: 0.0,
            outline: None,
            outline_radius: 0.0,
            clip_outline: None,
            anim_alpha: 1.0,
            turn: None,
            anim_dx: 0.0,
            anim_dy: 0.0,
            anim_sx: 1.0,
            anim_sy: 1.0,
            anim_rotate_deg: 0.0,
            anim_pivot_x: 0.0,
            anim_pivot_y: 0.0,
            dirty_rect: None,
            surface_image: None,
            live: None,
            custom_on_draw: false,
            widget_base: 0,
            java_bg_size: (0, 0),
            java_src_size: (0, 0),
            is_merge: false,
            java_measured: None,
            widget: None,
            all_caps: false,
            adapter_view: false,
            expandable_list: false,
        }
    }

    pub fn simple_name(&self) -> &str {
        let inner = self.class.trim_start_matches('L').trim_end_matches(';');
        inner.rsplit('/').next().unwrap_or(inner)
    }

    /// TextView.getLayoutAlignment: textAlignment manda sobre gravity.
    fn text_gravity(&self) -> i32 {
        let side = match self.text_alignment { 2 | 5 => 0x03, 3 | 6 => 0x05, 4 => 0x01, _ => return self.gravity };
        (self.gravity & !0x07) | side
    }

    /// Texto tal como se ve (textAllCaps).
    pub fn shown_text(&self) -> std::borrow::Cow<'_, str> {
        let t = if self.text.is_empty() { &self.hint } else { &self.text };
        if self.secret && !self.text.is_empty() { return "•".repeat(t.chars().count()).into(); }
        if self.all_caps && !self.text.is_empty() { t.to_uppercase().into() } else { t.as_str().into() }
    }

    /// ¿Es de contraseña este `android:inputType`? Texto (oculta o de web) o
    /// número; la «visible» no se oculta.
    pub fn secret_input(input_type: i32) -> bool { matches!(input_type & 0xfff, 0x81 | 0xe1 | 0x12) }

    pub fn state_matches(&self, states: &[(String,bool)]) -> bool {
        states.iter().all(|(name, want)| {
            let have = match name.as_str() {
                "state_pressed" => self.pressed,
                "state_focused" => self.focused,
                "state_selected" => self.selected,
                "state_checked" => self.checked,
                "state_enabled" => self.enabled,
                "state_window_focused" => true,
                "state_active" => self.selected,
                "state_checkable" => true,
                other => self.extra_states.iter().any(|s| *s == other),
            };
            have == *want
        })
    }
    pub fn resolved_background(&self) -> (Option<u32>, Option<&GuiImage>) {
        for (states, color, image) in &self.background_states {
            // An enabled-only selector can be the resting image of a
            // drawer handle. A state_window_focused item alone
            // must not paint the focused background on every cell.
            if !self.pressed && !self.focused && !self.selected
                && states.iter().any(|(name, _)| name != "state_enabled" && !self.extra_states.iter().any(|s| s == name)) {
                continue;
            }
            if self.state_matches(states) {
                return (*color, image.as_ref());
            }
        }
        (self.background, self.background_image.as_ref())
    }
    pub fn resolved_text_color(&self) -> Option<u32> {
        for (states, color) in &self.text_color_states {
            if self.state_matches(states) { return Some(*color); }
        }
        self.text_color
    }
    pub fn find_by_id(&mut self, id: i32) -> Option<&mut ViewNode> {
        if self.id == id && id != -1 {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_by_id(id) {
                return Some(found);
            }
        }
        None
    }

    pub fn find_by_handle(&mut self, handle: u32) -> Option<&mut ViewNode> {
        if self.handle == handle && handle != 0 {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_by_handle(handle) {
                return Some(found);
            }
        }
        None
    }

    pub fn find_by_handle_ref(&self, handle: u32) -> Option<&ViewNode> {
        if self.handle == handle && handle != 0 {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find_by_handle_ref(handle))
    }

    pub fn parent_handle_of(&self, handle: u32) -> Option<u32> {
        for child in &self.children {
            if child.handle == handle && handle != 0 {
                return Some(self.handle);
            }
            if let Some(found) = child.parent_handle_of(handle) {
                return Some(found);
            }
        }
        None
    }

    pub fn bring_child_to_front(&mut self, handle: u32) -> bool {
        if let Some(pos) = self.children.iter().position(|c| c.handle == handle && handle != 0) {
            let child = self.children.remove(pos);
            self.children.push(child);
            return true;
        }
        self.children.iter_mut().any(|c| c.bring_child_to_front(handle))
    }

    pub fn collect_warnings(&self, out: &mut Vec<String>) {
        for w in &self.warnings {
            out.push(format!("{}: {w}", self.simple_name()));
        }
        for child in &self.children {
            child.collect_warnings(out);
        }
    }

    pub fn count_nodes(&self) -> usize {
        1 + self.children.iter().map(|c| c.count_nodes()).sum::<usize>()
    }
}

/// One XmlPullParser event from a binary XML resource.
/// event_type: 2=START_TAG, 3=END_TAG (XmlPullParser constants).
/// Attribute tuple: (namespace, name, value, data_type, data, resource_id).
#[derive(Debug, Clone)]
pub struct XmlEvent {
    pub event_type: i32,
    pub name: String,
    pub depth: i32,
    pub attributes: Vec<(String, String, String, u8, u32, u32)>,
}

/// Host-provided APK resources for the VM: layout inflation and
/// string resolution. Implemented by the apk crate; the VM itself
/// knows nothing about ZIP/AXML.
pub trait ResourceProvider: Send {
    fn inflate_layout(&self, res_id: u32) -> Result<ViewNode, String>;
    fn string(&self, res_id: u32) -> Option<String>;
    /// Raw bytes of an APK asset (`assets/<name>`), if present.
    fn asset(&self, _name: &str) -> Option<Vec<u8>> {
        None
    }
    /// Raw bytes of a res/raw (or any file) resource by id.
    fn raw_resource(&self, _res_id: u32) -> Option<Vec<u8>> {
        None
    }
    /// Names directly under `assets/<dir>` (empty for root).
    fn asset_list(&self, _dir: &str) -> Vec<String> {
        Vec::new()
    }
    /// Resolve an implicit intent against the APK manifest
    /// intent-filters. Returns the activity class descriptor.
    fn resolve_activity(&self, _action: &str, _mime_type: &str) -> Option<String> {
        None
    }
    /// Resources.getIdentifier against the APK resource table.
    fn identifier(&self, _name: &str, _def_type: &str, _def_package: &str) -> Option<u32> {
        None
    }
    /// Inverse lookup: (package, type, entry) for a resource id,
    /// for Resources.getResourceName and friends. Theme/skin code
    /// round-trips id -> entry name -> getIdentifier in another
    /// package, so an empty name breaks it (id 0, empty drawable).
    fn resource_name(&self, _res_id: u32) -> Option<(String, String, String)> {
        None
    }
    /// Theme window background color (android:windowBackground),
    /// applied by the VM only to the activity content root.
    /// Painting it on every inflated layout root covers the app's
    /// own background (ES light skin under AppCompat dark grey).
    fn window_background_color(&self) -> Option<u32> {
        None
    }
    /// Value a style (or, with style_id 0, the app theme) assigns to
    /// attr_id, walking style parents: (data_type, data, string).
    /// ?attr references inside the style are resolved via the theme.
    /// El estilo (o un padre) define el atributo, aunque no se pueda resolver.
    fn style_has(&self, _style_id: u32, _attr_id: u32) -> bool { false }
    /// Primer estilo de la plataforma del que hereda (0 si ninguno).
    fn style_platform(&self, _style_id: u32) -> u32 { 0 }
    fn style_value(&self, _style_id: u32, _attr_id: u32) -> Option<(u8, u32, Option<String>)> {
        None
    }
    /// Theme used by style_value(0, ..) from now on: base theme then
    /// applied styles (Resources.Theme). Empty: the manifest theme.
    fn set_theme_chain(&self, _chain: &[u32]) {}
    /// android:theme of an activity (descriptor), else the
    /// application's.
    fn activity_theme(&self, _descriptor: &str) -> Option<u32> {
        None
    }
    /// android:theme of <application>.
    fn application_theme(&self) -> Option<u32> {
        None
    }
    /// Root element name of an XML resource file (e.g. "vector",
    /// "selector"); None for non-XML resources.
    fn xml_root_name(&self, _res_id: u32) -> Option<String> {
        None
    }
    /// Capas de un `<layer-list>`: id, márgenes y dibujo de cada una.
    fn drawable_layers(&self, _res_id: u32) -> Vec<(u32, [f32; 4], GuiImage)> {
        Vec::new()
    }
    /// XmlPullParser events for a binary XML resource (layout/xml/anim).
    fn xml_events(&self, _res_id: u32) -> Vec<XmlEvent> {
        Vec::new()
    }
    /// Bag/array resource values: (data_type, data, string).
    /// Texto de `<plurals>` para una cantidad.
    fn quantity_string(&self, _res_id: u32, _quantity: i32) -> Option<String> {
        None
    }
    fn array_values(&self, _res_id: u32) -> Vec<(u8, u32, Option<String>)> {
        Vec::new()
    }
    /// Decoded drawable image for a resource id (PNG/nine-patch/XML
    /// selector resolved), for Resources.getDrawable / BitmapFactory.
    fn drawable_image(&self, _res_id: u32) -> Option<GuiImage> {
        None
    }
    /// State list of a drawable resource (selector items as
    /// (states, colour, image)); empty for stateless drawables.
    fn drawable_states(&self, _res_id: u32) -> Vec<(Vec<(String, bool)>, Option<u32>, Option<GuiImage>)> {
        Vec::new()
    }
    /// Raw typed value (data_type, data) from resources.arsc for
    /// dimension/color/integer/bool/float resources.
    fn typed_value(&self, _res_id: u32) -> Option<(u8, u32)> {
        None
    }
    /// ColorStateList resource: (state spec, ARGB) entries in
    /// declaration order; empty spec = default. For
    /// Resources.getColorStateList.
    fn color_state_list(&self, _res_id: u32) -> Vec<(Vec<(String, bool)>, u32)> {
        Vec::new()
    }
    /// Display density for dp/sp conversion during inflation and
    /// drawable scaling. Set by the VM before apps boot; layout
    /// sizes already inflated are px and do not rescale.
    fn set_density(&mut self, _density: f32) {}
}

#[derive(Debug, Clone)]
pub struct Framebuffer {
    pub width: usize,
    pub height: usize,
    /// ARGB pixels, row-major. Vacío si solo se anotan órdenes (`rec`).
    pub pixels: Vec<u32>,
    pub rec: Option<Box<crate::record::Recorder>>,
}

/// Mezcla de cuatro vecinos (arriba/abajo a la izquierda, arriba/abajo a la
/// derecha) en alfa premultiplicado.
#[inline]
fn bilinear(p: [u32; 4], fx: f32, fy: f32) -> u32 {
    // Zonas lisas y transparentes: la mayoría de un icono.
    if p[0] == p[1] && p[0] == p[2] && p[0] == p[3] { return if p[0] >> 24 == 0 { 0 } else { p[0] }; }
    let weight = [(1.0 - fx) * (1.0 - fy), (1.0 - fx) * fy, fx * (1.0 - fy), fx * fy];
    let mut acc = [0f32; 4];
    if p[0] & p[1] & p[2] & p[3] >= 0xff00_0000 {
        for (p, w) in p.iter().zip(weight) {
            acc[0] += (p >> 16 & 255) as f32 * w;
            acc[1] += (p >> 8 & 255) as f32 * w;
            acc[2] += (p & 255) as f32 * w;
        }
        return 0xff00_0000 | ((acc[0] + 0.5) as u32).min(255) << 16 | ((acc[1] + 0.5) as u32).min(255) << 8 | ((acc[2] + 0.5) as u32).min(255);
    }
    for (p, w) in p.iter().zip(weight) {
        let a = (p >> 24) as f32 * w;
        acc[0] += (p >> 16 & 255) as f32 * a;
        acc[1] += (p >> 8 & 255) as f32 * a;
        acc[2] += (p & 255) as f32 * a;
        acc[3] += a;
    }
    if acc[3] <= 0.5 { return 0; }
    let un = |v: f32| ((v / acc[3] + 0.5) as u32).min(255);
    ((acc[3] + 0.5) as u32).min(255) << 24 | un(acc[0]) << 16 | un(acc[1]) << 8 | un(acc[2])
}

/// `src` sobre `dst` con alfa sin premultiplicar.
fn blend_over(src: u32, dst: u32) -> u32 {
    let a = src >> 24;
    let dst_a = dst >> 24;
    if a == 0 {
        return dst;
    }
    if dst_a == 0xff {
        return blend_on_opaque(src, dst);
    }
    // Lienzo vacío: queda el color tal cual.
    if dst_a == 0 {
        return src;
    }
    let out_a = a + dst_a * (255 - a) / 255;
    if out_a == 0 {
        return 0;
    }
    let mix = |s: u32, d: u32| (s * a * 255 + d * dst_a * (255 - a)) / (out_a * 255);
    let r = mix((src >> 16) & 0xff, (dst >> 16) & 0xff);
    let g = mix((src >> 8) & 0xff, (dst >> 8) & 0xff);
    let b = mix(src & 0xff, dst & 0xff);
    (out_a << 24) | (r << 16) | (g << 8) | b
}

/// Igual que `blend_over` con destino opaco: dos canales por operación y
/// división exacta por 255, sin saltos, para que se vectorice.
#[inline(always)]
fn blend_on_opaque(src: u32, dst: u32) -> u32 {
    let a = src >> 24;
    let b = 255 - a;
    let div = |v: u32| ((v + 0x0001_0001 + ((v >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    let rb = div((src & 0x00ff_00ff) * a + (dst & 0x00ff_00ff) * b);
    let g = div(((src >> 8) & 0xff) * a + ((dst >> 8) & 0xff) * b);
    0xff00_0000 | rb | (g << 8)
}

/// Una fila de `src` sobre `dst`, del mismo largo.
pub(crate) fn blend_row(dst: &mut [u32], src: &[u32]) {
    for (d, s) in dst.chunks_mut(32).zip(src.chunks(32)) {
        let (all, any) = s.iter().fold((u32::MAX, 0), |(all, any), &p| (all & p, any | p));
        if any >> 24 == 0 {
            continue;
        }
        if all >> 24 == 0xff {
            d.copy_from_slice(s);
        } else if d.iter().fold(u32::MAX, |all, &p| all & p) >> 24 == 0xff {
            for (d, &s) in d.iter_mut().zip(s) {
                *d = blend_on_opaque(s, *d);
            }
        } else {
            for (d, &s) in d.iter_mut().zip(s) {
                *d = blend_over(s, *d);
            }
        }
    }
}

pub(crate) use crate::pool::in_bands;

/// `a` y `b` mezclados: `t` de 0 (todo `a`) a 256 (todo `b`). Queda opaco.
#[inline(always)]
fn mix_opaque(a: u32, b: u32, t: u32) -> u32 {
    let rb = ((a & 0x00ff_00ff) * (256 - t) + (b & 0x00ff_00ff) * t) >> 8;
    let g = ((a & 0xff00) * (256 - t) + (b & 0xff00) * t) >> 8;
    0xff00_0000 | (rb & 0x00ff_00ff) | (g & 0xff00)
}

/// `fb` entra desplazado `shift` píxeles (positivo: desde la derecha)
/// sobre `prev`, que se oscurece con el avance `e` (0..=1).
pub(crate) fn slide_over(fb: &mut Framebuffer, prev: &Framebuffer, shift: i32, e: f32) {
    let w = fb.width;
    let n = (shift.unsigned_abs() as usize).min(w);
    if fb.recorded() { return fb.rec_slide(prev, shift, 0.35 * e); }
    let dim = (0.35 * e * 256.0) as u32;
    for (row, old) in fb.pixels.chunks_exact_mut(w.max(1)).zip(prev.pixels.chunks_exact(w.max(1))) {
        let under = if shift >= 0 {
            row.copy_within(..w - n, n);
            0..n
        } else {
            row.copy_within(n.., 0);
            w - n..w
        };
        for (d, &p) in row[under.clone()].iter_mut().zip(&old[under]) {
            *d = mix_opaque(p, 0, dim);
        }
    }
}

/// Fundido de `prev` a `fb` con avance `e` (0..=1).
pub(crate) fn fade_from(fb: &mut Framebuffer, prev: &Framebuffer, e: f32) {
    if fb.recorded() { return fb.rec_fade(prev, e); }
    let prev = &prev.pixels;
    let t = (e * 256.0) as u32;
    let n = fb.pixels.len().min(prev.len());
    let width = fb.width.max(1);
    in_bands(&mut fb.pixels[..n], width, |y, rows| {
        for (d, &p) in rows.iter_mut().zip(&prev[y * width..]) { *d = mix_opaque(p, *d, t); }
    });
}

/// Un solo color sobre una fila.
fn blend_row_color(dst: &mut [u32], color: u32) {
    match color >> 24 {
        0 => {}
        0xff => dst.fill(color),
        _ => {
            for d in dst.chunks_mut(32) {
                if d.iter().fold(u32::MAX, |all, &p| all & p) >> 24 == 0xff {
                    d.iter_mut().for_each(|d| *d = blend_on_opaque(color, *d));
                } else {
                    d.iter_mut().for_each(|d| *d = blend_over(color, *d));
                }
            }
        }
    }
}

impl Framebuffer {
    pub fn new(width: usize, height: usize, fill: u32) -> Framebuffer {
        Framebuffer {
            width,
            height,
            pixels: vec![fill; width * height], rec: None,
        }
    }

    pub fn blend_pixel(&mut self, x: i32, y: i32, argb: u32) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let a = (argb >> 24) & 0xff;
        if a == 0 {
            return;
        }
        if let Some(r) = &mut self.rec { return r.pixel(x, y, argb); }
        let idx = y as usize * self.width + x as usize;
        if a == 0xff {
            self.pixels[idx] = argb;
            return;
        }
        self.pixels[idx] = blend_over(argb, self.pixels[idx]);
    }

    /// Mezcla una fila ya recortada a partir de (x, y).
    pub(crate) fn blend_span(&mut self, x: usize, y: usize, src: &[u32]) {
        if let Some(r) = &mut self.rec {
            for (i, &p) in src.iter().enumerate() { r.pixel((x + i) as i32, y as i32, p); }
            return;
        }
        let start = y * self.width + x;
        blend_row(&mut self.pixels[start..start + src.len()], src);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, argb: u32) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width as i32);
        let y1 = (y + h).min(self.height as i32);
        if x0 >= x1 || y0 >= y1 || argb >> 24 == 0 {
            return;
        }
        if self.rec.is_some() {
            return self.rec_fill([x0 as f32, y0 as f32, x1 as f32, y1 as f32], argb);
        }
        if argb >> 24 == 0xff {
            // Opaque: slice fill per row (memset), not per-pixel
            // blend with bounds checks. Backgrounds/status bar/
            // shade are mostly opaque fills over 720x1560.
            for yy in y0..y1 {
                let start = yy as usize * self.width + x0 as usize;
                self.pixels[start..start + (x1 - x0) as usize].fill(argb);
            }
            return;
        }
        for yy in y0..y1 {
            let start = yy as usize * self.width + x0 as usize;
            blend_row_color(&mut self.pixels[start..start + (x1 - x0) as usize], argb);
        }
    }

    /// Encode as PNG (stored zlib blocks; no compression library).
    pub fn to_png(&self) -> Vec<u8> {
        let pixels = self.argb();
        let mut raw = Vec::with_capacity((self.width * 4 + 1) * self.height);
        for y in 0..self.height {
            raw.push(0u8); // filter: none
            for x in 0..self.width {
                let p = pixels[y * self.width + x];
                raw.extend_from_slice(&[
                    (p >> 16) as u8,
                    (p >> 8) as u8,
                    p as u8,
                    (p >> 24) as u8,
                ]);
            }
        }
        let mut idat = vec![0x78, 0x01]; // zlib header, stored blocks
        for chunk in raw.chunks(65_535) {
            let last = chunk.len() < 65_535 || chunk.as_ptr() as usize + chunk.len() >= raw.as_ptr() as usize + raw.len();
            idat.push(if last { 1 } else { 0 });
            let len = chunk.len() as u16;
            idat.extend_from_slice(&len.to_le_bytes());
            idat.extend_from_slice(&(!len).to_le_bytes());
            idat.extend_from_slice(chunk);
        }
        idat.extend_from_slice(&adler32(&raw).to_be_bytes());
        let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&(self.width as u32).to_be_bytes());
        ihdr.extend_from_slice(&(self.height as u32).to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
        push_chunk(&mut png, b"IHDR", &ihdr);
        push_chunk(&mut png, b"IDAT", &idat);
        push_chunk(&mut png, b"IEND", &[]);
        png
    }
}

fn push_chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&(data.len() as u32).to_be_bytes());
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    let mut crc_data = Vec::with_capacity(4 + data.len());
    crc_data.extend_from_slice(kind);
    crc_data.extend_from_slice(data);
    png.extend_from_slice(&crc32(&crc_data).to_be_bytes());
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

// ---- Text (Droid Sans, the original Android 2 font) ----
//
// DroidSans.ttf / DroidSans-Bold.ttf / DroidSansMono.ttf come from
// AOSP frameworks/base data/fonts at tag android-2.3.7_r1 (the same
// Droid family shipped since Android 2.0), Apache License 2.0; see
// crates/vm/assets/fonts/NOTICE. Rasterised with ab_glyph (pure
// Rust, no native deps) at the exact px size the framework asks
// for: textSize in sp == px at density 1, like Android 2 mdpi.

use ab_glyph::{point, Font, FontArc, Glyph, PxScale, ScaleFont};
use std::sync::OnceLock;

fn font(bold: bool) -> &'static FontArc {
    if modern() {
        static SERIF: OnceLock<FontArc> = OnceLock::new();
        static ITALIC: OnceLock<FontArc> = OnceLock::new();
        static MONO: OnceLock<FontArc> = OnceLock::new();
        static MEDIUM: OnceLock<FontArc> = OnceLock::new();
        static CLOCK: OnceLock<FontArc> = OnceLock::new();
        match FAMILY.with(|f| f.get()) {
            1 => return SERIF.get_or_init(|| FontArc::try_from_slice(include_bytes!("../assets/fonts/NotoSerif-Regular-Subset.ttf")).expect("serif")),
            2 => return MONO.get_or_init(|| FontArc::try_from_slice(include_bytes!("../assets/fonts/DroidSansMono.ttf")).expect("mono")),
            3 => return ITALIC.get_or_init(|| FontArc::try_from_slice(include_bytes!("../assets/fonts/NotoSerif-Italic-Subset.ttf")).expect("cursiva")),
            4 if !bold => return MEDIUM.get_or_init(|| FontArc::try_from_slice(include_bytes!("../assets/fonts/Roboto-Medium.ttf")).expect("Roboto Medium")),
            STOROPIA => return CLOCK.get_or_init(|| FontArc::try_from_slice(include_bytes!("../assets/fonts/Storopia.ttf")).expect("Storopia")),
            _ => {}
        }
        static R: OnceLock<FontArc> = OnceLock::new();
        static B: OnceLock<FontArc> = OnceLock::new();
        return if bold {
            B.get_or_init(|| FontArc::try_from_slice(include_bytes!("../assets/fonts/Roboto-Bold.ttf")).expect("Roboto Bold"))
        } else {
            R.get_or_init(|| FontArc::try_from_slice(include_bytes!("../assets/fonts/Roboto-Regular.ttf")).expect("Roboto"))
        };
    }
    static REGULAR: OnceLock<FontArc> = OnceLock::new();
    static BOLD: OnceLock<FontArc> = OnceLock::new();
    let cell = if bold { &BOLD } else { &REGULAR };
    cell.get_or_init(|| {
        let bytes: &[u8] = if bold {
            include_bytes!("../assets/fonts/DroidSans-Bold.ttf")
        } else {
            include_bytes!("../assets/fonts/DroidSans.ttf")
        };
        FontArc::try_from_slice(bytes).expect("bundled Droid Sans parses")
    })
}

/// Monospace face (Droid Sans Mono), for completeness with the
/// Android 2 font set; the GUI text paths use sans/bold.
#[allow(dead_code)]
fn font_mono() -> &'static FontArc {
    static MONO: OnceLock<FontArc> = OnceLock::new();
    MONO.get_or_init(|| {
        FontArc::try_from_slice(include_bytes!("../assets/fonts/DroidSansMono.ttf"))
            .expect("bundled Droid Sans Mono parses")
    })
}

/// Fuente que tiene el carácter: la principal o la de símbolos.
fn font_for(ch: char, bold: bool) -> &'static FontArc {
    let main = font(bold);
    if !modern() || ch.is_ascii() || main.glyph_id(ch).0 != 0 { return main; }
    static SYMBOLS: OnceLock<FontArc> = OnceLock::new();
    let sym = SYMBOLS.get_or_init(|| FontArc::try_from_slice(include_bytes!("../assets/fonts/NotoSansSymbols-Subset.ttf")).expect("símbolos"));
    if sym.glyph_id(ch).0 != 0 { sym } else { main }
}

/// PxScale de ab_glyph es ascent-descent; textSize es el em.
fn em_scale(f: &FontArc, size: f32) -> PxScale {
    let s = px_scale(size);
    if !modern() { return s; }
    PxScale::from(s.y * f.height_unscaled() / f.units_per_em().unwrap_or(2048.0))
}

/// includeFontPadding: aire sobre la primera línea y bajo la última
/// (top/bottom frente a ascent/descent de Roboto).
pub fn font_padding(size: f32) -> (i32, i32) {
    if !modern() { return (0, 0); }
    ((size * 0.1284).round() as i32, (size * 0.0269).round() as i32)
}

fn px_scale(text_size_sp: f32) -> PxScale {
    // Android textSize is the em size in px at density 1. Guard
    // against unset/zero sizes from layouts without textSize.
    let px = if text_size_sp > 1.0 { text_size_sp } else { 14.0 };
    PxScale::from(px)
}

pub fn measure_text(text: &str, text_size_sp: f32, bold: bool) -> i32 {
    measure_text_width(text, text_size_sp, bold).ceil() as i32
}

pub fn line_height(text_size_sp: f32) -> i32 {
    let scaled = font(false).as_scaled(em_scale(font(false), text_size_sp));
    if modern() { return (scaled.ascent().round() - scaled.descent().round()) as i32; }
    (scaled.ascent() - scaled.descent() + scaled.line_gap()).ceil() as i32
}

/// Wrap text to `max_width` px on word boundaries (hard-break long
/// words). Returns lines; empty text yields one empty line.
pub fn wrap_text(text: &str, max_width: i32, text_size_sp: f32, bold: bool) -> Vec<String> {
    if max_width <= 0 {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        for word in paragraph.split(' ') {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if measure_text(&candidate, text_size_sp, bold) <= max_width || current.is_empty() {
                current = candidate;
            } else {
                lines.push(std::mem::take(&mut current));
                current = word.to_string();
            }
            // Hard-break a single word wider than the line.
            while measure_text(&current, text_size_sp, bold) > max_width
                && current.chars().count() > 1
            {
                let mut cut = current.len();
                // Siempre avanza al menos un carácter, aunque ocupe varios
                // bytes: cortar en 0 repetía la palabra sin fin.
                let first = current.chars().next().map_or(1, char::len_utf8);
                while cut > first && measure_text(&current[..cut], text_size_sp, bold) > max_width {
                    cut -= 1;
                    while !current.is_char_boundary(cut) {
                        cut -= 1;
                    }
                }
                lines.push(current[..cut].to_string());
                current = current[cut..].to_string();
            }
        }
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

impl LabelMask {
    /// La cobertura difuminada; solo con algo escrito.
    fn shadow_mask(&self, blur: f32) -> std::cell::RefMut<'_, Option<ShadowMask>> {
        let (coverage, radius) = (&self.pixels, blur.to_bits());
        let mut cached = self.shadow.borrow_mut();
        if !cached.as_ref().is_some_and(|s| s.radius == radius) {
            let pad = (blur.ceil() as i32 + 3).max(3);
            let left = coverage.iter().map(|c| c.0).min().unwrap() - pad;
            let top = coverage.iter().map(|c| c.1).min().unwrap() - pad;
            let right = coverage.iter().map(|c| c.0).max().unwrap() + pad;
            let bottom = coverage.iter().map(|c| c.1).max().unwrap() + pad;
            let (width, height) = ((right - left + 1) as usize, (bottom - top + 1) as usize);
            let mut grid = vec![0f32; width * height];
            for &(px, py, cov) in coverage {
                let idx = (py - top) as usize * width + (px - left) as usize;
                grid[idx] = (grid[idx] + cov).min(1.0);
            }
            gaussian_blur_alpha(&mut grid, width, height, blur);
            *cached = Some(ShadowMask { radius, texture: Default::default(), left, top, width, pixels: grid });
        }
        cached
    }

    fn shadow_texture(&self, blur: f32) -> Option<(std::sync::Arc<crate::record::Texture>, i32, i32)> {
        if self.pixels.is_empty() { return None; }
        let m = self.shadow_mask(blur);
        let m = m.as_ref()?;
        Some((m.texture().clone(), m.left, m.top))
    }

    fn texture(&self) -> Option<&(std::sync::Arc<crate::record::Texture>, i32, i32)> {
        if self.pixels.is_empty() { return None; }
        Some(self.texture.get_or_init(|| {
            let (mut l, mut t, mut r, mut b) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
            for &(x, y, _) in &self.pixels { (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)); }
            let w = (r - l) as usize;
            let mut cover = vec![0f32; w * (b - t) as usize];
            for &(x, y, c) in &self.pixels {
                let d = &mut cover[(y - t) as usize * w + (x - l) as usize];
                *d += c * (1.0 - *d);
            }
            (crate::record::mask(w, (b - t) as usize, &cover), l, t)
        }))
    }
}

/// Glyphs are relative to the label origin. Keep the same mask when
/// scrolling. Bound both the number of strings and the total coverage size.
struct LabelMask {
    pixels: Vec<(i32, i32, f32)>,
    /// La misma cobertura como imagen, con su esquina, para la GPU.
    texture: std::cell::OnceCell<(std::sync::Arc<crate::record::Texture>, i32, i32)>,
    shadow: std::cell::RefCell<Option<ShadowMask>>,
}

struct ShadowMask {
    radius: u32,
    texture: std::cell::OnceCell<std::sync::Arc<crate::record::Texture>>,
    left: i32,
    top: i32,
    width: usize,
    /// Cobertura de 0 a 1: el alfa se aplica al pintar, para que un texto que
    /// se desvanece no la recalcule en cada fotograma.
    pixels: Vec<f32>,
}

impl ShadowMask {
    fn texture(&self) -> &std::sync::Arc<crate::record::Texture> {
        self.texture.get_or_init(|| crate::record::mask(self.width, self.pixels.len() / self.width, &self.pixels))
    }
}

fn text_coverage(text: &str, size: f32, bold: bool) -> std::rc::Rc<LabelMask> {
    type Labels = std::collections::HashMap<(String, u32, bool), std::rc::Rc<LabelMask>>;
    thread_local! {
        static CACHE: std::cell::RefCell<(Labels, usize)> = Default::default();
    }
    CACHE.with(|cache| {
        let key = (text.to_owned(), size_key(size), bold);
        if let Some(hit) = cache.borrow().0.get(&key) { return hit.clone(); }
        let mask = std::rc::Rc::new(LabelMask {
            pixels: text_coverage_uncached(0, 0, text, size, bold),
            texture: Default::default(),
            shadow: Default::default(),
        });
        let bytes = mask.pixels.capacity() * std::mem::size_of::<(i32,i32,f32)>() + text.len();
        if bytes <= 256 * 1024 {
            let mut cache = cache.borrow_mut();
            if cache.0.len() >= 128 || cache.1 + bytes > 3 * 1024 * 1024 {
                cache.0.clear();
                cache.1 = 0;
            }
            cache.0.insert(key, mask.clone());
            cache.1 += bytes;
        }
        mask
    })
}

fn text_coverage_uncached(x: i32, y: i32, text: &str, text_size_sp: f32, bold: bool) -> Vec<(i32, i32, f32)> {
    let main = font(bold);
    let baseline = y as f32 + main.as_scaled(em_scale(main, text_size_sp)).ascent();
    let mut caret = x as f32;
    let mut prev: Option<ab_glyph::GlyphId> = None;
    let mut out = Vec::new();
    // Los caracteres de ancho cero (ZWNJ, marcas de dirección) no se pintan.
    let hidden = |c: &char| modern() && matches!(c, '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}');
    for ch in text.chars().filter(|c| !hidden(c)) {
        let f = font_for(ch, bold);
        let scale = em_scale(f, text_size_sp);
        let scaled = f.as_scaled(scale);
        let id = scaled.glyph_id(ch);
        if let Some(p) = prev {
            caret += scaled.kern(p, id);
        }
        let glyph: Glyph = id.with_scale_and_position(scale, point(caret, baseline));
        caret += scaled.h_advance(id);
        prev = Some(id);
        if let Some(outlined) = f.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                if coverage > 0.0 {
                    out.push((bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32, coverage));
                }
            });
        }
    }
    out
}

fn in_clip(clip: (i32, i32, i32, i32), px: i32, py: i32) -> bool {
    px >= clip.0 && py >= clip.1 && px < clip.0 + clip.2 && py < clip.1 + clip.3
}

/// Draw text with its top at `y` (callers position by line box, as
/// before); the baseline sits at y + ascent.
fn draw_text(
    fb: &mut Framebuffer,
    clip: (i32, i32, i32, i32),
    x: i32,
    y: i32,
    text: &str,
    text_size_sp: f32,
    bold: bool,
    color: u32,
) {
    if fb.recorded() {
        if let Some((tex, l, t)) = text_coverage(text, text_size_sp, bold).texture() { fb.rec_mask(tex, clip, x + l, y + t, color); }
        return;
    }
    let base_alpha = (color >> 24) & 0xff;
    for &(gx, gy, coverage) in &text_coverage(text, text_size_sp, bold).pixels {
        let (px, py) = (x + gx, y + gy);
        if in_clip(clip, px, py) {
            let a = (coverage * base_alpha as f32).round() as u32;
            if a > 0 {
                fb.blend_pixel(px, py, (a.min(255) << 24) | (color & 0x00ff_ffff));
            }
        }
    }
}

/// Trozo de una línea con un solo estilo (índices de carácter del texto).
struct RunPiece {
    from: usize,
    to: usize,
    style: TextRun,
}

/// Parte `first..last` en trozos de estilo uniforme.
fn run_pieces(node: &ViewNode, first: usize, last: usize) -> Vec<RunPiece> {
    let style = |i: usize| {
        let mut s = TextRun { bold: node.bold, ..Default::default() };
        for r in node.text_runs.iter().filter(|r| r.start <= i && i < r.end) {
            s.color = r.color.or(s.color);
            s.back = r.back.or(s.back);
            s.bold |= r.bold;
            s.underline |= r.underline;
            s.strike |= r.strike;
            s.size = r.size.or(s.size);
            if r.image.is_some() { (s.image, s.start, s.end) = (r.image.clone(), r.start, r.end); }
        }
        s
    };
    let mut out: Vec<RunPiece> = Vec::new();
    for i in first..last {
        let s = style(i);
        match out.last_mut() {
            Some(p) if p.style == s => p.to = i + 1,
            _ => out.push(RunPiece { from: i, to: i + 1, style: s }),
        }
    }
    out
}

fn piece_width(chars: &[char], p: &RunPiece, size: f32) -> f32 {
    if let Some(img) = &p.style.image { return img.width as f32; }
    let part: String = chars[p.from.min(chars.len())..p.to.min(chars.len())].iter().collect();
    measure_text_width(&part, p.style.size.unwrap_or(size), p.style.bold)
}

fn runs_width(node: &ViewNode, chars: &[char], first: usize, last: usize) -> f32 {
    let size = sp(node.text_size_sp);
    run_pieces(node, first, last).iter().map(|p| piece_width(chars, p, size)).sum()
}

/// wrap_text teniendo en cuenta negritas, tamaños e imágenes. Devuelve los
/// rangos de carácter de cada línea.
fn wrap_runs(node: &ViewNode, chars: &[char], max_width: i32) -> Vec<(usize, usize)> {
    let fits = |a: usize, b: usize| runs_width(node, chars, a, b).ceil() as i32 <= max_width;
    let mut lines = Vec::new();
    let mut start = 0;
    loop {
        let end = chars[start..].iter().position(|c| *c == '\n').map_or(chars.len(), |p| start + p);
        while max_width > 0 && !fits(start, end) {
            // Última palabra que cabe; si ni una cabe, se corta por letras.
            let mut cut = 0;
            for i in (start + 1..end).filter(|&i| chars[i] == ' ') {
                if !fits(start, i) { break; }
                cut = i;
            }
            if cut > start {
                lines.push((start, cut));
                start = cut + 1;
            } else {
                let mut c = start + 1;
                while c < end && fits(start, c + 1) { c += 1; }
                if c >= end { break; }
                lines.push((start, c));
                start = c;
            }
        }
        lines.push((start, end));
        if end >= chars.len() { return lines; }
        start = end + 1;
    }
}

/// Línea con spans: un trazo por cambio de estilo.
#[allow(clippy::too_many_arguments)]
fn draw_text_runs(fb: &mut Framebuffer, clip: (i32, i32, i32, i32), x: i32, y: i32, line: &str, first: usize, node: &ViewNode, color: u32) {
    let base = sp(node.text_size_sp);
    let h = line_height(base);
    let mut chars: Vec<char> = vec![' '; first];
    chars.extend(line.chars());
    let mut px = x as f32;
    for p in run_pieces(node, first, chars.len()) {
        let (s, size) = (&p.style, p.style.size.unwrap_or(base));
        let w = piece_width(&chars, &p, base);
        let (l, wide) = (px.round() as i32, w.ceil() as i32);
        px += w;
        if let Some(img) = &s.image {
            img.blit(fb, clip, l, y, img.width as i32, img.height as i32);
            continue;
        }
        let part: String = chars[p.from..p.to].iter().collect();
        let color = s.color.unwrap_or(color);
        // Todos los tamaños comparten la línea base.
        let ascent = |size: f32| font(false).as_scaled(em_scale(font(false), size)).ascent();
        let top = y + if s.size.is_some() { (ascent(base) - ascent(size)).round() as i32 } else { 0 };
        if let Some(b) = s.back { fill_clipped(fb, clip, l, y, wide, h, b); }
        draw_text(fb, clip, l, top, &part, size, s.bold, color);
        let thick = (size / 18.0).round().max(1.0) as i32;
        if s.underline { fill_clipped(fb, clip, l, top + (size * 1.04) as i32, wide, thick, color); }
        if s.strike { fill_clipped(fb, clip, l, top + (size * 0.68) as i32, wide, thick, color); }
    }
}

/// Separable Gaussian blur of an alpha grid (row-major w*h).
/// Sigma follows Skia's shadow approximation for a blur radius.
pub fn gaussian_blur_alpha(grid: &mut Vec<f32>, w: usize, h: usize, radius: f32) {
    if w == 0 || h == 0 || radius <= 0.05 {
        return;
    }
    let sigma = (radius * 0.577_35 + 0.5).max(0.4);
    let half = ((sigma * 3.0).ceil() as i32).max(1);
    let mut kernel = Vec::new();
    let mut sum = 0.0f32;
    for i in -half..=half {
        let v = (-(i as f32 * i as f32) / (2.0 * sigma * sigma)).exp();
        kernel.push(v);
        sum += v;
    }
    for v in &mut kernel {
        *v /= sum;
    }
    // Fila a fila y peso a peso, para que se vectorice.
    let add = |out: &mut [f32], src: &[f32], k: f32| out.iter_mut().zip(src).for_each(|(o, s)| *o += s * k);
    let pad = half as usize;
    let mut tmp = vec![0f32; w * h];
    let mut wide = vec![0f32; w + 2 * pad];
    for (row, out) in grid.chunks_exact(w).zip(tmp.chunks_exact_mut(w)) {
        wide[..pad].fill(row[0]);
        wide[pad..pad + w].copy_from_slice(row);
        wide[pad + w..].fill(row[w - 1]);
        for (ki, kv) in kernel.iter().enumerate() { add(out, &wide[ki..ki + w], *kv); }
    }
    for (y, out) in grid.chunks_exact_mut(w).enumerate() {
        out.fill(0.0);
        for (ki, kv) in kernel.iter().enumerate() {
            let sy = (y as i32 + ki as i32 - half).clamp(0, h as i32 - 1) as usize;
            add(out, &tmp[sy * w..(sy + 1) * w], *kv);
        }
    }
}

/// Text with an Android shadow layer: the glyph alpha mask is
/// Gaussian-blurred, offset by (dx, dy) and composited in the
/// shadow colour under the text. No hard offset copy, so no
/// dented black fringe around labels.
fn draw_text_shadowed(
    fb: &mut Framebuffer,
    clip: (i32, i32, i32, i32),
    x: i32,
    y: i32,
    text: &str,
    text_size_sp: f32,
    bold: bool,
    color: u32,
    shadow: TextShadow,
) {
    let label = text_coverage(text, text_size_sp, bold);
    let alpha = (shadow.color >> 24) as u8;
    if !label.pixels.is_empty() && alpha != 0 {
        let mut cached = label.shadow_mask(shadow.radius);
        let mask = cached.as_ref().unwrap();
        let ox = x + mask.left + shadow.dx.round() as i32;
        let oy = y + mask.top + shadow.dy.round() as i32;
        if fb.recorded() {
            fb.rec_mask(mask.texture(), clip, ox, oy, shadow.color);
        } else { for (gy, row) in mask.pixels.chunks_exact(mask.width).enumerate() {
            let py = oy + gy as i32;
            if py < clip.1 || py >= clip.1 + clip.3 { continue; }
            for (gx, &a) in row.iter().enumerate() {
                let px = ox + gx as i32;
                let a = (a * alpha as f32 + 0.5) as u8;
                if a != 0 && in_clip(clip, px, py) {
                    fb.blend_pixel(px, py, ((a as u32) << 24) | (shadow.color & 0x00ff_ffff));
                }
            }
        } }
        // At most 256 KiB per cached shadow.
        if mask.pixels.len() > 65536 { *cached = None; }
    }
    draw_text(fb, clip, x, y, text, text_size_sp, bold, color);
}

/// Draw text into a GuiImage (Canvas.drawText on a Bitmap).
/// `y` is the baseline, as in Android Canvas.
pub fn draw_text_on_image(img: &mut GuiImage, x: i32, baseline_y: i32, text: &str, size: f32, bold: bool, color: u32) {
    draw_text_on_image_shadowed(img, x, baseline_y, text, size, bold, color, None);
}

/// Canvas.drawText with a Paint shadow layer, if the paint has one.
pub fn draw_text_on_image_shadowed(img: &mut GuiImage, x: i32, baseline_y: i32, text: &str, size: f32, bold: bool, color: u32, shadow: Option<TextShadow>) {
    let clip = (0, 0, img.width as i32, img.height as i32);
    draw_text_on_image_clipped(img, clip, x, baseline_y, text, size, bold, color, shadow);
}

#[allow(clippy::too_many_arguments)]
fn draw_text_on_image_clipped(img: &mut GuiImage, clip: (i32, i32, i32, i32), x: i32, baseline_y: i32, text: &str, size: f32, bold: bool, color: u32, shadow: Option<TextShadow>) {
    // draw_text positions by line-box top; convert baseline -> top.
    let top = baseline_y - text_ascent(size, bold) as i32;
    on_image(img, |fb| match shadow {
        Some(sh) => draw_text_shadowed(fb, clip, x, top, text, size, bold, color, sh),
        None => draw_text(fb, clip, x, top, text, size, bold, color),
    });
}

/// De la línea base al borde de arriba de la línea, en píxeles enteros.
fn text_ascent(size: f32, bold: bool) -> f32 {
    if modern() { font(bold).as_scaled(em_scale(font(bold), size)).ascent().round() }
    else { (line_height(size) as f32 * 0.8).floor() }
}

/// Dibuja en una imagen como si fuera una pantalla, anotando si es un lienzo.
pub(crate) fn on_image(img: &mut GuiImage, f: impl FnOnce(&mut Framebuffer)) {
    if crate::record::is_canvas(img) {
        crate::record::on_canvas(img, f);
        return;
    }
    let mut fb = Framebuffer { width: img.width, height: img.height, pixels: std::mem::take(&mut img.pixels), rec: None };
    f(&mut fb);
    img.pixels = fb.pixels;
}

/// Fill a rect of a GuiImage (Canvas.drawRect/drawColor).
pub fn fill_image_rect(img: &mut GuiImage, x: i32, y: i32, w: i32, h: i32, color: u32) {
    on_image(img, |fb| fb.fill_rect(x, y, w, h, color));
}


// ---- Software rasterizer: Canvas / Paint / Path (Android 2.2) ----
//
// Real shape rasterising over a GuiImage: shapes are flattened to
// polygons (curves/arcs subdivided), transformed by the canvas
// affine matrix, and scan-converted with 4x4 supersampling
// coverage when the paint is anti-aliased (1 sample otherwise).
// Paint state honoured: style fill/stroke/fill-and-stroke, stroke
// width/cap/join/miter, alpha, shader (linear/radial/sweep/bitmap
// with TileMode), PorterDuff xfermode, color filter
// (PorterDuff/lighting/color-matrix), blur mask filter and path
// effects (dash/corner/discrete, compose/sum). Declared limits:
// stroke outlines are built in user space and then transformed
// (non-uniform scale distorts stroke width like a transformed
// outline, not Skia's device-space stroke), text under a
// non-identity matrix is rendered then bitmap-transformed, and
// ComposeShader blends with its PorterDuff mode only.

pub type Pt = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix2D {
    pub a: f32, pub b: f32, pub c: f32,
    pub d: f32, pub e: f32, pub f: f32,
}

impl Default for Matrix2D {
    fn default() -> Self { Matrix2D::identity() }
}

impl Matrix2D {
    pub fn identity() -> Matrix2D {
        Matrix2D { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 }
    }
    pub fn translate(tx: f32, ty: f32) -> Matrix2D {
        Matrix2D { e: tx, f: ty, ..Matrix2D::identity() }
    }
    pub fn scale(sx: f32, sy: f32) -> Matrix2D {
        Matrix2D { a: sx, d: sy, ..Matrix2D::identity() }
    }
    pub fn rotate_deg(deg: f32) -> Matrix2D {
        let r = deg.to_radians();
        let (s, c) = (r.sin(), r.cos());
        Matrix2D { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }
    }
    pub fn skew(kx: f32, ky: f32) -> Matrix2D {
        Matrix2D { c: kx, b: ky, ..Matrix2D::identity() }
    }
    /// self ∘ other: `other` applies to points first.
    pub fn multiply(self, other: Matrix2D) -> Matrix2D {
        Matrix2D {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            e: self.a * other.e + self.c * other.f + self.e,
            f: self.b * other.e + self.d * other.f + self.f,
        }
    }
    pub fn map(self, x: f32, y: f32) -> Pt {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }
    pub fn invert(self) -> Option<Matrix2D> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-12 { return None; }
        let inv = Matrix2D {
            a: self.d / det, b: -self.b / det,
            c: -self.c / det, d: self.a / det,
            e: 0.0, f: 0.0,
        };
        let (e, f) = inv.map(-self.e, -self.f);
        Some(Matrix2D { e, f, ..inv })
    }
    pub fn avg_scale(self) -> f32 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }
    pub fn is_identity(self) -> bool { self == Matrix2D::identity() }
    /// Android Matrix.getValues order (row-major 3x3, no perspective).
    pub fn values(self) -> [f32; 9] {
        [self.a, self.c, self.e, self.b, self.d, self.f, 0.0, 0.0, 1.0]
    }
    pub fn from_values(v: &[f32]) -> Matrix2D {
        let g = |i: usize, dflt: f32| v.get(i).copied().unwrap_or(dflt);
        Matrix2D { a: g(0, 1.0), c: g(1, 0.0), e: g(2, 0.0),
                   b: g(3, 0.0), d: g(4, 1.0), f: g(5, 0.0) }
    }
    /// `Matrix.setRectToRect`: de un rectángulo a otro. `fit`: 0 deforma, y
    /// 1, 2 y 3 guardan la proporción al principio, en el centro o al final.
    pub fn rect_to_rect(src: (f32, f32, f32, f32), dst: (f32, f32, f32, f32), fit: i32) -> Option<Matrix2D> {
        let (w, h) = (src.2 - src.0, src.3 - src.1);
        if !(w > 0.0 && h > 0.0) { return None; }
        let (dw, dh) = (dst.2 - dst.0, dst.3 - dst.1);
        if !(dw > 0.0 && dh > 0.0) { return Some(Matrix2D::scale(0.0, 0.0)); }
        let (mut sx, mut sy) = (dw / w, dh / h);
        if fit != 0 { sx = sx.min(sy); sy = sx; }
        let part = match fit { 2 => 0.5, 3 => 1.0, _ => 0.0 };
        Some(Matrix2D {
            e: dst.0 - src.0 * sx + (dw - w * sx) * part,
            f: dst.1 - src.1 * sy + (dh - h * sy) * part,
            ..Matrix2D::scale(sx, sy)
        })
    }
    /// `Matrix.setPolyToPoly` sin perspectiva: con cuatro puntos que la
    /// necesiten, None.
    pub fn poly_to_poly(src: &[Pt], dst: &[Pt]) -> Option<Matrix2D> {
        // De (0,0), (1,0) y (0,1) a los puntos; el tercero, si falta, en escuadra.
        let basis = |p: &[Pt]| {
            let o = p[0];
            let u = (p[1].0 - o.0, p[1].1 - o.1);
            let v = p.get(2).map_or((-u.1, u.0), |q| (q.0 - o.0, q.1 - o.1));
            Matrix2D { a: u.0, b: u.1, c: v.0, d: v.1, e: o.0, f: o.1 }
        };
        match src.len() {
            0 => return Some(Matrix2D::identity()),
            1 => return Some(Matrix2D::translate(dst[0].0 - src[0].0, dst[0].1 - src[0].1)),
            _ => {}
        }
        let m = basis(dst).multiply(basis(src).invert()?);
        let fits = src.iter().zip(dst).skip(3).all(|(p, q)| {
            let (x, y) = m.map(p.0, p.1);
            (x - q.0).abs() < 0.5 && (y - q.1).abs() < 0.5
        });
        fits.then_some(m)
    }
    /// Axis-aligned bounds of a rect mapped through the matrix.
    pub fn map_rect_bounds(self, l: f32, t: f32, r: f32, b: f32) -> (f32, f32, f32, f32) {
        let pts = [self.map(l, t), self.map(r, t), self.map(r, b), self.map(l, b)];
        let (mut nl, mut nt, mut nr, mut nb) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in pts {
            nl = nl.min(x); nt = nt.min(y); nr = nr.max(x); nb = nb.max(y);
        }
        (nl, nt, nr, nb)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileMode { Clamp, Repeat, Mirror }
impl TileMode {
    pub fn from_ordinal(o: i32) -> TileMode {
        match o { 1 => TileMode::Repeat, 2 => TileMode::Mirror, _ => TileMode::Clamp }
    }
    pub fn ordinal(self) -> i32 {
        match self { TileMode::Clamp => 0, TileMode::Repeat => 1, TileMode::Mirror => 2 }
    }
    fn apply(self, t: f32) -> f32 {
        match self {
            TileMode::Clamp => t.clamp(0.0, 1.0),
            TileMode::Repeat => t - t.floor(),
            TileMode::Mirror => {
                let m = t.rem_euclid(2.0);
                if m > 1.0 { 2.0 - m } else { m }
            }
        }
    }
    fn apply_coord(self, v: f32, len: usize) -> usize {
        if len == 0 { return 0; }
        let n = len as f32;
        let wrapped = match self {
            TileMode::Clamp => v.clamp(0.0, n - 1.0),
            TileMode::Repeat => v.rem_euclid(n),
            TileMode::Mirror => {
                let m = v.rem_euclid(2.0 * n);
                if m >= n { 2.0 * n - 1.0 - m } else { m }
            }
        };
        (wrapped.floor() as i32).clamp(0, len as i32 - 1) as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PorterDuffMode {
    Clear, Src, Dst, SrcOver, DstOver, SrcIn, DstIn, SrcOut, DstOut,
    SrcAtop, DstAtop, Xor, Darken, Lighten, Multiply, Screen, Add, Overlay,
}
impl PorterDuffMode {
    pub fn from_ordinal(o: i32) -> PorterDuffMode {
        use PorterDuffMode::*;
        match o {
            0 => Clear, 1 => Src, 2 => Dst, 4 => DstOver, 5 => SrcIn,
            6 => DstIn, 7 => SrcOut, 8 => DstOut, 9 => SrcAtop,
            10 => DstAtop, 11 => Xor, 12 => Darken, 13 => Lighten,
            14 => Multiply, 15 => Screen, 16 => Add, 17 => Overlay,
            _ => SrcOver,
        }
    }
    pub fn ordinal(self) -> i32 {
        use PorterDuffMode::*;
        match self {
            Clear => 0, Src => 1, Dst => 2, SrcOver => 3, DstOver => 4,
            SrcIn => 5, DstIn => 6, SrcOut => 7, DstOut => 8,
            SrcAtop => 9, DstAtop => 10, Xor => 11, Darken => 12,
            Lighten => 13, Multiply => 14, Screen => 15, Add => 16,
            Overlay => 17,
        }
    }
}

fn argb_parts(p: u32) -> [f32; 4] {
    const UNIT: [f32; 256] = {
        let mut t = [0.0; 256];
        let mut i = 0;
        while i < 256 { t[i] = i as f32 / 255.0; i += 1; }
        t
    };
    p.to_be_bytes().map(|c| UNIT[c as usize])
}
fn argb_from(a: f32, r: f32, g: f32, b: f32) -> u32 {
    // `round()` de un número positivo, sin llamar a la biblioteca de C.
    let c = |v: f32| {
        let v = v.clamp(0.0, 1.0) * 255.0;
        let whole = v as i32;
        whole as u32 + (v - whole as f32 >= 0.5) as u32
    };
    (c(a) << 24) | (c(r) << 16) | (c(g) << 8) | c(b)
}

/// PorterDuff compositing in premultiplied alpha (Skia formulas).
pub fn porter_duff_composite(src: u32, dst: u32, mode: PorterDuffMode) -> u32 {
    use PorterDuffMode::*;
    // Los dos casos de casi todos los píxeles: tapar y no tocar.
    if mode == SrcOver {
        if src >> 24 == 0xff { return src; }
        if src >> 24 == 0 { return if dst >> 24 == 0 { 0 } else { dst }; }
        if dst >> 24 == 0 { return src; }
    }
    let [sa, sr, sg, sb] = argb_parts(src);
    let [da, dr, dg, db] = argb_parts(dst);
    let sc = [sr * sa, sg * sa, sb * sa];
    let dc = [dr * da, dg * da, db * da];
    let (ao, co): (f32, [f32; 3]) = match mode {
        Clear => (0.0, [0.0; 3]),
        Src => (sa, sc),
        Dst => (da, dc),
        Add => (sa + da, [sc[0] + dc[0], sc[1] + dc[1], sc[2] + dc[2]]),
        Darken | Lighten | Multiply | Screen | Overlay => {
            let blend = |cb: f32, cs: f32| match mode {
                Darken => cb.min(cs),
                Lighten => cb.max(cs),
                Multiply => cb * cs,
                Screen => 1.0 - (1.0 - cb) * (1.0 - cs),
                _ => if cb <= 0.5 { 2.0 * cb * cs } else { 1.0 - 2.0 * (1.0 - cb) * (1.0 - cs) },
            };
            let ao = sa + da - sa * da;
            let mut co = [0.0; 3];
            for i in 0..3 {
                let cs = if sa > 0.0 { sc[i] / sa } else { 0.0 };
                let cb = if da > 0.0 { dc[i] / da } else { 0.0 };
                co[i] = sa * da * blend(cb, cs) + sc[i] * (1.0 - da) + dc[i] * (1.0 - sa);
            }
            (ao, co)
        }
        _ => {
            let (fs, fd) = match mode {
                SrcOver => (1.0, 1.0 - sa),
                DstOver => (1.0 - da, 1.0),
                SrcIn => (da, 0.0),
                DstIn => (0.0, sa),
                SrcOut => (1.0 - da, 0.0),
                DstOut => (0.0, 1.0 - sa),
                SrcAtop => (da, 1.0 - sa),
                DstAtop => (1.0 - da, sa),
                Xor => (1.0 - da, 1.0 - sa),
                _ => (1.0, 1.0 - sa),
            };
            (sa * fs + da * fd,
             [sc[0] * fs + dc[0] * fd, sc[1] * fs + dc[1] * fd, sc[2] * fs + dc[2] * fd])
        }
    };
    if ao <= 0.0 { return 0; }
    argb_from(ao, co[0] / ao, co[1] / ao, co[2] / ao)
}

fn lerp_color(c0: u32, c1: u32, t: f32) -> u32 {
    // Premultiplied interpolation, like Skia gradients.
    let [a0, r0, g0, b0] = argb_parts(c0);
    let [a1, r1, g1, b1] = argb_parts(c1);
    let a = a0 + (a1 - a0) * t;
    if a <= 0.0 { return 0; }
    let mix = |x: f32, y: f32, ax: f32, ay: f32| {
        ((x * ax) + (y * ay - x * ax) * t) / a
    };
    argb_from(a, mix(r0, r1, a0, a1), mix(g0, g1, a0, a1), mix(b0, b1, a0, a1))
}

fn gradient_color(colors: &[u32], positions: &[f32], t: f32) -> u32 {
    if colors.is_empty() { return 0; }
    if colors.len() == 1 { return colors[0]; }
    let pos = |i: usize| -> f32 {
        if positions.len() == colors.len() {
            positions[i]
        } else {
            i as f32 / (colors.len() - 1) as f32
        }
    };
    if t <= pos(0) { return colors[0]; }
    for i in 1..colors.len() {
        if t <= pos(i) {
            let span = (pos(i) - pos(i - 1)).max(1e-6);
            return lerp_color(colors[i - 1], colors[i], (t - pos(i - 1)) / span);
        }
    }
    *colors.last().unwrap()
}

#[derive(Debug, Clone, PartialEq)]
pub enum ShaderKind {
    Linear { x0: f32, y0: f32, x1: f32, y1: f32, colors: Vec<u32>, positions: Vec<f32>, tile: TileMode },
    Radial { cx: f32, cy: f32, radius: f32, colors: Vec<u32>, positions: Vec<f32>, tile: TileMode },
    Sweep { cx: f32, cy: f32, colors: Vec<u32>, positions: Vec<f32> },
    Bitmap { image: GuiImage, tile_x: TileMode, tile_y: TileMode },
    Compose { a: Box<Shader>, b: Box<Shader>, mode: PorterDuffMode },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shader {
    pub kind: ShaderKind,
    pub local: Matrix2D,
}

impl Shader {
    pub fn new(kind: ShaderKind) -> Shader {
        Shader { kind, local: Matrix2D::identity() }
    }
    pub fn sample(&self, x: f32, y: f32) -> u32 {
        let (x, y) = match self.local.invert() {
            Some(inv) => inv.map(x, y),
            None => (x, y),
        };
        match &self.kind {
            ShaderKind::Linear { x0, y0, x1, y1, colors, positions, tile } => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len2 = dx * dx + dy * dy;
                let t = if len2 <= 0.0 { 0.0 } else { ((x - x0) * dx + (y - y0) * dy) / len2 };
                gradient_color(colors, positions, tile.apply(t))
            }
            ShaderKind::Radial { cx, cy, radius, colors, positions, tile } => {
                let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                let t = if *radius <= 0.0 { 1.0 } else { d / radius };
                gradient_color(colors, positions, tile.apply(t))
            }
            ShaderKind::Sweep { cx, cy, colors, positions } => {
                let mut t = (y - cy).atan2(x - cx) / std::f32::consts::TAU;
                if t < 0.0 { t += 1.0; }
                gradient_color(colors, positions, t)
            }
            ShaderKind::Bitmap { image, tile_x, tile_y } => {
                if image.width == 0 || image.height == 0 { return 0; }
                let px = tile_x.apply_coord(x, image.width);
                let py = tile_y.apply_coord(y, image.height);
                image.pixel(px, py)
            }
            ShaderKind::Compose { a, b, mode } => {
                porter_duff_composite(b.sample(x, y), a.sample(x, y), *mode)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ColorFilterKind {
    PorterDuff { color: u32, mode: PorterDuffMode },
    Lighting { mul: u32, add: u32 },
    ColorMatrix([f32; 20]),
}

impl ColorFilterKind {
    pub fn apply(&self, color: u32) -> u32 {
        match self {
            ColorFilterKind::PorterDuff { color: fc, mode } => {
                porter_duff_composite(*fc, color, *mode)
            }
            ColorFilterKind::Lighting { mul, add } => {
                let a = (color >> 24) & 0xff;
                let ch = |shift: u32| -> u32 {
                    let c = (color >> shift) & 0xff;
                    let m = (mul >> shift) & 0xff;
                    let d = (add >> shift) & 0xff;
                    (c * m / 255 + d).min(255)
                };
                (a << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
            }
            ColorFilterKind::ColorMatrix(m) => {
                let [a, r, g, b] = argb_parts(color);
                let v = [r * 255.0, g * 255.0, b * 255.0, a * 255.0];
                let row = |i: usize| -> f32 {
                    (m[i * 5] * v[0] + m[i * 5 + 1] * v[1] + m[i * 5 + 2] * v[2]
                        + m[i * 5 + 3] * v[3] + m[i * 5 + 4]) / 255.0
                };
                argb_from(row(3), row(0), row(1), row(2))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlurStyle { Normal, Solid, Outer, Inner }
impl BlurStyle {
    pub fn from_ordinal(o: i32) -> BlurStyle {
        match o { 1 => BlurStyle::Solid, 2 => BlurStyle::Outer, 3 => BlurStyle::Inner, _ => BlurStyle::Normal }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaskFilterKind {
    pub radius: f32,
    pub style: BlurStyle,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PathEffectKind {
    Dash { intervals: Vec<f32>, phase: f32 },
    Corner { radius: f32 },
    Discrete { segment_length: f32, deviation: f32 },
    Compose { outer: Box<PathEffectKind>, inner: Box<PathEffectKind> },
    Sum { first: Box<PathEffectKind>, second: Box<PathEffectKind> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintStyle { Fill, Stroke, FillAndStroke }
impl PaintStyle {
    pub fn from_ordinal(o: i32) -> PaintStyle {
        match o { 1 => PaintStyle::Stroke, 2 => PaintStyle::FillAndStroke, _ => PaintStyle::Fill }
    }
    pub fn ordinal(self) -> i32 {
        match self { PaintStyle::Fill => 0, PaintStyle::Stroke => 1, PaintStyle::FillAndStroke => 2 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeCap { Butt, Round, Square }
impl StrokeCap {
    pub fn from_ordinal(o: i32) -> StrokeCap {
        match o { 1 => StrokeCap::Round, 2 => StrokeCap::Square, _ => StrokeCap::Butt }
    }
    pub fn ordinal(self) -> i32 {
        match self { StrokeCap::Butt => 0, StrokeCap::Round => 1, StrokeCap::Square => 2 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeJoin { Miter, Round, Bevel }
impl StrokeJoin {
    pub fn from_ordinal(o: i32) -> StrokeJoin {
        match o { 1 => StrokeJoin::Round, 2 => StrokeJoin::Bevel, _ => StrokeJoin::Miter }
    }
    pub fn ordinal(self) -> i32 {
        match self { StrokeJoin::Miter => 0, StrokeJoin::Round => 1, StrokeJoin::Bevel => 2 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillType { Winding, EvenOdd, InverseWinding, InverseEvenOdd }
impl FillType {
    pub fn from_ordinal(o: i32) -> FillType {
        match o {
            1 => FillType::EvenOdd, 2 => FillType::InverseWinding,
            3 => FillType::InverseEvenOdd, _ => FillType::Winding,
        }
    }
    pub fn ordinal(self) -> i32 {
        match self {
            FillType::Winding => 0, FillType::EvenOdd => 1,
            FillType::InverseWinding => 2, FillType::InverseEvenOdd => 3,
        }
    }
    pub fn is_inverse(self) -> bool {
        matches!(self, FillType::InverseWinding | FillType::InverseEvenOdd)
    }
    pub fn toggled_inverse(self) -> FillType {
        match self {
            FillType::Winding => FillType::InverseWinding,
            FillType::InverseWinding => FillType::Winding,
            FillType::EvenOdd => FillType::InverseEvenOdd,
            FillType::InverseEvenOdd => FillType::EvenOdd,
        }
    }
}

/// Paint state as the rasterizer consumes it (mirrors the Java
/// Paint object's fields; see android.rs paint_data).
#[derive(Debug, Clone, PartialEq)]
pub struct PaintData {
    pub color: u32,
    pub style: PaintStyle,
    pub stroke_width: f32,
    pub stroke_cap: StrokeCap,
    pub stroke_join: StrokeJoin,
    pub stroke_miter: f32,
    pub anti_alias: bool,
    pub filter_bitmap: bool,
    pub dither: bool,
    pub shader: Option<Shader>,
    pub xfermode: Option<PorterDuffMode>,
    pub color_filter: Option<ColorFilterKind>,
    pub mask_filter: Option<MaskFilterKind>,
    pub path_effect: Option<PathEffectKind>,
    pub text_size: f32,
    /// 0 left, 1 center, 2 right (Paint.Align ordinals).
    pub text_align: i32,
    pub fake_bold: bool,
    pub underline: bool,
    pub strike_thru: bool,
    pub shadow: Option<TextShadow>,
}

impl Default for PaintData {
    fn default() -> Self {
        PaintData {
            color: 0xff00_0000,
            style: PaintStyle::Fill,
            stroke_width: 0.0,
            stroke_cap: StrokeCap::Butt,
            stroke_join: StrokeJoin::Miter,
            stroke_miter: 4.0,
            anti_alias: false,
            filter_bitmap: false,
            dither: false,
            shader: None,
            xfermode: None,
            color_filter: None,
            mask_filter: None,
            path_effect: None,
            text_size: 12.0,
            text_align: 0,
            fake_bold: false,
            underline: false,
            strike_thru: false,
            shadow: None,
        }
    }
}

impl PaintData {
    /// Source colour at a user-space point: shader (or paint
    /// colour), paint alpha applied over a shader, colour filter.
    pub fn shade(&self, x: f32, y: f32) -> u32 {
        let mut color = match &self.shader {
            Some(shader) => {
                let c = shader.sample(x, y);
                let paint_alpha = (self.color >> 24) & 0xff;
                if paint_alpha == 0xff {
                    c
                } else {
                    let a = ((c >> 24) & 0xff) * paint_alpha / 255;
                    (a << 24) | (c & 0x00ff_ffff)
                }
            }
            None => self.color,
        };
        if let Some(filter) = &self.color_filter {
            color = filter.apply(color);
        }
        color
    }
    pub fn mode(&self) -> PorterDuffMode {
        self.xfermode.unwrap_or(PorterDuffMode::SrcOver)
    }
    /// `shade` for many pixels of one fill: the shader's inverse
    /// local matrix is computed once and a gradient colour is reused
    /// while its parameter does not change (whole rows of a vertical
    /// gradient). Same results as `shade`.
    pub fn shade_cached(&self, cache: &mut ShadeCache, x: f32, y: f32) -> u32 {
        let Some(shader) = &self.shader else { return self.shade(x, y) };
        let inv = *cache.inv.get_or_insert_with(|| shader.local.invert());
        let (lx, ly) = match inv { Some(m) => m.map(x, y), None => (x, y) };
        let t = match &shader.kind {
            ShaderKind::Linear { x0, y0, x1, y1, tile, .. } => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len2 = dx * dx + dy * dy;
                tile.apply(if len2 <= 0.0 { 0.0 } else { ((lx - x0) * dx + (ly - y0) * dy) / len2 })
            }
            ShaderKind::Radial { cx, cy, radius, tile, .. } => {
                let d = ((lx - cx).powi(2) + (ly - cy).powi(2)).sqrt();
                tile.apply(if *radius <= 0.0 { 1.0 } else { d / radius })
            }
            _ => return self.shade(x, y),
        };
        if cache.last.is_some_and(|(lt, _)| lt.to_bits() == t.to_bits()) {
            return cache.last.unwrap().1;
        }
        let c = match &shader.kind {
            ShaderKind::Linear { colors, positions, .. } | ShaderKind::Radial { colors, positions, .. } => {
                gradient_color(colors, positions, t)
            }
            _ => unreachable!(),
        };
        let mut color = {
            let paint_alpha = (self.color >> 24) & 0xff;
            if paint_alpha == 0xff {
                c
            } else {
                let a = ((c >> 24) & 0xff) * paint_alpha / 255;
                (a << 24) | (c & 0x00ff_ffff)
            }
        };
        if let Some(filter) = &self.color_filter {
            color = filter.apply(color);
        }
        cache.last = Some((t, color));
        color
    }
}

/// Per-fill memo for `PaintData::shade_cached`.
#[derive(Default)]
pub struct ShadeCache {
    inv: Option<Option<Matrix2D>>,
    last: Option<(f32, u32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PathCmd {
    Move(f32, f32),
    Line(f32, f32),
    Quad(f32, f32, f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    /// Elliptical arc segment; angles in degrees, 0 at 3 o'clock,
    /// positive clockwise (Android convention, y down).
    Arc { rect: (f32, f32, f32, f32), start: f32, sweep: f32, force_move: bool },
    Close,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PathData {
    pub cmds: Vec<PathCmd>,
    pub fill_type: FillType,
}

impl Default for FillType {
    fn default() -> Self { FillType::Winding }
}

/// One flattened subpath: points plus whether it closes back.
pub type SubPath = (Vec<Pt>, bool);

fn arc_point(rect: (f32, f32, f32, f32), deg: f32) -> Pt {
    let (l, t, r, b) = rect;
    let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
    let (rx, ry) = ((r - l) / 2.0, (b - t) / 2.0);
    let a = deg.to_radians();
    (cx + rx * a.cos(), cy + ry * a.sin())
}

fn arc_points(rect: (f32, f32, f32, f32), start: f32, sweep: f32) -> Vec<Pt> {
    let steps = ((sweep.abs() / 6.0).ceil() as usize).clamp(2, 128);
    (0..=steps)
        .map(|i| arc_point(rect, start + sweep * i as f32 / steps as f32))
        .collect()
}

impl PathData {
    pub fn new() -> PathData { PathData::default() }
    pub fn is_empty(&self) -> bool {
        !self.cmds.iter().any(|c| !matches!(c, PathCmd::Move(..)))
    }
    pub fn move_to(&mut self, x: f32, y: f32) { self.cmds.push(PathCmd::Move(x, y)); }
    /// Dónde está el lápiz. Un `moveTo` cuenta aunque aún no haya trazo.
    pub fn current(&self) -> (f32, f32) {
        match self.cmds.last() {
            Some(PathCmd::Move(x, y) | PathCmd::Line(x, y) | PathCmd::Quad(_, _, x, y) | PathCmd::Cubic(_, _, _, _, x, y)) => (*x, *y),
            None => (0.0, 0.0),
            _ => self.flatten().last().and_then(|(pts, _)| pts.last().copied()).unwrap_or((0.0, 0.0)),
        }
    }
    pub fn line_to(&mut self, x: f32, y: f32) { self.cmds.push(PathCmd::Line(x, y)); }
    pub fn quad_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32) {
        self.cmds.push(PathCmd::Quad(x1, y1, x2, y2));
    }
    pub fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32) {
        self.cmds.push(PathCmd::Cubic(x1, y1, x2, y2, x3, y3));
    }
    pub fn arc_to(&mut self, rect: (f32, f32, f32, f32), start: f32, sweep: f32, force_move: bool) {
        self.cmds.push(PathCmd::Arc { rect, start, sweep, force_move });
    }
    pub fn close(&mut self) { self.cmds.push(PathCmd::Close); }
    pub fn reset(&mut self) { self.cmds.clear(); self.fill_type = FillType::Winding; }
    pub fn rewind(&mut self) { self.cmds.clear(); }

    fn directed(pts: &mut Vec<Pt>, ccw: bool) {
        // Android Direction.CW is clockwise on screen (y down):
        // positive signed area in y-down coordinates.
        let mut area = 0.0f32;
        for i in 0..pts.len() {
            let (x0, y0) = pts[i];
            let (x1, y1) = pts[(i + 1) % pts.len()];
            area += x0 * y1 - x1 * y0;
        }
        if (area > 0.0) == ccw { pts.reverse(); }
    }
    fn add_polygon(&mut self, mut pts: Vec<Pt>, ccw: bool) {
        if pts.len() < 2 { return; }
        Self::directed(&mut pts, ccw);
        self.move_to(pts[0].0, pts[0].1);
        for p in &pts[1..] { self.line_to(p.0, p.1); }
        self.close();
    }
    pub fn add_rect(&mut self, l: f32, t: f32, r: f32, b: f32, ccw: bool) {
        self.add_polygon(vec![(l, t), (r, t), (r, b), (l, b)], ccw);
    }
    pub fn add_round_rect(&mut self, rect: (f32, f32, f32, f32), rx: f32, ry: f32, ccw: bool) {
        let (l, t, r, b) = rect;
        let rx = rx.min((r - l) / 2.0).max(0.0);
        let ry = ry.min((b - t) / 2.0).max(0.0);
        let mut pts = Vec::new();
        for (crect, start) in [
            ((r - 2.0 * rx, t, r, t + 2.0 * ry), -90.0),
            ((r - 2.0 * rx, b - 2.0 * ry, r, b), 0.0),
            ((l, b - 2.0 * ry, l + 2.0 * rx, b), 90.0),
            ((l, t, l + 2.0 * rx, t + 2.0 * ry), 180.0),
        ] {
            pts.extend(arc_points(crect, start, 90.0));
        }
        self.add_polygon(pts, ccw);
    }
    pub fn add_oval(&mut self, rect: (f32, f32, f32, f32), ccw: bool) {
        // Sweep sign carries the direction for a full ellipse.
        let sweep = if ccw { -360.0 } else { 360.0 };
        let start = arc_point(rect, 0.0);
        self.move_to(start.0, start.1);
        self.arc_to(rect, 0.0, sweep, false);
        self.close();
    }
    pub fn add_circle(&mut self, cx: f32, cy: f32, radius: f32, ccw: bool) {
        self.add_oval((cx - radius, cy - radius, cx + radius, cy + radius), ccw);
    }
    pub fn add_arc(&mut self, rect: (f32, f32, f32, f32), start: f32, sweep: f32) {
        let p = arc_point(rect, start);
        self.move_to(p.0, p.1);
        self.arc_to(rect, start, sweep, false);
    }
    pub fn add_path(&mut self, other: &PathData, dx: f32, dy: f32) {
        for cmd in &other.cmds {
            self.cmds.push(match *cmd {
                PathCmd::Move(x, y) => PathCmd::Move(x + dx, y + dy),
                PathCmd::Line(x, y) => PathCmd::Line(x + dx, y + dy),
                PathCmd::Quad(x1, y1, x2, y2) => PathCmd::Quad(x1 + dx, y1 + dy, x2 + dx, y2 + dy),
                PathCmd::Cubic(x1, y1, x2, y2, x3, y3) => {
                    PathCmd::Cubic(x1 + dx, y1 + dy, x2 + dx, y2 + dy, x3 + dx, y3 + dy)
                }
                PathCmd::Arc { rect, start, sweep, force_move } => PathCmd::Arc {
                    rect: (rect.0 + dx, rect.1 + dy, rect.2 + dx, rect.3 + dy),
                    start, sweep, force_move,
                },
                PathCmd::Close => PathCmd::Close,
            });
        }
    }
    pub fn offset(&mut self, dx: f32, dy: f32) {
        let mut copy = PathData::new();
        copy.add_path(self, dx, dy);
        self.cmds = copy.cmds;
    }
    pub fn transform(&mut self, m: Matrix2D) {
        // Bake the matrix into flattened geometry (arcs/curves
        // become line segments; exact for affine maps of the
        // flattened outline).
        let subs = self.flatten();
        self.cmds.clear();
        for (pts, closed) in subs {
            if pts.is_empty() { continue; }
            let p0 = m.map(pts[0].0, pts[0].1);
            self.move_to(p0.0, p0.1);
            for p in &pts[1..] {
                let q = m.map(p.0, p.1);
                self.line_to(q.0, q.1);
            }
            if closed { self.close(); }
        }
    }
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut out: Option<(f32, f32, f32, f32)> = None;
        for (pts, _) in self.flatten() {
            for (x, y) in pts {
                out = Some(match out {
                    None => (x, y, x, y),
                    Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x), b.max(y)),
                });
            }
        }
        out
    }
    /// Flatten curves/arcs to polylines (adaptive subdivision).
    pub fn flatten(&self) -> Vec<SubPath> {
        fn flat_quad(p0: Pt, p1: Pt, p2: Pt, out: &mut Vec<Pt>, depth: u32) {
            let mid = ((p0.0 + 2.0 * p1.0 + p2.0) / 4.0, (p0.1 + 2.0 * p1.1 + p2.1) / 4.0);
            let chord_mid = ((p0.0 + p2.0) / 2.0, (p0.1 + p2.1) / 2.0);
            let err = ((mid.0 - chord_mid.0).powi(2) + (mid.1 - chord_mid.1).powi(2)).sqrt();
            if err < 0.25 || depth >= 10 {
                out.push(p2);
                return;
            }
            let a = ((p0.0 + p1.0) / 2.0, (p0.1 + p1.1) / 2.0);
            let b = ((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0);
            let m = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            flat_quad(p0, a, m, out, depth + 1);
            flat_quad(m, b, p2, out, depth + 1);
        }
        fn flat_cubic(p0: Pt, p1: Pt, p2: Pt, p3: Pt, out: &mut Vec<Pt>, depth: u32) {
            let d = |p: Pt, q: Pt| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
            let err = d(p1, p0).max(d(p2, p3));
            let chord = d(p0, p3);
            if depth >= 12 || (err < 0.5 && chord < 4.0) {
                out.push(p3);
                return;
            }
            let mid = |p: Pt, q: Pt| ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
            let (a, b, c) = (mid(p0, p1), mid(p1, p2), mid(p2, p3));
            let (e, f) = (mid(a, b), mid(b, c));
            let m = mid(e, f);
            flat_cubic(p0, a, e, m, out, depth + 1);
            flat_cubic(m, f, c, p3, out, depth + 1);
        }
        let mut subs: Vec<SubPath> = Vec::new();
        let mut cur: Vec<Pt> = Vec::new();
        let mut cur_closed = false;
        let mut start: Pt = (0.0, 0.0);
        let mut pos: Pt = (0.0, 0.0);
        let mut have_pos = false;
        let flush = |cur: &mut Vec<Pt>, closed: &mut bool, subs: &mut Vec<SubPath>| {
            if cur.len() >= 2 || (*closed && !cur.is_empty()) {
                subs.push((std::mem::take(cur), *closed));
            } else {
                cur.clear();
            }
            *closed = false;
        };
        for cmd in &self.cmds {
            match *cmd {
                PathCmd::Move(x, y) => {
                    flush(&mut cur, &mut cur_closed, &mut subs);
                    cur.push((x, y));
                    start = (x, y);
                    pos = (x, y);
                    have_pos = true;
                }
                PathCmd::Line(x, y) => {
                    if !have_pos { cur.push((0.0, 0.0)); start = (0.0, 0.0); have_pos = true; }
                    cur.push((x, y));
                    pos = (x, y);
                }
                PathCmd::Quad(x1, y1, x2, y2) => {
                    if !have_pos { cur.push((0.0, 0.0)); have_pos = true; }
                    flat_quad(pos, (x1, y1), (x2, y2), &mut cur, 0);
                    pos = (x2, y2);
                }
                PathCmd::Cubic(x1, y1, x2, y2, x3, y3) => {
                    if !have_pos { cur.push((0.0, 0.0)); have_pos = true; }
                    flat_cubic(pos, (x1, y1), (x2, y2), (x3, y3), &mut cur, 0);
                    pos = (x3, y3);
                }
                PathCmd::Arc { rect, start: a0, sweep, force_move } => {
                    let pts = arc_points(rect, a0, sweep);
                    if force_move || !have_pos {
                        flush(&mut cur, &mut cur_closed, &mut subs);
                        cur.push(pts[0]);
                        start = pts[0];
                    }
                    for p in &pts[1..] { cur.push(*p); }
                    pos = *pts.last().unwrap();
                    have_pos = true;
                }
                PathCmd::Close => {
                    if have_pos && !cur.is_empty() {
                        cur_closed = true;
                        pos = start;
                        flush(&mut cur, &mut cur_closed, &mut subs);
                        cur.push(start);
                        have_pos = true;
                    }
                }
            }
        }
        flush(&mut cur, &mut cur_closed, &mut subs);
        subs
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionOp { Difference, Intersect, Union, Xor, ReverseDifference, Replace }
impl RegionOp {
    pub fn from_ordinal(o: i32) -> RegionOp {
        match o {
            0 => RegionOp::Difference, 2 => RegionOp::Union, 3 => RegionOp::Xor,
            4 => RegionOp::ReverseDifference, 5 => RegionOp::Replace,
            _ => RegionOp::Intersect,
        }
    }
    pub fn ordinal(self) -> i32 {
        match self {
            RegionOp::Difference => 0, RegionOp::Intersect => 1, RegionOp::Union => 2,
            RegionOp::Xor => 3, RegionOp::ReverseDifference => 4, RegionOp::Replace => 5,
        }
    }
}

/// Device-space clip: a fold of shape parts with Region ops over
/// an initially-full clip (the canvas bounds are applied again at
/// raster time).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClipRegion {
    pub parts: Vec<(Vec<SubPath>, FillType, RegionOp)>,
    /// Lo puso una app moderna: su borde, si no es recto, se suaviza.
    pub smooth: bool,
}

fn winding_contains(subs: &[SubPath], x: f32, y: f32, even_odd: bool) -> bool {
    let mut winding: i32 = 0;
    let mut crossings: i32 = 0;
    for (pts, _) in subs {
        if pts.len() < 2 { continue; }
        for i in 0..pts.len() {
            let (x0, y0) = pts[i];
            let (x1, y1) = pts[(i + 1) % pts.len()];
            if y0 <= y {
                if y1 > y {
                    let is_left = (x1 - x0) * (y - y0) - (x - x0) * (y1 - y0);
                    if is_left > 0.0 { winding += 1; }
                }
            } else if y1 <= y {
                let is_left = (x1 - x0) * (y - y0) - (x - x0) * (y1 - y0);
                if is_left < 0.0 { winding -= 1; }
            }
            if (y0 > y) != (y1 > y) {
                let xi = x0 + (y - y0) / (y1 - y0) * (x1 - x0);
                if x < xi { crossings += 1; }
            }
        }
    }
    if even_odd { crossings % 2 != 0 } else { winding != 0 }
}

/// Point-in-path for a row of ascending sample x positions at `y`
/// (same rules as `winding_contains`, without the inverse flag).
fn scan_inside(subs: &[SubPath], y: f32, xs: &[f32], even_odd: bool, out: &mut Vec<bool>, cross: &mut Vec<(f32, i32)>) {
    cross.clear();
    for (pts, _) in subs {
        if pts.len() < 2 { continue; }
        for i in 0..pts.len() {
            let (ax, ay) = pts[i];
            let (bx, by) = pts[(i + 1) % pts.len()];
            let dir = if ay <= y && by > y {
                1
            } else if ay > y && by <= y {
                -1
            } else {
                continue;
            };
            cross.push((ax + (y - ay) / (by - ay) * (bx - ax), dir));
        }
    }
    out.clear();
    out.resize(xs.len(), false);
    if cross.is_empty() { return; }
    cross.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let total: i32 = cross.iter().map(|e| e.1).sum();
    // Entre dos cruces todas las muestras son iguales: se rellenan tramos.
    // Only crossings strictly right of x count (x < xi).
    let (n, mut below, mut from) = (cross.len(), 0i32, 0usize);
    for (k, &(at, dir)) in cross.iter().enumerate() {
        let to = from + xs[from..].partition_point(|x| *x < at);
        let inside = if even_odd { (n - k) % 2 == 1 } else { total - below != 0 };
        if inside { out[from..to].fill(true); }
        below += dir;
        from = to;
    }
}

impl ClipRegion {
    /// `contains` for a row of ascending x positions at `y`.
    pub fn row_contains(&self, y: f32, xs: &[f32], out: &mut Vec<bool>, scratch: &mut Vec<(f32, i32)>) {
        out.clear();
        out.resize(xs.len(), true);
        let mut part = Vec::with_capacity(xs.len());
        for (subs, fill, op) in &self.parts {
            scan_inside(subs, y, xs, matches!(fill, FillType::EvenOdd | FillType::InverseEvenOdd), &mut part, scratch);
            let inv = fill.is_inverse();
            for (acc, &p) in out.iter_mut().zip(&part) {
                let inside = p != inv;
                *acc = match op {
                    RegionOp::Intersect => *acc && inside,
                    RegionOp::Difference => *acc && !inside,
                    RegionOp::Union => *acc || inside,
                    RegionOp::Xor => *acc ^ inside,
                    RegionOp::ReverseDifference => !*acc && inside,
                    RegionOp::Replace => inside,
                };
            }
        }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let mut acc = true;
        for (subs, fill, op) in &self.parts {
            let mut inside = winding_contains(
                subs, x, y,
                matches!(fill, FillType::EvenOdd | FillType::InverseEvenOdd),
            );
            if fill.is_inverse() { inside = !inside; }
            acc = match op {
                RegionOp::Intersect => acc && inside,
                RegionOp::Difference => acc && !inside,
                RegionOp::Union => acc || inside,
                RegionOp::Xor => acc ^ inside,
                RegionOp::ReverseDifference => !acc && inside,
                RegionOp::Replace => inside,
            };
        }
        acc
    }
    /// El recorte si es un rectángulo alineado (lo normal: `clipRect`).
    /// Sin recorte, el plano entero.
    pub fn as_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let mut out = (f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY);
        for (subs, fill, op) in &self.parts {
            if !matches!(op, RegionOp::Intersect) || fill.is_inverse() || subs.len() != 1 { return None; }
            let mut pts = subs[0].0.as_slice();
            if pts.len() == 5 && pts[0] == pts[4] { pts = &pts[..4]; }
            let &[p, q, r, s] = pts else { return None };
            let across = p.1 == q.1 && q.0 == r.0 && r.1 == s.1 && s.0 == p.0;
            let down = p.0 == q.0 && q.1 == r.1 && r.0 == s.0 && s.1 == p.1;
            if !across && !down { return None; }
            out = (out.0.max(p.0.min(r.0)), out.1.max(p.1.min(r.1)), out.2.min(p.0.max(r.0)), out.3.min(p.1.max(r.1)));
        }
        Some(out)
    }
    /// Recorte con forma (un círculo, un rectángulo girado). Las apps modernas
    /// lo ven con el borde suave aunque su pincel no lo pida, como en la GPU de
    /// Android; las antiguas conservan el corte duro que tenían.
    pub fn is_curved(&self) -> bool { self.smooth && self.as_rect().is_none() }
    /// Bounds from intersect/replace parts, if any constrain us.
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut out: Option<(f32, f32, f32, f32)> = None;
        for (subs, _, op) in &self.parts {
            if !matches!(op, RegionOp::Intersect | RegionOp::Replace) { continue; }
            let mut part: Option<(f32, f32, f32, f32)> = None;
            for (pts, _) in subs {
                for (x, y) in pts {
                    part = Some(match part {
                        None => (*x, *y, *x, *y),
                        Some((l, t, r, b)) => (l.min(*x), t.min(*y), r.max(*x), b.max(*y)),
                    });
                }
            }
            if let Some((l, t, r, b)) = part {
                out = Some(match out {
                    None => (l, t, r, b),
                    Some((ol, ot, orr, ob)) => (ol.max(l), ot.max(t), orr.min(r), ob.min(b)),
                });
            }
        }
        out
    }
    pub fn is_empty(&self) -> bool {
        match self.bounds() {
            Some((l, t, r, b)) => r <= l || b <= t,
            None => false,
        }
    }
}

// ---- Path effects on flattened subpaths ----

fn corner_effect(subs: Vec<SubPath>, radius: f32) -> Vec<SubPath> {
    if radius <= 0.0 { return subs; }
    subs.into_iter().map(|(pts, closed)| {
        if pts.len() < 3 { return (pts, closed); }
        let n = pts.len();
        let mut out: Vec<Pt> = Vec::new();
        let range: Vec<usize> = if closed { (0..n).collect() } else { (0..n).collect() };
        for i in range {
            let p = pts[i];
            if !closed && (i == 0 || i == n - 1) {
                out.push(p);
                continue;
            }
            let prev = pts[(i + n - 1) % n];
            let next = pts[(i + 1) % n];
            let d = |a: Pt, b: Pt| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
            let cut = radius.min(d(prev, p) / 2.0).min(d(p, next) / 2.0);
            if cut <= 0.01 {
                out.push(p);
                continue;
            }
            let toward = |from: Pt, to: Pt, dist: f32| -> Pt {
                let len = d(from, to).max(1e-6);
                (from.0 + (to.0 - from.0) * dist / len, from.1 + (to.1 - from.1) * dist / len)
            };
            let a = toward(p, prev, cut);
            let b = toward(p, next, cut);
            out.push(a);
            for s in 1..8 {
                let t = s as f32 / 8.0;
                let mt = 1.0 - t;
                out.push((
                    mt * mt * a.0 + 2.0 * mt * t * p.0 + t * t * b.0,
                    mt * mt * a.1 + 2.0 * mt * t * p.1 + t * t * b.1,
                ));
            }
            out.push(b);
        }
        (out, closed)
    }).collect()
}

fn dash_effect(subs: Vec<SubPath>, intervals: &[f32], phase: f32) -> Vec<SubPath> {
    if intervals.is_empty() || intervals.iter().any(|v| *v <= 0.0) {
        return subs;
    }
    let pattern: Vec<f32> = if intervals.len() % 2 == 1 {
        intervals.iter().chain(intervals.iter()).copied().collect()
    } else {
        intervals.to_vec()
    };
    let period: f32 = pattern.iter().sum();
    if period <= 0.0 { return subs; }
    let mut out: Vec<SubPath> = Vec::new();
    for (pts, closed) in subs {
        if pts.len() < 2 { continue; }
        let mut walk: Vec<Pt> = pts.clone();
        if closed { walk.push(pts[0]); }
        // Pattern position at path start (phase shifts backwards
        // along the pattern, as in Android DashPathEffect).
        let mut pos_in_pattern = phase.rem_euclid(period);
        let mut idx = 0usize;
        while pos_in_pattern >= pattern[idx] {
            pos_in_pattern -= pattern[idx];
            idx = (idx + 1) % pattern.len();
        }
        let mut remaining = pattern[idx] - pos_in_pattern;
        let mut on = idx % 2 == 0;
        let mut current: Vec<Pt> = Vec::new();
        if on { current.push(walk[0]); }
        for seg in walk.windows(2) {
            let (mut a, b) = (seg[0], seg[1]);
            let mut seg_len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            while seg_len > 0.0 {
                if seg_len <= remaining {
                    if on { current.push(b); }
                    remaining -= seg_len;
                    seg_len = 0.0;
                    if remaining <= 1e-6 {
                        idx = (idx + 1) % pattern.len();
                        remaining = pattern[idx];
                        on = idx % 2 == 0;
                        if !on && current.len() >= 2 {
                            out.push((std::mem::take(&mut current), false));
                        } else if on && current.is_empty() {
                            current.push(b);
                        }
                    }
                } else {
                    let t = remaining / seg_len;
                    let cut = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                    if on {
                        current.push(cut);
                        if current.len() >= 2 {
                            out.push((std::mem::take(&mut current), false));
                        } else {
                            current.clear();
                        }
                    }
                    a = cut;
                    seg_len -= remaining;
                    idx = (idx + 1) % pattern.len();
                    remaining = pattern[idx];
                    on = idx % 2 == 0;
                    if on { current.push(a); }
                }
            }
        }
        if current.len() >= 2 {
            out.push((current, false));
        }
    }
    out
}

fn discrete_effect(subs: Vec<SubPath>, segment_length: f32, deviation: f32) -> Vec<SubPath> {
    if segment_length <= 0.0 || deviation == 0.0 { return subs; }
    // Deterministic pseudo-random perpendicular offsets (Android's
    // DiscretePathEffect is random per draw; ours is stable).
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % 2000) as f32 / 1000.0 - 1.0
    };
    subs.into_iter().map(|(pts, closed)| {
        if pts.len() < 2 { return (pts, closed); }
        let mut out = vec![pts[0]];
        let n = if closed { pts.len() } else { pts.len() - 1 };
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            let steps = ((len / segment_length).ceil() as usize).max(1);
            let (nx, ny) = if len > 0.0 {
                (-(b.1 - a.1) / len, (b.0 - a.0) / len)
            } else { (0.0, 0.0) };
            for s in 1..=steps {
                let t = s as f32 / steps as f32;
                let off = if s == steps && !closed { 0.0 } else { rand() * deviation };
                out.push((a.0 + (b.0 - a.0) * t + nx * off,
                          a.1 + (b.1 - a.1) * t + ny * off));
            }
        }
        (out, closed)
    }).collect()
}

pub fn apply_path_effect(subs: Vec<SubPath>, effect: &PathEffectKind) -> Vec<SubPath> {
    match effect {
        PathEffectKind::Dash { intervals, phase } => dash_effect(subs, intervals, *phase),
        PathEffectKind::Corner { radius } => corner_effect(subs, *radius),
        PathEffectKind::Discrete { segment_length, deviation } => {
            discrete_effect(subs, *segment_length, *deviation)
        }
        PathEffectKind::Compose { outer, inner } => {
            apply_path_effect(apply_path_effect(subs, inner), outer)
        }
        PathEffectKind::Sum { first, second } => {
            // Union of both effected paths (drawn together).
            let mut a = apply_path_effect(subs.clone(), first);
            a.extend(apply_path_effect(subs, second));
            a
        }
    }
}

// ---- Stroke outline (union of quads / join / cap shapes) ----

fn orient_positive(mut pts: Vec<Pt>) -> Vec<Pt> {
    let mut area = 0.0f32;
    for i in 0..pts.len() {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[(i + 1) % pts.len()];
        area += x0 * y1 - x1 * y0;
    }
    if area < 0.0 { pts.reverse(); }
    pts
}

fn disc_polygon(c: Pt, r: f32) -> Vec<Pt> {
    let steps = 24;
    orient_positive((0..steps).map(|i| {
        let a = i as f32 / steps as f32 * std::f32::consts::TAU;
        (c.0 + r * a.cos(), c.1 + r * a.sin())
    }).collect())
}

/// Stroke outline polygons for flattened subpaths, in the same
/// (user) space. Fill them with the winding rule as a union.
pub fn stroke_outline(subs: &[SubPath], paint: &PaintData, hairline_width: f32) -> Vec<Vec<Pt>> {
    let width = if paint.stroke_width <= 0.0 { hairline_width } else { paint.stroke_width };
    let hw = width / 2.0;
    let mut polys: Vec<Vec<Pt>> = Vec::new();
    for (pts, closed) in subs {
        if pts.is_empty() { continue; }
        if pts.len() == 1 {
            // A lone point strokes as its cap shape.
            match paint.stroke_cap {
                StrokeCap::Round => polys.push(disc_polygon(pts[0], hw)),
                _ => polys.push(orient_positive(vec![
                    (pts[0].0 - hw, pts[0].1 - hw), (pts[0].0 + hw, pts[0].1 - hw),
                    (pts[0].0 + hw, pts[0].1 + hw), (pts[0].0 - hw, pts[0].1 + hw),
                ])),
            }
            continue;
        }
        let n = pts.len();
        let seg_count = if *closed { n } else { n - 1 };
        let normal = |a: Pt, b: Pt| -> Pt {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt().max(1e-6);
            (-dy / len, dx / len)
        };
        for i in 0..seg_count {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            if a == b { continue; }
            let (nx, ny) = normal(a, b);
            polys.push(orient_positive(vec![
                (a.0 + nx * hw, a.1 + ny * hw),
                (b.0 + nx * hw, b.1 + ny * hw),
                (b.0 - nx * hw, b.1 - ny * hw),
                (a.0 - nx * hw, a.1 - ny * hw),
            ]));
        }
        // Joins at interior (or all, when closed) vertices.
        let join_range: Vec<usize> = if *closed {
            (0..n).collect()
        } else {
            (1..n.saturating_sub(1)).collect()
        };
        for i in join_range {
            let p = pts[i];
            let prev = pts[(i + n - 1) % n];
            let next = pts[(i + 1) % n];
            let n1 = normal(prev, p);
            let n2 = normal(p, next);
            match paint.stroke_join {
                StrokeJoin::Round => polys.push(disc_polygon(p, hw)),
                StrokeJoin::Bevel => {
                    for s in [1.0f32, -1.0] {
                        polys.push(orient_positive(vec![
                            p,
                            (p.0 + s * n1.0 * hw, p.1 + s * n1.1 * hw),
                            (p.0 + s * n2.0 * hw, p.1 + s * n2.1 * hw),
                        ]));
                    }
                }
                StrokeJoin::Miter => {
                    for s in [1.0f32, -1.0] {
                        let a = (p.0 + s * n1.0 * hw, p.1 + s * n1.1 * hw);
                        let b = (p.0 + s * n2.0 * hw, p.1 + s * n2.1 * hw);
                        // Miter point: intersection of the offset
                        // lines; bevel when over the miter limit.
                        let d1 = (p.0 - prev.0, p.1 - prev.1);
                        let d2 = (next.0 - p.0, next.1 - p.1);
                        let denom = d1.0 * d2.1 - d1.1 * d2.0;
                        let miter = if denom.abs() > 1e-9 {
                            let t = ((b.0 - a.0) * d2.1 - (b.1 - a.1) * d2.0) / denom;
                            (a.0 + d1.0 * t, a.1 + d1.1 * t)
                        } else { a };
                        let miter_len = ((miter.0 - p.0).powi(2) + (miter.1 - p.1).powi(2)).sqrt();
                        if miter_len <= paint.stroke_miter.max(1.0) * hw {
                            polys.push(orient_positive(vec![p, a, miter, b]));
                        } else {
                            polys.push(orient_positive(vec![p, a, b]));
                        }
                    }
                }
            }
        }
        // Caps at open ends.
        if !closed {
            for (p, toward) in [(pts[0], pts[1]), (pts[n - 1], pts[n - 2])] {
                match paint.stroke_cap {
                    StrokeCap::Butt => {}
                    StrokeCap::Round => polys.push(disc_polygon(p, hw)),
                    StrokeCap::Square => {
                        let (dx, dy) = (p.0 - toward.0, p.1 - toward.1);
                        let len = (dx * dx + dy * dy).sqrt().max(1e-6);
                        let (ux, uy) = (dx / len, dy / len);
                        let (nx, ny) = (-uy, ux);
                        let ext = (p.0 + ux * hw, p.1 + uy * hw);
                        polys.push(orient_positive(vec![
                            (p.0 + nx * hw, p.1 + ny * hw),
                            (ext.0 + nx * hw, ext.1 + ny * hw),
                            (ext.0 - nx * hw, ext.1 - ny * hw),
                            (p.0 - nx * hw, p.1 - ny * hw),
                        ]));
                    }
                }
            }
        }
    }
    polys
}

// ---- Raster core ----

fn composite_coverage(dst: u32, src: u32, coverage: f32, mode: PorterDuffMode) -> u32 {
    if coverage <= 0.0 { return dst; }
    if coverage >= 1.0 { return porter_duff_composite(src, dst, mode); }
    // Partial coverage scales the source alpha (standard AA
    // approximation; exact for SRC_OVER).
    let a = (((src >> 24) & 0xff) as f32 * coverage).round() as u32;
    let scaled = (a.min(255) << 24) | (src & 0x00ff_ffff);
    porter_duff_composite(scaled, dst, mode)
}

/// Fill device-space polygons into the image. `inv_matrix` maps
/// device pixels back to user space for shader sampling.
///
/// Cada fila se resuelve por tramos: las muestras entre dos cruces son todas
/// iguales, así que el interior de una forma se pinta de una vez.
fn raster_fill(
    img: &mut GuiImage,
    clip: &ClipRegion,
    polys: &[Vec<Pt>],
    fill_type: FillType,
    paint: &PaintData,
    inv_matrix: Option<Matrix2D>,
) {
    if img.width == 0 || img.height == 0 { return; }
    let mut edges = Edges::new(polys);
    let inverse = fill_type.is_inverse();
    let even_odd = matches!(fill_type, FillType::EvenOdd | FillType::InverseEvenOdd);
    // Bounding box in device space.
    let (mut bl, mut bt, mut br, mut bb) = if inverse {
        (0.0, 0.0, img.width as f32, img.height as f32)
    } else {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in polys.iter().flatten() {
            b = (b.0.min(*x), b.1.min(*y), b.2.max(*x), b.3.max(*y));
        }
        if b.0 == f32::MAX { return; }
        b
    };
    if let Some((cl, ct, cr, cb)) = clip.bounds() {
        bl = bl.max(cl); bt = bt.max(ct); br = br.min(cr); bb = bb.min(cb);
    }
    let blur = paint.mask_filter.filter(|m| m.radius > 0.05);
    let pad = match paint.mask_filter { Some(m) if m.radius > 0.0 => m.radius.ceil() as i32 + 2, _ => 1 };
    let x0 = ((bl.floor() as i32) - pad).max(0);
    let y0 = ((bt.floor() as i32) - pad).max(0);
    let x1 = ((br.ceil() as i32) + pad).min(img.width as i32);
    let y1 = ((bb.ceil() as i32) + pad).min(img.height as i32);
    if x1 <= x0 || y1 <= y0 { return; }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    // A single axis-aligned rect gets analytic coverage
    // (drawColor/drawRect/drawPaint are the hot calls).
    let curved = clip.is_curved();
    let rect = match polys {
        [p] if p.len() == 4 && !curved => {
            let (l, t, r, b) = p.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, q| {
                (b.0.min(q.0), b.1.min(q.1), b.2.max(q.0), b.3.max(q.1))
            });
            p.iter().all(|q| (q.0 == l || q.0 == r) && (q.1 == t || q.1 == b)).then_some((l, t, r, b))
        }
        _ => None,
    };
    let ss = if curved || paint.anti_alias && rect.is_none() { 4u32 } else { 1 };
    let mut rows = RowCover::new(x0, w, ss);
    let mut runs: Vec<Run> = Vec::new();
    // El desenfoque necesita la cobertura entera antes de pintar.
    let mut grid = if blur.is_some() { vec![0f32; w * h] } else { Vec::new() };
    let mut ink = Ink::new(paint, inv_matrix);
    for py in y0..y1 {
        runs.clear();
        if let Some((l, t, r, b)) = rect {
            let fy = py as f32 + 0.5;
            let oy = if paint.anti_alias { ((py as f32 + 1.0).min(b) - (py as f32).max(t)).clamp(0.0, 1.0) } else { (fy >= t && fy < b) as u8 as f32 };
            if oy == 0.0 && !inverse { continue; }
            rows.clip_spans(clip, fy);
            for &(from, to) in &rows.clip {
                for i in from..to {
                    let px = (x0 + i as i32) as f32;
                    let ox = if paint.anti_alias { ((px + 1.0).min(r) - px.max(l)).clamp(0.0, 1.0) } else { (px + 0.5 >= l && px + 0.5 < r) as u8 as f32 };
                    push_run(&mut runs, i, i + 1, if inverse { 1.0 - ox * oy } else { ox * oy });
                }
            }
        } else {
            rows.begin();
            edges.row(py);
            for sy in 0..ss {
                let fy = py as f32 + (sy as f32 + 0.5) / ss as f32;
                rows.shape_spans(&edges, fy, even_odd, inverse);
                rows.add(clip, fy);
            }
            rows.finish(&mut runs);
        }
        if blur.is_some() {
            let row = (py - y0) as usize * w;
            for &(from, to, cov) in &runs { grid[row + from as usize..row + to as usize].fill(cov); }
        } else {
            ink.row(img, x0, py, &runs);
        }
    }
    let Some(mask) = blur else { return };
    let original = grid.clone();
    gaussian_blur_alpha(&mut grid, w, h, mask.radius);
    for (c, &o) in grid.iter_mut().zip(&original) {
        *c = match mask.style {
            BlurStyle::Normal => *c,
            BlurStyle::Solid => o.max(*c),
            BlurStyle::Outer => *c * (1.0 - o),
            BlurStyle::Inner => *c * o,
        };
    }
    // Re-apply the clip after blurring (blur must not bleed outside it).
    let mut rows = RowCover::new(x0, w, 1);
    for py in y0..y1 {
        rows.clip_spans(clip, py as f32 + 0.5);
        runs.clear();
        for &(from, to) in &rows.clip {
            for i in from..to { push_run(&mut runs, i, i + 1, grid[(py - y0) as usize * w + i as usize]); }
        }
        ink.row(img, x0, py, &runs);
    }
}

/// Muestras seguidas [desde, hasta) de una fila.
type Span = (u32, u32);
/// Píxeles seguidos con la misma cobertura.
type Run = (u32, u32, f32);

fn push_run(runs: &mut Vec<Run>, from: u32, to: u32, cov: f32) {
    if cov <= 0.0 || from >= to { return; }
    match runs.last_mut() {
        Some(r) if r.1 == from && r.2 == cov => r.1 = to,
        _ => runs.push((from, to, cov)),
    }
}

/// Une dos listas de tramos con cualquier operación entre «dentro» y «dentro».
fn combine_spans(a: &[Span], b: &[Span], n: u32, op: impl Fn(bool, bool) -> bool, out: &mut Vec<Span>) {
    out.clear();
    let (mut i, mut j, mut at) = (0, 0, 0);
    let step = |s: &[Span], k: &mut usize, at: u32| -> (bool, u32) {
        while *k < s.len() && s[*k].1 <= at { *k += 1; }
        match s.get(*k) {
            Some(&(from, to)) if from <= at => (true, to),
            Some(&(from, _)) => (false, from),
            None => (false, n),
        }
    };
    while at < n {
        let ((ina, enda), (inb, endb)) = (step(a, &mut i, at), step(b, &mut j, at));
        let end = enda.min(endb).min(n);
        if op(ina, inb) {
            match out.last_mut() {
                Some(l) if l.1 == at => l.1 = end,
                _ => out.push((at, end)),
            }
        }
        at = end;
    }
}

/// Muestras de una fila dentro de los contornos, con las reglas de
/// `winding_contains`. La muestra k está en x0 + (k + 0,5) / ss.
fn scan_spans(subs: &[SubPath], y: f32, x0: i32, n: u32, ss: u32, even_odd: bool, cross: &mut Vec<(f32, i32)>, out: &mut Vec<Span>) {
    cross.clear();
    for (pts, _) in subs {
        let Some(&(mut ax, mut ay)) = pts.last().filter(|_| pts.len() >= 2) else { continue };
        for &(bx, by) in pts {
            if (ay <= y) != (by <= y) {
                cross.push((ax + (y - ay) / (by - ay) * (bx - ax), if ay <= y { 1 } else { -1 }));
            }
            (ax, ay) = (bx, by);
        }
    }
    cross_spans(x0, n, ss, even_odd, cross, out);
}

/// Tramos de dentro a partir de los cruces de una fila con los contornos.
fn cross_spans(x0: i32, n: u32, ss: u32, even_odd: bool, cross: &mut [(f32, i32)], out: &mut Vec<Span>) {
    out.clear();
    if cross.len() < 2 { return; }
    cross.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let total: i32 = cross.iter().map(|e| e.1).sum();
    let (count, mut below, mut from) = (cross.len(), 0, 0u32);
    for (k, &(at, dir)) in cross.iter().enumerate() {
        // Primera muestra que no queda a la izquierda del cruce.
        let to = (((at as f64 - x0 as f64) * ss as f64 - 0.5).ceil().max(0.0) as u32).min(n).max(from);
        let inside = if even_odd { (count - k) % 2 == 1 } else { total - below != 0 };
        if inside && to > from {
            match out.last_mut() {
                Some(l) if l.1 == from => l.1 = to,
                _ => out.push((from, to)),
            }
        }
        below += dir;
        from = to;
    }
}

/// Los lados de una figura, para mirar en cada fila solo los que la cruzan.
struct Edges { all: Vec<(Pt, Pt)>, next: usize, active: Vec<(Pt, Pt)> }

impl Edges {
    fn new(polys: &[Vec<Pt>]) -> Edges {
        let mut all = Vec::new();
        for pts in polys.iter().filter(|p| p.len() >= 2) {
            let mut a = pts[pts.len() - 1];
            for &b in pts {
                if a.1 != b.1 { all.push((a, b)); }
                a = b;
            }
        }
        all.sort_unstable_by(|a, b| a.0.1.min(a.1.1).total_cmp(&b.0.1.min(b.1.1)));
        Edges { all, next: 0, active: Vec::new() }
    }
    /// Prepara la fila de píxeles `y`; van de arriba abajo.
    fn row(&mut self, y: i32) {
        self.active.retain(|(a, b)| a.1.max(b.1) >= y as f32);
        while let Some(e) = self.all.get(self.next).filter(|(a, b)| a.1.min(b.1) <= (y + 1) as f32) {
            if e.0.1.max(e.1.1) >= y as f32 { self.active.push(*e); }
            self.next += 1;
        }
    }
}

/// Cobertura de una fila de píxeles con ss x ss muestras por píxel.
struct RowCover {
    x0: i32,
    w: usize,
    ss: u32,
    shape: Vec<Span>,
    clip: Vec<Span>,
    part: Vec<Span>,
    joined: Vec<Span>,
    cross: Vec<(f32, i32)>,
    /// Muestras sueltas por píxel, y píxeles enteros como diferencias.
    hits: Vec<i32>,
    whole: Vec<i32>,
}

impl RowCover {
    fn new(x0: i32, w: usize, ss: u32) -> RowCover {
        RowCover { x0, w, ss, shape: Vec::new(), clip: Vec::new(), part: Vec::new(), joined: Vec::new(), cross: Vec::new(), hits: vec![0; w + 1], whole: vec![0; w + 1] }
    }
    fn samples(&self) -> u32 { self.w as u32 * self.ss }
    fn begin(&mut self) {
        self.hits.fill(0);
        self.whole.fill(0);
    }
    fn shape_spans(&mut self, edges: &Edges, y: f32, even_odd: bool, inverse: bool) {
        let n = self.samples();
        self.cross.clear();
        for &((ax, ay), (bx, by)) in &edges.active {
            if (ay <= y) != (by <= y) {
                self.cross.push((ax + (y - ay) / (by - ay) * (bx - ax), if ay <= y { 1 } else { -1 }));
            }
        }
        cross_spans(self.x0, n, self.ss, even_odd, &mut self.cross, &mut self.shape);
        if inverse {
            combine_spans(&self.shape, &[], n, |a, _| !a, &mut self.joined);
            std::mem::swap(&mut self.shape, &mut self.joined);
        }
    }
    /// Deja en `clip` lo que el recorte permite en esa fila.
    fn clip_spans(&mut self, clip: &ClipRegion, y: f32) {
        let n = self.samples();
        self.clip.clear();
        self.clip.push((0, n));
        for (subs, fill, op) in &clip.parts {
            scan_spans(subs, y, self.x0, n, self.ss, matches!(fill, FillType::EvenOdd | FillType::InverseEvenOdd), &mut self.cross, &mut self.part);
            let inv = fill.is_inverse();
            combine_spans(&self.clip, &self.part, n, |acc, p| {
                let inside = p != inv;
                match op {
                    RegionOp::Intersect => acc && inside,
                    RegionOp::Difference => acc && !inside,
                    RegionOp::Union => acc || inside,
                    RegionOp::Xor => acc ^ inside,
                    RegionOp::ReverseDifference => !acc && inside,
                    RegionOp::Replace => inside,
                }
            }, &mut self.joined);
            std::mem::swap(&mut self.clip, &mut self.joined);
        }
    }
    /// Suma los tramos de `shape` que deja el recorte.
    fn add(&mut self, clip: &ClipRegion, y: f32) {
        if self.shape.is_empty() { return; }
        if !clip.parts.is_empty() {
            self.clip_spans(clip, y);
            combine_spans(&self.shape, &self.clip, self.samples(), |a, b| a && b, &mut self.joined);
            std::mem::swap(&mut self.shape, &mut self.joined);
        }
        let ss = self.ss;
        for &(a, b) in &self.shape {
            let (p, q) = ((a / ss) as usize, (b / ss) as usize);
            if p == q {
                self.hits[p] += (b - a) as i32;
            } else {
                self.hits[p] += (ss - a % ss) as i32;
                self.hits[q] += (b % ss) as i32;
                self.whole[p + 1] += ss as i32;
                self.whole[q] -= ss as i32;
            }
        }
    }
    fn finish(&self, runs: &mut Vec<Run>) {
        let (mut whole, all) = (0, (self.ss * self.ss) as f32);
        let (mut from, mut cover) = (0, 0);
        for (i, (&step, &loose)) in self.whole[..self.w].iter().zip(&self.hits).enumerate() {
            // Casi todos los píxeles son como el anterior.
            if step | loose == 0 && cover == whole { continue; }
            whole += step;
            if whole + loose != cover {
                push_run(runs, from, i as u32, cover as f32 / all);
                (from, cover) = (i as u32, whole + loose);
            }
        }
        push_run(runs, from, self.w as u32, cover as f32 / all);
    }
}

/// `porter_duff_composite` SRC_OVER con destino opaco, en enteros: mismo
/// redondeo, sin saltos, para que se vectorice.
#[inline(always)]
fn over_opaque(src: u32, dst: u32) -> u32 {
    let a = src >> 24;
    let b = 255 - a;
    let div = |v: u32| {
        let v = v + 0x007f_007f;
        ((v + 0x0001_0001 + ((v >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff
    };
    let rb = div((src & 0x00ff_00ff) * a + (dst & 0x00ff_00ff) * b);
    let g = div(((src >> 8) & 0xff) * a + ((dst >> 8) & 0xff) * b) & 0xff;
    0xff00_0000 | rb | (g << 8)
}

#[inline]
fn src_over(src: u32, dst: u32) -> u32 {
    match src >> 24 {
        0xff => src,
        _ if dst >> 24 == 0xff => over_opaque(src, dst),
        _ => porter_duff_composite(src, dst, PorterDuffMode::SrcOver),
    }
}

/// Color de un pincel aplicado a una fila de coberturas.
struct Ink<'a> {
    paint: &'a PaintData,
    inv: Option<Matrix2D>,
    mode: PorterDuffMode,
    flat: Option<u32>,
    cache: ShadeCache,
}

impl<'a> Ink<'a> {
    fn new(paint: &'a PaintData, inv: Option<Matrix2D>) -> Ink<'a> {
        let flat = paint.shader.is_none().then(|| paint.shade(0.0, 0.0));
        Ink { paint, inv, mode: paint.mode(), flat, cache: ShadeCache::default() }
    }
    fn row(&mut self, img: &mut GuiImage, x0: i32, py: i32, runs: &[Run]) {
        let start = py as usize * img.width + x0 as usize;
        for &(from, to, cov) in runs {
            let row = &mut img.pixels[start + from as usize..start + to as usize];
            if let Some(src) = self.flat {
                if self.mode != PorterDuffMode::SrcOver {
                    // Los rellenos repiten la misma mezcla en píxeles seguidos.
                    let mut last = (0u32, composite_coverage(0, src, cov, self.mode));
                    for d in row {
                        if last.0 != *d { last = (*d, composite_coverage(*d, src, cov, self.mode)); }
                        *d = last.1;
                    }
                    continue;
                }
                let a = if cov >= 1.0 { src >> 24 } else { (((src >> 24) as f32 * cov).round() as u32).min(255) };
                let src = a << 24 | src & 0x00ff_ffff;
                if a == 0xff {
                    row.fill(src);
                } else {
                    for d in row.chunks_mut(32) {
                        if d.iter().fold(u32::MAX, |all, p| all & p) >> 24 == 0xff {
                            d.iter_mut().for_each(|d| *d = over_opaque(src, *d));
                        } else {
                            d.iter_mut().for_each(|d| *d = porter_duff_composite(src, *d, PorterDuffMode::SrcOver));
                        }
                    }
                }
                continue;
            }
            for (px, d) in (x0 + from as i32..).zip(row) {
                let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                let (ux, uy) = self.inv.map_or((x, y), |inv| inv.map(x, y));
                let src = self.paint.shade_cached(&mut self.cache, ux, uy);
                *d = composite_coverage(*d, src, cov, self.mode);
            }
        }
    }
}

/// Los rellenos como eran, muestra a muestra: referencia de las pruebas.
#[cfg(test)]
mod slow_raster {
    use super::*;

/// Fill device-space polygons into the image. `inv_matrix` maps
/// device pixels back to user space for shader sampling.
pub(super) fn raster_fill(
    img: &mut GuiImage,
    clip: &ClipRegion,
    polys: &[Vec<Pt>],
    fill_type: FillType,
    paint: &PaintData,
    inv_matrix: Option<Matrix2D>,
) {
    if img.width == 0 || img.height == 0 { return; }
    let subs: Vec<SubPath> = polys.iter().map(|p| (p.clone(), true)).collect();
    let inverse = fill_type.is_inverse();
    let even_odd = matches!(fill_type, FillType::EvenOdd | FillType::InverseEvenOdd);
    // Bounding box in device space.
    let (mut bl, mut bt, mut br, mut bb) = if inverse {
        (0.0, 0.0, img.width as f32, img.height as f32)
    } else {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for poly in polys {
            for (x, y) in poly {
                b.0 = b.0.min(*x); b.1 = b.1.min(*y);
                b.2 = b.2.max(*x); b.3 = b.3.max(*y);
            }
        }
        if b.0 == f32::MAX { return; }
        b
    };
    if let Some((cl, ct, cr, cb)) = clip.bounds() {
        bl = bl.max(cl); bt = bt.max(ct); br = br.min(cr); bb = bb.min(cb);
    }
    let blur_radius = paint.mask_filter.map(|m| m.radius).unwrap_or(0.0);
    let pad = if blur_radius > 0.0 { blur_radius.ceil() as i32 + 2 } else { 1 };
    let x0 = ((bl.floor() as i32) - pad).max(0);
    let y0 = ((bt.floor() as i32) - pad).max(0);
    let x1 = ((br.ceil() as i32) + pad).min(img.width as i32);
    let y1 = ((bb.ceil() as i32) + pad).min(img.height as i32);
    if x1 <= x0 || y1 <= y0 { return; }
    let ss: i32 = if paint.anti_alias || clip.is_curved() { 4 } else { 1 };
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    // Fast path: a single axis-aligned rect gets analytic
    // coverage (drawColor/drawRect/drawPaint are the hot calls).
    let rect_fast: Option<(f32, f32, f32, f32)> = if !clip.is_curved() && polys.len() == 1 && polys[0].len() == 4 {
        let p = &polys[0];
        let (l, t, r, b) = (
            p.iter().map(|q| q.0).fold(f32::MAX, f32::min),
            p.iter().map(|q| q.1).fold(f32::MAX, f32::min),
            p.iter().map(|q| q.0).fold(f32::MIN, f32::max),
            p.iter().map(|q| q.1).fold(f32::MIN, f32::max),
        );
        if p.iter().all(|q| (q.0 == l || q.0 == r) && (q.1 == t || q.1 == b)) {
            Some((l, t, r, b))
        } else {
            None
        }
    } else {
        None
    };
    let clip_empty = clip.parts.is_empty();
    // Scanline coverage: per sample row the edge crossings of the
    // path (and of each clip part) are computed and sorted once,
    // then the samples are walked left to right — O(edges·log +
    // width) per row instead of a point-in-polygon test of every
    // edge for every sample. Same inclusion rules as
    // `winding_contains`. The blur mask filter needs the grid whole.
    let mut coverage = vec![0f32; w * h];
    let mut scratch: Vec<(f32, i32)> = Vec::new();
    let mut clip_row: Vec<bool> = Vec::new();
    if let Some((l, t, r, b)) = rect_fast {
        let centers: Vec<f32> = (x0..x1).map(|px| px as f32 + 0.5).collect();
        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            if !clip_empty {
                clip.row_contains(fy, &centers, &mut clip_row, &mut scratch);
            }
            let row = (py - y0) as usize * w;
            for (i, px) in (x0..x1).enumerate() {
                let clip_ok = clip_empty || clip_row[i];
                coverage[row + i] = if !paint.anti_alias {
                    let inside = (px as f32 + 0.5) >= l && (px as f32 + 0.5) < r && fy >= t && fy < b;
                    if (inside != inverse) && clip_ok { 1.0 } else { 0.0 }
                } else {
                    let ox = ((px as f32 + 1.0).min(r) - (px as f32).max(l)).clamp(0.0, 1.0);
                    let oy = ((py as f32 + 1.0).min(b) - (py as f32).max(t)).clamp(0.0, 1.0);
                    let cov = if inverse { 1.0 - ox * oy } else { ox * oy };
                    if clip_ok { cov } else { 0.0 }
                };
            }
        }
    } else {
        let samples: Vec<f32> = (x0..x1)
            .flat_map(|px| (0..ss).map(move |sx| px as f32 + (sx as f32 + 0.5) / ss as f32))
            .collect();
        let mut inside_row: Vec<bool> = Vec::new();
        let mut hits = vec![0u8; w];
        for py in y0..y1 {
            hits.iter_mut().for_each(|h| *h = 0);
            for sy in 0..ss {
                let fy = py as f32 + (sy as f32 + 0.5) / ss as f32;
                scan_inside(&subs, fy, &samples, even_odd, &mut inside_row, &mut scratch);
                if !clip_empty {
                    clip.row_contains(fy, &samples, &mut clip_row, &mut scratch);
                }
                if inverse { inside_row.iter_mut().for_each(|v| *v = !*v); }
                if !clip_empty { inside_row.iter_mut().zip(&clip_row).for_each(|(v, c)| *v &= *c); }
                if ss == 4 {
                    for (h, c) in hits.iter_mut().zip(inside_row.chunks_exact(4)) {
                        *h += c[0] as u8 + c[1] as u8 + c[2] as u8 + c[3] as u8;
                    }
                } else {
                    for (h, c) in hits.iter_mut().zip(&inside_row) { *h += *c as u8; }
                }
            }
            let row = (py - y0) as usize * w;
            for (i, &n) in hits.iter().enumerate() {
                coverage[row + i] = n as f32 / (ss * ss) as f32;
            }
        }
    }
    if let Some(mask) = paint.mask_filter {
        if mask.radius > 0.05 {
            let original = coverage.clone();
            gaussian_blur_alpha(&mut coverage, w, h, mask.radius);
            for i in 0..coverage.len() {
                coverage[i] = match mask.style {
                    BlurStyle::Normal => coverage[i],
                    BlurStyle::Solid => original[i].max(coverage[i]),
                    BlurStyle::Outer => coverage[i] * (1.0 - original[i]),
                    BlurStyle::Inner => coverage[i] * original[i],
                };
            }
            // Re-apply the clip after blurring (blur must not
            // bleed outside the clip).
            if !clip_empty {
                let centers: Vec<f32> = (x0..x1).map(|px| px as f32 + 0.5).collect();
                for py in y0..y1 {
                    clip.row_contains(py as f32 + 0.5, &centers, &mut clip_row, &mut scratch);
                    let row = (py - y0) as usize * w;
                    for (i, ok) in clip_row.iter().enumerate() {
                        if !ok { coverage[row + i] = 0.0; }
                    }
                }
            }
        }
    }
    let mode = paint.mode();
    let mut shade_cache = ShadeCache::default();
    // Los rellenos repiten la misma mezcla en píxeles seguidos.
    let flat = paint.shader.is_none().then(|| paint.shade(0.0, 0.0));
    let mut last = (0u32, 0u32, 0f32, 0u32);
    for py in y0..y1 {
        for px in x0..x1 {
            let cov = coverage[(py - y0) as usize * w + (px - x0) as usize];
            if cov <= 0.0 { continue; }
            let idx = py as usize * img.width + px as usize;
            if let Some(src) = flat {
                let dst = img.pixels[idx];
                if (last.0, last.1, last.2) != (src, dst, cov) { last = (src, dst, cov, composite_coverage(dst, src, cov, mode)); }
                img.pixels[idx] = last.3;
                continue;
            }
            let (ux, uy) = match inv_matrix {
                Some(inv) => inv.map(px as f32 + 0.5, py as f32 + 0.5),
                None => (px as f32 + 0.5, py as f32 + 0.5),
            };
            let src = paint.shade_cached(&mut shade_cache, ux, uy);
            img.pixels[idx] = composite_coverage(img.pixels[idx], src, cov, mode);
        }
    }
}

    impl Canvas2D {
    /// Bitmap through an explicit total matrix (bitmap pixel
    /// coordinates are the source space), honouring clip, paint
    /// alpha / colour filter / xfermode and filter flag.
    pub(super) fn raster_bitmap_slow(&self, img: &mut GuiImage, src: &GuiImage, total: Matrix2D, paint: &PaintData) {
        if src.width == 0 || src.height == 0 || img.width == 0 || img.height == 0 {
            return;
        }
        // Integer translations cover whole pixels, including with AA. The
        // launcher tiles its drawer texture this way on every draw.
        if self.clip.parts.is_empty()
            && total == Matrix2D::translate(total.e, total.f)
            && total.e.fract() == 0.0 && total.f.fract() == 0.0
            && !paint.filter_bitmap && paint.color_filter.is_none()
            && paint.color >> 24 == 255 && paint.mode() == PorterDuffMode::SrcOver
        {
            // Float to usize saturates at zero for the clipped side.
            let (dx, dy) = (total.e as usize, total.f as usize);
            let (sx, sy) = ((-total.e) as usize, (-total.f) as usize);
            let w = img.width.saturating_sub(dx).min(src.width.saturating_sub(sx));
            let h = img.height.saturating_sub(dy).min(src.height.saturating_sub(sy));
            if w == 0 || h == 0 { return; }
            for row in 0..h {
                let i = (sy + row) * src.width + sx;
                let j = (dy + row) * img.width + dx;
                let from = &src.pixels[i..i + w];
                let to = &mut img.pixels[j..j + w];
                if from.iter().all(|p| p >> 24 == 255) {
                    to.copy_from_slice(from);
                } else {
                    for (&p, dst) in from.iter().zip(to) {
                        *dst = porter_duff_composite(p, *dst, PorterDuffMode::SrcOver);
                    }
                }
            }
            return;
        }
        let Some(inv) = total.invert() else { return };
        let (bl, bt, br, bb) = total.map_rect_bounds(0.0, 0.0, src.width as f32, src.height as f32);
        let (mut x0, mut y0, mut x1, mut y1) = (
            bl.floor() as i32 - 1, bt.floor() as i32 - 1,
            br.ceil() as i32 + 1, bb.ceil() as i32 + 1,
        );
        if let Some((cl, ct, cr, cb)) = self.clip.bounds() {
            x0 = x0.max(cl.floor() as i32);
            y0 = y0.max(ct.floor() as i32);
            x1 = x1.min(cr.ceil() as i32);
            y1 = y1.min(cb.ceil() as i32);
        }
        x0 = x0.max(0); y0 = y0.max(0);
        x1 = x1.min(img.width as i32); y1 = y1.min(img.height as i32);
        let ss: i32 = if paint.anti_alias || self.clip.is_curved() { 4 } else { 1 };
        let mode = paint.mode();
        let paint_alpha = (paint.color >> 24) & 0xff;
        let clip_rect = self.clip.as_rect();
        // Fuera de la imagen no hay nada que mezclar: en una capa de texto
        // casi todo está vacío.
        let skip_empty = mode == PorterDuffMode::SrcOver && !paint.filter_bitmap && paint.color_filter.is_none();
        for py in y0..y1 {
            for px in x0..x1 {
                if skip_empty {
                    let (ux, uy) = inv.map(px as f32 + 0.5, py as f32 + 0.5);
                    let at = src.pixel(
                        (ux.floor() as i32).clamp(0, src.width as i32 - 1) as usize,
                        (uy.floor() as i32).clamp(0, src.height as i32 - 1) as usize,
                    );
                    if at >> 24 == 0 { continue; }
                }
                let mut hit = 0i32;
                for sy in 0..ss {
                    for sx in 0..ss {
                        let fx = px as f32 + (sx as f32 + 0.5) / ss as f32;
                        let fy = py as f32 + (sy as f32 + 0.5) / ss as f32;
                        let (ux, uy) = inv.map(fx, fy);
                        if ux >= 0.0 && uy >= 0.0
                            && ux < src.width as f32 && uy < src.height as f32
                            && match clip_rect {
                                Some((l, t, r, b)) => fx >= l && fx < r && fy >= t && fy < b,
                                None => self.clip.contains(fx, fy),
                            }
                        {
                            hit += 1;
                        }
                    }
                }
                if hit == 0 { continue; }
                let coverage = hit as f32 / (ss * ss) as f32;
                let (ux, uy) = inv.map(px as f32 + 0.5, py as f32 + 0.5);
                let mut color = if paint.filter_bitmap {
                    src.sample_bilinear(ux - 0.5, uy - 0.5)
                } else {
                    src.pixel(
                        (ux.floor() as i32).clamp(0, src.width as i32 - 1) as usize,
                        (uy.floor() as i32).clamp(0, src.height as i32 - 1) as usize,
                    )
                };
                if paint_alpha != 0xff {
                    let a = ((color >> 24) & 0xff) * paint_alpha / 255;
                    color = (a << 24) | (color & 0x00ff_ffff);
                }
                if let Some(filter) = &paint.color_filter {
                    color = filter.apply(color);
                }
                let idx = py as usize * img.width + px as usize;
                img.pixels[idx] = composite_coverage(img.pixels[idx], color, coverage, mode);
            }
        }
    }
    }
}

/// `raster_fill`, o su orden si el lienzo se anota.
fn paint_fill(img: &mut GuiImage, clip: &ClipRegion, polys: &[Vec<Pt>], fill: FillType, paint: &PaintData, inv: Option<Matrix2D>) {
    if crate::record::is_canvas(img) {
        if paint.mode() == PorterDuffMode::SrcOver {
            return crate::record::canvas_fill(img, clip, polys, fill.ordinal() as u32, paint, inv, |img, clip, polys, paint, inv| {
                raster_fill(img, clip, polys, fill, paint, inv);
            });
        }
        crate::record::give_up(img);
    }
    raster_fill(img, clip, polys, fill, paint, inv);
}

/// Canvas state: current matrix + clip, with a save/restore
/// stack. Drawing methods rasterise into a target GuiImage (the
/// Bitmap behind the Java Canvas).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Canvas2D {
    pub matrix: Matrix2D,
    pub clip: ClipRegion,
    pub stack: Vec<(Matrix2D, ClipRegion)>,
}

impl Canvas2D {
    pub fn new() -> Canvas2D { Canvas2D::default() }
    /// Returns the save count before pushing (Android semantics:
    /// the value restoreToCount takes).
    pub fn save(&mut self) -> i32 {
        let count = self.stack.len() as i32 + 1;
        self.stack.push((self.matrix, self.clip.clone()));
        count
    }
    pub fn restore(&mut self) {
        if let Some((m, c)) = self.stack.pop() {
            self.matrix = m;
            self.clip = c;
        }
    }
    pub fn restore_to_count(&mut self, count: i32) {
        while (self.stack.len() as i32) >= count && !self.stack.is_empty() {
            self.restore();
        }
    }
    pub fn save_count(&self) -> i32 { self.stack.len() as i32 + 1 }
    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.matrix = self.matrix.multiply(Matrix2D::translate(dx, dy));
    }
    pub fn scale(&mut self, sx: f32, sy: f32) {
        self.matrix = self.matrix.multiply(Matrix2D::scale(sx, sy));
    }
    pub fn scale_pivot(&mut self, sx: f32, sy: f32, px: f32, py: f32) {
        self.translate(px, py);
        self.scale(sx, sy);
        self.translate(-px, -py);
    }
    pub fn rotate(&mut self, deg: f32) {
        self.matrix = self.matrix.multiply(Matrix2D::rotate_deg(deg));
    }
    pub fn rotate_pivot(&mut self, deg: f32, px: f32, py: f32) {
        self.translate(px, py);
        self.rotate(deg);
        self.translate(-px, -py);
    }
    pub fn skew(&mut self, kx: f32, ky: f32) {
        self.matrix = self.matrix.multiply(Matrix2D::skew(kx, ky));
    }
    pub fn concat(&mut self, m: Matrix2D) {
        self.matrix = self.matrix.multiply(m);
    }
    pub fn set_matrix(&mut self, m: Matrix2D) { self.matrix = m; }

    fn device_subs(&self, subs: &[SubPath]) -> Vec<SubPath> {
        subs.iter().map(|(pts, closed)| {
            (pts.iter().map(|p| self.matrix.map(p.0, p.1)).collect(), *closed)
        }).collect()
    }
    pub fn clip_rect(&mut self, l: f32, t: f32, r: f32, b: f32, op: RegionOp) -> bool {
        let poly = vec![(l, t), (r, t), (r, b), (l, b)];
        let device: Vec<SubPath> = vec![(
            poly.iter().map(|p| self.matrix.map(p.0, p.1)).collect(), true,
        )];
        self.clip.parts.push((device, FillType::Winding, op));
        self.clip.smooth = modern();
        !self.clip.is_empty()
    }
    pub fn clip_path(&mut self, path: &PathData, op: RegionOp) -> bool {
        let device = self.device_subs(&path.flatten());
        self.clip.parts.push((device, path.fill_type, op));
        self.clip.smooth = modern();
        !self.clip.is_empty()
    }
    pub fn clip_bounds(&self, img_w: i32, img_h: i32) -> (i32, i32, i32, i32) {
        match self.clip.bounds() {
            Some((l, t, r, b)) => (
                (l.floor() as i32).max(0), (t.floor() as i32).max(0),
                (r.ceil() as i32).min(img_w), (b.ceil() as i32).min(img_h),
            ),
            None => (0, 0, img_w, img_h),
        }
    }

    /// Draw flattened user-space subpaths with the paint style.
    pub fn draw_subpaths(&self, img: &mut GuiImage, subs: &[SubPath], fill_type: FillType, paint: &PaintData) {
        let effected = match &paint.path_effect {
            Some(effect) => apply_path_effect(subs.to_vec(), effect),
            None => subs.to_vec(),
        };
        let inv = self.matrix.invert();
        if matches!(paint.style, PaintStyle::Fill | PaintStyle::FillAndStroke) {
            let device = self.device_subs(&effected);
            let polys: Vec<Vec<Pt>> = device.into_iter().map(|(pts, _)| pts).collect();
            paint_fill(img, &self.clip, &polys, fill_type, paint, inv);
        }
        if matches!(paint.style, PaintStyle::Stroke | PaintStyle::FillAndStroke) {
            let avg = self.matrix.avg_scale().max(1e-6);
            let outline = stroke_outline(&effected, paint, 1.0 / avg);
            let device: Vec<Vec<Pt>> = outline.iter().map(|poly| {
                poly.iter().map(|p| self.matrix.map(p.0, p.1)).collect()
            }).collect();
            paint_fill(img, &self.clip, &device, FillType::Winding, paint, inv);
        }
    }

    pub fn draw_path(&self, img: &mut GuiImage, path: &PathData, paint: &PaintData) {
        self.draw_subpaths(img, &path.flatten(), path.fill_type, paint);
    }
    pub fn draw_rect(&self, img: &mut GuiImage, l: f32, t: f32, r: f32, b: f32, paint: &PaintData) {
        if crate::record::canvas_round(img, self, (l, t, r, b), (0.0, 0.0), paint) { return; }
        let mut path = PathData::new();
        path.add_rect(l, t, r, b, false);
        self.draw_path(img, &path, paint);
    }
    pub fn draw_round_rect(&self, img: &mut GuiImage, rect: (f32, f32, f32, f32), rx: f32, ry: f32, paint: &PaintData) {
        let most = |r: f32, side: f32| r.min(side.abs() / 2.0).max(0.0);
        if crate::record::canvas_round(img, self, rect, (most(rx, rect.2 - rect.0), most(ry, rect.3 - rect.1)), paint) { return; }
        let mut path = PathData::new();
        path.add_round_rect(rect, rx, ry, false);
        self.draw_path(img, &path, paint);
    }
    pub fn draw_oval(&self, img: &mut GuiImage, rect: (f32, f32, f32, f32), paint: &PaintData) {
        if crate::record::canvas_round(img, self, rect, (-1.0, -1.0), paint) { return; }
        let mut path = PathData::new();
        path.add_oval(rect, false);
        self.draw_path(img, &path, paint);
    }
    pub fn draw_circle(&self, img: &mut GuiImage, cx: f32, cy: f32, radius: f32, paint: &PaintData) {
        self.draw_oval(img, (cx - radius, cy - radius, cx + radius, cy + radius), paint);
    }
    pub fn draw_arc(&self, img: &mut GuiImage, rect: (f32, f32, f32, f32), start: f32, sweep: f32, use_center: bool, paint: &PaintData) {
        let mut path = PathData::new();
        if use_center {
            let (cx, cy) = ((rect.0 + rect.2) / 2.0, (rect.1 + rect.3) / 2.0);
            path.move_to(cx, cy);
            path.arc_to(rect, start, sweep, false);
            path.close();
        } else {
            path.add_arc(rect, start, sweep);
            if paint.style != PaintStyle::Stroke {
                // Filling an open arc closes it with a chord.
                path.close();
            }
        }
        self.draw_path(img, &path, paint);
    }
    pub fn draw_line(&self, img: &mut GuiImage, x0: f32, y0: f32, x1: f32, y1: f32, paint: &PaintData) {
        if crate::record::canvas_line(img, self, (x0, y0), (x1, y1), paint) { return; }
        // Lines always stroke, whatever the paint style.
        let mut stroke_paint = paint.clone();
        stroke_paint.style = PaintStyle::Stroke;
        let subs = vec![(vec![(x0, y0), (x1, y1)], false)];
        self.draw_subpaths(img, &subs, FillType::Winding, &stroke_paint);
    }
    pub fn draw_lines(&self, img: &mut GuiImage, pts: &[f32], offset: usize, count: usize, paint: &PaintData) {
        let mut i = offset;
        let end = (offset + count).min(pts.len());
        while i + 3 < end {
            self.draw_line(img, pts[i], pts[i + 1], pts[i + 2], pts[i + 3], paint);
            i += 4;
        }
    }
    pub fn draw_point(&self, img: &mut GuiImage, x: f32, y: f32, paint: &PaintData) {
        let mut stroke_paint = paint.clone();
        stroke_paint.style = PaintStyle::Stroke;
        let subs = vec![(vec![(x, y)], false)];
        self.draw_subpaths(img, &subs, FillType::Winding, &stroke_paint);
    }
    pub fn draw_points(&self, img: &mut GuiImage, pts: &[f32], offset: usize, count: usize, paint: &PaintData) {
        let mut i = offset;
        let end = (offset + count).min(pts.len());
        while i + 1 < end {
            self.draw_point(img, pts[i], pts[i + 1], paint);
            i += 2;
        }
    }
    pub fn draw_color(&self, img: &mut GuiImage, color: u32, mode: PorterDuffMode) {
        let mut paint = PaintData { color, ..PaintData::default() };
        paint.xfermode = Some(mode);
        self.draw_paint(img, &paint);
    }
    pub fn draw_paint(&self, img: &mut GuiImage, paint: &PaintData) {
        if self.matrix.invert().is_some() {
            let device = Canvas2D { clip: self.clip.clone(), ..Canvas2D::new() };
            if crate::record::canvas_round(img, &device, (0.0, 0.0, img.width as f32, img.height as f32), (0.0, 0.0), &PaintData { style: PaintStyle::Fill, ..paint.clone() }) { return; }
        }
        // Fills the clip with the paint (shader included), in
        // device space; the matrix still maps shader coords.
        let poly = vec![vec![
            (0.0, 0.0), (img.width as f32, 0.0),
            (img.width as f32, img.height as f32), (0.0, img.height as f32),
        ]];
        paint_fill(img, &self.clip, &poly, FillType::Winding, paint, self.matrix.invert());
    }

    /// Bitmap through an explicit total matrix (bitmap pixel
    /// coordinates are the source space), honouring clip, paint
    /// alpha / colour filter / xfermode and filter flag.
    fn raster_bitmap(&self, img: &mut GuiImage, src: &GuiImage, total: Matrix2D, paint: &PaintData) {
        if src.width == 0 || src.height == 0 || img.width == 0 || img.height == 0 {
            return;
        }
        if crate::record::is_canvas(img) {
            if crate::record::canvas_image(img, self, src, total, paint) { return; }
            if paint.mode() == PorterDuffMode::SrcOver {
                let (l, t, r, b) = total.map_rect_bounds(0.0, 0.0, src.width as f32, src.height as f32);
                return crate::record::canvas_patch(img, &self.clip, [l - 1.0, t - 1.0, r + 1.0, b + 1.0], |img, clip, dx, dy| {
                    let state = Canvas2D { clip: clip.clone(), ..Canvas2D::new() };
                    state.raster_bitmap(img, src, Matrix2D::translate(dx, dy).multiply(total), paint);
                });
            }
            crate::record::give_up(img);
        }
        // Integer translations cover whole pixels, including with AA. The
        // launcher tiles its drawer texture this way on every draw.
        if self.clip.parts.is_empty()
            && total == Matrix2D::translate(total.e, total.f)
            && total.e.fract() == 0.0 && total.f.fract() == 0.0
            && !paint.filter_bitmap && paint.color_filter.is_none()
            && paint.color >> 24 == 255 && paint.mode() == PorterDuffMode::SrcOver
        {
            // Float to usize saturates at zero for the clipped side.
            let (dx, dy) = (total.e as usize, total.f as usize);
            let (sx, sy) = ((-total.e) as usize, (-total.f) as usize);
            let w = img.width.saturating_sub(dx).min(src.width.saturating_sub(sx));
            let h = img.height.saturating_sub(dy).min(src.height.saturating_sub(sy));
            if w == 0 || h == 0 { return; }
            for row in 0..h {
                let i = (sy + row) * src.width + sx;
                let j = (dy + row) * img.width + dx;
                let from = &src.pixels[i..i + w];
                let to = &mut img.pixels[j..j + w];
                if from.iter().all(|p| p >> 24 == 255) {
                    to.copy_from_slice(from);
                } else {
                    for (&p, dst) in from.iter().zip(to) {
                        *dst = porter_duff_composite(p, *dst, PorterDuffMode::SrcOver);
                    }
                }
            }
            return;
        }
        let Some(inv) = total.invert() else { return };
        if inv.b == 0.0 && inv.c == 0.0 {
            return self.raster_bitmap_rows(img, src, total, inv, paint);
        }
        let (bl, bt, br, bb) = total.map_rect_bounds(0.0, 0.0, src.width as f32, src.height as f32);
        let (mut x0, mut y0, mut x1, mut y1) = (
            bl.floor() as i32 - 1, bt.floor() as i32 - 1,
            br.ceil() as i32 + 1, bb.ceil() as i32 + 1,
        );
        if let Some((cl, ct, cr, cb)) = self.clip.bounds() {
            x0 = x0.max(cl.floor() as i32);
            y0 = y0.max(ct.floor() as i32);
            x1 = x1.min(cr.ceil() as i32);
            y1 = y1.min(cb.ceil() as i32);
        }
        x0 = x0.max(0); y0 = y0.max(0);
        x1 = x1.min(img.width as i32); y1 = y1.min(img.height as i32);
        let ss: i32 = if paint.anti_alias || self.clip.is_curved() { 4 } else { 1 };
        let mode = paint.mode();
        let paint_alpha = (paint.color >> 24) & 0xff;
        let clip_rect = self.clip.as_rect();
        // Fuera de la imagen no hay nada que mezclar: en una capa de texto
        // casi todo está vacío.
        let skip_empty = mode == PorterDuffMode::SrcOver && !paint.filter_bitmap && paint.color_filter.is_none();
        if x0 >= x1 || y0 >= y1 { return; }
        // Un píxel que cae entero dentro no necesita contar muestras: en una
        // foto son casi todos.
        let (sw, sh) = (src.width as f32, src.height as f32);
        let grow = ((inv.a.abs() + inv.c.abs()) / 2.0, (inv.b.abs() + inv.d.abs()) / 2.0);
        let inside = |px: i32, py: i32| {
            let (ux, uy) = inv.map(px as f32 + 0.5, py as f32 + 0.5);
            ux - grow.0 >= 0.0 && uy - grow.1 >= 0.0 && ux + grow.0 < sw && uy + grow.1 < sh
                && clip_rect.is_some_and(|(l, t, r, b)| px as f32 >= l && py as f32 >= t && (px + 1) as f32 <= r && (py + 1) as f32 <= b)
        };
        let width = img.width;
        in_bands(&mut img.pixels[y0 as usize * width..y1 as usize * width], width, |top, pixels| {
        for (n, line) in pixels.chunks_mut(width).enumerate() {
            let py = y0 + (top + n) as i32;
            for px in x0..x1 {
                if skip_empty {
                    let (ux, uy) = inv.map(px as f32 + 0.5, py as f32 + 0.5);
                    let at = src.pixel(
                        (ux.floor() as i32).clamp(0, src.width as i32 - 1) as usize,
                        (uy.floor() as i32).clamp(0, src.height as i32 - 1) as usize,
                    );
                    if at >> 24 == 0 { continue; }
                }
                let whole = inside(px, py);
                let mut hit = if whole { ss * ss } else { 0 };
                for sy in 0..if whole { 0 } else { ss } {
                    for sx in 0..ss {
                        let fx = px as f32 + (sx as f32 + 0.5) / ss as f32;
                        let fy = py as f32 + (sy as f32 + 0.5) / ss as f32;
                        let (ux, uy) = inv.map(fx, fy);
                        if ux >= 0.0 && uy >= 0.0
                            && ux < src.width as f32 && uy < src.height as f32
                            && match clip_rect {
                                Some((l, t, r, b)) => fx >= l && fx < r && fy >= t && fy < b,
                                None => self.clip.contains(fx, fy),
                            }
                        {
                            hit += 1;
                        }
                    }
                }
                if hit == 0 { continue; }
                let coverage = hit as f32 / (ss * ss) as f32;
                let (ux, uy) = inv.map(px as f32 + 0.5, py as f32 + 0.5);
                let mut color = if paint.filter_bitmap {
                    src.sample_bilinear(ux - 0.5, uy - 0.5)
                } else {
                    src.pixel(
                        (ux.floor() as i32).clamp(0, src.width as i32 - 1) as usize,
                        (uy.floor() as i32).clamp(0, src.height as i32 - 1) as usize,
                    )
                };
                if paint_alpha != 0xff {
                    let a = ((color >> 24) & 0xff) * paint_alpha / 255;
                    color = (a << 24) | (color & 0x00ff_ffff);
                }
                if let Some(filter) = &paint.color_filter {
                    color = filter.apply(color);
                }
                let dst = &mut line[px as usize];
                *dst = composite_coverage(*dst, color, coverage, mode);
            }
        }
        });
    }

    /// Bitmap sin girar: filas y columnas se resuelven por separado. Mismo
    /// resultado que muestra a muestra.
    fn raster_bitmap_rows(&self, img: &mut GuiImage, src: &GuiImage, total: Matrix2D, inv: Matrix2D, paint: &PaintData) {
        let (bl, bt, br, bb) = total.map_rect_bounds(0.0, 0.0, src.width as f32, src.height as f32);
        let mut b = (bl.floor() as i32 - 1, bt.floor() as i32 - 1, br.ceil() as i32 + 1, bb.ceil() as i32 + 1);
        if let Some((l, t, r, bottom)) = self.clip.bounds() {
            b = (b.0.max(l.floor() as i32), b.1.max(t.floor() as i32), b.2.min(r.ceil() as i32), b.3.min(bottom.ceil() as i32));
        }
        let (x0, y0, x1, y1) = (b.0.max(0), b.1.max(0), b.2.min(img.width as i32), b.3.min(img.height as i32));
        if x0 >= x1 || y0 >= y1 { return; }
        let ss = if paint.anti_alias || self.clip.is_curved() { 4u32 } else { 1 };
        let (sw, sh) = (src.width as i32, src.height as i32);
        let w = (x1 - x0) as usize;
        let sample = |k: u32, from: i32| from as f32 + (k as f32 + 0.5) / ss as f32;
        // Muestras de la fila que caen en la imagen: un solo tramo.
        let n = RowCover::new(x0, w, ss).samples();
        let held = |k: &u32| { let u = inv.map(sample(*k, x0), 0.0).0; u >= 0.0 && u < sw as f32 };
        let Some(first) = (0..n).find(held) else { return };
        let last = (first..n).rev().find(held).unwrap_or(first);
        // Por columna: píxel de origen, su vecino y el peso del vecino.
        // A su tamaño y en píxeles enteros no hay vecinos que mezclar.
        let filter = paint.filter_bitmap && !(inv.a == 1.0 && inv.d == 1.0 && inv.e.fract() == 0.0 && inv.f.fract() == 0.0);
        let split = |u: f32, max: i32| {
            let (u, at) = if filter { (u - 0.5, (u - 0.5).floor()) } else { (u, u.floor()) };
            ((at as i32).clamp(0, max - 1) as usize, (at as i32 + 1).clamp(0, max - 1) as usize, u - at)
        };
        let columns: Vec<_> = (x0..x1).map(|px| split(inv.map(px as f32 + 0.5, 0.0).0, sw)).collect();
        let mode = paint.mode();
        let paint_alpha = paint.color >> 24;
        let width = img.width;
        in_bands(&mut img.pixels[y0 as usize * width..y1 as usize * width], width, |top, pixels| {
        let mut rows = RowCover::new(x0, w, ss);
        let mut runs: Vec<Run> = Vec::new();
        for (n, line) in pixels.chunks_mut(width).enumerate() {
            let py = y0 + (top + n) as i32;
            rows.begin();
            for sy in 0..ss {
                let fy = sample(sy, py);
                let v = inv.map(0.0, fy).1;
                if v < 0.0 || v >= sh as f32 { continue; }
                rows.shape.clear();
                rows.shape.push((first, last + 1));
                rows.add(&self.clip, fy);
            }
            runs.clear();
            rows.finish(&mut runs);
            if runs.is_empty() { continue; }
            let (r0, r1, fy) = split(inv.map(0.0, py as f32 + 0.5).1, sh);
            let (top, low) = (&src.pixels[r0 * src.width..][..src.width], &src.pixels[r1 * src.width..][..src.width]);
            let out = &mut line[x0 as usize..][..w];
            for &(from, to, cov) in &runs {
                let span = from as usize..to as usize;
                for (d, &(c0, c1, fx)) in out[span.clone()].iter_mut().zip(&columns[span]) {
                    let mut color = if filter { bilinear([top[c0], low[c0], top[c1], low[c1]], fx, fy) } else { top[c0] };
                    if paint_alpha != 0xff { color = ((color >> 24) * paint_alpha / 255) << 24 | color & 0x00ff_ffff; }
                    if let Some(filter) = &paint.color_filter { color = filter.apply(color); }
                    if mode != PorterDuffMode::SrcOver {
                        *d = composite_coverage(*d, color, cov, mode);
                        continue;
                    }
                    if cov < 1.0 { color = (((color >> 24) as f32 * cov).round() as u32) << 24 | color & 0x00ff_ffff; }
                    if color >> 24 != 0 { *d = src_over(color, *d); }
                }
            }
        }
        });
    }

    pub fn draw_bitmap(&self, img: &mut GuiImage, src: &GuiImage, left: f32, top: f32, paint: &PaintData) {
        let total = self.matrix.multiply(Matrix2D::translate(left, top));
        self.raster_bitmap(img, src, total, paint);
    }
    pub fn draw_bitmap_rect(
        &self, img: &mut GuiImage, src: &GuiImage,
        src_rect: Option<(f32, f32, f32, f32)>, dst_rect: (f32, f32, f32, f32),
        paint: &PaintData,
    ) {
        let (sl, st, sr, sb) = src_rect.unwrap_or((0.0, 0.0, src.width as f32, src.height as f32));
        let (dl, dt, dr, db) = dst_rect;
        if (sr - sl).abs() < 1e-6 || (sb - st).abs() < 1e-6 { return; }
        // Crop first so sampling cannot bleed outside src_rect.
        let whole = (sl, st, sr, sb) == (0.0, 0.0, src.width as f32, src.height as f32);
        let crop = if whole { std::borrow::Cow::Borrowed(src) } else { std::borrow::Cow::Owned(crop_image(src, sl, st, sr, sb)) };
        let m = Matrix2D::translate(dl, dt)
            .multiply(Matrix2D::scale((dr - dl) / (sr - sl), (db - dt) / (sb - st)));
        let total = self.matrix.multiply(m);
        self.raster_bitmap(img, &crop, total, paint);
    }
    pub fn draw_bitmap_matrix(&self, img: &mut GuiImage, src: &GuiImage, m: Matrix2D, paint: &PaintData) {
        let total = self.matrix.multiply(m);
        self.raster_bitmap(img, src, total, paint);
    }

    /// drawBitmapMesh: (mesh_w+1)x(mesh_h+1) vertices, row-major,
    /// UVs spread evenly over the bitmap; optional vertex colours
    /// modulate the sampled texel.
    pub fn draw_bitmap_mesh(
        &self, img: &mut GuiImage, src: &GuiImage,
        mesh_w: usize, mesh_h: usize, verts: &[f32], colors: Option<&[u32]>,
        paint: &PaintData,
    ) {
        crate::record::give_up(img);
        if mesh_w == 0 || mesh_h == 0 || src.width == 0 || src.height == 0 { return; }
        let cols = mesh_w + 1;
        if verts.len() < cols * (mesh_h + 1) * 2 { return; }
        let vert = |i: usize, j: usize| -> Pt {
            let k = (j * cols + i) * 2;
            self.matrix.map(verts[k], verts[k + 1])
        };
        let uv = |i: usize, j: usize| -> Pt {
            (i as f32 / mesh_w as f32 * src.width as f32,
             j as f32 / mesh_h as f32 * src.height as f32)
        };
        let vcolor = |i: usize, j: usize| -> u32 {
            colors.and_then(|c| c.get(j * cols + i).copied()).unwrap_or(0xffff_ffff)
        };
        let mode = paint.mode();
        let paint_alpha = (paint.color >> 24) & 0xff;
        for j in 0..mesh_h {
            for i in 0..mesh_w {
                let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
                for tri in [[0usize, 1, 2], [0, 2, 3]] {
                    let p: Vec<Pt> = tri.iter().map(|&c| vert(corners[c].0, corners[c].1)).collect();
                    let t: Vec<Pt> = tri.iter().map(|&c| uv(corners[c].0, corners[c].1)).collect();
                    let vc: Vec<u32> = tri.iter().map(|&c| vcolor(corners[c].0, corners[c].1)).collect();
                    let bl = p.iter().map(|q| q.0).fold(f32::MAX, f32::min).floor() as i32;
                    let bt = p.iter().map(|q| q.1).fold(f32::MAX, f32::min).floor() as i32;
                    let br = p.iter().map(|q| q.0).fold(f32::MIN, f32::max).ceil() as i32;
                    let bb = p.iter().map(|q| q.1).fold(f32::MIN, f32::max).ceil() as i32;
                    let denom = (p[1].1 - p[2].1) * (p[0].0 - p[2].0)
                        + (p[2].0 - p[1].0) * (p[0].1 - p[2].1);
                    if denom.abs() < 1e-9 { continue; }
                    for py in bt.max(0)..bb.min(img.height as i32) {
                        for px in bl.max(0)..br.min(img.width as i32) {
                            let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                            if !self.clip.contains(fx, fy) { continue; }
                            let w0 = ((p[1].1 - p[2].1) * (fx - p[2].0)
                                + (p[2].0 - p[1].0) * (fy - p[2].1)) / denom;
                            let w1 = ((p[2].1 - p[0].1) * (fx - p[2].0)
                                + (p[0].0 - p[2].0) * (fy - p[2].1)) / denom;
                            let w2 = 1.0 - w0 - w1;
                            if w0 < -0.001 || w1 < -0.001 || w2 < -0.001 { continue; }
                            let ux = w0 * t[0].0 + w1 * t[1].0 + w2 * t[2].0;
                            let uy = w0 * t[0].1 + w1 * t[1].1 + w2 * t[2].1;
                            let mut color = if paint.filter_bitmap {
                                src.sample_bilinear(ux - 0.5, uy - 0.5)
                            } else {
                                src.pixel(
                                    (ux.floor() as i32).clamp(0, src.width as i32 - 1) as usize,
                                    (uy.floor() as i32).clamp(0, src.height as i32 - 1) as usize,
                                )
                            };
                            if colors.is_some() {
                                let mut mul = [0f32; 4];
                                for (w, c) in [w0, w1, w2].iter().zip(vc.iter()) {
                                    let parts = argb_parts(*c);
                                    for k in 0..4 { mul[k] += w * parts[k]; }
                                }
                                let parts = argb_parts(color);
                                color = argb_from(
                                    parts[0] * mul[0], parts[1] * mul[1],
                                    parts[2] * mul[2], parts[3] * mul[3],
                                );
                            }
                            if paint_alpha != 0xff {
                                let a = ((color >> 24) & 0xff) * paint_alpha / 255;
                                color = (a << 24) | (color & 0x00ff_ffff);
                            }
                            if let Some(filter) = &paint.color_filter {
                                color = filter.apply(color);
                            }
                            let idx = py as usize * img.width + px as usize;
                            img.pixels[idx] = porter_duff_composite(color, img.pixels[idx], mode);
                        }
                    }
                }
            }
        }
    }

    /// drawText with paint align/alpha/shadow/underline and the
    /// canvas matrix+clip. Baseline at `y`, as in Android.
    pub fn draw_text(&self, img: &mut GuiImage, text: &str, x: f32, y: f32, paint: &PaintData) {
        if text.is_empty() || img.width == 0 || img.height == 0 { return; }
        let size = if paint.text_size > 0.0 { paint.text_size } else { 12.0 };
        let width = measure_text_width(text, size, paint.fake_bold);
        let start_x = match paint.text_align {
            1 => x - width / 2.0,
            2 => x - width,
            _ => x,
        };
        // Fast path: a plain translation, a rectangular clip and no
        // filter/xfermode draw glyphs directly (the common onDraw case).
        let (tx, ty) = (self.matrix.e, self.matrix.f);
        let clip = self.clip.as_rect().filter(|_| self.matrix == Matrix2D::translate(tx, ty)
            && (self.matrix.is_identity() || !(paint.underline || paint.strike_thru)));
        let plain = paint.color_filter.is_none()
            && matches!(paint.xfermode, None | Some(PorterDuffMode::SrcOver))
            && paint.mask_filter.is_none();
        if let (Some((cl, ct, cr, cb)), true) = (clip, plain) {
            let color = paint.shade(start_x, y);
            let bounds = (
                cl.max(0.0).round() as i32, ct.max(0.0).round() as i32,
                cr.min(img.width as f32).round() as i32, cb.min(img.height as f32).round() as i32,
            );
            if bounds.0 >= bounds.2 || bounds.1 >= bounds.3 { return; }
            draw_text_on_image_clipped(
                img, bounds, (start_x + tx).round() as i32, (y + ty).round() as i32,
                text, size, paint.fake_bold, color, paint.shadow,
            );
            if paint.underline || paint.strike_thru {
                let dy = if paint.underline { 2.0 } else { -size * 0.3 };
                let mut line_paint = paint.clone();
                line_paint.style = PaintStyle::Fill;
                line_paint.shader = None;
                line_paint.path_effect = None;
                self.draw_rect(
                    img, start_x, y + dy, start_x + width,
                    y + dy + (size / 12.0).max(1.0), &line_paint,
                );
            }
            return;
        }
        // Ampliado o reducido: la GPU estira la misma máscara.
        let m = self.matrix;
        if let (Some((cl, ct, cr, cb)), true) = (self.clip.as_rect(), plain && m.b == 0.0 && m.c == 0.0 && !paint.underline && !paint.strike_thru) {
            let color = paint.shade(start_x, y);
            let top = y.round() - text_ascent(size, paint.fake_bold);
            let done = crate::record::on_canvas(img, |fb| {
                let label = text_coverage(text, size, paint.fake_bold);
                let clip = [cl.max(-1e6), ct.max(-1e6), cr.min(1e6), cb.min(1e6)];
                let mut put = |tex: &std::sync::Arc<crate::record::Texture>, l: f32, t: f32, color: u32| {
                    let (p, q) = (m.map(l, t), m.map(l + tex.width as f32, t + tex.height as f32));
                    fb.rec_mask_at(tex, clip, [p.0, p.1, q.0, q.1], color);
                };
                if let Some(sh) = paint.shadow {
                    if let Some((tex, l, t)) = label.shadow_texture(sh.radius) {
                        put(&tex, start_x.round() + l as f32 + sh.dx, top + t as f32 + sh.dy, sh.color);
                    }
                }
                if let Some((tex, l, t)) = label.texture() { put(tex, start_x.round() + *l as f32, top + *t as f32, color); }
            });
            if done.is_some() { return; }
        }
        // Render into a transparent layer, then composite through
        // matrix/clip/xfermode like a bitmap.
        let mut layer = GuiImage::new(img.width, img.height, 0);
        let color = paint.shade(start_x, y);
        draw_text_on_image_shadowed(
            &mut layer, start_x.round() as i32, y.round() as i32,
            text, size, paint.fake_bold, color, paint.shadow,
        );
        if paint.underline || paint.strike_thru {
            let dy = if paint.underline { 2.0 } else { -size * 0.3 };
            let mut line_paint = paint.clone();
            line_paint.style = PaintStyle::Fill;
            line_paint.shader = None;
            line_paint.path_effect = None;
            line_paint.mask_filter = None;
            let identity = Canvas2D::new();
            identity.draw_rect(&mut layer, start_x, y + dy, start_x + width, y + dy + (size / 12.0).max(1.0), &line_paint);
        }
        let mut composite_paint = paint.clone();
        composite_paint.color = 0xffff_ffff; // alpha already in layer
        composite_paint.color_filter = None;
        composite_paint.shader = None;
        composite_paint.mask_filter = None;
        composite_paint.path_effect = None;
        // Layer is in user space; the canvas matrix maps it.
        self.raster_bitmap(img, &layer, self.matrix, &composite_paint);
    }
}

fn crop_image(src: &GuiImage, l: f32, t: f32, r: f32, b: f32) -> GuiImage {
    let (x0, y0) = (l.floor() as i32, t.floor() as i32);
    let w = ((r - l).ceil() as i32).max(1) as usize;
    let h = ((b - t).ceil() as i32).max(1) as usize;
    let mut pixels = vec![0u32; w * h];
    for y in 0..h {
        for x in 0..w {
            let sx = x0 + x as i32;
            let sy = y0 + y as i32;
            if sx >= 0 && sy >= 0 && (sx as usize) < src.width && (sy as usize) < src.height {
                pixels[y * w + x] = src.pixel(sx as usize, sy as usize);
            }
        }
    }
    GuiImage { width: w, height: h, pixels, nine_patch: false, shape: None }
}

/// Exact Droid Sans advance width (float), for Paint.measureText.
pub fn measure_text_width(text: &str, text_size_sp: f32, bold: bool) -> f32 {
    thread_local! {
        static MEASURE_CACHE: std::cell::RefCell<std::collections::HashMap<(String, u32, bool), f32>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    let key = (text.to_string(), size_key(text_size_sp), bold);
    if let Some(hit) = MEASURE_CACHE.with(|c| c.borrow().get(&key).copied()) {
        return hit;
    }
    let width = measure_text_width_uncached(text, text_size_sp, bold);
    MEASURE_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if cache.len() > 8192 { cache.clear(); }
        cache.insert(key, width);
    });
    width
}

fn measure_text_width_uncached(text: &str, text_size_sp: f32, bold: bool) -> f32 {
    let mut width = 0.0f32;
    let mut prev: Option<ab_glyph::GlyphId> = None;
    for ch in text.chars() {
        let f = font_for(ch, bold);
        let scaled = f.as_scaled(em_scale(f, text_size_sp));
        let id = scaled.glyph_id(ch);
        if let Some(p) = prev {
            width += scaled.kern(p, id);
        }
        width += scaled.h_advance(id);
        prev = Some(id);
    }
    width
}

/// Paint.breakText core: longest prefix (or suffix when
/// `forwards` is false) fitting `max_width`; returns
/// (char count, measured width of that run).
pub fn break_text_width(
    text: &str, text_size_sp: f32, bold: bool, max_width: f32, forwards: bool,
) -> (usize, f32) {
    let chars: Vec<char> = text.chars().collect();
    if max_width <= 0.0 || chars.is_empty() {
        return (0, 0.0);
    }
    let mut best = (0usize, 0.0f32);
    for n in 1..=chars.len() {
        let run: String = if forwards {
            chars[..n].iter().collect()
        } else {
            chars[chars.len() - n..].iter().collect()
        };
        let w = measure_text_width(&run, text_size_sp, bold);
        if w <= max_width {
            best = (n, w);
        } else if forwards {
            break;
        }
    }
    best
}

/// Glyph outline as a PathData (Paint.getTextPath), baseline at y.
pub fn text_outline_path(text: &str, x: f32, y: f32, size: f32, bold: bool) -> PathData {
    use ab_glyph::OutlineCurve;
    let f = font(bold);
    let scale = em_scale(f, size);
    let scaled = f.as_scaled(scale);
    let factor = scaled.scale_factor();
    let mut path = PathData::new();
    let mut caret = x;
    let mut prev: Option<ab_glyph::GlyphId> = None;
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(p) = prev {
            caret += scaled.kern(p, id);
        }
        let origin = caret;
        caret += scaled.h_advance(id);
        prev = Some(id);
        if let Some(outline) = f.outline(id) {
            // Outline points are font units, y up; map to px, y down.
            let map = |p: ab_glyph::Point| {
                (origin + p.x * factor.horizontal, y - p.y * factor.vertical)
            };
            for curve in &outline.curves {
                match *curve {
                    OutlineCurve::Line(p0, p1) => {
                        let (a, b) = (map(p0), map(p1));
                        path.move_to(a.0, a.1);
                        path.line_to(b.0, b.1);
                    }
                    OutlineCurve::Quad(p0, p1, p2) => {
                        let (a, b, c) = (map(p0), map(p1), map(p2));
                        path.move_to(a.0, a.1);
                        path.quad_to(b.0, b.1, c.0, c.1);
                    }
                    OutlineCurve::Cubic(p0, p1, p2, p3) => {
                        let (a, b, c, d) = (map(p0), map(p1), map(p2), map(p3));
                        path.move_to(a.0, a.1);
                        path.cubic_to(b.0, b.1, c.0, c.1, d.0, d.1);
                    }
                }
            }
        }
    }
    path
}

/// Quantise pixels to a Bitmap.Config (0 ALPHA_8, 1 RGB_565,
/// 2 ARGB_4444, 3 ARGB_8888); 8888 is a no-op copy.
pub fn quantize_config(img: &GuiImage, config_ordinal: i32) -> GuiImage {
    if config_ordinal == 3 {
        return img.clone();
    }
    let pixels = img.pixels.iter().map(|p| {
        let (a, r, g, b) = ((p >> 24) & 0xff, (p >> 16) & 0xff, (p >> 8) & 0xff, p & 0xff);
        match config_ordinal {
            0 => a << 24,
            1 => 0xff00_0000 | ((r & 0xf8) << 16) | ((g & 0xfc) << 8) | (b & 0xf8),
            2 => ((a & 0xf0) << 24) | ((r & 0xf0) << 16) | ((g & 0xf0) << 8) | (b & 0xf0),
            _ => *p,
        }
    }).collect();
    GuiImage { width: img.width, height: img.height, pixels, nine_patch: false, shape: None }
}

// ---- Measure / layout ----

fn is_container(node: &ViewNode) -> bool {
    !node.children.is_empty()
        || matches!(
            node.simple_name(),
            "LinearLayout"
                | "RelativeLayout"
                | "FrameLayout"
                | "ScrollView"
                | "ListView"
                | "GridView"
                | "ViewGroup"
        )
}

/// ¿Hay dentro una lista que se rellena según el sitio que le den? Lo que
/// lleva puesto no dice cuánto ocuparía.
fn holds_list(node: &ViewNode) -> bool {
    if node.java_measured.is_some() { return false; }
    let name = node.simple_name();
    ["RecyclerView", "ListView", "GridView", "ViewPager"].iter().any(|l| name.contains(l))
        || node.children.iter().any(|c| c.visibility != 8 && holds_list(c))
}

/// Intrinsic (wrap-content) size of a node given available space.
pub(crate) fn measure(node: &ViewNode, avail_w: i32, avail_h: i32) -> (i32, i32) {
    measure_as(node, node.layout_width, node.layout_height, avail_w, avail_h)
}

/// Como [`measure`], con otros `layout_width` y `layout_height`.
fn measure_as(node: &ViewNode, layout_width: i32, layout_height: i32, avail_w: i32, avail_h: i32) -> (i32, i32) {
    if let Some(m) = node.java_measured {
        return m;
    }
    let _family = FamilyScope::new(node.family);
    let pad_w = node.padding[0] + node.padding[2];
    let pad_h = node.padding[1] + node.padding[3];
    let inner_w = (avail_w - pad_w).max(0);
    let name = if let Some(m) = crate::material::intrinsic(node, inner_w) {
        return (if layout_width >= 0 { layout_width } else { m.0.max(node.min_width) },
                if layout_height >= 0 { layout_height } else { m.1.max(node.min_height) });
    } else if node.widget.is_some() {
        "TextView"
    } else if node.linear_layout && node.simple_name() != "TableRow" {
        "LinearLayout"
    } else {
        match node.widget_base {
            1 => "TextView",
            2 => "Button",
            _ => node.simple_name(),
        }
    };
    let (mut w, mut h) = match name {
        "TextView" | "Button" | "CheckBox" | "RadioButton" | "ToggleButton" | "BubbleTextView" => {
            let text = &*node.shown_text();
            let rich = modern() && !node.text_runs.is_empty() && !node.text.is_empty();
            let (count, tw) = if rich {
                let chars: Vec<char> = text.chars().collect();
                let mut lines = if node.single_line { vec![(0, chars.len())] } else { wrap_runs(node, &chars, inner_w.max(1)) };
                if node.max_lines > 0 { lines.truncate(node.max_lines as usize); }
                (lines.len(), lines.iter().map(|l| runs_width(node, &chars, l.0, l.1).ceil() as i32).max().unwrap_or(0))
            } else {
                let mut lines = if modern() && node.single_line { vec![text.to_string()] }
                    else { wrap_text(text, inner_w.max(1), sp(node.text_size_sp), node.bold) };
                if modern() && node.max_lines > 0 { lines.truncate(node.max_lines as usize); }
                (lines.len(), lines.iter().map(|l| measure_text(l, sp(node.text_size_sp), node.bold)).max().unwrap_or(0))
            };
            let (pt, pb) = font_padding(sp(node.text_size_sp));
            let th = count as i32 * line_height(sp(node.text_size_sp)) + pt + pb;
            let min_h = if name == "TextView" { 0 } else { dp(40.0) };
            // Compound drawables are part of the intrinsic size
            // (ES bottom toolbar: icon-only buttons, empty text,
            // measured 0 wide and invisible without this).
            let cd = &node.compound_drawables;
            let side_w = [0usize, 2].iter()
                .filter_map(|&i| cd[i].as_ref().map(|img| img.width as i32 + node.compound_padding))
                .sum::<i32>();
            let top_bottom_h = [1usize, 3].iter()
                .filter_map(|&i| cd[i].as_ref().map(|img| img.height as i32 + node.compound_padding))
                .sum::<i32>();
            let top_bottom_w = [1usize, 3].iter()
                .filter_map(|&i| cd[i].as_ref().map(|img| img.width as i32))
                .max().unwrap_or(0);
            let text_h = if node.text.is_empty() && node.hint.is_empty() && !modern() { 0 } else { th };
            ((tw + side_w).max(top_bottom_w) + pad_w,
             (text_h + top_bottom_h + pad_h).max(min_h))
        }
        "AnalogClock" => (dp(72.0), dp(72.0)),
        "EditText" | "AutoCompleteTextView" => {
            let text = if node.text.is_empty() { &node.hint } else { &node.text };
            let mut tw = measure_text(text, sp(node.text_size_sp), node.bold) + dp(12.0);
            // TextView.setMinEms/setEms: ems * line height.
            if let Some(ems) = rule_value(node, "ems").or_else(|| rule_value(node, "minEms")) {
                tw = tw.max(ems * line_height(sp(node.text_size_sp)));
            }
            (tw + pad_w, (line_height(sp(node.text_size_sp)) + pad_h).max(dp(44.0)))
        }
        "ImageView" | "ImageButton" => match &node.src_image {
            Some(img) => (
                img.width as i32 + pad_w,
                img.height as i32 + pad_h,
            ),
            None => (dp(48.0), dp(48.0)),
        },
        "ProgressBar" => (dp(48.0), dp(48.0)),
        "TabWidget" if !node.tabs.is_empty() => (avail_w, dp(48.0)),
        "GridLayout" => {
            let (_, tw, th) = grid_layout_cells(node, inner_w, (avail_h - pad_h).max(0));
            (tw + pad_w, th + pad_h)
        }
        "ListView" | "ExpandableListView" | "GridView" => (avail_w, avail_h),
        _ if is_container(node) => {
            if (name == "LinearLayout" && !node.orientation_vertical) || name == "TabWidget" {
                let mut tw = pad_w;
                let mut th = 0;
                // Lo que dejan libre los hijos sin peso: a ese ancho parte sus líneas uno con peso.
                let (rest, weights) = if !modern() || layout_width == WRAP_CONTENT { (inner_w, 0.0) } else {
                    node.children.iter().filter(|c| c.visibility != 8).fold((inner_w, 0.0f32), |(r, t), c| {
                        let w = if c.weight > 0.0 { 0 } else { child_size(c, inner_w, avail_h).0 };
                        (r - w - c.margin[0] - c.margin[2], t + c.weight.max(0.0))
                    })
                };
                for child in node.children.iter().filter(|c| c.visibility != 8) {
                    let grows = modern() && child.weight > 0.0 && child.layout_width == 0 && !holds_list(child);
                    let share = if grows && weights > 0.0 { (rest.max(0) as f32 * child.weight / weights) as i32 } else { inner_w };
                    let lw = if grows { WRAP_CONTENT } else { child.layout_width };
                    let (mw, mh) = measure_as(child, lw, child.layout_height, share, avail_h - pad_h);
                    let cw = if !grows && child.layout_width >= 0 { child.layout_width } else { mw };
                    let ch = if child.layout_height >= 0 { child.java_measured.map_or(child.layout_height, |m| m.1.max(child.layout_height)) } else { mh };
                    tw += cw + child.margin[0] + child.margin[2];
                    th = th.max(ch + child.margin[1] + child.margin[3]);
                }
                (tw, th + pad_h)
            } else if name == "LinearLayout" {
                let mut tw = 0;
                let mut th = pad_h;
                for child in node.children.iter().filter(|c| c.visibility != 8) {
                    // Un hijo "0dp + peso" mide lo suyo si la caja se ajusta a él.
                    let grows = modern() && child.weight > 0.0 && child.layout_height == 0 && !holds_list(child);
                    let lh = if grows { WRAP_CONTENT } else { child.layout_height };
                    let (mw, mh) = measure_as(child, child.layout_width, lh, (inner_w - child.margin[0] - child.margin[2]).max(0), avail_h - pad_h);
                    let cw = if child.layout_width >= 0 { child.layout_width } else { mw };
                    let ch = if !grows && child.layout_height >= 0 { child.java_measured.map_or(child.layout_height, |m| m.1.max(child.layout_height)) } else { mh };
                    tw = tw.max(cw + child.margin[0] + child.margin[2]);
                    th += ch + child.margin[1] + child.margin[3];
                }
                (tw + pad_w, th)
            } else {
                // Frame/Relative/Scroll: stack, size = largest
                // child, plus layout_below/above anchor offsets
                // (ES grid row: label below the folder icon).
                let sizes: Vec<(i32, i32)> = node.children.iter().map(|child| {
                    if child.visibility == 8 {
                        (0, 0)
                    } else {
                        let (mw, mh) = measure(child, (inner_w - child.margin[0] - child.margin[2]).max(0), avail_h - pad_h);
                        (
                            if child.layout_width >= 0 { child.layout_width } else { mw },
                            if child.layout_height >= 0 { child.java_measured.map_or(child.layout_height, |m| m.1.max(child.layout_height)) } else { mh },
                        )
                    }
                }).collect();
                let mut tw = 0;
                let mut th = 0;
                // Android 17: cada uno baja lo que baja su ancla, y las suyas.
                let tops = if modern() && (name == "RelativeLayout" || node.relative_layout) {
                    let mut tops: Vec<i32> = node.children.iter().map(|c| c.margin[1]).collect();
                    for _ in 0..node.children.len().min(16) {
                        let mut moved = false;
                        for (i, child) in node.children.iter().enumerate().filter(|(_, c)| c.visibility != 8) {
                            for (_, anchor) in child.relative_rules.iter().filter(|r| r.0 == "layout_below") {
                                let Some(j) = related_view(&node.children, "layout_below", *anchor) else { continue };
                                let top = tops[j] + sizes[j].1 + node.children[j].margin[3] + child.margin[1];
                                if j != i && top > tops[i] { tops[i] = top; moved = true; }
                            }
                        }
                        if !moved { break; }
                    }
                    Some(tops)
                } else { None };
                for (i, child) in node.children.iter().enumerate() {
                    if child.visibility == 8 { continue; }
                    let (cw, ch) = sizes[i];
                    if let Some(tops) = &tops {
                        tw = tw.max(cw + child.margin[0] + child.margin[2]);
                        th = th.max(tops[i] + ch + child.margin[3]);
                        continue;
                    }
                    let mut top = child.margin[1];
                    for (rule, anchor) in &child.relative_rules {
                        if rule == "layout_below" {
                            if let Some(j) = node.children.iter().position(|c| c.id == *anchor && c.id != -1) {
                                top = top.max(sizes[j].1 + node.children[j].margin[1] + node.children[j].margin[3] + child.margin[1]);
                            }
                        }
                    }
                    tw = tw.max(cw + child.margin[0] + child.margin[2]);
                    th = th.max(top + ch + child.margin[3]);
                }
                (tw + pad_w, th + pad_h)
            }
        }
        _ if node.children.is_empty() && (!node.text.is_empty() || !node.hint.is_empty()) => {
            // Custom TextView/Button subclasses (ColorButton etc.)
            let text = if node.text.is_empty() { &node.hint } else { &node.text };
            let tw = measure_text(text, sp(node.text_size_sp), node.bold);
            (tw + pad_w + dp(16.0), (line_height(sp(node.text_size_sp)) + pad_h).max(dp(40.0)))
        }
        _ => match (&node.src_image, &node.background_image) {
            (Some(img), _) | (_, Some(img)) => {
                (img.width as i32 + pad_w, img.height as i32 + pad_h)
            }
            _ => (pad_w, pad_h),
        },
    };
    if layout_width >= 0 {
        w = layout_width;
    }
    if layout_height >= 0 {
        h = layout_height;
    }
    w = w.max(node.min_width);
    h = h.max(node.min_height);
    (w.min(avail_w.max(w)), h)
}

/// Size a child will get inside a parent with `avail` space.
fn rule_value(node: &ViewNode, key: &str) -> Option<i32> {
    node.relative_rules.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
}

/// android.widget.GridLayout (API 14): cells placed by
/// layout_row/layout_column (or auto-placed in orientation order),
/// with column/row spans. Columns/rows take their widest/tallest
/// cell; leftover width goes to the last flexible column (one whose
/// cells all declare a horizontal gravity), like GridLayout.
/// Returns (child index, x, y, w, h) relative to the content box,
/// plus total content width/height.
fn grid_layout_cells(node: &ViewNode, iw: i32, ih: i32) -> (Vec<(usize, i32, i32, i32, i32)>, i32, i32) {
    let vertical = node.orientation_vertical;
    let declared_cols = rule_value(node, "columnCount").filter(|c| *c > 0);
    let declared_rows = rule_value(node, "rowCount").filter(|c| *c > 0);
    let max_col = node.children.iter()
        .filter_map(|c| rule_value(c, "layout_column").map(|v| v + rule_value(c, "layout_columnSpan").unwrap_or(1)))
        .max().unwrap_or(0);
    let cols = declared_cols.unwrap_or(0).max(max_col).max(1) as usize;
    let rows_limit = declared_rows.unwrap_or(i32::MAX).max(1) as usize;
    // Placement (row, col, rowspan, colspan).
    let mut placed: Vec<(usize, usize, usize, usize, usize)> = Vec::new();
    let mut occupied: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    let (mut cur_r, mut cur_c) = (0usize, 0usize);
    for (i, child) in node.children.iter().enumerate() {
        if child.visibility == 8 { continue; }
        let cspan = rule_value(child, "layout_columnSpan").unwrap_or(1).max(1) as usize;
        let rspan = rule_value(child, "layout_rowSpan").unwrap_or(1).max(1) as usize;
        let row = rule_value(child, "layout_row").filter(|v| *v >= 0).map(|v| v as usize);
        let col = rule_value(child, "layout_column").filter(|v| *v >= 0).map(|v| v as usize);
        let (r, c) = match (row, col) {
            (Some(r), Some(c)) => (r, c),
            (Some(r), None) => {
                let mut c = 0;
                while occupied.contains(&(r, c)) { c += 1; }
                (r, c)
            }
            (None, Some(c)) => {
                let mut r = cur_r;
                while occupied.contains(&(r, c)) { r += 1; }
                (r, c)
            }
            (None, None) => {
                if vertical {
                    let mut r = cur_r;
                    let mut c = cur_c;
                    loop {
                        if r + rspan > rows_limit && rows_limit != usize::MAX { r = 0; c += 1; }
                        if !occupied.contains(&(r, c)) { break; }
                        r += 1;
                    }
                    (r, c)
                } else {
                    let mut r = cur_r;
                    let mut c = cur_c;
                    loop {
                        if c + cspan > cols { c = 0; r += 1; }
                        if (0..cspan).all(|k| !occupied.contains(&(r, c + k))) { break; }
                        c += 1;
                    }
                    (r, c)
                }
            }
        };
        for dr in 0..rspan { for dc in 0..cspan { occupied.insert((r + dr, c + dc)); } }
        if vertical { cur_r = r + rspan; cur_c = c; } else { cur_r = r; cur_c = c + cspan; }
        placed.push((i, r, c, rspan, cspan));
    }
    let ncols = placed.iter().map(|p| p.2 + p.4).max().unwrap_or(0).max(cols);
    let nrows = placed.iter().map(|p| p.1 + p.3).max().unwrap_or(0);
    let mut col_w = vec![0i32; ncols];
    let mut row_h = vec![0i32; nrows];
    let mut sizes = vec![(0i32, 0i32); node.children.len()];
    for &(i, _, _, _, _) in &placed {
        let child = &node.children[i];
        let (mw, mh) = measure(child, iw, ih);
        let w = match child.layout_width { WRAP_CONTENT | MATCH_PARENT => mw, px => px }.max(child.min_width);
        let h = match child.layout_height { WRAP_CONTENT | MATCH_PARENT => mh, px => px }.max(child.min_height);
        sizes[i] = (w + child.margin[0] + child.margin[2], h + child.margin[1] + child.margin[3]);
    }
    for pass_span in [false, true] {
        for &(i, r, c, rs, cs) in &placed {
            let (w, h) = sizes[i];
            if (cs > 1) == pass_span {
                let have: i32 = col_w[c..c + cs].iter().sum();
                if w > have { let extra = (w - have) / cs as i32; for k in c..c + cs { col_w[k] += extra; } col_w[c + cs - 1] += (w - have) % cs as i32; }
            }
            if (rs > 1) == pass_span {
                let have: i32 = row_h[r..r + rs].iter().sum();
                if h > have { let extra = (h - have) / rs as i32; for k in r..r + rs { row_h[k] += extra; } row_h[r + rs - 1] += (h - have) % rs as i32; }
            }
        }
    }
    let total_w: i32 = col_w.iter().sum();
    let fills_width = node.layout_width == MATCH_PARENT || node.layout_width > 0;
    let weighted = placed.iter().any(|p| rule_value(&node.children[p.0], "layout_columnWeight").is_some());
    if weighted && fills_width && total_w < iw && ncols > 0 {
        let extra = iw - total_w;
        for (c, w) in col_w.iter_mut().enumerate() { *w += extra * (c as i32 + 1) / ncols as i32 - extra * c as i32 / ncols as i32; }
    } else if fills_width && total_w < iw && ncols > 0 {
        let flexible = |c: usize| {
            let cells: Vec<_> = placed.iter().filter(|p| p.2 <= c && c < p.2 + p.4).collect();
            !cells.is_empty() && cells.iter().all(|p| {
                let g = node.children[p.0].layout_gravity;
                g != -1 && g & 0x07 != 0
            })
        };
        if let Some(c) = (0..ncols).rev().find(|&c| flexible(c)) {
            col_w[c] += iw - total_w;
        }
    }
    let mut col_x = vec![0i32; ncols + 1];
    for c in 0..ncols { col_x[c + 1] = col_x[c] + col_w[c]; }
    let mut row_y = vec![0i32; nrows + 1];
    for r in 0..nrows { row_y[r + 1] = row_y[r] + row_h[r]; }
    let cells = placed.iter().map(|&(i, r, c, rs, cs)| {
        (i, col_x[c], row_y[r], col_x[c + cs] - col_x[c], row_y[r + rs] - row_y[r])
    }).collect();
    (cells, col_x[ncols], row_y[nrows])
}

/// RelativeLayout.getRelatedView: el hermano al que ata la regla; si está
/// GONE, el que diga la misma regla de ese hermano.
fn related_view(children: &[ViewNode], rule: &str, anchor: i32) -> Option<usize> {
    let mut anchor = anchor;
    for _ in 0..=children.len() {
        let j = children.iter().position(|c| c.id == anchor && c.id != -1)?;
        if children[j].visibility != 8 { return Some(j); }
        if !modern() { return None; }
        anchor = children[j].relative_rules.iter().find(|r| r.0 == rule)?.1;
    }
    None
}

fn child_size(node: &ViewNode, avail_w: i32, avail_h: i32) -> (i32, i32) {
    if node.visibility == 8 {
        return (0, 0);
    }
    // Los márgenes no son sitio para el texto.
    let (mw, mh) = measure(node, (avail_w - node.margin[0] - node.margin[2]).max(0), avail_h);
    let w = match node.layout_width {
        MATCH_PARENT => (avail_w - node.margin[0] - node.margin[2]).max(0),
        WRAP_CONTENT => mw.min(avail_w),
        // Una vista de la app puede medirse más que lo que pide su XML.
        px => node.java_measured.map_or(px, |m| m.0.max(px)),
    };
    let h = match node.layout_height {
        MATCH_PARENT => (avail_h - node.margin[1] - node.margin[3]).max(0),
        WRAP_CONTENT => mh.min(avail_h),
        px => node.java_measured.map_or(px, |m| m.1.max(px)),
    };
    // EXACTLY ignora el mínimo, como View.getDefaultSize / TextView.onMeasure.
    if modern() && node.widget.is_some() {
        return (if node.layout_width == WRAP_CONTENT { w.max(node.min_width) } else { w.max(0) },
                if node.layout_height == WRAP_CONTENT { h.max(node.min_height) } else { h.max(0) });
    }
    (
        w.max(node.min_width).max(0),
        h.max(node.min_height).max(0),
    )
}

fn shift_subtree(node: &mut ViewNode, dx: i32, dy: i32) {
    node.bounds.0 += dx;
    node.bounds.1 += dy;
    for child in &mut node.children {
        shift_subtree(child, dx, dy);
    }
}

/// Lay out `node` into rect (x, y, w, h), recursing into children.
pub fn layout(node: &mut ViewNode, x: i32, y: i32, w: i32, h: i32) {
    // Android 17: un contenedor colocado con View.layout() reparte su sitio
    // entre los hijos como cualquier otro (peso, gravedad, reglas), salvo
    // que también los haya colocado a mano.
    let own_layout = modern() && node.manual_bounds && !node.children.is_empty()
        && node.children.iter().all(|c| !c.manual_bounds);
    let (x, y, w, h) = if own_layout { node.bounds } else { (x, y, w, h) };
    // Workspace/CellLayout have real grid/pager layout below;
    // their onLayout manual bounds ignore scroll offset and
    // measured cell size in this port, so don't honour them.
    if node.manual_bounds && !own_layout && !matches!(node.simple_name(), "Workspace" | "CellLayout" | "TabHost" | "TabWidget") {
        // Placed by a custom parent's onLayout via View.layout();
        // keep those bounds and lay out only non-manual children
        // inside their own bounds.
        let bounds = node.bounds;
        for child in &mut node.children {
            if !child.manual_bounds {
                let cb = child.bounds;
                if cb.2 <= 0 || cb.3 <= 0 {
                    // Never laid out (e.g. ES file-list page added
                    // to the pager after its parent was placed):
                    // size it inside the manual parent like a
                    // normal container would.
                    if child.visibility == 8 {
                        child.bounds = (bounds.0, bounds.1, 0, 0);
                    } else {
                        let (cw, ch) = child_size(child, bounds.2, bounds.3);
                        layout(child, bounds.0 + child.margin[0], bounds.1 + child.margin[1], cw, ch);
                    }
                } else if cb.2 > 0 && cb.3 > 0 {
                    // A non-manual child whose bounds were laid
                    // out in a previous position of this manual
                    // parent (ES pager page moved to x=2*width)
                    // must follow the parent, or its content
                    // stays at the old absolute spot and is
                    // clipped by the page.
                    let inside = cb.0 >= bounds.0 && cb.1 >= bounds.1
                        && cb.0 < bounds.0 + bounds.2.max(1)
                        && cb.1 < bounds.1 + bounds.3.max(1);
                    if inside {
                        layout(child, cb.0, cb.1, cb.2, cb.3);
                    } else {
                        let cw = if child.layout_width == MATCH_PARENT { bounds.2 } else { cb.2 };
                        let ch = if child.layout_height == MATCH_PARENT { bounds.3 } else { cb.3 };
                        layout(child, bounds.0, bounds.1, cw, ch);
                    }
                }
            } else {
                let cb = child.bounds;
                layout(child, cb.0, cb.1, cb.2, cb.3);
            }
        }
        node.bounds = bounds;
        return;
    }
    if modern() {
        // Positions are relative to the parent in Android: what this
        // view's own code placed with View.layout() moves along with it
        // (a custom card inside a ScrollView).
        let (dx, dy) = (x - node.bounds.0, y - node.bounds.1);
        if (dx, dy) != (0, 0) && node.bounds.2 > 0 && node.bounds.3 > 0 {
            for child in node.children.iter_mut().filter(|c| c.manual_bounds) {
                shift_subtree(child, dx, dy);
            }
        }
    }
    node.bounds = (x, y, w, h);
    if node.children.is_empty() {
        return;
    }
    let ix = x + node.padding[0];
    let iy = y + node.padding[1];
    let iw = (w - node.padding[0] - node.padding[2]).max(0);
    let ih = (h - node.padding[1] - node.padding[3]).max(0);
    let raw_name = node.simple_name().to_string();
    let name = if node.linear_layout && raw_name != "TableRow" && raw_name != "TabWidget" && !(modern() && raw_name == "TableLayout") {
        "LinearLayout".to_string()
    } else if raw_name == "TabWidget" {
        "LinearLayout".to_string()
    } else {
        raw_name
    };
    let orientation_vertical = node.orientation_vertical && node.simple_name() != "TabWidget";
    if name == "SlidingDrawer" {
        let attr = |key| node.raw_attrs.iter().find(|a| a.0 == key).map(|a| a.1).unwrap_or(0);
        let handle_id = attr(0x0101025a);
        let content_id = attr(0x0101025b);
        let expanded = node.children.iter().any(|c| c.id == content_id && c.visibility == 0);
        if let Some(index) = node.children.iter().position(|c| c.id == handle_id) {
            let (cw, ch) = child_size(&node.children[index], iw, ih);
            let (top, bottom) = node.drawer_limits(ch);
            let y = node.drawer_y.unwrap_or(if expanded { top } else { bottom }).clamp(top, bottom);
            layout(&mut node.children[index], ix + (iw - cw) / 2, y, cw, ch);
            if let Some(content) = node.children.iter_mut().find(|c| c.id == content_id) {
                // Translate the entire grid without resizing rows during the gesture.
                let origin = if node.drawer_y.is_some() { y } else { top };
                layout(content, ix, origin + ch, iw, (iy + ih - top - ch).max(0));
            }
        }
    } else if name == "TabHost" {
        // Tab strip on top (48px Froyo), content below it.
        let tab_h = if node.children.iter().any(|c| c.simple_name() == "TabWidget" && !c.tabs.is_empty()) { dp(48.0) } else { 0 };
        for child in &mut node.children {
            if child.visibility == 8 { child.bounds = (ix, iy, 0, 0); continue; }
            child.manual_bounds = false;
            if child.simple_name() == "TabWidget" {
                layout(child, ix, iy, iw, tab_h.max(child.bounds.3));
            } else {
                layout(child, ix, iy + tab_h, iw, (ih - tab_h).max(0));
            }
        }
    } else if name == "Workspace" {
        // Home screens side by side in pager coordinates
        // (screen i at x=i*width); Launcher2 scrollTo()s to the
        // current screen and draw/hit-test shift by -scroll_x,
        // like Android. Centring here as well would apply the
        // offset twice and push the current screen off-canvas.
        for (i, child) in node.children.iter_mut().enumerate() {
            if child.visibility == 8 { child.bounds = (ix, iy, 0, 0); continue; }
            child.manual_bounds = false;
            layout(child, ix + i as i32 * iw, iy, iw, ih);
        }
    } else if name == "CellLayout" {
        // 4x4 home-screen grid (Android 2 phone default).
        let cols = 4; let rows = 4;
        let cell_w = (iw / cols).max(1);
        // Froyo cells are ~100dp tall; on a tall screen (M11
        // 780dp) dividing the whole height by 4 would strand
        // the icons mid-screen. Cap and top-align, extra space
        // stays below the grid like a taller workspace.
        let cell_h = (ih / rows).min(dp(110.0)).max(1);
        let mut auto = 0i32;
        for child in &mut node.children {
            if child.visibility == 8 { child.bounds = (ix, iy, 0, 0); continue; }
            let (cx, cy) = if child.cell_x >= 0 && child.cell_y >= 0 {
                (child.cell_x, child.cell_y)
            } else {
                let v = (auto % cols, auto / cols); auto += 1; v
            };
            let span_x = child.cell_span_x.max(1);
            let span_y = child.cell_span_y.max(1);
            child.manual_bounds = false;
            layout(child, ix + cx * cell_w, iy + cy * cell_h, cell_w * span_x, cell_h * span_y);
        }
    } else if name.contains("ListView") {
        // Rows stack vertically, full width, shifted by the scroll
        // offset; clipped at draw to the list bounds.
        let mut cy = iy - node.scroll_offset;
        for child in &mut node.children {
            if child.visibility == 8 {
                child.bounds = (ix, cy, 0, 0);
                continue;
            }
            let (_, ch) = child_size(child, iw, ih);
            let ch = ch.max(1);
            layout(child, ix + child.margin[0], cy + child.margin[1], iw - child.margin[0] - child.margin[2], ch);
            cy += ch + child.margin[1] + child.margin[3] + dp(1.0).max(1); // divider
        }
        node.content_height = cy - (iy - node.scroll_offset);
    } else if name == "RecyclerView" {
        // LayoutManager placed rows via View.layout() in
        // onLayout (ES file grid): honour those manual bounds
        // instead of stacking every row full-size.
        for child in &mut node.children {
            if child.visibility == 8 {
                child.bounds = (ix, iy, 0, 0);
                continue;
            }
            let cb = child.bounds;
            if child.manual_bounds && cb.2 > 0 && cb.3 > 0 {
                layout(child, cb.0, cb.1, cb.2, cb.3);
            } else {
                let (cw, ch) = child_size(child, iw, ih);
                layout(child, ix + child.margin[0], iy + child.margin[1], cw, ch.max(1));
            }
        }
    } else if name == "Gallery" {
        let selected = node.gallery_position.max(0);
        let mut left = ix + iw / 2;
        for child in &node.children {
            let (cw, _) = child_size(child, iw, ih);
            if child.item_position == selected {
                left -= cw / 2;
                break;
            }
            left -= cw + node.gallery_spacing;
        }
        for child in &mut node.children {
            let (cw, ch) = child_size(child, iw, ih);
            layout(child, left, iy + (ih - ch) / 2, cw, ch);
            left += cw + node.gallery_spacing;
        }
    } else if name.contains("GridView") {
        let cols = if node.num_columns > 0 { node.num_columns } else { 2 };
        let cell_w = (iw / cols).max(1);
        let mut cy = iy - node.scroll_offset;
        let mut idx = 0i32;
        let mut row_h = 0;
        for child in &mut node.children {
            if child.visibility == 8 {
                child.bounds = (ix, cy, 0, 0);
                continue;
            }
            if idx > 0 && idx % cols == 0 {
                cy += row_h + dp(1.0).max(1);
                row_h = 0;
            }
            let (_, ch) = child_size(child, cell_w, ih);
            let ch = ch.max(1);
            row_h = row_h.max(ch);
            layout(child, ix + (idx % cols) * cell_w, cy, cell_w, ch);
            idx += 1;
        }
        node.content_height = cy + row_h - (iy - node.scroll_offset);
    } else if name == "GridLayout" {
        let (cells, _, th) = grid_layout_cells(node, iw, ih);
        for (i, cx, cy, cw, ch) in cells {
            let child = &mut node.children[i];
            let (mw, mh) = child_size(child, cw, ch);
            let hg = child.layout_gravity & 0x07;
            let vg = child.layout_gravity & 0x70;
            let lg = child.layout_gravity;
            // Con peso y sin alineación la celda se rellena (AOSP
            // GridLayout.Spec.getAbsoluteAlignment).
            let free = |k: &str, g: i32| (lg == -1 || g == 0) && rule_value(child, k).is_some();
            let fill_h = (lg != -1 && hg == 0x07) || free("layout_columnWeight", hg);
            let fill_v = (lg != -1 && vg == 0x70) || free("layout_rowWeight", vg);
            let w = if fill_h { cw - child.margin[0] - child.margin[2] } else { mw.min(cw) };
            let h = if fill_v { ch - child.margin[1] - child.margin[3] } else { mh.min(ch) };
            let x = if lg != -1 && hg == 0x05 { cx + cw - w - child.margin[2] }
                else if lg != -1 && hg == 0x01 { cx + (cw - w) / 2 }
                else { cx + child.margin[0] };
            let y = if lg != -1 && vg == 0x50 { cy + ch - h - child.margin[3] }
                else if lg != -1 && vg == 0x10 { cy + (ch - h) / 2 }
                else { cy + child.margin[1] };
            layout(child, ix + x, iy + y, w.max(0), h.max(0));
        }
        node.content_height = th;
    } else if name == "TableLayout" {
        // Rows stack vertically; columns sized by widest cell,
        // stretchColumns absorb leftover, shrinkColumns give it
        // back, layout_span cells cover several columns.
        let rows: Vec<usize> = (0..node.children.len())
            .filter(|&i| node.children[i].visibility != 8)
            .collect();
        let cols = rows
            .iter()
            .map(|&i| {
                let row = &node.children[i];
                if row.simple_name() == "TableRow" {
                    row.children
                        .iter()
                        .filter(|c| c.visibility != 8)
                        .map(|c| c.layout_span.max(1))
                        .sum::<i32>()
                } else {
                    1
                }
            })
            .max()
            .unwrap_or(0)
            .max(1) as usize;
        let mut col_w = vec![0i32; cols];
        for &i in &rows {
            let row = &node.children[i];
            if row.simple_name() != "TableRow" {
                continue;
            }
            let mut col = 0usize;
            for cell in row.children.iter().filter(|c| c.visibility != 8) {
                let span = cell.layout_span.max(1) as usize;
                let (cw, _) = child_size(cell, iw, ih);
                let need = cw + cell.margin[0] + cell.margin[2];
                if span == 1 && col < cols {
                    col_w[col] = col_w[col].max(need);
                } else if col < cols {
                    let have: i32 = col_w[col..(col + span).min(cols)].iter().sum();
                    if need > have {
                        let extra = (need - have) / span as i32;
                        for c in col..(col + span).min(cols) {
                            col_w[c] += extra;
                        }
                    }
                }
                col += span;
            }
        }
        let total: i32 = col_w.iter().sum();
        let stretch: Vec<usize> = if node.stretch_columns.contains(&-1) {
            (0..cols).collect()
        } else {
            node.stretch_columns
                .iter()
                .filter(|&&c| c >= 0 && (c as usize) < cols)
                .map(|&c| c as usize)
                .collect()
        };
        if total < iw && !stretch.is_empty() {
            let extra = iw - total;
            let each = extra / stretch.len() as i32;
            let mut rem = extra - each * stretch.len() as i32;
            for c in stretch {
                col_w[c] += each + if rem > 0 { rem -= 1; 1 } else { 0 };
            }
        }
        let total: i32 = col_w.iter().sum();
        let shrink: Vec<usize> = if node.shrink_columns.contains(&-1) {
            (0..cols).collect()
        } else {
            node.shrink_columns
                .iter()
                .filter(|&&c| c >= 0 && (c as usize) < cols)
                .map(|&c| c as usize)
                .collect()
        };
        if total > iw && !shrink.is_empty() {
            let excess = total - iw;
            let shrinkable: i32 = shrink.iter().map(|&c| col_w[c]).sum();
            if shrinkable > 0 {
                let mut cuts: Vec<(usize, i32)> = shrink
                    .iter()
                    .map(|&c| (c, (excess * col_w[c] / shrinkable).min(col_w[c])))
                    .collect();
                let mut left = excess - cuts.iter().map(|(_, cut)| cut).sum::<i32>();
                for (_, cut) in cuts.iter_mut() {
                    if left <= 0 {
                        break;
                    }
                    *cut += 1;
                    left -= 1;
                }
                for (c, cut) in cuts {
                    col_w[c] = (col_w[c] - cut).max(0);
                }
            }
        }
        // Row heights, weights share leftover like LinearLayout.
        let total_weight: f32 = rows
            .iter()
            .map(|&i| node.children[i].weight.max(0.0))
            .sum();
        let mut row_h: Vec<i32> = rows
            .iter()
            .map(|&i| {
                let row = &node.children[i];
                if row.weight > 0.0 {
                    0
                } else {
                    child_size(row, iw, ih).1 + row.margin[1] + row.margin[3]
                }
            })
            .collect();
        let fixed: i32 = row_h.iter().sum();
        let leftover = (ih - fixed).max(0);
        if total_weight > 0.0 {
            for (k, &i) in rows.iter().enumerate() {
                let wgt = node.children[i].weight;
                if wgt > 0.0 {
                    row_h[k] = (leftover as f32 * wgt / total_weight) as i32;
                }
            }
        }
        let mut cy = iy;
        for (k, &i) in rows.iter().enumerate() {
            let rh = row_h[k];
            let row = &mut node.children[i];
            if row.simple_name() == "TableRow" {
                let row_bounds = (ix, cy, iw, rh);
                row.bounds = row_bounds;
                let mut col = 0usize;
                let mut cx = ix;
                for cell in &mut row.children {
                    if cell.visibility == 8 {
                        cell.bounds = (cx, cy, 0, 0);
                        continue;
                    }
                    let span = cell.layout_span.max(1) as usize;
                    let cell_w: i32 = col_w[col.min(cols - 1)..(col + span).min(cols)]
                        .iter()
                        .sum();
                    let (_, ch) = child_size(cell, cell_w, rh);
                    let ch = if cell.layout_height == MATCH_PARENT {
                        rh - cell.margin[1] - cell.margin[3]
                    } else {
                        ch
                    };
                    let mut cell_y = cy + cell.margin[1];
                    let grav = if cell.layout_gravity >= 0 {
                        cell.layout_gravity
                    } else {
                        row.gravity
                    };
                    if grav & 0x70 == 0x10 {
                        cell_y = cy + (rh - ch) / 2;
                    } else if grav & 0x70 == 0x50 {
                        cell_y = cy + rh - ch - cell.margin[3];
                    }
                    layout(
                        cell,
                        cx + cell.margin[0],
                        cell_y,
                        (cell_w - cell.margin[0] - cell.margin[2]).max(0),
                        ch.max(0),
                    );
                    cx += cell_w;
                    col += span;
                }
                row.bounds = row_bounds;
            } else {
                let (cw, ch) = child_size(row, iw, rh);
                let cw = if row.layout_width == MATCH_PARENT { iw } else { cw };
                layout(row, ix + row.margin[0], cy + row.margin[1], cw, ch.min(rh));
            }
            cy += rh;
        }
        for child in &mut node.children {
            if child.visibility == 8 {
                child.bounds = (ix, cy, 0, 0);
            }
        }
    } else if name == "TableRow" {
        // Standalone row: horizontal linear.
        let mut cx = ix;
        for child in &mut node.children {
            if child.visibility == 8 {
                child.bounds = (cx, iy, 0, 0);
                continue;
            }
            let (cw, ch) = child_size(child, iw, ih);
            layout(child, cx + child.margin[0], iy + child.margin[1], cw, ch);
            cx += cw + child.margin[0] + child.margin[2];
        }
    } else if name == "LinearLayout" && orientation_vertical {
        // First pass: non-weighted heights; leftover goes to weights.
        let total_weight: f32 = node
            .children
            .iter()
            .filter(|c| c.visibility != 8 && c.weight > 0.0)
            .map(|c| c.weight)
            .sum();
        let mut fixed = 0;
        for child in node.children.iter().filter(|c| c.visibility != 8) {
            if child.weight > 0.0 {
                // Weighted: sized from leftover below.
            } else if child.layout_height == MATCH_PARENT && total_weight == 0.0 {
                // Fills what the fixed siblings leave (ListView case).
                fixed += child.margin[1] + child.margin[3];
            } else if child.layout_height == MATCH_PARENT {
                // With weighted siblings, a match_parent child keeps
                // its intrinsic height (e.g. Music's SD-error area
                // whose children are gone) and weights take the rest.
                fixed += measure(child, iw, ih).1.min(ih) + child.margin[1] + child.margin[3];
            } else {
                let (_, ch) = child_size(child, iw, ih);
                fixed += ch + child.margin[1] + child.margin[3];
            }
        }
        let leftover = (ih - fixed).max(0);
        let match_count = node
            .children
            .iter()
            .filter(|c| {
                c.visibility != 8
                    && c.weight == 0.0
                    && c.layout_height == MATCH_PARENT
            })
            .count() as i32;
        let mut match_seen = 0i32;
        let mut cy = iy;
        // Gravity of the container itself (e.g. center_vertical).
        if total_weight == 0.0 && node.gravity & 0x70 == 0x10 && fixed < ih {
            cy += (ih - fixed) / 2;
        } else if modern() && total_weight == 0.0 && match_count == 0 && node.gravity & 0x70 == 0x50 && fixed < ih {
            cy += ih - fixed;
        }
        for child in &mut node.children {
            if child.visibility == 8 {
                child.bounds = (ix, cy, 0, 0);
                continue;
            }
            let (mut cw, mut ch) = child_size(child, iw, ih);
            if child.layout_height == MATCH_PARENT && child.weight == 0.0 {
                ch = if total_weight > 0.0 {
                    measure(child, iw, ih).1.min(ih)
                } else if match_count > 0 {
                    // Several match_parent siblings share the leftover
                    // instead of each taking all of it (Music layout:
                    // message area + ExpandableListView).
                    match_seen += 1;
                    let base = leftover / match_count;
                    if match_seen == match_count {
                        leftover - base * (match_count - 1)
                    } else {
                        base
                    }
                } else {
                    leftover
                };
            }
            if child.weight > 0.0 && total_weight > 0.0 {
                ch = ((leftover as f32) * child.weight / total_weight) as i32;
                if child.layout_width == MATCH_PARENT {
                    cw = iw;
                }
            }
            let mut cx = ix + child.margin[0];
            let grav = if child.layout_gravity >= 0 {
                child.layout_gravity
            } else {
                node.gravity
            };
            if grav & 0x07 == 0x01 {
                cx = ix + (iw - cw) / 2;
            } else if grav & 0x07 == 0x05 {
                cx = ix + iw - cw - child.margin[2];
            }
            layout(child, cx, cy + child.margin[1], cw, ch);
            cy += ch + child.margin[1] + child.margin[3];
        }
    } else if name == "LinearLayout" {
        // Wrap-height row: match_parent children get the height of
        // the tallest non-match child, not the whole window.
        // Colocada por su padre con View.layout(), su alto ya es el definitivo.
        let ih = if node.layout_height == WRAP_CONTENT && !own_layout {
            node.children
                .iter()
                .filter(|c| c.visibility != 8 && c.layout_height != MATCH_PARENT)
                .map(|c| {
                    let (_, ch) = child_size(c, iw, ih);
                    ch + c.margin[1] + c.margin[3]
                })
                .max()
                .unwrap_or(ih)
                // minHeight también agranda la fila donde se centran.
                .max(if modern() { node.min_height - node.padding[1] - node.padding[3] } else { 0 })
                .min(ih)
        } else {
            ih
        };
        let total_weight: f32 = node
            .children
            .iter()
            .filter(|c| c.visibility != 8 && c.weight > 0.0)
            .map(|c| c.weight)
            .sum();
        let mut fixed = 0;
        let mut match_count = 0i32;
        for child in node.children.iter().filter(|c| c.visibility != 8) {
            if child.weight > 0.0 {
                // Weighted: sized from leftover below; the margins of all come out first.
                fixed += child.margin[0] + child.margin[2];
            } else if child.layout_width == MATCH_PARENT && total_weight == 0.0 {
                match_count += 1;
                fixed += child.margin[0] + child.margin[2];
            } else if child.layout_width == MATCH_PARENT {
                fixed += measure(child, iw, ih).0.min(iw) + child.margin[0] + child.margin[2];
            } else {
                let (cw, _) = child_size(child, iw, ih);
                fixed += cw + child.margin[0] + child.margin[2];
            }
        }
        let leftover = (iw - fixed).max(0);
        let mut match_seen = 0i32;
        let mut cx = ix;
        // Una fila que no llena el ancho se coloca según su gravedad.
        if total_weight == 0.0 && match_count == 0 && node.gravity > 0 {
            match node.gravity & 0x07 {
                0x01 => cx += leftover / 2,
                0x05 => cx += leftover,
                _ => {}
            }
        }
        for child in &mut node.children {
            if child.visibility == 8 {
                child.bounds = (cx, iy, 0, 0);
                continue;
            }
            let (mut cw, mut ch) = child_size(child, iw, ih);
            if child.weight == 0.0
                && child.layout_width == MATCH_PARENT
                && total_weight > 0.0
            {
                cw = measure(child, iw, ih).0.min(iw);
            }
            if child.weight == 0.0
                && child.layout_width == MATCH_PARENT
                && match_count > 0
            {
                match_seen += 1;
                let base = leftover / match_count;
                cw = if match_seen == match_count {
                    leftover - base * (match_count - 1)
                } else {
                    base
                };
            }
            if child.weight > 0.0 && total_weight > 0.0 {
                cw = (leftover as f32 * child.weight / total_weight) as i32;
                if modern() && child.layout_height == WRAP_CONTENT && !holds_list(child) {
                    ch = child_size(child, cw, ih).1;
                }
            }
            let mut cy = iy + child.margin[1];
            let grav = if child.layout_gravity >= 0 {
                child.layout_gravity
            } else {
                node.gravity
            };
            if grav & 0x70 == 0x10 {
                cy = iy + (ih - ch) / 2;
            } else if grav & 0x70 == 0x50 {
                cy = iy + ih - ch - child.margin[3];
            }
            layout(child, cx + child.margin[0], cy, cw, ch);
            cx += cw + child.margin[0] + child.margin[2];
        }
    } else if name == "RelativeLayout" || node.relative_layout {
        // Parent rules + sibling anchors by id (two passes so
        // forward references resolve once anchors are placed).
        let mut sizes: Vec<(i32, i32)> = node.children.iter().map(|c| {
            if c.visibility == 8 { (0, 0) } else { child_size(c, iw, ih) }
        }).collect();
        let mut placed: Vec<Option<(i32, i32)>> = vec![None; node.children.len()];
        for _pass in 0..3 {
            for i in 0..node.children.len() {
                if placed[i].is_some() || node.children[i].visibility == 8 {
                    continue;
                }
                let child = &node.children[i];
                let (cw, ch) = sizes[i];
                let mut cx = ix + child.margin[0];
                let mut cy = iy + child.margin[1];
                let mut ready = true;
                for (rule, anchor) in &child.relative_rules {
                    // Un ancla que no está (o está GONE) no ata a nadie:
                    // Android pasa por alto la regla (RelativeLayout.java).
                    let to_sibling = !rule.starts_with("layout_alignParent") && !rule.starts_with("layout_center");
                    let sibling = related_view(&node.children, rule, *anchor);
                    if to_sibling && sibling.is_none() { continue; }
                    let anchor_bounds = sibling
                        .and_then(|j| placed[j].map(|(ax, ay)| (ax, ay, sizes[j].0, sizes[j].1)));
                    match rule.as_str() {
                        "layout_alignParentBottom" if *anchor != 0 => cy = iy + ih - ch - child.margin[3],
                        "layout_alignParentTop" if *anchor != 0 => cy = iy + child.margin[1],
                        "layout_alignParentLeft" if *anchor != 0 => cx = ix + child.margin[0],
                        "layout_alignParentRight" if *anchor != 0 => cx = ix + iw - cw - child.margin[2],
                        "layout_centerHorizontal" if *anchor != 0 => cx = ix + (iw - cw) / 2,
                        "layout_centerVertical" if *anchor != 0 => cy = iy + (ih - ch) / 2,
                        "layout_centerInParent" if *anchor != 0 => {
                            cx = ix + (iw - cw) / 2;
                            cy = iy + (ih - ch) / 2;
                        }
                        "layout_toLeftOf" => match anchor_bounds {
                            Some((ax, _, _, _)) => cx = ax - cw - child.margin[2],
                            None => ready = false,
                        },
                        "layout_toRightOf" => match anchor_bounds {
                            Some((ax, _, aw, _)) => cx = ax + aw + child.margin[0],
                            None => ready = false,
                        },
                        "layout_above" => match anchor_bounds {
                            Some((_, ay, _, _)) => cy = ay - ch - child.margin[3],
                            None => ready = false,
                        },
                        "layout_below" => match anchor_bounds {
                            Some((_, ay, _, ah)) => cy = ay + ah + child.margin[1],
                            None => ready = false,
                        },
                        "layout_alignLeft" => match anchor_bounds {
                            Some((ax, _, _, _)) => cx = ax + child.margin[0],
                            None => ready = false,
                        },
                        "layout_alignRight" => match anchor_bounds {
                            Some((ax, _, aw, _)) => cx = ax + aw - cw - child.margin[2],
                            None => ready = false,
                        },
                        "layout_alignTop" => match anchor_bounds {
                            Some((_, ay, _, _)) => cy = ay + child.margin[1],
                            None => ready = false,
                        },
                        "layout_alignBottom" => match anchor_bounds {
                            Some((_, ay, _, ah)) => cy = ay + ah - ch - child.margin[3],
                            None => ready = false,
                        },
                        _ => {}
                    }
                }
                // Anclado por los dos lados: ocupa el hueco (AOSP
                // RelativeLayout.applyHorizontalSizeRules).
                if ready && modern() {
                    let edge = |keys: [&str; 3], end: bool| child.relative_rules.iter().find_map(|(k, a)| {
                        if *a == 0 { return None; }
                        if k == keys[0] { return Some(if end { ix + iw } else { ix }); }
                        let at = |k: &str| k == keys[1] || k == keys[2];
                        if !at(k) { return None; }
                        let j = node.children.iter().position(|c| c.id == *a)?;
                        let (ax, _) = placed[j]?;
                        Some(if (k == keys[1]) == end { ax } else { ax + sizes[j].0 })
                    });
                    let left = edge(["layout_alignParentLeft", "layout_toRightOf", "layout_alignLeft"], false);
                    let right = edge(["layout_alignParentRight", "layout_toLeftOf", "layout_alignRight"], true);
                    if let (Some(l), Some(r)) = (left, right) {
                        cx = l + child.margin[0];
                        sizes[i].0 = (r - child.margin[2] - cx).max(0);
                    }
                }
                if ready {
                    placed[i] = Some((cx, cy));
                }
            }
        }
        for i in 0..node.children.len() {
            let (cw, ch) = sizes[i];
            if node.children[i].visibility == 8 {
                node.children[i].bounds = (ix, iy, 0, 0);
                continue;
            }
            let (cx, cy) = placed[i].unwrap_or((ix + node.children[i].margin[0], iy + node.children[i].margin[1]));
            layout(&mut node.children[i], cx, cy, cw, ch);
        }
    } else {
        // Frame/Scroll/List: stack at top-left with gravity.
        let scroll_off = node.scroll_offset;
        let mut content_h = 0;
        let mut content_w = 0;
        // A custom pager subclassing ViewAnimator (ES
        // RealViewSwitcher) places pages itself via
        // View.layout() and keeps them VISIBLE side by side;
        // restricting to displayed_child would hide the page
        // its onLayout put on screen. Only apply the stock
        // ViewAnimator rule when no visible child carries
        // manual bounds.
        let animator = node.view_animator
            && !node.children.iter().any(|c| c.manual_bounds && c.visibility == 0);
        let displayed = node.displayed_child;
        for (idx, child) in node.children.iter_mut().enumerate() {
            if child.visibility == 8 || (animator && idx as i32 != displayed) {
                child.bounds = (ix, iy, 0, 0);
                continue;
            }
            let (mut cw, mut ch) = child_size(child, iw, ih);
            let mut cx = ix + child.margin[0];
            let mut cy = iy + child.margin[1];
            if name == "ScrollView" {
                // Android measures the single child with an
                // UNSPECIFIED height: its full content height,
                // taller than the viewport. Clamping it to ih
                // (child_size WRAP_CONTENT) made content_height
                // == viewport height, so max scroll was 0 and
                // Settings could not be scrolled at all on the
                // M11 (v23 fix). Same for width below.
                let (_, mh) = measure(child, iw, 1_000_000);
                if child.layout_height < 0 {
                    ch = ch.max(mh);
                }
                cy -= scroll_off;
                content_h = ch + child.margin[1] + child.margin[3];
            } else if name == "HorizontalScrollView" {
                let (mw, _) = measure(child, 1_000_000, ih);
                if child.layout_width < 0 {
                    cw = cw.max(mw);
                }
                cx -= scroll_off;
                content_w = cw + child.margin[0] + child.margin[2];
            }
            // FrameLayout semantics: child layout_gravity only,
            // default top-left (container gravity does not center).
            // Scroll containers already placed the child at the
            // content origin minus scroll offset; gravity must
            // not overwrite that (it would undo the scroll).
            if name != "ScrollView" && name != "HorizontalScrollView" {
                let grav = child.layout_gravity;
                if grav & 0x07 == 0x01 {
                    cx = ix + (iw - cw) / 2;
                } else if grav & 0x07 == 0x05 {
                    cx = ix + iw - cw - child.margin[2];
                }
                if grav & 0x70 == 0x10 {
                    cy = iy + (ih - ch) / 2;
                } else if grav & 0x70 == 0x50 {
                    cy = iy + ih - ch - child.margin[3];
                }
            }
            layout(child, cx, cy, cw, ch);
        }
        if content_h > 0 { node.content_height = content_h; }
        if content_w > 0 { node.content_width = content_w; }
    }
}

// ---- Draw (Android 2 dark theme defaults) ----

const COLOR_WINDOW_BG: u32 = 0xff00_0000;
const COLOR_TEXT: u32 = 0xffff_ffff;
const COLOR_HINT: u32 = 0xff80_8080;
const COLOR_BUTTON_BG: u32 = 0xff3a_3a3a;
const COLOR_BUTTON_BORDER: u32 = 0xff6e_6e6e;
const COLOR_EDIT_BG: u32 = 0xffff_ffff;
const COLOR_EDIT_TEXT: u32 = 0xff00_0000;
const COLOR_DIVIDER: u32 = 0xff33_3333;

fn image_fit_scale(img: &GuiImage, w: i32, h: i32) -> f32 {
    (w as f32 / img.width as f32).min(h as f32 / img.height as f32).min(2.0 * density().max(1.0))
}

/// ImageView drawing by ScaleType (ordinals of
/// ImageView.ScaleType = android:scaleType values): MATRIX 0,
/// FIT_XY 1, FIT_START 2, FIT_CENTER 3, FIT_END 4, CENTER 5,
/// CENTER_CROP 6, CENTER_INSIDE 7.
fn draw_image_scale_type(fb: &mut Framebuffer, clip: (i32, i32, i32, i32), img: &GuiImage, x: i32, y: i32, w: i32, h: i32, scale_type: i32) {
    if w <= 0 || h <= 0 || clip.2 <= 0 || clip.3 <= 0 {
        return;
    }
    // Nine-patches and sizeless shapes always fill the box (their
    // drawable bounds are the view's).
    let sizeless = img.width == 0 || img.height == 0;
    if scale_type == 1 || sizeless || (img.nine_patch && scale_type != 5) {
        draw_image(fb, clip, img, x, y, w, h, true);
        return;
    }
    let (iw, ih) = (img.width as f32, img.height as f32);
    let fit = (w as f32 / iw).min(h as f32 / ih);
    let scale = match scale_type {
        0 | 5 => 1.0,
        6 => (w as f32 / iw).max(h as f32 / ih),
        7 => fit.min(1.0),
        3 => return draw_image(fb, clip, img, x, y, w, h, false),
        _ => fit,
    };
    let dw = ((iw * scale).round() as i32).max(1);
    let dh = ((ih * scale).round() as i32).max(1);
    let (dx, dy) = match scale_type {
        0 | 2 => (x, y),
        4 => (x + w - dw, y + h - dh),
        _ => (x + (w - dw) / 2, y + (h - dh) / 2),
    };
    draw_image(fb, clip, img, dx, dy, dw, dh, true);
}

/// Redibuja el src de una ImageView encima de lo ya compuesto
/// (Liquid Glass fg: el icono va por encima del cristal, orden
/// de Raul 2026-12-28), en su caja de contenido con su ScaleType
/// y fundido con `alpha` como el cristal que lo acompana.
pub(crate) fn redraw_node_src(fb: &mut Framebuffer, node: &ViewNode, alpha: f32) {
    let Some(img) = &node.src_image else { return };
    if alpha <= 0.001 {
        return;
    }
    let (x, y, w, h) = node.bounds;
    let (cx, cy) = (x + node.padding[0], y + node.padding[1]);
    let cw = w - node.padding[0] - node.padding[2];
    let ch = h - node.padding[1] - node.padding[3];
    if cw <= 0 || ch <= 0 {
        return;
    }
    let clip = (cx, cy, cw, ch);
    if alpha >= 0.999 {
        draw_image_scale_type(fb, clip, img, cx, cy, cw, ch, node.scale_type);
        return;
    }
    let mut faded = img.clone();
    for p in &mut faded.pixels {
        let a = ((*p >> 24) as f32 * alpha) as u32;
        *p = (a << 24) | (*p & 0x00ff_ffff);
    }
    draw_image_scale_type(fb, clip, &faded, cx, cy, cw, ch, node.scale_type);
}

fn draw_image(fb: &mut Framebuffer, clip: (i32, i32, i32, i32), img: &GuiImage, x: i32, y: i32, w: i32, h: i32, stretch: bool) {
    if img.shape.is_some() && w > 0 && h > 0 {
        // Vector drawable: bounds are the whole box when stretched or
        // when it has no intrinsic size (GradientDrawable -1), else
        // its intrinsic size centred (like ImageView FIT_CENTER).
        if stretch || img.width == 0 || img.height == 0 {
            img.blit(fb, clip, x, y, w, h);
        } else {
            let scale = image_fit_scale(img, w, h);
            let dw = ((img.width as f32 * scale) as i32).max(1);
            let dh = ((img.height as f32 * scale) as i32).max(1);
            img.blit(fb, clip, x + (w - dw) / 2, y + (h - dh) / 2, dw, dh);
        }
        return;
    }
    if img.width == 0 || img.height == 0 || w <= 0 || h <= 0 {
        return;
    }
    let (dw, dh, dx, dy) = if stretch {
        (w, h, x, y)
    } else {
        let scale = image_fit_scale(img, w, h);
        let dw = ((img.width as f32 * scale) as i32).max(1);
        let dh = ((img.height as f32 * scale) as i32).max(1);
        (dw, dh, x + (w - dw) / 2, y + (h - dh) / 2)
    };
    // Cache small scaled assets (including wide drawer handles). Compare
    // pixels, not addresses or resource IDs, which are reused across APKs.
    const MAX_PIXELS: usize = 2 * 1024 * 1024 / 4;
    let cost = img.pixels.len().saturating_add((dw as usize).saturating_mul(dh as usize));
    if !fb.recorded() && !img.nine_patch && cost <= MAX_PIXELS / 2
        && (img.width != dw as usize || img.height != dh as usize)
    {
        thread_local! {
            static SCALED: std::cell::RefCell<std::collections::VecDeque<(GuiImage, GuiImage)>> =
                const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
        }
        SCALED.with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some((_, scaled)) = cache.iter().find(|(source, scaled)| {
                scaled.width == dw as usize && scaled.height == dh as usize && source == img
            }) {
                scaled.blit(fb, clip, dx, dy, dw, dh);
            } else {
                let mut used: usize = cache.iter().map(|(a,b)| a.pixels.len() + b.pixels.len()).sum();
                while used + cost > MAX_PIXELS || cache.len() >= 32 {
                    let Some((a,b)) = cache.pop_front() else { break; };
                    used -= a.pixels.len() + b.pixels.len();
                }
                let scaled = img.resized(dw as usize, dh as usize);
                scaled.blit(fb, clip, dx, dy, dw, dh);
                cache.push_back((img.clone(), scaled));
            }
        });
        return;
    }
    img.blit(fb, clip, dx, dy, dw, dh);
}

fn border(fb: &mut Framebuffer, x: i32, y: i32, w: i32, h: i32, color: u32) {
    fb.fill_rect(x, y, w, 1, color);
    fb.fill_rect(x, y + h - 1, w, 1, color);
    fb.fill_rect(x, y, 1, h, color);
    fb.fill_rect(x + w - 1, y, 1, h, color);
}

/// Fill clipped to the parent viewport. Scrolled rows (Market 2
/// catalogue) had clipped text but unclipped backgrounds, so row
/// backgrounds painted over the fixed header and status bar.
pub(crate) fn fill_clipped(fb: &mut Framebuffer, clip: (i32, i32, i32, i32), x: i32, y: i32, w: i32, h: i32, color: u32) {
    let x0 = x.max(clip.0);
    let y0 = y.max(clip.1);
    let x1 = (x + w).min(clip.0 + clip.2);
    let y1 = (y + h).min(clip.1 + clip.3);
    if x1 > x0 && y1 > y0 {
        fb.fill_rect(x0, y0, x1 - x0, y1 - y0, color);
    }
}

fn border_clipped(fb: &mut Framebuffer, clip: (i32, i32, i32, i32), x: i32, y: i32, w: i32, h: i32, color: u32) {
    fill_clipped(fb, clip, x, y, w, 1, color);
    fill_clipped(fb, clip, x, y + h - 1, w, 1, color);
    fill_clipped(fb, clip, x, y, 1, h, color);
    fill_clipped(fb, clip, x + w - 1, y, 1, h, color);
}

/// Draw a node honouring its running animation transform
/// (alpha/translate/scale/rotate): the subtree renders into a
/// transparent layer and is composited through the transform,
/// like Android's view animation. Identity transform draws
/// directly, so unanimated trees are unchanged.
fn draw_node(fb: &mut Framebuffer, node: &ViewNode, clip: (i32, i32, i32, i32)) {
    draw_node_off(fb, node, clip, (0, 0));
}

/// Redraw one subtree over an existing frame. The VM uses this
/// after compositing a custom view's onDraw: Android draws
/// siblings in order, so following siblings must paint over an
/// earlier custom view (Market 2's CurvedTopBar covered the
/// title/search drawn by its following siblings).
/// Una línea por vista, para las pruebas.
pub(crate) fn tree_text(node: &ViewNode, depth: usize, out: &mut String) {
    use std::fmt::Write;
    let _ = writeln!(out, "{:w$}{} #{:x} {:?} vis={}{}{}{}", "", node.simple_name(), node.id, node.bounds, node.visibility,
        if node.clickable { " toca" } else { "" }, if node.on_click_listener != 0 { " clic" } else { "" }, if node.on_touch_listener != 0 { " dedo" } else { "" }, w = depth * 2);
    if let Some(t) = &node.turn { let _ = writeln!(out, "{:w$}^ {t:?}", "", w = depth * 2); }
    for c in &node.children { tree_text(c, depth + 1, out); }
}

pub fn draw_subtree(fb: &mut Framebuffer, node: &ViewNode) {
    let clip = (0, 0, fb.width as i32, fb.height as i32);
    draw_node(fb, node, clip);
}

/// Máscara de cobertura de un nodo de texto: se renderiza solo ese
/// nodo, en blanco sobre transparente y sin fondo ni hijos, y se
/// lee su alfa. Es la forma real de los glifos (misma fuente,
/// tamaño y posición que en pantalla) para el Liquid Glass en la
/// fuente del reloj de bloqueo (orden de Raúl 2026-12-28).
pub(crate) fn render_node_mask(node: &ViewNode, width: usize, height: usize) -> Vec<u8> {
    let mut only = node.clone();
    only.children.clear();
    only.background = None;
    only.background_image = None;
    only.src_image = None;
    only.text_color = Some(0xffff_ffff);
    only.text_color_states.clear();
    let mut fb = Framebuffer::new(width, height, 0);
    draw_node(&mut fb, &only, (0, 0, width as i32, height as i32));
    fb.pixels.iter().map(|p| (p >> 24) as u8).collect()
}

fn draw_node_off(fb: &mut Framebuffer, node: &ViewNode, clip: (i32, i32, i32, i32), off: (i32, i32)) {
    let Some(t) = node.turn.filter(|_| node.visibility == 0) else { return draw_animated(fb, node, clip, off) };
    if t.alpha <= 0.001 || t.sx == 0.0 || t.sy == 0.0 { return; }
    // Moverla no necesita una capa aparte.
    if t.moves_only() && t.alpha >= 0.999 {
        return draw_animated(fb, node, clip, (off.0 + t.dx.round() as i32, off.1 + t.dy.round() as i32));
    }
    let at = ((node.bounds.0 + off.0) as f32, (node.bounds.1 + off.1) as f32);
    draw_through(fb, node, clip, off, t.matrix(at), t.alpha, draw_animated);
}

/// El dedo, visto desde el sitio que ocupa la vista.
fn finger(node: &ViewNode, x: i32, y: i32, off: (i32, i32)) -> (i32, i32) {
    let Some(t) = &node.turn else { return (x, y) };
    if t.moves_only() { return (x - t.dx.round() as i32, y - t.dy.round() as i32); }
    let m = t.matrix(((node.bounds.0 + off.0) as f32, (node.bounds.1 + off.1) as f32));
    m.invert().map_or((i32::MIN / 2, i32::MIN / 2), |m| { let p = m.map(x as f32 + 0.5, y as f32 + 0.5); (p.0.floor() as i32, p.1.floor() as i32) })
}

/// Las vistas que hay bajo el dedo, de fuera adentro, como las busca Android.
pub(crate) fn under_finger(root: &ViewNode, x: i32, y: i32) -> Vec<u32> {
    fn walk(n: &ViewNode, x: i32, y: i32, off: (i32, i32), out: &mut Vec<u32>) -> bool {
        let (x, y) = finger(n, x, y, off);
        let b = (n.bounds.0 + off.0, n.bounds.1 + off.1, n.bounds.2, n.bounds.3);
        if n.visibility != 0 || x < b.0 || y < b.1 || x >= b.0 + b.2 || y >= b.1 + b.3 { return false; }
        if n.handle != 0 { out.push(n.handle); }
        n.children.iter().rev().any(|c| walk(c, x, y, (off.0 - n.scroll_x, off.1 - n.scroll_y), out));
        true
    }
    let mut out = Vec::new();
    walk(root, x, y, (0, 0), &mut out);
    out
}

/// Un punto de la pantalla en las coordenadas de una vista.
pub(crate) fn point_in(root: &ViewNode, view: u32, x: i32, y: i32) -> Option<(i32, i32)> {
    fn walk(n: &ViewNode, view: u32, x: i32, y: i32, off: (i32, i32)) -> Option<(i32, i32)> {
        let (x, y) = finger(n, x, y, off);
        if n.handle == view { return Some((x - n.bounds.0 - off.0, y - n.bounds.1 - off.1)); }
        n.children.iter().find_map(|c| walk(c, view, x, y, (off.0 - n.scroll_x, off.1 - n.scroll_y)))
    }
    walk(root, view, x, y, (0, 0))
}

fn draw_animated(fb: &mut Framebuffer, node: &ViewNode, clip: (i32, i32, i32, i32), off: (i32, i32)) {
    let animated = node.anim_alpha < 0.999
        || node.anim_dx.abs() > 0.01 || node.anim_dy.abs() > 0.01
        || (node.anim_sx - 1.0).abs() > 0.001 || (node.anim_sy - 1.0).abs() > 0.001
        || node.anim_rotate_deg.abs() > 0.01;
    if !animated || node.visibility != 0 {
        draw_node_inner(fb, node, clip, off);
        return;
    }
    if node.anim_alpha <= 0.001 {
        return;
    }
    let (x, y) = (node.bounds.0 + off.0, node.bounds.1 + off.1);
    let pivot = (x as f32 + node.anim_pivot_x, y as f32 + node.anim_pivot_y);
    // Forward: p' = pivot + T + R * S * (p - pivot). Invert per
    // destination pixel in the transformed bounds.
    let m = Matrix2D::translate(pivot.0 + node.anim_dx, pivot.1 + node.anim_dy)
        .multiply(Matrix2D::rotate_deg(node.anim_rotate_deg))
        .multiply(Matrix2D::scale(node.anim_sx.max(0.001), node.anim_sy.max(0.001)))
        .multiply(Matrix2D::translate(-pivot.0, -pivot.1));
    draw_through(fb, node, clip, off, m, node.anim_alpha, draw_node_inner);
}

type Draw = fn(&mut Framebuffer, &ViewNode, (i32, i32, i32, i32), (i32, i32));

/// Dibuja la vista en una capa y la pone por `m` con esa opacidad.
fn draw_through(fb: &mut Framebuffer, node: &ViewNode, clip: (i32, i32, i32, i32), off: (i32, i32), m: Matrix2D, alpha: f32, draw: Draw) {
    let Some(inv) = m.invert() else { return };
    // Lo que se verá puede caer fuera de la pantalla en su sitio (una foto
    // encogida): se corre para que entre en la capa.
    let seen = inv.map_rect_bounds(clip.0 as f32, clip.1 as f32, (clip.0 + clip.2) as f32, (clip.1 + clip.3) as f32);
    let slide = |lo: f32, hi: f32, at: i32, size: i32, room: usize| {
        let (lo, hi) = (lo.max(at as f32).floor() as i32, hi.min((at + size) as f32).ceil() as i32);
        if lo < 0 { lo } else { (hi - room as i32).max(0).min(lo) }
    };
    let by = (slide(seen.0, seen.2, node.bounds.0 + off.0, node.bounds.2, fb.width), slide(seen.1, seen.3, node.bounds.1 + off.1, node.bounds.3, fb.height));
    let (off, m) = ((off.0 - by.0, off.1 - by.1), m.multiply(Matrix2D::translate(by.0 as f32, by.1 as f32)));
    let dest = clip;
    let clip = (0, 0, fb.width as i32, fb.height as i32);
    let mut layer = None;
    if fb.recorded() {
        fb.begin_layer();
        draw(fb, node, clip, off);
    } else {
        let layer = layer.insert(Framebuffer::new(fb.width, fb.height, 0));
        draw(layer, node, clip, off);
    }
    let clip = dest;
    let (x, y, w, h) = (node.bounds.0 + off.0, node.bounds.1 + off.1, node.bounds.2, node.bounds.3);
    let Some(inv) = m.invert() else { return fb.end_layer([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], (0, 0, 0, 0), clip, 0.0) };
    let (bl, bt, br, bb) = m.map_rect_bounds(x as f32, y as f32, (x + w) as f32, (y + h) as f32);
    let x0 = (bl.floor() as i32).max(clip.0).max(0);
    let y0 = (bt.floor() as i32).max(clip.1).max(0);
    let x1 = (br.ceil() as i32).min(clip.0 + clip.2).min(fb.width as i32);
    let y1 = (bb.ceil() as i32).min(clip.1 + clip.3).min(fb.height as i32);
    let Some(layer) = layer else {
        // La matriz, a partir de lo que hace con tres puntos.
        let (o, i, j) = (inv.map(0.0, 0.0), inv.map(1.0, 0.0), inv.map(0.0, 1.0));
        let inverse = [i.0 - o.0, i.1 - o.1, j.0 - o.0, j.1 - o.1, o.0, o.1];
        return fb.end_layer(inverse, (x0, y0, x1 - x0, y1 - y0), clip, alpha);
    };
    for py in y0..y1 {
        for px in x0..x1 {
            let (sx, sy) = inv.map(px as f32 + 0.5, py as f32 + 0.5);
            let (ix, iy) = (sx.floor() as i32, sy.floor() as i32);
            if ix < 0 || iy < 0 || ix as usize >= layer.width || iy as usize >= layer.height {
                continue;
            }
            let mut color = layer.pixels[iy as usize * layer.width + ix as usize];
            if color >> 24 == 0 { continue; }
            if alpha < 0.999 {
                let a = (((color >> 24) & 0xff) as f32 * alpha).round() as u32;
                color = (a.min(255) << 24) | (color & 0x00ff_ffff);
            }
            fb.blend_pixel(px, py, color);
        }
    }
}

fn draw_node_inner(fb: &mut Framebuffer, node: &ViewNode, clip: (i32, i32, i32, i32), off: (i32, i32)) {
    if node.visibility != 0 {
        return;
    }
    let Some(([l, t, r, b], rad)) = node.clip_outline.filter(|_| modern()) else {
        return draw_node_body(fb, node, clip, off);
    };
    let (l, t, r, b) = (node.bounds.0 + off.0 + l, node.bounds.1 + off.1 + t, node.bounds.0 + off.0 + r, node.bounds.1 + off.1 + b);
    let (cl, ct) = (clip.0.max(l), clip.1.max(t));
    let inner = (cl, ct, (clip.0 + clip.2).min(r) - cl, (clip.1 + clip.3).min(b) - ct);
    if inner.2 <= 0 || inner.3 <= 0 { return; }
    if let Some(saved) = fb.push_round([l as f32, t as f32, r as f32, b as f32], rad) {
        draw_node_body(fb, node, inner, off);
        return fb.pop_round(saved);
    }
    // Fuera del arco de cada esquina se repone lo que había debajo.
    let n = (rad.ceil() as i32).min((r - l + 1) / 2).min((b - t + 1) / 2);
    let mut saved = Vec::new();
    for (x0, y0) in [(l, t), (r - n, t), (l, b - n), (r - n, b - n)] {
        for y in y0..y0 + n { for x in x0..x0 + n {
            if x < 0 || y < 0 || x as usize >= fb.width || y as usize >= fb.height { continue; }
            let d = crate::material::sd_round(x as f32 + 0.5, y as f32 + 0.5, (l as f32, t as f32, r as f32, b as f32), rad);
            let cover = (0.5 - d).clamp(0.0, 1.0);
            if cover < 1.0 { let i = y as usize * fb.width + x as usize; saved.push((i, fb.pixels[i], cover)); }
        } }
    }
    draw_node_body(fb, node, inner, off);
    for (i, old, cover) in saved {
        let new = fb.pixels[i];
        let mix = |s: u32| {
            let (o, n) = (((old >> s) & 0xff) as f32, ((new >> s) & 0xff) as f32);
            ((o + (n - o) * cover).round() as u32) << s
        };
        fb.pixels[i] = mix(24) | mix(16) | mix(8) | mix(0);
    }
}

fn draw_node_body(fb: &mut Framebuffer, node: &ViewNode, clip: (i32, i32, i32, i32), off: (i32, i32)) {
    let (x, y, w, h) = (node.bounds.0 + off.0, node.bounds.1 + off.1, node.bounds.2, node.bounds.3);
    if w <= 0 || h <= 0 {
        // A container whose own bounds collapsed (custom pager
        // page laid out 0x0) can still hold laid-out children;
        // Android would clip them, but here the bounds are the
        // port's layout gap, not the app's intent: draw the
        // children with the parent clip instead of hiding a
        // whole screen (ES home).
        for child in &node.children {
            draw_node_off(fb, child, clip, (off.0 - node.scroll_x, off.1 - node.scroll_y));
        }
        return;
    }
    if clip.2 <= 0 || clip.3 <= 0 || x >= clip.0.saturating_add(clip.2)
        || y >= clip.1.saturating_add(clip.3) || x.saturating_add(w) <= clip.0
        || y.saturating_add(h) <= clip.1 { return; }
    let name = if node.widget.is_some() { "TextView" } else { match node.widget_base {
        1 => "TextView",
        2 => "Button",
        _ => node.simple_name(),
    } };
    let name = if node.widget.as_ref().is_some_and(|w| w.kind == crate::material::Kind::ImageButton) { "ImageButton" } else { name };
    let _family = FamilyScope::new(node.family);
    if modern() && node.elevation > 0.5 {
        if let Some([l, t, r, b]) = node.outline {
            crate::material::shadow(fb, clip, ((x + l) as f32, (y + t) as f32, (x + r) as f32, (y + b) as f32), node.outline_radius, node.elevation);
        }
    }
    let (resolved_bg, resolved_bg_img) = node.resolved_background();
    let has_state_bg = !node.background_states.is_empty();
    if modern() {
        crate::material::draw(fb, node, clip, x, y, w, h);
    } else if (node.pressed || node.selected) && !has_state_bg {
        fill_clipped(fb, clip, x, y, w, h, if node.pressed { 0xffff_8800 } else { 0xccff_8800 });
    }
    if let Some(bg) = resolved_bg {
        fill_clipped(fb, clip, x, y, w, h, bg);
    }
    let has_bg_img = resolved_bg_img.is_some();
    if let Some(img) = resolved_bg_img {
        draw_image(fb, clip, img, x, y, w, h, true);
    }
    if modern() {
        // Un fondo con forma no se vela: el rectángulo asomaría por las esquinas.
        // Quien se pinta a sí mismo ya enseña que está pulsado.
        if node.pressed && node.widget.is_none() && !has_bg_img && !node.custom_on_draw { fill_clipped(fb, clip, x, y, w, h, 0x1f00_0000); }
    } else if (node.pressed || node.selected) && has_state_bg && resolved_bg.is_none() && resolved_bg_img.is_none() {
        fill_clipped(fb, clip, x, y, w, h, 0x66ff_8800);
    }
    if name != "ImageView" && name != "ImageButton" && name != "BubbleTextView" && name != "TextView" {
        if let Some(img) = &node.src_image {
            draw_image(fb, clip, img, x, y, w, h, false);
        }
    }
    let inner_clip = (
        clip.0.max(x),
        clip.1.max(y),
        (clip.0 + clip.2).min(x + w) - clip.0.max(x),
        (clip.1 + clip.3).min(y + h) - clip.1.max(y),
    );
    if let Some(l) = &node.live { fb.camera(l.frame, l.matrix, (x, y, w, h), inner_clip); }
    if let Some(img) = &node.surface_image {
        // SurfaceView/GLSurfaceView posted software frame.
        draw_image(fb, clip, img, x, y, w, h, true);
    }
    match name {
        "TextView" | "Button" | "CheckBox" | "RadioButton" | "ToggleButton" | "BubbleTextView" => {
            if name != "TextView" && name != "BubbleTextView" && node.background.is_none() && node.background_image.is_none() {
                fill_clipped(fb, clip, x, y, w, h, COLOR_BUTTON_BG);
                border_clipped(fb, clip, x, y, w, h, COLOR_BUTTON_BORDER);
            }
            if let Some(img) = &node.src_image {
                // Compound drawable on top (home-screen icon + label).
                // Android 2 mdpi launcher icon is 48x48dp; hdpi
                // artwork must not fill the whole cell.
                let icon = dp(48.0).min(w).min((h - dp(26.0)).max(dp(24.0)));
                draw_image(fb, inner_clip, img, x + (w - icon) / 2, y + dp(4.0), icon, icon, false);
            }
            if name == "CheckBox" || name == "RadioButton" || name == "ToggleButton" {
                let bx = x + dp(6.0); let by = y + (h - dp(18.0)) / 2;
                fill_clipped(fb, clip, bx, by, dp(18.0), dp(18.0), 0xffff_ffff);
                border_clipped(fb, clip, bx, by, dp(18.0), dp(18.0), 0xff33_3333);
                if node.checked {
                    fill_clipped(fb, clip, bx + dp(4.0), by + dp(4.0), dp(10.0), dp(10.0), 0xffff_8800);
                }
            }
            let showing_hint = node.text.is_empty() && !node.hint.is_empty();
            // A modern Button subclass with its own onDraw paints its
            // label itself.
            let empty = String::new();
            let text = if node.widget_base == 2 && node.custom_on_draw { &empty }
                else if showing_hint { &node.hint } else { &node.text };
            let (caps, dots);
            let text = if node.secret && !showing_hint && !text.is_empty() { dots = node.shown_text().into_owned(); &dots } else { text };
            let text = if modern() && node.all_caps && !node.secret { caps = text.to_uppercase(); &caps } else { text };
            let color = if modern() && node.widget.is_some() { crate::material::text_color(node, showing_hint) }
                else if showing_hint { COLOR_HINT } else { node.resolved_text_color().unwrap_or(if modern() { crate::material::theme_text() } else { COLOR_TEXT }) };
            let compound_left_w = node.compound_drawables[0].as_ref().map(|i| i.width as i32 + node.compound_padding).unwrap_or(0);
            let compound_right_w = node.compound_drawables[2].as_ref().map(|i| i.width as i32 + node.compound_padding).unwrap_or(0);
            let avail_w = (w - node.padding[0] - node.padding[2] - compound_left_w - compound_right_w).max(1);
            let rich = modern() && !node.text_runs.is_empty() && !showing_hint && !node.secret;
            let chars: Vec<char> = if rich { text.chars().collect() } else { Vec::new() };
            let mut firsts: Vec<usize> = Vec::new();
            let mut lines = if rich && !node.single_line {
                wrap_runs(node, &chars, avail_w).into_iter().map(|(a, b)| {
                    firsts.push(a);
                    chars[a..b].iter().collect()
                }).collect()
            } else if node.single_line || node.ellipsize != 0 && !(modern() && node.max_lines != 1) {
                vec![ellipsize_text(text, avail_w, sp(node.text_size_sp), node.bold, node.ellipsize)]
            } else {
                wrap_text(text, avail_w, sp(node.text_size_sp), node.bold)
            };
            if node.max_lines > 0 && lines.len() > node.max_lines as usize {
                lines.truncate(node.max_lines as usize);
                if let Some(last) = lines.last_mut() {
                    *last = ellipsize_text(&format!("{last}…"), avail_w, sp(node.text_size_sp), node.bold, 3);
                }
            }
            // Compound drawables left/right/bottom (top handled via src_image legacy).
            if let Some(img) = &node.compound_drawables[0] {
                draw_image(fb, inner_clip, img, x + node.padding[0], y, img.width as i32, h, false);
            }
            if let Some(img) = &node.compound_drawables[2] {
                draw_image(fb, inner_clip, img, x + w - node.padding[2] - img.width as i32, y, img.width as i32, h, false);
            }
            if let Some(img) = &node.compound_drawables[3] {
                draw_image(fb, inner_clip, img, x, y + h - img.height as i32, w, img.height as i32, false);
            }
            let total_h = lines.len() as i32 * line_height(sp(node.text_size_sp));
            let (pt, pb) = font_padding(sp(node.text_size_sp));
            let total_h = total_h + pt + pb;
            let mut ty = y + node.padding[1];
            if node.src_image.is_some() {
                // Label sits right under the icon, like the
                // original BubbleTextView, not at the cell bottom.
                ty = y + dp(4.0) + dp(48.0).min(w).min((h - dp(26.0)).max(dp(24.0))) + dp(2.0);
            } else if node.text_gravity() & 0x70 == 0x50 {
                ty = y + h - node.padding[3] - total_h;
            } else if node.text_gravity() & 0x70 == 0x10 || (name != "TextView" && name != "CheckBox" && name != "RadioButton") {
                ty = if modern() { y + node.padding[1] + ((h - node.padding[1] - node.padding[3] - total_h) / 2).max(0) }
                    else { y + ((h - total_h) / 2).max(0) };
            }
            ty += pt;
            for (li, line) in lines.iter().enumerate() {
                let first = firsts.get(li).copied().unwrap_or(0);
                let tw = if rich {
                    let n = line.chars().count();
                    runs_width(node, &chars, first, (first + n).min(chars.len())).ceil() as i32
                } else {
                    measure_text(line, sp(node.text_size_sp), node.bold)
                };
                let mut tx = x + node.padding[0] + compound_left_w;
                if name == "CheckBox" || name == "RadioButton" {
                    tx = x + dp(30.0);
                } else if node.text_gravity() & 0x07 == 0x01 || (name != "TextView" && node.text_gravity() == 0) {
                    tx = x + compound_left_w + if modern() { node.padding[0] } else { 0 } + ((avail_w - tw) / 2).max(0);
                } else if node.text_gravity() & 0x07 == 0x05 && (!modern() || node.text_gravity() & 0x07 != 0x07) {
                    tx = x + w - node.padding[2] - compound_right_w - tw;
                }
                // Declared android:shadow* wins; BubbleTextView
                // falls back to the Froyo workspace label shadow
                // (radius 2, dy 1, black) from the original style.
                let shadow = node.text_shadow.or(if name == "BubbleTextView" {
                    Some(TextShadow { radius: 2.0 * density(), dx: 0.0, dy: density(), color: 0xff00_0000 })
                } else {
                    None
                });
                if rich {
                    draw_text_runs(fb, inner_clip, tx, ty, line, first, node, color);
                } else { match shadow {
                    Some(sh) => draw_text_shadowed(fb, inner_clip, tx, ty, line, sp(node.text_size_sp), node.bold, color, sh),
                    None => draw_text(fb, inner_clip, tx, ty, line, sp(node.text_size_sp), node.bold, color),
                } }
                ty += line_height(sp(node.text_size_sp));
            }
        }
        "AnalogClock" => {
            // Framework AnalogClock: face + hour/minute hands from
            // the host clock (local time, like the status bar).
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let secs = crate::localtime::local_secs(secs);
            let (cx, cy) = (x + w / 2, y + h / 2);
            let r = (w.min(h) / 2 - 2).max(4);
            // Real dial drawable (android:dial) already drawn as
            // src_image; only paint our face when there is none.
            if node.src_image.is_none() {
            for py in (cy - r)..=(cy + r) {
                for px in (cx - r)..=(cx + r) {
                    let (dx, dy) = (px - cx, py - cy);
                    let d2 = dx * dx + dy * dy;
                    if d2 <= r * r {
                        fb.blend_pixel(px, py, if d2 >= (r - 2) * (r - 2) { 0xff22_2222 } else { 0xffff_ffff });
                    }
                }
            }
            }
            let hand = |fb: &mut Framebuffer, index: usize, angle: f32, len: i32, color: u32| {
                if let (Some(dial), Some(img)) = (&node.src_image, &node.clock_hands[index]) {
                    let scale = image_fit_scale(dial, w, h);
                    let (sin, cos) = angle.sin_cos();
                    // Inverse rotation around the dial center, in source pixels.
                    for py in inner_clip.1..inner_clip.1 + inner_clip.3 {
                        for px in inner_clip.0..inner_clip.0 + inner_clip.2 {
                            let dx = ((px - cx) as f32 + 0.5) / scale;
                            let dy = ((py - cy) as f32 + 0.5) / scale;
                            let u = cos * dx + sin * dy + img.width as f32 * 0.5;
                            let v = cos * dy - sin * dx + img.height as f32 * 0.5;
                            if u >= 0.0 && u < img.width as f32 && v >= 0.0 && v < img.height as f32 {
                                fb.blend_pixel(px, py, img.sample_bilinear(u - 0.5, v - 0.5));
                            }
                        }
                    }
                    return;
                }
                for i in 0..=len {
                    let px = cx + (angle.sin() * i as f32) as i32;
                    let py = cy - (angle.cos() * i as f32) as i32;
                    fill_clipped(fb, clip, px, py, 2, 2, color);
                }
            };
            let minute = (secs / 60) % 60;
            let hour = (secs / 3600) % 12;
            // Real dial drawable is the dark Froyo face: light
            // hands, like the original hand drawables. Our own
            // painted face is white: dark hands.
            let hand_color = if node.src_image.is_some() { 0xffff_ffff } else { 0xff22_2222 };
            hand(fb, 0, (hour as f32 + minute as f32 / 60.0) * std::f32::consts::TAU / 12.0, r * 2 / 3, hand_color);
            hand(fb, 1, minute as f32 * std::f32::consts::TAU / 60.0, r - 4, hand_color);
        }
        "EditText" | "AutoCompleteTextView" => {
            if node.background.is_none() {
                fill_clipped(fb, clip, x, y, w, h, COLOR_EDIT_BG);
                border_clipped(fb, clip, x, y, w, h, COLOR_BUTTON_BORDER);
            }
            let showing_hint = node.text.is_empty();
            let text = &*node.shown_text();
            let color = if showing_hint {
                COLOR_HINT
            } else {
                node.text_color.unwrap_or(COLOR_EDIT_TEXT)
            };
            let ty = if node.text_gravity() & 0x70 == 0x50 {
                y + h - node.padding[3] - line_height(sp(node.text_size_sp))
            } else if node.text_gravity() & 0x70 == 0x30 && h > line_height(sp(node.text_size_sp)) * 2 {
                y + node.padding[1]
            } else {
                // EditText framework style: center_vertical.
                y + ((h - line_height(sp(node.text_size_sp))) / 2).max(0)
            };
            let tw = measure_text(text, sp(node.text_size_sp), node.bold);
            let tx = if node.text_gravity() & 0x07 == 0x05 {
                x + w - node.padding[2] - tw
            } else if node.text_gravity() & 0x07 == 0x01 {
                x + ((w - tw) / 2).max(0)
            } else {
                x + node.padding[0] + dp(6.0)
            };
            draw_text(fb, inner_clip, tx, ty, text, sp(node.text_size_sp), node.bold, color);
            if node.focused {
                border_clipped(fb, clip, x, y, w, h, 0xffff_8800);
                let cx = x + node.padding[0] + dp(6.0)
                    + if showing_hint { 0 } else { tw };
                fill_clipped(fb, clip, cx.min(x + w - dp(3.0)), ty, dp(2.0).max(1), line_height(sp(node.text_size_sp)), COLOR_EDIT_TEXT);
            }
        }
        "ImageView" | "ImageButton" => {
            if name == "ImageButton" && !modern() && node.background.is_none() {
                fill_clipped(fb, clip, x, y, w, h, COLOR_BUTTON_BG);
                border_clipped(fb, clip, x, y, w, h, COLOR_BUTTON_BORDER);
            }
            if let Some(img) = &node.src_image {
                // Content box (padding) and ImageView.ScaleType.
                let (cx, cy) = (x + node.padding[0], y + node.padding[1]);
                let cw = w - node.padding[0] - node.padding[2];
                let ch = h - node.padding[1] - node.padding[3];
                let content_clip = (
                    inner_clip.0.max(cx),
                    inner_clip.1.max(cy),
                    (inner_clip.0 + inner_clip.2).min(cx + cw) - inner_clip.0.max(cx),
                    (inner_clip.1 + inner_clip.3).min(cy + ch) - inner_clip.1.max(cy),
                );
                draw_image_scale_type(fb, content_clip, img, cx, cy, cw, ch, node.scale_type);
            }
        }
        "ProgressBar" => {
            // Indeterminate spinner: ring of dots, static frame.
            let cx = x + w / 2;
            let cy = y + h / 2;
            let r = (w.min(h) / 2 - 6).max(4);
            for i in 0..12 {
                let angle = (i as f32) * std::f32::consts::TAU / 12.0;
                let dx = (angle.cos() * r as f32) as i32;
                let dy = (angle.sin() * r as f32) as i32;
                let alpha = 60 + (i as u32 * 195 / 11);
                fill_clipped(fb, clip, cx + dx - 2, cy + dy - 2, 4, 4, (alpha << 24) | 0x00ff_ffff);
            }
        }
        _ if name.contains("ListView") || name.contains("GridView") => {
            // Empty adapter: background only, plus top divider.
            if !modern() { fill_clipped(fb, clip, x, y, w, 1, COLOR_DIVIDER); }
        }
        _ if node.children.is_empty() && !node.text.is_empty() => {
            // Custom TextView/Button subclass (ColorButton etc.).
            if !modern() && node.background.is_none() && node.background_image.is_none() {
                fill_clipped(fb, clip, x, y, w, h, COLOR_BUTTON_BG);
                border_clipped(fb, clip, x, y, w, h, COLOR_BUTTON_BORDER);
            }
            // A subclass overriding onDraw paints its own text
            // (Calculator ColorButton via Canvas.drawText); drawing
            // the node text too doubles the glyph, offset. Its
            // super.onDraw call still draws through the VM.
            if !node.custom_on_draw {
                let color = node.text_color.unwrap_or(COLOR_TEXT);
                let tw = measure_text(&node.text, sp(node.text_size_sp), node.bold);
                let tx = x + ((w - tw) / 2).max(0);
                let ty = y + ((h - line_height(sp(node.text_size_sp))) / 2).max(0);
                draw_text(fb, inner_clip, tx, ty, &node.text, sp(node.text_size_sp), node.bold, color);
            }
        }
        _ => {}
    }
    // Lo que la vista pinta en su onDraw va entre su contenido y sus hijos.
    if node.handle != 0 {
        if fb.recorded() { crate::record::embed_view(fb, node.handle, inner_clip, x, y); }
        OWN_CANVAS.with(|c| {
            if let Some(img) = c.borrow().get(&node.handle) {
                img.blit(fb, inner_clip, x, y, img.width as i32, img.height as i32);
            }
        });
    }
    let animator_restricts = node.view_animator
        && !node.children.iter().any(|c| c.manual_bounds && c.visibility == 0);
    for (idx, child) in node.children.iter().enumerate() {
        if animator_restricts && idx as i32 != node.displayed_child {
            continue;
        }
        // DrawerLayout closed drawers are off-canvas: children with
        // horizontal layout_gravity (left/right) are not drawn
        // until opened (no open state modelled yet, declared).
        if name.contains("DrawerLayout") {
            let g = child.layout_gravity;
            if g == 3 || g == 5 || g == 0x800003u32 as i32 || g == 0x800005u32 as i32 {
                continue;
            }
        }
        draw_node_off(fb, child, inner_clip, (off.0 - node.scroll_x, off.1 - node.scroll_y));
    }
    if name.contains("ListView") && !name.contains("GridView") {
        let dh = node.divider_height.max(0);
        if dh > 0 {
            for child in &node.children {
                if child.visibility == 0 && child.bounds.3 > 0 {
                    let dy = child.bounds.1 + child.bounds.3 + off.1 - node.scroll_y;
                    if dy >= clip.1 && dy < clip.1 + clip.3 {
                        fill_clipped(fb, clip, x, dy, w, dh, node.divider_color.unwrap_or(if modern() { 0x1f00_0000 } else { COLOR_DIVIDER }));
                    }
                }
            }
        }
    }
    if name == "TabWidget" && !node.tabs.is_empty() && h > 0 {
        // Froyo tab strip: dark tabs, selected with orange
        // underline, white centred labels, 1px dividers.
        let n = node.tabs.len() as i32;
        let tw = (w / n.max(1)).max(1);
        for (i, label) in node.tabs.iter().enumerate() {
            let tx = x + i as i32 * tw;
            let selected = i as i32 == node.current_tab;
            fill_clipped(fb, clip, tx, y, tw, h, if selected { 0xff33_3333 } else { 0xff22_2222 });
            if selected {
                fill_clipped(fb, clip, tx, y + h - dp(3.0), tw, dp(3.0), 0xffff_8800);
            }
            if i > 0 {
                fill_clipped(fb, clip, tx, y + dp(6.0), 1, h - dp(12.0), 0xff55_5555);
            }
            let label_w = measure_text(label, sp(14.0), selected);
            let lx = tx + ((tw - label_w) / 2).max(2);
            let ly = y + ((h - line_height(sp(14.0))) / 2).max(0);
            draw_text(fb, clip, lx, ly, label, sp(14.0), selected, 0xffff_ffff);
        }
        fill_clipped(fb, clip, x, y + h - 1, w, 1, 0xff00_0000);
    }
}

/// Render the content tree into a fresh framebuffer with an Android 2
/// style title bar (when `title` is non-empty) and an optional Toast
/// overlay at the bottom. Layout is recomputed for the given size.
pub fn render(
    root: &mut ViewNode,
    width: usize,
    height: usize,
    title: &str,
    toast: Option<&str>,
) -> Framebuffer {
    render_ex(root, width, height, title, toast, false)
}

/// Clock/date from the host clock (local time).
fn host_clock() -> (String, String) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let secs = crate::localtime::local_secs(secs);
    let clock = format!("{:02}:{:02}", (secs / 3600) % 24, (secs / 60) % 60);
    // Civil date from days since epoch (Howard Hinnant's algorithm).
    let days = (secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    let dow = DAYS[(days.rem_euclid(7)) as usize];
    let date = format!("{dow}, {} {d}, {y}", MONTHS[(m - 1) as usize]);
    (clock, date)
}


/// Truncate to fit `max_w` px, ending with ".." when cut.
fn truncate_text(text: &str, max_w: i32, size: f32, bold: bool) -> String {
    ellipsize_text(text, max_w, size, bold, 3)
}
pub fn ellipsize_text(text: &str, max_w: i32, size: f32, bold: bool, mode: i32) -> String {
    if measure_text(text, size, bold) <= max_w { return text.to_string(); }
    match mode {
        1 => { // start
            let mut out = text.to_string();
            while !out.is_empty() && measure_text(&format!("…{out}"), size, bold) > max_w { out.remove(0); }
            format!("…{out}")
        }
        2 => { // middle
            let chars: Vec<char> = text.chars().collect();
            let mut keep = chars.len();
            loop {
                let half = keep / 2;
                let cand: String = chars[..half].iter().collect::<String>() + "…" + &chars[chars.len()-(keep-half)..].iter().collect::<String>();
                if measure_text(&cand, size, bold) <= max_w || keep == 0 { return cand; }
                keep -= 1;
            }
        }
        _ => {
            let mut out = text.to_string();
            while !out.is_empty() && measure_text(&format!("{out}…"), size, bold) > max_w { out.pop(); }
            format!("{out}…")
        }
    }
}

/// Small square notification icon drawn by the port (own glyph: dark
/// tile with the app initial). The app's real icon resource is not
/// rasterised yet, so we never fake its artwork.
fn draw_notification_icon(fb: &mut Framebuffer, x: i32, y: i32, size: i32, label: &str) {
    fb.fill_rect(x, y, size, size, 0xff44_4444);
    border(fb, x, y, size, size, 0xff22_2222);
    let initial = label
        .chars()
        .find(|c| c.is_alphanumeric())
        .unwrap_or('!')
        .to_uppercase()
        .next()
        .unwrap_or('!');
    let s = initial.to_string();
    let text_px = sp(14.0);
    let tw = measure_text(&s, text_px, true);
    draw_text(
        fb,
        (x, y, size, size),
        x + (size - tw) / 2,
        y + (size - line_height(text_px)) / 2,
        &s,
        text_px,
        true,
        0xffff_ffff,
    );
}

/// Original Android 2.2 (Froyo) status icons, unmodified PNGs from
/// AOSP frameworks/base core/res drawable-mdpi at android-2.2_r1
/// (see crates/vm/assets/statusbar/NOTICE). 25x25 mdpi, the era
/// size for the 25px bar. Froyo has no "_fully" variants and its
/// battery levels are only 0/10/20/40/60/80/100.
fn status_icon(name: &str) -> Option<GuiImage> {
    let bytes: &[u8] = match name {
        "stat_sys_battery_0" => include_bytes!("../assets/statusbar/stat_sys_battery_0.png"),
        "stat_sys_battery_10" => include_bytes!("../assets/statusbar/stat_sys_battery_10.png"),
        "stat_sys_battery_20" => include_bytes!("../assets/statusbar/stat_sys_battery_20.png"),
        "stat_sys_battery_40" => include_bytes!("../assets/statusbar/stat_sys_battery_40.png"),
        "stat_sys_battery_60" => include_bytes!("../assets/statusbar/stat_sys_battery_60.png"),
        "stat_sys_battery_80" => include_bytes!("../assets/statusbar/stat_sys_battery_80.png"),
        "stat_sys_battery_100" => include_bytes!("../assets/statusbar/stat_sys_battery_100.png"),
        "stat_sys_battery_charge_anim0" => include_bytes!("../assets/statusbar/stat_sys_battery_charge_anim0.png"),
        "stat_sys_battery_charge_anim1" => include_bytes!("../assets/statusbar/stat_sys_battery_charge_anim1.png"),
        "stat_sys_battery_charge_anim2" => include_bytes!("../assets/statusbar/stat_sys_battery_charge_anim2.png"),
        "stat_sys_battery_charge_anim3" => include_bytes!("../assets/statusbar/stat_sys_battery_charge_anim3.png"),
        "stat_sys_battery_charge_anim4" => include_bytes!("../assets/statusbar/stat_sys_battery_charge_anim4.png"),
        "stat_sys_battery_charge_anim5" => include_bytes!("../assets/statusbar/stat_sys_battery_charge_anim5.png"),
        "stat_sys_battery_unknown" => include_bytes!("../assets/statusbar/stat_sys_battery_unknown.png"),
        "stat_sys_signal_0" => include_bytes!("../assets/statusbar/stat_sys_signal_0.png"),
        "stat_sys_signal_1" => include_bytes!("../assets/statusbar/stat_sys_signal_1.png"),
        "stat_sys_signal_2" => include_bytes!("../assets/statusbar/stat_sys_signal_2.png"),
        "stat_sys_signal_3" => include_bytes!("../assets/statusbar/stat_sys_signal_3.png"),
        "stat_sys_signal_4" => include_bytes!("../assets/statusbar/stat_sys_signal_4.png"),
        "stat_sys_wifi_signal_0" => include_bytes!("../assets/statusbar/stat_sys_wifi_signal_0.png"),
        "stat_sys_wifi_signal_1" => include_bytes!("../assets/statusbar/stat_sys_wifi_signal_1.png"),
        "stat_sys_wifi_signal_2" => include_bytes!("../assets/statusbar/stat_sys_wifi_signal_2.png"),
        "stat_sys_wifi_signal_3" => include_bytes!("../assets/statusbar/stat_sys_wifi_signal_3.png"),
        "stat_sys_wifi_signal_4" => include_bytes!("../assets/statusbar/stat_sys_wifi_signal_4.png"),
        _ => return None,
    };
    // Decode once per icon per thread: the status bar redraws
    // every rendered frame and PNG inflate is not free.
    thread_local! {
        static ICON_CACHE: std::cell::RefCell<std::collections::HashMap<String, GuiImage>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    ICON_CACHE.with(|cache| {
        if let Some(img) = cache.borrow().get(name) {
            return Some(img.clone());
        }
        let img = crate::png::decode_png(bytes).ok().map(|img| GuiImage {
            width: img.width,
            height: img.height,
            pixels: img.pixels,
            nine_patch: false, shape: None
        })?;
        cache.borrow_mut().insert(name.to_string(), img.clone());
        Some(img)
    })
}

/// Froyo battery icon for a percent: the closest bundled level at
/// or below it (75% -> stat_sys_battery_60), charge animation frame
/// while charging.
fn battery_icon_name(state: &StatusBarState, charge_frame: usize) -> String {
    if state.battery_unknown {
        return "stat_sys_battery_unknown".to_string();
    }
    if state.charging {
        return format!("stat_sys_battery_charge_anim{}", charge_frame % 6);
    }
    let level = [100u8, 80, 60, 40, 20, 10, 0]
        .into_iter()
        .find(|l| state.battery_percent >= *l)
        .unwrap_or(0);
    format!("stat_sys_battery_{level}")
}

/// Stroke one segment with round caps, anti-aliased by coverage
/// of the distance to the segment. Own drawing for the nav icons
/// (no copied Samsung assets).
fn stroke_segment(fb: &mut Framebuffer, x0: f32, y0: f32, x1: f32, y1: f32, width_px: f32, color: u32) {
    let all = (0, 0, fb.width as i32, fb.height as i32);
    if fb.rec_line(all, (x0, y0), (x1, y1), width_px, color | 0xff00_0000) { return; }
    let pad = width_px / 2.0 + 1.0;
    let min_x = (x0.min(x1) - pad).floor() as i32;
    let max_x = (x0.max(x1) + pad).ceil() as i32;
    let min_y = (y0.min(y1) - pad).floor() as i32;
    let max_y = (y0.max(y1) + pad).ceil() as i32;
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len2 = dx * dx + dy * dy;
    for py in min_y..=max_y {
        for px in min_x..=max_x {
            let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
            let t = if len2 > 0.0 {
                (((cx - x0) * dx + (cy - y0) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (qx, qy) = (x0 + t * dx, y0 + t * dy);
            let dist = ((cx - qx).powi(2) + (cy - qy).powi(2)).sqrt();
            let cov = (width_px / 2.0 + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = (cov * 255.0).round() as u32;
                fb.blend_pixel(px, py, (a << 24) | (color & 0x00ff_ffff));
            }
        }
    }
}

/// Stroke a polyline (points in px).
fn stroke_polyline(fb: &mut Framebuffer, pts: &[(f32, f32)], width_px: f32, color: u32) {
    for pair in pts.windows(2) {
        stroke_segment(fb, pair[0].0, pair[0].1, pair[1].0, pair[1].1, width_px, color);
    }
}

/// Anti-aliased ring (circle outline) of radius `r` centred at
/// (cx, cy), stroke `w` px.
fn stroke_ring(fb: &mut Framebuffer, cx: f32, cy: f32, r: f32, w: f32, color: u32) {
    if fb.rec_ring((0, 0, fb.width as i32, fb.height as i32), cx, cy, r, w, color) { return; }
    let pad = r + w / 2.0 + 1.0;
    for py in (cy - pad).floor() as i32..=(cy + pad).ceil() as i32 {
        for px in (cx - pad).floor() as i32..=(cx + pad).ceil() as i32 {
            let d = ((px as f32 + 0.5 - cx).powi(2) + (py as f32 + 0.5 - cy).powi(2)).sqrt();
            let cov = (w / 2.0 + 0.5 - (d - r).abs()).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = (cov * ((color >> 24) as f32)).round() as u32;
                fb.blend_pixel(px, py, (a << 24) | (color & 0x00ff_ffff));
            }
        }
    }
}

/// Anti-aliased filled disc.
fn fill_disc(fb: &mut Framebuffer, cx: f32, cy: f32, r: f32, color: u32) {
    if fb.rec_round((0, 0, fb.width as i32, fb.height as i32), (cx - r, cy - r, cx + r, cy + r), r, color) { return; }
    for py in (cy - r - 1.0).floor() as i32..=(cy + r + 1.0).ceil() as i32 {
        for px in (cx - r - 1.0).floor() as i32..=(cx + r + 1.0).ceil() as i32 {
            let d = ((px as f32 + 0.5 - cx).powi(2) + (py as f32 + 0.5 - cy).powi(2)).sqrt();
            let cov = (r + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = (cov * ((color >> 24) as f32)).round() as u32;
                fb.blend_pixel(px, py, (a << 24) | (color & 0x00ff_ffff));
            }
        }
    }
}

/// Navigation bar: light bar with three line icons in one
/// consistent style (same stroke, rounded ends, anti-aliased):
/// back = triangle pointing left, home = circle, menu = the
/// classic Android MENU key (three lines). A held button shows a
/// soft round highlight, like a touch ripple. Recent apps: long
/// press on home.
/// Hoy: solo la línea de gestos, flotando sobre la app.
pub fn draw_nav_bar(fb: &mut Framebuffer, pressed: Option<NavButton>) {
    let w = dp(108.0);
    let h = dp(if pressed.is_some() { 6.0 } else { 5.0 });
    let top = fb.height as i32 - (nav_bar_h() + h) / 2;
    // Sin fondo: clara u oscura según lo que tenga debajo.
    let (_, light) = systemui17::content_tone(fb, top + h / 2);
    systemui17::fill_round(fb, ((fb.width as i32 - w)/2, top, w, h), h/2, if light { 0xff20_2020 } else { 0xfff7_f7f7 });
}

/// Former Android 2.0-style navigation bar (kept for reference).
#[allow(dead_code)]
fn draw_nav_bar_android2(fb: &mut Framebuffer, pressed: Option<NavButton>) {
    let width = fb.width as i32;
    let height = fb.height as i32;
    let bar_h = nav_bar_h();
    let top = height - bar_h;
    fb.fill_rect(0, top, width, bar_h, 0xfff8_f9fa);
    fb.fill_rect(0, top, width, dp(1.0).max(1), 0xffdf_e1e5);
    let ink = 0xff3c_4043u32;
    let cy = top as f32 + bar_h as f32 / 2.0;
    let u = density() * (NAV_BAR_H as f32 / 48.0);
    let stroke = (1.8 * u).max(1.5);
    let centre = |idx: i32| width as f32 * (2 * idx + 1) as f32 / 6.0;
    if let Some(btn) = pressed {
        let idx = match btn {
            NavButton::Back => 0,
            NavButton::Home => 1,
            NavButton::Menu => 2,
        };
        fill_disc(fb, centre(idx), cy, 19.0 * u, 0x2e3c_4043);
    }
    // Back: rounded triangle pointing left.
    {
        let cx = centre(0) - 1.0 * u;
        let (l, r, h) = (cx - 7.5 * u, cx + 7.0 * u, 8.5 * u);
        let pts = [(r, cy - h), (l, cy), (r, cy + h), (r, cy - h)];
        stroke_polyline(fb, &pts, stroke, ink);
    }
    // Home: circle.
    stroke_ring(fb, centre(1), cy, 8.5 * u, stroke, ink);
    // Menu: three lines (classic MENU key).
    {
        let cx = centre(2);
        for dy in [-6.0f32, 0.0, 6.0] {
            let y = cy + dy * u;
            stroke_segment(fb, cx - 8.0 * u, y, cx + 8.0 * u, y, stroke, ink);
        }
    }
}

/// Recents panel above the navigation bar: dimmed content, white
/// panel, one row per recent activity (icon + label + detail).
/// Honest empty state when nothing was opened yet.
pub fn draw_recents(fb: &mut Framebuffer, items: &[RecentItem]) {
    let w = fb.width as i32;
    let h = fb.height as i32;
    fb.fill_rect(0, 0, w, h, 0xcc0b_1220);
    let count = items.len().min(3);
    if count == 0 {
        let msg = "Sin apps recientes";
        let tw = measure_text(msg, sp(17.0), false);
        draw_text(fb, (0, h/2, w, dp(36.0)), (w-tw)/2, h/2, msg, sp(17.0), false, 0xffff_ffff);
        return;
    }
    let gap = dp(8.0);
    let margin = dp(12.0);
    let card_w = (w-2*margin-gap*(count as i32-1))/count as i32;
    let card_h = (h-nav_bar_h()-status_bar_h()-dp(115.0)).max(dp(150.0));
    let top = status_bar_h()+dp(50.0);
    for (i,item) in items.iter().take(count).enumerate() {
        let x = margin+i as i32*(card_w+gap);
        systemui17::fill_round(fb,(x,top,card_w,card_h),dp(18.0),0xfff4_f5f8);
        if let Some(preview) = &item.preview {
            let inset=dp(3.0);
            let pw=card_w-2*inset;
            let ph=card_h-dp(56.0);
            preview.blit(fb,(x+inset,top+inset,pw,ph),x+inset,top+inset,pw,ph);
            // Rounded corners cover the square corners of the preview.
            for yy in 0..dp(15.0) {
                for xx in 0..dp(15.0) {
                    let r=dp(15.0) as f32;
                    if ((r-xx as f32).powi(2)+(r-yy as f32).powi(2)).sqrt()>r {
                        fb.fill_rect(x+xx,top+yy,1,1,0xff0b_1220);
                        fb.fill_rect(x+card_w-1-xx,top+yy,1,1,0xff0b_1220);
                    }
                }
            }
        }
        let icon=dp(24.0);
        if let Some(img)=&item.icon { img.blit(fb,(x,top+card_h-dp(46.0),card_w,dp(40.0)),x+dp(8.0),top+card_h-dp(43.0),icon,icon); }
        let label=truncate_text(&item.label,card_w-icon-dp(20.0),sp(14.0),true);
        draw_text(fb,(x+icon+dp(10.0),top+card_h-dp(46.0),card_w-icon-dp(10.0),dp(40.0)),x+icon+dp(10.0),top+card_h-dp(38.0),&label,sp(14.0),true,0xff22_2222);
    }
}

/// Classic white Android 2.2 (Froyo) status bar: light grey-white
/// gradient, dark clock text, and the original Froyo battery /
/// signal / wifi PNGs on the right. Signal/wifi/battery levels are
/// declared state (no radio/battery hardware behind them yet); the
/// clock is the host clock in UTC. Notification icons sit on the
/// left with the latest ticker text, like the original ticker.
/// Status bar: the Android 17 SystemUI one, replacing Android 2.0's.
fn draw_status_bar(fb: &mut Framebuffer, width: i32, notifications: &[NotificationItem], state: &StatusBarState) {
    draw_status_bar_17(fb, width, notifications, state)
}

#[allow(dead_code)]
fn draw_status_bar_android2(fb: &mut Framebuffer, width: i32, notifications: &[NotificationItem], state: &StatusBarState) {
    let bar_h = status_bar_h();
    // White/grey vertical gradient.
    for y in 0..bar_h {
        let v = 0xf8 - (y as u32 * 0x38 / bar_h.max(1) as u32);
        fb.fill_rect(0, y, width, 1, 0xff00_0000 | (v << 16) | (v << 8) | v);
    }
    fb.fill_rect(0, bar_h - 1, width, 1, 0xff88_8888);
    let dark = 0xff33_3333;
    // Notification icons, left side.
    let mut x = dp(4.0);
    for n in notifications.iter().take(6) {
        draw_notification_icon(fb, x, dp(4.0), dp(27.0), &n.app_label);
        x += dp(32.0);
    }
    // Right side, original order: wifi, signal, battery, clock.
    let (clock, _) = host_clock();
    let tw = measure_text(&clock, sp(19.5), true);
    let clock_x = width - tw - dp(8.0);
    let charge_frame = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as usize)
        .unwrap_or(0);
    let mut names: Vec<String> = Vec::new();
    if let Some(w) = state.wifi_level {
        names.push(format!("stat_sys_wifi_signal_{}", w.min(4)));
    }
    names.push(format!("stat_sys_signal_{}", state.signal_level.min(4)));
    names.push(battery_icon_name(state, charge_frame));
    // Original mdpi 25x25 artwork scaled to the wider bar
    // (35dp, 70px on M11) keeping proportion with the bar.
    let icon_px = bar_h;
    let icons_w = names.len() as i32 * icon_px;
    let mut ix = clock_x - icons_w - dp(2.0);
    let icons_left = ix;
    for name in &names {
        if let Some(icon) = status_icon(name) {
            draw_image(fb, (0, 0, width, bar_h), &icon, ix, 0, icon_px, icon_px, true);
        }
        ix += icon_px;
    }
    draw_text(fb, (0, 0, width, bar_h), clock_x, dp(6.0), &clock, sp(19.5), true, dark);
    // Ticker text of the newest notification, after its icons.
    if let Some(last) = notifications.iter().rev().find(|n| !n.ticker.is_empty()) {
        let max_w = icons_left - x - dp(4.0);
        if max_w > dp(30.0) {
            let ticker = truncate_text(&last.ticker, max_w, sp(18.0), false);
            draw_text(fb, (x, 0, max_w, bar_h), x + dp(2.0), dp(7.0), &ticker, sp(18.0), false, dark);
        }
    }
}

/// Notification shade (cortina) in classic Android 2 style: date
/// header, light rows with icon/title/text/time, Clear button, and
/// the dimmed desktop below. Own drawing, Froyo-style colours.
#[allow(dead_code)]
fn draw_shade_android2(fb: &mut Framebuffer, width: i32, height: i32, notifications: &[NotificationItem]) {
    let panel_h = shade_height(notifications.len());
    // Dim everything below the panel.
    fb.fill_rect(0, status_bar_h() + panel_h, width, height - status_bar_h() - panel_h, 0xaa00_0000);
    // Header: dark band with date, like the original shade.
    fb.fill_rect(0, status_bar_h(), width, shade_header_h(), 0xff2b_2b2b);
    let (_, date) = host_clock();
    draw_text(
        fb,
        (0, status_bar_h(), width, shade_header_h()),
        dp(10.0),
        status_bar_h() + dp(6.0),
        &date,
        sp(14.0),
        true,
        0xffff_ffff,
    );
    let count_label = if notifications.is_empty() {
        "No notifications".to_string()
    } else {
        format!("Notifications ({})", notifications.len())
    };
    let cw = measure_text(&count_label, sp(13.0), false);
    draw_text(
        fb,
        (0, status_bar_h(), width, shade_header_h()),
        width - cw - dp(10.0),
        status_bar_h() + dp(7.0),
        &count_label,
        sp(13.0),
        false,
        0xffcc_cccc,
    );
    let rows_y = status_bar_h() + shade_header_h();
    if notifications.is_empty() {
        fb.fill_rect(0, rows_y, width, shade_row_h(), 0xfff2_f2f2);
        let msg = "No notifications";
        let mw = measure_text(msg, sp(14.0), false);
        draw_text(
            fb,
            (0, rows_y, width, shade_row_h()),
            (width - mw) / 2,
            rows_y + dp(20.0),
            msg,
            sp(14.0),
            false,
            0xff77_7777,
        );
    }
    for (i, n) in notifications.iter().enumerate() {
        let y = rows_y + i as i32 * shade_row_h();
        fb.fill_rect(0, y, width, shade_row_h(), 0xfff7_f7f7);
        fb.fill_rect(0, y + shade_row_h() - 1, width, 1, 0xffcc_cccc);
        draw_notification_icon(fb, dp(8.0), y + dp(8.0), dp(42.0), &n.app_label);
        let tx = dp(60.0);
        let title_raw = if n.title.is_empty() { &n.app_label } else { &n.title };
        let title = truncate_text(title_raw, width - tx - dp(64.0), sp(15.0), true);
        draw_text(fb, (tx, y, width - tx - dp(60.0), dp(24.0)), tx, y + dp(6.0), &title, sp(15.0), true, 0xff11_1111);
        if !n.text.is_empty() {
            let reserve = if n.ongoing { dp(64.0) } else { dp(16.0) };
            let text = truncate_text(&n.text, width - tx - reserve, sp(13.0), false);
            draw_text(fb, (tx, y + dp(26.0), width - tx - dp(16.0), dp(22.0)), tx, y + dp(28.0), &text, sp(13.0), false, 0xff55_5555);
        }
        if !n.when_label.is_empty() {
            let ww = measure_text(&n.when_label, sp(12.0), false);
            draw_text(
                fb,
                (0, y, width, dp(20.0)),
                width - ww - dp(10.0),
                y + dp(7.0),
                &n.when_label,
                sp(12.0),
                false,
                0xff88_8888,
            );
        }
        if n.ongoing {
            let label = "Ongoing";
            let lw = measure_text(label, sp(11.0), false);
            draw_text(fb, (0, y + dp(24.0), width, dp(16.0)), width - lw - dp(10.0), y + dp(26.0), label, sp(11.0), false, 0xff99_9999);
        }
    }
    if !notifications.is_empty() {
        let clear_y = rows_y + notifications.len() as i32 * shade_row_h();
        fb.fill_rect(0, clear_y, width, shade_clear_h(), 0xffdd_dddd);
        let bw = dp(130.0);
        let bx = (width - bw) / 2;
        fb.fill_rect(bx, clear_y + dp(5.0), bw, shade_clear_h() - dp(10.0), 0xff44_4444);
        border(fb, bx, clear_y + dp(5.0), bw, shade_clear_h() - dp(10.0), 0xff22_2222);
        let label = "Clear";
        let lw = measure_text(label, sp(14.0), true);
        draw_text(
            fb,
            (bx, clear_y, bw, shade_clear_h()),
            bx + (bw - lw) / 2,
            clear_y + dp(10.0),
            label,
            sp(14.0),
            true,
            0xffff_ffff,
        );
    }
    // Bottom edge of the panel (the drag handle strip).
    fb.fill_rect(0, status_bar_h() + panel_h - dp(3.0), width, dp(3.0), 0xff99_9999);
}

/// Amplía una imagen opaca a `size` con filtro bilineal y deja en `out` el
/// recorte que empieza en `from`. Con enteros y fila a fila: el fondo se
/// rehace en cada paso al cambiar el tamaño de la ventana.
fn enlarge_opaque(img: &GuiImage, size: (usize, usize), from: (usize, usize), width: usize, out: &mut [u32]) {
    // Píxel anterior, siguiente y peso del siguiente (0..=256).
    let tap = |i: usize, src: usize, dst: usize| {
        let at = ((i as f32 + 0.5) * (src as f32 / dst as f32) - 0.5).clamp(0.0, (src - 1) as f32);
        let first = at as usize;
        (first, (first + 1).min(src - 1), ((at - first as f32) * 256.0).round() as u32)
    };
    // Dos canales por palabra: rojo y azul, y verde aparte.
    let mix = |a: u32, b: u32, t: u32| {
        let rb = ((a & 0xff_00ff) * (256 - t) + (b & 0xff_00ff) * t + 0x80_0080) >> 8 & 0xff_00ff;
        let g = ((a & 0xff00) * (256 - t) + (b & 0xff00) * t + 0x8000) >> 8 & 0xff00;
        rb | g
    };
    let columns: Vec<_> = (0..width).map(|x| tap(from.0 + x, img.width, size.0)).collect();
    let mut row = vec![0u32; img.width];
    for (y, line) in out.chunks_exact_mut(width).enumerate() {
        let (a, b, t) = tap(from.1 + y, img.height, size.1);
        let (a, b) = (&img.pixels[a * img.width..][..img.width], &img.pixels[b * img.width..][..img.width]);
        for ((r, p), q) in row.iter_mut().zip(a).zip(b) { *r = mix(*p, *q, t); }
        for (dst, &(a, b, t)) in line.iter_mut().zip(&columns) { *dst = 0xff00_0000 | mix(row[a], row[b], t); }
    }
}

#[test]
fn enlarging_matches_the_reference_filter() {
    let img = GuiImage {
        width: 5, height: 4, nine_patch: false, shape: None,
        pixels: (0..20u32).map(|i| 0xff00_0000 | (i * 12) << 16 | (255 - i * 9) << 8 | (i * 97 & 255)).collect(),
    };
    let full = img.resized(23, 17);
    let mut out = vec![0; 11 * 9];
    enlarge_opaque(&img, (23, 17), (6, 4), 11, &mut out);
    for (i, p) in out.iter().enumerate() {
        let q = full.pixels[(4 + i / 11) * 23 + 6 + i % 11];
        for s in [0, 8, 16, 24] {
            assert!((p >> s & 255).abs_diff(q >> s & 255) <= 2, "{i}: {p:08x} {q:08x}");
        }
    }
}

/// Pantalla anotada que empieza con el fondo de escritorio o con un color.
fn wallpaper_screen(width: usize, height: usize, wallpaper: bool, color: u32) -> Framebuffer {
    type Kept = Option<(usize, usize, std::sync::Arc<crate::record::Texture>)>;
    thread_local! { static TEXTURE: std::cell::RefCell<Kept> = const { std::cell::RefCell::new(None) }; }
    let all = (0, 0, width as i32, height as i32);
    let tex = TEXTURE.with_borrow_mut(|t| {
        if wallpaper && !t.as_ref().is_some_and(|t| (t.0, t.1) == (width, height)) {
            let mut pixels = Vec::new();
            *t = wallpaper_frame(width, height, &mut pixels)
                .then(|| (width, height, crate::record::texture(&GuiImage { width, height, pixels, nine_patch: false, shape: None })));
        }
        t.as_ref().filter(|_| wallpaper).map(|t| t.2.clone())
    });
    let Some(tex) = tex else { return Framebuffer::screen(width, height, color) };
    let mut fb = Framebuffer::screen(width, height, 0);
    fb.rec_image(tex, all, all);
    fb
}

thread_local! {
    static WALLPAPER: std::cell::RefCell<Option<(usize, usize, GuiImage)>> = const { std::cell::RefCell::new(None) };
}

/// Pone en las primeras `rows` filas de `fb` las del fondo de pantalla.
pub(crate) fn wallpaper_top(fb: &mut Framebuffer, rows: usize) -> bool {
    let (w, h) = (fb.width, fb.height);
    let n = (rows * w).min(fb.pixels.len());
    let mut copy = |fb: &mut Framebuffer| WALLPAPER.with_borrow(|c| match c {
        Some((cw, ch, img)) if (*cw, *ch) == (w, h) => { fb.pixels[..n].copy_from_slice(&img.pixels[..n]); true }
        _ => false,
    });
    copy(fb) || wallpaper_frame(w, h, &mut Vec::new()) && copy(fb)
}

/// Default Froyo wallpaper cover-cropped to exactly (width,
/// height), cached per size per thread. None if the bundled PNG
/// fails to decode (then the window background shows, as before).
/// Añade el fondo de pantalla a `out`; false si no se puede leer.
pub(crate) fn wallpaper_frame(width: usize, height: usize, out: &mut Vec<u32>) -> bool {
    // A un búfer que ya mide lo justo se copia entre todos los núcleos.
    let ready = out.len() == width * height && !out.is_empty();
    WALLPAPER.with(|cache| {
        if let Some((w, h, img)) = &*cache.borrow() {
            if *w == width && *h == height {
                if ready {
                    crate::shade_glass::rows(out, width, height, &|y, row| row.copy_from_slice(&img.pixels[y * width..][..width]));
                } else {
                    out.clear();
                    out.extend_from_slice(&img.pixels);
                }
                return true;
            }
        }
        static SOURCE: std::sync::OnceLock<Option<GuiImage>> = std::sync::OnceLock::new();
        let source = SOURCE.get_or_init(|| {
            let img = crate::png::decode_png(include_bytes!("../assets/wallpaper/default_wallpaper.png")).ok()?;
            Some(GuiImage { width: img.width, height: img.height, pixels: img.pixels, nine_patch: false, shape: None })
        });
        let Some(wp) = source else { return false };
        let scale = (width as f32 / wp.width as f32).max(height as f32 / wp.height as f32);
        let dw = ((wp.width as f32 * scale).ceil() as usize).max(width);
        let dh = ((wp.height as f32 * scale).ceil() as usize).max(height);
        let ox = (dw - width) / 2;
        let oy = (dh - height) / 2;
        let mut pixels = vec![0u32; width * height];
        if wp.width <= dw && wp.height <= dh {
            enlarge_opaque(wp, (dw, dh), (ox, oy), width, &mut pixels);
            out.clear();
            out.extend_from_slice(&pixels);
            *cache.borrow_mut() = Some((width, height, GuiImage { width, height, pixels, nine_patch: false, shape: None }));
            return true;
        }
        // Como `resized`, pero solo lo que se ve y repartido entre núcleos.
        let (foot_w, foot_h) = (wp.width as f32 / dw as f32, wp.height as f32 / dh as f32);
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let band = height.div_ceil(workers).max(1);
        std::thread::scope(|scope| {
            for (n, rows) in pixels.chunks_mut((band * width).max(1)).enumerate() {
                scope.spawn(move || {
                    for (y, row) in rows.chunks_exact_mut(width).enumerate() {
                        let cy = ((oy + n * band + y) as f32 + 0.5) * foot_h - 0.5;
                        for (x, out) in row.iter_mut().enumerate() {
                            *out = wp.sample_area(((ox + x) as f32 + 0.5) * foot_w - 0.5, cy, foot_w, foot_h);
                        }
                    }
                });
            }
        });
        let frame = GuiImage { width, height, pixels, nine_patch: false, shape: None };
        out.extend_from_slice(&frame.pixels);
        *cache.borrow_mut() = Some((width, height, frame));
        true
    })
}

/// `status_bar`: draw the classic white Android 2 status bar
/// (SystemUI of the port) above the app, with its notifications;
/// `shade_open` draws the notification shade over the content.
#[allow(clippy::too_many_arguments)]
pub fn render_system(
    root: &mut ViewNode,
    width: usize,
    height: usize,
    title: &str,
    toast: Option<&str>,
    status_bar: bool,
    notifications: &[NotificationItem],
    shade_open: bool,
) -> Framebuffer {
    render_system_with_state(root, width, height, title, toast, status_bar, notifications, shade_open, &StatusBarState::default())
}

#[allow(clippy::too_many_arguments)]
pub fn render_system_with_state(
    root: &mut ViewNode,
    width: usize,
    height: usize,
    title: &str,
    toast: Option<&str>,
    status_bar: bool,
    notifications: &[NotificationItem],
    shade_open: bool,
    state: &StatusBarState,
) -> Framebuffer {
    render_system_full(root, width, height, title, toast, status_bar, notifications, shade_open, state, false, None)
}

/// Full SystemUI frame: status bar + shade + navigation bar +
/// recents panel. With `nav_bar` on, the gesture line floats over
/// the app, drawn last; it reserves no space. `recents`
/// Some(items) draws the recents panel.
#[allow(clippy::too_many_arguments)]
pub fn render_system_full(
    root: &mut ViewNode,
    width: usize,
    height: usize,
    title: &str,
    toast: Option<&str>,
    status_bar: bool,
    notifications: &[NotificationItem],
    shade_open: bool,
    state: &StatusBarState,
    nav_bar: bool,
    recents: Option<&[RecentItem]>,
) -> Framebuffer {
    layout_system(root, width, height, title, status_bar);
    let mut canvases = std::collections::HashMap::new();
    let mut fb = draw_system(
        root, width, height, title, toast, status_bar, notifications,
        if shade_open { 1.0 } else { 0.0 }, state, recents, &mut canvases, Vec::new(),
    );
    if nav_bar { draw_nav_bar(&mut fb, None); }
    fb
}

thread_local! {
    /// onDraw de cada vista propia durante `draw_system`.
    static OWN_CANVAS: std::cell::RefCell<Canvases> = Default::default();
}
type Canvases = std::sync::Arc<std::collections::HashMap<u32, GuiImage>>;

/// ¿Hay algo girado o a otra escala? Una franja no tendría lo que le llega de
/// las vecinas.
fn has_transform(node: &ViewNode) -> bool {
    node.visibility == 0 && (node.turn.is_some_and(|t| !t.moves_only() || t.dx != 0.0 || t.dy != 0.0) || node.anim_dx.abs() > 0.01 || node.anim_dy.abs() > 0.01 || node.anim_rotate_deg.abs() > 0.01
        || (node.anim_sx - 1.0).abs() > 0.001 || (node.anim_sy - 1.0).abs() > 0.001
        || node.children.iter().any(has_transform))
}

/// Dibuja el árbol en franjas horizontales, una por núcleo. Cada franja es
/// una pantalla más baja con el árbol subido: el resultado es el mismo.
fn draw_tree(fb: &mut Framebuffer, root: &ViewNode, (top, height): (i32, i32), canvases: &mut std::collections::HashMap<u32, GuiImage>, parts: usize) {
    let shared: Canvases = std::sync::Arc::new(std::mem::take(canvases));
    let width = fb.width;
    if fb.recorded() || parts < 2 || height < 2 || has_transform(root) {
        OWN_CANVAS.set(shared.clone());
        draw_node(fb, root, (0, top, width as i32, height));
        OWN_CANVAS.take();
    } else {
        #[cfg(test)]
        let whole = {
            let mut one = Framebuffer { width, height: fb.height, pixels: fb.pixels.clone(), rec: None };
            OWN_CANVAS.set(shared.clone());
            draw_node(&mut one, root, (0, top, width as i32, height));
            OWN_CANVAS.take();
            one.pixels
        };
        let density = DENSITY.get();
        let band = (height as usize).div_ceil(parts);
        let area = &mut fb.pixels[top as usize * width..(top + height) as usize * width];
        let bands: Vec<_> = area.chunks_mut(band * width).map(std::sync::Mutex::new).collect();
        crate::pool::run(bands.len(), &|n| {
            thread_local! { static ROWS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) }; }
            let before = DENSITY.replace(density);
            OWN_CANVAS.set(shared.clone());
            let mut rows = bands[n].lock().unwrap();
            let mut pixels = ROWS.take();
            pixels.clear();
            pixels.extend_from_slice(&rows);
            let mut part = Framebuffer { width, height: rows.len() / width, pixels, rec: None };
            let _family = FamilyScope::new(0);
            let clip = (0, 0, width as i32, part.height as i32);
            draw_node_off(&mut part, root, clip, (0, -(top + (n * band) as i32)));
            rows.copy_from_slice(&part.pixels);
            ROWS.set(part.pixels);
            OWN_CANVAS.take();
            DENSITY.set(before);
        });
        // En las pruebas se comprueba siempre contra el dibujo de una pieza.
        #[cfg(test)]
        assert!(whole == fb.pixels, "las franjas no dan la misma imagen");
    }
    *canvases = std::sync::Arc::into_inner(shared).unwrap_or_default();
}

/// Alto de las barras superiores. La línea de gestos no reserva sitio.
fn system_insets(title: &str, status_bar: bool) -> (i32, i32) {
    let status_h = if status_bar { status_bar_h() } else { 0 };
    let title_h = if title.is_empty() || title == "\u{0}" { 0 } else { dp(25.0) };
    (status_h, title_h)
}

/// Coloca el árbol en la zona que dejan las barras, sin dibujar.
pub(crate) fn layout_system(root: &mut ViewNode, width: usize, height: usize, title: &str, status_bar: bool) {
    let (status_h, title_h) = system_insets(title, status_bar);
    let top = status_h + title_h;
    layout(root, 0, top, width as i32, height as i32 - top);
}

/// Dibuja un árbol ya colocado. `canvases` lleva lo que pintó cada vista
/// propia; `pixels` es un búfer que se reaprovecha.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_system(
    root: &ViewNode,
    width: usize,
    height: usize,
    title: &str,
    toast: Option<&str>,
    status_bar: bool,
    notifications: &[NotificationItem],
    shade_fraction: f32,
    state: &StatusBarState,
    recents: Option<&[RecentItem]>,
    canvases: &mut std::collections::HashMap<u32, GuiImage>,
    mut pixels: Vec<u32>,
) -> Framebuffer {
    // HOME starts from the owned copy of the cached Froyo wallpaper
    // (framework-res Android 2.2, see assets/wallpaper/NOTICE).
    // Filling another framebuffer and copying the pixels again would
    // touch the entire screen twice before drawing the first view.
    let mut t = std::time::Instant::now();
    if crate::record::recording() {
        // Nada que rellenar: se anota más abajo.
        pixels.clear();
    } else if !(title.is_empty() && status_bar && wallpaper_frame(width, height, &mut pixels)) {
        pixels.clear();
        pixels.resize(width * height, COLOR_WINDOW_BG);
    }
    let mut fb = if crate::record::recording() {
        wallpaper_screen(width, height, title.is_empty() && status_bar, COLOR_WINDOW_BG)
    } else {
        Framebuffer { width, height, pixels, rec: None }
    };
    let (status_h, title_h) = system_insets(title, status_bar);
    let top = status_h + title_h;
    if title_h > 0 {
        fb.fill_rect(0, status_h, width as i32, title_h, 0xff2a_2a2a);
        fb.fill_rect(0, top - 1, width as i32, 1, 0xff55_5555);
        draw_text(
            &mut fb,
            (0, status_h, width as i32, title_h),
            dp(8.0),
            status_h + dp(4.0),
            title,
            sp(16.0),
            true,
            COLOR_TEXT,
        );
    }
    crate::shade_glass::mark("árbol fondo", &mut t);
    draw_tree(&mut fb, root, (top, height as i32 - top), canvases, crate::pool::cores());
    crate::shade_glass::mark("árbol vistas", &mut t);
    if let Some(text) = toast { draw_toast(&mut fb, text); }
    if status_bar {
        // La cortina sigue al dedo: se revela hasta donde llega el
        // arrastre (fracción de la pantalla), no de golpe. Abierta del
        // todo llega hasta abajo.
        let shade_h = height as i32;
        let reveal = (shade_fraction.clamp(0.0, 1.0) * shade_h as f32).round() as i32;
        // Con la cortina bajando, la barra no se pinta opaca antes
        // del cristal: sería el fondo que el cristal muestrea y
        // luego una franja plana con corte sobre el panel. La
        // barra se dibuja en modo liquid dentro del contenido de
        // la cortina, una sola pieza. Cerrada, aspecto normal.
        if reveal == 0 || fb.recorded() {
            draw_status_bar(&mut fb, width as i32, notifications, state);
        } else if !title.is_empty() {
            // En una app, detrás del cristal va el color de su barra: sin
            // él asomaba el negro de la ventana. El inicio ya tiene fondo.
            let (bg, _) = systemui17::content_tone(&mut fb, status_h);
            fb.fill_rect(0, 0, width as i32, status_h, bg);
        }
        if reveal > 0 && fb.recorded() {
            // Grabación de órdenes: sin píxeles que componer, panel
            // opaco como antes (el cristal no se finge).
            if reveal >= shade_h {
                draw_shade_17(&mut fb, width as i32, shade_h, notifications, state);
            } else {
                fb.begin_layer();
                draw_shade_17(&mut fb, width as i32, shade_h, notifications, state);
                fb.end_layer([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], (0, 0, width as i32, reveal), (0, 0, width as i32, reveal), 1.0);
                let alpha = (0xb3 as f32 * shade_fraction.clamp(0.0, 1.0)) as u32;
                fb.fill_rect(0, reveal, width as i32, shade_h - reveal, alpha << 24);
                let hw = dp(32.0);
                systemui17::fill_round(&mut fb, ((width as i32 - hw) / 2, reveal - dp(10.0), hw, dp(4.0)), dp(2.0), 0xff8e_9099);
                draw_status_bar(&mut fb, width as i32, notifications, state);
            }
        } else if reveal > 0 {
            // Cortina Liquid Glass con desenfoque y borde inferior
            // redondeado (orden de Raúl 2026-12-28): el cristal se
            // compone sobre el contenido de la app y el contenido de
            // la cortina va encima, legible y tocable. El gesto no
            // cambia: el panel revelado sigue al dedo (reveal).
            let below: Vec<u32> = if reveal < shade_h {
                fb.pixels[reveal as usize * width..shade_h as usize * width].to_vec()
            } else {
                Vec::new()
            };
            // Esquinas del borde redondeado: se guarda la app
            // original para restaurar el triángulo de fuera con
            // el contenido real de debajo, sin esquinas blancas
            // (orden de Raúl 2026-12-28).
            let corners = if reveal < shade_h {
                crate::liquid::save_shade_corners(&fb.pixels, width, reveal, shade_h, density())
            } else {
                None
            };
            // Bajada del todo, tras el cristal solo se ve el fondo
            // de pantalla, no la app de detrás (orden de Raúl
            // 2026-12-28). En el último tramo del arrastre el
            // backdrop se mezcla hacia el fondo del sistema (el
            // mismo `default_wallpaper.png` que usa el inicio; no
            // hay otro fondo accesible en el sistema) y al subir
            // lo de detrás reaparece progresivo. Si el fondo no
            // se puede leer, se deja lo de detrás tal cual, sin
            // fingir otro fondo.
            let mix = crate::liquid::shade_wallpaper_mix(reveal, shade_h);
            if mix > 0.0 && std::env::var("ASTEROID_LIQUID_GLASS").ok().as_deref() != Some("off") {
                let mut wp = Vec::new();
                if wallpaper_frame(width, height, &mut wp) && wp.len() == width * height {
                    let rows = reveal as usize * width;
                    crate::liquid::blend_to_wallpaper(&mut fb.pixels[..rows], &wp[..rows], mix);
                }
            }
            if !crate::liquid::composite_shade(&mut fb, reveal, shade_h) {
                // Cristal apagado por diagnóstico: panel opaco.
                fb.fill_rect(0, 0, width as i32, reveal, 0xff0f_1013);
            }
            draw_shade_17_content(&mut fb, width as i32, shade_h, notifications, state, reveal);
            if reveal < shade_h {
                // El contenido no se sale del panel revelado.
                fb.pixels[reveal as usize * width..shade_h as usize * width]
                    .copy_from_slice(&below);
                // Debajo del borde se sigue viendo el contenido
                // real, nítido y sin velo oscuro ni opaco (orden
                // de Raúl 2026-12-28). Las esquinas restauran ese
                // mismo contenido sin oscurecer: dejan de ser
                // triángulos blancos contra un fondo velado.
                if let Some(corners) = &corners {
                    crate::liquid::restore_shade_corners(&mut fb.pixels, width, corners, 0);
                }
                let hw = dp(32.0);
                systemui17::fill_round(&mut fb, ((width as i32 - hw) / 2, reveal - dp(10.0), hw, dp(4.0)), dp(2.0), 0xff8e_9099);
                // Si el cristal aún no tapa toda la barra, la
                // restauración de abajo se llevó su parte inferior:
                // se redibuja en modo liquid (fondo normal solo en
                // lo no tapado). Si ya la tapa entera, los glifos
                // del contenido quedan tal cual, sin repintar.
                if reveal < status_h {
                    draw_status_bar_17_glass(&mut fb, width as i32, notifications, state, reveal);
                }
            }
        }
    }
    if let Some(items) = recents {
        draw_recents(&mut fb, items);
    }
    apply_brightness(&mut fb);
    fb
}

/// La cortina a `fraction` de su recorrido sobre lo preparado en `glass`:
/// ni la app ni su desenfoque se vuelven a hacer.
pub(crate) fn draw_shade_glass(glass: &mut crate::shade_glass::ShadeGlass, mut pixels: Vec<u32>, width: usize, height: usize,
    notifications: &[NotificationItem], state: &StatusBarState, fraction: f32) -> Framebuffer {
    pixels.resize(width * height, 0);
    let tall = height as i32;
    let reveal = (fraction.clamp(0.0, 1.0) * tall as f32).round() as i32;
    let radius = crate::liquid::shade_radius(reveal, tall, density());
    glass.panel(&mut pixels, reveal, radius, crate::liquid::shade_wallpaper_mix(reveal, tall));
    let mut fb = Framebuffer { width, height, pixels, rec: None };
    draw_shade_17_content(&mut fb, width as i32, tall, notifications, state, reveal);
    glass.close_bottom(&mut fb.pixels, reveal, radius);
    fb
}

/// El aviso de abajo como en Android 17: una píldora con los colores del tema.
fn draw_toast(fb: &mut Framebuffer, text: &str) {
    let (width, size) = (fb.width as i32, sp(14.0));
    let (back, edge, ink) = if crate::material::dark() { (0xff2b_2f34, 0xff43_484e, 0xffe3_e6ea) } else { (0xfff7_f9fd, 0xffcf_d5de, 0xff1a_1c1e) };
    let lines = wrap_text(text, width - dp(80.0), size, false);
    let wide = lines.iter().map(|l| measure_text(l, size, false)).max().unwrap_or(0);
    let (w, h) = (wide + dp(48.0), lines.len() as i32 * line_height(size) + dp(28.0));
    let (x, y) = ((width - w) / 2, fb.height as i32 - h - dp(48.0));
    let line = dp(1.0).max(1);
    // Con varias líneas, las esquinas se quedan en 24 dp.
    let round = dp(24.0).min(h / 2);
    systemui17::fill_round(fb, (x - line, y - line, w + 2 * line, h + 2 * line), round + line, edge);
    systemui17::fill_round(fb, (x, y, w, h), round, back);
    let mut ty = y + dp(14.0);
    for l in &lines {
        draw_text(fb, (x, y, w, h), x + (w - measure_text(l, size, false)) / 2, ty, l, size, false, ink);
        ty += line_height(size);
    }
}

pub fn render_ex(
    root: &mut ViewNode,
    width: usize,
    height: usize,
    title: &str,
    toast: Option<&str>,
    status_bar: bool,
) -> Framebuffer {
    render_system(root, width, height, title, toast, status_bar, &[], false)
}

/// Full hit result: the view hit, its OnClickListener, and when the
/// hit is inside an adapter row, the list handle + item position +
/// OnItemClickListener for AdapterView dispatch.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub view: u32,
    pub on_click_listener: u32,
    pub on_touch_listener: u32,
    pub list: u32,
    pub item_position: i32,
    pub on_item_click_listener: u32,
    pub group_position: i32,
    pub child_position: i32,
    /// Ancestor handles root..=hit node, for touch dispatch.
    pub path: Vec<u32>,
}

pub fn hit_test_full(node: &ViewNode, x: i32, y: i32) -> Option<Hit> {
    fn walk(node: &ViewNode, x: i32, y: i32, list: u32, item: i32, item_listener: u32, row_view: u32, row_listener: u32, grp: i32, ch: i32, path: &mut Vec<u32>, off: (i32, i32)) -> Option<Hit> {
        if node.visibility != 0 {
            return None;
        }
        let (x, y) = finger(node, x, y, off);
        let (bx, by, bw, bh) = (node.bounds.0 + off.0, node.bounds.1 + off.1, node.bounds.2, node.bounds.3);
        if x < bx || y < by || x >= bx + bw || y >= by + bh {
            return None;
        }
        // Row root's own OnClickListener (ES drawer child rows
        // set it in getChildView) must survive hitting a child
        // TextView inside the row.
        let (list, item, item_listener, row_view, row_listener, grp, ch) = if node.item_position >= 0 {
            // Child rows only: group rows go through
            // ExpandableListView group-click expand/collapse,
            // not the row root listener.
            (list, node.item_position, item_listener, node.handle, if node.child_position >= 0 { node.on_click_listener } else { 0 }, node.group_position, node.child_position)
        } else if node.adapter_view || matches!(node.simple_name(), "ListView" | "GridView" | "ExpandableListView") {
            (node.handle, item, node.on_item_click_listener, row_view, row_listener, grp, ch)
        } else {
            (list, item, item_listener, row_view, row_listener, grp, ch)
        };
        path.push(node.handle);
        for child in node.children.iter().rev() {
            // Closed DrawerLayout drawers are off-canvas (draw
            // skips them the same way): their rows must not
            // intercept clicks meant for the content (ES
            // NaviListView rows covered the home screen).
            if node.simple_name().contains("DrawerLayout") {
                let g = child.layout_gravity;
                // Only closed (off-canvas) drawers are skipped;
                // an open drawer is on top and must receive
                // clicks (ES Local row).
                let child_bx = child.bounds.0 + off.0 - node.scroll_x;
                let on_canvas = child_bx + child.bounds.2 > bx && child_bx < bx + bw;
                if !on_canvas
                    && (g == 3 || g == 5 || g == 0x800003u32 as i32 || g == 0x800005u32 as i32)
                {
                    continue;
                }
            }
            if let Some(hit) = walk(child, x, y, list, item, item_listener, row_view, row_listener, grp, ch, path, (off.0 - node.scroll_x, off.1 - node.scroll_y)) {
                return Some(hit);
            }
        }
        path.pop();
        let clickable_class = matches!(
            node.simple_name(),
            "Button" | "ImageButton" | "CheckBox" | "RadioButton" | "ToggleButton"
                | "EditText" | "AutoCompleteTextView"
        );
        if node.handle != 0
            && (node.on_click_listener != 0 || node.on_touch_listener != 0 || node.clickable || clickable_class || item >= 0)
        {
            let mut full_path = path.clone();
            full_path.push(node.handle);
            return Some(Hit {
                // AdapterView dispatch wants the row view, not the
                // deepest child inside it (unless that child has its
                // own click listener).
                view: if item >= 0 && node.on_click_listener == 0 && row_view != 0 {
                    row_view
                } else {
                    node.handle
                },
                on_click_listener: if node.on_click_listener != 0 {
                    node.on_click_listener
                } else {
                    row_listener
                },
                on_touch_listener: node.on_touch_listener,
                list,
                item_position: item,
                on_item_click_listener: item_listener,
                group_position: grp,
                child_position: ch,
                path: full_path,
            });
        }
        None
    }
    walk(node, x, y, 0, -1, 0, 0, 0, -1, -1, &mut Vec::new(), (0, 0))
}

/// Deepest visible node at (x, y) that can receive a click (has a
/// listener, is clickable, or is a button/edit/list row class).
/// Returns (node handle, listener handle).
pub fn hit_test(node: &ViewNode, x: i32, y: i32) -> Option<(u32, u32)> {
    hit_test_off(node, x, y, (0, 0))
}

fn hit_test_off(node: &ViewNode, x: i32, y: i32, off: (i32, i32)) -> Option<(u32, u32)> {
    if node.visibility != 0 {
        return None;
    }
    let (x, y) = finger(node, x, y, off);
    let (bx, by, bw, bh) = (node.bounds.0 + off.0, node.bounds.1 + off.1, node.bounds.2, node.bounds.3);
    if x < bx || y < by || x >= bx + bw || y >= by + bh {
        return None;
    }
    for child in node.children.iter().rev() {
        if let Some(hit) = hit_test_off(child, x, y, (off.0 - node.scroll_x, off.1 - node.scroll_y)) {
            return Some(hit);
        }
    }
    let clickable_class = matches!(
        node.simple_name(),
        "Button" | "ImageButton" | "CheckBox" | "RadioButton" | "ToggleButton"
    );
    if node.handle != 0 && (node.on_click_listener != 0 || node.clickable || clickable_class) {
        return Some((node.handle, node.on_click_listener));
    }
    None
}

/// Handle of the descendant of `root_handle`'s subtree with view id
/// `id` (View.findViewById semantics), if present.
pub fn find_id_below(root: &ViewNode, root_handle: u32, id: i32) -> Option<u32> {
    fn search(node: &ViewNode, id: i32) -> Option<u32> {
        if node.id == id && id != -1 {
            return Some(node.handle);
        }
        node.children.iter().find_map(|c| search(c, id))
    }
    fn find(node: &ViewNode, handle: u32) -> Option<&ViewNode> {
        if node.handle == handle && handle != 0 {
            return Some(node);
        }
        node.children.iter().find_map(|c| find(c, handle))
    }
    let subtree = find(root, root_handle)?;
    search(subtree, id)
}

/// android.R.string values (package 0x01, type 0x04) for the basic
/// framework strings Android 2 apps reference from layouts/code.
/// English defaults from AOSP; unknown ids return None and stay
/// unresolved warnings, never invented text.
pub fn framework_string(res_id: u32) -> Option<&'static str> {
    Some(match res_id {
        0x0104_0000 => "Cancel",
        0x0104_0001 => "Copy",
        0x0104_0002 => "Copy URL",
        0x0104_0003 => "Cut",
        0x0104_0004 => "Delete",
        0x0104_0005 => "Attention",
        0x0104_0006 => "No number",
        0x0104_0007 => "The URL is not valid.",
        0x0104_0008 => "The protocol is not supported.",
        0x0104_0009 => "No",
        0x0104_000a => "OK",
        0x0104_000b => "Paste",
        0x0104_000c => "Search",
        0x0104_000d => "Select all",
        0x0104_000e => "Select text",
        0x0104_000f => "(Unknown)",
        0x0104_0010 => "<Untitled>",
        0x0104_0024 => "Yes",
        _ => return None,
    })
}

/// android.R.layout ids we can synthesize (simple list rows).
pub const FRAMEWORK_LAYOUT_SIMPLE_LIST_ITEM_1: u32 = 0x0109_0003;
pub const FRAMEWORK_LAYOUT_SIMPLE_LIST_ITEM_2: u32 = 0x0109_0004;
pub const FRAMEWORK_LAYOUT_SIMPLE_SPINNER_ITEM: u32 = 0x0109_0008;
/// android.R.id.text1 / text2 inside those layouts.
pub const FRAMEWORK_ID_TEXT1: i32 = 0x0102_0014;
pub const FRAMEWORK_ID_TEXT2: i32 = 0x0102_0015;

/// Android 2 system search dialog bar: dark strip under the
/// status bar with a white query field and a Buscar button.
pub fn search_bar_rect(width: i32) -> (i32, i32, i32, i32) {
    (0, status_bar_h(), width, dp(56.0))
}

pub fn search_go_hit(x: i32, y: i32, width: i32) -> bool {
    let (_, top, _, h) = search_bar_rect(width);
    x >= width - dp(76.0) && y >= top && y < top + h
}

pub fn draw_search_bar(fb: &mut Framebuffer, query: &str) {
    let width = fb.width as i32;
    let (_, top, _, h) = search_bar_rect(width);
    fb.fill_rect(0, top, width, h, 0xff2b_2b2b);
    fb.fill_rect(0, top + h - dp(2.0).max(1), width, dp(2.0).max(1), 0xffff_8800);
    let fx = dp(10.0);
    let fw = width - dp(96.0);
    let fy = top + dp(10.0);
    let fh = h - dp(20.0);
    fb.fill_rect(fx, fy, fw, fh, 0xffff_ffff);
    border(fb, fx, fy, fw, fh, 0xff77_7777);
    let shown = if query.is_empty() { "Buscar" } else { query };
    let color = if query.is_empty() { 0xff88_8888 } else { 0xff00_0000 };
    let t = truncate_text(shown, fw - dp(16.0), sp(16.0), false);
    draw_text(fb, (fx, fy, fw, fh), fx + dp(8.0), fy + dp(7.0), &t, sp(16.0), false, color);
    let bx = width - dp(76.0);
    fb.fill_rect(bx, fy, dp(66.0), fh, 0xff44_4444);
    border(fb, bx, fy, dp(66.0), fh, 0xff66_6666);
    let label = "Buscar";
    let tw = measure_text(label, sp(14.0), true);
    draw_text(fb, (bx, fy, dp(66.0), fh), bx + (dp(66.0) - tw) / 2, fy + dp(8.0), label, sp(14.0), true, 0xffff_ffff);
}

/// Draw dialog / menu / keyboard overlays over a rendered frame.
/// Classic Android 2 look, own drawing: dark dialog with orange
/// title rule, bottom menu panel, dark QWERTY keyboard.
pub fn draw_overlays(
    fb: &mut Framebuffer,
    dialog: Option<&DialogItem>,
    menu: Option<&MenuPanel>,
    keyboard: bool,
) {
    draw_overlays_inset(fb, dialog, menu, keyboard, 0)
}

/// Overlays with a reserved bottom inset (navigation bar height):
/// menu/keyboard sit above the bar and the dialog centres in the
/// area above it, so the bar never covers them and stays visible.
pub fn draw_overlays_inset(
    fb: &mut Framebuffer,
    dialog: Option<&DialogItem>,
    menu: Option<&MenuPanel>,
    keyboard: bool,
    bottom_inset: i32,
) {
    let width = fb.width as i32;
    let height = fb.height as i32 - bottom_inset.max(0);
    if keyboard {
        let top = height - keyboard_h();
        // Hasta el borde: debajo de las teclas va la línea de gestos.
        fb.fill_rect(0, top, width, fb.height as i32 - top, 0xff1c_1c1c);
        for (key, label, (x, y, kw, kh)) in keys(width, height) {
            let plain = matches!(key, KeyHit::Char(_) | KeyHit::Space);
            fb.fill_rect(x + dp(2.0), y + dp(3.0), kw - dp(4.0), kh - dp(6.0), if plain { 0xff3a_3a3a } else { 0xff55_5555 });
            border(fb, x + dp(2.0), y + dp(3.0), kw - dp(4.0), kh - dp(6.0), 0xff11_1111);
            let size = sp(if plain { 16.0 } else { 13.0 });
            let tw = measure_text(&label, size, !plain);
            draw_text(fb, (x, y, kw, kh), x + (kw - tw) / 2, y + dp(if plain { 7.0 } else { 9.0 }), &label, size, !plain, 0xffff_ffff);
        }
    }
    if let Some(m) = menu {
        let mh = menu_height(m);
        let top = height - mh;
        fb.fill_rect(0, 0, width, top, 0x6600_0000);
        fb.fill_rect(0, top, width, mh, 0xff2b_2b2b);
        fb.fill_rect(0, top, width, dp(2.0).max(1), 0xffff_8800);
        let mut cy = top;
        if !m.title.is_empty() {
            let t = truncate_text(&m.title, width - dp(20.0), sp(15.0), true);
            draw_text(fb, (0, cy, width, 30), 10, cy + 6, &t, 15.0, true, 0xffff_ffff);
            cy += 30;
        }
        let cols = if m.items.len() > 3 { 3 } else { m.items.len().max(1) as i32 };
        let cw = width / cols;
        for (i, item) in m.items.iter().enumerate() {
            let x = (i as i32 % cols) * cw;
            let y = cy + (i as i32 / cols) * menu_row_h();
            fb.fill_rect(x + dp(3.0), y + dp(3.0), cw - dp(6.0), menu_row_h() - dp(6.0), 0xff44_4444);
            border(fb, x + dp(3.0), y + dp(3.0), cw - dp(6.0), menu_row_h() - dp(6.0), 0xff66_6666);
            let lines = wrap_text(item, cw - dp(12.0), sp(13.0), false);
            let mut ty = y + ((menu_row_h() - lines.len() as i32 * line_height(sp(13.0))) / 2).max(dp(2.0));
            for line in &lines {
                let tw = measure_text(line, sp(13.0), false);
                draw_text(fb, (x, y, cw, menu_row_h()), x + (cw - tw) / 2, ty, line, sp(13.0), false, 0xffff_ffff);
                ty += line_height(sp(13.0));
            }
        }
    }
    if let Some(d) = dialog {
        fb.fill_rect(0, 0, width, height, 0x9900_0000);
        let (dx, dy, dw, dh) = dialog_rect(width, height, d);
        fb.fill_rect(dx, dy, dw, dh, 0xff2e_2e2e);
        border(fb, dx, dy, dw, dh, 0xff77_7777);
        let mut cy = dy + dp(8.0);
        if !d.title.is_empty() {
            let t = truncate_text(&d.title, dw - dp(24.0), sp(17.0), true);
            draw_text(fb, (dx, cy, dw, 28), dx + 14, cy + 2, &t, 17.0, true, 0xffff_ffff);
            cy += 30;
            fb.fill_rect(dx + 10, cy, dw - 20, 2, 0xffff_8800);
            cy += 10;
        } else {
            cy += dp(8.0);
        }
        if !d.message.is_empty() {
            for line in wrap_text(&d.message, dw - dp(32.0), sp(15.0), false) {
                draw_text(fb, (dx, cy, dw, 22), dx + 16, cy, &line, 15.0, false, 0xffdd_dddd);
                cy += line_height(sp(15.0));
            }
            cy += dp(10.0);
        }
        for item in d.items.iter().take(8) {
            fb.fill_rect(dx + dp(6.0), cy + dp(2.0), dw - dp(12.0), dp(40.0), 0xff3d_3d3d);
            border(fb, dx + dp(6.0), cy + dp(2.0), dw - dp(12.0), dp(40.0), 0xff55_5555);
            let t = truncate_text(item, dw - dp(36.0), sp(15.0), false);
            draw_text(fb, (dx, cy, dw, 44), dx + 18, cy + 12, &t, 15.0, false, 0xffff_ffff);
            cy += 44;
        }
        if d.indeterminate || d.progress >= 0 {
            let bx = dx + dp(16.0);
            let bw = dw - dp(32.0);
            fb.fill_rect(bx, cy + dp(8.0), bw, dp(12.0), 0xff55_5555);
            if d.indeterminate {
                fb.fill_rect(bx + bw / 3, cy + dp(8.0), bw / 3, dp(12.0), 0xffff_8800);
            } else if d.progress_max > 0 {
                let fill = bw * d.progress.clamp(0, d.progress_max) / d.progress_max;
                fb.fill_rect(bx, cy + dp(8.0), fill, dp(12.0), 0xffff_8800);
            }
            cy += dp(34.0);
        }
        let _ = cy;
        if !d.buttons.is_empty() {
            let by = dy + dh - dp(52.0);
            fb.fill_rect(dx, by, dw, 1, 0xff55_5555);
            let bw = dw / d.buttons.len() as i32;
            for (i, b) in d.buttons.iter().enumerate() {
                let x = dx + i as i32 * bw;
                fb.fill_rect(x + dp(4.0), by + dp(6.0), bw - dp(8.0), dp(40.0), 0xff44_4444);
                border(fb, x + dp(4.0), by + dp(6.0), bw - dp(8.0), dp(40.0), 0xff77_7777);
                let t = truncate_text(&b.label, bw - dp(16.0), sp(15.0), true);
                let tw = measure_text(&t, sp(15.0), true);
                draw_text(fb, (x, by, bw, 52), x + (bw - tw) / 2, by + 16, &t, 15.0, true, 0xffff_ffff);
            }
        }
    }
}

impl GuiImage {
    /// Recorte a un rectángulo redondeado con borde suavizado.
    pub(crate) fn clip_round(&mut self, r: (f32, f32, f32, f32), rad: f32) {
        let wide = self.width.max(1);
        for (i, p) in self.pixels.iter_mut().enumerate() {
            let d = crate::material::sd_round((i % wide) as f32 + 0.5, (i / wide) as f32 + 0.5, r, rad);
            if d > -0.5 { *p = (((*p >> 24) as f32 * (0.5 - d).clamp(0.0, 1.0)) as u32) << 24 | (*p & 0x00ff_ffff); }
        }
    }
}

impl PathData {
    /// Radio de la primera esquina curva; 0 si es recto.
    pub(crate) fn corner_radius(&self) -> f32 {
        let mut last = (0.0f32, 0.0f32);
        for c in &self.cmds {
            match *c {
                PathCmd::Move(x, y) | PathCmd::Line(x, y) => last = (x, y),
                PathCmd::Quad(_, _, x, y) | PathCmd::Cubic(_, _, _, _, x, y) => return (x - last.0).abs().max((y - last.1).abs()),
                PathCmd::Arc { rect, sweep, .. } if sweep != 0.0 => return (rect.2 - rect.0).min(rect.3 - rect.1) / 2.0,
                _ => {}
            }
        }
        0.0
    }
}

#[cfg(test)]
mod composite_tests {
    use super::*;

    #[test]
    fn shortcuts_match_the_formula() {
        let whole = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        for i in 0..=100_000 {
            let v = i as f32 / 100_000.0;
            assert_eq!(argb_from(v, 0.0, 0.0, 0.0) >> 24, whole(v), "{v}");
        }
        for (src, dst) in [(0xff12_3456, 0x80ff_0011), (0xff00_ff7f, 0), (0x0012_3456, 0xff65_4321), (0x0012_3456, 0x4001_02fe)] {
            // SrcOver escrito a mano con la fórmula general.
            let ([sa, sr, sg, sb], [da, dr, dg, db]) = (argb_parts(src), argb_parts(dst));
            let ao = sa + da * (1.0 - sa);
            let c = |s: f32, d: f32| (s * sa + d * da * (1.0 - sa)) / ao;
            assert_eq!(porter_duff_composite(src, dst, PorterDuffMode::SrcOver), argb_from(ao, c(sr, dr), c(sg, dg), c(sb, db)));
        }
    }
}

#[cfg(test)]
mod blend_tests {
    use super::*;

    /// La fórmula original, píxel a píxel.
    fn reference(src: u32, dst: u32) -> u32 {
        let (a, dst_a) = (src >> 24, dst >> 24);
        if a == 0 { return dst; }
        if a == 0xff { return src; }
        let out_a = a + dst_a * (255 - a) / 255;
        let mix = |s: u32, d: u32| (s * a * 255 + d * dst_a * (255 - a)) / (out_a * 255);
        (out_a << 24) | (mix(src >> 16 & 0xff, dst >> 16 & 0xff) << 16)
            | (mix(src >> 8 & 0xff, dst >> 8 & 0xff) << 8) | mix(src & 0xff, dst & 0xff)
    }

    #[test]
    fn opaque_blend_is_exact_for_every_value() {
        for a in 0..256u32 {
            for s in 0..256u32 {
                for d in 0..256u32 {
                    let (src, dst) = (a << 24 | s << 16 | (255 - s) << 8 | s, 0xff00_0000 | d << 16 | d << 8 | (255 - d));
                    assert_eq!(blend_on_opaque(src, dst), reference(src, dst), "{src:08x} {dst:08x}");
                }
            }
        }
    }

    #[test]
    fn slide_shows_both_frames() {
        let prev = Framebuffer::new(4, 2, 0xff64_6464);
        let new = || Framebuffer { width: 4, height: 2, pixels: (1..=8).map(|v| 0xff00_0000 | v).collect(), rec: None };
        let mut fb = new();
        slide_over(&mut fb, &prev, 1, 0.0);
        assert_eq!(fb.pixels[..4], [0xff64_6464, 0xff00_0001, 0xff00_0002, 0xff00_0003]);
        let mut fb = new();
        slide_over(&mut fb, &prev, -3, 1.0);
        assert_eq!(fb.pixels[0], 0xff00_0004);
        assert!(fb.pixels[1] < 0xff64_6464 && fb.pixels[1] > 0xff30_3030);
        let mut fb = new();
        fade_from(&mut fb, &prev, 0.0);
        assert_eq!(fb.pixels, prev.pixels);
        let mut fb = new();
        fade_from(&mut fb, &prev, 1.0);
        assert_eq!(fb.pixels, new().pixels);
    }

    #[test]
    fn rows_match_single_pixels() {
        let mut seed = 7u32;
        let mut next = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed };
        for kind in 0..6u32 {
            let src: Vec<u32> = (0..101).map(|_| match kind { 0 => next() | 0xff00_0000, 1 => next() & 0xff_ffff, _ => next() }).collect();
            let dst: Vec<u32> = (0..101).map(|_| if kind % 2 == 0 { next() | 0xff00_0000 } else { next() }).collect();
            let mut row = dst.clone();
            blend_row(&mut row, &src);
            assert_eq!(row, src.iter().zip(&dst).map(|(&s, &d)| reference(s, d)).collect::<Vec<_>>());
            let mut row = dst.clone();
            blend_row_color(&mut row, src[0]);
            assert_eq!(row, dst.iter().map(|&d| reference(src[0], d)).collect::<Vec<_>>());
        }
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn move_sets_the_current_point() {
        let mut p = PathData::new();
        assert_eq!(p.current(), (0.0, 0.0));
        p.line_to(5.0, 6.0);
        p.move_to(-18.0, 10.0);
        assert_eq!(p.current(), (-18.0, 10.0));
        p.cubic_to(1.0, 1.0, 2.0, 2.0, 3.0, 4.0);
        assert_eq!(p.current(), (3.0, 4.0));
    }
}

#[cfg(test)]
mod relative_tests {
    use super::*;

    /// El título apunta a un botón que no está en su grupo: la regla se pasa
    /// por alto y lo que va debajo del título sigue yendo debajo.
    #[test]
    fn missing_anchor_does_not_unplace_the_view() {
        let text = |id: i32, rules: &[(&str, i32)]| {
            let mut v = ViewNode::new("View");
            v.id = id;
            (v.layout_width, v.layout_height) = (100, 40);
            v.relative_rules = rules.iter().map(|(r, a)| (r.to_string(), *a)).collect();
            v
        };
        let mut root = ViewNode::new("RelativeLayout");
        root.children = vec![text(1, &[("layout_toLeftOf", 99)]), text(2, &[("layout_below", 1)])];
        layout(&mut root, 0, 0, 300, 300);
        assert_eq!(root.children[0].bounds, (0, 0, 100, 40));
        assert_eq!(root.children[1].bounds, (0, 40, 100, 40));
    }
}

#[cfg(test)]
mod fast_raster_tests {
    use super::*;

    /// Números repetibles, sin dependencias.
    struct Dice(u64);
    impl Dice {
        fn next(&mut self) -> u32 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (self.0 >> 33) as u32 }
        fn below(&mut self, n: u32) -> u32 { self.next() % n }
        /// Coordenada; la mitad de las veces cae justo en un borde.
        fn at(&mut self, max: i32) -> f32 {
            let v = (self.below(max as u32 * 8 + 64) as i32 - 32) as f32 / 8.0;
            if self.below(2) == 0 { v.floor() } else { v + self.below(1000) as f32 / 9000.0 }
        }
        fn colour(&mut self) -> u32 {
            let c = self.next() & 0x00ff_ffff;
            c | [0xff00_0000, 0xff00_0000, 0x8000_0000, self.below(256) << 24][self.below(4) as usize]
        }
        fn image(&mut self, w: usize, h: usize) -> GuiImage {
            let clear = self.below(3) == 0;
            let base = self.colour();
            let pixels = (0..w * h).map(|_| if self.below(3) == 0 { base } else if clear { self.colour() } else { self.colour() | 0xff00_0000 }).collect();
            GuiImage { width: w, height: h, pixels, nine_patch: false, shape: None }
        }
        fn fill(&mut self) -> FillType {
            [FillType::Winding, FillType::Winding, FillType::EvenOdd, FillType::InverseWinding, FillType::InverseEvenOdd][self.below(5) as usize]
        }
        fn poly(&mut self) -> Vec<Pt> {
            if self.below(3) == 0 {
                let (l, t, r, b) = (self.at(40), self.at(40), self.at(40), self.at(40));
                return vec![(l, t), (r, t), (r, b), (l, b)];
            }
            (0..3 + self.below(6)).map(|_| (self.at(40), self.at(40))).collect()
        }
        fn clip(&mut self) -> ClipRegion {
            let ops = [RegionOp::Intersect, RegionOp::Intersect, RegionOp::Intersect, RegionOp::Difference, RegionOp::Union, RegionOp::Xor, RegionOp::ReverseDifference, RegionOp::Replace];
            ClipRegion { smooth: self.below(2) == 0, parts: (0..self.below(4)).map(|_| {
                let subs = (0..1 + self.below(2)).map(|_| (self.poly(), true)).collect();
                (subs, self.fill(), ops[self.below(8) as usize])
            }).collect() }
        }
        fn paint(&mut self) -> PaintData {
            let xfermode = (self.below(4) == 0).then(|| [PorterDuffMode::Src, PorterDuffMode::DstOut, PorterDuffMode::Multiply][self.below(3) as usize]);
            PaintData { color: self.colour(), anti_alias: self.below(3) != 0, filter_bitmap: self.below(2) == 0, xfermode, ..Default::default() }
        }
    }

    fn same(a: &GuiImage, b: &GuiImage, slack: u32, what: &str) {
        for (i, (p, q)) in a.pixels.iter().zip(&b.pixels).enumerate() {
            let far = (0..4).any(|c| (p >> (c * 8) & 255).abs_diff(q >> (c * 8) & 255) > slack);
            assert!(!far, "{what}: píxel {},{}: {p:08x} y era {q:08x}", i % a.width, i / a.width);
        }
    }

    #[test]
    fn fills_match_sample_by_sample() {
        let mut d = Dice(7);
        for round in 0..6000 {
            let mut fast = d.image(40, 40);
            let mut slow = fast.clone();
            let polys: Vec<_> = (0..1 + d.below(3)).map(|_| d.poly()).collect();
            let (clip, fill, mut paint) = (d.clip(), d.fill(), d.paint());
            if d.below(12) == 0 { paint.mask_filter = Some(MaskFilterKind { radius: 2.5, style: BlurStyle::from_ordinal(d.below(4) as i32) }); }
            raster_fill(&mut fast, &clip, &polys, fill, &paint, None);
            slow_raster::raster_fill(&mut slow, &clip, &polys, fill, &paint, None);
            same(&fast, &slow, 0, &format!("relleno {round}"));
        }
    }

    /// Una foto grande se reparte entre núcleos: tiene que salir igual que
    /// píxel a píxel, girada, encogida y movida.
    #[test]
    fn big_bitmaps_match_in_bands() {
        let mut d = Dice(23);
        let src = d.image(311, 207);
        for (round, m) in [Matrix2D::rotate_deg(90.0), Matrix2D::rotate_deg(33.0), Matrix2D::scale(1.3, 1.7), Matrix2D::rotate_deg(-90.0).multiply(Matrix2D::scale(0.7, 0.7))].into_iter().enumerate() {
            for (anti_alias, filter_bitmap) in [(false, true), (true, false), (true, true)] {
                let mut fast = d.image(400, 420);
                let mut slow = fast.clone();
                let mut canvas = Canvas2D::new();
                canvas.matrix = Matrix2D::translate(200.0, 170.0).multiply(m).multiply(Matrix2D::translate(-150.0, -100.0));
                let paint = PaintData { color: 0xffff_ffff, anti_alias, filter_bitmap, ..Default::default() };
                canvas.raster_bitmap(&mut fast, &src, canvas.matrix, &paint);
                canvas.raster_bitmap_slow(&mut slow, &src, canvas.matrix, &paint);
                same(&fast, &slow, 1, &format!("giro {round}"));
            }
        }
    }

    /// El dedo cae en la vista donde se la ve, no donde se colocó.
    #[test]
    fn finger_follows_what_is_seen() {
        let still = Turn { alpha: 1.0, dx: 0.0, dy: 0.0, sx: 1.0, sy: 1.0, degrees: 0.0, px: 0.0, py: 0.0 };
        let node = |handle: u32, bounds, turn| { let mut n = ViewNode::new("Landroid/view/View;"); (n.handle, n.bounds, n.turn) = (handle, bounds, turn); n };
        let mut root = node(1, (0, 0, 400, 400), None);
        root.children.push(node(2, (10, 10, 100, 100), Some(Turn { dx: 200.0, ..still.clone() })));
        root.children.push(node(3, (100, 200, 200, 100), Some(Turn { sx: 0.5, sy: 0.5, ..still.clone() })));
        root.children.push(node(4, (300, 300, 80, 20), Some(Turn { degrees: 90.0, ..still })));
        assert_eq!(under_finger(&root, 50, 50), [1]);
        assert_eq!(under_finger(&root, 250, 50), [1, 2]);
        assert_eq!(point_in(&root, 2, 250, 50), Some((40, 40)));
        assert_eq!(under_finger(&root, 190, 240), [1, 3]);
        assert_eq!(under_finger(&root, 250, 240), [1], "encogida a la mitad ya no llega ahí");
        assert_eq!(point_in(&root, 3, 150, 220), Some((101, 41)));
        assert_eq!(under_finger(&root, 290, 350), [1, 4], "girada un cuarto cuelga hacia abajo");
    }

    #[test]
    fn bitmaps_match_sample_by_sample() {
        let mut d = Dice(11);
        for round in 0..6000 {
            let mut fast = d.image(40, 40);
            let mut slow = fast.clone();
            let src = { let (w, h) = (1 + d.below(30) as usize, 1 + d.below(30) as usize); d.image(w, h) };
            let mut canvas = Canvas2D::new();
            canvas.clip = d.clip();
            let scale = |d: &mut Dice| [1.0, 1.0, -1.0, 0.37, 2.5][d.below(5) as usize];
            let total = Matrix2D::translate(d.at(40), d.at(40)).multiply(Matrix2D::scale(scale(&mut d), scale(&mut d)));
            let paint = d.paint();
            canvas.raster_bitmap(&mut fast, &src, total, &paint);
            canvas.raster_bitmap_slow(&mut slow, &src, total, &paint);
            same(&fast, &slow, 0, &format!("imagen {round}"));
        }
    }

    /// La mezcla de cuatro vecinos, con la fórmula de siempre.
    #[test]
    fn bilinear_matches_the_plain_formula() {
        let mut d = Dice(3);
        for _ in 0..200_000 {
            let mut p = [d.colour(), d.colour(), d.colour(), d.colour()];
            if d.below(4) == 0 { p = [p[0]; 4]; }
            let (fx, fy) = (d.below(1000) as f32 / 1000.0, d.below(1000) as f32 / 1000.0);
            let weight = [(1.0 - fx) * (1.0 - fy), (1.0 - fx) * fy, fx * (1.0 - fy), fx * fy];
            let sum = |f: &dyn Fn(u32) -> f32| p.iter().zip(weight).map(|(p, w)| f(*p) * w).sum::<f32>();
            let a = sum(&|p| (p >> 24) as f32);
            let c = |s: u32| (sum(&|p| (p >> s & 255) as f32 * (p >> 24) as f32 / 255.0) * 255.0 / a).round().clamp(0.0, 255.0) as u32;
            let old = if a <= 0.5 { 0 } else { (a.round() as u32) << 24 | c(16) << 16 | c(8) << 8 | c(0) };
            let new = bilinear(p, fx, fy);
            // Un empate exacto puede caer al otro lado.
            assert!((0..4).all(|i| (old >> (i * 8) & 255).abs_diff(new >> (i * 8) & 255) <= 1), "{p:08x?} {fx} {fy}: {new:08x} y era {old:08x}");
        }
    }
}
