//! La pantalla según la actividad de delante: girada si la pide horizontal, y
//! sin barras del sistema si va a pantalla completa (Android 17).
use super::*;
use std::time::{Duration, Instant};

const ACT: &str = "Landroid/app/Activity;";
/// Barras que la actividad esconde.
const STATUS: u32 = 1;
const NAV: u32 = 2;

#[derive(Default)]
pub(crate) struct Screen {
    /// El anfitrión puede cambiar de proporción (una ventana, no el M11).
    can_rotate: bool,
    /// Tamaño sin girar, mientras está girada.
    upright: Option<(i32, i32)>,
    /// Barras que pone el anfitrión, mientras la app las tiene escondidas.
    host_bars: Option<(bool, bool)>,
    /// Un gesto desde el borde las enseña un momento.
    peek: Option<Instant>,
    /// `android:screenOrientation` por paquete y descriptor de actividad.
    manifest: HashMap<(String, String), i32>,
}

impl Vm {
    /// El anfitrión sigue a `display_size` cuando la pantalla gira.
    pub fn allow_rotation(&mut self) { self.screen.can_rotate = true; }

    pub(crate) fn screen_rotated(&self) -> bool { self.screen.upright.is_some() }

    pub fn set_activity_orientation(&mut self, package: &str, descriptor: &str, value: i32) {
        self.screen.manifest.insert((package.into(), descriptor.into()), value);
    }

    pub(crate) fn requested_orientation(&self, activity: u32) -> i32 {
        // Guardado con +2: 0 es «sin pedir» y -1 es un valor válido.
        match self.obj_field(activity, ACT, "a2:orientation", "I") {
            0 => self.activity_stack.iter().find(|r| r.handle == activity)
                .and_then(|r| self.screen.manifest.get(&(r.package.clone(), r.descriptor.clone())).copied()).unwrap_or(-1),
            v => v as i32 - 2,
        }
    }
    pub(crate) fn request_orientation(&mut self, activity: u32, value: i32) {
        self.set_obj_field(activity, ACT, "a2:orientation", "I", (value + 2) as u32);
        self.sync_screen();
    }

    /// La actividad de delante esconde (o devuelve) barras del sistema.
    fn hide_bars(&mut self, bars: u32, hide: bool) {
        let Some(top) = self.activity_stack.last().map(|r| r.handle) else { return };
        let old = self.obj_field(top, ACT, "a2:hidden_bars", "I");
        self.set_obj_field(top, ACT, "a2:hidden_bars", "I", if hide { old | bars } else { old & !bars });
        self.sync_screen();
    }
    /// `View.setSystemUiVisibility`: HIDE_NAVIGATION y FULLSCREEN.
    pub(crate) fn system_ui_visibility(&mut self, v: u32) {
        self.hide_bars(STATUS, v & 4 != 0);
        self.hide_bars(NAV, v & 2 != 0);
    }
    /// `WindowInsetsController`: statusBars es 1 y navigationBars, 2.
    pub(crate) fn insets_bars(&mut self, types: u32, hide: bool) { self.hide_bars(types & (STATUS | NAV), hide); }
    /// `Window.setFlags(flags, mask)`: FLAG_FULLSCREEN.
    pub(crate) fn window_flags(&mut self, flags: u32, mask: u32) {
        if mask & 0x400 != 0 { self.hide_bars(STATUS, flags & 0x400 != 0); }
    }

    /// Dedo abajo: desde un borde, las barras escondidas asoman tres segundos.
    pub(crate) fn peek_bars(&mut self, y: i32) {
        if self.screen.host_bars.is_none() { return; }
        let edge = gui::status_bar_h() / 2;
        if y < edge || y >= self.display_height - edge {
            self.screen.peek = Some(Instant::now() + Duration::from_secs(3));
            self.sync_screen();
        }
    }

