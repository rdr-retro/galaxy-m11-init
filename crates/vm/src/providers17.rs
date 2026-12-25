//! Proveedores de contenido de Android 17: los `<provider>` del manifiesto,
//! creados la primera vez que alguien los usa, con sus permisos, y los
//! observadores de `ContentResolver`.
use crate::*;

const PROVIDER: &str = "Landroid/content/ContentProvider;";
const CLIENT: &str = "Landroid/content/ContentProviderClient;";
const RESOLVER: &str = "Landroid/content/ContentResolver;";
const OBSERVER: &str = "Landroid/database/ContentObserver;";
const CHANGE: &str = "Landroid/database/ContentObserver$NotificationRunnable;";
const IDENTITY: &str = "Landroid/content/ContentProvider$CallingIdentity;";
const INFO: &str = "Landroid/content/pm/ProviderInfo;";
const COMPONENT: &str = "Landroid/content/pm/ComponentInfo;";
const ITEM: &str = "Landroid/content/pm/PackageItemInfo;";
const CONTEXT: &str = "Landroid/content/Context;";
const HANDLER: &str = "Landroid/os/Handler;";
const URI: &str = "Landroid/net/Uri;";
const STR: &str = "Ljava/lang/String;";
const Q_BUNDLE: &str = "(Landroid/net/Uri;[Ljava/lang/String;Landroid/os/Bundle;Landroid/os/CancellationSignal;)Landroid/database/Cursor;";
const Q_SIGNAL: &str = "(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;Landroid/os/CancellationSignal;)Landroid/database/Cursor;";
const Q_PLAIN: &str = "(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;";
const INSERT: &str = "(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;";
const INSERT_X: &str = "(Landroid/net/Uri;Landroid/content/ContentValues;Landroid/os/Bundle;)Landroid/net/Uri;";
const DELETE: &str = "(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I";
const DELETE_X: &str = "(Landroid/net/Uri;Landroid/os/Bundle;)I";
const UPDATE: &str = "(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I";
const UPDATE_X: &str = "(Landroid/net/Uri;Landroid/content/ContentValues;Landroid/os/Bundle;)I";
const BULK: &str = "(Landroid/net/Uri;[Landroid/content/ContentValues;)I";
const CALL: &str = "(Ljava/lang/String;Ljava/lang/String;Landroid/os/Bundle;)Landroid/os/Bundle;";
const CALL_AUTH: &str = "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Landroid/os/Bundle;)Landroid/os/Bundle;";
const CALL_URI: &str = "(Landroid/net/Uri;Ljava/lang/String;Ljava/lang/String;Landroid/os/Bundle;)Landroid/os/Bundle;";
const OPEN: &str = "(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;";
const OPEN_SIGNAL: &str = "(Landroid/net/Uri;Ljava/lang/String;Landroid/os/CancellationSignal;)Landroid/os/ParcelFileDescriptor;";
const TYPE: &str = "(Landroid/net/Uri;)Ljava/lang/String;";
const SQL_ARGS: [&str; 3] = ["android:query-arg-sql-selection", "android:query-arg-sql-selection-args", "android:query-arg-sql-sort-order"];
/// Los que atiende el propio sistema (`provider_query`).
const BUILT_IN: [&str; 4] = ["settings", "media", "com.android.contacts", "com.android.launcher"];
/// Permisos del sistema que una app consigue con solo pedirlos o que concede
/// el usuario. Los demás son de la plataforma: aquí nadie los tiene.
const APP_PERMISSIONS: [&str; 15] = ["CAMERA", "READ_CONTACTS", "WRITE_CONTACTS", "READ_CALENDAR", "WRITE_CALENDAR", "READ_CALL_LOG", "WRITE_CALL_LOG", "READ_SMS",
    "SEND_SMS", "INTERNET", "READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE", "READ_MEDIA_IMAGES", "READ_MEDIA_VIDEO", "READ_MEDIA_AUDIO"];

/// Un `<provider>` del manifiesto.
#[derive(Debug, Clone, Default)]
pub struct ProviderDecl {
    pub descriptor: String,
    pub authorities: Vec<String>,
    pub state: ServiceState,
    pub read: Option<String>,
    pub write: Option<String>,
    pub grants: bool,
    pub multiprocess: bool,
    pub init_order: i32,
}

/// Proveedor ya creado; `ready` cuando ha terminado su `onCreate`.
pub(crate) struct Running { pub handle: u32, ready: bool, thread: u32 }

/// `ContentResolver.registerContentObserver`.
pub(crate) struct Observing { uri: Vec<String>, below: bool, pub observer: u32 }

