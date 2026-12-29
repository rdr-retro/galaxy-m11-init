//! Aplicaciones recientes (orden de Raúl 2026-12-29: tarjetas como en el
//! iPhone). Una tarjeta grande por app con su última imagen, icono y nombre
//! encima, sobre el fondo de pantalla desenfocado. A los lados se pasa de una
//! a otra, tocar abre y lanzar la tarjeta hacia arriba cierra la app.
use crate::gui::{self, dp, sp, Framebuffer, GuiImage};
use crate::shade_glass::{lerp, rows, stamp, Blurred};
use crate::{FrameState, Vm};
use std::sync::Arc;
use std::time::Instant;

/// Tamaño de la tarjeta respecto a la pantalla.
const CARD: f32 = 0.66;
/// Lo que separa la tarjeta del centro de la siguiente, en anchos de tarjeta.
const STEP: f32 = 0.80 * 2.0 * std::f32::consts::LN_2;

#[derive(Default)]
pub(crate) struct Recents {
    /// Qué tarjeta está en el centro; 0 es la última app usada.
    scroll: f32,
    /// Hacia dónde va sola: desde, hasta y cuándo empezó.
    glide: Option<(f32, f32, Instant)>,
    opened: Option<Instant>,
    drag: Option<Drag>,
    /// Tarjeta levantada con el dedo y cuánto ha subido.
    lift: Option<(usize, f32)>,
    /// La tarjeta soltada: vuelve a su sitio o se va por arriba.
    fall: Option<(usize, f32, bool, Instant)>,
    /// Hueco que dejó una tarjeta cerrada y se está tapando.
    gap: Option<(usize, Instant)>,
    /// La tarjeta tocada crece hasta llenar la pantalla.
    entering: Option<(usize, Instant)>,
    /// El inicio de detrás, si se abrió desde él.
    from_home: Option<Arc<Framebuffer>>,
    back: Option<(usize, usize, Vec<u32>)>,
}

#[derive(Clone, Copy)]
struct Drag { x0: i32, y0: i32, scroll: f32, card: Option<usize>, axis: Option<Axis>, last: (i32, i32, Instant), speed: (f32, f32) }
#[derive(Clone, Copy, PartialEq)]
enum Axis { Side, Up }

/// De 0 a 1 en `ms`, frenando al final.
fn ease(since: Instant, ms: f32) -> f32 {
    let t = (since.elapsed().as_secs_f32() * 1000.0 / ms).min(1.0);
    1.0 - (1.0 - t).powi(3)
}

