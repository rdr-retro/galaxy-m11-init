//! Widgets del framework con aspecto Material (Theme.Material.Light) para el
//! perfil Android 17. Medidas de los recursos públicos de la plataforma; el
//! dibujo es propio, con cobertura analítica (SDF). Lo invoca gui.rs.
use crate::gui::{density, dp, Framebuffer, ViewNode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Text, Button, Toggle, ImageButton, Check, Radio, Switch, Edit, Spinner, Seek, Bar, Circle, Rating }

#[derive(Debug, Clone)]
pub struct Widget {
    pub kind: Kind,
    /// La app puso su propio fondo: el de por defecto no se dibuja.
    pub own_background: bool,
    pub tint: Option<u32>,
    pub accent: u32,
    pub progress: i32,
    pub secondary: i32,
    pub max: i32,
    pub indeterminate: bool,
    pub stars: i32,
    pub rating: f32,
    /// Marca de elección al final de la fila (listas).
    pub trailing: bool,
    /// Interruptor de Material 3 (MaterialSwitch).
    pub m3: bool,
    /// Casilla en estado parcial.
    pub partial: bool,
}

/// La app que se ve tiene fondo oscuro: los controles usan sus colores claros.
static DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_dark(on: bool) { DARK.store(on, std::sync::atomic::Ordering::Relaxed) }
pub(crate) fn dark() -> bool { DARK.load(std::sync::atomic::Ordering::Relaxed) }

/// Color de control de las apps que no dicen el suyo.
const ACCENT: u32 = 0xff00_8577;
const PRIMARY: u32 = 0xde00_0000;
const NORMAL: u32 = 0x8a00_0000;
const DISABLED: u32 = 0x4200_0000;
const BUTTON: u32 = 0xffd6_d7d7;

fn kind_of(class: &str) -> Option<Kind> {
    Some(match class.strip_prefix("Landroid/widget/")?.strip_suffix(';')? {
        "Button" => Kind::Button,
        "ToggleButton" => Kind::Toggle,
        "ImageButton" => Kind::ImageButton,
        "CheckBox" => Kind::Check,
        "RadioButton" => Kind::Radio,
        "Switch" => Kind::Switch,
        "EditText" | "AutoCompleteTextView" | "MultiAutoCompleteTextView" => Kind::Edit,
        "Spinner" => Kind::Spinner,
        "SeekBar" => Kind::Seek,
        "ProgressBar" => Kind::Circle,
        "RatingBar" => Kind::Rating,
        "CheckedTextView" | "TextClock" | "Chronometer" | "DigitalClock" => Kind::Text,
        _ => return None,
    })
}

/// Valores del estilo por defecto; los atributos y setters de la app van después.
pub fn init_node(node: &mut ViewNode) {
    let class = node.class.clone();
    init_node_as(node, &class);
}

