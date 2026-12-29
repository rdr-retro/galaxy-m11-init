//! apk-run <file.apk> [--screenshot out.png] [--window] [--click x,y]
//! Open a real APK, run Application/Activity lifecycle in the Dalvik
//! VM (onCreate -> onStart -> onResume), inflate the real layout via
//! setContentView, render the software framebuffer, optionally show
//! it in a host window (minifb) with mouse clicks dispatched to
//! OnClickListeners. Nothing is faked: the first missing framework
//! piece is reported exactly, and the screenshot shows only what the
//! GUI actually drew.

use asteroid_apk::layout::ApkResources;
use asteroid_apk::Apk;
use asteroid_apk::install::{legacy_icon, HostPackageInstaller};
use asteroid_vm::{ApiProfile, InstalledPackage, PackageActivity, Vm, VmError};
use asteroid_vm::gui;

const WIDTH: usize = 320;
const HEIGHT: usize = 480;

fn main() {
    asteroid_vm::allow_debugger_attach();
    asteroid_vm::use_local_time(None);
    // A2_METHOD_PROFILE_EVERY=<s>: dump the method profile periodically
    // (diagnosing hangs, where the end-of-run report never comes).
    if let Some(secs) = std::env::var("A2_METHOD_PROFILE_EVERY").ok().and_then(|v| v.parse::<u64>().ok()) {
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(secs.max(1)));
            eprint!("{}", asteroid_vm::method_profile_report(25));
        });
    }
    // Big stack like the M11 init: deep Java call chains recurse
    // on the native stack (VM depth guard is the real protection).
    let child = std::thread::Builder::new()
        .stack_size(asteroid_vm::JAVA_STACK_BYTES)
        .spawn(real_main)
        .expect("hilo principal");
    let code = child.join().unwrap_or(1);
    // Como Android: el proceso acaba de golpe. `exit` ejecutaría los
    // destructores de las bibliotecas de la app con sus hilos aún en marcha.
    use std::io::Write;
    let _ = std::io::stdout().flush();
    unsafe { libc::_exit(code) }
}

/// Exercise a closed vertical SlidingDrawer, including input and the actual
/// VM raster path. With --window also exercise presentation at the active
/// cadence. Submission timing does not measure the compositor or panel.
fn bench_drawer(vm: &mut Vm, width: usize, height: usize, cycles: usize, window: bool) -> Result<(), String> {
    use asteroid_vm::gui::ViewNode;
    fn grip(v: &ViewNode) -> Option<(i32, i32, i32)> {
        if v.visibility != 0 { return None; }
        if v.simple_name() == "SlidingDrawer" {
            let id = v.raw_attrs.iter().find(|a| a.0 == 0x0101025a)?.1;
            let (x, y, w, h) = v.children.iter().find(|c| c.id == id)?.bounds;
            return Some((x + w / 2, y + h / 2, y - v.bounds.1));
        }
        v.children.iter().find_map(grip)
    }
    let _ = vm.render_gui_if_needed(width, height);
    let (x, y, travel) = vm.content_view().and_then(grip).ok_or("sin SlidingDrawer visible")?;
    if travel < 240 { return Err("el cajón debe empezar cerrado con recorrido >= 240 px".into()); }
    let mut host = if window { Some(open_window(width, height)?) } else { None };
    let mut display = Vec::new();
    let mut samples = Vec::with_capacity(cycles * 60);
    let started = std::time::Instant::now();
    let mut deadline = started;
    for _ in 0..cycles {
        for step in 1..=60 {
            let distance = step.min(60-step) * travel / 30;
            let start = std::time::Instant::now();
            if !vm.drag_drawer(x, y, y-distance, step == 60).map_err(|e| format!("{e:?}"))? {
                return Err("gesto rechazado".into());
            }
            let asteroid_vm::FrameState::Drawn(fb) = vm.render_gui_if_needed(width, height) else {
                return Err(format!("sin dibujo en paso {step}"));
            };
            if let Some((win, ww, wh, _)) = host.as_mut() {
                if !win.is_open() || win.is_key_down(minifb::Key::Escape) {
                    return Err("prueba interrumpida".into());
                }
                set_window_frame(&mut display, fb, *ww, *wh);
                win.update_with_buffer(&display, *ww, *wh).map_err(|e| e.to_string())?;
            } else {
                drop(std::hint::black_box(fb));
            }
            samples.push(start.elapsed().as_secs_f64()*1000.);
            if window { pace_frame(&mut deadline, 60); }
        }
    }
    if window {
        let elapsed = started.elapsed().as_secs_f64();
        println!("bench-window: {} envíos en {elapsed:.3} s ({:.2} fps enviados)", samples.len(), samples.len() as f64 / elapsed);
    }
    samples.sort_by(f64::total_cmp);
    let n = samples.len();
    let mean = samples.iter().sum::<f64>() / n as f64;
    let misses = samples.iter().filter(|&&ms| ms > 1000. / 60.).count();
    println!("bench-drawer: {n} frames {width}x{height} media={mean:.2} ms p50={:.2} ms p95={:.2} ms max={:.2} ms fuera_de_16.67ms={misses}",
        samples[n/2-1], samples[n*95/100-1], samples[n-1]);
    Ok(())
}

fn describe_error(vm: &Vm, e: &asteroid_vm::VmError) -> String {
    match e {
        asteroid_vm::VmError::UncaughtException(h) => vm.describe_exception(*h),
        other => format!("{other:?}"),
    }
}

