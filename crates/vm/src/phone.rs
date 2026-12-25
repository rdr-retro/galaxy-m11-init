//! Telefonía del aparato, tal como la comparten quien maneja el módem (el init
//! del móvil) y quien la enseña (barra de estado, bloqueo, `TelephonyManager`).
//! Sin módem, o en el PC, nadie la actualiza y todo dice «sin SIM».
//!
//! Aquí no hay ni IMEI, ni número, ni identificadores de la tarjeta.
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sim {
    #[default]
    Absent,
    /// Hay módem, pero aún no ha dicho cómo está la tarjeta.
    Unknown,
    NeedsPin,
    NeedsPuk,
    /// Bloqueada para otro operador.
    Locked,
    Ready,
    Broken,
}

impl Sim {
    /// `TelephonyManager.SIM_STATE_*`.
    pub fn android(self) -> i32 {
        match self {
            Sim::Unknown => 0,
            Sim::Absent => 1,
            Sim::NeedsPin => 2,
            Sim::NeedsPuk => 3,
            Sim::Locked => 4,
            Sim::Ready => 5,
            Sim::Broken => 8,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Radio {
    #[default]
    None,
    Gsm,
    Umts,
    Lte,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub sim: Sim,
    /// Registrado en una red que da servicio.
    pub registered: bool,
    pub roaming: bool,
    pub operator: String,
    pub radio: Radio,
    /// dBm: RSRP en LTE, RSSI en las demás.
    pub signal: Option<i32>,
}

impl State {
    /// Rayas, de 0 a 4, con los umbrales de Android para cada tecnología.
    pub fn bars(&self) -> u8 {
        let steps = match self.radio {
            Radio::None => return 0,
            Radio::Gsm => [-107, -103, -97, -89],
            Radio::Umts => [-112, -105, -99, -93],
            Radio::Lte => [-128, -118, -108, -98],
        };
        if !self.registered { return 0; }
        self.signal.map_or(0, |dbm| steps.iter().filter(|s| dbm >= **s).count() as u8)
    }

    /// `TelephonyManager.NETWORK_TYPE_*`.
    pub fn network_type(&self) -> i32 {
        match self.radio {
            _ if !self.registered => 0,
            Radio::None => 0,
            Radio::Gsm => 2,
            Radio::Umts => 3,
            Radio::Lte => 13,
        }
    }

    /// Lo que se lee en la barra del bloqueo.
    pub fn label(&self) -> &str {
        if self.registered && !self.operator.is_empty() { &self.operator } else { "Sin servicio" }
    }

    /// Lo que las apps necesitan saber en cuanto cambia.
    pub(crate) fn notice(&self) -> (Sim, bool, String) { (self.sim, self.registered, self.operator.clone()) }
}

static STATE: Mutex<State> =
    Mutex::new(State { sim: Sim::Absent, registered: false, roaming: false, operator: String::new(), radio: Radio::None, signal: None });

fn lock() -> MutexGuard<'static, State> { STATE.lock().unwrap_or_else(|e| e.into_inner()) }

pub fn state() -> State { lock().clone() }

pub fn set(state: State) { *lock() = state; }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_follow_android_and_need_a_network() {
        let s = |radio, dbm| State { registered: true, radio, signal: Some(dbm), ..State::default() };
        assert_eq!([-140, -120, -110, -100, -89].map(|d| s(Radio::Lte, d).bars()), [0, 1, 2, 3, 4]);
        assert_eq!(s(Radio::Gsm, -89).bars(), 4);
        assert_eq!(State { registered: false, ..s(Radio::Lte, -80) }.bars(), 0, "ver una antena no es tener red");
        assert_eq!((State::default().sim.android(), State::default().label()), (1, "Sin servicio"));
    }
}
