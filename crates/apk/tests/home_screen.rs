//! El launcher de Android 17 (asteroid-apps/inicio) como raíz del sistema.
use asteroid_apk::{layout::ApkResources, Apk};
use asteroid_vm::{InstalledPackage, Vm, HOME_PACKAGE};
use std::time::{Duration, Instant};

const W: usize = 720;
const H: usize = 1560;
const LIGHT: u32 = 0xfff2_f7fc;
const DARK: u32 = 0xff11_181d;

fn run_for(vm: &mut Vm, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end { let _ = vm.render_gui_if_needed(W, H); }
}

fn swipe(vm: &mut Vm, from: (i32, i32), to: (i32, i32)) {
    assert!(vm.home_touch(0, from.0, from.1));
    for i in 1..=10 {
        vm.home_touch(1, from.0 + (to.0 - from.0) * i / 10, from.1 + (to.1 - from.1) * i / 10);
        run_for(vm, 12);
    }
    vm.home_touch(2, to.0, to.1);
}

/// Fondo del cajón, donde no hay iconos ni teclado.
fn sheet(vm: &mut Vm) -> u32 { vm.render_gui(W, H).unwrap().pixels[900 * W + 6] }

#[test]
fn drawer_theme_keyboard_and_home_key() {
    let apk = Apk::open(include_bytes!("../assets/inicio.apk")).expect("apk del launcher");
    assert_eq!(apk.manifest.package, HOME_PACKAGE);
    assert!(apk.manifest.launcher_activity().is_none() && apk.manifest.home_activity().is_some());
    let resources = ApkResources::from_apk(&apk);
    let mut vm = Vm::new(apk.dex);
    vm.set_display(W as i32, H as i32, 2.0);
    vm.switch_api_profile(asteroid_vm::ApiProfile::Android17);
    vm.set_status_bar(true);
    vm.set_nav_bar(true);
    vm.set_lock_dark(false);
    vm.set_package_name(HOME_PACKAGE);
    vm.set_resource_provider(Box::new(resources));
    vm.register_package_runtime_services(HOME_PACKAGE, Vec::new(), "Landroid/app/Application;", Vec::new(), Vec::new(), None);
    // El propio launcher, una app de Android 2.0 y otra de Android 17.
    for (package, sdk) in [(HOME_PACKAGE, 37), ("prueba.vieja", 5), ("prueba.nueva", 37)] {
        vm.install_package(InstalledPackage {
            package: package.into(), label: package.into(), icon: None,
            launcher_activity: Some(format!("{package}.Main")), home_activity: None,
            widget_providers: Vec::new(), min_sdk: Some(sdk), target_sdk: Some(sdk),
        });
    }
    let class = "Les/raul/asteroid/inicio/HomeActivity;";
    let act = vm.alloc_object(class).unwrap();
    vm.call_instance(act, "<init>", "()V", &[act]).unwrap();
    vm.push_root_activity(act, HOME_PACKAGE, class);
    for step in ["onCreate", "onStart", "onResume"] {
        if let Err(e) = vm.perform_activity_lifecycle(act, step, 0) {
            panic!("{step}: {}", vm.describe_error(&e));
        }
    }
    run_for(&mut vm, 500);
    assert_ne!(sheet(&mut vm), LIGHT);

    // La cortina a medio bajar: por debajo, el inicio intacto; al subirla del
    // todo, todo como estaba.
    let before = vm.render_gui(W, H).unwrap();
    vm.shade_touch(0, 360, 4);
    for y in [100, 300, 500, 700, 780] {
        vm.shade_touch(1, 360, y);
        let half = vm.render_gui(W, H).unwrap();
        let cut = ((vm.shade_fraction() * H as f32).round() as usize + 1) * W;
        assert!(half.pixels[cut..] == before.pixels[cut..], "la cortina toca lo de debajo en {y}");
        assert!(half.pixels[..cut - 2 * W] != before.pixels[..cut - 2 * W], "no se ve la cortina en {y}");
    }
    vm.set_shade_open(true);
    assert!(vm.render_gui(W, H).unwrap().pixels != before.pixels);
    vm.set_shade_open(false);
    assert!(vm.render_gui(W, H).unwrap().pixels == before.pixels, "el inicio no vuelve igual");

    // Subir el dedo abre el cajón; la animación sigue sola al soltar.
    swipe(&mut vm, (360, 1100), (360, 600));
    run_for(&mut vm, 700);
    assert_eq!(sheet(&mut vm), LIGHT);

    // El tema cambia con el launcher delante.
    vm.set_lock_dark(true);
    run_for(&mut vm, 100);
    assert_eq!(sheet(&mut vm), DARK);

    // Atrás lo cierra. El cajón se abre con un gesto y el buscador está en el cajón.
    vm.press_back().unwrap();
    run_for(&mut vm, 600);
    assert_ne!(sheet(&mut vm), DARK);
    swipe(&mut vm, (360, 1100), (360, 600));
    run_for(&mut vm, 700);
    assert_eq!(sheet(&mut vm), DARK);
    vm.click_at(360, 140).unwrap();
    run_for(&mut vm, 300);
    assert!(vm.keyboard_open());

    // Inicio también lo cierra, aunque ya se esté en el inicio.
    vm.press_home().unwrap();
    run_for(&mut vm, 600);
    assert!(!vm.keyboard_open());
    assert_ne!(sheet(&mut vm), DARK);
    vm.set_lock_dark(false);

    // Tocar una app que aún se está cargando no da error: se abrirá sola.
    swipe(&mut vm, (360, 1100), (360, 600));
    run_for(&mut vm, 700);
    vm.click_at(100, 320).unwrap();
    assert!(vm.framework_log_tail(50).iter().any(|l| l.contains("prueba.nueva se abrirá")), "{:?}", vm.framework_log_tail(20));
}

