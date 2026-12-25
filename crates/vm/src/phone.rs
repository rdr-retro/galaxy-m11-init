//! Telefonía del aparato, tal como la comparten quien maneja el módem (el init
//! del móvil) y quien la enseña (barra de estado, bloqueo, `TelephonyManager`).
//! Sin módem, o en el PC, nadie la actualiza y todo dice «sin SIM».
//!
//! Aquí no hay ni IMEI, ni número, ni identificadores de la tarjeta.
use std::sync::mpsc::{channel, Receiver, Sender};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallState { Ringing, Dialing, Talking, Held }

/// Sin `Debug` a propósito: lleva un número de teléfono.
#[derive(Clone, PartialEq, Eq)]
pub struct Call {
    pub id: u8,
    pub state: CallState,
    /// `None` si llega oculto.
    pub number: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    /// Llama a un número: cifras y, si acaso, un `+` delante.
    Dial(String),
    Answer(u8),
    HangUp(u8),
    /// Retiene la llamada o la recupera: es la misma orden.
    Hold(u8),
    /// Tono del teclado: la llamada y la tecla (`0`-`9`, `*`, `#`).
    Tone(u8, u8),
    Mute(bool),
    Speaker(bool),
}

/// Micrófono silenciado y altavoz puesto. Cada llamada empieza sin ellos.
static MUTED: AtomicBool = AtomicBool::new(false);
static SPEAKER: AtomicBool = AtomicBool::new(false);

pub(crate) fn muted() -> bool { MUTED.load(Relaxed) }
pub(crate) fn speaker() -> bool { SPEAKER.load(Relaxed) }

/// Solo cambia lo que quien maneja el teléfono ha recibido.
pub(crate) fn set_muted(on: bool) { if call().is_some() && send(Order::Mute(on)) { MUTED.store(on, Relaxed); } }
pub(crate) fn set_speaker(on: bool) { if call().is_some() && send(Order::Speaker(on)) { SPEAKER.store(on, Relaxed); } }

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// El número tal como se marca. `None` si no es un teléfono: los códigos con
/// `*` y `#` van por otro servicio del módem.
pub(crate) fn dialable(text: &str) -> Option<String> {
    let n: String = text.chars().filter(|c| !matches!(c, ' ' | '-' | '(' | ')' | '.' | '/')).collect();
    let digits = n.strip_prefix('+').unwrap_or(&n);
    ((1..=40).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())).then_some(n)
}

static CALL: Mutex<Option<Call>> = Mutex::new(None);
static ORDERS: Mutex<Option<Sender<Order>>> = Mutex::new(None);

pub fn call() -> Option<Call> { CALL.lock().unwrap_or_else(|e| e.into_inner()).clone() }

pub fn set_call(call: Option<Call>) {
    if call.is_none() {
        MUTED.store(false, Relaxed);
        SPEAKER.store(false, Relaxed);
    }
    *CALL.lock().unwrap_or_else(|e| e.into_inner()) = call;
}

/// `AudioManager.RINGER_MODE_*`: 0 en silencio, 1 vibrar, 2 normal.
static RINGER: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(2);

pub fn ringer() -> i32 { RINGER.load(std::sync::atomic::Ordering::Relaxed) }

pub(crate) fn set_ringer(mode: i32) { RINGER.store(mode, std::sync::atomic::Ordering::Relaxed); }

/// Hay teléfono: quien lo maneja recibe aquí las órdenes.
pub fn offer() -> Receiver<Order> {
    let (tx, rx) = channel();
    *ORDERS.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    rx
}

pub(crate) fn send(order: Order) -> bool {
    ORDERS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|tx| tx.send(order).is_ok())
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
    fn only_telephone_numbers_are_dialled() {
        assert_eq!(dialable("+34 600-000 000").as_deref(), Some("+34600000000"));
        assert_eq!(dialable("112").as_deref(), Some("112"));
        for bad in ["", "+", "*#06#", "*21*600000000#", "60a", "6+0", "6\n1"] { assert_eq!(dialable(bad), None, "{bad:?}"); }
    }

    #[test]
    fn bars_follow_android_and_need_a_network() {
        let s = |radio, dbm| State { registered: true, radio, signal: Some(dbm), ..State::default() };
        assert_eq!([-140, -120, -110, -100, -89].map(|d| s(Radio::Lte, d).bars()), [0, 1, 2, 3, 4]);
        assert_eq!(s(Radio::Gsm, -89).bars(), 4);
        assert_eq!(State { registered: false, ..s(Radio::Lte, -80) }.bars(), 0, "ver una antena no es tener red");
        assert_eq!((State::default().sim.android(), State::default().label()), (1, "Sin servicio"));
    }
}
