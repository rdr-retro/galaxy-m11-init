//! Extras de Bundle e Intent con su tipo, y `long` de 64 bits (también en
//! SharedPreferences). Los objetos se guardan donde siempre, en `extra:clave`;
//! los primitivos llevan además `extra-type:clave` y, si son anchos, `#hi`.
use crate::*;

const OBJ: &str = "Ljava/lang/Object;";
const PREFS: &str = "Landroid/content/SharedPreferences;";
const EDITOR: &str = "Landroid/content/SharedPreferences$Editor;";

/// Tipo primitivo que guarda o devuelve el método, si es uno de los de extras.
fn prim(name: &str, sig: &str, put: bool) -> Option<u8> {
    let (base, ty) = if put {
        let b = *sig.strip_prefix("(Ljava/lang/String;")?.as_bytes().first()?;
        (name.strip_prefix("put")?, b)
    } else {
        if !sig.starts_with("(Ljava/lang/String;") { return None; }
        let n = name.strip_prefix("get")?;
        (n.strip_suffix("Extra").unwrap_or(n), *sig.as_bytes().last()?)
    };
    let want = match ty { b'Z' => "Boolean", b'B' => "Byte", b'C' => "Char", b'S' => "Short", b'I' => "Int", b'J' => "Long", b'F' => "Float", b'D' => "Double", _ => return None };
    (base == want || put && base == "Extra").then_some(ty)
}

impl Vm {
    fn extra_word(&self, h: u32, class: &str, name: &str, ty: &str) -> Option<u32> {
        self.object(h)?.fields.get(&(class.to_string(), name.to_string(), ty.to_string())).map(|v| *v as u32)
    }

    /// Valor completo de un extra ancho.
    pub(crate) fn extra_wide(&self, h: u32, class: &str, key: &str) -> Option<i64> {
        let lo = self.extra_word(h, class, &format!("extra:{key}"), OBJ)?;
        Some(match self.extra_word(h, class, &format!("extra:{key}#hi"), "J") {
            Some(hi) => (u64::from(hi) << 32 | u64::from(lo)) as i64,
            None => i64::from(lo as i32),
        })
    }

    pub(crate) fn set_extra_wide(&mut self, h: u32, class: &str, key: &str, v: i64) {
        self.set_obj_field(h, class, &format!("extra:{key}"), OBJ, v as u32);
        self.set_obj_field(h, class, &format!("extra:{key}#hi"), "J", (v as u64 >> 32) as u32);
    }

    fn drop_extra(&mut self, h: u32, class: &str, key: &str, all: bool) {
        let Some(o) = self.heap.get_mut(h.wrapping_sub(1) as usize) else { return };
        let mut drop = vec![(format!("extra:{key}#hi"), "J"), (format!("extra-type:{key}"), "C")];
        if all { drop.push((format!("extra:{key}"), OBJ)); }
        for (n, t) in drop { o.fields.remove(&(class.to_string(), n, t.to_string())); }
    }

    pub(crate) fn box_wide(&mut self, ty: u8, v: i64) -> u32 {
        match ty {
            b'J' => self.push_object(Object { class: "Ljava/lang/Long;".into(), fields: Default::default(), kind: ObjectKind::BoxedLong(v), marked: false }),
            b'D' => self.push_object(Object { class: "Ljava/lang/Double;".into(), fields: Default::default(), kind: ObjectKind::BoxedDouble(v as u64), marked: false }),
            _ => self.box_for_type(v as u32, std::str::from_utf8(&[ty]).unwrap_or("I")),
        }
    }

    /// Un valor de SharedPreferences como objeto Java, para `getAll`.
    pub(crate) fn pref_boxed(&mut self, prefs: u32, key: &str) -> u32 {
        let raw = self.obj_field(prefs, PREFS, &format!("extra:{key}"), OBJ);
        let t = self.obj_field(prefs, PREFS, &format!("extra-type:{key}"), "Ljava/lang/String;");
        let ty = match self.string_value(t) { Some("b") => b'Z', Some("i") => b'I', Some("f") => b'F', Some("l") => b'J', _ => return raw };
        let v = if ty == b'J' { self.extra_wide(prefs, PREFS, key).unwrap_or(0) } else { i64::from(raw as i32) };
        self.box_wide(ty, v)
    }

