//! Ayudas del sistema que las apps de Android 17 usan de paso: comprobaciones,
//! tamaños legibles, texto bidireccional y variantes "AsUser" del único usuario.
use super::*;

const BYTES: &str = "Landroid/text/format/Formatter$BytesResult;";
const OBJ: &str = "Ljava/lang/Object;";
const RULE: &str = "Landroid/app/AutomaticZenRule";
const CSL: &str = "Landroid/content/res/ColorStateList;";
const STR: &str = "Ljava/lang/String;";

/// Formatter.formatBytes: unidades de 1000 y tantos decimales como pide el tamaño.
fn readable(bytes: i64, short: bool) -> (String, &'static str) {
    const UNITS: [&str; 6] = ["B", "kB", "MB", "GB", "TB", "PB"];
    let mut v = bytes.unsigned_abs() as f64;
    let mut unit = 0;
    while v > 900.0 && unit + 1 < UNITS.len() { v /= 1000.0; unit += 1; }
    let digits = if unit == 0 || v >= 100.0 { 0 } else if v < 1.0 { 2 } else if v < 10.0 { if short { 1 } else { 2 } } else if short { 0 } else { 2 };
    (format!("{}{v:.digits$}", if bytes < 0 { "-" } else { "" }), UNITS[unit])
}

/// `android.util.MathUtils` con números de 32 bits; `None` lo que no se usa.
fn math_utils(name: &str, sig: &str, args: &[u32]) -> Option<i32> {
    let f = |i: usize| f32::from_bits(args.get(i).copied().unwrap_or(0));
    let int = |i: usize| args.get(i).copied().unwrap_or(0) as i32;
    let v = match (name, sig) {
        ("norm" | "lerpInv", "(FFF)F") => if f(0) == f(1) { 0.0 } else { (f(2) - f(0)) / (f(1) - f(0)) },
        ("lerp", "(FFF)F") => f(0) + (f(1) - f(0)) * f(2),
        ("lerp", "(IIF)F") => int(0) as f32 + (int(1) - int(0)) as f32 * f(2),
        ("constrain", "(FFF)F") => if f(0) < f(1) { f(1) } else if f(0) > f(2) { f(2) } else { f(0) },
        ("constrain", "(III)I") => return Some(if int(0) < int(1) { int(1) } else { int(0).min(int(2)) }),
        ("sqrt", "(F)F") => f(0).sqrt(),
        ("log", "(F)F") => f(0).ln(),
        ("exp", "(F)F") => f(0).exp(),
        ("sq", "(F)F") => f(0) * f(0),
        ("pow", "(FF)F") => f(0).powf(f(1)),
        ("abs", "(F)F") => f(0).abs(),
        ("max", "(FF)F") => f(0).max(f(1)),
        ("min", "(FF)F") => f(0).min(f(1)),
        _ => return None,
    };
    Some(v.to_bits() as i32)
}

#[test]
fn math_utils_gives_the_brightness_percentage() {
    let call = |n: &str, s: &str, a: &[f32]| f32::from_bits(math_utils(n, s, &a.iter().map(|v| v.to_bits()).collect::<Vec<_>>()).unwrap() as u32);
    assert_eq!(call("norm", "(FFF)F", &[0.0, 1.0, 0.25]), 0.25);
    assert_eq!(call("constrain", "(FFF)F", &[3.0, 0.0, 1.0]), 1.0);
    let half = math_utils("lerp", "(IIF)F", &[0, 65535, 0.5f32.to_bits()]).unwrap();
    assert_eq!(f32::from_bits(half as u32), 32767.5);
}

