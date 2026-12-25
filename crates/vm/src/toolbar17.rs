//! android.widget.Toolbar y su paso a barra de acción (Activity.setActionBar):
//! botón de navegación, título y la subida al nivel anterior.
use super::*;

const BAR: &str = "Landroid/widget/Toolbar;";
const ACTIVITY: &str = "Landroid/app/Activity;";
const ACTION: &str = "Landroid/app/ActionBar;";
const VIEW: &str = "Landroid/view/View;";
const D: &str = "Landroid/graphics/drawable/Drawable;";
const TEXT: &str = "Ljava/lang/CharSequence;";
const UP: &str = "Lasteroid/ActionBarUp;";
const HOME: u32 = 0x0102_002c;

impl Vm {
    pub(crate) fn register_toolbar17(&mut self) {
        use crate::android::{cls, nm};
        let up = cls(UP, Some("Ljava/lang/Object;"), vec![], vec![nm("onClick", "(Landroid/view/View;)V")]);
        self.classes.insert(UP.into(), up);
    }

    pub(crate) fn toolbar17_call(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        // Barato primero: casi ninguna llamada es de estas.
        if !matches!(name, "setActionBar" | "setDisplayHomeAsUpEnabled" | "setHomeAsUpIndicator" | "setDisplayOptions" | "onClick" | "onNavigateUp"
            | "finishAfterTransition" | "setNavigationIcon" | "getNavigationIcon" | "setNavigationOnClickListener" | "setTitle" | "getTitle"
            | "setSubtitle" | "getSubtitle" | "setTitleTextColor") { return None; }
        let recv = *args.first()?;
        let class = self.object_class(recv)?.to_string();
        let a = args.get(1).copied().unwrap_or(0);
        let done = |r: Result<(), VmError>| Some(r.map(|_| Outcome::ReturnVoid));
        if class == UP && name == "onClick" {
            let act = self.obj_field(recv, UP, "a2:activity", ACTIVITY);
            return done(self.navigate_up(act));
        }
        if self.class_is(&class, ACTIVITY) {
            return match name {
                "setActionBar" => {
                    let bar = match self.call_instance(recv, "getActionBar", "()Landroid/app/ActionBar;", &[recv]) { Ok(Outcome::ReturnObject(h)) => h, Ok(_) => 0, Err(e) => return Some(Err(e)) };
                    if bar != 0 { self.set_obj_field(bar, ACTION, "a2:toolbar", BAR, a); }
                    Some(Ok(Outcome::ReturnVoid))
                }
                "onNavigateUp" => Some(Ok(Outcome::ReturnInt(0))),
                "finishAfterTransition" => Some(self.call_instance(recv, "finish", "()V", &[recv])),
                _ => None,
            };
        }
        if class == ACTION {
            let bar = self.obj_field(recv, ACTION, "a2:toolbar", BAR);
            if bar == 0 { return None; }
            return match name {
                "setTitle" => Some(self.call_instance(bar, name, sig, &[bar, a])),
                "setDisplayHomeAsUpEnabled" => done(self.show_up(recv, bar, a != 0)),
                // DISPLAY_HOME_AS_UP; con máscara, solo si la toca.
                "setDisplayOptions" if sig == "(I)V" || args.get(2).is_some_and(|m| m & 4 != 0) => done(self.show_up(recv, bar, a & 4 != 0)),
                "setHomeAsUpIndicator" => {
                    let icon = match self.toolbar_drawable(a, sig) { Ok(d) => d, Err(e) => return Some(Err(e)) };
                    self.set_obj_field(recv, ACTION, "a2:upIcon", D, icon);
                    if self.obj_field(recv, ACTION, "a2:up", "I") != 0 { return done(self.show_up(recv, bar, true)); }
                    Some(Ok(Outcome::ReturnVoid))
                }
                _ => None,
            };
        }
        if !self.class_is(&class, BAR) { return None; }
        match name {
            "setNavigationIcon" => done(self.toolbar_drawable(a, sig).and_then(|d| self.set_navigation_icon(recv, d))),
            "getNavigationIcon" => Some(Ok(Outcome::ReturnObject(self.obj_field(recv, BAR, "a2:navIcon", D)))),
            "setNavigationOnClickListener" => done(self.navigation_button(recv).and_then(|b| self.call_instance(b, "setOnClickListener", "(Landroid/view/View$OnClickListener;)V", &[b, a]).map(|_| ()))),
            "getTitle" | "getSubtitle" => Some(Ok(Outcome::ReturnObject(self.obj_field(recv, BAR, &format!("a2:{}", &name[3..]), TEXT)))),
            "setTitle" | "setSubtitle" => done(self.set_toolbar_text(recv, &name[3..], a, sig)),
            "setTitleTextColor" if sig == "(I)V" => {
                self.set_obj_field(recv, BAR, "a2:ink", "I", a);
                let t = self.obj_field(recv, BAR, "a2:TitleView", VIEW);
                if t != 0 { return Some(self.call_instance(t, "setTextColor", "(I)V", &[t, a])); }
                Some(Ok(Outcome::ReturnVoid))
            }
            _ => None,
        }
    }