fn mix(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

/// Tarjeta en pantalla: izquierda, arriba, ancho y alto.
type Card = (f32, f32, f32, f32);

fn card_at(t: f32, (w, h): (f32, f32)) -> Card {
    let (cw, ch) = (w * CARD, h * CARD);
    // Las anteriores se apilan a la izquierda; las más nuevas salen por la derecha.
    let away = if t >= 0.0 { -cw * 1.60 * (1.0 - 0.5f32.powf(t)) } else { -t * cw * STEP };
    let scale = 1.0 - 0.05 * t.clamp(0.0, 2.0);
    let (cw, ch) = (cw * scale, ch * scale);
    (w / 2.0 + away - cw / 2.0, h / 2.0 + dp(14.0) as f32 - ch / 2.0, cw, ch)
}

/// Una imagen de app a tamaño de tarjeta.
pub(crate) fn preview_of(frame: &Framebuffer) -> Option<GuiImage> {
    let pixels = frame.argb();
    let (w, h) = (frame.width, frame.height);
    if w < 2 || h < 2 || pixels.len() != w * h { return None; }
    let (cw, ch) = ((w as f32 * CARD) as usize, (h as f32 * CARD) as usize);
    let mut img = GuiImage::new(cw, ch, 0xff00_0000);
    scaled(&mut img.pixels, cw, ch, (0.0, 0.0, cw as f32, ch as f32), 0.0, Some((&pixels, w, h)), 256);
    Some(img)
}

/// Pinta en `out` una tarjeta de esquinas redondas con `img` estirada dentro
/// (o lisa si no hay). `seen`, de 0 a 256, es cuánto tapa lo de debajo.
fn scaled(out: &mut [u32], w: usize, h: usize, (x, y, cw, ch): Card, radius: f32, img: Option<(&[u32], usize, usize)>, seen: u32) {
    if cw < 2.0 || ch < 2.0 { return; }
    let (x0, x1) = (x.floor().max(0.0) as usize, ((x + cw).ceil().max(0.0) as usize).min(w));
    if x1 <= x0 { return; }
    let place = |v: f32, size: usize| {
        let f = (v - 0.5).clamp(0.0, size as f32 - 1.001);
        (f as usize, (f.fract() * 256.0) as u32)
    };
    let columns: Vec<(usize, u32)> = match img {
        Some((_, iw, _)) => (x0..x1).map(|px| place((px as f32 + 0.5 - x) * iw as f32 / cw, iw)).collect(),
        None => Vec::new(),
    };
    rows(out, w, h, &|py, row| {
        let fy = py as f32 + 0.5 - y;
        if fy <= 0.0 || fy >= ch { return; }
        // Lo que la esquina se come a cada lado en esta fila.
        let dy = (radius - fy.min(ch - fy)).max(0.0);
        let inset = if dy > 0.0 { radius - (radius * radius - dy * dy).max(0.0).sqrt() } else { 0.0 };
        let (left, right) = (x + inset, x + cw - inset);
        let line = img.map(|(p, iw, ih)| {
            let (iy, ty) = place(fy * ih as f32 / ch, ih);
            (&p[iy * iw..][..iw], &p[(iy + 1) * iw..][..iw], ty)
        });
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let cover = ((fx - left + 0.5).min(right - fx + 0.5)).clamp(0.0, 1.0);
            if cover <= 0.0 { continue; }
            let color = match &line {
                Some((a, b, ty)) => {
                    let (ix, tx) = columns[px - x0];
                    if *ty == 0 && tx == 0 { a[ix] | 0xff00_0000 }
                    else { lerp(lerp(a[ix], a[ix + 1], tx), lerp(b[ix], b[ix + 1], tx), *ty) }
                }
                None => 0xffee_f1f6,
            };
            let t = (cover * seen as f32) as u32;
            row[px] = if t >= 256 { color } else { lerp(row[px], color, t) };
        }
    });
}

impl Vm {
    /// La primera entrada de cada app en el historial, de la más nueva a la más vieja.
    fn recent_apps(&self) -> Vec<usize> {
        let mut seen: Vec<&str> = vec![crate::HOME_PACKAGE, crate::LOCK_PACKAGE];
        let mut out = Vec::new();
        for (i, t) in self.recent_tasks.iter().enumerate() {
            if seen.contains(&t.package.as_str()) { continue; }
            seen.push(&t.package);
            out.push(i);
        }
        out
    }

    /// Nombres de las apps que enseña el panel, la última usada primero.
    pub fn recent_names(&self) -> Vec<String> {
        self.recent_apps().into_iter().map(|i| self.recent_tasks[i].label.clone()).collect()
    }

    pub(crate) fn recents_begin(&mut self) {
        let fg = self.activity_stack.last().map(|r| r.package.clone()).unwrap_or_default();
        let frame = self.last_frame.clone();
        let in_app = self.recent_apps().first().is_some_and(|&i| self.recent_tasks[i].package == fg);
        let first = self.recent_apps().first().copied();
        if let (true, Some(i), Some(frame)) = (in_app, first, &frame) { self.recent_tasks[i].frame = Some(frame.clone()); self.recent_tasks[i].preview = None; }
        self.recents = Recents {
            opened: Some(Instant::now()),
            // Desde una app, su tarjeta encoge desde la pantalla entera.
            from_home: frame.filter(|f| !in_app && f.pixels.len() == f.width * f.height),
            back: self.recents.back.take(),
            ..Default::default()
        };
        if in_app { self.recent_preview(0); }
    }

    /// Prepara la imagen de una tarjeta si solo estaba apuntada.
    fn recent_preview(&mut self, app: usize) -> bool {
        let Some(&i) = self.recent_apps().get(app) else { return false };
        let task = &mut self.recent_tasks[i];
        if task.preview.is_some() { return false; }
        let Some(frame) = task.frame.take() else { return false };
        task.preview = preview_of(&frame).map(Arc::new);
        true
    }

