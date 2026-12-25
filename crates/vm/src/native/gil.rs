//! The VM lock. ASTEROID's VM is single-threaded; app native code is
//! not. Like ART's mutator lock, the VM thread holds it while running
//! Java and releases it while running native code and while idle; every
//! JNI entry point takes it, so native threads (pthreads of the app)
//! can call into Java safely.

use std::cell::{Cell, RefCell};
use std::sync::{Condvar, Mutex};

struct State {
    owned: bool,
    waiters: usize,
}

static STATE: Mutex<State> = Mutex::new(State { owned: false, waiters: 0 });
static FREED: Condvar = Condvar::new();

thread_local! {
    static DEPTH: Cell<usize> = const { Cell::new(0) };
    static VM_THREAD: Cell<bool> = const { Cell::new(false) };
    /// Dentro de una llamada JNI de un hilo que no tenía el cerrojo.
    static IN_JNI: Cell<bool> = const { Cell::new(false) };
}

fn lock_raw() {
    // Whatever path takes the lock, the thread's end must free it.
    let _ = AT_EXIT.try_with(|_| ());
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    s.waiters += 1;
    while s.owned {
        s = FREED.wait(s).unwrap_or_else(|e| e.into_inner());
    }
    s.waiters -= 1;
    s.owned = true;
}

fn unlock_raw() {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    s.owned = false;
    drop(s);
    FREED.notify_all();
}

/// Held for the duration of one JNI call (re-entrant per thread).
pub struct Guard;

impl Guard {
    pub fn enter() -> Guard {
        let d = DEPTH.with(|d| d.get());
        if d == 0 {
            lock_raw();
            IN_JNI.with(|j| j.set(true));
            take_identity();
        }
        DEPTH.with(|c| c.set(d + 1));
        Guard
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let d = DEPTH.with(|d| d.get()) - 1;
        DEPTH.with(|c| c.set(d));
        if d == 0 {
            IN_JNI.with(|j| j.set(false));
            leave_identity();
            unlock_raw();
        }
    }
}

thread_local! {
    /// Casilla con el estado del hilo que esta llamada JNI interrumpió.
    static DISPLACED: Cell<u32> = const { Cell::new(0) };
}

/// App y versión de Android con las que corre un hilo.
pub type Identity = (Option<String>, crate::profile::ApiProfile);

/// La del último código nativo lanzado desde Java: los hilos que cree
/// trabajan para esa app.
static LAST: Mutex<Option<Identity>> = Mutex::new(None);

thread_local! {
    /// La de este hilo mientras está en código nativo.
    static MINE: RefCell<Option<Identity>> = const { RefCell::new(None) };
    /// La que había en la VM al entrar por JNI, si era otra, y la actividad
    /// que estaba delante.
    static FOUND: RefCell<Option<(Identity, u32)>> = const { RefCell::new(None) };
}

/// Va a ejecutar código nativo de `id`. Devuelve la anterior del hilo.
pub fn set_identity(id: Option<Identity>) -> Option<Identity> {
    if id.is_some() { *LAST.lock().unwrap_or_else(|e| e.into_inner()) = id.clone(); }
    MINE.with(|m| m.replace(id))
}

