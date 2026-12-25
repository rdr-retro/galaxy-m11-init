//! Real Java threads for ASTEROID: every `Thread.start()` and every
//! `AsyncTask` runs on its own OS thread, so long work (TLS, parsing,
//! downloads) no longer freezes the UI thread.
//!
//! The heap is single and not synchronised, so the VM is shared with a
//! baton (like CPython's GIL): only the thread holding it touches the
//! `Vm`. The UI thread is the scheduler — between frames it hands the
//! baton to each runnable worker for a short slice (`run_workers`); a
//! worker gives it back when its slice expires (checked by the
//! interpreter between instructions), when it sleeps, waits on a
//! monitor or blocks on the network (`blocking`: socket I/O runs
//! without the baton, in parallel with the UI).
//!
//! Each OS thread owns a set of per-thread VM fields (current Java
//! thread, call depth, JNI-style local roots, pending exception, …).
//! When the baton changes hands those fields are parked in
//! `Vm::parked`, where the GC still sees them as roots.

use crate::{Outcome, Vm, VmError};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Lo que esperan los hilos parados por una clase que otro inicializa.
pub(crate) const CLASS_READY: u32 = u32::MAX;
/// Red de las esperas: primera mirada, tope sin quien avise y tope con aviso.
const FIRST_NAP: Duration = Duration::from_millis(2);
const BLIND_NAP: Duration = Duration::from_millis(16);
const LONG_NAP: Duration = Duration::from_millis(250);

/// Worker scheduling state, owned by the scheduler mutex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum WState {
    /// Wants the baton.
    Ready,
    /// `Thread.sleep` until the instant.
    Sleep(Instant),
    /// `Object.wait` on a monitor (until notified or the deadline).
    Wait { handle: u32, until: Option<Instant>, notified: bool },
    /// Espera a que cambie algo de `on` (cola, candado, futuro…). Despierta
    /// con el aviso; `until` es solo la red por si alguno falta.
    Poll { on: u32, until: Instant },
    /// Blocked on I/O without the baton.
    Io,
    /// Finished; the OS thread is gone.
    Done,
}

struct Worker {
    id: u32,
    state: WState,
    /// Le toca. Cada hilo tiene el suyo: con uno común, cada cambio de turno
    /// despertaba a todos (80 hilos parados gastaban varios núcleos).
    turn: Arc<Condvar>,
}

struct Inner {
    /// 0 = UI thread, else the worker id holding the baton.
    owner: u32,
    workers: Vec<Worker>,
    /// Address of the Vm (stable: the Vm does not move once threads
    /// are enabled).
    vm: usize,
    /// End of the current worker slice.
    deadline: Option<Instant>,
    /// Round-robin cursor.
    next: usize,
    /// El último turno fue para el hilo que frena al principal.
    boosted: bool,
}

pub(crate) struct Sched {
    m: Mutex<Inner>,
    /// Aviso a quien reparte: el turno ha vuelto (`owner == 0`).
    cv: Condvar,
    next_id: Mutex<u32>,
}

/// What a worker runs.
pub(crate) enum Job {
    /// `Thread.start()`: `thread.run()`.
    Thread { thread: u32 },
    /// `AsyncTask.execute()`: `doInBackground` on the worker, the
    /// result goes back to the UI thread (`onPostExecute`).
    Async { task: u32, params: u32, thread: u32 },
    /// `IntentService`: `onHandleIntent` con cada intent, en orden.
    Service { service: u32, thread: u32 },
    /// Hilo de dibujo de un `GLSurfaceView`.
    Gl { view: u32, thread: u32 },
    /// `HandlerThread` con cola propia (loopers17.rs).
    Looper { thread: u32, looper: u32 },
    #[cfg(test)]
    Test { thread: u32, body: Box<dyn FnOnce(&mut Vm) + Send> },
}

impl Job {
    pub(crate) fn handles(&self) -> Vec<u32> {
        match self {
            Job::Thread { thread } => vec![*thread],
            #[cfg(test)]
            Job::Test { thread, .. } => vec![*thread],
            Job::Looper { thread, looper } => vec![*thread, *looper],
            Job::Async { task, params, thread } => vec![*task, *params, *thread],
            Job::Service { service, thread } => vec![*service, *thread],
            Job::Gl { view, thread } => vec![*view, *thread],
        }
    }
}

/// Per-OS-thread VM fields, parked while another thread runs.
#[derive(Default)]
pub(crate) struct ThreadState {
    pub current_thread: u32,
    pub native_depth: u32,
    pub rust_context: bool,
    pub local_roots: Vec<u32>,
    pub inline_thread_parents: Vec<u32>,
    pub pending_exception: u32,
    pub trace_frames: Vec<crate::TraceFrame>,
    pub pending_trace: Option<crate::TraceFrame>,
    pub spurious_waits: u32,
    pub monitor_tid: u32,
    pub worker_id: u32,
    pub slice_deadline: Option<Instant>,
    /// App y versión de Android del hilo, y actividad que había delante.
    pub app: Option<(Option<String>, crate::profile::ApiProfile)>,
    pub top: u32,
    pub caller: Option<String>,
}

impl ThreadState {
    pub(crate) fn roots(&self) -> impl Iterator<Item = u32> + '_ {
        [self.current_thread, self.pending_exception]
            .into_iter()
            .chain(self.local_roots.iter().copied())
            .chain(self.inline_thread_parents.iter().copied())
    }
}

/// Slice a worker runs before giving the baton back.
const SLICE: Duration = Duration::from_millis(4);
/// Monitor ids of workers start here (the UI thread is 1).
const WORKER_TID_BASE: u32 = 1000;
/// Espera del hilo principal a partir de la cual se registra por qué.
const STUCK: Duration = Duration::from_secs(10);
/// Android 2.0 AsyncTask pool: 5 core threads.
pub(crate) const ASYNC_POOL: usize = 5;

struct VmPtr(usize);
unsafe impl Send for VmPtr {}

impl Vm {
    /// Run Java threads and AsyncTasks on real OS threads. Call once
    /// the Vm is in its final place (it must not move afterwards).
    pub fn enable_threads(&mut self) {
        if self.sched.is_none() {
            self.sched = Some(Arc::new(Sched {
                m: Mutex::new(Inner { owner: 0, workers: Vec::new(), vm: 0, deadline: None, next: 0, boosted: false }),
                cv: Condvar::new(),
                next_id: Mutex::new(1),
            }));
            self.monitor_tid = 1;
        }
    }

