//! Batería y cargador del equipo, y el aviso al conectarlo.
use crate::{gui, FrameState, Vm};

impl Vm {
    /// La batería del equipo en la barra de estado, el bloqueo y las apps.
    /// Sin batería (un sobremesa) no se enseña ninguna.
    pub fn follow_host_power(&mut self) {
        // Para probar en Linux con una carpeta como la del núcleo.
        let host = match std::env::var_os("A2_POWER_DIR") {
            Some(root) => asteroid_power::read_sysfs(std::path::Path::new(&root)),
            None => asteroid_power::read(),
        };
        self.set_host_power(host);
    }

    fn set_host_power(&mut self, host: Option<asteroid_power::Power>) {
        let old = self.status_bar_state();
        let new = match host {
            Some(p) => gui::StatusBarState { battery_percent: p.level, charging: p.plugged, battery_unknown: false, ..old },
            None => gui::StatusBarState { charging: false, battery_unknown: true, ..old },
        };
        let seen = |s: &gui::StatusBarState| (s.battery_percent, s.charging, s.battery_unknown);
        if seen(&old) != seen(&new) || !self.power_known { self.set_status_bar_state(new); }
    }

    /// Avisa al conectar el cargador, no al arrancar ya conectado.
    pub(crate) fn note_power(&mut self, old: gui::StatusBarState) {
        let new = self.status_state;
        let known = std::mem::replace(&mut self.power_known, true) && !old.battery_unknown;
        if new.charging && !new.battery_unknown {
            match self.charge_anim.as_mut() {
                Some(anim) if old.charging => anim.level = new.battery_percent.min(100),
                _ if known && !old.charging => self.charge_anim = Some(gui::ChargeAnim::new(new.battery_percent)),
                _ => {}
            }
        } else if let Some(anim) = self.charge_anim.as_mut() {
            anim.dismiss();
        }
    }

    /// Mientras el aviso tapa la pantalla no se dibuja lo de debajo: las apps
    /// siguen a lo suyo y todo el procesador es para la animación.
    pub(crate) fn charging_covers(&mut self, width: usize, height: usize) -> bool {
        if !self.charge_anim.as_ref().is_some_and(|a| a.covers(width, height)) { return false; }
        let _ = self.poll_system_services();
        self.charge_anim.is_some()
    }

    /// La animación de carga otra vez, para poder medirla sin desenchufar.
    pub fn replay_charging(&mut self) {
        self.charge_anim = Some(gui::ChargeAnim::new(self.status_state.battery_percent));
        self.force_render = true;
    }

    /// ¿Hay un aviso del sistema moviéndose?
    pub fn overlay_moving(&self) -> bool {
        self.charge_anim.is_some() || self.power_panel.as_ref().is_some_and(|p| p.moving())
    }

    /// El menú de apagado tapa la pantalla: lo de debajo se queda quieto.
    pub(crate) fn power_covers(&mut self, width: usize, height: usize) -> bool {
        if !self.power_menu || self.force_render || !self.power_panel.as_ref().is_some_and(|p| p.covers(width, height)) { return false; }
        let _ = self.poll_system_services();
        self.power_menu && !self.force_render
    }

    /// Pone el menú de apagado encima de lo que se acaba de dibujar.
    pub(crate) fn overlay_power(&mut self, out: FrameState) -> FrameState {
        let Some(panel) = self.power_panel.as_mut() else { return out };
        if !self.power_menu { panel.leave(); }
        match out {
            FrameState::Drawn(fb) => panel.set_base(fb),
            FrameState::Unchanged if panel.base.is_none() || !panel.moving() => return out,
            FrameState::Unchanged => {}
            FrameState::NoContent => return out,
        }
        if let Some(fb) = panel.frame() { return FrameState::Drawn(std::sync::Arc::new(fb)); }
        self.force_render = true;
        let base = self.power_panel.take().and_then(|p| p.base);
        base.map_or(FrameState::Unchanged, FrameState::Drawn)
    }

    /// Un toque quita el aviso.
    pub fn dismiss_charging(&mut self) {
        if let Some(anim) = self.charge_anim.as_mut() { anim.dismiss(); }
    }

    /// Pone el aviso de carga encima de lo que se acaba de dibujar.
    pub(crate) fn overlay_charging(&mut self, out: FrameState) -> FrameState {
        let Some(anim) = self.charge_anim.as_mut() else { return out };
        match out {
            FrameState::Drawn(fb) => anim.set_base(fb),
            FrameState::Unchanged => {}
            FrameState::NoContent => return out,
        }
        if anim.base.is_none() { return FrameState::Unchanged; }
        if let Some(fb) = anim.frame() { return FrameState::Drawn(std::sync::Arc::new(fb)); }
        // Lo de debajo ha podido cambiar mientras tanto.
        self.force_render = true;
        let base = self.charge_anim.take().and_then(|a| a.base);
        base.map_or(FrameState::Unchanged, FrameState::Drawn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animates_only_when_plugged_in() {
        let mut vm = Vm::empty();
        let state = |charging| gui::StatusBarState { charging, ..gui::StatusBarState::default() };
        vm.set_status_bar_state(state(true));
        assert!(vm.charge_anim.is_none(), "arrancar enchufado no avisa");
        vm.set_status_bar_state(state(false));
        assert!(vm.charge_anim.is_none());
        vm.set_status_bar_state(state(true));
        assert!(vm.charge_anim.is_some(), "conectar sí");
    }

    #[test]
    fn desktop_shows_no_battery() {
        let mut vm = Vm::empty();
        vm.set_host_power(None);
        assert!(vm.status_bar_state().battery_unknown);
        assert!(vm.charge_anim.is_none());
        let on = |plugged| Some(asteroid_power::Power { level: 40, plugged, charging: plugged });
        // Aparece una batería ya enchufada: no es conectar el cargador.
        vm.set_host_power(on(true));
        assert!(vm.charge_anim.is_none());
        assert_eq!((vm.status_bar_state().battery_percent, vm.status_bar_state().battery_unknown), (40, false));
        vm.set_host_power(on(false));
        vm.set_host_power(on(true));
        assert!(vm.charge_anim.is_some());
    }
}
