//! apk-info <file.apk>: open a real APK and print what is inside.
use asteroid_apk::Apk;

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("uso: apk-info <archivo.apk>");
        std::process::exit(2);
    };
    match Apk::open_path(std::path::Path::new(&path)) {
        Ok(apk) => {
            let m = &apk.manifest;
            println!("package: {}", m.package);
            println!(
                "version: {} ({})",
                m.version_name.as_deref().unwrap_or("?"),
                m.version_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "?".into())
            );
            println!(
                "sdk: min={} target={}",
                m.min_sdk
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "?".into()),
                m.target_sdk
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "?".into())
            );
            println!("permisos ({}):", m.permissions.len());
            for p in &m.permissions {
                println!("  {p}");
            }
            println!("activities ({}):", m.activities.len());
            for a in &m.activities {
                println!(
                    "  {}{}",
                    m.qualified(a),
                    if a.is_launcher { "  [LAUNCHER]" } else { "" }
                );
            }
            match &apk.resource_table() {
                Some(r) => {
                    for pkg in &r.packages {
                        println!(
                            "resources.arsc: paquete {} id=0x{:02x} tipos={} entradas={} strings_globales={}",
                            pkg.name,
                            pkg.id,
                            pkg.type_count,
                            pkg.entry_count,
                            r.global_strings.len()
                        );
                    }
                }
                None => println!("resources.arsc: ausente"),
            }
            println!(
                "classes.dex: {} bytes, {} clases, {} métodos, {} strings",
                apk.dex_bytes_len,
                apk.dex.classes.len(),
                apk.dex.methods.len(),
                apk.dex.strings.len()
            );
            match apk.launcher_class_in_dex() {
                Some(true) => println!("clase LAUNCHER presente en classes.dex: sí"),
                Some(false) => println!("clase LAUNCHER presente en classes.dex: NO"),
                None => println!("sin activity LAUNCHER en el manifest"),
            }
            println!("entradas zip: {}", apk.entries.len());
        }
        Err(e) => {
            eprintln!("error abriendo {path}: {e}");
            std::process::exit(1);
        }
    }
}
