//! IntentSender y paso de resultados entre pantallas en Android 17.
use crate::*;

const INTENT: &str = "Landroid/content/Intent;";
const SENDER: &str = "Landroid/content/IntentSender;";
const PENDING: &str = "Landroid/app/PendingIntent;";
const ACTIVITY: &str = "Landroid/app/Activity;";
const STR: &str = "Ljava/lang/String;";
const FORWARD_RESULT: u32 = 0x0200_0000;
/// `Intent.fillIn`: campo y bit que permite pisar el que ya hubiera.
const FILL: [(&str, &str, u32); 5] = [("mAction", STR, 1), ("mData", "Landroid/net/Uri;", 2), ("mType", STR, 2), ("mCategories", STR, 4), ("mPackage", STR, 16)];

impl Vm {
    /// Copia de un intent con lo que añade `fill` y los flags permitidos.
    pub(crate) fn filled_intent(&mut self, base: u32, fill: u32, mask: u32, values: u32, how: u32) -> Result<u32, VmError> {
        let copy = self.alloc_object(INTENT)?;
        let fields = self.object(base).map(|o| o.fields.clone()).unwrap_or_default();
        if let Some(o) = self.heap.get_mut(copy as usize - 1) { o.fields = fields; }
        if fill != 0 {
            for (name, ty, bit) in FILL {
                let v = self.obj_field(fill, INTENT, name, ty);
                if v != 0 && (how & bit != 0 || self.obj_field(copy, INTENT, name, ty) == 0) { self.set_obj_field(copy, INTENT, name, ty, v); }
            }
            self.copy_extras(fill, copy);
        }
        let flags = self.obj_field(copy, INTENT, "mFlags", "I") & !mask | values & mask;
        self.set_obj_field(copy, INTENT, "mFlags", "I", flags);
        Ok(copy)
    }

    /// Lanza el PendingIntent de un IntentSender como la app que lo creó.
    fn start_sender(&mut self, from: u32, sender: u32, request: i32, fill: u32, mask: u32, values: u32) -> Result<(), VmError> {
        let pending = if self.object_class(sender) == Some(PENDING) { sender } else { self.obj_field(sender, SENDER, "mTarget", PENDING) };
        if pending == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let failed = |why: &str| VmError::Throw("Landroid/content/IntentSender$SendIntentException;".into(), why.into());
        let intent = self.pending_to_send(pending, fill, mask, values).map_err(|_| failed("cancelado"))?;
        let kind = self.obj_field(pending, PENDING, "mKind", "I") as i32;
        let mark = self.local_roots.len();
        self.local_roots.push(intent);
        let r = self.run_as_owner(&[pending], |vm| match kind {
            0 => vm.start_activity_for_result(intent, from, request).map(|_| ()),
            _ => vm.send_pending_as_creator(pending, intent, kind).map(|_| ()),
        });
        self.local_roots.truncate(mark);
        r.map(|_| ())
    }

    /// Prepara el resultado de una actividad nueva: a quién responde y qué app
    /// la pidió. Con FORWARD_RESULT hereda las dos cosas de la que la abre.
    pub(crate) fn link_result(&mut self, act: u32, intent: u32, from: u32, request: i32) -> i32 {
        if self.api_profile != ApiProfile::Android17 { return request; }
        let forward = request < 0 && self.obj_field(intent, INTENT, "mFlags", "I") & FORWARD_RESULT != 0;
        if forward {
            if let Some(r) = self.activity_stack.iter_mut().find(|r| r.handle == from) {
                let request = std::mem::replace(&mut r.request_code, -1);
                let who = self.obj_field(from, ACTIVITY, "a2:caller", STR);
                self.set_obj_field(act, ACTIVITY, "a2:caller", STR, who);
                return request;
            }
        }
        if request >= 0 {
            if let Some(p) = self.activity_stack.iter().find(|r| r.handle == from).map(|r| (r.package.clone(), r.descriptor.clone())) {
                let (who, class) = (self.alloc_string(&p.0), self.alloc_string(&p.1));
                self.set_obj_field(act, ACTIVITY, "a2:caller", STR, who);
                self.set_obj_field(act, ACTIVITY, "a2:callerClass", STR, class);
            }
        }
        request
    }

    pub(crate) fn intents17_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if self.api_profile != ApiProfile::Android17 || recv == 0 { return None; }
        let done = |r: Result<(), VmError>| Some(r.map(|_| Outcome::ReturnVoid));
        if name == "startIntentSender" { return done(self.start_sender(recv, a(1), -1, a(2), a(3), a(4))); }
        if name == "startIntentSenderForResult" && sig.starts_with("(Landroid/content/IntentSender;I") {
            return done(self.start_sender(recv, a(1), a(2) as i32, a(3), a(4), a(5)));
        }
        if declaring == SENDER && matches!(name, "getCreatorPackage" | "getTargetPackage" | "getCreatorUid") {
            let p = self.obj_field(recv, SENDER, "mTarget", PENDING);
            return Some(self.call_instance(p, name, sig, &[p]));
        }
        if !self.activity_stack.iter().any(|r| r.handle == recv) { return None; }
        Some(match name {
            "getCallingPackage" => Ok(Outcome::ReturnObject(self.obj_field(recv, ACTIVITY, "a2:caller", STR))),
            "getCallingActivity" => {
                let text = |vm: &Vm, f: &str| vm.string_value(vm.obj_field(recv, ACTIVITY, f, STR)).map(str::to_string);
                match (text(self, "a2:caller"), text(self, "a2:callerClass")) {
                    (Some(p), Some(c)) => self.make_component_name(&p, &c).map(Outcome::ReturnObject),
                    _ => Ok(Outcome::ReturnObject(0)),
                }
            }
            "getComponentName" => {
                let r = self.activity_stack.iter().find(|r| r.handle == recv).map(|r| (r.package.clone(), r.descriptor.clone()))?;
                self.make_component_name(&r.0, &r.1).map(Outcome::ReturnObject)
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_intent_enviado_lleva_los_extras_de_los_dos() {
        let mut vm = Vm::empty();
        let (base, fill) = (vm.alloc_object(INTENT).unwrap(), vm.alloc_object(INTENT).unwrap());
        for (intent, key) in [(base, "uno"), (fill, "dos")] {
            let k = vm.alloc_string(key);
            vm.call_instance(intent, "putExtra", "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[intent, k, k]).unwrap();
        }
        let sent = vm.filled_intent(base, fill, FORWARD_RESULT, FORWARD_RESULT, 0).unwrap();
        let Ok(Outcome::ReturnObject(extras)) = vm.call_instance(sent, "getExtras", "()Landroid/os/Bundle;", &[sent]) else { panic!() };
        for key in ["uno", "dos"] {
            let k = vm.alloc_string(key);
            let Ok(Outcome::ReturnObject(v)) = vm.call_instance(extras, "getString", "(Ljava/lang/String;)Ljava/lang/String;", &[extras, k]) else { panic!() };
            assert_eq!(vm.string_value(v), Some(key));
        }
        assert_eq!(vm.obj_field(sent, INTENT, "mFlags", "I"), FORWARD_RESULT);
    }
}