    fn recents_scroll(&mut self) -> f32 {
        if let Some((from, to, since)) = self.recents.glide {
            let t = ease(since, 280.0);
            self.recents.scroll = mix(from, to, t);
            if t >= 1.0 { self.recents.glide = None; }
        }
        self.recents.scroll
    }

    /// La tarjeta que hay en ese punto, contando desde la última app usada.
    fn recents_pick(&self, x: i32, y: i32) -> Option<usize> {
        let size = (self.last_render_width as f32, self.recents_height());
        (0..self.recent_apps().len()).find(|&i| {
            let c = card_at(i as f32 - self.recents.scroll, size);
            let (x, y) = (x as f32, y as f32);
            // El icono y el nombre también son de la tarjeta.
            x >= c.0 && x < c.0 + c.2 && y >= c.1 - dp(44.0) as f32 && y < c.1 + c.3
        })
    }

    fn recents_height(&self) -> f32 {
        if self.services.last_render_height > 0 { self.services.last_render_height as f32 } else { self.display_height as f32 }
    }

    /// Dedo en el panel (0 baja, 1 se mueve, 2 se levanta). `true` si ha sido
    /// un gesto; un toque quieto no lo es y vale como clic.
    pub(crate) fn recents_touch(&mut self, phase: u8, x: i32, y: i32) -> bool {
        self.force_render = true;
        if self.recents.entering.is_some() || self.recents.fall.is_some_and(|f| f.2) { return true; }
        let step = self.last_render_width as f32 * CARD * STEP;
        let last = self.recent_apps().len().saturating_sub(1) as f32;
        match phase {
            0 => {
                let scroll = self.recents_scroll();
                self.recents.glide = None;
                self.recents.fall = None;
                self.recents.drag = Some(Drag { x0: x, y0: y, scroll, card: self.recents_pick(x, y), axis: None, last: (x, y, Instant::now()), speed: (0.0, 0.0) });
                false
            }
            1 => {
                let Some(mut d) = self.recents.drag else { return false };
                let (dx, dy) = ((x - d.x0) as f32, (y - d.y0) as f32);
                if d.axis.is_none() && dx.abs().max(dy.abs()) > dp(10.0) as f32 {
                    d.axis = Some(if dy < 0.0 && dy.abs() > dx.abs() && d.card.is_some() { Axis::Up } else { Axis::Side });
                }
                let dt = d.last.2.elapsed().as_secs_f32();
                if dt > 0.001 {
                    let now = ((x - d.last.0) as f32 / dt, (y - d.last.1) as f32 / dt);
                    d.speed = (mix(d.speed.0, now.0, 0.4), mix(d.speed.1, now.1, 0.4));
                    d.last = (x, y, Instant::now());
                }
                match d.axis {
                    Some(Axis::Side) => {
                        let to = d.scroll + dx / step;
                        // Pasado el final cuesta más, como una goma.
                        self.recents.scroll = if to < 0.0 { to * 0.35 } else if to > last { last + (to - last) * 0.35 } else { to };
                    }
                    Some(Axis::Up) => self.recents.lift = d.card.map(|c| (c, if dy < 0.0 { dy } else { dy * 0.25 })),
                    None => {}
                }
                self.recents.drag = Some(d);
                d.axis.is_some()
            }
            _ => {
                let Some(d) = self.recents.drag.take() else { return false };
                match d.axis {
                    None => false,
                    Some(Axis::Side) => {
                        let to = (self.recents.scroll + d.speed.0 * 0.18 / step).round().clamp(0.0, last);
                        self.recents.glide = Some((self.recents.scroll, to, Instant::now()));
                        true
                    }
                    Some(Axis::Up) => {
                        if let Some((card, up)) = self.recents.lift.take() {
                            let gone = up < -(dp(120.0) as f32) && d.speed.1 < dp(200.0) as f32 || d.speed.1 < -(dp(700.0) as f32);
                            self.recents.fall = Some((card, up, gone, Instant::now()));
                        }
                        true
                    }
                }
            }
        }
    }

    /// Toque quieto: abre la tarjeta tocada; fuera de ellas, al inicio.
    pub(crate) fn recents_click(&mut self, x: i32, y: i32) -> Result<String, crate::VmError> {
        self.force_render = true;
        if self.recents.entering.is_some() { return Ok("recientes: abriendo".into()); }
        match self.recents_pick(x, y) {
            Some(i) => {
                self.recents.entering = Some((i, Instant::now()));
                Ok(format!("recientes: {}", self.recent_names().get(i).cloned().unwrap_or_default()))
            }
            None => {
                self.recents_open = false;
                self.press_home()
            }
        }
    }

