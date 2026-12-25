//! Opening a real Android 2.x APK: ZIP container, binary
//! `AndroidManifest.xml`, `resources.arsc`, and `classes.dex` loaded with
//! the existing `asteroid-dex` parser. This is milestone 1 of the
//! graphical-system goal: before Activity/Window/Canvas, the system has
//! to open the package and know what is inside. Nothing here fakes a
//! result: malformed packages are errors with the exact cause.

#[cfg(feature = "fastalloc")]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod codecache;
pub use codecache::set_code_cache;
use asteroid_vm::inflate;
pub mod install;
pub mod layout;
pub mod png;
pub mod res;
pub mod window;
mod android_attrs;

use asteroid_dex::{DexBytes, DexError, DexFile};

pub use asteroid_vm::mapped::file_bytes;
use res::{Element, ResourceTable, StringPool};

#[derive(Debug)]
pub enum ApkError {
    Io(std::io::Error),
    NotZip,
    ZipTruncated(&'static str),
    UnsupportedCompression {
        entry: String,
        method: u16,
    },
    Inflate {
        entry: String,
        source: inflate::InflateError,
    },
    SizeMismatch {
        entry: String,
        expected: usize,
        got: usize,
    },
    MissingEntry(&'static str),
    Res(res::ResError),
    Dex(DexError),
    BadManifest(&'static str),
}

impl std::fmt::Display for ApkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApkError::Io(e) => write!(f, "io error: {e}"),
            ApkError::NotZip => write!(f, "not a ZIP/APK file (no end-of-central-directory)"),
            ApkError::ZipTruncated(w) => write!(f, "zip truncated: {w}"),
            ApkError::UnsupportedCompression { entry, method } => {
                write!(f, "entry {entry}: unsupported compression method {method}")
            }
            ApkError::Inflate { entry, source } => write!(f, "entry {entry}: {source}"),
            ApkError::SizeMismatch {
                entry,
                expected,
                got,
            } => {
                write!(f, "entry {entry}: expected {expected} bytes, got {got}")
            }
            ApkError::MissingEntry(name) => write!(f, "APK has no {name}"),
            ApkError::Res(e) => write!(f, "resources: {e}"),
            ApkError::Dex(e) => write!(f, "classes.dex: {e}"),
            ApkError::BadManifest(why) => write!(f, "bad AndroidManifest.xml: {why}"),
        }
    }
}
impl std::error::Error for ApkError {}
impl From<res::ResError> for ApkError {
    fn from(e: res::ResError) -> Self {
        ApkError::Res(e)
    }
}
impl From<DexError> for ApkError {
    fn from(e: DexError) -> Self {
        ApkError::Dex(e)
    }
}

#[derive(Debug, Clone)]
pub struct ZipEntry {
    pub name: String,
    pub method: u16,
    pub compressed_size: usize,
    pub size: usize,
    local_header_offset: usize,
}

fn zu16(d: &[u8], off: usize) -> Result<u16, ApkError> {
    let b = d.get(off..off + 2).ok_or(ApkError::ZipTruncated("u16"))?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}
fn zu32(d: &[u8], off: usize) -> Result<u32, ApkError> {
    let b = d.get(off..off + 4).ok_or(ApkError::ZipTruncated("u32"))?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Read the ZIP central directory (APKs are plain ZIPs).
pub fn zip_entries(data: &[u8]) -> Result<Vec<ZipEntry>, ApkError> {
    // End of central directory: search the last 64KiB for PK\x05\x06.
    let start = data.len().saturating_sub(65_557);
    let mut eocd = None;
    for i in (start..data.len().saturating_sub(21)).rev() {
        if &data[i..i + 4] == b"PK\x05\x06" {
            eocd = Some(i);
            break;
        }
    }
    let eocd = eocd.ok_or(ApkError::NotZip)?;
    let count = zu16(data, eocd + 10)? as usize;
    let mut pos = zu32(data, eocd + 16)? as usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        if data.get(pos..pos + 4) != Some(b"PK\x01\x02".as_slice()) {
            return Err(ApkError::ZipTruncated("central directory entry signature"));
        }
        let method = zu16(data, pos + 10)?;
        let compressed_size = zu32(data, pos + 20)? as usize;
        let size = zu32(data, pos + 24)? as usize;
        let name_len = zu16(data, pos + 28)? as usize;
        let extra_len = zu16(data, pos + 30)? as usize;
        let comment_len = zu16(data, pos + 32)? as usize;
        let local_header_offset = zu32(data, pos + 42)? as usize;
        let name_bytes = data
            .get(pos + 46..pos + 46 + name_len)
            .ok_or(ApkError::ZipTruncated("entry name"))?;
        entries.push(ZipEntry {
            name: String::from_utf8_lossy(name_bytes).into_owned(),
            method,
            compressed_size,
            size,
            local_header_offset,
        });
        pos += 46 + name_len + extra_len + comment_len;
    }
    Ok(entries)
}

