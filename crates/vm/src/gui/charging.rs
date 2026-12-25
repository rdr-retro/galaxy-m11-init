//! Aviso de «cargador conectado»: lo que haya en pantalla se desenfoca y sale
//! la batería del sistema en grande, llenándose hasta su nivel. Dibujo propio.

use super::keyguard::{ModernText, BOLT};
use super::systemui17::draw_vector;
use super::*;
use std::sync::Arc;
use std::time::Instant;

/// Segundos de entrada, hasta empezar a irse y de salida.
const IN: f32 = 0.35;
const HOLD: f32 = 3.0;
const OUT: f32 = 0.4;
/// Desviación típica del desenfoque (dp).
const SIGMA_DP: f32 = 13.0;
/// El desenfoque se calcula a un cuarto del tamaño: a esa sigma no se nota.
const SHRINK: usize = 4;
/// Lo que queda de luz en el fondo.
const LIGHT: f32 = 0.64;
const GREEN: u32 = 0x001e_cb4f;

pub struct ChargeAnim {
    /// Desde su primer fotograma: prepararlo no se come la entrada.
    since: Option<Instant>,
    /// Segundo en que empieza a irse.
    leave: f32,
    pub level: u8,
    /// Lo que había debajo al empezar; se queda quieto hasta el final.
    pub base: Option<Arc<Framebuffer>>,
    /// Ese fotograma, desenfocado y oscurecido. Se hace una sola vez.
    blurred: Vec<u32>,
    shapes: Option<Battery>,
}

pub(super) fn ease(t: f32) -> f32 { 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3) }

impl ChargeAnim {
    pub fn new(level: u8) -> ChargeAnim {
        ChargeAnim { since: None, leave: HOLD, level: level.min(100), base: None, blurred: Vec::new(), shapes: None }
    }

    fn now(&self) -> f32 { self.since.map_or(0.0, |s| s.elapsed().as_secs_f32()) }

    /// Desconectado antes de acabar: se va ya.
    pub fn dismiss(&mut self) { self.leave = self.leave.min(self.now()); }

    /// Hay algo nuevo debajo (bloqueo, giro): se vuelve a preparar.
    pub fn set_base(&mut self, base: Arc<Framebuffer>) {
        self.base = Some(base);
        self.blurred.clear();
    }

    /// ¿Tapa la pantalla, sin necesitar que se dibuje lo de debajo?
    pub fn covers(&self, width: usize, height: usize) -> bool {
        self.now() < self.leave + OUT && self.base.as_ref().is_some_and(|b| (b.width, b.height) == (width, height))
    }

    /// El fotograma de ahora encima de `base`; `None` cuando ha terminado.
    pub fn frame(&mut self) -> Option<Framebuffer> {
        self.base.as_ref()?;
        self.prepare();
        self.since.get_or_insert_with(Instant::now);
        self.frame_at(self.now())
    }

    fn prepare(&mut self) {
        let Some(base) = self.base.as_ref().filter(|b| !b.recorded()) else { return };
        if self.blurred.len() != base.pixels.len() { self.blurred = gaussian_blur(base, SIGMA_DP * density(), LIGHT); }
    }

    fn frame_at(&mut self, t: f32) -> Option<Framebuffer> {
        if t >= self.leave + OUT { return None; }
        self.prepare();
        let base = self.base.clone()?;
        let shown = ease(t / IN).min(1.0 - ease((t - self.leave) / OUT));
        let (width, height) = (base.width, base.height);
        let look = Look::new(width, height, self.level, t, shown);
        if base.recorded() {
            let mut fb = Framebuffer::screen(width, height, 0xff00_0000);
            if shown < 1.0 { fb.place(&base, (0.0, 0.0), 1.0); }
            fb.rec_blurred(&base, SIGMA_DP * density(), LIGHT, shown);
            look.record(&mut fb, &base);
            look.draw_label(&mut fb);
            fb.seal();
            return Some(fb);
        }
        if self.shapes.as_ref().is_none_or(|s| s.whole != look.whole) { self.shapes = Some(Battery::new(&look)); }
        let (shapes, blurred) = (self.shapes.as_ref()?, &self.blurred);
        let mix = (shown * 256.0) as u32;
        let mut pixels = vec![0u32; width * height];
        in_bands(&mut pixels, width, |y0, rows| {
            let from = y0 * width;
            let (old, soft) = (&base.pixels[from..from + rows.len()], &blurred[from..from + rows.len()]);
            if mix == 256 {
                rows.copy_from_slice(soft);
            } else {
                for ((d, &a), &b) in rows.iter_mut().zip(old).zip(soft) { *d = mix_opaque(a, b, mix); }
            }
            for (i, row) in rows.chunks_exact_mut(width).enumerate() { shapes.row(&look, (y0 + i) as i32, row); }
        });
        let mut fb = Framebuffer { width, height, pixels, rec: None };
        look.draw_label(&mut fb);
        Some(fb)
    }
}

