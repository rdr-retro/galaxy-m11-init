//! Brillo de la pantalla: una sola verdad para la cortina, Ajustes y el
//! encendido del panel. El nivel (`Settings.System.screen_brightness`, 1..=255)
//! va a la luz del panel; donde no la hay (escritorio) se oscurece la imagen.

use crate::{gui, Vm};
use std::path::PathBuf;
use std::sync::{Condvar, Mutex};

/// Por debajo, algunos paneles se apagan y no se vería la barra para subirlo.
pub const LOWEST: u8 = 4;
const KEY: &str = "screen_brightness";
/// Pasos de `QsState::bar`.
pub const BAR: f32 = 65535.0;

/// La luz del panel. Cambiarla espera al refresco de la pantalla (17 ms en el
/// M11), así que lo hace un hilo aparte y solo con el último nivel pedido.
/// `lights` vacío: no es nuestra (en el escritorio, la luz es de su dueño y
/// solo se oscurece nuestra imagen).
struct Panel { lights: Vec<PathBuf>, on: bool, wanted: u8, worker: bool }

static PANEL: Mutex<Panel> = Mutex::new(Panel { lights: Vec::new(), on: false, wanted: 255, worker: false });
static ASKED: Condvar = Condvar::new();
/// Quien escribe la luz; así nadie la enciende después de apagarla.
static WRITING: Mutex<()> = Mutex::new(());

fn panel() -> std::sync::MutexGuard<'static, Panel> { PANEL.lock().unwrap_or_else(|e| e.into_inner()) }

/// Escribe lo que toca ahora; devuelve el nivel puesto (0, apagada).
fn put_light() -> u8 {
    let _turn = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let (lights, level) = { let p = panel(); (p.lights.clone(), if p.on { p.wanted } else { 0 }) };
    for l in &lights { write(l, level); }
    level
}

/// Pide un nivel sin esperar. `false`: no hay luz que mover.
fn ask(level: u8) -> bool {
    let mut p = panel();
    p.wanted = level;
    if p.lights.is_empty() { return false; }
    if !p.worker {
        p.worker = std::thread::Builder::new().name("luz".into()).stack_size(128 << 10).spawn(|| {
            let mut put = None;
            loop {
                let p = panel();
                let p = ASKED.wait_while(p, |p| !p.on || put == Some(p.wanted)).unwrap_or_else(|e| e.into_inner());
                drop(p);
                put = Some(put_light());
            }
        }).is_ok();
    }
    ASKED.notify_one();
    true
}

/// Luces de panel del núcleo: `backlight` o, como en el Galaxy M11, un `led`.
pub fn backlights() -> Vec<PathBuf> {
    ["/sys/class/backlight", "/sys/class/leds"].iter().flat_map(|base| {
        std::fs::read_dir(base).into_iter().flatten().flatten().filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            base.ends_with("backlight") || name.contains("backlight") || name.contains("lcd")
        }).map(|e| e.path())
    }).filter(|p| p.join("brightness").exists()).collect()
}

fn number(p: PathBuf) -> Option<u32> {
    std::fs::read_to_string(p).ok()?.trim().parse().ok()
}

/// Enciende la luz del panel al nivel elegido. Solo lo llama el sistema del
/// teléfono; desde entonces el brillo mueve esa luz.
pub fn light_panel() {
    let lights = backlights();
    { let mut p = panel(); p.lights = lights; p.on = true; p.wanted = gui::qs_state().brightness; }
    put_light();
}

/// Apaga la luz del panel (pantalla apagada).
pub fn dark_panel() {
    panel().on = false;
    put_light();
}

fn write(p: &std::path::Path, level: u8) {
    let max = number(p.join("max_brightness")).unwrap_or(255);
    let v = if level == 0 { 0 } else { (level as u32 * max / 255).max(1) };
    let _ = std::fs::write(p.join("brightness"), v.to_string());
}

/// El ojo distingue mucho mejor los niveles bajos: la barra va al cuadrado.
pub fn level_at(position: f32) -> u8 {
    let f = position.clamp(0.0, 1.0);
    (LOWEST as f32 + (255 - LOWEST) as f32 * f * f).round() as u8
}

