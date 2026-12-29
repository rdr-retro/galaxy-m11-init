//! El cristal del sistema, rápido: cortina, tiradores, dock, reloj y la forma
//! de la llamada. En la cortina, lo que no cambia mientras se arrastra se
//! prepara una vez. El fondo desenfocado se guarda a un cuarto de tamaño y la
//! lente de cada botón es una tabla de desplazamientos; cada fotograma solo
//! busca en ellos. Mismo aspecto que el material de `asteroid-liquid-glass`.
use crate::gui::Framebuffer;
use asteroid_liquid_glass::GlassElement;
use std::collections::HashMap;
use std::sync::Arc;

type Rect = (i32, i32, i32, i32);
/// El desenfoque se hace a 1/4: suave y dieciséis veces más barato.
const SMALL: usize = 4;
/// Lo que queda del fondo bajo el velo claro de los botones (de 256).
const VEIL_LEFT: f32 = 200.0;

/// Con `A2_PROFILE`, dice lo que ha tardado una fase y empieza la siguiente.
pub(crate) fn mark(phase: &str, t: &mut std::time::Instant) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("A2_PROFILE").is_some()) {
        eprintln!("profile: {phase} {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        *t = std::time::Instant::now();
    }
}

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
pub(crate) fn rows(out: &mut [u32], w: usize, rows: usize, work: &(dyn Fn(usize, &mut [u32]) + Sync)) {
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
pub(crate) fn lerp(a: u32, b: u32, t: u32) -> u32 {
    let s = 256 - t;
    let rb = ((a & 0x00ff_00ff) * s + (b & 0x00ff_00ff) * t + 0x0080_0080) >> 8 & 0x00ff_00ff;
    let g = ((a & 0xff00) * s + (b & 0xff00) * t + 0x8000) >> 8 & 0xff00;
    0xff00_0000 | rb | g
}

/// Una pantalla a 1/4, ya desenfocada.
#[derive(Clone, Default)]
pub(crate) struct Blurred { pub w: usize, pub h: usize, pub pixels: Vec<u32> }

impl Blurred {
    pub fn new(src: &[u32], w: usize, h: usize, blur: f32) -> Blurred {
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
        let (fw, fh) = (w as f32, h as f32);
        let r = radius.min(fw / 2.0).min(fh / 2.0);
        let (cx, cy) = (fw / 2.0, fh / 2.0);
        let rim = (fh * 0.16).clamp(10.0, 42.0);
        let pull = 1.0 - 1.0 / magnify;
        let mut points = Vec::with_capacity(w * h);
        for y in 0..h { for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let (qx, qy) = ((px - cx).abs() - (cx - r), (py - cy).abs() - (cy - r));
            let d = length(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let (nx, ny) = (px - px.clamp(r, fw - r), py - py.clamp(r, fh - r));
            let len = length(nx, ny);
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
                let inside = radius - length(dx.max(0.0), dy);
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

/// Como `hypot`, que en ARM es una función lenta.
fn length(x: f32, y: f32) -> f32 { (x * x + y * y).sqrt() }

fn smooth(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

pub(crate) fn light_of(p: u32) -> u32 { ((p >> 16 & 255) * 299 + (p >> 8 & 255) * 587 + (p & 255) * 114) / 1000 }

/// ¿Es una píldora limpia con desenfoque (tiradores, dock)? Las demás van por
/// el material general.
pub(crate) fn is_pill(e: &GlassElement) -> bool {
    e.clean && e.blur > 0.0 && !e.panel && !e.strip && e.holes_n == 0 && e.tint == 0
}

/// Cristal de una píldora: el mismo doblez y la misma lupa que el material,
/// pero mirando el fondo ya desenfocado a 1/4. Solo las puntas redondas se
/// calculan punto a punto; el resto va por filas.
pub(crate) fn pill(fb: &mut Framebuffer, e: &GlassElement) {
    let (w, h) = (fb.width as i32, fb.height as i32);
    let (x0, y0) = ((e.x.floor() as i32).max(0), (e.y.floor() as i32).max(0));
    let (x1, y1) = (((e.x + e.w).ceil() as i32).min(w), ((e.y + e.h).ceil() as i32).min(h));
    if x1 <= x0 || y1 <= y0 || e.alpha <= 0.0 { return; }
    let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut under = Vec::with_capacity(bw * bh);
    for y in y0..y1 { under.extend_from_slice(&fb.pixels[(y * w + x0) as usize..][..bw]); }
    let (mut lum, mut n) = (0, 0);
    for y in (0..bh).step_by(16) { for x in (0..bw).step_by(16) { lum += light_of(under[y * bw + x]); n += 1; } }
    let lift = if lum > n * 153 { -6 } else { 10 };
    let small = Blurred::new(&under, bw, bh, e.blur);
    let (sw, sh) = (small.w, small.h);
    let r = e.radius.min(e.w / 2.0).min(e.h / 2.0).max(1.0);
    let (cx, cy) = (e.x + e.w / 2.0, e.y + e.h / 2.0);
    let (hw, hh) = (e.w / 2.0 - r, e.h / 2.0 - r);
    let rim = (e.h * 0.16).clamp(10.0, 42.0);
    let (bend, pull) = (rim * 0.42, 1.0 - 1.0 / 1.30);
    let gleam = if e.interactive { 1.10 } else { 1.0 };
    // Coordenada de pantalla a sitio (y mezcla) en el fondo pequeño.
    let place = |v: f32, from: i32, size: usize| {
        let f = ((v - from as f32) / SMALL as f32 - 0.5).clamp(0.0, (size as f32 - 1.001).max(0.0));
        (f as usize, (f.fract() * 256.0) as u32)
    };
    let columns: Vec<(usize, u32)> = (x0..x1).map(|x| { let px = x as f32 + 0.5; place(px - (px - cx) * pull, x0, sw) }).collect();
    // Entre las puntas, la forma y su brillo solo dependen de la fila.
    let ends = r.max(rim);
    let flat = ((e.x + ends).ceil() as i32).clamp(x0, x1)..((e.x + e.w - ends).floor() as i32).clamp(x0, x1);
    let shine = |p: u32, spec: f32| {
        let k = (spec * 256.0) as i32;
        let one = |c: u32| { let c = c as i32 + lift; (c + ((255 - c) * k >> 8)).clamp(0, 255) as u32 };
        0xff00_0000 | one(p >> 16 & 255) << 16 | one(p >> 8 & 255) << 8 | one(p & 255)
    };
    let row = |y: i32, out: &mut [u32]| {
        let py = y as f32 + 0.5;
        let qy = (py - cy).abs() - hh;
        let up = if py < cy { -1.0 } else { 1.0 };
        let mut line = vec![0u32; sw + 1];
        let mut mixed = |from: f32| {
            let (iy, ty) = place(from, y0, sh);
            let (a, b) = (&small.pixels[iy * sw..][..sw], &small.pixels[(iy + 1).min(sh - 1) * sw..][..sw]);
            for ((o, a), b) in line.iter_mut().zip(a).zip(b) { *o = lerp(*a, *b, ty); }
            line[sw] = line[sw - 1];
        };
        if flat.end > flat.start {
            let d = qy - r;
            let cover = smooth(-d / 1.25) * e.alpha.min(1.0);
            let near = if qy > 0.0 { up } else { 0.0 };
            mixed(py - (py - cy) * pull - near * bend * smooth(1.0 + d / rim));
            let spec = smooth((d + 6.0) / 6.0) * (0.01 + if up < 0.0 { 0.20 } else { 0.0 }) * gleam;
            let t = (cover * 256.0) as u32;
            if t > 0 { for x in flat.clone() {
                let i = (x - x0) as usize;
                let (ix, tx) = columns[i];
                let glass = shine(lerp(line[ix], line[ix + 1], tx), spec);
                out[i] = if t >= 256 { glass } else { lerp(out[i], glass, t) };
            } }
        }
        for x in (x0..flat.start).chain(flat.end.max(flat.start)..x1) {
            let px = x as f32 + 0.5;
            let qx = (px - cx).abs() - hw;
            let d = length(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            if d >= 0.0 { continue; }
            let (nx, ny) = (px - px.clamp(cx - hw, cx + hw), py - py.clamp(cy - hh, cy + hh));
            let len = length(nx, ny);
            let (nx, ny) = if len > 0.001 { (nx / len, ny / len) } else { (0.0, 0.0) };
            let shift = bend * smooth(1.0 + d / rim);
            let (ix, tx) = place(px - (px - cx) * pull - nx * shift, x0, sw);
            let (iy, ty) = place(py - (py - cy) * pull - ny * shift, y0, sh);
            let (ix2, iy2) = ((ix + 1).min(sw - 1), (iy + 1).min(sh - 1));
            let p = lerp(lerp(small.pixels[iy * sw + ix], small.pixels[iy * sw + ix2], tx),
                lerp(small.pixels[iy2 * sw + ix], small.pixels[iy2 * sw + ix2], tx), ty);
            let glass = shine(p, smooth((d + 6.0) / 6.0) * (0.01 + 0.20 * (-ny).max(0.0).powi(2)) * gleam);
            let i = (x - x0) as usize;
            out[i] = lerp(out[i], glass, (smooth(-d / 1.25) * e.alpha.min(1.0) * 256.0) as u32);
        }
    };
    let all = Shared(fb.pixels.as_mut_ptr(), fb.pixels.len());
    const BAND: i32 = 16;
    crate::pool::run((bh as i32 + BAND - 1) as usize / BAND as usize, &|n| {
        let from = y0 + n as i32 * BAND;
        for y in from..(from + BAND).min(y1) {
            // SAFETY: cada fila es de un solo trozo.
            row(y, unsafe { all.part((y * w + x0) as usize, bw) });
        }
    });
}

/// Una forma que cambia en cada fotograma (la de la llamada), de cristal
/// teñido. `img` es el lienzo donde la vista la pintó con alfa `ink`, puesto
/// en `at`. Devuelve los píxeles tocados.
pub(crate) fn shape(fb: &mut Framebuffer, at: (i32, i32), img: &crate::gui::GuiImage, ink: u8, tint: u32) -> usize {
    let (w, h) = (fb.width as i32, fb.height as i32);
    let (iw, ih) = (img.width as i32, img.height as i32);
    let (fx, fy) = ((-at.0).max(0), (-at.1).max(0));
    let (tx, ty) = ((w - at.0).min(iw), (h - at.1).min(ih));
    if tx <= fx || ty <= fy || ink == 0 { return 0; }
    let mut t = std::time::Instant::now();
    // Caja de lo pintado.
    let line = |y: i32| &img.pixels[(y * iw + fx) as usize..(y * iw + tx) as usize];
    let (mut left, mut right, mut top, mut bottom) = (tx, fx, ty, fy);
    for y in fy..ty {
        let row = line(y);
        let Some(a) = row.iter().position(|p| p >> 24 != 0) else { continue };
        let b = row.iter().rposition(|p| p >> 24 != 0).unwrap_or(a);
        left = left.min(fx + a as i32); right = right.max(fx + b as i32 + 1);
        top = top.min(y); bottom = bottom.max(y + 1);
    }
    if right <= left { return 0; }
    // Con 2 px de margen: el borde tiene que verse desde fuera.
    let (x0, y0) = ((at.0 + left - 2).max(0), (at.1 + top - 2).max(0));
    let (x1, y1) = ((at.0 + right + 2).min(w), (at.1 + bottom + 2).min(h));
    let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    mark("forma caja", &mut t);
    // Cobertura de la forma en una fila: alfa pintado a 0..=255.
    let full: Vec<u8> = (0..256).map(|a| (a * 255 / ink as u32).min(255) as u8).collect();
    let cover_row = |y: usize, row: &mut [u8]| {
        let iy = y as i32 + y0 - at.1;
        if iy < 0 || iy >= ih { return; }
        let (a, b) = ((at.0 - x0).max(0), (at.0 + iw - x0).min(bw as i32));
        let from = (iy * iw + a + x0 - at.0) as usize;
        for (out, p) in row[a as usize..b as usize].iter_mut().zip(&img.pixels[from..]) { *out = full[(p >> 24) as usize]; }
    };
    let mut under = vec![0u32; bw * bh];
    let base = &fb.pixels;
    rows(&mut under, bw, bh, &|y, row| row.copy_from_slice(&base[((y as i32 + y0) * w + x0) as usize..][..bw]));
    let (mut lum, mut n) = (0, 0);
    let mut one = vec![0u8; bw];
    for y in (0..bh).step_by(8) {
        one.fill(0);
        cover_row(y, &mut one);
        for x in (0..bw).step_by(8) { if one[x] > 0 { lum += light_of(under[y * bw + x]); n += 1; } }
    }
    let lift = if lum > n * 153 { -6.0 } else { 22.0 };
    let rim = (bh as f32 * 0.08).clamp(10.0, 30.0);
    let (bend, pull) = (rim * 0.34, 1.0 - 1.0 / 1.30);
    let (cx, cy) = (bw as f32 / 2.0, bh as f32 / 2.0);
    let ta = (tint >> 24 & 255) as f32 / 255.0;
    let ink_of = [tint >> 16 & 255, tint >> 8 & 255, tint & 255].map(|c| c as f32);
    // Lejos del borde, el color final solo depende del de debajo.
    let deep: [Vec<u32>; 3] = std::array::from_fn(|c| (0..256).map(|v| {
        let a = ta * 0.28;
        ((v as f32 + lift) * (1.0 - a) + ink_of[c] * a).clamp(0.0, 255.0).round() as u32
    }).collect());
    let columns: Vec<(usize, u32)> = (0..bw).map(|x| {
        let px = x as f32 + 0.5;
        let f = (px - (px - cx) * pull - 0.5).clamp(0.0, bw as f32 - 1.001);
        (f as usize, (f.fract() * 256.0) as u32)
    }).collect();
    let sample = |x: f32, y: f32| {
        let (x, y) = ((x - 0.5).clamp(0.0, bw as f32 - 1.001), (y - 0.5).clamp(0.0, bh as f32 - 1.001));
        let (i, tx, ty) = (y as usize * bw + x as usize, (x.fract() * 256.0) as u32, (y.fract() * 256.0) as u32);
        lerp(lerp(under[i], under[i + 1], tx), lerp(under[i + bw], under[i + bw + 1], tx), ty)
    };
    mark("forma fondo", &mut t);
    // La distancia al borde solo importa hasta `rim`: cada franja la calcula
    // por su cuenta, mirando `rim` filas más arriba y más abajo.
    let reach = rim.ceil() as usize + 2;
    let bands = crate::pool::cores().min(bh.div_ceil(reach)).max(1);
    let band = bh.div_ceil(bands);
    let all = Shared(fb.pixels.as_mut_ptr(), fb.pixels.len());
    crate::pool::run(bands, &|n| {
        let (from, to) = ((n * band).min(bh), ((n + 1) * band).min(bh));
        if from >= to { return; }
        let (first, end) = (from.saturating_sub(reach), (to + reach).min(bh));
        let tall = end - first;
        let mut cover = vec![0u8; bw * tall];
        for (y, row) in cover.chunks_exact_mut(bw).enumerate() { cover_row(first + y, row); }
        // En octavos de píxel: recto 8, en diagonal 11; tope, casi 32 px. Lo
        // que viene de la fila vecina va de golpe; lo del lado, en fila.
        let mut dist: Vec<u8> = cover.iter().map(|c| if *c >= 128 { 255 } else { 0 }).collect();
        let near = |row: &mut [u8], next: &[u8]| {
            for x in [0, bw - 1] { row[x] = row[x].min(next[x].saturating_add(8)); }
            for (d, n) in row[1..bw - 1].iter_mut().zip(next.windows(3)) {
                *d = (*d).min(n[1].saturating_add(8)).min(n[0].saturating_add(11)).min(n[2].saturating_add(11));
            }
        };
        for y in 0..tall {
            let (before, row) = dist.split_at_mut(y * bw);
            let row = &mut row[..bw];
            if y > 0 { near(row, &before[(y - 1) * bw..]); }
            let mut last = 255u8;
            for d in row.iter_mut() { last = (*d).min(last.saturating_add(8)); *d = last; }
        }
        for y in (0..tall).rev() {
            let (row, after) = dist[y * bw..].split_at_mut(bw);
            if y + 1 < tall { near(row, &after[..bw]); }
            let mut last = 255u8;
            for d in row.iter_mut().rev() { last = (*d).min(last.saturating_add(8)); *d = last; }
        }
        let limit = (rim * 8.0) as u8;
        for y in from..to {
            // SAFETY: cada fila es de una sola franja.
            let out = unsafe { all.part(((y as i32 + y0) * w + x0) as usize, bw) };
            let py = y as f32 + 0.5;
            let f = (py - (py - cy) * pull - 0.5).clamp(0.0, bh as f32 - 1.001);
            let (iy, ty) = (f as usize, (f.fract() * 256.0) as u32);
            let (a, b) = (&under[iy * bw..][..bw], &under[(iy + 1) * bw..][..bw]);
            let i0 = (y - first) * bw;
            for x in 0..bw {
                let d = dist[i0 + x];
                if d >= limit {
                    let (ix, tx) = columns[x];
                    let p = lerp(lerp(a[ix], a[ix + 1], tx), lerp(b[ix], b[ix + 1], tx), ty);
                    out[x] = 0xff00_0000 | deep[0][(p >> 16 & 255) as usize] << 16
                        | deep[1][(p >> 8 & 255) as usize] << 8 | deep[2][(p & 255) as usize];
                    continue;
                }
                let cover = cover[i0 + x] as u32;
                if cover == 0 { continue; }
                let at = |x: usize, y: usize| dist[(y - first) * bw + x] as f32;
                let gx = at((x + 1).min(bw - 1), y) - at(x.saturating_sub(1), y);
                let gy = at(x, (y + 1).min(end - 1)) - at(x, y.saturating_sub(1).max(first));
                let len = length(gx, gy);
                let (nx, ny) = if len > 0.01 { (-gx / len, -gy / len) } else { (0.0, -1.0) };
                let (d, px) = (d as f32 / 8.0, x as f32 + 0.5);
                let lens = (1.0 - d / rim).clamp(0.0, 1.0).powi(2);
                let shift = bend * lens;
                let p = sample(px - (px - cx) * pull - nx * shift, py - (py - cy) * pull - ny * shift);
                let a = ta * (0.20 + 0.08 * (1.0 - lens));
                let spec = smooth((6.0 - d) / 6.0) * (0.01 + 0.20 * (-ny).max(0.0).powi(2)) * 1.10;
                let one = |c: usize, v: u32| {
                    let v = (v as f32 + lift) * (1.0 - a) + ink_of[c] * a;
                    (v + (255.0 - v) * spec).clamp(0.0, 255.0) as u32
                };
                let glass = 0xff00_0000 | one(0, p >> 16 & 255) << 16 | one(1, p >> 8 & 255) << 8 | one(2, p & 255);
                out[x] = lerp(out[x], glass, cover + (cover >> 7));
            }
        }
    });
    mark("forma cristal", &mut t);
    bw * bh
}

/// El cristal de una forma quieta (las cifras del reloj): si ni ella ni lo de
/// debajo han cambiado, vale el del fotograma anterior.
#[derive(Default)]
pub(crate) struct Still { key: String, mask: Vec<u8>, area: Rect, under: Vec<u32>, glass: Vec<u32> }

impl Still {
    /// `mask` dibuja la forma a pantalla completa; `render` la hace de cristal.
    pub fn draw(&mut self, fb: &mut Framebuffer, key: String, mask: &dyn Fn() -> Vec<u8>, render: &dyn Fn(&mut [u32], &[u8])) {
        let (w, h) = (fb.width, fb.height);
        if self.key != key || self.mask.len() != w * h {
            self.mask = mask();
            self.key = key;
            self.under.clear();
            let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
            for (y, row) in self.mask.chunks_exact(w).enumerate() {
                let Some(first) = row.iter().position(|m| *m > 0) else { continue };
                let last = row.iter().rposition(|m| *m > 0).unwrap_or(first);
                l = l.min(first); r = r.max(last + 1); t = t.min(y); b = y + 1;
            }
            self.area = if r > l { (l as i32, t as i32, (r - l) as i32, (b - t) as i32) } else { (0, 0, 0, 0) };
        }
        // La lente mira hasta 2 px fuera de la caja.
        let (x0, y0) = ((self.area.0 as usize).saturating_sub(2), (self.area.1 as usize).saturating_sub(2));
        let (x1, y1) = ((self.area.0 + self.area.2 + 2) as usize, (self.area.1 + self.area.3 + 2) as usize);
        let (bw, y1) = (x1.min(w) - x0, y1.min(h));
        if self.area.2 == 0 { return; }
        let same = self.under.len() == bw * (y1 - y0)
            && (y0..y1).all(|y| fb.pixels[y * w + x0..][..bw] == self.under[(y - y0) * bw..][..bw]);
        if same {
            for y in y0..y1 { fb.pixels[y * w + x0..][..bw].copy_from_slice(&self.glass[(y - y0) * bw..][..bw]); }
            return;
        }
        let grab = |from: &[u32], to: &mut Vec<u32>| {
            to.clear();
            for y in y0..y1 { to.extend_from_slice(&from[y * w + x0..][..bw]); }
        };
        grab(&fb.pixels, &mut self.under);
        render(&mut fb.pixels, &self.mask);
        grab(&fb.pixels, &mut self.glass);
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
