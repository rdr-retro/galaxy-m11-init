//! Servicios declarados de cada app (PackageManager.queryIntentServices) y
//! recursos de la app que está ejecutando.

use crate::profile::ApiProfile;
use crate::{gui, Vm, VmError};

const COMPONENT: &str = "Landroid/content/pm/ComponentInfo;";
const RESOLVE: &str = "Landroid/content/pm/ResolveInfo;";
const SERVICE: &str = "Landroid/content/pm/ServiceInfo;";
const INTENT: &str = "Landroid/content/Intent;";
/// PackageManager.MATCH_DISABLED_COMPONENTS.
const MATCH_DISABLED: u32 = 0x200;

/// Lo que el manifiesto dice de un servicio.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServiceState {
    pub enabled: bool,
    pub exported: bool,
    pub direct_boot: bool,
}

impl Vm {
    /// Recursos y assets de la app que está ejecutando. Los de la app en
    /// pantalla están en `resource_provider`; una app de fondo tiene los suyos.
    pub(crate) fn own_resources(&self) -> Option<&dyn gui::ResourceProvider> {
        self.package_name.as_ref()
            .and_then(|p| self.package_runtimes.get(p))
            .and_then(|r| r.resources.as_deref())
            .or(self.resource_provider.as_deref())
    }

    pub fn set_service_states(&mut self, package: &str, states: Vec<(String, ServiceState)>) {
        self.service_states.insert(package.to_string(), states.into_iter().collect());
    }

    pub(crate) fn service_state(&self, package: &str, descriptor: &str) -> ServiceState {
        self.service_states.get(package).and_then(|m| m.get(descriptor)).copied()
            .unwrap_or(ServiceState { enabled: true, exported: true, direct_boot: false })
    }

    /// Servicios que atienden un Intent: (paquete, descriptor).
    fn matching_services(&self, intent: u32, flags: u32) -> Vec<(String, String)> {
        if self.api_profile != ApiProfile::Android17 { return Vec::new(); }
        let get = |name: &str| {
            let h = self.obj_field(intent, INTENT, name, "Ljava/lang/String;");
            self.string_value(h).unwrap_or("").to_string()
        };
        let (component, package, action) = (get("mComponent"), get("mPackage"), get("mAction"));
        if component.is_empty() && action.is_empty() { return Vec::new(); }
        let package = if package.is_empty() { package } else { self.package_in_space(&package) };
        let me = self.package_name.as_deref().unwrap_or("");
        let mut out = Vec::new();
        for pkg in self.packages_by_space() {
            let rt = &self.package_runtimes[pkg];
            if rt.profile != self.api_profile || (!package.is_empty() && *pkg != package) { continue; }
            for s in &rt.services {
                let hit = if component.is_empty() { s.actions.contains(&action) } else { s.descriptor == component };
                let st = self.service_state(pkg, &s.descriptor);
                if hit && (st.enabled || flags & MATCH_DISABLED != 0) && (st.exported || pkg == me) {
                    out.push((pkg.clone(), s.descriptor.clone()));
                }
            }
        }
        out
    }

    pub(crate) fn query_intent_services(&mut self, intent: u32, flags: u32) -> Result<u32, VmError> {
        let list = self.alloc_object("Ljava/util/ArrayList;")?;
        let mark = self.local_roots.len();
        self.local_roots.push(list);
        for (pkg, desc) in self.matching_services(intent, flags) {
            let info = self.make_declared_resolve_info(&pkg, &desc)?;
            self.local_roots.push(info);
            // Los datos comunes ya están puestos; un servicio va en serviceInfo.
            let svc = self.make_service_info(&pkg, &desc, flags)?;
            self.set_obj_field(info, RESOLVE, "activityInfo", "Landroid/content/pm/ActivityInfo;", 0);
            self.set_obj_field(info, RESOLVE, "serviceInfo", SERVICE, svc);
            self.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, info])?;
        }
        self.local_roots.truncate(mark);
        Ok(list)
    }

    pub(crate) fn make_service_info(&mut self, package: &str, descriptor: &str, flags: u32) -> Result<u32, VmError> {
        let class_name = crate::spaces::java_name(&descriptor);
        let h = self.alloc_object(SERVICE)?;
        let mark = self.local_roots.len();
        self.local_roots.push(h);
        let (name, pkg) = (self.alloc_string(&class_name), self.alloc_string(package));
        for class in ["Landroid/content/pm/PackageItemInfo;", COMPONENT] {
            self.set_obj_field(h, class, "name", "Ljava/lang/String;", name);
            self.set_obj_field(h, class, "packageName", "Ljava/lang/String;", pkg);
        }
        if self.installed_packages.iter().any(|p| p.package == package) {
            let app = self.make_application_info(package)?;
            self.set_obj_field(h, COMPONENT, "applicationInfo", "Landroid/content/pm/ApplicationInfo;", app);
        }
        let st = self.service_state(package, descriptor);
        self.set_obj_field(h, COMPONENT, "enabled", "Z", st.enabled as u32);
        self.set_obj_field(h, COMPONENT, "exported", "Z", st.exported as u32);
        self.set_obj_field(h, COMPONENT, "directBootAware", "Z", st.direct_boot as u32);
        // PackageManager.GET_META_DATA.
        if flags & 0x80 != 0 {
            if let Some(b) = self.meta_bundle(package, &class_name)? {
                self.set_obj_field(h, "Landroid/content/pm/PackageItemInfo;", "metaData", "Landroid/os/Bundle;", b);
            }
        }
        self.local_roots.truncate(mark);
        Ok(h)
    }
}
