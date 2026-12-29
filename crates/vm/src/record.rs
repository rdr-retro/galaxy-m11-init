//! Dibujo anotado: en vez de pintar píxeles, un `Framebuffer` puede guardar
//! las órdenes que harían falta y dejar que las ejecute la GPU. El formato es
//! el de `tools/galaxy-m11/gpu/orden.h`; `Scene::raster` hace lo mismo con la
//! CPU, para las pruebas, las capturas y por si la GPU falla.
use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::gui::{Framebuffer, GuiImage};

pub type Rect = (i32, i32, i32, i32);
type Box4 = [f32; 4];

pub const FILL: u32 = 0;
pub const IMAGE: u32 = 1;
pub const MASK: u32 = 2;
pub const ROUND: u32 = 3;
pub const SHADOW: u32 = 4;
pub const RING: u32 = 5;
pub const LINE: u32 = 6;
pub const LAYER: u32 = 7;
pub const CAMERA: u32 = 8;

/// Una orden, tal como viaja (`struct orden`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Op {
    pub kind: u32,
    pub tex: u32,
    pub color: u32,
    pub solid: u32,
    pub dst: Box4,
    pub clip: Box4,
    pub src: Box4,
    pub data: Box4,
    pub round: Box4,
    pub radius: Box4,
}

impl Op {
    fn shift(&mut self, dx: f32, dy: f32) {
        let mv = |b: &mut Box4| { b[0] += dx; b[1] += dy; b[2] += dx; b[3] += dy; };
        mv(&mut self.dst);
        mv(&mut self.clip);
        mv(&mut self.round);
        if matches!(self.kind, ROUND | SHADOW | RING | LINE) { mv(&mut self.src); }
    }

    fn within(&mut self, c: Box4) {
        self.clip = meet(self.clip, c);
    }

    fn area(&self) -> Box4 { meet(self.dst, self.clip) }
}

fn meet(a: Box4, b: Box4) -> Box4 { [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])] }
fn empty(b: Box4) -> bool { b[0] >= b[2] || b[1] >= b[3] }
fn cross(a: Box4, b: Box4) -> bool { !empty(meet(a, b)) }
fn corners(r: Rect) -> Box4 { [r.0 as f32, r.1 as f32, r.0.saturating_add(r.2) as f32, r.1.saturating_add(r.3) as f32] }

/// Las órdenes, byte a byte, como las espera el motor.
pub fn bytes(ops: &[Op]) -> &[u8] {
    // SAFETY: `Op` es `repr(C)`, solo palabras de 32 bits y sin huecos.
    unsafe { std::slice::from_raw_parts(ops.as_ptr().cast(), std::mem::size_of_val(ops)) }
}

#[derive(Debug)]
pub enum Texels { Color(Vec<u32>), Mask(Vec<u8>) }

/// Imagen que no cambia. El número es único y nunca se repite.
#[derive(Debug)]
pub struct Texture {
    pub id: u32,
    pub width: usize,
    pub height: usize,
    pub opaque: bool,
    pub texels: Texels,
}

impl Texture {
    fn new(width: usize, height: usize, texels: Texels) -> Arc<Texture> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let opaque = matches!(&texels, Texels::Color(p) if p.iter().fold(u32::MAX, |a, p| a & p) >> 24 == 0xff);
        Arc::new(Texture { id: NEXT.fetch_add(1, Ordering::Relaxed), width, height, opaque, texels })
    }

    fn cost(&self) -> usize { self.width * self.height * if matches!(self.texels, Texels::Color(_)) { 4 } else { 1 } }

    /// Color sin premultiplicar (máscara: solo opacidad), con filtro bilineal.
    fn at(&self, u: f32, v: f32) -> [f32; 4] {
        let (x, y) = (u - 0.5, v - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let get = |dx: i32, dy: i32| {
            let xx = (x.floor() as i32 + dx).clamp(0, self.width as i32 - 1) as usize;
            let yy = (y.floor() as i32 + dy).clamp(0, self.height as i32 - 1) as usize;
            match &self.texels {
                Texels::Color(p) => unpack(p[yy * self.width + xx]),
                Texels::Mask(m) => [0.0, 0.0, 0.0, m[yy * self.width + xx] as f32 / 255.0],
            }
        };
        if fx < 1e-3 && fy < 1e-3 { return get(0, 0); }
        let (a, b, c, d) = (get(0, 0), get(1, 0), get(0, 1), get(1, 1));
        std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
    }
}

fn unpack(p: u32) -> [f32; 4] { [16, 8, 0, 24].map(|s| (p >> s & 255) as f32 / 255.0) }

#[derive(Default)]
struct Hash64(u64);
impl Hasher for Hash64 {
    fn finish(&self) -> u64 { self.0 ^ self.0 >> 29 }
    fn write(&mut self, bytes: &[u8]) { for c in bytes.chunks(8) { let mut b = [0; 8]; b[..c.len()].copy_from_slice(c); self.write_u64(u64::from_le_bytes(b)); } }
    fn write_u64(&mut self, v: u64) { self.0 = (self.0.rotate_left(23) ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15); }
}

/// Clave de lo que se le dé; sirve entre fotogramas, no entre arranques.
pub fn key(of: &impl Hash) -> u64 {
    let mut h = Hash64(0x51ed_270b);
    of.hash(&mut h);
    h.finish()
}

