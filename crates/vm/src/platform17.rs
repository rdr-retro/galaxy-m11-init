//! Preguntas sueltas de las apps de Android 17 al sistema cuya respuesta
//! correcta no es la que sale por defecto.
use super::*;

impl Vm {
    /// Parte de una vista que se ve en la pantalla, ya recortada por todos
    /// sus padres, y el origen de la vista. `None` si no se ve nada.
    fn visible_rect(&self, view: u32) -> Option<((i32, i32, i32, i32), (i32, i32))> {
        fn walk(n: &gui::ViewNode, view: u32, clip: (i32, i32, i32, i32)) -> Option<((i32, i32, i32, i32), (i32, i32))> {
            let (x, y, w, h) = n.bounds;
            let clip = (clip.0.max(x), clip.1.max(y), clip.2.min(x + w), clip.3.min(y + h));
            if n.handle == view { return (clip.0 < clip.2 && clip.1 < clip.3).then_some((clip, (x, y))); }
            n.children.iter().find_map(|c| walk(c, view, clip))
        }
        walk(self.content_view.as_ref()?, view, (0, 0, self.display_width as i32, self.display_height as i32))
    }

    pub(crate) fn platform17_dispatch(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if declaring == "Landroid/view/GestureDetector;" { return self.gestures17_dispatch(args, sig, name); }
        if declaring.starts_with("Landroid/view/MotionEvent") { return self.motion17_dispatch(declaring, args, sig, name); }
        if declaring == "Landroid/view/KeyEvent;" { return self.keys17_dispatch(args, sig, name); }
        if let Some(r) = self.display17_dispatch(declaring, args, sig, name) { return Some(r); }
        if declaring.starts_with("Lorg/apache/http/") { return self.forms_dispatch(declaring, args, sig, name); }
        if declaring == crate::sync17::TRAFFIC {
            if let Some(r) = self.traffic17_dispatch(args, name) { return Some(r); }
        }
        if matches!(declaring, "Landroid/accounts/Account;" | crate::sync17::MAKER) { return self.account17_dispatch(declaring, args, sig, name); }
        if declaring == "Landroid/content/ContentResolver;" {
            if let Some(r) = self.sync17_dispatch(args, name) { return Some(r); }
        }
        if let Some(r) = self.input17_dispatch(declaring, args, name) { return Some(r); }
        if matches!(name, "scrollTo" | "overScrollBy") { return self.scroll17_dispatch(args, sig, name); }
        if matches!(name, "getGlobalVisibleRect" | "getLocalVisibleRect") {
            let seen = self.visible_rect(a(0));
            if let Some(((l, t, r, b), (x, y))) = seen {
                let (dx, dy) = if name == "getLocalVisibleRect" { (x, y) } else { (0, 0) };
                if a(1) != 0 { self.set_rect_i(a(1), (l - dx, t - dy, r - dx, b - dy)); }
                if a(2) != 0 {
                    self.set_obj_field(a(2), "Landroid/graphics/Point;", "x", "I", x as u32);
                    self.set_obj_field(a(2), "Landroid/graphics/Point;", "y", "I", y as u32);
                }
            }
            return Some(Ok(Outcome::ReturnInt(seen.is_some() as i32)));
        }
        Some(Ok(match (declaring, name) {
            // No hay ningún servicio de autorrelleno elegido.
            ("Landroid/view/autofill/AutofillManager;", "getAutofillServiceComponentName") => Outcome::ReturnObject(0),
            ("Landroid/view/autofill/AutofillManager;", "isEnabled" | "hasEnabledAutofillServices" | "isAutofillSupported" | "showAutofillDialog") =>
                Outcome::ReturnInt(0),
            _ => return None,
        }))
    }
}
