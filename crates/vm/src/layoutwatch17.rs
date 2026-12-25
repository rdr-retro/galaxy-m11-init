//! `View.addOnLayoutChangeListener`: la vista avisa cuando se coloca en otro
//! sitio o con otro tamaño. Los oyentes viven en la propia vista.
use super::*;
use crate::gui::ViewNode;

const VIEW: &str = "Landroid/view/View;";
const LISTENER: &str = "Landroid/view/View$OnLayoutChangeListener;";
const SIG: &str = "(Landroid/view/View;IIIIIIII)V";
const FRAME: [&str; 4] = ["a2:lcL", "a2:lcT", "a2:lcR", "a2:lcB"];

impl Vm {
    fn layout_listeners(&self, view: u32) -> Vec<u32> {
        let n = self.obj_field(view, VIEW, "a2:lcCount", "I");
        (0..n).map(|i| self.obj_field(view, VIEW, &format!("a2:lc{i}"), LISTENER)).collect()
    }

    pub(crate) fn watch_layout(&mut self, view: u32, listener: u32, add: bool) {
        if view == 0 || listener == 0 { return; }
        let mut list = self.layout_listeners(view);
        let before = list.len();
        if !add { list.retain(|l| *l != listener); } else if !list.contains(&listener) { list.push(listener); }
        if list.len() == before { return; }
        for i in 0..before.max(list.len()) {
            self.set_obj_field(view, VIEW, &format!("a2:lc{i}"), LISTENER, list.get(i).copied().unwrap_or(0));
        }
        self.set_obj_field(view, VIEW, "a2:lcCount", "I", list.len() as u32);
        self.layout_watch.retain(|v| *v != view);
        if !list.is_empty() { self.layout_watch.push(view); }
    }

    /// Avisa a quien toque tras colocar el árbol. `true` si se ha avisado a alguien.
    pub(crate) fn dispatch_layout_changes(&mut self) -> bool {
        if self.layout_watch.is_empty() { return false; }
        let mut placed = Vec::new();
        if let Some(root) = &self.content_view { frames(root, (0, 0), &self.layout_watch, &mut placed); }
        let mut told = false;
        for (view, now) in placed {
            let old = FRAME.map(|f| self.obj_field(view, VIEW, f, "I") as i32);
            if old == now { continue; }
            for (f, v) in FRAME.iter().zip(now) { self.set_obj_field(view, VIEW, f, "I", v as u32); }
            let mut args = [0u32; 10];
            args[1] = view;
            for (a, v) in args[2..].iter_mut().zip(now.into_iter().chain(old)) { *a = v as u32; }
            for l in self.layout_listeners(view) {
                args[0] = l;
                told = true;
                if let Err(e) = self.call_instance(l, "onLayoutChange", SIG, &args) {
                    let detail = self.describe_error(&e);
                    self.log_framework(format!("onLayoutChange bloqueado: {detail}"));
                }
            }
        }
        // Las vistas que ya no existen no se vigilan.
        let mut watch = std::mem::take(&mut self.layout_watch);
        watch.retain(|v| self.object(*v).is_some() && self.obj_field(*v, VIEW, "a2:lcCount", "I") > 0);
        self.layout_watch = watch;
        told
    }
}

/// Izquierda, arriba, derecha y abajo de las vistas vigiladas, respecto a su padre.
fn frames(n: &ViewNode, parent: (i32, i32), watch: &[u32], out: &mut Vec<(u32, [i32; 4])>) {
    // GONE no se coloca; INVISIBLE sí.
    if n.visibility == 8 { return; }
    let (x, y, w, h) = n.bounds;
    if watch.contains(&n.handle) {
        let (l, t) = (x - parent.0, y - parent.1);
        out.push((n.handle, [l, t, l + w, t + h]));
    }
    for c in &n.children { frames(c, (x, y), watch, out); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marcos_respecto_al_padre_y_sin_las_que_no_estan() {
        let node = |handle, bounds, visibility, children| {
            let mut n = ViewNode::new("Landroid/widget/FrameLayout;");
            (n.handle, n.bounds, n.visibility, n.children) = (handle, bounds, visibility, children);
            n
        };
        let root = node(1, (0, 56, 720, 1408), 0, vec![
            node(2, (10, 66, 100, 50), 4, vec![node(3, (20, 70, 5, 5), 0, vec![])]),
            node(4, (0, 0, 9, 9), 8, vec![node(5, (0, 0, 9, 9), 0, vec![])]),
        ]);
        let mut out = Vec::new();
        frames(&root, (0, 0), &[1, 2, 3, 5], &mut out);
        assert_eq!(out, [(1, [0, 56, 720, 1464]), (2, [10, 10, 110, 60]), (3, [10, 4, 15, 9])]);
    }
}
