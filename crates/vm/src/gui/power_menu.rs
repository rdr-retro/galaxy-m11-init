//! Menú de apagado al estilo de Android 10: lo que haya en pantalla se
//! desenfoca y salen dos tarjetas junto al botón de encendido. Los dibujos son
//! iconos de Material (Apache 2.0).

use super::charging::{ease, gaussian_blur};
use super::keyguard::ModernText;
use super::systemui17::draw_vector;
use super::*;
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    PowerOff,
    Reboot,
    Recovery,
}

pub const POWER_MENU: [(PowerAction, &str); 3] = [
    (PowerAction::PowerOff, "Apagar"),
    (PowerAction::Reboot, "Reiniciar"),
    (PowerAction::Recovery, "Recovery"),
];

const ICONS: [&str; 3] = [
    "M13,3h-2v10h2V3zM17.83,5.17l-1.42,1.42C17.99,7.86 19,9.81 19,12c0,3.87 -3.13,7 -7,7s-7,-3.13 -7,-7c0,-2.19 1.01,-4.14 2.58,-5.42L6.17,5.17C4.23,6.82 3,9.26 3,12c0,4.97 4.03,9 9,9s9,-4.03 9,-9c0,-2.74 -1.23,-5.18 -3.17,-6.83z",
    "M12,5V1L7,6l5,5V7c3.31,0 6,2.69 6,6s-2.69,6 -6,6 -6,-2.69 -6,-6H4c0,4.42 3.58,8 8,8s8,-3.58 8,-8 -3.58,-8 -8,-8z",
    "M22.7,19l-9.1,-9.1c0.9,-2.3 0.4,-5 -1.5,-6.9 -2,-2 -5,-2.4 -7.4,-1.3L9,6 6,9 1.6,4.7C0.4,7.1 0.9,10.1 2.9,12.1c1.9,1.9 4.6,2.4 6.9,1.5l9.1,9.1c0.4,0.4 1,0.4 1.4,0l2.3,-2.3c0.5,-0.4 0.5,-1.1 0.1,-1.4z",
];

/// Segundos de entrada y de salida.
const IN: f32 = 0.24;
const OUT: f32 = 0.16;
/// Desviación típica del desenfoque (dp) y luz que le queda al fondo.
const SIGMA_DP: f32 = 14.0;
const LIGHT: f32 = 0.7;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PowerMenuHit {
    Item(PowerAction),
    /// Fuera de las tarjetas: cancelar.
    Close,
}

/// Dónde va cada opción: x, y, ancho y alto. La última tiene tarjeta propia.
fn cell(i: usize, width: i32, height: i32) -> (i32, i32, i32, i32) {
    let (w, h, gap) = (dp(104.0), dp(96.0), dp(12.0));
    let last = POWER_MENU.len() - 1;
    let all = h * POWER_MENU.len() as i32 + gap;
    // A la altura del botón, algo por encima del centro.
    let top = (height * 43 / 100 - all / 2).max(status_bar_h());
    (width - w - dp(12.0), top + h * i as i32 + if i == last { gap } else { 0 }, w, h)
}

pub fn power_menu_hit(x: i32, y: i32, width: i32, height: i32) -> Option<PowerMenuHit> {
    let hit = POWER_MENU.iter().enumerate().find(|(i, _)| {
        let (l, t, w, h) = cell(*i, width, height);
        (l..l + w).contains(&x) && (t..t + h).contains(&y)
    });
    Some(hit.map_or(PowerMenuHit::Close, |(_, (a, _))| PowerMenuHit::Item(*a)))
}

#[derive(Default)]
pub struct PowerPanel {
    /// Desde su primer fotograma: prepararlo no se come la entrada.
    since: Option<Instant>,
    leaving: Option<Instant>,
    /// Lo que había debajo al abrirlo, quieto hasta que se cierra.
    pub base: Option<Arc<Framebuffer>>,
    blurred: Vec<u32>,
    /// Ya se ha enseñado entero y no ha cambiado nada.
    still: bool,
}

impl PowerPanel {
    pub fn set_base(&mut self, base: Arc<Framebuffer>) {
        self.base = Some(base);
        self.blurred.clear();
        self.still = false;
    }

    pub fn leave(&mut self) { self.leaving.get_or_insert_with(Instant::now); }

    /// ¿Hace falta otro fotograma?
    pub fn moving(&self) -> bool { !self.still || self.leaving.is_some() }

    pub fn covers(&self, width: usize, height: usize) -> bool {
        self.leaving.is_none() && self.base.as_ref().is_some_and(|b| (b.width, b.height) == (width, height))
    }

    /// Cuánto se ve ahora (0 a 1); `None` cuando ha terminado de irse.
    fn shown(&self) -> Option<f32> {
        let come = self.since.map_or(0.0, |s| ease(s.elapsed().as_secs_f32() / IN));
        let gone = self.leaving.map_or(0.0, |s| s.elapsed().as_secs_f32() / OUT);
        (gone < 1.0).then(|| come * (1.0 - gone))
    }

