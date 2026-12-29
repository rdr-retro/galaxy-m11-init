//! Android 17 SystemUI bars (status bar + 3-button navigation bar),
//! replacing the Android 2.0 ones.
//!
//! The glyphs are the original AOSP vector drawables from
//! `platform/frameworks/base` branch `android17-qpr2-release`
//! (Apache License 2.0, The Android Open Source Project):
//! - packages/SystemUI/res/drawable/ic_sysbar_back.xml / ic_sysbar_home.xml
//! - core/res/res/drawable/ic_menu_moreoverflow_material.xml (MENU key)
//! - packages/SettingsLib/res/drawable/ic_mobile_4_4_bar.xml
//! - packages/SystemUI/res/drawable/battery_unified_frame.xml
//!   (+ values battery_unified_frame_path_string)
//!
//! Sizes follow AOSP dimens: navigation_bar_height 48dp, status bar
//! icons 20dp viewport, clock on the left. Like edge-to-edge Android
//! 15+, the bars take the colour of the app content next to them and
//! pick dark or light icons for contrast.

use super::*;

// ---- AOSP path data (verbatim) ----

const SYSBAR_BACK: &str = "M15.5417 1.66669C15.1833 1.66669 14.8417 1.76669 14.5333 1.94169L3.21667 8.74169C2.775 9.00002 2.5 9.48335 2.5 10C2.5 10.5167 2.775 11 3.21667 11.2584L14.5333 18.05C14.8417 18.2334 15.1833 18.325 15.5417 18.325C16.625 18.325 17.5 17.45 17.5 16.3667V3.62502C17.5 2.54169 16.625 1.66669 15.5417 1.66669Z";
const SYSBAR_HOME: &str = "M10.0001 18.3334C5.40008 18.3334 1.66675 14.6 1.66675 10C1.66675 5.40002 5.40008 1.66669 10.0001 1.66669C14.6001 1.66669 18.3334 5.40002 18.3334 10C18.3334 14.6 14.6001 18.3334 10.0001 18.3334Z";
const MENU_OVERFLOW: &str = "M12,8c1.1,0 2,-0.9 2,-2s-0.9,-2 -2,-2c-1.1,0 -2,0.9 -2,2S10.9,8 12,8zM12,10c-1.1,0 -2,0.9 -2,2s0.9,2 2,2c1.1,0 2,-0.9 2,-2S13.1,10 12,10zM12,16c-1.1,0 -2,0.9 -2,2s0.9,2 2,2c1.1,0 2,-0.9 2,-2S13.1,16 12,16z";

/// ic_mobile_4_4_bar: four bars, 16x12 viewport (drawn 17x12dp).
pub(super) const MOBILE_BARS: [&str; 4] = [
    "M1.249,7C1.939,7 2.499,7.56 2.499,8.25L2.499,10.75C2.499,11.44 1.939,12 1.249,12C0.559,12 -0.001,11.44 -0.001,10.75L-0.001,8.25C-0.001,7.56 0.559,7 1.249,7Z",
    "M5.749,4.5C6.439,4.5 6.999,5.06 6.999,5.75L6.999,10.75C6.999,11.44 6.439,12 5.749,12C5.059,12 4.499,11.44 4.499,10.75L4.499,5.75C4.499,5.06 5.059,4.5 5.749,4.5Z",
    "M10.249,2C10.939,2 11.499,2.56 11.499,3.25L11.499,10.75C11.499,11.44 10.939,12 10.249,12C9.559,12 8.999,11.44 8.999,10.75L8.999,3.25C8.999,2.56 9.559,2 10.249,2Z",
    "M14.749,0C15.439,0 15.999,0.56 15.999,1.25L15.999,10.75C15.999,11.44 15.439,12 14.749,12C14.059,12 13.499,11.44 13.499,10.75L13.499,1.25C13.499,0.56 14.059,0 14.749,0Z",
];

/// battery_unified_frame (24x14 viewport): body outline and cap. The
/// AOSP drawable keeps the cap at x=0 and SystemUI mirrors it; here it
/// is mirrored when drawn so the cap sits on the right.
#[cfg(test)]
const BATTERY_BODY: &str = "M2.75,3C2.75,1.757 3.757,0.75 5,0.75H20C21.795,0.75 23.25,2.205 23.25,4V10C23.25,11.795 21.795,13.25 20,13.25H5C3.757,13.25 2.75,12.243 2.75,11V3Z";

/// AOSP status_bar_height on devices with a camera cutout like the
/// Galaxy M11 (the 24dp default plus the cutout inset). Raúl,
/// 2026-12-25: 28dp → 30dp para bajar un poco más el contenido de la
/// barra sin que toque el borde inferior.
pub const STATUS_BAR_17_DP: i32 = 30;
/// Franja de gestos de abajo: no reserva sitio, flota sobre la app.
pub const NAV_BAR_17_DP: i32 = 24;

// ---- SVG path data -> PathData ----

