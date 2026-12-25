//! Clases registradas por descriptor. Las del framework están construidas;
//! las de una app quedan apuntadas en su DEX y se montan al usarlas.

use crate::object::{ClassInfo, FieldInfo, FxMap, MethodInfo, MethodKind};
use asteroid_dex::{DexFile, ACC_STATIC};
use std::borrow::Borrow;
use std::hash::Hash;
use std::sync::{Arc, OnceLock};

struct Slot {
    info: OnceLock<Box<ClassInfo>>,
    interfaces: OnceLock<Vec<String>>,
    /// (DEX, índice de clase, número de DEX) para montarla.
    lazy: Option<(Arc<DexFile>, u32, u32)>,
}

impl Slot {
    fn built(info: ClassInfo) -> Slot { Slot { info: OnceLock::from(Box::new(info)), interfaces: OnceLock::new(), lazy: None } }

    fn get(&self) -> &ClassInfo {
        self.info.get_or_init(|| {
            let (dex, n, id) = self.lazy.as_ref().expect("clase sin origen");
            Box::new(build(dex, *n as usize, *id as usize))
        })
    }

    fn get_mut(&mut self) -> &mut ClassInfo {
        self.get();
        self.info.get_mut().expect("recién montada")
    }
}

/// Monta una clase desde su DEX.
pub(crate) fn build(dex: &Arc<DexFile>, n: usize, dex_id: usize) -> ClassInfo {
    let cdef = match dex.peek_class(n, true) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("DEX #{dex_id}: clase {n} dañada: {e}");
            let (descriptor, superclass) = dex.peek_class_head(n).unwrap_or_default();
            return ClassInfo { descriptor, superclass, static_fields: vec![], instance_fields: vec![], methods: vec![] };
        }
    };
    let mut info = ClassInfo {
        descriptor: cdef.class_descriptor,
        superclass: cdef.superclass,
        static_fields: Vec::new(),
        instance_fields: Vec::new(),
        methods: Vec::new(),
    };
    let Some(cd) = cdef.class_data else { return info };
    for ef in cd.static_fields.iter().chain(&cd.instance_fields) {
        let Some(f) = dex.peek_field(ef.field_index) else { continue };
        let f = FieldInfo { name: f.name, type_desc: f.field_type, access_flags: ef.access_flags };
        if ef.access_flags & ACC_STATIC != 0 { info.static_fields.push(f) } else { info.instance_fields.push(f) }
    }
    info.methods.reserve_exact(cd.direct_methods.len() + cd.virtual_methods.len());
    for em in cd.direct_methods.into_iter().chain(cd.virtual_methods) {
        let Some(m) = dex.peek_method(em.method_index) else { continue };
        info.methods.push(MethodInfo {
            name: m.name,
            signature: dex.peek_proto(m.proto_index).map(|p| crate::signature(&p.parameters, &p.return_type)).unwrap_or_default(),
            access_flags: em.access_flags,
            kind: match em.code {
                Some(code) => MethodKind::Code { code: Arc::new(code), dex: dex_id },
                None => MethodKind::Abstract,
            },
        });
    }
    info
}

/// Mapa descriptor → clase con la interfaz de un HashMap.
#[derive(Default)]
pub(crate) struct ClassMap {
    map: FxMap<String, Slot>,
    /// Cambia con cada alta o cambio de una clase: lo que se dedujo de las
    /// clases antes ya no vale.
    pub(crate) generation: u64,
}

impl ClassMap {
    pub(crate) fn get<Q: Hash + Eq + ?Sized>(&self, k: &Q) -> Option<&ClassInfo> where String: Borrow<Q> {
        self.map.get(k).map(Slot::get)
    }
    pub(crate) fn get_mut<Q: Hash + Eq + ?Sized>(&mut self, k: &Q) -> Option<&mut ClassInfo> where String: Borrow<Q> {
        self.generation += 1;
        self.map.get_mut(k).map(Slot::get_mut)
    }
    pub(crate) fn contains_key<Q: Hash + Eq + ?Sized>(&self, k: &Q) -> bool where String: Borrow<Q> { self.map.contains_key(k) }
    pub(crate) fn insert(&mut self, k: String, v: ClassInfo) -> Option<()> { self.generation += 1; self.map.insert(k, Slot::built(v)).map(|_| ()) }
    /// Quita las clases de app que cumplen `f`.
    pub(crate) fn drop_app(&mut self, f: impl Fn(&str) -> bool) {
        self.generation += 1;
        self.map.retain(|k, s| s.lazy.is_none() || !f(k));
    }
    pub(crate) fn reserve(&mut self, n: usize) { self.map.reserve(n); }
    pub(crate) fn insert_lazy(&mut self, k: String, dex: &Arc<DexFile>, n: usize, id: usize) {
        self.generation += 1;
        self.map.entry(k).or_insert_with(|| Slot { info: OnceLock::new(), interfaces: OnceLock::new(), lazy: Some((dex.clone(), n as u32, id as u32)) });
    }
    pub(crate) fn entry(&mut self, k: String) -> Entry<'_> { self.generation += 1; Entry(self.map.entry(k)) }
    /// Interfaces declaradas en el DEX.
    pub(crate) fn interfaces(&self, k: &str) -> Option<&[String]> {
        let slot = self.map.get(k)?;
        let (dex, n, _) = slot.lazy.as_ref()?;
        Some(slot.interfaces.get_or_init(|| dex.peek_class(*n as usize, false).map(|c| c.interfaces).unwrap_or_default()))
    }
    /// Número del DEX que define una clase de app; None si es del framework.
    pub(crate) fn dex_id(&self, k: &str) -> Option<usize> {
        self.map.get(k)?.lazy.as_ref().map(|(_, _, id)| *id as usize)
    }
    /// DEX e índice de una clase de app (no de las del framework).
    pub(crate) fn origin(&self, k: &str) -> Option<(&Arc<DexFile>, usize)> {
        self.map.get(k)?.lazy.as_ref().map(|(d, n, _)| (d, *n as usize))
    }
    pub(crate) fn values(&self) -> impl Iterator<Item = &ClassInfo> { self.map.values().map(Slot::get) }
    /// (registradas, montadas).
    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.map.len(), self.map.values().filter(|s| s.info.get().is_some()).count())
    }
}

pub(crate) struct Entry<'a>(std::collections::hash_map::Entry<'a, String, Slot>);

impl<'a> Entry<'a> {
    pub(crate) fn and_modify(self, f: impl FnOnce(&mut ClassInfo)) -> Self { Entry(self.0.and_modify(|s| f(s.get_mut()))) }
    pub(crate) fn or_insert(self, v: ClassInfo) -> &'a mut ClassInfo { self.0.or_insert_with(|| Slot::built(v)).get_mut() }
    pub(crate) fn or_insert_with(self, f: impl FnOnce() -> ClassInfo) -> &'a mut ClassInfo {
        self.0.or_insert_with(|| Slot::built(f())).get_mut()
    }
}
