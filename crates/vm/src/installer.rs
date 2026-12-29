//! ASTEROID package installation (Android 2.0 semantics).
//!
//! The original Éclair PackageInstaller.apk runs unchanged on the VM:
//! it receives the ACTION_VIEW intent for
//! `application/vnd.android.package-archive` (Market 2 sends it after
//! a download), parses the archive with the hidden
//! `android.content.pm.PackageParser`, shows the permissions with
//! `AppSecurityPermissions` and calls `PackageManager.installPackage`.
//! Manifest/resource parsing lives in the host (`asteroid-apk`), so
//! the VM asks it through [`PackageHost`]. Installing copies the APK
//! into the session data dir, registers the package live and
//! broadcasts PACKAGE_ADDED, so the Launcher lists it at once and the
//! host reloads it on the next boot.

use super::*;

/// What PackageParser needs from an archive, read by the host.
#[derive(Debug, Clone, Default)]
pub struct ApkSummary {
    pub package: String,
    pub label: String,
    pub version_code: i32,
    pub version_name: Option<String>,
    pub permissions: Vec<String>,
    pub label_res: Option<u32>,
    pub icon_res: Option<u32>,
    pub icon: Option<gui::GuiImage>,
    pub min_sdk: Option<i32>,
    pub target_sdk: Option<i32>,
}

/// Host side of PackageManager installation.
pub trait PackageHost {
    /// Parse an archive on the host filesystem without installing it.
    fn inspect(&mut self, host_path: &std::path::Path) -> Result<ApkSummary, String>;
    /// Install (or replace) the archive: persist it and register the
    /// package and its runtime in `vm`. Returns the package name.
    fn install(&mut self, vm: &mut Vm, host_path: &std::path::Path) -> Result<String, String>;
    /// Remove a package installed by [`PackageHost::install`].
    fn uninstall(&mut self, vm: &mut Vm, package: &str) -> Result<(), String>;
    /// Did the user install it (so it can be uninstalled)?
    fn is_user_app(&self, _package: &str) -> bool { false }
}

const PARSER: &str = "Landroid/content/pm/PackageParser;";
const PKG: &str = "Landroid/content/pm/PackageParser$Package;";
const APP_INFO: &str = "Landroid/content/pm/ApplicationInfo;";
const PERMS: &str = "Landroid/widget/AppSecurityPermissions;";
const ASSETS: &str = "Landroid/content/res/AssetManager;";
const RES: &str = "Landroid/content/res/Resources;";
const PM: &str = "Landroid/content/pm/PackageManager;";

// PackageManager install results (Éclair PackageManager.java).
const INSTALL_SUCCEEDED: i32 = 1;
const INSTALL_FAILED_ALREADY_EXISTS: i32 = -1;
const INSTALL_FAILED_INVALID_APK: i32 = -2;
const INSTALL_FAILED_INVALID_URI: i32 = -3;
const INSTALL_REPLACE_EXISTING: u32 = 2;

fn m(name: &str, sig: &str) -> MethodInfo {
    MethodInfo {
        name: name.to_string(),
        access_flags: 0x0001,
        signature: sig.to_string(),
        kind: MethodKind::Native(NativeFn::InstallerFn),
    }
}

fn sm(name: &str, sig: &str) -> MethodInfo {
    MethodInfo { access_flags: 0x0009, ..m(name, sig) }
}

impl Vm {
    /// Lets PackageManager install and remove APKs through the host.
    pub fn set_package_host(&mut self, host: Box<dyn PackageHost + Send>) {
        self.package_host = Some(host);
    }

    /// Drop a package from the registry and its runtime (uninstall).
    pub fn remove_package(&mut self, package: &str) -> bool {
        let before = self.installed_packages.len();
        self.installed_packages.retain(|p| p.package != package);
        self.package_runtimes.remove(package);
        self.method_cache.borrow_mut().clear();
        before != self.installed_packages.len()
    }

