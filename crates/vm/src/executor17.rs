//! `java.util.concurrent` del perfil Android 17: grupos de hilos con su
//! `ThreadFactory`, tareas con retardo o periódicas y `Future` con espera,
//! cancelación y plazo. El perfil 2.0 sigue con su ejecutor de siempre.
use super::*;
use crate::natives::{EXEC_STATE as POOL, EXEC_WORKER as WORKER};
use std::time::{Duration, Instant};

const OBJ: &str = "Ljava/lang/Object;";
const FT: &str = "Ljava/util/concurrent/FutureTask;";
const SFT: &str = "Ljava/util/concurrent/ScheduledThreadPoolExecutor$ScheduledFutureTask;";
const SCHED: &str = "Ljava/util/concurrent/ScheduledThreadPoolExecutor;";
const FACTORY: &str = "Ljava/util/concurrent/ThreadFactory;";
const REJECT: &str = "Ljava/util/concurrent/RejectedExecutionHandler;";
/// Lo que un hilo sin trabajo espera antes de terminar.
const IDLE: Duration = Duration::from_secs(5);
/// Estados de un FutureTask.
const RUNNING: u32 = 1;
const DONE: u32 = 2;
const FAILED: u32 = 3;
const CANCELLED: u32 = 4;
type Reply = Option<Result<Outcome, VmError>>;

fn thrown(class: &str, msg: &str) -> VmError { VmError::Throw(format!("Ljava/util/concurrent/{class};"), msg.into()) }

/// Palabra donde empieza el argumento de tipo `ty`; args[0] es el receptor.
pub(crate) fn arg_at(sig: &str, ty: &str, first: usize) -> Option<usize> {
    let mut at = first;
    for p in sig_param_descs(sig) {
        if p == ty { return Some(at); }
        at += if p == "J" || p == "D" { 2 } else { 1 };
    }
    None
}

