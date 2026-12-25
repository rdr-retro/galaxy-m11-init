//! `android.view.VelocityTracker`: velocidad del dedo por mínimos cuadrados
//! de segundo grado sobre los últimos 100 ms, como la estrategia de AOSP.
use super::*;

const VT: &str = "Landroid/view/VelocityTracker;";
const EV: &str = "Landroid/view/MotionEvent;";
const HORIZON_MS: i64 = 100;
const HISTORY: usize = 20;
/// Sin movimiento durante este tiempo, el dedo se considera parado.
const STOPPED_MS: i64 = 40;

#[derive(Default, Clone)]
pub(crate) struct Tracker {
    /// (id del dedo, instante, x, y)
    samples: Vec<(i32, i64, f32, f32)>,
    /// (id del dedo, vx, vy) de la última `computeCurrentVelocity`.
    speed: Vec<(i32, f32, f32)>,
    active: i32,
}

/// Velocidad (unidades/ms) en el instante de la última muestra.
fn slope(points: &[(f64, f64)]) -> f64 {
    let n = points.len();
    if n < 2 { return 0.0; }
    let (t0, v0) = points[n - 1];
    let pts: Vec<(f64, f64)> = points.iter().map(|(t, v)| (t - t0, v - v0)).collect();
    let sum = |f: &dyn Fn(&(f64, f64)) -> f64| pts.iter().map(f).sum::<f64>();
    let m = n as f64;
    let (st, st2, sv, stv) = (sum(&|p| p.0), sum(&|p| p.0 * p.0), sum(&|p| p.1), sum(&|p| p.0 * p.1));
    let line = { let d = m * st2 - st * st; if d.abs() < 1e-9 { 0.0 } else { (m * stv - st * sv) / d } };
    if n < 3 { return line; }
    // v = a + b·t + c·t²: b es la velocidad en t = 0.
    let (st3, st4, st2v) = (sum(&|p| p.0.powi(3)), sum(&|p| p.0.powi(4)), sum(&|p| p.0 * p.0 * p.1));
    let (stt, stt2, st2t2) = (st2 - st * st / m, st3 - st * st2 / m, st4 - st2 * st2 / m);
    let (syt, syt2) = (stv - st * sv / m, st2v - st2 * sv / m);
    let d = stt * st2t2 - stt2 * stt2;
    if d.abs() < 1e-6 { line } else { (syt * st2t2 - syt2 * stt2) / d }
}

impl Tracker {
    fn add(&mut self, action: i32, time: i64, pointers: &[(i32, f32, f32)], index: usize) {
        match action {
            0 => { self.samples.clear(); self.speed.clear(); }
            // Al levantar el dedo se conserva el movimiento anterior.
            1 | 3 | 6 => {
                let last = self.samples.iter().map(|s| s.1).max().unwrap_or(time);
                if time - last >= STOPPED_MS { self.samples.clear(); }
                return;
            }
            5 => { if let Some(p) = pointers.get(index) { self.samples.retain(|s| s.0 != p.0); } }
            _ => {}
        }
        if let Some(p) = pointers.first() { if action == 0 || !pointers.iter().any(|p| p.0 == self.active) { self.active = p.0; } }
        for (id, x, y) in pointers {
            let last = self.samples.iter().filter(|s| s.0 == *id).map(|s| s.1).max();
            if last.is_some_and(|l| time - l >= STOPPED_MS) { self.samples.retain(|s| s.0 != *id); }
            self.samples.push((*id, time, *x, *y));
            while self.samples.iter().filter(|s| s.0 == *id).count() > HISTORY {
                let i = self.samples.iter().position(|s| s.0 == *id).unwrap();
                self.samples.remove(i);
            }
        }
    }

    fn compute(&mut self, units: i32, max: f32) {
        let mut ids: Vec<i32> = self.samples.iter().map(|s| s.0).collect();
        ids.sort();
        ids.dedup();
        self.speed = ids.into_iter().map(|id| {
            let end = self.samples.iter().filter(|s| s.0 == id).map(|s| s.1).max().unwrap_or(0);
            let of = |axis: usize| {
                let pts: Vec<(f64, f64)> = self.samples.iter().filter(|s| s.0 == id && end - s.1 <= HORIZON_MS)
                    .map(|s| ((s.1 - end) as f64, if axis == 0 { s.2 } else { s.3 } as f64)).collect();
                ((slope(&pts) * units as f64) as f32).clamp(-max, max)
            };
            (id, of(0), of(1))
        }).collect();
    }

    fn velocity(&self, id: i32) -> (f32, f32) {
        self.speed.iter().find(|s| s.0 == id).map_or((0.0, 0.0), |s| (s.1, s.2))
    }
}

