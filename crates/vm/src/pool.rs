//! Núcleos listos para repartir trabajo de dibujo. Crear hilos en cada
//! operación cuesta, en un móvil, tanto como el propio trabajo.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

struct Job {
    /// Vive en la pila de quien llama a `run`, que no vuelve hasta que `done`
    /// llega a `total`.
    work: *const (dyn Fn(usize) + Sync),
    total: usize,
    next: AtomicUsize,
    done: AtomicUsize,
    failed: AtomicBool,
}
// SAFETY: `work` es Sync y sigue vivo mientras quede un trozo por hacer.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

#[derive(Default)]
struct Pool { jobs: Mutex<VecDeque<Arc<Job>>>, wake: Condvar, finished: Condvar }

impl Job {
    /// Hace trozos hasta que no quedan por coger.
    fn help(&self, pool: &Pool) {
        BUSY.set(true);
        self.pieces(pool);
        BUSY.set(false);
    }

    fn pieces(&self, pool: &Pool) {
        loop {
            let i = self.next.fetch_add(1, Ordering::Relaxed);
            if i >= self.total { return; }
            // SAFETY: este trozo aún no está contado en `done`.
            let work = unsafe { &*self.work };
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(i))).is_err() {
                self.failed.store(true, Ordering::Relaxed);
            }
            if self.done.fetch_add(1, Ordering::Release) + 1 == self.total {
                drop(pool.jobs.lock().unwrap());
                pool.finished.notify_all();
            }
        }
    }
}

thread_local! {
    /// Este hilo ya está haciendo un trozo: lo que reparta dentro lo hace él.
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Núcleos que se usan, contando el que llama.
pub fn cores() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()).min(8))
}

fn pool() -> &'static Pool {
    static POOL: OnceLock<&'static Pool> = OnceLock::new();
    POOL.get_or_init(|| {
        let pool: &'static Pool = Box::leak(Box::default());
        for n in 1..cores() {
            let _ = std::thread::Builder::new().name(format!("dibujo-{n}")).spawn(move || {
                let mut jobs = pool.jobs.lock().unwrap();
                loop {
                    let open = jobs.iter().find(|j| j.next.load(Ordering::Relaxed) < j.total).cloned();
                    match open {
                        Some(job) => {
                            drop(jobs);
                            job.help(pool);
                            jobs = pool.jobs.lock().unwrap();
                        }
                        None => jobs = pool.wake.wait(jobs).unwrap(),
                    }
                }
            });
        }
        pool
    })
}

/// Llama a `work` con 0..total entre todos los núcleos y vuelve al acabar.
pub fn run(total: usize, work: &(dyn Fn(usize) + Sync)) {
    if total < 2 || cores() < 2 || BUSY.get() { return (0..total).for_each(work); }
    let pool = pool();
    // SAFETY: solo se alarga la vida: `run` espera a que acaben todos.
    let work: *const (dyn Fn(usize) + Sync) = unsafe { std::mem::transmute(work as *const (dyn Fn(usize) + Sync)) };
    let job = Arc::new(Job { work, total, next: AtomicUsize::new(0), done: AtomicUsize::new(0), failed: AtomicBool::new(false) });
    pool.jobs.lock().unwrap().push_back(job.clone());
    pool.wake.notify_all();
    job.help(pool);
    let mut jobs = pool.jobs.lock().unwrap();
    while job.done.load(Ordering::Acquire) < total { jobs = pool.finished.wait(jobs).unwrap(); }
    jobs.retain(|j| !Arc::ptr_eq(j, &job));
    drop(jobs);
    assert!(!job.failed.load(Ordering::Relaxed), "falló un trozo del dibujo");
}

/// Reparte las filas de una imagen: `f(primera fila, filas)`. Las pequeñas no
/// compensan y se hacen aquí mismo.
pub fn in_bands(pixels: &mut [u32], width: usize, f: impl Fn(usize, &mut [u32]) + Sync) {
    let width = width.max(1);
    if BUSY.get() { return f(0, pixels); }
    let height = pixels.len() / width;
    let parts = cores().min(pixels.len() / 16_000).min(height);
    if parts < 2 { return f(0, pixels); }
    let band = height.div_ceil(parts);
    let bands: Vec<Mutex<&mut [u32]>> = pixels.chunks_mut(band * width).map(Mutex::new).collect();
    run(bands.len(), &|n| f(n * band, &mut bands[n].lock().unwrap()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_once_from_many_threads() {
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| for h in [1usize, 7, 400, 1561] {
                    let mut px = vec![0u32; 320 * h];
                    in_bands(&mut px, 320, |y0, rows| {
                        for (n, row) in rows.chunks_mut(320).enumerate() { row.iter_mut().for_each(|p| *p += (y0 + n) as u32 + 1); }
                    });
                    assert!(px.chunks(320).enumerate().all(|(y, r)| r.iter().all(|p| *p == y as u32 + 1)));
                });
            }
        });
    }

    #[test]
    fn a_failed_piece_reaches_the_caller() {
        let bad = std::panic::catch_unwind(|| run(8, &|n| assert!(n != 5)));
        assert!(bad.is_err());
        run(8, &|_| {});
    }
}