    pub(super) fn register_installer(&mut self) {
        let class = |d: &str, sup: &str, methods: Vec<MethodInfo>| ClassInfo {
            descriptor: d.to_string(),
            superclass: Some(sup.to_string()),
            static_fields: Vec::new(),
            instance_fields: Vec::new(),
            methods,
        };
        for info in [
            class(PARSER, "Ljava/lang/Object;", vec![
                m("<init>", "(Ljava/lang/String;)V"),
                m("parsePackage", "(Ljava/io/File;Ljava/lang/String;Landroid/util/DisplayMetrics;I)Landroid/content/pm/PackageParser$Package;"),
            ]),
            class(PKG, "Ljava/lang/Object;", vec![]),
            class(PERMS, "Ljava/lang/Object;", vec![
                m("<init>", "(Landroid/content/Context;Landroid/content/pm/PackageParser$Package;)V"),
                m("<init>", "(Landroid/content/Context;Ljava/util/List;)V"),
                m("getPermissionCount", "()I"),
                m("getPermissionsView", "()Landroid/view/View;"),
            ]),
            class("Landroid/content/IntentSender;", "Ljava/lang/Object;", vec![]),
            class("Landroid/os/FileUtils;", "Ljava/lang/Object;", vec![]),
            class("Landroid/content/pm/IPackageInstallObserver$Stub;", "Landroid/os/Binder;", vec![m("<init>", "()V")]),
            class("Landroid/content/pm/IPackageDeleteObserver$Stub;", "Landroid/os/Binder;", vec![m("<init>", "()V")]),
            class("Landroid/content/pm/IPackageDataObserver$Stub;", "Landroid/os/Binder;", vec![m("<init>", "()V")]),
        ] {
            self.classes.entry(info.descriptor.clone()).or_insert(info);
        }
        self.classes
            .entry("Landroid/content/pm/PackageManager$NameNotFoundException;".into())
            .and_modify(|c| c.superclass = Some("Landroid/util/AndroidException;".into()));
        // Methods added to (or taken over on) existing framework
        // classes; calls this module does not own fall through to
        // the generic framework implementation.
        let extra: [(&str, MethodInfo); 16] = [
            ("Landroid/app/PendingIntent;", m("getIntentSender", "()Landroid/content/IntentSender;")),
            ("Landroid/content/BroadcastReceiver;", m("getResultCode", "()I")),
            ("Landroid/content/BroadcastReceiver;", m("setResultCode", "(I)V")),
            (PM, m("installPackage", "(Landroid/net/Uri;Landroid/content/pm/IPackageInstallObserver;ILjava/lang/String;)V")),
            (PM, m("deletePackage", "(Ljava/lang/String;Landroid/content/pm/IPackageDeleteObserver;I)V")),
            (PM, m("clearApplicationUserData", "(Ljava/lang/String;Landroid/content/pm/IPackageDataObserver;)V")),
            (PM, m("freeStorage", "(JLandroid/content/IntentSender;)V")),
            (PM, m("getPackageInfo", "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;")),
            (PM, m("getApplicationInfo", "(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;")),
            (ASSETS, m("addAssetPath", "(Ljava/lang/String;)I")),
            (RES, m("<init>", "(Landroid/content/res/AssetManager;Landroid/util/DisplayMetrics;Landroid/content/res/Configuration;)V")),
            (RES, m("getText", "(I)Ljava/lang/CharSequence;")),
            (RES, m("getDrawable", "(I)Landroid/graphics/drawable/Drawable;")),
            ("Landroid/os/FileUtils;", sm("copyFile", "(Ljava/io/File;Ljava/io/File;)Z")),
            ("Landroid/util/DisplayMetrics;", m("setToDefaults", "()V")),
            ("Landroid/os/FileUtils;", sm("copyToFile", "(Ljava/io/InputStream;Ljava/io/File;)Z")),
        ];
        for (desc, method) in extra {
            let Some(c) = self.classes.get_mut(desc) else { continue };
            match c.methods.iter_mut().find(|x| x.name == method.name && x.signature == method.signature) {
                Some(existing) => existing.kind = method.kind,
                None => c.methods.push(method),
            }
        }
    }