#[test]
fn dock_glass_survives_gpu_recording_mode() {
    // M11 v97 (Raúl, 2026-12-28): el dock desaparecía porque en
    // grabación GPU el cristal se saltaba y el launcher no pinta
    // la caja. Con cristal visible, fotograma CPU con píxeles.
    let apk = Apk::open(include_bytes!("../assets/inicio.apk")).expect("apk del launcher");
    let resources = ApkResources::from_apk(&apk);
    let mut vm = Vm::new(apk.dex);
    vm.set_display(W as i32, H as i32, 2.0);
    vm.switch_api_profile(asteroid_vm::ApiProfile::Android17);
    vm.set_status_bar(true);
    vm.set_nav_bar(true);
    vm.set_lock_dark(false);
    vm.set_package_name(HOME_PACKAGE);
    vm.set_resource_provider(Box::new(resources));
    vm.register_package_runtime_services(HOME_PACKAGE, Vec::new(), "Landroid/app/Application;", Vec::new(), Vec::new(), None);
    for (package, sdk) in [(HOME_PACKAGE, 37), ("prueba.vieja", 5), ("prueba.nueva", 37)] {
        vm.install_package(InstalledPackage {
            package: package.into(), label: package.into(), icon: None,
            launcher_activity: Some(format!("{package}.Main")), home_activity: None,
            widget_providers: Vec::new(), min_sdk: Some(sdk), target_sdk: Some(sdk),
        });
    }
    let class = "Les/raul/asteroid/inicio/HomeActivity;";
    let act = vm.alloc_object(class).unwrap();
    vm.call_instance(act, "<init>", "()V", &[act]).unwrap();
    vm.push_root_activity(act, HOME_PACKAGE, class);
    for step in ["onCreate", "onStart", "onResume"] {
        if let Err(e) = vm.perform_activity_lifecycle(act, step, 0) {
            panic!("{step}: {}", vm.describe_error(&e));
        }
    }
    run_for(&mut vm, 500);
    asteroid_vm::record::set_recording(true);
    let shot = vm.render_gui(W, H).unwrap();
    asteroid_vm::record::set_recording(false);
    assert!(shot.scene().is_none(), "con cristal no hay escena de órdenes");
    assert_eq!(shot.pixels.len(), W * H);
    assert!(vm.framework_log_tail(400).iter().any(|l| l.contains("Liquid Glass:")),
        "{:#?}", vm.framework_log_tail(12));
    // Cortina bajando en grabación: también CPU, no panel opaco.
    asteroid_vm::record::set_recording(true);
    vm.set_shade_open(true);
    let shade = vm.render_gui(W, H).unwrap();
    asteroid_vm::record::set_recording(false);
    assert!(shade.scene().is_none() && shade.pixels.len() == W * H);
}