/// Bytes de una entrada: sin comprimir apuntan al propio APK, sin copia.
pub fn zip_bytes(apk: &DexBytes, entry: &ZipEntry) -> Result<DexBytes, ApkError> {
    let data: &[u8] = (**apk).as_ref();
    if entry.method == 0 && entry.compressed_size == entry.size {
        let body = zip_body(data, entry)?;
        return asteroid_dex::slice_bytes(apk, body).ok_or(ApkError::ZipTruncated("entry body"));
    }
    Ok(std::sync::Arc::new(zip_extract(data, entry)?))
}

fn zip_body(data: &[u8], entry: &ZipEntry) -> Result<std::ops::Range<usize>, ApkError> {
    let pos = entry.local_header_offset;
    if data.get(pos..pos + 4) != Some(b"PK\x03\x04".as_slice()) {
        return Err(ApkError::ZipTruncated("local file header signature"));
    }
    let start = pos + 30 + zu16(data, pos + 26)? as usize + zu16(data, pos + 28)? as usize;
    Ok(start..start + entry.compressed_size)
}

/// Extract one entry (stored or deflated), verifying the output size.
pub fn zip_extract(data: &[u8], entry: &ZipEntry) -> Result<Vec<u8>, ApkError> {
    let body = data
        .get(zip_body(data, entry)?)
        .ok_or(ApkError::ZipTruncated("entry body"))?;
    let out = match entry.method {
        0 => body.to_vec(),
        8 => inflate::inflate(body, entry.size).map_err(|source| ApkError::Inflate {
            entry: entry.name.clone(),
            source,
        })?,
        method => {
            return Err(ApkError::UnsupportedCompression {
                entry: entry.name.clone(),
                method,
            })
        }
    };
    if out.len() != entry.size {
        return Err(ApkError::SizeMismatch {
            entry: entry.name.clone(),
            expected: entry.size,
            got: out.len(),
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, Default)]
pub struct ActivityInfo {
    pub name: String,
    pub label: Option<String>,
    pub icon: Option<u32>,
    /// android:theme style resource id, if declared.
    pub theme: Option<u32>,
    /// android:screenOrientation (ActivityInfo.SCREEN_ORIENTATION_*).
    pub orientation: Option<i32>,
    pub is_launcher: bool,
    /// En servicios y receptores: android:enabled, exported y directBootAware.
    pub service_state: Option<asteroid_vm::ServiceState>,
    /// Lo propio de un `<provider>`.
    pub provider: Option<asteroid_vm::ProviderDecl>,
    pub intent_actions: Vec<String>,
    pub intent_categories: Vec<String>,
    pub intent_mime_types: Vec<String>,
    /// <meta-data android:name android:resource> pairs (widget
    /// provider info lives here: android.appwidget.provider).
    pub meta_data: Vec<(String, Option<u32>)>,
    /// Every <meta-data> with its typed value (GET_META_DATA).
    pub meta_values: Vec<(String, asteroid_vm::MetaValue)>,
}

/// `<meta-data>` children of a manifest element, typed like Android's
/// Bundle values (android:value) or a resource id (android:resource).
fn parse_meta(el: &Element, pool: &StringPool) -> Vec<(String, asteroid_vm::MetaValue)> {
    use asteroid_vm::MetaValue;
    let mut out = Vec::new();
    for meta in el.children_named("meta-data") {
        let Some(name) = attr_string(meta, pool, "name") else { continue };
        let v = if let Some(r) = meta.attr("resource").and_then(|a| a.as_reference()) {
            Some(MetaValue::Res(r))
        } else if let Some(a) = meta.attr("value") {
            a.as_bool()
                .map(MetaValue::Bool)
                .or_else(|| a.as_int().map(MetaValue::Int))
                .or_else(|| a.as_float().map(MetaValue::Float))
                .or_else(|| a.as_color().map(|c| MetaValue::Int(c as i32)))
                .or_else(|| a.as_reference().map(MetaValue::Ref))
                .or_else(|| a.as_string(pool).map(MetaValue::Str))
        } else {
            None
        };
        if let Some(v) = v {
            out.push((name, v));
        }
    }
    out
}

#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub package: String,
    /// Identificador en el sistema si no es el paquete (ver vm::spaces).
    pub space_id: Option<String>,
    pub version_code: Option<i32>,
    pub version_name: Option<String>,
    pub min_sdk: Option<i32>,
    pub target_sdk: Option<i32>,
    pub permissions: Vec<String>,
    pub application_label: Option<String>,
    pub application_name: Option<String>,
    /// android:icon resource id of <application>, if declared.
    pub application_icon: Option<u32>,
    /// android:theme style resource id of <application>.
    pub application_theme: Option<u32>,
    /// <meta-data> of <application>.
    pub application_meta: Vec<(String, asteroid_vm::MetaValue)>,
    pub activities: Vec<ActivityInfo>,
    pub services: Vec<ActivityInfo>,
    pub receivers: Vec<ActivityInfo>,
    pub providers: Vec<ActivityInfo>,
    /// `<permission>`: nombre y nivel de protección.
    pub defined_permissions: Vec<(String, u32)>,
}

impl Manifest {
    /// Identificador con el que el sistema conoce a la app.
    pub fn id(&self) -> &str {
        self.space_id.as_deref().unwrap_or(&self.package)
    }
    pub fn launcher_activity(&self) -> Option<&ActivityInfo> {
        self.activities.iter().find(|a| a.is_launcher)
    }
    /// HOME activity (the system launcher entry point: MAIN + HOME,
    /// no LAUNCHER category). Generic: any home-screen app.
    pub fn home_activity(&self) -> Option<&ActivityInfo> {
        self.activities.iter().find(|a| {
            a.intent_actions
                .iter()
                .any(|x| x == "android.intent.action.MAIN")
                && a.intent_categories
                    .iter()
                    .any(|c| c == "android.intent.category.HOME")
        })
    }
    /// Entry activity to run: LAUNCHER if present, else HOME.
    pub fn entry_activity(&self) -> Option<&ActivityInfo> {
        self.launcher_activity().or_else(|| self.home_activity())
    }
    /// Fully qualified class name of an activity (manifest names may be
    /// relative: ".Main" or bare "Main").
    /// Fully qualified Application class name, if the manifest names one.
    pub fn qualified_application(&self) -> Option<String> {
        let name = self.application_name.as_ref()?;
        Some(if let Some(rest) = name.strip_prefix('.') {
            format!("{}.{}", self.package, rest)
        } else if name.contains('.') {
            name.clone()
        } else {
            format!("{}.{}", self.package, name)
        })
    }
    pub fn qualified(&self, activity: &ActivityInfo) -> String {
        if let Some(rest) = activity.name.strip_prefix('.') {
            format!("{}.{}", self.package, rest)
        } else if activity.name.contains('.') {
            activity.name.clone()
        } else {
            format!("{}.{}", self.package, activity.name)
        }
    }
}

fn attr_string(el: &Element, pool: &StringPool, name: &str) -> Option<String> {
    el.attr(name).and_then(|a| {
        a.as_string(pool)
            .or_else(|| a.as_reference().map(|id| format!("@0x{id:08x}")))
    })
}

/// Resuelve los atributos de los componentes que el manifiesto deja en un
/// recurso (`android:enabled="@bool/..."`), como hace Android al instalar.
fn resolve_component_refs(root: &mut Element, arsc: &[u8]) {
    let cfg = res::ResConfig { modern: true, dpi: 160, sdk: 37, night: false, spanish: false };
    for app in root.children.iter_mut().filter(|c| c.name == "application") {
        for part in app.children.iter_mut().filter(|c| matches!(c.name.as_str(), "service" | "receiver" | "provider")) {
            for a in &mut part.attributes {
                if !matches!(a.name.as_str(), "enabled" | "exported" | "directBootAware" | "authorities" | "grantUriPermissions" | "multiprocess" | "initOrder") { continue; }
                let Some(v) = a.as_reference().and_then(|id| res::resolve_value_cfg(arsc, id, &cfg)) else { continue };
                (a.data_type, a.data, a.raw_value) = (v.data_type, v.data, v.string);
            }
        }
    }
}

fn parse_manifest(root: &Element, pool: &StringPool) -> Result<Manifest, ApkError> {
    if root.name != "manifest" {
        return Err(ApkError::BadManifest("root element is not <manifest>"));
    }
    let mut m = Manifest {
        space_id: None,
        package: attr_string(root, pool, "package")
            .ok_or(ApkError::BadManifest("no package attribute"))?,
        version_code: root.attr("versionCode").and_then(|a| a.as_int()),
        version_name: attr_string(root, pool, "versionName"),
        ..Default::default()
    };
    for child in &root.children {
        match child.name.as_str() {
            "uses-sdk" => {
                m.min_sdk = child.attr("minSdkVersion").and_then(|a| a.as_int());
                m.target_sdk = child.attr("targetSdkVersion").and_then(|a| a.as_int());
            }
            "uses-permission" => {
                if let Some(p) = attr_string(child, pool, "name") {
                    m.permissions.push(p);
                }
            }
            "permission" => {
                if let Some(p) = attr_string(child, pool, "name") {
                    m.defined_permissions.push((p, child.attr("protectionLevel").map_or(0, |a| a.data)));
                }
            }
            "application" => {
                m.application_label = attr_string(child, pool, "label");
                m.application_name = attr_string(child, pool, "name");
                m.application_icon = child.attr("icon").and_then(|a| a.as_reference());
                m.application_theme = child.attr("theme").and_then(|a| a.as_reference());
                m.application_meta = parse_meta(child, pool);
                for act in child.children_named("activity") {
                    let Some(name) = attr_string(act, pool, "name") else {
                        continue;
                    };
                    let mut info = ActivityInfo {
                        name,
                        label: attr_string(act, pool, "label"),
                        icon: act.attr("icon").and_then(|a| a.as_reference()),
                        theme: act.attr("theme").and_then(|a| a.as_reference()),
                        ..Default::default()
                    };
                    for filter in act.children_named("intent-filter") {
                        for action in filter.children_named("action") {
                            if let Some(v) = attr_string(action, pool, "name") {
                                info.intent_actions.push(v);
                            }
                        }
                        for cat in filter.children_named("category") {
                            if let Some(v) = attr_string(cat, pool, "name") {
                                info.intent_categories.push(v);
                            }
                        }
                        for data in filter.children_named("data") {
                            if let Some(v) = attr_string(data, pool, "mimeType") {
                                info.intent_mime_types.push(v);
                            }
                        }
                    }
                    info.is_launcher = info
                        .intent_actions
                        .iter()
                        .any(|a| a == "android.intent.action.MAIN")
                        && info
                            .intent_categories
                            .iter()
                            .any(|c| c == "android.intent.category.LAUNCHER");
                    info.orientation = act.attr("screenOrientation").and_then(|a| a.as_int());
                    info.meta_values = parse_meta(act, pool);
                    m.activities.push(info);
                }
                // Un alias es otra entrada a una actividad que ya existe: suma
                // sus filtros, y su nombre e icono si es la del escritorio.
                for act in child.children_named("activity-alias") {
                    let Some(target) = attr_string(act, pool, "targetActivity") else { continue };
                    if act.attr("enabled").and_then(|a| a.as_bool()) == Some(false) { continue }
                    let mut info = ActivityInfo::default();
                    for filter in act.children_named("intent-filter") {
                        for action in filter.children_named("action") {
                            if let Some(v) = attr_string(action, pool, "name") {
                                info.intent_actions.push(v);
                            }
                        }
                        for cat in filter.children_named("category") {
                            if let Some(v) = attr_string(cat, pool, "name") {
                                info.intent_categories.push(v);
                            }
                        }
                        for data in filter.children_named("data") {
                            if let Some(v) = attr_string(data, pool, "mimeType") {
                                info.intent_mime_types.push(v);
                            }
                        }
                    }
                    info.is_launcher = info
                        .intent_actions
                        .iter()
                        .any(|a| a == "android.intent.action.MAIN")
                        && info
                            .intent_categories
                            .iter()
                            .any(|c| c == "android.intent.category.LAUNCHER");
                    let full = |n: &str| if n.starts_with('.') { format!("{}{n}", m.package) } else { n.to_string() };
                    let target = full(&target);
                    let Some(at) = m.activities.iter().position(|a| full(&a.name) == target) else { continue };
                    let real = &mut m.activities[at];
                    if info.is_launcher && !real.is_launcher {
                        real.is_launcher = true;
                        real.label = attr_string(act, pool, "label").or(real.label.take());
                        real.icon = act.attr("icon").and_then(|a| a.as_reference()).or(real.icon);
                    }
                    real.intent_actions.extend(info.intent_actions);
                    real.intent_categories.extend(info.intent_categories);
                    real.intent_mime_types.extend(info.intent_mime_types);
                }
                for svc in child.children_named("service") {
                    let Some(name) = attr_string(svc, pool, "name") else {
                        continue;
                    };
                    let mut info = ActivityInfo {
                        name,
                        label: attr_string(svc, pool, "label"),
                        ..Default::default()
                    };
                    for filter in svc.children_named("intent-filter") {
                        for action in filter.children_named("action") {
                            if let Some(v) = attr_string(action, pool, "name") {
                                info.intent_actions.push(v);
                            }
                        }
                        for cat in filter.children_named("category") {
                            if let Some(v) = attr_string(cat, pool, "name") {
                                info.intent_categories.push(v);
                            }
                        }
                    }
                    info.meta_values = parse_meta(svc, pool);
                    let flag = |n: &str| svc.attr(n).and_then(|a| a.as_bool());
                    info.service_state = Some(asteroid_vm::ServiceState {
                        enabled: flag("enabled").unwrap_or(true),
                        // Sin decirlo, solo es público si atiende a alguna acción.
                        exported: flag("exported").unwrap_or(!info.intent_actions.is_empty()),
                        direct_boot: flag("directBootAware").unwrap_or(false),
                    });
                    m.services.push(info);
                }
                for prov in child.children_named("provider") {
                    let Some(name) = attr_string(prov, pool, "name") else { continue };
                    let flag = |n: &str| prov.attr(n).and_then(|a| a.as_bool());
                    let state = asteroid_vm::ServiceState {
                        enabled: flag("enabled").unwrap_or(true),
                        // Desde Android 4.2 es privado si no dice otra cosa.
                        exported: flag("exported").unwrap_or(m.target_sdk.is_some_and(|v| v < 17)),
                        direct_boot: flag("directBootAware").unwrap_or(false),
                    };
                    let all = attr_string(prov, pool, "permission");
                    m.providers.push(ActivityInfo {
                        name,
                        meta_values: parse_meta(prov, pool),
                        service_state: Some(state),
                        provider: Some(asteroid_vm::ProviderDecl {
                            descriptor: String::new(),
                            authorities: attr_string(prov, pool, "authorities").unwrap_or_default().split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
                            state,
                            read: attr_string(prov, pool, "readPermission").or_else(|| all.clone()),
                            write: attr_string(prov, pool, "writePermission").or(all),
                            grants: flag("grantUriPermissions").unwrap_or(false),
                            multiprocess: flag("multiprocess").unwrap_or(false),
                            init_order: prov.attr("initOrder").and_then(|a| a.as_int()).unwrap_or(0),
                        }),
                        ..Default::default()
                    });
                }
                for recv in child.children_named("receiver") {
                    let Some(name) = attr_string(recv, pool, "name") else {
                        continue;
                    };
                    let mut info = ActivityInfo {
                        name,
                        label: attr_string(recv, pool, "label"),
                        icon: recv.attr("icon").and_then(|a| a.as_reference()),
                        ..Default::default()
                    };
                    for filter in recv.children_named("intent-filter") {
                        for action in filter.children_named("action") {
                            if let Some(v) = attr_string(action, pool, "name") {
                                info.intent_actions.push(v);
                            }
                        }
                        for cat in filter.children_named("category") {
                            if let Some(v) = attr_string(cat, pool, "name") {
                                info.intent_categories.push(v);
                            }
                        }
                    }
                    for meta in recv.children_named("meta-data") {
                        if let Some(name) = attr_string(meta, pool, "name") {
                            info.meta_data.push((
                                name,
                                meta.attr("resource").and_then(|a| a.as_reference()),
                            ));
                        }
                    }
                    info.meta_values = parse_meta(recv, pool);
                    let flag = |n: &str| recv.attr(n).and_then(|a| a.as_bool());
                    info.service_state = Some(asteroid_vm::ServiceState {
                        enabled: flag("enabled").unwrap_or(true),
                        exported: flag("exported").unwrap_or(!info.intent_actions.is_empty()),
                        direct_boot: flag("directBootAware").unwrap_or(false),
                    });
                    m.receivers.push(info);
                }
            }
            _ => {}
        }
    }
    Ok(m)
}

/// An opened APK: manifest, resources summary, and the parsed DEX.
pub struct Apk {
    /// Owned copy of the APK bytes (entries are extracted on demand).
    pub data: DexBytes,
    pub entries: std::sync::Arc<Vec<ZipEntry>>,
    pub manifest: Manifest,
    pub arsc_bytes: Option<DexBytes>,
    pub dex: DexFile,
    /// Multidex: classes2.dex, classes3.dex, ... (modern apps).
    pub extra_dexes: Vec<DexFile>,
    pub dex_bytes_len: usize,
}

impl std::fmt::Debug for Apk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Apk({}, {} entradas)", self.manifest.package, self.entries.len())
    }
}

