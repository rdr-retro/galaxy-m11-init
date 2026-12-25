//! La app de Teléfono (asteroid-apps/telefono): marcar, llamar y recientes.
use asteroid_apk::{layout::ApkResources, Apk};
use asteroid_vm::phone::{self, Call, CallState, Order};
use asteroid_vm::{InstalledPackage, Vm, DIALER_PACKAGE};
use std::time::{Duration, Instant};

const W: usize = 720;
const H: usize = 1560;
/// Centros de la primera fila de teclas, las pestañas y la primera reciente.
const ROW: i32 = 560;
const NAV: i32 = 1366;
const FIRST: i32 = 290;

/// `TEL_PNG=carpeta` guarda lo que se ve.
fn look(vm: &mut Vm, name: &str) -> Vec<u32> {
    let end = Instant::now() + Duration::from_millis(600);
    while Instant::now() < end {
        vm.poll_system_services();
        let _ = vm.render_gui_if_needed(W, H);
        std::thread::sleep(Duration::from_millis(5));
    }
    let f = vm.render_gui(W, H).unwrap();
    if let Ok(dir) = std::env::var("TEL_PNG") { std::fs::write(format!("{dir}/{name}.png"), f.to_png()).unwrap(); }
    f.pixels.clone()
}

fn open(dir: &std::path::Path) -> Vm {
    let apk = Apk::open(include_bytes!("../assets/telefono.apk")).expect("apk");
    assert_eq!(apk.manifest.package, DIALER_PACKAGE);
    let resources = ApkResources::from_apk(&apk);
    let mut vm = Vm::new(apk.dex);
    vm.set_display(W as i32, H as i32, 2.0);
    vm.switch_api_profile(asteroid_vm::ApiProfile::Android17);
    vm.set_status_bar(true);
    vm.set_nav_bar(true);
    vm.set_data_dir(dir.to_path_buf());
    vm.set_package_name(DIALER_PACKAGE);
    vm.set_resource_provider(Box::new(resources));
    vm.register_package_runtime_services(DIALER_PACKAGE, Vec::new(), "Landroid/app/Application;", Vec::new(), Vec::new(), None);
    vm.install_package(InstalledPackage {
        package: DIALER_PACKAGE.into(), label: "Teléfono".into(), icon: None,
        launcher_activity: None, home_activity: None,
        widget_providers: Vec::new(), min_sdk: Some(34), target_sdk: Some(37),
    });
    let class = "Les/raul/asteroid/telefono/PhoneActivity;";
    let act = vm.alloc_object(class).unwrap();
    vm.call_instance(act, "<init>", "()V", &[act]).unwrap();
    vm.push_root_activity(act, DIALER_PACKAGE, class);
    for step in ["onCreate", "onStart", "onResume"] {
        if let Err(e) = vm.perform_activity_lifecycle(act, step, 0) { panic!("{step}: {}", vm.describe_error(&e)); }
    }
    vm
}

#[test]
fn dials_calls_and_remembers() {
    let dir = std::env::temp_dir().join(format!("asteroid-telefono-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let orders = phone::offer();
    let mut vm = open(&dir);
    let empty = look(&mut vm, "1-vacio");
    let tap = |vm: &mut Vm, x: i32, y: i32| { vm.click_at(x, y).unwrap(); };
    // Columnas 146, 360 y 574; filas del teclado de 80 dp, y debajo la de llamar.
    let (cols, top) = ([146, 360, 574], ROW);
    let key = |vm: &mut Vm, k: usize| tap(vm, cols[k % 3], top + 160 * (k / 3) as i32);
    let call = |vm: &mut Vm| { tap(vm, 360, top + 160 * 4); orders.try_iter().collect::<Vec<_>>() };
    assert_eq!(call(&mut vm), [], "sin número no llama");
    // 6 0 0 1 2 3 4 5 y, tras borrar uno, 6.
    for k in [5, 10, 10, 0, 1, 2, 3, 4, 8] { key(&mut vm, k); }
    tap(&mut vm, 574, top + 160 * 4);
    key(&mut vm, 5);
    assert!(look(&mut vm, "2-marcado") != empty);
    assert_eq!(call(&mut vm), [Order::Dial("600123456".into())]);

    // Se hace la llamada, y luego llega otra que nadie coge.
    let state = |id, state, n: &str| Some(Call { id, state, number: Some(n.into()) });
    phone::set_call(state(1, CallState::Dialing, "600123456"));
    vm.call_tick();
    assert_eq!(call(&mut vm), [], "ya hay una llamada");
    phone::set_call(state(1, CallState::Talking, "600123456"));
    vm.call_tick();
    phone::set_call(None);
    vm.call_tick();
    phone::set_call(state(2, CallState::Ringing, "600000000"));
    vm.call_tick();
    phone::set_call(None);
    vm.call_tick();
    let saved = std::fs::read_to_string(dir.join("system/llamadas")).unwrap();
    let kinds: Vec<&str> = saved.lines().map(|l| l.split('\t').nth(1).unwrap()).collect();
    assert_eq!(kinds, ["2", "3"], "hecha y perdida");

    // Abierta de nuevo: las recientes, la última arriba, y se llama desde ellas.
    let mut vm = open(&dir);
    look(&mut vm, "1-vacio");
    tap(&mut vm, 540, NAV);
    look(&mut vm, "3-recientes");
    tap(&mut vm, 640, FIRST);
    assert_eq!(orders.try_iter().collect::<Vec<_>>(), [Order::Dial("600000000".into())]);
    // Un aviso se ve y, a los dos segundos, se va solo.
    let before = look(&mut vm, "4-sin-aviso");
    let text = vm.alloc_string("Guardado");
    let made = vm.call_static_sig("Landroid/widget/Toast;", "makeText", "(Landroid/content/Context;Ljava/lang/CharSequence;I)Landroid/widget/Toast;", &[0, text, 0]).unwrap();
    let asteroid_vm::Outcome::ReturnObject(made) = made else { panic!("makeText") };
    vm.call_instance(made, "show", "()V", &[made]).unwrap();
    assert!(look(&mut vm, "5-aviso") != before);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(look(&mut vm, "6-se-fue") == before);
    // Otra app ni llama ni lee con quién se habla.
    vm.set_package_name("com.example.otra");
    tap(&mut vm, 540, NAV);
    tap(&mut vm, 640, FIRST);
    assert_eq!(orders.try_iter().collect::<Vec<_>>(), []);
    let _ = std::fs::remove_dir_all(&dir);
}
