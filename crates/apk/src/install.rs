//! Host half of ASTEROID package installation: registers APKs in a
//! VM and backs `PackageManager.installPackage` with a persistent
//! per-session app directory (`<data-dir>/app/<package>.apk`).

use crate::layout::ApkResources;
use crate::Apk;
use asteroid_vm::{ApkSummary, InstalledPackage, PackageActivity, PackageHost, Vm};
use std::path::{Path, PathBuf};

/// Application label, resolving `@0x…` resource references.
pub fn apk_label(apk: &Apk) -> String {
    apk.manifest
        .application_label
        .clone()
        .and_then(|label| {
            label
                .strip_prefix("@0x")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .and_then(|id| apk.resolve_string(id))
                .or(Some(label))
        })
        .unwrap_or_else(|| apk.manifest.package.clone())
}

fn components(apk: &Apk, list: &[crate::ActivityInfo]) -> Vec<PackageActivity> {
    list.iter()
        .map(|a| PackageActivity {
            descriptor: format!("L{};", apk.manifest.qualified(a).replace('.', "/")),
            actions: a.intent_actions.clone(),
            categories: a.intent_categories.clone(),
            mime_types: a.intent_mime_types.clone(),
        })
        .collect()
}

/// File of the classic icon converted from a modern one.
fn legacy_icon_file(dir: &Path, package: &str, density: f32) -> PathBuf {
    dir.join(format!("{package}@{density}x.png"))
}

