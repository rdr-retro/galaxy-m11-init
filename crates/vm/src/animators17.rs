//! Animadores de Android 3 en adelante: su tiempo, el valor de cada momento
//! y los avisos a quien escucha.
use super::*;
use std::time::{Duration, Instant};

const A: &str = "Landroid/animation/Animator;";
const LIST: &str = "Ljava/util/ArrayList;";
const OBJ: &str = "Ljava/lang/Object;";
const FRAME: Duration = Duration::from_millis(16);
/// Propiedades de una vista que se cambian con su `set…(float)`.
const PROPS: [&str; 10] = ["alpha", "translationX", "translationY", "scaleX", "scaleY", "rotation", "rotationX", "rotationY", "x", "y"];

/// El punto `f` de una lista de valores; en `argb`, cada color por su lado.
fn between(values: &[f64], f: f64, argb: bool) -> f64 {
    let Some(last) = values.len().checked_sub(1) else { return 0.0 };
    if last == 0 { return values[0]; }
    let at = f * last as f64;
    let i = (at.max(0.0) as usize).min(last - 1);
    let (a, b, t) = (values[i], values[i + 1], at - i as f64);
    if !argb { return a + (b - a) * t; }
    let (a, b) = (a as i32 as u32, b as i32 as u32);
    let mixed = [24, 16, 8, 0].iter().fold(0u32, |out, s| {
        let (x, y) = ((a >> s & 0xff) as f64, (b >> s & 0xff) as f64);
        out | ((x + (y - x) * t).round().clamp(0.0, 255.0) as u32) << s
    });
    mixed as i32 as f64
}

impl Vm {
    /// Las fábricas: `ofFloat`, `ofInt`, `ofArgb`, con o sin objeto.
    pub(crate) fn animator17_new(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        if !matches!(name, "ofFloat" | "ofInt" | "ofArgb") { return None; }
        let (class, values) = match sig {
            "([F)Landroid/animation/ValueAnimator;" | "([I)Landroid/animation/ValueAnimator;" => ("Landroid/animation/ValueAnimator;", args.first()),
            s if s.starts_with("(Ljava/lang/Object;Ljava/lang/String;[") && s.ends_with(")Landroid/animation/ObjectAnimator;") => ("Landroid/animation/ObjectAnimator;", args.get(2)),
            _ => return None,
        };
        let anim = match self.alloc_object(class) { Ok(h) => h, Err(e) => return Some(Err(e)) };
        self.set_obj_field(anim, A, "a2:values", OBJ, values.copied().unwrap_or(0));
        self.set_obj_field(anim, A, "a2:argb", "Z", (name == "ofArgb") as u32);
        if args.len() > 2 {
            self.set_obj_field(anim, class, "a2:target", OBJ, args[0]);
            self.set_obj_field(anim, A, "a2:prop", "Ljava/lang/String;", args[1]);
        }
        Some(Ok(Outcome::ReturnObject(anim)))
    }

