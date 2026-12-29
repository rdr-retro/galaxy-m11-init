//! Pantalla de bloqueo con el aspecto de Android 17, en claro y en oscuro.
//! Componente de sistema de la VM, como la barra de estado: sale igual con
//! una app de Android 2.0 o de Android 17 debajo.
//!
//! Medidas, colores y gesto tomados observando un Android 17 a 720x1560 y
//! densidad 2; el dibujo es propio. Sin notificaciones, reloj grande en dos
//! líneas; con ellas, reloj pequeño arriba y tarjetas debajo.

use super::systemui17::{draw_vector, spanish_date, MOBILE_BARS, QS_AIRPLANE, QS_BLUETOOTH};
use super::*;
use std::time::{Duration, Instant};

/// Arrastre hacia arriba (dp) que desbloquea sin soltar.
const UNLOCK_DP: f32 = 150.0;
/// Al soltar basta esto si el dedo iba rápido (dp y dp/s).
const FLING_DP: f32 = 40.0;
const FLING_SPEED: f32 = 300.0;
/// Vuelta a su sitio si se suelta antes.
const SPRING: Duration = Duration::from_millis(220);
/// Lo que dura el aviso «Desliza hacia arriba para abrir».
const HINT_FOR: Duration = Duration::from_millis(3500);
/// Más allá de esto, un toque es un arrastre (ViewConfiguration.TOUCH_SLOP).
const SLOP_DP: f32 = 8.0;

#[derive(Debug, Clone, PartialEq)]
pub enum KeyguardEvent {
    /// Nada que hacer fuera de la pantalla de bloqueo.
    None,
    Unlock,
    /// Toque en la tarjeta de esa notificación: desbloquear y abrirla.
    Open(usize),
}

/// Notificación tal como se ve en el bloqueo.
#[derive(Debug, Clone)]
pub struct LockCard {
    pub item: NotificationItem,
    pub icon: Option<GuiImage>,
}

#[derive(Debug, Clone, Copy)]
struct Drag { x: i32, y: i32, now: i32, since: Instant }

/// Estado de la pantalla de bloqueo mientras se muestra.
#[derive(Debug, Clone, Default)]
pub struct Keyguard {
    drag: Option<Drag>,
    /// Desplazamiento con el que se soltó y cuándo.
    spring: Option<(i32, Instant)>,
    hint: Option<Instant>,
}

impl Keyguard {
    pub fn new() -> Keyguard { Keyguard::default() }

    /// Píxeles que el contenido ha subido con el dedo.
    fn lift(&self) -> i32 {
        if let Some(d) = self.drag { return (d.y - d.now).max(0); }
        let Some((from, at)) = self.spring else { return 0 };
        let t = 1.0 - (at.elapsed().as_secs_f32() / SPRING.as_secs_f32()).min(1.0);
        (from as f32 * t * t * t).round() as i32
    }

    fn hint_visible(&self) -> bool { self.hint.is_some_and(|at| at.elapsed() < HINT_FOR) }

    /// Clave de lo visible: si no cambia, el fotograma anterior vale.
    pub fn frame_key(&self, state: &StatusBarState, cards: &[LockCard], dark: bool, width: usize, height: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.lift().hash(&mut h);
        layer_key(state, cards, dark, self.hint_visible(), width, height).hash(&mut h);
        h.finish()
    }

    /// Toque sobre la pantalla de bloqueo (fase 0 bajar, 1 mover, 2 soltar).
    pub fn touch(&mut self, phase: u8, x: i32, y: i32, width: i32, height: i32, cards: usize) -> KeyguardEvent {
        match phase {
            0 => {
                self.spring = None;
                self.drag = Some(Drag { x, y, now: y, since: Instant::now() });
            }
            1 => {
                let Some(d) = self.drag.as_mut() else { return KeyguardEvent::None };
                d.now = y;
                if (d.y - y) as f32 >= UNLOCK_DP * density() { return KeyguardEvent::Unlock; }
            }
            _ => {
                let Some(d) = self.drag.take() else { return KeyguardEvent::None };
                let up = (d.y - y) as f32 / density();
                let speed = up / d.since.elapsed().as_secs_f32().max(0.001);
                if up >= UNLOCK_DP || (up >= FLING_DP && speed >= FLING_SPEED) {
                    return KeyguardEvent::Unlock;
                }
                let moved = d.y.abs_diff(y).max(d.x.abs_diff(x)) as f32;
                if moved < SLOP_DP * density() {
                    let hit = card_rects(width, height, cards).iter()
                        .position(|r| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3);
                    if let Some(i) = hit { return KeyguardEvent::Open(i); }
                    self.hint = Some(Instant::now());
                }
                self.spring = Some(((d.y - y).max(0), Instant::now()));
            }
        }
        KeyguardEvent::None
    }
}

/// Colores de un tema.
struct Palette {
    /// Velo sobre el fondo de pantalla.
    veil: u32,
    clock: u32,
    text: u32,
    card: u32,
    card_text: u32,
    badge: u32,
    badge_text: u32,
    chip: u32,
    shadow: u32,
}

const DARK: Palette = Palette {
    veil: 0x0000_0000, // sin velo: fondo perfectisimo (Raul v98)
    clock: 0xffda_e2ff,
    text: 0xffff_ffff,
    card: 0xff18_1920,
    card_text: 0xffe4_e5f0,
    badge: 0xffba_c5ee,
    badge_text: 0xff18_1920,
    chip: 0xff31_323c,
    shadow: 0x8000_0000,
};

