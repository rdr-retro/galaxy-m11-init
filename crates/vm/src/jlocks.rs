//! java.util.concurrent.locks y Semaphore sobre el planificador:
//! ReentrantLock, ReentrantReadWriteLock, Condition y Semaphore con
//! dueño por hilo, esperas con plazo y avisos en orden de llegada.

use super::*;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const LOCK: &str = "Ljava/util/concurrent/locks/ReentrantLock;";
const RW: &str = "Ljava/util/concurrent/locks/ReentrantReadWriteLock;";
const READ: &str = "Ljava/util/concurrent/locks/ReentrantReadWriteLock$ReadLock;";
const WRITE: &str = "Ljava/util/concurrent/locks/ReentrantReadWriteLock$WriteLock;";
const COND: &str = "Ljava/util/concurrent/locks/Condition;";
const SEM: &str = "Ljava/util/concurrent/Semaphore;";
const OBJ: &str = "Ljava/lang/Object;";

#[derive(Debug, Default)]
pub(crate) struct JLock {
    owner: u32,
    holds: u32,
    readers: HashMap<u32, u32>,
    /// Permisos libres (solo Semaphore).
    permits: i32,
    /// Turnos de los que esperan en una Condition.
    waiting: VecDeque<u64>,
    next_ticket: u64,
}

impl JLock {
    fn try_write(&mut self, tid: u32, n: u32) -> bool {
        let free = self.holds == 0 && self.readers.is_empty();
        if free || (self.holds > 0 && self.owner == tid) {
            self.owner = tid;
            self.holds += n;
            return true;
        }
        false
    }

    fn try_read(&mut self, tid: u32) -> bool {
        if self.holds > 0 && self.owner != tid {
            return false;
        }
        *self.readers.entry(tid).or_default() += 1;
        true
    }
}

impl Vm {
    fn jlock(&mut self, h: u32) -> &mut JLock {
        self.jlocks.entry(h).or_default()
    }

    /// Plazo de `(…JTimeUnit)`: el largo empieza en `i`.
    fn jlock_deadline(&mut self, args: &[u32], i: usize) -> Result<Option<Instant>, VmError> {
        let unit = args.get(i + 2).copied().unwrap_or(0);
        if unit == 0 {
            return Err(VmError::NullPointer { pc: 0 });
        }
        let nanos = match self.call_instance(unit, "toNanos", "(J)J", &[unit, args[i], args[i + 1]])? {
            Outcome::ReturnWide(n) => n.max(0) as u64,
            _ => 0,
        };
        Ok(Some(Instant::now() + Duration::from_nanos(nanos)))
    }

    /// Espera a `take`. En el hilo principal, sin plazo y sin nadie que
    /// pueda soltarlo, sigue adelante en vez de congelar la app.
    fn jlock_acquire(&mut self, h: u32, until: Option<Instant>, mut take: impl FnMut(&mut JLock) -> bool) -> bool {
        if take(self.jlock(h)) {
            return true;
        }
        let forever = until.is_none();
        let until = if forever && !self.on_worker() { Some(Instant::now() + Duration::from_secs(5)) } else { until };
        let got = self.blocking_wait_on(h, until, |vm| take(vm.jlock(h)));
        if !got && forever {
            self.log_framework(format!("candado {h}: su dueño no lo suelta; el hilo continúa"));
        }
        got
    }

    fn jlock_view(&mut self, rw: u32, class: &str, name: &str) -> Result<Outcome, VmError> {
        let old = self.obj_field(rw, RW, name, OBJ);
        if old != 0 {
            return Ok(Outcome::ReturnObject(old));
        }
        let v = self.alloc_object(class)?;
        self.set_obj_field(v, class, "a2:rw", OBJ, rw);
        self.set_obj_field(rw, RW, name, OBJ, v);
        Ok(Outcome::ReturnObject(v))
    }

    pub(crate) fn jlock_call(&mut self, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let class = self.object_class(recv)?.to_string();
        let kind = [LOCK, RW, READ, WRITE, COND, SEM].into_iter().find(|k| self.class_is(&class, k))?;
        if matches!(name, "toString" | "hashCode" | "equals" | "getClass") {
            return None;
        }
        Some(self.jlock_dispatch(kind, recv, args, sig, name))
    }