fn real_main() -> i32 {
    eprintln!("ASTEROID · Android 2.x Compatibility Layer");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first().cloned() else {
        eprintln!("uso: apk-run <archivo.apk> [--screenshot out.png] [--window] [--click x,y] [--back] [--home] [--type texto] [--shade] [--install apk] [--media-dir dir] [--data-dir dir]  [--scroll x,y,dy] [--swipe x,y,end_x,end_y] [--drag-hold x,y,end_x,end_y] [--menu] [--long-press x,y] [--nav] [--recents] [--bench-drawer ciclos] [--bridge [socket]]");
        std::process::exit(2);
    };
    let mut screenshot: Option<String> = None;
    let mut window = false;
    #[derive(Clone)]
    enum Action { LongPress(i32, i32), Swipe(i32, i32, i32, i32, bool), DragIcon(i32, i32, i32, i32), Resize(usize, usize), Click(i32, i32), Back, Home, Recents, Menu, Scroll(i32, i32, i32), Wait(u64), Type(String), SwitchProfile(ApiProfile), Open(String), Snap(String), Lock }
    let mut actions: Vec<Action> = Vec::new();
    let mut bridge_socket: Option<std::path::PathBuf> = None;
    let mut shade = false;
    let mut shade_at = None;
    let mut record = false;
    let mut lock_dark: Option<bool> = None;
    let mut nav = false;
    let mut install_paths: Vec<String> = Vec::new();
    let mut media_dir: Option<String> = None;
    let mut data_dir: Option<String> = None;
    let mut storage_dir: Option<String> = None;
    let mut width: usize = WIDTH;
    let mut height: usize = HEIGHT;
    let mut bench_drawer_cycles = 0usize;
    let mut bench_render: usize = 0;
    let mut bench_idle: usize = 0;
    let mut density: f32 = 1.0;
    let mut profile = ApiProfile::Android2;
    let mut intent_action: Option<String> = None;
    let mut intent_data: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" => {
                screenshot = args.get(i + 1).cloned();
                i += 2;
            }
            "--dump-tree" => {
                i += 1;
            }
            "--install" => {
                if let Some(p) = args.get(i + 1) {
                    install_paths.push(p.clone());
                }
                i += 2;
            }
            "--media-dir" => { media_dir = args.get(i + 1).cloned(); i += 2; }
            "--size" => {
                if let Some(spec) = args.get(i + 1) {
                    let mut parts = spec.split('x');
                    if let (Some(w), Some(h)) = (parts.next(), parts.next()) {
                        if let (Ok(w), Ok(h)) = (w.parse::<usize>(), h.parse::<usize>()) {
                            width = w; height = h;
                        }
                    }
                }
                i += 2;
            }
            "--bench-drawer" => {
                bench_drawer_cycles = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0);
                if !(1..=100).contains(&bench_drawer_cycles) {
                    eprintln!("--bench-drawer requiere de 1 a 100 recorridos");
                    return 2;
                }
                i += 2;
            }
            "--bench-render" => { bench_render = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0); i += 2; }
            "--bench-idle" => { bench_idle = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0); i += 2; }
            "--density" => { density = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(1.0); i += 2; }
            "--profile" => {
                profile = args.get(i + 1).and_then(|v| ApiProfile::parse(v)).unwrap_or(ApiProfile::Android2);
                i += 2;
            }
            "--switch-profile" => {
                if let Some(pr) = args.get(i + 1).and_then(|v| ApiProfile::parse(v)) {
                    actions.push(Action::SwitchProfile(pr));
                }
                i += 2;
            }
            "--data-dir" => { data_dir = args.get(i + 1).cloned(); i += 2; }
            "--storage-dir" => { storage_dir = args.get(i + 1).cloned(); i += 2; }
            "--intent-action" => { intent_action = args.get(i + 1).cloned(); i += 2; }
            "--intent-data" => { intent_data = args.get(i + 1).cloned(); i += 2; }
            "--swipe" | "--drag-hold" | "--drag-icon" => {
                let coords = args.get(i + 1).and_then(|spec| {
                    spec.split(',').map(|v| v.trim().parse::<i32>().ok()).collect::<Option<Vec<_>>>()
                });
                let Some(&[x, y, end_x, end_y]) = coords.as_deref() else {
                    eprintln!("--swipe o --drag-hold requiere x,y,end_x,end_y");
                    std::process::exit(2);
                };
                // --drag-icon: mantener pulsado un icono del launcher y moverlo.
                actions.push(if args[i] == "--drag-icon" { Action::DragIcon(x, y, end_x, end_y) } else { Action::Swipe(x, y, end_x, end_y, args[i] == "--swipe") });
                i += 2;
            }
            "--scroll" => {
                if let Some(spec) = args.get(i + 1) {
                    let v: Vec<i32> = spec.split(',').filter_map(|t| t.trim().parse().ok()).collect();
                    if v.len() == 3 { actions.push(Action::Scroll(v[0], v[1], v[2])); }
                }
                i += 2;
            }
            // --resize ANCHOxALTO: como si la ventana pasara a medir eso.
            "--resize" => {
                if let Some((w, h)) = args.get(i + 1).and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
                    actions.push(Action::Resize(w, h));
                }
                i += 2;
            }
            "--type" => {
                if let Some(t) = args.get(i + 1) {
                    actions.push(Action::Type(t.clone()));
                }
                i += 2;
            }
            "--back" => { actions.push(Action::Back); i += 1; }
            "--wait" => {
                if let Some(ms) = args.get(i + 1).and_then(|v| v.parse::<u64>().ok()) {
                    actions.push(Action::Wait(ms));
                }
                i += 2;
            }
            "--menu" => { actions.push(Action::Menu); i += 1; }
            "--long-press" => {
                if let Some((x, y)) = args.get(i + 1).and_then(|s| s.split_once(','))
                    .and_then(|(x, y)| Some((x.trim().parse::<i32>().ok()?, y.trim().parse::<i32>().ok()?)))
                {
                    actions.push(Action::LongPress(x, y));
                }
                i += 2;
            }
            "--home" => { actions.push(Action::Home); i += 1; }
            "--open" => { actions.push(Action::Open(args.get(i + 1).cloned().unwrap_or_default())); i += 2; }
            "--snap" => { actions.push(Action::Snap(args.get(i + 1).cloned().unwrap_or_default())); i += 2; }
            "--nav" => { nav = true; i += 1; }
            "--lock" => { actions.push(Action::Lock); i += 1; }
            "--lock-dark" | "--lock-light" => { lock_dark = Some(args[i] == "--lock-dark"); i += 1; }
            "--recents" => { actions.push(Action::Recents); i += 1; }
            // Cortina a medio bajar, con el dedo quieto en esa Y.
            "--shade-at" => { shade_at = args.get(i + 1).and_then(|v| v.parse::<i32>().ok()); i += 2; }
            "--shade" => {
                shade = true;
                i += 1;
            }
            // Modo grabación de órdenes del M11 con GPU: el cristal
            // debe seguir visible (fotograma CPU presentado como
            // imagen). Diagnóstico v98, orden de Raúl 2026-12-28.
            "--record" => { record = true; i += 1; }
            "--window" => {
                window = true;
                i += 1;
            }
            // ASTEROID bridge: asteroid-ctl drives this session
            // (screenshots, taps, launches with load times, logs).
            // With --window it serves the window; alone, a headless
            // session that keeps running until killed.
            "--bridge" => {
                bridge_socket = Some(match args.get(i + 1) {
                    Some(p) if !p.starts_with("--") => {
                        i += 1;
                        std::path::PathBuf::from(p)
                    }
                    _ => asteroid_bridge::sys::default_socket(),
                });
                i += 1;
            }
            "--click" => {
                if let Some(spec) = args.get(i + 1) {
                    let mut parts = spec.split(',');
                    if let (Some(x), Some(y)) = (parts.next(), parts.next()) {
                    if let (Ok(x), Ok(y)) =
                        (x.trim().parse::<i32>(), y.trim().parse::<i32>())
                    {
                        actions.push(Action::Click(x, y));
                    }
                }
                }
                i += 2;
            }
            other => {
                eprintln!("argumento desconocido: {other}");
                std::process::exit(2);
            }
        }
    }
    if let Some(dir) = &data_dir { asteroid_apk::set_code_cache(std::path::Path::new(dir).join("system/codigo")); }
    let apk = match Apk::open_path(std::path::Path::new(&path)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error abriendo {path}: {e}");
            std::process::exit(1);
        }
    };
    // Apps opened only by intent (PackageInstaller: VIEW of an APK)
    // start at the activity that declares the requested action.
    let by_intent = intent_action.as_ref().and_then(|action| {
        apk.manifest.activities.iter().find(|a| a.intent_actions.iter().any(|x| x == action))
    });
    let Some(activity) = apk.manifest.entry_activity().or(by_intent) else {
        eprintln!("sin activity LAUNCHER ni HOME en el manifest");
        std::process::exit(1);
    };
    let qualified = apk.manifest.qualified(activity);
    let descriptor = format!("L{};", qualified.replace('.', "/"));
    println!("package: {}", apk.manifest.package);
    println!("activity de entrada: {qualified} ({descriptor})");
    let is_home = apk.manifest.launcher_activity().is_none() && apk.manifest.home_activity().is_some();
    let app_descriptor = apk
        .manifest
        .qualified_application()
        .map(|q| format!("L{};", q.replace('.', "/")))
        .unwrap_or_else(|| "Landroid/app/Application;".to_string());
    println!("application: {app_descriptor}");
    let title = apk
        .manifest
        .application_label
        .clone()
        .and_then(|label| {
            // Label may be a resource reference rendered as @0x... by
            // the manifest parser only when raw; resolve when numeric.
            label
                .strip_prefix("@0x")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .and_then(|id| apk.resolve_string(id))
                .or(Some(label))
        })
        .unwrap_or_else(|| apk.manifest.package.clone());

    let package = apk.manifest.package.clone();

    // Persistent installer dir (<data-dir>/app) and its cache of classic
    // icons converted from modern ones (adaptive/vector/WebP).
    let app_dir = std::path::PathBuf::from(data_dir.clone().unwrap_or_else(|| "/tmp/asteroid-rust-data".into())).join("app");
    let installer = HostPackageInstaller::new(app_dir);
    let icon_cache = installer.icon_dir();
    let self_installed = InstalledPackage {
        package: package.clone(),
        label: title.clone(),
        icon: legacy_icon(&apk, density, Some(&icon_cache), Some(std::path::Path::new(&path))),
        launcher_activity: apk.manifest.launcher_activity().map(|a| apk.manifest.qualified(a)),
        home_activity: apk.manifest.home_activity().map(|a| apk.manifest.qualified(a)),
        widget_providers: apk.widget_providers(),
        min_sdk: apk.manifest.min_sdk,
        target_sdk: apk.manifest.target_sdk,
    };
    let resources = ApkResources::from_apk(&apk);
    let extra_dexes = apk.extra_dexes.clone();
    // No se destruye al salir: los hilos nativos de la app siguen usándola
    // hasta que el proceso termina.
    let web = install_paths.iter().any(|p| asteroid_apk::install::has_web_engine(std::path::Path::new(p)));
    if ApiProfile::for_app(apk.manifest.min_sdk, apk.manifest.target_sdk) == ApiProfile::Android17 {
        asteroid_vm::camera::attach_android17(std::slice::from_ref(&apk.dex), web);
        asteroid_vm::camera::attach_android17(&extra_dexes, web);
    }
    let mut vm = std::mem::ManuallyDrop::new(Box::new(Vm::new(apk.dex.clone())));
    if web { vm.enable_web_layer(); }
    vm.enable_accounts();
    vm.enable_camera();
    vm.set_package_apk(&apk.manifest.package, std::path::PathBuf::from(&path));
    asteroid_apk::install::register_version(&mut vm, &apk, &apk.manifest.package);
    if !extra_dexes.is_empty() {
        println!("multidex: {} DEX extra", extra_dexes.len());
        vm.load_main_dexes(extra_dexes);
    }
    // Display before install/boot so DisplayMetrics, dimens and
    // layout inflation agree (M11: --size 720x1560 --density 2).
    vm.set_display(width as i32, height as i32, density);
    // values-h600dp / layout-sw360dp selection (Configuration
    // screenWidthDp/HeightDp: whole display, as for SDK 35+ targets).
    asteroid_apk::res::set_screen_dp(
        (width as f32 / density) as u16,
        (height as f32 / density) as u16,
    );
    if profile != ApiProfile::Android2 {
        println!("{}", vm.switch_api_profile(profile));
    }
    asteroid_apk::install::register_label(&mut vm, &apk);
    vm.set_package_name(&package);
    // Installed-package registry for PackageManager: the running app
    // plus every --install APK (real manifests, real labels).
    vm.install_package_with_display_icon(self_installed);
    asteroid_apk::install::register_meta(&mut vm, &apk);
    {
        let activities: Vec<PackageActivity> = apk
            .manifest
            .activities
            .iter()
            .map(|a| PackageActivity {
                descriptor: format!("L{};", apk.manifest.qualified(a).replace('.', "/")),
                actions: a.intent_actions.clone(),
                categories: a.intent_categories.clone(),
                mime_types: a.intent_mime_types.clone(),
            })
            .collect();
        let services: Vec<PackageActivity> = apk
            .manifest
            .services
            .iter()
            .map(|a| PackageActivity {
                descriptor: format!("L{};", apk.manifest.qualified(a).replace('.', "/")),
                actions: a.intent_actions.clone(),
                categories: a.intent_categories.clone(),
                mime_types: a.intent_mime_types.clone(),
            })
            .collect();
        vm.register_package_runtime_services(&package, Vec::new(), &app_descriptor, activities, services, None);
    }
    if package != asteroid_vm::LOCK_PACKAGE {
        asteroid_apk::install::register_lock_screen(&mut vm);
    }
    for path in &install_paths {
        match Apk::open_path(std::path::Path::new(path)) {
            Ok(mut other) => {
                asteroid_apk::install::enter_space(&vm, &mut other, std::path::Path::new(path));
                println!("instalado: {} ({path})", other.manifest.id());
                vm.set_package_apk(other.manifest.id(), std::path::PathBuf::from(path));
                installer.register(&mut vm, &other, std::path::Path::new(path));
            }
            Err(e) => eprintln!("--install {path}: {e}"),
        }
    }
    // Apps the user installed in earlier sessions (PackageInstaller
    // from Market 2 or a file manager) live in <data-dir>/app.
    for path in installer.installed_apks() {
        match Apk::open_path(&path) {
            Ok(mut other) if other.manifest.package != package => {
                asteroid_apk::install::enter_space(&vm, &mut other, &path);
                println!("instalado por el usuario: {} ({})", other.manifest.id(), path.display());
                vm.set_package_apk(other.manifest.id(), path.clone());
                installer.register(&mut vm, &other, &path);
            }
            Ok(_) => {}
            Err(e) => eprintln!("app instalada {}: {e}", path.display()),
        }
    }
    vm.set_package_host(Box::new(installer));
    if let Some(dir) = &media_dir { vm.set_media_dir(std::path::PathBuf::from(dir)); }
    if let Some(dir) = &data_dir { vm.set_data_dir(std::path::PathBuf::from(dir)); }
    if let Some(dark) = lock_dark { vm.set_lock_dark(dark); }
    if let Some(dir) = &storage_dir { vm.set_storage_dir(std::path::PathBuf::from(dir)); }
    vm.set_resource_provider(Box::new(resources));
    // Real Java threads (Thread/AsyncTask on OS threads); the Vm stays
    // in this frame from here on. A2_THREADS=0: cooperative model.
    if std::env::var("A2_THREADS").map(|v| v != "0").unwrap_or(true) {
        vm.enable_threads();
    }
    // Classic white Android 2 status bar (SystemUI of the port) is
    // always on top, like the original; HOME apps have no title
    // bar under it, other apps keep their title bar.
    vm.set_status_bar(true);
    vm.set_nav_bar(nav);
    if is_home {
        vm.set_window_title("");
    } else {
        vm.set_window_title(&title);
    }
    let describe = |vm: &Vm, e: &VmError| -> String {
        match e {
            VmError::UncaughtException(h) => {
                format!("excepción no capturada {}", vm.describe_exception(*h))
            }
            other => format!("{other:?}"),
        }
    };
    let run = |vm: &mut Vm| -> Result<(), String> {
        let app = vm
            .alloc_object(&app_descriptor)
            .map_err(|e| format!("alloc {app_descriptor}: {}", describe(vm, &e)))?;
        vm.call_instance(app, "<init>", "()V", &[app])
            .map_err(|e| format!("Application.<init>()V: {}", describe(vm, &e)))?;
        // As on Android: the Application wraps a ContextImpl.
        let base = vm
            .alloc_object("Landroid/app/ContextImpl;")
            .map_err(|e| format!("alloc ContextImpl: {}", describe(vm, &e)))?;
        vm.call_instance(
            app,
            "attachBaseContext",
            "(Landroid/content/Context;)V",
            &[app, base],
        )
        .map_err(|e| format!("Application.attachBaseContext: {}", describe(vm, &e)))?;
        vm.set_application_handle(&package, app);
        vm.call_instance(app, "onCreate", "()V", &[app])
            .map_err(|e| format!("Application.onCreate()V: {}", describe(vm, &e)))?;
        println!("Application.onCreate()V ok");
        let act = vm
            .alloc_object(&descriptor)
            .map_err(|e| format!("alloc {descriptor}: {}", describe(vm, &e)))?;
        vm.call_instance(act, "<init>", "()V", &[act])
            .map_err(|e| format!("<init>()V: {}", describe(vm, &e)))?;
        println!("<init>()V ok");
        vm.push_root_activity(act, &package, &descriptor);
        vm.call_instance(
            act,
            "attachBaseContext",
            "(Landroid/content/Context;)V",
            &[act, app],
        )
        .map_err(|e| format!("Activity.attachBaseContext: {}", describe(vm, &e)))?;
        println!("Activity.attachBaseContext(Application) ok");
        if intent_action.is_some() || intent_data.is_some() {
            // Launch intent like Android would deliver it.
            let intent = vm.alloc_object("Landroid/content/Intent;")
                .map_err(|e| describe(vm, &e))?;
            let action = vm.alloc_string(intent_action.as_deref().unwrap_or("android.intent.action.VIEW"));
            let uri = match &intent_data {
                Some(data) => {
                    let ds = vm.alloc_string(data);
                    match vm.call_static_sig("Landroid/net/Uri;", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[ds]) {
                        Ok(asteroid_vm::Outcome::ReturnObject(h)) => h,
                        _ => 0,
                    }
                }
                None => 0,
            };
            if uri != 0 {
                let _ = vm.call_instance(intent, "<init>", "(Ljava/lang/String;Landroid/net/Uri;)V", &[intent, action, uri]);
            } else {
                let _ = vm.call_instance(intent, "<init>", "(Ljava/lang/String;)V", &[intent, action]);
            }
            let _ = vm.call_instance(act, "setIntent", "(Landroid/content/Intent;)V", &[act, intent]);
            println!("intent de lanzamiento: {:?} {:?}", intent_action, intent_data);
        } else {
            // Root launch like the Launcher delivers it: MAIN/LAUNCHER
            // with the component set, so getIntent().getAction() and
            // getComponent() are real (Contacts dereferences both).
            let intent = vm.alloc_object("Landroid/content/Intent;")
                .map_err(|e| describe(vm, &e))?;
            let action = vm.alloc_string("android.intent.action.MAIN");
            let _ = vm.call_instance(intent, "<init>", "(Ljava/lang/String;)V", &[intent, action]);
            let cat = vm.alloc_string("android.intent.category.LAUNCHER");
            let _ = vm.call_instance(intent, "addCategory", "(Ljava/lang/String;)Landroid/content/Intent;", &[intent, cat]);
            let pkg_h = vm.alloc_string(&package);
            let cls_h = vm.alloc_string(&descriptor[1..descriptor.len() - 1].replace('/', "."));
            let comp = vm.alloc_object("Landroid/content/ComponentName;")
                .map_err(|e| describe(vm, &e))?;
            let _ = vm.call_instance(comp, "<init>", "(Ljava/lang/String;Ljava/lang/String;)V", &[comp, pkg_h, cls_h]);
            let _ = vm.call_instance(intent, "setComponent", "(Landroid/content/ComponentName;)Landroid/content/Intent;", &[intent, comp]);
            let _ = vm.call_instance(act, "setIntent", "(Landroid/content/Intent;)V", &[act, intent]);
        }
        let bundle = vm.first_saved_state()
            .map_err(|e| format!("Bundle: {}", describe(vm, &e)))?;
        vm.perform_activity_lifecycle(act, "onCreate", bundle)
            .map_err(|e| format!("onCreate(Bundle)V: {}", describe(vm, &e)))?;
        println!("onCreate(Bundle)V completado");
        vm.perform_activity_lifecycle(act, "onStart", 0)
            .map_err(|e| format!("onStart()V: {}", describe(vm, &e)))?;
        println!("onStart()V completado");
        vm.perform_activity_lifecycle(act, "onResume", 0)
            .map_err(|e| format!("onResume()V: {}", describe(vm, &e)))?;
        println!("onResume()V completado");
        // Real lifecycle continues: post-resume + window focus.
        let _ = vm.call_instance(act, "onPostResume", "()V", &[act]);
        let _ = vm.call_instance(act, "onWindowFocusChanged", "(Z)V", &[act, 1]);
        println!("onPostResume/onWindowFocusChanged despachados");
        Ok(())
    };
    let result = run(&mut vm);
    let out = vm.output().to_string();
    if !out.is_empty() {
        println!("salida de la app:\n{out}");
    }
    // Refresh adapter rows (getView real) before interaction/render.
    if let Err(e) = vm.refresh_adapters() {
        println!("refresh_adapters bloqueado: {}", describe(&vm, &e));
    }
    // Settle before simulated input too: a real user taps
    // after the first frames/looper work, not during onResume
    // (ES home window is created from a posted runnable).
    for _ in 0..5 {
        let _ = vm.render_gui(width, height);
        vm.poll_system_services();
        if vm.refresh_adapters().is_err() { break; }
        let _ = vm.render_gui(width, height);
    }
    // Simulated input after lifecycle, in command-line order:
    // clicks, back/home buttons and scrolls, so a script can open
    // an app from the Launcher, go back, and screenshot each state
    // (screenshot is the final state; run once per state).
    for action in &actions {
        let _ = vm.render_gui(width, height);
        match action {
            Action::Swipe(x, y, end_x, end_y, release) if vm.is_locked() => {
                vm.keyguard_touch(0, *x, *y);
                // Como un dedo: varios pasos, con un fotograma entre ellos.
                let mut what = None;
                for i in 1..=12 {
                    what = what.or(vm.keyguard_touch(1, x + (end_x - x) * i / 12, y + (end_y - y) * i / 12));
                    let _ = vm.render_gui_if_needed(width, height);
                }
                if *release && vm.is_locked() { what = what.or(vm.keyguard_touch(2, *end_x, *end_y)); }
                println!("bloqueo: {}", what.unwrap_or_else(|| "sigue bloqueado".into()));
            }
            Action::Swipe(x, y, end_x, end_y, release) => {
                // SystemUI first, like the window and the M11 touch
                // paths: la cortina sigue al dedo paso a paso y al
                // soltar se asienta; sin soltar queda donde va el dedo.
                if vm.touch_is_shade_gesture(*y) {
                    vm.shade_touch(0, *x, *y);
                    let mut captured = false;
                    for i in 1..=12 {
                        captured |= vm.shade_touch(1, x + (end_x - x) * i / 12, y + (end_y - y) * i / 12);
                        let _ = vm.render_gui_if_needed(width, height);
                    }
                    if *release && captured {
                        vm.shade_touch(2, *end_x, *end_y);
                        // Esperar a que se asiente para la captura final.
                        for _ in 0..30 {
                            if vm.shade_fraction() <= 0.001 || vm.shade_fraction() >= 0.999 { break; }
                            asteroid_vm::idle_sleep(std::time::Duration::from_millis(16));
                            let _ = vm.render_gui(width, height);
                        }
                    }
                    println!("swipe ({x},{y})->({end_x},{end_y}): cortina {:.2}", vm.shade_fraction());
                    continue;
                }
                if vm.home_touch(0, *x, *y) {
                    println!("launcher: dedo ({x},{y})->({end_x},{end_y})");
                    home_drag(&mut vm, (*x, *y), (*end_x, *end_y), 200, *release, (width, height));
                    continue;
                }
                match vm.drag_drawer(*x, *y, *end_y, *release) {
                    Ok(true) => println!("SlidingDrawer: y={end_y} release={release}"),
                    Ok(false) if *release => swipe_gallery(&mut vm, *x, *y, *end_x, *end_y),
                    Ok(false) => {}
                    Err(e) => println!("arrastre bloqueado: {e:?}"),
                }
            }
            Action::Click(cx, cy) if vm.is_locked() => {
                vm.keyguard_touch(0, *cx, *cy);
                println!("bloqueo: {}", vm.keyguard_touch(2, *cx, *cy).unwrap_or_else(|| "sigue bloqueado".into()));
            }
            Action::Click(cx, cy) => {
                match vm.click_at(*cx, *cy) {
                    Ok(Some(what)) => println!("click ({cx},{cy}): {what}"),
                    Ok(None) => println!("click ({cx},{cy}): nada clicable ahí"),
                    Err(e) => println!("click ({cx},{cy}) bloqueado: {}", describe(&vm, &e)),
                }
            }
            Action::DragIcon(x, y, end_x, end_y) => {
                if vm.home_touch(0, *x, *y) {
                    home_drag(&mut vm, (*x, *y), (*x, *y), 600, false, (width, height));
                    home_drag(&mut vm, (*x, *y), (*end_x, *end_y), 300, false, (width, height));
                    // Parado un poco: en un borde, pasa de página.
                    home_drag(&mut vm, (*end_x, *end_y), (*end_x, *end_y), 900, true, (width, height));
                }
            }
            Action::Resize(w, h) => {
                (width, height) = asteroid_apk::window::screen_for_window(*w, *h);
                let t = std::time::Instant::now();
                resize_screen(&mut vm, width, height);
                let _ = vm.render_gui(width, height);
                println!("ventana {w}x{h}: pantalla {width}x{height}, {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
            }
            Action::Type(text) => {
                match vm.type_text(text) {
                    Ok(Some(new)) => println!("type {text:?}: ahora {new:?}"),
                    Ok(None) => println!("type {text:?}: sin EditText donde teclear"),
                    Err(e) => println!("type bloqueado: {}", describe(&vm, &e)),
                }
                if let Err(e) = vm.refresh_adapters() {
                    println!("refresh_adapters tras teclear bloqueado: {}", describe(&vm, &e));
                }
            }
            Action::Back => match vm.press_back() {
                Ok(what) => println!("back: {what}"),
                Err(e) => println!("back bloqueado: {}", describe(&vm, &e)),
            },
            Action::LongPress(x, y) => {
                // Finger held 700 ms: navigation bar long press
                // (Home -> recent apps).
                if vm.nav_touch_down(*x, *y) {
                    let t0 = std::time::Instant::now();
                    while t0.elapsed() < std::time::Duration::from_millis(700) {
                        if let Some(what) = vm.nav_touch_poll() {
                            println!("pulsación larga: {what}");
                        }
                        asteroid_vm::idle_sleep(std::time::Duration::from_millis(20));
                    }
                    match vm.nav_touch_up() {
                        Ok(Some(what)) => println!("soltar: {what}"),
                        Ok(None) => {}
                        Err(e) => println!("soltar bloqueado: {e:?}"),
                    }
                } else if vm.home_touch(0, *x, *y) {
                    home_drag(&mut vm, (*x, *y), (*x, *y), 700, true, (width, height));
                    println!("launcher: pulsación larga ({x},{y})");
                } else {
                    println!("pulsación larga ({x},{y}): fuera de la barra de navegación");
                }
            }
            Action::Menu => match vm.press_menu() {
                Ok(what) => println!("menu: {what}"),
                Err(e) => println!("menu bloqueado: {}", describe(&vm, &e)),
            },
            Action::Home => match vm.press_home() {
                Ok(what) => println!("home: {what}"),
                Err(e) => println!("home bloqueado: {}", describe(&vm, &e)),
            },
            Action::Open(package) => match vm.launch_package(package) {
                Ok(what) => println!("abierta {package}: {what}"),
                Err(e) => println!("open {package} bloqueado: {}", describe(&vm, &e)),
            },
            Action::Snap(file) => {
                let png = vm.render_gui(width, height).map(|fb| fb.to_png());
                if let Err(e) = std::fs::write(file, png.unwrap_or_default()) { println!("{file}: {e}"); }
            }
            Action::Lock => {
                if let Some(dark) = lock_dark { vm.set_lock_dark(dark); }
                vm.lock_screen();
            }
            Action::Recents => {
                println!("recents: {}", vm.press_recents());
            }
            Action::SwitchProfile(pr) => {
                println!("switch-profile: {}", vm.switch_api_profile(*pr));
            }
            Action::Wait(ms) => {
                // Let delayed Handler work (animations, scrolls)
                // actually elapse, pumping the queue like a looper.
                let deadline = std::time::Instant::now()
                    + std::time::Duration::from_millis(*ms);
                // Main-thread responsiveness: longest gap between
                // two frames while waiting (what a touch would feel).
                let mut worst = std::time::Duration::ZERO;
                let mut frames = 0u32;
                while std::time::Instant::now() < deadline {
                    let t = std::time::Instant::now();
                    vm.poll_system_services();
                    // Frames: onDraw-driven animations advance here;
                    // an unchanged screen is not redrawn (its CPU goes
                    // to the app's background threads).
                    let _ = vm.render_gui_if_needed(width, height);
                    worst = worst.max(t.elapsed());
                    frames += 1;
                    // Between frames: background Java threads run.
                    vm.idle(std::time::Duration::from_millis(10));
                }
                vm.poll_system_services();
                println!("wait {ms}ms: cola Handler bombeada ({frames} fotogramas, peor {:.0} ms)", worst.as_secs_f64() * 1000.0);
            }
            Action::Scroll(sx, sy, dy) => {
                match vm.scroll_at(*sx, *sy, *dy) {
                    Some(what) => println!("scroll ({sx},{sy},{dy}): {what}"),
                    None => println!("scroll ({sx},{sy},{dy}): nada desplazable ahí"),
                }
            }
        }
        if let Err(e) = vm.refresh_adapters() {
            println!("refresh_adapters tras acción bloqueado: {}", describe(&vm, &e));
        }
        println!(
            "primer plano: {} (pila {})",
            vm.foreground_activity().unwrap_or("(ninguna)"),
            vm.activity_stack_depth()
        );
    }
    // Settle main-looper work posted during lifecycle/actions
    // (View.post runnables may add windows/adapters), refreshing
    // adapter rows after each drain like a real frame loop.
    for _ in 0..5 {
        // Frame first, then looper work: View.post runnables
        // posted during lifecycle run after the first layout
        // pass on Android, so a pager selecting its page in a
        // posted runnable already knows its width (ES home
        // scrolled to 0 when the queue drained pre-layout).
        let _ = vm.render_gui(width, height);
        vm.poll_system_services();
        if let Err(e) = vm.refresh_adapters() {
            println!("refresh_adapters al asentar bloqueado: {}", describe(&vm, &e));
            break;
        }
        let _ = vm.render_gui(width, height);
    }
    if shade {
        vm.set_shade_open(true);
    }
    if let Some(y) = shade_at {
        vm.shade_touch(0, width as i32 / 2, 4);
        for step in 1..=8 { vm.shade_touch(1, width as i32 / 2, 4 + (y - 4) * step / 8); }
    }
    if record {
        asteroid_vm::record::set_recording(true);
        vm.redraw();
    }
    for line in vm.framework_log() {
        println!("framework: {line}");
    }
    let mut exit_code = 0;
    match &result {
        Ok(()) => println!("RESULTADO: ciclo de vida completado sin excepciones"),
        Err(e) => {
            println!("RESULTADO: bloqueado en {e}");
            exit_code = 1;
        }
    }
    if std::env::args().any(|a| a == "--dump-tree") {
        let _ = vm.render_gui(width, height);
        if let Some(root) = vm.content_view() {
            fn dump(node: &asteroid_vm::gui::ViewNode, depth: usize) {
                println!(
                    "{}- {} id=0x{:08x} bounds={:?} vis={} lw={} lh={} w={} margin={:?} vert={} grav=0x{:x} lgrav=0x{:x} bg={:?} bgimg={} src={} text={:?} tc={:?} alpha={} anim={} disp={} handle={} click={} touch={} clickable={}",
                    "  ".repeat(depth),
                    node.simple_name(),
                    node.id,
                    node.bounds,
                    node.visibility,
                    node.layout_width,
                    node.layout_height,
                    node.weight,
                    node.margin,
                    node.orientation_vertical,
                    node.gravity,
                    node.layout_gravity,
                    node.background.map(|c| format!("{c:08x}")),
                    node.background_image.is_some(),
                    node.src_image.as_ref().map(|i| format!("{}x{}", i.width, i.height)).unwrap_or_else(|| "-".into()),
                    node.text,
                    node.text_color.map(|c| format!("{c:08x}")),
                    node.anim_alpha,
                    node.view_animator,
                    node.displayed_child,
                    node.handle,
                    node.on_click_listener,
                    node.on_touch_listener,
                    node.clickable
                );
                for child in &node.children {
                    dump(child, depth + 1);
                }
            }
            dump(root, 0);
        }
    }
    if bench_drawer_cycles > 0 {
        if let Err(e) = bench_drawer(&mut vm, width, height, bench_drawer_cycles, window) {
            eprintln!("bench-drawer: {e}");
            return 1;
        }
    }
    if bench_render > 0 {
        let t = std::time::Instant::now();
        let mut drawn = 0usize;
        for _ in 0..bench_render {
            if vm.render_gui(width, height).is_some() { drawn += 1; }
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        println!("bench-render: {drawn} frames {width}x{height} en {ms:.1} ms ({:.2} ms/frame)", ms / drawn.max(1) as f64);
    }
    if bench_idle > 0 {
        // Idle frame loop like the M11 init: render only if needed.
        let t = std::time::Instant::now();
        let (mut drawn, mut unchanged) = (0usize, 0usize);
        for _ in 0..bench_idle {
            match vm.render_gui_if_needed(width, height) {
                asteroid_vm::FrameState::Drawn(_) => drawn += 1,
                asteroid_vm::FrameState::Unchanged => unchanged += 1,
                asteroid_vm::FrameState::NoContent => {}
            }
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        println!("bench-idle: {bench_idle} vueltas {width}x{height} densidad {density}: {drawn} dibujados, {unchanged} sin cambio, {ms:.1} ms ({:.3} ms/vuelta)", ms / bench_idle as f64);
    }
    if let Some(shot) = &screenshot {
        // Let system animations finish: screenshot = final state.
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(600);
        while vm.has_system_animation() && std::time::Instant::now() < deadline {
            let _ = vm.render_gui(width, height);
            asteroid_vm::idle_sleep(std::time::Duration::from_millis(16));
        }
        match vm.render_gui(width, height) {
            Some(fb) => match std::fs::write(shot, fb.to_png()) {
                Ok(()) => println!("captura: {shot} ({width}x{height})"),
                Err(e) => {
                    eprintln!("error escribiendo captura {shot}: {e}");
                    exit_code = 1;
                }
            },
            None => println!("captura: sin content view, nada que dibujar"),
        }
    }
    if std::env::var_os("A2_THREADS_REPORT").is_some() {
        eprint!("{}", vm.threads_report());
    }
    if std::env::var_os("A2_METHOD_PROFILE").is_some() {
        eprint!("{}", asteroid_vm::method_profile_report(40));
    }
    if bench_drawer_cycles > 0 || bench_render > 0 || bench_idle > 0 {
        vm.gc();
        let (slots, live, free) = vm.heap_stats();
        println!("bench-heap: ranuras={slots} vivos={live} libres={free}");
    }
    let bridge = match &bridge_socket {
        Some(path) => match asteroid_bridge::Bridge::listen_unix(path) {
            Ok(b) => {
                asteroid_bridge::server::set_local_handler(Box::new(|r: &asteroid_bridge::Request| match r {
                    asteroid_bridge::Request::Sample(ms) => Some(asteroid_bridge::Response::text(
                        asteroid_vm::hang::sample(50_000, std::time::Duration::from_millis(*ms as u64)),
                    )),
                    _ => None,
                }));
                println!("puente ASTEROID escuchando en {} (asteroid-ctl --target local ...)", path.display());
                Some(BridgeHost { bridge: b, started: std::time::Instant::now() })
            }
            Err(e) => {
                eprintln!("puente ASTEROID: {}: {e}", path.display());
                return 1;
            }
        },
        None => None,
    };
    let mut bridge = bridge;
    if window && bench_drawer_cycles == 0 {
        if let Err(e) = run_window(&mut vm, width, height, bridge.as_mut()) {
            eprintln!("ventana: {e}");
            exit_code = 1;
        }
    } else if let Some(host) = bridge.as_mut() {
        run_headless(&mut vm, width, height, host);
    }
    if let Some(path) = &bridge_socket {
        let _ = std::fs::remove_file(path);
    }
    exit_code
}

struct Press {
    x: i32,
    y: i32,
    last_y: i32,
    dragged: bool,
}

impl Press {
    fn new((x, y): (i32, i32)) -> Self {
        Self { x, y, last_y: y, dragged: false }
    }

    fn motion(&mut self, x: i32, y: i32) -> i32 {
        // Once the gesture leaves tap slop, even returning to the
        // original row must not launch it on button release.
        self.dragged |= (x - self.x).abs().max((y - self.y).abs()) >= 8;
        if !self.dragged { return 0; }
        let dy = self.last_y - y;
        self.last_y = y;
        dy
    }
}

fn swipe_gallery(vm: &mut Vm, x: i32, y: i32, end_x: i32, end_y: i32) {
    match vm.swipe_gallery(x, y, end_x, end_y) {
        Ok(Some(position)) => println!("Gallery: selección {position}"),
        Ok(None) => {}
        Err(e) => println!("arrastre bloqueado: {e:?}"),
    }
}

/// Cambia el tamaño de la pantalla con el sistema en marcha.
fn resize_screen(vm: &mut Vm, width: usize, height: usize) {
    let density = vm.density();
    asteroid_apk::res::set_screen_dp((width as f32 / density) as u16, (height as f32 / density) as u16);
    vm.resize_display(width as i32, height as i32);
}

/// La pantalla ha girado (o ha vuelto): las medidas del anfitrión la siguen.
fn follow_rotation(vm: &Vm, width: &mut usize, height: &mut usize) -> bool {
    let (w, h) = vm.display_size();
    let turned = (w > h) != (*width > *height) && (w as usize, h as usize) == (*height, *width);
    if turned {
        (*width, *height) = (*height, *width);
        asteroid_apk::res::set_screen_dp((w as f32 / vm.density()) as u16, (h as f32 / vm.density()) as u16);
    }
    turned
}

/// Sigue un gesto que ya ha empezado sobre el launcher, como un dedo.
fn home_drag(vm: &mut Vm, from: (i32, i32), to: (i32, i32), ms: u64, release: bool, size: (usize, usize)) {
    let start = std::time::Instant::now();
    loop {
        let t = (start.elapsed().as_millis() as i64 * 1000 / ms.max(1) as i64).min(1000) as i32;
        let (x, y) = (from.0 + (to.0 - from.0) * t / 1000, from.1 + (to.1 - from.1) * t / 1000);
        vm.home_touch(1, x, y);
        vm.poll_system_services();
        let _ = vm.render_gui_if_needed(size.0, size.1);
        if t == 1000 { break; }
        asteroid_vm::idle_sleep(std::time::Duration::from_millis(8));
    }
    if release { vm.home_touch(2, to.0, to.1); }
}

fn scroll_window(vm: &mut Vm, x: i32, y: i32, dy: i32) {
    if dy != 0 && y >= asteroid_vm::gui::status_bar_h()
        && !vm.shade_open() && !vm.recents_open() && !vm.menu_open() && !vm.dialog_open()
    {
        vm.scroll_at(x, y, dy);
    }
}

#[test]
fn drag_cancels_row_click_even_when_returning_to_origin() {
    let mut press = Press::new((120, 250));
    assert_eq!(press.motion(122, 247), 0);
    assert!(!press.dragged);
    assert_eq!(press.motion(120, 200), 50);
    assert_eq!(press.motion(120, 185), 15);
    assert_eq!(press.motion(120, 250), -65);
    assert!(press.dragged);
}

// Keep only the pixels minifb needs between updates. The common 2:1 case
// samples the same source pixels as the original ratio calculation.
fn set_window_frame(
    display: &mut Vec<u32>,
    frame: std::sync::Arc<asteroid_vm::gui::Framebuffer>,
    win_w: usize,
    win_h: usize,
) {
    let (width, height) = (frame.width, frame.height);
    if (width, height) == (win_w, win_h) {
        display.clone_from(&frame.pixels);
        return;
    }
    display.resize(win_w * win_h, 0);
    let step = width / win_w;
    for (y, row) in display.chunks_exact_mut(win_w).enumerate() {
        let start = (y * height / win_h) * width;
        let src = &frame.pixels[start..start + width];
        if step * win_w == width {
            for (dst, pixel) in row.iter_mut().zip(src.iter().step_by(step)) {
                *dst = *pixel;
            }
        } else {
            for (x, dst) in row.iter_mut().enumerate() {
                *dst = src[x * width / win_w];
            }
        }
    }
}

#[test]
fn window_pixels_match_original_sampling_at_native_even_and_odd_sizes() {
    let mut display = Vec::new();
    for (w, h, ww, wh) in [(7, 5, 7, 5), (8, 12, 4, 6), (11, 13, 3, 4), (1, 7, 1, 3)] {
        let mut frame = asteroid_vm::gui::Framebuffer::new(w, h, 0);
        for (i, p) in frame.pixels.iter_mut().enumerate() {
            *p = i as u32;
        }
        set_window_frame(&mut display, frame.into(), ww, wh);
        assert_eq!(display.len(), ww * wh);
        for y in 0..wh {
            for x in 0..ww {
                assert_eq!(display[y * ww + x] as usize, (y * h / wh) * w + x * w / ww);
            }
        }
    }
}

fn open_window(width: usize, height: usize) -> Result<(minifb::Window, usize, usize, usize), String> {
    use minifb::{Scale, Window, WindowOptions};
    if width == 0 || height == 0 {
        return Err("la ventana requiere dimensiones positivas".into());
    }
    // Some backends (XWayland/minifb) fail with very large buffers.
    // Render at requested size for layout/density, but display a
    // downscaled buffer when needed.
    let max_dim = 960usize;
    let scale_div = ((width.max(height) + max_dim - 1) / max_dim).max(1);
    let win_w = (width / scale_div).max(1);
    let win_h = (height / scale_div).max(1);
    let mut win = Window::new(
        "ASTEROID",
        win_w,
        win_h,
        WindowOptions {
            scale: Scale::X1,
            resize: true,
            ..WindowOptions::default()
        },
    )
    .map_err(|e| format!("no se pudo abrir ventana: {e}"))?;
    // Pace *after* processing input. minifb's limiter sleeps after polling
    // events but before returning them to us, delaying the first drag.
    win.set_target_fps(0);
    win.set_input_callback(Box::new(TypedChars));
    Ok((win, win_w, win_h, scale_div))
}

/// Una vez por segundo, la batería y el cargador del ordenador.
fn follow_power(vm: &mut Vm) {
    thread_local!(static NEXT: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) });
    let now = std::time::Instant::now();
    if NEXT.get().is_none_or(|at| now >= at) {
        NEXT.set(Some(now + std::time::Duration::from_secs(1)));
        vm.follow_host_power();
    }
}

