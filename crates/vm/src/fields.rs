//! Campos de los objetos y nombres de clase, sin copiar textos.
//!
//! Cada objeto guarda sus valores en un vector y apunta a una *forma*
//! compartida (qué campo va en cada hueco). El intérprete recuerda el hueco
//! por instrucción y lee el campo directamente, sin buscar por nombre. Las
//! formas y los nombres son únicos y viven siempre: comparar es comparar
//! punteros.

use crate::object::{FieldKey, FxMap};
use std::borrow::Borrow;
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex, OnceLock, RwLock};

/// Nombre de clase único: se copia gratis y se compara por puntero.
#[derive(Clone, Copy, Eq)]
pub struct ClassName(&'static str);

static NAMES: LazyLock<RwLock<FxMap<&'static str, ()>>> = LazyLock::new(Default::default);

impl ClassName {
    pub fn new(name: &str) -> ClassName {
        if let Some((n, _)) = NAMES.read().unwrap().get_key_value(name) { return ClassName(n); }
        let mut names = NAMES.write().unwrap();
        if let Some((n, _)) = names.get_key_value(name) { return ClassName(n); }
        let n: &'static str = Box::leak(name.into());
        names.insert(n, ());
        ClassName(n)
    }
    #[inline]
    pub fn as_str(&self) -> &'static str { self.0 }
    #[inline]
    pub(crate) fn id(self) -> usize { self.0.as_ptr() as usize }
}
impl Default for ClassName { fn default() -> ClassName { ClassName::new("") } }
impl PartialEq for ClassName {
    #[inline]
    fn eq(&self, o: &ClassName) -> bool { std::ptr::eq(self.0, o.0) }
}
impl std::ops::Deref for ClassName { type Target = str; #[inline] fn deref(&self) -> &str { self.0 } }
impl AsRef<str> for ClassName { fn as_ref(&self) -> &str { self.0 } }
impl From<&str> for ClassName { fn from(s: &str) -> ClassName { ClassName::new(s) } }
impl From<&String> for ClassName { fn from(s: &String) -> ClassName { ClassName::new(s) } }
impl From<String> for ClassName { fn from(s: String) -> ClassName { ClassName::new(&s) } }
impl From<ClassName> for String { fn from(s: ClassName) -> String { s.0.to_string() } }
impl PartialEq<str> for ClassName { fn eq(&self, o: &str) -> bool { self.0 == o } }
impl PartialEq<&str> for ClassName { fn eq(&self, o: &&str) -> bool { self.0 == *o } }
impl PartialEq<String> for ClassName { fn eq(&self, o: &String) -> bool { self.0 == o } }
impl std::fmt::Display for ClassName { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.pad(self.0) } }
impl std::fmt::Debug for ClassName { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{:?}", self.0) } }

static KEYS: LazyLock<Mutex<FxMap<&'static FieldKey, ()>>> = LazyLock::new(Default::default);

fn intern_key(key: &FieldKey) -> &'static FieldKey {
    let mut keys = KEYS.lock().unwrap();
    if let Some((k, _)) = keys.get_key_value(key) { return k; }
    let k: &'static FieldKey = Box::leak(Box::new(key.clone()));
    keys.insert(k, ());
    k
}

/// Qué campo va en cada hueco.
pub(crate) struct Shape {
    keys: Vec<&'static FieldKey>,
    index: OnceLock<FxMap<&'static FieldKey, u32>>,
    /// Forma que resulta de añadir un campo.
    next: Mutex<Vec<(&'static FieldKey, &'static Shape)>>,
}

/// A partir de aquí los campos van a la tabla aparte: los objetos usados
/// como diccionario no deben crear formas sin fin.
const MAX_SLOTS: usize = 512;
const MAX_NEXT: usize = 64;

impl Shape {
    fn empty() -> &'static Shape {
        static EMPTY: OnceLock<&'static Shape> = OnceLock::new();
        EMPTY.get_or_init(|| Shape::leak(Vec::new()))
    }
    fn leak(keys: Vec<&'static FieldKey>) -> &'static Shape {
        Box::leak(Box::new(Shape { keys, index: OnceLock::new(), next: Mutex::new(Vec::new()) }))
    }
    #[inline]
    pub(crate) fn id(&'static self) -> usize { self as *const Shape as usize }

    pub(crate) fn slot(&self, key: &FieldKey) -> Option<usize> {
        if self.keys.len() <= 4 {
            return self.keys.iter().position(|k| k.1 == key.1 && k.0 == key.0 && k.2 == key.2);
        }
        let index = self.index.get_or_init(|| self.keys.iter().enumerate().map(|(i, k)| (*k, i as u32)).collect());
        index.get(key).map(|i| *i as usize)
    }

    /// Huecos con ese nombre y tipo, los declare quien los declare.
    pub(crate) fn slots_like(&self, name: &str, ty: &str) -> Vec<usize> {
        self.keys.iter().enumerate().filter(|(_, k)| k.1 == name && k.2 == ty).map(|(i, _)| i).collect()
    }

    fn with(&'static self, key: &FieldKey) -> Option<&'static Shape> {
        // "sparse:12", "textwatcher:7": nombres hechos sobre la marcha.
        if self.keys.len() >= MAX_SLOTS || key.1.contains(':') { return None; }
        let mut next = self.next.lock().unwrap();
        if let Some((_, s)) = next.iter().find(|(k, _)| **k == *key) { return Some(s); }
        if next.len() >= MAX_NEXT && !self.keys.is_empty() { return None; }
        let key = intern_key(key);
        let mut keys = Vec::with_capacity(self.keys.len() + 1);
        keys.extend_from_slice(&self.keys);
        keys.push(key);
        let s = Shape::leak(keys);
        next.push((key, s));
        Some(s)
    }

    /// Forma de una clase con todos sus campos declarados.
    pub(crate) fn of_fields(fields: impl Iterator<Item = FieldKey>) -> &'static Shape {
        static SHAPES: LazyLock<Mutex<FxMap<Vec<usize>, &'static Shape>>> = LazyLock::new(Default::default);
        let keys: Vec<&'static FieldKey> = fields.take(MAX_SLOTS / 2).map(|k| intern_key(&k)).collect();
        if keys.is_empty() { return Shape::empty(); }
        let id = keys.iter().map(|k| *k as *const FieldKey as usize).collect();
        SHAPES.lock().unwrap().entry(id).or_insert_with(|| Shape::leak(keys))
    }
}

#[derive(Clone, Copy, Default)]
struct Slot { value: u32, set: u32 }

/// Campos de un objeto, con la interfaz de un HashMap. Un campo declarado
/// que nadie ha escrito no aparece: se lee como 0, su valor en Java.
#[derive(Clone)]
pub struct FieldMap {
    shape: &'static Shape,
    slots: Vec<Slot>,
    extra: Option<Box<FxMap<FieldKey, u32>>>,
}

impl Default for FieldMap {
    fn default() -> FieldMap { FieldMap { shape: Shape::empty(), slots: Vec::new(), extra: None } }
}

impl FieldMap {
    pub(crate) fn with_shape(shape: &'static Shape) -> FieldMap {
        FieldMap { shape, slots: vec![Slot::default(); shape.keys.len()], extra: None }
    }
    #[inline]
    pub(crate) fn shape(&self) -> &'static Shape { self.shape }
    /// Todos sus campos están en la forma.
    #[inline]
    pub(crate) fn plain(&self) -> bool { self.extra.is_none() }
    /// Valor de un hueco, si se ha escrito.
    #[inline]
    pub(crate) fn at(&self, slot: usize) -> Option<u32> {
        self.slots.get(slot).filter(|s| s.set != 0).map(|s| s.value)
    }
    #[inline]
    pub(crate) fn put_at(&mut self, slot: usize, value: u32) {
        if let Some(s) = self.slots.get_mut(slot) { *s = Slot { value, set: 1 }; }
    }

    pub fn get(&self, key: &FieldKey) -> Option<&u32> {
        if let Some(s) = self.shape.slot(key).and_then(|i| self.slots.get(i)).filter(|s| s.set != 0) { return Some(&s.value); }
        self.extra.as_ref()?.get(key)
    }
    pub fn get_mut(&mut self, key: &FieldKey) -> Option<&mut u32> {
        if let Some(i) = self.shape.slot(key) {
            return self.slots.get_mut(i).filter(|s| s.set != 0).map(|s| &mut s.value);
        }
        self.extra.as_mut()?.get_mut(key)
    }
    pub fn contains_key(&self, key: &FieldKey) -> bool { self.get(key).is_some() }

    pub fn insert(&mut self, key: FieldKey, value: u32) -> Option<u32> {
        if let Some(i) = self.shape.slot(&key) {
            let old = self.at(i);
            self.put_at(i, value);
            return old;
        }
        if let Some(old) = self.extra.as_mut().and_then(|e| e.get_mut(&key)) { return Some(std::mem::replace(old, value)); }
        match self.shape.with(&key) {
            Some(shape) => {
                self.shape = shape;
                self.slots.push(Slot { value, set: 1 });
                None
            }
            None => self.extra.get_or_insert_default().insert(key, value),
        }
    }
    pub fn remove(&mut self, key: &FieldKey) -> Option<u32> {
        if let Some(i) = self.shape.slot(key) {
            let old = self.at(i);
            self.slots[i] = Slot::default();
            return old;
        }
        self.extra.as_mut()?.remove(key)
    }
    pub fn clear(&mut self) {
        self.slots.fill(Slot::default());
        self.extra = None;
    }
    pub fn retain(&mut self, mut keep: impl FnMut(&FieldKey, &mut u32) -> bool) {
        for (k, s) in self.shape.keys.iter().zip(&mut self.slots) {
            if s.set != 0 && !keep(k, &mut s.value) { *s = Slot::default(); }
        }
        if let Some(e) = &mut self.extra { e.retain(|k, v| keep(k, v)); }
    }
    pub fn iter(&self) -> impl Iterator<Item = (&FieldKey, &u32)> + '_ {
        self.shape.keys.iter().zip(&self.slots).filter(|(_, s)| s.set != 0).map(|(k, s)| (*k, &s.value))
            .chain(self.extra.iter().flat_map(|e| e.iter()))
    }
    pub fn keys(&self) -> impl Iterator<Item = &FieldKey> + '_ { self.iter().map(|(k, _)| k) }
    pub fn values(&self) -> impl Iterator<Item = &u32> + '_ {
        self.slots.iter().filter(|s| s.set != 0).map(|s| &s.value).chain(self.extra.iter().flat_map(|e| e.values()))
    }
}