/// Desenfoque gaussiano separable de la imagen entera (sigma en píxeles), y
/// con `light` de luz.
pub(super) fn gaussian_blur(fb: &Framebuffer, sigma: f32, light: f32) -> Vec<u32> {
    let (w, h) = (fb.width, fb.height);
    if w == 0 || h == 0 { return Vec::new(); }
    let (sw, sh) = (w.div_ceil(SHRINK), h.div_ceil(SHRINK));
    let mut small = vec![[0f32; 3]; sw * sh];
    for sy in 0..sh {
        let ys = sy * SHRINK..((sy + 1) * SHRINK).min(h);
        for sx in 0..sw {
            let xs = sx * SHRINK..((sx + 1) * SHRINK).min(w);
            let (mut sum, n) = ([0u32; 3], (ys.len() * xs.len()) as f32);
            for y in ys.clone() {
                for p in &fb.pixels[y * w + xs.start..y * w + xs.end] {
                    sum[0] += p >> 16 & 255;
                    sum[1] += p >> 8 & 255;
                    sum[2] += p & 255;
                }
            }
            small[sy * sw + sx] = sum.map(|c| c as f32 / n);
        }
    }
    let s = (sigma / SHRINK as f32).max(0.1);
    let reach = (s * 3.0).ceil() as i32;
    let mut kernel: Vec<f32> = (-reach..=reach).map(|i| (-(i * i) as f32 / (2.0 * s * s)).exp()).collect();
    let total: f32 = kernel.iter().sum();
    kernel.iter_mut().for_each(|k| *k /= total);
    // Una pasada por filas que deja el resultado traspuesto: dos dan la imagen.
    let pass = |src: &[[f32; 3]], w: usize, h: usize| {
        let mut out = vec![[0f32; 3]; w * h];
        for y in 0..h {
            let row = &src[y * w..(y + 1) * w];
            for x in 0..w {
                let mut c = [0f32; 3];
                for (k, i) in kernel.iter().zip(x as i32 - reach..) {
                    let p = row[i.clamp(0, w as i32 - 1) as usize];
                    for j in 0..3 { c[j] += p[j] * k; }
                }
                out[x * h + y] = c;
            }
        }
        out
    };
    let small = pass(&pass(&small, sw, sh), sh, sw);
    // De vuelta a su tamaño, bilineal.
    let spot = |v: usize, max: usize| {
        let f = ((v as f32 + 0.5) / SHRINK as f32 - 0.5).clamp(0.0, (max - 1) as f32);
        (f as usize, (f as usize + 1).min(max - 1), f.fract())
    };
    let columns: Vec<_> = (0..w).map(|x| spot(x, sw)).collect();
    let mut out = vec![0u32; w * h];
    in_bands(&mut out, w, |y0, rows| {
        let mut line = vec![[0f32; 3]; sw];
        for (i, row) in rows.chunks_exact_mut(w).enumerate() {
            let (a, b, f) = spot(y0 + i, sh);
            for (x, l) in line.iter_mut().enumerate() {
                let (p, q) = (small[a * sw + x], small[b * sw + x]);
                *l = std::array::from_fn(|j| (p[j] + (q[j] - p[j]) * f) * light);
            }
            for (d, &(a, b, f)) in row.iter_mut().zip(&columns) {
                let c: [u32; 3] = std::array::from_fn(|j| (line[a][j] + (line[b][j] - line[a][j]) * f + 0.5) as u32);
                *d = 0xff00_0000 | c[0] << 16 | c[1] << 8 | c[2];
            }
        }
    });
    out
}

