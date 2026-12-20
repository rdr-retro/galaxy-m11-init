//! Bootanimation de Raúl: los 60 PNG de assets/bootanimation/ se
//! embeben si están (son binarios que GitHub no lleva). Sin ellos
//! el init compila igual y arranca con pantalla negra en lugar del
//! logo, en vez de no compilar.

use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/bootanimation");
    println!("cargo:rerun-if-changed={}", dir.display());
    let frames: Vec<String> = (1..=60)
        .map(|i| dir.join(format!("{i:04}.png")))
        .filter(|p| p.metadata().map(|m| m.len() > 0).unwrap_or(false))
        .map(|p| p.display().to_string())
        .collect();
    for f in &frames {
        println!("cargo:rerun-if-changed={f}");
    }
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("boot_frames.rs");
    let body = if frames.len() == 60 {
        frames.iter().map(|f| format!("    include_bytes!({f:?}),\n")).collect::<String>()
    } else {
        if !frames.is_empty() {
            println!("cargo:warning=bootanimation incompleta ({} de 60 PNG): se arranca sin logo", frames.len());
        } else {
            println!("cargo:warning=sin assets/bootanimation/0001..0060.png: se arranca sin logo (pantalla negra)");
        }
        String::new()
    };
    std::fs::write(out, format!("&[\n{body}]")).unwrap();
}