impl<'a> IntoIterator for &'a FieldMap {
    type Item = (&'a FieldKey, &'a u32);
    type IntoIter = Box<dyn Iterator<Item = Self::Item> + 'a>;
    fn into_iter(self) -> Self::IntoIter { Box::new(self.iter()) }
}
impl IntoIterator for FieldMap {
    type Item = (FieldKey, u32);
    type IntoIter = std::vec::IntoIter<Self::Item>;
    fn into_iter(self) -> Self::IntoIter { self.iter().map(|(k, v)| (k.clone(), *v)).collect::<Vec<_>>().into_iter() }
}
impl PartialEq for FieldMap {
    fn eq(&self, o: &FieldMap) -> bool {
        self.iter().count() == o.iter().count() && self.iter().all(|(k, v)| o.get(k) == Some(v))
    }
}
impl std::fmt::Debug for FieldMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_map().entries(self.iter()).finish() }
}

/// Campos estáticos: un mapa cuyos huecos no se mueven nunca, para que el
/// intérprete recuerde el de cada instrucción.
pub(crate) struct StaticMap<V> { index: FxMap<FieldKey, u32>, slots: Vec<Option<V>> }

impl<V> StaticMap<V> {
    pub(crate) fn len(&self) -> usize { self.index.len() }
}

