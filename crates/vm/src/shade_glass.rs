//! La cortina de cristal, rápida: lo que no cambia mientras se arrastra se
//! prepara una vez. El fondo desenfocado se guarda a un cuarto de tamaño y la
//! lente de cada botón es una tabla de desplazamientos; cada fotograma solo
//! busca en ellos. Mismo aspecto que el material de `asteroid-liquid-glass`.
use crate::gui::Framebuffer;
use std::collections::HashMap;
use std::sync::Arc;

type Rect = (i32, i32, i32, i32);
/// El desenfoque se hace a 1/4: suave y dieciséis veces más barato.
const SMALL: usize = 4;
/// Lo que queda del fondo bajo el velo claro de los botones (de 256).
const VEIL_LEFT: f32 = 200.0;

/// Píxeles que varios núcleos escriben a la vez, cada uno en su zona.
struct Shared(*mut u32, usize);
// SAFETY: quien lo usa reparte zonas que no se pisan.
unsafe impl Sync for Shared {}
impl Shared {
    /// SAFETY: `at..at + len` no lo toca ningún otro trozo a la vez.
    #[allow(clippy::mut_from_ref)]
    unsafe fn part(&self, at: usize, len: usize) -> &mut [u32] {
        assert!(at + len <= self.1);
        std::slice::from_raw_parts_mut(self.0.add(at), len)
    }
}

/// Reparte las filas `0..rows` de `out` (ancho `w`) entre los núcleos.
fn rows(out: &mut [u32], w: usize, rows: usize, work: &(dyn Fn(usize, &mut [u32]) + Sync)) {
    const BAND: usize = 32;
    let all = Shared(out.as_mut_ptr(), out.len());
    crate::pool::run(rows.div_ceil(BAND), &|n| {
        for y in n * BAND..((n + 1) * BAND).min(rows) {
            // SAFETY: cada fila es de un solo trozo.
            work(y, unsafe { all.part(y * w, w) });
        }
    });
}

/// Mezcla dos colores; `t` de 0 a 256.
#[inline(always)]
fn lerp(a: u32, b: u32, t: u32) -> u32 {
    let s = 256 - t;
    let rb = ((a & 0x00ff_00ff) * s + (b & 0x00ff_00ff) * t + 0x0080_0080) >> 8 & 0x00ff_00ff;
    let g = ((a & 0xff00) * s + (b & 0xff00) * t + 0x8000) >> 8 & 0xff00;
    0xff00_0000 | rb | g
}

/// Una pantalla a 1/4, ya desenfocada.
#[derive(Clone, Default)]
struct Blurred { w: usize, h: usize, pixels: Vec<u32> }

impl Blurred {
    fn new(src: &[u32], w: usize, h: usize, blur: f32) -> Blurred {
        let (sw, sh) = (w.div_ceil(SMALL), h.div_ceil(SMALL));
        let mut small = vec![0u32; sw * sh];
        rows(&mut small, sw, sh, &|sy, row| for (sx, out) in row.iter_mut().enumerate() {
            let (mut rb, mut g, mut n) = (0u32, 0u32, 0u32);
            for y in sy * SMALL..((sy + 1) * SMALL).min(h) {
                for p in &src[y * w + sx * SMALL..y * w + ((sx + 1) * SMALL).min(w)] {
                    rb += p & 0x00ff_00ff; g += p >> 8 & 0xff; n += 1;
                }
            }
            *out = 0xff00_0000 | (rb >> 16) / n << 16 | g / n << 8 | (rb & 0xffff) / n;
        });
        let sigma = (blur / 2.0 / SMALL as f32).max(0.5);
        let k: Vec<f32> = (-2..=2).map(|i: i32| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp()).collect();
        let sum: f32 = k.iter().sum();
        let k: Vec<u32> = k.iter().map(|v| (v / sum * 256.0).round() as u32).collect();
        let k = [k[0], k[1], 256 - 2 * (k[0] + k[1]), k[3], k[4]];
        let mix = |at: &dyn Fn(i32) -> u32| {
            let (mut r, mut g, mut b) = (128u32, 128u32, 128u32);
            for (i, k) in k.iter().enumerate() {
                let p = at(i as i32 - 2);
                r += (p >> 16 & 255) * k; g += (p >> 8 & 255) * k; b += (p & 255) * k;
            }
            0xff00_0000 | (r >> 8) << 16 | (g >> 8) << 8 | b >> 8
        };
        let mut tmp = vec![0u32; sw * sh];
        rows(&mut tmp, sw, sh, &|y, row| for (x, out) in row.iter_mut().enumerate() {
            *out = mix(&|d| small[y * sw + (x as i32 + d).clamp(0, sw as i32 - 1) as usize]);
        });
        rows(&mut small, sw, sh, &|y, row| for (x, out) in row.iter_mut().enumerate() {
            *out = mix(&|d| tmp[(y as i32 + d).clamp(0, sh as i32 - 1) as usize * sw + x]);
        });
        Blurred { w: sw, h: sh, pixels: small }
    }
}