/// Delete every cached classic icon of `package` (all densities).
pub fn remove_legacy_icons(dir: &Path, package: &str) {
    let prefix = format!("{package}@");
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(&prefix) && name.ends_with("x.png") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Launcher icon for old launchers. Classic icons (PNG) are used as
/// they are; modern ones (adaptive-icon, vector, WebP) are converted
/// to a 48dp bitmap once and kept in `cache_dir`, reused while the
/// cache is newer than the APK file.
pub fn legacy_icon(apk: &Apk, density: f32, cache_dir: Option<&Path>, apk_path: Option<&Path>) -> Option<asteroid_vm::gui::GuiImage> {
    // Los nuestros no se guardan: un icono viejo en disco los taparía.
    if own_icon(apk, density).is_some() || !apk.icon_is_modern(density) {
        return apk.icon_image_for_density(density);
    }
    let Some(dir) = cache_dir else {
        return apk.icon_image_for_density(density);
    };
    let file = legacy_icon_file(dir, apk.manifest.id(), density);
    let fresh = match (std::fs::metadata(&file).and_then(|m| m.modified()), apk_path.map(|p| std::fs::metadata(p).and_then(|m| m.modified()))) {
        (Ok(cached), Some(Ok(source))) => cached >= source,
        (Ok(_), _) => true,
        _ => false,
    };
    if fresh {
        if let Some(img) = std::fs::read(&file).ok().and_then(|b| asteroid_vm::png::decode_png(&b).ok()) {
            return Some(asteroid_vm::gui::GuiImage { width: img.width, height: img.height, pixels: img.pixels, nine_patch: false, shape: None });
        }
    }
    let icon = apk.icon_image_for_density(density)?;
    let fb = asteroid_vm::gui::Framebuffer { width: icon.width, height: icon.height, pixels: icon.pixels.clone(), rec: None };
    if std::fs::create_dir_all(dir).is_ok() {
        let tmp = dir.join(format!(".{}.tmp", apk.manifest.id()));
        if std::fs::write(&tmp, fb.to_png()).is_ok() && std::fs::rename(&tmp, &file).is_ok() {
            println!("icono moderno convertido a clásico: {}", file.display());
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    Some(icon)
}

/// Icono de ASTEROID para las apps del sistema de Android 17: dibujo con
/// transparencia, que el inicio pone sobre su plato redondo. Las de
/// versiones antiguas conservan el suyo. Sale de `asteroid-apps/iconos`.
pub(crate) fn own_icon(apk: &Apk, density: f32) -> Option<asteroid_vm::gui::GuiImage> {
    use asteroid_vm::profile::ApiProfile;
    let m = &apk.manifest;
    if ApiProfile::for_app(m.min_sdk, m.target_sdk) != ApiProfile::Android17 { return None; }
    macro_rules! art { ($name:literal) => { &include_bytes!(concat!("../assets/iconos/", $name, ".png"))[..] } }
    let png = match m.package.as_str() {
        "com.android.settings" => art!("ajustes"),
        "com.android.documentsui" => art!("archivos"),
        "com.android.calendar" => art!("calendario"),
        "com.android.camera2" => art!("camara"),
        "com.android.contacts" => art!("contactos"),
        "com.android.gallery3d" => art!("galeria"),
        "com.android.messaging" => art!("mensajes"),
        "com.android.deskclock" => art!("reloj"),
        "com.android.dialer" | asteroid_vm::DIALER_PACKAGE => art!("telefono"),
        _ => return None,
    };
    let img = asteroid_vm::png::decode_png(png).ok()?;
    let side = (48.0 * density).round().max(1.0) as usize;
    Some(asteroid_vm::gui::GuiImage { width: img.width, height: img.height, pixels: img.pixels, nine_patch: false, shape: None }.resized(side, side))
}

/// Coloca la app en su espacio antes de registrarla (ver vm::spaces).
pub fn enter_space(vm: &Vm, apk: &mut Apk, path: &Path) {
    let m = &apk.manifest;
    let id = vm.space_id(&m.package, asteroid_vm::profile::ApiProfile::for_app(m.min_sdk, m.target_sdk), path.file_stem().and_then(|s| s.to_str()));
    apk.manifest.space_id = (id != m.package).then_some(id);
}

/// Register `apk` as an installed package with its runtime (DEX,
/// Application, activities, services, resources) so it can be listed
/// and started from other packages.
pub fn register_apk(vm: &mut Vm, apk: &Apk) {
    register_apk_with_icon_cache(vm, apk, None, None);
}

/// As `register_apk`, keeping a converted classic icon in `cache_dir`.
pub fn register_apk_with_icon_cache(vm: &mut Vm, apk: &Apk, cache_dir: Option<&Path>, apk_path: Option<&Path>) {
    vm.install_package_with_display_icon(InstalledPackage {
        package: apk.manifest.id().to_string(),
        label: apk_label(apk) + asteroid_vm::spaces::label_mark(apk.manifest.id()),
        icon: legacy_icon(apk, vm.density(), cache_dir, apk_path),
        launcher_activity: apk.manifest.launcher_activity().map(|a| apk.manifest.qualified(a)),
        home_activity: apk.manifest.home_activity().map(|a| apk.manifest.qualified(a)),
        widget_providers: apk.widget_providers(),
        min_sdk: apk.manifest.min_sdk,
        target_sdk: apk.manifest.target_sdk,
    });
    register_runtime(vm, apk);
}

/// Un texto de la app en español, que es lo que enseña el launcher.
fn spanish_string(apk: &Apk, mut id: u32) -> Option<String> {
    let cfg = crate::res::ResConfig { modern: true, dpi: 320, sdk: asteroid_vm::ApiProfile::Android17.sdk_int() as u16, night: false, spanish: true };
    let table: &[u8] = (**apk.arsc_bytes.as_ref()?).as_ref();
    for _ in 0..8 {
        let v = crate::res::resolve_value_cfg(table, id, &cfg)?;
        if v.string.is_some() || v.data_type != 0x01 || v.data == 0 { return v.string; }
        id = v.data;
    }
    None
}

/// ApplicationInfo.labelRes, si el nombre de la app es un recurso.
pub fn register_label(vm: &mut Vm, apk: &Apk) {
    let manifest = &apk.manifest;
    let id = manifest.application_label.as_deref()
        .and_then(|l| l.strip_prefix("@0x"))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok());
    if let Some(id) = id {
        vm.set_package_label_resource(manifest.id(), id);
        if let Some(label) = spanish_string(apk, id) { vm.set_spanish_label(manifest.id(), label); }
    }
}

/// Los `<meta-data>` del manifiesto, para PackageManager.GET_META_DATA.
pub fn register_meta(vm: &mut Vm, apk: &Apk) {
    let m = &apk.manifest;
    let mut meta: Vec<(String, String, asteroid_vm::MetaValue)> =
        m.application_meta.iter().map(|(n, v)| (String::new(), n.clone(), v.clone())).collect();
    for c in m.activities.iter().chain(&m.services).chain(&m.receivers).chain(&m.providers) {
        let q = m.qualified(c);
        meta.extend(c.meta_values.iter().map(|(n, v)| (q.clone(), n.clone(), v.clone())));
    }
    vm.set_component_meta(m.id(), meta);
    vm.set_service_states(m.id(), m.services.iter()
        .filter_map(|s| Some((format!("L{};", m.qualified(s).replace('.', "/")), s.service_state?)))
        .collect());
    vm.set_authenticators(m.id(), apk.authenticators());
    vm.set_serial_reader(m.id(), &m.permissions);
    vm.set_providers(m.id(), m.providers.iter()
        .filter_map(|p| Some(asteroid_vm::ProviderDecl { descriptor: format!("L{};", m.qualified(p).replace('.', "/")), ..p.provider.clone()? }))
        .collect(), &m.permissions, m.defined_permissions.clone());
    vm.set_manifest_receivers(m.id(), m.receivers.iter()
        .filter_map(|r| Some((asteroid_vm::PackageActivity {
            descriptor: format!("L{};", m.qualified(r).replace('.', "/")),
            actions: r.intent_actions.clone(),
            categories: r.intent_categories.clone(),
            mime_types: r.intent_mime_types.clone(),
        }, r.service_state?)))
        .collect());
    for a in &m.activities {
        let Some(v) = a.orientation else { continue };
        vm.set_activity_orientation(m.id(), &format!("L{};", m.qualified(a).replace('.', "/")), v);
    }
}

/// La versión del manifiesto (`versionName` puede ser un recurso).
pub fn register_version(vm: &mut Vm, apk: &Apk, package: &str) {
    let name = apk.manifest.version_name.clone().unwrap_or_default();
    let name = name.strip_prefix("@0x")
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .and_then(|id| apk.resolve_string(id))
        .unwrap_or(name);
    vm.set_package_version(package, apk.manifest.version_code.unwrap_or(0), &name);
}

/// DEX, Application, actividades, servicios y recursos de un paquete ya
/// dado de alta en el registro.
pub fn register_runtime(vm: &mut Vm, apk: &Apk) {
    register_label(vm, apk);
    register_version(vm, apk, apk.manifest.id());
    register_meta(vm, apk);
    let app_descriptor = apk
        .manifest
        .qualified_application()
        .map(|q| format!("L{};", q.replace('.', "/")))
        .unwrap_or_else(|| "Landroid/app/Application;".to_string());
    // Cargar es barato: las clases se montan cuando la app las usa.
    let mut dexes = vec![apk.dex.clone()];
    dexes.extend(apk.extra_dexes.iter().cloned());
    vm.register_package_runtime_services(
        apk.manifest.id(),
        dexes,
        &app_descriptor,
        components(apk, &apk.manifest.activities),
        components(apk, &apk.manifest.services),
        Some(Box::new(ApkResources::from_apk(apk))),
    );
}

/// La pantalla de bloqueo del sistema (asteroid-apps/bloqueo), dentro del binario.
static LOCK_APK: &[u8] = include_bytes!("../assets/bloqueo.apk");

/// Registra la pantalla de bloqueo como una app más de Android 17.
pub fn register_lock_screen(vm: &mut Vm) {
    match Apk::open(LOCK_APK) {
        Ok(mut apk) => {
            // Los lanzadores antiguos no eligen idioma: el nombre va resuelto.
            apk.manifest.application_label = Some("Pantalla de bloqueo".into());
            register_apk(vm, &apk);
        }
        Err(e) => eprintln!("pantalla de bloqueo: {e}"),
    }
}

/// Persistent installer: APKs live in `app_dir`, one per package.
pub struct HostPackageInstaller {
    pub app_dir: PathBuf,
}

impl HostPackageInstaller {
    pub fn new(app_dir: PathBuf) -> Self {
        HostPackageInstaller { app_dir }
    }

    /// Classic icons converted from modern ones: `<app_dir>/iconos`.
    pub fn icon_dir(&self) -> PathBuf {
        self.app_dir.join("iconos")
    }

    /// Register an APK (installed now or in an earlier session) with
    /// its classic icon cached in `icon_dir`.
    pub fn register(&self, vm: &mut Vm, apk: &Apk, apk_path: &Path) {
        register_apk_with_icon_cache(vm, apk, Some(&self.icon_dir()), Some(apk_path));
    }

    /// APKs installed in earlier sessions, sorted by file name.
    pub fn installed_apks(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = std::fs::read_dir(&self.app_dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "apk"))
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    fn safe_name(package: &str) -> Option<String> {
        let ok = !package.is_empty()
            && package.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
            && !package.starts_with('.');
        ok.then(|| format!("{package}.apk"))
    }
}

impl PackageHost for HostPackageInstaller {
    fn inspect(&mut self, host_path: &Path) -> Result<ApkSummary, String> {
        let apk = Apk::open_path(host_path).map_err(|e| format!("{e}"))?;
        let label_res = apk
            .manifest
            .application_label
            .as_deref()
            .and_then(|l| l.strip_prefix("@0x"))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok());
        let icon_res = apk
            .manifest
            .application_icon
            .or_else(|| apk.manifest.launcher_activity().and_then(|a| a.icon));
        Ok(ApkSummary {
            package: apk.manifest.package.clone(),
            label: apk_label(&apk),
            version_code: apk.manifest.version_code.unwrap_or(0),
            version_name: apk.manifest.version_name.clone(),
            permissions: apk.manifest.permissions.clone(),
            label_res,
            icon_res,
            icon: apk.icon_image(),
            min_sdk: apk.manifest.min_sdk,
            target_sdk: apk.manifest.target_sdk,
        })
    }

    fn install(&mut self, vm: &mut Vm, host_path: &Path) -> Result<String, String> {
        // Fully parse (DEX included) before touching the app dir, so
        // a broken archive never replaces a working installation.
        let mut apk = Apk::open_path(host_path).map_err(|e| format!("{}: {e}", host_path.display()))?;
        enter_space(vm, &mut apk, Path::new(""));
        let package = apk.manifest.id().to_string();
        let name = Self::safe_name(&package).ok_or_else(|| format!("nombre de paquete no válido: {package}"))?;
        std::fs::create_dir_all(&self.app_dir).map_err(|e| e.to_string())?;
        let dest = self.app_dir.join(&name);
        // Atomic replace: write aside, then rename over the old APK.
        let tmp = self.app_dir.join(format!(".{name}.tmp"));
        std::fs::copy(host_path, &tmp).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &dest).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })?;
        // New install or update: convert the icon again.
        remove_legacy_icons(&self.icon_dir(), &package);
        // Desde su sitio definitivo: el original puede desaparecer.
        let mut apk = Apk::open_path(&dest).map_err(|e| format!("{e}"))?;
        apk.manifest.space_id = (package != apk.manifest.package).then(|| package.clone());
        self.register(vm, &apk, &dest);
        Ok(package)
    }

    fn is_user_app(&self, package: &str) -> bool {
        Self::safe_name(package).is_some_and(|name| self.app_dir.join(name).exists())
    }

    fn uninstall(&mut self, vm: &mut Vm, package: &str) -> Result<(), String> {
        let name = Self::safe_name(package).ok_or("nombre de paquete no válido")?;
        let path = self.app_dir.join(name);
        if !path.exists() {
            // System apps of the session (--install) are not removable.
            return Err(format!("{package} no es una app instalada por el usuario"));
        }
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        // Its converted classic icon goes with it.
        remove_legacy_icons(&self.icon_dir(), package);
        vm.remove_package(package);
        Ok(())
    }
}

