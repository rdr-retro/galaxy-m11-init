//! La cámara de Android 17. Las clases (`camera2`, `ImageReader`,
//! `TextureView`) están en Java en `asteroid-framework/camara`; aquí queda el
//! paso entre ellas y quien lleva el sensor de verdad (en el M11, el motor de
//! `tools/galaxy-m11/camera`). Sin sensor no hay cámaras: nada las finge.
use super::*;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

static LAYER: &[u8] = include_bytes!("../assets/camara.dex");
const BRIDGE: &str = "L~android/hardware/camera2/Bridge;";
const MANAGER: &str = "L~android/hardware/camera2/CameraManager;";
const SURFACE: &str = "Landroid/view/Surface;";
const OBJ: &str = "Ljava/lang/Object;";

/// Lo que contesta el motor (`R_*` en `motor.c`).
pub const LIST: u32 = 1;
const FRAME: u32 = 3;
const PHOTO: u32 = 4;
/// La app deja de estar en pantalla: pierde la cámara.
const LOST: u32 = 7;

#[derive(PartialEq)]
enum Engine { None, Starting, Ready }
struct Shared { engine: Engine, list: String, orders: Option<Sender<String>>, events: VecDeque<(u32, Vec<u8>)>, frame: u32 }
static SHARED: Mutex<Shared> = Mutex::new(Shared { engine: Engine::None, list: String::new(), orders: None, events: VecDeque::new(), frame: 0 });
static KNOWN: Condvar = Condvar::new();

fn lock() -> MutexGuard<'static, Shared> { SHARED.lock().unwrap_or_else(|e| e.into_inner()) }

/// Hay sensores y se están preparando: quien pregunte, que espere un poco.
pub fn starting() { lock().engine = Engine::Starting; }

/// El motor está listo, con estas cámaras. Devuelve las órdenes que lleguen.
pub fn offer(list: String) -> Receiver<String> {
    let (tx, rx) = channel();
    let mut s = lock();
    (s.engine, s.list, s.orders) = (Engine::Ready, list, Some(tx));
    KNOWN.notify_all();
    rx
}

/// El motor se ha ido.
pub fn gone() {
    let mut s = lock();
    (s.engine, s.orders) = (Engine::None, None);
    s.events.push_back((LOST, Vec::new()));
    KNOWN.notify_all();
}

/// Ficha de una imagen corriente; las fotos y capturas sueltas no se saltan.
fn token(e: &(u32, Vec<u8>)) -> Option<&[u8]> { (e.0 == FRAME).then(|| e.1.split(|c| *c == b' ').next().unwrap_or(&[])) }

/// Algo que cuenta el motor.
pub fn event(kind: u32, data: Vec<u8>) {
    let mut s = lock();
    if kind == FRAME { s.frame = s.frame.wrapping_add(1); }
    let new = (kind, data);
    // Dos imágenes seguidas de la vista previa sin atender: vale la última.
    if token(&new).is_some() && s.events.back().and_then(token) == token(&new) { s.events.pop_back(); }
    s.events.push_back(new);
}

fn list() -> String {
    let mut s = lock();
    let limit = Instant::now() + Duration::from_secs(12);
    while s.engine == Engine::Starting {
        let left = limit.saturating_duration_since(Instant::now());
        if left.is_zero() { break; }
        s = KNOWN.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
    }
    s.list.clone()
}

/// (número, mira hacia delante, giro del sensor) de cada cámara.
fn lenses() -> Vec<(i32, bool, i32)> {
    list().lines().filter_map(|l| {
        let mut n = l.strip_prefix("camara ")?.split(' ').filter_map(|v| v.parse::<i32>().ok());
        Some((n.next()?, n.next()? == 1, n.next()?))
    }).collect()
}

/// La imagen en directo dentro de una vista.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Live { pub frame: u32, pub matrix: [f32; 6] }

fn layer() -> Result<DexFile, asteroid_dex::DexError> { DexFile::open(std::sync::Arc::new(LAYER)) }

fn names() -> &'static HashMap<String, String> {
    static N: OnceLock<HashMap<String, String>> = OnceLock::new();
    N.get_or_init(|| {
        let Ok(dex) = layer() else { return HashMap::new() };
        (0..dex.classes.len()).filter_map(|n| dex.peek_class_name(n))
            .map(|c| { let own = format!("L~{}", &c[1..]); (c, own) })
            .collect()
    })
}

