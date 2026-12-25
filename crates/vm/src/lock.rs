//! La pantalla de bloqueo es una app de Android 17 (asteroid-apps/bloqueo: el
//! `LockScreen` y el `SlidingTab` de Android 2.2 con Material Design).
//!
//! Aquí está lo que hace el sistema por ella: abrirla encima de lo que haya,
//! no dejar que nada la tape, darle los toques y avisarla de la hora y la
//! batería. Si falta o falla, queda la que dibuja `gui::keyguard`.
use crate::object::{MethodKind, Outcome};
use crate::phone::{self, CallState, Order};
use crate::{gui, Vm};

pub const LOCK_PACKAGE: &str = "es.raul.asteroid.bloqueo";
/// La app de Teléfono (asteroid-apps/telefono): la única que puede llamar.
pub const DIALER_PACKAGE: &str = "es.raul.asteroid.telefono";
const INTENT: &str = "Landroid/content/Intent;";
const MOTION: &str = "Landroid/view/MotionEvent;";
const BATTERY: &str = "android.intent.action.BATTERY_CHANGED";
const PHONE_STATE: &str = "android.intent.action.PHONE_STATE";
const CALL_SCREEN: &str = "Les/raul/asteroid/bloqueo/CallActivity;";
const TELECOM: &str = "Landroid/telecom/TelecomManager;";
const SIM_STATE: &str = "android.intent.action.SIM_STATE_CHANGED";

/// La app de bloqueo en pantalla y lo que tapó.
pub(crate) struct LockApp {
    handle: u32,
    /// Vista que recibe el dedo hasta que se levanta.
    target: u32,
    menu: Option<crate::ActiveMenu>,
    search: Option<(u32, String)>,
    keyboard: bool,
    focused: u32,
    /// Último minuto y estado de batería anunciados.
    minute: u64,
    battery: (u8, bool, bool),
    phone: (crate::phone::Sim, bool, String),
}

/// Actividad que otra app quiso abrir con la pantalla bloqueada.
pub(crate) type PendingStart = (u32, u32, i32);

fn minute_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 60)
}

impl Vm {
    /// La app de bloqueo sigue en la pila: nadie ha desbloqueado.
    pub(crate) fn lock_app_shown(&self) -> bool {
        self.lock_app.as_ref().is_some_and(|l| self.activity_stack.iter().any(|r| r.handle == l.handle))
    }

    /// La pantalla de bloqueo se ha rehecho: ahora es `new`.
    pub(crate) fn lock_app_remade(&mut self, old: u32, new: u32) {
        if let Some(l) = self.lock_app.as_mut().filter(|l| l.handle == old) { l.handle = new; }
    }

    /// Abre la app de bloqueo. `false` si no está o falló.
    pub(crate) fn open_lock_app(&mut self) -> bool {
        if self.lock_app_shown() { return true; }
        let Some(class) = self.installed_packages.iter().find(|p| p.package == LOCK_PACKAGE).and_then(|p| p.launcher_activity.clone()) else {
            return false;
        };
        let Ok(intent) = self.alloc_object(INTENT) else { return false };
        self.open_over(&format!("L{};", class.replace('.', "/")), intent)
    }

    /// Pone una pantalla de la app de bloqueo encima de todo lo que haya.
    fn open_over(&mut self, descriptor: &str, intent: u32) -> bool {
        self.sync_lock_app();
        if self.lock_app_broken || self.activity_stack.is_empty() || self.package_name.as_deref() == Some(LOCK_PACKAGE) {
            return false;
        }
        let covered = LockApp {
            handle: 0,
            target: 0,
            menu: self.active_menu.take(),
            search: self.search_dialog.take(),
            keyboard: std::mem::take(&mut self.keyboard_open),
            focused: self.focused_view,
            minute: minute_now(),
            phone: crate::phone::state().notice(),
            battery: self.lock_battery(),
        };
        let context = self.activity_stack.last().map_or(0, |r| r.handle);
        let opened = self.launch_activity(LOCK_PACKAGE, descriptor, intent, context, -1);
        self.recent_tasks.retain(|r| r.package != LOCK_PACKAGE);
        self.lock_app = Some(covered);
        let handle = self.activity_stack.last().filter(|r| r.package == LOCK_PACKAGE).map_or(0, |r| r.handle);
        if opened.is_err() || handle == 0 || self.content_view.is_none() {
            let why = opened.err().map_or("sin vista".into(), |e| self.describe_error(&e));
            self.log_framework(format!("app de bloqueo: {why}; se usa la del sistema"));
            self.lock_app_broken = true;
            if handle != 0 { let _ = self.finish_top_activity(); }
            self.sync_lock_app();
            return false;
        }
        if let Some(l) = self.lock_app.as_mut() { l.handle = handle; }
        // Sin barra de título: detrás se ve el fondo de pantalla. Y aparece
        // de golpe, sin la animación de abrir una app.
        self.window_title.clear();
        self.last_foreground.clear();
        self.transition = None;
        true
    }