/// Sitio de la barra (0..=1) para un nivel.
pub fn position_of(level: u8) -> f32 {
    (level.saturating_sub(LOWEST) as f32 / (255 - LOWEST) as f32).sqrt()
}

/// Lo que `BrightnessInfo` dice de un sitio de la barra: Android pasa esa luz
/// por la curva HLG (ITU-R BT.2100) para sacar el tanto por ciento.
pub fn linear(p: f32) -> f32 {
    (if p <= 0.5 { (p / 0.5).powi(2) } else { ((p - 0.559_910_7) / 0.178_832_77).exp() + 0.284_668_92 }) / 12.0
}

impl Vm {
    pub(crate) fn load_brightness(&mut self) {
        let level = self.settings_get("system", KEY).and_then(|v| v.trim().parse::<i32>().ok());
        if let Some(level) = level { self.show_brightness(level); }
    }

    /// Aplica un nivel sin guardarlo.
    pub(crate) fn show_brightness(&mut self, level: i32) {
        let level = level.clamp(LOWEST as i32, 255) as u8;
        // El mismo nivel que ya hay no mueve la barra de donde la dejó el dedo.
        let bar = if level == gui::qs_state().brightness { gui::qs_state().bar } else { (position_of(level) * BAR) as u16 };
        self.set_bar(level, bar);
    }

    fn set_bar(&mut self, level: u8, bar: u16) {
        let mut qs = gui::qs_state();
        (qs.brightness, qs.bar) = (level, bar);
        qs.hw_backlight = ask(level);
        if qs != gui::qs_state() {
            gui::set_qs_state(qs);
            self.force_render = true;
        }
    }

    /// Barra en un sitio (0..=1): se dibuja justo ahí, aunque la luz tenga
    /// menos escalones que píxeles la barra.
    pub(crate) fn move_brightness(&mut self, position: f32) {
        self.set_bar(level_at(position), (position.clamp(0.0, 1.0) * BAR) as u16);
    }

    /// El dedo tiene cogida la barra.
    pub fn brightness_held(&self) -> bool { self.brightness_held }

    /// Dedo sobre la barra de brillo (0 baja, 1 se mueve, 2 se levanta).
    /// `true` si el gesto es suyo; una vez cogida sigue al dedo aunque se salga.
    pub fn brightness_touch(&mut self, phase: u8, x: i32, y: i32) -> bool {
        gui::set_density(self.density);
        let count = self.notifications.len();
        if phase == 0 {
            self.brightness_held = self.status_bar && self.shade_open && self.shade_fraction > 0.999 && !self.is_locked()
                && matches!(gui::shade_hit(x, y, self.last_render_width, count), Some(gui::ShadeHit::Brightness(_)));
        }
        if !self.brightness_held { return false; }
        // El levantar puede venir sin sitio: vale el último.
        if phase < 2 {
            let b = gui::shade_layout(self.last_render_width, count).brightness;
            self.move_brightness(gui::brightness_position(b, x));
        } else {
            self.brightness_held = false;
            let level = gui::qs_state().brightness.to_string();
            self.settings_put("system", KEY, &level);
            self.brightness_changed();
        }
        true
    }

    /// Avisa a quien enseña el brillo (la página de Ajustes que hay debajo).
    pub(crate) fn brightness_changed(&mut self) {
        for l in self.display_listeners.clone() {
            let told = self.run_as_owner(&[l], |vm| vm.call_instance(l, "onDisplayChanged", "(I)V", &[l, 0]));
            if let Err(e) = told {
                let e = self.describe_vm_error(&e);
                self.log_framework(format!("onDisplayChanged falló: {e}"));
            }
        }
    }