    pub fn threads_enabled(&self) -> bool {
        self.sched.is_some()
    }

    /// Running on a worker (not the UI thread)?
    pub(crate) fn on_worker(&self) -> bool {
        self.worker_id != 0
    }

    fn take_thread_state(&mut self) -> ThreadState {
        ThreadState {
            current_thread: std::mem::take(&mut self.current_thread),
            native_depth: std::mem::take(&mut self.native_depth),
            rust_context: std::mem::replace(&mut self.rust_context, true),
            local_roots: std::mem::take(&mut self.local_roots),
            inline_thread_parents: std::mem::take(&mut self.inline_thread_parents),
            pending_exception: std::mem::take(&mut self.pending_exception),
            trace_frames: std::mem::take(&mut self.trace_frames),
            pending_trace: self.pending_trace.take(),
            spurious_waits: std::mem::take(&mut self.spurious_waits),
            monitor_tid: std::mem::replace(&mut self.monitor_tid, 1),
            worker_id: std::mem::take(&mut self.worker_id),
            slice_deadline: self.slice_deadline.take(),
            app: Some((self.package_name.clone(), self.api_profile)),
            caller: self.binder_caller.take(),
            top: self.activity_stack.last().map_or(0, |r| r.handle),
        }
    }

    fn put_thread_state(&mut self, s: ThreadState) {
        self.current_thread = s.current_thread;
        self.native_depth = s.native_depth;
        self.rust_context = s.rust_context;
        self.local_roots = s.local_roots;
        self.inline_thread_parents = s.inline_thread_parents;
        self.pending_exception = s.pending_exception;
        self.trace_frames = s.trace_frames;
        self.pending_trace = s.pending_trace;
        self.spurious_waits = s.spurious_waits;
        self.monitor_tid = s.monitor_tid;
        self.worker_id = s.worker_id;
        self.slice_deadline = s.slice_deadline;
        self.binder_caller = s.caller;
        // El hilo principal sigue a la actividad que otro haya puesto delante.
        let top = self.activity_stack.last().map_or(0, |r| r.handle);
        if self.worker_id == 0 && s.top != top {
            if let Some(p) = self.activity_stack.last().map(|r| r.package.clone()) {
                let profile = self.package_profile(&p);
                self.adopt(Some(p), profile);
            }
        } else if let Some((package, profile)) = s.app {
            self.adopt(package, profile);
        }
    }

