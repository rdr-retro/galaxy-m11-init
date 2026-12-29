//! Coste de la cortina de cristal. En el M11: `asteroid-ctl run cortina 30 [núcleos] [ancho alto densidad]`.
//! Con 2 núcleos y 480x800 se parece a un Galaxy S3 mini.
fn main() {
    let args: Vec<f32> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let at = |i: usize, or: f32| args.get(i).copied().unwrap_or(or);
    #[cfg(target_os = "linux")]
    if at(0, 0.0) > 0.0 {
        // SAFETY: la máscara es una estructura propia y válida.
        unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            for n in 0..at(0, 8.0) as usize { libc::CPU_SET(n, &mut set); }
            libc::sched_setaffinity(0, std::mem::size_of_val(&set), &set);
        }
    }
    for _ in 0..3 { println!("{}", asteroid_vm::shade_glass::bench(at(1, 720.0) as usize, at(2, 1560.0) as usize, at(3, 2.0), 90)); }
}
