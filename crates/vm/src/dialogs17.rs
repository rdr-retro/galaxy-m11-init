//! Diálogos con contenido propio (`Dialog.setContentView`) en apps modernas.
//!
//! La ventana del diálogo se cuelga del árbol de la actividad, encima de todo
//! y con lo de detrás oscurecido: así se mide, se dibuja y se toca como
//! cualquier otra vista, y se va y vuelve con su actividad.
use super::*;
use crate::gui::{ViewNode, MATCH_PARENT, WRAP_CONTENT};
use crate::profile::ApiProfile;

const DIALOG: &str = "Landroid/app/Dialog;";
const FRAME: &str = "Landroid/widget/FrameLayout;";
const VIEW: &str = "Landroid/view/View;";
const CENTER: i32 = 0x11;

#[derive(Debug, Clone)]
pub(crate) struct Window {
    pub dialog: u32,
    pub owner: u32,
    /// Capa que cubre la actividad y, dentro, el contenido.
    scrim: u32,
    view: u32,
    /// Marco nuevo que junta la actividad y el diálogo.
    frame: u32,
}

/// Temas del sistema que ocupan toda la pantalla (`android.R.style`): los
/// demás son de diálogo, que flota en el centro.
fn fills_screen(theme: u32) -> bool {
    matches!(theme, 0x0103_0005..=0x0103_000a | 0x0103_000d..=0x0103_0011)
}

impl Vm {
    pub(crate) fn dialog17_call(&mut self, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        if self.api_profile != ApiProfile::Android17 || recv == 0 { return None; }
        let void = || Some(Ok(Outcome::ReturnVoid));
        let open = self.windows.iter().any(|w| w.dialog == recv);
        match name {
            "<init>" if sig.starts_with("(Landroid/content/Context;I") => {
                self.set_obj_field(recv, DIALOG, "a2:theme", "I", args.get(2).copied().unwrap_or(0));
                None
            }
            "show" if sig == "()V" => {
                if open { return void(); }
                let class = self.object_class(recv)?.to_string();
                let view = self.obj_field(recv, &class, "dialog:contentView", VIEW);
                if view == 0 || !self.open_window(recv, view) { return None; }
                void()
            }
            "isShowing" if open => Some(Ok(Outcome::ReturnInt(1))),
            "cancel" | "dismiss" if open => Some(self.close_window(recv, name == "cancel").map(|_| Outcome::ReturnVoid)),
            _ => None,
        }
    }

    fn open_window(&mut self, dialog: u32, view: u32) -> bool {
        let Some(owner) = self.activity_stack.last().map(|r| r.handle) else { return false };
        if self.content_view.is_none() || self.ensure_view_node(view).is_none() { return false; }
        let (Ok(scrim), Ok(frame)) = (self.alloc_object(FRAME), self.alloc_object(FRAME)) else { return false };
        let Some(mut content) = self.take_detached_tree(view) else { return false };
        let full = fills_screen(self.obj_field(dialog, DIALOG, "a2:theme", "I"));
        content.layout_gravity = CENTER;
        content.layout_width = MATCH_PARENT;
        content.layout_height = if full { MATCH_PARENT } else { WRAP_CONTENT };
        if !full { content.margin = [gui::dp(24.0); 4]; }
        let cover = |handle, children| {
            let mut n = ViewNode::new(FRAME);
            (n.handle, n.children) = (handle, children);
            (n.layout_width, n.layout_height) = (MATCH_PARENT, MATCH_PARENT);
            n
        };
        let mut over = cover(scrim, vec![content]);
        // Se queda con los toques que el contenido no quiera.
        over.clickable = true;
        over.background = Some(if full { 0xff00_0000 } else { 0x9900_0000 });
        let Some(activity) = self.content_view.take() else { return false };
        self.content_view = Some(cover(frame, vec![activity, over]));
        self.windows.push(Window { dialog, owner, scrim, view, frame });
        self.window_changed();
        self.log_framework("Dialog.show: ventana con su propio contenido".into());
        true
    }

    /// Las vistas de la pantalla, para las pruebas.
    pub fn view_tree(&self) -> String {
        let mut out = String::new();
        if let Some(root) = &self.content_view { gui::tree_text(root, 0, &mut out); }
        out
    }

    fn window_changed(&mut self) {
        self.services.layout_requested = true;
        self.force_render = true;
    }

    /// El diálogo que está delante del todo, si la actividad visible tiene uno.
    fn front_window(&self) -> Option<&Window> {
        let top = self.activity_stack.last()?.handle;
        self.windows.iter().rev().find(|w| w.owner == top)
    }