/// Like `pace_frame`, but the wait between frames runs background
/// Java threads instead of sleeping.
fn pace_frame_vm(vm: &mut Vm, deadline: &mut std::time::Instant, hz: u64) {
    follow_power(vm);
    *deadline += std::time::Duration::from_nanos(1_000_000_000 / hz);
    let now = std::time::Instant::now();
    if *deadline > now {
        vm.idle(*deadline - now);
    } else {
        *deadline = now;
    }
}

fn pace_frame(deadline: &mut std::time::Instant, hz: u64) {
    *deadline += std::time::Duration::from_nanos(1_000_000_000 / hz);
    let now = std::time::Instant::now();
    if *deadline > now {
        asteroid_vm::idle_sleep(*deadline - now);
    } else {
        *deadline = now;
    }
}

/// Desktop side of the ASTEROID bridge: requests run on the UI
/// thread between frames, exactly like a mouse event would.
struct BridgeHost {
    bridge: asteroid_bridge::Bridge,
    started: std::time::Instant,
}

impl BridgeHost {
    /// Serve pending requests; true if any changed the screen.
    fn pump(&mut self, vm: &mut Vm, width: usize, height: usize) -> bool {
        let mut any = false;
        if let Some(action) = vm.take_power_action() {
            println!("menú de apagado: {action:?} (en el escritorio no se apaga nada)");
        }
        while let Some(incoming) = self.bridge.try_recv() {
            any = true;
            let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.answer(vm, width, height, &incoming.request)
            }))
            .unwrap_or_else(|_| asteroid_bridge::Response::Err("pánico atendiendo la petición".into()));
            incoming.reply(response);
        }
        any
    }

    fn answer(&self, vm: &mut Vm, width: usize, height: usize, request: &asteroid_bridge::Request) -> asteroid_bridge::Response {
        use asteroid_bridge::{Key, Request, Response};
        let info = asteroid_bridge::vmq::HostInfo {
            device: "escritorio (apk-run)",
            width,
            height,
            density: asteroid_vm::gui::density(),
            uptime_s: self.started.elapsed().as_secs(),
            extra: String::new(),
        };
        if let Some(r) = asteroid_bridge::vmq::answer(vm, &info, request) {
            return r;
        }
        let settle = |vm: &mut Vm| {
            let _ = vm.refresh_adapters();
            vm.poll_system_services();
            let _ = vm.render_gui(width, height);
        };
        let outcome = |r: Result<Option<String>, String>| match r {
            Ok(Some(what)) => Response::text(what),
            Ok(None) => Response::text("nada clicable ahí"),
            Err(e) => Response::Err(e),
        };
        match request {
            Request::Screenshot => match vm.render_gui(width, height) {
                Some(fb) => Response::png(fb.width, fb.height, fb.pixels),
                None => Response::Err("sin content view que capturar".into()),
            },
            Request::Tap(x, y) if vm.is_locked() => {
                vm.keyguard_touch(0, *x, *y);
                let r = vm.keyguard_touch(2, *x, *y);
                settle(vm);
                Response::text(r.unwrap_or_else(|| "pantalla bloqueada: desliza hacia arriba".into()))
            }
            Request::Swipe(x1, y1, x2, y2, ms) if vm.is_locked() => {
                let steps = (*ms / 16).max(1) as i32;
                vm.keyguard_touch(0, *x1, *y1);
                let mut what = None;
                for i in 1..=steps {
                    let (x, y) = (x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps);
                    if let Some(w) = vm.keyguard_touch(if i == steps { 2 } else { 1 }, x, y) {
                        what = Some(w);
                        break;
                    }
                    let _ = vm.render_gui_if_needed(width, height);
                    asteroid_vm::idle_sleep(std::time::Duration::from_millis(16));
                }
                settle(vm);
                Response::text(what.unwrap_or_else(|| "soltado antes de tiempo: sigue bloqueada".into()))
            }
            Request::Tap(x, y) => {
                let r = if vm.nav_touch_down(*x, *y) { vm.nav_touch_up() } else { vm.click_at(*x, *y) };
                settle(vm);
                outcome(r.map_err(|e| describe_error(vm, &e)))
            }
            Request::LongPress(x, y, ms) => {
                if vm.home_touch(0, *x, *y) {
                    home_drag(vm, (*x, *y), (*x, *y), *ms as u64, true, (width, height));
                    settle(vm);
                    return Response::text("pulsación larga en el launcher");
                }
                if !vm.nav_touch_down(*x, *y) {
                    return Response::Err("pulsación larga: de momento solo en la barra de navegación".into());
                }
                let t0 = std::time::Instant::now();
                let mut held = None;
                while t0.elapsed() < std::time::Duration::from_millis(*ms as u64) {
                    if let Some(what) = vm.nav_touch_poll() {
                        held = Some(what);
                    }
                    asteroid_vm::idle_sleep(std::time::Duration::from_millis(16));
                }
                let up = vm.nav_touch_up();
                settle(vm);
                match (held, up) {
                    (Some(what), _) => Response::text(what),
                    (None, r) => outcome(r.map_err(|e| describe_error(vm, &e))),
                }
            }
            Request::Swipe(x1, y1, x2, y2, ms) if vm.home_touch(0, *x1, *y1) => {
                home_drag(vm, (*x1, *y1), (*x2, *y2), *ms as u64, true, (width, height));
                settle(vm);
                Response::text("gesto en el launcher")
            }
            Request::Swipe(x1, y1, x2, y2, ms) if vm.touch_is_shade_gesture(*y1) => {
                let steps = (*ms / 16).max(1) as i32;
                vm.shade_touch(0, *x1, *y1);
                for i in 1..=steps {
                    vm.shade_touch(1, x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps);
                    let _ = vm.render_gui(width, height);
                    asteroid_vm::idle_sleep(std::time::Duration::from_millis(16));
                }
                vm.shade_touch(2, *x2, *y2);
                for _ in 0..30 {
                    if vm.shade_fraction() <= 0.001 || vm.shade_fraction() >= 0.999 { break; }
                    asteroid_vm::idle_sleep(std::time::Duration::from_millis(16));
                    let _ = vm.render_gui(width, height);
                }
                settle(vm);
                Response::text(format!("cortina {}", if vm.shade_open() { "desplegada" } else { "cerrada" }))
            }
            Request::Swipe(x1, y1, x2, y2, ms) => {
                let steps = (*ms / 16).max(1) as i32;
                let mut press = Press::new((*x1, *y1));
                let mut captured = false;
                for i in 1..=steps {
                    let (x, y) = (x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps);
                    let dy = press.motion(x, y);
                    captured = press.dragged && vm.drag_drawer(*x1, *y1, y, i == steps).unwrap_or(false);
                    if !captured {
                        scroll_window(vm, *x1, *y1, dy);
                    }
                    let _ = vm.render_gui(width, height);
                    asteroid_vm::idle_sleep(std::time::Duration::from_millis(16));
                }
                let what = if captured {
                    "cajón arrastrado".to_string()
                } else if vm.swipe_vertical(*y1, *y2) {
                    format!("cortina {}", if vm.shade_open() { "desplegada" } else { "cerrada" })
                } else {
                    swipe_gallery(vm, *x1, *y1, *x2, *y2);
                    "deslizado".to_string()
                };
                settle(vm);
                Response::text(what)
            }
            Request::Key(key) => {
                let r = match key {
                    Key::Back => vm.press_back(),
                    Key::Home => vm.press_home(),
                    Key::Menu => vm.press_menu(),
                    // Desktop Power: short press locks the
                    // screen; pressed again while locked, the power
                    // menu, as a long press would on the phone.
                    Key::Power if vm.is_locked() => {
                        vm.open_power_menu();
                        Ok("menú de apagado abierto".to_string())
                    }
                    Key::Power => {
                        vm.lock_screen();
                        Ok("pantalla bloqueada".to_string())
                    }
                };
                settle(vm);
                outcome(r.map(Some).map_err(|e| describe_error(vm, &e)))
            }
            Request::Text(text) => {
                let r = vm.type_text(text);
                settle(vm);
                match r {
                    Ok(Some(now)) => Response::text(format!("campo: {now:?}")),
                    Ok(None) => Response::Err("sin campo de texto con foco".into()),
                    Err(e) => Response::Err(format!("{e:?}")),
                }
            }
            Request::Charging => {
                vm.replay_charging();
                Response::text("animación de carga".to_string())
            }
            Request::Launch(package) => {
                let r = vm.launch_package(package);
                settle(vm);
                match r {
                    Ok(desc) => asteroid_bridge::vmq::launch_result(vm, package, &desc),
                    Err(e) => Response::Err(format!("{package}: {}", vm.describe_error(&e))),
                }
            }
            other => Response::Err(format!("no soportado aquí: {}", other.to_line())),
        }
    }
}