    fn jlock_dispatch(&mut self, kind: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let tid = self.monitor_tid;
        let int = |v: i32| Ok(Outcome::ReturnInt(v));
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if name == "<init>" {
            if kind == SEM {
                self.jlock(recv).permits = a(1) as i32;
            }
            return Ok(Outcome::ReturnVoid);
        }
        match kind {
            RW => match name {
                "readLock" => self.jlock_view(recv, READ, "a2:read"),
                "writeLock" => self.jlock_view(recv, WRITE, "a2:write"),
                "getReadHoldCount" => { let n = self.jlock(recv).readers.get(&tid).copied().unwrap_or(0); int(n as i32) }
                "getReadLockCount" => { let n: u32 = self.jlock(recv).readers.values().sum(); int(n as i32) }
                "getWriteHoldCount" => { let l = self.jlock(recv); int(if l.owner == tid { l.holds as i32 } else { 0 }) }
                "isWriteLocked" => int((self.jlock(recv).holds > 0) as i32),
                "isWriteLockedByCurrentThread" => { let l = self.jlock(recv); int((l.holds > 0 && l.owner == tid) as i32) }
                "isFair" | "hasQueuedThreads" => int(0),
                _ => Err(VmError::NoSuchMethod(format!("ReentrantReadWriteLock.{name}{sig}"))),
            },
            COND => {
                let lock = self.obj_field(recv, COND, "a2:lock", OBJ);
                {
                    let l = self.jlock(lock);
                    if l.holds == 0 || l.owner != tid {
                        return Err(VmError::IllegalMonitorState);
                    }
                }
                match name {
                    "signal" => { self.jlock(recv).waiting.pop_front(); self.wake_polls(recv); Ok(Outcome::ReturnVoid) }
                    "signalAll" => { self.jlock(recv).waiting.clear(); self.wake_polls(recv); Ok(Outcome::ReturnVoid) }
                    _ => {
                        let quiet = name == "awaitUninterruptibly";
                        if !quiet { self.check_interrupt()?; }
                        let until = match sig {
                            "(JLjava/util/concurrent/TimeUnit;)Z" => self.jlock_deadline(args, 1)?,
                            "(J)J" => Some(Instant::now() + Duration::from_nanos(wide_arg(args, 1).max(0) as u64)),
                            _ => None,
                        };
                        let c = self.jlock(recv);
                        let ticket = c.next_ticket;
                        c.next_ticket += 1;
                        c.waiting.push_back(ticket);
                        let l = self.jlock(lock);
                        let holds = std::mem::take(&mut l.holds);
                        self.wake_polls(lock);
                        let capped = if until.is_none() && !self.on_worker() { Some(Instant::now() + Duration::from_secs(5)) } else { until };
                        let signalled = self.blocking_wait_on(recv, capped, |vm| {
                            !vm.jlock(recv).waiting.contains(&ticket) || (!quiet && vm.interrupt_pending())
                        });
                        self.jlock(recv).waiting.retain(|t| *t != ticket);
                        self.jlock_acquire(lock, None, |l| l.try_write(tid, holds));
                        if !quiet { self.check_interrupt()?; }
                        Ok(match sig {
                            "(JLjava/util/concurrent/TimeUnit;)Z" => Outcome::ReturnInt(signalled as i32),
                            "(J)J" => {
                                let now = Instant::now();
                                let t = until.unwrap_or(now);
                                Outcome::ReturnWide(if signalled && t > now { (t - now).as_nanos() as i64 } else { 0 })
                            }
                            _ => Outcome::ReturnVoid,
                        })
                    }
                }
            }
            SEM => {
                let counted = sig.starts_with("(I");
                let n = if counted { a(1) as i32 } else { 1 };
                let take = move |l: &mut JLock| { let ok = l.permits >= n; if ok { l.permits -= n; } ok };
                match name {
                    "acquire" | "acquireUninterruptibly" => { self.jlock_acquire(recv, None, take); Ok(Outcome::ReturnVoid) }
                    "tryAcquire" if sig.contains("TimeUnit") => {
                        let until = self.jlock_deadline(args, if counted { 2 } else { 1 })?;
                        int(self.jlock_acquire(recv, until, take) as i32)
                    }
                    "tryAcquire" => int(take(self.jlock(recv)) as i32),
                    "release" => { self.jlock(recv).permits += n; self.wake_polls(recv); Ok(Outcome::ReturnVoid) }
                    "availablePermits" => int(self.jlock(recv).permits),
                    "drainPermits" => int(std::mem::take(&mut self.jlock(recv).permits)),
                    _ => int(0),
                }
            }
            _ => {
                let shared = kind == READ;
                let h = if kind == LOCK { recv } else { self.obj_field(recv, kind, "a2:rw", OBJ) };
                let take = move |l: &mut JLock| if shared { l.try_read(tid) } else { l.try_write(tid, 1) };
                match name {
                    "lock" | "lockInterruptibly" => { self.jlock_acquire(h, None, take); Ok(Outcome::ReturnVoid) }
                    "tryLock" if sig != "()Z" => {
                        let until = self.jlock_deadline(args, 1)?;
                        int(self.jlock_acquire(h, until, take) as i32)
                    }
                    "tryLock" => { let mut take = take; int(take(self.jlock(h)) as i32) }
                    "unlock" => {
                        let l = self.jlock(h);
                        if shared {
                            match l.readers.get_mut(&tid) {
                                Some(n) if *n > 1 => *n -= 1,
                                Some(_) => { l.readers.remove(&tid); }
                                None => return Err(VmError::IllegalMonitorState),
                            }
                        } else {
                            if l.holds == 0 || l.owner != tid {
                                return Err(VmError::IllegalMonitorState);
                            }
                            l.holds -= 1;
                        }
                        self.wake_polls(h);
                        Ok(Outcome::ReturnVoid)
                    }
                    "newCondition" if shared => Err(VmError::Throw("Ljava/lang/UnsupportedOperationException;".into(), String::new())),
                    "newCondition" => {
                        let c = self.alloc_object(COND)?;
                        self.set_obj_field(c, COND, "a2:lock", OBJ, h);
                        Ok(Outcome::ReturnObject(c))
                    }
                    "isLocked" => int((self.jlock(h).holds > 0) as i32),
                    "isHeldByCurrentThread" => { let l = self.jlock(h); int((l.holds > 0 && l.owner == tid) as i32) }
                    "getHoldCount" => { let l = self.jlock(h); int(if l.owner == tid { l.holds as i32 } else { 0 }) }
                    "isFair" | "hasQueuedThreads" | "getQueueLength" => int(0),
                    _ => Err(VmError::NoSuchMethod(format!("{kind}.{name}{sig}"))),
                }
            }
        }
    }
}
