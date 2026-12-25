//! El motor web de Android 17.
//!
//! Como en un móvil, el motor es un paquete aparte (el del sistema, con su
//! `libwebviewchromium.so`) y `android.webkit` solo le pasa las órdenes. Esa
//! capa está escrita en Java en `asteroid-framework/webkit` y se interpreta
//! como el código de cualquier app. Sus clases llevan un nombre interno
//! propio (`L~android/webkit/WebView;`) que solo ven las apps de Android 17:
//! las anteriores siguen con su WebView.
//!
//! Sin motor instalado nada de esto se carga.

use crate::{Outcome, Vm, VmError};
use asteroid_dex::DexFile;
use std::collections::HashMap;
use std::sync::OnceLock;

static LAYER: &[u8] = include_bytes!("../assets/webkit.dex");
/// `<meta-data>` que declara un paquete con motor web.
pub const ENGINE_META: &str = "com.android.webview.WebViewLibrary";
/// Paquete con el que se ven los recursos del motor desde las apps.
const RESOURCES: u32 = 0x3c;
pub(crate) const VIEW: &str = "L~android/webkit/WebView;";
const FACTORY: &str = "L~android/webkit/WebViewFactory;";

fn layer() -> Result<DexFile, asteroid_dex::DexError> {
    DexFile::open(std::sync::Arc::new(LAYER))
}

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

/// Hace que estos DEX, aún sin cargar, usen la capa web de Android 17.
pub fn attach(dexes: &[DexFile]) {
    for d in dexes { d.rename_types(names().clone()); }
}

/// Lo que hay que renombrar en una app de Android 17.
pub(crate) fn renames() -> HashMap<String, String> {
    names().clone()
}

impl Vm {
    /// Prepara la capa web. Va antes de registrar las apps que la usan.
    pub fn enable_web_layer(&mut self) {
        if self.web_layer { return; }
        match layer() {
            Ok(dex) => {
                attach(std::slice::from_ref(&dex));
                self.load_dexes(vec![dex]);
                self.web_layer = true;
            }
            Err(e) => eprintln!("capa web: {e}"),
        }
    }

    /// Paquete del motor web, si hay alguno instalado.
    pub(crate) fn web_engine(&self) -> Option<&str> {
        if !self.web_layer { return None; }
        self.component_meta.iter()
            .find(|(_, meta)| meta.iter().any(|(c, n, _)| c.is_empty() && n == ENGINE_META))
            .map(|(p, _)| p.as_str())
    }

    /// Clase de la capa web o del motor, vista desde una app de Android 17.
    pub(crate) fn web_class(&self, package: &str, desc: &str) -> Option<String> {
        if !self.web_layer || self.package_profile(package) != crate::ApiProfile::Android17 { return None; }
        let core = desc.trim_start_matches('[');
        if let Some(own) = names().get(core) { return Some(format!("{}{own}", &desc[..desc.len() - core.len()])); }
        // Del framework o de la propia app. La de otra app no se ve.
        let mine = self.package_runtimes.get(package).map(|r| r.dex_id);
        if self.classes.contains_key(core) && self.classes.dex_id(core).is_none_or(|id| Some(self.dex_group(id)) == mine) { return None; }
        let group = self.package_runtimes.get(self.web_engine()?)?.dex_id;
        let own = crate::spaces::tagged(desc, group);
        self.classes.contains_key(own.trim_start_matches('[')).then_some(own)
    }

    /// ¿Son del motor las clases de este grupo de DEX? Trabaja siempre por
    /// cuenta de la app que lo usa.
    pub(crate) fn is_web_group(&self, group: usize) -> bool {
        self.web_engine().and_then(|p| self.package_runtimes.get(p)).is_some_and(|r| r.dex_id == group)
    }

    /// ¿La llamada en curso la hace el código Java del motor?
    pub(crate) fn called_by_web_engine(&self) -> bool {
        self.web_layer && self.trace_frames.iter().rev().find_map(|f| self.classes.dex_id(f.class_name())).is_some_and(|id| self.is_web_group(self.dex_group(id)))
    }

    /// ¿Es del motor esta clase?
    pub(crate) fn is_web_engine_class(&self, desc: &str) -> bool {
        self.web_layer && self.classes.dex_id(desc.trim_start_matches('[')).is_some_and(|id| self.is_web_group(self.dex_group(id)))
    }

    /// Los métodos `native` de WebViewFactory.
    pub(crate) fn web_native(&mut self, class: &str, name: &str, args: &[u32]) -> Option<Result<Outcome, VmError>> {
        // Lo que en Android pone libwebviewchromium_plat_support.so. Sin tablas
        // de dibujo directo, el motor pinta en un Bitmap y se lo da al Canvas.
        if name.starts_with("nativeGet") && name.ends_with("FunctionTable")
            && crate::spaces::plain_class(class).starts_with("Lcom/android/webview/chromium/") { return Some(Ok(Outcome::ReturnWide(0))); }
        if class != FACTORY { return None; }
        let a = |k: usize| args.get(k).copied().unwrap_or(0);
        Some(match name {
            "enginePackage" => Ok(Outcome::ReturnObject(match self.web_engine().map(str::to_string) {
                Some(p) => self.alloc_string(&p),
                None => 0,
            })),
            "engineClass" => (|| {
                let class = self.receiver_string(a(0), 0)?;
                let engine = self.web_engine().unwrap_or("").to_string();
                let desc = self.class_in_app(&engine, &format!("L{};", class.replace('.', "/")));
                self.log_framework(format!("motor web: {engine}"));
                self.class_object_for(&desc).map(Outcome::ReturnObject)
            })(),
            "resourceId" => Ok(Outcome::ReturnInt(RESOURCES as i32)),
            "application" => {
                let app = self.package_name.as_ref().and_then(|p| self.package_runtimes.get(p)).map_or(0, |r| r.app_handle);
                Ok(Outcome::ReturnObject(app))
            }
            "errorText" => Ok(Outcome::ReturnObject(self.alloc_string(error_text(a(0) as i32)))),
            _ => return None,
        })
    }
}

/// Textos de android.net.http.ErrorStrings, en español.
fn error_text(code: i32) -> &'static str {
    match code {
        0 => "Correcto",
        -2 => "No se ha podido encontrar la URL.",
        -3 => "El esquema de autenticación del sitio web no es compatible.",
        -4 => "No se ha podido autenticar.",
        -5 => "La autenticación mediante el servidor proxy ha fallado.",
        -6 => "No se ha podido conectar con el servidor.",
        -7 => "No se ha podido establecer comunicación con el servidor. Vuelve a intentarlo más tarde.",
        -8 => "Se ha agotado el tiempo de espera de la conexión con el servidor.",
        -9 => "La página contiene demasiados redireccionamientos de servidor.",
        -10 => "El protocolo no es compatible.",
        -11 => "No se ha podido establecer una conexión segura.",
        -12 => "No se ha podido abrir la página porque la URL no es válida.",
        -13 => "No se ha podido acceder al archivo.",
        -14 => "No se ha encontrado el archivo solicitado.",
        -15 => "Se están procesando demasiadas solicitudes. Vuelve a intentarlo más tarde.",
        _ => "Error de red",
    }
}