/// Lo que hace el cristal en un punto de un botón: de dónde toma el fondo,
/// cuánto queda de él bajo velo y brillo, y cuánto cubre.
#[derive(Clone, Copy)]
struct Bend { from: i32, left: u16, cover: u16 }

/// La lente de un botón de un tamaño dado.
struct Lens { w: usize, h: usize, points: Vec<Bend> }

impl Lens {
    fn new(w: usize, h: usize, radius: f32, magnify: f32, bend: f32) -> Lens {
        let smooth = |t: f32| { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
        let (fw, fh) = (w as f32, h as f32);
        let r = radius.min(fw / 2.0).min(fh / 2.0);
        let (cx, cy) = (fw / 2.0, fh / 2.0);
        let rim = (fh * 0.16).clamp(10.0, 42.0);
        let pull = 1.0 - 1.0 / magnify;
        let mut points = Vec::with_capacity(w * h);
        for y in 0..h { for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let (qx, qy) = ((px - cx).abs() - (cx - r), (py - cy).abs() - (cy - r));
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let (nx, ny) = (px - px.clamp(r, fw - r), py - py.clamp(r, fh - r));
            let len = nx.hypot(ny);
            let (nx, ny) = if len > 0.001 { (nx / len, ny / len) } else { (0.0, 0.0) };
            let shift = bend * rim * smooth(1.0 + d / rim);
            let sx = (px - (px - cx) * pull - nx * shift).clamp(0.0, fw - 1.0) as usize;
            let sy = (py - (py - cy) * pull - ny * shift).clamp(0.0, fh - 1.0) as usize;
            // Filo luminoso, más fuerte arriba: la luz viene de ahí.
            let light = smooth((d + 6.0) / 6.0) * (0.012 + 0.22 * (-ny).max(0.0).powi(2));
            points.push(Bend {
                from: (sy * w + sx) as i32,
                left: (VEIL_LEFT * (1.0 - light)).round() as u16,
                cover: (smooth(-d / 1.25) * 256.0).round() as u16,
            });
        } }
        Lens { w, h, points }
    }
}

thread_local! {
    static LENSES: std::cell::RefCell<HashMap<(i32, i32, i32), Arc<Lens>>> = Default::default();
}

/// Pinta de cristal los botones de `shapes` (no se pisan entre sí) sobre lo
/// que haya en `fb`, solo por encima de la fila `bottom`.
pub(crate) fn buttons(fb: &mut Framebuffer, shapes: &[(Rect, i32)], bottom: i32) {
    let (w, h) = (fb.width as i32, fb.height as i32);
    let bottom = bottom.min(h);
    let jobs: Vec<(Rect, Arc<Lens>)> = LENSES.with_borrow_mut(|all| {
        if all.len() > 32 { all.clear(); }
        shapes.iter().filter(|(r, _)| r.2 > 0 && r.3 > 0 && r.0 >= 0 && r.0 + r.2 <= w && r.1 + r.3 > 0 && r.1 < bottom)
            .map(|&(r, radius)| (r, all.entry((r.2, r.3, radius))
                .or_insert_with(|| Arc::new(Lens::new(r.2 as usize, r.3 as usize, radius as f32, 1.30, 0.42))).clone()))
            .collect()
    });
    let all = Shared(fb.pixels.as_mut_ptr(), fb.pixels.len());
    crate::pool::run(jobs.len(), &|n| {
        let (r, lens) = &jobs[n];
        // Copia de lo que hay debajo: la lente lee fondo, nunca cristal.
        let mut under = Vec::with_capacity(lens.w * lens.h);
        for y in 0..lens.h as i32 {
            let at = (r.1 + y).clamp(0, h - 1) * w + r.0;
            // SAFETY: los botones no se pisan; esta zona es de este trozo.
            under.extend_from_slice(unsafe { all.part(at as usize, lens.w) });
        }
        for y in (-r.1).max(0)..(bottom - r.1).min(lens.h as i32) {
            // SAFETY: como arriba.
            let row = unsafe { all.part(((r.1 + y) * w + r.0) as usize, lens.w) };
            let bends = &lens.points[y as usize * lens.w..][..lens.w];
            for (out, b) in row.iter_mut().zip(bends) {
                if b.cover == 0 { continue; }
                let dark = !under[b.from as usize];
                let left = b.left as u32;
                let rb = (dark & 0x00ff_00ff) * left >> 8 & 0x00ff_00ff;
                let g = (dark & 0xff00) * left >> 8 & 0xff00;
                let glass = !(rb | g) | 0xff00_0000;
                *out = if b.cover >= 256 { glass } else { lerp(*out, glass, b.cover as u32) };
            }
        }
    });
}