impl Apk {
    pub fn open(data: &[u8]) -> Result<Apk, ApkError> {
        Self::open_inner(std::sync::Arc::new(data.to_vec()), true, None)
    }

    /// Manifest + resources only, without parsing classes.dex.
    /// Boot installs package metadata (label, icon, activities)
    /// from this so the Launcher is interactive immediately; the
    /// full DEX is parsed later, off the main thread, before the
    /// package runtime is registered. `dex` is an empty
    /// placeholder and must not be loaded into a VM.
    pub fn open_metadata(data: &[u8]) -> Result<Apk, ApkError> {
        Self::open_inner(std::sync::Arc::new(data.to_vec()), false, None)
    }

    /// Como `open_metadata`, sin cargar el fichero entero en memoria.
    pub fn open_metadata_path(path: &std::path::Path) -> Result<Apk, ApkError> {
        Self::open_inner(file_bytes(path).map_err(ApkError::Io)?, false, None)
    }

    /// Tabla de recursos decodificada (para herramientas).
    pub fn resource_table(&self) -> Option<ResourceTable> {
        res::parse_arsc((**self.arsc_bytes.as_ref()?).as_ref()).ok()
    }

    fn open_inner(bytes: DexBytes, parse_dex: bool, cache: Option<codecache::CodeCache>) -> Result<Apk, ApkError> {
        let data: &[u8] = (*bytes).as_ref();
        let entries = zip_entries(data)?;
        let find = |name: &str| entries.iter().find(|e| e.name == name);

        let manifest_entry =
            find("AndroidManifest.xml").ok_or(ApkError::MissingEntry("AndroidManifest.xml"))?;
        let manifest_bytes = zip_extract(data, manifest_entry)?;
        let (mut root, pool) = res::parse_axml(&manifest_bytes)?;
        let arsc_bytes = find("resources.arsc").map(|e| zip_bytes(&bytes, e)).transpose()?;
        // Los APK de Android 2 siguen como siempre.
        let target = root.children_named("uses-sdk").next().and_then(|s| s.attr("targetSdkVersion")).and_then(|a| a.as_int());
        if let (Some(arsc), true) = (&arsc_bytes, target.is_some_and(|v| v >= 23)) { resolve_component_refs(&mut root, (**arsc).as_ref()); }
        let manifest = parse_manifest(&root, &pool)?;


        // Una app solo nativa (hasCode="false") no lleva DEX.
        let native_only = entries.iter().any(|e| e.name.starts_with("lib/") && e.name.ends_with(".so"));
        let dex_entry = match find("classes.dex") {
            None if !native_only => return Err(ApkError::MissingEntry("classes.dex")),
            e => e,
        };
        let dex_size = dex_entry.map_or(0, |e| e.size);
        let (dex, dex_bytes_len, extra_dexes) = if let (true, Some(dex_entry)) = (parse_dex, dex_entry) {
            let mut parts = vec![dex_entry];
            parts.extend((2..=99).map_while(|n| find(&format!("classes{n}.dex"))));
            let kept = |e: &ZipEntry| cache.as_ref().filter(|_| e.method != 0).and_then(|c| c.get(&e.name, e.size));
            // Cada DEX se descomprime en su hilo, de cuatro en cuatro.
            let mut dexes = Vec::with_capacity(parts.len());
            let mut fresh = Vec::new();
            for group in parts.chunks(4) {
                let opened: Vec<Result<(DexFile, Option<(String, DexBytes)>), ApkError>> = std::thread::scope(|scope| {
                    let jobs: Vec<_> = group.iter()
                        .map(|e| scope.spawn(|| {
                            if let Some(dex) = kept(e).and_then(|b| DexFile::open(b).ok()) { return Ok((dex, None)); }
                            let code = zip_bytes(&bytes, e)?;
                            let new = (e.method != 0).then(|| (e.name.clone(), code.clone()));
                            Ok((DexFile::open(code)?, new))
                        }))
                        .collect();
                    jobs.into_iter()
                        .map(|j| j.join().unwrap_or(Err(ApkError::ZipTruncated("DEX dañado"))))
                        .collect()
                });
                for one in opened {
                    let (dex, new) = one?;
                    dexes.push(dex);
                    fresh.extend(new);
                }
            }
            if let Some(c) = cache.filter(|_| !fresh.is_empty()) { c.put(fresh); }
            let first = dexes.remove(0);
            (first, dex_size, dexes)
        } else {
            (DexFile::empty(), dex_size, Vec::new())
        };

        Ok(Apk {
            entries: std::sync::Arc::new(entries),
            manifest,
            arsc_bytes,
            dex_bytes_len,
            dex,
            extra_dexes,
            data: bytes,
        })
    }