    pub(crate) fn park(&mut self, key: u32) {
        let st = self.take_thread_state();
        self.parked.insert(key, st);
        // The VM lock (for app native threads) travels with the baton.
        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            self.give_back();
            crate::native::gil::baton_release();
        }
    }

    /// Casilla propia para quien reparte turnos: el hilo principal y un
    /// hilo nativo que entró por JNI pueden estar repartiendo a la vez.
    pub(crate) fn turn_key(&mut self) -> u32 {
        self.turn_keys = self.turn_keys.wrapping_add(1);
        0x8000_0000 | self.turn_keys
    }

    /// No hay ningún hilo a medias en los campos de la VM.
    fn vacant(&self) -> bool {
        self.worker_id == 0 && self.current_thread == 0 && self.pending_exception == 0
            && self.trace_frames.is_empty() && self.local_roots.is_empty()
    }

    /// Con el cerrojo recién tomado: aparta el estado del hilo que lo soltó
    /// a medias (el principal, dentro de código nativo), que no es de este.
    #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
    pub(crate) fn set_aside(&mut self) {
        if self.vacant() { return; }
        let away = self.turn_key();
        let st = self.take_thread_state();
        self.parked.insert(away, st);
        // Si ya había uno apartado, el nuevo lo sustituye.
        let old = crate::native::gil::set_displaced(away);
        self.parked.remove(&old);
    }

    /// Antes de soltar el cerrojo: devuelve el estado apartado, si lo hay.
    #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
    pub(crate) fn give_back(&mut self) -> bool {
        let Some(st) = self.parked.remove(&crate::native::gil::set_displaced(0)) else { return false };
        self.put_thread_state(st);
        true
    }

    pub(crate) fn unpark(&mut self, key: u32) {
        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            use crate::native::gil;
            let guest = gil::is_guest();
            gil::baton_acquire();
            if guest { gil::set_guest(); }
            // El hilo principal pudo seguir mientras este esperaba.
            self.set_aside();
        }
        if let Some(st) = self.parked.remove(&key) {
            self.put_thread_state(st);
        }
    }

    /// Start a worker for `job`. Returns false when threads are off.
    pub(crate) fn spawn_worker(&mut self, job: Job, name: &str) -> bool {
        let Some(sched) = self.sched.clone() else { return false };
        let id = {
            let mut n = sched.next_id.lock().unwrap();
            let id = *n;
            *n += 1;
            id
        };
        let thread = match &job {
            Job::Thread { thread } | Job::Async { thread, .. } | Job::Service { thread, .. } | Job::Gl { thread, .. } | Job::Looper { thread, .. } => *thread,
            #[cfg(test)]
            Job::Test { thread, .. } => *thread,
        };
        let code = match &job { Job::Async { task, .. } => *task, Job::Service { service, .. } => *service, _ => 0 };
        let target = self.obj_field(thread, "Ljava/lang/Thread;", "target", "Ljava/lang/Runnable;");
        let owner = self.owner_of(&[code, thread, target]).or_else(|| self.package_name.clone());
        let profile = owner.as_deref().map_or(self.api_profile, |p| self.package_profile(p));
        self.parked.insert(
            id,
            ThreadState {
                current_thread: thread,
                rust_context: true,
                monitor_tid: WORKER_TID_BASE + id,
                worker_id: id,
                app: Some((owner, profile)),
                ..ThreadState::default()
            },
        );
        self.worker_jobs.insert(id, job);
        let turn = Arc::new(Condvar::new());
        sched.m.lock().unwrap().workers.push(Worker { id, state: WState::Ready, turn: turn.clone() });
        let s2 = sched.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("java-{name}"))
            .stack_size(crate::JAVA_STACK_BYTES)
            .spawn(move || worker_main(s2, id, turn));
        if spawned.is_err() {
            self.parked.remove(&id);
            self.worker_jobs.remove(&id);
            set_state(&sched, id, WState::Done);
            return false;
        }
        true
    }

    /// UI thread: give runnable workers the baton for up to `budget`.
    /// Returns true if any worker ran.
    pub fn run_workers(&mut self, budget: Duration) -> bool {
        if self.on_worker() {
            return false;
        }
        let Some(sched) = self.sched.clone() else { return false };
        let start = Instant::now();
        let mut ran = false;
        loop {
            let blocker = self.ui_blocker();
            // Los hilos de apps que no se ven, a su paso (background.rs).
            let clock = Instant::now();
            let hidden: Vec<u32> = self.parked.iter()
                .filter(|(_, s)| s.worker_id != 0 && s.app.as_ref().is_some_and(|(p, _)| self.in_background(p.as_deref(), clock)))
                .map(|(_, s)| s.worker_id).collect();
            let rest = self.workers_resting(clock);
            let pick = {
                let mut g = sched.m.lock().unwrap();
                g.workers.retain(|w| w.state != WState::Done);
                let now = Instant::now();
                let n = g.workers.len();
                let mut pick = None;
                // One slice in two goes to the thread the UI waits for;
                // the rest keep their turns, so nobody starves.
                g.boosted = !g.boosted && blocker.is_some();
                if g.boosted {
                    if let Some(w) = g.workers.iter().find(|w| Some(w.id) == blocker && w.state == WState::Ready) {
                        pick = Some((g.next.wrapping_sub(1), w.id));
                    }
                }
                for k in 0..if pick.is_some() { 0 } else { n } {
                    let i = (g.next + k) % n;
                    let w = &mut g.workers[i];
                    if rest && Some(w.id) != blocker && hidden.contains(&w.id) { continue; }
                    let runnable = match w.state {
                        WState::Ready => true,
                        WState::Sleep(t) | WState::Poll { until: t, .. } => t <= now,
                        WState::Wait { until, notified, .. } => notified || until.is_some_and(|t| t <= now),
                        WState::Io | WState::Done => false,
                    };
                    if runnable {
                        w.state = WState::Ready;
                        pick = Some((i, w.id));
                        break;
                    }
                }
                if let Some((i, _)) = pick {
                    g.next = i.wrapping_add(1);
                }
                pick.map(|p| p.1)
            };
            let Some(id) = pick else { break };
            ran = true;
            let me = self.turn_key();
            self.park(me);
            let turn_began = Instant::now();
            {
                let mut g = sched.m.lock().unwrap();
                // `park` soltó el cerrojo de la VM: un hilo nativo que
                // entró por JNI pudo repartir turnos entretanto. Darlo a
                // un hilo ya acabado, o dentro de código nativo, sería
                // perderlo: nadie lo devolvería.
                let ready = g.workers.iter().any(|w| w.id == id && w.state == WState::Ready);
                if g.owner != 0 || !ready {
                    if crate::env_set!("A2_TURNOS") {
                        eprintln!("TURNO-PERDIDO dueño={} elegido={id} listo={ready}", g.owner);
                    }
                    drop(g);
                    #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
                    std::thread::sleep(Duration::from_micros(200));
                    self.unpark(me);
                    if start.elapsed() >= budget { break; }
                    continue;
                }
                g.vm = self as *mut Vm as usize;
                g.deadline = Some(Instant::now() + SLICE);
                g.owner = id;
                if let Some(w) = g.workers.iter().find(|w| w.id == id) { w.turn.notify_one(); }
                while g.owner != 0 {
                    g = sched.cv.wait(g).unwrap();
                }
            }
            self.unpark(me);
            if hidden.contains(&id) { self.worker_spent(turn_began.elapsed()); }
            if turn_began.elapsed().as_millis() > 100 {
                let who = self.parked.get(&id).map_or_else(String::new, |s| format!("{} {}",
                    s.app.as_ref().and_then(|(p, _)| p.as_deref()).unwrap_or("?"),
                    s.trace_frames.last().map_or_else(String::new, |f| format!("{f:?}"))));
                self.note_slow("turno de un hilo de", &who, turn_began);
            }
            // Results (onPostExecute) are delivered only from the
            // main loop (poll_system_services), like Android's
            // Handler: run_workers may be called from inside a
            // UI-thread wait (onDraw blocked on a monitor/sleep)
            // while the view tree is detached for drawing.
            if start.elapsed() >= budget {
                break;
            }
        }
        ran
    }

    /// Worker that keeps the UI thread waiting on a monitor or a class
    /// init, following the chain (its owner may wait for another one).
    fn ui_blocker(&self) -> Option<u32> {
        let mut tid = 1;
        for _ in 0..8 {
            let next = match self.monitor_waits.get(&tid) {
                Some(h) => self.monitors.owner(*h),
                None => self.init_waits.get(&tid).and_then(|c| self.initializing.get(c)).copied(),
            };
            match next {
                Some(t) => tid = t,
                None => break,
            }
        }
        tid.checked_sub(WORKER_TID_BASE)
    }

    /// UI thread idle time: run workers, sleep only if none can run.
    pub fn idle(&mut self, dur: Duration) {
        let until = Instant::now() + dur;
        loop {
            let now = Instant::now();
            if now >= until {
                return;
            }
            if !self.run_workers(until - now) {
                crate::idle_sleep((until - now).min(Duration::from_millis(1)));
            }
        }
    }

    /// Live workers (not finished).
    pub fn worker_count(&self) -> usize {
        self.sched
            .as_ref()
            .map(|s| s.m.lock().unwrap().workers.iter().filter(|w| w.state != WState::Done).count())
            .unwrap_or(0)
    }

    /// Worker: hand the baton back to the UI thread in `state`, and
    /// wait until it is ours again.
    pub(crate) fn worker_yield(&mut self, state: WState) {
        let Some(sched) = self.sched.clone() else { return };
        let id = self.worker_id;
        if id == 0 {
            return;
        }
        self.park(id);
        let deadline = {
            let mut g = sched.m.lock().unwrap();
            if let Some(w) = g.workers.iter_mut().find(|w| w.id == id) {
                w.state = state;
            }
            g.owner = 0;
            sched.cv.notify_all();
            if let Some(turn) = g.workers.iter().find(|w| w.id == id).map(|w| w.turn.clone()) {
                while g.owner != id { g = turn.wait(g).unwrap(); }
            }
            g.deadline
        };
        self.unpark(id);
        self.slice_deadline = deadline;
    }

    /// Interpreter checkpoint: yield when the worker slice is over.
    #[inline]
    pub(crate) fn maybe_preempt(&mut self) {
        if self.worker_id == 0 {
            return;
        }
        self.yield_tick = self.yield_tick.wrapping_add(1);
        if self.yield_tick & 15 != 0 {
            return;
        }
        self.preempt();
    }

    /// Lo mismo, sin contar: para quien ya mira solo de vez en cuando.
    #[inline]
    pub(crate) fn preempt(&mut self) {
        if self.worker_id == 0 {
            return;
        }
        if self.slice_deadline.is_some_and(|d| Instant::now() >= d) {
            self.worker_yield(WState::Ready);
        }
    }

    /// Run `f` (which must not touch the VM) without the baton when on
    /// a worker: network I/O overlaps with the UI thread.
    pub(crate) fn blocking<R>(&mut self, f: impl FnOnce() -> R) -> R {
        let Some(sched) = self.sched.clone() else { return f() };
        let id = self.worker_id;
        if id == 0 {
            return f();
        }
        self.park(id);
        {
            let mut g = sched.m.lock().unwrap();
            if let Some(w) = g.workers.iter_mut().find(|w| w.id == id) {
                w.state = WState::Io;
            }
            g.owner = 0;
            sched.cv.notify_all();
        }
        let r = f();
        let deadline = {
            let mut g = sched.m.lock().unwrap();
            if let Some(w) = g.workers.iter_mut().find(|w| w.id == id) {
                w.state = WState::Ready;
            }
            if let Some(turn) = g.workers.iter().find(|w| w.id == id).map(|w| w.turn.clone()) {
                while g.owner != id { g = turn.wait(g).unwrap(); }
            }
            g.deadline
        };
        self.unpark(id);
        self.slice_deadline = deadline;
        r
    }

    /// `Thread.sleep` on a worker: give the baton away until due.
    pub(crate) fn worker_sleep(&mut self, d: Duration) {
        self.worker_yield(WState::Sleep(Instant::now() + d));
    }

    /// UI thread blocked on something a worker will do (monitor held
    /// by a worker, `wait()` for a worker's `notify`): run workers
    /// until `done()` or `until`. Returns `done()`.
    pub(crate) fn ui_wait_for(&mut self, until: Option<Instant>, mut done: impl FnMut(&mut Vm) -> bool) -> bool {
        let mut report_at = Instant::now() + STUCK;
        loop {
            if Instant::now() >= report_at {
                report_at += STUCK * 6;
                let report = self.stuck_report();
                eprintln!("{report}");
                self.log_framework(report);
            }
            if done(self) {
                return true;
            }
            if until.is_some_and(|t| Instant::now() >= t) {
                return false;
            }
            if self.worker_count() == 0 {
                // Nobody can change the condition.
                return done(self);
            }
            if !self.run_workers(Duration::from_millis(2)) {
                crate::idle_sleep(Duration::from_micros(500));
            }
        }
    }

    /// Block the calling Java thread until `done` or the deadline
    /// (BlockingQueue.take/poll(timeout)). Workers sleep in short
    /// slices handing the baton back; the UI thread runs workers.
    /// Without threads nobody else can fill the queue: one check.
    pub(crate) fn blocking_wait(&mut self, until: Option<Instant>, done: impl FnMut(&mut Vm) -> bool) -> bool {
        self.blocking_wait_on(0, until, done)
    }

    /// Lo mismo cuando quien cambie la condición avisa con `wake_polls(on)`.
    /// Cada hilo parado miraba cada 2 ms: con decenas de ellos el testigo no
    /// paraba de cambiar de manos y el que trabajaba apenas avanzaba.
    pub(crate) fn blocking_wait_on(&mut self, on: u32, until: Option<Instant>, mut done: impl FnMut(&mut Vm) -> bool) -> bool {
        if !self.threads_enabled() {
            return done(self);
        }
        if !self.on_worker() {
            return self.ui_wait_for(until, done);
        }
        let mut nap = FIRST_NAP;
        loop {
            if done(self) {
                return true;
            }
            let now = Instant::now();
            if until.is_some_and(|t| now >= t) {
                return false;
            }
            let step = now + nap;
            self.poll_on(on, until.map_or(step, |t| t.min(step)));
            nap = (nap * 2).min(if on == 0 { BLIND_NAP } else { LONG_NAP });
        }
    }

    /// Duerme hasta que avisen de `on` o llegue `until`.
    fn poll_on(&mut self, on: u32, until: Instant) {
        self.polling.push(on);
        self.worker_yield(WState::Poll { on, until });
        if let Some(i) = self.polling.iter().position(|h| *h == on) { self.polling.swap_remove(i); }
    }

    /// Ha cambiado algo de `on`: que lo miren ya quienes lo esperan. Sin
    /// nadie esperando solo cuesta mirar una lista corta.
    pub(crate) fn wake_polls(&mut self, on: u32) {
        if on == 0 || !self.polling.contains(&on) { return; }
        let Some(sched) = self.sched.clone() else { return };
        let mut g = sched.m.lock().unwrap();
        let now = Instant::now();
        for w in g.workers.iter_mut() {
            if let WState::Poll { on: h, until } = &mut w.state { if *h == on { *until = now; } }
        }
    }

    /// `Thread.interrupt()`: mark the thread and wake it if it sleeps or
    /// waits. Running code only sees the mark, as in Java; throwing from
    /// any instruction left monitors locked for ever (WhatsApp froze).
    pub(crate) fn interrupt_thread(&mut self, thread: u32) {
        let Some(t) = self.thread_registry.get_mut(thread) else { return };
        t.interrupted = true;
        let Some(sched) = self.sched.clone() else { return };
        let mut g = sched.m.lock().unwrap();
        for w in g.workers.iter_mut() {
            if self.parked.get(&w.id).is_none_or(|s| s.current_thread != thread) {
                continue;
            }
            match &mut w.state {
                WState::Sleep(t) | WState::Poll { until: t, .. } => *t = Instant::now(),
                WState::Wait { notified, .. } => *notified = true,
                _ => {}
            }
        }
    }

    /// The calling thread has a pending interrupt (not cleared).
    pub(crate) fn interrupt_pending(&self) -> bool {
        self.current_thread != 0
            && self.thread_registry.get(self.current_thread).is_some_and(|t| t.interrupted)
    }

    /// Read and clear the calling thread's interrupt mark.
    pub(crate) fn take_interrupt(&mut self) -> bool {
        self.current_thread != 0
            && self.thread_registry.get_mut(self.current_thread)
                .is_some_and(|t| std::mem::take(&mut t.interrupted))
    }

    /// InterruptedException for the calls that Java allows to throw it.
    pub(crate) fn check_interrupt(&mut self) -> Result<(), VmError> {
        if self.take_interrupt() { Err(VmError::Interrupted) } else { Ok(()) }
    }

    /// `blocking_wait` that `Thread.interrupt()` ends with an exception.
    pub(crate) fn interruptible_wait(&mut self, until: Option<Instant>, done: impl FnMut(&mut Vm) -> bool) -> Result<bool, VmError> {
        self.interruptible_wait_on(0, until, done)
    }

    /// Con aviso (`wake_polls`), como `blocking_wait_on`.
    pub(crate) fn interruptible_wait_on(&mut self, on: u32, until: Option<Instant>, mut done: impl FnMut(&mut Vm) -> bool) -> Result<bool, VmError> {
        self.check_interrupt()?;
        let mut ok = false;
        self.blocking_wait_on(on, until, |vm| { ok = done(vm); ok || vm.interrupt_pending() });
        if !ok { self.check_interrupt()?; }
        Ok(ok)
    }

    /// Deadline for a (long timeout, TimeUnit unit) argument pair.
    pub(crate) fn timeout_deadline(&mut self, lo: u32, hi: u32, unit: u32) -> Option<Instant> {
        let amount = ((hi as u64) << 32 | lo as u64) as i64;
        let nanos = if unit == 0 {
            amount.saturating_mul(1_000_000)
        } else {
            match self.call_instance(unit, "toNanos", "(J)J", &[unit, lo, hi]) {
                Ok(crate::Outcome::ReturnWide(n)) => n,
                _ => amount.saturating_mul(1_000_000),
            }
        };
        Some(Instant::now() + Duration::from_nanos(nanos.max(0) as u64))
    }

    /// java.util.concurrent.locks.LockSupport (static methods), real
    /// park/unpark with one permit per Thread. A parked worker hands the
    /// baton back (it used to return at once, so kotlinx's idle
    /// CoroutineScheduler workers spun millions of times and starved
    /// the worker doing real work).
    pub(crate) fn lock_support(&mut self, name: &str, sig: &str, args: &[u32]) -> Option<Result<Outcome, VmError>> {
        let wide = |i: usize| -> i64 {
            ((args.get(i + 1).copied().unwrap_or(0) as u64) << 32 | args.get(i).copied().unwrap_or(0) as u64) as i64
        };
        match (name, sig) {
            ("unpark", "(Ljava/lang/Thread;)V") => {
                let t = args.first().copied().unwrap_or(0);
                if t != 0 {
                    self.park_permits.insert(t);
                    self.sched_notify(t, true);
                }
                Some(Ok(Outcome::ReturnVoid))
            }
            ("park", "()V") | ("park", "(Ljava/lang/Object;)V") => {
                self.ls_park(None);
                Some(Ok(Outcome::ReturnVoid))
            }
            ("parkNanos", "(J)V") | ("parkNanos", "(Ljava/lang/Object;J)V") => {
                let nanos = wide(if sig == "(J)V" { 0 } else { 1 });
                if nanos > 0 {
                    self.ls_park(Some(Instant::now() + Duration::from_nanos(nanos as u64)));
                }
                Some(Ok(Outcome::ReturnVoid))
            }
            ("parkUntil", "(J)V") | ("parkUntil", "(Ljava/lang/Object;J)V") => {
                let deadline_ms = wide(if sig == "(J)V" { 0 } else { 1 });
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                if deadline_ms > now_ms {
                    self.ls_park(Some(Instant::now() + Duration::from_millis((deadline_ms - now_ms) as u64)));
                }
                Some(Ok(Outcome::ReturnVoid))
            }
            ("getBlocker", _) => Some(Ok(Outcome::ReturnObject(0))),
            _ => None,
        }
    }

    fn ls_park(&mut self, until: Option<Instant>) {
        if self.current_thread == 0 && !self.on_worker() {
            let _ = self.native_thread_current(&[], 0);
        }
        let me = self.current_thread;
        if self.park_permits.remove(&me) || self.interrupt_pending() {
            return;
        }
        if self.on_worker() {
            self.worker_yield(WState::Wait { handle: me, until, notified: false });
        } else if self.threads_enabled() {
            // UI thread: let workers run until unparked or the deadline
            // (unbounded park capped like a UI Object.wait).
            let forever = until.is_none();
            let until = until.or_else(|| Some(Instant::now() + Duration::from_secs(5)));
            let woken = self.ui_wait_for(until, |vm| vm.park_permits.contains(&me) || vm.interrupt_pending());
            if forever && !woken {
                let report = self.stuck_report();
                eprintln!("{report}");
                self.log_framework(report);
            }
        }
        // Cooperative mode (threads off): nobody else can unpark us;
        // return like a spurious wakeup (allowed by LockSupport).
        self.park_permits.remove(&me);
    }

    /// Duerme el hilo de trabajo hasta un aviso sobre `handle`.
    pub(crate) fn wait_on_handle(&mut self, handle: u32, until: Option<Instant>) {
        self.worker_yield(WState::Wait { handle, until, notified: false });
    }

    /// `notify`/`notifyAll` on `handle`: wake waiting workers (and the
    /// UI thread if it waits there).
    pub(crate) fn sched_notify(&mut self, handle: u32, all: bool) {
        self.wake_polls(handle);
        if self.ui_waiting == Some((handle, false)) {
            self.ui_waiting = Some((handle, true));
            if !all {
                return;
            }
        }
        let Some(sched) = self.sched.clone() else { return };
        let mut g = sched.m.lock().unwrap();
        for w in g.workers.iter_mut() {
            if let WState::Wait { handle: h, notified, .. } = &mut w.state {
                if *h == handle && !*notified {
                    *notified = true;
                    if !all {
                        break;
                    }
                }
            }
        }
    }

    /// `Object.wait` with threads on: release the monitor, wait for a
    /// notify (or timeout), take the monitor back.
    pub(crate) fn sched_object_wait(&mut self, handle: u32, timeout: Option<Duration>) -> Result<Outcome, VmError> {
        let tid = self.monitor_tid;
        let monitor = self.monitors.get_or_create(handle);
        if !monitor.is_owned_by(tid) {
            return Err(VmError::IllegalMonitorState);
        }
        let count = monitor.release_all(tid);
        self.wake_polls(handle);
        let until = timeout.filter(|d| !d.is_zero()).map(|d| Instant::now() + d);
        if self.on_worker() {
            self.worker_yield(WState::Wait { handle, until, notified: false });
        } else {
            self.ui_waiting = Some((handle, false));
            // A UI wait() nobody can satisfy returns like a spurious
            // wakeup instead of hanging the app (Java allows it).
            let until = until.or_else(|| Some(Instant::now() + Duration::from_secs(5)));
            self.ui_wait_for(until, |vm| vm.ui_waiting == Some((handle, true)) || vm.interrupt_pending());
            self.ui_waiting = None;
        }
        self.monitor_enter_blocking(handle, tid, count);
        self.check_interrupt()?;
        Ok(Outcome::ReturnVoid)
    }

    /// Take `handle`'s monitor `count` times, letting its holder run.
    pub(crate) fn monitor_enter_blocking(&mut self, handle: u32, tid: u32, count: u32) {
        let monitor = self.monitors.get_or_create(handle);
        if monitor.try_enter_n(tid, count) {
            return;
        }
        self.monitor_waits.insert(tid, handle);
        if self.on_worker() {
            // Lo suelta quien lo tenga (`wake_polls`); sin aviso, se reintenta.
            let mut nap = Duration::from_micros(500);
            while !monitor.try_enter_n(tid, count) {
                self.poll_on(handle, Instant::now() + nap);
                nap = (nap * 2).min(BLIND_NAP);
            }
        } else {
            let m2 = monitor.clone();
            if !self.ui_wait_for(None, |_| m2.try_enter_n(tid, count)) {
                // Owner can never release (no live worker): take it
                // anyway rather than freezing the UI forever.
                self.log_framework(format!("monitor {handle}: dueño sin hilo vivo, tomado por el hilo principal"));
                monitor.force_enter(tid, count);
            }
        }
        self.monitor_waits.remove(&tid);
    }

    /// Deliver finished AsyncTasks on the UI thread.
    pub(crate) fn finish_async_results(&mut self) {
        if self.on_worker() || self.async_done.is_empty() {
            return;
        }
        let done = std::mem::take(&mut self.async_done);
        // Ya no están en la lista: que el recolector no se los lleve.
        let mark = self.local_roots.len();
        self.local_roots.extend(done.iter().flat_map(|(task, result, _)| [*task, *result]));
        for (task, result, ok) in done {
            if !ok {
                continue;
            }
            let cancelled = self.obj_field(task, "Landroid/os/AsyncTask;", "mCancelled", "Z") != 0;
            let callback = if cancelled { "onCancelled" } else { "onPostExecute" };
            self.set_obj_field(task, "Landroid/os/AsyncTask;", "asteroid:finished", "Z", 1);
            if let Err(e) = self.run_as_owner(&[task], |vm| vm.call_instance(task, callback, "(Ljava/lang/Object;)V", &[task, result])) {
                let detail = self.describe_vm_error(&e);
                self.log_framework(format!("AsyncTask {callback} falló: {detail}"));
            }
        }
        self.local_roots.truncate(mark);
    }

    fn handle_service_intent(&mut self, service: u32, intent: u32) {
        if let Err(e) = self.call_instance(service, "onHandleIntent", "(Landroid/content/Intent;)V", &[service, intent]) {
            let detail = self.describe_vm_error(&e);
            self.log_framework(format!("IntentService.onHandleIntent falló: {detail}"));
        }
    }

    /// `IntentService.onStart`: encola el intent; el hilo del servicio los
    /// atiende de uno en uno y el servicio acaba al vaciarse la cola.
    pub(crate) fn queue_service_intent(&mut self, service: u32, intent: u32) -> Result<(), VmError> {
        if let Some(q) = self.intent_queue.get_mut(&service) {
            q.push_back(intent);
            return Ok(());
        }
        self.intent_queue.insert(service, std::collections::VecDeque::from([intent]));
        let thread = self.alloc_object("Ljava/lang/Thread;")?;
        self.thread_registry.register("IntentService".to_string(), thread);
        if !self.spawn_worker(Job::Service { service, thread }, "servicio") {
            // Sin hilos (A2_THREADS=0) se atiende en el acto.
            self.handle_service_intent(service, intent);
            self.intent_queue.remove(&service);
            self.intent_finished.push(service);
        }
        Ok(())
    }

    pub(crate) fn finish_intent_services(&mut self) {
        for service in std::mem::take(&mut self.intent_finished) {
            // Llegó otro intent entretanto: el servicio sigue vivo.
            if self.intent_queue.contains_key(&service) { continue; }
            self.services.running_services.retain(|_, (s, _)| *s != service);
            let _ = self.call_instance(service, "onDestroy", "()V", &[service]);
        }
    }

    pub(crate) fn describe_vm_error(&self, e: &VmError) -> String {
        match e {
            VmError::UncaughtException(h) => self.describe_exception(*h),
            other => format!("{other:?}"),
        }
    }

    /// Body of a worker, run with the baton held.
    fn run_job(&mut self, id: u32) {
        let Some(job) = self.worker_jobs.remove(&id) else { return };
        match job {
            Job::Thread { thread } => {
                if let Some(t) = self.thread_registry.get_mut(thread) {
                    t.alive = true;
                }
                let result = self.call_instance(thread, "run", "()V", &[thread]);
                if let Err(e) = result {
                    if !matches!(e, VmError::ThreadParked) {
                        let detail = self.describe_vm_error(&e);
                        self.log_framework(format!("Thread.run falló: {detail}"));
                    }
                }
                if let Some(t) = self.thread_registry.get_mut(thread) {
                    t.alive = false;
                }
                // join() waits on the Thread object.
                self.sched_notify(thread, true);
            }
            Job::Async { task, params, .. } => {
                // El código de la tarea puede soltar su propio `this`.
                self.local_roots.extend([task, params]);
                let r = self.call_instance(task, "doInBackground", "([Ljava/lang/Object;)Ljava/lang/Object;", &[task, params]);
                self.async_result(task, &r);
                match r {
                    Ok(out) => {
                        let h = match out {
                            Outcome::ReturnObject(h) => h,
                            _ => 0,
                        };
                        self.async_done.push((task, h, true));
                    }
                    Err(e) => {
                        let detail = self.describe_vm_error(&e);
                        self.log_framework(format!("AsyncTask doInBackground falló: {detail}"));
                        self.async_done.push((task, 0, false));
                    }
                }
                self.async_running = self.async_running.saturating_sub(1);
                let cls = self.object_class(task).unwrap_or("?").to_string();
                self.log_framework(format!("AsyncTask {cls}: doInBackground terminado"));
            }
            Job::Gl { view, thread } => {
                self.local_roots.push(view);
                #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
                self.gl_thread(view);
                self.sched_notify(thread, true);
            }
            Job::Looper { thread, looper } => self.run_looper(thread, looper),
            #[cfg(test)]
            Job::Test { body, .. } => body(self),
            Job::Service { service, .. } => {
                self.local_roots.push(service);
                while let Some(intent) = self.intent_queue.get(&service).and_then(|q| q.front().copied()) {
                    self.handle_service_intent(service, intent);
                    if let Some(q) = self.intent_queue.get_mut(&service) { q.pop_front(); }
                }
                self.intent_queue.remove(&service);
                // stopSelf(startId): onDestroy va en el hilo principal.
                self.intent_finished.push(service);
            }
        }
    }
}

