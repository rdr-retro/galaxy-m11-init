//! Espacios de apps: las de Android 2-4 (clásico) y las de Android 17
//! (moderno) conviven aunque compartan nombre de paquete.
//!
//! Sin coincidencias nada cambia. Si llega una app de la otra generación
//! con un paquete ya ocupado, entra con un identificador propio (paquete
//! más sufijo de su espacio). Los lanzadores ven las dos.
//!
//! Cada app tiene además sus propias clases y cada versión de Android sus
//! propios datos: lo que haga una no se ve desde otra.
use crate::profile::ApiProfile;
use crate::Vm;
use asteroid_dex::DexFile;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MODERN: &str = ".moderno";
const CLASSIC: &str = ".clasico";

/// Paquete declarado por la app, sin el sufijo del espacio.
pub fn plain_package(id: &str) -> &str {
    id.strip_suffix(MODERN).or_else(|| id.strip_suffix(CLASSIC)).unwrap_or(id)
}

fn is_modern(profile: ApiProfile) -> bool {
    profile == ApiProfile::Android17
}

/// Marca que distingue en los lanzadores a la app con identificador propio.
pub fn label_mark(id: &str) -> &'static str {
    if id.ends_with(MODERN) { " 17" } else if id.ends_with(CLASSIC) { " 2.0" } else { "" }
}

impl Vm {
    pub(crate) fn package_known(&self, id: &str) -> bool {
        self.installed_packages.iter().any(|p| p.package == id)
    }

    /// Identificador con el que entra una app. `file` es el nombre de su
    /// APK sin extensión: el instalador guarda ahí el que ya tenía.
    pub fn space_id(&self, package: &str, profile: ApiProfile, file: Option<&str>) -> String {
        let own = format!("{package}{}", if is_modern(profile) { MODERN } else { CLASSIC });
        let taken = self.package_known(package) && is_modern(self.package_profile(package)) != is_modern(profile);
        if taken || file == Some(own.as_str()) || self.package_known(&own) { own } else { package.to_string() }
    }

    /// Paquete que nombra la app en primer plano: si existe en los dos
    /// espacios, el del suyo. Un lanzador elige siempre el exacto.
    pub(crate) fn package_in_space(&self, wanted: &str) -> String {
        let Some(caller) = self.package_name.as_deref() else { return wanted.to_string() };
        if wanted.is_empty() || plain_package(wanted) != wanted
            || self.installed_packages.iter().any(|p| p.package == caller && p.home_activity.is_some())
        {
            return wanted.to_string();
        }
        let modern = is_modern(self.package_profile(caller));
        let own = format!("{wanted}{}", if modern { MODERN } else { CLASSIC });
        if self.package_known(&own) { own } else { wanted.to_string() }
    }

    /// Paquetes en el orden en que se buscan: el que pregunta, los de su
    /// espacio y los demás, por nombre.
    pub(crate) fn packages_by_space(&self) -> Vec<&String> {
        let caller = self.package_name.as_deref().unwrap_or("");
        let modern = is_modern(self.package_profile(caller));
        let mut out: Vec<&String> = self.package_runtimes.keys().collect();
        out.sort_by_key(|p| (p.as_str() != caller, is_modern(self.package_profile(p)) != modern, p.as_str()));
        out
    }

    /// Carpeta de datos de la app en primer plano: una por versión de
    /// Android. Las de Android 2 siguen en la raíz, donde siempre.
    pub(crate) fn app_data_root(&self) -> PathBuf {
        let root = self.data_root();
        let profile = self.package_name.as_deref().map_or(self.api_profile, |p| self.package_profile(p));
        let dir = match profile {
            ApiProfile::Android2 => return root,
            ApiProfile::Android3 => "android3",
            ApiProfile::Android4 => "android4",
            ApiProfile::Android17 => "android17",
        };
        let own = root.join("espacios").join(dir);
        if !own.exists() && root.exists() {
            seed_space(&root, &own);
        }
        // Una app con carpeta propia (`apps/<paquete>`) no comparte nada: así
        // se puede quitar entera, con sus cuentas, sin tocar a las demás.
        if let Some(p) = &self.package_name {
            let alone = own.join("apps").join(plain_package(p));
            if alone.is_dir() { return alone; }
        }
        own
    }

    /// Carpeta que respalda `/data/<rest>`: lo del sistema es común.
    pub(crate) fn data_path(&self, rest: &str) -> PathBuf {
        if is_shared(rest) { self.data_root().join(rest) } else { self.app_data_root().join(rest) }
    }