/// Headless bridge session: no window, the UI loop keeps running
/// (frames, Handler queue, background threads) and serves
/// asteroid-ctl until the process is killed.
fn run_headless(vm: &mut Vm, width: usize, height: usize, host: &mut BridgeHost) {
    let mut deadline = std::time::Instant::now();
    vm.allow_rotation();
    follow_power(vm);
    let (mut width, mut height) = (width, height);
    loop {
        follow_rotation(vm, &mut width, &mut height);
        host.pump(vm, width, height);
        vm.poll_system_services();
        let _ = vm.render_gui_if_needed(width, height);
        pace_frame_vm(vm, &mut deadline, 30);
    }
}

fn run_window(vm: &mut Vm, width: usize, height: usize, mut bridge: Option<&mut BridgeHost>) -> Result<(), String> {
    use minifb::{Key, MouseButton, MouseMode};
    use std::time::{Duration, Instant};
    let (mut win, mut win_w, mut win_h, _) = open_window(width, height)?;
    // La ventana manda: la pantalla toma su proporción y se escala a su tamaño.
    let (mut width, mut height) = asteroid_apk::window::screen_for_window(win_w, win_h);
    resize_screen(vm, width, height);
    follow_power(vm);
    let mut scaler = asteroid_apk::window::Scaler::default();
    let mut was_down = false;
    let mut nav_held = false;
    let mut nav_start: Option<(i32, i32, Instant)> = None;
    let mut home_held = false;
    let mut press: Option<Press> = None;
    let fb = vm.render_gui(width, height).ok_or("sin content view que mostrar")?;
    let mut display = Vec::new();
    scaler.scale(&fb, &mut display, win_w, win_h);
    let mut deadline = Instant::now();
    let mut last_activity = deadline;
    let mut last_resize: Option<Instant> = None;
    vm.allow_rotation();
    while win.is_open() && !win.is_key_down(Key::Escape) {
        // Girar el móvil es, en el escritorio, una ventana con la otra forma.
        if follow_rotation(vm, &mut width, &mut height) {
            let shape = |w: usize, h: usize| minifb::Window::new("ASTEROID", w, h, minifb::WindowOptions { resize: true, ..Default::default() });
            if let Ok(mut next) = shape(win_h, win_w) {
                next.set_target_fps(0);
                next.set_input_callback(Box::new(TypedChars));
                win = next;
                (win_w, win_h) = (win_h, win_w);
            }
            press = None;
            was_down = false;
            last_activity = Instant::now();
            if let Some(fb) = vm.render_gui(width, height) { scaler.scale(&fb, &mut display, win_w, win_h); }
        }
        let size = win.get_size();
        if size != (win_w, win_h) && size.0 > 0 && size.1 > 0 {
            (win_w, win_h) = size;
            (width, height) = asteroid_apk::window::screen_for_window(win_w, win_h);
            resize_screen(vm, width, height);
            press = None;
            last_activity = Instant::now();
            last_resize = Some(last_activity);
            if let Some(fb) = vm.render_gui(width, height) {
                scaler.scale(&fb, &mut display, win_w, win_h);
            }
        }
        // minifb 0.26 requires a single update API per window. Present the
        // cached buffer even when idle to pump mouse and keyboard events.
        win.update_with_buffer(&display, win_w, win_h)
            .map_err(|e| format!("update_with_buffer: {e}"))?;
        // Tamaño nuevo: a por él, sin más trabajo por medio.
        if win.get_size() != (win_w, win_h) {
            vm.idle(Duration::ZERO);
            continue;
        }
        let down = win.get_mouse_down(MouseButton::Left);
        if down { vm.dismiss_charging(); }
        if down || was_down { last_activity = Instant::now(); }
        let pos = win.get_mouse_pos(if press.is_some() { MouseMode::Clamp } else { MouseMode::Discard }).map(|(x, y)| {
            ((x as f64 * width as f64 / win_w as f64) as i32, (y as f64 * height as f64 / win_h as f64) as i32)
        });
        // F2: botón de encendido del móvil (bloquear).
        if win.is_key_pressed(Key::F2, minifb::KeyRepeat::No) && !vm.is_locked() {
            vm.lock_screen();
        }
        if vm.is_locked() {
            if let Some((x, y)) = pos {
                let phase = if down && !was_down { Some(0) } else if down { Some(1) } else if was_down { Some(2) } else { None };
                if let Some(phase) = phase {
                    if let Some(what) = vm.keyguard_touch(phase, x, y) {
                        println!("ventana: {what}");
                    }
                }
            }
            press = None;
            was_down = down;
            if let Some(host) = bridge.as_deref_mut() { host.pump(vm, width, height); }
            if let asteroid_vm::FrameState::Drawn(next) = vm.render_gui_if_needed(width, height) {
                scaler.scale(&next, &mut display, win_w, win_h);
            }
            pace_frame_vm(vm, &mut deadline, 60);
            continue;
        }
        if down && !was_down {
            press = pos.map(Press::new);
            // Navigation bar: tap on release, long press on Home
            // (recent apps) while held; swipe up from the bar =
            // gesture navigation (home / recents / back).
            if let Some((x, y)) = pos {
                if vm.nav_touch_down(x, y) {
                    nav_held = true;
                    nav_start = Some((x, y, Instant::now()));
                }
            }
        }
        if nav_held {
            if let Some(what) = vm.nav_touch_poll() {
                println!("ventana: {what}");
            }
            if !down {
                nav_held = false;
                let (end_x, end_y) = pos.unwrap_or_default();
                let (_, sy, since) = nav_start.take().unwrap_or((0, 0, Instant::now()));
                let dy = sy - end_y;
                let action = if dy > gui::dp(35.0) as i32 {
                    vm.nav_gesture_up(sy, end_x, end_y, since.elapsed().as_millis()).map(Some)
                } else {
                    vm.nav_touch_up()
                };
                match action {
                    Ok(Some(what)) => println!("click ventana: {what}"),
                    Ok(None) => {}
                    Err(e) => println!("navegación bloqueada: {e:?}"),
                }
            }
            press = None;
            was_down = down;
            if let asteroid_vm::FrameState::Drawn(next) = vm.render_gui_if_needed(width, height) {
                scaler.scale(&next, &mut display, win_w, win_h);
            }
            pace_frame_vm(vm, &mut deadline, 60);
            continue;
        }
        // La barra de brillo sigue al dedo hasta que se levanta.
        let (bx, by) = pos.unwrap_or_default();
        let phase = if !down { 2 } else if was_down { 1 } else { 0 };
        if (down || was_down) && !nav_held && (pos.is_some() || !down) && vm.brightness_touch(phase, bx, by) {
            press = None;
            was_down = down;
            if let asteroid_vm::FrameState::Drawn(next) = vm.render_gui_if_needed(width, height) {
                scaler.scale(&next, &mut display, win_w, win_h);
            }
            pace_frame_vm(vm, &mut deadline, 60);
            continue;
        }
        // La cortina sigue al dedo: baja y sube con él, y al soltar
        // se asienta. Un toque sin arrastre no lo captura: vale el clic.
        if (down || was_down) && !nav_held && (pos.is_some() || !down) && vm.shade_touch(phase, bx, by) {
            press = None;
            was_down = down;
            if let asteroid_vm::FrameState::Drawn(next) = vm.render_gui_if_needed(width, height) {
                scaler.scale(&next, &mut display, win_w, win_h);
            }
            pace_frame_vm(vm, &mut deadline, 60);
            continue;
        }
        // El launcher recibe el dedo tal cual.
        if down && !was_down && !nav_held {
            home_held = pos.is_some_and(|(x, y)| vm.home_touch(0, x, y));
        } else if home_held {
            if let Some((x, y)) = pos.or(press.as_ref().map(|p| (p.x, p.y))) { vm.home_touch(if down { 1 } else { 2 }, x, y); }
        }
        let home_gesture = home_held;
        home_held &= down;
        if let (false, Some(p), Some((x, y))) = (home_gesture, press.as_mut(), pos) {
            let dy = p.motion(x, y);
            // Pulling the shade (or dragging on it) does not move the
            // desktop/app underneath: its icons scrolled with the
            // finger and overlapped while the shade came down.
            let shade_gesture = vm.touch_is_shade_gesture(p.y);
            let captured = !shade_gesture && p.dragged && vm.drag_drawer(p.x, p.y, y, !down).unwrap_or_else(|e| {
                println!("arrastre bloqueado: {e:?}");
                true
            });
            if !captured && !shade_gesture { scroll_window(vm, p.x, p.y, dy); }
            if !down && !captured {
                if vm.swipe_vertical(p.y, y) {
                    println!("arrastre ventana: cortina {}", if vm.shade_open() { "desplegada" } else { "cerrada" });
                } else if p.dragged {
                    swipe_gallery(vm, p.x, p.y, x, y);
                } else {
                    match vm.click_at(p.x, p.y) {
                        Ok(Some(what)) => println!("click ventana: {what}"),
                        Ok(None) => {}
                        Err(e) => println!("click ventana bloqueado: {e:?}"),
                    }
                    let _ = vm.refresh_adapters();
                }
            }
        }
        if !down && !was_down {
            if let (Some((x, y)), Some((_, delta))) = (pos, win.get_scroll_wheel()) {
                scroll_window(vm, x, y, (-48.0 * delta).round() as i32);
            }
        }
        if !down || pos.is_none() {
            press = None;
        }
        was_down = down;
        if let Some(host) = bridge.as_deref_mut() {
            if host.pump(vm, width, height) {
                last_activity = Instant::now();
            }
        }
        // Host keyboard -> focused EditText.
        for key in win.get_keys_pressed(minifb::KeyRepeat::Yes) {
            last_activity = Instant::now();
            if matches!(key, Key::Enter | Key::NumPadEnter) {
                if let Err(e) = vm.enter_text() { println!("intro bloqueado: {e:?}"); }
                continue;
            }
            if key == Key::Backspace {
                if let Err(e) = vm.type_text("\u{8}") { println!("borrar bloqueado: {e:?}"); }
                let _ = vm.refresh_adapters();
            }
        }
        let typed = TYPED.with(|t| t.take());
        if !typed.is_empty() {
            last_activity = Instant::now();
            if let Err(e) = vm.type_text(&typed) { println!("teclear bloqueado: {e:?}"); }
            let _ = vm.refresh_adapters();
        }
        // Continue pumping events even when the previous pixels are reusable.
        match vm.render_gui_if_needed(width, height) {
            asteroid_vm::FrameState::Drawn(next) => {
                scaler.scale(&next, &mut display, win_w, win_h);
                last_activity = Instant::now();
            }
            asteroid_vm::FrameState::Unchanged => {}
            asteroid_vm::FrameState::NoContent => return Err("sin content view que mostrar".into()),
        }
        // At rest preserve the previous 30 Hz input cadence. Use a rolling
        // deadline to avoid adding render time or sleep jitter to every tick.
        let now = Instant::now();
        // Mientras se arrastra el borde, atento al siguiente tamaño.
        let hz = if last_resize.is_some_and(|t| now.duration_since(t) < Duration::from_millis(200)) { 250 } else if now.duration_since(last_activity) < Duration::from_millis(250) { 60 } else { 30 };
        pace_frame_vm(vm, &mut deadline, hz);
    }
    Ok(())
}

thread_local! {
    /// Lo tecleado en la ventana, ya con la distribución del teclado: `@`,
    /// eñes, mayúsculas y símbolos.
    static TYPED: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

struct TypedChars;
impl minifb::InputCallback for TypedChars {
    fn add_char(&mut self, c: u32) {
        if let Some(c) = char::from_u32(c).filter(|c| !c.is_control()) { TYPED.with(|t| t.borrow_mut().push(c)); }
    }
}
