//! La app de bloqueo (asteroid-apps/bloqueo) puesta por el sistema encima de otra.
use asteroid_apk::{install, Apk};
use asteroid_vm::{gui, Vm, LOCK_PACKAGE};
use std::time::{Duration, Instant};

const W: usize = 720;
const H: usize = 1560;

/// El tema y la llamada son del equipo entero: las pruebas van de una en una.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn home() -> Vm {
    let apk = Apk::open(include_bytes!("../assets/bloqueo.apk")).expect("apk de bloqueo");
    assert_eq!(apk.manifest.package, LOCK_PACKAGE);
    let mut vm = Vm::new(apk.dex);
    vm.set_display(W as i32, H as i32, 2.0);
    vm.set_status_bar(true);
    vm.set_nav_bar(true);
    vm.set_package_name("prueba.inicio");
    install::register_lock_screen(&mut vm);
    let act = vm.alloc_object("Landroid/app/Activity;").unwrap();
    vm.call_instance(act, "<init>", "()V", &[act]).unwrap();
    vm.push_root_activity(act, "prueba.inicio", "Landroid/app/Activity;");
    let view = vm.alloc_object("Landroid/widget/FrameLayout;").unwrap();
    vm.call_instance(view, "<init>", "(Landroid/content/Context;)V", &[view, act]).unwrap();
    vm.call_instance(act, "setContentView", "(Landroid/view/View;)V", &[act, view]).unwrap();
    vm.render_gui(W, H).expect("inicio");
    vm
}

/// Capturas de llamada simulada (sin llamada real) si CALL_PNG
/// apunta a una carpeta: reposo y deslizando.
fn shot(vm: &mut Vm, name: &str) {
    let f = vm.render_gui(W, H).unwrap();
    if let Ok(dir) = std::env::var("CALL_PNG") {
        std::fs::write(format!("{dir}/{name}.png"), f.to_png()).unwrap();
    }
}

fn run_for(vm: &mut Vm, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end && vm.render_gui(W, H).is_some() {}
}

fn drag(vm: &mut Vm, from: i32, to: i32, release: bool) {
    vm.keyguard_touch(0, from, 1320);
    for i in 1..=8 {
        vm.keyguard_touch(1, from + (to - from) * i / 8, 1320);
        vm.render_gui(W, H);
    }
    if release && vm.is_locked() { vm.keyguard_touch(2, to, 1320); }
}

#[test]
fn the_app_locks_unlocks_and_silences() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut vm = home();
    vm.set_lock_dark(false);
    vm.lock_screen();
    assert!(vm.is_locked());
    let light = vm.render_gui(W, H).unwrap();
    assert!(vm.framework_log_tail(400).iter().all(|l| !l.contains("se usa la del sistema")), "se cayó a la de reserva");

    // Atrás e Inicio no llegan: el toque suelto y el arrastre corto no abren.
    vm.keyguard_touch(0, 360, 700);
    vm.keyguard_touch(2, 360, 700);
    drag(&mut vm, 60, 300, true);
    run_for(&mut vm, 400);
    assert!(vm.is_locked());

    // Pestaña derecha: silencio y vuelta.
    drag(&mut vm, 660, 120, true);
    run_for(&mut vm, 900);
    assert!(vm.silent_mode() && vm.is_locked());
    drag(&mut vm, 660, 120, true);
    run_for(&mut vm, 900);
    assert!(!vm.silent_mode() && vm.is_locked());

    // Pestaña izquierda: desbloquea y vuelve lo de antes.
    drag(&mut vm, 60, 600, true);
    run_for(&mut vm, 600);
    assert!(!vm.is_locked());
    assert_eq!(vm.foreground_activity(), Some("Landroid/app/Activity;"));

    // El tema oscuro cambia los recursos de la app.
    vm.set_lock_dark(true);
    vm.lock_screen();
    let dark = vm.render_gui(W, H).unwrap();
    // Pestaña de desbloquear: de cristal desde el 2026-12-28, ya no
    // el contenedor sólido de cada tema; el tema sí cambia el fondo
    // que refracta.
    let at = 1290 * W + 20;
    assert_ne!(light.pixels[at], dark.pixels[at]);
    assert_ne!(light.pixels[at], 0xffc5_e7ff);
    assert_ne!(dark.pixels[at], 0xff00_4c6c);
    assert!(gui::lock_dark());
}

