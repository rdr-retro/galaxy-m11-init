//! Avisos (broadcasts) de Android 17: receptores del manifiesto, entrega en
//! el hilo principal, avisos ordenados y `goAsync`.
use crate::*;
use std::collections::VecDeque;

const INTENT: &str = "Landroid/content/Intent;";
const RECEIVER: &str = "Landroid/content/BroadcastReceiver;";
const RESULT: &str = "Landroid/content/BroadcastReceiver$PendingResult;";
const BUNDLE: &str = "Landroid/os/Bundle;";
const STR: &str = "Ljava/lang/String;";
const ON_RECEIVE: &str = "(Landroid/content/Context;Landroid/content/Intent;)V";
const NOT_EXPORTED: u32 = 4;
const ONLY_REGISTERED: u32 = 0x4000_0000;
/// Lo que Android espera a un receptor antes de seguir con el siguiente.
const ANR: std::time::Duration = std::time::Duration::from_secs(10);

/// Avisos sin destinatario que sí llegan al manifiesto desde Android 8.
const IMPLICIT_OK: [&str; 8] = ["android.intent.action.BOOT_COMPLETED", "android.intent.action.LOCKED_BOOT_COMPLETED", "android.intent.action.MY_PACKAGE_REPLACED",
    "android.intent.action.LOCALE_CHANGED", "android.intent.action.TIMEZONE_CHANGED", "android.intent.action.TIME_SET", "android.intent.action.USER_INITIALIZE",
    "android.accounts.LOGIN_ACCOUNTS_CHANGED"];

#[derive(Debug, Clone, PartialEq)]
enum Target { Registered(u32), Manifest(String, String) }

/// Un aviso en marcha: a quién le falta y el resultado que se van pasando.
pub(crate) struct Broadcast {
    intent: u32,
    targets: VecDeque<Target>,
    ordered: bool,
    last: u32,
    context: u32,
    sender: Option<String>,
    result: u32,
    since: std::time::Instant,
}

impl Broadcast {
    pub(crate) fn roots(&self) -> [u32; 4] { [self.intent, self.last, self.context, self.result] }
}

impl Vm {
    pub(crate) fn register_broadcasts17(&mut self) {
        let common = [("getResultCode", "()I"), ("setResultCode", "(I)V"), ("getResultData", "()Ljava/lang/String;"), ("setResultData", "(Ljava/lang/String;)V"),
            ("getResultExtras", "(Z)Landroid/os/Bundle;"), ("setResultExtras", "(Landroid/os/Bundle;)V"), ("setResult", "(ILjava/lang/String;Landroid/os/Bundle;)V"),
            ("getAbortBroadcast", "()Z"), ("abortBroadcast", "()V"), ("clearAbortBroadcast", "()V")];
        for (class, own) in [
            (RECEIVER, &[("<init>", "()V"), ("onReceive", ON_RECEIVE), ("goAsync", "()Landroid/content/BroadcastReceiver$PendingResult;"),
                ("isOrderedBroadcast", "()Z"), ("isInitialStickyBroadcast", "()Z"), ("setOrderedHint", "(Z)V"), ("getSentFromUid", "()I"), ("getSentFromPackage", "()Ljava/lang/String;"),
                ("setDebugUnregister", "(Z)V"), ("getDebugUnregister", "()Z"), ("peekService", "(Landroid/content/Context;Landroid/content/Intent;)Landroid/os/IBinder;")][..]),
            (RESULT, &[("finish", "()V")][..]),
        ] {
            self.classes.insert(class.into(), ClassInfo {
                descriptor: class.into(), superclass: Some("Ljava/lang/Object;".into()), static_fields: vec![], instance_fields: vec![],
                methods: own.iter().chain(&common).map(|(n, s)| MethodInfo {
                    name: (*n).into(), access_flags: 1, signature: (*s).into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
                }).collect(),
            });
        }
    }

