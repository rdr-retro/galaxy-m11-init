//! Seguro para encender piezas que podrían colgar el teléfono: se deja una
//! marca antes y se quita después. Si al arrancar sigue ahí, aquello no acabó.
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

const DIR: &str = "/data/android2rust";
const PARTS: [&str; 5] = ["wifi", "audio", "gpu", "camara", "modem"];

pub(super) struct Trial(PathBuf);

/// Empieza una prueba. `None` si las `chances` anteriores se quedaron a medias
/// (la siguiente vez se vuelve a intentar).
pub(super) fn begin(part: &str, chances: u32) -> io::Result<Option<Trial>> { begin_in(Path::new(DIR), part, chances) }

fn begin_in(dir: &Path, part: &str, chances: u32) -> io::Result<Option<Trial>> {
    let trial = Trial(dir.join(format!("{part}-probando")));
    let failed: u32 = fs::read_to_string(&trial.0).ok().map_or(0, |t| t.trim().parse().unwrap_or(1));
    if failed >= chances {
        trial.passed();
        return Ok(None);
    }
    fs::write(&trial.0, (failed + 1).to_string())?;
    File::open(&trial.0)?.sync_all()?;
    Ok(Some(trial))
}

impl Trial {
    /// Ha ido bien. Llega al disco ya: un corte de corriente no la resucita.
    pub(super) fn passed(&self) {
        if fs::remove_file(&self.0).is_ok() {
            if let Some(Ok(dir)) = self.0.parent().map(File::open) { let _ = dir.sync_all(); }
        }
    }
}

/// Apagar o reiniciar por las buenas no es un cuelgue.
pub(super) fn forgive() {
    PARTS.into_iter().for_each(clear);
}

pub(super) fn clear(part: &str) { Trial(Path::new(DIR).join(format!("{part}-probando"))).passed(); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_rinde_tras_los_fallos_seguidos_y_luego_reintenta() {
        let dir = std::env::temp_dir().join(format!("a2r-trial-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let start = |n| begin_in(&dir, "wifi", n).unwrap();
        assert!(start(2).is_some(), "la primera");
        assert!(start(2).is_some(), "un arranque cortado no basta");
        assert!(start(2).is_none(), "dos seguidos, sí");
        let ok = start(2).expect("después se vuelve a intentar");
        ok.passed();
        assert!(start(1).is_some());
        assert!(start(1).is_none(), "con una sola oportunidad");
        // Marca de versiones anteriores.
        fs::write(dir.join("wifi-probando"), "1").unwrap();
        assert!(start(2).is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}
