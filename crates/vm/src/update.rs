//! Actualizaciones del sistema, tal como las comparten quien las descarga (el
//! init del móvil) y la pantalla de Ajustes. En el PC nadie llama a `offer`.
//! La pantalla las ve con la clase propia `asteroid.os.Updates`.
use super::*;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Found { version: u32, notes: String, bytes: u64 },
    Downloading { version: u32, done: u64, total: u64 },
    /// Descargada: falta reiniciar.
    Ready { version: u32 },
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command { Check, Download, Restart }

struct Shared { installed: u32, retired: u32, phase: Phase, orders: Option<Sender<Command>> }
static SHARED: Mutex<Shared> = Mutex::new(Shared { installed: 0, retired: 0, phase: Phase::Idle, orders: None });

fn lock() -> MutexGuard<'static, Shared> { SHARED.lock().unwrap_or_else(|e| e.into_inner()) }

/// Quien sabe actualizar este aparato, con la versión `installed` en marcha.
/// `retired`: la que hubo que retirar por no arrancar, o 0.
pub fn offer(installed: u32, retired: u32) -> Receiver<Command> {
    let (tx, rx) = channel();
    let mut s = lock();
    (s.installed, s.retired, s.orders) = (installed, retired, Some(tx));
    rx
}

pub fn set(phase: Phase) { lock().phase = phase; }

/// ¿Hay quien actualice este aparato?
pub fn offered() -> bool { lock().orders.is_some() }

pub(crate) const CLASS: &str = "Lasteroid/os/Updates;";
const SCREEN: &str = "es.raul.asteroid.actualizaciones";

/// Línea a línea: fase, instalada, retirada, versión nueva, hechos, total y
/// texto (lo que queda, con sus saltos de línea).
fn describe() -> String {
    let s = lock();
    let (name, version, done, total, text) = match &s.phase {
        _ if s.orders.is_none() => ("none", 0, 0, 0, ""),
        Phase::Idle => ("idle", 0, 0, 0, ""),
        Phase::Checking => ("checking", 0, 0, 0, ""),
        Phase::UpToDate => ("current", 0, 0, 0, ""),
        Phase::Found { version, notes, bytes } => ("found", *version, 0, *bytes, notes.as_str()),
        Phase::Downloading { version, done, total } => ("downloading", *version, *done, *total, ""),
        Phase::Ready { version } => ("ready", *version, 0, 0, ""),
        Phase::Failed(why) => ("failed", 0, 0, 0, why.as_str()),
    };
    format!("{name}\n{}\n{}\n{version}\n{done}\n{total}\n{text}", s.installed, s.retired)
}

impl Vm {
    pub(crate) fn register_updates(&mut self) {
        use crate::android::{cls, nm};
        let methods = [("state", "()Ljava/lang/String;"), ("check", "()Z"), ("download", "()Z"), ("restart", "()Z")].map(|(n, s)| {
            let mut m = nm(n, s);
            m.access_flags = 0x0009;
            m
        });
        let mut class = cls(CLASS, Some("Ljava/lang/Object;"), vec![], vec![]);
        class.methods.extend(methods);
        self.classes.insert(CLASS.into(), class);
    }

    /// El sistema lo actualiza ASTEROID, aunque otra app instalada diga que
    /// también sabe.
    pub(crate) fn updates_page(&self, intent: u32) -> Option<(String, String)> {
        let action = self.obj_field(intent, "Landroid/content/Intent;", "mAction", "Ljava/lang/String;");
        (self.string_value(action) == Some("android.settings.SYSTEM_UPDATE_SETTINGS") && self.package_runtimes.contains_key(SCREEN))
            .then(|| (SCREEN.into(), format!("L{}/UpdatesActivity;", SCREEN.replace('.', "/"))))
    }

    /// Solo atiende a la pantalla del sistema: ninguna otra app puede
    /// descargar versiones ni reiniciar.
    pub(crate) fn updates_call(&mut self, declaring: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        if declaring != CLASS { return None; }
        let trusted = self.package_name.as_deref() == Some(SCREEN);
        let order = match name {
            "state" => return Some(Ok(Outcome::ReturnObject(self.alloc_string(&if trusted { describe() } else { "none\n0\n0\n0\n0\n0\n".into() })))),
            "check" => Command::Check,
            "download" => Command::Download,
            "restart" => Command::Restart,
            _ => return None,
        };
        let sent = trusted && lock().orders.as_ref().is_some_and(|tx| tx.send(order).is_ok());
        Some(Ok(Outcome::ReturnInt(sent as i32)))
    }
}