/// ¿Trae este APK el motor web del sistema? Mira solo su manifiesto.
pub fn has_web_engine(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else { return false };
    // El motor pesa cientos de MB: los APK pequeños no hace falta abrirlos.
    if file.metadata().map_or(true, |m| m.len() < 40 << 20) { return false; }
    Apk::open_path(path).is_ok_and(|a| a.manifest.application_meta.iter().any(|(n, _)| n == asteroid_vm::web17::ENGINE_META))
}

#[cfg(test)]
mod icon_tests {
    #[test]
    fn own_icons_have_no_background() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/iconos");
        let mut seen = 0;
        for file in std::fs::read_dir(dir).unwrap().flatten() {
            let img = asteroid_vm::png::decode_png(&std::fs::read(file.path()).unwrap()).unwrap();
            assert_eq!((img.width, img.height), (192, 192), "{:?}", file.path());
            let solid = img.pixels.iter().filter(|p| **p >> 24 == 255).count();
            // Vacíos a 1/16 del borde: si no, el inicio los tomaría por llenos y los recortaría.
            for at in [0, 12 * 192 + 96, 179 * 192 + 96, 96 * 192 + 12, 96 * 192 + 179] {
                assert!(img.pixels[at] >> 24 < 60, "{:?} en {at}", file.path());
            }
            assert!(solid > 192 * 192 / 8, "{:?}: {solid}", file.path());
            seen += 1;
        }
        assert_eq!(seen, 9);
    }
}