/// Un elemento ya dibujado: por fila, los tramos que no son transparentes.
struct Stamp { spans: Vec<(i32, i32, Vec<(u32, u32)>)> }

/// Pinta en `r` lo que dibuja `draw`, que solo se llama la primera vez para
/// cada `key`, tamaño y densidad.
pub(crate) fn stamp(fb: &mut Framebuffer, key: &str, r: Rect, draw: &dyn Fn(&mut Framebuffer, Rect)) {
    use std::hash::{Hash, Hasher};
    thread_local! {
        static STAMPS: std::cell::RefCell<HashMap<u64, Arc<Stamp>>> = Default::default();
    }
    if r.2 <= 0 || r.3 <= 0 || r.1 >= fb.height as i32 || r.1 + r.3 <= 0 { return; }
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (key, r.2, r.3, crate::gui::density().to_bits()).hash(&mut hash);
    let hash = hash.finish();
    let saved = STAMPS.with_borrow(|all| all.get(&hash).cloned());
    let saved = saved.unwrap_or_else(|| {
        // Sobre negro y sobre blanco: la diferencia es lo que deja pasar.
        let on = |color| {
            let mut one = Framebuffer::new(r.2 as usize, r.3 as usize, color);
            draw(&mut one, (0, 0, r.2, r.3));
            one.pixels
        };
        let (black, white) = (on(0xff00_0000), on(0xffff_ffff));
        let w = r.2 as usize;
        let mut spans = Vec::new();
        for y in 0..r.3 as usize {
            let point = |x: usize| {
                let (b, w) = (black[y * w + x], white[y * w + x]);
                (b & 0x00ff_ffff, (w >> 8 & 255).saturating_sub(b >> 8 & 255))
            };
            let mut x = 0;
            while x < w {
                if point(x).1 == 255 { x += 1; continue; }
                let from = x;
                while x < w && point(x).1 != 255 { x += 1; }
                spans.push((from as i32, y as i32, (from..x).map(point).collect()));
            }
        }
        let made = Arc::new(Stamp { spans });
        STAMPS.with_borrow_mut(|all| {
            if all.len() > 96 { all.clear(); }
            all.insert(hash, made.clone());
        });
        made
    });
    let (w, h) = (fb.width as i32, fb.height as i32);
    for (x, y, points) in &saved.spans {
        let (x, y) = (r.0 + x, r.1 + y);
        if y < 0 || y >= h || x < 0 || x + points.len() as i32 > w { continue; }
        let row = &mut fb.pixels[(y * w + x) as usize..][..points.len()];
        for (out, &(color, through)) in row.iter_mut().zip(points) {
            let t = through + (through >> 7);
            let rb = (*out & 0x00ff_00ff) * t >> 8 & 0x00ff_00ff;
            let g = (*out & 0xff00) * t >> 8 & 0xff00;
            *out = 0xff00_0000 | (rb | g) + color;
        }
    }
}

/// Lo preparado para bajar la cortina sobre una pantalla.
#[derive(Default)]
pub(crate) struct ShadeGlass {
    size: (usize, usize),
    /// La pantalla de debajo y su desenfoque.
    base: Option<(Arc<Framebuffer>, Blurred)>,
    wallpaper: Blurred,
    mixed: Vec<u32>,
    columns: Vec<(u32, u32)>,
}

