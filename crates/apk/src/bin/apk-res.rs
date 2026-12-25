//! apk-res: dump an APK's resource files (binary XML as text, with
//! resource references resolved to names) for compatibility work.
//!
//!   apk-res app.apk            list res/ entries with their resource names
//!   apk-res app.apk res/x.xml  dump one binary XML

use asteroid_apk::res::{parse_axml, resource_name_in, Element, StringPool};
use asteroid_apk::{zip_entries, zip_extract};

fn value(a: &asteroid_apk::res::Attribute, pool: &StringPool, arsc: &[u8]) -> String {
    match a.data_type {
        0x01 | 0x02 => {
            let id = a.data;
            match resource_name_in(arsc, id) {
                Some((pkg, ty, name)) => format!("@{}{ty}/{name}", if pkg == "android" { "android:" } else { "" }),
                None => format!("@0x{id:08x}"),
            }
        }
        0x03 => a.as_string(pool).unwrap_or_default(),
        0x05 => {
            let (v, unit) = a.as_dimension_raw().unwrap_or((0.0, 0));
            let u = ["px", "dp", "sp", "pt", "in", "mm"].get(unit as usize).copied().unwrap_or("?");
            format!("{v}{u}")
        }
        0x06 => format!("{}%", a.as_float().unwrap_or(0.0) * 100.0),
        0x04 => format!("{}", f32::from_bits(a.data)),
        0x10 => format!("{}", a.data as i32),
        0x11 => format!("0x{:x}", a.data),
        0x12 => (a.data != 0).to_string(),
        0x1c..=0x1f => format!("#{:08x}", a.data),
        t => format!("(tipo {t:#x}) {:#x}", a.data),
    }
}

fn dump(e: &Element, pool: &StringPool, arsc: &[u8], depth: usize) {
    let pad = "  ".repeat(depth);
    let attrs: Vec<String> = e
        .attributes
        .iter()
        .map(|a| format!("{}={}", a.name, value(a, pool, arsc)))
        .collect();
    println!("{pad}<{} {}>", e.name, attrs.join(" "));
    for c in &e.children {
        dump(c, pool, arsc, depth + 1);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(path) = args.get(1) else {
        eprintln!("uso: apk-res <apk> [res/archivo.xml]");
        std::process::exit(2);
    };
    let data = std::fs::read(path).expect("leer apk");
    let entries = zip_entries(&data).expect("zip");
    let arsc = entries
        .iter()
        .find(|e| e.name == "resources.arsc")
        .and_then(|e| zip_extract(&data, e).ok())
        .unwrap_or_default();
    match args.get(2) {
        Some(name) => {
            let e = entries.iter().find(|e| &e.name == name).expect("no existe");
            let bytes = zip_extract(&data, e).expect("extraer");
            let (root, pool) = parse_axml(&bytes).expect("axml");
            dump(&root, &pool, &arsc, 0);
        }
        None => {
            // Which resource names point at each file.
            for e in entries.iter().filter(|e| e.name.starts_with("res/")) {
                println!("{}", e.name);
            }
        }
    }
}