    pub(crate) fn extras_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let prefs = matches!(declaring, PREFS | EDITOR);
        if recv == 0 || !prefs && !matches!(declaring, "Landroid/os/Bundle;" | "Landroid/os/BaseBundle;" | "Landroid/os/PersistableBundle;" | "Landroid/content/Intent;") { return None; }
        let long = |i: usize| wide_arg(args, i);
        let key = self.bundle_key(*args.get(1)?);
        let class = self.object_class(recv)?.to_string();
        if prefs {
            // El resto de tipos de las preferencias los lleva android.rs.
            let key = key?;
            return match (name, prim(name, sig, false)) {
                ("putLong", _) => {
                    let store = if class == EDITOR { self.obj_field(recv, EDITOR, "mPrefs", PREFS) } else { recv };
                    self.set_extra_wide(store, PREFS, &key, long(2));
                    let ty = self.alloc_string("l");
                    self.set_obj_field(store, PREFS, &format!("extra-type:{key}"), "Ljava/lang/String;", ty);
                    self.prefs_save(store);
                    Some(Ok(Outcome::ReturnObject(recv)))
                }
                (_, Some(b'J')) => Some(Ok(Outcome::ReturnWide(self.extra_wide(recv, PREFS, &key).unwrap_or_else(|| long(2))))),
                _ => None,
            };
        }
        if name.starts_with("put") && sig.starts_with("(Ljava/lang/String;") {
            let key = key?;
            self.drop_extra(recv, &class, &key, false);
            let ty = prim(name, sig, true)?;
            if matches!(ty, b'J' | b'D') { self.set_extra_wide(recv, &class, &key, long(2)); }
            else { self.set_obj_field(recv, &class, &format!("extra:{key}"), OBJ, args.get(2).copied().unwrap_or(0)); }
            self.set_obj_field(recv, &class, &format!("extra-type:{key}"), "C", u32::from(ty));
            return Some(Ok(if name == "putExtra" { Outcome::ReturnObject(recv) } else { Outcome::ReturnVoid }));
        }
        if matches!(name, "remove" | "removeExtra") {
            self.drop_extra(recv, &class, &key?, true);
            return Some(Ok(Outcome::ReturnVoid));
        }
        if !name.starts_with("get") || !sig.starts_with("(Ljava/lang/String;") { return None; }
        let key = key?;
        let stored = self.extra_word(recv, &class, &format!("extra-type:{key}"), "C").map(|t| t as u8);
        let raw = self.extra_word(recv, &class, &format!("extra:{key}"), OBJ);
        if let Some(ty) = prim(name, sig, false) {
            // De otro tipo o ausente: el valor por defecto, como en BaseBundle.
            let ok = raw.is_some() && stored.is_none_or(|t| t == ty);
            if matches!(ty, b'J' | b'D') {
                let with_default = sig.ends_with("J)J") || sig.ends_with("D)D");
                let default = if with_default { long(2) } else { 0 };
                return Some(Ok(Outcome::ReturnWide(if ok { self.extra_wide(recv, &class, &key).unwrap_or(0) } else { default })));
            }
            return Some(Ok(Outcome::ReturnInt(if ok { raw.unwrap_or(0) } else { args.get(2).copied().unwrap_or(0) } as i32)));
        }
        let ty = stored?;
        if matches!(name, "get" | "getExtra") {
            let v = self.extra_wide(recv, &class, &key).unwrap_or(0);
            return Some(Ok(Outcome::ReturnObject(self.box_wide(ty, v))));
        }
        // Un primitivo leído como objeto: getString(clave, defecto) o null.
        let default = if sig.starts_with("(Ljava/lang/String;Ljava/lang/String;)") { args.get(2).copied().unwrap_or(0) } else { 0 };
        Some(Ok(Outcome::ReturnObject(default)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_extras_recuerdan_su_tipo() {
        let mut vm = Vm::empty();
        let b = vm.alloc_object("Landroid/os/Bundle;").unwrap();
        let k = vm.alloc_string("k");
        let big: i64 = 1_790_000_000_123;
        vm.call_instance(b, "putLong", "(Ljava/lang/String;J)V", &[b, k, big as u32, (big >> 32) as u32]).unwrap();
        let copy = vm.alloc_object("Landroid/os/Bundle;").unwrap();
        vm.copy_extras(b, copy);
        assert_eq!(vm.call_instance(copy, "getLong", "(Ljava/lang/String;)J", &[copy, k]).unwrap(), Outcome::ReturnWide(big));
        vm.call_instance(b, "putBoolean", "(Ljava/lang/String;Z)V", &[b, k, 0]).unwrap();
        let Ok(Outcome::ReturnObject(v)) = vm.call_instance(b, "get", "(Ljava/lang/String;)Ljava/lang/Object;", &[b, k]) else { panic!() };
        assert_eq!(vm.object_class(v), Some("Ljava/lang/Boolean;"));
        assert_eq!(vm.call_instance(b, "getInt", "(Ljava/lang/String;I)I", &[b, k, 7]).unwrap(), Outcome::ReturnInt(7));
        assert_eq!(vm.call_instance(b, "size", "()I", &[b]).unwrap(), Outcome::ReturnInt(1));
        vm.call_instance(b, "putString", "(Ljava/lang/String;Ljava/lang/String;)V", &[b, k, k]).unwrap();
        assert_eq!(vm.call_instance(b, "get", "(Ljava/lang/String;)Ljava/lang/Object;", &[b, k]).unwrap(), Outcome::ReturnObject(k));
    }
}
