//! Lo que necesita «Instalar apps» (`asteroid-apps/instalar`): ver carpetas,
//! mirar un APK por dentro e instalarlo. Solo atiende a esa pantalla: ninguna
//! otra app puede instalar nada por aquí sin que el usuario lo pida.
use super::*;

pub(crate) const CLASS: &str = "Lasteroid/os/Packages;";
const SCREEN: &str = "es.raul.asteroid.instalar";
const STRINGS: &str = "()[Ljava/lang/String;";
const STRINGS_OF: &str = "(Ljava/lang/String;)[Ljava/lang/String;";
/// Las carpetas con más cosas se cortan: la lista no cabría en memoria.
const MOST: usize = 2000;
const CARD: &str = "/external_sd";

/// Una entrada de la lista: `d` y nombre, o `f`, tamaño y nombre.
fn listing(dir: &std::path::Path) -> std::io::Result<Vec<String>> {
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    for e in std::fs::read_dir(dir)?.flatten() {
        // Un nombre que no es texto no se podría volver a pedir.
        let Ok(name) = e.file_name().into_string() else { continue };
        if name.starts_with('.') || name.contains(['\n', '\t']) { continue; }
        // Sigue los enlaces, como al abrirlos.
        let Ok(meta) = std::fs::metadata(e.path()) else { continue };
        if meta.is_dir() { dirs.push(name); }
        else if name.to_ascii_lowercase().ends_with(".apk") { files.push((name, meta.len())); }
    }
    dirs.sort_by_key(|n| n.to_lowercase());
    files.sort_by_key(|(n, _)| n.to_lowercase());
    Ok(files.into_iter().map(|(n, size)| format!("f\t{size}\t{n}")).chain(dirs.into_iter().map(|n| format!("d\t\t{n}"))).take(MOST).collect())
}

fn card_mounted() -> bool {
    std::fs::read_to_string("/proc/mounts").is_ok_and(|m| m.lines().any(|l| l.split(' ').nth(1) == Some(CARD)))
}

impl Vm {
    pub(crate) fn register_packages(&mut self) {
        use crate::android::{cls, nm};
        let methods = [("places", STRINGS), ("list", STRINGS_OF), ("read", STRINGS_OF), ("icon", "(Ljava/lang/String;)Landroid/graphics/Bitmap;"),
            ("install", "(Ljava/lang/String;)Ljava/lang/String;")].map(|(n, s)| {
            let mut m = nm(n, s);
            m.access_flags = 0x0009;
            m
        });
        let mut class = cls(CLASS, Some("Ljava/lang/Object;"), vec![], vec![]);
        class.methods.extend(methods);
        self.classes.insert(CLASS.into(), class);
    }

    fn strings(&mut self, all: &[String]) -> Result<Outcome, VmError> {
        let arr = self.alloc_array("[Ljava/lang/String;", all.len())?;
        self.extra_gc_roots.push(arr);
        for (i, s) in all.iter().enumerate() {
            let h = self.alloc_string(s);
            self.array_set_at(arr, i, h as u64)?;
        }
        self.extra_gc_roots.retain(|r| *r != arr);
        Ok(Outcome::ReturnObject(arr))
    }

    /// Solo lo que hay en la memoria del teléfono o en la tarjeta.
    fn allowed(path: &str) -> bool {
        ["/sdcard", CARD].iter().any(|r| path == *r || path.strip_prefix(r).is_some_and(|p| p.starts_with('/'))) && !path.split('/').any(|p| p == "..")
    }

