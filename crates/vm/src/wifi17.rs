//! android.net.wifi sobre la tarjeta de verdad (`crate::wifi`). Como en
//! Android 17, solo la pantalla de Wi-Fi del sistema ve los nombres de las
//! redes y puede cambiarlas; las demás apps saben si hay conexión y poco más.
use super::*;
use crate::wifi::{Command, Link};
use std::sync::Mutex;

pub(crate) const MANAGER: &str = "Landroid/net/wifi/WifiManager;";
const INFO: &str = "Landroid/net/wifi/WifiInfo;";
const SCAN: &str = "Landroid/net/wifi/ScanResult;";
const CONFIG: &str = "Landroid/net/wifi/WifiConfiguration;";
const STATE: &str = "Landroid/net/wifi/SupplicantState;";
const STRING: &str = "Ljava/lang/String;";
/// Pantalla de Wi-Fi propia y Ajustes.
const TRUSTED: [&str; 2] = [SCREEN, "com.android.settings"];
const SCREEN: &str = "es.raul.asteroid.wifi";

/// Red con número, como en `WifiConfiguration.networkId`. La contraseña solo
/// está aquí desde `addNetwork` hasta `enableNetwork`.
struct Numbered { ssid: String, password: Option<String> }
static NUMBERED: Mutex<Vec<Numbered>> = Mutex::new(Vec::new());

fn number(ssid: &str) -> usize {
    let mut all = NUMBERED.lock().unwrap_or_else(|e| e.into_inner());
    all.iter().position(|n| n.ssid == ssid).unwrap_or_else(|| {
        all.push(Numbered { ssid: ssid.to_string(), password: None });
        all.len() - 1
    })
}

fn numbered<T>(id: u32, take: impl FnOnce(&mut Numbered) -> T) -> Option<T> {
    NUMBERED.lock().unwrap_or_else(|e| e.into_inner()).get_mut(id as usize).map(take)
}

fn unquoted(text: &str) -> &str { text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text) }

impl Vm {
    pub(crate) fn register_wifi17(&mut self) {
        use crate::android::{cls, field, nm};
        let object = "Ljava/lang/Object;";
        for (desc, methods) in [
            (MANAGER, vec![
                ("addNetwork", format!("({CONFIG})I")), ("enableNetwork", "(IZ)Z".into()), ("removeNetwork", "(I)Z".into()),
                ("saveConfiguration", "()Z".into()), ("is5GHzBandSupported", "()Z".into()),
                ("calculateSignalLevel", "(II)I".into()), ("calculateSignalLevel", "(I)I".into()), ("getMaxSignalLevel", "()I".into()),
            ]),
            (CONFIG, vec![("<init>", "()V".to_string())]),
            (SCAN, vec![("<init>", "()V".into())]),
        ] {
            let info = self.classes.entry(desc.into()).or_insert_with(|| cls(desc, Some(object), vec![], vec![]));
            for (name, sig) in methods {
                info.methods.retain(|m| !(m.name == name && m.signature == sig));
                let mut m = nm(name, &sig);
                if sig == "(II)I" { m.access_flags = 0x0009; }
                info.methods.push(m);
            }
        }
        for (desc, fields) in [
            (SCAN, vec![("SSID", STRING), ("BSSID", STRING), ("capabilities", STRING), ("level", "I"), ("frequency", "I")]),
            (CONFIG, vec![("SSID", STRING), ("BSSID", STRING), ("preSharedKey", STRING), ("networkId", "I"), ("status", "I"),
                ("allowedKeyManagement", "Ljava/util/BitSet;")]),
        ] {
            let Some(info) = self.classes.get_mut(desc) else { continue };
            for (name, ty) in fields {
                if !info.instance_fields.iter().any(|f| f.name == name) { info.instance_fields.push(field(name, ty)); }
            }
        }
    }