    fn inst_str(&self, h: u32) -> Option<String> {
        if h == 0 { None } else { self.string_value(h).map(str::to_string) }
    }

    fn inst_file_path(&mut self, file: u32) -> Result<String, VmError> {
        match self.call_instance(file, "getPath", "()Ljava/lang/String;", &[file])? {
            Outcome::ReturnObject(h) => Ok(self.inst_str(h).unwrap_or_default()),
            _ => Ok(String::new()),
        }
    }

    /// Android path of a file:// (or bare path) Uri string.
    fn inst_uri_path(uri: &str) -> Option<String> {
        let path = uri.strip_prefix("file://").unwrap_or(uri);
        path.starts_with('/').then(|| percent_decode_path(path))
    }

    pub(crate) fn inst_summary(&mut self, android_path: &str) -> Option<ApkSummary> {
        if let Some(s) = self.archive_summaries.get(android_path) {
            return Some(s.clone());
        }
        let host_path = self.host_path_for(android_path);
        let mut host = self.package_host.take()?;
        let result = host.inspect(&host_path);
        self.package_host = Some(host);
        match result {
            Ok(s) => {
                self.archive_summaries.insert(android_path.to_string(), s.clone());
                Some(s)
            }
            Err(e) => {
                self.log_framework(format!("PackageParser: {android_path} no es un APK válido: {e}"));
                None
            }
        }
    }

    /// Calls the observer method `name` whatever its exact signature
    /// (IPackageDeleteObserver changed across releases).
    fn inst_notify(&mut self, observer: u32, name: &str, extra: &[u32]) {
        if observer == 0 {
            return;
        }
        let Some(class) = self.object_class(observer).map(str::to_string) else { return };
        let mut cur = Some(class);
        let mut sig = None;
        while let Some(c) = cur {
            let Some(info) = self.classes.get(&c) else { break };
            if let Some(mi) = info.methods.iter().find(|x| x.name == name) {
                sig = Some(mi.signature.clone());
                break;
            }
            cur = info.superclass.clone();
        }
        let Some(sig) = sig else {
            self.log_framework(format!("observer sin {name}"));
            return;
        };
        // packageDeleted(boolean) on Éclair, (String,int) later: pass
        // the trailing arguments the declared signature asks for.
        let wanted = param_count(&sig).min(extra.len());
        let mut args = vec![observer];
        args.extend_from_slice(&extra[extra.len() - wanted..]);
        if let Err(e) = self.call_instance(observer, name, &sig, &args) {
            self.log_framework(format!("observer.{name}: {e}"));
        }
    }

    pub(crate) fn inst_broadcast(&mut self, action: &str, package: &str) {
        let Ok(intent) = self.alloc_object("Landroid/content/Intent;") else { return };
        let a = self.alloc_string(action);
        if self.call_instance(intent, "<init>", "(Ljava/lang/String;)V", &[intent, a]).is_err() {
            return;
        }
        let data = self.alloc_string(&format!("package:{package}"));
        if let Ok(Outcome::ReturnObject(uri)) = self.call_static_sig("Landroid/net/Uri;", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[data]) {
            let _ = self.call_instance(intent, "setData", "(Landroid/net/Uri;)Landroid/content/Intent;", &[intent, uri]);
        }
        let context = self.activity_stack.first().map(|r| r.handle).unwrap_or(intent);
        self.deliver_broadcast(intent, context);
        self.force_render = true;
    }

    fn inst_known_package(&self, package: &str) -> bool {
        package == "android"
            || self.package_name.as_deref() == Some(package)
            || self.installed_packages.iter().any(|p| p.package == package)
    }

