//! `HandlerThread` de verdad: un hilo con su cola de mensajes y su Looper,
//! también para el código nativo (`ALooper`). Lo usan los hilos que crea el
//! motor web, que esperan parados a que el otro hilo arranque; los de las
//! apps siguen entregando sus mensajes en el hilo principal.
use crate::object::Outcome;
use crate::sched::{Job, WState};
use crate::{Vm, VmError};
use std::cell::Cell;
use std::time::{Duration, Instant};

const HTHREAD: &str = "Landroid/os/HandlerThread;";
const LOOPER: &str = "Landroid/os/Looper;";
const HANDLER: &str = "Landroid/os/Handler;";

/// Lo más que duerme sin mirar la cola: los avisos lo despiertan antes.
const MAX_SLEEP: Duration = Duration::from_millis(1000);

pub(crate) struct LooperThread {
    pub looper: u32,
    pub thread: u32,
    /// `Some(true)`: termina ya; `Some(false)`: tras lo que ya ha vencido.
    quit: Option<bool>,
    /// El Looper nativo del hilo, para despertarlo.
    native: usize,
}

thread_local! {
    /// Looper de este hilo del sistema: vale también cuando el código
    /// nativo del hilo vuelve a llamar a Java.
    static HERE: Cell<u32> = const { Cell::new(0) };
}