impl ShadeGlass {
    /// Listo para este tamaño; `false` si no hay fondo de pantalla.
    pub fn prepare(&mut self, w: usize, h: usize, density: f32) -> bool {
        if self.size == (w, h) { return true; }
        let mut wall = Vec::new();
        if !crate::gui::wallpaper_frame(w, h, &mut wall) || wall.len() != w * h { return false; }
        *self = ShadeGlass { size: (w, h), wallpaper: Blurred::new(&wall, w, h, 3.0 * density), ..Default::default() };
        // La lupa: tira hacia el centro, más cuanto más lejos, hasta un tope.
        let (cap, half, sw) = ((w as f32 * 0.06).min(44.0), w as f32 / 2.0, self.wallpaper.w);
        self.columns = (0..w).map(|x| {
            let px = x as f32 + 0.5;
            let from = px - cap * ((px - half) / (w as f32 * 0.32)).tanh();
            let f = (from / SMALL as f32 - 0.5).clamp(0.0, sw as f32 - 1.001);
            (f as u32, (f.fract() * 256.0) as u32)
        }).collect();
        true
    }

    pub fn set_base(&mut self, fb: Arc<Framebuffer>, density: f32) {
        let small = Blurred::new(&fb.pixels, fb.width, fb.height, 3.0 * density);
        self.base = Some((fb, small));
    }
    pub fn forget_base(&mut self) { self.base = None; }
    pub fn has_base(&self) -> bool { self.base.is_some() }

    /// El panel de cristal desde arriba hasta `reveal`; `wall` (0..=1) es
    /// cuánto del fondo de pantalla se ve ya detrás en vez de la app.
    pub fn panel(&mut self, out: &mut [u32], reveal: i32, radius: f32, wall: f32) {
        let (w, h) = self.size;
        let shown = (reveal.max(0) as usize).min(h);
        let t = (wall.clamp(0.0, 1.0) * 256.0) as u32;
        let back: &[u32] = match &self.base {
            Some((_, small)) if t == 0 => &small.pixels,
            Some((_, small)) if t < 256 => {
                self.mixed.clear();
                self.mixed.extend(small.pixels.iter().zip(&self.wallpaper.pixels).map(|(a, b)| lerp(*a, *b, t)));
                &self.mixed
            }
            _ => &self.wallpaper.pixels,
        };
        let (sw, sh) = (self.wallpaper.w, self.wallpaper.h);
        // Misma geometría que el material: el panel empieza fuera de la pantalla.
        let (top, tall) = (-radius, reveal as f32 + radius);
        let (cy, cap, reach) = (top + tall / 2.0, (tall * 0.04).min(60.0), (tall * 0.22).max(1.0));
        let rim = (tall * 0.16).clamp(10.0, 42.0);
        // El borde redondeado dobla el fondo; a ras de pantalla no hay borde.
        let bend = if radius > 0.0 { rim * 0.85 } else { 0.0 };
        let columns = &self.columns;
        rows(out, w, shown, &|y, row| {
            let py = y as f32 + 0.5;
            let mut from = py - cap * ((py - cy) / reach).tanh();
            let edge = (1.0 - (reveal as f32 - from) / rim).clamp(0.0, 1.0);
            from -= bend * edge * edge;
            let f = (from / SMALL as f32 - 0.5).clamp(0.0, sh as f32 - 1.001);
            let (iy, ty) = (f as usize, (f.fract() * 256.0) as u32);
            let mut line = [0u32; 1024];
            let line = &mut line[..sw.min(1024)];
            let (a, b) = (&back[iy * sw..][..sw], &back[(iy + 1).min(sh - 1) * sw..][..sw]);
            for ((out, a), b) in line.iter_mut().zip(a).zip(b) { *out = lerp(*a, *b, ty); }
            for (out, &(ix, tx)) in row.iter_mut().zip(columns) {
                let i = ix as usize;
                *out = lerp(line[i], line[(i + 1).min(line.len() - 1)], tx);
            }
        });
    }

    /// Recorta por abajo: esquinas redondas y, debajo, la pantalla de siempre.
    pub fn close_bottom(&self, out: &mut [u32], reveal: i32, radius: f32) {
        let (w, h) = self.size;
        let Some((base, _)) = &self.base else { return };
        let shown = (reveal.max(0) as usize).min(h);
        for y in shown.saturating_sub(radius.ceil() as usize)..shown {
            let dy = (y as f32 + 0.5 - (reveal as f32 - radius)).max(0.0);
            for i in 0..radius.ceil() as usize {
                let dx = radius - (i as f32 + 0.5);
                let inside = radius - dx.max(0.0).hypot(dy);
                if inside >= 1.25 { break; }
                let t = (inside.clamp(0.0, 1.25) / 1.25 * 256.0) as u32;
                for x in [i, w - 1 - i] { out[y * w + x] = lerp(base.pixels[y * w + x], out[y * w + x], t); }
            }
        }
        let below = &base.pixels[shown * w..];
        let all = &mut out[shown * w..];
        rows(all, w, h - shown, &|y, row| row.copy_from_slice(&below[y * w..][..w]));
    }
}

