//! Formularios de `org.apache.http`: parejas nombre/valor y su paso a
//! `application/x-www-form-urlencoded`. Las usan los servicios de cuentas
//! aunque la petición la envíe otra biblioteca.
use crate::object::{MethodInfo, MethodKind, NativeFn};
use crate::{Outcome, Vm, VmError};

pub(crate) const PAIR: &str = "Lorg/apache/http/message/BasicNameValuePair;";
pub(crate) const NAME_VALUE: &str = "Lorg/apache/http/NameValuePair;";
const UTILS: &str = "Lorg/apache/http/client/utils/URLEncodedUtils;";
const STR: &str = "Ljava/lang/String;";

/// Como `URLEncoder`: letras, cifras y `.-*_` tal cual, el espacio es `+`.
fn encode(bytes: &[u8], out: &mut String) {
    for b in bytes {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'*' | b'_' => out.push(*b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
}

impl Vm {
    pub(crate) fn register_forms(&mut self) {
        let native = |n: &str, s: &str, flags: u32| MethodInfo { name: n.into(), access_flags: flags, signature: s.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) };
        self.classes.insert(UTILS.into(), crate::object::ClassInfo {
            descriptor: UTILS.into(), superclass: Some("Ljava/lang/Object;".into()), static_fields: vec![], instance_fields: vec![],
            methods: vec![native("format", "(Ljava/util/List;Ljava/lang/String;)Ljava/lang/String;", 9)],
        });
        if let Some(c) = self.classes.get_mut(PAIR) {
            if !c.methods.iter().any(|m| m.name == "toString" && m.signature.starts_with("()")) { c.methods.push(native("toString", "()Ljava/lang/String;", 1)); }
        }
    }

    /// Un `List` cualquiera, también los que trae la app.
    fn list_values(&mut self, list: u32) -> Result<Vec<u32>, VmError> {
        let n = match self.call_instance(list, "size", "()I", &[list])? { Outcome::ReturnInt(n) => n.max(0) as u32, _ => 0 };
        (0..n).map(|i| Ok(match self.call_instance(list, "get", "(I)Ljava/lang/Object;", &[list, i])? { Outcome::ReturnObject(h) => h, _ => 0 })).collect()
    }

    fn pair_text(&mut self, pair: u32, method: &str) -> Result<Option<String>, VmError> {
        Ok(match self.call_instance(pair, method, "()Ljava/lang/String;", &[pair])? {
            Outcome::ReturnObject(h) if h != 0 => self.string_value(h).map(str::to_string),
            _ => None,
        })
    }

    pub(crate) fn forms_dispatch(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = a(0);
        match (declaring, name) {
            (PAIR, "<init>") if sig == "(Ljava/lang/String;Ljava/lang/String;)V" => {
                if a(1) == 0 { return Some(Err(VmError::Throw("Ljava/lang/IllegalArgumentException;".into(), "Name may not be null".into()))); }
                self.set_obj_field(me, PAIR, "name", STR, a(1));
                self.set_obj_field(me, PAIR, "value", STR, a(2));
                Some(Ok(Outcome::ReturnVoid))
            }
            (PAIR, "getName") => Some(Ok(Outcome::ReturnObject(self.obj_field(me, PAIR, "name", STR)))),
            (PAIR, "getValue") => Some(Ok(Outcome::ReturnObject(self.obj_field(me, PAIR, "value", STR)))),
            (PAIR, "toString") => Some((|| {
                let name = self.pair_text(me, "getName")?.unwrap_or_default();
                let text = match self.pair_text(me, "getValue")? { Some(v) => format!("{name}={v}"), None => name };
                Ok(Outcome::ReturnObject(self.alloc_string(&text)))
            })()),
            (UTILS, "format") => Some((|| {
                let mut out = String::new();
                for p in self.list_values(a(0))? {
                    let (n, v) = (self.pair_text(p, "getName")?.unwrap_or_default(), self.pair_text(p, "getValue")?.unwrap_or_default());
                    if !out.is_empty() { out.push('&'); }
                    encode(n.as_bytes(), &mut out);
                    out.push('=');
                    encode(v.as_bytes(), &mut out);
                }
                Ok(Outcome::ReturnObject(self.alloc_string(&out)))
            })()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Por las llamadas de una app, con el perfil de Android 17.
    #[test]
    fn las_parejas_guardan_y_se_codifican() {
        let _turn = crate::profile_turn();
        let mut vm = Vm::empty();
        vm.switch_api_profile(crate::profile::ApiProfile::Android17);
        let list = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
        vm.call_instance(list, "<init>", "()V", &[list]).unwrap();
        for (n, v) in [("a b", "ñ&="), ("c", "1.2-3_4*~")] {
            let (p, n, v) = (vm.alloc_object(PAIR).unwrap(), vm.alloc_string(n), vm.alloc_string(v));
            vm.call_instance(p, "<init>", "(Ljava/lang/String;Ljava/lang/String;)V", &[p, n, v]).unwrap();
            assert!(matches!(vm.call_instance(p, "getName", "()Ljava/lang/String;", &[p]), Ok(Outcome::ReturnObject(h)) if h == n));
            assert!(matches!(vm.call_instance(p, "getValue", "()Ljava/lang/String;", &[p]), Ok(Outcome::ReturnObject(h)) if h == v));
            vm.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, p]).unwrap();
        }
        let set = vm.alloc_string("UTF-8");
        let Ok(Outcome::ReturnObject(h)) = vm.call_static_sig(UTILS, "format", "(Ljava/util/List;Ljava/lang/String;)Ljava/lang/String;", &[list, set]) else { panic!() };
        assert_eq!(vm.string_value(h), Some("a+b=%C3%B1%26%3D&c=1.2-3_4*%7E"));
    }
}
