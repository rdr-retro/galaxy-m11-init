//! Lo que piden las aplicaciones de sistema de Android 17 (Ajustes, Reloj,
//! Contactos, Teléfono...) y las demás apps apenas usan. Solo perfil 17.
use crate::object::Outcome;
use crate::{Vm, VmError};

type Reply = Option<Result<Outcome, VmError>>;
const STR: &str = "Ljava/lang/String;";
const OBJ: &str = "Ljava/lang/Object;";
const CHANNEL: &str = "Landroid/app/NotificationChannel;";
const GROUP: &str = "Landroid/app/NotificationChannelGroup;";

fn obj(h: u32) -> Reply { Some(Ok(Outcome::ReturnObject(h))) }
fn void() -> Reply { Some(Ok(Outcome::ReturnVoid)) }

const MAP: &str = "Ljava/util/Map;";
const HASH_MAP: &str = "Ljava/util/HashMap;";
const HASH_SET: &str = "Ljava/util/HashSet;";
const ARRAY_MAP: &str = "Landroid/util/ArrayMap;";
const ARRAY_SET: &str = "Landroid/util/ArraySet;";

const ENTRIES: [&str; 2] = ["Ljava/util/AbstractMap$SimpleEntry;", "Ljava/util/AbstractMap$SimpleImmutableEntry;"];
const POPUP: &str = "Landroid/widget/PopupWindow;";
const LAYERS: &str = "Landroid/graphics/drawable/LayerDrawable;";
const DRAWABLES: &str = "[Landroid/graphics/drawable/Drawable;";
const RIPPLE: &str = "Landroid/graphics/drawable/RippleDrawable;";
const LOADER: &str = "Landroid/content/Loader;";
const ASYNC_LOADER: &str = "Landroid/content/AsyncTaskLoader;";
const CURSOR_LOADER: &str = "Landroid/content/CursorLoader;";
const LOADER_MANAGER: &str = "Landroid/app/LoaderManager;";
/// Tarea que ejecuta la carga de un Loader desde la cola de mensajes.
const LOADER_TASK: &str = "Lasteroid/LoaderTask;";
/// Propiedades de CursorLoader, en el orden de su constructor.
const CURSOR_PROPS: [(&str, &str); 5] = [("Uri", "Landroid/net/Uri;"), ("Projection", "[Ljava/lang/String;"),
    ("Selection", STR), ("SelectionArgs", "[Ljava/lang/String;"), ("SortOrder", STR)];

impl Vm {
    /// LayerDrawable de un `<layer-list>`, con sus capas e identificadores.
    pub(crate) fn make_layer_drawable(&mut self, ripple: bool, layers: Vec<(u32, [f32; 4], crate::gui::GuiImage)>) -> Result<u32, VmError> {
        let h = self.alloc_object(if ripple { RIPPLE } else { LAYERS })?;
        let saved = self.extra_gc_roots.len();
        self.extra_gc_roots.push(h);
        let arr = self.alloc_array(DRAWABLES, layers.len())?;
        self.set_obj_field(h, LAYERS, "a2:layers", DRAWABLES, arr);
        for (k, (id, insets, image)) in layers.into_iter().enumerate() {
            let d = self.layer_child(image)?;
            self.array_set(arr, k as i32, d as u64, 0)?;
            if ripple && k == 0 { self.set_obj_field(h, RIPPLE, "a2:content", "Landroid/graphics/drawable/Drawable;", d); }
            self.set_obj_field(h, LAYERS, &format!("a2:layerid{k}"), "I", id);
            for (e, v) in insets.iter().enumerate() {
                self.set_obj_field(h, LAYERS, &format!("a2:inset{k}_{e}"), "I", v.round() as i32 as u32);
            }
        }
        self.extra_gc_roots.truncate(saved);
        Ok(h)
    }

    fn layer_call(&mut self, recv: u32, args: &[u32], name: &str) -> Reply {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let arr = self.obj_field(recv, LAYERS, "a2:layers", DRAWABLES);
        let count = self.array_len(arr).unwrap_or(0) as u32;
        let slot = |vm: &Self, id: u32| (0..count).find(|k| id != 0 && vm.obj_field(recv, LAYERS, &format!("a2:layerid{k}"), "I") == id);
        Some(Ok(match name {
            "setId" => { self.set_obj_field(recv, LAYERS, &format!("a2:layerid{}", a(1)), "I", a(2)); Outcome::ReturnVoid }
            "getId" => Outcome::ReturnInt(self.obj_field(recv, LAYERS, &format!("a2:layerid{}", a(1)), "I") as i32),
            "findIndexByLayerId" => Outcome::ReturnInt(slot(self, a(1)).map_or(-1, |k| k as i32)),
            "findDrawableByLayerId" => Outcome::ReturnObject(slot(self, a(1)).map_or(0, |k| self.array_get_at(arr, k as _).unwrap_or(0) as u32)),
            "setDrawableByLayerId" | "setDrawable" => {
                let k = if name == "setDrawable" { Some(a(1)).filter(|k| *k < count) } else { slot(self, a(1)) };
                if let Some(k) = k { if let Err(e) = self.array_set(arr, k as i32, a(2) as u64, 0) { return Some(Err(e)); } }
                self.force_render = true;
                if name == "setDrawable" { Outcome::ReturnVoid } else { Outcome::ReturnInt(i32::from(k.is_some())) }
            }
            _ => return None,
        }))
    }