/// Hace que estos DEX, aún sin cargar, usen la cámara de Android 17.
pub fn attach(dexes: &[DexFile]) { for d in dexes { d.rename_types(names().clone()); } }

/// Todas las capas de Android 17 de una vez: el renombre de tipos de un DEX
/// solo se puede fijar una vez, así que cámara, cuentas y web van juntas.
pub fn attach_android17(dexes: &[DexFile], web: bool) {
    let mut all = names().clone();
    all.extend(crate::accounts17::renames());
    if web { all.extend(crate::web17::renames()); }
    for d in dexes { d.rename_types(all.clone()); }
}
pub(crate) fn renames() -> HashMap<String, String> { names().clone() }

impl Vm {
    /// Carga la capa. Va antes de registrar las apps que la usan.
    pub fn enable_camera(&mut self) {
        if self.camera_layer { return; }
        match layer() {
            Ok(dex) => {
                attach(std::slice::from_ref(&dex));
                self.load_dexes(vec![dex]);
                self.camera_layer = true;
                if let Some(c) = self.classes.get_mut(SURFACE) {
                    c.methods.push(crate::android::nm("<init>", "(L~android/graphics/SurfaceTexture;)V"));
                }
            }
            Err(e) => eprintln!("cámara: {e}"),
        }
    }

    pub(crate) fn camera_class(&self, package: &str, desc: &str) -> Option<String> {
        if !self.camera_layer || self.package_profile(package) != ApiProfile::Android17 { return None; }
        let core = desc.trim_start_matches('[');
        names().get(core).map(|own| format!("{}{own}", &desc[..desc.len() - core.len()]))
    }

    /// `getSystemService(CAMERA_SERVICE)` de una app de Android 17.
    pub(crate) fn camera_service(&mut self, context: u32) -> Option<Result<Outcome, VmError>> {
        if !self.camera_layer || self.api_profile != ApiProfile::Android17 { return None; }
        Some(self.call_static_sig(MANAGER, "get", "(Landroid/content/Context;)L~android/hardware/camera2/CameraManager;", &[context]))
    }

    /// `PackageManager.hasSystemFeature` de la cámara.
    pub(crate) fn camera_feature(&self, name: &str) -> Option<bool> {
        // Liquid Glass interno de Asteroid (crates/liquid-glass): el sistema
        // lo anuncia y la app lo pide; en Android normal la feature no está
        // y la app cae a Material Design. Gancho aquí porque es el único
        // sitio que responde hasSystemFeature sin tocar android.rs.
        if name == "es.raul.asteroid.liquid_glass" { return Some(true); }
        let kind = name.strip_prefix("android.hardware.camera")?;
        let all = lenses();
        Some(match kind {
            ".any" => !all.is_empty(),
            "" | ".autofocus" => all.iter().any(|l| !l.1),
            ".front" => all.iter().any(|l| l.1),
            _ => false,
        })
    }

    /// Lo que la API antigua (`android.hardware.Camera`) cuenta de cada una.
    pub(crate) fn camera_info(&self, id: Option<i32>) -> Option<(i32, bool, i32)> {
        if self.api_profile != ApiProfile::Android17 { return None; }
        let all = lenses();
        match id { Some(id) => all.into_iter().find(|l| l.0 == id), None => Some((all.len() as i32, false, 0)) }
    }

    /// Una Surface de la capa: detrás hay una SurfaceTexture o un ImageReader.
    pub(crate) fn camera_surface(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let recv = args.first().copied()?;
        if name == "<init>" && sig == "(L~android/graphics/SurfaceTexture;)V" {
            self.set_obj_field(recv, SURFACE, "a2:source", OBJ, args.get(1).copied().unwrap_or(0));
            return Some(Ok(Outcome::ReturnVoid));
        }
        if self.obj_field(recv, SURFACE, "a2:source", OBJ) == 0 { return None; }
        Some(Ok(match name {
            "isValid" => Outcome::ReturnInt(1),
            "release" => { self.set_obj_field(recv, SURFACE, "a2:source", OBJ, 0); Outcome::ReturnVoid }
            _ => return None,
        }))
    }