/// Igual, con la clase del framework de la que hereda la de la app.
pub fn init_node_as(node: &mut ViewNode, class: &str) {
    if !crate::gui::modern() || node.widget.is_some() { return; }
    if matches!(class, "Landroid/widget/ViewFlipper;" | "Landroid/widget/ViewAnimator;" | "Landroid/widget/ViewSwitcher;"
        | "Landroid/widget/ImageSwitcher;" | "Landroid/widget/TextSwitcher;") { node.view_animator = true; }
    // Estas subclases dibujan ellas mismas su contenido.
    if node.class.contains("/progressindicator/") || node.class.ends_with("/chip/Chip;") { return; }
    if class == "Landroid/widget/TableLayout;" { node.orientation_vertical = true; }
    if class == "Landroid/widget/RadioGroup;" {
        node.orientation_vertical = true;
        node.linear_layout = true;
        return;
    }
    let m3 = node.class.ends_with("/materialswitch/MaterialSwitch;");
    let compat = m3 || node.class.ends_with("/widget/SwitchCompat;") || node.class.ends_with("/switchmaterial/SwitchMaterial;");
    let Some(kind) = kind_of(class).or(compat.then_some(Kind::Switch)) else { return };
    match kind {
        Kind::Button | Kind::Toggle => {
            node.all_caps = true;
            node.gravity = 0x11;
            node.padding = [dp(12.0), dp(10.0), dp(12.0), dp(10.0)];
            node.min_width = dp(88.0);
            node.min_height = dp(48.0);
        }
        Kind::ImageButton => {
            node.padding = [dp(12.0), dp(10.0), dp(12.0), dp(10.0)];
            node.scale_type = 5; // Widget.Material.ImageButton: center
        }
        Kind::Check | Kind::Radio => {
            node.gravity = 0x13;
            node.padding = [dp(32.0), 0, 0, 0];
            node.min_height = dp(32.0);
        }
        Kind::Switch => {
            node.gravity = 0x13;
            node.padding = [0, 0, dp(46.0), 0];
            node.min_height = dp(40.0);
        }
        Kind::Edit => {
            node.gravity = 0x13;
            node.text_size_sp = 18.0;
            node.padding = [dp(4.0), dp(10.0), dp(4.0), dp(11.0)];
        }
        Kind::Spinner => {
            node.gravity = 0x13;
            node.text_size_sp = 16.0;
            node.single_line = true;
            node.padding = [dp(8.0), 0, dp(48.0), 0];
            node.min_height = dp(24.0);
        }
        _ => {}
    }
    let mut widget = new_widget(kind);
    if m3 {
        widget.m3 = true;
        node.min_height = dp(48.0);
        node.padding = [0, 0, dp(60.0), 0];
    }
    node.widget = Some(Box::new(widget));
}

/// Tamaño propio de los widgets sin texto.
pub fn intrinsic(node: &ViewNode, avail_w: i32) -> Option<(i32, i32)> {
    let widget = node.widget.as_ref()?;
    Some(match widget.kind {
        Kind::Seek => (avail_w, dp(32.0)),
        Kind::Bar => (avail_w, dp(16.0)),
        Kind::Circle => (dp(48.0), dp(48.0)),
        Kind::Rating => (widget.stars * dp(48.0), dp(57.0)),
        Kind::ImageButton => {
            let (w, h) = node.src_image.as_ref().map_or((0, 0), |i| (i.width as i32, i.height as i32));
            (w + node.padding[0] + node.padding[2], h + node.padding[1] + node.padding[3])
        }
        _ => return None,
    })
}

pub fn text_color(node: &ViewNode, hint: bool) -> u32 {
    if hint { return 0x6100_0000; }
    if !node.enabled && node.text_color_states.is_empty() {
        let c = node.text_color.unwrap_or(theme_text());
        return ((((c >> 24) as f32) * 0.38) as u32) << 24 | (c & 0xff_ffff);
    }
    node.resolved_text_color().unwrap_or(theme_text())
}

static THEME_TEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(PRIMARY);
/// textColorPrimary según el fondo de ventana del tema.
pub fn theme_text() -> u32 { THEME_TEXT.load(std::sync::atomic::Ordering::Relaxed) }

/// simple_list_item_single_choice / multiple_choice: marca a la derecha.
pub(crate) fn choice_row(node: &mut ViewNode, resource: u32) {
    let kind = match resource { 0x0109_000f => Kind::Radio, 0x0109_0010 => Kind::Check, _ => return };
    let mut widget = new_widget(kind);
    widget.trailing = true;
    node.padding[2] = dp(56.0);
    node.widget = Some(Box::new(widget));
}

fn new_widget(kind: Kind) -> Widget {
    Widget {
        kind, own_background: false, tint: None, accent: ACCENT,
        progress: 0, secondary: 0, max: 100, indeterminate: false, stars: 5, rating: 0.0, trailing: false, m3: false, partial: false,
    }
}