/// Parse SVG/VectorDrawable `pathData` (M L H V C S Q T A Z, absolute
/// and relative, implicit repeats, compact numbers like "1.5.5").
pub fn parse_path_data(d: &str) -> PathData {
    let b = d.as_bytes();
    let mut i = 0usize;
    let mut cmds = Vec::new();
    let (mut cx, mut cy, mut sx, mut sy) = (0f32, 0f32, 0f32, 0f32);
    // Last control point for S/T reflection.
    let mut last_c: Option<(f32, f32)> = None;
    let mut last_q: Option<(f32, f32)> = None;
    let mut cmd = b'M';
    let skip = |i: &mut usize| {
        while *i < b.len() && (b[*i] == b' ' || b[*i] == b',' || b[*i] == b'\n' || b[*i] == b'\t' || b[*i] == b'\r') {
            *i += 1;
        }
    };
    let num = |i: &mut usize| -> Option<f32> {
        skip(i);
        let start = *i;
        if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
            *i += 1;
        }
        let mut dot = false;
        while *i < b.len() && (b[*i].is_ascii_digit() || (b[*i] == b'.' && !dot)) {
            if b[*i] == b'.' {
                dot = true;
            }
            *i += 1;
        }
        if *i < b.len() && (b[*i] == b'e' || b[*i] == b'E') {
            *i += 1;
            if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
                *i += 1;
            }
            while *i < b.len() && b[*i].is_ascii_digit() {
                *i += 1;
            }
        }
        d.get(start..*i).and_then(|s| s.parse().ok())
    };
    let flag = |i: &mut usize| -> Option<bool> {
        skip(i);
        let v = *b.get(*i)?;
        *i += 1;
        Some(v == b'1')
    };
    loop {
        skip(&mut i);
        if i >= b.len() {
            break;
        }
        if b[i].is_ascii_alphabetic() {
            cmd = b[i];
            i += 1;
            if cmd == b'Z' || cmd == b'z' {
                cmds.push(PathCmd::Close);
                cx = sx;
                cy = sy;
                last_c = None;
                last_q = None;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        let before = i;
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let (Some(x), Some(y)) = (num(&mut i), num(&mut i)) else { break };
                cx = ox + x;
                cy = oy + y;
                sx = cx;
                sy = cy;
                cmds.push(PathCmd::Move(cx, cy));
                // Further pairs are implicit line-tos.
                cmd = if rel { b'l' } else { b'L' };
                last_c = None;
                last_q = None;
            }
            b'L' => {
                let (Some(x), Some(y)) = (num(&mut i), num(&mut i)) else { break };
                cx = ox + x;
                cy = oy + y;
                cmds.push(PathCmd::Line(cx, cy));
                last_c = None;
                last_q = None;
            }
            b'H' => {
                let Some(x) = num(&mut i) else { break };
                cx = ox + x;
                cmds.push(PathCmd::Line(cx, cy));
                last_c = None;
                last_q = None;
            }
            b'V' => {
                let Some(y) = num(&mut i) else { break };
                cy = (if rel { cy } else { 0.0 }) + y;
                cmds.push(PathCmd::Line(cx, cy));
                last_c = None;
                last_q = None;
            }
            b'C' => {
                let v: Vec<f32> = (0..6).filter_map(|_| num(&mut i)).collect();
                if v.len() < 6 {
                    break;
                }
                let (x1, y1, x2, y2, x, y) = (ox + v[0], oy + v[1], ox + v[2], oy + v[3], ox + v[4], oy + v[5]);
                cmds.push(PathCmd::Cubic(x1, y1, x2, y2, x, y));
                last_c = Some((x2, y2));
                last_q = None;
                cx = x;
                cy = y;
            }
            b'S' => {
                let v: Vec<f32> = (0..4).filter_map(|_| num(&mut i)).collect();
                if v.len() < 4 {
                    break;
                }
                let (x1, y1) = match last_c {
                    Some((px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                    None => (cx, cy),
                };
                let (x2, y2, x, y) = (ox + v[0], oy + v[1], ox + v[2], oy + v[3]);
                cmds.push(PathCmd::Cubic(x1, y1, x2, y2, x, y));
                last_c = Some((x2, y2));
                last_q = None;
                cx = x;
                cy = y;
            }
            b'Q' => {
                let v: Vec<f32> = (0..4).filter_map(|_| num(&mut i)).collect();
                if v.len() < 4 {
                    break;
                }
                let (x1, y1, x, y) = (ox + v[0], oy + v[1], ox + v[2], oy + v[3]);
                cmds.push(PathCmd::Quad(x1, y1, x, y));
                last_q = Some((x1, y1));
                last_c = None;
                cx = x;
                cy = y;
            }
            b'T' => {
                let (Some(x), Some(y)) = (num(&mut i), num(&mut i)) else { break };
                let (x1, y1) = match last_q {
                    Some((px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                    None => (cx, cy),
                };
                let (x, y) = (ox + x, oy + y);
                cmds.push(PathCmd::Quad(x1, y1, x, y));
                last_q = Some((x1, y1));
                last_c = None;
                cx = x;
                cy = y;
            }
            b'A' => {
                let (Some(rx), Some(ry), Some(rot)) = (num(&mut i), num(&mut i), num(&mut i)) else { break };
                let (Some(large), Some(sweep)) = (flag(&mut i), flag(&mut i)) else { break };
                let (Some(x), Some(y)) = (num(&mut i), num(&mut i)) else { break };
                let (x, y) = (ox + x, oy + y);
                arc_to(&mut cmds, (cx, cy), (rx, ry), rot, large, sweep, (x, y));
                cx = x;
                cy = y;
                last_c = None;
                last_q = None;
            }
            _ => break,
        }
        if i == before {
            break;
        }
    }
    PathData { cmds, fill_type: FillType::Winding }
}

/// SVG elliptical arc (endpoint form) as cubic Béziers.
fn arc_to(cmds: &mut Vec<PathCmd>, p0: (f32, f32), r: (f32, f32), rot_deg: f32, large: bool, sweep: bool, p1: (f32, f32)) {
    let (mut rx, mut ry) = (r.0.abs(), r.1.abs());
    if rx == 0.0 || ry == 0.0 || p0 == p1 {
        cmds.push(PathCmd::Line(p1.0, p1.1));
        return;
    }
    let phi = rot_deg.to_radians();
    let (cphi, sphi) = (phi.cos(), phi.sin());
    let dx = (p0.0 - p1.0) / 2.0;
    let dy = (p0.1 - p1.1) / 2.0;
    let x1p = cphi * dx + sphi * dy;
    let y1p = -sphi * dx + cphi * dy;
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = (num / den).max(0.0).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1p / ry;
    let cyp = -coef * ry * x1p / rx;
    let cx = cphi * cxp - sphi * cyp + (p0.0 + p1.0) / 2.0;
    let cy = sphi * cxp + cphi * cyp + (p0.1 + p1.1) / 2.0;
    let ang = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let a = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        a
    };
    let t1 = ang(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dt = ang((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
    if !sweep && dt > 0.0 {
        dt -= std::f32::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f32::consts::TAU;
    }
    let segs = (dt.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let step = dt / segs as f32;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let pt = |t: f32| {
        let (ct, st) = (t.cos(), t.sin());
        (cx + rx * ct * cphi - ry * st * sphi, cy + rx * ct * sphi + ry * st * cphi)
    };
    let dpt = |t: f32| {
        let (ct, st) = (t.cos(), t.sin());
        (-rx * st * cphi - ry * ct * sphi, -rx * st * sphi + ry * ct * cphi)
    };
    let mut t = t1;
    for _ in 0..segs {
        let (a, b) = (pt(t), pt(t + step));
        let (da, db) = (dpt(t), dpt(t + step));
        cmds.push(PathCmd::Cubic(a.0 + k * da.0, a.1 + k * da.1, b.0 - k * db.0, b.1 - k * db.1, b.0, b.1));
        t += step;
    }
}

/// Fill AOSP vector paths (viewport `vw`x`vh`) into `fb` at
/// (x, y, w, h); `mirror` flips horizontally (autoMirrored drawables).
pub fn draw_vector(fb: &mut Framebuffer, paths: &[(&str, u32)], vw: f32, vh: f32, rect: (f32, f32, f32, f32), mirror: bool) {
    // Los iconos de las barras son los mismos en cada fotograma: se
    // rasterizan una vez por tamaño, color y posición subpíxel.
    type Key = (Vec<(String, u32)>, [u32; 6], bool);
    const MAX_SIDE: f32 = 256.0;
    thread_local! {
        static ICONS: std::cell::RefCell<std::collections::VecDeque<(Key, GuiImage)>> =
            const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
    }
    let (x, y, w, h) = rect;
    if !(w > 0.0 && h > 0.0 && w <= MAX_SIDE && h <= MAX_SIDE) {
        return raster_vector(fb, paths, vw, vh, rect, mirror);
    }
    const PAD: f32 = 2.0;
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let dims = [vw, vh, fx, fy, w, h].map(f32::to_bits);
    ICONS.with(|icons| {
        let mut icons = icons.borrow_mut();
        let found = icons.iter().position(|((p, d, m), _)| {
            *d == dims && *m == mirror && p.len() == paths.len()
                && p.iter().zip(paths).all(|(a, b)| a.1 == b.1 && a.0 == b.0)
        });
        let at = found.unwrap_or_else(|| {
            let mut layer = Framebuffer::new((w + fx + 2.0 * PAD).ceil() as usize, (h + fy + 2.0 * PAD).ceil() as usize, 0);
            raster_vector(&mut layer, paths, vw, vh, (fx + PAD, fy + PAD, w, h), mirror);
            let icon = GuiImage { width: layer.width, height: layer.height, pixels: layer.pixels, nine_patch: false, shape: None };
            if icons.len() >= 64 {
                icons.pop_front();
            }
            icons.push_back(((paths.iter().map(|(d, c)| (d.to_string(), *c)).collect(), dims, mirror), icon));
            icons.len() - 1
        });
        let icon = &icons[at].1;
        let full = (0, 0, fb.width as i32, fb.height as i32);
        icon.blit(fb, full, (ix - PAD) as i32, (iy - PAD) as i32, icon.width as i32, icon.height as i32);
    });
}

fn raster_vector(fb: &mut Framebuffer, paths: &[(&str, u32)], vw: f32, vh: f32, rect: (f32, f32, f32, f32), mirror: bool) {
    let (x, y, w, h) = rect;
    let at = ((x - 2.0).floor() as i32, (y - 2.0).floor() as i32, w.ceil() as i32 + 5, h.ceil() as i32 + 5);
    let id = crate::record::key(&(paths, [vw, vh, x - at.0 as f32, y - at.1 as f32, w, h].map(f32::to_bits), mirror));
    fb.picture(id, at, |img, dx, dy| {
        let mut canvas = Canvas2D::new();
        if mirror {
            canvas.translate(x + dx + w, y + dy);
            canvas.scale(-w / vw, h / vh);
        } else {
            canvas.translate(x + dx, y + dy);
            canvas.scale(w / vw, h / vh);
        }
        for (d, color) in paths {
            if d.is_empty() || color >> 24 == 0 {
                continue;
            }
            let path = parse_path_data(d);
            let paint = PaintData { color: *color, anti_alias: true, ..Default::default() };
            canvas.draw_path(img, &path, &paint);
        }
    });
}

/// Average colour of row `y` (the app content next to a bar) and
/// whether it is light (then the bar uses dark icons).
pub(crate) fn content_tone(fb: &mut Framebuffer, y: i32) -> (u32, bool) {
    let w = fb.width;
    if w == 0 || y < 0 || y as usize >= fb.height {
        return (0xff00_0000, false);
    }
    let n = w.min(64);
    let row = fb.probe_row(y as usize, n);
    let (mut r, mut g, mut b) = (0u64, 0u64, 0u64);
    for p in row {
        r += ((p >> 16) & 0xff) as u64;
        g += ((p >> 8) & 0xff) as u64;
        b += (p & 0xff) as u64;
    }
    let (r, g, b) = ((r / n as u64) as u32, (g / n as u64) as u32, (b / n as u64) as u32);
    let luma = (r * 299 + g * 587 + b * 114) / 1000;
    (0xff00_0000 | (r << 16) | (g << 8) | b, luma > 150)
}

fn with_alpha(color: u32, a: u32) -> u32 {
    (color & 0x00ff_ffff) | (a.min(255) << 24)
}

/// Android 17 status bar: clock (and notification icons) on the left,
/// wifi, mobile signal and the unified battery on the right.
pub fn draw_status_bar_17(fb: &mut Framebuffer, width: i32, notifications: &[NotificationItem], state: &StatusBarState) {
    draw_status_bar_17_inner(fb, width, notifications, state, 0);
}

/// La barra normal mientras la cortina empieza a taparla: solo se pinta
/// lo que el cristal aún no cubre y los iconos se desvanecen. Los de la
/// cortina son parte de su contenido y bajan con él, en una sola pieza
/// (orden de Raúl 2026-12-29: no pueden ir por libre).
pub fn draw_status_bar_17_glass(fb: &mut Framebuffer, width: i32, notifications: &[NotificationItem], state: &StatusBarState, reveal: i32) {
    draw_status_bar_17_inner(fb, width, notifications, state, reveal);
}

/// Desplazamiento del contenido de la cortina según el recorrido
/// (orden de Raúl 2026-12-28, como en iOS): todo —botones, brillo,
/// notificaciones— empieza desplazado hacia arriba, recortado por
/// arriba al inicio del gesto, y baja con el dedo hasta su
/// posición normal abajo del todo (offset 0). Al subirla, sube.
/// Viaja a un tercio del recorrido restante (parallax tipo iOS): el
/// borde del panel sigue al dedo 1:1 y el contenido se asienta
/// sin salto al llegar.
pub fn shade_content_offset(reveal: i32, shade_h: i32) -> i32 {
    -((shade_h - reveal).max(0) / 3)
}

fn draw_status_bar_17_inner(fb: &mut Framebuffer, width: i32, notifications: &[NotificationItem], state: &StatusBarState, covered: i32) {
    let bar_h = status_bar_h();
    let (bg, light) = content_tone(fb, bar_h);
    let ink = if light { 0xff1f_1f1f } else { 0xffff_ffff };
    let covered = covered.clamp(0, bar_h);
    if covered >= bar_h { return; }
    // Lo que el cristal aún no tapa: fondo normal.
    fb.fill_rect(0, covered, width, bar_h - covered, bg);
    let left = 255 * (bar_h - covered) / bar_h.max(1);
    draw_status_glyphs(fb, width, notifications, state, with_alpha(ink, left as u32), 0);
}

/// Hora, avisos, wifi, señal y batería, desplazados `dy`.
fn draw_status_glyphs(fb: &mut Framebuffer, width: i32, notifications: &[NotificationItem], state: &StatusBarState, ink: u32, dy: i32) {
    let bar_h = status_bar_h();
    if dy <= -bar_h { return; }
    // Clock, left, con el margen lateral común de la barra.
    let (clock, _) = host_clock();
    let size = sp(14.0);
    let x0 = dp(STATUS_BAR_EDGE_DP);
    let ty = (bar_h - line_height(size)) / 2 + dp(STATUS_BAR_DROP_DP) + dy;
    draw_text(fb, (0, dy, width, bar_h), x0, ty, &clock, size, true, ink);
    let mut x = x0 + measure_text(&clock, size, true) + dp(8.0);
    for n in notifications.iter().take(4) {
        draw_notification_icon(fb, x, (bar_h - dp(16.0)) / 2 + dp(STATUS_BAR_DROP_DP) + dy, dp(16.0), &n.app_label);
        x += dp(20.0);
    }
    // Los mismos iconos que en la pantalla de bloqueo.
    super::keyguard::draw_status_icons_dy(fb, state, ink, dy);
}

/// Android 17 three-button navigation bar: Back, Home and the
/// classic MENU key (overflow glyph); recents stay on long-press Home.
pub fn draw_nav_bar_17(fb: &mut Framebuffer, pressed: Option<NavButton>) {
    let width = fb.width as i32;
    let height = fb.height as i32;
    let bar_h = nav_bar_h();
    let top = height - bar_h;
    let (bg, light) = content_tone(fb, top - 1);
    fb.fill_rect(0, top, width, bar_h, bg);
    let ink = if light { 0xe61f_1f1f } else { 0xffff_ffff };
    let cy = top as f32 + bar_h as f32 / 2.0;
    let centre = |idx: i32| width as f32 * (2 * idx + 1) as f32 / 6.0;
    if let Some(btn) = pressed {
        let idx = match btn {
            NavButton::Back => 0,
            NavButton::Home => 1,
            NavButton::Menu => 2,
        };
        // Ripple (AOSP: light/dark 20% circle behind the key).
        fill_disc(fb, centre(idx), cy, dp(22.0) as f32, with_alpha(ink, 0x33));
    }
    let s = dp(20.0) as f32;
    draw_vector(fb, &[(SYSBAR_BACK, ink)], 20.0, 20.0, (centre(0) - s / 2.0, cy - s / 2.0, s, s), false);
    draw_vector(fb, &[(SYSBAR_HOME, ink)], 20.0, 20.0, (centre(1) - s / 2.0, cy - s / 2.0, s, s), false);
    let m = dp(24.0) as f32;
    draw_vector(fb, &[(MENU_OVERFLOW, ink)], 24.0, 24.0, (centre(2) - m / 2.0, cy - m / 2.0, m, m), false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_icons_match_direct_drawing() {
        let draw = |f: fn(&mut Framebuffer, &[(&str, u32)], f32, f32, (f32, f32, f32, f32), bool)| {
            let mut fb = Framebuffer::new(80, 80, 0xff33_6699);
            for color in [0xffff_ffff, 0xe61f_1f1f] {
                for x in [3.0, 30.5] {
                    f(&mut fb, &[(SYSBAR_HOME, color)], 20.0, 20.0, (x, 12.25, 40.0, 40.0), false);
                }
            }
            fb.pixels
        };
        draw(draw_vector);
        for (a, b) in draw(draw_vector).iter().zip(draw(raster_vector)) {
            for shift in [0, 8, 16, 24] {
                assert!((a >> shift & 0xff).abs_diff(b >> shift & 0xff) <= 2, "{a:08x} {b:08x}");
            }
        }
    }

    #[test]
    fn parses_aosp_path_commands() {
        let p = parse_path_data(SYSBAR_HOME);
        assert!(matches!(p.cmds[0], PathCmd::Move(_, _)));
        assert!(p.cmds.iter().filter(|c| matches!(c, PathCmd::Cubic(..))).count() == 4);
        assert!(matches!(p.cmds.last(), Some(PathCmd::Close)));
        // Relative + smooth cubic + compact numbers.
        let o = parse_path_data(MENU_OVERFLOW);
        assert_eq!(o.cmds.iter().filter(|c| matches!(c, PathCmd::Close)).count(), 3);
        let h = parse_path_data(BATTERY_BODY);
        assert!(h.cmds.iter().any(|c| matches!(c, PathCmd::Line(x, _) if (*x - 20.0).abs() < 1e-3)));
        let a = parse_path_data("M0,0 A5,5 0 0 1 10,0");
        assert!(a.cmds.iter().any(|c| matches!(c, PathCmd::Cubic(..))));
    }

    #[test]
    fn bars_paint_glyphs_with_contrast() {
        let mut fb = Framebuffer::new(360, 200, 0xfff4_f5f1);
        draw_nav_bar_17(&mut fb, None);
        let top = 200 - nav_bar_h();
        let dark = fb.pixels[(top as usize)..].iter().filter(|p| (**p & 0xff) < 0x80).count();
        assert!(dark > 50, "dark glyphs on a light app: {dark}");
        let mut fb = Framebuffer::new(360, 200, 0xff00_0000);
        draw_status_bar_17(&mut fb, 360, &[], &StatusBarState::default());
        let bar = status_bar_h() as usize * 360;
        let light = fb.pixels[..bar].iter().filter(|p| (**p & 0xff) > 0xc0).count();
        assert!(light > 50, "light clock/icons on a dark app: {light}");
    }

    #[test]
    fn glass_status_bar_has_no_opaque_seam() {
        set_density(2.0);
        // Cristal ya compuesto: degradado continuo barra+panel.
        let mut fb = Framebuffer::new(720, 400, 0xff20_3040);
        for y in 0..400usize {
            let v = 0x20 + (y / 4) as u32;
            for x in 0..720usize {
                fb.pixels[y * 720 + x] = 0xff00_0000 | (v << 16) | ((v + 16) << 8) | (v + 32);
            }
        }
        let before = fb.pixels.clone();
        let bar_h = status_bar_h();
        draw_status_bar_17_glass(&mut fb, 720, &[], &StatusBarState::default(), 400);
        // Sin franja opaca: la inmensa mayoría de la barra sigue
        // siendo el cristal de debajo (solo cambian los glifos) y
        // la fila del corte antiguo continúa el degradado.
        let changed = (0..bar_h as usize * 720).filter(|&i| fb.pixels[i] != before[i]).count();
        assert!(changed < bar_h as usize * 720 / 4, "glifos, no franja: {changed}");
        assert_eq!(fb.pixels[(bar_h as usize - 1) * 720 + 360], before[(bar_h as usize - 1) * 720 + 360]);
        assert_eq!(fb.pixels[bar_h as usize * 720 + 360], before[bar_h as usize * 720 + 360]);
        // Arrastre parcial: fondo normal solo bajo el reveal.
        let mut fb = Framebuffer::new(720, 400, 0xff20_3040);
        draw_status_bar_17_glass(&mut fb, 720, &[], &StatusBarState::default(), bar_h / 2);
        assert_eq!(fb.pixels[360], 0xff20_3040, "cristal intacto arriba");
    }

    #[test]
    fn shade_panel_reaches_the_bottom() {
        set_density(2.0);
        let mut fb = Framebuffer::new(720, 1280, 0xffff_ffff);
        draw_shade_17(&mut fb, 720, 1280, &[], &StatusBarState::default());
        // Última fila: panel, no velo ni fondo de la app.
        assert_eq!(fb.pixels[1279 * 720 + 10], SHADE_SCRIM);
        assert_eq!(fb.pixels[1279 * 720 + 709], SHADE_SCRIM);
    }

    #[test]
    fn shade_content_descends_to_its_normal_position() {
        set_density(2.0);
        let shade_h = 1464;
        // Abajo del todo: posición normal, sin desplazamiento.
        assert_eq!(shade_content_offset(shade_h, shade_h), 0);
        // A media bajada: todo desplazado hacia arriba.
        let medio = shade_content_offset(shade_h / 2, shade_h);
        assert!(medio < -200, "contenido a medio camino: {medio}");
        // Monótono con el dedo, sin saltos: cada píxel de
        // recorrido mueve el contenido como mucho 1 px.
        let mut prev = shade_content_offset(0, shade_h);
        for reveal in 1..=shade_h {
            let o = shade_content_offset(reveal, shade_h);
            assert!(o >= prev && o - prev <= 1, "salto en {reveal}: {prev} -> {o}");
            prev = o;
        }
        // Y dibujado: a media bajada los tiles no están en su
        // sitio final; abajo del todo, sí.
        let l = shade_layout(720, 0);
        let tile = l.tiles[0];
        // Centro final del brillo (x en el hueco entre tiles):
        // a media bajada el brillo aún va por encima de la barra.
        let mut fb = Framebuffer::new(720, 1560, 0xff00_0000);
        draw_shade_17_content(&mut fb, 720, shade_h, &[], &StatusBarState::default(), shade_h / 2);
        let centro_brillo = fb.pixels[((l.brightness.1 + l.brightness.3 / 2) as usize) * 720 + 360];
        assert_eq!(centro_brillo, 0xff00_0000, "brillo aún no en su sitio a media bajada");
        let mut fb = Framebuffer::new(720, 1560, 0xff00_0000);
        draw_shade_17_content(&mut fb, 720, shade_h, &[], &StatusBarState::default(), shade_h);
        let centro_final = fb.pixels[((tile.1 + tile.3 / 2) as usize) * 720 + (tile.0 + tile.2 / 2) as usize];
        assert_ne!(centro_final, 0xff00_0000, "tile en su sitio abajo del todo");
    }
}

// ======================================================================
// Android 17 notification shade + Quick Settings (swipe down)
// ======================================================================
//
// Original AOSP android17-qpr2-release icons (Apache 2.0):
// core/res/res/drawable/ic_qs_{bluetooth,flashlight,auto_rotate,airplane,
// battery_saver}.xml, packages/SystemUI/res/drawable/ic_location.xml,
// ic_qs_dnd_on.xml, ic_qs_footer_{power,settings}.xml, ic_brightness_full.xml.

pub(super) const QS_BLUETOOTH: &str = "M17.71,7.71L12,2h-1v7.59L6.41,5 5,6.41 10.59,12 5,17.59 6.41,19 11,14.41L11,22h1l5.71,-5.71 -4.3,-4.29 4.3,-4.29zM13,5.83l1.88,1.88L13,9.59L13,5.83zM14.88,16.29L13,18.17v-3.76l1.88,1.88z";
const QS_FLASHLIGHT: [&str; 2] = [
    "M18,2H6v6l2,3v11h8V11l2,-3L18,2zM16,4l0,1H8V4H16zM14,10.4V20h-4v-9.61l-2,-3V7h8l0,0.39L14,10.4z",
    "M12,14m-1.5,0a1.5,1.5 0,1 1,3 0a1.5,1.5 0,1 1,-3 0",
];
const QS_AUTO_ROTATE: &str = "M7.4,10.94H2.45V5.99l2,0.01v1.53l4.61,-4.61c0.64,-0.64 1.67,-0.66 2.29,-0.04l8.18,8.18h-2.83l-6.48,-6.48L5.86,8.95H7.4V10.94zM16.6,13.06l0.01,2h1.53l-4.36,4.36l-6.48,-6.48H4.46l8.19,8.19c0.62,0.62 1.65,0.6 2.29,-0.04l4.61,-4.61l0.01,0.01v1.530h1.99v-4.95H16.6z";
pub(super) const QS_AIRPLANE: &str = "M21,16v-2l-8-5V3.5C13,2.67,12.33,2,11.5,2S10,2.67,10,3.5V9l-8,5v2l8-2.5V19l-2,1.5V22l3.5-1l3.5,1v-1.5L13,19v-5.5L21,16z";
const QS_BATTERY_SAVER: [&str; 2] = [
    "M16.67,4H14.5V2h-5v2H7.33C6.6,4 6,4.6 6,5.33V15v5.67C6,21.4 6.6,22 7.33,22h9.33C17.4,22 18,21.4 18,20.67V15V5.33C18,4.6 17.4,4 16.67,4zM16,15v5H8v-5V6h8V15z",
    "M15,12l-2,0l0,-2l-2,0l0,2l-2,0l0,2l2,0l0,2l2,0l0,-2l2,0z",
];
const QS_LOCATION: &str = "M480,880q-14,0 -24,-8t-15,-21q-19,-56 -47.5,-105T314,631q-51,-66 -82.5,-126T200,360q0,-117 81.5,-198.5T480,80q117,0 198.5,81.5T760,360q0,91 -34.5,151.5T646,631q-54,72 -81.5,119.5T519,851q-5,14 -15.5,21.5T480,880ZM480,460q42,0 71,-29t29,-71q0,-42 -29,-71t-71,-29q-42,0 -71,29t-29,71q0,42 29,71t71,29Z";
const QS_DND: &str = "M320,520h320q17,0 28.5,-11.5T680,480q0,-17 -11.5,-28.5T640,440L320,440q-17,0 -28.5,11.5T280,480q0,17 11.5,28.5T320,520ZM480,880q-83,0 -156,-31.5T197,763q-54,-54 -85.5,-127T80,480q0,-83 31.5,-156T197,197q54,-54 127,-85.5T480,80q83,0 156,31.5T763,197q54,54 85.5,127T880,480q0,83 -31.5,156T763,763q-54,54 -127,85.5T480,880Z";
const QS_POWER: &str = "M480,914Q389,914 310,880Q231,846 172.5,787.5Q114,729 80,650Q46,571 46,480Q46,405 69,338.5Q92,272 134,217Q150,196 173.5,196Q197,196 215,211Q233,226 238.5,251.5Q244,277 224,307Q199,344 185.5,387.5Q172,431 172,480Q172,610 261,699Q350,788 480,788Q610,788 699,699Q788,610 788,480Q788,431 774.5,387.5Q761,344 736,307Q716,277 721.5,251.5Q727,226 745,211Q763,196 786.5,196Q810,196 826,217Q868,272 891,338.5Q914,405 914,480Q914,571 880,650Q846,729 787.5,787.5Q729,846 650,880Q571,914 480,914ZM480,543Q454,543 435.5,524.5Q417,506 417,480L417,109Q417,83 435.5,64.5Q454,46 480,46Q506,46 524.5,64.5Q543,83 543,109L543,480Q543,506 524.5,524.5Q506,543 480,543Z";
const QS_SETTINGS: &str = "M433,880Q406,880 386.5,862Q367,844 363,818L354,752Q341,747 329.5,740Q318,733 307,725L245,751Q220,762 195,753Q170,744 156,721L109,639Q95,616 101,590Q107,564 128,547L181,507Q180,500 180,493.5Q180,487 180,480Q180,473 180,466.5Q180,460 181,453L128,413Q107,396 101,370Q95,344 109,321L156,239Q170,216 195,207Q220,198 245,209L307,235Q318,227 330,220Q342,213 354,208L363,142Q367,116 386.5,98Q406,80 433,80L527,80Q554,80 573.5,98Q593,116 597,142L606,208Q619,213 630.5,220Q642,227 653,235L715,209Q740,198 765,207Q790,216 804,239L851,321Q865,344 859,370Q853,396 832,413L779,453Q780,460 780,466.5Q780,473 780,480Q780,487 780,493.5Q780,500 778,507L831,547Q852,564 858,590Q864,616 850,639L802,721Q788,744 763,753Q738,762 713,751L653,725Q642,733 630,740Q618,747 606,752L597,818Q593,844 573.5,862Q554,880 527,880L433,880ZM482,620Q540,620 581,579Q622,538 622,480Q622,422 581,381Q540,340 482,340Q423,340 382.5,381Q342,422 342,480Q342,538 382.5,579Q423,620 482,620Z";
const QS_BRIGHTNESS: &str = "M346,800L240,800Q207,800 183.5,776.5Q160,753 160,720L160,614L83,536Q72,524 66,509.5Q60,495 60,480Q60,465 66,450.5Q72,436 83,424L160,346L160,240Q160,207 183.5,183.5Q207,160 240,160L346,160L424,83Q436,72 450.5,66Q465,60 480,60Q495,60 509.5,66Q524,72 536,83L614,160L720,160Q753,160 776.5,183.5Q800,207 800,240L800,346L877,424Q888,436 894,450.5Q900,465 900,480Q900,495 894,509.5Q888,524 877,536L800,614L800,720Q800,753 776.5,776.5Q753,800 720,800L614,800L536,877Q524,888 509.5,894Q495,900 480,900Q465,900 450.5,894Q436,888 424,877L346,800ZM480,680Q563,680 621.5,621.5Q680,563 680,480Q680,397 621.5,338.5Q563,280 480,280Q397,280 338.5,338.5Q280,397 280,480Q280,563 338.5,621.5Q397,680 480,680ZM480,600Q430,600 395,565Q360,530 360,480Q360,430 395,395Q430,360 480,360Q530,360 565,395Q600,430 600,480Q600,530 565,565Q530,600 480,600Z";

// Material 3 dark system palette (SystemUI shade on Android 16/17).
const SHADE_SCRIM: u32 = 0xff0f_1013;
const TILE_OFF: u32 = 0xff33_3438;
const TILE_ON: u32 = 0xffa8_c7fa;
const ON_TILE_ON: u32 = 0xff06_2e6f;
const TEXT_PRIMARY: u32 = 0xffe3_e3e6;
const TEXT_SECONDARY: u32 = 0xffc4_c7c5;
const CARD: u32 = 0xff26_2729;

/// Quick Settings toggles that are not part of StatusBarState (wifi
/// lives there). Process-wide like Settings.Global.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QsState {
    pub bluetooth: bool,
    pub flashlight: bool,
    pub dnd: bool,
    pub auto_rotate: bool,
    pub airplane: bool,
    pub battery_saver: bool,
    pub location: bool,
    /// Screen brightness 0..=255 (Settings.System.SCREEN_BRIGHTNESS).
    pub brightness: u8,
    /// Hasta dónde llega dibujada la barra (0..=65535): donde está el dedo.
    pub bar: u16,
    /// A hardware backlight took the brightness (no software dim).
    pub hw_backlight: bool,
}

impl Default for QsState {
    fn default() -> Self {
        QsState {
            bluetooth: false,
            flashlight: false,
            dnd: false,
            auto_rotate: true,
            airplane: false,
            battery_saver: false,
            location: true,
            brightness: 255,
            bar: u16::MAX,
            hw_backlight: false,
        }
    }
}

static QS: std::sync::Mutex<Option<QsState>> = std::sync::Mutex::new(None);

pub fn qs_state() -> QsState {
    QS.lock().map(|g| g.unwrap_or_default()).unwrap_or_default()
}

pub fn set_qs_state(s: QsState) {
    if let Ok(mut g) = QS.lock() {
        *g = Some(s);
    }
}

static LOCK_DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Tema de la pantalla de bloqueo.
pub fn lock_dark() -> bool { LOCK_DARK.load(std::sync::atomic::Ordering::Relaxed) }
pub fn set_lock_dark(on: bool) { LOCK_DARK.store(on, std::sync::atomic::Ordering::Relaxed) }

pub const QS_TILES: usize = 8;
/// Tile order of the default AOSP QS (`quick_settings_tiles_default`
/// minus tiles without hardware here).
pub const QS_TILE_LABELS: [&str; QS_TILES] = [
    "Internet",
    "Bluetooth",
    "Linterna",
    "No molestar",
    "Girar automáticamente",
    "Modo avión",
    "Ahorro de batería",
    "Ubicación",
];

fn tile_on(i: usize, state: &StatusBarState, qs: &QsState) -> bool {
    match i {
        0 => state.wifi_level.is_some(),
        1 => qs.bluetooth,
        2 => qs.flashlight,
        3 => qs.dnd,
        4 => qs.auto_rotate,
        5 => qs.airplane,
        6 => qs.battery_saver,
        _ => qs.location,
    }
}

type R = (i32, i32, i32, i32);

/// Geometry of the open shade, shared by drawing and hit-testing.
pub struct ShadeLayout {
    pub clock: (i32, i32),
    pub theme: R,
    pub settings: R,
    pub power: R,
    pub brightness: R,
    pub tiles: [R; QS_TILES],
    pub rows: Vec<R>,
    pub clear: Option<R>,
    pub empty: Option<R>,
    pub bottom: i32,
}

pub fn shade_layout(width: i32, count: usize) -> ShadeLayout {
    let pad = dp(16.0);
    let y0 = status_bar_h();
    let head_y = y0 + dp(8.0);
    let btn = dp(40.0);
    let power = (width - pad - btn, head_y + dp(8.0), btn, btn);
    let settings = (power.0 - dp(8.0) - btn, power.1, btn, btn);
    let theme = (settings.0 - dp(8.0) - btn, power.1, btn, btn);
    let bright_y = head_y + dp(64.0);
    let brightness = (pad, bright_y, width - 2 * pad, dp(48.0));
    let ty = bright_y + dp(48.0) + dp(16.0);
    let gap = dp(8.0);
    let tw = (width - 2 * pad - gap) / 2;
    let th = dp(64.0);
    let mut tiles = [(0, 0, 0, 0); QS_TILES];
    for (i, t) in tiles.iter_mut().enumerate() {
        let (c, r) = ((i % 2) as i32, (i / 2) as i32);
        *t = (pad + c * (tw + gap), ty + r * (th + gap), tw, th);
    }
    let mut y = ty + 4 * th + 3 * gap + dp(24.0);
    let mut rows = Vec::new();
    let (mut clear, mut empty) = (None, None);
    if count == 0 {
        empty = Some((pad, y, width - 2 * pad, dp(56.0)));
        y += dp(56.0);
    } else {
        for _ in 0..count {
            rows.push((pad, y, width - 2 * pad, dp(72.0)));
            y += dp(72.0) + dp(4.0);
        }
        let label_w = measure_text("Borrar todo", sp(14.0), true) + dp(32.0);
        clear = Some((width - pad - label_w, y + dp(8.0), label_w, dp(36.0)));
        y += dp(52.0);
    }
    ShadeLayout { clock: (pad + dp(4.0), head_y), theme, settings, power, brightness, tiles, rows, clear, empty, bottom: y + dp(16.0) }
}

fn inside(r: R, x: i32, y: i32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

/// Sitio del dedo en la barra de brillo (0..=1): el relleno acaba redondo,
/// así que la punta va medio alto por delante, como se dibuja.
pub fn brightness_position(b: R, x: i32) -> f32 {
    ((x - b.0 - b.3 / 2) as f32 / (b.2 - b.3).max(1) as f32).clamp(0.0, 1.0)
}

/// Hit-test the Android 17 shade.
pub fn shade_hit_17(x: i32, y: i32, width: i32, count: usize) -> Option<ShadeHit> {
    if y < status_bar_h() {
        return None;
    }
    let l = shade_layout(width, count);
    if y >= l.bottom {
        return Some(ShadeHit::Close);
    }
    if inside(l.theme, x, y) {
        return Some(ShadeHit::Theme);
    }
    if inside(l.settings, x, y) {
        return Some(ShadeHit::Settings);
    }
    if inside(l.power, x, y) {
        return Some(ShadeHit::Power);
    }
    if inside(l.brightness, x, y) {
        return Some(ShadeHit::Brightness((brightness_position(l.brightness, x) * 255.0).round() as u8));
    }
    if let Some(i) = l.tiles.iter().position(|t| inside(*t, x, y)) {
        return Some(ShadeHit::Tile(i));
    }
    if let Some(i) = l.rows.iter().position(|r| inside(*r, x, y)) {
        return Some(ShadeHit::Row(i));
    }
    if l.clear.is_some_and(|c| inside(c, x, y)) {
        return Some(ShadeHit::Clear);
    }
    None
}

/// Anti-aliased rounded rectangle fill.
pub fn fill_round(fb: &mut Framebuffer, r: R, radius: i32, color: u32) {
    let (x, y, w, h) = r;
    let rad = (radius.min(w / 2).min(h / 2)).max(0) as f32;
    let all = (0, 0, fb.width as i32, fb.height as i32);
    if fb.rec_round(all, (x as f32, y as f32, (x + w) as f32, (y + h) as f32), rad, color) { return; }
    let a = color >> 24;
    for yy in y.max(0)..(y + h).min(fb.height as i32) {
        // Straight middle band: plain row fill.
        let fy = yy as f32 + 0.5;
        let dy = if fy < y as f32 + rad { y as f32 + rad - fy } else if fy > (y + h) as f32 - rad { fy - ((y + h) as f32 - rad) } else { 0.0 };
        if dy == 0.0 {
            fb.fill_rect(x, yy, w, 1, color);
            continue;
        }
        // Entre las esquinas la cobertura es siempre 1.
        let (from, to) = ((x as f32 + rad).ceil() as i32, (x as f32 + w as f32 - rad).floor() as i32);
        if to > from { fb.fill_rect(from, yy, to - from, 1, color); }
        for xx in (x.max(0)..(x + w).min(fb.width as i32)).filter(|xx| to <= from || *xx < from || *xx >= to) {
            let fx = xx as f32 + 0.5;
            let dx = if fx < x as f32 + rad { x as f32 + rad - fx } else if fx > (x + w) as f32 - rad { fx - ((x + w) as f32 - rad) } else { 0.0 };
            let d = (dx * dx + dy * dy).sqrt();
            let cov = if dx == 0.0 { 1.0 } else { (rad - d + 0.5).clamp(0.0, 1.0) };
            if cov > 0.0 {
                let alpha = (a as f32 * cov).round() as u32;
                fb.blend_pixel(xx, yy, (color & 0x00ff_ffff) | (alpha << 24));
            }
        }
    }
}

fn tile_icon(fb: &mut Framebuffer, i: usize, on: bool, rect: (f32, f32, f32, f32), color: u32) {
    match i {
        0 => {
            let (x, y, w, h) = rect;
            super::keyguard::draw_wifi(fb, x, y + h * 0.125, w, 4, if on { color } else { with_alpha(color, 0x59) }, color)
        }
        1 => draw_vector(fb, &[(QS_BLUETOOTH, color)], 24.0, 24.0, rect, false),
        2 => draw_vector(fb, &[(QS_FLASHLIGHT[0], color), (QS_FLASHLIGHT[1], color)], 24.0, 24.0, rect, false),
        3 => draw_vector(fb, &[(QS_DND, color)], 960.0, 960.0, rect, false),
        4 => draw_vector(fb, &[(QS_AUTO_ROTATE, color)], 24.0, 24.0, rect, false),
        5 => draw_vector(fb, &[(QS_AIRPLANE, color)], 24.0, 24.0, rect, false),
        6 => draw_vector(fb, &[(QS_BATTERY_SAVER[0], color), (QS_BATTERY_SAVER[1], color)], 24.0, 24.0, rect, false),
        _ => draw_vector(fb, &[(QS_LOCATION, color)], 960.0, 960.0, rect, false),
    }
}

pub(super) fn spanish_date() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let secs = crate::localtime::local_secs(secs);
    let days = (secs / 86_400) as i64;
    let weekday = ["jue", "vie", "sáb", "dom", "lun", "mar", "mié"][(days.rem_euclid(7)) as usize];
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let month = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"][(m - 1) as usize];
    format!("{weekday}, {d} {month}")
}

/// Android 17 shade: QS header (clock, date, settings, power),
/// brightness slider, tile grid, notification cards, "Borrar todo".
/// Panel opaco: modo grabación y comparación sin cristal.
pub fn draw_shade_17(fb: &mut Framebuffer, width: i32, height: i32, notifications: &[NotificationItem], state: &StatusBarState) {
    fb.fill_rect(0, 0, width, height, SHADE_SCRIM);
    shade_content(fb, width, height, notifications, state, height, false);
}

/// Tintas (principal y secundaria) que se leen sobre lo que hay en `r`.
pub(super) fn ink_over(fb: &Framebuffer, r: R) -> (u32, u32) {
    let (w, h) = (fb.width as i32, fb.height as i32);
    let (mut sum, mut n) = (0u64, 0u64);
    for iy in 0..6 {
        let y = r.1 + (r.3 * (2 * iy + 1)) / 12;
        if y < 0 || y >= h { continue; }
        for ix in 0..12 {
            let x = (r.0 + (r.2 * (2 * ix + 1)) / 24).clamp(0, w - 1);
            let p = fb.pixels[(y * w + x) as usize];
            sum += ((p >> 16 & 255) * 299 + (p >> 8 & 255) * 587 + (p & 255) * 114) as u64 / 1000;
            n += 1;
        }
    }
    if n > 0 && sum / n > GLASS_LIGHT { (0xff10_1418, 0xff2b_3138) } else { (0xffff_ffff, 0xffe8_ecf0) }
}
/// A partir de esta luminancia se lee mejor la tinta oscura.
const GLASS_LIGHT: u64 = 125;

/// Contenido de la cortina SIN fondo: se dibuja encima del cristal
/// Liquid Glass con desenfoque (orden de Raúl 2026-12-28) que pone
/// el compositor en `gui::draw_system`. `panel_bottom` es donde
/// acaba el panel revelado (sigue al dedo): ahí va el tirador.
pub fn draw_shade_17_content(fb: &mut Framebuffer, width: i32, height: i32, notifications: &[NotificationItem], state: &StatusBarState, panel_bottom: i32) {
    shade_content(fb, width, height, notifications, state, panel_bottom, true);
}

fn shade_content(fb: &mut Framebuffer, width: i32, height: i32, notifications: &[NotificationItem], state: &StatusBarState, panel_bottom: i32, glass: bool) {
    let qs = qs_state();
    let mut l = shade_layout(width, notifications.len());
    // Todo el contenido baja con el dedo hasta su posición
    // normal (como en iOS): desplazado hacia arriba mientras la
    // cortina no llega abajo, offset 0 al asentarse.
    let dy = shade_content_offset(panel_bottom, height);
    if dy != 0 {
        let shift = |r: &mut R| r.1 += dy;
        l.clock.1 += dy;
        shift(&mut l.theme);
        shift(&mut l.settings);
        shift(&mut l.power);
        shift(&mut l.brightness);
        for t in &mut l.tiles {
            shift(t);
        }
        for r in &mut l.rows {
            shift(r);
        }
        if let Some(c) = &mut l.clear {
            shift(c);
        }
        if let Some(e) = &mut l.empty {
            shift(e);
        }
        l.bottom += dy;
    }
    // Botones apagados, barra de brillo y tarjetas: de cristal, con un
    // velo claro (orden de Raúl 2026-12-29: sin tinte oscuro).
    let last = l.rows.len().saturating_sub(1);
    let row_radius = |i: usize| if i == 0 || i == last { dp(24.0) } else { dp(6.0) };
    let mut shapes = vec![(l.settings, l.settings.2 / 2), (l.power, l.power.2 / 2), (l.brightness, l.brightness.3 / 2)];
    if !lock_dark() { shapes.push((l.theme, l.theme.2 / 2)); }
    shapes.extend(l.tiles.iter().enumerate().filter(|(i, _)| !tile_on(*i, state, &qs)).map(|(_, t)| (*t, dp(20.0))));
    shapes.extend(l.rows.iter().enumerate().map(|(i, r)| (*r, row_radius(i))));
    shapes.extend(l.clear.map(|c| (c, c.3 / 2)));
    let glass = glass && crate::liquid::composite_shade_buttons(fb, &shapes, panel_bottom);
    // Lo que aún no ha asomado no se dibuja.
    let hidden = |r: &R| r.1 >= panel_bottom || r.1 + r.3 <= 0;
    let inks = |fb: &Framebuffer, r: R| if glass { ink_over(fb, r) } else { (TEXT_PRIMARY, TEXT_SECONDARY) };
    let solid = |fb: &mut Framebuffer, r: R, radius: i32, color: u32| if !glass { fill_round(fb, r, radius, color) };
    // Header.
    let (clock, _) = host_clock();
    let head = inks(fb, (l.clock.0, l.clock.1, dp(140.0), dp(60.0)));
    let date = spanish_date();
    stamp(fb, glass, &format!("hora {clock} {date} {head:?}"), (l.clock.0, l.clock.1, dp(170.0), dp(64.0)), &|fb, r| {
        draw_text(fb, r, r.0, r.1, &clock, sp(34.0), false, head.0);
        draw_text(fb, r, r.0 + dp(2.0), r.1 + line_height(sp(34.0)), &date, sp(14.0), false, head.1);
    });
    // Luna: encendida cuando el bloqueo va en oscuro.
    let fg = if lock_dark() {
        fill_round(fb, l.theme, l.theme.2 / 2, TILE_ON);
        ON_TILE_ON
    } else {
        solid(fb, l.theme, l.theme.2 / 2, TILE_OFF);
        inks(fb, l.theme).0
    };
    let s = dp(20.0) as f32;
    stamp(fb, glass, &format!("luna {fg}"), l.theme, &|fb, r| {
    let at = (r.0 as f32 + (r.2 as f32 - s) / 2.0, r.1 as f32 + (r.3 as f32 - s) / 2.0, s, s);
    draw_vector(fb, &[("M12,3A9,9 0 1 0 21,12C21,11.5 21,11.1 20.9,10.6A5.4,5.4 0 0 1 13.4,3.1C12.9,3 12.5,3 12,3Z", fg)], 24.0, 24.0, at, false);
    });
    for (r, d) in [(l.settings, QS_SETTINGS), (l.power, QS_POWER)] {
        solid(fb, r, r.2 / 2, TILE_OFF);
        let ink = inks(fb, r).0;
        let s = dp(20.0) as f32;
        stamp(fb, glass, &format!("botón {} {ink}", d.len()), r, &|fb, r| {
            let (cx, cy) = (r.0 as f32 + r.2 as f32 / 2.0, r.1 as f32 + r.3 as f32 / 2.0);
            draw_vector(fb, &[(d, ink)], 960.0, 960.0, (cx - s / 2.0, cy - s / 2.0, s, s), false);
        });
    }
    // Brightness slider (track + level fill + sun icon).
    let b = l.brightness;
    solid(fb, b, b.3 / 2, TILE_OFF);
    let fw = (b.3 as f32 + (b.2 - b.3) as f32 * (qs.bar as f32 / crate::brightness17::BAR)).round() as i32;
    fill_round(fb, (b.0, b.1, fw, b.3), b.3 / 2, TILE_ON);
    let s = dp(24.0) as f32;
    stamp(fb, glass, "brillo", (b.0, b.1, dp(48.0), b.3), &|fb, b| {
        draw_vector(fb, &[(QS_BRIGHTNESS, ON_TILE_ON)], 960.0, 960.0, (b.0 as f32 + dp(12.0) as f32, b.1 as f32 + (b.3 as f32 - s) / 2.0, s, s), false);
    });
    // Tiles.
    for (i, t) in l.tiles.iter().enumerate() {
        if hidden(t) { continue; }
        let on = tile_on(i, state, &qs);
        let (fg, fg2) = if on {
            fill_round(fb, *t, dp(20.0), TILE_ON);
            (ON_TILE_ON, ON_TILE_ON)
        } else {
            solid(fb, *t, dp(20.0), TILE_OFF);
            inks(fb, *t)
        };
        stamp(fb, glass, &format!("baldosa {i} {on} {fg}"), *t, &|fb, t| {
        let t = &t;
        let s = dp(24.0) as f32;
        tile_icon(fb, i, on, (t.0 as f32 + dp(16.0) as f32, t.1 as f32 + (t.3 as f32 - s) / 2.0, s, s), fg);
        let tx = t.0 + dp(52.0);
        let maxw = t.2 - dp(60.0);
        let label = truncate_text(QS_TILE_LABELS[i], maxw, sp(14.0), true);
        draw_text(fb, *t, tx, t.1 + dp(11.0), &label, sp(14.0), true, fg);
        let second = match (i, on) {
            (0, true) => "Wi-Fi".to_string(),
            (_, true) => "Activado".to_string(),
            (_, false) => "Desactivado".to_string(),
        };
        let second = truncate_text(&second, maxw, sp(12.5), false);
        draw_text(fb, *t, tx, t.1 + dp(33.0), &second, sp(12.5), false, fg2);
        });
    }
    // Notifications.
    if let Some(e) = l.empty {
        let msg = "Sin notificaciones";
        let mw = measure_text(msg, sp(14.0), false);
        let ink = inks(fb, (e.0 + (e.2 - mw) / 2, e.1 + dp(12.0), mw, dp(28.0))).1;
        stamp(fb, glass, &format!("vacío {ink}"), e, &|fb, e| draw_text(fb, e, e.0 + (e.2 - mw) / 2, e.1 + dp(16.0), msg, sp(14.0), false, ink));
    }
    for (i, (r, n)) in l.rows.iter().zip(notifications).enumerate() {
        // Grouped cards: large radius on the outer corners of the stack.
        if hidden(r) { continue; }
        solid(fb, *r, row_radius(i), CARD);
        let ink = inks(fb, *r);
        stamp(fb, glass, &format!("aviso {n:?} {ink:?}"), *r, &|fb, r| {
        let r = &r;
        draw_notification_icon(fb, r.0 + dp(16.0), r.1 + dp(18.0), dp(36.0), &n.app_label);
        let tx = r.0 + dp(64.0);
        let maxw = r.2 - dp(64.0) - dp(16.0);
        let when_w = if n.when_label.is_empty() { 0 } else { measure_text(&n.when_label, sp(12.0), false) + dp(8.0) };
        let title_raw = if n.title.is_empty() { &n.app_label } else { &n.title };
        let title = truncate_text(title_raw, maxw - when_w, sp(15.0), true);
        draw_text(fb, *r, tx, r.1 + dp(14.0), &title, sp(15.0), true, ink.0);
        if !n.when_label.is_empty() {
            draw_text(fb, *r, r.0 + r.2 - dp(16.0) - when_w + dp(8.0), r.1 + dp(16.0), &n.when_label, sp(12.0), false, ink.1);
        }
        if !n.text.is_empty() {
            let text = truncate_text(&n.text, maxw, sp(14.0), false);
            draw_text(fb, *r, tx, r.1 + dp(38.0), &text, sp(14.0), false, ink.1);
        }
        });
    }
    if let Some(c) = l.clear {
        solid(fb, c, c.3 / 2, CARD);
        let ink = inks(fb, c).0;
        let lw = measure_text("Borrar todo", sp(14.0), true);
        stamp(fb, glass, &format!("borrar {ink}"), c, &|fb, c| draw_text(fb, c, c.0 + (c.2 - lw) / 2, c.1 + (c.3 - line_height(sp(14.0))) / 2, "Borrar todo", sp(14.0), true, ink));
    }
    // Drag handle at the panel's bottom edge.
    let hw = dp(32.0);
    fill_round(fb, ((width - hw) / 2, panel_bottom - dp(10.0), hw, dp(4.0)), dp(2.0), 0xff8e_9099);
    // Hora, wifi y batería: parte de la misma hoja, al mismo paso.
    let ink = if glass { ink_over(fb, (0, dy, width, status_bar_h())).0 } else { 0xffff_ffff };
    let icons: Vec<&str> = notifications.iter().take(4).map(|n| n.app_label.as_str()).collect();
    let key = format!("barra {clock} {state:?} {} {} {} {icons:?} {ink}", qs.airplane, qs.bluetooth, crate::phone::state().bars());
    stamp(fb, glass, &key, (0, dy, width, status_bar_h()), &|fb, r| draw_status_glyphs(fb, width, notifications, state, ink, r.1));
}

/// Dibuja un elemento de la cortina en `r`. Con cristal se guarda ya
/// dibujado: al arrastrar solo cambia de sitio. `key` dice todo lo que cambia
/// su aspecto.
fn stamp(fb: &mut Framebuffer, glass: bool, key: &str, r: R, draw: &dyn Fn(&mut Framebuffer, R)) {
    if glass { crate::shade_glass::stamp(fb, key, r, draw) } else { draw(fb, r) }
}

/// ¿Se oscurece la imagen porque no hay luz de pantalla que bajar?
pub(crate) fn software_dim() -> bool {
    let qs = qs_state();
    !qs.hw_backlight && qs.brightness < 250
}

/// Software brightness when no backlight driver took the level:
/// darken the final frame (keeps at least 30% so it stays usable).
pub fn apply_brightness(fb: &mut Framebuffer) {
    if !software_dim() { return; }
    let qs = qs_state();
    let k = 0.3 + 0.7 * qs.brightness as f32 / 255.0;
    if fb.recorded() {
        return fb.fill_rect(0, 0, fb.width as i32, fb.height as i32, (((1.0 - k) * 255.0) as u32) << 24);
    }
    let m = (k * 256.0) as u32;
    for p in fb.pixels.iter_mut() {
        let c = *p;
        let r = (((c >> 16) & 0xff) * m) >> 8;
        let g = (((c >> 8) & 0xff) * m) >> 8;
        let b = ((c & 0xff) * m) >> 8;
        *p = (c & 0xff00_0000) | (r << 16) | (g << 8) | b;
    }
}