/// Medidas y momento del icono de batería (24x13 y su rayo) en el centro.
struct Look {
    w: f32,
    h: f32,
    whole: f32,
    /// Una unidad del icono: 24 de cuerpo y 7 de rayo.
    u: f32,
    x0: f32,
    y0: f32,
    level: u8,
    t: f32,
    shown: f32,
    filled: f32,
    pulse: f32,
}

impl Look {
    fn new(w: usize, h: usize, level: u8, t: f32, shown: f32) -> Look {
        let (w, h) = (w as f32, h as f32);
        // En píxeles enteros: crece sin rehacer la forma en cada fotograma.
        let whole = ((w.min(h) * 0.62).min(280.0 * density()) * (0.8 + 0.2 * shown)).round().max(1.0);
        let u = whole / 31.0;
        Look {
            w, h, whole, u, x0: (w - whole) / 2.0, y0: (h - 13.0 * u) / 2.0, level, t, shown,
            filled: level as f32 / 100.0 * ease((t - 0.2) / 1.3),
            pulse: 0.5 + 0.5 * (t * 3.6).sin(),
        }
    }

    fn argb(&self, rgb: u32, a: f32) -> u32 { ((a * self.shown).clamp(0.0, 1.0) * 255.0 + 0.5) as u32 * 0x0100_0000 | rgb }

    /// La batería, para la GPU: halo, cuerpo, nivel con su ola y brillo.
    fn record(&self, fb: &mut Framebuffer, base: &Framebuffer) {
        let (u, t) = (self.u, self.t);
        let (x, y, bw, bh) = (self.x0, self.y0, 24.0 * u, 13.0 * u);
        let (whole, rad) = ((x, y, x + bw, y + bh), 4.0 * u);
        let all = (0, 0, fb.width as i32, fb.height as i32);
        fb.rec_shadow(all, whole, rad, 5.0 * u, self.argb(GREEN, 2.0 * (0.22 + 0.16 * self.pulse)));
        let Some(saved) = fb.push_round([whole.0, whole.1, whole.2, whole.3], rad) else { return };
        // El halo es solo de fuera: dentro se vuelve a ver el fondo.
        fb.rec_blurred(base, SIGMA_DP * density(), LIGHT, 1.0);
        fb.rec_fill([x, y, x + bw, y + bh], self.argb(0x00ff_ffff, 0.35));
        let green = self.argb(GREEN, 1.0);
        let edge = x + bw * self.filled;
        let (top, tall) = (y.floor() as i32, bh.ceil() as i32 + 1);
        let swell = 0.35 * u * (self.filled * 8.0).min(1.0);
        if self.level >= 100 || self.filled >= 1.0 {
            fb.rec_fill([x, y, edge, y + bh], green);
        } else if self.filled > 0.0 {
            // La ola es una imagen de dos vueltas que se desliza hacia arriba.
            let start = (edge - swell).floor();
            fb.rec_fill([x, y, start, y + bh], green);
            let turn = std::f32::consts::TAU / 0.75 * u;
            let wide = (2.0 * swell).ceil() as usize + 2;
            let high = tall as usize + turn.ceil() as usize + 1;
            let mut cover = Vec::with_capacity(wide * high);
            for row in 0..high {
                let e = (row as f32 / u * 0.75).sin() * swell + edge - start;
                cover.extend((0..wide).map(|c| (e - c as f32).clamp(0.0, 1.0)));
            }
            let mask = crate::record::mask(wide, high, &cover);
            let gone = (t * 5.0 / 0.75 * u).rem_euclid(turn);
            let clip = (start as i32, top, wide as i32, tall);
            fb.rec_mask(&mask, clip, start as i32, top - gone.round() as i32, green);
        }
        // Brillo inclinado que cruza lo lleno.
        let reach = 2.6 * u;
        let lean = 0.35 * bh;
        let (sw, half) = ((2.0 * 2.4 * reach + lean).ceil() as usize, 2.4 * reach);
        let mut cover = Vec::with_capacity(sw * tall as usize);
        for row in 0..tall {
            cover.extend((0..sw).map(|c| {
                let s = (c as f32 + 0.5 - half - lean + row as f32 * 0.35) / reach;
                if s.abs() < 2.4 { (-s * s).exp() } else { 0.0 }
            }));
        }
        let mask = crate::record::mask(sw, tall as usize, &cover);
        let shine = x + bw * ((t * 0.75).fract() * 1.6 - 0.3);
        let clip = (x as i32, top, (edge - x) as i32, tall);
        fb.rec_mask(&mask, clip, (shine - half - lean) as i32, top, self.argb(0x00ff_ffff, 0.4));
        fb.pop_round(saved);
    }