    /// Ajustes → Internet abre nuestra pantalla de Wi-Fi: la suya habla con
    /// servicios del sistema que aquí no existen.
    pub(crate) fn wifi_page(&mut self, intent: u32) -> Option<(String, String)> {
        if self.package_name.as_deref() != Some("com.android.settings") || !self.package_runtimes.contains_key(SCREEN) { return None; }
        let key = self.alloc_string(":settings:show_fragment");
        let Ok(Outcome::ReturnObject(h)) = self.call_instance(intent, "getStringExtra", "(Ljava/lang/String;)Ljava/lang/String;", &[intent, key]) else { return None };
        let page = self.string_value(h)?;
        (page.ends_with(".NetworkProviderSettings") || page.ends_with(".WifiSettings"))
            .then(|| (SCREEN.to_string(), "Les/raul/asteroid/wifi/WifiActivity;".to_string()))
    }

    fn wifi_trusted(&self) -> bool { self.package_name.as_deref().is_some_and(|p| TRUSTED.contains(&p)) }

    fn wifi_text(&mut self, object: u32, class: &str, name: &str, text: &str) {
        let h = self.alloc_string(text);
        self.set_obj_field(object, class, name, STRING, h);
    }

    fn wifi_scan(&mut self) -> Result<u32, VmError> {
        let networks = if self.wifi_trusted() { crate::wifi::state().networks } else { Vec::new() };
        let kept = self.extra_gc_roots.len();
        for n in &networks {
            let h = self.alloc_object(SCAN)?;
            self.extra_gc_roots.push(h);
            self.wifi_text(h, SCAN, "SSID", &n.ssid);
            self.wifi_text(h, SCAN, "capabilities", if n.secured { "[WPA2-PSK-CCMP][ESS]" } else { "[ESS]" });
            self.set_obj_field(h, SCAN, "level", "I", n.signal as u32);
        }
        let items = self.extra_gc_roots[kept..].to_vec();
        let list = self.new_list(&items);
        self.extra_gc_roots.truncate(kept);
        list
    }

    /// Las guardadas y, marcada como desactivada, la que ha rechazado la clave.
    fn wifi_saved(&mut self) -> Result<u32, VmError> {
        let mut known: Vec<(String, u32)> = Vec::new();
        if self.wifi_trusted() {
            let state = crate::wifi::state();
            // WifiConfiguration.Status: 0 en uso, 1 desactivada, 2 disponible.
            let (up, wrong) = match &state.link {
                Link::Up { ssid, .. } => (ssid.as_str(), ""),
                Link::WrongPassword(ssid) => ("", ssid.as_str()),
                _ => ("", ""),
            };
            if !wrong.is_empty() { known.push((wrong.to_string(), 1)); }
            known.extend(state.networks.iter().filter(|n| n.saved && n.ssid != wrong)
                .map(|n| (n.ssid.clone(), if n.ssid == up { 0 } else { 2 })));
        }
        let kept = self.extra_gc_roots.len();
        for (ssid, status) in known {
            let h = self.alloc_object(CONFIG)?;
            self.extra_gc_roots.push(h);
            self.wifi_text(h, CONFIG, "SSID", &format!("\"{ssid}\""));
            self.set_obj_field(h, CONFIG, "networkId", "I", number(&ssid) as u32);
            self.set_obj_field(h, CONFIG, "status", "I", status);
        }
        let items = self.extra_gc_roots[kept..].to_vec();
        let list = self.new_list(&items);
        self.extra_gc_roots.truncate(kept);
        list
    }

    fn wifi_supplicant_state(&mut self) -> u32 {
        let name = match crate::wifi::state().link {
            Link::Off => "INTERFACE_DISABLED",
            Link::Connecting(_) => "ASSOCIATING",
            Link::Up { .. } => "COMPLETED",
            Link::Idle | Link::WrongPassword(_) => "DISCONNECTED",
        };
        let key = (STATE.to_string(), name.to_string(), STATE.to_string());
        if let Some(h) = self.statics.get(&key).copied().filter(|h| *h != 0) { return h; }
        // La app no la nombra: se crea igual que las que sí.
        let Ok(h) = self.alloc_object(STATE) else { return 0 };
        let text = self.alloc_string(name);
        self.set_obj_field(h, "Ljava/lang/Enum;", "name", STRING, text);
        self.statics.insert(key, h);
        h
    }

