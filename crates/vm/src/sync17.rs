//! Sincronización de cuentas en Android 17 (`ContentResolver`): qué
//! contenidos de cada cuenta se pueden sincronizar y si lo hacen solos.
//!
//! ASTEROID no tiene aún quien ejecute las sincronizaciones: las preferencias
//! se guardan de verdad, y la lista de adaptadores y la de sincronizaciones en
//! curso están vacías, como en un sistema sin ninguna app que sincronice.
use crate::object::{ClassInfo, FieldInfo, MethodInfo, MethodKind, NativeFn};
use crate::{Outcome, Vm, VmError};
use std::collections::HashMap;

const CR: &str = "Landroid/content/ContentResolver;";
const ACCOUNT: &str = "Landroid/accounts/Account;";
const STR: &str = "Ljava/lang/String;";
const CREATOR: &str = "Landroid/os/Parcelable$Creator;";
pub(crate) const MAKER: &str = "Landroid/accounts/Account$1;";
pub(crate) const TRAFFIC: &str = "Landroid/net/TrafficStats;";
const ADAPTER: &str = "Landroid/content/SyncAdapterType;";

#[derive(Clone, Copy)]
pub(crate) struct Choice { syncable: i32, auto: bool }
impl Default for Choice { fn default() -> Self { Choice { syncable: -1, auto: false } } }

/// (cuenta, tipo, contenido) -> preferencias.
pub(crate) type Choices = HashMap<(String, String, String), Choice>;