const LIGHT: Palette = Palette {
    veil: 0x0000_0000, // sin velo blanquecino (Raul v98)
    clock: 0xff2c_3f6e,
    text: 0xff1b_1b21,
    card: 0xffee_edf6,
    card_text: 0xff30_323b,
    badge: 0xff4e_5e8b,
    badge_text: 0xffee_edf6,
    chip: 0xffd0_d2e1,
    shadow: 0x0000_0000,
};

type Rect = (i32, i32, i32, i32);

const CARDS_TOP_DP: f32 = 176.0;
const CARD_DP: f32 = 72.0;
const CARD_GAP_DP: f32 = 2.0;

/// Tarjetas que caben entre el reloj y el candado.
fn card_rects(width: i32, height: i32, count: usize) -> Vec<Rect> {
    let step = dp(CARD_DP) + dp(CARD_GAP_DP);
    let room = ((height - dp(120.0) - dp(CARDS_TOP_DP)) / step).max(0) as usize;
    // Si no caben todas, el hueco de la última es para el «+N».
    let shown = if count <= room { count } else { room.saturating_sub(1) };
    (0..shown as i32).map(|i| (dp(16.0), dp(CARDS_TOP_DP) + i * step, width - 2 * dp(16.0), dp(CARD_DP))).collect()
}