    pub(crate) fn native_installer_fn(
        &mut self,
        declaring: &str,
        args: &[u32],
        sig: &str,
        name: &str,
        pc: usize,
    ) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        match (declaring, name) {
            (PARSER, "<init>") | (_, "setToDefaults") => Ok(Outcome::ReturnVoid),
            (_, "<init>") if declaring.contains("Observer$Stub") => Ok(Outcome::ReturnVoid),
            (PARSER, "parsePackage") => {
                let path = self.inst_file_path(a(1))?;
                let Some(s) = self.inst_summary(&path) else { return Ok(Outcome::ReturnObject(0)) };
                let pkg = self.alloc_object(PKG)?;
                let pname = self.alloc_string(&s.package);
                self.set_obj_field(pkg, PKG, "packageName", "Ljava/lang/String;", pname);
                self.set_obj_field(pkg, PKG, "mVersionCode", "I", s.version_code as u32);
                if let Some(v) = &s.version_name {
                    let vh = self.alloc_string(v);
                    self.set_obj_field(pkg, PKG, "mVersionName", "Ljava/lang/String;", vh);
                }
                let perms = self.alloc_object("Ljava/util/ArrayList;")?;
                self.call_instance(perms, "<init>", "()V", &[perms])?;
                for p in &s.permissions {
                    let ph = self.alloc_string(p);
                    self.call_instance(perms, "add", "(Ljava/lang/Object;)Z", &[perms, ph])?;
                }
                self.set_obj_field(pkg, PKG, "requestedPermissions", "Ljava/util/ArrayList;", perms);
                let info = self.alloc_object(APP_INFO)?;
                let pname = self.alloc_string(&s.package);
                self.set_obj_field(info, APP_INFO, "packageName", "Ljava/lang/String;", pname);
                self.set_obj_field(info, "Landroid/content/pm/PackageItemInfo;", "packageName", "Ljava/lang/String;", pname);
                self.set_obj_field(info, APP_INFO, "labelRes", "I", s.label_res.unwrap_or(0));
                self.set_obj_field(info, "Landroid/content/pm/PackageItemInfo;", "labelRes", "I", s.label_res.unwrap_or(0));
                self.set_obj_field(info, APP_INFO, "icon", "I", s.icon_res.unwrap_or(0));
                self.set_obj_field(info, "Landroid/content/pm/PackageItemInfo;", "icon", "I", s.icon_res.unwrap_or(0));
                let label = self.alloc_string(&s.label);
                self.set_obj_field(info, "Landroid/content/pm/PackageItemInfo;", "nonLocalizedLabel", "Ljava/lang/CharSequence;", label);
                let src = self.alloc_string(&path);
                self.set_obj_field(info, APP_INFO, "sourceDir", "Ljava/lang/String;", src);
                self.set_obj_field(info, APP_INFO, "publicSourceDir", "Ljava/lang/String;", src);
                self.set_obj_field(info, APP_INFO, "targetSdkVersion", "I", s.target_sdk.unwrap_or(s.min_sdk.unwrap_or(1)) as u32);
                self.set_obj_field(info, APP_INFO, "flags", "I", 0);
                self.set_obj_field(pkg, PKG, "applicationInfo", "Landroid/content/pm/ApplicationInfo;", info);
                self.log_framework(format!("PackageParser.parsePackage({path}): {} {} permisos", s.package, s.permissions.len()));
                Ok(Outcome::ReturnObject(pkg))
            }
            (PERMS, "<init>") => {
                let list = if sig.contains("PackageParser$Package") {
                    self.obj_field(a(2), PKG, "requestedPermissions", "Ljava/util/ArrayList;")
                } else {
                    a(2)
                };
                self.set_obj_field(recv, PERMS, "mContext", "Landroid/content/Context;", a(1));
                self.set_obj_field(recv, PERMS, "mPermsList", "Ljava/util/List;", list);
                Ok(Outcome::ReturnVoid)
            }
            (PERMS, "getPermissionCount") => {
                let list = self.obj_field(recv, PERMS, "mPermsList", "Ljava/util/List;");
                if list == 0 {
                    return Ok(Outcome::ReturnInt(0));
                }
                self.call_instance(list, "size", "()I", &[list])
            }
            (PERMS, "getPermissionsView") => {
                // One line per requested permission, grouped plainly:
                // Éclair groups by permission group with icons.
                let context = self.obj_field(recv, PERMS, "mContext", "Landroid/content/Context;");
                let list = self.obj_field(recv, PERMS, "mPermsList", "Ljava/util/List;");
                let layout = self.alloc_object("Landroid/widget/LinearLayout;")?;
                self.call_instance(layout, "<init>", "(Landroid/content/Context;)V", &[layout, context])?;
                self.call_instance(layout, "setOrientation", "(I)V", &[layout, 1])?;
                let n = match self.call_instance(list, "size", "()I", &[list]) {
                    Ok(Outcome::ReturnInt(n)) => n.max(0) as u32,
                    _ => 0,
                };
                for i in 0..n {
                    let p = match self.call_instance(list, "get", "(I)Ljava/lang/Object;", &[list, i])? {
                        Outcome::ReturnObject(h) => self.inst_str(h).unwrap_or_default(),
                        _ => continue,
                    };
                    let text = permission_description(&p);
                    let tv = self.alloc_object("Landroid/widget/TextView;")?;
                    self.call_instance(tv, "<init>", "(Landroid/content/Context;)V", &[tv, context])?;
                    let th = self.alloc_string(&format!("• {text}"));
                    self.call_instance(tv, "setText", "(Ljava/lang/CharSequence;)V", &[tv, th])?;
                    self.call_instance(tv, "setPadding", "(IIII)V", &[tv, 12, 6, 12, 6])?;
                    self.call_instance(layout, "addView", "(Landroid/view/View;)V", &[layout, tv])?;
                }
                Ok(Outcome::ReturnObject(layout))
            }
            (ASSETS, "addAssetPath") => {
                // Only archive resources (label/icon) are served for an
                // extra asset path; returns the cookie like Éclair.
                self.set_obj_field(recv, ASSETS, "asteroid:path", "Ljava/lang/String;", a(1));
                Ok(Outcome::ReturnInt(1))
            }
            (RES, "<init>") => {
                let path = self.obj_field(a(1), ASSETS, "asteroid:path", "Ljava/lang/String;");
                if path != 0 {
                    self.set_obj_field(recv, RES, "asteroid:archive", "Ljava/lang/String;", path);
                    return Ok(Outcome::ReturnVoid);
                }
                self.native_android_framework_fn(declaring, args, sig, name, pc)
            }
            (RES, "getText") | (RES, "getDrawable") => {
                let archive = self.obj_field(recv, RES, "asteroid:archive", "Ljava/lang/String;");
                let Some(path) = self.inst_str(archive) else {
                    return self.native_android_framework_fn(declaring, args, sig, name, pc);
                };
                let s = self.inst_summary(&path).unwrap_or_default();
                let id = a(1);
                if name == "getText" {
                    let text = if s.label_res == Some(id) || id == 0 { s.label.clone() } else { s.package.clone() };
                    return Ok(Outcome::ReturnObject(self.alloc_string(&text)));
                }
                match s.icon {
                    Some(img) if s.icon_res == Some(id) => Ok(Outcome::ReturnObject(self.make_bitmap_drawable(img)?)),
                    _ => Err(VmError::Throw(
                        "Landroid/content/res/Resources$NotFoundException;".into(),
                        format!("Resource ID #0x{id:x}"),
                    )),
                }
            }
            (PM, "getPackageInfo") | (PM, "getApplicationInfo") => {
                let package = self.inst_str(a(1)).or_else(|| self.package_name.clone()).unwrap_or_default();
                if !self.inst_known_package(&package) {
                    return Err(VmError::Throw(
                        "Landroid/content/pm/PackageManager$NameNotFoundException;".into(),
                        package,
                    ));
                }
                self.native_android_framework_fn(declaring, args, sig, name, pc)
            }
            (PM, "installPackage") => {
                let observer = a(2);
                let flags = a(3);
                let uri = match self.call_instance(a(1), "toString", "()Ljava/lang/String;", &[a(1)]) {
                    Ok(Outcome::ReturnObject(h)) => self.inst_str(h).unwrap_or_default(),
                    _ => String::new(),
                };
                let (code, package) = match Self::inst_uri_path(&uri) {
                    None => (INSTALL_FAILED_INVALID_URI, String::new()),
                    Some(path) => match self.inst_summary(&path) {
                        None => (INSTALL_FAILED_INVALID_APK, String::new()),
                        Some(s) if self.installed_packages.iter().any(|p| p.package == self.space_id(&s.package, crate::profile::ApiProfile::for_app(s.min_sdk, s.target_sdk), None))
                            && flags & INSTALL_REPLACE_EXISTING == 0 =>
                        {
                            (INSTALL_FAILED_ALREADY_EXISTS, s.package)
                        }
                        Some(s) => {
                            let host_path = self.host_path_for(&path);
                            match self.package_host.take() {
                                None => (INSTALL_FAILED_INVALID_APK, s.package),
                                Some(mut host) => {
                                    let r = host.install(self, &host_path);
                                    self.package_host = Some(host);
                                    match r {
                                        Ok(p) => (INSTALL_SUCCEEDED, p),
                                        Err(e) => {
                                            self.log_framework(format!("installPackage {path}: {e}"));
                                            (INSTALL_FAILED_INVALID_APK, s.package)
                                        }
                                    }
                                }
                            }
                        }
                    },
                };
                self.log_framework(format!("PackageManager.installPackage({uri}) -> {package} código {code}"));
                self.archive_summaries.clear();
                if code == INSTALL_SUCCEEDED {
                    let replacing = flags & INSTALL_REPLACE_EXISTING != 0;
                    self.inst_broadcast("android.intent.action.PACKAGE_ADDED", &package);
                    if replacing {
                        self.inst_broadcast("android.intent.action.PACKAGE_REPLACED", &package);
                    }
                }
                let ph = self.alloc_string(&package);
                self.inst_notify(observer, "packageInstalled", &[ph, code as u32]);
                Ok(Outcome::ReturnVoid)
            }
            (PM, "deletePackage") => {
                let package = self.inst_str(a(1)).unwrap_or_default();
                let observer = a(2);
                let ok = match self.package_host.take() {
                    Some(mut host) => {
                        let r = host.uninstall(self, &package);
                        self.package_host = Some(host);
                        r.map_err(|e| self.log_framework(format!("deletePackage {package}: {e}"))).is_ok()
                    }
                    None => self.remove_package(&package),
                };
                self.log_framework(format!("PackageManager.deletePackage({package}) -> {ok}"));
                if ok {
                    self.inst_broadcast("android.intent.action.PACKAGE_REMOVED", &package);
                }
                let ph = self.alloc_string(&package);
                self.inst_notify(observer, "packageDeleted", &[ph, ok as u32]);
                Ok(Outcome::ReturnVoid)
            }
            (PM, "clearApplicationUserData") => {
                let ph = a(1);
                self.inst_notify(a(2), "onRemoveCompleted", &[ph, 1]);
                Ok(Outcome::ReturnVoid)
            }
            (_, "getIntentSender") => {
                let sender = self.alloc_object("Landroid/content/IntentSender;")?;
                self.set_obj_field(sender, "Landroid/content/IntentSender;", "mTarget", "Landroid/app/PendingIntent;", recv);
                Ok(Outcome::ReturnObject(sender))
            }
            (_, "getResultCode") => Ok(Outcome::ReturnInt(self.broadcast_result_code)),
            (_, "setResultCode") => {
                self.broadcast_result_code = a(1) as i32;
                Ok(Outcome::ReturnVoid)
            }
            (PM, "freeStorage") => {
                // The host disk is not the phone's /data partition:
                // report success (result 1) through the IntentSender
                // like PackageManagerService after trimming caches.
                let sender = a(3);
                let pi = self.obj_field(sender, "Landroid/content/IntentSender;", "mTarget", "Landroid/app/PendingIntent;");
                if pi != 0 {
                    let previous = std::mem::replace(&mut self.broadcast_result_code, 1);
                    if let Err(e) = self.send_pending_intent(pi) {
                        self.log_framework(format!("freeStorage: IntentSender no entregado: {e}"));
                    }
                    self.broadcast_result_code = previous;
                }
                Ok(Outcome::ReturnVoid)
            }
            (_, "copyFile") | (_, "copyToFile") => {
                // Static: (source, destination), no receiver.
                let dst = self.inst_file_path(a(1))?;
                let dst = self.host_path_for(&dst);
                if let Some(parent) = dst.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let ok = if name == "copyFile" {
                    let src = self.inst_file_path(a(0))?;
                    std::fs::copy(self.host_path_for(&src), &dst).is_ok()
                } else {
                    let mut bytes = Vec::new();
                    let input = a(0);
                    let buf = self.alloc_array("[B", 8192)?;
                    loop {
                        let n = match self.call_instance(input, "read", "([B)I", &[input, buf])? {
                            Outcome::ReturnInt(n) => n,
                            _ => -1,
                        };
                        if n <= 0 { break; }
                        for i in 0..n as usize {
                            bytes.push(self.array_get_at(buf, i)? as u8);
                        }
                    }
                    std::fs::write(&dst, bytes).is_ok()
                };
                Ok(Outcome::ReturnInt(ok as i32))
            }
            _ => Err(VmError::NoSuchMethod(format!("{declaring}->{name}{sig}"))),
        }
    }
}

