//! Coste del bloqueo y de la llamada, arrastrando sus tiradores. En el M11:
//! `asteroid-ctl run bloqueo 60 [núcleos] [ancho alto densidad] [carpeta]`; con carpeta,
//! deja una captura de cada pantalla. 2 núcleos y 480x800 se parecen a un S3 mini.
use asteroid_vm::phone::{self, Call, CallState};
use asteroid_vm::Vm;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let at = |i: usize, or: f32| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    #[cfg(target_os = "linux")]
    if at(0, 0.0) > 0.0 {
        // SAFETY: la máscara es una estructura propia y válida.
        unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            for n in 0..at(0, 8.0) as usize { libc::CPU_SET(n, &mut set); }
            libc::sched_setaffinity(0, std::mem::size_of_val(&set), &set);
        }
    }
    // Con `perfil` de último argumento, lo que tarda cada fase va a la salida de errores.
    if args.last().is_some_and(|a| a == "perfil") { std::env::set_var("A2_PROFILE", "1"); }
    let size = (at(1, 720.0) as usize, at(2, 1560.0) as usize, at(3, 2.0));
    let apk = asteroid_apk::Apk::open(include_bytes!("../assets/bloqueo.apk")).expect("apk de bloqueo");
    let mut vm = Vm::new(apk.dex);
    vm.set_display(size.0 as i32, size.1 as i32, size.2);
    vm.set_status_bar(true);
    vm.set_nav_bar(true);
    vm.set_package_name("prueba.inicio");
    asteroid_apk::install::register_lock_screen(&mut vm);
    let act = vm.alloc_object("Landroid/app/Activity;").unwrap();
    vm.call_instance(act, "<init>", "()V", &[act]).unwrap();
    vm.push_root_activity(act, "prueba.inicio", "Landroid/app/Activity;");
    let view = vm.alloc_object("Landroid/widget/FrameLayout;").unwrap();
    vm.call_instance(view, "<init>", "(Landroid/content/Context;)V", &[view, act]).unwrap();
    vm.call_instance(act, "setContentView", "(Landroid/view/View;)V", &[act, view]).unwrap();
    vm.render_gui(size.0, size.1).expect("inicio");
    let _orders = phone::offer();
    vm.lock_screen();
    measure(&mut vm, "bloqueo", size, args.get(4).filter(|a| *a != "perfil"));
    phone::set_call(Some(Call { id: 1, state: CallState::Ringing, number: Some("600000000".into()) }));
    vm.call_tick();
    measure(&mut vm, "llamada", size, args.get(4).filter(|a| *a != "perfil"));
}

fn measure(vm: &mut Vm, name: &str, (w, h, density): (usize, usize, f32), shots: Option<&String>) {
    let save = |vm: &mut Vm, n: &str| if let (Some(dir), Some(fb)) = (shots, vm.render_gui(w, h)) {
        let _ = std::fs::write(format!("{dir}/{name}-{n}.png"), fb.to_png());
    };
    let start = Instant::now();
    while start.elapsed().as_millis() < 700 { vm.render_gui(w, h); }
    save(vm, "quieta");
    if shots.is_some() {
        let start = Instant::now();
        while start.elapsed().as_millis() < 3500 { let _ = vm.render_gui_if_needed(w, h); }
        save(vm, "despues");
    }
    let y = h as i32 - (120.0 * density) as i32;
    let (from, to) = ((30.0 * density) as i32, (150.0 * density) as i32);
    let mut times = Vec::new();
    for round in 0..4 {
        vm.keyguard_touch(0, from, y);
        for i in 0..20 {
            vm.keyguard_touch(1, from + (to - from) * i / 20, y);
            let t = Instant::now();
            vm.redraw();
            let _ = vm.render_gui_if_needed(w, h);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            if round == 3 && i == 15 { save(vm, "arrastre"); }
        }
        vm.keyguard_touch(2, from, y);
        for _ in 0..6 { vm.redraw(); let _ = vm.render_gui_if_needed(w, h); }
    }
    times.sort_by(f64::total_cmp);
    println!("{name}: medio {:.1} ms, mediana {:.1}, p95 {:.1}, peor {:.1}",
        times.iter().sum::<f64>() / times.len() as f64, times[times.len() / 2], times[times.len() * 95 / 100], times[times.len() - 1]);
}