/// La app para la que trabaja este hilo.
pub fn identity() -> Option<Identity> {
    MINE.with(|m| m.borrow().clone()).or_else(|| LAST.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

/// App de un hilo nativo que va a empezar en `start`: la de quien lo crea; si
/// ese hilo no la sabe, la dueña de la biblioteca. Nunca la última que pasó
/// por aquí: a la tienda se le negaban sus clases y su biblioteca de red
/// abortaba el sistema entero.
pub fn owner_for(start: usize) -> Option<Identity> {
    MINE.with(|m| m.borrow().clone()).or_else(|| super::registry::owner_at(start)).or_else(identity)
}

/// Hilo nativo recién creado: trabaja para la misma app que quien lo creó,
/// aunque después otra lance código nativo.
pub fn inherit(id: Option<Identity>) { MINE.with(|m| m.replace(id)); }

/// Con el cerrojo recién tomado: los demás hilos pudieron dejar la VM con
/// la identidad de otra app.
fn take_identity() {
    let vm = super::registry::CURRENT.load(std::sync::atomic::Ordering::Acquire);
    if vm.is_null() { return; }
    // SAFETY: el cerrojo de la VM es de este hilo.
    let vm = unsafe { &mut *vm };
    // Un hilo que no es de la VM no puede correr sobre el estado de otro.
    if !is_vm_thread() { vm.set_aside(); }
    MINE.with(|m| {
        let mut m = m.borrow_mut();
        if m.is_none() { *m = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone(); }
        let Some((package, profile)) = &*m else { return };
        if vm.package_name == *package && vm.api_profile == *profile { return; }
        let found = (vm.package_name.clone(), vm.api_profile);
        FOUND.with(|f| f.replace(Some((found, vm.top_activity()))));
        vm.adopt(package.clone(), *profile);
    });
}

/// A punto de soltar el cerrojo: la VM queda como estaba.
fn leave_identity() {
    let found = FOUND.with(|f| f.take());
    let vm = super::registry::CURRENT.load(std::sync::atomic::Ordering::Acquire);
    if vm.is_null() { return; }
    // SAFETY: el cerrojo sigue siendo de este hilo.
    let vm = unsafe { &mut *vm };
    if !is_vm_thread() && vm.give_back() { return; }
    // Si abrió otra pantalla, manda ella.
    if let Some(((package, profile), top)) = found { if vm.top_activity() == top { vm.adopt(package, profile); } }
}

pub fn set_displaced(key: u32) -> u32 {
    DISPLACED.with(|k| k.replace(key))
}

/// Hilo que entró en la VM por JNI, no uno de los suyos.
pub fn is_guest() -> bool {
    !is_vm_thread() && IN_JNI.with(|d| d.get())
}

/// Vuelve de código nativo a la llamada JNI en que estaba.
pub fn back_in_jni() { IN_JNI.with(|j| j.set(true)); }

/// `baton_acquire` marca el hilo como de la VM; un invitado no lo es.
pub fn set_guest() {
    if !DETACHED.with(|d| d.get()) {
        VM_THREAD.with(|v| v.set(false));
    }
}

/// The calling thread runs the VM (and holds the lock when not in
/// native code).
pub fn is_vm_thread() -> bool {
    VM_THREAD.with(|v| v.get()) && !DETACHED.with(|d| d.get())
}

thread_local! {
    /// A Java worker running native code without the baton.
    static DETACHED: Cell<bool> = const { Cell::new(false) };
}

pub fn set_detached(on: bool) {
    DETACHED.with(|d| d.set(on));
}

/// VM thread: release the lock completely; returns the depth to restore.
pub fn release_all() -> usize {
    VM_THREAD.with(|v| v.set(true));
    let d = DEPTH.with(|d| d.get());
    if d > 0 {
        DEPTH.with(|c| c.set(0));
        unlock_raw();
    }
    d.max(1)
}

/// VM thread: take the lock back after native code / idle time.
pub fn reacquire(depth: usize) {
    if DEPTH.with(|d| d.get()) == 0 {
        lock_raw();
    }
    DEPTH.with(|c| c.set(depth));
}

/// VM thread safepoint: let native threads waiting for the VM run.
pub fn safepoint() {
    if !is_vm_thread() {
        return;
    }
    let waiting = STATE.lock().map(|s| s.waiters > 0).unwrap_or(false);
    if waiting {
        let d = release_all();
        std::thread::yield_now();
        reacquire(d);
    }
}

/// VM thread: sleep without blocking native threads that need the VM.
pub fn idle_sleep(d: std::time::Duration) {
    unlocked(|| std::thread::sleep(d));
}

/// VM thread: run host code that waits (input, network...) without
/// holding the VM lock.
pub fn unlocked<R>(f: impl FnOnce() -> R) -> R {
    if !is_vm_thread() {
        return f();
    }
    let depth = release_all();
    let r = f();
    reacquire(depth);
    r
}

/// A thread that ends (or panics) while holding the lock frees it.
struct ReleaseAtExit;
impl Drop for ReleaseAtExit {
    fn drop(&mut self) {
        if DEPTH.try_with(|d| d.replace(0)).unwrap_or(0) > 0 {
            unlock_raw();
        }
    }
}
thread_local! {
    static AT_EXIT: ReleaseAtExit = const { ReleaseAtExit };
}

thread_local! {
    static SAVED: Cell<usize> = const { Cell::new(0) };
}

/// The scheduler's baton leaves this OS thread (another Java thread will
/// run the VM): release the lock with it.
pub fn baton_release() {
    let d = DEPTH.with(|d| d.get());
    SAVED.with(|s| s.set(d));
    if d > 0 {
        DEPTH.with(|c| c.set(0));
        unlock_raw();
    }
}

/// This OS thread receives the baton and runs Java: hold the lock.
pub fn baton_acquire() {
    VM_THREAD.with(|v| v.set(true));
    if DEPTH.with(|d| d.get()) == 0 {
        lock_raw();
        let d = SAVED.with(|s| s.replace(0)).max(1);
        DEPTH.with(|c| c.set(d));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::ApiProfile;

    #[test]
    fn native_threads_keep_the_app_that_made_them() {
        let id = |p: &str| Some((Some(p.to_string()), ApiProfile::Android17));
        let before = set_identity(id("com.a"));
        let owner = identity();
        std::thread::spawn(move || {
            inherit(owner);
            std::thread::spawn(move || { set_identity(id("com.b")); }).join().unwrap();
            assert_eq!(identity(), id("com.a"));
        }).join().unwrap();
        inherit(before);
    }
}