impl<V> Default for StaticMap<V> { fn default() -> Self { StaticMap { index: Default::default(), slots: Vec::new() } } }

impl<V: Copy> StaticMap<V> {
    pub(crate) fn slot(&mut self, key: FieldKey) -> usize {
        let slots = &mut self.slots;
        *self.index.entry(key).or_insert_with(|| { slots.push(None); slots.len() as u32 - 1 }) as usize
    }
    #[inline]
    pub(crate) fn at(&self, slot: usize) -> Option<V> { self.slots.get(slot).copied().flatten() }
    #[inline]
    pub(crate) fn put_at(&mut self, slot: usize, v: V) { if let Some(s) = self.slots.get_mut(slot) { *s = Some(v); } }

    pub(crate) fn get<Q: Hash + Eq + ?Sized>(&self, key: &Q) -> Option<&V> where FieldKey: Borrow<Q> {
        self.slots[*self.index.get(key)? as usize].as_ref()
    }
    pub(crate) fn contains_key(&self, key: &FieldKey) -> bool { self.get(key).is_some() }
    pub(crate) fn insert(&mut self, key: FieldKey, v: V) -> Option<V> {
        let i = self.slot(key);
        self.slots[i].replace(v)
    }
    pub(crate) fn entry(&mut self, key: FieldKey) -> StaticEntry<'_, V> {
        let i = self.slot(key);
        StaticEntry(&mut self.slots[i])
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&FieldKey, &V)> + '_ {
        self.index.iter().filter_map(|(k, i)| Some((k, self.slots[*i as usize].as_ref()?)))
    }
    pub(crate) fn keys(&self) -> impl Iterator<Item = &FieldKey> + '_ { self.iter().map(|(k, _)| k) }
    pub(crate) fn values(&self) -> impl Iterator<Item = &V> + '_ { self.slots.iter().flatten() }
}

