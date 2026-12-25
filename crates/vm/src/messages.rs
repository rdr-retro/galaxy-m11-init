//! android.os.Message y Handler: copias, tokens y tiempos como en la
//! cola de mensajes de Android.

use super::*;
use std::time::{Duration, Instant};

const MSG: &str = "Landroid/os/Message;";
const HANDLER: &str = "Landroid/os/Handler;";
const BUNDLE: &str = "Landroid/os/Bundle;";
const RUN: &str = "Ljava/lang/Runnable;";
const OBJ: &str = "Ljava/lang/Object;";

/// Campos que copia Message.copyFrom (los datos van aparte).
const COPIED: [(&str, &str); 6] = [
    ("what", "I"), ("arg1", "I"), ("arg2", "I"), ("obj", OBJ),
    ("replyTo", "Landroid/os/Messenger;"), ("sendingUid", "I"),
];

impl Vm {
    pub(crate) fn register_messages(&mut self) {
        use crate::android::nm;
        let msg: Vec<(&str, String, u32)> = vec![
            ("obtain", format!("({MSG}){MSG}"), 9), ("obtain", format!("({HANDLER}{RUN}){MSG}"), 9),
            ("obtain", format!("({HANDLER}II){MSG}"), 9), ("obtain", format!("({HANDLER}III){MSG}"), 9),
            ("obtain", format!("({HANDLER}III{OBJ}){MSG}"), 9), ("copyFrom", format!("({MSG})V"), 1),
            ("setTarget", format!("({HANDLER})V"), 1), ("getTarget", format!("(){HANDLER}"), 1),
            ("getCallback", format!("(){RUN}"), 1), ("getWhen", "()J".into(), 1),
            ("isAsynchronous", "()Z".into(), 1), ("setAsynchronous", "(Z)V".into(), 1),
        ];
        let handler: Vec<(&str, String, u32)> = vec![
            ("sendMessageAtTime", format!("({MSG}J)Z"), 1), ("sendMessageAtFrontOfQueue", format!("({MSG})Z"), 1),
            ("sendEmptyMessageAtTime", "(IJ)Z".into(), 1), ("postAtTime", format!("({RUN}{OBJ}J)Z"), 1),
            ("postAtTime", format!("({RUN}J)Z"), 1), ("postDelayed", format!("({RUN}{OBJ}J)Z"), 1),
            ("dispatchMessage", format!("({MSG})V"), 1), ("removeCallbacks", format!("({RUN}{OBJ})V"), 1),
            ("hasMessages", format!("(I{OBJ})Z"), 1), ("hasCallbacks", format!("({RUN})Z"), 1),
        ];
        for (class, methods) in [(MSG, msg), (HANDLER, handler)] {
            let Some(info) = self.classes.get_mut(class) else { continue };
            for (n, s, flags) in methods {
                if !info.methods.iter().any(|m| m.name == n && m.signature == s) {
                    let mut m = nm(n, &s);
                    m.access_flags = flags;
                    info.methods.push(m);
                }
            }
        }
    }

    fn message_copy(&mut self, to: u32, from: u32) -> Result<(), VmError> {
        for (f, t) in COPIED {
            let v = self.obj_field(from, MSG, f, t);
            self.set_obj_field(to, MSG, f, t, v);
        }
        let data = self.obj_field(from, MSG, "data", BUNDLE);
        let copy = if data == 0 { 0 } else {
            let b = self.alloc_object(BUNDLE)?;
            self.extra_gc_roots.push(b);
            let r = self.call_instance(b, "<init>", "()V", &[b])
                .and_then(|_| self.call_instance(b, "putAll", "(Landroid/os/Bundle;)V", &[b, data]));
            self.extra_gc_roots.pop();
            r?;
            b
        };
        self.set_obj_field(to, MSG, "data", BUNDLE, copy);
        Ok(())
    }

    /// Instante de la cola para un momento en la base de uptimeMillis().
    fn at_uptime(&self, when: i64) -> Instant {
        self.boot_instant + Duration::from_millis(when.max(0) as u64)
    }