    pub(crate) fn packages_call(&mut self, declaring: &str, args: &[u32], name: &str) -> Option<Result<Outcome, VmError>> {
        if declaring != CLASS { return None; }
        let trusted = self.package_name.as_deref() == Some(SCREEN);
        let path = args.first().and_then(|h| self.string_value(*h)).unwrap_or("").to_string();
        let good = trusted && Self::allowed(&path);
        Some(match name {
            "places" => {
                let mut all = vec!["/sdcard".to_string()];
                if card_mounted() { all.push(CARD.into()); }
                self.strings(if trusted { &all } else { &[] })
            }
            // Nulo: la carpeta no se puede leer.
            "list" => match listing(&self.host_path_for(&path)) {
                Ok(all) if good => self.strings(&all),
                _ => Ok(Outcome::ReturnObject(0)),
            },
            // El archivo puede haber cambiado desde la última vez.
            "read" => match { self.archive_summaries.remove(&path); self.inst_summary(&path).filter(|_| good) } {
                Some(s) => {
                    let version = s.version_name.clone().filter(|v| !v.starts_with('@')).unwrap_or_else(|| s.version_code.to_string());
                    let mut all = vec![s.package.clone(), s.label.clone(), version, if self.has_app(&s) { "1" } else { "" }.into()];
                    let mut seen = std::collections::HashSet::new();
                    all.extend(s.permissions.iter().map(|p| crate::installer::permission_description(p)).filter(|p| seen.insert(p.clone())));
                    self.strings(&all)
                }
                None => Ok(Outcome::ReturnObject(0)),
            },
            "icon" => match self.inst_summary(&path).filter(|_| good).and_then(|s| s.icon) {
                Some(img) => self.make_bitmap(img).map(Outcome::ReturnObject),
                None => Ok(Outcome::ReturnObject(0)),
            },
            "install" => {
                let result = if good { self.install_picked(&path) } else { Err("no permitido".into()) };
                self.log_framework(format!("Instalar apps: {path}: {result:?}"));
                // Bien: el paquete. Mal: `!` y por qué.
                let text = result.unwrap_or_else(|e| format!("!{e}"));
                Ok(Outcome::ReturnObject(self.alloc_string(&text)))
            }
            _ => return None,
        })
    }

    fn has_app(&self, s: &crate::installer::ApkSummary) -> bool {
        let id = self.space_id(&s.package, crate::profile::ApiProfile::for_app(s.min_sdk, s.target_sdk), None);
        self.installed_packages.iter().any(|p| p.package == id)
    }

    fn install_picked(&mut self, path: &str) -> Result<String, String> {
        let s = self.inst_summary(path).ok_or("el archivo está dañado o no es una app")?;
        // Las del sistema solo cambian con una actualización de ASTEROID.
        if s.package.starts_with("es.raul.asteroid.") { return Err("es una app del sistema".into()); }
        let replacing = self.has_app(&s);
        let file = self.host_path_for(path);
        let mut host = self.package_host.take().ok_or("este aparato no puede instalar apps")?;
        let result = host.install(self, &file);
        self.package_host = Some(host);
        self.archive_summaries.clear();
        let package = result?;
        self.inst_broadcast("android.intent.action.PACKAGE_ADDED", &package);
        if replacing { self.inst_broadcast("android.intent.action.PACKAGE_REPLACED", &package); }
        Ok(package)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_shows_apks_first_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("a2r-apks-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Música")).unwrap();
        std::fs::create_dir_all(dir.join(".oculta")).unwrap();
        for (n, len) in [("b.APK", 3), ("a.apk", 5), ("foto.jpg", 9)] { std::fs::write(dir.join(n), vec![0; len]).unwrap(); }
        assert_eq!(listing(&dir).unwrap(), ["f\t5\ta.apk", "f\t3\tb.APK", "d\t\tMúsica"]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(listing(&dir).is_err());
    }

    #[test]
    fn only_shared_storage() {
        for ok in ["/sdcard", "/sdcard/Download/a.apk", "/external_sd/x"] { assert!(Vm::allowed(ok), "{ok}"); }
        for bad in ["", "/", "/data/app", "/sdcardo", "/sdcard/../data", "/system/app"] { assert!(!Vm::allowed(bad), "{bad}"); }
    }
}