fn pixels_key(p: &[u32]) -> u64 {
    // Cuatro cuentas a la vez: una imagen de pantalla entera se lee en un suspiro.
    let mut lanes = [0x9e37_79b9u64, 0x7f4a_7c15, 0xbf58_476d, 0x94d0_49bb];
    let mut it = p.chunks_exact(8);
    for c in &mut it {
        for (i, l) in lanes.iter_mut().enumerate() {
            let v = c[2 * i] as u64 | (c[2 * i + 1] as u64) << 32;
            *l = (l.rotate_left(27) ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
    }
    key(&(lanes, it.remainder(), p.len()))
}

pub fn image_key(img: &GuiImage) -> u64 { key(&(img.width, img.height, img.nine_patch, pixels_key(&img.pixels))) }

struct Kept { tex: Arc<Texture>, used: u32, _alive: Option<Arc<crate::shape::ShapeSpec>> }
#[derive(Default)]
struct Store { made: HashMap<u64, Kept>, now: u32 }
static STORE: Mutex<Option<Store>> = Mutex::new(None);
/// Fotogramas sin usarse antes de soltar una imagen, y memoria para todas.
const IDLE: u32 = 600;
const BUDGET: usize = 96 << 20;

fn stored<T>(f: impl FnOnce(&mut Store) -> T) -> T { f(STORE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default()) }

fn cached(key: u64, alive: Option<&Arc<crate::shape::ShapeSpec>>, build: impl FnOnce() -> (usize, usize, Texels)) -> Arc<Texture> {
    let hit = stored(|s| { let now = s.now; s.made.get_mut(&key).map(|k| { k.used = now; k.tex.clone() }) });
    if let Some(tex) = hit { return tex; }
    let (w, h, texels) = build();
    let tex = Texture::new(w, h, texels);
    stored(|s| { let used = s.now; s.made.insert(key, Kept { tex: tex.clone(), used, _alive: alive.cloned() }) });
    tex
}

fn next_frame() {
    stored(|s| {
        s.now += 1;
        if s.now % 60 != 0 { return; }
        let now = s.now;
        s.made.retain(|_, k| now - k.used < IDLE);
        let mut total: usize = s.made.values().map(|k| k.tex.cost()).sum();
        if total > BUDGET {
            let mut old: Vec<_> = s.made.iter().map(|(key, k)| (k.used, *key, k.tex.cost())).collect();
            old.sort_unstable();
            for (used, key, cost) in old {
                if total <= BUDGET || now - used < 60 { break; }
                s.made.remove(&key);
                total -= cost;
            }
        }
    });
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer { pub key: u64, pub ops: Vec<Op> }

/// Un fotograma entero. Las capas solo usan capas anteriores.
#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub width: usize,
    pub height: usize,
    pub layers: Vec<Layer>,
    pub ops: Vec<Op>,
    pub textures: HashMap<u32, Arc<Texture>>,
}

/// Mismas órdenes con las mismas imágenes: el mismo dibujo.
impl PartialEq for Scene {
    fn eq(&self, o: &Scene) -> bool {
        (self.width, self.height) == (o.width, o.height) && self.ops == o.ops
            && self.layers.iter().map(|l| l.key).eq(o.layers.iter().map(|l| l.key))
    }
}

impl Scene {
    /// Un fotograma ya pintado, como una sola imagen.
    pub fn of(fb: &Framebuffer) -> Scene {
        let mut s = Scene { width: fb.width, height: fb.height, ..Default::default() };
        s.still(fb);
        s
    }

    fn still(&mut self, fb: &Framebuffer) {
        let tex = Texture::new(fb.width, fb.height, Texels::Color(fb.pixels.clone()));
        let full = self.full();
        self.ops.push(Op { kind: IMAGE, tex: tex.id, solid: 1, dst: full, clip: full, src: full, data: [0.0, 0.0, 1.0, 0.0], ..Default::default() });
        self.textures.insert(tex.id, tex);
    }

    fn full(&self) -> Box4 { [0.0, 0.0, self.width as f32, self.height as f32] }

    fn add_layer(&mut self, ops: Vec<Op>) -> u32 {
        let mut h = Hash64(7);
        for op in &ops {
            let mut op = *op;
            if op.kind == LAYER { self.layers[op.tex as usize].key.hash(&mut h); op.tex = 0; }
            h.write(bytes(&[op]));
        }
        let key = h.finish();
        if let Some(same) = self.layers.iter().position(|l| l.key == key) { return same as u32; }
        self.layers.push(Layer { key, ops });
        self.layers.len() as u32 - 1
    }

    /// Mete `other` como una capa de esta y devuelve su número.
    fn import(&mut self, other: &Scene) -> u32 {
        let mut slots = Vec::new();
        let renumber = |ops: &[Op], slots: &[u32]| -> Vec<Op> {
            ops.iter().map(|op| if op.kind == LAYER { Op { tex: slots[op.tex as usize], ..*op } } else { *op }).collect()
        };
        for l in &other.layers { let ops = renumber(&l.ops, &slots); slots.push(self.add_layer(ops)); }
        self.textures.extend(other.textures.iter().map(|(k, v)| (*k, v.clone())));
        self.add_layer(renumber(&other.ops, &slots))
    }

    /// Lo que aporta una orden en un punto: color premultiplicado.
    fn shade(&self, op: &Op, x: f32, y: f32, layer: &dyn Fn(u32, f32, f32) -> [f32; 4]) -> [f32; 4] {
        let sd = |b: Box4, r: f32| {
            let qx = (x - (b[0] + b[2]) * 0.5).abs() - (b[2] - b[0]) * 0.5 + r;
            let qy = (y - (b[1] + b[3]) * 0.5).abs() - (b[3] - b[1]) * 0.5 + r;
            qx.max(qy).min(0.0) + qx.max(0.0).hypot(qy.max(0.0)) - r
        };
        let (s, d) = (op.src, op.data);
        let mut c = unpack(op.color);
        let texel = || {
            let u = s[0] + (x - op.dst[0]) * (s[2] - s[0]) / (op.dst[2] - op.dst[0]);
            let v = s[1] + (y - op.dst[1]) * (s[3] - s[1]) / (op.dst[3] - op.dst[1]);
            self.textures.get(&op.tex).map_or([0.0; 4], |t| t.at(u, v))
        };
        let mut a = match op.kind {
            IMAGE => { c = texel(); d[2] }
            MASK => texel()[3],
            ROUND => (0.5 - sd(s, d[0])).clamp(0.0, 1.0),
            SHADOW => { let k = (0.5 - sd(s, d[0]) / (2.0 * d[1])).clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) }
            RING => (d[1] * 0.5 + 0.5 - ((x - s[0]).hypot(y - s[1]) - d[0]).abs()).clamp(0.0, 1.0),
            LINE => {
                let (ex, ey) = (s[2] - s[0], s[3] - s[1]);
                let k = (((x - s[0]) * ex + (y - s[1]) * ey) / (ex * ex + ey * ey).max(1e-6)).clamp(0.0, 1.0);
                (d[1] * 0.5 + 0.5 - (x - s[0] - ex * k).hypot(y - s[1] - ey * k)).clamp(0.0, 1.0)
            }
            LAYER => d[2],
            // Sin GPU no hay imagen de la cámara: negro.
            CAMERA => { c = [0.0, 0.0, 0.0, 1.0]; d[2] }
            _ => 1.0,
        };
        if op.radius[0] > 0.0 { a *= (0.5 - sd(op.round, op.radius[0])).clamp(0.0, 1.0); }
        if op.kind == LAYER {
            let p = layer(op.tex, s[0] * x + s[2] * y + d[0], s[1] * x + s[3] * y + d[1]);
            return p.map(|v| v * a);
        }
        a *= c[3];
        [c[0] * a, c[1] * a, c[2] * a, a]
    }

    fn point(&self, ops: &[Op], x: f32, y: f32) -> [f32; 4] {
        let mut out = [0f32; 4];
        for op in ops {
            let b = op.area();
            if x < b[0] || x >= b[2] || y < b[1] || y >= b[3] { continue; }
            let s = self.shade(op, x, y, &|n, u, v| self.point(&self.layers[n as usize].ops, u, v));
            for i in 0..4 { out[i] = s[i] + out[i] * (1.0 - s[3]); }
        }
        out
    }

    /// El color que tendrá un píxel.
    pub fn sample(&self, x: usize, y: usize) -> u32 { pack(self.point(&self.ops, x as f32 + 0.5, y as f32 + 0.5).map(|v| (v * 255.0 + 0.5) as u8)) }

    /// Ejecuta las órdenes con la CPU: lento, para cuando no hay GPU a mano.
    pub fn raster(&self) -> Vec<u32> {
        let mut layers: Vec<Vec<[u8; 4]>> = Vec::new();
        for l in &self.layers { let done = self.raster_ops(&l.ops, &layers, [0; 4]); layers.push(done); }
        self.raster_ops(&self.ops, &layers, [0, 0, 0, 255]).into_iter().map(pack).collect()
    }

    fn raster_ops(&self, ops: &[Op], layers: &[Vec<[u8; 4]>], base: [u8; 4]) -> Vec<[u8; 4]> {
        let (w, h) = (self.width, self.height);
        let from_layer = |n: u32, u: f32, v: f32| {
            let (x, y) = (u - 0.5, v - 0.5);
            let (fx, fy) = (x - x.floor(), y - y.floor());
            let get = |dx: i32, dy: i32| layers[n as usize][(y.floor() as i32 + dy).clamp(0, h as i32 - 1) as usize * w + (x.floor() as i32 + dx).clamp(0, w as i32 - 1) as usize];
            if fx < 1e-3 && fy < 1e-3 { return get(0, 0).map(|v| v as f32 / 255.0); }
            let (a, b, c, d) = (get(0, 0), get(1, 0), get(0, 1), get(1, 1));
            std::array::from_fn(|i| ((a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx) * (1.0 - fy) + (c[i] as f32 * (1.0 - fx) + d[i] as f32 * fx) * fy) / 255.0)
        };
        let mut out = vec![base; w * h];
        for op in ops {
            let b = meet(op.area(), self.full());
            if empty(b) { continue; }
            // Los píxeles cuyo centro cae dentro, como la GPU.
            let edge = |v: f32| (v - 0.5).ceil().max(0.0) as usize;
            for y in edge(b[1])..edge(b[3]).min(h) {
                for x in edge(b[0])..edge(b[2]).min(w) {
                    let s = self.shade(op, x as f32 + 0.5, y as f32 + 0.5, &from_layer);
                    let d = &mut out[y * w + x];
                    *d = std::array::from_fn(|i| (s[i] * 255.0 + d[i] as f32 * (1.0 - s[3]) + 0.5) as u8);
                }
            }
        }
        out
    }
}

fn pack(p: [u8; 4]) -> u32 { (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32 }

/// Píxeles sueltos a la espera de convertirse en una imagen.
#[derive(Debug, Clone, Default)]
struct Patch { dots: Vec<(i32, i32, u32)>, area: Option<(i32, i32, i32, i32)> }

#[derive(Debug, Clone, Default)]
pub struct Recorder {
    scene: Scene,
    ops: Vec<Op>,
    open: Vec<(Vec<Op>, Option<(Box4, f32)>)>,
    round: Option<(Box4, f32)>,
    patch: Patch,
}

thread_local! { static ON: Cell<bool> = const { Cell::new(false) }; }
thread_local! { static GLASS_CPU: Cell<bool> = const { Cell::new(false) }; }
/// En este hilo, las pantallas se anotan en vez de pintarse.
pub fn set_recording(on: bool) { ON.set(on); }
/// Lo que pidió el anfitrión (motor GPU en marcha en el M11).
pub fn host_recording() -> bool { ON.get() }
/// Este fotograma lleva Liquid Glass visible: se pinta en CPU con
/// píxeles y el presentador lo sube como imagen (Scene::of), porque
/// en modo grabación de órdenes no hay píxeles que componer y el
/// cristal desaparecía en el M11 (v97, reporte de Raúl 2026-12-28).
pub fn set_glass_cpu_frame(on: bool) { GLASS_CPU.set(on); }
pub fn glass_cpu_frame() -> bool { GLASS_CPU.get() }
pub fn recording() -> bool { ON.get() && !GLASS_CPU.get() }

impl Recorder {
    fn new(width: usize, height: usize) -> Recorder {
        Recorder { scene: Scene { width, height, ..Default::default() }, ..Default::default() }
    }

    fn emit(&mut self, mut op: Op) {
        op.within(self.scene.full());
        let area = op.area();
        if empty(area) { return; }
        if let Some(p) = self.patch.area {
            if cross(area, [p.0 as f32, p.1 as f32, p.2 as f32, p.3 as f32]) { self.flush(); }
        }
        if let Some((r, rad)) = self.round { op.round = r; op.radius[0] = rad; }
        self.ops.push(op);
    }

    fn flush(&mut self) {
        let Some((x0, y0, x1, y1)) = self.patch.area.take() else { return };
        let dots = std::mem::take(&mut self.patch.dots);
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut img = Framebuffer::new(w, h, 0);
        for (x, y, c) in dots { img.blend_pixel(x - x0, y - y0, c); }
        let img = GuiImage { width: w, height: h, pixels: img.pixels, nine_patch: false, shape: None };
        self.image(texture(&img), corners((0, 0, self.scene.width as i32, self.scene.height as i32)), (x0, y0, w as i32, h as i32));
    }

    pub(crate) fn pixel(&mut self, x: i32, y: i32, argb: u32) {
        if argb >> 24 == 0 { return; }
        if self.patch.area.is_some_and(|a| y < a.1 - 32 || y > a.3 + 32) { self.flush(); }
        let a = self.patch.area.get_or_insert((x, y, x + 1, y + 1));
        *a = (a.0.min(x), a.1.min(y), a.2.max(x + 1), a.3.max(y + 1));
        self.patch.dots.push((x, y, argb));
    }

    fn image(&mut self, tex: Arc<Texture>, clip: Box4, at: Rect) {
        let op = Op {
            kind: IMAGE, tex: tex.id, solid: tex.opaque as u32, dst: corners(at), clip,
            src: [0.0, 0.0, tex.width as f32, tex.height as f32], data: [0.0, 0.0, 1.0, 0.0], ..Default::default()
        };
        if !cross(op.area(), self.scene.full()) { return; }
        self.scene.textures.insert(tex.id, tex);
        self.emit(op);
    }

    fn mask(&mut self, tex: &Arc<Texture>, clip: Rect, x: i32, y: i32, color: u32) {
        let op = Op {
            kind: MASK, tex: tex.id, color, dst: corners((x, y, tex.width as i32, tex.height as i32)), clip: corners(clip),
            src: [0.0, 0.0, tex.width as f32, tex.height as f32], ..Default::default()
        };
        if color >> 24 == 0 || !cross(op.area(), self.scene.full()) { return; }
        self.scene.textures.insert(tex.id, tex.clone());
        self.emit(op);
    }

    fn begin(&mut self) {
        self.flush();
        self.open.push((std::mem::take(&mut self.ops), self.round.take()));
    }

    /// Cierra la capa abierta y la pone con `inverse` (pantalla → capa).
    fn end(&mut self, inverse: [f32; 6], bounds: Box4, clip: Box4, opacity: f32) {
        self.flush();
        let Some((ops, round)) = self.open.pop() else { return };
        let layer = std::mem::replace(&mut self.ops, ops);
        self.round = round;
        if layer.is_empty() { return; }
        let slot = self.scene.add_layer(layer);
        self.layer(slot, inverse, bounds, clip, opacity);
    }

    fn layer(&mut self, slot: u32, m: [f32; 6], dst: Box4, clip: Box4, opacity: f32) {
        if opacity <= 0.0 { return; }
        self.emit(Op { kind: LAYER, tex: slot, dst, clip, src: [m[0], m[1], m[2], m[3]], data: [m[4], m[5], opacity.min(1.0), 0.0], ..Default::default() });
    }

    /// Todo en su sitio, para enseñarlo o seguir encima.
    fn settle(&mut self) {
        self.flush();
        self.scene.ops = self.ops.clone();
    }
}

pub fn texture(img: &GuiImage) -> Arc<Texture> {
    cached(image_key(img), None, || (img.width, img.height, Texels::Color(img.pixels.clone())))
}

/// Máscara de `w`x`h` con cobertura 0..1.
pub fn mask(w: usize, h: usize, cover: &[f32]) -> Arc<Texture> {
    let m: Vec<u8> = cover.iter().map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
    cached(key(&(w, h, &m)), None, || (w, h, Texels::Mask(m.clone())))
}

const SAME: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

impl Framebuffer {
    /// Pantalla vacía de un color: anotada o pintada, según el hilo.
    pub fn screen(width: usize, height: usize, fill: u32) -> Framebuffer {
        if !recording() { return Framebuffer::new(width, height, fill); }
        let mut rec = Recorder::new(width, height);
        if fill >> 24 != 0 { rec.emit(Op { kind: FILL, color: fill, dst: rec.scene.full(), clip: rec.scene.full(), ..Default::default() }); }
        Framebuffer { width, height, pixels: Vec::new(), rec: Some(Box::new(rec)) }
    }

    pub(crate) fn recorded(&self) -> bool { self.rec.is_some() }

    /// Deja listas las órdenes; hay que llamarla antes de `scene`.
    pub fn seal(&mut self) {
        if let Some(r) = &mut self.rec { r.settle(); next_frame(); }
    }

    pub fn scene(&self) -> Option<&Scene> { self.rec.as_ref().map(|r| &r.scene) }

    /// Los píxeles, pintándolos ahora si solo estaban anotados.
    pub fn argb(&self) -> std::borrow::Cow<'_, [u32]> {
        match self.scene() { Some(s) => s.raster().into(), None => (&self.pixels[..]).into() }
    }

    /// El color de unos cuantos puntos de una fila.
    pub(crate) fn probe_row(&mut self, y: usize, n: usize) -> Vec<u32> {
        let w = self.width;
        let Some(rec) = &mut self.rec else { return (0..n).map(|k| self.pixels[y * w + k * w / n]).collect() };
        rec.flush();
        let row = [0.0, y as f32, w as f32, y as f32 + 1.0];
        let ops: Vec<Op> = rec.ops.iter().filter(|o| cross(o.area(), row)).copied().collect();
        (0..n).map(|k| pack(rec.scene.point(&ops, (k * w / n) as f32 + 0.5, y as f32 + 0.5).map(|v| (v * 255.0 + 0.5) as u8))).collect()
    }

    /// Una forma por distancia; `false` si hay que pintarla con la CPU.
    #[allow(clippy::too_many_arguments)]
    fn curve(&mut self, kind: u32, clip: Rect, dst: Box4, src: Box4, a: f32, b: f32, color: u32) -> bool {
        let Some(rec) = &mut self.rec else { return false };
        if color >> 24 != 0 {
            let dst = [dst[0].floor() - 1.0, dst[1].floor() - 1.0, dst[2].ceil() + 1.0, dst[3].ceil() + 1.0];
            rec.emit(Op { kind, color, dst, clip: corners(clip), src, data: [a, b, 1.0, 0.0], ..Default::default() });
        }
        true
    }

    pub(crate) fn rec_round(&mut self, clip: Rect, r: (f32, f32, f32, f32), rad: f32, color: u32) -> bool {
        let r = [r.0, r.1, r.2, r.3];
        let rad = rad.min((r[2] - r[0]) / 2.0).min((r[3] - r[1]) / 2.0).max(0.0);
        self.curve(ROUND, clip, r, r, rad, 0.0, color)
    }

    pub(crate) fn rec_shadow(&mut self, clip: Rect, s: (f32, f32, f32, f32), rad: f32, soft: f32, color: u32) -> bool {
        self.curve(SHADOW, clip, [s.0 - soft, s.1 - soft, s.2 + soft, s.3 + soft], [s.0, s.1, s.2, s.3], rad, soft, color)
    }

    pub(crate) fn rec_ring(&mut self, clip: Rect, cx: f32, cy: f32, rad: f32, width: f32, color: u32) -> bool {
        let o = rad + width / 2.0;
        self.curve(RING, clip, [cx - o, cy - o, cx + o, cy + o], [cx, cy, cx, cy], rad, width, color)
    }

    pub(crate) fn rec_line(&mut self, clip: Rect, a: (f32, f32), b: (f32, f32), width: f32, color: u32) -> bool {
        let o = width / 2.0;
        self.curve(LINE, clip, [a.0.min(b.0) - o, a.1.min(b.1) - o, a.0.max(b.0) + o, a.1.max(b.1) + o], [a.0, a.1, b.0, b.1], 0.0, width, color)
    }

    pub(crate) fn rec_fill(&mut self, r: Box4, color: u32) {
        if let Some(rec) = &mut self.rec { rec.emit(Op { kind: FILL, color, dst: r, clip: r, ..Default::default() }); }
    }

    pub(crate) fn rec_mask(&mut self, tex: &Arc<Texture>, clip: Rect, x: i32, y: i32, color: u32) {
        if let Some(rec) = &mut self.rec { rec.mask(tex, clip, x, y, color); }
    }

    /// Una imagen ya hecha, estirada a `at`.
    pub(crate) fn rec_image(&mut self, tex: Arc<Texture>, clip: Rect, at: Rect) {
        if let Some(rec) = &mut self.rec { rec.image(tex, corners(clip), at); }
    }

    /// Dibujo de lienzo: la CPU lo hace una vez por clave y queda de imagen.
    /// `f` recibe el lienzo y lo que hay que sumar a las coordenadas.
    pub(crate) fn picture(&mut self, id: u64, at: Rect, f: impl FnOnce(&mut GuiImage, f32, f32)) {
        self.picture_alive(id, at, None, f);
    }

    pub(crate) fn picture_alive(&mut self, id: u64, at: Rect, alive: Option<&Arc<crate::shape::ShapeSpec>>, f: impl FnOnce(&mut GuiImage, f32, f32)) {
        if at.2 <= 0 || at.3 <= 0 { return; }
        if self.rec.is_none() {
            let mut img = GuiImage { width: self.width, height: self.height, pixels: std::mem::take(&mut self.pixels), nine_patch: false, shape: None };
            f(&mut img, 0.0, 0.0);
            self.pixels = img.pixels;
            return;
        }
        let tex = cached(key(&(id, at.2, at.3)), alive, || {
            let mut img = GuiImage::new(at.2 as usize, at.3 as usize, 0);
            f(&mut img, -at.0 as f32, -at.1 as f32);
            (img.width, img.height, Texels::Color(img.pixels))
        });
        let all = (0, 0, self.width as i32, self.height as i32);
        self.rec_image(tex, all, at);
    }

    pub(crate) fn shape_texture(&self, id: u64, shape: &Arc<crate::shape::ShapeSpec>, (w, h): (i32, i32)) -> Arc<Texture> {
        cached(id, Some(shape), || {
            let mut img = GuiImage::new(w as usize, h as usize, 0);
            shape.draw(&mut img, (0, 0, w, h), (0.0, 0.0, w as f32, h as f32));
            (img.width, img.height, Texels::Color(img.pixels))
        })
    }

    /// `GuiImage::blit` sin formas vectoriales: `img` en `at`.
    pub(crate) fn rec_blit(&mut self, img: &GuiImage, clip: Rect, at: Rect) {
        let same = !img.nine_patch && (img.width as i32, img.height as i32) == (at.2, at.3);
        if !cross(meet(corners(clip), corners(at)), corners((0, 0, self.width as i32, self.height as i32))) { return; }
        if same { return self.rec_image(texture(img), clip, at); }
        if (img.width, img.height) == (1, 1) {
            return self.rec_fill(meet(corners(at), corners(clip)), img.pixels[0]);
        }
        let tex = cached(key(&(image_key(img), at.2, at.3)), None, || {
            // Franjas de un color por fila o columna: basta una.
            let rows = !img.nine_patch && img.pixels.chunks_exact(img.width).all(|r| r.iter().all(|p| *p == r[0]));
            let cols = !img.nine_patch && img.pixels.chunks_exact(img.width).all(|r| r == &img.pixels[..img.width]);
            let (w, h) = (if rows { 1 } else { at.2 }, if cols { 1 } else { at.3 });
            let mut out = Framebuffer::new(w as usize, h as usize, 0);
            img.blit(&mut out, (0, 0, w, h), 0, 0, w, h);
            (w as usize, h as usize, Texels::Color(out.pixels))
        });
        self.rec_image(tex, clip, at);
    }

    /// Recorta lo siguiente a un rectángulo de esquinas redondas; devuelve el
    /// recorte anterior y si hizo falta una capa.
    pub(crate) fn push_round(&mut self, r: Box4, rad: f32) -> Option<(Option<(Box4, f32)>, bool)> {
        let rec = self.rec.as_mut()?;
        rec.flush();
        let before = rec.round;
        // Dentro de otro recorte que también lo toca, se dibuja aparte.
        let cut = before.is_some_and(|(b, q)| {
            let k = q * 0.3;
            r[0] < b[0] + k || r[1] < b[1] + k || r[2] > b[2] - k || r[3] > b[3] - k
        });
        if cut { rec.begin(); }
        rec.round = Some((r, rad));
        Some((before, cut))
    }

    pub(crate) fn pop_round(&mut self, (before, cut): (Option<(Box4, f32)>, bool)) {
        let Some(rec) = &mut self.rec else { return };
        rec.flush();
        if cut { let full = rec.scene.full(); rec.end(SAME, full, full, 1.0); }
        rec.round = before;
    }

    /// Una imagen o máscara en cualquier sitio, a cualquier escala.
    fn rec_quad(&mut self, kind: u32, tex: &Arc<Texture>, clip: Box4, dst: Box4, color: u32, opacity: f32) {
        let Some(rec) = &mut self.rec else { return };
        let op = Op {
            kind, tex: tex.id, color, solid: (kind == IMAGE && tex.opaque) as u32, dst, clip,
            src: [0.0, 0.0, tex.width as f32, tex.height as f32], data: [0.0, 0.0, opacity, 0.0], ..Default::default()
        };
        if !cross(op.area(), rec.scene.full()) { return; }
        rec.scene.textures.insert(tex.id, tex.clone());
        rec.emit(op);
    }

    pub(crate) fn rec_mask_at(&mut self, tex: &Arc<Texture>, clip: Box4, dst: Box4, color: u32) { self.rec_quad(MASK, tex, clip, dst, color, 1.0) }

    /// Lo que ve la cámara, en `dst`. `m` lleva de su esquina a la imagen
    /// (0 a 1); `frame` cambia con cada imagen nueva.
    pub(crate) fn camera(&mut self, frame: u32, m: [f32; 6], dst: Rect, clip: Rect) {
        let clip = live_area(m, dst, clip);
        if clip.2 <= 0 || clip.3 <= 0 { return; }
        match &mut self.rec {
            Some(rec) => rec.emit(Op { kind: CAMERA, tex: frame, dst: corners(dst), clip: corners(clip), src: [m[0], m[1], m[2], m[3]], data: [m[4], m[5], 1.0, 0.0], ..Default::default() }),
            None => crate::gui::fill_clipped(self, clip, dst.0, dst.1, dst.2, dst.3, 0xff00_0000),
        }
    }

    /// Lo que anotó el lienzo de una vista, con su esquina en (x, y).
    pub(crate) fn embed(&mut self, canvas: &Framebuffer, clip: Rect, x: i32, y: i32) {
        let (Some(rec), Some(scene)) = (&mut self.rec, canvas.scene()) else { return };
        rec.scene.textures.extend(scene.textures.iter().map(|(k, t)| (*k, t.clone())));
        for op in &scene.ops {
            let mut op = *op;
            op.shift(x as f32, y as f32);
            op.within(corners(clip));
            rec.emit(op);
        }
    }

    pub(crate) fn begin_layer(&mut self) { if let Some(r) = &mut self.rec { r.begin(); } }

    pub(crate) fn end_layer(&mut self, inverse: [f32; 6], bounds: Rect, clip: Rect, opacity: f32) {
        if let Some(r) = &mut self.rec { r.end(inverse, corners(bounds), corners(clip), opacity); }
    }

    /// `other`, entera, como una capa movida `(dx, dy)`.
    pub(crate) fn place(&mut self, other: &Framebuffer, (dx, dy): (f32, f32), opacity: f32) {
        let Some(rec) = &mut self.rec else { return };
        let full = rec.scene.full();
        let slot = match other.scene() {
            Some(scene) => rec.scene.import(scene),
            None => {
                // Un fotograma que pintó la CPU, tal cual.
                let tex = texture(&GuiImage { width: other.width, height: other.height, pixels: other.pixels.clone(), nine_patch: false, shape: None });
                let op = Op { kind: IMAGE, tex: tex.id, dst: full, clip: full, src: full, data: [0.0, 0.0, 1.0, 0.0], ..Default::default() };
                rec.scene.textures.insert(tex.id, tex);
                rec.scene.add_layer(vec![op])
            }
        };
        rec.layer(slot, [1.0, 0.0, 0.0, 1.0, -dx, -dy], [full[0] + dx, full[1] + dy, full[2] + dx, full[3] + dy], full, opacity);
    }

    /// `slide_over`: lo anterior, a oscuras, asoma por donde aún no llega esto.
    pub(crate) fn rec_slide(&mut self, prev: &Framebuffer, shift: i32, dim: f32) {
        self.settle();
        let mut out = Framebuffer { width: self.width, height: self.height, pixels: Vec::new(), rec: Some(Box::new(Recorder::new(self.width, self.height))) };
        out.place(prev, (0.0, 0.0), 1.0);
        let full = [0.0, 0.0, self.width as f32, self.height as f32];
        out.rec_fill(full, ((dim.clamp(0.0, 1.0) * 255.0) as u32) << 24);
        out.place(self, (shift as f32, 0.0), 1.0);
        *self = out;
    }

    /// `fade_from`: esto aparece sobre lo anterior con opacidad `e`.
    pub(crate) fn rec_fade(&mut self, prev: &Framebuffer, e: f32) {
        self.settle();
        let mut out = Framebuffer { width: self.width, height: self.height, pixels: Vec::new(), rec: Some(Box::new(Recorder::new(self.width, self.height))) };
        out.place(prev, (0.0, 0.0), 1.0);
        out.place(self, (0.0, 0.0), e);
        *self = out;
    }

    pub(crate) fn settle(&mut self) { if let Some(r) = &mut self.rec { r.settle(); } }

    /// Esta pantalla, desenfocada y con `light` de luz, en una capa: se
    /// reduce a la octava parte, se difumina allí y se vuelve a ampliar.
    pub(crate) fn rec_blurred(&mut self, base: &Framebuffer, sigma: f32, light: f32, opacity: f32) {
        let (Some(rec), Some(scene)) = (&mut self.rec, base.scene()) else { return };
        // Margen alrededor de la imagen pequeña, con el borde repetido.
        const M: f32 = 16.0;
        let full = rec.scene.full();
        let tap = |tex: u32, m: [f32; 6], opacity: f32| Op {
            kind: LAYER, tex, dst: full, clip: full, src: [m[0], m[1], m[2], m[3]], data: [m[4], m[5], opacity, 0.0], solid: 1, ..Default::default()
        };
        let mut at = rec.scene.import(scene);
        at = rec.scene.add_layer(vec![tap(at, [2.0, 0.0, 0.0, 2.0, -2.0 * M, -2.0 * M], 1.0)]);
        for _ in 0..2 { at = rec.scene.add_layer(vec![tap(at, [2.0, 0.0, 0.0, 2.0, -M, -M], 1.0)]); }
        let s = (sigma / 8.0).max(0.5);
        let n = (s * 2.5).ceil() as i32;
        for (x, y) in [(1.0, 0.0), (0.0, 1.0)] {
            let mut sum = 0.0;
            let ops = (-n..=n).map(|i| {
                let k = (-(i * i) as f32 / (2.0 * s * s)).exp();
                sum += k;
                tap(at, [1.0, 0.0, 0.0, 1.0, x * i as f32, y * i as f32], k / sum)
            }).collect();
            at = rec.scene.add_layer(ops);
        }
        let dark = (((1.0 - light) * 255.0 + 0.5) as u32) << 24;
        let up = tap(at, [0.125, 0.0, 0.0, 0.125, M, M], 1.0);
        at = rec.scene.add_layer(vec![up, Op { kind: FILL, color: dark, dst: full, clip: full, ..Default::default() }]);
        rec.emit(tap(at, SAME, opacity));
    }
}

thread_local! {
    /// Lienzos de vistas que se están anotando; el último es el que dibuja.
    static CANVASES: std::cell::RefCell<Vec<Framebuffer>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Los ya terminados de este fotograma, por vista.
    static VIEWS: std::cell::RefCell<HashMap<u32, Framebuffer>> = std::cell::RefCell::new(HashMap::new());
}

/// Empieza a anotar un lienzo: su imagen va sin píxeles mientras tanto.
pub(crate) fn open_canvas(width: usize, height: usize) { CANVASES.with_borrow_mut(|c| c.push(Framebuffer::screen(width, height, 0))); }

/// Termina el lienzo abierto. Vacío si lo acabó pintando la CPU.
pub(crate) fn close_canvas(view: u32, img: &GuiImage) {
    let Some(mut fb) = CANVASES.with_borrow_mut(|c| c.pop()) else { return };
    if !img.pixels.is_empty() { return; }
    fb.settle();
    if fb.scene().is_some_and(|s| !s.ops.is_empty()) { VIEWS.with_borrow_mut(|v| v.insert(view, fb)); }
}

pub(crate) fn clear_views() { VIEWS.with_borrow_mut(|v| v.clear()); }

/// Pone en `fb` lo que anotó una vista; `false` si no anotó nada.
pub(crate) fn embed_view(fb: &mut Framebuffer, view: u32, clip: Rect, x: i32, y: i32) {
    VIEWS.with_borrow(|v| if let Some(c) = v.get(&view) { fb.embed(c, clip, x, y); });
}

/// ¿Esta imagen es un lienzo que se está anotando?
pub(crate) fn is_canvas(img: &GuiImage) -> bool {
    img.pixels.is_empty() && img.width * img.height > 0 && img.shape.is_none()
        && CANVASES.with_borrow(|c| c.last().is_some_and(|c| (c.width, c.height) == (img.width, img.height)))
}

/// Con el lienzo de `img`, si se anota.
pub(crate) fn on_canvas<T>(img: &GuiImage, f: impl FnOnce(&mut Framebuffer) -> T) -> Option<T> {
    if !is_canvas(img) { return None; }
    // Fuera de la lista mientras tanto: `f` puede pintar otras imágenes.
    let mut fb = CANVASES.with_borrow_mut(|c| c.pop())?;
    let out = f(&mut fb);
    CANVASES.with_borrow_mut(|c| c.push(fb));
    Some(out)
}

/// Algo que no se sabe anotar: el lienzo pasa a tener píxeles de verdad.
pub(crate) fn give_up(img: &mut GuiImage) {
    let Some(px) = on_canvas(img, |fb| {
        fb.settle();
        let s = fb.scene().expect("lienzo anotado");
        s.raster_ops(&s.ops, &[], [0; 4]).into_iter().map(|p| {
            let a = p[3] as u32;
            if a == 0 { return 0; }
            let un = |v: u8| ((v as u32 * 255 + a / 2) / a).min(255);
            a << 24 | un(p[0]) << 16 | un(p[1]) << 8 | un(p[2])
        }).collect::<Vec<u32>>()
    }) else { return };
    img.pixels = px;
}

use crate::gui::{Canvas2D, ClipRegion, Matrix2D, PaintData, PaintStyle, PorterDuffMode, Pt, ShaderKind, StrokeCap};

fn plain(p: &PaintData) -> bool {
    matches!(p.mode(), PorterDuffMode::SrcOver) && p.mask_filter.is_none() && p.shader.is_none() && p.path_effect.is_none()
}

fn clip_box(clip: &ClipRegion) -> Option<Box4> { clip.as_rect().map(|(l, t, r, b)| [l.max(-1e6), t.max(-1e6), r.min(1e6), b.min(1e6)]) }

/// Un rectángulo, óvalo o rectángulo redondo liso; `false` si no es el caso.
/// `radius` va en unidades del usuario; negativo, un óvalo.
pub(crate) fn canvas_round(img: &GuiImage, state: &Canvas2D, r: (f32, f32, f32, f32), radius: (f32, f32), paint: &PaintData) -> bool {
    if !is_canvas(img) || !plain(paint) { return false; }
    let m = state.matrix;
    let Some(clip) = clip_box(&state.clip) else { return false };
    if m.b != 0.0 || m.c != 0.0 || m.a <= 0.0 || m.d <= 0.0 { return false; }
    let (p, q) = (m.map(r.0.min(r.2), r.1.min(r.3)), m.map(r.0.max(r.2), r.1.max(r.3)));
    let b = [p.0, p.1, q.0, q.1];
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let color = paint.shade(0.0, 0.0);
    let clip_i = |c: Box4| (c[0].round() as i32, c[1].round() as i32, (c[2].round() - c[0].round()) as i32, (c[3].round() - c[1].round()) as i32);
    let circle = radius.0 < 0.0;
    if circle && (w - h).abs() > 0.02 { return false; }
    let rad = if circle { w / 2.0 } else { radius.0 * m.a };
    if !circle && (rad - radius.1 * m.d).abs() > 0.02 { return false; }
    match paint.style {
        PaintStyle::Fill => {
            on_canvas(img, |fb| {
                let whole = b.iter().all(|v| (v - v.round()).abs() < 0.01);
                if rad <= 0.0 && (whole || !paint.anti_alias) {
                    fb.rec_fill(meet(b.map(f32::round), clip), color);
                } else {
                    fb.rec_round(clip_i(clip), (b[0], b[1], b[2], b[3]), rad, color);
                }
            });
            true
        }
        PaintStyle::Stroke if circle && (m.a - m.d).abs() < 1e-3 => {
            let width = (paint.stroke_width * m.a).max(1.0);
            on_canvas(img, |fb| fb.rec_ring(clip_i(clip), (b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0, rad, width, color));
            true
        }
        _ => false,
    }
}

pub(crate) fn canvas_line(img: &GuiImage, state: &Canvas2D, a: Pt, b: Pt, paint: &PaintData) -> bool {
    if !is_canvas(img) || !plain(paint) || !matches!(paint.stroke_cap, StrokeCap::Round) { return false; }
    let m = state.matrix;
    let Some(c) = clip_box(&state.clip) else { return false };
    if (m.a - m.d).abs() > 1e-3 || (m.b + m.c).abs() > 1e-3 { return false; }
    let clip = (c[0].round() as i32, c[1].round() as i32, (c[2] - c[0]).round() as i32, (c[3] - c[1]).round() as i32);
    on_canvas(img, |fb| fb.rec_line(clip, m.map(a.0, a.1), m.map(b.0, b.1), (paint.stroke_width * m.avg_scale()).max(1.0), paint.shade(0.0, 0.0)));
    true
}

/// Relleno de polígonos (en píxeles) hecho por `raster` en una imagen del
/// tamaño justo, una vez por forma. Con un color liso es solo una máscara.
pub(crate) fn canvas_fill(
    img: &GuiImage, clip: &ClipRegion, polys: &[Vec<Pt>], rule: u32, paint: &PaintData, inv: Option<Matrix2D>,
    raster: impl FnOnce(&mut GuiImage, &ClipRegion, &[Vec<Pt>], &PaintData, Option<Matrix2D>),
) {
    let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in polys.iter().flatten() { (l, t, r, b) = (l.min(p.0), t.min(p.1), r.max(p.0), b.max(p.1)); }
    let bake = clip_box(clip).is_none();
    let all = [0.0, 0.0, img.width as f32, img.height as f32];
    // Reglas inversas: rellenan todo lo de fuera.
    if rule > 1 { [l, t, r, b] = all; }
    let limit = clip.bounds().map_or(all, |(l, t, r, b)| meet(all, [l, t, r, b]));
    // Lo que asoma de la pantalla se recorta solo si es enorme: así una forma
    // que se desliza sigue siendo la misma.
    let blur = if paint.mask_filter.is_some() { 64.0 } else { 0.0 };
    let mut area = [l - blur, t - blur, r + blur, b + blur];
    if !cross(area, limit) && !(r - l < 1.0 || b - t < 1.0) { return; }
    if (r - l) > 2.0 * all[2] || (b - t) > 2.0 * all[3] || bake { area = meet([area[0] - 1.0, area[1] - 1.0, area[2] + 1.0, area[3] + 1.0], limit); }
    let (x, y) = (area[0].floor() - 1.0, area[1].floor() - 1.0);
    let (w, h) = ((area[2].ceil() + 1.0 - x) as i32, (area[3].ceil() + 1.0 - y) as i32);
    if w <= 2 || h <= 2 || w > 8192 || h > 8192 { return; }
    let quarter = |v: f32| (v * 16.0).round() / 16.0;
    let near: Vec<Vec<Pt>> = polys.iter().map(|p| p.iter().map(|p| (quarter(p.0 - x), quarter(p.1 - y))).collect()).collect();
    let solid = paint.shader.is_none() && paint.mask_filter.is_none();
    let color = paint.shade(0.0, 0.0);
    let mut own = ClipRegion::default();
    if bake {
        own = clip.clone();
        for part in &mut own.parts { for sub in &mut part.0 { for p in &mut sub.0 { *p = (p.0 - x, p.1 - y); } } }
    }
    let inv = inv.map(|m| m.multiply(Matrix2D::translate(x, y)));
    let bits: Vec<Vec<(u32, u32)>> = near.iter().map(|p| p.iter().map(|p| (p.0.to_bits(), p.1.to_bits())).collect()).collect();
    let mut brush = PaintData { path_effect: None, ..paint.clone() };
    let id = if solid {
        brush = PaintData { color: 0xffff_ffff, color_filter: None, ..brush };
        key(&("forma", &bits, w, h, rule, paint.anti_alias, format!("{:?}", own.parts)))
    } else if matches!(&paint.shader, Some(s) if matches!(s.kind, ShaderKind::Bitmap { .. } | ShaderKind::Compose { .. })) {
        let image = match &paint.shader { Some(s) => match &s.kind { ShaderKind::Bitmap { image, .. } => image_key(image), _ => 0 }, None => 0 };
        static ONCE: AtomicU32 = AtomicU32::new(0);
        key(&("única", image, ONCE.fetch_add(1, Ordering::Relaxed)))
    } else {
        key(&("pintura", &bits, w, h, rule, format!("{:?}{:?}{:?}", brush, own.parts, inv.map(|m| m.values()))))
    };
    let tex = cached(id, None, || {
        let mut small = GuiImage::new(w as usize, h as usize, 0);
        raster(&mut small, &own, &near, &brush, inv);
        let texels = if solid { Texels::Mask(small.pixels.iter().map(|p| (p >> 24) as u8).collect()) } else { Texels::Color(small.pixels) };
        (w as usize, h as usize, texels)
    });
    let clip = if bake { all } else { clip_box(clip).map_or(all, |c| meet(c, all)) };
    on_canvas(img, |fb| fb.rec_quad(if solid { MASK } else { IMAGE }, &tex, clip, [x, y, x + w as f32, y + h as f32], color, 1.0));
}

/// Una imagen con una matriz sin giro; `false` si no se puede.
pub(crate) fn canvas_image(img: &GuiImage, state: &Canvas2D, src: &GuiImage, total: Matrix2D, paint: &PaintData) -> bool {
    let Some(clip) = clip_box(&state.clip) else { return false };
    if !matches!(paint.mode(), PorterDuffMode::SrcOver) || paint.color_filter.is_some() || src.pixels.is_empty() { return false; }
    if total.b != 0.0 || total.c != 0.0 || total.a <= 0.0 || total.d <= 0.0 { return false; }
    let (w, h) = (src.width as f32 * total.a, src.height as f32 * total.d);
    let (mut x, mut y) = (total.e, total.f);
    let same = (total.a - 1.0).abs() < 1e-3 && (total.d - 1.0).abs() < 1e-3;
    if same && !paint.filter_bitmap { (x, y) = ((x - 0.01).round(), (y - 0.01).round()); }
    let tex = if total.a < 0.6 || total.d < 0.6 {
        // Muy reducida, la GPU se saltaría píxeles: antes se hace pequeña.
        let (tw, th) = ((w.round() as usize).max(1), (h.round() as usize).max(1));
        cached(key(&("menor", image_key(src), tw, th)), None, || (tw, th, Texels::Color(src.resized(tw, th).pixels)))
    } else { texture(src) };
    on_canvas(img, |fb| fb.rec_quad(IMAGE, &tex, clip, [x, y, x + w, y + h], 0, (paint.color >> 24) as f32 / 255.0));
    true
}

/// Dibujo suelto de la CPU dentro de `b`, para lo que no tiene orden propia.
pub(crate) fn canvas_patch(img: &GuiImage, clip: &ClipRegion, b: Box4, f: impl FnOnce(&mut GuiImage, &ClipRegion, f32, f32)) {
    let all = [0.0, 0.0, img.width as f32, img.height as f32];
    let mut b = meet(b, all);
    if let Some((l, t, r, bt)) = clip.bounds() { b = meet(b, [l, t, r, bt]); }
    if empty(b) { return; }
    let (x, y) = (b[0].floor(), b[1].floor());
    let mut small = GuiImage::new((b[2].ceil() - x) as usize, (b[3].ceil() - y) as usize, 0);
    let mut own = clip.clone();
    for part in &mut own.parts { for sub in &mut part.0 { for p in &mut sub.0 { *p = (p.0 - x, p.1 - y); } } }
    f(&mut small, &own, -x, -y);
    let tex = texture(&small);
    on_canvas(img, |fb| fb.rec_quad(IMAGE, &tex, all, [x, y, x + small.width as f32, y + small.height as f32], 0, 1.0));
}

/// Lo que ya tiene el motor, para mandarle solo lo nuevo.
#[derive(Default)]
pub struct Wire { sent: HashMap<u32, u32>, frame: u32 }

impl Wire {
    /// Los mensajes de un fotograma, con las imágenes que le falten.
    pub fn frame(&mut self, scene: &Scene, out: &mut impl std::io::Write) -> std::io::Result<()> {
        self.frame += 1;
        let mut send = |kind: u32, parts: &[&[u8]]| -> std::io::Result<()> {
            out.write_all(&kind.to_le_bytes())?;
            out.write_all(&(parts.iter().map(|p| p.len()).sum::<usize>() as u32).to_le_bytes())?;
            parts.iter().try_for_each(|p| out.write_all(p))
        };
        let words = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        let mut used: Vec<u32> = scene.layers.iter().flat_map(|l| &l.ops).chain(&scene.ops)
            .filter(|o| matches!(o.kind, IMAGE | MASK)).map(|o| o.tex).collect();
        used.sort_unstable();
        used.dedup();
        for id in used {
            if self.sent.insert(id, self.frame).is_some() { continue; }
            let Some(t) = scene.textures.get(&id) else { continue };
            let (format, data): (u32, &[u8]) = match &t.texels {
                // SAFETY: palabras de 32 bits vistas como bytes.
                Texels::Color(p) => (0, unsafe { std::slice::from_raw_parts(p.as_ptr().cast(), p.len() * 4) }),
                Texels::Mask(m) => (1, m),
            };
            send(1, &[&words(&[id, t.width as u32, t.height as u32, format]), data])?;
        }
        if self.frame % 64 == 0 {
            let old: Vec<u32> = self.sent.iter().filter(|(_, f)| self.frame - **f > 300).map(|(id, _)| *id).collect();
            for id in old { self.sent.remove(&id); send(2, &[&words(&[id])])?; }
        }
        let mut body = words(&[self.frame, scene.layers.len() as u32]);
        for l in &scene.layers {
            body.extend(l.key.to_le_bytes());
            body.extend((l.ops.len() as u32).to_le_bytes());
            body.extend(bytes(&l.ops));
        }
        body.extend((scene.ops.len() as u32).to_le_bytes());
        send(3, &[&body, bytes(&scene.ops)])
    }
}

/// La parte de `clip` con imagen en directo. La app la coloca dentro de la
/// vista; donde no llega se ve lo de detrás, no su borde estirado.
fn live_area(m: [f32; 6], dst: Rect, clip: Rect) -> Rect {
    let m = crate::gui::Matrix2D { a: m[0], b: m[1], c: m[2], d: m[3], e: m[4], f: m[5] };
    let Some(back) = m.invert() else { return (0, 0, 0, 0) };
    let (l, t, r, b) = back.map_rect_bounds(0.0, 0.0, 1.0, 1.0);
    let edge = |v: f32| v.round().clamp(-1e6, 1e6) as i32;
    let (l, t) = (clip.0.max(dst.0 + edge(l)), clip.1.max(dst.1 + edge(t)));
    let r = clip.0.saturating_add(clip.2).min(dst.0 + edge(r));
    let b = clip.1.saturating_add(clip.3).min(dst.1 + edge(b));
    (l, t, (r - l).max(0), (b - t).max(0))
}

#[cfg(test)]
mod tests {
    /// La cámara trasera del M11: 4:3 girada en una vista de 720x1408.
    #[test]
    fn la_imagen_en_directo_no_estira_sus_bordes() {
        // Imagen en (0, 197, 720, 971), girada 90 grados.
        let m = [0.0, -1.0 / 720.0, 1.0 / 971.0, 0.0, -197.0 / 971.0, 1.0];
        let view = (0, 56, 720, 1408);
        assert_eq!(super::live_area(m, view, (0, 0, 720, 1560)), (0, 253, 720, 971));
        assert_eq!(super::live_area(m, view, (100, 300, 50, 50)), (100, 300, 50, 50));
        assert_eq!(super::live_area(m, view, (0, 56, 720, 100)).3, 0);
        assert_eq!(super::live_area([0.0; 6], view, view), (0, 0, 0, 0));
    }

    use super::*;
    use crate::gui::*;

    /// Dibuja lo mismo por los dos caminos y mira cuánto se separan.
    fn both(limit: u32, draw: impl Fn(&mut Framebuffer)) {
        let mut cpu = Framebuffer::new(120, 90, 0xff20_4060);
        draw(&mut cpu);
        set_recording(true);
        let mut rec = Framebuffer::screen(120, 90, 0xff20_4060);
        draw(&mut rec);
        set_recording(false);
        rec.seal();
        assert!(rec.pixels.is_empty());
        for (i, (a, b)) in cpu.pixels.iter().zip(rec.argb().iter()).enumerate() {
            let far = [0, 8, 16].map(|s| (a >> s & 255).abs_diff(b >> s & 255)).into_iter().max().unwrap();
            assert!(far <= limit, "({}, {}): {a:08x} {b:08x}", i % 120, i / 120);
        }
    }

    #[test]
    fn records_the_same_picture_it_paints() {
        let icon = GuiImage { width: 9, height: 7, pixels: (0..63u32).map(|i| (i * 4) << 24 | i * 0x03_0509 & 0xff_ffff).collect(), nine_patch: false, shape: None };
        let full = (0, 0, 120, 90);
        both(2, |fb| {
            fb.fill_rect(-5, 3, 40, 20, 0x80ff_0000);
            icon.blit(fb, (0, 0, 60, 60), 4, 5, 9, 7);
            icon.blit(fb, full, 30, 30, 27, 21);
            fb.blend_pixel(3, 3, 0xffff_ffff);
            fb.blend_pixel(3, 3, 0x8000_0000);
            fb.fill_rect(2, 2, 3, 3, 0x4000_ff00);
            draw_vector(fb, &[("M2,2L20,4L10,20Z", 0xffee_cc00)], 24.0, 24.0, (70.3, 40.6, 24.0, 24.0), false);
        });
        both(3, |fb| {
            fill_round(fb, (10, 10, 60, 40), 12, 0xc0ff_ffff);
            crate::material::shadow(fb, (0, 0, 120, 70), (30.0, 40.0, 90.0, 60.0), 8.0, 6.0);
        });
    }

    #[test]
    fn keeps_every_layer_apart() {
        set_recording(true);
        let mut a = Framebuffer::screen(20, 10, 0xffff_0000);
        a.seal();
        let mut b = Framebuffer::screen(20, 10, 0xff00_00ff);
        b.rec_slide(&a, 5, 0.5);
        b.seal();
        let mut c = Framebuffer::screen(20, 10, 0xff00_ff00);
        c.rec_fade(&b, 0.25);
        c.seal();
        set_recording(false);
        let (b, c) = (b.argb(), c.argb());
        assert_eq!((b[2] >> 16 & 255, b[8]), (128, 0xff00_00ff));
        let near = |p: u32, q: u32| [0, 8, 16].iter().all(|s| (p >> s & 255).abs_diff(q >> s & 255) <= 2);
        assert!(near(c[2], 0xff60_4000) && near(c[8], 0xff00_40bf), "{:08x} {:08x}", c[2], c[8]);
    }

    #[test]
    fn sends_each_image_once() {
        set_recording(true);
        let icon = GuiImage::new(3, 2, 0xff12_3456);
        let mut fb = Framebuffer::screen(10, 10, 0);
        icon.blit(&mut fb, (0, 0, 10, 10), 1, 1, 3, 2);
        icon.blit(&mut fb, (0, 0, 10, 10), 5, 5, 3, 2);
        fb.seal();
        set_recording(false);
        let (mut wire, mut first, mut second) = (Wire::default(), Vec::new(), Vec::new());
        wire.frame(fb.scene().unwrap(), &mut first).unwrap();
        wire.frame(fb.scene().unwrap(), &mut second).unwrap();
        assert_eq!(std::mem::size_of::<Op>(), 112);
        assert_eq!(second.len(), 8 + 12 + 2 * 112);
        assert_eq!(first.len(), second.len() + 8 + 16 + 3 * 2 * 4);
    }
}