fn set_state(sched: &Sched, id: u32, state: WState) {
    let mut g = sched.m.lock().unwrap();
    if let Some(w) = g.workers.iter_mut().find(|w| w.id == id) {
        w.state = state;
    }
}

fn worker_main(sched: Arc<Sched>, id: u32, turn: Arc<Condvar>) {
    let (ptr, deadline) = {
        let mut g = sched.m.lock().unwrap();
        while g.owner != id {
            g = turn.wait(g).unwrap();
        }
        (VmPtr(g.vm), g.deadline)
    };
    // SAFETY: the baton serialises all access to the Vm; the UI
    // thread does not touch it until `owner` returns to 0, and the Vm
    // does not move while threads are enabled.
    let vm: &mut Vm = unsafe { &mut *(ptr.0 as *mut Vm) };
    vm.unpark(id);
    vm.slice_deadline = deadline;
    vm.run_job(id);
    // Done: drop our per-thread state and give the baton back.
    let _ = vm.take_thread_state();
    #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        vm.give_back();
        crate::native::gil::baton_release();
    }
    let mut g = sched.m.lock().unwrap();
    if let Some(w) = g.workers.iter_mut().find(|w| w.id == id) {
        w.state = WState::Done;
    }
    g.owner = 0;
    sched.cv.notify_all();
}

