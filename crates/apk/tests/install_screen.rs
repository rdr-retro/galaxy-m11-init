//! «Instalar apps» (asteroid-apps/instalar): se busca un APK por las carpetas,
//! se ve qué es y al instalarlo queda en el sistema. Las del sistema, no.
use asteroid_apk::install::HostPackageInstaller;
use asteroid_apk::{layout::ApkResources, Apk};
use asteroid_vm::{InstalledPackage, Vm};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const W: usize = 720;
const H: usize = 1560;
const PACKAGE: &str = "es.raul.asteroid.instalar";

fn run_for(vm: &mut Vm, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        vm.poll_system_services();
        let _ = vm.render_gui_if_needed(W, H);
        vm.idle(Duration::from_millis(5));
    }
}

/// Espera a que se vea ese texto.
fn wait(vm: &mut Vm, text: &str) {
    for _ in 0..200 {
        run_for(vm, 50);
        if vm.view_tree().contains(text) || seen(vm, text).is_some() { return; }
    }
    panic!("no aparece «{text}»");
}

/// El centro de la vista con ese texto.
fn seen(vm: &Vm, text: &str) -> Option<(i32, i32)> {
    fn find(n: &asteroid_vm::gui::ViewNode, text: &str, up: i32) -> Option<(i32, i32)> {
        if n.visibility != 0 { return None; }
        let b = n.bounds;
        if n.text.contains(text) { return Some((b.0 + b.2 / 2, b.1 - up + b.3 / 2)); }
        n.children.iter().rev().find_map(|c| find(c, text, up + n.scroll_y))
    }
    find(vm.content_view()?, text, 0)
}

fn tap(vm: &mut Vm, text: &str) {
    let (x, y) = seen(vm, text).unwrap_or_else(|| panic!("no está «{text}»"));
    vm.click_at(x, y).unwrap();
    run_for(vm, 150);
}

/// `INSTALAR_PNG=carpeta` guarda lo que se ve.
fn shot(vm: &mut Vm, name: &str) {
    let Ok(dir) = std::env::var("INSTALAR_PNG") else { return };
    std::fs::write(format!("{dir}/{name}.png"), vm.render_gui(W, H).unwrap().to_png()).unwrap();
}

fn open(dir: &Path) -> Vm {
    let apk = Apk::open(include_bytes!("../assets/instalar.apk")).expect("apk");
    let resources = ApkResources::from_apk(&apk);
    let mut vm = Vm::new(apk.dex);
    vm.set_display(W as i32, H as i32, 2.0);
    vm.switch_api_profile(asteroid_vm::ApiProfile::Android17);
    vm.set_status_bar(true);
    vm.set_nav_bar(true);
    vm.set_package_name(PACKAGE);
    vm.set_storage_dir(dir.join("memoria"));
    vm.set_data_dir(dir.join("datos"));
    vm.set_package_host(Box::new(HostPackageInstaller::new(dir.join("apps"))));
    vm.set_resource_provider(Box::new(resources));
    vm.register_package_runtime_services(PACKAGE, Vec::new(), "Landroid/app/Application;", Vec::new(), Vec::new(), None);
    vm.install_package(InstalledPackage {
        package: PACKAGE.into(), label: "Instalar apps".into(), icon: None,
        launcher_activity: Some(format!("{PACKAGE}.InstallActivity")), home_activity: None,
        widget_providers: Vec::new(), min_sdk: Some(34), target_sdk: Some(37),
    });
    let class = "Les/raul/asteroid/instalar/InstallActivity;";
    let act = vm.alloc_object(class).unwrap();
    vm.call_instance(act, "<init>", "()V", &[act]).unwrap();
    vm.push_root_activity(act, PACKAGE, class);
    for step in ["onCreate", "onStart", "onResume"] {
        if let Err(e) = vm.perform_activity_lifecycle(act, step, 0) { panic!("{step}: {}", vm.describe_error(&e)); }
    }
    run_for(&mut vm, 300);
    vm
}

struct Folder(PathBuf);
impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

#[test]
fn finds_an_apk_and_installs_it() {
    let dir = Folder(std::env::temp_dir().join(format!("a2r-instalar-{}", std::process::id())));
    let downloads = dir.0.join("memoria/Descargas");
    std::fs::create_dir_all(&downloads).unwrap();
    std::fs::write(downloads.join("prueba.apk"), include_bytes!("fixtures/prueba.apk")).unwrap();
    std::fs::write(downloads.join("rota.apk"), b"esto no es una app").unwrap();
    std::fs::write(downloads.join("sistema.apk"), include_bytes!("../assets/wifi.apk")).unwrap();
    std::fs::write(downloads.join("foto.jpg"), b"nada").unwrap();
    let mut vm = open(&dir.0);
    shot(&mut vm, "1-memoria");
    tap(&mut vm, "Descargas");
    shot(&mut vm, "2-carpeta");
    assert!(seen(&vm, "foto").is_none(), "solo APKs");

    tap(&mut vm, "rota.apk");
    wait(&mut vm, "dañado");
    shot(&mut vm, "3-rota");
    tap(&mut vm, "Listo");

    tap(&mut vm, "sistema.apk");
    wait(&mut vm, "Cancelar");
    vm.click_at(seen(&vm, "Cancelar").unwrap().0 + 330, seen(&vm, "Cancelar").unwrap().1).unwrap();
    wait(&mut vm, "es una app del sistema");
    tap(&mut vm, "Listo");

    tap(&mut vm, "prueba.apk");
    wait(&mut vm, "Cancelar");
    shot(&mut vm, "4-que-es");
    assert!(!dir.0.join("apps/com.ejemplo.prueba.apk").exists(), "aún no se ha pedido");
    vm.click_at(seen(&vm, "Cancelar").unwrap().0 + 330, seen(&vm, "Cancelar").unwrap().1).unwrap();
    run_for(&mut vm, 40);
    shot(&mut vm, "5-instalando");
    wait(&mut vm, "Instalada");
    shot(&mut vm, "6-instalada");
    assert!(dir.0.join("apps/com.ejemplo.prueba.apk").exists());
    tap(&mut vm, "Abrir");
    wait(&mut vm, "Hola desde la app de prueba");
    shot(&mut vm, "8-abierta");
    vm.press_back().unwrap();
    run_for(&mut vm, 300);
    // La segunda vez avisa de que ya está.
    tap(&mut vm, "prueba.apk");
    wait(&mut vm, "Ya la tienes");
    shot(&mut vm, "7-otra-vez");
    // Atrás cierra el cuadro, luego sube de carpeta.
    vm.press_back().unwrap();
    run_for(&mut vm, 200);
    vm.press_back().unwrap();
    run_for(&mut vm, 200);
    assert!(seen(&vm, "Descargas").is_some() && seen(&vm, "prueba.apk").is_none());
}
