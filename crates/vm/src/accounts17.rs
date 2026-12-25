//! Cuentas de Android 17: `android.accounts`.
//!
//! Como el motor web, la lógica está en Java (`asteroid-framework/cuentas`) y
//! se interpreta; aquí queda lo que en Android hace el sistema: saber quién
//! llama, arrancar el servicio que gestiona la cuenta, comprobar firmas y
//! guardar. Las apps de otras versiones siguen con su `AccountManager` vacío.
use crate::{Outcome, Vm, VmError};
use asteroid_dex::DexFile;
use std::collections::HashMap;
use std::sync::OnceLock;

static LAYER: &[u8] = include_bytes!("../assets/cuentas.dex");
const STORE: &str = "L~android/accounts/AccountStore;";
const MANAGER: &str = "L~android/accounts/AccountManager;";
const INTENT: &str = "Landroid/content/Intent;";
const STR: &str = "Ljava/lang/String;";
/// `<meta-data>` del servicio que gestiona un tipo de cuenta.
pub const AUTHENTICATOR: &str = "android.accounts.AccountAuthenticator";

/// Lo que declara una app que gestiona cuentas.
#[derive(Debug, Clone, Default)]
pub struct Authenticator {
    pub account_type: String,
    pub service: String,
    pub label: u32,
    pub icon: u32,
    pub small_icon: u32,
    pub preferences: u32,
    pub custom_tokens: bool,
}

fn layer() -> Result<DexFile, asteroid_dex::DexError> { DexFile::open(std::sync::Arc::new(LAYER)) }

/// Clases de la capa: nombre de Android -> nombre interno.
fn names() -> &'static HashMap<String, String> {
    static N: OnceLock<HashMap<String, String>> = OnceLock::new();
    N.get_or_init(|| {
        let Ok(dex) = layer() else { return HashMap::new() };
        (0..dex.classes.len()).filter_map(|n| dex.peek_class_name(n))
            .map(|c| { let own = format!("L~{}", &c[1..]); (c, own) })
            .collect()
    })
}

/// Hace que estos DEX, aún sin cargar, usen las cuentas de Android 17.
pub fn attach(dexes: &[DexFile]) {
    for d in dexes { d.rename_types(names().clone()); }
}

pub(crate) fn renames() -> HashMap<String, String> { names().clone() }

impl Vm {
    /// Carga la capa. Va antes de registrar las apps que la usan.
    pub fn enable_accounts(&mut self) {
        if self.account_layer { return; }
        match layer() {
            Ok(dex) => {
                attach(std::slice::from_ref(&dex));
                self.load_dexes(vec![dex]);
                self.account_layer = true;
            }
            Err(e) => eprintln!("cuentas: {e}"),
        }
    }

    pub fn set_authenticators(&mut self, package: &str, list: Vec<Authenticator>) {
        self.authenticators.insert(package.to_string(), list);
    }

    pub(crate) fn account_class(&self, package: &str, desc: &str) -> Option<String> {
        if !self.account_layer || self.package_profile(package) != crate::ApiProfile::Android17 { return None; }
        let core = desc.trim_start_matches('[');
        names().get(core).map(|own| format!("{}{own}", &desc[..desc.len() - core.len()]))
    }

    /// `getSystemService(ACCOUNT_SERVICE)` de una app de Android 17.
    pub(crate) fn account_service(&mut self, context: u32) -> Option<Result<Outcome, VmError>> {
        if !self.account_layer || self.api_profile != crate::ApiProfile::Android17 { return None; }
        Some(self.call_static_sig(MANAGER, "get", "(Landroid/content/Context;)L~android/accounts/AccountManager;", &[context]))
    }

    fn accounts_file(&self) -> std::path::PathBuf { self.data_root().join("system").join("cuentas-android17.txt") }

    /// ¿Firmó el mismo autor las dos apps? Con la firma comprobada: decir que
    /// se tiene un certificado no basta.
    pub(crate) fn same_signer(&mut self, a: &str, b: &str) -> bool {
        if a == b { return true; }
        for p in [a, b] { self.package_certs(p); }
        let (a, b) = (&self.package_signers[a], &self.package_signers[b]);
        !a.is_empty() && a == b
    }