    /// Ruta de Android de un fichero de datos del equipo.
    pub(crate) fn data_android_path(&self, host: &str) -> Option<String> {
        for root in [self.app_data_root(), self.data_root()] {
            if let Ok(rest) = std::path::Path::new(host).strip_prefix(&root) {
                let rest = rest.display().to_string();
                return Some(if rest.is_empty() { "/data".into() } else { format!("/data/{rest}") });
            }
        }
        None
    }

    // ---- clases: cada app con su cargador, como en Android ----

    /// Prepara los DEX de una app: las clases que ya define otra app pasan
    /// a tener aquí un nombre interno propio. Las del framework mandan
    /// siempre, como en el cargador padre de Android.
    pub(crate) fn isolate_dexes(&self, dexes: &[DexFile], group: usize) {
        let (classes, groups) = (&self.classes, &self.dex_groups);
        let other = |id: usize| groups.get(id).copied().unwrap_or(id) != group;
        let mut names: HashMap<String, String> = crate::each_dex(dexes, |_, dex| {
            (0..dex.types.len()).filter_map(|n| dex.peek_type(n))
                .filter(|t| t.starts_with('L') && classes.dex_id(t).is_some_and(other))
                .map(|t| { let own = tagged(&t, group); (t, own) })
                .collect::<Vec<_>>()
        }).into_iter().flatten().collect();
        if self.web_apps { names.extend(crate::web17::renames()); }
        if self.camera_apps { names.extend(crate::camera::renames()); }
        if self.account_apps { names.extend(crate::accounts17::renames()); }
        if !names.is_empty() {
            for dex in dexes { dex.rename_types(names.clone()); }
        }
    }

    pub(crate) fn dex_group(&self, dex_id: usize) -> usize {
        self.dex_groups.get(dex_id).copied().unwrap_or(dex_id)
    }

    /// Clase `desc` tal como la ve la app `package`.
    pub(crate) fn class_in_app(&self, package: &str, desc: &str) -> String {
        if let Some(rt) = self.package_runtimes.get(package) {
            let own = tagged(desc, rt.dex_id);
            if self.classes.contains_key(own.trim_start_matches('[')) { return own; }
        }
        if let Some(own) = self.camera_class(package, desc) { return own; }
        if let Some(own) = self.account_class(package, desc) { return own; }
        if let Some(own) = self.web_class(package, desc) { return own; }
        desc.to_string()
    }

    /// Clase `desc` tal como la ve la app en marcha.
    pub(crate) fn class_here(&self, desc: &str) -> String {
        self.class_seen(desc, self.called_by_web_engine())
    }

    /// `engine`: la busca el motor web, que mira antes en sus clases que en
    /// las de la app que lo usa (las dos pueden traer `org.chromium...`).
    pub(crate) fn class_seen(&self, desc: &str, engine: bool) -> String {
        let who = if engine { self.web_engine() } else { None }.or(self.package_name.as_deref());
        match who {
            Some(p) if !desc.contains('~') => self.class_in_app(p, desc),
            _ => desc.to_string(),
        }
    }

    /// ¿Es de otra app esta clase? Buscada por su nombre no existe: Android
    /// diría ClassNotFoundException, y muchas bibliotecas prueban nombres
    /// opcionales contando con ello.
    pub(crate) fn foreign_class(&self, desc: &str, engine: bool) -> bool {
        let core = desc.trim_start_matches('[');
        if self.api_profile != ApiProfile::Android17 || core.starts_with("L~") { return false; }
        let Some(rt) = self.package_name.as_ref().and_then(|p| self.package_runtimes.get(p)) else { return false };
        let Some(group) = self.classes.dex_id(core).map(|id| self.dex_group(id)) else { return false };
        if group == rt.dex_id || (engine && self.is_web_engine_class(core)) { return false; }
        // Código de una app que corre a petición de otra: manda el suyo.
        !self.trace_frames.iter().rev().filter(|f| !f.class_name().starts_with("L~"))
            .find_map(|f| self.classes.dex_id(f.class_name())).is_some_and(|id| self.dex_group(id) == group)
    }

    /// Lo mismo con los tipos de una firma de método.
    pub(crate) fn signature_here(&self, sig: &str) -> String { self.signature_in("", sig) }

    /// Los de un miembro de `class`: los ve como los ve su clase.
    pub(crate) fn signature_in(&self, class: &str, sig: &str) -> String {
        let engine = self.is_web_engine_class(class) || self.called_by_web_engine();
        let mut out = String::with_capacity(sig.len());
        let mut rest = sig;
        while let Some(i) = rest.find('L') {
            let Some(len) = rest[i..].find(';') else { break };
            out.push_str(&rest[..i]);
            out.push_str(&self.class_seen(&rest[i..=i + len], engine));
            rest = &rest[i + len + 1..];
        }
        out + rest
    }

