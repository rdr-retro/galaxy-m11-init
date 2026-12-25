//! Esperas de las bibliotecas de las apps en el hilo principal. En Android
//! los demás hilos de Java siguen corriendo mientras tanto; aquí es el
//! principal quien les da turno, así que espera a ratos y entre medias
//! reparte. Volver antes de tiempo está permitido: quien espera en una
//! condición comprueba siempre si se ha cumplido.
use super::{gil, registry};
use std::sync::atomic::Ordering;

const SLICE_NS: i64 = 1_000_000;
const TIMED_OUT: i32 = libc::ETIMEDOUT;

/// Reparte turnos a los hilos de Java, como si el código nativo hubiera
/// entrado por JNI. Falso si no hay ninguno esperándolos.
fn run_java() -> bool {
    let vm = registry::CURRENT.load(Ordering::Acquire);
    if vm.is_null() { return false; }
    let _held = gil::Guard::enter();
    // SAFETY: con el cerrojo de la VM, igual que una llamada JNI.
    let vm = unsafe { &mut *vm };
    vm.worker_count() > 0 && vm.run_workers(std::time::Duration::from_millis(2))
}

fn now(clock: i32) -> libc::timespec {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(clock, &mut t) };
    t
}

fn before(a: &libc::timespec, b: &libc::timespec) -> bool { (a.tv_sec, a.tv_nsec) < (b.tv_sec, b.tv_nsec) }

fn plus(mut t: libc::timespec, ns: i64) -> libc::timespec {
    t.tv_nsec += ns;
    if t.tv_nsec >= 1_000_000_000 { t.tv_nsec -= 1_000_000_000; t.tv_sec += 1; }
    t
}

/// Reloj de una hora límite: la del calendario pasa de mil millones de
/// segundos; la que cuenta desde el arranque, no.
fn clock_of(t: &libc::timespec) -> i32 {
    if t.tv_sec > 1_000_000_000 && t.tv_sec < 100_000_000_000 { libc::CLOCK_REALTIME } else { libc::CLOCK_MONOTONIC }
}

#[cfg(not(target_env = "musl"))]
unsafe fn wait_slice(cond: *mut libc::pthread_cond_t, mutex: *mut libc::pthread_mutex_t) -> i32 {
    unsafe extern "C" {
        fn pthread_cond_clockwait(c: *mut libc::pthread_cond_t, m: *mut libc::pthread_mutex_t, clock: libc::clockid_t, t: *const libc::timespec) -> i32;
    }
    let until = plus(now(libc::CLOCK_MONOTONIC), SLICE_NS);
    unsafe { pthread_cond_clockwait(cond, mutex, libc::CLOCK_MONOTONIC, &until) }
}

#[cfg(target_env = "musl")]
unsafe fn wait_slice(cond: *mut libc::pthread_cond_t, mutex: *mut libc::pthread_mutex_t) -> i32 {
    // musl guarda el reloj de la condición en su quinto entero.
    let clock = unsafe { *(cond as *const i32).add(4) } & 0x7fff_ffff;
    let until = plus(now(clock), SLICE_NS);
    unsafe { libc::pthread_cond_timedwait(cond, mutex, &until) }
}

unsafe fn shared_wait(cond: *mut libc::pthread_cond_t, mutex: *mut libc::pthread_mutex_t, until: Option<&libc::timespec>, turns: impl Fn() -> bool) -> i32 {
    loop {
        let r = unsafe { wait_slice(cond, mutex) };
        if r != TIMED_OUT { return r; }
        if until.is_some_and(|t| !before(&now(clock_of(t)), t)) { return TIMED_OUT; }
        // Nunca con el candado de la app puesto: un hilo de Java puede quererlo.
        unsafe { libc::pthread_mutex_unlock(mutex) };
        let ran = turns();
        unsafe { libc::pthread_mutex_lock(mutex) };
        if ran { return 0; }
    }
}

unsafe extern "C" fn cond_wait(cond: *mut libc::pthread_cond_t, mutex: *mut libc::pthread_mutex_t) -> i32 {
    if !gil::is_vm_thread() { return unsafe { libc::pthread_cond_wait(cond, mutex) }; }
    unsafe { shared_wait(cond, mutex, None, run_java) }
}

unsafe extern "C" fn cond_timedwait(cond: *mut libc::pthread_cond_t, mutex: *mut libc::pthread_mutex_t, until: *const libc::timespec) -> i32 {
    if !gil::is_vm_thread() || until.is_null() { return unsafe { libc::pthread_cond_timedwait(cond, mutex, until) }; }
    unsafe { shared_wait(cond, mutex, Some(&*until), run_java) }
}

pub(super) fn shim(name: &str) -> Option<usize> {
    Some(match name {
        "pthread_cond_wait" => cond_wait as *const () as usize,
        "pthread_cond_timedwait" => cond_timedwait as *const () as usize,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_hora_limite_se_mide_con_su_reloj() {
        let t = |s| libc::timespec { tv_sec: s, tv_nsec: 0 };
        assert_eq!(clock_of(&t(1_798_000_000)), libc::CLOCK_REALTIME);
        assert_eq!(clock_of(&t(5_000)), libc::CLOCK_MONOTONIC);
        let p = plus(libc::timespec { tv_sec: 1, tv_nsec: 999_999_999 }, 2);
        assert_eq!((p.tv_sec, p.tv_nsec), (2, 1));
        assert!(before(&t(1), &p));
    }

    #[test]
    fn una_espera_con_limite_termina() {
        let mut m = libc::PTHREAD_MUTEX_INITIALIZER;
        let mut c = libc::PTHREAD_COND_INITIALIZER;
        let until = plus(now(libc::CLOCK_MONOTONIC), 5_000_000);
        unsafe {
            libc::pthread_mutex_lock(&mut m);
            assert_eq!(shared_wait(&mut c, &mut m, Some(&until), || false), TIMED_OUT);
            assert_eq!(libc::pthread_mutex_unlock(&mut m), 0);
        }
    }
}
