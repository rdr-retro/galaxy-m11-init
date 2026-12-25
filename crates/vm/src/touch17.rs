//! El dedo en las apps de Android 17: `MotionEvent` con sus coordenadas y sus
//! tiempos, y el gesto entero (apoyar, mover y levantar) para las vistas web,
//! que deciden ellas solas qué es un toque, un arrastre o una pulsación larga.
use super::*;

const EV: &str = "Landroid/view/MotionEvent;";
const COORDS: &str = "Landroid/view/MotionEvent$PointerCoords;";
const TEXT_INPUT: &str = "L~android/webkit/TextInput;";
const TEXT_VIEW: &str = "Landroid/widget/TextView;";
const PROPS: &str = "Landroid/view/MotionEvent$PointerProperties;";
/// Dedo en una pantalla táctil.
const TOUCHSCREEN: i32 = 0x1002;
const FINGER: i32 = 1;

impl Vm {
    /// Lo que un `MotionEvent` de Android 17 tiene y uno de Android 2 no.
    pub(crate) fn register_motion17(&mut self) {
        let Some(class) = self.classes.get_mut(EV) else { return };
        let mut add = |name: &str, sig: &str, flags: u32| {
            if class.methods.iter().any(|m| m.name == name && m.signature == sig) { return; }
            class.methods.push(MethodInfo { name: name.into(), access_flags: flags, signature: sig.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) });
        };
        for n in ["getX", "getY", "getRawX", "getRawY", "getPressure", "getSize", "getTouchMajor", "getTouchMinor", "getToolMajor", "getToolMinor", "getOrientation"] {
            add(n, "()F", 1);
            add(n, "(I)F", 1);
        }
        for n in ["getXPrecision", "getYPrecision"] { add(n, "()F", 1); }
        for n in ["getActionIndex", "getHistorySize", "getButtonState", "getActionButton", "getMetaState", "getFlags", "getEdgeFlags", "getDeviceId", "getSource", "getClassification"] {
            add(n, "()I", 1);
        }
        for n in ["getPointerId", "findPointerIndex", "getToolType"] { add(n, "(I)I", 1); }
        for n in ["isButtonPressed", "isFromSource"] { add(n, "(I)Z", 1); }
        for n in ["offsetLocation", "setLocation"] { add(n, "(FF)V", 1); }
        add("setAction", "(I)V", 1);
        add("getAxisValue", "(I)F", 1);
        add("getAxisValue", "(II)F", 1);
        add("getEventTimeNanos", "()J", 1);
        add("getPointerCoords", &format!("(I{COORDS})V"), 1);
        add("getPointerProperties", &format!("(I{PROPS})V"), 1);
        for n in ["obtain", "obtainNoHistory"] { add(n, &format!("({EV}){EV}"), 9); }
        for sig in ["(JJIFFI)", "(JJIFFFFIFFII)", "(JJIIFFFFIFFII)"] { add("obtain", &format!("{sig}{EV}"), 9); }
        add("obtain", &format!("(JJII[{PROPS}[{COORDS}IIFFIIII){EV}"), 9);
    }

    pub(crate) fn uptime_ns(&self) -> i64 {
        let mut t: libc::timespec = unsafe { std::mem::zeroed() };
        // SAFETY: `t` es memoria nuestra.
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
        t.tv_sec * 1_000_000_000 + t.tv_nsec
    }

    /// Un número de 64 bits en un objeto del sistema.
    pub(crate) fn put_wide(&mut self, obj: u32, class: &str, name: &str, v: i64) {
        self.set_obj_field(obj, class, name, "J", v as u32);
        self.set_obj_field(obj, class, &format!("{name}:alto"), "J", (v >> 32) as u32);
    }
    pub(crate) fn take_wide(&self, obj: u32, class: &str, name: &str) -> i64 {
        (self.obj_field(obj, class, name, "J") as u64 | (self.obj_field(obj, class, &format!("{name}:alto"), "J") as u64) << 32) as i64
    }

    /// Completa un evento: dónde está el dedo en la pantalla y cuándo.
    pub(crate) fn stamp_motion(&mut self, ev: u32, raw: (i32, i32), down: i64) {
        self.set_obj_field(ev, EV, "mRawX", "F", (raw.0 as f32).to_bits());
        self.set_obj_field(ev, EV, "mRawY", "F", (raw.1 as f32).to_bits());
        self.set_obj_field(ev, EV, "mStamped", "Z", 1);
        self.put_wide(ev, EV, "mDown", down);
        let now = self.uptime_ns();
        self.put_wide(ev, EV, "mTime", now);
    }

    fn copy_motion(&mut self, from: u32) -> Result<u32, VmError> {
        let to = self.alloc_object(EV)?;
        for f in ["mX", "mY", "mRawX", "mRawY"] { let v = self.obj_field(from, EV, f, "F"); self.set_obj_field(to, EV, f, "F", v); }
        for f in ["mAction", "mPointer"] { let v = self.obj_field(from, EV, f, "I"); self.set_obj_field(to, EV, f, "I", v); }
        let stamped = self.obj_field(from, EV, "mStamped", "Z") != 0;
        for f in ["mDown", "mTime"] {
            let v = if stamped { self.take_wide(from, EV, f) } else { self.uptime_ns() };
            self.put_wide(to, EV, f, v);
        }
        self.set_obj_field(to, EV, "mStamped", "Z", 1);
        Ok(to)
    }

    /// `MotionEvent` y `PointerCoords` en el perfil de Android 17.
    pub(crate) fn motion17_dispatch(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = a(0);
        let int = |v: i32| Some(Ok(Outcome::ReturnInt(v)));
        let float = |v: f32| Some(Ok(Outcome::ReturnInt(v.to_bits() as i32)));
        let void = || Some(Ok(Outcome::ReturnVoid));
        if declaring == COORDS {
            match name {
                "<init>" if sig == "()V" => {}
                "clear" => for f in ["x", "y", "pressure", "size", "touchMajor", "touchMinor", "toolMajor", "toolMinor", "orientation"] {
                    self.set_obj_field(me, COORDS, f, "F", 0);
                },
                "isResampled" => return int(0),
                "setAxisValue" => {
                    let f = ["x", "y", "pressure", "size", "touchMajor", "touchMinor", "toolMajor", "toolMinor", "orientation"];
                    match f.get(a(1) as usize) {
                        Some(f) => self.set_obj_field(me, COORDS, f, "F", a(2)),
                        None => self.set_obj_field(me, COORDS, &format!("axis:{}", a(1)), "F", a(2)),
                    }
                }
                _ => return None,
            }
            return void();
        }
        if declaring == PROPS && name == "<init>" { return void(); }
        if declaring != EV { return None; }
        if name.starts_with("obtain") {
            if sig.starts_with("(Landroid/view/MotionEvent;)") {
                return Some(self.copy_motion(me).map(Outcome::ReturnObject));
            }
            // (downTime, eventTime, action, …): milisegundos desde el arranque.
            let wide = |i: usize| (a(i) as u64 | (a(i + 1) as u64) << 32) as i64;
            let ev = match self.alloc_object(EV) { Ok(h) => h, Err(e) => return Some(Err(e)) };
            self.set_obj_field(ev, EV, "mAction", "I", a(4));
            let (x, y) = if sig.starts_with("(JJII[") {
                let first = |vm: &Vm, k: usize| vm.array_get_at(a(k), 0).map_or(0, |v| v as u32);
                let (id, at) = (first(self, 6), first(self, 7));
                let id = self.obj_field(id, PROPS, "id", "I");
                self.set_obj_field(ev, EV, "mPointer", "I", id);
                (self.obj_field(at, COORDS, "x", "F"), self.obj_field(at, COORDS, "y", "F"))
            } else if sig.starts_with("(JJIF") {
                (a(5), a(6))
            } else if sig.starts_with("(JJIIF") {
                (a(6), a(7))
            } else {
                return None;
            };
            for f in ["mX", "mRawX"] { self.set_obj_field(ev, EV, f, "F", x); }
            for f in ["mY", "mRawY"] { self.set_obj_field(ev, EV, f, "F", y); }
            self.set_obj_field(ev, EV, "mStamped", "Z", 1);
            self.put_wide(ev, EV, "mDown", wide(0) * 1_000_000);
            self.put_wide(ev, EV, "mTime", wide(2) * 1_000_000);
            return Some(Ok(Outcome::ReturnObject(ev)));
        }
        let stamped = self.obj_field(me, EV, "mStamped", "Z") != 0;
        let get = |vm: &Vm, f: &str| f32::from_bits(vm.obj_field(me, EV, f, "F"));
        let action = self.obj_field(me, EV, "mAction", "I") as i32;
        let time = |vm: &Vm, f: &str| if stamped { vm.take_wide(me, EV, f) } else { vm.uptime_ns() };
        let wide = |v: i64| Some(Ok(Outcome::ReturnWide(v)));
        let up = matches!(action & 0xff, 1 | 3 | 6);
        // Un solo dedo: el índice 0 es el único que vale.
        if (sig == "(I)F" && name != "getAxisValue" || matches!(name, "getPointerId" | "getToolType" | "getPointerCoords" | "getPointerProperties")) && a(1) != 0 {
            return Some(Err(VmError::IllegalArgument("pointerIndex out of range".into())));
        }
        match name {
            "getAction" => int(action),
            "setAction" => { self.set_obj_field(me, EV, "mAction", "I", a(1)); void() }
            "getActionMasked" => int(action & 0xff),
            "getActionIndex" => int(action >> 8 & 0xff),
            "getX" => float(get(self, "mX")),
            "getY" => float(get(self, "mY")),
            "getRawX" => float(get(self, if stamped { "mRawX" } else { "mX" })),
            "getRawY" => float(get(self, if stamped { "mRawY" } else { "mY" })),
            "getPressure" => float(if up { 0.0 } else { 1.0 }),
            "getSize" => float(0.05),
            // Una yema de dedo: unos 7 mm.
            "getTouchMajor" | "getTouchMinor" | "getToolMajor" | "getToolMinor" => float(if up { 0.0 } else { 24.0 * self.density as f32 / 160.0 }),
            "getOrientation" | "getXPrecision" | "getYPrecision" => float(if name == "getOrientation" { 0.0 } else { 1.0 }),
            "getAxisValue" => match a(1) { 0 => float(get(self, "mX")), 1 => float(get(self, "mY")), 2 => float(if up { 0.0 } else { 1.0 }), _ => float(0.0) },
            "getEventTime" => { let t = time(self, "mTime"); wide(t / 1_000_000) }
            "getEventTimeNanos" => { let t = time(self, "mTime"); wide(t) }
            "getDownTime" => { let t = time(self, "mDown"); wide(t / 1_000_000) }
            "getPointerCount" => int(1),
            "getPointerId" => int(self.obj_field(me, EV, "mPointer", "I") as i32),
            "findPointerIndex" => int(if a(1) == self.obj_field(me, EV, "mPointer", "I") { 0 } else { -1 }),
            "getHistorySize" | "getButtonState" | "getActionButton" | "getMetaState" | "getFlags" | "getEdgeFlags" | "getDeviceId" | "getClassification" => int(0),
            "isButtonPressed" => int(0),
            "getToolType" => int(FINGER),
            "getSource" => int(TOUCHSCREEN),
            "isFromSource" => int((TOUCHSCREEN & a(1) as i32 == a(1) as i32) as i32),
            "offsetLocation" | "setLocation" => {
                let (dx, dy) = (f32::from_bits(a(1)), f32::from_bits(a(2)));
                let (dx, dy) = if name == "setLocation" { (dx - get(self, "mX"), dy - get(self, "mY")) } else { (dx, dy) };
                let (x, y) = (get(self, "mX") + dx, get(self, "mY") + dy);
                self.set_obj_field(me, EV, "mX", "F", x.to_bits());
                self.set_obj_field(me, EV, "mY", "F", y.to_bits());
                void()
            }
            "getPointerCoords" => {
                let size = if up { 0.0f32 } else { 24.0 * self.density as f32 / 160.0 };
                for (f, v) in [("x", get(self, "mX")), ("y", get(self, "mY")), ("pressure", if up { 0.0 } else { 1.0 }),
                    ("size", 0.05), ("touchMajor", size), ("touchMinor", size), ("toolMajor", size), ("toolMinor", size)] {
                    self.set_obj_field(a(2), COORDS, f, "F", v.to_bits());
                }
                void()
            }
            "getPointerProperties" => {
                let id = self.obj_field(me, EV, "mPointer", "I");
                self.set_obj_field(a(2), PROPS, "id", "I", id);
                self.set_obj_field(a(2), PROPS, "toolType", "I", FINGER as u32);
                void()
            }
            "recycle" => void(),
            _ => None,
        }
    }

    fn text_input(&mut self, name: &str, sig: &str, args: &[u32]) -> bool {
        match self.call_static_sig(TEXT_INPUT, name, sig, args) {
            Ok(Outcome::ReturnInt(v)) => v != 0,
            Ok(_) => true,
            Err(e) => {
                let why = self.describe_error(&e);
                self.log_framework(format!("teclado: {name}: {why}"));
                false
            }
        }
    }

    /// ¿Edita texto esta vista con su propia conexión, y no con un campo
    /// nuestro?
    fn has_own_editor(&self, view: u32) -> bool {
        self.web_layer && self.object_class(view).is_some_and(|c| self
            .find_method_declaring(c, "onCreateInputConnection", "(Landroid/view/inputmethod/EditorInfo;)Landroid/view/inputmethod/InputConnection;")
            .is_some_and(|(_, m)| matches!(m.kind, MethodKind::Code { .. })))
    }

    /// Una vista con conexión propia pide el foco o que se abra de nuevo.
    pub(crate) fn serve_text(&mut self, view: u32) {
        if !self.has_own_editor(view) { return; }
        self.text_served = view;
        self.text_input("start", "(Landroid/view/View;)V", &[view]);
    }

    /// `showSoftInput` de una vista así.
    fn show_keyboard(&mut self, view: u32) -> bool {
        if !self.has_own_editor(view) { return false; }
        // Pasó por un momento sin campo de texto (cambio de página) y cerró
        // su conexión: el teclado que pide ahora necesita una nueva.
        if self.text_served != view || !self.text_input("active", "()Z", &[]) { self.serve_text(view); }
        self.focused_view = view;
        self.keyboard_open = true;
        self.force_render = true;
        true
    }

    /// Texto del teclado para la página. `None`: no lo está editando ella.
    pub(crate) fn web_text(&mut self, text: &str) -> Option<String> {
        if self.text_served == 0 || !self.has_own_editor(self.focused_view) { return None; }
        self.force_render = true;
        let ok = match text {
            "\u{8}" => self.text_input("delete", "()Z", &[]),
            "\n" => self.text_input("enter", "()Z", &[]),
            _ => { let s = self.alloc_string(text); self.text_input("commit", "(Ljava/lang/String;)Z", &[s]) }
        };
        // Sin conexión no hay dónde escribir: nunca en el texto de la vista,
        // que podría ser una contraseña a la vista de todos.
        Some(if ok { "(en la página)" } else { "(la página no tiene un campo de texto abierto)" }.to_string())
    }

    /// Intro: a la página, o a quien escuche la acción del campo de texto.
    pub fn enter_text(&mut self) -> Result<Option<String>, VmError> {
        if let Some(t) = self.web_text("\n") { return Ok(Some(t)); }
        let view = self.focused_view;
        let listener = self.obj_field(view, TEXT_VIEW, "a2:editorAction", "Ljava/lang/Object;");
        if view == 0 || listener == 0 { return Ok(None); }
        let action = match self.obj_field(view, TEXT_VIEW, "a2:imeOptions", "I") & 0xff { 0 => 6, v => v };
        self.force_render = true;
        self.keyboard_open = false;
        self.call_instance(listener, "onEditorAction", "(Landroid/widget/TextView;ILandroid/view/KeyEvent;)Z", &[listener, view, action, 0])?;
        Ok(Some("acción del campo".into()))
    }

    /// Teclado y campos de texto en Android 17.
    pub(crate) fn input17_dispatch(&mut self, declaring: &str, args: &[u32], name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        match name {
            "setOnEditorActionListener" => {
                self.set_obj_field(a(0), TEXT_VIEW, "a2:editorAction", "Ljava/lang/Object;", a(1));
                return Some(Ok(Outcome::ReturnVoid));
            }
            "setImeOptions" => {
                self.set_obj_field(a(0), TEXT_VIEW, "a2:imeOptions", "I", a(1));
                return Some(Ok(Outcome::ReturnVoid));
            }
            "getImeOptions" => return Some(Ok(Outcome::ReturnInt(self.obj_field(a(0), TEXT_VIEW, "a2:imeOptions", "I") as i32))),
            // Su conexión recibe el texto; el foco del árbol no cambia.
            "requestFocus" => { self.serve_text(a(0)); return None; }
            _ => {}
        }
        if declaring != "Landroid/view/inputmethod/InputMethodManager;" { return None; }
        match name {
            "showSoftInput" if self.show_keyboard(a(1)) => Some(Ok(Outcome::ReturnInt(1))),
            "restartInput" => { self.serve_text(a(1)); Some(Ok(Outcome::ReturnVoid)) }
            "hideSoftInputFromWindow" if self.has_own_editor(self.focused_view) => {
                let was = std::mem::take(&mut self.keyboard_open);
                self.force_render |= was;
                Some(Ok(Outcome::ReturnInt(was as i32)))
            }
            "isAcceptingText" => Some(Ok(Outcome::ReturnInt((self.focused_view != 0) as i32))),
            _ => None,
        }
    }

    /// `scrollTo` y `overScrollBy` de una vista web: avisan a la vista, que
    /// es la que sabe hasta dónde llega su contenido.
    pub(crate) fn scroll17_dispatch(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let view = a(0);
        let class = self.object_class(view)?.to_string();
        if !self.class_is(&class, crate::web17::VIEW) { return None; }
        let at = |vm: &Vm| (vm.obj_field(view, &class, "mScrollX", "I"), vm.obj_field(view, &class, "mScrollY", "I"));
        match name {
            "scrollTo" => {
                let old = at(self);
                let new = (a(1), a(2));
                if old == new { return Some(Ok(Outcome::ReturnVoid)); }
                self.set_obj_field(view, &class, "mScrollX", "I", new.0);
                self.set_obj_field(view, &class, "mScrollY", "I", new.1);
                if let Some(n) = self.find_view_node_mut(view) { (n.scroll_x, n.scroll_y) = (new.0 as i32, new.1 as i32); }
                self.force_render = true;
                Some(self.call_instance(view, "onScrollChanged", "(IIII)V", &[view, new.0, new.1, old.0, old.1]).map(|_| Outcome::ReturnVoid))
            }
            "overScrollBy" if sig == "(IIIIIIIIZ)Z" => {
                // (dx, dy, x, y, rango x, rango y, exceso x, exceso y, dedo)
                let n = |i: usize| a(i) as i32;
                let limit = |to: i32, range: i32, over: i32| { let v = to.clamp(-over, (range + over).max(-over)); (v, v != to) };
                let ((x, cx), (y, cy)) = (limit(n(3) + n(1), n(5), n(7)), limit(n(4) + n(2), n(6), n(8)));
                Some(self.call_instance(view, "onOverScrolled", "(IIZZ)V", &[view, x as u32, y as u32, cx as u32, cy as u32])
                    .map(|_| Outcome::ReturnInt((cx || cy) as i32)))
            }
            _ => None,
        }
    }

    /// Arrastra `dy` px la lista de la app que hay bajo el dedo (RecyclerView,
    /// NestedScrollView…). Las reglas de AndroidX deciden el reparto: primero
    /// el padre (la barra que se pliega), luego la lista, y el resto al padre.
    pub(crate) fn scroll_app_view(&mut self, x: i32, y: i32, dy: i32) -> bool {
        const RANGE: &str = "computeVerticalScrollRange";
        if self.api_profile != ApiProfile::Android17 || dy == 0 { return false; }
        fn under(n: &gui::ViewNode, x: i32, y: i32, out: &mut Vec<u32>) {
            let (l, t, w, h) = n.bounds;
            if n.visibility != 0 || x < l || y < t || x >= l + w || y >= t + h { return; }
            if n.handle != 0 { out.push(n.handle); }
            // Solo la rama de delante, como el reparto de toques de Android.
            let (x, y) = (x + n.scroll_x, y + n.scroll_y);
            for c in n.children.iter().rev() {
                let before = out.len();
                under(c, x, y, out);
                if out.len() > before { break; }
            }
        }
        let mut views = Vec::new();
        if let Some(root) = self.content_view.as_ref() { under(root, x, y, &mut views); }
        views.retain(|h| {
            let class = self.object_class(*h).unwrap_or("").to_string();
            self.find_method_declaring(&class, RANGE, "()I").is_some_and(|(d, _)| !crate::spaces::system_class(&d))
        });
        let mark = self.extra_gc_roots.len();
        self.extra_gc_roots.extend(&views);
        let moved = views.iter().rev().any(|v| self.scroll_view_by(*v, dy).unwrap_or(false));
        self.extra_gc_roots.truncate(mark);
        if moved {
            self.services.tree_scrolled = true;
            self.force_render = true;
        }
        moved
    }

    fn scroll_view_by(&mut self, view: u32, dy: i32) -> Result<bool, VmError> {
        let class = self.object_class(view).unwrap_or("").to_string();
        let has = |vm: &Vm, n: &str, s: &str| vm.find_method_declaring(&class, n, s).is_some_and(|(d, _)| !crate::spaces::system_class(&d));
        let int = |vm: &mut Vm, n: &str| match vm.call_instance(view, n, "()I", &[view]) { Ok(Outcome::ReturnInt(v)) => v, _ => 0 };
        let nested = has(self, "startNestedScroll", "(II)Z") && has(self, "dispatchNestedPreScroll", "(II[I[II)Z") && has(self, "dispatchNestedScroll", "(IIII[II)Z")
            && matches!(self.call_instance(view, "startNestedScroll", "(II)Z", &[view, 2, 0])?, Outcome::ReturnInt(1));
        let mut left = dy;
        if nested {
            let used = self.alloc_array("[I", 2)?;
            self.extra_gc_roots.push(used);
            self.call_instance(view, "dispatchNestedPreScroll", "(II[I[II)Z", &[view, 0, dy as u32, used, 0, 0])?;
            left -= self.array_get_at(used, 1).unwrap_or(0) as i32;
        }
        let (range, extent, offset) = (int(self, "computeVerticalScrollRange"), int(self, "computeVerticalScrollExtent"), int(self, "computeVerticalScrollOffset"));
        let step = left.clamp(-offset.max(0), (range - extent - offset).max(0));
        if step != 0 {
            let before = int(self, "getScrollY");
            self.call_instance(view, "scrollBy", "(II)V", &[view, 0, step as u32])?;
            let after = int(self, "getScrollY");
            if after != before {
                let sx = int(self, "getScrollX") as u32;
                let _ = self.call_instance(view, "onScrollChanged", "(IIII)V", &[view, sx, after as u32, sx, before as u32]);
            }
            left -= step;
        }
        if nested {
            if left != 0 { self.call_instance(view, "dispatchNestedScroll", "(IIII[II)Z", &[view, 0, step as u32, 0, left as u32, 0, 0])?; }
            if has(self, "stopNestedScroll", "(I)V") { self.call_instance(view, "stopNestedScroll", "(I)V", &[view, 0])?; }
        }
        Ok(nested || step != 0)
    }

    /// Vista web bajo el dedo, si no hay nada del sistema delante.
    fn web_view_at(&self, x: i32, y: i32) -> u32 {
        if !self.web_layer || self.is_locked() || self.power_menu || self.recents_open || self.shade_open
            || self.active_dialog.is_some() || self.active_menu.is_some() || self.search_dialog.is_some() { return 0; }
        let height = if self.services.last_render_height > 0 { self.services.last_render_height } else { self.display_height };
        let nav = if self.nav_bar { gui::nav_bar_h() } else { 0 };
        let keys = if self.keyboard_open() { gui::keyboard_h() } else { 0 };
        if (self.status_bar && y < gui::status_bar_h()) || y >= height - nav - keys { return 0; }
        fn walk(vm: &Vm, n: &gui::ViewNode, x: i32, y: i32) -> Option<u32> {
            let b = n.bounds;
            if n.visibility != 0 || x < b.0 || y < b.1 || x >= b.0 + b.2 || y >= b.1 + b.3 { return None; }
            if n.handle != 0 && vm.object_class(n.handle).is_some_and(|c| vm.class_is(c, crate::web17::VIEW)) { return Some(n.handle); }
            // Lo de delante tapa a lo de detrás.
            n.children.iter().rev().find(|c| {
                let b = c.bounds;
                c.visibility == 0 && x >= b.0 && y >= b.1 && x < b.0 + b.2 && y < b.1 + b.3
            }).and_then(|c| walk(vm, c, x, y))
        }
        self.content_view.as_ref().and_then(|root| walk(self, root, x, y)).unwrap_or(0)
    }

    /// El dedo se ha puesto: cuándo, para medir luego su velocidad.
    pub fn touch_began(&mut self) { self.touch_down_at = self.uptime_ns(); }

    /// ¿Se queda la vista con este paso del gesto? Primero su `OnTouchListener`
    /// y luego su `onTouchEvent`, si es de la app.
    fn give_touch(&mut self, view: u32, action: u32, x: i32, y: i32) -> bool {
        const TOUCH: &str = "(Landroid/view/View;Landroid/view/MotionEvent;)Z";
        let listener = self.content_view.as_ref().and_then(|r| r.find_by_handle_ref(view)).map_or(0, |n| n.on_touch_listener);
        if listener != 0 {
            let Some(event) = self.touch_event(view, action, x, y) else { return false };
            match self.run_as_owner(&[listener, view], |vm| vm.call_instance(listener, "onTouch", TOUCH, &[listener, view, event])) {
                Ok(Outcome::ReturnInt(v)) if v != 0 => return true,
                Err(e) => { let why = self.describe_error(&e); self.log_framework(format!("onTouch falló: {why}")); }
                _ => {}
            }
        }
        self.send_touch(view, "onTouchEvent", action, x, y)
    }

    /// Arrastre dentro de una app moderna, con el reparto de Android: el de
    /// dentro lo recibe primero y el de fuera se lo puede quitar.
    /// `phase` 0 empieza (el dedo bajó en `from` y ya va por `x, y`), 1 sigue y
    /// 2 acaba. Al empezar dice si alguien lo quiere; si no, no pasa nada.
    pub fn app_drag(&mut self, phase: u8, from: (i32, i32), x: i32, y: i32) -> bool {
        if self.api_profile != ApiProfile::Android17 { return false; }
        if phase == 0 {
            if self.is_locked() || self.power_menu || self.recents_open || self.shade_open || self.active_dialog.is_some()
                || self.active_menu.is_some() || self.search_dialog.is_some() { return false; }
            self.drag_kept.clear();
            let mut path = self.content_view.as_ref().map(|r| crate::gui::under_finger(r, from.0, from.1)).unwrap_or_default();
            let top = path.iter().position(|h| self.send_touch(*h, "onInterceptTouchEvent", 0, from.0, from.1));
            if let Some(i) = top { path.truncate(i + 1); }
            // Un botón también se queda el dedo, pero no hace nada al arrastrar.
            let button = |vm: &Vm, h: u32| vm.content_view.as_ref().and_then(|r| r.find_by_handle_ref(h)).is_some_and(|n| n.clickable || n.on_click_listener != 0);
            let mut held = None;
            for i in (0..path.len()).rev() {
                if self.give_touch(path[i], 0, from.0, from.1) { held = Some((i, true)); break; }
                if button(self, path[i]) { held = Some((i, false)); break; }
            }
            let Some((i, wants)) = held else { return false };
            let target = path[i];
            path.truncate(i);
            self.drag_target = (target, path);
            self.drag_step(2, x, y);
            if !wants && self.drag_target.0 == target {
                self.drag_target = Default::default();
                return false;
            }
        } else if self.drag_target.0 == 0 {
            return false;
        } else {
            self.drag_step(if phase == 1 { 2 } else { 1 }, x, y);
            if phase == 2 { self.drag_target = Default::default(); }
        }
        self.force_render = true;
        true
    }

    fn drag_step(&mut self, action: u32, x: i32, y: i32) {
        let above = self.drag_target.1.clone();
        // La petición vale para la vista a la que se hizo y todas las de encima.
        let free = above.iter().rposition(|h| self.drag_kept.contains(h)).map_or(0, |i| i + 1);
        if let Some(i) = (free..above.len()).find(|i| self.send_touch(above[*i], "onInterceptTouchEvent", action, x, y)) {
            let old = std::mem::replace(&mut self.drag_target, (above[i], above[..i].to_vec())).0;
            self.give_touch(old, 3, x, y);
            if action == 2 { return; }
        }
        self.give_touch(self.drag_target.0, action, x, y);
    }

    /// Dedo sobre una página: 0 baja, 1 se mueve, 2 se levanta.
    pub(crate) fn web_touch(&mut self, phase: u8, x: i32, y: i32) -> bool {
        if phase == 0 {
            self.web_target = self.web_view_at(x, y);
            if self.web_target == 0 { return false; }
            self.touch_down_at = self.uptime_ns();
            self.web_last = (x, y);
        }
        let target = self.web_target;
        if target == 0 { return false; }
        // Quieto no hay evento, como en un dispositivo.
        if phase == 1 && self.web_last == (x, y) { return true; }
        self.web_last = (x, y);
        let gone = self.find_view_node_mut(target).is_none() || self.active_dialog.is_some() || self.is_locked();
        let action = match phase { 0 => 0, _ if gone => 3, 1 => 2, _ => 1 };
        self.send_touch(target, "onTouchEvent", action, x, y);
        if matches!(action, 1 | 3) { self.web_target = 0; }
        self.force_render = true;
        true
    }
}