    pub(crate) fn animator17_call(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let recv = args.first().copied().unwrap_or(0);
        let arg = args.get(1).copied().unwrap_or(0);
        let running = self.animators17.contains_key(&recv);
        let done = |r: Result<(), VmError>| r.map(|_| Outcome::ReturnVoid);
        Some(match name {
            "setDuration" => {
                self.set_obj_field(recv, A, "a2:ms", "I", arg.min(3_600_000) + 1);
                Ok(Outcome::ReturnObject(recv))
            }
            "getDuration" => Ok(Outcome::ReturnWide(self.animator17_ms(recv) as i64)),
            "setStartDelay" => { self.set_obj_field(recv, A, "a2:delay", "I", arg.min(3_600_000)); done(Ok(())) }
            "getStartDelay" => Ok(Outcome::ReturnWide(self.obj_field(recv, A, "a2:delay", "I") as i64)),
            "isRunning" | "isStarted" => Ok(Outcome::ReturnInt(running as i32)),
            "setInterpolator" => { self.set_obj_field(recv, A, "a2:curve", OBJ, arg); done(Ok(())) }
            "setFloatValues" | "setIntValues" => { self.set_obj_field(recv, A, "a2:values", OBJ, arg); done(Ok(())) }
            "setEvaluator" => {
                let argb = self.object_class(arg) == Some("Landroid/animation/ArgbEvaluator;");
                self.set_obj_field(recv, A, "a2:argb", "Z", argb as u32);
                done(Ok(()))
            }
            "getAnimatedFraction" => self.animator17_fraction(recv).map(|f| Outcome::ReturnInt((f as f32).to_bits() as i32)),
            "getAnimatedValue" if sig.starts_with("()") => self.animator17_value(recv).map(|v| Outcome::ReturnObject(v.map_or(0, |(v, int)| {
                let (class, kind) = if int { ("Ljava/lang/Integer;", ObjectKind::BoxedInt(v as i32)) } else { ("Ljava/lang/Float;", ObjectKind::BoxedFloat((v as f32).to_bits())) };
                self.push_object(Object { class: class.into(), fields: Default::default(), kind, marked: false })
            }))),
            "playTogether" | "playSequentially" if sig.starts_with("([") => {
                self.set_obj_field(recv, A, "a2:kids", "[Landroid/animation/Animator;", arg);
                self.set_obj_field(recv, A, "a2:line", "Z", (name == "playSequentially") as u32);
                done(Ok(()))
            }
            "addUpdateListener" => done(self.animator17_list(recv, "a2:updates", "add", arg)),
            "removeUpdateListener" => done(self.animator17_list(recv, "a2:updates", "remove", arg)),
            "removeAllUpdateListeners" => { self.set_obj_field(recv, A, "a2:updates", LIST, 0); done(Ok(())) }
            "removeListener" => done(self.animator17_list(recv, "a2:listeners", "remove", arg)),
            "start" => done(self.animator17_start(recv, 0)),
            // Lo que se deja puesto en la cola: el siguiente paso.
            "run" => done(self.animator17_step(recv)),
            "end" => done((|| {
                if !running { self.animator17_start(recv, 0)?; }
                self.animator17_stop(recv, false)
            })()),
            "cancel" => done(self.animator17_stop(recv, true)),
            _ => return None,
        })
    }

    fn animator17_list(&mut self, anim: u32, field: &str, what: &str, item: u32) -> Result<(), VmError> {
        let mut list = self.obj_field(anim, A, field, LIST);
        if list == 0 {
            if what != "add" { return Ok(()); }
            list = self.alloc_object(LIST)?;
            self.set_obj_field(anim, A, field, LIST, list);
            self.call_instance(list, "<init>", "()V", &[list])?;
        }
        self.call_instance(list, what, "(Ljava/lang/Object;)Z", &[list, item]).map(|_| ())
    }

    fn animator17_kids(&self, anim: u32) -> Vec<u32> {
        let kids = self.obj_field(anim, A, "a2:kids", "[Landroid/animation/Animator;");
        (0..self.array_len(kids).unwrap_or(0)).filter_map(|i| self.array_get_at(kids, i).ok()).map(|k| k as u32).filter(|k| *k != 0).collect()
    }

    /// Lo que dura, sin su espera; un grupo, lo que duren los suyos.
    fn animator17_ms(&self, anim: u32) -> u64 {
        let own = self.obj_field(anim, A, "a2:ms", "I") as u64;
        let kids = self.animator17_kids(anim);
        if kids.is_empty() {
            return if own > 0 { own - 1 } else if self.object_class(anim) == Some("Landroid/animation/AnimatorSet;") { 0 } else { 300 };
        }
        let each = kids.iter().map(|k| self.animator17_total(*k));
        if self.obj_field(anim, A, "a2:line", "Z") != 0 { each.sum() } else { each.max().unwrap_or(0) }
    }

    fn animator17_total(&self, anim: u32) -> u64 { self.obj_field(anim, A, "a2:delay", "I") as u64 + self.animator17_ms(anim) }

    /// Por dónde va, de 0 a 1, ya con su curva.
    fn animator17_fraction(&mut self, anim: u32) -> Result<f64, VmError> {
        let f = match self.animators17.get(&anim) {
            Some((start, ms)) => (Instant::now().saturating_duration_since(*start).as_secs_f64() * 1000.0 / (*ms).max(1) as f64).min(1.0),
            None => (self.obj_field(anim, A, "a2:ended", "Z") != 0) as u8 as f64,
        };
        let curve = self.obj_field(anim, A, "a2:curve", OBJ);
        if curve == 0 { return Ok(((f + 1.0) * std::f64::consts::PI).cos() / 2.0 + 0.5); }
        match self.call_instance(curve, "getInterpolation", "(F)F", &[curve, (f as f32).to_bits()])? {
            Outcome::ReturnInt(bits) => Ok(f32::from_bits(bits as u32) as f64),
            _ => Ok(f),
        }
    }