pub(crate) struct StaticEntry<'a, V>(&'a mut Option<V>);
impl<'a, V> StaticEntry<'a, V> {
    pub(crate) fn or_insert(self, v: V) -> &'a mut V { self.0.get_or_insert(v) }
}

/// Nombre de un método para las trazas; único, como los de clase.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) struct MethodName { pub class: ClassName, pub name: String, pub signature: String }

impl Hash for ClassName { fn hash<H: Hasher>(&self, h: &mut H) { self.0.hash(h) } }

impl MethodName {
    pub(crate) fn new(class: &str, name: &str, signature: &str) -> &'static MethodName {
        static METHODS: LazyLock<Mutex<FxMap<&'static MethodName, ()>>> = LazyLock::new(Default::default);
        let m = MethodName { class: class.into(), name: name.into(), signature: signature.into() };
        let mut all = METHODS.lock().unwrap();
        if let Some((k, _)) = all.get_key_value(&m) { return k; }
        let k: &'static MethodName = Box::leak(Box::new(m));
        all.insert(k, ());
        k
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn k(n: &str) -> FieldKey { ("LA;".into(), n.into(), "I".into()) }

    #[test]
    fn declared_fields_are_absent_until_written() {
        let shape = Shape::of_fields([k("a"), k("b")].into_iter());
        assert_eq!(shape.id(), Shape::of_fields([k("a"), k("b")].into_iter()).id());
        let mut m = FieldMap::with_shape(shape);
        assert_eq!((m.get(&k("a")), m.iter().count()), (None, 0));
        assert_eq!(m.insert(k("b"), 0), None);
        assert_eq!((m.get(&k("b")), m.iter().count(), m.shape().id()), (Some(&0), 1, shape.id()));
        assert_eq!(m.insert(k("b"), 7), Some(0));
        *m.get_mut(&k("b")).unwrap() += 1;
        assert_eq!(m.at(shape.slot(&k("b")).unwrap()), Some(8));
        assert_eq!((m.remove(&k("b")), m.contains_key(&k("b"))), (Some(8), false));
    }

    #[test]
    fn dynamic_names_do_not_make_shapes() {
        let mut m = FieldMap::default();
        for i in 0..1000 { m.insert(k(&format!("sparse:{i}")), i); }
        assert_eq!(m.shape().id(), Shape::empty().id());
        assert_eq!((m.get(&k("sparse:9")), m.values().count()), (Some(&9), 1000));
        for i in 0..2000 { m.insert(k(&format!("f{i}")), i); }
        assert_eq!((m.get(&k("f1999")), m.iter().count()), (Some(&1999), 3000));
        m.clear();
        assert_eq!(m.iter().count(), 0);
    }

    #[test]
    fn names_compare_by_text() {
        let (a, b) = (ClassName::new("LA;"), ClassName::from(String::from("LA;")));
        assert!(a == b && a == "LA;" && a != ClassName::new("LB;"));
    }
}