/// Autoridad y tramos de una `content://`.
fn uri_parts(uri: &str) -> Vec<String> {
    let rest = uri.strip_prefix("content://").unwrap_or("");
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    rest.split('/').filter(|s| !s.is_empty()).enumerate()
        .map(|(i, s)| if i == 0 { s.rsplit('@').next().unwrap_or(s).to_string() } else { s.to_string() }).collect()
}

/// A quién avisa un cambio: al mismo sitio, a quien mire desde arriba si lo
/// ha pedido, y a todo lo que cuelgue de lo que ha cambiado.
fn watches(seen: &[String], below: bool, changed: &[String]) -> bool {
    seen == changed || below && changed.starts_with(seen) || seen.starts_with(changed)
}

impl Vm {
    pub(crate) fn register_providers17(&mut self) {
        let none = "()V";
        let shared = [("query", Q_PLAIN), ("query", Q_SIGNAL), ("query", Q_BUNDLE), ("getType", TYPE), ("insert", INSERT), ("insert", INSERT_X), ("bulkInsert", BULK),
            ("delete", DELETE), ("delete", DELETE_X), ("update", UPDATE), ("update", UPDATE_X), ("call", CALL_AUTH)];
        let own: [(&str, &[(&str, &str)]); 6] = [
            (PROVIDER, &[("<init>", none), ("onCreate", "()Z"), ("getContext", "()Landroid/content/Context;"), ("requireContext", "()Landroid/content/Context;"),
                ("attachInfo", "(Landroid/content/Context;Landroid/content/pm/ProviderInfo;)V"), ("getCallingPackage", "()Ljava/lang/String;"),
                ("getCallingPackageUnchecked", "()Ljava/lang/String;"), ("getCallingAttributionTag", "()Ljava/lang/String;"),
                ("clearCallingIdentity", "()Landroid/content/ContentProvider$CallingIdentity;"), ("restoreCallingIdentity", "(Landroid/content/ContentProvider$CallingIdentity;)V"),
                ("getReadPermission", "()Ljava/lang/String;"), ("getWritePermission", "()Ljava/lang/String;"), ("setReadPermission", "(Ljava/lang/String;)V"),
                ("setWritePermission", "(Ljava/lang/String;)V"), ("call", CALL), ("openFile", OPEN), ("openFile", OPEN_SIGNAL), ("shutdown", none), ("onLowMemory", none),
                ("onTrimMemory", "(I)V"), ("onConfigurationChanged", "(Landroid/content/res/Configuration;)V"), ("isTemporary", "()Z"),
                ("canonicalize", "(Landroid/net/Uri;)Landroid/net/Uri;"), ("uncanonicalize", "(Landroid/net/Uri;)Landroid/net/Uri;"),
                ("refresh", "(Landroid/net/Uri;Landroid/os/Bundle;Landroid/os/CancellationSignal;)Z")]),
            (CLIENT, &[("call", CALL), ("openFile", OPEN), ("openFile", OPEN_SIGNAL), ("close", none), ("release", "()Z")]),
            (RESOLVER, &[("call", CALL_URI), ("openFileDescriptor", OPEN), ("openFileDescriptor", OPEN_SIGNAL), ("notifyChange", "(Landroid/net/Uri;Landroid/database/ContentObserver;Z)V"),
                ("notifyChange", "(Landroid/net/Uri;Landroid/database/ContentObserver;I)V"), ("notifyChange", "(Ljava/util/Collection;Landroid/database/ContentObserver;I)V")]),
            (OBSERVER, &[("<init>", "(Landroid/os/Handler;)V"), ("onChange", "(Z)V"), ("onChange", "(ZLandroid/net/Uri;)V"), ("onChange", "(ZLandroid/net/Uri;I)V"),
                ("deliverSelfNotifications", "()Z"), ("dispatchChange", "(Z)V"), ("dispatchChange", "(ZLandroid/net/Uri;)V"), ("dispatchChange", "(ZLandroid/net/Uri;I)V")]),
            (CHANGE, &[("run", none)]),
            (IDENTITY, &[]),
        ];
        for (class, methods) in own {
            let shared = if matches!(class, PROVIDER | CLIENT | RESOLVER) { &shared[..] } else { &[] };
            let info = self.classes.entry(class.into()).or_insert_with(|| ClassInfo {
                descriptor: class.into(), superclass: Some("Ljava/lang/Object;".into()), static_fields: vec![], instance_fields: vec![], methods: vec![],
            });
            for (n, s) in methods.iter().chain(shared) {
                if info.methods.iter().any(|m| m.name == *n && m.signature == *s) { continue; }
                info.methods.push(MethodInfo { name: (*n).into(), access_flags: 1, signature: (*s).into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) });
            }
        }
    }

    /// Proveedores y permisos (pedidos y definidos, con su nivel) de un paquete.
    pub fn set_providers(&mut self, package: &str, list: Vec<ProviderDecl>, asks: &[String], defines: Vec<(String, u32)>) {
        self.providers.retain(|(p, _), _| p != package);
        self.provider_decls.insert(package.to_string(), list);
        self.package_permissions.insert(package.to_string(), (asks.iter().cloned().collect(), defines));
    }

    /// ¿Tiene `package` este permiso? Los de firma, solo con la misma firma
    /// que la app que lo define.
    pub(crate) fn holds_permission(&mut self, package: &str, permission: &str) -> bool {
        if !self.package_permissions.get(package).is_some_and(|(asks, _)| asks.contains(permission)) { return false; }
        let definer = self.package_permissions.iter()
            .find_map(|(p, (_, defs))| defs.iter().find(|(n, _)| n == permission).map(|(_, level)| (p.clone(), *level)));
        match definer {
            Some((owner, level)) => level & 0xf < 2 || owner == package || self.check_signatures(&owner, package) == 0,
            None => permission.strip_prefix("android.permission.").is_some_and(|n| APP_PERMISSIONS.contains(&n)),
        }
    }

    pub(crate) fn find_provider(&self, authority: &str) -> Option<(String, ProviderDecl)> {
        let authority = authority.rsplit('@').next().unwrap_or("");
        self.packages_by_space().into_iter()
            .filter(|p| self.package_runtimes[*p].profile == ApiProfile::Android17)
            .find_map(|p| self.provider_decls.get(p)?.iter().find(|d| d.state.enabled && d.authorities.iter().any(|a| a == authority)).map(|d| (p.clone(), d.clone())))
    }

    /// `ProviderInfo` de un proveedor del manifiesto.
    pub(crate) fn provider_info(&mut self, package: &str, d: &ProviderDecl, flags: u32) -> Result<u32, VmError> {
        let h = self.alloc_object(INFO)?;
        let mark = self.local_roots.len();
        self.local_roots.push(h);
        let r = (|| {
            let class = plain_name(&d.descriptor);
            for (owner, field, text) in [(ITEM, "name", Some(class.clone())), (ITEM, "packageName", Some(package.to_string())), (COMPONENT, "name", Some(class.clone())),
                (COMPONENT, "packageName", Some(package.to_string())), (INFO, "authority", Some(d.authorities.join(";"))), (INFO, "readPermission", d.read.clone()), (INFO, "writePermission", d.write.clone())] {
                let v = text.map_or(0, |t| self.alloc_string(&t));
                self.set_obj_field(h, owner, field, STR, v);
            }
            let app = self.make_application_info(package)?;
            self.set_obj_field(h, COMPONENT, "applicationInfo", "Landroid/content/pm/ApplicationInfo;", app);
            for (owner, field, on) in [(COMPONENT, "enabled", d.state.enabled), (COMPONENT, "exported", d.state.exported), (COMPONENT, "directBootAware", d.state.direct_boot),
                (INFO, "grantUriPermissions", d.grants), (INFO, "multiprocess", d.multiprocess)] {
                self.set_obj_field(h, owner, field, "Z", u32::from(on));
            }
            self.set_obj_field(h, INFO, "initOrder", "I", d.init_order as u32);
            if flags & 0x80 != 0 {
                if let Some(b) = self.meta_bundle(package, &class)? { self.set_obj_field(h, ITEM, "metaData", "Landroid/os/Bundle;", b); }
            }
            Ok(h)
        })();
        self.local_roots.truncate(mark);
        r
    }

    /// El proveedor, creado si hacía falta. Los demás hilos esperan a que
    /// termine su `onCreate`; el que lo crea puede volver a entrar.
    fn ensure_provider(&mut self, package: &str, d: &ProviderDecl) -> Result<u32, VmError> {
        let key = (package.to_string(), d.descriptor.clone());
        if self.providers.get(&key).is_some_and(|r| !r.ready && r.thread != self.monitor_tid) {
            self.blocking_wait(None, |vm| vm.providers.get(&key).is_none_or(|r| r.ready));
        }
        if let Some(r) = self.providers.get(&key) { return Ok(r.handle); }
        let caller = self.binder_caller.take();
        let r = self.as_package(package, |vm| {
            let app = vm.ensure_application(package)?;
            // Crear la aplicación puede haber creado ya el proveedor.
            if let Some(r) = vm.providers.get(&key) { return Ok(r.handle); }
            let h = vm.alloc_object(&vm.class_in_app(package, &d.descriptor))?;
            vm.providers.insert(key.clone(), Running { handle: h, ready: false, thread: vm.monitor_tid });
            let made = (|| {
                vm.call_instance(h, "<init>", "()V", &[h])?;
                let info = vm.provider_info(package, d, 0x80)?;
                vm.call_instance(h, "attachInfo", "(Landroid/content/Context;Landroid/content/pm/ProviderInfo;)V", &[h, app, info])
            })();
            match made {
                Ok(_) => { vm.providers.get_mut(&key).into_iter().for_each(|r| r.ready = true); }
                Err(e) => { vm.providers.remove(&key); return Err(e); }
            }
            vm.log_framework(format!("ActivityManager: proveedor {} de {package} creado", d.descriptor));
            Ok(h)
        });
        self.binder_caller = caller;
        r
    }

    /// Llama a un proveedor como su app, sabiendo él quién le llama. `write`:
    /// el permiso que hace falta, si hace falta alguno.
    fn call_provider(&mut self, package: &str, d: &ProviderDecl, write: Option<bool>, name: &str, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let me = self.package_name.clone().unwrap_or_default();
        if me != package {
            let need = write.and_then(|w| if w { d.write.clone() } else { d.read.clone() });
            let denied = if !d.state.exported { Some("that is not exported from its application".to_string()) }
                else { need.filter(|p| !self.holds_permission(&me, p)).map(|p| format!("requires {p}")) };
            if let Some(why) = denied {
                return Err(VmError::Throw("Ljava/lang/SecurityException;".into(), format!("Permission Denial: opening provider {} from {me}: {why}", plain_name(&d.descriptor))));
            }
        }
        let h = self.ensure_provider(package, d)?;
        let before = std::mem::replace(&mut self.binder_caller, Some(me));
        let full: Vec<u32> = std::iter::once(h).chain(args.iter().copied()).collect();
        let r = self.as_package(package, |vm| vm.call_instance(h, name, sig, &full));
        self.binder_caller = before;
        r
    }

    fn uri_text(&self, uri: u32) -> String {
        self.string_value(self.obj_field(uri, URI, "mUri", STR)).unwrap_or("").to_string()
    }

    /// Selección, argumentos y orden SQL dentro de un Bundle, y al revés.
    fn sql_bundle(&mut self, values: [u32; 3]) -> Result<u32, VmError> {
        const BUNDLE: &str = "Landroid/os/Bundle;";
        let b = self.alloc_object(BUNDLE)?;
        self.local_roots.push(b);
        self.call_instance(b, "<init>", "()V", &[b])?;
        for (i, (key, v)) in SQL_ARGS.iter().zip(values).enumerate().filter(|(_, (_, v))| *v != 0) {
            let k = self.alloc_string(key);
            let (n, s) = if i == 1 { ("putStringArray", "(Ljava/lang/String;[Ljava/lang/String;)V") } else { ("putString", "(Ljava/lang/String;Ljava/lang/String;)V") };
            self.call_instance(b, n, s, &[b, k, v])?;
        }
        Ok(b)
    }

    fn sql_args(&mut self, bundle: u32) -> Result<[u32; 3], VmError> {
        let mut out = [0; 3];
        if bundle == 0 { return Ok(out); }
        for (i, key) in SQL_ARGS.iter().enumerate() {
            let k = self.alloc_string(key);
            let (n, s) = if i == 1 { ("getStringArray", "(Ljava/lang/String;)[Ljava/lang/String;") } else { ("getString", "(Ljava/lang/String;)Ljava/lang/String;") };
            if let Outcome::ReturnObject(v) = self.call_instance(bundle, n, s, &[bundle, k])? { self.local_roots.push(v); out[i] = v; }
        }
        Ok(out)
    }

    /// None: no es cosa de los proveedores del manifiesto.
    pub(crate) fn providers17_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let mark = self.local_roots.len();
        let r = match declaring {
            PROVIDER => self.provider_base(recv, args, sig, name),
            CLIENT | RESOLVER => self.resolver_call(declaring, recv, args, sig, name),
            OBSERVER | CHANGE => self.observer_call(declaring, recv, args, sig, name),
            _ => Ok(None),
        };
        self.local_roots.truncate(mark);
        r.transpose()
    }

    fn resolver_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if name.starts_with("acquire") && name.ends_with("ContentProviderClient") {
            let authority = if sig.starts_with("(Landroid/net/Uri;") { uri_parts(&self.uri_text(a(1))).first().cloned().unwrap_or_default() } else { self.string_value(a(1)).unwrap_or("").to_string() };
            if self.find_provider(&authority).is_none() && !BUILT_IN.iter().any(|b| authority.starts_with(b)) {
                self.log_framework(format!("ContentResolver: nadie ofrece {authority}"));
                return Ok(Some(Outcome::ReturnObject(0)));
            }
            let h = self.alloc_object(CLIENT)?;
            self.local_roots.push(h);
            let s = self.alloc_string(&authority);
            self.set_obj_field(h, CLIENT, "a2:authority", STR, s);
            return Ok(Some(Outcome::ReturnObject(h)));
        }
        match name {
            "registerContentObserver" => {
                if a(1) == 0 || a(3) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                let uri = uri_parts(&self.uri_text(a(1)));
                self.stamp_owner(a(3));
                self.observers.push(Observing { uri, below: a(2) != 0, observer: a(3) });
                return Ok(Some(Outcome::ReturnVoid));
            }
            "unregisterContentObserver" => { self.observers.retain(|o| o.observer != a(1)); return Ok(Some(Outcome::ReturnVoid)); }
            "notifyChange" => {
                let uris = if sig.starts_with("(Ljava/util/Collection;") { match self.call_instance(a(1), "toArray", "()[Ljava/lang/Object;", &[a(1)])? {
                    Outcome::ReturnObject(l) => (0..self.array_len(l).unwrap_or(0)).filter_map(|i| self.array_get_at(l, i).ok()).map(|v| v as u32).collect(),
                    _ => vec![],
                } } else { vec![a(1)] };
                let flags = if sig.ends_with("I)V") { a(3) } else { 1 };
                for uri in uris { self.notify_change(uri, a(2), flags)?; }
                return Ok(Some(Outcome::ReturnVoid));
            }
            "close" if declaring == CLIENT => return Ok(Some(Outcome::ReturnVoid)),
            "release" if declaring == CLIENT => return Ok(Some(Outcome::ReturnInt(1))),
            _ => {}
        }
        let by_uri = sig.starts_with("(Landroid/net/Uri;");
        let authority = if by_uri { uri_parts(&self.uri_text(a(1))).first().cloned() }
            else if sig == CALL_AUTH { self.string_value(a(1)).map(str::to_string) }
            else if declaring == CLIENT { self.string_value(self.obj_field(recv, CLIENT, "a2:authority", STR)).map(str::to_string) }
            else { None };
        let Some(authority) = authority else { return Ok(None) };
        if by_uri && authority == "media" && matches!(name, "insert" | "update" | "delete") {
            let (values, sel, given) = match name { "insert" => (a(2), 0, 0), "update" if sig == UPDATE_X => (a(2), 0, 0), "update" => (a(2), a(3), a(4)), _ if sig == DELETE_X => (0, 0, 0), _ => (0, a(2), a(3)) };
            if let Some(r) = self.photos_change(name, a(1), values, sel, given) { return r.map(Some); }
        }
        let Some((package, d)) = self.find_provider(&authority) else {
            // La app de emergencias, que todo Android trae, aquí no está: su gesto está apagado.
            if name == "call" && authority == "com.android.emergency.gesture" {
                let b = self.alloc_object("Landroid/os/Bundle;")?;
                self.local_roots.push(b);
                let r = self.call_instance(b, "<init>", "()V", &[b]).and_then(|_| {
                    let key = self.alloc_string("emergency_setting_value");
                    self.call_instance(b, "putInt", "(Ljava/lang/String;I)V", &[b, key, 0])
                });
                self.local_roots.pop();
                return r.map(|_| Some(Outcome::ReturnObject(b)));
            }
            // Nadie lo ofrece: lo que dice Android a quien escribe o llama.
            if matches!(name, "insert" | "delete" | "update" | "bulkInsert" | "call") && !BUILT_IN.iter().any(|b| authority.starts_with(b)) {
                let what = if name == "call" { "authority" } else { "URI" };
                return Err(VmError::IllegalArgument(format!("Unknown {what} {}", if by_uri { self.uri_text(a(1)) } else { authority })));
            }
            return Ok(None);
        };
        let go = |vm: &mut Vm, write: Option<bool>, name: &str, sig: &str, args: &[u32]| vm.call_provider(&package, &d, write, name, sig, args).map(Some);
        match name {
            "query" => {
                let (args, signal) = if sig == Q_BUNDLE { (a(3), a(4)) } else { (self.sql_bundle([a(3), a(4), a(5)])?, a(6)) };
                go(self, Some(false), "query", Q_BUNDLE, &[a(1), a(2), args, signal])
            }
            "getType" => go(self, None, name, TYPE, &[a(1)]),
            "insert" => go(self, Some(true), name, INSERT_X, &[a(1), a(2), a(3)]),
            "bulkInsert" => go(self, Some(true), name, BULK, &[a(1), a(2)]),
            "delete" => { let b = if sig == DELETE_X { a(2) } else { self.sql_bundle([a(2), a(3), 0])? }; go(self, Some(true), name, DELETE_X, &[a(1), b]) }
            "update" => { let b = if sig == UPDATE_X { a(3) } else { self.sql_bundle([a(3), a(4), 0])? }; go(self, Some(true), name, UPDATE_X, &[a(1), a(2), b]) }
            "call" => {
                let first = if sig == CALL_AUTH { a(1) } else { self.alloc_string(&authority) };
                let rest = if sig == CALL { [a(1), a(2), a(3)] } else { [a(2), a(3), a(4)] };
                go(self, None, name, CALL_AUTH, &[first, rest[0], rest[1], rest[2]])
            }
            "openFile" | "openFileDescriptor" => {
                let write = self.string_value(a(2)).unwrap_or("").contains('w');
                go(self, Some(write), "openFile", OPEN_SIGNAL, &[a(1), a(2), a(3)])
            }
            "openInputStream" | "openOutputStream" => {
                let write = name == "openOutputStream";
                let mode = if a(2) != 0 { a(2) } else { self.alloc_string(if write { "w" } else { "r" }) };
                let Outcome::ReturnObject(pfd) = self.call_provider(&package, &d, Some(write), "openFile", OPEN_SIGNAL, &[a(1), mode, 0])? else { return Ok(None) };
                if pfd == 0 { return Err(VmError::FileNotFound(format!("Unable to open {}", self.uri_text(a(1))))); }
                self.local_roots.push(pfd);
                let class = if write { "Landroid/os/ParcelFileDescriptor$AutoCloseOutputStream;" } else { "Landroid/os/ParcelFileDescriptor$AutoCloseInputStream;" };
                let s = self.alloc_object(class)?;
                self.local_roots.push(s);
                self.call_instance(s, "<init>", "(Landroid/os/ParcelFileDescriptor;)V", &[s, pfd])?;
                Ok(Some(Outcome::ReturnObject(s)))
            }
            _ => Ok(None),
        }
    }

    /// Lo que hace `ContentProvider` cuando la app no lo sobrescribe.
    fn provider_base(&mut self, recv: u32, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = |vm: &mut Vm, name: &str, sig: &str, args: &[u32]| {
            let full: Vec<u32> = std::iter::once(recv).chain(args.iter().copied()).collect();
            vm.call_instance(recv, name, sig, &full).map(Some)
        };
        Ok(Some(match name {
            "<init>" | "shutdown" | "onLowMemory" | "onTrimMemory" | "onConfigurationChanged" => Outcome::ReturnVoid,
            "attachInfo" => {
                if self.obj_field(recv, PROVIDER, "a2:context", CONTEXT) == 0 {
                    self.set_obj_field(recv, PROVIDER, "a2:context", CONTEXT, a(1));
                    for f in ["readPermission", "writePermission"] {
                        let v = if a(2) == 0 { 0 } else { self.obj_field(a(2), INFO, f, STR) };
                        self.set_obj_field(recv, PROVIDER, f, STR, v);
                    }
                    me(self, "onCreate", "()Z", &[])?;
                }
                Outcome::ReturnVoid
            }
            "getContext" => Outcome::ReturnObject(self.obj_field(recv, PROVIDER, "a2:context", CONTEXT)),
            "requireContext" => match self.obj_field(recv, PROVIDER, "a2:context", CONTEXT) {
                0 => return Err(VmError::Throw("Ljava/lang/IllegalStateException;".into(), "Cannot find context from the provider.".into())),
                c => Outcome::ReturnObject(c),
            },
            "getReadPermission" => Outcome::ReturnObject(self.obj_field(recv, PROVIDER, "readPermission", STR)),
            "getWritePermission" => Outcome::ReturnObject(self.obj_field(recv, PROVIDER, "writePermission", STR)),
            "setReadPermission" => { self.set_obj_field(recv, PROVIDER, "readPermission", STR, a(1)); Outcome::ReturnVoid }
            "setWritePermission" => { self.set_obj_field(recv, PROVIDER, "writePermission", STR, a(1)); Outcome::ReturnVoid }
            "getCallingPackage" | "getCallingPackageUnchecked" => {
                let who = self.binder_caller.clone();
                Outcome::ReturnObject(who.map_or(0, |p| self.alloc_string(crate::spaces::plain_package(&p))))
            }
            "getCallingAttributionTag" | "canonicalize" => Outcome::ReturnObject(0),
            "uncanonicalize" => Outcome::ReturnObject(a(1)),
            "clearCallingIdentity" => {
                let h = self.alloc_object(IDENTITY)?;
                let who = self.binder_caller.take();
                if let Some(p) = who {
                    self.local_roots.push(h);
                    let s = self.alloc_string(&p);
                    self.set_obj_field(h, IDENTITY, "who", STR, s);
                }
                Outcome::ReturnObject(h)
            }
            "restoreCallingIdentity" => {
                self.binder_caller = self.string_value(self.obj_field(a(1), IDENTITY, "who", STR)).filter(|s| !s.is_empty()).map(str::to_string);
                Outcome::ReturnVoid
            }
            "onCreate" | "isTemporary" | "refresh" => Outcome::ReturnInt(0),
            "query" if sig == Q_BUNDLE => { let [w, v, o] = self.sql_args(a(3))?; return me(self, name, Q_SIGNAL, &[a(1), a(2), w, v, o, a(4)]); }
            "query" if sig == Q_SIGNAL => return me(self, name, Q_PLAIN, &args[1..6]),
            "insert" if sig == INSERT_X => return me(self, name, INSERT, &args[1..3]),
            "delete" if sig == DELETE_X => { let [w, v, _] = self.sql_args(a(2))?; return me(self, name, DELETE, &[a(1), w, v]); }
            "update" if sig == UPDATE_X => { let [w, v, _] = self.sql_args(a(3))?; return me(self, name, UPDATE, &[a(1), a(2), w, v]); }
            "bulkInsert" => {
                let n = self.array_len(a(2)).unwrap_or(0);
                for i in 0..n {
                    let v = self.array_get_at(a(2), i)? as u32;
                    me(self, "insert", INSERT, &[a(1), v])?;
                }
                Outcome::ReturnInt(n as i32)
            }
            "call" if sig == CALL_AUTH => return me(self, name, CALL, &args[2..5]),
            "call" | "query" | "getType" => Outcome::ReturnObject(0),
            "openFile" if sig == OPEN_SIGNAL => return me(self, name, OPEN, &args[1..3]),
            "openFile" => return Err(VmError::FileNotFound(format!("No files supported by provider at {}", self.uri_text(a(1))))),
            "insert" | "delete" | "update" => return Err(VmError::Throw("Ljava/lang/UnsupportedOperationException;".into(), "Not yet implemented".into())),
            _ => return Ok(None),
        }))
    }

    /// Avisa a quien observa `uri`, en el hilo que eligió cada uno.
    pub(crate) fn notify_change(&mut self, uri: u32, from: u32, flags: u32) -> Result<(), VmError> {
        let changed = uri_parts(&self.uri_text(uri));
        if changed.is_empty() { return Ok(()); }
        let hit: Vec<u32> = self.observers.iter().filter(|o| watches(&o.uri, o.below, &changed)).map(|o| o.observer).collect();
        for o in hit {
            let own = o == from;
            let sig = "(ZLandroid/net/Uri;I)V";
            if own && !matches!(self.run_as_owner(&[o], |vm| vm.call_instance(o, "deliverSelfNotifications", "()Z", &[o]))?, Outcome::ReturnInt(1)) { continue; }
            self.run_as_owner(&[o], |vm| vm.call_instance(o, "dispatchChange", sig, &[o, u32::from(own), uri, flags]))?;
        }
        Ok(())
    }

    fn observer_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let change = |vm: &mut Vm, o: u32, sig: &str, args: &[u32]| {
            let full: Vec<u32> = std::iter::once(o).chain(args.iter().copied()).collect();
            vm.call_instance(o, "onChange", sig, &full).map(|_| Some(Outcome::ReturnVoid))
        };
        match (name, sig) {
            ("run", _) if declaring == CHANGE => {
                let get = |vm: &Vm, f: &str, t: &str| vm.obj_field(recv, CHANGE, f, t);
                let (o, own, uri, flags) = (get(self, "observer", OBSERVER), get(self, "own", "Z"), get(self, "uri", URI), get(self, "flags", "I"));
                self.run_as_owner(&[o], |vm| change(vm, o, "(ZLandroid/net/Uri;I)V", &[own, uri, flags]))
            }
            ("<init>", _) => {
                self.set_obj_field(recv, OBSERVER, "a2:handler", HANDLER, a(1));
                self.stamp_owner(recv);
                Ok(Some(Outcome::ReturnVoid))
            }
            ("deliverSelfNotifications", _) => Ok(Some(Outcome::ReturnInt(0))),
            ("onChange", "(ZLandroid/net/Uri;I)V") => change(self, recv, "(ZLandroid/net/Uri;)V", &args[1..3]),
            ("onChange", "(ZLandroid/net/Uri;)V") => change(self, recv, "(Z)V", &args[1..2]),
            ("onChange", _) => Ok(Some(Outcome::ReturnVoid)),
            ("dispatchChange", _) => {
                let handler = self.obj_field(recv, OBSERVER, "a2:handler", HANDLER);
                if handler == 0 { return change(self, recv, "(ZLandroid/net/Uri;I)V", &[a(1), a(2), a(3)]); }
                let run = self.alloc_object(CHANGE)?;
                for (f, t, v) in [("observer", OBSERVER, recv), ("own", "Z", a(1)), ("uri", URI, a(2)), ("flags", "I", a(3))] { self.set_obj_field(run, CHANGE, f, t, v); }
                self.post_message((std::time::Instant::now(), handler, 0, run));
                Ok(Some(Outcome::ReturnVoid))
            }
            _ => Ok(None),
        }
    }
}

