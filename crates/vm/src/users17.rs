//! El único usuario del dispositivo: UserHandle y lo que da UserManager.
use crate::*;

const HANDLE: &str = "Landroid/os/UserHandle;";
const PER_USER: u32 = 100_000;

impl Vm {
    pub(crate) fn register_users17(&mut self) {
        use crate::android::{cls, nm};
        let sm = |n: &str, s: &str| MethodInfo { access_flags: 9, ..nm(n, s) };
        let mut info = cls(HANDLE, Some("Ljava/lang/Object;"), vec![], vec![
            nm("<init>", "(I)V"), nm("getIdentifier", "()I"), nm("hashCode", "()I"), nm("equals", "(Ljava/lang/Object;)Z"), nm("toString", "()Ljava/lang/String;"),
            nm("isSystem", "()Z"), nm("isOwner", "()Z"), nm("describeContents", "()I"),
            sm("myUserId", "()I"), sm("getCallingUserId", "()I"), sm("getUserId", "(I)I"), sm("getAppId", "(I)I"), sm("getUid", "(II)I"), sm("isSameApp", "(II)Z"),
            sm("of", "(I)Landroid/os/UserHandle;"), sm("getUserHandleForUid", "(I)Landroid/os/UserHandle;"),
        ]);
        for (name, id) in [("SYSTEM", 0i32), ("OWNER", 0), ("ALL", -1), ("CURRENT", -2)] {
            info.static_fields.push(FieldInfo { name: name.into(), type_desc: HANDLE.into(), access_flags: 0x19 });
            // Al volver a este perfil siguen siendo los mismos objetos.
            if self.statics.contains_key(&(HANDLE.to_string(), name.to_string(), HANDLE.to_string())) { continue; }
            let h = self.push_object(Object { class: HANDLE.into(), fields: Default::default(), kind: ObjectKind::Ordinary, marked: false });
            self.set_obj_field(h, HANDLE, "mHandle", "I", id as u32);
            self.statics.insert((HANDLE.into(), name.into(), HANDLE.into()), h);
        }
        self.classes.insert(HANDLE.into(), info);
        if let Some(build) = self.classes.get_mut("Landroid/os/Build;").filter(|b| !b.methods.iter().any(|m| m.name == "getSerial")) { build.methods.push(sm("getSerial", "()Ljava/lang/String;")); }
    }

    /// UserInfo del único usuario: el del sistema, completo y administrador.
    fn user_info(&mut self) -> Result<u32, VmError> {
        const INFO: &str = "Landroid/content/pm/UserInfo;";
        const STRING: &str = "Ljava/lang/String;";
        // PRIMARY | ADMIN | INITIALIZED | FULL | SYSTEM | MAIN.
        const FLAGS: u32 = 0x1 | 0x2 | 0x10 | 0x400 | 0x800 | 0x4000;
        let h = self.alloc_object(INFO)?;
        self.local_roots.push(h);
        self.set_obj_field(h, INFO, "flags", "I", FLAGS);
        for (field, text) in [("name", "Owner"), ("userType", "android.os.usertype.full.SYSTEM")] {
            let t = self.alloc_string(text);
            self.set_obj_field(h, INFO, field, STRING, t);
        }
        self.local_roots.pop();
        Ok(h)
    }

    pub(crate) fn user_handle(&mut self, id: u32) -> Result<u32, VmError> {
        if id == 0 {
            if let Some(h) = self.statics.get(&(HANDLE.to_string(), "SYSTEM".to_string(), HANDLE.to_string())) { return Ok(*h); }
        }
        let h = self.alloc_object(HANDLE)?;
        self.set_obj_field(h, HANDLE, "mHandle", "I", id);
        Ok(h)
    }

    pub(crate) fn users17_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let id = |vm: &Vm, h: u32| vm.obj_field(h, HANDLE, "mHandle", "I");
        let int = |v: u32| Outcome::ReturnInt(v as i32);
        if name == "getLocales" {
            // Idiomas con recursos: el del dispositivo.
            let l = self.fmt_default_locale();
            return Some((|| {
                let Outcome::ReturnObject(tag) = self.call_instance(l, "toLanguageTag", "()Ljava/lang/String;", &[l])? else { return Ok(Outcome::ReturnObject(0)) };
                self.local_roots.push(tag);
                let list = self.alloc_array("[Ljava/lang/String;", 1);
                self.local_roots.pop();
                let list = list?;
                self.array_set(list, 0, u64::from(tag), 0)?;
                Ok(Outcome::ReturnObject(list))
            })());
        }
        if declaring != HANDLE {
            return match name {
                "myUserHandle" | "getUserForSerialNumber" => Some(self.user_handle(0).map(Outcome::ReturnObject)),
                "getSerialNumberForUser" => Some(Ok(Outcome::ReturnWide(if a(1) != 0 && id(self, a(1)) == 0 { 0 } else { -1 }))),
                "getUserProfiles" => Some(self.user_handle(0).and_then(|h| self.new_list(&[h])).map(Outcome::ReturnObject)),
                "getUserCount" => Some(Ok(int(1))),
                "getUserInfo" if a(1) == 0 => Some(self.user_info().map(Outcome::ReturnObject)),
                "getUserInfo" => Some(Ok(Outcome::ReturnObject(0))),
                "getUsers" | "getAliveUsers" | "getProfiles" => Some(self.user_info().and_then(|h| {
                    self.local_roots.push(h);
                    let list = self.new_list(&[h]);
                    self.local_roots.pop();
                    list
                }).map(Outcome::ReturnObject)),
                _ => None,
            };
        }
        Some(Ok(match name {
            "<init>" if sig == "(I)V" => { self.set_obj_field(recv, HANDLE, "mHandle", "I", a(1)); Outcome::ReturnVoid }
            "getIdentifier" | "hashCode" => int(id(self, recv)),
            "isSystem" | "isOwner" => int(u32::from(id(self, recv) == 0)),
            "equals" => int(u32::from(self.object_class(a(1)) == Some(HANDLE) && id(self, a(1)) == id(self, recv))),
            "toString" => { let t = format!("UserHandle{{{}}}", id(self, recv) as i32); Outcome::ReturnObject(self.alloc_string(&t)) }
            "myUserId" | "getCallingUserId" | "describeContents" => int(0),
            "getUserId" => int(a(0) / PER_USER),
            "getAppId" => int(a(0) % PER_USER),
            "getUid" => int(a(0) * PER_USER + a(1) % PER_USER),
            "isSameApp" => int(u32::from(a(0) % PER_USER == a(1) % PER_USER)),
            "of" => return Some(self.user_handle(a(0)).map(Outcome::ReturnObject)),
            "getUserHandleForUid" => return Some(self.user_handle(a(0) / PER_USER).map(Outcome::ReturnObject)),
            _ => return None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_excepciones_del_sistema_ensenan_sus_constructores() {
        let mut vm = Vm::empty();
        let ctors = vm.public_ctors("Ljava/io/IOException;");
        assert!(ctors.iter().any(|m| m.signature == "(Ljava/lang/String;)V"));
        assert_eq!(vm.users17_call(HANDLE, 0, &[1_010_002], "(I)I", "getUserId").unwrap().unwrap(), Outcome::ReturnInt(10));
    }
}