    pub(crate) fn classes_here(&self, node: &mut crate::gui::ViewNode) {
        node.class = self.class_here(&node.class);
        for c in &mut node.children { self.classes_here(c); }
    }

    // ---- quién ejecuta: hilos y mensajes van en la versión de su app ----

    /// Anota en un objeto del framework (un Handler) la app que lo crea.
    pub(crate) fn stamp_owner(&mut self, h: u32) {
        if let Some(package) = self.package_name.clone() { self.stamp(h, package); }
    }

    /// Lo mismo con una app concreta.
    pub(crate) fn stamp(&mut self, h: u32, package: String) {
        let i = self.owner_ids.iter().position(|p| *p == package).unwrap_or_else(|| {
            self.owner_ids.push(package);
            self.owner_ids.len() - 1
        });
        self.set_obj_field(h, "Ljava/lang/Object;", "a2:owner", "I", i as u32 + 1);
    }

    pub(crate) fn stamped_owner(&self, handles: &[u32]) -> Option<String> {
        handles.iter().filter(|h| **h != 0).find_map(|h| {
            let i = self.obj_field(*h, "Ljava/lang/Object;", "a2:owner", "I") as usize;
            self.owner_ids.get(i.checked_sub(1)?).cloned()
        })
    }

    /// App que define la clase de alguno de estos objetos o, si son del
    /// framework, la que los creó.
    pub(crate) fn owner_of(&self, handles: &[u32]) -> Option<String> {
        let Some(id) = handles.iter().filter(|h| **h != 0)
            .find_map(|h| self.classes.dex_id(self.object_class(*h)?).filter(|id| !self.is_web_group(self.dex_group(*id)))) else { return self.stamped_owner(handles) };
        let group = self.dex_group(id);
        if let Some(cur) = &self.package_name {
            if self.package_runtimes.get(cur).is_some_and(|r| r.dex_id == group) { return Some(cur.clone()); }
        }
        self.package_runtimes.iter().find(|(_, r)| r.dex_id == group).map(|(p, _)| p.clone())
    }

    /// ¿Es de la app que se ve (o del sistema)? Lo que haga una app en segundo
    /// plano no obliga a repintar la pantalla.
    pub(crate) fn on_screen(&self, handles: &[u32]) -> bool {
        let Some(top) = self.activity_stack.last() else { return true };
        self.owner_of(handles).is_none_or(|p| p == top.package)
    }

    pub(crate) fn top_activity(&self) -> u32 { self.activity_stack.last().map_or(0, |r| r.handle) }

    /// Pone la identidad de una app en este hilo, sin tocar la pantalla.
    pub(crate) fn adopt(&mut self, package: Option<String>, profile: ApiProfile) {
        self.package_name = package;
        if profile == self.api_profile { return; }
        self.api_profile = profile;
        crate::gui::set_modern(is_modern(profile));
        const VERSION: &str = "Landroid/os/Build$VERSION;";
        for (name, v) in [("SDK_INT", profile.sdk_int()), ("SDK_INT_FULL", profile.sdk_int() * 100_000)] {
            self.statics.insert((VERSION.into(), name.into(), "I".into()), v as u32);
        }
    }

    /// Ejecuta `f` como la app dueña de `handles`. Si `f` abre otra
    /// actividad, se queda la nueva.
    pub(crate) fn run_as_owner<R>(&mut self, handles: &[u32], f: impl FnOnce(&mut Vm) -> R) -> R {
        let owner = self.owner_of(handles);
        if owner.is_none() || owner == self.package_name { return f(self); }
        let saved = (self.package_name.clone(), self.api_profile);
        let top = self.activity_stack.last().map(|r| r.handle);
        let profile = self.package_profile(owner.as_deref().unwrap_or(""));
        self.adopt(owner, profile);
        let r = f(self);
        if self.activity_stack.last().map(|r| r.handle) == top {
            self.adopt(saved.0, saved.1);
        }
        r
    }
}

/// Carpetas de `/data` que son del sistema y no de una versión.
const SHARED: [&str; 5] = ["app", "system", "misc", "settings", "espacios"];

/// ¿`/data/<rest>` es del sistema?
pub(crate) fn is_shared(rest: &str) -> bool {
    SHARED.contains(&rest.split('/').next().unwrap_or(""))
}

