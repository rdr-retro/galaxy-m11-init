//! `GestureDetector`: de los pasos del dedo a gestos (toque, toque doble,
//! pulsación larga, arrastre y lanzamiento). Los umbrales son los que
//! documenta `ViewConfiguration`.
use std::time::{Duration, Instant};

use super::*;

const DETECTOR: &str = "Landroid/view/GestureDetector;";
const LISTENER: &str = "Landroid/view/GestureDetector$OnGestureListener;";
const DOUBLE: &str = "Landroid/view/GestureDetector$OnDoubleTapListener;";
const EV: &str = "Landroid/view/MotionEvent;";
const SLOP_DP: f32 = 8.0;
const DOUBLE_SLOP_DP: f32 = 100.0;
const MIN_FLING_DP: f32 = 50.0;
const MAX_FLING_DP: f32 = 8000.0;
const PRESS: Duration = Duration::from_millis(100);
const LONG_PRESS: Duration = Duration::from_millis(400);
const DOUBLE_TAP: Duration = Duration::from_millis(300);

/// Lo que lleva hecho el dedo de un detector.
#[derive(Default, Clone)]
pub(crate) struct Gesture {
    down: (f32, f32),
    last: (f32, f32),
    /// Aún no se ha movido de donde se apoyó.
    still: bool,
    held: bool,
    second: bool,
    /// Lo que falta por avisar si no pasa nada antes: 0 apoyado, 1 larga, 2 toque suelto.
    due: Vec<(u8, Instant)>,
    tapped: Option<(Instant, (f32, f32))>,
}

/// Hasta dónde llega un lanzamiento (px/s) y cuántos ms tarda en pararse.
/// La curva de `computeScrollOffset` es 1-(1-t)^5: arranca a 5·distancia/duración,
/// así que con esta distancia sale justo a la velocidad del dedo.
pub(crate) fn fling_reach(vx: f32, vy: f32) -> (f32, f32, u32) {
    let speed = vx.hypot(vy) / gui::density();
    if speed < 1.0 { return (0.0, 0.0, 0); }
    let secs = (0.35 * (speed / 100.0).max(1.0).powf(0.45)).min(3.0);
    (vx * secs / 5.0, vy * secs / 5.0, (secs * 1000.0) as u32)
}