    /// Los `<receiver>` del manifiesto de un paquete.
    pub fn set_manifest_receivers(&mut self, package: &str, list: Vec<(PackageActivity, ServiceState)>) {
        self.manifest_receivers.insert(package.to_string(), list);
    }

    /// Quién recibe un aviso de `sender` (None = el sistema).
    fn broadcast_targets(&self, intent: u32, sender: Option<&str>) -> VecDeque<Target> {
        let get = |name: &str| self.string_value(self.obj_field(intent, INTENT, name, STR)).unwrap_or("").to_string();
        let (component, action, flags) = (get("mComponent"), get("mAction"), self.obj_field(intent, INTENT, "mFlags", "I"));
        let package = match get("mPackage") { p if p.is_empty() => p, p => self.package_in_space(&p) };
        let sees = |exported: bool, owner: &str| exported || sender.is_none_or(|s| s == owner);
        let mut out = VecDeque::new();
        if component.is_empty() {
            for (r, actions) in &self.services.receivers {
                let owner = self.owner_of(&[*r]);
                if !actions.contains(&action) || !package.is_empty() && owner.as_ref() != Some(&package) { continue; }
                let hidden = self.obj_field(*r, RECEIVER, "a2:flags", "I") & NOT_EXPORTED != 0;
                if sees(!hidden, owner.as_deref().unwrap_or("")) { out.push_back(Target::Registered(*r)); }
            }
        }
        let implicit = component.is_empty() && package.is_empty();
        if flags & ONLY_REGISTERED != 0 || implicit && !IMPLICIT_OK.contains(&action.as_str()) { return out; }
        for pkg in self.packages_by_space() {
            if !package.is_empty() && *pkg != package || self.package_runtimes[pkg].profile != ApiProfile::Android17 { continue; }
            for (r, st) in self.manifest_receivers.get(pkg).into_iter().flatten() {
                let hit = if component.is_empty() { r.actions.contains(&action) } else { r.descriptor == component };
                if hit && st.enabled && sees(st.exported, pkg) { out.push_back(Target::Manifest(pkg.clone(), r.descriptor.clone())); }
            }
        }
        out
    }

    /// Pone un aviso en la cola; se entrega en la próxima vuelta del hilo principal.
    pub(crate) fn queue_broadcast(&mut self, intent: u32, context: u32, ordered: bool, last: u32, first: [u32; 3]) -> Result<usize, VmError> {
        let sender = self.package_name.clone();
        let targets = self.broadcast_targets(intent, sender.as_deref());
        let n = targets.len();
        let action = self.string_value(self.obj_field(intent, INTENT, "mAction", STR)).unwrap_or("").to_string();
        self.log_framework(format!("sendBroadcast({action}): {n} receptores"));
        if n == 0 && last == 0 { return Ok(0); }
        let mark = self.local_roots.len();
        self.local_roots.extend([intent, context, last, first[1], first[2]]);
        let made = (|| -> Result<(u32, u32), VmError> {
            let copy = self.filled_intent(intent, 0, 0, 0, 0)?;
            self.local_roots.push(copy);
            Ok((copy, self.new_result(first, ordered, sender.as_deref())?))
        })();
        self.local_roots.truncate(mark);
        let (intent, result) = made?;
        self.broadcasts.push_back(Broadcast { intent, targets, ordered, last, context, sender, result, since: std::time::Instant::now() });
        Ok(n)
    }

    fn new_result(&mut self, [code, data, extras]: [u32; 3], ordered: bool, sender: Option<&str>) -> Result<u32, VmError> {
        let r = self.alloc_object(RESULT)?;
        self.set_obj_field(r, RESULT, "code", "I", code);
        self.set_obj_field(r, RESULT, "data", STR, data);
        self.set_obj_field(r, RESULT, "extras", BUNDLE, extras);
        self.set_obj_field(r, RESULT, "ordered", "Z", u32::from(ordered));
        if let Some(s) = sender {
            self.local_roots.push(r);
            let h = self.alloc_string(s);
            self.local_roots.pop();
            self.set_obj_field(r, RESULT, "from", STR, h);
        }
        Ok(r)
    }

