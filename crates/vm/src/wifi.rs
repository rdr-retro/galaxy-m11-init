//! Wi-Fi del aparato, tal como lo comparten quien maneja la tarjeta (el init
//! del móvil) y quien lo enseña (Ajustes, barra de estado). Sin tarjeta, o en
//! el PC, nadie llama a `offer` y todo dice «no hay Wi-Fi».
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    /// dBm: -50 es muy buena, -90 casi nada.
    pub signal: i32,
    pub secured: bool,
    pub saved: bool,
}

impl Network {
    /// Rayas del icono, de 0 a 4 (WifiManager.calculateSignalLevel).
    pub fn bars(&self) -> u8 { bars(self.signal) }
}

pub fn bars(signal: i32) -> u8 { ((signal.clamp(-100, -55) + 100) * 4 / 45) as u8 }

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Off,
    /// Encendido y sin conectar.
    Idle,
    Connecting(String),
    /// Conectado, con su dirección.
    Up { ssid: String, address: [u8; 4], signal: i32 },
    /// La contraseña no vale para esa red.
    WrongPassword(String),
}

#[derive(Debug, Clone, Default)]
pub struct State {
    pub available: bool,
    pub link: Link,
    pub networks: Vec<Network>,
}

/// Sin `Debug` a propósito: `Connect` lleva una contraseña.
pub enum Command {
    Enable(bool),
    Scan,
    /// Sin contraseña: red abierta, o ya guardada.
    Connect { ssid: String, password: Option<String> },
    Forget(String),
}

static STATE: Mutex<State> = Mutex::new(State { available: false, link: Link::Off, networks: Vec::new() });
static ORDERS: Mutex<Option<Sender<Command>>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// Hay tarjeta: quien la maneja recibe aquí las órdenes.
pub fn offer() -> Receiver<Command> {
    let (tx, rx) = channel();
    *lock(&ORDERS) = Some(tx);
    lock(&STATE).available = true;
    rx
}

pub fn state() -> State { lock(&STATE).clone() }

pub fn update(change: impl FnOnce(&mut State)) { change(&mut lock(&STATE)) }

/// Falso si no hay tarjeta que atienda la orden.
pub fn send(order: Command) -> bool { lock(&ORDERS).as_ref().is_some_and(|tx| tx.send(order).is_ok()) }

/// Rayas de la red conectada, para la barra de estado.
pub fn level() -> Option<u8> {
    match lock(&STATE).link { Link::Up { signal, .. } => Some(bars(signal)), _ => None }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bars_from_signal() {
        assert_eq!([-30, -55, -70, -80, -100, -120].map(super::bars), [4, 4, 2, 1, 0, 0]);
    }
}