    pub fn frame(&mut self) -> Option<Framebuffer> {
        self.base.as_ref()?;
        self.since.get_or_insert_with(Instant::now);
        let shown = self.shown()?;
        self.still = shown >= 1.0;
        self.frame_at(shown)
    }

    fn frame_at(&mut self, shown: f32) -> Option<Framebuffer> {
        let base = self.base.clone()?;
        let sigma = SIGMA_DP * density();
        let mut fb = if base.recorded() {
            let mut fb = Framebuffer::screen(base.width, base.height, 0xff00_0000);
            if shown < 1.0 { fb.place(&base, (0.0, 0.0), 1.0); }
            fb.rec_blurred(&base, sigma, LIGHT, shown);
            fb
        } else {
            if self.blurred.len() != base.pixels.len() { self.blurred = gaussian_blur(&base, sigma, LIGHT); }
            let mix = (shown * 256.0) as u32;
            let pixels = base.pixels.iter().zip(&self.blurred).map(|(&a, &b)| mix_opaque(a, b, mix)).collect();
            Framebuffer { width: base.width, height: base.height, pixels, rec: None }
        };
        draw_cards(&mut fb, shown);
        fb.seal();
        Some(fb)
    }
}

/// Las tarjetas, entrando desde el borde del botón.
fn draw_cards(fb: &mut Framebuffer, shown: f32) {
    let _text = ModernText::on();
    let (width, height) = (fb.width as i32, fb.height as i32);
    let all = (0, 0, width, height);
    let (card, ink) = if lock_dark() { (0xff20_2124, 0xffe8_eaed) } else { (0xffff_ffff, 0xff3c_4043) };
    let fade = |c: u32| ((c >> 24) as f32 * shown + 0.5) as u32 * (1 << 24) | c & 0x00ff_ffff;
    let slide = ((1.0 - shown) * dp(40.0) as f32).round() as i32;
    let last = POWER_MENU.len() - 1;
    for (from, to) in [(0, last - 1), (last, last)] {
        let ((x, y, w, _), (_, end, _, h)) = (cell(from, width, height), cell(to, width, height));
        let (x, tall, rad) = (x + slide, end + h - y, dp(20.0));
        let box_ = (x as f32, (y + dp(3.0)) as f32, (x + w) as f32, (y + tall + dp(3.0)) as f32);
        fb.rec_shadow(all, box_, rad as f32, dp(14.0) as f32, fade(0x4000_0000));
        fill_round(fb, (x, y, w, tall), rad, fade(card));
    }
    for (i, (_, label)) in POWER_MENU.iter().enumerate() {
        let (x, y, w, h) = cell(i, width, height);
        let x = x + slide;
        let (icon, size) = (dp(26.0), sp(13.0));
        let top = y + (h - icon - dp(10.0) - line_height(size)) / 2;
        draw_vector(fb, &[(ICONS[i], fade(ink))], 24.0, 24.0, ((x + (w - icon) / 2) as f32, top as f32, icon as f32, icon as f32), false);
        let left = x + (w - measure_text(label, size, false)) / 2;
        draw_text(fb, all, left, top + icon + dp(10.0), label, size, false, fade(ink));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_card_answers_where_it_is_drawn() {
        set_density(2.0);
        for (i, (action, _)) in POWER_MENU.iter().enumerate() {
            let (x, y, w, h) = cell(i, 720, 1560);
            assert!(x > 0 && x + w <= 720 && y > 0 && y + h < 1560);
            assert_eq!(power_menu_hit(x + w / 2, y + h / 2, 720, 1560), Some(PowerMenuHit::Item(*action)));
        }
        assert_eq!(power_menu_hit(100, 700, 720, 1560), Some(PowerMenuHit::Close));
    }

    #[test]
    fn comes_in_stays_still_and_leaves() {
        set_density(2.0);
        let mut p = PowerPanel::default();
        assert!(p.frame().is_none(), "sin nada debajo no pinta");
        p.set_base(Arc::new(Framebuffer { width: 720, height: 1560, pixels: vec![0xff40_80c0; 720 * 1560], rec: None }));
        let full = p.frame_at(1.0).unwrap();
        // Fondo liso: el desenfoque solo lo oscurece.
        assert_eq!(full.pixels[720 * 1400 + 50], 0xff2d_5a86);
        p.frame().unwrap();
        assert!(p.moving());
        std::thread::sleep(std::time::Duration::from_millis(260));
        p.frame().unwrap();
        assert!(!p.moving() && p.covers(720, 1560));
        p.leave();
        std::thread::sleep(std::time::Duration::from_millis(180));
        assert!(p.moving() && p.frame().is_none());
    }
}
