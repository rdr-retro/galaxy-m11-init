//! Modern launcher icons (adaptive/vector/WebP) are converted to a
//! classic bitmap at install time, cached next to the installed APK,
//! and deleted on uninstall.
//!
//! Needs an APK with a modern icon: ASTEROID_MODERN_ICON_APK=/ruta.apk
//! (skipped when unset; APKs stay outside the repository).

use asteroid_apk::install::HostPackageInstaller;
use asteroid_apk::Apk;
use asteroid_vm::PackageHost;

#[test]
fn modern_icon_cached_on_install_and_removed_on_uninstall() {
    let Some(src) = std::env::var_os("ASTEROID_MODERN_ICON_APK") else {
        eprintln!("ASTEROID_MODERN_ICON_APK sin definir: prueba omitida");
        return;
    };
    let src = std::path::PathBuf::from(src);
    let apk = Apk::open_path(&src).expect("APK");
    assert!(apk.icon_is_modern(2.0), "el APK de prueba debe tener icono moderno");
    let package = apk.manifest.package.clone();

    let dir = std::env::temp_dir().join(format!("asteroid-icon-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut installer = HostPackageInstaller::new(dir.join("app"));
    let mut vm = asteroid_vm::Vm::new(asteroid_dex::DexFile::empty());
    vm.set_display(720, 1280, 2.0);

    installer.install(&mut vm, &src).expect("install");
    let icon = installer.icon_dir().join(format!("{package}@2x.png"));
    let bytes = std::fs::read(&icon).expect("icono clásico guardado al instalar");
    let png = asteroid_vm::png::decode_png(&bytes).expect("PNG válido");
    assert_eq!((png.width, png.height), (96, 96), "48dp a densidad 2");
    assert!(png.pixels.iter().any(|p| p >> 24 != 0), "icono no vacío");

    installer.uninstall(&mut vm, &package).expect("uninstall");
    assert!(!icon.exists(), "el icono se borra al desinstalar");
    let _ = std::fs::remove_dir_all(&dir);
}