    /// El porcentaje y el rayo, que late despacio.
    fn draw_label(&self, fb: &mut Framebuffer) {
        let _text = ModernText::on();
        let u = self.u;
        let text = ((self.level as f32 * ease((self.t - 0.2) / 1.3)).round() as u32).to_string();
        let size = 8.6 * u;
        let (tw, lh) = (measure_text(&text, size, true), line_height(size));
        let at = ((self.x0 + 12.0 * u) as i32 - tw / 2, (self.y0 + 6.5 * u) as i32 - lh / 2);
        let shadow = TextShadow { radius: 0.9 * u, dx: 0.0, dy: 0.0, color: self.argb(0, 0.45) };
        draw_text_shadowed(fb, (0, 0, self.w as i32, self.h as i32), at.0, at.1, &text, size, true, self.argb(0x00ff_ffff, 1.0), shadow);
        let k = 1.0 + 0.08 * self.pulse;
        let (rw, rh) = (8.0 * u * k, 11.0 * u * k);
        let (cx, cy) = (self.x0 + 27.0 * u, self.h / 2.0);
        draw_vector(fb, &[(BOLT, self.argb(0x00ff_ffff, 1.0))], 15.0, 20.0, (cx - rw / 2.0, cy - rh / 2.0, rw, rh), false);
    }
}

/// La forma del cuerpo y su halo a un tamaño, por píxel: no cambia mientras
/// se llena.
struct Battery {
    whole: f32,
    left: i32,
    top: i32,
    width: usize,
    /// Cobertura del cuerpo y fuerza del halo.
    pixels: Vec<(f32, f32)>,
}

impl Battery {
    fn new(look: &Look) -> Battery {
        let (u, x0, y0) = (look.u, look.x0, look.y0);
        let (bw, bh, r, glow) = (24.0 * u, 13.0 * u, 4.0 * u, 5.0 * u);
        let (left, top) = ((x0 - glow * 2.0) as i32, (y0 - glow * 2.0) as i32);
        let (right, bottom) = ((x0 + bw + glow * 2.0) as i32, (y0 + bh + glow * 2.0) as i32);
        let mut pixels = Vec::with_capacity(((right - left) * (bottom - top)).max(0) as usize);
        for y in top..bottom {
            let dy = (y as f32 + 0.5 - y0 - bh / 2.0).abs() - bh / 2.0 + r;
            for x in left..right {
                // Distancia al rectángulo redondeado (negativa dentro).
                let dx = (x as f32 + 0.5 - x0 - bw / 2.0).abs() - bw / 2.0 + r;
                let d = (dx.max(0.0) * dx.max(0.0) + dy.max(0.0) * dy.max(0.0)).sqrt() + dx.max(dy).min(0.0) - r;
                let inside = (0.5 - d).clamp(0.0, 1.0);
                let halo = if inside < 1.0 { (-(d * d) / (glow * glow * 0.8)).exp() * (1.0 - inside) } else { 0.0 };
                pixels.push((inside, halo));
            }
        }
        Battery { whole: look.whole, left, top, width: (right - left).max(0) as usize, pixels }
    }