fn param_count(sig: &str) -> usize {
    let inner = sig.trim_start_matches('(').split(')').next().unwrap_or("");
    let b = inner.as_bytes();
    let (mut i, mut n) = (0, 0);
    while i < b.len() {
        while b[i] == b'[' { i += 1; }
        if b[i] == b'L' {
            while b[i] != b';' { i += 1; }
        }
        i += 1;
        n += 1;
    }
    n
}

fn percent_decode_path(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Short user-facing text for the common Android 2.0 permissions.
pub(crate) fn permission_description(p: &str) -> String {
    let short = p.rsplit('.').next().unwrap_or(p);
    let known = match short {
        "INTERNET" => "Acceso completo a Internet",
        "ACCESS_NETWORK_STATE" | "ACCESS_WIFI_STATE" => "Ver el estado de la red",
        "WRITE_EXTERNAL_STORAGE" => "Modificar o eliminar el contenido de la tarjeta SD",
        "READ_PHONE_STATE" => "Leer el estado y la identidad del teléfono",
        "ACCESS_FINE_LOCATION" => "Ubicación precisa (GPS)",
        "ACCESS_COARSE_LOCATION" => "Ubicación aproximada (red)",
        "CAMERA" => "Hacer fotos y vídeos",
        "RECORD_AUDIO" => "Grabar audio",
        "READ_CONTACTS" => "Leer los contactos",
        "WRITE_CONTACTS" => "Escribir los contactos",
        "CALL_PHONE" => "Llamar directamente a números de teléfono",
        "SEND_SMS" => "Enviar SMS",
        "RECEIVE_SMS" | "READ_SMS" => "Leer o recibir SMS",
        "VIBRATE" => "Controlar la vibración",
        "WAKE_LOCK" => "Impedir que el teléfono entre en suspensión",
        "RECEIVE_BOOT_COMPLETED" => "Iniciarse automáticamente al encender",
        "GET_ACCOUNTS" => "Ver las cuentas",
        "SET_WALLPAPER" => "Establecer el fondo de pantalla",
        "INSTALL_PACKAGES" => "Instalar aplicaciones",
        _ => "",
    };
    if known.is_empty() { short.replace('_', " ").to_lowercase() } else { known.to_string() }
}