impl Vm {
    pub(crate) fn register_sync17(&mut self) {
        let m = |n: &str, s: &str, flags: u32| MethodInfo { name: n.into(), access_flags: flags, signature: s.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) };
        self.classes.entry(ADAPTER.into()).or_insert_with(|| ClassInfo {
            descriptor: ADAPTER.into(), superclass: Some("Ljava/lang/Object;".into()), static_fields: vec![],
            instance_fields: ["authority", "accountType"].iter().map(|n| FieldInfo { name: n.to_string(), type_desc: STR.into(), access_flags: 0x11 }).collect(),
            methods: vec![],
        });
        // Una cuenta se compara por nombre y tipo, y viaja en un Parcel.
        self.classes.entry(MAKER.into()).or_insert_with(|| ClassInfo {
            descriptor: MAKER.into(), superclass: Some("Ljava/lang/Object;".into()), static_fields: vec![], instance_fields: vec![],
            methods: vec![m("createFromParcel", "(Landroid/os/Parcel;)Ljava/lang/Object;", 1), m("newArray", "(I)[Ljava/lang/Object;", 1)],
        });
        if let Some(c) = self.classes.get_mut(ACCOUNT) {
            for (n, s) in [("equals", "(Ljava/lang/Object;)Z"), ("hashCode", "()I"), ("toString", "()Ljava/lang/String;"),
                ("describeContents", "()I"), ("writeToParcel", "(Landroid/os/Parcel;I)V"), ("<init>", "(Landroid/os/Parcel;)V")] {
                if !c.methods.iter().any(|m| m.name == n && m.signature == s) { c.methods.push(m(n, s, 1)); }
            }
            if !c.static_fields.iter().any(|f| f.name == "CREATOR") {
                c.static_fields.push(FieldInfo { name: "CREATOR".into(), type_desc: CREATOR.into(), access_flags: 0x19 });
                if let Ok(h) = self.alloc_object(MAKER) { self.statics.insert((ACCOUNT.into(), "CREATOR".into(), CREATOR.into()), h); }
            }
        }
        // Lo que se marca es de cada hilo; varias bibliotecas lo buscan por reflexión.
        let c = self.classes.entry(TRAFFIC.into()).or_insert_with(|| ClassInfo {
            descriptor: TRAFFIC.into(), superclass: Some("Ljava/lang/Object;".into()), static_fields: vec![], instance_fields: vec![], methods: vec![],
        });
        for (n, s) in [("setThreadStatsUid", "(I)V"), ("getThreadStatsUid", "()I"), ("clearThreadStatsUid", "()V"),
            ("setThreadStatsTag", "(I)V"), ("getThreadStatsTag", "()I"), ("getAndSetThreadStatsTag", "(I)I"), ("clearThreadStatsTag", "()V")] {
            c.methods.retain(|m| !(m.name == n && m.signature == s));
            c.methods.push(m(n, s, 9));
        }
        let Some(c) = self.classes.get_mut(CR) else { return };
        const A: &str = "Landroid/accounts/Account;Ljava/lang/String;";
        for (n, s) in [("getSyncAdapterTypes", "()[Landroid/content/SyncAdapterType;".to_string()), ("getCurrentSyncs", "()Ljava/util/List;".into()),
            ("getPeriodicSyncs", format!("({A})Ljava/util/List;")), ("setIsSyncable", format!("({A}I)V")), ("cancelSync", format!("({A})V")),
            ("addPeriodicSync", format!("({A}Landroid/os/Bundle;J)V")), ("removePeriodicSync", format!("({A}Landroid/os/Bundle;)V")),
            ("requestSync", format!("({A}Landroid/os/Bundle;)V")), ("requestSync", "(Landroid/content/SyncRequest;)V".into())] {
            if !c.methods.iter().any(|m| m.name == n && m.signature == s) { c.methods.push(m(n, &s, 9)); }
        }
    }

    /// Etiqueta y uid con que el hilo marca su tráfico; -1 si ninguno.
    pub(crate) fn traffic17_dispatch(&mut self, args: &[u32], name: &str) -> Option<Result<Outcome, VmError>> {
        let what = if name.ends_with("ThreadStatsTag") { "tag" } else if name.ends_with("ThreadStatsUid") { "uid" } else { return None };
        let key = (TRAFFIC.to_string(), format!("a2:{what}:{}", self.monitor_tid), "I".to_string());
        let old = self.statics.get(&key).copied().unwrap_or(u32::MAX) as i32;
        if name.starts_with("clear") { self.statics.insert(key, u32::MAX); } else if !name.starts_with("getThread") {
            self.statics.insert(key, args.first().copied().unwrap_or(0));
        }
        Some(Ok(if name.starts_with("get") { Outcome::ReturnInt(old) } else { Outcome::ReturnVoid }))
    }

    fn account_parts(&self, h: u32) -> (String, String) {
        let part = |n: &str| self.string_value(self.obj_field(h, ACCOUNT, n, STR)).unwrap_or("").to_string();
        (part("name"), part("type"))
    }

    pub(crate) fn account17_dispatch(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = a(0);
        let read = |vm: &mut Vm, h: u32, parcel: u32| -> Result<(), VmError> {
            for f in ["name", "type"] {
                let v = match vm.call_instance(parcel, "readString", "()Ljava/lang/String;", &[parcel])? { Outcome::ReturnObject(v) => v, _ => 0 };
                vm.set_obj_field(h, ACCOUNT, f, STR, v);
            }
            Ok(())
        };
        if declaring == MAKER {
            return match name {
                "createFromParcel" => Some((|| {
                    let h = self.alloc_object(ACCOUNT)?;
                    read(self, h, a(1))?;
                    Ok(Outcome::ReturnObject(h))
                })()),
                "newArray" => Some(self.alloc_array(&format!("[{ACCOUNT}"), a(1) as usize).map(Outcome::ReturnObject)),
                _ => None,
            };
        }
        Some(Ok(match name {
            "equals" => Outcome::ReturnInt((me == a(1) || (self.object_class(a(1)) == Some(ACCOUNT) && self.account_parts(me) == self.account_parts(a(1)))) as i32),
            "hashCode" => {
                let hash = |t: &str| t.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32));
                let (n, t) = self.account_parts(me);
                Outcome::ReturnInt((17i32.wrapping_mul(31).wrapping_add(hash(&n))).wrapping_mul(31).wrapping_add(hash(&t)))
            }
            "toString" => { let (n, t) = self.account_parts(me); Outcome::ReturnObject(self.alloc_string(&format!("Account {{name={n}, type={t}}}"))) }
            "describeContents" => Outcome::ReturnInt(0),
            "writeToParcel" => {
                for f in ["name", "type"] {
                    let v = self.obj_field(me, ACCOUNT, f, STR);
                    if let Err(e) = self.call_instance(a(1), "writeString", "(Ljava/lang/String;)V", &[a(1), v]) { return Some(Err(e)); }
                }
                Outcome::ReturnVoid
            }
            "<init>" if sig == "(Landroid/os/Parcel;)V" => return Some(read(self, me, a(1)).map(|_| Outcome::ReturnVoid)),
            _ => return None,
        }))
    }

    pub(crate) fn sync17_dispatch(&mut self, args: &[u32], name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let text = |vm: &Vm, h: u32| vm.string_value(h).unwrap_or("").to_string();
        let key = (text(self, self.obj_field(a(0), ACCOUNT, "name", STR)), text(self, self.obj_field(a(0), ACCOUNT, "type", STR)), text(self, a(1)));
        let now = self.sync_choices.get(&key).copied().unwrap_or_default();
        Some(Ok(match name {
            "getIsSyncable" => Outcome::ReturnInt(now.syncable),
            "getSyncAutomatically" => Outcome::ReturnInt(now.auto as i32),
            "setIsSyncable" => { self.sync_choices.insert(key, Choice { syncable: (a(2) as i32).clamp(-1, 1), ..now }); Outcome::ReturnVoid }
            "setSyncAutomatically" => { self.sync_choices.insert(key, Choice { auto: a(2) != 0, ..now }); Outcome::ReturnVoid }
            "getSyncAdapterTypes" => return Some(self.alloc_array(&format!("[{ADAPTER}"), 0).map(Outcome::ReturnObject)),
            "getCurrentSyncs" | "getPeriodicSyncs" => {
                let list = match self.alloc_object("Ljava/util/ArrayList;") { Ok(h) => h, Err(e) => return Some(Err(e)) };
                return Some(self.call_instance(list, "<init>", "()V", &[list]).map(|_| Outcome::ReturnObject(list)));
            }
            "requestSync" | "addPeriodicSync" => {
                self.log_framework(format!("ContentResolver.{name}: no hay gestor de sincronización; no se ejecuta"));
                Outcome::ReturnVoid
            }
            "cancelSync" | "removePeriodicSync" => Outcome::ReturnVoid,
            _ => return None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_cuenta_guarda_sus_preferencias() {
        let _turn = crate::profile_turn();
        let mut vm = Vm::empty();
        vm.switch_api_profile(crate::profile::ApiProfile::Android17);
        let acc = |vm: &mut Vm, n: &str| {
            let (h, n, t) = (vm.alloc_object(ACCOUNT).unwrap(), vm.alloc_string(n), vm.alloc_string("tipo"));
            vm.set_obj_field(h, ACCOUNT, "name", STR, n);
            vm.set_obj_field(h, ACCOUNT, "type", STR, t);
            h
        };
        let (x, y, auth) = (acc(&mut vm, "x"), acc(&mut vm, "y"), vm.alloc_string("contactos"));
        vm.call_static_sig(CR, "setSyncAutomatically", "(Landroid/accounts/Account;Ljava/lang/String;Z)V", &[x, auth, 1]).unwrap();
        let on = |vm: &mut Vm, h: u32| matches!(vm.call_static_sig(CR, "getSyncAutomatically", "(Landroid/accounts/Account;Ljava/lang/String;)Z", &[h, auth]), Ok(Outcome::ReturnInt(1)));
        assert!(on(&mut vm, x));
        assert!(!on(&mut vm, y));
        let Ok(Outcome::ReturnObject(list)) = vm.call_static_sig(CR, "getSyncAdapterTypes", "()[Landroid/content/SyncAdapterType;", &[]) else { panic!() };
        assert_ne!(list, 0);
        // Iguales por contenido, no por objeto.
        let twin = acc(&mut vm, "x");
        let same = |vm: &mut Vm, o: u32| matches!(vm.call_instance(x, "equals", "(Ljava/lang/Object;)Z", &[x, o]), Ok(Outcome::ReturnInt(1)));
        assert!(same(&mut vm, twin) && !same(&mut vm, y));
        let hash = |vm: &mut Vm, o: u32| match vm.call_instance(o, "hashCode", "()I", &[o]) { Ok(Outcome::ReturnInt(h)) => h, _ => panic!() };
        assert_eq!(hash(&mut vm, x), hash(&mut vm, twin));
    }
}
