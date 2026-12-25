//! La ventana del escritorio como pantalla: qué tamaño lógico le toca y cómo
//! se escala la imagen a sus píxeles.
use asteroid_vm::gui::Framebuffer;

/// Pantalla mínima (a densidad 2, 360x640 dp): un móvil corriente.
const MIN: (f64, f64) = (720.0, 1280.0);
/// Máxima: más allá, dibujarla por software pesa demasiado.
const MAX: (f64, f64) = (2560.0, 2400.0);

/// Pantalla para una ventana. Tiene su misma proporción, así que al agrandar
/// la ventana crece todo, y al ensancharla cabe más.
pub fn screen_for_window(win_w: usize, win_h: usize) -> (usize, usize) {
    let (w, h) = (win_w.max(1) as f64, win_h.max(1) as f64);
    let scale = (w / MIN.0).min(h / MIN.1).max(w / MAX.0).max(h / MAX.1);
    let side = |v: f64| ((v / scale).round() as usize).max(160);
    (side(w), side(h))
}

/// Píxeles de origen que forman uno de destino, con pesos que suman 256.
#[derive(Default)]
struct Axis {
    from: usize,
    to: usize,
    spans: Vec<(u32, u32, u32)>,
    weights: Vec<u32>,
}

impl Axis {
    fn set(&mut self, from: usize, to: usize) {
        if (self.from, self.to) == (from, to) { return; }
        (self.from, self.to) = (from, to);
        self.spans.clear();
        self.weights.clear();
        let ratio = from as f64 / to as f64;
        for i in 0..to {
            let (a, b) = (i as f64 * ratio, ((i + 1) as f64 * ratio).min(from as f64));
            let first = (a as usize).min(from - 1);
            let last = ((b - 1e-9).max(a) as usize).clamp(first, from - 1);
            let start = self.weights.len();
            let mut given = 0;
            for s in first..=last {
                // Acumulado, para que la suma sea exacta.
                let covered = ((s + 1) as f64).min(b) - a;
                let upto = if s == last { 256 } else { (covered / (b - a) * 256.0).round() as u32 };
                self.weights.push(upto - given);
                given = upto;
            }
            self.spans.push((first as u32, start as u32, (last - first + 1) as u32));
        }
    }
}

/// Escala por áreas: al reducir promedia, al ampliar conserva los bordes.
#[derive(Default)]
pub struct Scaler {
    x: Axis,
    y: Axis,
}

impl Scaler {
    pub fn scale(&mut self, frame: &Framebuffer, out: &mut Vec<u32>, win_w: usize, win_h: usize) {
        if (frame.width, frame.height) == (win_w, win_h) {
            out.clone_from(&frame.pixels);
            return;
        }
        out.resize(win_w * win_h, 0);
        self.x.set(frame.width, win_w);
        self.y.set(frame.height, win_h);
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let band = win_h.div_ceil(workers).max(1);
        let x = &self.x;
        std::thread::scope(|scope| {
            for (lines, spans) in out.chunks_mut(band * win_w).zip(self.y.spans.chunks(band)) {
                let weights = &self.y.weights;
                scope.spawn(move || scale_band(frame, x, spans, weights, lines, win_w));
            }
        });
    }
}

fn scale_band(frame: &Framebuffer, x: &Axis, spans: &[(u32, u32, u32)], weights: &[u32], out: &mut [u32], win_w: usize) {
    let width = frame.width;
    let mut row = vec![[0u32; 3]; win_w];
    let mut sum = vec![[0u32; 3]; win_w];
    let mut ready = usize::MAX;
    for (line, &(first, start, count)) in out.chunks_exact_mut(win_w).zip(spans) {
        sum.fill([0; 3]);
        for k in 0..count as usize {
            let y = first as usize + k;
            let weight = weights[start as usize + k];
            if weight == 0 { continue; }
            // La fila del borde la comparten dos filas de la ventana.
            if ready != y {
                squeeze(&frame.pixels[y * width..(y + 1) * width], x, &mut row);
                ready = y;
            }
            for (s, r) in sum.iter_mut().zip(&row) {
                for c in 0..3 { s[c] += r[c] * weight; }
            }
        }
        for (dst, s) in line.iter_mut().zip(&sum) {
            let c = |v: u32| (v + 0x8000) >> 16;
            *dst = 0xff00_0000 | c(s[0]) << 16 | c(s[1]) << 8 | c(s[2]);
        }
    }
}

fn squeeze(src: &[u32], axis: &Axis, out: &mut [[u32; 3]]) {
    for (dst, &(first, start, count)) in out.iter_mut().zip(&axis.spans) {
        let (first, start, count) = (first as usize, start as usize, count as usize);
        let mut sum = [0; 3];
        for (p, w) in src[first..first + count].iter().zip(&axis.weights[start..start + count]) {
            sum[0] += (p >> 16 & 0xff) * w;
            sum[1] += (p >> 8 & 0xff) * w;
            sum[2] += (p & 0xff) * w;
        }
        *dst = sum;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_takes_the_shape_of_the_window() {
        assert_eq!(screen_for_window(360, 640), (720, 1280));
        // Más grande con la misma forma: misma pantalla, todo se escala.
        assert_eq!(screen_for_window(540, 960), (720, 1280));
        assert_eq!(screen_for_window(1080, 1920), (720, 1280));
        // Más ancha o más alta: más sitio.
        assert_eq!(screen_for_window(640, 640), (1280, 1280));
        assert_eq!(screen_for_window(360, 780), (720, 1560));
        // Formas extremas sin pasarse de tamaño ni dar cero.
        for (w, h) in [(1, 1), (3000, 80), (80, 3000), (7680, 4320)] {
            let (sw, sh) = screen_for_window(w, h);
            assert!((160..=2560).contains(&sw) && (160..=2400).contains(&sh), "{w}x{h}: {sw}x{sh}");
        }
    }

    #[test]
    fn scaling_keeps_flat_colours_and_averages() {
        let mut scaler = Scaler::default();
        let mut out = Vec::new();
        let flat = Framebuffer::new(720, 1280, 0xff12_c8ff);
        for (w, h) in [(360, 640), (333, 601), (720, 1280), (901, 1500), (1, 1)] {
            scaler.scale(&flat, &mut out, w, h);
            assert_eq!(out.len(), w * h);
            assert!(out.iter().all(|p| *p == 0xff12_c8ff), "{w}x{h}");
        }
        let mut dots = Framebuffer::new(4, 2, 0xff00_0000);
        for i in [0, 2, 5, 7] { dots.pixels[i] = 0xffff_ffff; }
        scaler.scale(&dots, &mut out, 2, 1);
        assert_eq!(out, [0xff80_8080; 2]);
    }
}