    /// El valor de ahora y si es entero; `None` si no tiene valores.
    fn animator17_value(&mut self, anim: u32) -> Result<Option<(f64, bool)>, VmError> {
        let array = self.obj_field(anim, A, "a2:values", OBJ);
        let Some(n @ 1..) = self.array_len(array) else { return Ok(None) };
        let int = self.object_class(array) == Some("[I");
        let mut values: Vec<f64> = (0..n).filter_map(|i| self.array_get_at(array, i).ok()).map(|v| if int { v as u32 as i32 as f64 } else { f32::from_bits(v as u32) as f64 }).collect();
        // Con un solo valor se va desde donde esté la propiedad.
        if n == 1 { values.insert(0, f32::from_bits(self.obj_field(anim, A, "a2:from", "F")) as f64); }
        let argb = self.obj_field(anim, A, "a2:argb", "Z") != 0;
        let f = self.animator17_fraction(anim)?;
        Ok(Some((between(&values, f, argb), int)))
    }

    /// Una copia de la lista: quien escucha puede quitarse a sí mismo.
    fn animator17_tell(&mut self, anim: u32, field: &str, what: &str, sig: &str) -> Result<(), VmError> {
        self.force_render = true;
        let list = self.obj_field(anim, A, field, LIST);
        let Some(ObjectKind::RustArrayList(all)) = self.object(list).map(|o| &o.kind) else { return Ok(()) };
        for l in all.clone() { self.call_instance(l, what, sig, &[l, anim])?; }
        Ok(())
    }

    fn animator17_event(&mut self, anim: u32, what: &str) -> Result<(), VmError> {
        self.animator17_tell(anim, "a2:listeners", what, "(Landroid/animation/Animator;)V")
    }

    fn animator17_target(&self, anim: u32) -> Option<(u32, String)> {
        let target = self.obj_field(anim, "Landroid/animation/ObjectAnimator;", "a2:target", OBJ);
        let prop = self.string_value(self.obj_field(anim, A, "a2:prop", "Ljava/lang/String;"))?.to_string();
        (target != 0 && !prop.is_empty()).then_some((target, prop))
    }

    /// Pone el valor de ahora en su propiedad y avisa del cambio.
    fn animator17_show(&mut self, anim: u32) -> Result<(), VmError> {
        if let Some((target, prop)) = self.animator17_target(anim) {
            if let Some((v, int)) = self.animator17_value(anim)? {
                if !int && prop != "alpha" && PROPS.contains(&prop.as_str()) && self.is_instance(target, "Landroid/view/View;") {
                    self.set_view_prop(target, &prop, v as f32);
                } else {
                    let setter = format!("set{}{}", prop[..1].to_uppercase(), &prop[1..]);
                    let (sig, raw) = if int { ("(I)V", v as i32 as u32) } else { ("(F)V", (v as f32).to_bits()) };
                    if let Err(e) = self.call_instance(target, &setter, sig, &[target, raw]) {
                        self.log_framework(format!("ObjectAnimator {prop}: {e}"));
                    }
                }
            }
        }
        self.animator17_tell(anim, "a2:updates", "onAnimationUpdate", "(Landroid/animation/ValueAnimator;)V")
    }