    /// Enseña la llamada que haya y avisa a su pantalla cuando cambia. Cierto
    /// si acaba de aparecer: hay que encender el móvil.
    pub fn call_tick(&mut self) -> bool {
        phone::set_ringer(self.services.ringer_mode as i32);
        let call = phone::call();
        let now = call.as_ref().map(|c| (c.id, c.state));
        if now == self.call_seen { return false; }
        let before = std::mem::replace(&mut self.call_seen, now);
        self.note_call(call.as_ref());
        let Ok(intent) = self.intent_with_action(PHONE_STATE) else { return false };
        let state = match now { None => "IDLE", Some((_, CallState::Ringing)) => "RINGING", Some((_, CallState::Dialing | CallState::Talking | CallState::Held)) => "OFFHOOK" };
        self.put_text(intent, "state", state);
        if matches!(now, Some((_, CallState::Dialing))) { self.put_text(intent, "asteroid.dialing", "1"); }
        if matches!(now, Some((_, CallState::Held))) { self.put_text(intent, "asteroid.held", "1"); }
        if let (Some(c), true) = (&call, before.map(|b| b.0) != now.map(|n| n.0)) {
            if let Some(number) = &c.number { self.put_text(intent, "incoming_number", number); }
            return self.open_call_screen(intent);
        }
        let context = self.lock_app.as_ref().map_or(0, |l| l.handle);
        self.tell_lock_app(intent, PHONE_STATE, context);
        self.sync_lock_app();
        false
    }

    fn open_call_screen(&mut self, intent: u32) -> bool {
        self.power_menu = false;
        self.power_panel = None;
        self.recents_open = false;
        self.set_shade_open(false);
        let shown = if self.lock_app_shown() {
            let context = self.activity_stack.last().map_or(0, |r| r.handle);
            let opened = self.launch_activity(LOCK_PACKAGE, CALL_SCREEN, intent, context, -1);
            self.recent_tasks.retain(|r| r.package != LOCK_PACKAGE);
            self.window_title.clear();
            self.transition = None;
            match opened {
                Ok(_) => true,
                Err(e) => {
                    let why = self.describe_error(&e);
                    self.log_framework(format!("pantalla de llamada: {why}"));
                    false
                }
            }
        } else {
            self.open_over(CALL_SCREEN, intent)
        };
        self.force_render = true;
        self.last_frame_fingerprint = None;
        shown
    }