type Rect = (i32, i32, i32, i32);

/// Pinta `color` con cobertura 0..1 calculada en el centro de cada píxel.
fn paint(fb: &mut Framebuffer, clip: Rect, r: (f32, f32, f32, f32), color: u32, cover: impl Fn(f32, f32) -> f32) {
    let x0 = (r.0.floor() as i32 - 1).max(clip.0);
    let y0 = (r.1.floor() as i32 - 1).max(clip.1);
    let x1 = (r.2.ceil() as i32 + 1).min(clip.0 + clip.2);
    let y1 = (r.3.ceil() as i32 + 1).min(clip.1 + clip.3);
    let alpha = (color >> 24) as f32;
    for y in y0..y1 {
        for x in x0..x1 {
            let a = (cover(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0) * alpha).round() as u32;
            if a > 0 { fb.blend_pixel(x, y, a << 24 | (color & 0xff_ffff)); }
        }
    }
}

pub(crate) fn sd_round(x: f32, y: f32, r: (f32, f32, f32, f32), rad: f32) -> f32 {
    let (cx, cy) = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
    let qx = (x - cx).abs() - (r.2 - r.0) / 2.0 + rad;
    let qy = (y - cy).abs() - (r.3 - r.1) / 2.0 + rad;
    qx.max(qy).min(0.0) + qx.max(0.0).hypot(qy.max(0.0)) - rad
}

fn round_rect(fb: &mut Framebuffer, clip: Rect, r: (f32, f32, f32, f32), rad: f32, color: u32) {
    if fb.rec_round(clip, r, rad, color) { return; }
    paint(fb, clip, r, color, |x, y| 0.5 - sd_round(x, y, r, rad));
}

fn disc(fb: &mut Framebuffer, clip: Rect, cx: f32, cy: f32, rad: f32, color: u32) {
    if fb.rec_round(clip, (cx - rad, cy - rad, cx + rad, cy + rad), rad, color) { return; }
    paint(fb, clip, (cx - rad, cy - rad, cx + rad, cy + rad), color, |x, y| rad + 0.5 - (x - cx).hypot(y - cy));
}

fn ring(fb: &mut Framebuffer, clip: Rect, cx: f32, cy: f32, rad: f32, width: f32, color: u32) {
    if fb.rec_ring(clip, cx, cy, rad, width, color) { return; }
    let o = rad + width;
    paint(fb, clip, (cx - o, cy - o, cx + o, cy + o), color, |x, y| width / 2.0 + 0.5 - ((x - cx).hypot(y - cy) - rad).abs());
}