    /// Cierra del todo una app y la quita de la lista.
    fn recents_close(&mut self, app: usize) {
        let Some(package) = self.recent_apps().get(app).map(|&i| self.recent_tasks[i].package.clone()) else { return };
        if self.activity_stack.last().is_some_and(|r| r.package == package) {
            if let Err(e) = self.press_home() { let why = self.describe_error(&e); self.log_framework(format!("recientes: {why}")); }
            self.recents_open = true;
        }
        self.drop_app(&package);
        self.recent_tasks.retain(|t| t.package != package);
        self.log_framework(format!("recientes: {package} cerrada"));
        let left = self.recent_apps().len();
        if left == 0 { self.recents_open = false; return; }
        self.recents.gap = Some((app, Instant::now()));
        let last = left as f32 - 1.0;
        if self.recents.scroll > last { self.recents.glide = Some((self.recents.scroll, last, Instant::now())); }
    }

    pub(crate) fn recents_moving(&self) -> bool {
        let r = &self.recents;
        self.recents_open && (r.opened.is_some() || r.glide.is_some() || r.fall.is_some() || r.gap.is_some() || r.entering.is_some())
    }

    /// El panel entero: la app de debajo no se dibuja.
    pub(crate) fn recents_frame(&mut self, width: usize, height: usize, print: u64) -> Option<FrameState> {
        // Lo que ya ha acabado su recorrido.
        if let Some((app, _, gone, since)) = self.recents.fall {
            if ease(since, 220.0) >= 1.0 {
                self.recents.fall = None;
                if gone { self.recents_close(app); }
                if !self.recents_open { return None; }
            }
        }
        if let Some((app, since)) = self.recents.entering {
            if ease(since, 200.0) >= 1.0 {
                self.recents.entering = None;
                self.recents_open = false;
                if let Some(&task) = self.recent_apps().get(app) {
                    if let Err(e) = self.switch_to_recent(task) { let why = self.describe_error(&e); self.log_framework(format!("recientes: {why}")); }
                }
                // Ya ha crecido hasta su sitio: sin otra animación encima.
                self.last_foreground = self.activity_stack.last().map(|r| format!("{}/{}", r.package, r.descriptor)).unwrap_or_default();
                return None;
            }
        }
        let scroll = self.recents_scroll();
        let open = self.recents.opened.map_or(1.0, |t| ease(t, 260.0));
        if open >= 1.0 { self.recents.opened = None; self.recents.from_home = None; }
        let gap = self.recents.gap.map(|(i, t)| (i, 1.0 - ease(t, 260.0)));
        if gap.is_some_and(|g| g.1 <= 0.0) { self.recents.gap = None; }
        // Las que faltan, de una en una para no parar la animación.
        if self.recents.opened.is_none() && self.recents.drag.is_none() {
            let apps = self.recent_apps().len();
            if (0..apps.min(8)).any(|i| self.recent_preview(i)) { self.force_render = true; }
        }
        let mut fb = self.recents_back(width, height, open)?;
        let size = (width as f32, height as f32);
        let apps = self.recent_apps();
        let entering = self.recents.entering.map(|(i, t)| (i, ease(t, 200.0)));
        // Quien se abre va encima de todas; si no, la más nueva.
        let mut order: Vec<usize> = (0..apps.len()).rev().collect();
        if let Some((i, _)) = entering { order.retain(|o| *o != i); order.push(i); }
        for i in order {
            let mut t = i as f32 - scroll;
            if let Some((from, left)) = gap { if i >= from { t += left; } }
            if !(-1.6..=4.0).contains(&t) { continue; }
            let mut c = card_at(t, size);
            let task = &self.recent_tasks[apps[i]];
            let mut radius = dp(28.0) as f32;
            let from_app = open < 1.0 && self.recents.from_home.is_none();
            if from_app && i == 0 {
                c = (mix(0.0, c.0, open), mix(0.0, c.1, open), mix(size.0, c.2, open), mix(size.1, c.3, open));
            } else if open < 1.0 {
                c.0 -= (1.0 - open) * size.0 * 0.6;
            }
            if let Some((card, up)) = self.recents.lift { if card == i { c.1 += up; } }
            if let Some((card, up, gone, since)) = self.recents.fall {
                if card == i { c.1 += mix(up, if gone { -size.1 } else { 0.0 }, ease(since, 220.0)); }
            }
            let mut title = open;
            if let Some((card, k)) = entering {
                if card == i {
                    c = (mix(c.0, 0.0, k), mix(c.1, 0.0, k), mix(c.2, size.0, k), mix(c.3, size.1, k));
                    radius *= 1.0 - k;
                }
                title = 1.0 - k;
            }
            let img = task.preview.as_ref().map(|p| (&p.pixels[..], p.width, p.height));
            scaled(&mut fb.pixels, width, height, c, radius, img, 256);
            self.recents_title(&mut fb, apps[i], c, t, title, img.is_none());
        }
        if apps.is_empty() {
            let msg = "No hay apps recientes";
            let wide = gui::measure_text(msg, sp(17.0), false);
            gui::draw_text(&mut fb, (0, 0, width as i32, height as i32), (width as i32 - wide) / 2, height as i32 / 2, msg, sp(17.0), false, 0xffff_ffff);
        }
        let moving = self.recents_moving();
        self.last_frame_fingerprint = Some(print);
        self.last_frame_size = (width, height, self.density.to_bits());
        self.force_render = std::mem::take(&mut self.next_frame) || moving;
        fb.seal();
        let fb = Arc::new(fb);
        if self.shade_frames.len() == 3 { self.shade_frames.remove(0); }
        self.shade_frames.push(fb.clone());
        Some(FrameState::Drawn(fb))
    }

