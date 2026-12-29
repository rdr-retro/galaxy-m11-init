//! El launcher de Android 17 (asteroid-apps/inicio) es una app; aquí, lo que hace el
//! sistema por ella: darle el dedo tal cual (gestos, páginas, arrastrar
//! iconos), abrirle el teclado y avisarla del cambio de tema.
use crate::{gui, Vm};

pub const HOME_PACKAGE: &str = "es.raul.asteroid.inicio";

/// Toby nav, el navegador por defecto del sistema: los intent VIEW
/// http/https se resuelven a él antes que a cualquier otra app.
pub const BROWSER_PACKAGE: &str = "es.raul.asteroid.navegador";

/// Apps propias que siguen el tema del equipo y hablan español.
pub fn follows_system_theme(package: &str) -> bool {
    package.starts_with("es.raul.asteroid.")
}

impl Vm {
    pub(crate) fn home_on_top(&self) -> bool {
        self.activity_stack.last().is_some_and(|r| r.package == HOME_PACKAGE)
    }

    /// ¿Este toque es del launcher y no de lo que el sistema tenga encima?
    fn home_takes(&self, x: i32, y: i32) -> bool {
        if !self.home_on_top() || self.power_menu || self.recents_open || self.shade_open
            || self.active_dialog.is_some() || self.active_menu.is_some() || self.search_dialog.is_some()
        {
            return false;
        }
        gui::set_density(self.density);
        let height = if self.services.last_render_height > 0 { self.services.last_render_height } else { self.display_height };
        let nav = self.nav_inset();
        let keys = if self.keyboard_open() { gui::keyboard_h() } else { 0 };
        if (self.status_bar && y < gui::status_bar_h()) || y >= height - nav - keys { return false; }
        // El campo de búsqueda es una vista del sistema: clic normal.
        let field = self.content_view.as_ref().and_then(|root| gui::hit_test_full(root, x, y))
            .and_then(|hit| self.object_class(hit.view)).is_some_and(|c| c.contains("EditText"));
        !field
    }

    /// Dedo sobre el launcher: 0 baja, 1 se mueve, 2 se levanta. Si al bajar
    /// devuelve `false`, el gesto entero sigue el camino de las demás apps.
    pub fn home_touch(&mut self, phase: u8, x: i32, y: i32) -> bool {
        if self.native_touch(phase, x, y) || self.web_touch(phase, x, y) { return true; }
        if phase == 0 {
            self.touch_down_at = self.uptime_ns();
            self.launch_when_ready = None;
            self.home_target = if self.home_takes(x, y) { self.touch_down_target(x, y) } else { 0 };
        } else if self.home_target != 0 {
            let target = self.home_target;
            // Si algo se ha puesto delante, el gesto se cancela.
            let action = if !self.home_on_top() || self.is_locked() { 3 } else if phase == 1 { 2 } else { 1 };
            self.send_touch(target, "onTouchEvent", action, x, y);
            if action != 2 { self.home_target = 0; }
        } else {
            return false;
        }
        if self.home_target != 0 || phase != 0 { self.force_render = true; }
        self.home_target != 0 || phase != 0
    }

    /// Antes de cada fotograma: sin título, y con el tema que toque.
    pub(crate) fn home_tick(&mut self) {
        if !self.home_on_top() { return; }
        self.window_title.clear();
        if !std::mem::take(&mut self.home_theme_changed) { return; }
        let Some(home) = self.activity_stack.last().map(|r| r.handle) else { return };
        const CONFIG: &str = "Landroid/content/res/Configuration;";
        let told = self.alloc_object(CONFIG)
            .and_then(|c| self.call_instance(home, "onConfigurationChanged", "(Landroid/content/res/Configuration;)V", &[home, c]));
        if let Err(e) = told {
            let why = self.describe_error(&e);
            self.log_framework(format!("launcher: cambio de tema: {why}"));
        }
    }

    /// Recién arrancado el equipo, el código de las apps llega en segundo
    /// plano. Si se toca una que aún no está, se abre en cuanto llegue.
    pub(crate) fn home_launch_later(&mut self, intent: u32) -> Option<String> {
        if self.package_name.as_deref() != Some(HOME_PACKAGE) { return None; }
        let class = self.obj_field(intent, "Landroid/content/Intent;", "mComponent", "Ljava/lang/String;");
        let class = self.string_value(class)?.to_string();
        let name = crate::spaces::java_name(&class);
        let package = self.installed_packages.iter()
            .find(|p| p.launcher_activity.as_deref() == Some(&*name) && !self.package_runtimes.contains_key(&p.package))?
            .package.clone();
        self.log_framework(format!("launcher: {package} se abrirá al terminar de cargar"));
        self.launch_when_ready = Some(package);
        Some(class)
    }

    /// Tras cargar el código de una app: abrirla si estaba esperando y el
    /// launcher sigue delante.
    /// App que se ha tocado y aún no está cargada.
    pub fn waiting_app(&self) -> Option<&str> { self.launch_when_ready.as_deref() }

    pub fn launch_waiting(&mut self) {
        let Some(package) = self.launch_when_ready.take_if(|p| self.package_runtimes.contains_key(p)) else { return };
        if !self.home_on_top() || self.is_locked() { return; }
        if let Err(e) = self.launch_package(&package) {
            let why = self.describe_error(&e);
            self.log_framework(format!("launcher: {package}: {why}"));
        }
    }

    pub fn set_spanish_label(&mut self, package: &str, label: String) {
        self.labels_es.insert(package.to_string(), label + crate::spaces::label_mark(package));
    }

    /// Nombre en español de la app de un `ResolveInfo`, si lo tiene.
    pub(crate) fn home_label(&mut self, info: u32) -> Option<u32> {
        let act = self.obj_field(info, "Landroid/content/pm/ResolveInfo;", "activityInfo", "Landroid/content/pm/ActivityInfo;");
        let package = self.obj_field(act, "Landroid/content/pm/PackageItemInfo;", "packageName", "Ljava/lang/String;");
        let label = self.labels_es.get(self.string_value(package)?)?.clone();
        Some(self.alloc_string(&label))
    }

    /// `showSoftInput` / `hideSoftInputFromWindow` del launcher.
    pub(crate) fn home_keyboard(&mut self, view: Option<u32>) {
        if self.package_name.as_deref() != Some(HOME_PACKAGE) { return; }
        fn focus(node: &mut gui::ViewNode, handle: u32) {
            node.focused = handle != 0 && node.handle == handle;
            for c in &mut node.children { focus(c, handle); }
        }
        self.focused_view = view.unwrap_or(0);
        self.keyboard_open = view.is_some();
        let handle = self.focused_view;
        if let Some(root) = self.content_view.as_mut() { focus(root, handle); }
        self.force_render = true;
    }
}