/// Sombra de elevación: luz ambiental más proyectada hacia abajo.
pub(crate) fn shadow(fb: &mut Framebuffer, clip: Rect, r: (f32, f32, f32, f32), rad: f32, elevation: f32) {
    let soft = elevation * 1.5;
    let s = (r.0, r.1 + elevation * 0.6, r.2, r.3 + elevation * 0.6);
    if fb.rec_shadow(clip, s, rad, soft, 0x4800_0000) { return; }
    let out = (s.0 - soft, s.1 - soft, s.2 + soft, s.3 + soft);
    paint(fb, clip, out, 0x4800_0000, |x, y| {
        let t = (0.5 - sd_round(x, y, s, rad) / (2.0 * soft)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    });
}

fn segment(fb: &mut Framebuffer, clip: Rect, a: (f32, f32), b: (f32, f32), width: f32, color: u32) {
    if fb.rec_line(clip, a, b, width, color) { return; }
    let r = (a.0.min(b.0) - width, a.1.min(b.1) - width, a.0.max(b.0) + width, a.1.max(b.1) + width);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    paint(fb, clip, r, color, |x, y| {
        let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        width / 2.0 + 0.5 - (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
    });
}

fn polygon(fb: &mut Framebuffer, clip: Rect, pts: &[(f32, f32)], color: u32) {
    let b = pts.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)));
    paint(fb, clip, b, color, |x, y| {
        let (mut inside, mut dist) = (false, f32::MAX);
        for i in 0..pts.len() {
            let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
            if (p.1 > y) != (q.1 > y) && x < (q.0 - p.0) * (y - p.1) / (q.1 - p.1) + p.0 { inside = !inside; }
            let (dx, dy) = (q.0 - p.0, q.1 - p.1);
            let t = (((x - p.0) * dx + (y - p.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
            dist = dist.min((x - p.0 - t * dx).hypot(y - p.1 - t * dy));
        }
        0.5 + if inside { dist } else { -dist }
    });
}

fn with_alpha(color: u32, a: f32) -> u32 { (((color >> 24) as f32 * a) as u32) << 24 | (color & 0xff_ffff) }

/// Todo lo que va debajo del texto del widget.
pub fn draw(fb: &mut Framebuffer, node: &ViewNode, clip: Rect, x: i32, y: i32, w: i32, h: i32) {
    let Some(widget) = &node.widget else { return };
    let d = density();
    let clip = {
        // La sombra puede salir 2dp; el resto queda dentro de los límites.
        let m = dp(3.0);
        let (l, t) = (clip.0.max(x - m), clip.1.max(y - m));
        (l, t, (clip.0 + clip.2).min(x + w + m) - l, (clip.1 + clip.3).min(y + h + m) - t)
    };
    let (l, t, r, b) = (x as f32, y as f32, (x + w) as f32, (y + h) as f32);
    let cy = (t + b) / 2.0;
    // En oscuro, los mismos tonos en blanco.
    let ink = |c: u32| if dark() { c | 0x00ff_ffff } else { c };
    let on = if node.enabled { widget.accent } else { ink(DISABLED) };
    let off = if node.enabled { if dark() { 0xb3ff_ffff } else { NORMAL } } else { ink(DISABLED) };
    let own = widget.own_background || node.background.is_some() || node.background_image.is_some()
        || !node.background_states.is_empty();
    match widget.kind {
        Kind::Text => {}
        Kind::Button | Kind::Toggle | Kind::ImageButton => {
            if own {
                if node.pressed { round_rect(fb, clip, (l, t, r, b), 0.0, 0x1f00_0000); }
                return;
            }
            let shape = (l + 4.0 * d, t + 6.0 * d, r - 4.0 * d, b - 6.0 * d);
            if node.enabled && widget.kind != Kind::ImageButton {
                shadow(fb, clip, shape, 2.0 * d, if node.pressed { 4.0 } else { 2.0 } * d);
            }
            round_rect(fb, clip, shape, 2.0 * d, widget.tint.unwrap_or(if dark() { 0xff5a_595b } else { BUTTON }));
            if node.pressed { round_rect(fb, clip, shape, 2.0 * d, 0x1f00_0000); }
            if widget.kind == Kind::Toggle {
                round_rect(fb, clip, (shape.0, shape.3 - 2.0 * d, shape.2, shape.3), 0.0, if node.checked { on } else { off });
            }
        }
        Kind::Check => {
            let cx = if widget.trailing { r - 32.0 * d } else { l + 16.0 * d };
            let s = |v: f32| v * d;
            let bx = (cx - s(9.0), cy - s(9.0), cx + s(9.0), cy + s(9.0));
            if widget.partial {
                round_rect(fb, clip, bx, s(2.0), on);
                segment(fb, clip, (cx - s(5.0), cy), (cx + s(5.0), cy), s(2.0), 0xffff_ffff);
            } else if node.checked {
                round_rect(fb, clip, bx, s(2.0), on);
                segment(fb, clip, (cx - s(5.6), cy + s(0.2)), (cx - s(1.8), cy + s(4.0)), s(2.0), 0xffff_ffff);
                segment(fb, clip, (cx - s(1.8), cy + s(4.0)), (cx + s(5.8), cy - s(3.8)), s(2.0), 0xffff_ffff);
            } else {
                let inner = (bx.0 + s(1.0), bx.1 + s(1.0), bx.2 - s(1.0), bx.3 - s(1.0));
                paint(fb, clip, bx, off, |x, y| s(1.0) + 0.5 - sd_round(x, y, inner, s(1.0)).abs());
            }
        }
        Kind::Radio => {
            let cx = if widget.trailing { r - 32.0 * d } else { l + 16.0 * d };
            ring(fb, clip, cx, cy, 9.0 * d, 2.0 * d, if node.checked { on } else { off });
            if node.checked { disc(fb, clip, cx, cy, 5.0 * d, on); }
        }
        Kind::Switch if widget.m3 => {
            // Carril de 52×32 dp; pulgar de 24 dp activo y 16 dp en reposo.
            let track = (r - 52.0 * d, cy - 16.0 * d, r, cy + 16.0 * d);
            let fade = |c: u32, a: f32| if node.enabled { c } else { with_alpha(c, a) };
            // Los de la plataforma (accent_device_default) si la app no dice.
            let (accent, thumb) = match (widget.accent == ACCENT, dark()) {
                (true, false) => (0xff4b_5d8b, 0xffff_ffff),
                (true, true) => (0xffd9_e2ff, 0xff33_4574),
                (false, _) => (widget.accent, 0xffff_ffff),
            };
            if node.checked {
                round_rect(fb, clip, track, 16.0 * d, fade(accent, 0.12));
                disc(fb, clip, track.2 - 16.0 * d, cy, 12.0 * d, thumb);
            } else {
                let line = fade(if dark() { 0xff93_8f99 } else { 0xff79_747e }, 0.12);
                round_rect(fb, clip, track, 16.0 * d, line);
                let t = 2.0 * d;
                round_rect(fb, clip, (track.0 + t, track.1 + t, track.2 - t, track.3 - t), 14.0 * d, if dark() { 0xff36_343b } else { 0xffe6_e0e9 });
                disc(fb, clip, track.0 + 16.0 * d, cy, 8.0 * d, line);
            }
        }
        Kind::Switch => {
            let track = (r - 40.0 * d, cy - 7.0 * d, r - 6.0 * d, cy + 7.0 * d);
            let (color, thumb) = match (node.checked, node.enabled) {
                (true, true) => (with_alpha(widget.accent, 0.3), widget.accent),
                (false, true) => (DISABLED, 0xfff1_f1f1),
                (true, false) => (0x1f00_0000, 0xffbd_bdbd),
                (false, false) => (0x1f00_0000, 0xffe0_e0e0),
            };
            round_rect(fb, clip, track, 7.0 * d, color);
            let cx = if node.checked { track.2 - 7.0 * d } else { track.0 + 7.0 * d };
            shadow(fb, clip, (cx - 10.0 * d, cy - 10.0 * d, cx + 10.0 * d, cy + 10.0 * d), 10.0 * d, d);
            disc(fb, clip, cx, cy, 10.0 * d, thumb);
        }
        Kind::Edit => {
            if own { return; }
            let bottom = b - 7.0 * d;
            let (height, color) = if node.focused { (2.0, on) } else { (1.0, off) };
            round_rect(fb, clip, (l + 4.0 * d, bottom - height * d, r - 4.0 * d, bottom), 0.0, color);
        }
        Kind::Spinner => {
            let cx = r - 24.0 * d;
            polygon(fb, clip, &[(cx - 5.0 * d, cy - 2.5 * d), (cx + 5.0 * d, cy - 2.5 * d), (cx, cy + 2.5 * d)], off);
        }
        Kind::Seek | Kind::Bar => {
            let seek = widget.kind == Kind::Seek;
            let (left, right) = if seek { (l + 16.0 * d, r - 16.0 * d) } else { (l, r) };
            let half = if seek { d } else { 2.0 * d };
            let at = |v: i32| left + (right - left) * (v as f32 / widget.max.max(1) as f32).clamp(0.0, 1.0);
            let mut bar = |to: f32, color: u32| if to > left { round_rect(fb, clip, (left, cy - half, to, cy + half), 0.0, color) };
            if widget.indeterminate {
                bar(right, with_alpha(on, 0.3));
                bar(left + (right - left) * 0.13, on);
                return;
            }
            bar(right, 0x3000_0000);
            bar(at(widget.secondary), with_alpha(on, 0.3));
            bar(at(widget.progress), on);
            if seek { disc(fb, clip, at(widget.progress), cy, 6.0 * d, on); }
        }
        Kind::Circle => {
            let size = (w.min(h) as f32).max(1.0);
            let (cx, rad, width) = ((l + r) / 2.0, size * 0.36, size * 0.083);
            let o = rad + width;
            paint(fb, clip, (cx - o, cy - o, cx + o, cy + o), on, |x, y| {
                // Arco con el hueco abajo a la derecha.
                let a = (y - cy).atan2(x - cx).to_degrees();
                if (-60.0..35.0).contains(&a) { return 0.0; }
                width / 2.0 + 0.5 - ((x - cx).hypot(y - cy) - rad).abs()
            });
        }
        Kind::Rating => {
            let step = w as f32 / widget.stars.max(1) as f32;
            let cy = t + 24.0 * d;
            for i in 0..widget.stars {
                let cx = l + step * (i as f32 + 0.5);
                let pts: Vec<(f32, f32)> = (0..10).map(|k| {
                    let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0;
                    let q = if k % 2 == 0 { 20.0 } else { 8.6 } * d;
                    (cx + a.cos() * q, cy + 1.5 * d + a.sin() * q)
                }).collect();
                polygon(fb, clip, &pts, 0x3000_0000);
                let part = (widget.rating - i as f32).clamp(0.0, 1.0);
                if part > 0.0 {
                    let cut = (cx - 20.0 * d + 40.0 * d * part) as i32;
                    polygon(fb, (clip.0, clip.1, (cut - clip.0).min(clip.2), clip.3), &pts, on);
                }
            }
        }
    }
}

impl crate::Vm {
    /// Vuelca al árbol el estado Java de los widgets antes de medir y pintar.
    pub(crate) fn sync_material_widgets(&mut self) {
        if !crate::gui::modern() { return; }
        // El botón de navegación de una barra no lleva el fondo de botón.
        fn bare_bar_buttons(n: &mut ViewNode) {
            let bar = n.simple_name().contains("Toolbar") || n.simple_name().contains("ActionBarView");
            for c in &mut n.children {
                if bar { if let Some(w) = c.widget.as_mut().filter(|w| w.kind == Kind::ImageButton) { w.own_background = true; } }
                bare_bar_buttons(c);
            }
        }
        if let Some(root) = self.content_view.as_mut() { bare_bar_buttons(root); }
        fn collect(n: &ViewNode, out: &mut Vec<u32>) {
            if (n.widget.is_some() || n.class.ends_with("Clock;")) && n.handle != 0 { out.push(n.handle); }
            n.children.iter().for_each(|c| collect(c, out));
        }
        if let Some(bg) = self.own_resources().and_then(|p| p.window_background_color()) {
            let lum = ((bg >> 16) & 0xff) * 3 + ((bg >> 8) & 0xff) * 6 + (bg & 0xff);
            THEME_TEXT.store(if bg >> 24 > 0x80 && lum < 1000 { 0xffff_ffff } else { PRIMARY }, std::sync::atomic::Ordering::Relaxed);
        }
        let mut handles = Vec::new();
        if let Some(root) = self.content_view.as_ref() { collect(root, &mut handles); }
        if handles.is_empty() { return; }
        let accent = self.own_resources()
            .and_then(|p| p.style_value(0, 0x0101_0435))
            .filter(|v| (0x1c..=0x1f).contains(&v.0)).map(|v| v.1);
        for h in handles {
            let class = self.object_class(h).unwrap_or("").to_string();
            if class == "Landroid/widget/Spinner;" { self.sync_spinner(h, &class); }
            let shown = if self.class_is(&class, "Landroid/widget/TextClock;") { "Landroid/widget/TextClock;" } else { class.as_str() };
            let clock = match shown {
                "Landroid/widget/TextClock;" => {
                    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| crate::localtime::local_secs(d.as_secs())).unwrap_or(0);
                    let (hour, half) = ((t / 3600) % 24, if (t / 3600) % 24 < 12 { "AM" } else { "PM" });
                    let f = self.obj_field(h, &class, "a2:auto:Format12Hour", "Ljava/lang/Object;");
                    let f = self.string_value(f).unwrap_or("h:mm a").to_string();
                    let h12 = (hour + 11) % 12 + 1;
                    Some(f.replace("hh", &format!("{h12:02}")).replace("HH", &format!("{hour:02}")).replace('h', &h12.to_string())
                        .replace("mm", &format!("{:02}", (t / 60) % 60)).replace("ss", &format!("{:02}", t % 60)).replace('a', half))
                }
                "Landroid/widget/Chronometer;" => self.find_view_node_mut(h).filter(|n| n.text.is_empty()).map(|_| "00:00".into()),
                _ => None,
            };
            if let (Some(t), Some(n)) = (clock, self.find_view_node_mut(h)) {
                // Lo que midió con el texto de antes (vacío, al nacer) ya no vale.
                if n.text != t { n.java_measured = None; }
                n.text = t;
            }
            let get = |vm: &Self, key: &str| vm.obj_field(h, &class, key, "I");
            let style = get(self, "view:defStyle");
            let (progress, secondary, max) = (get(self, "setProgress"), get(self, "setSecondaryProgress"), get(self, "setMax"));
            let (stars, rating, ind) = (get(self, "a2:stars"), f32::from_bits(get(self, "a2:rating")), get(self, "a2:indeterminate"));
            let enabled = get(self, "view:enabled");
            let checked = get(self, "mChecked") != 0;
            const MCB: &str = "Lcom/google/android/material/checkbox/MaterialCheckBox;";
            let partial = self.class_is(&crate::spaces::plain_class(&class), MCB) && self.obj_field(h, MCB, "checkedState", "I") == 2;
            let label = self.obj_field(h, &class, if checked { "a2:textOn" } else { "a2:textOff" }, "Ljava/lang/CharSequence;");
            let label = self.string_value(label).map(str::to_string);
            let Some(node) = self.find_view_node_mut(h) else { continue };
            if enabled != 0 { node.enabled = enabled == 2; }
            let Some(mut widget) = node.widget.take() else { continue };
            if let Some(a) = accent { widget.accent = a; }
            match widget.kind {
                // android.R.attr.progressBarStyleHorizontal
                // android.R.attr.borderlessButtonStyle
                Kind::ImageButton | Kind::Button if style == 0x0101_032b => widget.own_background = true,
                Kind::Circle if style == 0x0101_0078 => widget.kind = Kind::Bar,
                Kind::Toggle => {
                    node.checked = checked;
                    node.text = label.unwrap_or_else(|| if checked { "ON" } else { "OFF" }.into());
                }
                Kind::Check | Kind::Radio | Kind::Switch => node.checked |= checked,
                _ => {}
            }
            widget.partial = partial;
            widget.progress = progress as i32;
            widget.secondary = secondary as i32;
            if max != 0 { widget.max = max as i32; }
            if stars != 0 { widget.stars = stars as i32; }
            widget.rating = rating;
            widget.indeterminate = ind != 0;
            node.widget = Some(widget);
        }
    }
}