    /// El fondo de pantalla desenfocado y algo más oscuro, hecho una vez.
    fn recents_back(&mut self, w: usize, h: usize, open: f32) -> Option<Framebuffer> {
        if !self.recents.back.as_ref().is_some_and(|b| (b.0, b.1) == (w, h)) {
            let wall = gui::wallpaper(w, h)?;
            // Dos veces a 1/4: mucho más borroso que la cortina y casi gratis.
            let one = Blurred::new(&wall.pixels, w, h, 24.0);
            let two = Blurred::new(&one.pixels, one.w, one.h, 24.0);
            let mut full = vec![0u32; w * h];
            scaled(&mut full, w, h, (0.0, 0.0, w as f32, h as f32), 0.0, Some((&two.pixels, two.w, two.h)), 256);
            for p in &mut full { *p = lerp(*p, 0xff00_0000, 64); }
            self.recents.back = Some((w, h, full));
        }
        let spare = self.shade_frames.iter().position(|f| Arc::strong_count(f) == 1)
            .and_then(|i| Arc::into_inner(self.shade_frames.swap_remove(i))).map_or_else(Vec::new, |f| f.pixels);
        let mut pixels = spare;
        pixels.resize(w * h, 0);
        let back = &self.recents.back.as_ref()?.2;
        let home = self.recents.from_home.as_ref().filter(|f| open < 1.0 && f.pixels.len() == w * h);
        let t = (open * 256.0) as u32;
        rows(&mut pixels, w, h, &|y, row| {
            let back = &back[y * w..][..w];
            match home {
                Some(home) => for ((out, a), b) in row.iter_mut().zip(&home.pixels[y * w..]).zip(back) { *out = lerp(*a, *b, t); },
                None => row.copy_from_slice(back),
            }
        });
        Some(Framebuffer { width: w, height: h, pixels, rec: None })
    }