impl Vm {
    pub(crate) fn loopers17_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let object = |h| Some(Ok(Outcome::ReturnObject(h)));
        let int = |v: bool| Some(Ok(Outcome::ReturnInt(v as i32)));
        if declaring == HTHREAD {
            // Solo el nombre: lo que sigue es la prioridad.
            if name == "<init>" { return Some(self.native_thread_init(&args[..args.len().min(2)], 0)); }
            if name == "start" && self.threads_enabled() {
                return Some(self.start_looper_thread(recv).map(|_| Outcome::ReturnVoid));
            }
            let Some(looper) = self.loopers.iter().find(|l| l.thread == recv).map(|l| l.looper) else {
                // Sin arrancar todavía: hay quien lo pregunta para arrancarlo.
                if self.threads_enabled() {
                    if name == "isAlive" { return int(false); }
                    if name == "getLooper" { return object(0); }
                }
                // Sus mensajes van en el hilo principal: no hay a quién esperar.
                return match name {
                    "isAlive" => int(self.obj_field(recv, HTHREAD, "a2:started", "Z") != 0),
                    "quitSafely" => int(true),
                    "join" => Some(Ok(Outcome::ReturnVoid)),
                    _ => None,
                };
            };
            return match name {
                "getLooper" => object(looper),
                "quit" | "quitSafely" => { self.quit_looper(looper, name == "quit"); int(true) }
                "isAlive" => int(self.looper_alive(looper)),
                "join" => Some(self.join_looper(looper, args, sig)),
                _ => None,
            };
        }
        let here = HERE.get();
        if declaring == HANDLER {
            return match name {
                "<init>" if here != 0 && !sig.starts_with("(Landroid/os/Looper;") => {
                    self.set_obj_field(recv, HANDLER, "mLooper", LOOPER, here);
                    None
                }
                "getLooper" => match self.handler_looper(recv) { 0 => None, l => object(l) },
                _ => None,
            };
        }
        if name == "myLooper" && here != 0 { return object(here); }
        let Some(thread) = self.loopers.iter().find(|l| l.looper == recv).map(|l| l.thread) else {
            return match name {
                "isCurrentThread" => int(here == 0 && !self.on_worker() && recv == self.main_looper),
                "quit" | "quitSafely" => Some(Ok(Outcome::ReturnVoid)),
                _ => None,
            };
        };
        match name {
            "quit" | "quitSafely" => { self.quit_looper(recv, name == "quit"); Some(Ok(Outcome::ReturnVoid)) }
            "getThread" => object(thread),
            "isCurrentThread" => int(here == recv),
            _ => None,
        }
    }

    /// Looper propio al que manda este Handler; 0 si es el principal.
    pub(crate) fn handler_looper(&self, handler: u32) -> u32 {
        if self.loopers.is_empty() || handler == 0 { return 0; }
        let l = self.obj_field(handler, HANDLER, "mLooper", LOOPER);
        if self.loopers.iter().any(|t| t.looper == l) { l } else { 0 }
    }

    /// Pone un mensaje en la cola y despierta al hilo que lo espera.
    pub(crate) fn post_message(&mut self, m: (Instant, u32, u32, u32)) {
        let looper = self.handler_looper(m.1);
        if looper != 0 && !self.looper_alive(looper) { return; }
        self.services.message_queue.push(m);
        self.wake_looper(looper);
    }

    fn looper_alive(&self, looper: u32) -> bool {
        self.loopers.iter().any(|l| l.looper == looper && l.quit.is_none())
            || self.loopers.iter().find(|l| l.looper == looper)
                .and_then(|l| self.thread_registry.get(l.thread)).is_some_and(|t| t.alive && self.quitting(looper) == Some(false))
    }

    fn quitting(&self, looper: u32) -> Option<bool> { self.loopers.iter().find(|l| l.looper == looper)?.quit }

    fn wake_looper(&self, looper: u32) {
        let Some(l) = self.loopers.iter().find(|l| l.looper == looper && l.native != 0) else { return };
        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
        crate::native::ndk::wake_thread_looper(l.native);
        #[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
        let _ = l;
    }

    fn quit_looper(&mut self, looper: u32, now: bool) {
        if let Some(l) = self.loopers.iter_mut().find(|l| l.looper == looper) { l.quit = l.quit.or(Some(now)); }
        self.wake_looper(looper);
    }

    fn start_looper_thread(&mut self, thread: u32) -> Result<(), VmError> {
        if self.loopers.iter().any(|l| l.thread == thread) {
            return Err(VmError::Throw("java.lang.IllegalThreadStateException".into(), String::new()));
        }
        let looper = self.alloc_object(LOOPER)?;
        self.log_framework("HandlerThread.start: hilo con cola propia".into());
        self.set_obj_field(thread, HTHREAD, "mLooper", LOOPER, looper);
        self.loopers.push(LooperThread { looper, thread, quit: None, native: 0 });
        if self.thread_registry.get(thread).is_none() {
            self.thread_registry.register(format!("HandlerThread-{thread}"), thread);
        }
        if let Some(t) = self.thread_registry.get_mut(thread) { t.alive = true; t.started = true; }
        if !self.spawn_worker(Job::Looper { thread, looper }, &format!("cola{thread}")) {
            self.loopers.retain(|l| l.looper != looper);
            return Err(VmError::Throw("java.lang.OutOfMemoryError".into(), "no se pudo crear el hilo".into()));
        }
        Ok(())
    }

    fn join_looper(&mut self, looper: u32, args: &[u32], sig: &str) -> Result<Outcome, VmError> {
        let Some(thread) = self.loopers.iter().find(|l| l.looper == looper).map(|l| l.thread) else { return Ok(Outcome::ReturnVoid) };
        let ms = if sig == "()V" { 0 } else { args.get(1).copied().unwrap_or(0) };
        let until = (ms > 0).then(|| Instant::now() + Duration::from_millis(ms.into()));
        let alive = |vm: &Vm| vm.thread_registry.get(thread).is_some_and(|t| t.alive);
        if self.on_worker() {
            while alive(self) && !until.is_some_and(|t| Instant::now() >= t) {
                self.worker_yield(WState::Wait { handle: thread, until: Some(Instant::now() + Duration::from_millis(20)), notified: false });
            }
        } else {
            self.ui_wait_for(until, |vm| !alive(vm));
        }
        Ok(Outcome::ReturnVoid)
    }

    /// Cuerpo del hilo: mensajes de Java y avisos nativos, por turnos.
    pub(crate) fn run_looper(&mut self, thread: u32, looper: u32) {
        HERE.set(looper);
        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
        if let Some(l) = self.loopers.iter_mut().find(|l| l.looper == looper) { l.native = crate::native::ndk::thread_looper(); }
        let class = self.object_class(thread).unwrap_or("").to_string();
        if self.find_method_declaring(&class, "onLooperPrepared", "()V").is_some_and(|(_, m)| matches!(m.kind, crate::object::MethodKind::Code { .. })) {
            let r = self.call_instance(thread, "onLooperPrepared", "()V", &[thread]);
            self.report_message("onLooperPrepared de", thread, r.map(|_| ()));
        }
        loop {
            let quit = self.quitting(looper);
            if quit == Some(true) { break; }
            let now = Instant::now();
            if let Some((_, handler, msg, runnable)) = self.next_due_message(now, looper) {
                self.deliver_message(handler, msg, runnable);
                self.look_native(Duration::ZERO);
                continue;
            }
            if quit.is_some() { break; }
            let next = self.next_message_time(looper).map_or(MAX_SLEEP, |t| t.saturating_duration_since(now));
            // Hacia arriba: despertar antes de la hora sería dar vueltas.
            self.look_native(next.min(MAX_SLEEP).max(Duration::from_millis(1)));
        }
        let gone: Vec<u32> = self.services.message_queue.iter().map(|m| m.1).filter(|h| self.handler_looper(*h) == looper).collect();
        self.services.message_queue.retain(|m| !gone.contains(&m.1));
        HERE.set(0);
        if let Some(t) = self.thread_registry.get_mut(thread) { t.alive = false; }
        if let Some(l) = self.loopers.iter_mut().find(|l| l.looper == looper) { l.native = 0; l.quit = Some(true); }
        self.sched_notify(thread, true);
    }

    /// Espera avisos en los descriptores del Looper nativo del hilo.
    fn look_native(&mut self, wait: Duration) {
        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
        if let Some(e) = self.poll_thread_looper(wait) {
            let detail = self.describe_exception(e);
            self.log_framework(format!("aviso nativo del Looper: {detail}"));
        }
        #[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
        if !wait.is_zero() { self.worker_sleep(wait.min(Duration::from_millis(5))); }
    }

    pub(crate) fn register_loopers17(&mut self) {
        use crate::object::{MethodInfo, MethodKind, NativeFn};
        // Es un Thread: se le puede pedir el nombre, la prioridad...
        if let Some(c) = self.classes.get_mut(HTHREAD) { c.superclass = Some("Ljava/lang/Thread;".into()); }
        for (class, n, s) in [(HTHREAD, "quitSafely", "()Z"), (HTHREAD, "join", "()V"), (HTHREAD, "join", "(J)V"),
            (LOOPER, "quitSafely", "()V"), (LOOPER, "quit", "()V"), (LOOPER, "isCurrentThread", "()Z")] {
            let Some(c) = self.classes.get_mut(class) else { continue };
            if c.methods.iter().any(|m| m.name == n && m.signature == s) { continue; }
            c.methods.push(MethodInfo { name: n.into(), access_flags: 1, signature: s.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::ApiProfile;

    /// Hay bibliotecas que lo arrancan solo si contesta que no está vivo.
    #[test]
    fn unstarted_thread_is_not_alive() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let thread = vm.alloc_object(HTHREAD).unwrap();
        assert!(matches!(vm.loopers17_call(HTHREAD, thread, &[thread], "()Z", "isAlive"), Some(Ok(Outcome::ReturnInt(0)))));
        let looper = vm.alloc_object(LOOPER).unwrap();
        vm.loopers.push(LooperThread { looper, thread, quit: None, native: 0 });
        assert!(matches!(vm.loopers17_call(HTHREAD, thread, &[thread], "()Z", "isAlive"), Some(Ok(Outcome::ReturnInt(1)))));
    }

    #[test]
    fn cada_looper_atiende_su_cola() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let (looper, thread) = (vm.alloc_object(LOOPER).unwrap(), vm.alloc_object(HTHREAD).unwrap());
        vm.loopers.push(LooperThread { looper, thread, quit: None, native: 0 });
        let (own, main) = (vm.alloc_object(HANDLER).unwrap(), vm.alloc_object(HANDLER).unwrap());
        vm.set_obj_field(own, HANDLER, "mLooper", LOOPER, looper);
        let now = Instant::now();
        vm.post_message((now, own, 0, 1));
        vm.post_message((now, main, 0, 2));
        assert_eq!(vm.next_due_message(now, 0).unwrap().3, 2);
        assert!(vm.next_due_message(now, 0).is_none());
        assert_eq!(vm.next_message_time(looper), Some(now));
        assert_eq!(vm.next_due_message(now, looper).unwrap().3, 1);
        // Tras cerrarlo no admite más.
        vm.quit_looper(looper, true);
        vm.post_message((now, own, 0, 3));
        assert!(vm.next_message_time(looper).is_none());
    }
}