/// Roots held by the scheduler side tables.
pub(crate) fn sched_roots(vm: &Vm, out: &mut Vec<u32>) {
    for st in vm.parked.values() {
        out.extend(st.roots());
    }
    for job in vm.worker_jobs.values() {
        out.extend(job.handles());
    }
    for (task, result, _) in &vm.async_done {
        out.push(*task);
        out.push(*result);
    }
    out.extend(vm.async_queue.iter().flat_map(|(t, p)| [*t, *p]));
}

pub(crate) type ParkedMap = HashMap<u32, ThreadState>;

impl Vm {
    /// Quién espera a quién cuando el hilo principal no avanza.
    fn stuck_report(&self) -> String {
        let mut out = String::from("hilo principal esperando demasiado\n");
        for f in self.trace_frames.iter().rev().take(12) {
            out.push_str(&format!("    en {}.{}\n", f.class_name(), f.method_name()));
        }
        for (h, owner, n) in self.monitors.held() {
            out.push_str(&format!("monitor {h} ({}) de {owner} x{n}\n", self.object_class(h).unwrap_or("?")));
        }
        for (tid, h) in &self.monitor_waits { out.push_str(&format!("{tid} espera el monitor {h}\n")); }
        for (tid, c) in &self.init_waits {
            out.push_str(&format!("{tid} espera la clase {c}, que inicializa {:?}\n", self.initializing.get(c)));
        }
        out + &self.threads_report()
    }

