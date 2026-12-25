//! La pantalla de Wi-Fi (asteroid-apps/wifi) con una tarjeta de mentira: lista
//! las redes, pide la contraseña y la orden llega a quien maneja la tarjeta.
use asteroid_apk::{layout::ApkResources, Apk};
use asteroid_vm::wifi::{self, Command, Link, Network};
use asteroid_vm::{InstalledPackage, Vm};
use std::time::{Duration, Instant};

const W: usize = 720;
const H: usize = 1560;
const PACKAGE: &str = "es.raul.asteroid.wifi";

fn run_for(vm: &mut Vm, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        vm.poll_system_services();
        let _ = vm.render_gui_if_needed(W, H);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `WIFI_PNG=carpeta` guarda lo que se ve.
fn shot(vm: &mut Vm, name: &str) {
    let Ok(dir) = std::env::var("WIFI_PNG") else { return };
    let f = vm.render_gui(W, H).unwrap();
    let mut out = format!("P6 {W} {H} 255\n").into_bytes();
    out.extend(f.pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
    std::fs::write(format!("{dir}/{name}.ppm"), out).unwrap();
}

#[test]
fn lists_networks_and_connects_with_a_password() {
    let orders = wifi::offer();
    let net = |ssid: &str, signal, secured, saved| Network { ssid: ssid.into(), signal, secured, saved };
    wifi::update(|s| {
        s.link = Link::Up { ssid: "Cafetería".into(), address: [192, 168, 1, 40], signal: -52 };
        s.networks = vec![net("Casa de prueba", -48, true, false), net("Cafetería", -52, false, true), net("Vecinos", -88, true, false)];
    });
    let apk = Apk::open(include_bytes!("../assets/wifi.apk")).expect("apk");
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
        package: PACKAGE.into(), label: "Wi-Fi".into(), icon: None,
        launcher_activity: Some(format!("{PACKAGE}.WifiActivity")), home_activity: None,
        widget_providers: Vec::new(), min_sdk: Some(34), target_sdk: Some(37),
    });
    let class = "Les/raul/asteroid/wifi/WifiActivity;";
    let act = vm.alloc_object(class).unwrap();
    vm.call_instance(act, "<init>", "()V", &[act]).unwrap();
    vm.push_root_activity(act, PACKAGE, class);
    for step in ["onCreate", "onStart", "onResume"] {
        if let Err(e) = vm.perform_activity_lifecycle(act, step, 0) { panic!("{step}: {}", vm.describe_error(&e)); }
    }
    run_for(&mut vm, 400);
    shot(&mut vm, "1-lista");
    assert!(matches!(orders.try_recv(), Ok(Command::Scan)), "busca al abrir");
    // La segunda tarjeta: la conectada va siempre primero.
    vm.click_at(360, 580).unwrap();
    run_for(&mut vm, 400);
    shot(&mut vm, "2-clave");
    vm.type_text("clave de prueba").expect("escribe");
    run_for(&mut vm, 200);
    let hidden = vm.render_gui(W, H).unwrap().pixels.clone();
    shot(&mut vm, "3-escrita");
    // «Mostrar contraseña» enseña las letras; hasta entonces, puntos.
    vm.click_at(200, 576).unwrap();
    run_for(&mut vm, 200);
    let row = 460 * W..500 * W;
    assert!(hidden[row.clone()] != vm.render_gui(W, H).unwrap().pixels[row], "no estaba oculta");
    vm.click_at(540, 640).unwrap();
    run_for(&mut vm, 200);
    let sent = orders.try_iter().find_map(|o| match o { Command::Connect { ssid, password } => Some((ssid, password)), _ => None });
    assert_eq!(sent, Some(("Casa de prueba".into(), Some("clave de prueba".into()))));

    wifi::update(|s| s.link = Link::WrongPassword("Casa de prueba".into()));
    run_for(&mut vm, 1300);
    shot(&mut vm, "4-mala");
}