#[test]
fn a_call_opens_over_anything_and_goes_away() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    use asteroid_vm::phone::{self, Call, CallState, Order};
    let orders = phone::offer();
    let ring = |id, state| phone::set_call(Some(Call { id, state, number: Some("600000000".into()) }));
    let on_call = |vm: &Vm| vm.foreground_activity() == Some("Les/raul/asteroid/bloqueo/CallActivity;");

    // Con una app delante: sale, se rechaza y vuelve la app.
    let mut vm = home();
    assert!(!vm.call_tick());
    ring(1, CallState::Ringing);
    assert!(vm.call_tick() && !vm.call_tick(), "avisa una sola vez");
    vm.render_gui(W, H).unwrap();
    assert!(on_call(&vm) && vm.is_locked());
    // Tiradores y forma que morfea de cristal (orden de Raúl
    // 2026-12-28): dos elementos y una máscara compuestos.
    assert!(vm.framework_log_tail(400).iter().any(|l|
        l.contains("Liquid Glass: 2 elemento(s) y 1 máscara(s)")),
        "{:#?}", vm.framework_log_tail(12));
    // Mismo estilo que bloqueo (orden de Raúl 2026-12-29):
    // píldora alargada con gaussiano; captura en reposo.
    shot(&mut vm, "liquid-glass-llamada");
    drag(&mut vm, 660, 120, true);
    assert_eq!(orders.try_iter().collect::<Vec<_>>(), [Order::HangUp(1)]);
    phone::set_call(None);
    vm.call_tick();
    run_for(&mut vm, 300);
    assert!(!vm.is_locked(), "{:#?}", vm.framework_log_tail(12));
    assert_eq!(vm.foreground_activity(), Some("Landroid/app/Activity;"));

    // Bloqueado: se coge, ya solo queda colgar, y al acabar sigue bloqueado.
    vm.lock_screen();
    vm.render_gui(W, H).unwrap();
    ring(2, CallState::Ringing);
    assert!(vm.call_tick());
    vm.render_gui(W, H).unwrap();
    // Deslizando a mitad: captura y sigue hasta contestar.
    vm.keyguard_touch(0, 60, 1320);
    for i in 1..=4 {
        vm.keyguard_touch(1, 60 + 300 * i / 4, 1320);
        vm.render_gui(W, H);
    }
    shot(&mut vm, "liquid-glass-llamada-deslizando");
    for i in 1..=4 {
        vm.keyguard_touch(1, 360 + 240 * i / 4, 1320);
        vm.render_gui(W, H);
    }
    vm.keyguard_touch(2, 600, 1320);
    assert_eq!(orders.try_iter().collect::<Vec<_>>(), [Order::Answer(2)]);
    ring(2, CallState::Talking);
    assert!(!vm.call_tick());
    run_for(&mut vm, 600);
    let tap = |vm: &mut Vm, x, y| {
        vm.keyguard_touch(0, x, y);
        run_for(vm, 60);
        vm.keyguard_touch(2, x, y);
        run_for(vm, 500);
        orders.try_iter().collect::<Vec<_>>()
    };
    // Botones, de izquierda a derecha: silenciar, teclado, altavoz y retener.
    assert_eq!(tap(&mut vm, 108, 1190), [Order::Mute(true)]);
    assert_eq!(tap(&mut vm, 108, 1190), [Order::Mute(false)]);
    assert_eq!(tap(&mut vm, 444, 1190), [Order::Speaker(true)]);
    assert_eq!(tap(&mut vm, 612, 1190), [Order::Hold(2)]);
    // Retenida sigue siendo la misma llamada.
    ring(2, CallState::Held);
    assert!(!vm.call_tick() && on_call(&vm));
    // El teclado: 5 y almohadilla, al centro y abajo a la derecha.
    assert_eq!(tap(&mut vm, 276, 1190), []);
    assert_eq!(tap(&mut vm, 360, 736), [Order::Tone(2, b'5')]);
    assert_eq!(tap(&mut vm, 560, 1024), [Order::Tone(2, b'#')]);
    // Aunque cambie el tema a media llamada, al colgar sigue bloqueado.
    vm.set_lock_dark(!gui::lock_dark());
    // Fondo mate y opaco también bajo la barra de estado, y el teclado sin cortar.
    let shot = vm.render_gui(W, H).unwrap();
    let back = shot.pixels[100 * W + 10];
    assert_eq!(shot.pixels[4 * W + 300], back);
    assert_eq!(tap(&mut vm, 360, 1424), [Order::HangUp(2)]);
    phone::set_call(None);
    vm.call_tick();
    run_for(&mut vm, 300);
    // La que se hace desde aquí: sin pestañas, con botones desde el principio.
    ring(3, CallState::Dialing);
    assert!(vm.call_tick());
    run_for(&mut vm, 300);
    assert_eq!(tap(&mut vm, 444, 1190), [Order::Speaker(true)]);
    assert_eq!(tap(&mut vm, 612, 1190), [], "no se retiene lo que aún no han cogido");
    ring(3, CallState::Talking);
    assert!(!vm.call_tick());
    assert_eq!(tap(&mut vm, 360, 1424), [Order::HangUp(3)]);
    phone::set_call(None);
    vm.call_tick();
    run_for(&mut vm, 300);
    assert!(vm.is_locked() && !on_call(&vm), "{} {:?} {:#?}", vm.is_locked(), vm.foreground_activity(), vm.framework_log_tail(14));
}

#[test]
fn glass_survives_gpu_recording_mode() {
    // M11 v97 (Raúl, 2026-12-28): con el motor GPU, la grabación de
    // órdenes saltaba todo el cristal y el bloqueo salía blanquecino
    // sin reloj ni tiradores. Con cristal visible el fotograma va
    // en CPU con píxeles y se presenta como imagen.
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut vm = home();
    asteroid_vm::record::set_recording(true);
    vm.lock_screen();
    let shot = vm.render_gui(W, H).unwrap();
    asteroid_vm::record::set_recording(false);
    assert!(shot.scene().is_none(), "con cristal no hay escena de órdenes");
    assert_eq!(shot.pixels.len(), W * H);
    assert!(vm.framework_log_tail(400).iter().any(|l| l.contains("Liquid Glass:")),
        "{:#?}", vm.framework_log_tail(12));
    // Ni velo blanco uniforme: el fondo y los dígitos se distinguen.
    let colors: std::collections::HashSet<u32> = shot.pixels.iter().copied().collect();
    assert!(colors.len() > 100, "pantalla blanquecina: {} colores", colors.len());
}