    /// Icono y nombre encima de la tarjeta; el nombre solo en la del centro.
    fn recents_title(&self, fb: &mut Framebuffer, task: usize, c: Card, t: f32, seen: f32, empty: bool) {
        let task = &self.recent_tasks[task];
        let app = self.installed_packages.iter().find(|p| p.package == task.package);
        let icon = app.and_then(|p| p.icon.as_ref());
        // En pasos, para poder guardar lo ya dibujado.
        let step = |v: f32| (v.clamp(0.0, 1.0) * 8.0).round() as u32 * 255 / 8;
        let alpha = step(seen);
        if alpha == 0 { return; }
        let faded = |img: &GuiImage, alpha: u32| {
            let mut img = img.clone();
            for p in &mut img.pixels { *p = (*p >> 24) * alpha / 255 << 24 | *p & 0x00ff_ffff; }
            img
        };
        if let (true, Some(icon)) = (empty, icon) {
            let s = dp(72.0);
            let r = ((c.0 + c.2 / 2.0) as i32 - s / 2, (c.1 + c.3 / 2.0) as i32 - s / 2, s, s);
            stamp(fb, &format!("reciente grande {} {alpha}", task.package), r, &|fb, r| faded(icon, alpha).blit(fb, r, r.0, r.1, r.2, r.3));
        }
        let label = app.map(|p| p.label.as_str()).filter(|l| !l.is_empty()).unwrap_or(&task.label);
        let text = step(seen * (1.0 - t.abs() * 2.5));
        let s = dp(30.0);
        let r = (c.0 as i32 + dp(6.0), c.1 as i32 - s - dp(10.0), (c.2 as i32 - dp(12.0)).max(s), s);
        stamp(fb, &format!("reciente {} {label} {alpha} {text}", task.package), r, &|fb, r| {
            if let Some(icon) = icon { faded(icon, alpha).blit(fb, (r.0, r.1, s, s), r.0, r.1, s, s); }
            if text > 0 {
                let label = gui::truncate_text(label, r.2 - s - dp(10.0), sp(16.0), true);
                gui::draw_text(fb, r, r.0 + s + dp(10.0), r.1 + (s - gui::line_height(sp(16.0))) / 2, &label, sp(16.0), true, text << 24 | 0x00ff_ffff);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deja pasar las animaciones, dibujando.
    fn settle(vm: &mut Vm) {
        let start = Instant::now();
        while start.elapsed().as_millis() < 700 && vm.recents_open {
            if vm.recents_frame(720, 1560, 0).is_none() { break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn drag(vm: &mut Vm, from: (i32, i32), to: (i32, i32)) {
        assert!(!vm.shade_touch(0, from.0, from.1));
        for i in 1..=10 {
            // Un gesto normal: unas tres décimas.
            std::thread::sleep(std::time::Duration::from_millis(30));
            vm.shade_touch(1, from.0 + (to.0 - from.0) * i / 10, from.1 + (to.1 - from.1) * i / 10);
        }
        assert!(vm.shade_touch(2, to.0, to.1), "el arrastre no es un toque");
    }

    #[test]
    fn one_card_per_app_that_slides_and_closes() {
        let mut vm = Vm::empty();
        vm.set_display(720, 1560, 2.0);
        vm.last_render_width = 720;
        // Dos pantallas de la misma app son una tarjeta; el inicio, ninguna.
        for (package, screen) in [("a", "La/A;"), ("b", "Lb/B;"), (crate::HOME_PACKAGE, "Lh/H;"), ("c", "Lc/C;"), ("c", "Lc/D;")] {
            vm.record_recent(package, screen, package);
        }
        assert_eq!(vm.recent_names(), ["c", "b", "a"]);
        vm.press_recents();
        settle(&mut vm);
        assert_eq!(vm.recents_pick(360, 800), Some(0));
        // A la derecha, las de antes; pasado el final, vuelve.
        drag(&mut vm, (200, 800), (560, 800));
        settle(&mut vm);
        assert_eq!(vm.recents_pick(360, 800), Some(1));
        drag(&mut vm, (560, 800), (60, 800));
        settle(&mut vm);
        assert_eq!((vm.recents.scroll, vm.recents_pick(360, 800)), (0.0, Some(0)));
        // Subirla un poco no la cierra; lanzarla, sí.
        vm.shade_touch(0, 360, 900);
        vm.shade_touch(1, 360, 860);
        std::thread::sleep(std::time::Duration::from_millis(60));
        vm.shade_touch(1, 360, 859);
        vm.shade_touch(2, 360, 859);
        settle(&mut vm);
        assert_eq!(vm.recent_names().len(), 3);
        drag(&mut vm, (360, 900), (360, 300));
        settle(&mut vm);
        assert_eq!(vm.recent_names(), ["b", "a"]);
        for _ in 0..2 { drag(&mut vm, (360, 900), (360, 300)); settle(&mut vm); }
        assert!(!vm.recents_open(), "sin apps no hay nada que enseñar");
    }
}