    /// Los métodos `native` de Bridge.
    pub(crate) fn camera_native(&mut self, class: &str, name: &str, args: &[u32]) -> Option<Result<Outcome, VmError>> {
        if class != BRIDGE { return None; }
        let a = |k: usize| args.get(k).copied().unwrap_or(0);
        Some(match name {
            "list" => Ok(Outcome::ReturnObject(self.alloc_string(&list()))),
            "allowed" => {
                let me = self.package_name.clone().unwrap_or_default();
                Ok(Outcome::ReturnInt(self.holds_permission(&me, "android.permission.CAMERA") as i32))
            }
            "send" => {
                let order = self.string_value(a(0)).unwrap_or("").replace('\n', " ");
                if order.starts_with("abre") {
                    self.log_framework(format!("cámara: {order}"));
                    self.camera_owner = self.package_name.clone().map(|p| (p, None));
                    lock().events.clear();
                } else if order == "cierra" { self.camera_owner = None; }
                let sent = lock().orders.as_ref().is_some_and(|tx| tx.send(order).is_ok());
                Ok(Outcome::ReturnInt(sent as i32))
            }
            "source" => Ok(Outcome::ReturnObject(if a(0) == 0 { 0 } else { self.obj_field(a(0), SURFACE, "a2:source", OBJ) })),
            "surface" => self.alloc_object(SURFACE).map(|s| {
                self.set_obj_field(s, SURFACE, "a2:source", OBJ, a(0));
                Outcome::ReturnObject(s)
            }),
            "show" => {
                let matrix = std::array::from_fn(|i| f32::from_bits(self.array_get_at(a(1), i).unwrap_or(0) as u32));
                let frame = lock().frame;
                if let Some(node) = self.find_view_node_mut(a(0)) { node.live = Some(Live { frame, matrix }); }
                Ok(Outcome::ReturnVoid)
            }
            _ => return None,
        })
    }

    /// Reparte lo que ha contado el motor. Cierto si hay algo nuevo que ver.
    pub(crate) fn poll_camera(&mut self) -> bool {
        let Some((owner, away)) = self.camera_owner.clone() else { return false };
        // Como en Android: una app que ya no se ve no sigue mirando.
        let seen = self.activity_stack.last().is_some_and(|r| r.package == owner);
        match (seen, away) {
            (true, Some(_)) => self.camera_owner = Some((owner.clone(), None)),
            (false, None) => self.camera_owner = Some((owner.clone(), Some(Instant::now()))),
            (false, Some(t)) if t.elapsed() > Duration::from_secs(3) => event(LOST, Vec::new()),
            _ => {}
        }
        let events = std::mem::take(&mut lock().events);
        let mut fresh = false;
        for (kind, data) in events {
            fresh |= kind == FRAME;
            let roots = self.local_roots.len();
            let (text, bytes, id) = if kind == PHOTO && data.len() > 4 {
                let id = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
                (0, self.alloc_byte_array(&data[4..]), id)
            } else { (self.alloc_string(&String::from_utf8_lossy(&data)), 0, 0) };
            self.local_roots.extend([text, bytes].into_iter().filter(|h| *h != 0));
            let r = self.as_package(&owner, |vm| vm.call_static_sig(BRIDGE, "event", "(ILjava/lang/String;[BI)V", &[kind, text, bytes, id]));
            if let Err(e) = r { self.log_framework(format!("cámara: aviso {kind}: {e:?}")); }
            self.local_roots.truncate(roots);
        }
        fresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_capa_trae_camera2() {
        for c in ["Landroid/hardware/camera2/CameraManager;", "Landroid/view/TextureView;", "Landroid/media/ImageReader;", "Landroid/util/Range;"] { assert!(names().contains_key(c), "{c}"); }
        assert!(!names().contains_key(SURFACE));
    }

    #[test]
    fn se_salta_la_vista_previa_atrasada_pero_no_las_fotos() {
        let f = |t: &str| (FRAME, t.as_bytes().to_vec());
        assert!(token(&f("7 1 0\n")) == token(&f("7 2 0\n")));
        assert!(token(&f("7 1 0\n")) != token(&f("8 2 1\n")));
        assert!(token(&(PHOTO, b"7 ".to_vec())).is_none());
    }
}