    /// «Brillo» en Ajustes pide la barra del sistema: es la de la cortina.
    pub(crate) fn brightness_dialog(&mut self, intent: u32) -> bool {
        let action = self.obj_field(intent, "Landroid/content/Intent;", "mAction", "Ljava/lang/String;");
        let asked = self.string_value(action) == Some("com.android.intent.action.SHOW_BRIGHTNESS_DIALOG");
        if asked && self.status_bar { self.set_shade_open(true); }
        asked && self.status_bar
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_covers_every_level_and_comes_back_to_the_same_place() {
        assert_eq!((level_at(0.0), level_at(1.0)), (LOWEST, 255));
        for p in (0..255).map(|p| p as f32 / 255.0) {
            assert!(level_at(p) <= level_at(p + 1.0 / 255.0));
            assert!((position_of(level_at(p)) - p).abs() < 0.05, "{p}");
        }
    }

    #[test]
    fn settings_reads_the_same_percentage_as_the_bar() {
        // La cuenta de Ajustes: HLG de la luz normalizada.
        let gamma = |v: f32| { let v = v * 12.0; if v <= 1.0 { v.sqrt() * 0.5 } else { 0.178_832_77 * (v - 0.284_668_92).ln() + 0.559_910_7 } };
        for p in (0..=100).map(|p| p as f32 / 100.0) { assert!((gamma(linear(p)) - p).abs() < 0.01, "{p}"); }
    }

    #[test]
    fn the_finger_drags_the_bar_and_the_level_is_saved() {
        let dir = std::env::temp_dir().join(format!("a2r-brillo-{}", std::process::id()));
        let mut vm = Vm::empty();
        vm.set_data_dir(dir.clone());
        vm.set_status_bar(true);
        vm.last_render_width = 720;
        gui::set_density(vm.density);
        let b = gui::shade_layout(720, 0).brightness;
        let y = b.1 + b.3 / 2;
        assert!(!vm.brightness_touch(0, b.0 + 5, y), "cortina cerrada");
        vm.set_shade_open(true);
        assert!(vm.brightness_touch(0, b.0 + b.2 / 2, y));
        // En lo más bajo la luz apenas cambia, pero la barra sigue al dedo.
        assert!(vm.brightness_touch(1, b.0 + b.3 / 2 + 10, y));
        let before = gui::qs_state();
        assert!(vm.brightness_touch(1, b.0 + b.3 / 2 + 14, y));
        assert!(gui::qs_state().brightness == before.brightness && gui::qs_state().bar > before.bar);
        // Se sale de la barra por abajo y por la izquierda: sigue siendo suya.
        assert!(vm.brightness_touch(1, b.0 - 40, y + 300));
        assert!(vm.brightness_touch(2, 0, 0));
        assert_eq!(vm.settings_get("system", KEY), Some(LOWEST.to_string()));
        assert!(!vm.brightness_touch(1, b.0 + 5, y), "ya soltada");
        assert!(vm.settings_put("system", KEY, "200"));
        assert_eq!(gui::qs_state().brightness, 200, "lo que escribe Ajustes se aplica");
        vm.show_brightness(255);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn shade_follows_the_finger_and_settles() {
        let mut vm = Vm::empty();
        vm.set_display(720, 1280, 2.0);
        vm.set_status_bar(true);
        // Bajar desde la barra: a 320px de arrastre va por la cuarta parte.
        assert!(!vm.shade_touch(0, 360, 10), "el toque aún no captura");
        assert!(vm.shade_touch(1, 360, 330));
        assert!((vm.shade_fraction() - 0.25).abs() < 0.001, "{}", vm.shade_fraction());
        // Y vuelve con el dedo si se sube sin soltar.
        assert!(vm.shade_touch(1, 360, 170));
        assert!((vm.shade_fraction() - 0.125).abs() < 0.001, "{}", vm.shade_fraction());
        assert!(vm.shade_touch(1, 360, 330));
        assert!(vm.shade_touch(2, 360, 330), "al soltar se asienta");
        assert!(vm.shade_open() && vm.has_system_animation(), "asentándose abierta, no de golpe");
        // Abierta del todo, subirla la sigue igual y se asienta cerrada.
        vm.set_shade_open(true);
        assert!(!vm.shade_touch(0, 360, 600));
        assert!(vm.shade_touch(1, 360, 280));
        assert!((vm.shade_fraction() - 0.75).abs() < 0.001, "{}", vm.shade_fraction());
        assert!(vm.shade_touch(2, 360, 280));
        assert!(vm.has_system_animation(), "asentándose cerrada");
    }
}