    /// Pinta lo suyo en la fila `y` de la pantalla.
    fn row(&self, look: &Look, y: i32, row: &mut [u32]) {
        if self.width == 0 || y < self.top { return; }
        let Some(line) = self.pixels.chunks_exact(self.width).nth((y - self.top) as usize) else { return };
        let (u, t) = (look.u, look.t);
        let (py, bw) = (y as f32 + 0.5, 24.0 * u);
        // Borde del nivel, con una ola mientras no esté llena.
        let wave = if look.level < 100 { (py / u * 0.75 + t * 5.0).sin() * 0.35 * u } else { 0.0 };
        let edge = look.x0 + bw * look.filled + wave * (look.filled * 8.0).min(1.0);
        let shine = look.x0 + bw * ((t * 0.75).fract() * 1.6 - 0.3);
        let halo_now = 0.22 + 0.16 * look.pulse;
        for (x, &(inside, halo)) in (self.left..).zip(line) {
            let Some(d) = usize::try_from(x).ok().and_then(|x| row.get_mut(x)) else { continue };
            let mut put = |rgb: u32, a: f32| {
                let c = look.argb(rgb, a);
                if c >> 24 != 0 { *d = blend_on_opaque(c, *d); }
            };
            if halo > 0.002 { put(GREEN, halo * halo_now); }
            if inside > 0.0 {
                let px = x as f32 + 0.5;
                let on = (edge - px + 0.5).clamp(0.0, 1.0);
                if on < 1.0 { put(0x00ff_ffff, 0.35 * inside * (1.0 - on)); }
                if on > 0.0 {
                    put(GREEN, inside * on);
                    let s = (px - shine + (py - look.y0) * 0.35) / (2.6 * u);
                    if s.abs() < 2.4 { put(0x00ff_ffff, inside * on * 0.4 * (-s * s).exp()); }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tablero blanco y negro: lo más duro que puede haber debajo.
    fn board(w: usize, h: usize) -> Arc<Framebuffer> {
        let pixels = (0..w * h).map(|i| if (i % w / 40 + i / w / 40) % 2 == 0 { 0xffff_ffff } else { 0xff00_0000 }).collect();
        Arc::new(Framebuffer { width: w, height: h, pixels, rec: None })
    }

    #[test]
    fn blur_keeps_flat_colour_and_size() {
        let flat = Framebuffer { width: 101, height: 67, pixels: vec![0xff64_c800; 101 * 67], rec: None };
        assert_eq!(gaussian_blur(&flat, 20.0, LIGHT), vec![0xff40_8000; 101 * 67], "mismo color, con menos luz");
        let soft = gaussian_blur(&board(200, 200), 26.0, LIGHT);
        let mut inner = (60..140).flat_map(|y| &soft[y * 200 + 60..y * 200 + 140]);
        assert!(inner.all(|p| (57..107).contains(&(p & 255))), "el tablero queda gris");
    }

    #[test]
    fn animation_fills_and_ends() {
        let _turn = crate::profile_turn();
        set_density(2.0);
        let (w, h) = (720, 1280);
        let base = board(w, h);
        let mut anim = ChargeAnim::new(80);
        anim.set_base(base.clone());
        let first = anim.frame_at(0.0).unwrap();
        assert!(first.pixels.iter().zip(&base.pixels).filter(|(a, b)| (**a & 255).abs_diff(**b & 255) > 8).count() < 200, "empieza sin salto");
        let green = |fb: &Framebuffer| fb.pixels.iter().filter(|p| (**p >> 8 & 255) > (**p >> 16 & 255) + 120).count();
        let early = green(&anim.frame_at(0.4).unwrap());
        let full = anim.frame_at(2.0).unwrap();
        assert!(green(&full) > early * 2, "se va llenando: {early} -> {}", green(&full));
        // Fuera de la batería, el fondo ya no tiene bordes duros.
        assert!(full.pixels[..w * 100].chunks(w).all(|row| row.windows(2).all(|p| (p[0] & 255).abs_diff(p[1] & 255) < 8)));
        assert!(anim.frame_at(HOLD + OUT).is_none());
        anim.dismiss();
        assert!(anim.frame_at(OUT + 0.1).is_none(), "al desconectar se va");
        // Pantallas pequeñas y apaisadas: sin salirse.
        for (w, h) in [(120, 90), (1560, 720), (1, 1)] {
            let mut anim = ChargeAnim::new(100);
            anim.set_base(board(w, h));
            anim.frame_at(1.0).unwrap();
        }
    }
}