    /// Entrega lo pendiente. Verdadero si algún receptor ha corrido.
    pub(crate) fn run_broadcasts(&mut self) -> bool {
        if self.broadcasts.is_empty() || self.starting_depth > 0 || self.on_worker() { return false; }
        let mut ran = false;
        // Lo que avisen los receptores espera a la vuelta siguiente.
        for _ in 0..self.broadcasts.len() {
            let Some(mut b) = self.broadcasts.pop_front() else { break };
            let mark = self.extra_gc_roots.len();
            self.extra_gc_roots.extend(b.roots());
            let mut waiting = false;
            loop {
                let busy = self.obj_field(b.result, RESULT, "async", "Z") != 0 && self.obj_field(b.result, RESULT, "done", "Z") == 0;
                if b.ordered && busy && b.since.elapsed() < ANR { waiting = true; break; }
                let aborted = b.ordered && self.obj_field(b.result, RESULT, "abort", "Z") != 0;
                let target = if aborted { None } else { b.targets.pop_front() };
                let target = match target {
                    Some(t) => t,
                    None if b.last != 0 => Target::Registered(std::mem::take(&mut b.last)),
                    None => break,
                };
                let first = [("code", "I"), ("data", STR), ("extras", BUNDLE)].map(|(n, t)| self.obj_field(b.result, RESULT, n, t));
                let Ok(result) = self.new_result(first, b.ordered, b.sender.as_deref()) else { break };
                self.extra_gc_roots.push(result);
                b.result = result;
                b.since = std::time::Instant::now();
                ran = true;
                if let Err(e) = self.deliver_to(&target, &b) {
                    let why = self.describe_vm_error(&e);
                    self.log_framework(format!("onReceive de {target:?} falló: {why}"));
                }
            }
            self.extra_gc_roots.truncate(mark);
            if waiting { self.broadcasts.push_back(b); }
        }
        ran
    }

    fn deliver_to(&mut self, target: &Target, b: &Broadcast) -> Result<(), VmError> {
        let receive = |vm: &mut Vm, receiver: u32, context: u32| {
            vm.set_obj_field(receiver, RECEIVER, "a2:result", RESULT, b.result);
            let r = vm.call_instance(receiver, "onReceive", ON_RECEIVE, &[receiver, context, b.intent]);
            vm.set_obj_field(receiver, RECEIVER, "a2:result", RESULT, 0);
            r.map(|_| ())
        };
        match target {
            Target::Registered(r) => {
                let context = match self.obj_field(*r, RECEIVER, "a2:context", "Landroid/content/Context;") { 0 => b.context, c => c };
                self.run_as_owner(&[*r], |vm| receive(vm, *r, context))
            }
            Target::Manifest(package, class) => {
                let app = self.ensure_application(package)?;
                self.as_package(package, |vm| {
                    let receiver = vm.alloc_object(&vm.class_in_app(package, class))?;
                    let mark = vm.extra_gc_roots.len();
                    vm.extra_gc_roots.push(receiver);
                    let r = vm.call_instance(receiver, "<init>", "()V", &[receiver]).and_then(|_| receive(vm, receiver, app));
                    vm.extra_gc_roots.truncate(mark);
                    r
                })
            }
        }
    }

