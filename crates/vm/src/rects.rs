//! Operaciones entre rectángulos de `Rect` (enteros) y `RectF` (decimales).
use super::*;

const RECT: &str = "Landroid/graphics/Rect;";
const RECT_F: &str = "Landroid/graphics/RectF;";
type R = [f64; 4];

fn overlap(a: R, b: R) -> bool { a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] }
fn common(a: R, b: R) -> R { [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])] }
fn is_empty(a: R) -> bool { a[0] >= a[2] || a[1] >= a[3] }
fn union(a: R, b: R) -> R {
    if is_empty(b) { a } else if is_empty(a) { b } else { [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])] }
}

impl Vm {
    pub(crate) fn register_rects(&mut self) {
        for (desc, n) in [(RECT, "I"), (RECT_F, "F")] {
            let Some(class) = self.classes.get_mut(desc) else { continue };
            let mut add = |name: &str, sig: String, flags: u32| if !class.methods.iter().any(|m| m.name == name && m.signature == sig) {
                class.methods.push(MethodInfo { name: name.into(), access_flags: flags, signature: sig, kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) });
            };
            let four = n.repeat(4);
            for sig in [format!("({desc})Z"), format!("({four})Z")] { add("intersect", sig, 1); }
            add("intersects", format!("({four})Z"), 1);
            add("intersects", format!("({desc}{desc})Z"), 9);
            add("setIntersect", format!("({desc}{desc})Z"), 1);
            for sig in [format!("({desc})V"), format!("({n}{n})V"), format!("({four})V")] { add("union", sig, 1); }
            add("toShortString", "()Ljava/lang/String;".into(), 1);
            if desc == RECT {
                for m in ["exactCenterX", "exactCenterY"] { add(m, "()F".into(), 1); }
            } else {
                for m in ["round", "roundOut"] { add(m, format!("({RECT})V"), 1); }
            }
        }
    }

    fn rect_get(&self, h: u32, whole: bool) -> R {
        ["left", "top", "right", "bottom"].map(|f| if whole { self.obj_field(h, RECT, f, "I") as i32 as f64 } else { f32::from_bits(self.obj_field(h, RECT_F, f, "F")) as f64 })
    }
    fn rect_put(&mut self, h: u32, r: R, whole: bool) {
        for (f, v) in ["left", "top", "right", "bottom"].iter().zip(r) {
            if whole { self.set_obj_field(h, RECT, f, "I", v as i32 as u32) } else { self.set_obj_field(h, RECT_F, f, "F", (v as f32).to_bits()) }
        }
    }

    pub(crate) fn rects_dispatch(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let whole = match declaring { RECT => true, RECT_F => false, _ => return None };
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let num = |i: usize| if whole { a(i) as i32 as f64 } else { f32::from_bits(a(i)) as f64 };
        let yes = |v: bool| Some(Ok(Outcome::ReturnInt(v as i32)));
        // El otro rectángulo: un objeto o cuatro números.
        let other = |vm: &Vm| if sig.starts_with("(L") { vm.rect_get(a(1), whole) } else { [num(1), num(2), num(3), num(4)] };
        match name {
            "intersect" => {
                let (me, o) = (self.rect_get(a(0), whole), other(self));
                if overlap(me, o) { self.rect_put(a(0), common(me, o), whole); }
                yes(overlap(me, o))
            }
            "intersects" if sig.starts_with("(L") => yes(overlap(self.rect_get(a(0), whole), self.rect_get(a(1), whole))),
            "intersects" => yes(overlap(self.rect_get(a(0), whole), other(self))),
            "setIntersect" => {
                let (x, y) = (self.rect_get(a(1), whole), self.rect_get(a(2), whole));
                if overlap(x, y) { self.rect_put(a(0), common(x, y), whole); }
                yes(overlap(x, y))
            }
            "union" => {
                let me = self.rect_get(a(0), whole);
                let r = if matches!(sig, "(II)V" | "(FF)V") {
                    let (x, y) = (num(1), num(2));
                    [me[0].min(x), me[1].min(y), if x < me[0] { me[2] } else { me[2].max(x) }, if y < me[1] { me[3] } else { me[3].max(y) }]
                } else { union(me, other(self)) };
                self.rect_put(a(0), r, whole);
                Some(Ok(Outcome::ReturnVoid))
            }
            "round" | "roundOut" => {
                let r = self.rect_get(a(0), whole);
                let to = if name == "round" { r.map(|v| (v + 0.5).floor()) } else { [r[0].floor(), r[1].floor(), r[2].ceil(), r[3].ceil()] };
                self.rect_put(a(1), to, true);
                Some(Ok(Outcome::ReturnVoid))
            }
            "exactCenterX" | "exactCenterY" => {
                let r = self.rect_get(a(0), whole);
                let v = if name == "exactCenterX" { r[0] + r[2] } else { r[1] + r[3] } * 0.5;
                Some(Ok(Outcome::ReturnInt((v as f32).to_bits() as i32)))
            }
            "toShortString" => {
                let r = self.rect_get(a(0), whole);
                let s = if whole { format!("[{},{}][{},{}]", r[0], r[1], r[2], r[3]) } else { format!("[{:?},{:?}][{:?},{:?}]", r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32) };
                Some(Ok(Outcome::ReturnObject(self.alloc_string(&s))))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn como_en_android() {
        let (a, b) = ([0.0, 0.0, 10.0, 10.0], [5.0, 6.0, 20.0, 20.0]);
        assert_eq!(common(a, b), [5.0, 6.0, 10.0, 10.0]);
        assert!(overlap(a, b) && !overlap(a, [10.0, 0.0, 20.0, 10.0]));
        assert_eq!(union(a, b), [0.0, 0.0, 20.0, 20.0]);
        assert_eq!(union(a, [3.0, 3.0, 3.0, 9.0]), a);
        assert_eq!(union([0.0; 4], b), b);
    }

    #[test]
    fn redondear_hacia_fuera() {
        let mut vm = Vm::empty();
        assert!(vm.find_method_declaring(RECT_F, "roundOut", "(Landroid/graphics/Rect;)V").is_some());
        let (f, i) = (vm.alloc_object(RECT_F).unwrap(), vm.alloc_object(RECT).unwrap());
        vm.rect_put(f, [-0.5, 1.2, 359.9, 640.0], false);
        vm.call_instance(f, "roundOut", "(Landroid/graphics/Rect;)V", &[f, i]).unwrap();
        assert_eq!(vm.rect_get(i, true), [-1.0, 1.0, 360.0, 640.0]);
    }
}