    pub fn open_path(path: &std::path::Path) -> Result<Apk, ApkError> {
        Self::open_inner(file_bytes(path).map_err(ApkError::Io)?, true, codecache::CodeCache::for_apk(path))
    }

    /// Extract any entry by name (layout, drawable, asset...).
    pub fn entry_bytes(&self, name: &str) -> Option<Vec<u8>> {
        let entry = self.entries.iter().find(|e| e.name == name)?;
        zip_extract((*self.data).as_ref(), entry).ok()
    }

    /// Resolve a string resource id (e.g. an application label reference).
    pub fn resolve_string(&self, res_id: u32) -> Option<String> {
        self.arsc_bytes
            .as_ref()
            .and_then(|bytes| res::resolve_string_in((**bytes).as_ref(), res_id))
    }

    /// Real launcher icon pixels: application android:icon (or the
    /// launcher activity's), resolved through resources.arsc and
    /// decoded (PNG/nine-patch/XML drawable). None if undeclared or
    /// undecodable; never invented art.
    pub fn icon_image(&self) -> Option<asteroid_vm::gui::GuiImage> {
        self.icon_image_for_density(1.0)
    }

    /// Resolve the icon for the display before decoding, so a native
    /// xhdpi icon is never reduced to mdpi and enlarged again.
    pub fn icon_image_for_density(&self, density: f32) -> Option<asteroid_vm::gui::GuiImage> {
        if let Some(own) = crate::install::own_icon(self, density) { return Some(own); }
        let res_id = self.manifest.application_icon
            .or_else(|| self.manifest.launcher_activity().and_then(|a| a.icon))
            .or_else(|| self.manifest.home_activity().and_then(|a| a.icon))?;
        crate::layout::ApkResources::from_apk(self).launcher_icon(res_id, density)
    }