    /// AbstractMap.SimpleEntry y SimpleImmutableEntry.
    fn entry_call(&mut self, recv: u32, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let get = |vm: &Self, f: &str| vm.obj_field(recv, ENTRIES[0], f, OBJ);
        Ok(Some(match name {
            "<init>" => {
                let mut kv = [a(1), a(2)];
                if sig == "(Ljava/util/Map$Entry;)V" {
                    for (slot, m) in kv.iter_mut().zip(["getKey", "getValue"]) {
                        if let Outcome::ReturnObject(h) = self.call_instance(a(1), m, "()Ljava/lang/Object;", &[a(1)])? { *slot = h; }
                    }
                }
                self.set_obj_field(recv, ENTRIES[0], "key", OBJ, kv[0]);
                self.set_obj_field(recv, ENTRIES[0], "value", OBJ, kv[1]);
                Outcome::ReturnVoid
            }
            "getKey" => Outcome::ReturnObject(get(self, "key")),
            "getValue" => Outcome::ReturnObject(get(self, "value")),
            "setValue" => {
                if self.object_class(recv) == Some(ENTRIES[1]) {
                    return Err(VmError::Throw("Ljava/lang/UnsupportedOperationException;".into(), String::new()));
                }
                let old = get(self, "value");
                self.set_obj_field(recv, ENTRIES[0], "value", OBJ, a(1));
                Outcome::ReturnObject(old)
            }
            "hashCode" => {
                let mut out = 0;
                for h in [get(self, "key"), get(self, "value")] {
                    if h != 0 { if let Outcome::ReturnInt(v) = self.call_instance(h, "hashCode", "()I", &[h])? { out ^= v; } }
                }
                Outcome::ReturnInt(out)
            }
            "equals" => {
                let o = a(1);
                if o == 0 || !self.object_class(o).map(str::to_string).is_some_and(|c| self.find_method_declaring(&c, "getKey", "()Ljava/lang/Object;").is_some()) {
                    return Ok(Some(Outcome::ReturnInt(0)));
                }
                for (m, mine) in [("getKey", get(self, "key")), ("getValue", get(self, "value"))] {
                    let Outcome::ReturnObject(other) = self.call_instance(o, m, "()Ljava/lang/Object;", &[o])? else { return Ok(Some(Outcome::ReturnInt(0))) };
                    let same = mine == other || (mine != 0 && matches!(self.call_instance(mine, "equals", "(Ljava/lang/Object;)Z", &[mine, other])?, Outcome::ReturnInt(v) if v != 0));
                    if !same { return Ok(Some(Outcome::ReturnInt(0))); }
                }
                Outcome::ReturnInt(1)
            }
            _ => return Ok(None),
        }))
    }

    fn loader_manager_call(&mut self, recv: u32, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let key = format!("a2:loader{}", a(1));
        let old = self.obj_field(recv, LOADER_MANAGER, &key, LOADER);
        const CB: &str = "Landroid/app/LoaderManager$LoaderCallbacks;";
        Ok(Some(match name {
            "getLoader" => Outcome::ReturnObject(old),
            "destroyLoader" => {
                if old != 0 {
                    self.set_obj_field(recv, LOADER_MANAGER, &key, LOADER, 0);
                    let cb = self.obj_field(old, LOADER, "a2:cb", CB);
                    if self.obj_field(old, LOADER, "a2:loaded", "Z") != 0 && cb != 0 {
                        self.call_instance(cb, "onLoaderReset", "(Landroid/content/Loader;)V", &[cb, old])?;
                    }
                    self.call_instance(old, "reset", "()V", &[old])?;
                }
                Outcome::ReturnVoid
            }
            "initLoader" if old != 0 => {
                self.set_obj_field(old, LOADER, "a2:cb", CB, a(3));
                if self.obj_field(old, LOADER, "a2:loaded", "Z") != 0 {
                    let data = self.obj_field(old, LOADER, "a2:data", OBJ);
                    self.call_instance(a(3), "onLoadFinished", "(Landroid/content/Loader;Ljava/lang/Object;)V", &[a(3), old, data])?;
                }
                Outcome::ReturnObject(old)
            }
            "initLoader" | "restartLoader" => {
                if old != 0 {
                    self.set_obj_field(old, LOADER, "a2:cb", CB, 0);
                    self.call_instance(old, "reset", "()V", &[old])?;
                }
                let made = self.call_instance(a(3), "onCreateLoader", "(ILandroid/os/Bundle;)Landroid/content/Loader;", &[a(3), a(1), a(2)])?;
                let Outcome::ReturnObject(l) = made else { return Ok(Some(Outcome::ReturnObject(0))) };
                self.set_obj_field(recv, LOADER_MANAGER, &key, LOADER, l);
                if l != 0 {
                    self.set_obj_field(l, LOADER, "a2:id", "I", a(1));
                    self.set_obj_field(l, LOADER, "a2:cb", CB, a(3));
                    self.call_instance(l, "startLoading", "()V", &[l])?;
                }
                Outcome::ReturnObject(l)
            }
            _ => return Ok(None),
        }))
    }