    /// Activity.onMenuItemSelected del botón de subir: primero la app, luego onNavigateUp.
    fn navigate_up(&mut self, act: u32) -> Result<(), VmError> {
        const ITEM: &str = "Landroid/view/MenuItem;";
        if act == 0 { return Ok(()); }
        let item = self.alloc_object(ITEM)?;
        self.set_obj_field(item, ITEM, "mItemId", "I", HOME);
        self.local_roots.push(item);
        let handled = self.call_instance(act, "onOptionsItemSelected", "(Landroid/view/MenuItem;)Z", &[act, item]);
        self.local_roots.pop();
        if matches!(handled?, Outcome::ReturnInt(0)) { self.call_instance(act, "onNavigateUp", "()Z", &[act])?; }
        Ok(())
    }

    fn toolbar_drawable(&mut self, value: u32, sig: &str) -> Result<u32, VmError> {
        if sig != "(I)V" || value == 0 { return Ok(value); }
        let ctx = self.top_activity();
        if ctx == 0 { return Ok(0); }
        match self.call_instance(ctx, "getDrawable", "(I)Landroid/graphics/drawable/Drawable;", &[ctx, value])? { Outcome::ReturnObject(d) => Ok(d), _ => Ok(0) }
    }

    fn show_up(&mut self, action: u32, bar: u32, on: bool) -> Result<(), VmError> {
        self.set_obj_field(action, ACTION, "a2:up", "I", on as u32);
        if !on { return self.set_navigation_icon(bar, 0); }
        let icon = self.obj_field(action, ACTION, "a2:upIcon", D);
        let button = self.navigation_button(bar)?;
        self.set_navigation_icon(bar, icon)?;
        self.call_instance(button, "setVisibility", "(I)V", &[button, 0])?;
        let up = self.alloc_object(UP)?;
        let owner = self.obj_field(action, ACTION, "mOwner", ACTIVITY);
        self.set_obj_field(up, UP, "a2:activity", ACTIVITY, owner);
        self.local_roots.push(up);
        let r = self.call_instance(button, "setOnClickListener", "(Landroid/view/View$OnClickListener;)V", &[button, up]);
        self.local_roots.pop();
        r.map(|_| ())
    }

    fn set_navigation_icon(&mut self, bar: u32, icon: u32) -> Result<(), VmError> {
        self.set_obj_field(bar, BAR, "a2:navIcon", D, icon);
        if icon == 0 && self.obj_field(bar, BAR, "a2:NavView", VIEW) == 0 { return Ok(()); }
        let b = self.navigation_button(bar)?;
        self.call_instance(b, "setVisibility", "(I)V", &[b, if icon == 0 { 8 } else { 0 }])?;
        if icon != 0 { self.call_instance(b, "setImageDrawable", "(Landroid/graphics/drawable/Drawable;)V", &[b, icon])?; }
        Ok(())
    }