impl Vm {
    pub(super) fn register_executor17(&mut self) {
        // Base de las colas de las apps: ellas ponen offer(), poll() y peek().
        self.classes.entry("Ljava/util/AbstractQueue;".into()).or_insert_with(|| ClassInfo {
            descriptor: "Ljava/util/AbstractQueue;".into(), superclass: Some("Ljava/util/AbstractCollection;".into()), static_fields: vec![], instance_fields: vec![],
            methods: [("add", "(Ljava/lang/Object;)Z"), ("remove", "()Ljava/lang/Object;"), ("element", "()Ljava/lang/Object;"), ("clear", "()V")]
                .map(|(n, s)| MethodInfo { name: n.into(), access_flags: 1, signature: s.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) }).into(),
        });
        self.classes.insert(SFT.into(), ClassInfo {
            descriptor: SFT.into(), superclass: Some(FT.into()), static_fields: vec![], instance_fields: vec![],
            methods: [("getDelay", "(Ljava/util/concurrent/TimeUnit;)J"), ("compareTo", "(Ljava/lang/Object;)I"), ("isPeriodic", "()Z")]
                .map(|(n, s)| MethodInfo { name: n.into(), access_flags: 1, signature: s.into(), kind: MethodKind::Native(NativeFn::ExecutorFn) }).into(),
        });
    }

    fn pf(&self, h: u32, name: &str) -> u32 { self.obj_field(h, POOL, name, OBJ) }
    fn pset(&mut self, h: u32, name: &str, v: u32) { self.set_obj_field(h, POOL, name, OBJ, v) }
    /// Contador o marca del grupo.
    fn pn(&self, h: u32, name: &str) -> u32 { self.obj_field(h, POOL, name, "I") }
    fn pnset(&mut self, h: u32, name: &str, v: u32) { self.set_obj_field(h, POOL, name, "I", v) }

    fn state(&self, ft: u32) -> u32 { self.obj_field(ft, FT, "a2:state", "I") }
    fn set_state(&mut self, ft: u32, v: u32) { self.set_obj_field(ft, FT, "a2:state", "I", v) }
    fn long(&self, ft: u32, name: &str) -> i64 {
        ((self.obj_field(ft, FT, &format!("{name}#hi"), "J") as u64) << 32 | self.obj_field(ft, FT, name, "J") as u64) as i64
    }
    fn set_long(&mut self, ft: u32, name: &str, v: i64) {
        self.set_obj_field(ft, FT, name, "J", v as u32);
        self.set_obj_field(ft, FT, &format!("{name}#hi"), "J", (v >> 32) as u32);
    }
    fn nanos_now(&self) -> i64 { self.boot_instant.elapsed().as_nanos() as i64 }

    fn unit_nanos(&mut self, lo: u32, hi: u32, unit: u32) -> Result<i64, VmError> {
        match self.call_instance(unit, "toNanos", "(J)J", &[unit, lo, hi])? { Outcome::ReturnWide(n) => Ok(n), _ => Ok(0) }
    }

    /// Lista interna del grupo (`queue` o `threads`), visible para el recolector.
    fn pool_list(&mut self, exec: u32, name: &str) -> u32 {
        let h = self.pf(exec, name);
        if h != 0 { return h; }
        let h = self.push_object(Object { class: "Ljava/util/ArrayList;".into(), fields: Default::default(), kind: ObjectKind::RustArrayList(vec![]), marked: false });
        self.pset(exec, name, h);
        h
    }
    fn items(&self, list: u32) -> &[u32] {
        match self.object(list).map(|o| &o.kind) { Some(ObjectKind::RustArrayList(v)) => v, _ => &[] }
    }
    fn items_mut(&mut self, list: u32) -> Option<&mut Vec<u32>> {
        match self.heap.get_mut(list.wrapping_sub(1) as usize).map(|o| &mut o.kind) { Some(ObjectKind::RustArrayList(v)) => Some(v), _ => None }
    }

    // ---- FutureTask ----

    fn new_future(&mut self, class: &str, task: u32, callable: bool, result: u32) -> Result<u32, VmError> {
        if task == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let ft = self.alloc_object(class)?;
        self.set_obj_field(ft, FT, "task", OBJ, task);
        self.set_obj_field(ft, FT, "callable", "Z", callable as u32);
        self.set_obj_field(ft, FT, "result", OBJ, result);
        Ok(ft)
    }

    /// Ejecuta la tarea una vez. Una periódica que va bien vuelve a quedar
    /// lista, y entonces devuelve `true`.
    fn future_run17(&mut self, ft: u32) -> Result<bool, VmError> {
        if self.state(ft) != 0 { return Ok(false); }
        self.set_state(ft, RUNNING);
        let me = self.current_thread;
        self.set_obj_field(ft, FT, "a2:runner", OBJ, me);
        let task = self.obj_field(ft, FT, "task", OBJ);
        let callable = self.obj_field(ft, FT, "callable", "Z") != 0;
        let r = if callable { self.call_instance(task, "call", "()Ljava/lang/Object;", &[task]) }
            else { self.call_instance(task, "run", "()V", &[task]) };
        self.set_obj_field(ft, FT, "a2:runner", OBJ, 0);
        let failed = match r {
            Ok(v) => {
                if self.state(ft) != RUNNING { return Ok(false); }
                if self.long(ft, "a2:period") != 0 { self.set_state(ft, 0); return Ok(true); }
                if let (Outcome::ReturnObject(h), true) = (v, callable) { self.set_obj_field(ft, FT, "result", OBJ, h); }
                false
            }
            Err(e) => {
                let h = self.error_to_throwable(&e, 0)?;
                self.pending_exception = 0;
                if self.state(ft) != RUNNING { return Ok(false); }
                self.set_obj_field(ft, FT, "exception", "Ljava/lang/Throwable;", h);
                true
            }
        };
        self.finish_future(ft, if failed { FAILED } else { DONE })?;
        Ok(false)
    }

    fn finish_future(&mut self, ft: u32, state: u32) -> Result<(), VmError> {
        self.set_state(ft, state);
        self.set_obj_field(ft, FT, "done", "Z", 1);
        self.wake_polls(ft);
        // FutureTask.done(): solo si la app lo redefine.
        let class = self.object_class(ft).unwrap_or("").to_string();
        if self.find_method_declaring(&class, "done", "()V").is_some_and(|(_, m)| matches!(m.kind, MethodKind::Code { .. })) {
            self.call_instance(ft, "done", "()V", &[ft])?;
        }
        Ok(())
    }

    fn future_call(&mut self, ft: u32, args: &[u32], sig: &str, name: &str) -> Reply {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let int = |b: bool| Some(Ok(Outcome::ReturnInt(b as i32)));
        match name {
            "run" => Some(self.future_run17(ft).map(|_| Outcome::ReturnVoid)),
            "isDone" => int(self.state(ft) >= DONE),
            "isCancelled" => int(self.state(ft) == CANCELLED),
            "isPeriodic" => int(self.long(ft, "a2:period") != 0),
            "cancel" => Some((|| {
                if self.state(ft) >= DONE { return Ok(Outcome::ReturnInt(0)); }
                let runner = self.obj_field(ft, FT, "a2:runner", OBJ);
                if a(1) != 0 && runner != 0 { self.interrupt_thread(runner); }
                self.finish_future(ft, CANCELLED)?;
                Ok(Outcome::ReturnInt(1))
            })()),
            "get" => Some((|| {
                if !self.threads_enabled() { self.future_run17(ft)?; }
                let until = if sig.starts_with("(J") { self.timeout_deadline(a(1), a(2), a(3)) } else { None };
                if self.state(ft) < DONE && !self.interruptible_wait_on(ft, until, |vm| vm.state(ft) >= DONE)? {
                    return Err(thrown("TimeoutException", ""));
                }
                match self.state(ft) {
                    CANCELLED => Err(thrown("CancellationException", "")),
                    FAILED => {
                        let cause = self.obj_field(ft, FT, "exception", "Ljava/lang/Throwable;");
                        let ee = self.alloc_object("Ljava/util/concurrent/ExecutionException;")?;
                        self.call_instance(ee, "<init>", "(Ljava/lang/Throwable;)V", &[ee, cause])?;
                        Err(VmError::UncaughtException(ee))
                    }
                    _ => Ok(Outcome::ReturnObject(self.obj_field(ft, FT, "result", OBJ))),
                }
            })()),
            "getDelay" => Some((|| {
                let left = self.long(ft, "a2:at") - self.nanos_now();
                let nanos = self.statics.get(&("Ljava/util/concurrent/TimeUnit;".into(), "NANOSECONDS".into(), "Ljava/util/concurrent/TimeUnit;".into())).copied().unwrap_or(0);
                self.call_instance(a(1), "convert", "(JLjava/util/concurrent/TimeUnit;)J", &[a(1), left as u32, (left >> 32) as u32, nanos])
            })()),
            "compareTo" => Some(Ok(Outcome::ReturnInt(self.long(ft, "a2:at").cmp(&self.long(a(1), "a2:at")) as i32))),
            _ => None,
        }
    }

    // ---- grupos de hilos ----

    fn reject(&mut self, exec: u32, task: u32) -> Result<(), VmError> {
        let handler = self.pf(exec, "a2:rejected");
        if handler == 0 {
            return Err(thrown("RejectedExecutionException", "Task rejected from a terminated executor"));
        }
        let class = self.object_class(handler).unwrap_or("").to_string();
        match class.rsplit('$').next().unwrap_or("") {
            "AbortPolicy;" if class.starts_with(&POOL[..POOL.len() - 1]) => Err(thrown("RejectedExecutionException", "Task rejected")),
            "DiscardPolicy;" | "DiscardOldestPolicy;" | "CallerRunsPolicy;" if class.starts_with(&POOL[..POOL.len() - 1]) => Ok(()),
            _ => self.call_instance(handler, "rejectedExecution", "(Ljava/lang/Runnable;Ljava/util/concurrent/ThreadPoolExecutor;)V", &[handler, task, exec]).map(|_| ()),
        }
    }

    fn pool_push(&mut self, exec: u32, task: u32) -> Result<(), VmError> {
        if task == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        if self.pn(exec, "a2:shutdown") != 0 { return self.reject(exec, task); }
        let q = self.pool_list(exec, "a2:queue");
        if let Some(v) = self.items_mut(q) { v.push(task); }
        let waiting = self.items(q).len() as u32;
        let cap = match self.pn(exec, "threads") { 0 => 16, n => n };
        let (workers, idle) = (self.pn(exec, "a2:workers"), self.pn(exec, "a2:idle"));
        // Despierta a quien espera en la cola.
        self.sched_notify(exec, true);
        if idle >= waiting || workers >= cap { return Ok(()); }
        self.pnset(exec, "a2:workers", workers + 1);
        let worker = self.alloc_object(WORKER)?;
        self.set_obj_field(worker, WORKER, "executor", OBJ, exec);
        // El hilo es de la app de la tarea, no de la que está delante.
        let inner = self.obj_field(task, FT, "task", OBJ);
        if let Some(owner) = self.owner_of(&[inner, task, exec]) { self.stamp(worker, owner); }
        let factory = self.pf(exec, "a2:factory");
        let thread = match factory {
            0 => {
                let t = self.alloc_object("Ljava/lang/Thread;")?;
                self.call_instance(t, "<init>", "(Ljava/lang/Runnable;)V", &[t, worker])?;
                t
            }
            f => match self.call_instance(f, "newThread", "(Ljava/lang/Runnable;)Ljava/lang/Thread;", &[f, worker]) {
                Ok(Outcome::ReturnObject(t)) if t != 0 => t,
                r => {
                    self.pnset(exec, "a2:workers", workers);
                    return r.map(|_| ());
                }
            },
        };
        let threads = self.pool_list(exec, "a2:threads");
        if let Some(v) = self.items_mut(threads) { v.push(thread); }
        self.call_instance(thread, "start", "()V", &[thread])?;
        Ok(())
    }

    /// Momento en que toca una tarea; las normales, ya.
    fn due(&self, task: u32) -> i64 { if self.object_class(task) == Some(SFT) { self.long(task, "a2:at") } else { 0 } }

    /// Posición y momento de la tarea que toca antes.
    fn next_task(&self, q: u32) -> Option<(usize, i64)> {
        self.items(q).iter().enumerate().map(|(i, t)| (i, self.due(*t))).min_by_key(|(i, at)| (*at, *i))
    }

    fn pool_worker(&mut self, exec: u32) -> Result<Outcome, VmError> {
        let me = self.current_thread;
        let q = self.pool_list(exec, "a2:queue");
        let r = self.pool_loop(exec, q);
        let n = self.pn(exec, "a2:workers");
        self.pnset(exec, "a2:workers", n.saturating_sub(1));
        let threads = self.pf(exec, "a2:threads");
        if let Some(v) = self.items_mut(threads) { v.retain(|t| *t != me); }
        self.sched_notify(exec, true);
        r.map(|_| Outcome::ReturnVoid)
    }

    fn pool_loop(&mut self, exec: u32, q: u32) -> Result<(), VmError> {
        let class = self.object_class(exec).unwrap_or("").to_string();
        let hook = |vm: &Vm, name: &str, sig: &str| vm.find_method_declaring(&class, name, sig).is_some_and(|(_, m)| matches!(m.kind, MethodKind::Code { .. }));
        const BEFORE: &str = "(Ljava/lang/Thread;Ljava/lang/Runnable;)V";
        const AFTER: &str = "(Ljava/lang/Runnable;Ljava/lang/Throwable;)V";
        let (before, after) = (hook(self, "beforeExecute", BEFORE), hook(self, "afterExecute", AFTER));
        loop {
            let next = self.next_task(q);
            let stop = self.pn(exec, "a2:shutdown");
            if stop == 2 || (stop == 1 && next.is_none()) { return Ok(()); }
            let now = self.nanos_now();
            let Some((i, _)) = next.filter(|(_, at)| *at <= now) else {
                let wait = next.map_or(IDLE, |(_, at)| Duration::from_nanos((at - now).max(0) as u64));
                let idle = self.pn(exec, "a2:idle");
                self.pnset(exec, "a2:idle", idle + 1);
                let woke = self.interruptible_wait_on(exec, Some(Instant::now() + wait), |vm| {
                    vm.pn(exec, "a2:shutdown") != stop || vm.next_task(q).map(|n| n.1) != next.map(|n| n.1)
                });
                let idle = self.pn(exec, "a2:idle");
                self.pnset(exec, "a2:idle", idle.saturating_sub(1));
                match woke {
                    // Sin trabajo durante un rato: el hilo termina.
                    Ok(false) if next.is_none() && self.items(q).is_empty() => return Ok(()),
                    Ok(_) | Err(VmError::Interrupted) => continue,
                    Err(e) => return Err(e),
                }
            };
            let Some(task) = self.items_mut(q).map(|v| v.remove(i)) else { return Ok(()) };
            let mark = self.local_roots.len();
            self.local_roots.push(task);
            let inner = self.obj_field(task, FT, "task", OBJ);
            let future = self.class_assignable(self.object_class(task).unwrap_or(""), FT);
            let me = self.current_thread;
            let r = self.run_as_owner(&[inner, task], |vm| {
                if before { vm.call_instance(exec, "beforeExecute", BEFORE, &[exec, me, task])?; }
                // Una subclase de FutureTask puede redefinir run().
                let r = if future && vm.object_class(task).is_some_and(|c| c.starts_with("Ljava/")) { vm.future_run17(task) }
                    else { vm.call_instance(task, "run", "()V", &[task]).map(|_| false) };
                if after {
                    let ex = match &r { Err(e) => vm.error_to_throwable(e, 0)?, Ok(_) => 0 };
                    vm.pending_exception = 0;
                    vm.call_instance(exec, "afterExecute", AFTER, &[exec, task, ex])?;
                }
                r
            });
            match r {
                Ok(true) if self.pn(exec, "a2:shutdown") == 0 => {
                    // Positivo: ritmo fijo; negativo: descanso entre dos vueltas.
                    let p = self.long(task, "a2:period");
                    let at = if p > 0 { self.long(task, "a2:at") + p } else { self.nanos_now() - p };
                    self.set_long(task, "a2:at", at);
                    if let Some(v) = self.items_mut(q) { v.push(task); }
                }
                Ok(_) => {}
                Err(e) if hang::aborting() => return Err(e),
                Err(e) => {
                    let h = self.error_to_throwable(&e, 0)?;
                    self.pending_exception = 0;
                    let d = self.describe_exception(h);
                    self.log_framework(format!("Executor: tarea lanzó {d}"));
                }
            }
            // Una interrupción de esta tarea no debe afectar a la siguiente.
            self.take_interrupt();
            self.local_roots.truncate(mark);
        }
    }

    fn new_pool(&mut self, name: &str, args: &[u32], sig: &str) -> Result<Outcome, VmError> {
        let pool = self.alloc_object(if name.contains("Scheduled") { SCHED } else { POOL })?;
        self.stamp_owner(pool);
        let threads = match name {
            "newSingleThreadExecutor" | "newSingleThreadScheduledExecutor" => 1,
            "newCachedThreadPool" => 64,
            "newWorkStealingPool" if !sig.starts_with("(I") => 4,
            _ => args.first().copied().unwrap_or(1).clamp(1, 64),
        };
        self.pnset(pool, "threads", threads);
        if let Some(i) = arg_at(sig, FACTORY, 0) { self.pset(pool, "a2:factory", args.get(i).copied().unwrap_or(0)); }
        Ok(Outcome::ReturnObject(pool))
    }

    fn task_done(&mut self, f: u32) -> bool {
        if self.object_class(f).is_some_and(|c| c.starts_with("Ljava/")) { return self.state(f) >= DONE; }
        matches!(self.call_instance(f, "isDone", "()Z", &[f]), Ok(Outcome::ReturnInt(v)) if v != 0)
    }

    /// La tarea de un submit(): la que fabrique la subclase con newTaskFor()
    /// o un FutureTask.
    fn pool_task(&mut self, exec: u32, task: u32, callable: bool, result: u32) -> Result<u32, VmError> {
        if task == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let class = self.object_class(exec).unwrap_or("").to_string();
        let make = if callable { "(Ljava/util/concurrent/Callable;)Ljava/util/concurrent/RunnableFuture;" }
            else { "(Ljava/lang/Runnable;Ljava/lang/Object;)Ljava/util/concurrent/RunnableFuture;" };
        if self.find_method_declaring(&class, "newTaskFor", make).is_some_and(|(_, m)| matches!(m.kind, MethodKind::Code { .. })) {
            let mut call = vec![exec, task];
            if !callable { call.push(result); }
            if let Outcome::ReturnObject(ft) = self.call_instance(exec, "newTaskFor", make, &call)? { return Ok(ft); }
        }
        self.new_future(FT, task, callable, result)
    }

    fn pool_call(&mut self, exec: u32, args: &[u32], sig: &str, name: &str) -> Reply {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let ok = |v: Outcome| Some(Ok(v));
        match name {
            "<init>" => {
                if let Some(i) = arg_at(sig, FACTORY, 1) { self.pset(exec, "a2:factory", a(i)); }
                if let Some(i) = arg_at(sig, REJECT, 1) { self.pset(exec, "a2:rejected", a(i)); }
                // El número de hilos lo calcula el constructor común.
                None
            }
            "execute" => Some(self.pool_push(exec, a(1)).map(|_| Outcome::ReturnVoid)),
            "submit" => Some((|| {
                let ft = self.pool_task(exec, a(1), sig.contains("Callable"), a(2))?;
                self.call_instance(exec, "execute", "(Ljava/lang/Runnable;)V", &[exec, ft])?;
                Ok(Outcome::ReturnObject(ft))
            })()),
            "schedule" | "scheduleAtFixedRate" | "scheduleWithFixedDelay" => Some((|| {
                let ft = self.new_future(SFT, a(1), sig.contains("Callable"), 0)?;
                let once = name == "schedule";
                let unit = a(if once { 4 } else { 6 });
                let delay = self.unit_nanos(a(2), a(3), unit)?.max(0);
                let at = self.nanos_now().saturating_add(delay);
                self.set_long(ft, "a2:at", at);
                if !once {
                    let p = self.unit_nanos(a(4), a(5), unit)?;
                    if p <= 0 { return Err(VmError::IllegalArgument("period <= 0".into())); }
                    self.set_long(ft, "a2:period", if name == "scheduleAtFixedRate" { p } else { -p });
                }
                self.pool_push(exec, ft)?;
                Ok(Outcome::ReturnObject(ft))
            })()),
            "invokeAll" => Some((|| {
                let Outcome::ReturnObject(arr) = self.call_instance(a(1), "toArray", "()[Ljava/lang/Object;", &[a(1)])? else { return Err(VmError::NullPointer { pc: 0 }) };
                let list = self.alloc_object("Ljava/util/ArrayList;")?;
                self.call_instance(list, "<init>", "()V", &[list])?;
                for i in 0..self.array_len(arr).unwrap_or(0) {
                    let t = self.array_get_at(arr, i)? as u32;
                    let ft = self.pool_task(exec, t, true, 0)?;
                    self.call_instance(exec, "execute", "(Ljava/lang/Runnable;)V", &[exec, ft])?;
                    self.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, ft])?;
                }
                let until = if sig.contains(";J") { self.timeout_deadline(a(2), a(3), a(4)) } else { None };
                let all = self.items(list).to_vec();
                if !self.interruptible_wait(until, |vm| all.iter().all(|f| vm.task_done(*f)))? {
                    for f in all { if !self.task_done(f) { self.call_instance(f, "cancel", "(Z)Z", &[f, 1])?; } }
                }
                Ok(Outcome::ReturnObject(list))
            })()),
            "shutdown" | "shutdownNow" | "close" => {
                let now = name == "shutdownNow";
                let was = self.pn(exec, "a2:shutdown");
                self.pnset(exec, "a2:shutdown", if now { 2 } else { was.max(1) });
                let q = self.pool_list(exec, "a2:queue");
                let left: Vec<u32> = self.items(q).to_vec();
                // Las periódicas no siguen tras shutdown(); las aplazadas, sí.
                let keep: Vec<u32> = if now { vec![] } else { left.iter().copied().filter(|t| self.object_class(*t) != Some(SFT) || self.long(*t, "a2:period") == 0).collect() };
                if let Some(v) = self.items_mut(q) { *v = keep; }
                let threads = self.pf(exec, "a2:threads");
                if now { for t in self.items(threads).to_vec() { self.interrupt_thread(t); } }
                self.sched_notify(exec, true);
                if !now { return ok(Outcome::ReturnVoid); }
                ok(Outcome::ReturnObject(self.push_object(Object { class: "Ljava/util/ArrayList;".into(), fields: Default::default(), kind: ObjectKind::RustArrayList(left), marked: false })))
            }
            "isShutdown" => ok(Outcome::ReturnInt((self.pn(exec, "a2:shutdown") != 0) as i32)),
            "isTerminated" | "isTerminating" => {
                let end = self.pn(exec, "a2:workers") == 0;
                ok(Outcome::ReturnInt((self.pn(exec, "a2:shutdown") != 0 && end == (name == "isTerminated")) as i32))
            }
            "awaitTermination" => {
                let until = self.timeout_deadline(a(1), a(2), a(3));
                Some(self.interruptible_wait_on(exec, until, |vm| vm.pn(exec, "a2:shutdown") != 0 && vm.pn(exec, "a2:workers") == 0).map(|b| Outcome::ReturnInt(b as i32)))
            }
            "getPoolSize" | "getLargestPoolSize" => ok(Outcome::ReturnInt(self.pn(exec, "a2:workers") as i32)),
            "getActiveCount" => ok(Outcome::ReturnInt(self.pn(exec, "a2:workers").saturating_sub(self.pn(exec, "a2:idle")) as i32)),
            "getCorePoolSize" | "getMaximumPoolSize" => ok(Outcome::ReturnInt(self.pn(exec, "threads").max(1) as i32)),
            "getThreadFactory" => ok(Outcome::ReturnObject(self.pf(exec, "a2:factory"))),
            "setThreadFactory" => { self.pset(exec, "a2:factory", a(1)); ok(Outcome::ReturnVoid) }
            "getRejectedExecutionHandler" => ok(Outcome::ReturnObject(self.pf(exec, "a2:rejected"))),
            "setRejectedExecutionHandler" => { self.pset(exec, "a2:rejected", a(1)); ok(Outcome::ReturnVoid) }
            "getQueue" => {
                let q = self.pool_list(exec, "a2:queue");
                let v = self.items(q).to_vec();
                ok(Outcome::ReturnObject(self.push_object(Object { class: "Ljava/util/concurrent/LinkedBlockingQueue;".into(), fields: Default::default(), kind: ObjectKind::RustBlockingQueue(v), marked: false })))
            }
            "remove" => {
                let q = self.pool_list(exec, "a2:queue");
                let found = self.items(q).iter().position(|t| *t == a(1));
                if let (Some(i), Some(v)) = (found, self.items_mut(q)) { v.remove(i); }
                ok(Outcome::ReturnInt(found.is_some() as i32))
            }
            "purge" => {
                let q = self.pool_list(exec, "a2:queue");
                let keep: Vec<u32> = self.items(q).iter().copied().filter(|t| self.state(*t) != CANCELLED).collect();
                if let Some(v) = self.items_mut(q) { *v = keep; }
                ok(Outcome::ReturnVoid)
            }
            "prestartCoreThread" | "allowsCoreThreadTimeOut" => ok(Outcome::ReturnInt(0)),
            "prestartAllCoreThreads" => ok(Outcome::ReturnInt(0)),
            "setKeepAliveTime" | "allowCoreThreadTimeOut" | "setRemoveOnCancelPolicy" | "setExecuteExistingDelayedTasksAfterShutdownPolicy"
            | "setContinueExistingPeriodicTasksAfterShutdownPolicy" | "beforeExecute" | "afterExecute" | "terminated" => ok(Outcome::ReturnVoid),
            _ => None,
        }
    }

    pub(crate) fn executor17_call(&mut self, args: &[u32], sig: &str, name: &str) -> Reply {
        if self.api_profile != crate::profile::ApiProfile::Android17 || !self.threads_enabled() { return None; }
        // Fábricas estáticas: el primer argumento no es un receptor.
        if name.starts_with("new") && name != "newThread" && name != "newTaskFor" && sig.ends_with("ExecutorService;") {
            return Some(self.new_pool(name, args, sig));
        }
        if name.starts_with("unconfigurable") { return Some(Ok(Outcome::ReturnObject(*args.first()?))); }
        let recv = *args.first()?;
        let class = self.object_class(recv)?.to_string();
        if class == WORKER && name == "run" {
            let exec = self.obj_field(recv, WORKER, "executor", OBJ);
            return Some(self.pool_worker(exec));
        }
        if self.class_assignable(&class, FT) {
            return if name == "<init>" { None } else { self.future_call(recv, args, sig, name) };
        }
        // Las subclases de la app de AbstractExecutorService traen su execute().
        let pool = class == SCHED || self.class_is(&class, POOL) || self.class_is(&class, SCHED);
        if pool { self.pool_call(recv, args, sig, name) } else { None }
    }
}
