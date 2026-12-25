//! La pantalla de actualizaciones (asteroid-apps/actualizaciones) con un
//! descargador de mentira: enseña cada paso y las órdenes llegan.
use asteroid_apk::{layout::ApkResources, Apk};
use asteroid_vm::update::{self, Command, Phase};
use asteroid_vm::{InstalledPackage, Vm};
use std::time::{Duration, Instant};

const W: usize = 720;
const H: usize = 1560;
const PACKAGE: &str = "es.raul.asteroid.actualizaciones";
const BUTTON: (i32, i32) = (360, 1340);

/// `OTA_PNG=carpeta` guarda lo que se ve.
fn look(vm: &mut Vm, name: &str) -> Vec<u32> {
    let end = Instant::now() + Duration::from_millis(700);
    while Instant::now() < end {
        vm.poll_system_services();
        let _ = vm.render_gui_if_needed(W, H);
        std::thread::sleep(Duration::from_millis(5));
    }
    let f = vm.render_gui(W, H).unwrap();
    if let Ok(dir) = std::env::var("OTA_PNG") { std::fs::write(format!("{dir}/{name}.png"), f.to_png()).unwrap(); }
    f.pixels.clone()
}

#[test]
fn shows_each_step_and_sends_the_orders() {
    let orders = update::offer(65, 0);
    let apk = Apk::open(include_bytes!("../assets/actualizaciones.apk")).expect("apk");
    let resources = ApkResources::from_apk(&apk);
    let mut vm = Vm::new(apk.dex);
    vm.set_display(W as i32, H as i32, 2.0);
    vm.switch_api_profile(asteroid_vm::ApiProfile::Android17);
    vm.set_status_bar(true);
    vm.set_nav_bar(true);
    vm.set_package_name(PACKAGE);
    vm.set_resource_provider(Box::new(resources));
    vm.register_package_runtime_services(PACKAGE, Vec::new(), "Landroid/app/Application;", Vec::new(), Vec::new(), None);
    vm.install_package(InstalledPackage {
        package: PACKAGE.into(), label: "Actualizaciones".into(), icon: None,
        launcher_activity: None, home_activity: None,
        widget_providers: Vec::new(), min_sdk: Some(34), target_sdk: Some(37),
    });
    let class = "Les/raul/asteroid/actualizaciones/UpdatesActivity;";
    let act = vm.alloc_object(class).unwrap();
    vm.call_instance(act, "<init>", "()V", &[act]).unwrap();
    vm.push_root_activity(act, PACKAGE, class);
    for step in ["onCreate", "onStart", "onResume"] {
        if let Err(e) = vm.perform_activity_lifecycle(act, step, 0) { panic!("{step}: {}", vm.describe_error(&e)); }
    }
    let press = |vm: &mut Vm| { vm.click_at(BUTTON.0, BUTTON.1).unwrap(); orders.try_iter().collect::<Vec<_>>() };
    let mut seen = vec![look(&mut vm, "1-inicio")];
    assert_eq!(press(&mut vm), [Command::Check]);
    update::set(Phase::Checking);
    seen.push(look(&mut vm, "2-buscando"));
    assert_eq!(press(&mut vm), [], "sin botón mientras busca");
    update::set(Phase::UpToDate);
    seen.push(look(&mut vm, "3-al-dia"));
    update::set(Phase::Found { version: 66, notes: "• Arranque más rápido\n• Arreglos en Ajustes".into(), bytes: 13_000_000 });
    seen.push(look(&mut vm, "4-nueva"));
    assert_eq!(press(&mut vm), [Command::Download]);
    update::set(Phase::Downloading { version: 66, done: 5_000_000, total: 13_000_000 });
    seen.push(look(&mut vm, "5-bajando"));
    assert_eq!(press(&mut vm), []);
    update::set(Phase::Ready { version: 66 });
    seen.push(look(&mut vm, "6-lista"));
    assert_eq!(press(&mut vm), [Command::Restart]);
    update::set(Phase::Failed("Conéctate antes a una red Wi-Fi".into()));
    seen.push(look(&mut vm, "7-fallo"));
    assert_eq!(press(&mut vm), [Command::Check]);
    for (i, w) in seen.windows(2).enumerate() { assert!(w[0] != w[1], "el paso {} no cambia la pantalla", i + 1); }
    // Otra app no puede ni preguntar ni mandar.
    vm.set_package_name("com.example.otra");
    assert_eq!(press(&mut vm), []);
}
