//! Jerarquía pública de tipos de Android 17 (API 37): superclase,
//! interfaces y constantes enum. Solo son hechos de la API; el
//! comportamiento lo implementa la VM. Se regenera con tools/api_types.py.
use std::collections::HashMap;
use std::sync::OnceLock;

pub(crate) struct ApiType {
    pub superclass: &'static str,
    pub interfaces: Vec<&'static str>,
    pub enums: Vec<&'static str>,
}

/// Tipo del framework por nombre interno o descriptor.
pub(crate) fn api_type(desc: &str) -> Option<&'static ApiType> {
    static TABLE: OnceLock<HashMap<&'static str, ApiType>> = OnceLock::new();
    let name = desc.strip_prefix('L').and_then(|d| d.strip_suffix(';')).unwrap_or(desc);
    TABLE
        .get_or_init(|| {
            include_str!("api37_types.txt")
                .lines()
                .filter_map(|line| {
                    let mut it = line.split(' ');
                    let name = it.next()?;
                    let superclass = match it.next()? { "-" => "java/lang/Object", s => s };
                    let (mut interfaces, mut enums) = (Vec::new(), Vec::new());
                    for w in it {
                        match w.strip_prefix('=') {
                            Some(list) => enums = list.split(',').collect(),
                            None => interfaces.push(w),
                        }
                    }
                    Some((name, ApiType { superclass, interfaces, enums }))
                })
                .collect()
        })
        .get(name)
}

/// Recursos públicos de Android por identificador: (tipo, nombre). La lista
/// se regenera con tools/api_ids.py.
fn public_ids() -> &'static HashMap<u32, (&'static str, &'static str)> {
    static IDS: OnceLock<HashMap<u32, (&'static str, &'static str)>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut out = HashMap::new();
        let (mut high, mut ty) = (0, "");
        for line in include_str!("api37_ids.txt").lines() {
            let Some((id, name)) = line.trim_start_matches('@').split_once(' ') else { continue };
            let Ok(id) = u32::from_str_radix(id, 16) else { continue };
            if line.starts_with('@') { (high, ty) = (id << 16, name); } else { out.insert(high | id, (ty, name)); }
        }
        out
    })
}

pub(crate) fn public_name(id: u32) -> Option<(&'static str, &'static str)> { public_ids().get(&id).copied() }

pub(crate) fn public_id(ty: &str, name: &str) -> Option<u32> {
    static NAMES: OnceLock<HashMap<(&'static str, &'static str), u32>> = OnceLock::new();
    NAMES.get_or_init(|| public_ids().iter().map(|(id, key)| (*key, *id)).collect()).get(&(ty, name)).copied()
}

#[cfg(test)]
#[test]
fn los_recursos_de_android_tienen_nombre() {
    assert_eq!(public_name(0x010a0000), Some(("anim", "fade_in")));
    assert_eq!(public_id("attr", "label"), Some(0x01010001));
    assert_eq!(public_name(0x7f010000), None);
}