/// Baja la cortina de arriba abajo y dice lo que cuesta cada parte (ms).
/// Para medir en el teléfono sin instalar nada: `examples/cortina.rs`.
pub fn bench(w: usize, h: usize, density: f32, steps: usize) -> String {
    use std::time::Instant;
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    crate::gui::set_density(density);
    let mut wall = Vec::new();
    crate::gui::wallpaper_frame(w, h, &mut wall);
    let mut g = ShadeGlass::default();
    let t = Instant::now(); g.prepare(w, h, density); let prepare = ms(t);
    let base = Arc::new(Framebuffer { width: w, height: h, pixels: wall, rec: None });
    let t = Instant::now(); g.set_base(base, density); let blur = ms(t);
    let state = crate::gui::StatusBarState::default();
    let (mut panel, mut content, mut close, mut worst) = (0.0, 0.0, 0.0, 0.0f64);
    let mut pixels = vec![0u32; w * h];
    for i in 1..=steps {
        let f = i as f32 / steps as f32;
        let reveal = (f * h as f32) as i32;
        let radius = crate::liquid::shade_radius(reveal, h as i32, density);
        let all = Instant::now();
        let t = Instant::now(); g.panel(&mut pixels, reveal, radius, crate::liquid::shade_wallpaper_mix(reveal, h as i32)); panel += ms(t);
        let mut fb = Framebuffer { width: w, height: h, pixels, rec: None };
        let t = Instant::now(); crate::gui::draw_shade_17_content(&mut fb, w as i32, h as i32, &[], &state, reveal); content += ms(t);
        let t = Instant::now(); g.close_bottom(&mut fb.pixels, reveal, radius); close += ms(t);
        pixels = fb.pixels;
        if i > 3 { worst = worst.max(ms(all)); }
    }
    let n = steps as f64;
    format!("núcleos {} | preparar {prepare:.1} | desenfocar {blur:.1} | por imagen: panel {:.2} contenido {:.2} abajo {:.2} total {:.2} peor {worst:.2}",
        crate::pool::cores(), panel / n, content / n, close / n, (panel + content + close) / n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glass(w: usize, h: usize, color: u32) -> ShadeGlass {
        let mut g = ShadeGlass::default();
        assert!(g.prepare(w, h, 2.0));
        g.set_base(Arc::new(Framebuffer::new(w, h, color)), 2.0);
        g
    }

    #[test]
    fn panel_keeps_the_colour_behind_and_the_app_below() {
        let (w, h, color) = (720, 1560, 0xff06_4a7a);
        let mut g = glass(w, h, color);
        let mut out = vec![0u32; w * h];
        g.panel(&mut out, 800, 56.0, 0.0);
        g.close_bottom(&mut out, 800, 56.0);
        // Sin tinte ni línea en el borde: un fondo liso sale igual de liso.
        for (i, p) in out.iter().enumerate() {
            for s in [0, 8, 16] {
                assert!((p >> s & 255).abs_diff(color >> s & 255) <= 1, "({}, {}): {p:08x}", i % w, i / w);
            }
        }
    }

    #[test]
    fn buttons_only_lighten_and_stay_inside() {
        let _ = crate::gui::set_density(2.0);
        let mut fb = Framebuffer::new(720, 400, 0xff20_4060);
        buttons(&mut fb, &[((32, 40, 336, 128), 40), ((400, -60, 80, 80), 40), ((500, 380, 80, 80), 40)], 390);
        assert_eq!(fb.pixels[41 * 720 + 33], 0xff20_4060, "esquina fuera de la forma");
        assert_eq!(fb.pixels[395 * 720 + 540], 0xff20_4060, "por debajo del corte");
        let inside = fb.pixels[100 * 720 + 200];
        assert!(inside & 255 > 0x60 && inside >> 16 & 255 > 0x20, "{inside:08x}");
        assert!(fb.pixels.iter().all(|p| p & 255 >= 0x5f), "algo se ha oscurecido");
    }
}