    pub(crate) fn message_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        if declaring != MSG && declaring != HANDLER {
            return None;
        }
        self.message_call_inner(declaring, args, sig, name).transpose()
    }

    fn message_call_inner(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        let wide = |i: usize| (a(i) as u64 | (a(i + 1) as u64) << 32) as i64;
        let yes = Ok(Some(Outcome::ReturnInt(1)));
        let void = Ok(Some(Outcome::ReturnVoid));
        if declaring == MSG {
            return match name {
                "obtain" if sig.starts_with("(Landroid/os/Message;)") => {
                    if recv == 0 {
                        return Err(VmError::NullPointer { pc: 0 });
                    }
                    let m = self.alloc_object(MSG)?;
                    self.extra_gc_roots.push(m);
                    let r = self.message_copy(m, recv);
                    self.extra_gc_roots.pop();
                    r?;
                    for (f, t) in [("target", HANDLER), ("callback", RUN)] {
                        let v = self.obj_field(recv, MSG, f, t);
                        self.set_obj_field(m, MSG, f, t, v);
                    }
                    Ok(Some(Outcome::ReturnObject(m)))
                }
                "obtain" if sig.contains(RUN) => {
                    let m = self.alloc_object(MSG)?;
                    self.set_obj_field(m, MSG, "target", HANDLER, recv);
                    self.set_obj_field(m, MSG, "callback", RUN, a(1));
                    Ok(Some(Outcome::ReturnObject(m)))
                }
                "copyFrom" => { self.message_copy(recv, a(1))?; void }
                "setTarget" => { self.set_obj_field(recv, MSG, "target", HANDLER, a(1)); void }
                "getTarget" => Ok(Some(Outcome::ReturnObject(self.obj_field(recv, MSG, "target", HANDLER)))),
                "getCallback" => Ok(Some(Outcome::ReturnObject(self.obj_field(recv, MSG, "callback", RUN)))),
                "getWhen" => {
                    let half = |f: &str| u64::from(self.obj_field(recv, MSG, f, "J"));
                    Ok(Some(Outcome::ReturnWide((half("when#hi") << 32 | half("when")) as i64)))
                }
                "isAsynchronous" => Ok(Some(Outcome::ReturnInt(self.obj_field(recv, MSG, "a2:async", "Z") as i32))),
                "setAsynchronous" => { self.set_obj_field(recv, MSG, "a2:async", "Z", a(1)); void }
                "sendToTarget" => {
                    let h = self.obj_field(recv, MSG, "target", HANDLER);
                    if h == 0 {
                        return Err(VmError::NullPointer { pc: 0 });
                    }
                    let run = self.obj_field(recv, MSG, "callback", RUN);
                    self.post_message((Instant::now(), h, recv, run));
                    void
                }
                _ => Ok(None),
            };
        }
        // Un método que la app sobrescribe no llega aquí: es su código.
        match name {
            "sendMessage" | "sendMessageDelayed" | "sendMessageAtTime" | "sendMessageAtFrontOfQueue" => {
                let m = a(1);
                if m == 0 {
                    return Err(VmError::NullPointer { pc: 0 });
                }
                self.set_obj_field(m, MSG, "target", HANDLER, recv);
                let due = match name {
                    "sendMessageDelayed" => Instant::now() + Duration::from_millis(wide(2).clamp(0, 86_400_000) as u64),
                    "sendMessageAtTime" => self.at_uptime(wide(2)),
                    "sendMessageAtFrontOfQueue" => self.boot_instant,
                    _ => Instant::now(),
                };
                let when = due.saturating_duration_since(self.boot_instant).as_millis() as u64;
                self.set_obj_field(m, MSG, "when", "J", when as u32);
                self.set_obj_field(m, MSG, "when#hi", "J", (when >> 32) as u32);
                let run = self.obj_field(m, MSG, "callback", RUN);
                self.post_message((due, recv, m, run));
                yes
            }
            "sendEmptyMessageAtTime" => {
                let m = self.alloc_object(MSG)?;
                self.set_obj_field(m, MSG, "what", "I", a(1));
                self.set_obj_field(m, MSG, "target", HANDLER, recv);
                let due = self.at_uptime(wide(2));
                self.post_message((due, recv, m, 0));
                yes
            }
            "postAtTime" | "postDelayed" => {
                let token = sig.contains(OBJ);
                let t = wide(if token { 3 } else { 2 });
                let due = if name == "postAtTime" { self.at_uptime(t) } else { Instant::now() + Duration::from_millis(t.clamp(0, 86_400_000) as u64) };
                let mut m = 0;
                if token {
                    m = self.alloc_object(MSG)?;
                    self.set_obj_field(m, MSG, "obj", OBJ, a(2));
                    self.set_obj_field(m, MSG, "callback", RUN, a(1));
                }
                self.post_message((due, recv, m, a(1)));
                yes
            }
            "dispatchMessage" => { self.dispatch_message(recv, a(1))?; void }
            "removeCallbacksAndMessages" | "removeCallbacks" => {
                let by_run = name == "removeCallbacks";
                let token = if by_run { if sig.contains(OBJ) { a(2) } else { 0 } } else { a(1) };
                let queue = std::mem::take(&mut self.services.message_queue);
                let keep = queue.into_iter().filter(|(_, h, m, r)| {
                    let hit = *h == recv && (!by_run || *r == a(1))
                        && (token == 0 || (*m != 0 && self.obj_field(*m, MSG, "obj", OBJ) == token));
                    !hit
                }).collect();
                self.services.message_queue = keep;
                void
            }
            "hasCallbacks" => {
                let any = self.services.message_queue.iter().any(|(_, h, _, r)| *h == recv && *r == a(1));
                Ok(Some(Outcome::ReturnInt(any as i32)))
            }
            "hasMessages" if sig.contains(OBJ) => {
                let any = self.services.message_queue.iter().any(|(_, h, m, r)| {
                    *h == recv && *m != 0 && *r == 0 && self.obj_field(*m, MSG, "what", "I") == a(1)
                        && (a(2) == 0 || self.obj_field(*m, MSG, "obj", OBJ) == a(2))
                });
                Ok(Some(Outcome::ReturnInt(any as i32)))
            }
            _ => Ok(None),
        }
    }

    /// Handler.dispatchMessage: el callback del mensaje, el Callback del
    /// Handler (que puede consumirlo) y por último handleMessage().
    pub(crate) fn dispatch_message(&mut self, handler: u32, msg: u32) -> Result<(), VmError> {
        let run = self.obj_field(msg, MSG, "callback", RUN);
        if run != 0 {
            return self.call_instance(run, "run", "()V", &[run]).map(|_| ());
        }
        let cb = self.obj_field(handler, HANDLER, "mCallback", "Landroid/os/Handler$Callback;");
        if cb != 0 {
            let used = self.call_instance(cb, "handleMessage", "(Landroid/os/Message;)Z", &[cb, msg])?;
            if !matches!(used, Outcome::ReturnInt(0)) {
                return Ok(());
            }
        }
        self.call_instance(handler, "handleMessage", "(Landroid/os/Message;)V", &[handler, msg]).map(|_| ())
    }

    /// Saca de la cola el siguiente mensaje vencido: por hora y, a igual
    /// hora, por orden de llegada.
    /// `looper`: el hilo que los atiende; 0 es el principal.
    pub(crate) fn next_due_message(&mut self, now: Instant, looper: u32) -> Option<(Instant, u32, u32, u32)> {
        // En el hilo principal, los de una app que no se ve esperan su rato.
        let rest = looper == 0 && self.messages_resting(now);
        let i = self.services.message_queue.iter().enumerate()
            .filter(|(_, m)| m.0 <= now && self.handler_looper(m.1) == looper)
            .filter(|(_, m)| !rest || !self.in_background(self.owner_of(&[m.3, m.1]).as_deref(), now))
            .min_by_key(|(i, m)| (m.0, *i))
            .map(|(i, _)| i)?;
        Some(self.services.message_queue.remove(i))
    }

    /// Cuándo vence el primer mensaje de un Looper.
    pub(crate) fn next_message_time(&self, looper: u32) -> Option<Instant> {
        self.services.message_queue.iter().filter(|m| self.handler_looper(m.1) == looper).map(|m| m.0).min()
    }

    /// Entrega un mensaje como la app dueña de su Handler. Mientras corre
    /// es raíz del GC: ya no está en la cola.
    pub(crate) fn deliver_message(&mut self, handler: u32, msg: u32, runnable: u32) {
        let worker = self.on_worker();
        let saved = if worker { self.local_roots.len() } else { self.extra_gc_roots.len() };
        let roots = if worker { &mut self.local_roots } else { &mut self.extra_gc_roots };
        roots.extend([handler, msg, runnable].into_iter().filter(|h| *h != 0));
        let (what, result) = if runnable != 0 {
            ("Runnable", self.run_as_owner(&[runnable, handler], |vm| vm.call_instance(runnable, "run", "()V", &[runnable])).map(|_| ()))
        } else if msg != 0 {
            if crate::env_set!("A2_TRACE") {
                eprintln!("[msg] handler={} what={} arg1={} arg2={} obj={}",
                    self.object_class(handler).unwrap_or("?"),
                    self.obj_field(msg, MSG, "what", "I") as i32,
                    self.obj_field(msg, MSG, "arg1", "I") as i32,
                    self.obj_field(msg, MSG, "arg2", "I") as i32,
                    self.obj_field(msg, MSG, "obj", OBJ));
            }
            let task = self.obj_field(msg, MSG, "callback", RUN);
            ("handleMessage de", self.run_as_owner(&[handler, task], |vm| vm.dispatch_message(handler, msg)))
        } else {
            ("", Ok(()))
        };
        self.report_message(what, if runnable != 0 { runnable } else { handler }, result);
        if worker { self.local_roots.truncate(saved) } else { self.extra_gc_roots.truncate(saved) }
    }

    pub(crate) fn report_message(&mut self, what: &str, who: u32, result: Result<(), VmError>) {
        let Err(e) = result else { return };
        let detail = match &e {
            VmError::UncaughtException(h) => self.describe_exception(*h),
            other => format!("{other:?}"),
        };
        self.log_framework(format!("{what} {} falló: {detail}", self.object_class(who).unwrap_or("?")));
    }
}