/// Rectángulo redondeado con radios distintos arriba y abajo, hasta `right`.
fn round_rect(fb: &mut Framebuffer, r: Rect, top: i32, bottom: i32, right: i32, color: u32) {
    let (x, y, w, h) = r;
    if fb.recorded() {
        // Dos mitades, cada una con su radio.
        let mid = y + top + (h - top - bottom).max(0) / 2;
        let whole = (x as f32, y as f32, (x + w) as f32, (y + h) as f32);
        let wide = right.min(fb.width as i32);
        if top == bottom { fb.rec_round((0, 0, wide, fb.height as i32), whole, top as f32, color); return; }
        fb.rec_round((0, 0, wide, mid), whole, top as f32, color);
        fb.rec_round((0, mid, wide, fb.height as i32 - mid), whole, bottom as f32, color);
        return;
    }
    for yy in y.max(0)..(y + h).min(fb.height as i32) {
        let (rad, dy) = if yy < y + top {
            (top as f32, (y + top) as f32 - yy as f32 - 0.5)
        } else if yy >= y + h - bottom {
            (bottom as f32, yy as f32 + 0.5 - (y + h - bottom) as f32)
        } else {
            fb.fill_rect(x, yy, w.min(right - x), 1, color);
            continue;
        };
        let side = rad as i32;
        fb.fill_rect(x + side, yy, (w - 2 * side).min(right - x - side), 1, color);
        for k in 0..side {
            let dx = rad - k as f32 - 0.5;
            let cover = (rad - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 { continue; }
            let argb = (color & 0x00ff_ffff) | (((color >> 24) as f32 * cover).round() as u32) << 24;
            for px in [x + k, x + w - 1 - k] {
                if px >= 0 && px < right { fb.blend_pixel(px, yy, argb); }
            }
        }
    }
}

/// Contorno de un carácter de la letra en uso y su avance.
fn clock_glyph(ch: char, x: f32, y: f32, size: f32) -> (PathData, f32) {
    use ab_glyph::OutlineCurve as C;
    let face = font(false);
    let k = size / face.units_per_em().unwrap_or(2048.0);
    let id = face.glyph_id(ch);
    let mut path = PathData::new();
    let at = |p: ab_glyph::Point| (x + p.x * k, y - p.y * k);
    let mut last: Option<(f32, f32)> = None;
    for curve in face.outline(id).map(|o| o.curves).unwrap_or_default() {
        let (from, to) = match curve { C::Line(p, q) => (at(p), at(q)), C::Quad(p, _, q) => (at(p), at(q)), C::Cubic(p, _, _, q) => (at(p), at(q)) };
        if last.is_none_or(|l| (l.0 - from.0).abs() + (l.1 - from.1).abs() > 0.01) { path.move_to(from.0, from.1); }
        match curve {
            C::Line(..) => path.line_to(to.0, to.1),
            C::Quad(_, c, _) => { let c = at(c); path.quad_to(c.0, c.1, to.0, to.1) }
            C::Cubic(_, c, d, _) => { let (c, d) = (at(c), at(d)); path.cubic_to(c.0, c.1, d.0, d.1, to.0, to.1) }
        }
        last = Some(to);
    }
    (path, face.h_advance_unscaled(id) * k)
}

/// Cifras del reloj, en Storopia. Devuelve el ancho.
fn draw_clock(fb: &mut Framebuffer, text: &str, left: f32, baseline: f32, size: f32, color: u32) -> f32 {
    let _family = FamilyScope::new(STOROPIA);
    let wide: f32 = text.chars().map(|ch| clock_glyph(ch, 0.0, 0.0, size).1).sum();
    let at = (left.floor() as i32 - 2, (baseline - size).floor() as i32, wide.ceil() as i32 + 5, (size * 1.3) as i32);
    let id = crate::record::key(&(text, [left - at.0 as f32, baseline - at.1 as f32, size].map(f32::to_bits), color));
    fb.picture(id, at, |img, dx, dy| {
        let canvas = Canvas2D::new();
        let paint = PaintData { color, anti_alias: true, ..Default::default() };
        let mut x = left + dx;
        for ch in text.chars() {
            let (path, advance) = clock_glyph(ch, x, baseline + dy, size);
            canvas.draw_path(img, &path, &paint);
            x += advance;
        }
    });
    wide
}

/// Candado abierto: caja, punto y arco abierto a la derecha (24x24).
fn draw_padlock(fb: &mut Framebuffer, x: f32, y: f32, size: f32, color: u32) {
    let at = (x.floor() as i32 - 2, y.floor() as i32 - 2, size.ceil() as i32 + 5, size.ceil() as i32 + 5);
    let id = crate::record::key(&("candado", [x - at.0 as f32, y - at.1 as f32, size].map(f32::to_bits), color));
    fb.picture(id, at, |img, dx, dy| {
        let mut canvas = Canvas2D::new();
        canvas.translate(x + dx, y + dy);
        canvas.scale(size / 24.0, size / 24.0);
        let line = PaintData {
            color, anti_alias: true, style: PaintStyle::Stroke, stroke_width: 1.7,
            stroke_cap: StrokeCap::Round, stroke_join: StrokeJoin::Round, ..Default::default()
        };
        let body = parse_path_data("M3,9.3H15A1.3,1.3 0 0 1 16.3,10.6V21.4A1.3,1.3 0 0 1 15,22.7H3A1.3,1.3 0 0 1 1.7,21.4V10.6A1.3,1.3 0 0 1 3,9.3Z");
        let shackle = parse_path_data("M13.2,9.3V5.3A4,4 0 0 1 21.2,5.3V9.1");
        let dot = parse_path_data("M7.3,16A1.7,1.7 0 0 1 10.7,16A1.7,1.7 0 0 1 7.3,16Z");
        canvas.draw_path(img, &body, &line);
        canvas.draw_path(img, &shackle, &line);
        canvas.draw_path(img, &dot, &PaintData { color, anti_alias: true, ..Default::default() });
    });
}

pub(super) const BOLT: &str = "M9.5,0L1,11.5H7L5.5,20L14,8.5H8Z";

/// Wi-Fi de Android 17: un punto y dos arcos sueltos (16x12).
pub(super) fn draw_wifi(fb: &mut Framebuffer, x: f32, y: f32, width: f32, level: u8, ink: u32, dim: u32) {
    let at = (x.floor() as i32 - 2, y.floor() as i32 - 2, width.ceil() as i32 + 5, width.ceil() as i32 + 5);
    let id = crate::record::key(&("wifi", [x - at.0 as f32, y - at.1 as f32, width].map(f32::to_bits), level, ink, dim));
    fb.picture(id, at, |img, dx, dy| {
        let mut canvas = Canvas2D::new();
        canvas.translate(x + dx, y + dy);
        canvas.scale(width / 16.0, width / 16.0);
        for (k, d) in ["M1.2,4.5C5,0.6 11,0.6 14.8,4.5", "M4.1,7.4C6.3,5.2 9.7,5.2 11.9,7.4"].iter().enumerate() {
            let color = if level as usize >= 4 - k { ink } else { dim };
            let line = PaintData {
                color, anti_alias: true, style: PaintStyle::Stroke, stroke_width: 1.8, stroke_cap: StrokeCap::Round, ..Default::default()
            };
            canvas.draw_path(img, &parse_path_data(d), &line);
        }
        let dot = parse_path_data("M6.5,10.4A1.5,1.5 0 0 1 9.5,10.4A1.5,1.5 0 0 1 6.5,10.4Z");
        canvas.draw_path(img, &dot, &PaintData { color: if level > 0 { ink } else { dim }, anti_alias: true, ..Default::default() });
    });
}

/// Barra de estado del bloqueo: operador a la izquierda (el reloj ya está en
/// grande) y señal, Wi-Fi y batería a la derecha, sobre el propio fondo.
fn draw_lock_status(fb: &mut Framebuffer, state: &StatusBarState, ink: u32) {
    let (w, bar_h) = (fb.width as i32, status_bar_h());
    let size = sp(14.0);
    draw_text(fb, (0, 0, w, bar_h), dp(STATUS_BAR_EDGE_DP), (bar_h - line_height(size)) / 2 + dp(STATUS_BAR_DROP_DP), crate::phone::state().label(), size, false, ink);
    draw_status_icons(fb, state, ink);
}

/// Batería, pegada a `right`.
/// Devuelve su borde izquierdo.
fn draw_battery(fb: &mut Framebuffer, state: &StatusBarState, ink: u32, right: i32) -> i32 {
    draw_battery_dy(fb, state, ink, right, 0)
}

fn draw_battery_dy(fb: &mut Framebuffer, state: &StatusBarState, ink: u32, right: i32, dy: i32) -> i32 {
    let (w, bar_h) = (fb.width as i32, status_bar_h());
    let dim = (ink & 0x00ff_ffff) | 0x5900_0000;
    let clip = (0, dy, w, bar_h);
    let mid = bar_h as f32 / 2.0 + dp(STATUS_BAR_DROP_DP) as f32 + dy as f32;
    // Batería: cuerpo tenue, nivel encima; cargando, verde con la cifra y el rayo.
    let (bw, bh) = (dp(24.0), dp(13.0));
    let tail = if state.charging { dp(7.0) } else { dp(2.5) };
    let (bx, by) = (right - tail - bw, (bar_h - bh) / 2 + dp(STATUS_BAR_DROP_DP) + dy);
    let body = (bx, by, bw, bh);
    let level = state.battery_percent.min(100) as i32;
    let fill = if state.charging {
        0xff1e_cb4f
    } else if qs_state().battery_saver {
        0xfff9_ab00
    } else if level <= 15 {
        0xffd9_3025
    } else {
        ink
    };
    round_rect(fb, body, dp(4.0), dp(4.0), bx + bw, dim);
    round_rect(fb, body, dp(4.0), dp(4.0), bx + bw * level / 100, fill);
    if state.charging {
        let s = level.to_string();
        let ts = sp(11.0);
        let tw = measure_text(&s, ts, true);
        draw_text(fb, clip, bx + (bw - tw) / 2, by + (bh - line_height(ts)) / 2, &s, ts, true, 0xff10_2010);
        let (rw, rh) = (dp(8.0) as f32, dp(11.0) as f32);
        draw_vector(fb, &[(BOLT, ink)], 15.0, 20.0, ((bx + bw) as f32 - dp(1.0) as f32, mid - rh / 2.0, rw, rh), false);
    } else {
        let nub = (bx + bw + dp(1.0), by + bh / 2 - dp(2.5), dp(1.5), dp(5.0));
        fb.fill_rect(nub.0, nub.1, nub.2, nub.3, dim);
    }
    bx
}

/// Iconos de todo el sistema (bloqueo y barra de estado), de derecha a
/// izquierda: batería, Wi-Fi, señal o modo avión y Bluetooth.
pub(super) fn draw_status_icons(fb: &mut Framebuffer, state: &StatusBarState, ink: u32) {
    draw_status_icons_dy(fb, state, ink, 0);
}

/// Iconos desplazados en vertical: al bajar la cortina bajan con
/// ella hasta su posición normal, como en iOS (Raúl 2026-12-28).
pub(super) fn draw_status_icons_dy(fb: &mut Framebuffer, state: &StatusBarState, ink: u32, dy: i32) {
    let (w, bar_h) = (fb.width as i32, status_bar_h());
    let dim = (ink & 0x00ff_ffff) | 0x5900_0000;
    let mid = bar_h as f32 / 2.0 + dp(STATUS_BAR_DROP_DP) as f32 + dy as f32;
    let mut right = w - dp(STATUS_BAR_EDGE_DP);
    if !state.battery_unknown {
        right = draw_battery_dy(fb, state, ink, right, dy) - dp(8.0);
    }
    if let Some(level) = state.wifi_level {
        draw_wifi(fb, (right - dp(16.0)) as f32, mid - dp(6.0) as f32, dp(16.0) as f32, level, ink, dim);
        right -= dp(16.0) + dp(6.0);
    }
    if qs_state().airplane {
        let s = dp(15.0) as f32;
        draw_vector(fb, &[(QS_AIRPLANE, ink)], 24.0, 24.0, (right as f32 - s, mid - s / 2.0, s, s), false);
        right -= dp(15.0) + dp(6.0);
    } else {
        let (mw, mh) = (dp(16.0) as f32, dp(12.0) as f32);
        let lit = crate::phone::state().bars() as usize;
        let bars: [_; 4] = std::array::from_fn(|i| (MOBILE_BARS[i], if i < lit { ink } else { dim }));
        draw_vector(fb, &bars, 16.0, 12.0, (right as f32 - mw, mid - mh / 2.0, mw, mh), false);
        right -= dp(16.0) + dp(6.0);
    }
    if qs_state().bluetooth {
        let s = dp(15.0) as f32;
        draw_vector(fb, &[(QS_BLUETOOTH, ink)], 24.0, 24.0, (right as f32 - s, mid - s / 2.0, s, s), false);
    }
}

fn draw_card(fb: &mut Framebuffer, r: Rect, first: bool, last: bool, card: &LockCard, c: &Palette) {
    let radius = |outer: bool| if outer { dp(28.0) } else { dp(4.0) };
    round_rect(fb, r, radius(first), radius(last), r.0 + r.2, c.card);
    // Icono: el de la app o, si no tiene, su inicial en un círculo.
    let side = dp(40.0);
    let badge = (r.0 + dp(16.0), r.1 + (r.3 - side) / 2, side, side);
    match &card.icon {
        Some(icon) => icon.blit(fb, r, badge.0, badge.1, side, side),
        None => {
            round_rect(fb, badge, side / 2, side / 2, badge.0 + side, c.badge);
            let initial: String = card.item.app_label.chars().find(|c| c.is_alphanumeric()).unwrap_or('!').to_uppercase().collect();
            let size = sp(18.0);
            let tw = measure_text(&initial, size, true);
            draw_text(fb, badge, badge.0 + (side - tw) / 2, badge.1 + (side - line_height(size)) / 2, &initial, size, true, c.badge_text);
        }
    }
    let x = r.0 + dp(72.0);
    let room = r.2 - dp(72.0) - dp(58.0);
    let (size, small) = (sp(14.0), sp(12.0));
    let (lh, sh) = (line_height(size), line_height(small));
    let when = if card.item.when_label.is_empty() { String::new() } else { format!(" • {}", card.item.when_label) };
    let when_w = measure_text(&when, small, false);
    let title = if card.item.title.is_empty() { &card.item.app_label } else { &card.item.title };
    let title = truncate_text(title, room - when_w, size, false);
    let two = !card.item.text.is_empty();
    let y = r.1 + if two { dp(17.0) } else { (r.3 - lh) / 2 };
    draw_text(fb, r, x, y, &title, size, false, c.card_text);
    draw_text(fb, r, x + measure_text(&title, size, false), y + (lh - sh) * 3 / 4, &when, small, false, c.card_text);
    if two {
        let text = truncate_text(card.item.text.lines().next().unwrap_or(""), room + dp(42.0), size, false);
        draw_text(fb, r, x, y + dp(20.0), &text, size, false, c.card_text);
    }
    // Pastilla de desplegar.
    let chip = (r.0 + r.2 - dp(42.0), r.1 + dp(16.0), dp(26.0), dp(18.0));
    round_rect(fb, chip, chip.3 / 2, chip.3 / 2, chip.0 + chip.2, c.chip);
    let s = dp(16.0) as f32;
    let at = (chip.0 as f32 + (chip.2 as f32 - s) / 2.0, chip.1 as f32 + (chip.3 as f32 - s) / 2.0, s, s);
    draw_vector(fb, &[("M7.4,8.6L12,13.2L16.6,8.6L18,10L12,16L6,10Z", c.card_text)], 24.0, 24.0, at, false);
}

/// Texto centrado con la sombra suave de los textos sobre el fondo.
fn centred(fb: &mut Framebuffer, y_mid: i32, text: &str, size: f32, c: &Palette) {
    let w = fb.width as i32;
    let shadow = TextShadow { radius: 2.0 * density(), dx: 0.0, dy: 0.0, color: c.shadow };
    let (tw, lh) = (measure_text(text, size, false), line_height(size));
    draw_text_shadowed(fb, (0, 0, w, fb.height as i32), (w - tw) / 2, y_mid - lh / 2, text, size, false, c.text, shadow);
}

fn layer_key(state: &StatusBarState, cards: &[LockCard], dark: bool, hint: bool, width: usize, height: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (width, height, density().to_bits(), dark, hint, host_clock(), qs_state().airplane, qs_state().battery_saver).hash(&mut h);
    (state.battery_percent, state.charging, state.battery_unknown, state.signal_level, state.wifi_level).hash(&mut h);
    crate::phone::state().label().hash(&mut h);
    for c in cards {
        (&c.item.app_label, &c.item.title, &c.item.text, &c.item.when_label, c.icon.as_ref().map(|i| i.width)).hash(&mut h);
    }
    h.finish()
}

/// Solo los dígitos del reloj, en su geometría de siempre (grande
/// en dos líneas sin notificaciones, pequeño con ellas), desplazados
/// `dy` y con `color`. Sirve para la máscara de glifos del cristal
/// (blanco: se lee su alfa) y para el reloj sólido de reserva.
fn draw_clock_only(fb: &mut Framebuffer, cards: bool, dy: f32, color: u32) -> f32 {
    let (w, h) = (fb.width as i32, fb.height as i32);
    let (clock, _) = host_clock();
    if !cards {
        let fit = (h as f32 / density() / 640.0).min(w as f32 / density() / 320.0).min(1.0);
        let size = 157.5 * density() * fit;
        let cap = size * 0.711;
        let top = h as f32 * 0.3605;
        let line = 122.0 * density() * fit;
        for (i, pair) in clock.split(':').enumerate() {
            let _family = FamilyScope::new(STOROPIA);
            let wide: f32 = pair.chars().map(|ch| clock_glyph(ch, 0.0, 0.0, size).1).sum();
            draw_clock(fb, pair, (w as f32 - wide) / 2.0, top + cap + line * i as f32 + dy, size, color);
        }
        0.0
    } else {
        let size = 86.5 * density();
        draw_clock(fb, &clock, dp(26.0) as f32, dp(130.0) as f32 + dy, size, color)
    }
}

/// Máscara de cobertura de los glifos del reloj (alfa del texto
/// renderizado), cacheada por hora/tamaño: el cristal de la fuente
/// vive dentro de esta forma, no en un rectángulo detrás.
fn clock_mask(width: usize, height: usize, cards: bool) -> Vec<u8> {
    thread_local! {
        static MASK: std::cell::RefCell<(u64, Vec<u8>)> = const { std::cell::RefCell::new((0, Vec::new())) };
    }
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (host_clock().0, cards, width, height, density().to_bits()).hash(&mut hasher);
    let key = hasher.finish();
    MASK.with(|m| {
        let mut m = m.borrow_mut();
        if m.0 != key || m.1.len() != width * height {
            let mut layer = Framebuffer::new(width, height, 0);
            draw_clock_only(&mut layer, cards, 0.0, 0xffff_ffff);
            *m = (key, layer.pixels.iter().map(|p| (p >> 24) as u8).collect());
        }
        m.1.clone()
    })
}

/// Lo que sube y se desvanece con el dedo: tarjetas, candado y aviso.
/// El reloj va aparte (cristal en la fuente, orden de Raúl
/// 2026-12-28), compuesto en `render_keyguard` tras esta capa.
fn draw_content(fb: &mut Framebuffer, state: &StatusBarState, cards: &[LockCard], hint: bool, c: &Palette) {
    let (w, h) = (fb.width as i32, fb.height as i32);
    let date = spanish_date();
    if cards.is_empty() {
        // Fecha bajo el reloj grande, en su sitio de siempre.
        let fit = (h as f32 / density() / 640.0).min(w as f32 / density() / 320.0).min(1.0);
        let size = 157.5 * density() * fit;
        let cap = size * 0.711;
        let top = h as f32 * 0.3605;
        let line = 122.0 * density() * fit;
        centred(fb, (top + line + cap + 45.0 * density() * fit) as i32, &date, sp(16.0), c);
    } else {
        // Ancho del reloj pequeño para colocar la fecha a su lado,
        // sin dibujarlo aquí.
        let wide = {
            let _family = FamilyScope::new(STOROPIA);
            host_clock().0.chars().map(|ch| clock_glyph(ch, 0.0, 0.0, 86.5 * density()).1).sum::<f32>()
        };
        let shadow = TextShadow { radius: 2.0 * density(), dx: 0.0, dy: 0.0, color: c.shadow };
        let ds = sp(16.0);
        draw_text_shadowed(fb, (0, 0, w, h), dp(26.0) + wide as i32 + dp(16.0), dp(99.0) - line_height(ds) / 2, &date, ds, false, c.text, shadow);
        let rects = card_rects(w, h, cards.len());
        for (i, (r, card)) in rects.iter().zip(cards).enumerate() {
            draw_card(fb, *r, i == 0, i + 1 == rects.len(), card, c);
        }
        let rest = cards.len() - rects.len();
        if rest > 0 {
            let y = rects.last().map_or(dp(CARDS_TOP_DP), |r| r.1 + r.3 + dp(6.0));
            let r = (dp(16.0), y, dp(48.0), dp(48.0));
            round_rect(fb, r, dp(24.0), dp(24.0), r.0 + r.2, c.card);
            let (s, ts) = (format!("+{rest}"), sp(14.0));
            draw_text(fb, r, r.0 + (r.2 - measure_text(&s, ts, false)) / 2, r.1 + (r.3 - line_height(ts)) / 2, &s, ts, false, c.card_text);
        }
    }
    let lock = dp(24.0) as f32;
    draw_padlock(fb, (w as f32 - lock) / 2.0, (h - dp(79.0)) as f32 - lock / 2.0, lock, c.clock);
    let line = if hint {
        Some("Desliza hacia arriba para abrir".to_string())
    } else if state.battery_unknown {
        None
    } else if state.charging {
        Some(if state.battery_percent >= 100 { "Cargado".into() } else { format!("{} % • Cargando", state.battery_percent) })
    } else if state.battery_percent < 15 {
        Some(format!("{} % • Conecta el cargador", state.battery_percent))
    } else {
        None
    };
    if let Some(t) = line { centred(fb, h - dp(55.0), &t, sp(14.0), c); }
}

/// El bloqueo escribe siempre con la letra de Android 17, aunque la app de
/// debajo sea de Android 2.0; al acabar deja la que hubiera.
pub(super) struct ModernText(bool);
impl ModernText {
    pub(super) fn on() -> ModernText {
        let was = modern();
        set_modern(true);
        ModernText(was)
    }
}
impl Drop for ModernText { fn drop(&mut self) { set_modern(self.0); } }

/// Barra de estado encima de la app de bloqueo: el fondo de pantalla sigue
/// por detrás, con los iconos de Android 17. Si la ventana pide un color
/// opaco (`setStatusBarColor`), va ese.
pub fn draw_lock_bar(fb: &mut Framebuffer, state: &StatusBarState, dark: bool, color: u32) {
    let _text = ModernText::on();
    let (w, bar_h) = (fb.width as i32, status_bar_h());
    let solid = color >> 24 == 0xff;
    let luma = ((color >> 16 & 255) * 299 + (color >> 8 & 255) * 587 + (color & 255) * 114) / 1000;
    let dark = if solid { luma < 150 } else { dark };
    if solid {
        // Lo tapa entero.
    } else if fb.recorded() {
        let mut wall = wallpaper_screen(fb.width, fb.height, true, 0);
        wall.settle();
        fb.begin_layer();
        fb.place(&wall, (0.0, 0.0), 1.0);
        fb.end_layer([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], (0, 0, w, bar_h), (0, 0, w, bar_h), 1.0);
    } else {
        super::wallpaper_top(fb, bar_h.max(0) as usize);
    }
    // Sin velo sobre la barra: el fondo se ve tal cual (Raul v98).
    if solid { fb.fill_rect(0, 0, w, bar_h, color); }
    // Sobre el fondo de pantalla, la tinta que se lea; no la del tema.
    let ink = if !solid && !fb.recorded() { super::systemui17::ink_over(fb, (0, 0, w, bar_h)).0 } else if dark { DARK.text } else { LIGHT.text };
    let size = sp(14.0);
    draw_text(fb, (0, 0, w, bar_h), dp(STATUS_BAR_EDGE_DP), (bar_h - line_height(size)) / 2 + dp(STATUS_BAR_DROP_DP), &host_clock().0, size, true, ink);
    draw_status_icons(fb, state, ink);
}

/// Pinta la pantalla de bloqueo completa.
pub fn render_keyguard(width: usize, height: usize, kg: &Keyguard, state: &StatusBarState, cards: &[LockCard], dark: bool) -> Framebuffer {
    let _text = ModernText::on();
    let c = if dark { &DARK } else { &LIGHT };
    let plain = if dark { 0xff00_0000 } else { 0xffff_ffff };
    let mut fb = if crate::record::recording() {
        wallpaper_screen(width, height, true, plain)
    } else {
        let mut pixels = Vec::with_capacity(width * height);
        if !wallpaper_frame(width, height, &mut pixels) { pixels.resize(width * height, plain); }
        Framebuffer { width, height, pixels, rec: None }
    };
    let (w, h) = (width as i32, height as i32);
    // El contenido se pinta una vez, transparente; al arrastrar solo se mueve.
    thread_local! {
        static LAYER: std::cell::RefCell<(u64, Vec<u32>)> = const { std::cell::RefCell::new((0, Vec::new())) };
    }
    let lift = kg.lift() as f32;
    let shown = (1.0 - lift / (UNLOCK_DP * density()) * 1.3).clamp(0.0, 1.0);
    let alpha = (shown * 255.0).round() as u32;
    let faded = |argb: u32| (argb & 0x00ff_ffff) | ((argb >> 24) * alpha / 255) << 24;
    fb.fill_rect(0, 0, w, h, faded(c.veil));
    let hint = kg.hint_visible();
    let key = layer_key(state, cards, dark, hint, width, height);
    if fb.recorded() {
        // Anotado también una vez: el motor se queda con la capa ya dibujada.
        thread_local! { static CONTENT: std::cell::RefCell<Option<(u64, Framebuffer)>> = const { std::cell::RefCell::new(None) }; }
        CONTENT.with_borrow_mut(|l| {
            if l.as_ref().is_none_or(|l| l.0 != key) {
                let mut layer = Framebuffer::screen(width, height, 0);
                draw_content(&mut layer, state, cards, hint, c);
                layer.seal();
                *l = Some((key, layer));
            }
            if let Some((_, layer)) = l { fb.place(layer, (0.0, -(lift / 3.0).floor()), alpha as f32 / 255.0); }
        });
    } else { LAYER.with(|l| {
        let mut l = l.borrow_mut();
        if l.0 != key || l.1.len() != width * height {
            let mut layer = Framebuffer::new(width, height, 0);
            draw_content(&mut layer, state, cards, hint, c);
            *l = (key, layer.pixels);
        }
        let up = (lift / 3.0) as usize;
        let mut row = vec![0u32; width];
        for y in 0..height.saturating_sub(up) {
            let from = &l.1[(y + up) * width..(y + up + 1) * width];
            if alpha == 255 {
                fb.blend_span(0, y, from);
            } else if alpha > 0 {
                row.iter_mut().zip(from).for_each(|(d, s)| *d = faded(*s));
                fb.blend_span(0, y, &row);
            }
        }
    }); }
    // Reloj con Liquid Glass en la fuente (orden de Raúl
    // 2026-12-28): cristal dentro de la forma de los glifos, con su
    // máscara real, subiendo y desvaneciéndose con el dedo como el
    // resto del contenido. Sin cristal (off/grabación), dígitos
    // sólidos de siempre, sin fingir el efecto.
    let up = (lift / 3.0) as usize;
    let tint = (c.clock & 0x00ff_ffff) | 0xff00_0000;
    let mask = clock_mask(width, height, !cards.is_empty());
    if !crate::liquid::composite_lock_clock(&mut fb, &mask, up, shown, tint) {
        draw_clock_only(&mut fb, !cards.is_empty(), -(lift / 3.0), faded(c.clock));
    }
    draw_lock_status(&mut fb, state, c.text);
    // Tirador del gesto de inicio con Liquid Glass (orden de Raúl
    // 2026-12-28): la píldora refracta el fondo en vez de ser una
    // barra sólida. Sin cristal, la píldora sólida de siempre.
    let (pw, ph) = (dp(108.0), dp(4.0));
    let pill = ((w - pw) / 2, h - dp(14.0), pw, ph);
    if !crate::liquid::composite_lock_handle(&mut fb, pill) {
        round_rect(&mut fb, pill, ph / 2, ph / 2, pill.0 + pw, if dark { 0xffec_ecec } else { 0xff30_323b });
    }
    fb
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: i32 = 720;
    const H: i32 = 1560;

    fn card(title: &str) -> LockCard {
        let item = NotificationItem {
            app_label: "Mensajes".into(), title: title.into(), text: "Nos vemos a las ocho".into(),
            ticker: String::new(), when_label: "02:11".into(), ongoing: false,
        };
        LockCard { item, icon: None }
    }

    fn dump(fb: &Framebuffer, name: &str) {
        if let Ok(dir) = std::env::var("A2_KEYGUARD_DUMP") {
            std::fs::write(format!("{dir}/{name}.png"), fb.to_png()).unwrap();
        }
    }

    #[test]
    fn swipe_up_unlocks_and_a_short_drag_comes_back() {
        set_density(2.0);
        let mut kg = Keyguard::new();
        kg.touch(0, 360, 1300, W, H, 0);
        assert_eq!(kg.touch(1, 360, 1200, W, H, 0), KeyguardEvent::None);
        assert_eq!(kg.lift(), 100);
        // Lento y corto: vuelve a su sitio.
        kg.drag.as_mut().unwrap().since = Instant::now() - Duration::from_secs(2);
        assert_eq!(kg.touch(2, 360, 1200, W, H, 0), KeyguardEvent::None);
        assert!(!kg.hint_visible());
        std::thread::sleep(SPRING);
        assert_eq!(kg.lift(), 0);
        // Hacia abajo no hace nada.
        kg.touch(0, 360, 600, W, H, 0);
        assert_eq!(kg.touch(1, 360, 1400, W, H, 0), KeyguardEvent::None);
        assert_eq!(kg.lift(), 0);
        kg.touch(2, 360, 1400, W, H, 0);
        // Largo: desbloquea sin soltar. Corto pero rápido: al soltar.
        kg.touch(0, 360, 1300, W, H, 0);
        assert_eq!(kg.touch(1, 360, 1000, W, H, 0), KeyguardEvent::Unlock);
        kg.touch(0, 360, 1300, W, H, 0);
        assert_eq!(kg.touch(2, 360, 1200, W, H, 0), KeyguardEvent::Unlock);
    }

    #[test]
    fn taps_open_cards_or_show_the_hint() {
        set_density(2.0);
        let mut kg = Keyguard::new();
        let r = card_rects(W, H, 2)[1];
        kg.touch(0, 300, r.1 + 20, W, H, 2);
        assert_eq!(kg.touch(2, 300, r.1 + 22, W, H, 2), KeyguardEvent::Open(1));
        assert!(!kg.hint_visible());
        kg.touch(0, 300, 1200, W, H, 2);
        assert_eq!(kg.touch(2, 300, 1200, W, H, 2), KeyguardEvent::None);
        assert!(kg.hint_visible());
        // Con muchas, ninguna tapa el candado.
        let many = card_rects(W, H, 40);
        assert!(!many.is_empty() && many.iter().all(|r| r.1 + r.3 + dp(54.0) < H - dp(91.0)));
        assert!(card_rects(240, 200, 5).is_empty());
    }

    #[test]
    fn both_themes_paint_and_keep_the_app_font() {
        let _turn = crate::profile_turn();
        set_density(2.0);
        let was = modern();
        let state = StatusBarState { battery_percent: 64, ..StatusBarState::default() };
        let charging = StatusBarState { charging: true, ..state };
        let cards: Vec<LockCard> = ["Ana", "Trabajo", "Recordatorio"].map(card).into();
        let (w, h) = (W as usize, H as usize);
        let luma = |fb: &Framebuffer, x: usize, y: usize| { let p = fb.pixels[y * w + x]; (p >> 16 & 255) + (p >> 8 & 255) + (p & 255) };
        for dark in [true, false] {
            let name = if dark { "oscuro" } else { "claro" };
            let mut kg = Keyguard::new();
            dump(&render_keyguard(w, h, &kg, &state, &[], dark), &format!("{name}-1"));
            let fb = render_keyguard(w, h, &kg, &charging, &cards, dark);
            dump(&fb, &format!("{name}-2"));
            let r = card_rects(W, H, 3)[0];
            assert_eq!(luma(&fb, 360, (r.1 + 4) as usize) < 200, dark, "tarjeta {name}");
            assert!(fb.pixels.iter().all(|p| p >> 24 == 255));
            assert_ne!(kg.frame_key(&state, &[], dark, w, h), kg.frame_key(&state, &cards, dark, w, h));
            kg.touch(0, 360, 1300, W, H, 3);
            kg.touch(1, 360, 1190, W, H, 3);
            dump(&render_keyguard(w, h, &kg, &charging, &cards, dark), &format!("{name}-3"));
        }
        let kg = Keyguard::new();
        assert_ne!(kg.frame_key(&state, &[], true, w, h), kg.frame_key(&state, &[], false, w, h));
        assert_eq!(modern(), was);
        // Pantallas pequeñas: no se sale de los límites.
        set_density(1.0);
        render_keyguard(240, 320, &kg, &charging, &cards, false);
        render_keyguard(320, 480, &kg, &state, &[], true);
        set_density(2.0);
    }

    /// Los iconos son los mismos en el bloqueo y en la barra de estado, también
    /// cargando y casi vacía.
    #[test]
    fn same_icons_everywhere() {
        let _turn = crate::profile_turn();
        set_density(2.0);
        let _text = ModernText::on();
        // Ancho de sobra: con 360 el final de la hora entraba en el recorte
        // de los iconos y la prueba fallaba según qué hora fuera.
        let (w, bg) = (720usize, 0xff00_0000u32);
        let h = status_bar_h() as usize;
        let mut sheet = Vec::new();
        for (battery_percent, charging, fill) in [(75, false, 0xffff_ffff), (40, true, 0xff1e_cb4f), (8, false, 0xffd9_3025)] {
            let state = StatusBarState { battery_percent, charging, ..StatusBarState::default() };
            let mut lock = Framebuffer::new(w, h, bg);
            draw_status_icons(&mut lock, &state, 0xffff_ffff);
            let mut bar = Framebuffer::new(w, h, bg);
            draw_status_bar_17(&mut bar, w as i32, &[], &state);
            let icons = |fb: &Framebuffer, right: i32| -> Vec<u32> {
                let (left, right) = ((right - dp(90.0)) as usize, right as usize);
                (0..h).flat_map(|y| fb.pixels[y * w + left..y * w + right].to_vec()).collect()
            };
            let one = icons(&lock, w as i32 - dp(STATUS_BAR_EDGE_DP));
            assert_eq!(one, icons(&bar, w as i32 - dp(STATUS_BAR_EDGE_DP)), "{battery_percent} % cargando={charging}");
            assert!(one.contains(&fill), "{battery_percent} %: falta su color");
            sheet.extend(bar.pixels);
        }
        if let Some(out) = std::env::var_os("A2_BATTERY_SHEET") {
            let mut ppm = format!("P6 {w} {} 255\n", h * 3).into_bytes();
            for p in sheet { ppm.extend([(p >> 16) as u8, (p >> 8) as u8, p as u8]); }
            std::fs::write(out, ppm).unwrap();
        }
    }
}