    /// True when the launcher icon is modern (adaptive, vector, WebP)
    /// and old launchers need the converted classic bitmap.
    pub fn icon_is_modern(&self, density: f32) -> bool {
        let Some(res_id) = self.manifest.application_icon
            .or_else(|| self.manifest.launcher_activity().and_then(|a| a.icon))
            .or_else(|| self.manifest.home_activity().and_then(|a| a.icon)) else { return false };
        crate::layout::ApkResources::from_apk(self).launcher_icon_is_modern(res_id, density)
    }

    /// AppWidget providers declared in the manifest, with sizes
    /// and initial layout from each appwidget-provider XML.
    pub fn widget_providers(&self) -> Vec<asteroid_vm::WidgetProvider> {
        use asteroid_vm::gui::ResourceProvider;
        let resources = crate::layout::ApkResources::from_apk(self);
        let mut out = Vec::new();
        for recv in &self.manifest.receivers {
            if !recv.intent_actions.iter().any(|a| a == "android.appwidget.action.APPWIDGET_UPDATE") {
                continue;
            }
            let Some((_, Some(info_id))) = recv.meta_data.iter().find(|(n, _)| n == "android.appwidget.provider") else {
                continue;
            };
            let mut provider = asteroid_vm::WidgetProvider {
                class_name: self.manifest.qualified(recv),
                label: recv.label.clone()
                    .and_then(|l| l.strip_prefix("@0x").and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(|id| self.resolve_string(id)).or(Some(l)))
                    .unwrap_or_else(|| self.manifest.package.clone()),
                min_width: 0,
                min_height: 0,
                initial_layout: 0,
            };
            for ev in resources.xml_events(*info_id) {
                if ev.event_type != 2 { continue; }
                for (_, name, value, _ty, data, _res) in &ev.attributes {
                    match name.as_str() {
                        "minWidth" => provider.min_width = value.parse().unwrap_or(*data as i32),
                        "minHeight" => provider.min_height = value.parse().unwrap_or(*data as i32),
                        "initialLayout" => provider.initial_layout = *data,
                        _ => {}
                    }
                }
            }
            out.push(provider);
        }
        out
    }