    fn put_text(&mut self, intent: u32, key: &str, value: &str) {
        let (key, value) = (self.alloc_string(key), self.alloc_string(value));
        let _ = self.call_instance(intent, "putExtra", "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[intent, key, value]);
    }

    pub(crate) fn register_telecom(&mut self) {
        use crate::android::{cls, nm};
        let info = self.classes.entry(TELECOM.into()).or_insert_with(|| cls(TELECOM, Some("Ljava/lang/Object;"), vec![], vec![]));
        for (name, sig) in [("placeCall", "(Landroid/net/Uri;Landroid/os/Bundle;)V"), ("acceptRingingCall", "()V"), ("endCall", "()Z"), ("isInCall", "()Z")] {
            info.methods.retain(|m| !(m.name == name && m.signature == sig));
            info.methods.push(nm(name, sig));
        }
        // No son constantes de compilación: las apps las leen al ejecutarse.
        const PHONE: &str = "Landroid/telephony/TelephonyManager;";
        const STRING: &str = "Ljava/lang/String;";
        for (name, value) in [("EXTRA_STATE_IDLE", "IDLE"), ("EXTRA_STATE_RINGING", "RINGING"), ("EXTRA_STATE_OFFHOOK", "OFFHOOK")] {
            if let Some(info) = self.classes.get_mut(PHONE).filter(|i| !i.static_fields.iter().any(|f| f.name == name)) {
                info.static_fields.push(crate::android::field(name, STRING));
            }
            let key = (PHONE.to_string(), name.to_string(), STRING.to_string());
            if self.statics.contains_key(&key) { continue; }
            let text = self.alloc_string(value);
            self.statics.insert(key, text);
        }
    }

    /// Coger y colgar, solo la pantalla de llamada; llamar, solo la app de
    /// Teléfono: las demás se la abren al usuario con el número puesto.
    pub(crate) fn telecom_call(&mut self, declaring: &str, args: &[u32], name: &str) -> Option<Result<Outcome, crate::VmError>> {
        if declaring != TELECOM { return None; }
        let trusted = self.package_name.as_deref() == Some(LOCK_PACKAGE);
        let order = |make: fn(u8) -> Order| trusted && phone::call().is_some_and(|c| phone::send(make(c.id)));
        match name {
            "placeCall" => {
                let uri = args.get(1).copied().unwrap_or(0);
                let text = self.obj_field(uri, "Landroid/net/Uri;", "mUri", "Ljava/lang/String;");
                let number = self.string_value(text).and_then(|t| t.strip_prefix("tel:")).and_then(|t| phone::dialable(&t.replace("%2B", "+").replace("%20", "")));
                if let (Some(DIALER_PACKAGE), None, Some(n)) = (self.package_name.as_deref(), phone::call(), number) { phone::send(Order::Dial(n)); }
                Some(Ok(Outcome::ReturnVoid))
            }
            "acceptRingingCall" => { order(Order::Answer); Some(Ok(Outcome::ReturnVoid)) }
            "endCall" => {
                if let (true, Some(c)) = (trusted, self.ongoing_call.as_mut()) { c.refused = true; }
                Some(Ok(Outcome::ReturnInt(order(Order::HangUp) as i32)))
            }
            "isInCall" => Some(Ok(Outcome::ReturnInt(phone::call().is_some() as i32))),
            _ => None,
        }
    }

    /// Micrófono, altavoz, espera y teclado durante la llamada. Las apps leen
    /// el estado; cambiarlo, solo la pantalla de llamada.
    pub(crate) fn call_audio(&mut self, name: &str, args: &[u32]) -> Option<Outcome> {
        let on = args.get(1).copied().unwrap_or(0) != 0;
        match name {
            "isMicrophoneMute" => return Some(Outcome::ReturnInt(phone::muted() as i32)),
            "isSpeakerphoneOn" => return Some(Outcome::ReturnInt(phone::speaker() as i32)),
            "setMicrophoneMute" | "setSpeakerphoneOn" | "setParameters" => {}
            _ => return None,
        }
        if self.package_name.as_deref() == Some(LOCK_PACKAGE) {
            match name {
                "setMicrophoneMute" => phone::set_muted(on),
                "setSpeakerphoneOn" => phone::set_speaker(on),
                _ => {
                    let text = args.get(1).and_then(|h| self.string_value(*h)).unwrap_or_default().to_string();
                    let Some(c) = phone::call() else { return Some(Outcome::ReturnVoid) };
                    match text.split_once('=') {
                        Some(("call_hold", _)) if matches!(c.state, CallState::Talking | CallState::Held) => { phone::send(Order::Hold(c.id)); }
                        Some(("call_tone", key)) => if let [k @ (b'0'..=b'9' | b'*' | b'#')] = key.as_bytes() { phone::send(Order::Tone(c.id, *k)); },
                        _ => {}
                    }
                }
            }
        }
        Some(Outcome::ReturnVoid)
    }

    /// Recoge un desbloqueo: devuelve lo tapado y abre lo que esperaba.
    pub(crate) fn sync_lock_app(&mut self) {
        if self.lock_app.is_none() || self.lock_app_shown() { return; }
        let Some(l) = self.lock_app.take() else { return };
        self.active_menu = l.menu;
        self.search_dialog = l.search;
        self.keyboard_open = l.keyboard;
        self.focused_view = l.focused;
        self.force_render = true;
        self.last_frame_fingerprint = None;
        self.log_framework("pantalla de bloqueo: desbloqueado".into());
        for (intent, context, code) in std::mem::take(&mut self.lock_pending) {
            if let Err(e) = self.start_activity_for_result(intent, context, code) {
                let why = self.describe_error(&e);
                self.log_framework(format!("actividad pendiente del bloqueo: {why}"));
            }
        }
    }

    /// Un toque en la app de bloqueo. Dice si con él se desbloqueó.
    pub(crate) fn lock_app_touch(&mut self, phase: u8, x: i32, y: i32) -> Option<String> {
        let mut target = self.lock_app.as_ref()?.target;
        if phase == 0 {
            target = self.touch_down_target(x, y);
            if let Some(l) = self.lock_app.as_mut() { l.target = target; }
        } else if target != 0 {
            self.send_touch(target, "onTouchEvent", if phase == 1 { 2 } else { 1 }, x, y);
        }
        if phase >= 2 {
            if let Some(l) = self.lock_app.as_mut() { l.target = 0; }
        }
        if target != 0 { self.force_render = true; }
        if self.lock_app_shown() { return None; }
        self.sync_lock_app();
        Some("desbloqueado".into())
    }

    /// `dispatchTouchEvent` de un ACTION_DOWN: de fuera a dentro, quien lo
    /// intercepta; si nadie, de dentro a fuera, quien lo consume.
    pub(crate) fn touch_down_target(&mut self, x: i32, y: i32) -> u32 {
        fn walk(n: &gui::ViewNode, x: i32, y: i32, out: &mut Vec<u32>) {
            let b = n.bounds;
            if n.visibility != 0 || x < b.0 || y < b.1 || x >= b.0 + b.2 || y >= b.1 + b.3 { return; }
            if n.handle != 0 { out.push(n.handle); }
            let before = out.len();
            for c in n.children.iter().rev() {
                walk(c, x, y, out);
                if out.len() > before { break; }
            }
        }
        let mut path = Vec::new();
        if let Some(root) = self.content_view.as_ref() { walk(root, x, y, &mut path); }
        for &h in &path {
            if self.send_touch(h, "onInterceptTouchEvent", 0, x, y) {
                self.send_touch(h, "onTouchEvent", 0, x, y);
                return h;
            }
        }
        path.into_iter().rev().find(|h| self.send_touch(*h, "onTouchEvent", 0, x, y)).unwrap_or(0)
    }

    /// Llama al método táctil de la app, si lo tiene, con coordenadas suyas.
    pub(crate) fn send_touch(&mut self, view: u32, method: &str, action: u32, x: i32, y: i32) -> bool {
        const SIG: &str = "(Landroid/view/MotionEvent;)Z";
        let Some(class) = self.object_class(view).map(str::to_string) else { return false };
        if !self.find_method_declaring(&class, method, SIG).is_some_and(|(_, m)| matches!(m.kind, MethodKind::Code { .. })) {
            return false;
        }
        let Some(event) = self.touch_event(view, action, x, y) else { return false };
        match self.call_instance(view, method, SIG, &[view, event]) {
            Ok(Outcome::ReturnInt(v)) => v != 0,
            Ok(_) => false,
            Err(e) => {
                let why = self.describe_error(&e);
                self.log_framework(format!("bloqueo: {method} falló: {why}"));
                false
            }
        }
    }

    /// Un `MotionEvent` en las coordenadas de la vista.
    pub(crate) fn touch_event(&mut self, view: u32, action: u32, x: i32, y: i32) -> Option<u32> {
        let (vx, vy) = self.content_view.as_ref().and_then(|root| gui::point_in(root, view, x, y))?;
        let event = self.alloc_object(MOTION).ok()?;
        self.set_obj_field(event, MOTION, "mAction", "I", action);
        self.set_obj_field(event, MOTION, "mX", "F", (vx as f32).to_bits());
        self.set_obj_field(event, MOTION, "mY", "F", (vy as f32).to_bits());
        self.stamp_motion(event, (x, y), self.touch_down_at);
        Some(event)
    }

    fn lock_battery(&self) -> (u8, bool, bool) {
        (self.status_state.battery_percent, self.status_state.charging, self.status_state.battery_unknown)
    }

    /// Hora y batería, como los difunde Android, para la app de bloqueo.
    pub(crate) fn lock_app_tick(&mut self) {
        let (minute, battery) = (minute_now(), self.lock_battery());
        let Some(l) = self.lock_app.as_mut() else { return };
        let (new_minute, new_battery) = (l.minute != minute, l.battery != battery);
        (l.minute, l.battery) = (minute, battery);
        let phone = crate::phone::state().notice();
        let new_phone = l.phone != phone;
        l.phone = phone;
        let context = l.handle;
        if new_minute {
            if let Ok(intent) = self.intent_with_action("android.intent.action.TIME_TICK") {
                self.tell_lock_app(intent, "android.intent.action.TIME_TICK", context);
            }
        }
        if new_battery {
            if let Ok(intent) = self.battery_intent() { self.tell_lock_app(intent, BATTERY, context); }
        }
        if new_phone {
            if let Ok(intent) = self.intent_with_action(SIM_STATE) { self.tell_lock_app(intent, SIM_STATE, context); }
        }
    }

    fn tell_lock_app(&mut self, intent: u32, action: &str, context: u32) {
        let prefix = format!("L{}/", LOCK_PACKAGE.replace('.', "/"));
        let targets: Vec<u32> = self.services.receivers.iter()
            .filter(|(r, actions)| actions.iter().any(|a| a == action) && self.object_class(*r).is_some_and(|c| c.starts_with(&prefix)))
            .map(|(r, _)| *r).collect();
        for r in targets {
            if let Err(e) = self.call_instance(r, "onReceive", "(Landroid/content/Context;Landroid/content/Intent;)V", &[r, context, intent]) {
                let why = self.describe_error(&e);
                self.log_framework(format!("bloqueo: {action} falló: {why}"));
            }
        }
        self.force_render = true;
    }

    fn intent_with_action(&mut self, action: &str) -> Result<u32, crate::VmError> {
        let intent = self.alloc_object(INTENT)?;
        let action = self.alloc_string(action);
        self.call_instance(intent, "<init>", "(Ljava/lang/String;)V", &[intent, action])?;
        Ok(intent)
    }

    /// ACTION_BATTERY_CHANGED con el estado real de la batería.
    pub(crate) fn battery_intent(&mut self) -> Result<u32, crate::VmError> {
        let (percent, charging, unknown) = self.lock_battery();
        let intent = self.intent_with_action(BATTERY)?;
        let level = if unknown { 100 } else { u32::from(percent.min(100)) };
        let full = charging && level == 100;
        let status = if unknown { 1 } else if full { 5 } else if charging { 2 } else { 3 };
        for (key, value) in [("level", level), ("scale", 100), ("plugged", u32::from(charging && !unknown)), ("status", status), ("present", u32::from(!unknown))] {
            let key_h = self.alloc_string(key);
            let sig = if key == "present" { "(Ljava/lang/String;Z)Landroid/content/Intent;" } else { "(Ljava/lang/String;I)Landroid/content/Intent;" };
            self.call_instance(intent, "putExtra", sig, &[intent, key_h, value])?;
        }
        Ok(intent)
    }

    /// `android.text.format.DateFormat` del perfil Android 17: escribe la
    /// fecha con el patrón pedido.
    pub(crate) fn date_format_call(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, crate::VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let spanish = self.package_name.as_deref().is_some_and(crate::follows_system_theme);
        let text = match name {
            "getBestDateTimePattern" => {
                let skeleton = self.string_value(a(1)).unwrap_or("").to_string();
                crate::timefmt::best_pattern(&skeleton, spanish)
            }
            "format" => {
                let ms = if sig.starts_with("(Ljava/lang/CharSequence;J)") || sig.starts_with("(Ljava/lang/String;J)") {
                    (u64::from(a(1)) | u64::from(a(2)) << 32) as i64
                } else {
                    let get = if sig.contains("Ljava/util/Calendar;") { "getTimeInMillis" } else { "getTime" };
                    match self.call_instance(a(1), get, "()J", &[a(1)]) {
                        Ok(Outcome::ReturnWide(v)) => v as i64,
                        Ok(_) => return None,
                        Err(e) => return Some(Err(e)),
                    }
                };
                let pattern = self.string_value(a(0))?.to_string();
                crate::timefmt::format_pattern(&pattern, ms, spanish)
            }
            _ => return None,
        };
        Some(Ok(Outcome::ReturnObject(self.alloc_string(&text))))
    }
}