    fn animator17_start(&mut self, anim: u32, after: u64) -> Result<(), VmError> {
        if anim == 0 || self.animators17.contains_key(&anim) { return Ok(()); }
        if let Some((target, prop)) = self.animator17_target(anim) {
            const V: &str = "Landroid/view/View;";
            let from = if self.obj_field(target, V, &format!("a2:has:{prop}"), "Z") != 0 { self.obj_field(target, V, &format!("a2:{prop}"), "F") }
                else if matches!(prop.as_str(), "alpha" | "scaleX" | "scaleY") { 1f32.to_bits() } else { 0 };
            self.set_obj_field(anim, A, "a2:from", "F", from);
        }
        let begin = after + self.obj_field(anim, A, "a2:delay", "I") as u64;
        let ms = self.animator17_ms(anim);
        let start = Instant::now() + Duration::from_millis(begin);
        self.set_obj_field(anim, A, "a2:ended", "Z", 0);
        self.animators17.insert(anim, (start, ms));
        // Solo da pasos si alguien los mira.
        let steps = self.obj_field(anim, A, "a2:updates", LIST) != 0 || self.animator17_target(anim).is_some();
        self.post_message((if steps { start } else { start + Duration::from_millis(ms) }, 0, 0, anim));
        self.animator17_event(anim, "onAnimationStart")?;
        let (line, curve) = (self.obj_field(anim, A, "a2:line", "Z") != 0, self.obj_field(anim, A, "a2:curve", OBJ));
        let mut at = begin;
        for kid in self.animator17_kids(anim) {
            if curve != 0 { self.set_obj_field(kid, A, "a2:curve", OBJ, curve); }
            self.animator17_start(kid, at)?;
            if line { at += self.animator17_total(kid); }
        }
        Ok(())
    }

    fn animator17_step(&mut self, anim: u32) -> Result<(), VmError> {
        let Some((start, ms)) = self.animators17.get(&anim).copied() else { return Ok(()) };
        let (now, end) = (Instant::now(), start + Duration::from_millis(ms));
        if now >= end { return self.animator17_stop(anim, false); }
        self.post_message(((now + FRAME).min(end), 0, 0, anim));
        self.animator17_show(anim)
    }

    fn animator17_stop(&mut self, anim: u32, cancel: bool) -> Result<(), VmError> {
        if !self.animators17.contains_key(&anim) { return Ok(()); }
        for kid in self.animator17_kids(anim) { self.animator17_stop(kid, cancel)?; }
        self.animators17.remove(&anim);
        self.services.message_queue.retain(|m| m.3 != anim);
        if cancel { self.animator17_event(anim, "onAnimationCancel")?; } else {
            self.set_obj_field(anim, A, "a2:ended", "Z", 1);
            self.animator17_show(anim)?;
        }
        self.animator17_event(anim, "onAnimationEnd")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valores_intermedios() {
        assert_eq!(between(&[0.0, 10.0], 0.25, false), 2.5);
        assert_eq!(between(&[0.0, 10.0, 0.0], 0.75, false), 5.0);
        assert_eq!((between(&[7.0], 0.3, false), between(&[], 0.3, false)), (7.0, 0.0));
        assert_eq!(between(&[0xff000000u32 as i32 as f64, -1.0], 0.5, true) as i32 as u32, 0xff808080);
    }

    #[test]
    fn un_grupo_dura_lo_que_los_suyos_y_acaba_a_su_hora() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(crate::profile::ApiProfile::Android17);
        let values = vm.alloc_array("[F", 2).unwrap();
        vm.array_set(values, 1, 10f32.to_bits() as u64, 0).unwrap();
        let mut make = |ms: u32| {
            let Some(Ok(Outcome::ReturnObject(a))) = vm.animator17_new(&[values], "([F)Landroid/animation/ValueAnimator;", "ofFloat") else { panic!() };
            vm.animator17_call(&[a, ms, 0], "", "setDuration").unwrap().unwrap();
            a
        };
        let (a, b) = (make(20), make(30));
        let set = vm.alloc_object("Landroid/animation/AnimatorSet;").unwrap();
        let kids = vm.alloc_array("[Landroid/animation/Animator;", 2).unwrap();
        vm.array_set(kids, 0, a as u64, 0).unwrap();
        vm.array_set(kids, 1, b as u64, 0).unwrap();
        vm.animator17_call(&[set, kids], "([Landroid/animation/Animator;)V", "playSequentially").unwrap().unwrap();
        assert_eq!(vm.animator17_ms(set), 50);
        vm.animator17_call(&[set], "()V", "start").unwrap().unwrap();
        assert!(vm.animators17.contains_key(&b), "empieza, pero no acaba al momento");
        assert!(vm.animator17_value(a).unwrap().unwrap().0 < 10.0);
        std::thread::sleep(Duration::from_millis(60));
        vm.animator17_step(set).unwrap();
        assert!(vm.animators17.is_empty() && vm.services.message_queue.is_empty());
        assert_eq!(vm.animator17_value(b).unwrap().unwrap(), (10.0, false));
    }
}