fn plain_name(descriptor: &str) -> String {
    descriptor.trim_start_matches('L').trim_end_matches(';').replace('/', ".")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vm() -> Vm {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        vm
    }

    #[test]
    fn un_cambio_avisa_a_quien_toca() {
        let p = |s: &str| uri_parts(s);
        assert_eq!(p("content://10@casa/a/b?x=1"), ["casa", "a", "b"]);
        assert!(watches(&p("content://casa/a"), false, &p("content://casa/a")));
        assert!(!watches(&p("content://casa/a"), false, &p("content://casa/a/b")));
        assert!(watches(&p("content://casa/a"), true, &p("content://casa/a/b")));
        assert!(watches(&p("content://casa/a/b"), false, &p("content://casa")));
        assert!(!watches(&p("content://casa/a"), true, &p("content://otra/a")));
    }

    #[test]
    fn los_permisos_de_firma_no_se_dan_con_pedirlos() {
        let mut vm = vm();
        let (libre, firma) = ("a.LEER".to_string(), "a.ESCRIBIR".to_string());
        vm.set_providers("a", vec![], &[], vec![(libre.clone(), 0), (firma.clone(), 2)]);
        vm.set_providers("b", vec![], &[libre.clone(), firma.clone(), "android.permission.INTERNET".into(), "android.permission.MASTER_CLEAR".into()], vec![]);
        assert!(vm.holds_permission("b", &libre));
        assert!(!vm.holds_permission("b", &firma));
        assert!(vm.holds_permission("b", "android.permission.INTERNET"));
        assert!(!vm.holds_permission("b", "android.permission.MASTER_CLEAR"));
        assert!(!vm.holds_permission("c", &libre));
    }

    #[test]
    fn un_proveedor_privado_no_se_abre_desde_otra_app() {
        let mut vm = vm();
        vm.package_name = Some("b".into());
        let d = ProviderDecl { descriptor: "La/P;".into(), ..Default::default() };
        let r = vm.call_provider("a", &d, Some(false), "query", Q_PLAIN, &[]);
        assert!(matches!(r, Err(VmError::Throw(c, _)) if c == "Ljava/lang/SecurityException;"));
    }

    #[test]
    fn el_observador_recibe_el_cambio_en_su_handler() {
        let mut vm = vm();
        let (o, h, uri) = (vm.alloc_object(OBSERVER).unwrap(), vm.alloc_object(HANDLER).unwrap(), vm.alloc_object(URI).unwrap());
        let s = vm.alloc_string("content://casa/a");
        vm.set_obj_field(uri, URI, "mUri", STR, s);
        vm.set_obj_field(o, OBSERVER, "a2:handler", HANDLER, h);
        vm.observers.push(Observing { uri: vec!["casa".into()], below: true, observer: o });
        let before = vm.services.message_queue.len();
        vm.notify_change(uri, 0, 1).unwrap();
        assert_eq!(vm.services.message_queue.len(), before + 1);
        // Quien lo cambia no se avisa a sí mismo.
        vm.notify_change(uri, o, 1).unwrap();
        assert_eq!(vm.services.message_queue.len(), before + 1);
    }
}
