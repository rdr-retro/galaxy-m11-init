//! PendingIntent de Android 17: uno por app, tipo, código e intent
//! equivalente, con sus flags y lo que añade quien lo envía.
use crate::*;

const INTENT: &str = "Landroid/content/Intent;";
const PENDING: &str = "Landroid/app/PendingIntent;";
const CANCELED: &str = "Landroid/app/PendingIntent$CanceledException;";
const STR: &str = "Ljava/lang/String;";
const ONE_SHOT: u32 = 0x4000_0000;
const NO_CREATE: u32 = 0x2000_0000;
const CANCEL_CURRENT: u32 = 0x1000_0000;
const UPDATE_CURRENT: u32 = 0x0800_0000;
const IMMUTABLE: u32 = 0x0400_0000;

impl Vm {
    /// `Intent.filterEquals`: lo mismo salvo extras y flags.
    pub(crate) fn same_intent(&self, a: u32, b: u32) -> bool {
        let uri = |h: u32| self.string_value(self.obj_field(self.obj_field(h, INTENT, "mData", "Landroid/net/Uri;"), "Landroid/net/Uri;", "mUri", STR));
        let text = |h: u32, f: &str| self.string_value(self.obj_field(h, INTENT, f, STR)).unwrap_or("");
        a == b || uri(a) == uri(b) && ["mAction", "mType", "mPackage", "mComponent", "mCategories"].iter().all(|f| text(a, f) == text(b, f))
    }

    fn get_pending(&mut self, kind: u32, code: u32, intent: u32, flags: u32) -> Result<u32, VmError> {
        let me = self.package_name.clone();
        let found = self.pending_intents.iter().position(|&p| {
            self.obj_field(p, PENDING, "mKind", "I") == kind && self.obj_field(p, PENDING, "mRequestCode", "I") == code
                && self.stamped_owner(&[p]) == me && self.same_intent(self.obj_field(p, PENDING, "mIntent", INTENT), intent)
        });
        if let Some(i) = found {
            let p = self.pending_intents[i];
            if flags & CANCEL_CURRENT == 0 {
                if flags & UPDATE_CURRENT != 0 {
                    let copy = self.filled_intent(intent, 0, 0, 0, 0)?;
                    self.set_obj_field(p, PENDING, "mIntent", INTENT, copy);
                }
                return Ok(p);
            }
            self.cancel_pending(p);
        }
        if flags & NO_CREATE != 0 { return Ok(0); }
        let copy = self.filled_intent(intent, 0, 0, 0, 0)?;
        self.local_roots.push(copy);
        let made = self.alloc_object(PENDING);
        self.local_roots.pop();
        let p = made?;
        self.stamp_owner(p);
        self.set_obj_field(p, PENDING, "mIntent", INTENT, copy);
        for (f, v) in [("mKind", kind), ("mRequestCode", code), ("mFlags", flags)] { self.set_obj_field(p, PENDING, f, "I", v); }
        self.pending_intents.push(p);
        Ok(p)
    }

    fn cancel_pending(&mut self, p: u32) {
        self.set_obj_field(p, PENDING, "mCancelled", "Z", 1);
        self.pending_intents.retain(|x| *x != p);
    }

    /// El intent que sale: el guardado más lo que añade quien lo envía.
    pub(crate) fn pending_to_send(&mut self, p: u32, fill: u32, mask: u32, values: u32) -> Result<u32, VmError> {
        if self.obj_field(p, PENDING, "mCancelled", "Z") != 0 { return Err(VmError::Throw(CANCELED.into(), "cancelado".into())); }
        let flags = self.obj_field(p, PENDING, "mFlags", "I");
        let base = self.obj_field(p, PENDING, "mIntent", INTENT);
        // Inmutable: quien lo envía no puede cambiarlo.
        let fill = if flags & IMMUTABLE != 0 { 0 } else { fill };
        let intent = self.filled_intent(base, fill, mask, values, flags)?;
        if flags & ONE_SHOT != 0 { self.cancel_pending(p); }
        Ok(intent)
    }

    pub(crate) fn pending17_call(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        if self.api_profile != ApiProfile::Android17 { return None; }
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let kind = match name { "getActivity" => 0, "getBroadcast" => 1, "getService" | "getForegroundService" => 2, _ => 3 };
        if kind < 3 && sig.starts_with("(Landroid/content/Context;ILandroid/content/Intent;I") {
            if a(2) == 0 { return Some(Err(VmError::NullPointer { pc: 0 })); }
            return Some(self.get_pending(kind, a(1), a(2), a(3)).map(Outcome::ReturnObject));
        }
        match name {
            "send" => {
                let p = a(0);
                let fill = crate::executor17::arg_at(sig, INTENT, 1).map_or(0, a);
                Some((|| {
                    let intent = self.pending_to_send(p, fill, 0, 0)?;
                    let mark = self.extra_gc_roots.len();
                    self.extra_gc_roots.extend([p, intent]);
                    let kind = self.obj_field(p, PENDING, "mKind", "I") as i32;
                    let sent = self.run_as_owner(&[p], |vm| vm.send_pending_as_creator(p, intent, kind));
                    self.extra_gc_roots.truncate(mark);
                    match sent {
                        Ok(what) => self.log_framework(format!("PendingIntent.send() -> {what}")),
                        Err(VmError::Runtime(why)) => self.log_framework(format!("PendingIntent.send(): {why}")),
                        Err(e) => return Err(e),
                    }
                    Ok(Outcome::ReturnVoid)
                })())
            }
            "cancel" => { self.cancel_pending(a(0)); Some(Ok(Outcome::ReturnVoid)) }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_pending_intent_igual_es_el_mismo() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let mut intent = |vm: &mut Vm, action: &str| {
            let (i, a) = (vm.alloc_object(INTENT).unwrap(), vm.alloc_string(action));
            vm.set_obj_field(i, INTENT, "mAction", STR, a);
            i
        };
        let (x, x2, y) = (intent(&mut vm, "x"), intent(&mut vm, "x"), intent(&mut vm, "y"));
        assert_eq!(vm.get_pending(2, 0, x, NO_CREATE).unwrap(), 0);
        let p = vm.get_pending(2, 0, x, 0).unwrap();
        assert_eq!(vm.get_pending(2, 0, x2, NO_CREATE).unwrap(), p);
        assert_ne!(vm.get_pending(2, 0, y, 0).unwrap(), p);
        assert_ne!(vm.get_pending(2, 1, x, 0).unwrap(), p);
        let q = vm.get_pending(2, 0, x, CANCEL_CURRENT | ONE_SHOT).unwrap();
        assert_ne!(q, p);
        assert!(vm.pending_to_send(p, 0, 0, 0).is_err());
        assert!(vm.pending_to_send(q, 0, 0, 0).is_ok());
        assert!(vm.pending_to_send(q, 0, 0, 0).is_err());
    }
}