    pub(crate) fn wifi_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        if !declaring.starts_with("Landroid/net/wifi/") { return None; }
        let a = args.get(1).copied().unwrap_or(0);
        let yes = |v: bool| Some(Ok(Outcome::ReturnInt(v as i32)));
        let int = |v: i32| Some(Ok(Outcome::ReturnInt(v)));
        let link = || crate::wifi::state().link;
        match (declaring, name) {
            (CONFIG, "<init>") => {
                let this = args.first().copied().unwrap_or(0);
                self.set_obj_field(this, CONFIG, "networkId", "I", -1i32 as u32);
                const BITS: &str = "Ljava/util/BitSet;";
                let bits = match self.alloc_object(BITS) { Ok(h) => h, Err(e) => return Some(Err(e)) };
                self.set_obj_field(this, CONFIG, "allowedKeyManagement", BITS, bits);
                Some(self.call_instance(bits, "<init>", "()V", &[bits]).map(|_| Outcome::ReturnVoid))
            }
            (MANAGER, "isWifiEnabled") => yes(link() != Link::Off),
            (MANAGER, "getWifiState") => int(if link() != Link::Off { 3 } else if !crate::wifi::state().available && self.wifi_trusted() { 4 } else { 1 }),
            (MANAGER, "setWifiEnabled") => yes(self.wifi_trusted() && crate::wifi::send(Command::Enable(a != 0))),
            (MANAGER, "startScan") => yes(self.wifi_trusted() && crate::wifi::send(Command::Scan)),
            (MANAGER, "getScanResults") => Some(self.wifi_scan().map(Outcome::ReturnObject)),
            (MANAGER, "getConfiguredNetworks") => Some(self.wifi_saved().map(Outcome::ReturnObject)),
            (MANAGER, "getConnectionInfo") => Some(self.alloc_object(INFO).map(Outcome::ReturnObject)),
            (MANAGER, "calculateSignalLevel") => {
                let (signal, levels) = if sig == "(II)I" { (args.first().copied().unwrap_or(0) as i32, a as i32) } else { (a as i32, 5) };
                int((signal.clamp(-100, -55) + 100) * (levels - 1).max(0) / 45)
            }
            (MANAGER, "getMaxSignalLevel") => int(4),
            (MANAGER, "is5GHzBandSupported") => yes(false),
            (MANAGER, "saveConfiguration") => yes(self.wifi_trusted()),
            (MANAGER, "addNetwork") => {
                if !self.wifi_trusted() || a == 0 { return int(-1); }
                let text = |vm: &Vm, field: &str| vm.string_value(vm.obj_field(a, CONFIG, field, STRING)).map(|t| unquoted(&t).to_string());
                let Some(ssid) = text(self, "SSID").filter(|s| !s.is_empty()) else { return int(-1) };
                let password = text(self, "preSharedKey");
                let id = number(&ssid);
                numbered(id as u32, |n| n.password = password);
                int(id as i32)
            }
            (MANAGER, "enableNetwork") => {
                if !self.wifi_trusted() { return yes(false); }
                let Some((ssid, password)) = numbered(a, |n| (n.ssid.clone(), n.password.take())) else { return yes(false) };
                yes(crate::wifi::send(Command::Connect { ssid, password }))
            }
            (MANAGER, "removeNetwork") => {
                if !self.wifi_trusted() { return yes(false); }
                let Some(ssid) = numbered(a, |n| n.ssid.clone()) else { return yes(false) };
                yes(crate::wifi::send(Command::Forget(ssid)))
            }
            (INFO, "getSSID") => {
                let ssid = match link() { Link::Up { ssid, .. } | Link::Connecting(ssid) if self.wifi_trusted() => format!("\"{ssid}\""), _ => "<unknown ssid>".into() };
                Some(Ok(Outcome::ReturnObject(self.alloc_string(&ssid))))
            }
            (INFO, "getIpAddress") => int(match link() { Link::Up { address, .. } => i32::from_le_bytes(address), _ => 0 }),
            (INFO, "getRssi") => int(match link() { Link::Up { signal, .. } => signal, _ => -127 }),
            (INFO, "getSupplicantState") => Some(Ok(Outcome::ReturnObject(self.wifi_supplicant_state()))),
            _ => None,
        }
    }
}
