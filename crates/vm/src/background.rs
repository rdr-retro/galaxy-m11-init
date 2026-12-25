//! Cuánto procesador se le da a lo que no se ve. Android congela las apps
//! guardadas a los 10 s; aquí comparten motor con las demás y pararlas del todo
//! podría dejar a otra esperando, así que van despacio: por cada rato que
//! trabajan descansan varios. Despiertan si otra app las usa (`as_package`).
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::Vm;

/// Lo que tarda en ir despacio una app al dejar de verse o de usarse.
const GRACE: Duration = Duration::from_secs(10);
/// Descanso más largo, por mucho que haya acaparado.
const LONGEST: Duration = Duration::from_secs(30);
/// Apps que se pueden guardar con `live` objetos y `free` KB libres. Volver a
/// una guardada tarda 60 ms; volver a crearla, más de un segundo.
fn room_for(live: usize, free: Option<u64>) -> usize {
    match free {
        _ if live > CROWDED => 1,
        Some(kb) if kb > 1_200_000 => 8,
        Some(kb) if kb > 700_000 => 5,
        Some(kb) if kb < 300_000 => 1,
        _ => 3,
    }
}

/// Memoria que el sistema puede dar sin apuros, si lo dice.
fn free_kb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    text.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?.split_whitespace().next()?.parse().ok()
}

/// Objetos vivos con los que ya no se guardan tantas apps.
const CROWDED: usize = 500_000;
/// A partir de aquí se anota quién ha parado el hilo principal.
const SLOW: Duration = Duration::from_millis(400);

#[derive(Default)]
pub(crate) struct Background {
    top: Option<String>,
    /// Hasta cuándo va a su ritmo cada app que no está delante.
    awake: HashMap<String, Instant>,
    /// Descanso de los mensajes del hilo principal y de los demás hilos.
    messages: Option<Instant>,
    workers: Option<Instant>,
    /// Con la pantalla apagada no molestan a nadie.
    dark: bool,
}

/// Con A2_LENTO se dice qué operación nuestra tarda, sin contar lo que llama.
pub(crate) fn watching() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::env_set!("A2_LENTO"))
}

thread_local!(static MARK: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) });
pub(crate) fn native_began() { MARK.set(Some(Instant::now())); }
pub(crate) fn native_ended(what: impl FnOnce() -> String) {
    if let Some(t) = MARK.take().map(|t| t.elapsed()).filter(|t| t.as_millis() > 60) { eprintln!("cara: {} {} ms", what(), t.as_millis()); }
}

impl Background {
    fn rest(&self, spent: Duration, now: Instant) -> Option<Instant> {
        Some(now + (spent * if self.dark { 2 } else { 15 }).min(LONGEST))
    }
}

impl Vm {
    /// La pantalla se ha encendido o apagado.
    pub fn screen_lit(&mut self, lit: bool) { self.background.dark = !lit; }

    /// Otra app la necesita: a su ritmo durante un rato.
    pub(crate) fn wake_app(&mut self, package: &str) {
        let until = Instant::now() + GRACE;
        match self.background.awake.get_mut(package) {
            Some(t) => *t = until,
            None => { self.background.awake.insert(package.to_string(), until); }
        }
    }

    /// Toma nota de la app que está delante.
    pub(crate) fn follow_top(&mut self) {
        let top = self.activity_stack.last().map(|r| r.package.as_str());
        if top == self.background.top.as_deref() { return; }
        let top = top.map(str::to_string);
        if let Some(old) = std::mem::replace(&mut self.background.top, top) { self.wake_app(&old); }
        // La que llega no hereda el descanso de las otras.
        let now = Instant::now();
        self.background.awake.retain(|_, t| *t > now);
        self.trim_parked(self.parked_limit());
    }

    /// ¿Va despacio? El inicio, el bloqueo y lo que no es de nadie, nunca.
    pub(crate) fn in_background(&self, package: Option<&str>, now: Instant) -> bool {
        // Al abrir una app aún manda la anterior, y suele necesitar a otras.
        if crate::hang::launching() { return false; }
        let Some(p) = package else { return false };
        let top = self.activity_stack.last().map(|r| r.package.as_str());
        top.is_some() && top != Some(p) && p != crate::HOME_PACKAGE && !p.starts_with("es.raul.asteroid.")
            && self.camera_owner.as_ref().is_none_or(|(o, _)| o != p)
            && self.background.awake.get(p).is_none_or(|t| *t <= now)
    }

    pub(crate) fn messages_resting(&self, now: Instant) -> bool { self.background.messages.is_some_and(|t| t > now) }
    pub(crate) fn workers_resting(&self, now: Instant) -> bool { self.background.workers.is_some_and(|t| t > now) }

    pub(crate) fn message_spent(&mut self, spent: Duration) { self.background.messages = self.background.rest(spent, Instant::now()); }
    pub(crate) fn worker_spent(&mut self, spent: Duration) { self.background.workers = self.background.rest(spent, Instant::now()); }

    /// Cuántas apps cerradas a medias se guardan: menos si falta sitio.
    pub(crate) fn parked_limit(&self) -> usize { room_for(self.last_gc_heap_len, free_kb()) }

    /// Deja escrito qué ha tenido parado el sistema.
    pub(crate) fn note_slow(&mut self, what: &str, who: &str, began: Instant) {
        let t = began.elapsed();
        if t < SLOW { return; }
        let line = format!("lento: {what} {who}: {} ms", t.as_millis());
        if crate::env_set!("A2_LENTO") { eprintln!("{line}"); }
        self.log_framework(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_memory_decides_how_many_apps_stay() {
        assert_eq!([None, Some(2_000_000), Some(800_000), Some(500_000), Some(200_000)].map(|f| room_for(1000, f)), [3, 8, 5, 3, 1]);
        assert_eq!(room_for(CROWDED + 1, Some(2_000_000)), 1);
    }

    fn push(vm: &mut Vm, package: &str) {
        vm.activity_stack.push(crate::ActivityStackRecord {
            handle: 0, package: package.into(), descriptor: String::new(), content_view: None, window: [0; 3], window_title: String::new(),
            resources: None, request_code: -1, result_code: 0, result_data: 0, finishing: false, task: 0, night: false,
        });
    }

    #[test]
    fn lo_que_acapara_descansa_y_lo_visible_no() {
        let mut vm = Vm::empty();
        let now = Instant::now();
        assert!(!vm.in_background(Some("com.a"), now), "sin nadie delante no se frena a nadie");
        push(&mut vm, "com.a");
        vm.follow_top();
        assert!(!vm.in_background(Some("com.a"), now));
        assert!(!vm.in_background(None, now));
        assert!(vm.in_background(Some("com.b"), now));
        assert!(!vm.in_background(Some(crate::HOME_PACKAGE), now));
        vm.wake_app("com.b");
        assert!(!vm.in_background(Some("com.b"), now), "otra app la usa");
        assert!(vm.in_background(Some("com.b"), now + GRACE * 2));
        // La que se acaba de dejar tiene un margen.
        push(&mut vm, "com.c");
        vm.follow_top();
        assert!(!vm.in_background(Some("com.a"), now));
        assert!(vm.in_background(Some("com.a"), now + GRACE * 2));
        vm.message_spent(Duration::from_millis(100));
        assert!(vm.messages_resting(Instant::now() + Duration::from_millis(1000)));
        assert!(!vm.messages_resting(Instant::now() + Duration::from_millis(1600)));
        vm.worker_spent(Duration::from_secs(60));
        assert!(!vm.workers_resting(Instant::now() + LONGEST + Duration::from_secs(1)), "nunca para siempre");
    }
}