    pub(crate) fn broadcasts17_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        if self.api_profile != ApiProfile::Android17 || recv == 0 { return None; }
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if matches!(name, "sendBroadcast" | "sendStickyBroadcast" | "sendOrderedBroadcast" | "sendBroadcastAsUser" | "sendOrderedBroadcastAsUser") {
            let intent = a(1);
            if intent == 0 { return Some(Err(VmError::NullPointer { pc: 0 })); }
            let ordered = name.starts_with("sendOrdered");
            let at = ordered.then(|| crate::executor17::arg_at(sig, RECEIVER, 1)).flatten();
            // (…, BroadcastReceiver, Handler, código, datos, extras)
            let (last, first) = at.map_or((0, [u32::MAX, 0, 0]), |i| (a(i), [a(i + 2), a(i + 3), a(i + 4)]));
            return Some(self.queue_broadcast(intent, recv, ordered, last, first).map(|_| Outcome::ReturnVoid));
        }
        if !matches!(declaring, RECEIVER | RESULT) { return None; }
        let result = if declaring == RESULT { recv } else { self.obj_field(recv, RECEIVER, "a2:result", RESULT) };
        let get = |vm: &Vm, n: &str, t: &str| if result == 0 { 0 } else { vm.obj_field(result, RESULT, n, t) };
        let mut set = |n: &str, t: &str, v: u32| if result != 0 { self.set_obj_field(result, RESULT, n, t, v) };
        Some(Ok(match name {
            "setResultCode" => { set("code", "I", a(1)); Outcome::ReturnVoid }
            "setResultData" => { set("data", STR, a(1)); Outcome::ReturnVoid }
            "setResultExtras" => { set("extras", BUNDLE, a(1)); Outcome::ReturnVoid }
            "setResult" => { set("code", "I", a(1)); set("data", STR, a(2)); set("extras", BUNDLE, a(3)); Outcome::ReturnVoid }
            "abortBroadcast" => { set("abort", "Z", 1); Outcome::ReturnVoid }
            "clearAbortBroadcast" => { set("abort", "Z", 0); Outcome::ReturnVoid }
            "finish" => { set("done", "Z", 1); Outcome::ReturnVoid }
            "goAsync" => {
                set("async", "Z", 1);
                self.set_obj_field(recv, RECEIVER, "a2:result", RESULT, 0);
                Outcome::ReturnObject(result)
            }
            "getResultCode" => Outcome::ReturnInt(get(self, "code", "I") as i32),
            "getResultData" => Outcome::ReturnObject(get(self, "data", STR)),
            "getResultExtras" => {
                let mut extras = get(self, "extras", BUNDLE);
                if extras == 0 && a(1) != 0 && result != 0 {
                    extras = match self.alloc_object(BUNDLE) { Ok(b) => b, Err(e) => return Some(Err(e)) };
                    self.set_obj_field(result, RESULT, "extras", BUNDLE, extras);
                }
                Outcome::ReturnObject(extras)
            }
            "getAbortBroadcast" => Outcome::ReturnInt(get(self, "abort", "Z") as i32),
            "isOrderedBroadcast" => Outcome::ReturnInt(get(self, "ordered", "Z") as i32),
            // Solo se sabe si quien avisa comparte su identidad: no lo hace nadie.
            "getSentFromPackage" | "peekService" => Outcome::ReturnObject(0),
            "getSentFromUid" => Outcome::ReturnInt(-1),
            "isInitialStickyBroadcast" | "getDebugUnregister" => Outcome::ReturnInt(0),
            "setOrderedHint" | "setDebugUnregister" => Outcome::ReturnVoid,
            _ => return None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_resultado_de_un_aviso_ordenado_llega_al_ultimo() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let first = vm.alloc_object(RECEIVER).unwrap();
        let last = vm.alloc_object(RECEIVER).unwrap();
        vm.services.receivers.push((first, vec!["x".into()]));
        let intent = vm.alloc_object(INTENT).unwrap();
        let x = vm.alloc_string("x");
        vm.set_obj_field(intent, INTENT, "mAction", STR, x);
        assert_eq!(vm.queue_broadcast(intent, 0, true, last, [7, 0, 0]).unwrap(), 1);
        assert_eq!(vm.broadcasts.len(), 1);
        assert!(vm.run_broadcasts());
        assert!(vm.broadcasts.is_empty());
        // Sin destinatario y sin receptor final no queda nada en la cola.
        vm.services.receivers.clear();
        assert_eq!(vm.queue_broadcast(intent, 0, false, 0, [0; 3]).unwrap(), 0);
        assert!(vm.broadcasts.is_empty());
    }
}