    /// Diagnostics: state and Java stack of every live worker.
    pub fn threads_report(&self) -> String {
        let Some(sched) = &self.sched else { return String::new() };
        let g = sched.m.lock().unwrap();
        let mut out = String::new();
        for w in &g.workers {
            out.push_str(&format!("hilo {} {:?}\n", w.id, w.state));
            if let Some(st) = self.parked.get(&w.id) {
                for f in st.trace_frames.iter().rev().take(12) {
                    out.push_str(&format!("    en {}.{}\n", f.class_name(), f.method_name()));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un hilo parado en una cola no gasta turnos, y el aviso lo despierta ya.
    #[test]
    fn waiting_threads_sleep_until_told() {
        let mut vm = Vm::empty();
        vm.enable_threads();
        let q = vm.alloc_object("Ljava/lang/Object;").unwrap();
        let (looks, open) = (Arc::new(std::sync::atomic::AtomicU32::new(0)), Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let relaxed = std::sync::atomic::Ordering::Relaxed;
        let (l, o) = (looks.clone(), open.clone());
        assert!(vm.spawn_worker(Job::Test { thread: q, body: Box::new(move |vm| {
            vm.blocking_wait_on(q, None, |_| { l.fetch_add(1, relaxed); o.load(relaxed) });
        }) }, "espera"));
        vm.idle(Duration::from_millis(400));
        assert!((2..14).contains(&looks.load(relaxed)), "miró {} veces", looks.load(relaxed));
        open.store(true, relaxed);
        vm.wake_polls(q);
        let told = Instant::now();
        while vm.worker_count() > 0 && told.elapsed() < Duration::from_secs(2) { vm.idle(Duration::from_millis(1)); }
        assert!(told.elapsed() < Duration::from_millis(100), "tardó {:?}", told.elapsed());
        assert!(vm.polling.is_empty());
    }
    use crate::{ClassInfo, FieldInfo, MethodInfo, MethodKind};

    /// Una clase a medio inicializar por otro hilo no se usa: hay que
    /// esperar a su `<clinit>` (antes se leían sus estáticos a null).
    #[test]
    fn class_init_waits_for_the_other_thread() {
        let mut vm = Vm::empty();
        let mut dex = vm.dexes[0].as_ref().clone();
        dex.fields.push(asteroid_dex::FieldRef {
            class_type: "LA;".into(), field_type: "I".into(), name: "x".into(),
        });
        let code = |insns: Vec<u16>| asteroid_dex::CodeItem {
            registers_size: 2, ins_size: 0, outs_size: 0, tries_size: 0, debug_info_off: 0,
            insns, tries: Vec::new(), handlers: Vec::new(), line_table: Vec::new(), debug_file: None,
        };
        // for (v0 = 0; v0 < 0x100000; v0++); A.x = v0;
        let clinit = code(vec![0x0012, 0x0115, 0x0010, 0x00d8, 0x0100, 0x1034, 0xfffe, 0x0067, 0, 0x000e]);
        // return A.x
        let run = asteroid_dex::CodeItem { ins_size: 1, ..code(vec![0x0060, 0, 0x000e]) };
        vm.dexes[0] = Arc::new(dex);
        let class = |name: &str, parent: &str, fields: Vec<FieldInfo>, method: &str, code: asteroid_dex::CodeItem| ClassInfo {
            descriptor: name.into(), superclass: Some(parent.into()), static_fields: fields, instance_fields: Vec::new(),
            methods: vec![MethodInfo {
                name: method.into(), signature: "()V".into(), access_flags: 1,
                kind: MethodKind::Code { code: Arc::new(code), dex: 0 },
            }],
        };
        let x = FieldInfo { name: "x".into(), type_desc: "I".into(), access_flags: 8 };
        vm.classes.insert("LA;".into(), class("LA;", "Ljava/lang/Object;", vec![x], "<clinit>", clinit));
        vm.classes.insert("LT;".into(), class("LT;", "Ljava/lang/Thread;", Vec::new(), "run", run));
        // `empty()` rechaza sget/sput.
        vm.headless = false;
        vm.enable_threads();
        let thread = vm.alloc_object("LT;").unwrap();
        assert!(vm.spawn_worker(Job::Thread { thread }, "prueba"));
        let start = Instant::now();
        while !vm.initializing.contains_key("LA;") {
            assert!(!vm.initialized.contains("LA;") && start.elapsed() < Duration::from_secs(20), "{:?}", vm.framework_log());
            vm.run_workers(Duration::from_millis(1));
        }
        assert_eq!(vm.get_static("LA;", "x", "I"), 0);
        vm.ensure_initialized("LA;").unwrap();
        assert_eq!(vm.get_static("LA;", "x", "I"), 0x100000);
        assert!(vm.initializing.is_empty() && vm.init_waits.is_empty());
    }

    /// Tras un pánico al abrir una app, el hilo queda como estaba.
    #[test]
    fn a_panic_leaves_nothing_locked() {
        let mut vm = Vm::empty();
        vm.enable_threads();
        let me = vm.monitor_tid;
        assert!(vm.monitors.get_or_create(3).try_enter(me));
        let guard = vm.panic_guard();
        assert!(vm.monitors.get_or_create(3).try_enter(me));
        assert!(vm.monitors.get_or_create(4).try_enter(me));
        assert!(vm.monitors.get_or_create(5).try_enter(1001));
        vm.initializing.insert("LMedia;".into(), me);
        vm.recover_panic(guard);
        let mut held = vm.monitors.held();
        held.sort();
        assert_eq!(held, vec![(3, me, 1), (5, 1001, 1)]);
        assert!(vm.initializing.is_empty());
    }

    /// El hilo que frena al principal recibe la mitad de los turnos.
    #[test]
    fn ui_blocker_follows_the_chain() {
        let mut vm = Vm::empty();
        vm.enable_threads();
        assert_eq!(vm.ui_blocker(), None);
        assert!(vm.monitors.get_or_create(7).try_enter(1003));
        vm.monitor_waits.insert(1, 7);
        assert_eq!(vm.ui_blocker(), Some(3));
        assert!(vm.monitors.get_or_create(9).try_enter(1005));
        vm.monitor_waits.insert(1003, 9);
        assert_eq!(vm.ui_blocker(), Some(5));
        // Un ciclo no puede dejarlo dando vueltas.
        vm.monitor_waits.insert(1005, 7);
        assert!(vm.ui_blocker().is_some());
    }

    /// `interrupt()` a un hilo dentro de `synchronized` no lo aborta: suelta
    /// el monitor al acabar y la marca queda para `interrupted()`.
    #[test]
    fn interrupt_does_not_leave_monitors_locked() {
        let mut vm = Vm::empty();
        vm.headless = false;
        // synchronized (this) { for (v0 = 0; v0 < 0x100000; v0++); }
        let code = asteroid_dex::CodeItem {
            registers_size: 3, ins_size: 1, outs_size: 0, tries_size: 0, debug_info_off: 0,
            insns: vec![0x021d, 0x0012, 0x0115, 0x0010, 0x00d8, 0x0100, 0x1034, 0xfffe, 0x021e, 0x000e],
            tries: Vec::new(), handlers: Vec::new(), line_table: Vec::new(), debug_file: None,
        };
        vm.classes.insert("LT;".into(), ClassInfo {
            descriptor: "LT;".into(), superclass: Some("Ljava/lang/Thread;".into()),
            static_fields: Vec::new(), instance_fields: Vec::new(),
            methods: vec![MethodInfo {
                name: "run".into(), signature: "()V".into(), access_flags: 1,
                kind: MethodKind::Code { code: Arc::new(code), dex: 0 },
            }],
        });
        vm.enable_threads();
        let thread = vm.alloc_object("LT;").unwrap();
        vm.thread_registry.register("prueba".into(), thread);
        assert!(vm.spawn_worker(Job::Thread { thread }, "prueba"));
        while vm.monitors.held().is_empty() {
            vm.run_workers(Duration::from_millis(1));
        }
        vm.interrupt_thread(thread);
        let start = Instant::now();
        while vm.worker_count() > 0 && start.elapsed() < Duration::from_secs(20) {
            vm.run_workers(Duration::from_millis(5));
        }
        assert!(vm.monitors.held().is_empty(), "{}", vm.stuck_report());
        assert!(vm.thread_registry.get(thread).unwrap().interrupted, "{:?}", vm.framework_log());
    }
}