impl Vm {
    pub(crate) fn register_gestures17(&mut self) {
        let Some(class) = self.classes.get_mut(DETECTOR) else { return };
        for (name, sig) in [("<init>", format!("(Landroid/content/Context;{LISTENER})V")), ("<init>", format!("(Landroid/content/Context;{LISTENER}Landroid/os/Handler;)V")),
            ("<init>", format!("(Landroid/content/Context;{LISTENER}Landroid/os/Handler;Z)V")), ("<init>", format!("({LISTENER})V")), ("onTouchEvent", format!("({EV})Z")),
            ("onGenericMotionEvent", format!("({EV})Z")), ("setOnDoubleTapListener", format!("({DOUBLE})V")), ("setIsLongpressEnabled", "(Z)V".into()), ("isLongpressEnabled", "()Z".into())] {
            class.methods.retain(|m| m.name != name || m.signature != sig);
            class.methods.push(MethodInfo { name: name.into(), access_flags: 1, signature: sig, kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) });
        }
    }

    pub(crate) fn gestures17_dispatch(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = a(0);
        let void = Some(Ok(Outcome::ReturnVoid));
        match name {
            "<init>" => {
                let listener = if sig.starts_with("(Landroid/view/") { a(1) } else { a(2) };
                self.set_obj_field(me, DETECTOR, "mListener", LISTENER, listener);
                if self.object_class(listener).map(str::to_string).is_some_and(|c| self.class_is(&c, DOUBLE)) { self.set_obj_field(me, DETECTOR, "mDouble", DOUBLE, listener); }
                self.gestures.insert(me, Gesture::default());
                void
            }
            "setOnDoubleTapListener" => { self.set_obj_field(me, DETECTOR, "mDouble", DOUBLE, a(1)); void }
            "setIsLongpressEnabled" => { self.set_obj_field(me, DETECTOR, "mNoLong", "Z", (a(1) == 0) as u32); void }
            "isLongpressEnabled" => Some(Ok(Outcome::ReturnInt((self.obj_field(me, DETECTOR, "mNoLong", "Z") == 0) as i32))),
            "onGenericMotionEvent" => Some(Ok(Outcome::ReturnInt(0))),
            "onTouchEvent" => Some(self.gesture_step(me, a(1)).map(|v| Outcome::ReturnInt(v as i32))),
            _ => None,
        }
    }

    fn tell_gesture(&mut self, me: u32, double: bool, name: &str, args: &[u32]) -> Result<bool, VmError> {
        let (field, class) = if double { ("mDouble", DOUBLE) } else { ("mListener", LISTENER) };
        let to = self.obj_field(me, DETECTOR, field, class);
        if to == 0 { return Ok(false); }
        let end = if matches!(name, "onLongPress" | "onShowPress") { "V" } else { "Z" };
        let sig = match name { "onScroll" | "onFling" => format!("({EV}{EV}FF){end}"), _ => format!("({EV}){end}") };
        let all: Vec<u32> = std::iter::once(to).chain(args.iter().copied()).collect();
        Ok(matches!(self.call_instance(to, name, &sig, &all)?, Outcome::ReturnInt(v) if v != 0))
    }

    fn gesture_step(&mut self, me: u32, ev: u32) -> Result<bool, VmError> {
        if ev == 0 { return Ok(false); }
        let get = |vm: &mut Vm, n: &str| Ok::<f32, VmError>(match vm.call_instance(ev, n, "()F", &[ev])? { Outcome::ReturnInt(v) => f32::from_bits(v as u32), _ => 0.0 });
        let (x, y) = (get(self, "getX")?, get(self, "getY")?);
        let action = match self.call_instance(ev, "getAction", "()I", &[ev])? { Outcome::ReturnInt(v) => v & 0xff, _ => 3 };
        self.velocity_add(me, ev)?;
        let now = Instant::now();
        let mut g = self.gestures.remove(&me).unwrap_or_default();
        let double = self.obj_field(me, DETECTOR, "mDouble", DOUBLE) != 0;
        let first = self.obj_field(me, DETECTOR, "mDown", EV);
        let far = |a: (f32, f32), dp: f32| (x - a.0).hypot(y - a.1) > dp * gui::density();
        // Lo que se avisa, en orden; el estado se guarda antes de llamar.
        let mut tell: Vec<(bool, &str, Vec<u32>)> = Vec::new();
        match action {
            0 => {
                g.second = double && g.tapped.take().is_some_and(|(t, at)| now - t < DOUBLE_TAP && !far(at, DOUBLE_SLOP_DP));
                if g.second { tell.push((true, "onDoubleTap", vec![first])); tell.push((true, "onDoubleTapEvent", vec![ev])); }
                (g.down, g.last, g.still, g.held) = ((x, y), (x, y), true, false);
                g.due = vec![(0, now + PRESS)];
                if self.obj_field(me, DETECTOR, "mNoLong", "Z") == 0 { g.due.push((1, now + LONG_PRESS)); }
                // La app puede cambiar el suyo: se guarda una copia.
                let copy = match self.call_static_sig(EV, "obtain", &format!("({EV}){EV}"), &[ev]) { Ok(Outcome::ReturnObject(h)) if h != 0 => h, _ => ev };
                self.set_obj_field(me, DETECTOR, "mDown", EV, copy);
                tell.push((false, "onDown", vec![ev]));
            }
            2 if !g.held => {
                let (dx, dy) = (g.last.0 - x, g.last.1 - y);
                if g.second { tell.push((true, "onDoubleTapEvent", vec![ev])); }
                else if if g.still { far(g.down, SLOP_DP) } else { dx.abs() >= 1.0 || dy.abs() >= 1.0 } {
                    (g.last, g.still) = ((x, y), false);
                    g.due.clear();
                    tell.push((false, "onScroll", vec![first, ev, dx.to_bits(), dy.to_bits()]));
                }
            }
            1 => {
                g.due.clear();
                if g.second { tell.push((true, "onDoubleTapEvent", vec![ev])); }
                else if g.held {}
                else if g.still {
                    tell.push((false, "onSingleTapUp", vec![ev]));
                    if double { g.tapped = Some((now, (x, y))); g.due.push((2, now + DOUBLE_TAP)); }
                } else {
                    let d = gui::density();
                    let (vx, vy) = self.velocity_of(me, MAX_FLING_DP * d);
                    if vx.abs().max(vy.abs()) > MIN_FLING_DP * d { tell.push((false, "onFling", vec![first, ev, vx.to_bits(), vy.to_bits()])); }
                }
                g.second = false;
            }
            3 => g = Gesture::default(),
            _ => {}
        }
        self.gestures.insert(me, g);
        let mut used = false;
        for (to_double, name, args) in tell { used |= self.tell_gesture(me, to_double, name, &args)?; }
        Ok(used)
    }

    /// Avisos que dependen de que pase el tiempo sin moverse.
    pub(crate) fn poll_gestures(&mut self) {
        if self.gestures.values().all(|g| g.due.is_empty()) { return; }
        let now = Instant::now();
        let ready: Vec<(u32, u8)> = self.gestures.iter_mut().flat_map(|(me, g)| {
            let (hit, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut g.due).into_iter().partition(|d| d.1 <= now);
            g.due = rest;
            if hit.iter().any(|d| d.0 == 1) { g.held = true; }
            if hit.iter().any(|d| d.0 == 2) { g.tapped = None; }
            hit.into_iter().map(|d| (*me, d.0)).collect::<Vec<_>>()
        }).collect();
        for (me, what) in ready {
            let down = self.obj_field(me, DETECTOR, "mDown", EV);
            let (double, name) = match what { 0 => (false, "onShowPress"), 1 => (false, "onLongPress"), _ => (true, "onSingleTapConfirmed") };
            let owner = self.obj_field(me, DETECTOR, "mListener", LISTENER);
            if let Err(e) = self.run_as_owner(&[owner], |vm| vm.tell_gesture(me, double, name, &[down])) {
                let why = self.describe_error(&e);
                self.log_framework(format!("{name} falló: {why}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fling_starts_at_the_speed_of_the_finger() {
        for v in [300.0f32, 2500.0, -9000.0] {
            let (dx, dy, ms) = fling_reach(v, 0.0);
            assert_eq!(dy, 0.0);
            assert!((dx * 5.0 / (ms as f32 / 1000.0) - v).abs() < v.abs() * 0.01, "{v}: {dx} px en {ms} ms");
            assert!((300..=3000).contains(&ms));
        }
        assert_eq!(fling_reach(0.0, 0.0), (0.0, 0.0, 0));
    }
}