    /// Botón de navegación (Widget.Material.Button.Borderless: 56dp, icono centrado).
    fn navigation_button(&mut self, bar: u32) -> Result<u32, VmError> {
        let b = self.toolbar_child(bar, "a2:NavView", "Landroid/widget/ImageButton;", gui::dp(56.0), 0)?;
        if let Some(n) = self.find_view_node_mut(b) { n.background = Some(0); }
        self.call_instance(b, "setScaleType", "(Landroid/widget/ImageView$ScaleType;)V", &[b, 0]).ok();
        Ok(b)
    }

    fn set_toolbar_text(&mut self, bar: u32, which: &str, value: u32, sig: &str) -> Result<(), VmError> {
        let text = if sig == "(I)V" { let t = self.resolve_text_arg(sig, value); self.alloc_string(&t) } else { value };
        self.set_obj_field(bar, BAR, &format!("a2:{which}"), TEXT, text);
        let key = format!("a2:{which}View");
        if text == 0 && self.obj_field(bar, BAR, &key, VIEW) == 0 { return Ok(()); }
        self.local_roots.push(text);
        let r = (|| {
            let at = (self.obj_field(bar, BAR, "a2:NavView", VIEW) != 0) as usize;
            let t = self.toolbar_child(bar, &key, "Landroid/widget/TextView;", -2, at)?;
            self.call_instance(t, "setText", "(Ljava/lang/CharSequence;)V", &[t, text])?;
            let ink = self.obj_field(bar, BAR, "a2:ink", "I");
            if ink != 0 { self.call_instance(t, "setTextColor", "(I)V", &[t, ink])?; }
            if let Some(n) = self.find_view_node_mut(t) {
                // TextAppearance.Material.Widget.Toolbar.Title / .Subtitle.
                n.text_size_sp = if which == "Title" { 20.0 } else { 16.0 };
                n.single_line = true;
            }
            Ok(())
        })();
        self.local_roots.pop();
        r
    }

    fn toolbar_child(&mut self, bar: u32, key: &str, class: &str, width: i32, at: usize) -> Result<u32, VmError> {
        let old = self.obj_field(bar, BAR, key, VIEW);
        if old != 0 { return Ok(old); }
        let ctx = match self.call_instance(bar, "getContext", "()Landroid/content/Context;", &[bar])? { Outcome::ReturnObject(c) => c, _ => 0 };
        let v = self.alloc_object(class)?;
        self.set_obj_field(bar, BAR, key, VIEW, v);
        self.call_instance(v, "<init>", "(Landroid/content/Context;)V", &[v, ctx])?;
        self.call_instance(bar, "addView", "(Landroid/view/View;II)V", &[bar, v, width as u32, if width > 0 { width as u32 } else { -2i32 as u32 }])?;
        if let Some(n) = self.find_view_node_mut(bar) {
            // En fila y centrados: navegación, títulos y lo que ponga la app.
            n.linear_layout = true;
            n.orientation_vertical = false;
            n.gravity = 0x10;
            if let Some(i) = n.children.iter().position(|c| c.handle == v) {
                let c = n.children.remove(i);
                let at = at.min(n.children.len());
                n.children.insert(at, c);
            }
        }
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_barra_guarda_su_titulo() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(crate::profile::ApiProfile::Android17);
        let bar = vm.alloc_object(BAR).unwrap();
        assert!(matches!(vm.toolbar17_call(&[bar], "()Ljava/lang/CharSequence;", "getTitle"), Some(Ok(Outcome::ReturnObject(0)))));
        let t = vm.alloc_string("Redes");
        vm.set_obj_field(bar, BAR, "a2:Title", TEXT, t);
        assert!(matches!(vm.toolbar17_call(&[bar], "()Ljava/lang/CharSequence;", "getTitle"), Some(Ok(Outcome::ReturnObject(h))) if h == t));
    }
}