    /// Los métodos `native` de AccountStore.
    pub(crate) fn accounts_native(&mut self, class: &str, name: &str, args: &[u32]) -> Option<Result<Outcome, VmError>> {
        if class != STORE { return None; }
        let a = |k: usize| args.get(k).copied().unwrap_or(0);
        let text = |vm: &Vm, k: usize| vm.string_value(a(k)).unwrap_or("").to_string();
        Some(match name {
            "caller" => { let who = self.package_name.clone().unwrap_or_default(); Ok(Outcome::ReturnObject(self.alloc_string(&who))) }
            "authenticators" => {
                let mut rows: Vec<String> = self.authenticators.iter()
                    .filter(|(p, _)| self.package_profile(p) == crate::ApiProfile::Android17)
                    .flat_map(|(p, l)| l.iter().map(move |x| format!("{}\t{p}\t{}\t{}\t{}\t{}\t{}\t{}",
                        x.account_type, x.service, x.label as i32, x.icon as i32, x.small_icon as i32, x.preferences as i32, x.custom_tokens as u8)))
                    .collect();
                rows.sort();
                Ok(Outcome::ReturnObject(self.alloc_string(&rows.join("\n"))))
            }
            "sameSigner" => { let (x, y) = (text(self, 0), text(self, 1)); Ok(Outcome::ReturnInt(self.same_signer(&x, &y) as i32)) }
            "bind" => {
                let (package, service, action) = (text(self, 0), text(self, 1), a(2));
                (|| {
                    let intent = self.alloc_object(INTENT)?;
                    let descriptor = format!("L{};", service.replace('.', "/"));
                    let (p, c) = (self.alloc_string(&package), self.alloc_string(&descriptor));
                    self.set_obj_field(intent, INTENT, "mPackage", STR, p);
                    self.set_obj_field(intent, INTENT, "mComponent", STR, c);
                    self.set_obj_field(intent, INTENT, "mAction", STR, action);
                    self.as_package(&package, |vm| vm.bind_service(intent, 0))?;
                    let key = format!("{package}/{descriptor}");
                    Ok(Outcome::ReturnObject(self.services.running_services.get(&key).map_or(0, |s| s.1)))
                })()
            }
            "runAs" => {
                let (package, code) = (text(self, 0), a(1));
                self.as_package(&package, |vm| vm.call_instance(code, "run", "()V", &[code])).map(|_| Outcome::ReturnVoid)
            }
            "load" => match std::fs::read_to_string(self.accounts_file()) {
                Ok(t) => Ok(Outcome::ReturnObject(self.alloc_string(&t))),
                Err(_) => Ok(Outcome::ReturnObject(0)),
            },
            "save" => {
                let t = text(self, 0);
                if let Err(e) = write_private(&self.accounts_file(), t.as_bytes()) { self.log_framework(format!("cuentas sin guardar: {e}")); }
                Ok(Outcome::ReturnVoid)
            }
            _ => return None,
        })
    }

    /// Ejecuta `f` con la identidad de una app. Si abre otra pantalla, manda ella.
    pub(crate) fn as_package<R>(&mut self, package: &str, f: impl FnOnce(&mut Vm) -> R) -> R {
        let saved = (self.package_name.clone(), self.api_profile);
        if saved.0.as_deref() != Some(package) { self.wake_app(package); }
        let top = self.activity_stack.last().map(|r| r.handle);
        self.adopt(Some(package.to_string()), self.package_profile(package));
        let r = f(self);
        if self.activity_stack.last().map(|r| r.handle) == top { self.adopt(saved.0, saved.1); }
        r
    }
}

/// Guarda claves: solo las puede leer el usuario y nunca quedan a medias.
pub(crate) fn write_private(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(d) = path.parent() { std::fs::create_dir_all(d)?; }
    let tmp = path.with_extension("nuevo");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_claves_solo_las_lee_el_usuario() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("cuentas-{}", std::process::id()));
        let f = dir.join("system/c.txt");
        write_private(&f, b"uno").unwrap();
        write_private(&f, b"dos").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"dos");
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn la_capa_trae_el_gestor() {
        assert_eq!(names().get("Landroid/accounts/AccountManager;").map(String::as_str), Some(MANAGER));
        assert!(!names().contains_key("Landroid/accounts/Account;"));
    }
}