impl Vm {
    pub(crate) fn helpers17_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        let int = |v: i32| Some(Ok(Outcome::ReturnInt(v)));
        let obj = |h: u32| Some(Ok(Outcome::ReturnObject(h)));
        match name {
            "checkNotNull" | "checkNotNullWithName" if declaring == "Lcom/android/internal/util/Preconditions;" =>
                Some(if recv == 0 { Err(VmError::NullPointer { pc: 0 }) } else { Ok(Outcome::ReturnObject(recv)) }),
            "contains" if declaring == "Lcom/android/internal/util/ArrayUtils;" && sig == "([Ljava/lang/Object;Ljava/lang/Object;)Z" => {
                for i in 0..self.array_len(recv).unwrap_or(0) {
                    let x = self.array_get_at(recv, i).unwrap_or(0) as u32;
                    if x == a(1) { return int(1); }
                    if x == 0 || a(1) == 0 { continue; }
                    match self.call_instance(x, "equals", "(Ljava/lang/Object;)Z", &[x, a(1)]) { Ok(Outcome::ReturnInt(0)) => {} Ok(_) => return int(1), Err(e) => return Some(Err(e)) }
                }
                int(0)
            }
            "isEmpty" if matches!(declaring, "Lcom/android/internal/util/CollectionUtils;" | "Lcom/android/internal/util/ArrayUtils;") => {
                if recv == 0 { return int(1); }
                if sig.starts_with("([") { return int((self.array_len(recv).unwrap_or(0) == 0) as i32); }
                Some(self.call_instance(recv, "isEmpty", "()Z", &[recv]))
            }
            // Sin mezcla de sentidos el texto queda igual.
            "unicodeWrap" if declaring == "Landroid/text/BidiFormatter;" => obj(a(1)),
            "combineMeasuredStates" if sig == "(II)I" => int((recv | a(1)) as i32),
            "formatFileSize" | "formatShortFileSize" if sig.starts_with("(Landroid/content/Context;J)") => {
                if recv == 0 { return obj(0); }
                let (v, unit) = readable((a(1) as u64 | (a(2) as u64) << 32) as i64, name == "formatShortFileSize");
                obj(self.alloc_string(&format!("{v} {unit}")))
            }
            "formatBytes" if sig.ends_with(BYTES) => Some((|| {
                let bytes = (a(1) as u64 | (a(2) as u64) << 32) as i64;
                // FLAG_SHORTER
                let (v, unit) = readable(bytes, a(3) & 1 != 0);
                let r = self.alloc_object(BYTES)?;
                self.local_roots.push(r);
                for (f, t) in [("value", v.as_str()), ("units", unit), ("unitsContentDescription", unit)] {
                    let h = self.alloc_string(t);
                    self.set_obj_field(r, BYTES, f, STR, h);
                }
                self.local_roots.pop();
                Ok(Outcome::ReturnObject(r))
            })()),
            // MediaStore.Files.getContentUri(volumen[, id]).
            "getContentUri" if declaring == "Landroid/provider/MediaStore$Files;" => {
                let volume = self.string_value(recv).unwrap_or("external").to_string();
                let id = if sig.starts_with("(Ljava/lang/String;J)") { format!("/{}", a(1) as u64 | (a(2) as u64) << 32) } else { String::new() };
                let text = self.alloc_string(&format!("content://media/{volume}/file{id}"));
                Some(self.call_static_sig("Landroid/net/Uri;", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[text]))
            }
            // El mismo adaptador, apagado, que da BluetoothAdapter.getDefaultAdapter().
            "getAdapter" if declaring == "Landroid/bluetooth/BluetoothManager;" =>
                Some(self.call_static_sig("Landroid/bluetooth/BluetoothAdapter;", "getDefaultAdapter", "()Landroid/bluetooth/BluetoothAdapter;", &[])),
            "isManualActive" if declaring == "Landroid/service/notification/ZenModeConfig;" => int(0),
            _ if declaring.starts_with(RULE) => self.zen_rule_call(declaring, args, sig, name),
            "setTextAlignment" if sig == "(I)V" => {
                self.ensure_view_node(recv)?.text_alignment = a(1) as i32;
                self.force_render = true;
                Some(Ok(Outcome::ReturnVoid))
            }
            "getTextAlignment" if sig == "()I" => int(match self.find_view_node_mut(recv)?.text_alignment { 0 => 1, v => v }),
            "getRingtone" if declaring == "Landroid/media/RingtoneManager;" => Some(self.alloc_object("Landroid/media/Ringtone;").map(Outcome::ReturnObject)),
            // ColorStateList.isStateful: la primera entrada pide algún estado.
            "isStateful" if declaring == CSL => {
                let specs = self.obj_field(recv, CSL, "mStateSpecs", "[[I");
                if specs != 0 {
                    let first = self.array_get_at(specs, 0).unwrap_or(0) as u32;
                    return int((first != 0 && self.array_len(first).unwrap_or(0) > 0) as i32);
                }
                let first = self.obj_field(recv, CSL, "csl:0:states", STR);
                int(self.string_value(first).is_some_and(|t| !t.is_empty()) as i32)
            }
            // Ninguna VPN configurada.
            "getVpnConfig" | "getLegacyVpnInfo" if declaring == "Landroid/net/VpnManager;" => obj(0),
            _ if declaring == "Landroid/util/MathUtils;" => math_utils(name, sig, args).map(|v| Ok(Outcome::ReturnInt(v))),
            "createContextAsUser" => obj(recv),
            "startActivityAsUser" if sig.starts_with("(Landroid/content/Intent;") =>
                Some(self.start_activity_intent(a(1), recv).map(|_| Outcome::ReturnVoid)),
            "getUser" if sig == "()Landroid/os/UserHandle;" && self.object_class(recv).map(str::to_string).is_some_and(|c| self.class_is(&c, "Landroid/content/Context;")) =>
                Some(self.user_handle(0).map(Outcome::ReturnObject)),
            "createPackageContextAsUser" => Some(self.call_instance(recv, "createPackageContext", "(Ljava/lang/String;I)Landroid/content/Context;", &[recv, a(1), a(2)])),
            "getInstalledApplicationsAsUser" => Some(self.call_instance(recv, "getInstalledApplications", "(I)Ljava/util/List;", &[recv, 0])),
            "getInstalledPackagesAsUser" => Some(self.call_instance(recv, "getInstalledPackages", "(I)Ljava/util/List;", &[recv, 0])),
            "resolveActivityAsUser" if sig.starts_with("(Landroid/content/Intent;I") => Some(self.call_instance(recv, "resolveActivity", "(Landroid/content/Intent;I)Landroid/content/pm/ResolveInfo;", &[recv, a(1), a(2)])),
            "toShortString" if declaring == "Landroid/content/ComponentName;" => Some(self.call_instance(recv, "flattenToShortString", "()Ljava/lang/String;", &[recv]).map(|r| match r {
                Outcome::ReturnObject(h) => { let t = format!("{{{}}}", self.string_value(h).unwrap_or("")); Outcome::ReturnObject(self.alloc_string(&t)) }
                r => r,
            })),
            _ => None,
        }
    }

    /// AutomaticZenRule y su Builder: los datos de un modo, guardados en la regla.
    fn zen_rule_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let rule = format!("{RULE};");
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if declaring != rule {
            return match name {
                "<init>" if sig == "(Ljava/lang/String;Landroid/net/Uri;)V" => Some((|| {
                    let r = self.alloc_object(&rule)?;
                    self.set_obj_field(a(0), declaring, "a2:rule", OBJ, r);
                    self.set_obj_field(r, &rule, "a2:Name", OBJ, a(1));
                    self.set_obj_field(r, &rule, "a2:ConditionId", OBJ, a(2));
                    self.set_obj_field(r, &rule, "a2:Enabled", "I", 1);
                    Ok(Outcome::ReturnVoid)
                })()),
                "build" => Some(Ok(Outcome::ReturnObject(self.obj_field(a(0), declaring, "a2:rule", OBJ)))),
                _ => {
                    let prop = name.strip_prefix("set")?;
                    let r = self.obj_field(a(0), declaring, "a2:rule", OBJ);
                    let kind = if sig.starts_with("(L") { OBJ } else { "I" };
                    self.set_obj_field(r, &rule, &format!("a2:{prop}"), kind, a(1));
                    Some(Ok(Outcome::ReturnObject(a(0))))
                }
            };
        }
        let prop = name.strip_prefix("get").or_else(|| name.strip_prefix("is"))?;
        if !sig.starts_with("()") { return None; }
        let object = sig.starts_with("()L");
        let v = self.obj_field(a(0), &rule, &format!("a2:{prop}"), if object { OBJ } else { "I" });
        if sig.ends_with(")J") { return None; }
        Some(Ok(if object { Outcome::ReturnObject(v) } else { Outcome::ReturnInt(v as i32) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_tamanos_se_leen_como_en_android() {
        assert_eq!(readable(0, false), ("0".into(), "B"));
        assert_eq!(readable(4_270_000_000, false), ("4.27".into(), "GB"));
        assert_eq!(readable(4_270_000_000, true), ("4.3".into(), "GB"));
        assert_eq!(readable(950, false), ("0.95".into(), "kB"));
        assert_eq!(readable(128_000_000_000, false), ("128".into(), "GB"));
    }

    #[test]
    fn un_rectangulo_con_area_no_esta_vacio() {
        const R: &str = "Landroid/graphics/RectF;";
        let mut vm = Vm::empty();
        vm.switch_api_profile(crate::profile::ApiProfile::Android17);
        let r = vm.alloc_object(R).unwrap();
        let empty = |vm: &mut Vm| match vm.call_instance(r, "isEmpty", "()Z", &[r]) { Ok(Outcome::ReturnInt(v)) => v, _ => -1 };
        assert_eq!(empty(&mut vm), 1);
        for (k, v) in [("right", 10.0f32), ("bottom", 4.0)] { vm.set_obj_field(r, R, k, "F", v.to_bits()); }
        assert_eq!(empty(&mut vm), 0);
    }

    #[test]
    fn la_regla_guarda_lo_que_pone_su_builder() {
        const B: &str = "Landroid/app/AutomaticZenRule$Builder;";
        let mut vm = Vm::empty();
        vm.switch_api_profile(crate::profile::ApiProfile::Android17);
        let b = vm.alloc_object(B).unwrap();
        let name = vm.alloc_string("No molestar");
        assert!(vm.zen_rule_call(B, &[b, name, 0], "(Ljava/lang/String;Landroid/net/Uri;)V", "<init>").is_some());
        let Some(Ok(Outcome::ReturnObject(rule))) = vm.zen_rule_call(B, &[b], "()Landroid/app/AutomaticZenRule;", "build") else { panic!() };
        assert!(matches!(vm.zen_rule_call("Landroid/app/AutomaticZenRule;", &[rule], "()Ljava/lang/String;", "getName"), Some(Ok(Outcome::ReturnObject(h))) if h == name));
        assert!(matches!(vm.zen_rule_call("Landroid/app/AutomaticZenRule;", &[rule], "()Z", "isEnabled"), Some(Ok(Outcome::ReturnInt(1)))));
    }

    #[test]
    fn check_not_null_devuelve_lo_mismo() {
        let mut vm = Vm::empty();
        let s = vm.alloc_string("x");
        const P: &str = "Lcom/android/internal/util/Preconditions;";
        assert!(matches!(vm.helpers17_call(P, &[s], "(Ljava/lang/Object;)Ljava/lang/Object;", "checkNotNull"), Some(Ok(Outcome::ReturnObject(h))) if h == s));
        assert!(matches!(vm.helpers17_call(P, &[0], "(Ljava/lang/Object;)Ljava/lang/Object;", "checkNotNull"), Some(Err(_))));
    }
}