impl Vm {
    pub(crate) fn velocity_call(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = a(0);
        let float = |v: f32| Some(Ok(Outcome::ReturnInt(v.to_bits() as i32)));
        match name {
            "obtain" => Some(self.alloc_object(VT).map(|h| {
                self.velocity.insert(h, Tracker::default());
                Outcome::ReturnObject(h)
            })),
            "clear" => { self.velocity.insert(me, Tracker::default()); Some(Ok(Outcome::ReturnVoid)) }
            "recycle" => { self.velocity.remove(&me); Some(Ok(Outcome::ReturnVoid)) }
            "addMovement" => Some(self.velocity_add(me, a(1)).map(|_| Outcome::ReturnVoid)),
            "computeCurrentVelocity" => {
                let max = if sig == "(IF)V" { f32::from_bits(a(2)).abs() } else { f32::MAX };
                self.velocity.entry(me).or_default().compute(a(1) as i32, max);
                Some(Ok(Outcome::ReturnVoid))
            }
            "isAxisSupported" => Some(Ok(Outcome::ReturnInt((a(1) < 2) as i32))),
            "getXVelocity" | "getYVelocity" | "getAxisVelocity" => {
                let t = self.velocity.get(&me).cloned().unwrap_or_default();
                let axis = name == "getAxisVelocity";
                let id = if axis && sig == "(II)F" { a(2) as i32 } else if !axis && sig == "(I)F" { a(1) as i32 } else { t.active };
                let (x, y) = t.velocity(id);
                float(match (name, a(1)) { ("getXVelocity", _) | ("getAxisVelocity", 0) => x, ("getYVelocity", _) | ("getAxisVelocity", 1) => y, _ => 0.0 })
            }
            _ => None,
        }
    }

    /// Velocidad del dedo que sigue `me`, en píxeles por segundo.
    pub(crate) fn velocity_of(&mut self, me: u32, max: f32) -> (f32, f32) {
        let t = self.velocity.entry(me).or_default();
        t.compute(1000, max);
        t.velocity(t.active)
    }

    pub(crate) fn velocity_add(&mut self, me: u32, ev: u32) -> Result<(), VmError> {
        if ev == 0 { return Err(VmError::IllegalArgument("event must not be null".into())); }
        let int = |vm: &mut Vm, m: &str| Ok::<i32, VmError>(match vm.call_instance(ev, m, "()I", &[ev])? { Outcome::ReturnInt(v) => v, _ => 0 });
        let action = int(self, "getAction")?;
        let time = match self.call_instance(ev, "getEventTime", "()J", &[ev])? { Outcome::ReturnWide(v) => v, _ => 0 };
        let one = |vm: &mut Vm, m: &str, i: u32| match vm.call_instance(ev, m, "(I)F", &[ev, i]) { Ok(Outcome::ReturnInt(v)) => f32::from_bits(v as u32), _ => 0.0 };
        let count = match self.find_method_declaring(EV, "getPointerCount", "()I") { Some(_) => int(self, "getPointerCount")?.max(1) as u32, None => 1 };
        let mut pointers = Vec::new();
        for i in 0..count {
            let id = if count == 1 { 0 } else { match self.call_instance(ev, "getPointerId", "(I)I", &[ev, i])? { Outcome::ReturnInt(v) => v, _ => i as i32 } };
            let (x, y) = if count == 1 {
                let get = |vm: &mut Vm, m: &str| Ok::<f32, VmError>(match vm.call_instance(ev, m, "()F", &[ev])? { Outcome::ReturnInt(v) => f32::from_bits(v as u32), _ => 0.0 });
                (get(self, "getX")?, get(self, "getY")?)
            } else { (one(self, "getX", i), one(self, "getY", i)) };
            pointers.push((id, x, y));
        }
        self.velocity.entry(me).or_default().add(action & 0xff, time, &pointers, (action >> 8 & 0xff) as usize);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_and_accelerating_moves() {
        let mut t = Tracker::default();
        for i in 0..10i64 { t.add(if i == 0 { 0 } else { 2 }, i * 10, &[(0, i as f32 * 5.0, 100.0)], 0); }
        t.add(1, 95, &[(0, 45.0, 100.0)], 0);
        t.compute(1000, f32::MAX);
        let (x, y) = t.velocity(0);
        assert!((x - 500.0).abs() < 0.5 && y.abs() < 0.5, "{x} {y}");
        t.compute(1000, 200.0);
        assert_eq!(t.velocity(0).0, 200.0);
        // x = t²/20: la velocidad final (t = 90) es 9 px/ms.
        let pts: Vec<(f64, f64)> = (0..10).map(|i| (i as f64 * 10.0, (i * i) as f64 * 5.0)).collect();
        assert!((slope(&pts) - 9.0).abs() < 1e-6);
    }

    #[test]
    fn a_stopped_finger_has_no_speed() {
        let mut t = Tracker::default();
        for i in 0..5i64 { t.add(if i == 0 { 0 } else { 2 }, i * 10, &[(0, i as f32 * 9.0, 0.0)], 0); }
        t.add(1, 200, &[(0, 36.0, 0.0)], 0);
        t.compute(1000, f32::MAX);
        assert_eq!(t.velocity(0), (0.0, 0.0));
    }
}