    /// `cancel()` o `dismiss()`: quita la ventana y avisa a la app.
    fn close_window(&mut self, dialog: u32, cancelled: bool) -> Result<(), VmError> {
        let Some(i) = self.windows.iter().position(|w| w.dialog == dialog) else { return Ok(()) };
        let w = self.windows.remove(i);
        // El árbol puede ser el visible o el de una actividad de detrás.
        let trees = self.activity_stack.iter_mut().chain(&mut self.parked_tasks).map(|r| &mut r.content_view);
        for slot in std::iter::once(&mut self.content_view).chain(trees) {
            if let Some(content) = slot.as_mut().and_then(|root| unwrap(root, &w)) {
                self.detached_views.push(content);
                break;
            }
        }
        self.window_changed();
        let class = self.object_class(dialog).unwrap_or(DIALOG).to_string();
        for (kind, key, method) in [("cancel", "dialog:cancel_listener", "onCancel"), ("dismiss", "dialog:dismiss_listener", "onDismiss")] {
            if kind == "cancel" && !cancelled { continue; }
            let interface = format!("Landroid/content/DialogInterface$On{};", if kind == "cancel" { "CancelListener" } else { "DismissListener" });
            let l = self.obj_field(dialog, &class, key, &interface);
            if l != 0 { self.call_instance(l, method, "(Landroid/content/DialogInterface;)V", &[l, dialog])?; }
            self.eclair_dialog_message(dialog, kind);
        }
        Ok(())
    }

    /// Atrás: el diálogo se cancela, si se deja.
    pub(crate) fn window_back(&mut self) -> Option<Result<String, VmError>> {
        let dialog = self.front_window()?.dialog;
        let class = self.object_class(dialog).unwrap_or(DIALOG).to_string();
        if self.obj_field(dialog, &class, "dialog:cancelable", "I") == 2 { return Some(Ok("atrás: el diálogo no se puede cerrar".into())); }
        Some(self.close_window(dialog, true).map(|_| "atrás: diálogo cerrado".into()))
    }

    /// Toque fuera del contenido. `None`: dentro, sigue su camino normal.
    pub(crate) fn window_click(&mut self, x: i32, y: i32) -> Option<Result<String, VmError>> {
        let (dialog, view) = self.front_window().map(|w| (w.dialog, w.view))?;
        let b = self.find_view_node_mut(view)?.bounds;
        if x >= b.0 && y >= b.1 && x < b.0 + b.2 && y < b.1 + b.3 { return None; }
        let class = self.object_class(dialog).unwrap_or(DIALOG).to_string();
        if self.obj_field(dialog, &class, "dialog:cancelable", "I") == 2 { return Some(Ok("diálogo modal: clic fuera ignorado".into())); }
        Some(self.close_window(dialog, true).map(|_| "diálogo cancelado (fuera)".into()))
    }

    /// Las ventanas de actividades que ya no existen se van con ellas.
    pub(crate) fn sync_windows(&mut self) {
        if self.windows.is_empty() { return; }
        let alive: Vec<u32> = self.activity_stack.iter().chain(&self.parked_tasks).map(|r| r.handle).collect();
        self.windows.retain(|w| alive.contains(&w.owner));
        // La actividad ha cambiado su contenido con el diálogo abierto: vuelve encima.
        let Some(w) = self.front_window().cloned() else { return };
        if self.content_view.as_ref().is_some_and(|r| r.find_by_handle_ref(w.scrim).is_none()) {
            self.windows.retain(|o| o.dialog != w.dialog);
            self.open_window(w.dialog, w.view);
        }
    }
}

/// Deja el árbol como estaba y devuelve el contenido del diálogo.
fn unwrap(root: &mut ViewNode, w: &Window) -> Option<ViewNode> {
    if root.handle == w.frame && root.children.len() == 2 {
        let content = root.children.pop()?.children.pop();
        *root = root.children.pop()?;
        return content;
    }
    root.children.iter_mut().find_map(|c| unwrap(c, w))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(handle: u32, children: Vec<ViewNode>) -> ViewNode {
        let mut n = ViewNode::new(FRAME);
        (n.handle, n.children) = (handle, children);
        n
    }

    #[test]
    fn al_cerrar_vuelve_el_arbol_de_la_actividad() {
        let w = Window { dialog: 9, owner: 1, scrim: 3, view: 4, frame: 2 };
        // Con otro diálogo abierto encima.
        let below = node(2, vec![node(10, vec![node(11, vec![])]), node(3, vec![node(4, vec![])])]);
        let mut root = node(20, vec![below, node(21, vec![node(22, vec![])])]);
        assert_eq!(unwrap(&mut root, &w).map(|n| n.handle), Some(4));
        assert_eq!(root.children.iter().map(|n| n.handle).collect::<Vec<_>>(), [10, 21]);
        assert_eq!(root.children[0].children[0].handle, 11);
        assert!(unwrap(&mut root, &w).is_none());
    }

    #[test]
    fn temas_a_pantalla_completa() {
        assert!(fills_screen(0x0103_000a) && fills_screen(0x0103_0010));
        assert!(!fills_screen(0) && !fills_screen(0x0103_000b) && !fills_screen(0x7f10_0001));
    }
}