    /// Servicios que gestionan cuentas, según su XML `account-authenticator`.
    pub fn authenticators(&self) -> Vec<asteroid_vm::accounts17::Authenticator> {
        use asteroid_vm::{accounts17::AUTHENTICATOR, gui::ResourceProvider, MetaValue};
        let mut out = Vec::new();
        for s in &self.manifest.services {
            let Some(xml) = s.meta_values.iter().find_map(|(n, v)| match v {
                MetaValue::Res(id) if n == AUTHENTICATOR => Some(*id),
                _ => None,
            }) else { continue };
            let mut a = asteroid_vm::accounts17::Authenticator { service: self.manifest.qualified(s), ..Default::default() };
            a.custom_tokens = s.meta_values.iter().any(|(n, v)| n == "android.accounts.AccountAuthenticator.customTokens"
                && matches!(v, MetaValue::Int(1) | MetaValue::Bool(true)));
            for ev in crate::layout::ApkResources::from_apk(self).xml_events(xml) {
                if ev.event_type != 2 { continue; }
                for (_, name, value, ty, data, _res) in &ev.attributes {
                    match name.as_str() {
                        "accountType" => a.account_type = if *ty == 1 { self.resolve_string(*data).unwrap_or_default() } else { value.clone() },
                        "label" => a.label = *data,
                        "icon" => a.icon = *data,
                        "smallIcon" => a.small_icon = *data,
                        "accountPreferences" => a.preferences = *data,
                        "customTokens" => a.custom_tokens |= *data != 0,
                        _ => {}
                    }
                }
            }
            if !a.account_type.is_empty() { out.push(a); }
        }
        out
    }

    /// Is the launcher activity's class actually defined in classes.dex?
    pub fn launcher_class_in_dex(&self) -> Option<bool> {
        let activity = self.manifest.launcher_activity()?;
        let qualified = self.manifest.qualified(activity);
        let descriptor = format!("L{};", qualified.replace('.', "/"));
        Some(
            (0..self.dex.classes.len())
                .any(|n| self.dex.peek_class_head(n).is_some_and(|(c, _)| c == descriptor)),
        )
    }
}