    fn loader_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let flag = |vm: &Self, f: &str| Outcome::ReturnInt(vm.obj_field(recv, LOADER, f, "Z") as i32);
        const LISTENER: &str = "Landroid/content/Loader$OnLoadCompleteListener;";
        if declaring == CURSOR_LOADER {
            if name == "<init>" {
                for (i, (prop, ty)) in CURSOR_PROPS.iter().enumerate() {
                    self.set_obj_field(recv, CURSOR_LOADER, prop, ty, a(2 + i));
                }
            } else if let Some((prop, ty)) = name.get(3..).and_then(|p| CURSOR_PROPS.iter().find(|(n, _)| *n == p)) {
                if name.starts_with("get") { return Ok(Some(Outcome::ReturnObject(self.obj_field(recv, CURSOR_LOADER, prop, ty)))); }
                self.set_obj_field(recv, CURSOR_LOADER, prop, ty, a(1));
                return Ok(Some(Outcome::ReturnVoid));
            }
        }
        Ok(Some(match name {
            "<init>" => { self.set_obj_field(recv, LOADER, "a2:ctx", "Landroid/content/Context;", a(1)); Outcome::ReturnVoid }
            "getContext" => Outcome::ReturnObject(self.obj_field(recv, LOADER, "a2:ctx", "Landroid/content/Context;")),
            "getId" => Outcome::ReturnInt(self.obj_field(recv, LOADER, "a2:id", "I") as i32),
            "isStarted" => flag(self, "a2:started"),
            "isReset" => Outcome::ReturnInt(i32::from(self.obj_field(recv, LOADER, "a2:active", "Z") == 0)),
            "isAbandoned" | "cancelLoad" | "isLoadInBackgroundCanceled" => Outcome::ReturnInt(0),
            "takeContentChanged" => { let r = flag(self, "a2:changed"); self.set_obj_field(recv, LOADER, "a2:changed", "Z", 0); r }
            "startLoading" => {
                for f in ["a2:started", "a2:active"] { self.set_obj_field(recv, LOADER, f, "Z", 1); }
                self.call_instance(recv, "onStartLoading", "()V", &[recv])?
            }
            "stopLoading" => { self.set_obj_field(recv, LOADER, "a2:started", "Z", 0); self.call_instance(recv, "onStopLoading", "()V", &[recv])? }
            "reset" => {
                self.call_instance(recv, "onReset", "()V", &[recv])?;
                for f in ["a2:started", "a2:active", "a2:loaded"] { self.set_obj_field(recv, LOADER, f, "Z", 0); }
                self.set_obj_field(recv, LOADER, "a2:data", OBJ, 0);
                Outcome::ReturnVoid
            }
            "forceLoad" => self.call_instance(recv, "onForceLoad", "()V", &[recv])?,
            "onContentChanged" => {
                if self.obj_field(recv, LOADER, "a2:started", "Z") != 0 { self.call_instance(recv, "forceLoad", "()V", &[recv])? }
                else { self.set_obj_field(recv, LOADER, "a2:changed", "Z", 1); Outcome::ReturnVoid }
            }
            "onStartLoading" if declaring == CURSOR_LOADER => {
                let data = self.obj_field(recv, LOADER, "a2:data", OBJ);
                if data != 0 { self.call_instance(recv, "deliverResult", "(Ljava/lang/Object;)V", &[recv, data])? }
                else { self.call_instance(recv, "forceLoad", "()V", &[recv])? }
            }
            "onForceLoad" if declaring != LOADER => {
                let task = self.alloc_object(LOADER_TASK)?;
                self.set_obj_field(task, LOADER_TASK, "loader", LOADER, recv);
                self.post_message((std::time::Instant::now(), 0, 0, task));
                Outcome::ReturnVoid
            }
            "onLoadInBackground" => self.call_instance(recv, "loadInBackground", "()Ljava/lang/Object;", &[recv])?,
            "loadInBackground" if declaring == CURSOR_LOADER => {
                let ctx = self.obj_field(recv, LOADER, "a2:ctx", "Landroid/content/Context;");
                let Outcome::ReturnObject(cr) = self.call_instance(ctx, "getContentResolver", "()Landroid/content/ContentResolver;", &[ctx])? else { return Ok(Some(Outcome::ReturnObject(0))) };
                let mut q = vec![cr];
                q.extend(CURSOR_PROPS.iter().map(|(p, t)| self.obj_field(recv, CURSOR_LOADER, p, t)));
                self.call_instance(cr, "query", "(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;", &q)?
            }
            "deliverResult" => {
                self.set_obj_field(recv, LOADER, "a2:data", OBJ, a(1));
                self.set_obj_field(recv, LOADER, "a2:loaded", "Z", 1);
                let cb = self.obj_field(recv, LOADER, "a2:cb", "Landroid/app/LoaderManager$LoaderCallbacks;");
                if cb != 0 { self.call_instance(cb, "onLoadFinished", "(Landroid/content/Loader;Ljava/lang/Object;)V", &[cb, recv, a(1)])?; }
                let l = self.obj_field(recv, LOADER, "a2:listener", LISTENER);
                if l != 0 { self.call_instance(l, "onLoadComplete", "(Landroid/content/Loader;Ljava/lang/Object;)V", &[l, recv, a(1)])?; }
                self.force_render = true;
                Outcome::ReturnVoid
            }
            "registerListener" => { self.set_obj_field(recv, LOADER, "a2:listener", LISTENER, a(2)); Outcome::ReturnVoid }
            "unregisterListener" => { self.set_obj_field(recv, LOADER, "a2:listener", LISTENER, 0); Outcome::ReturnVoid }
            _ if sig.ends_with(")V") => Outcome::ReturnVoid,
            _ => return Ok(None),
        }))
    }

    /// Carga y entrega, salvo que se haya reiniciado entretanto.
    fn run_loader(&mut self, task: u32) -> Result<Outcome, VmError> {
        let l = self.obj_field(task, LOADER_TASK, "loader", LOADER);
        if self.obj_field(l, LOADER, "a2:active", "Z") == 0 { return Ok(Outcome::ReturnVoid); }
        let data = match self.call_instance(l, "onLoadInBackground", "()Ljava/lang/Object;", &[l])? { Outcome::ReturnObject(h) => h, _ => 0 };
        self.call_instance(l, "deliverResult", "(Ljava/lang/Object;)V", &[l, data])
    }

    pub(crate) fn register_sysapps(&mut self) {
        let declare = |list: &[(&str, &str)]| list.iter().map(|(n, s)| crate::android::nm(n, s)).collect::<Vec<_>>();
        let base = [("<init>", "(Landroid/content/Context;)V"), ("startLoading", "()V"), ("stopLoading", "()V"), ("reset", "()V"), ("abandon", "()V"),
            ("isStarted", "()Z"), ("isReset", "()Z"), ("isAbandoned", "()Z"), ("forceLoad", "()V"), ("cancelLoad", "()Z"), ("onStartLoading", "()V"),
            ("onStopLoading", "()V"), ("onReset", "()V"), ("onAbandon", "()V"), ("onForceLoad", "()V"), ("onContentChanged", "()V"), ("takeContentChanged", "()Z"),
            ("commitContentChanged", "()V"), ("rollbackContentChanged", "()V"), ("deliverResult", "(Ljava/lang/Object;)V"), ("deliverCancellation", "()V"),
            ("getContext", "()Landroid/content/Context;"), ("getId", "()I"),
            ("registerListener", "(ILandroid/content/Loader$OnLoadCompleteListener;)V"), ("unregisterListener", "(Landroid/content/Loader$OnLoadCompleteListener;)V")];
        let mut cursor: Vec<(String, String)> = vec![("<init>".into(), "(Landroid/content/Context;)V".into()),
            ("<init>".into(), format!("(Landroid/content/Context;{})V", CURSOR_PROPS.map(|p| p.1).concat())),
            ("onStartLoading".into(), "()V".into()), ("loadInBackground".into(), "()Landroid/database/Cursor;".into()), ("loadInBackground".into(), "()Ljava/lang/Object;".into())];
        for (p, t) in CURSOR_PROPS { cursor.push((format!("get{p}"), format!("(){t}"))); cursor.push((format!("set{p}"), format!("({t})V"))); }
        let cursor: Vec<(&str, &str)> = cursor.iter().map(|(n, s)| (n.as_str(), s.as_str())).collect();
        for (desc, sup, list) in [(LOADER, OBJ, &base[..]),
            (ASYNC_LOADER, LOADER, &[("<init>", "(Landroid/content/Context;)V"), ("onForceLoad", "()V"), ("onLoadInBackground", "()Ljava/lang/Object;"),
                ("loadInBackground", "()Ljava/lang/Object;"), ("onCanceled", "(Ljava/lang/Object;)V"), ("setUpdateThrottle", "(J)V"),
                ("cancelLoadInBackground", "()V"), ("isLoadInBackgroundCanceled", "()Z")][..]),
            (CURSOR_LOADER, ASYNC_LOADER, &cursor[..]), (LOADER_TASK, OBJ, &[("run", "()V")][..])] {
            self.classes.insert(desc.into(), crate::android::cls(desc, Some(sup), vec![], declare(list)));
        }
        for desc in ENTRIES {
            let info = crate::android::cls(desc, Some(OBJ), vec![], declare(&[("<init>", "(Ljava/lang/Object;Ljava/lang/Object;)V"), ("<init>", "(Ljava/util/Map$Entry;)V"),
                ("getKey", "()Ljava/lang/Object;"), ("getValue", "()Ljava/lang/Object;"), ("setValue", "(Ljava/lang/Object;)Ljava/lang/Object;"),
                ("hashCode", "()I"), ("equals", "(Ljava/lang/Object;)Z")]));
            self.dex_interfaces.insert(desc.into(), vec!["Ljava/util/Map$Entry;".into()]);
            self.classes.insert(desc.into(), info);
        }
        if let Some(info) = self.classes.get_mut(LAYERS) {
            for (n, s) in [("setId", "(II)V"), ("getId", "(I)I"), ("findIndexByLayerId", "(I)I"), ("setDrawable", "(ILandroid/graphics/drawable/Drawable;)V")] {
                if !info.methods.iter().any(|m| m.name == n && m.signature == s) { info.methods.push(crate::android::nm(n, s)); }
            }
        }
        // ArrayMap y ArraySet: los mapas de Java con acceso por posición.
        for (desc, base, methods) in [
            (ARRAY_MAP, HASH_MAP, vec![("<init>", "()V"), ("<init>", "(I)V"), ("<init>", "(Landroid/util/ArrayMap;)V"),
                ("keyAt", "(I)Ljava/lang/Object;"), ("valueAt", "(I)Ljava/lang/Object;"), ("removeAt", "(I)Ljava/lang/Object;"),
                ("indexOfKey", "(Ljava/lang/Object;)I"), ("indexOfValue", "(Ljava/lang/Object;)I"),
                ("setValueAt", "(ILjava/lang/Object;)Ljava/lang/Object;"), ("ensureCapacity", "(I)V"),
                ("putAll", "(Landroid/util/ArrayMap;)V")]),
            (ARRAY_SET, HASH_SET, vec![("<init>", "()V"), ("<init>", "(I)V"), ("<init>", "(Landroid/util/ArraySet;)V"),
                ("<init>", "(Ljava/util/Collection;)V"), ("<init>", "([Ljava/lang/Object;)V"),
                ("valueAt", "(I)Ljava/lang/Object;"), ("removeAt", "(I)Ljava/lang/Object;"),
                ("indexOf", "(Ljava/lang/Object;)I"), ("ensureCapacity", "(I)V"), ("addAll", "(Landroid/util/ArraySet;)V")]),
        ] {
            let methods = methods.into_iter().map(|(n, s)| crate::android::nm(n, s)).collect();
            self.classes.insert(desc.into(), crate::android::cls(desc, Some(base), vec![], methods));
        }
        for c in [CHANNEL, GROUP] {
            self.classes.entry(c.into()).or_insert_with(|| crate::android::cls(c, Some("Ljava/lang/Object;"), vec![], vec![]));
        }
        self.classes.entry("Landroid/widget/Space;".into()).or_insert_with(|| crate::android::cls("Landroid/widget/Space;", Some("Landroid/view/View;"), vec![], vec![]));
        // La piden también los recursos (<ripple>), no solo el código.
        self.classes.entry(RIPPLE.into()).or_insert_with(|| crate::android::cls(RIPPLE, Some(LAYERS), vec![],
            [("<init>", "(Landroid/content/res/ColorStateList;Landroid/graphics/drawable/Drawable;Landroid/graphics/drawable/Drawable;)V"),
             ("setColor", "(Landroid/content/res/ColorStateList;)V"), ("setRadius", "(I)V"), ("getRadius", "()I")]
                .into_iter().map(|(n, s)| crate::android::nm(n, s)).collect()));
        for desc in ["Landroid/provider/MediaStore$MediaColumns;", "Landroid/provider/BaseColumns;"] {
            self.classes.entry(desc.into()).or_insert_with(|| crate::android::cls(desc, Some(OBJ), vec![], vec![]));
        }
    }

    /// Método de `class` aunque la del objeto lo redefina.
    fn call_declared(&mut self, class: &str, name: &str, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let Some((decl, m)) = self.find_method_declaring(class, name, sig) else {
            return Err(VmError::NoSuchMethod(format!("{class}->{name}{sig}")));
        };
        self.exec_method(&decl, &m, sig, args, 0)
    }

    fn array_map_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let map = declaring == ARRAY_MAP;
        let base = if map { HASH_MAP } else { HASH_SET };
        if name == "<init>" {
            self.call_declared(base, "<init>", "()V", &[recv])?;
            if sig == "()V" || sig == "(I)V" || a(1) == 0 { return Ok(Some(Outcome::ReturnVoid)); }
            if map {
                self.call_declared(base, "putAll", "(Ljava/util/Map;)V", &[recv, a(1)])?;
            } else {
                let items = if sig.starts_with("([") {
                    (0..self.array_len(a(1)).unwrap_or(0)).map(|i| self.array_get_at(a(1), i).unwrap_or(0) as u32).collect()
                } else { self.iterable_elements(a(1))? };
                for h in items { self.call_instance(recv, "add", "(Ljava/lang/Object;)Z", &[recv, h])?; }
            }
            return Ok(Some(Outcome::ReturnVoid));
        }
        let keys = |vm: &mut Self| -> Result<Vec<u32>, VmError> {
            let set = if !map { recv } else {
                match vm.call_instance(recv, "keySet", "()Ljava/util/Set;", &[recv])? { Outcome::ReturnObject(h) => h, _ => 0 }
            };
            vm.iterable_elements(set)
        };
        let nth = |vm: &mut Self| -> Result<u32, VmError> {
            keys(vm)?.get(a(1) as usize).copied().ok_or_else(|| VmError::IndexOutOfBounds(format!("{}", a(1) as i32)))
        };
        let get = |vm: &mut Self, k: u32| vm.call_instance(recv, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[recv, k]);
        Ok(Some(match name {
            "ensureCapacity" => Outcome::ReturnVoid,
            "putAll" => { self.call_declared(base, "putAll", "(Ljava/util/Map;)V", &[recv, a(1)])?; Outcome::ReturnVoid }
            "addAll" => {
                for h in self.iterable_elements(a(1))? { self.call_instance(recv, "add", "(Ljava/lang/Object;)Z", &[recv, h])?; }
                Outcome::ReturnVoid
            }
            "keyAt" => Outcome::ReturnObject(nth(self)?),
            "valueAt" if !map => Outcome::ReturnObject(nth(self)?),
            "valueAt" => { let k = nth(self)?; get(self, k)? }
            "removeAt" if map => { let k = nth(self)?; self.call_instance(recv, "remove", "(Ljava/lang/Object;)Ljava/lang/Object;", &[recv, k])? }
            "removeAt" => { let k = nth(self)?; self.call_instance(recv, "remove", "(Ljava/lang/Object;)Z", &[recv, k])?; Outcome::ReturnObject(k) }
            "setValueAt" => { let k = nth(self)?; self.call_instance(recv, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[recv, k, a(2)])? }
            "indexOfKey" | "indexOf" | "indexOfValue" => {
                let mut found = -1;
                for (i, k) in keys(self)?.into_iter().enumerate() {
                    let item = if name == "indexOfValue" { match get(self, k)? { Outcome::ReturnObject(v) => v, _ => 0 } } else { k };
                    let same = item == a(1) || (item != 0 && matches!(
                        self.call_instance(item, "equals", "(Ljava/lang/Object;)Z", &[item, a(1)])?, Outcome::ReturnInt(v) if v != 0));
                    if same { found = i as i32; break; }
                }
                Outcome::ReturnInt(found)
            }
            _ => return Ok(None),
        }))
    }

    /// Map.of, Map.ofEntries, Map.copyOf y Map.entry.
    fn map_factory(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        const PUT: &str = "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;";
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let pairs: Vec<(u32, u32)> = match name {
            "of" => args.chunks_exact(2).map(|p| (p[0], p[1])).collect(),
            "copyOf" => {
                let m = self.alloc_object(HASH_MAP)?;
                self.call_instance(m, "<init>", "(Ljava/util/Map;)V", &[m, a(0)])?;
                return Ok(Some(Outcome::ReturnObject(m)));
            }
            "entry" => {
                const E: &str = "Ljava/util/AbstractMap$SimpleImmutableEntry;";
                let e = self.alloc_object(E)?;
                self.call_instance(e, "<init>", "(Ljava/lang/Object;Ljava/lang/Object;)V", &[e, a(0), a(1)])?;
                return Ok(Some(Outcome::ReturnObject(e)));
            }
            "ofEntries" if sig.starts_with("([") => {
                let mut out = Vec::new();
                for i in 0..self.array_len(a(0)).unwrap_or(0) {
                    let e = self.array_get_at(a(0), i).unwrap_or(0) as u32;
                    let mut part = |m: &str| Ok::<u32, VmError>(match self.call_instance(e, m, "()Ljava/lang/Object;", &[e])? { Outcome::ReturnObject(h) => h, _ => 0 });
                    out.push((part("getKey")?, part("getValue")?));
                }
                out
            }
            _ => return Ok(None),
        };
        let m = self.alloc_object(HASH_MAP)?;
        self.call_instance(m, "<init>", "()V", &[m])?;
        for (k, v) in pairs { self.call_instance(m, "put", PUT, &[m, k, v])?; }
        Ok(Some(Outcome::ReturnObject(m)))
    }

    /// ViewSwitcher.setFactory: las dos vistas que se alternan.
    fn view_switcher_factory(&mut self, recv: u32, factory: u32) -> Result<Outcome, VmError> {
        for _ in 0..if factory != 0 { 2 } else { 0 } {
            if let Outcome::ReturnObject(v) = self.call_instance(factory, "makeView", "()Landroid/view/View;", &[factory])? {
                if v != 0 { self.call_instance(recv, "addView", "(Landroid/view/View;)V", &[recv, v])?; }
            }
        }
        Ok(Outcome::ReturnVoid)
    }

    fn empty_array(&mut self, class: &str) -> Reply {
        Some(self.alloc_array(class, 0).map(Outcome::ReturnObject))
    }

    pub(crate) fn new_list(&mut self, items: &[u32]) -> Result<u32, VmError> {
        const L: &str = "Ljava/util/ArrayList;";
        let list = self.alloc_object(L)?;
        self.call_instance(list, "<init>", "()V", &[list])?;
        for &h in items {
            self.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, h])?;
        }
        Ok(list)
    }

    /// Lo que java.util.AbstractMap hace por un mapa de la app a partir de
    /// su entrySet() y su put().
    fn abstract_map_call(&mut self, recv: u32, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let a = args.get(1).copied().unwrap_or(0);
        if name == "putAll" {
            if a == 0 { return Err(VmError::NullPointer { pc: 0 }); }
            for (k, v) in self.any_map_entries(a)? {
                self.call_instance(recv, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[recv, k, v])?;
            }
            return Ok(Some(Outcome::ReturnVoid));
        }
        if !matches!(name, "size" | "isEmpty" | "get" | "containsKey" | "containsValue") { return Ok(None); }
        let entries = self.any_map_entries(recv)?;
        Ok(Some(match name {
            "size" => Outcome::ReturnInt(entries.len() as i32),
            "isEmpty" => Outcome::ReturnInt(entries.is_empty() as i32),
            _ => {
                let value = name == "containsValue";
                let hit = entries.into_iter().find(|(k, v)| self.key_equals_mut(if value { *v } else { *k }, a, 0));
                if name == "get" { Outcome::ReturnObject(hit.map_or(0, |e| e.1)) } else { Outcome::ReturnInt(hit.is_some() as i32) }
            }
        }))
    }

    /// java.util.AbstractQueue sobre el offer(), poll() y peek() de la app.
    fn abstract_queue_call(&mut self, recv: u32, args: &[u32], name: &str) -> Result<Outcome, VmError> {
        let poll = |vm: &mut Vm, m: &str| vm.call_instance(recv, m, "()Ljava/lang/Object;", &[recv]);
        match name {
            "add" => match self.call_instance(recv, "offer", "(Ljava/lang/Object;)Z", args)? {
                Outcome::ReturnInt(0) => Err(VmError::Throw("Ljava/lang/IllegalStateException;".into(), "Queue full".into())),
                _ => Ok(Outcome::ReturnInt(1)),
            },
            "clear" => {
                while !matches!(poll(self, "poll")?, Outcome::ReturnObject(0)) {}
                Ok(Outcome::ReturnVoid)
            }
            _ => match poll(self, if name == "remove" { "poll" } else { "peek" })? {
                Outcome::ReturnObject(0) => Err(VmError::Throw("Ljava/util/NoSuchElementException;".into(), String::new())),
                head => Ok(head),
            },
        }
    }

    /// Elementos de cualquier Iterable de Java.
    pub(crate) fn iterable_elements(&mut self, coll: u32) -> Result<Vec<u32>, VmError> {
        let mut out = Vec::new();
        if coll == 0 { return Ok(out); }
        let Outcome::ReturnObject(it) = self.call_instance(coll, "iterator", "()Ljava/util/Iterator;", &[coll])? else { return Ok(out) };
        while matches!(self.call_instance(it, "hasNext", "()Z", &[it])?, Outcome::ReturnInt(v) if v != 0) {
            if let Outcome::ReturnObject(h) = self.call_instance(it, "next", "()Ljava/lang/Object;", &[it])? { out.push(h); }
        }
        Ok(out)
    }

    /// Propiedad que devuelve el getter automático `get{prop}`.
    fn set_auto(&mut self, h: u32, class: &str, prop: &str, value: u32) {
        self.set_obj_field(h, class, &format!("a2:auto:{prop}"), OBJ, value);
    }

    pub(crate) fn sysapp_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Reply {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if matches!(name, "startIntentSender" | "startIntentSenderForResult" | "getCallingPackage" | "getCreatorPackage" | "getCreatorUid" | "getTargetPackage") {
            if let Some(r) = self.intents17_call(declaring, recv, args, sig, name) { return Some(r); }
        }
        if matches!(declaring, "Landroid/os/UserHandle;" | "Landroid/os/UserManager;" | "Landroid/os/Process;") {
            if let Some(r) = self.users17_call(declaring, recv, args, sig, name) { return Some(r); }
        }
        if name == "getSerial" && declaring == "Landroid/os/Build;" { return Some(self.get_serial()); }
        if name == "getLocales" && sig == "()[Ljava/lang/String;" {
            if let Some(r) = self.users17_call(declaring, recv, args, sig, name) { return Some(r); }
        }
        if declaring.starts_with("Landroid/content/Content") || declaring.starts_with("Landroid/database/ContentObserver") {
            if let Some(r) = self.providers17_call(declaring, recv, args, sig, name) { return Some(r); }
        }
        if matches!(declaring, crate::values17::VALUES | crate::values17::BUILDER) {
            if let Some(r) = self.values17_call(declaring, recv, args, sig, name) { return Some(r); }
        }
        if matches!(declaring, "Landroid/os/HandlerThread;" | "Landroid/os/Looper;" | "Landroid/os/Handler;") {
            if let Some(r) = self.loopers17_call(declaring, recv, args, sig, name) { return Some(r); }
        }
        if matches!(name, "<init>" | "show" | "cancel" | "dismiss" | "isShowing") && recv != 0 && self.object_class(recv).map(str::to_string).is_some_and(|c| self.class_is(&c, "Landroid/app/Dialog;")) {
            if let Some(r) = self.dialog17_call(recv, args, sig, name) { return Some(r); }
        }
        if declaring == "Landroid/util/LruCache;" { return self.lrucache_call(recv, args, name); }
        if declaring == "Landroid/app/PendingIntent;" {
            if let Some(r) = self.pending17_call(args, sig, name) { return Some(r); }
        }
        if name.starts_with("send") || declaring.starts_with("Landroid/content/BroadcastReceiver") {
            if let Some(r) = self.broadcasts17_call(declaring, recv, args, sig, name) { return Some(r); }
        }
        match declaring {
            "Landroid/accounts/AccountManager;" => match name {
                "get" => Some(self.alloc_object(declaring).map(Outcome::ReturnObject)),
                _ if sig.ends_with(")[Landroid/accounts/Account;") => self.empty_array("[Landroid/accounts/Account;"),
                _ if sig.ends_with(")[Landroid/accounts/AuthenticatorDescription;") => self.empty_array("[Landroid/accounts/AuthenticatorDescription;"),
                "addOnAccountsUpdatedListener" | "removeOnAccountsUpdatedListener" => void(),
                _ => None,
            },
            _ if name == "of" && declaring.starts_with("Landroid/content/pm/PackageManager$") && declaring.ends_with("Flags;") => self.signatures_call(declaring, recv, args, sig, name),
            "Landroid/app/PendingIntent;" if matches!(name, "getCreatorUid" | "getCreatorPackage" | "getTargetPackage") => {
                let owner = self.owner_of(&[recv]).unwrap_or_default();
                Some(Ok(if name == "getCreatorUid" { Outcome::ReturnInt(self.app_uid(&owner) as i32) } else { Outcome::ReturnObject(self.alloc_string(&owner)) }))
            }
            "Landroid/content/pm/Signature;" | "Landroid/content/pm/SigningInfo;" => self.signatures_call(declaring, recv, args, sig, name),
            "Landroid/database/sqlite/SQLiteDatabase$OpenParams$Builder;" => {
                let flags = self.obj_field(recv, declaring, "mOpenFlags", "I");
                match name {
                    "addOpenFlags" | "removeOpenFlags" | "setOpenFlags" => {
                        let v = match name { "addOpenFlags" => flags | a(1), "removeOpenFlags" => flags & !a(1), _ => a(1) };
                        self.set_obj_field(recv, declaring, "mOpenFlags", "I", v);
                        obj(recv)
                    }
                    "build" => Some(self.alloc_object("Landroid/database/sqlite/SQLiteDatabase$OpenParams;").map(|h| {
                        self.set_obj_field(h, "Landroid/database/sqlite/SQLiteDatabase$OpenParams;", "mOpenFlags", "I", flags);
                        Outcome::ReturnObject(h)
                    })),
                    _ => None,
                }
            }
            "Landroid/database/sqlite/SQLiteDatabase$OpenParams;" if name == "getOpenFlags" => Some(Ok(Outcome::ReturnInt(self.obj_field(recv, declaring, "mOpenFlags", "I") as i32))),
            "Ljava/util/AbstractQueue;" if recv != 0 && matches!(name, "add" | "clear" | "remove" | "element") => Some(self.abstract_queue_call(recv, args, name)),
            "Ljava/util/AbstractMap;" if recv != 0 => self.abstract_map_call(recv, args, name).transpose(),
            ARRAY_MAP | ARRAY_SET => self.array_map_call(declaring, recv, args, sig, name).transpose(),
            MAP if recv == 0 || matches!(name, "of" | "ofEntries" | "copyOf" | "entry") => self.map_factory(args, sig, name).transpose(),
            "Landroid/webkit/WebView;" if matches!(name, "restoreState" | "saveState") => obj(0),
            _ if name == "setFactory" && sig == "(Landroid/widget/ViewSwitcher$ViewFactory;)V" => Some(self.view_switcher_factory(recv, a(1))),
            CHANNEL | GROUP if name == "<init>" && sig.starts_with("(Ljava/lang/String;") => {
                self.set_auto(recv, declaring, "Id", a(1));
                self.set_auto(recv, declaring, "Name", a(2));
                if declaring == CHANNEL {
                    self.set_auto(recv, declaring, "Importance", a(3));
                }
                void()
            }
            _ if ENTRIES.contains(&declaring) => self.entry_call(recv, args, sig, name).transpose(),
            // El contenido de una ventana emergente es suyo, no de la actividad.
            _ if name == "setContentView" && recv != 0 && self.class_is(&self.object_class(recv).unwrap_or("").to_string(), POPUP) => {
                self.set_obj_field(recv, POPUP, "a2:content", "Landroid/view/View;", a(1));
                void()
            }
            "Landroid/text/format/Time;" | "Landroid/text/format/DateUtils;" => self.time_call(declaring, recv, args, sig, name),
            // Nadie administra este dispositivo.
            // Un solo usuario, el principal, con la sesión abierta.
            "Landroid/os/UserManager;" if sig.ends_with(")Z") => Some(Ok(Outcome::ReturnInt(matches!(name,
                "isUserUnlocked" | "isUserUnlockingOrUnlocked" | "isUserRunning" | "isUserForeground" | "isSystemUser" | "isAdminUser" | "isMainUser" | "isPrimaryUser") as i32))),
            // Sin animar: las transiciones se configuran y el cambio es directo.
            _ if declaring.starts_with("Landroid/transition/") && recv != 0
                && (sig.ends_with(")Landroid/transition/Transition;") || sig.ends_with(")Landroid/transition/TransitionSet;")) =>
                Some(Ok(Outcome::ReturnObject(recv))),
            "Landroid/media/RingtoneManager;" if name == "getActualDefaultRingtoneUri" => Some(Ok(Outcome::ReturnObject(0))),
            POPUP if recv != 0 && matches!(name, "isShowing" | "dismiss" | "update" | "showAsDropDown" | "showAtLocation") => {
                // Todavía no se dibuja: la app ve el estado que ha pedido.
                let open = self.obj_field(recv, POPUP, "a2:open", "Z");
                if name == "isShowing" { return Some(Ok(Outcome::ReturnInt(open as i32))); }
                if name == "update" { return void(); }
                self.set_obj_field(recv, POPUP, "a2:open", "Z", u32::from(name != "dismiss"));
                let l = self.obj_field(recv, POPUP, "a2:auto:OnDismissListener", OBJ);
                if name == "dismiss" && open != 0 && l != 0 {
                    if let Err(e) = self.call_instance(l, "onDismiss", "()V", &[l]) { return Some(Err(e)); }
                }
                void()
            }
            POPUP if recv != 0 && name != "setContentView" && name.starts_with("set") && sig.ends_with(")V") => {
                self.set_auto(recv, POPUP, &name[3..], a(1));
                void()
            }
            POPUP if name == "getContentView" => obj(self.obj_field(recv, POPUP, "a2:content", "Landroid/view/View;")),
            LAYERS if recv != 0 => self.layer_call(recv, args, name),
            LOADER | ASYNC_LOADER | CURSOR_LOADER if recv != 0 => self.loader_call(declaring, recv, args, sig, name).transpose(),
            LOADER_MANAGER if recv != 0 => self.loader_manager_call(recv, args, name).transpose(),
            LOADER_TASK => Some(self.run_loader(recv)),
            "Landroid/app/Fragment;" if name == "getLoaderManager" => {
                let mut m = self.obj_field(recv, declaring, name, LOADER_MANAGER);
                if m == 0 {
                    m = match self.alloc_object(LOADER_MANAGER) { Ok(h) => h, Err(e) => return Some(Err(e)) };
                    self.set_obj_field(recv, declaring, name, LOADER_MANAGER, m);
                }
                obj(m)
            }
            _ if name == "onCreatePanelView" && sig == "(I)Landroid/view/View;" => obj(0),
            "Landroid/app/Activity;" if matches!(name, "onPostResume" | "onPostCreate") => void(),
            "Landroid/app/NotificationManager;" if name == "areNotificationsEnabled" => Some(Ok(Outcome::ReturnInt(1))),
            "Landroid/app/NotificationManager;" => self.notification_channels(args, sig, name),
            _ => None,
        }
    }

    /// Canales creados por la app en primer plano, por identificador.
    fn notification_channels(&mut self, args: &[u32], sig: &str, name: &str) -> Reply {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let class = if name.contains("Group") { GROUP } else { CHANNEL };
        let package = self.package_name.clone().unwrap_or_default();
        let key = move |id: &str| (package.clone(), class, id.to_string());
        match name {
            "createNotificationChannel" | "createNotificationChannelGroup"
            | "createNotificationChannels" | "createNotificationChannelGroups" => {
                let items = if name.ends_with('s') {
                    match self.iterable_elements(a(1)) { Ok(v) => v, Err(e) => return Some(Err(e)) }
                } else { vec![a(1)] };
                for h in items {
                    let id = self.obj_field(h, class, "a2:auto:Id", OBJ);
                    let id = self.string_value(id).unwrap_or("").to_string();
                    self.channels.entry(key(&id)).or_insert(h);
                }
                void()
            }
            "getNotificationChannel" | "getNotificationChannelGroup" if sig.starts_with("(Ljava/lang/String;)") => {
                let id = self.string_value(a(1)).unwrap_or("").to_string();
                obj(self.channels.get(&key(&id)).copied().unwrap_or(0))
            }
            "deleteNotificationChannel" | "deleteNotificationChannelGroup" => {
                let id = self.string_value(a(1)).unwrap_or("").to_string();
                self.channels.remove(&key(&id));
                void()
            }
            "getNotificationChannels" | "getNotificationChannelGroups" => {
                let (package, class, _) = key("");
                let mut found: Vec<_> = self.channels.iter()
                    .filter(|((p, c, _), _)| *p == package && *c == class)
                    .map(|((_, _, id), h)| (id.clone(), *h)).collect();
                found.sort();
                let items: Vec<u32> = found.into_iter().map(|x| x.1).collect();
                Some(self.new_list(&items).map(Outcome::ReturnObject))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::ApiProfile;

    #[test]
    fn channels_are_kept_per_package() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        vm.package_name = Some("a".into());
        let manager = vm.alloc_object("Landroid/app/NotificationManager;").unwrap();
        let channel = vm.alloc_object(CHANNEL).unwrap();
        let (id, title) = (vm.alloc_string("timers"), vm.alloc_string("Timers"));
        vm.sysapp_call(CHANNEL, channel, &[channel, id, title, 3], &format!("({STR}Ljava/lang/CharSequence;I)V"), "<init>");
        let mgr = "Landroid/app/NotificationManager;";
        vm.sysapp_call(mgr, manager, &[manager, channel], "(Landroid/app/NotificationChannel;)V", "createNotificationChannel");
        let get = |vm: &mut Vm| match vm.sysapp_call(mgr, manager, &[manager, id], &format!("({STR}){CHANNEL}"), "getNotificationChannel") {
            Some(Ok(Outcome::ReturnObject(h))) => h,
            other => panic!("{other:?}"),
        };
        assert_eq!(get(&mut vm), channel);
        vm.package_name = Some("b".into());
        assert_eq!(get(&mut vm), 0);
    }
}

#[cfg(test)]
mod map_tests {
    use crate::{Outcome, Vm};

    #[test]
    fn lo_anadido_a_una_cola_bloqueante_se_recoge() {
        let mut vm = Vm::empty();
        for class in ["Ljava/util/concurrent/LinkedBlockingQueue;", "Ljava/util/concurrent/ArrayBlockingQueue;"] {
            let q = vm.alloc_object(class).unwrap();
            vm.call_instance(q, "<init>", "(I)V", &[q, 4]).unwrap();
            let x = vm.alloc_string("x");
            assert!(matches!(vm.call_instance(q, "add", "(Ljava/lang/Object;)Z", &[q, x]).unwrap(), Outcome::ReturnInt(1)), "{class}");
            assert!(matches!(vm.call_instance(q, "contains", "(Ljava/lang/Object;)Z", &[q, x]).unwrap(), Outcome::ReturnInt(1)), "{class}");
            assert!(matches!(vm.call_instance(q, "take", "()Ljava/lang/Object;", &[q]).unwrap(), Outcome::ReturnObject(h) if h == x), "{class}");
        }
    }

    #[test]
    fn las_vistas_de_un_mapa_ven_lo_que_se_anade_despues() {
        let mut vm = Vm::empty();
        for class in ["Ljava/util/TreeMap;", "Ljava/util/HashMap;"] {
            let m = vm.alloc_object(class).unwrap();
            vm.call_instance(m, "<init>", "()V", &[m]).unwrap();
            let Outcome::ReturnObject(keys) = vm.call_instance(m, "keySet", "()Ljava/util/Set;", &[m]).unwrap() else { panic!() };
            let k = vm.alloc_string("uno");
            vm.call_instance(m, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[m, k, k]).unwrap();
            assert!(matches!(vm.call_instance(keys, "size", "()I", &[keys]).unwrap(), Outcome::ReturnInt(1)), "{class}");
            assert_eq!(vm.iterable_elements(keys).unwrap(), vec![k], "{class}");
            // Un mapa creado a partir de otro no sale vacío.
            let n = vm.alloc_object("Ljava/util/HashMap;").unwrap();
            vm.call_instance(n, "<init>", "()V", &[n]).unwrap();
            vm.call_instance(n, "putAll", "(Ljava/util/Map;)V", &[n, m]).unwrap();
            assert!(matches!(vm.call_instance(n, "size", "()I", &[n]).unwrap(), Outcome::ReturnInt(1)), "{class}");
        }
    }
}