/// Primer uso de un espacio: parte de una copia de los datos que había
/// cuando todas las versiones los compartían. Los originales no se tocan.
fn seed_space(root: &Path, own: &Path) {
    let tmp = own.with_extension("nuevo");
    let _ = std::fs::remove_dir_all(&tmp);
    let skip = |name: &str| SHARED.contains(&name) || matches!(name, "cache" | "sdcard" | "storage" | "launcher-favorites.txt");
    let copied = std::fs::create_dir_all(&tmp).and_then(|_| {
        for e in std::fs::read_dir(root)?.flatten() {
            if !skip(&e.file_name().to_string_lossy()) { copy_tree(&e.path(), &tmp.join(e.file_name()))?; }
        }
        Ok(())
    });
    if copied.is_err() {
        // Sin sitio para la copia: el espacio empieza vacío.
        let _ = std::fs::remove_dir_all(&tmp);
        let _ = std::fs::create_dir_all(&tmp);
    }
    let _ = std::fs::rename(&tmp, own);
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(from)?;
    if meta.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)?.flatten() { copy_tree(&e.path(), &to.join(e.file_name()))?; }
    } else if meta.is_file() {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

/// Nombre interno de una clase repetida: `Lcom/a/B;` -> `Lcom/a/B~7;`.
pub(crate) fn tagged(desc: &str, group: usize) -> String {
    match desc.strip_suffix(';') {
        Some(core) => format!("{core}~{group};"),
        None => desc.to_string(),
    }
}

/// ¿Es del sistema? Las bibliotecas `android.support` y `android.arch` se
/// llaman como él, pero las trae cada app con su propio código.
pub(crate) fn system_class(desc: &str) -> bool {
    desc.starts_with("Landroid/") && !desc.starts_with("Landroid/support/") && !desc.starts_with("Landroid/arch/")
}

/// Descriptor que escribió la app, sin nombre interno.
pub fn plain_class(desc: &str) -> String {
    if let Some(i) = desc.find("L~") { return format!("{}{}", &desc[..=i], &desc[i + 2..]); }
    match desc.split_once('~') {
        Some((core, _)) => format!("{core};"),
        None => desc.to_string(),
    }
}

/// Nombre Java de un descriptor (`Lcom/a/B~7;` -> `com.a.B`).
pub fn java_name(desc: &str) -> String {
    let core = desc.trim_start_matches('L').trim_start_matches('~').trim_end_matches(';');
    core.split('~').next().unwrap_or(core).replace('/', ".")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InstalledPackage;

    fn add(vm: &mut Vm, package: &str, sdk: i32) -> String {
        let id = vm.space_id(package, ApiProfile::for_app(Some(sdk), Some(sdk)), None);
        vm.install_package_with_display_icon(InstalledPackage {
            package: id.clone(), label: "Contactos".into(), icon: None, launcher_activity: None,
            home_activity: None, widget_providers: Vec::new(), min_sdk: Some(sdk), target_sdk: Some(sdk),
        });
        id
    }

    #[test]
    fn both_generations_live_together() {
        let mut vm = Vm::empty();
        assert_eq!(add(&mut vm, "com.a", 5), "com.a");
        assert_eq!(add(&mut vm, "com.b", 37), "com.b");
        assert_eq!(add(&mut vm, "com.a", 37), "com.a.moderno");
        assert_eq!(add(&mut vm, "com.b", 5), "com.b.clasico");
        // Actualizar no crea copias.
        assert_eq!(add(&mut vm, "com.a", 37), "com.a.moderno");
        assert_eq!(add(&mut vm, "com.a", 5), "com.a");
        assert_eq!(vm.installed_packages.len(), 4);
        vm.package_name = Some("com.b".into());
        assert_eq!(vm.package_in_space("com.a"), "com.a.moderno");
        vm.package_name = Some("com.a".into());
        assert_eq!(vm.package_in_space("com.a"), "com.a");
    }

    #[test]
    fn each_android_keeps_its_data() {
        let root = std::env::temp_dir().join(format!("asteroid-espacios-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("databases")).unwrap();
        std::fs::create_dir_all(root.join("app")).unwrap();
        std::fs::write(root.join("databases/a.db"), "antes").unwrap();
        let mut vm = Vm::empty();
        vm.set_data_dir(root.clone());
        add(&mut vm, "com.viejo", 5);
        add(&mut vm, "com.nuevo", 37);
        vm.package_name = Some("com.nuevo".into());
        let own = vm.host_path_for("/data/databases/a.db");
        assert_eq!(std::fs::read_to_string(&own).unwrap(), "antes");
        assert_eq!(vm.data_android_path(own.to_str().unwrap()).unwrap(), "/data/databases/a.db");
        std::fs::write(&own, "17").unwrap();
        assert_eq!(vm.host_path_for("/data/app/x"), root.join("app/x"));
        vm.package_name = Some("com.viejo".into());
        assert_eq!(std::fs::read_to_string(vm.host_path_for("/data/databases/a.db")).unwrap(), "antes");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Cada app con sus ajustes; la primera vez, los que antes compartían.
    #[test]
    fn los_ajustes_de_una_app_no_los_ve_otra() {
        const P: &str = "Landroid/content/SharedPreferences;";
        let dir = std::env::temp_dir().join(format!("a2-ajustes-{}", std::process::id()));
        let mut vm = Vm::empty();
        vm.data_dir = Some(dir.clone());
        vm.switch_api_profile(ApiProfile::Android17);
        for package in ["com.a", "com.b"] {
            vm.package_runtimes.insert(package.into(), crate::PackageRuntime {
                profile: ApiProfile::Android17, dex_id: 0, application: String::new(), activities: Vec::new(),
                services: Vec::new(), resources: None, app_handle: 0,
            });
        }
        vm.package_name = Some("com.a".into());
        let old = vm.app_data_root().join("shared_prefs");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("default.txt"), "s\ttema\tazul\ns\tpref_camera_recordlocation_key\tnone").unwrap();
        let read = |vm: &Vm, h: u32, key: &str| vm.string_value(vm.obj_field(h, P, &format!("extra:{key}"), "Ljava/lang/Object;")).map(str::to_string);
        let a = vm.prefs_default().unwrap();
        assert_eq!(read(&vm, a, "tema").as_deref(), Some("azul"));
        assert_eq!(read(&vm, a, "pref_camera_recordlocation_key"), None);
        let red = vm.alloc_string("rojo");
        vm.set_obj_field(a, P, "extra:tema", "Ljava/lang/Object;", red);
        vm.package_name = Some("com.b".into());
        // Se guarda en lo suyo aunque ahora mande otra app.
        vm.prefs_save(a);
        let b = vm.prefs_default().unwrap();
        assert_ne!(a, b);
        assert_eq!(read(&vm, b, "tema").as_deref(), Some("azul"));
        assert!(std::fs::read_to_string(old.join("com_a/default.txt")).unwrap().contains("rojo"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Una clase que la app no tiene no se le da de otra app.
    #[test]
    fn classes_of_other_apps_are_not_found() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        for (package, dex_id) in [("com.a", 1), ("com.b", 2)] {
            vm.package_runtimes.insert(package.into(), crate::PackageRuntime {
                profile: ApiProfile::Android17, dex_id, application: String::new(), activities: Vec::new(),
                services: Vec::new(), resources: None, app_handle: 0,
            });
        }
        vm.dex_groups = vec![0, 1, 2];
        let dex = vm.dex.clone();
        vm.classes.insert_lazy("Lorg/x/Net;".into(), &dex, 0, 2);
        vm.package_name = Some("com.b".into());
        assert!(!vm.foreign_class("Lorg/x/Net;", false));
        vm.package_name = Some("com.a".into());
        assert!(vm.foreign_class("Lorg/x/Net;", false));
        assert!(vm.foreign_class("[Lorg/x/Net;", false));
        assert!(!vm.foreign_class("Ljava/lang/String;", false));
        assert!(!vm.foreign_class("Lorg/x/Nada;", false));
    }

    #[test]
    fn internal_names_do_not_leak() {
        assert_eq!(tagged("[Lcom/a/B$C;", 7), "[Lcom/a/B$C~7;");
        assert_eq!(plain_class("Lcom/a/B$C~7;"), "Lcom/a/B$C;");
        assert_eq!(java_name("Lcom/a/B$C~7;"), "com.a.B$C");
        assert_eq!(plain_class("[L~android/webkit/WebView;"), "[Landroid/webkit/WebView;");
        assert_eq!(java_name("L~android/webkit/WebView;"), "android.webkit.WebView");
    }
}

#[cfg(test)]
mod system_class_tests {
    use super::system_class;

    /// ConstraintLayout de `android.support` lo trae la app: si pasa por
    /// clase del sistema, su onMeasure no se ejecuta y todo sale descolocado.
    #[test]
    fn support_library_is_app_code() {
        assert!(system_class("Landroid/widget/LinearLayout;"));
        assert!(!system_class("Landroid/support/constraint/ConstraintLayout;"));
        assert!(!system_class("Landroid/arch/lifecycle/LiveData;"));
        assert!(!system_class("Lcom/x/Y;"));
    }
}