    /// Ajusta la pantalla a lo que pide la actividad de delante.
    pub(crate) fn sync_screen(&mut self) {
        if self.api_profile != ApiProfile::Android17 && self.screen.upright.is_none() && self.screen.host_bars.is_none() { return; }
        let top = self.activity_stack.last().map(|r| r.handle).filter(|_| self.api_profile == ApiProfile::Android17 && !self.is_locked());
        // SCREEN_ORIENTATION_LANDSCAPE, SENSOR_, REVERSE_ y USER_LANDSCAPE.
        let wide = self.screen.can_rotate && top.is_some_and(|t| matches!(self.requested_orientation(t), 0 | 6 | 8 | 11));
        let (w, h) = (self.display_width, self.display_height);
        match self.screen.upright {
            None if wide && w < h => {
                self.screen.upright = Some((w, h));
                self.resize_display(h, w);
            }
            Some((w, h)) if !wide => {
                self.screen.upright = None;
                self.resize_display(w, h);
            }
            _ => {}
        }
        if self.screen.peek.is_some_and(|t| t <= Instant::now()) { self.screen.peek = None; }
        let hidden = if self.screen.peek.is_some() { 0 } else { top.map_or(0, |t| self.obj_field(t, ACT, "a2:hidden_bars", "I")) };
        let host = self.screen.host_bars.unwrap_or((self.status_bar, self.nav_bar));
        let app_hides = top.is_some_and(|t| self.obj_field(t, ACT, "a2:hidden_bars", "I") != 0);
        self.screen.host_bars = app_hides.then_some(host);
        let bars = (host.0 && hidden & STATUS == 0, host.1 && hidden & NAV == 0);
        if bars != (self.status_bar, self.nav_bar) {
            (self.status_bar, self.nav_bar) = bars;
            self.services.layout_requested = true;
            self.services.resize_passes = 3;
            self.force_render = true;
        }
    }

    /// La actividad de delante sigue viva pero no ha llamado a `setContentView`.
    pub(crate) fn show_empty_window(&mut self) {
        let Some(top) = self.activity_stack.last().filter(|r| !r.finishing).map(|r| r.handle) else { return };
        if self.api_profile != ApiProfile::Android17 || self.obj_field(top, ACT, "a2:dead", "Z") != 0 { return; }
        let frame = "Landroid/widget/FrameLayout;";
        let Ok(view) = self.alloc_object(frame) else { return };
        let done = self.call_instance(view, "<init>", "(Landroid/content/Context;)V", &[view, top])
            .and_then(|_| self.call_instance(top, "setContentView", "(Landroid/view/View;)V", &[top, view]));
        if let Err(e) = done { self.log_framework(format!("ventana vacía: {e:?}")); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modern_vm() -> (Vm, u32) {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        vm.set_display(720, 1560, 2.0);
        let act = vm.alloc_object(ACT).unwrap();
        vm.activity_stack.push(ActivityStackRecord {
            handle: act, package: "a".into(), descriptor: "La/Juego;".into(), content_view: None, window: [0; 3],
            window_title: String::new(), resources: None, request_code: -1, result_code: 0, result_data: 0, finishing: false, task: 0, night: false,
        });
        (vm, act)
    }

    #[test]
    fn landscape_activity_turns_the_screen_and_back() {
        let (mut vm, act) = modern_vm();
        vm.set_activity_orientation("a", "La/Juego;", 0);
        vm.sync_screen();
        assert_eq!(vm.display_size(), (720, 1560), "el anfitrión no gira");
        vm.allow_rotation();
        vm.sync_screen();
        assert_eq!(vm.display_size(), (1560, 720));
        vm.request_orientation(act, 1);
        assert_eq!((vm.display_size(), vm.requested_orientation(act)), ((720, 1560), 1));
    }

    #[test]
    fn fullscreen_hides_only_what_it_asks_and_gives_it_back() {
        let (mut vm, _) = modern_vm();
        vm.set_status_bar(true);
        vm.set_nav_bar(true);
        vm.window_flags(0x400, 0x400);
        assert_eq!((vm.status_bar, vm.nav_bar), (false, true));
        vm.system_ui_visibility(6);
        assert_eq!((vm.status_bar, vm.nav_bar), (false, false));
        vm.activity_stack.clear();
        vm.sync_screen();
        assert_eq!((vm.status_bar, vm.nav_bar), (true, true));
    }

    /// `computeScrollOffset` avisa también del último paso.
    #[test]
    fn scroller_reports_its_last_step() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let s = "Landroid/widget/Scroller;";
        let h = vm.alloc_object(s).unwrap();
        vm.call_instance(h, "startScroll", "(IIIII)V", &[h, 0, 0, 500, 0, 0]).unwrap();
        let step = |vm: &mut Vm| match vm.call_instance(h, "computeScrollOffset", "()Z", &[h]) { Ok(Outcome::ReturnInt(v)) => v, o => panic!("{o:?}") };
        assert_eq!(step(&mut vm), 1);
        assert_eq!(vm.obj_field(h, s, "scroller:currX", "I"), 500);
        assert_eq!(step(&mut vm), 0);
    }
}
