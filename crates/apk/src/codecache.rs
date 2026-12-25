//! Código de las apps ya descomprimido, en disco. El APK se descomprime la
//! primera vez; después el DEX se mapea y solo se leen las páginas usadas.
//!
//! Cada APK tiene su carpeta, con nombre sacado de su ruta, tamaño y fecha:
//! dos APK distintos nunca comparten código aunque sus CRC coincidan.

use asteroid_dex::DexBytes;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static ROOT: OnceLock<PathBuf> = OnceLock::new();
/// Ruta del APK de una carpeta, para borrarla cuando la app ya no está.
const ORIGIN: &str = "origen";

/// Carpeta de la caché. Sin llamarla, no hay caché.
pub fn set_code_cache(dir: PathBuf) {
    if ROOT.set(dir).is_err() { return; }
    let dir = ROOT.get().unwrap();
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let alive = std::fs::read_to_string(e.path().join(ORIGIN)).is_ok_and(|apk| Path::new(&apk).exists());
        if !alive { let _ = std::fs::remove_dir_all(e.path()); }
    }
}

/// Carpeta de un APK concreto.
pub(crate) struct CodeCache { dir: PathBuf, same_path: String, origin: String }

fn hash(v: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl CodeCache {
    pub(crate) fn for_apk(apk: &Path) -> Option<CodeCache> {
        Self::in_dir(ROOT.get()?, apk)
    }

    fn in_dir(root: &Path, apk: &Path) -> Option<CodeCache> {
        let path = std::fs::canonicalize(apk).ok()?;
        let meta = std::fs::metadata(&path).ok()?;
        let same_path = format!("{:016x}-", hash(&path));
        let version = hash((meta.len(), meta.modified().ok()?));
        Some(CodeCache { dir: root.join(format!("{same_path}{version:016x}")), same_path, origin: path.to_str()?.to_string() })
    }

    /// Código guardado de una entrada, si está entero.
    pub(crate) fn get(&self, name: &str, size: usize) -> Option<DexBytes> {
        let bytes = crate::file_bytes(&self.dir.join(name)).ok()?;
        ((*bytes).as_ref().len() == size).then_some(bytes)
    }

    /// Guarda el código en segundo plano: abrir la app no espera al disco.
    pub(crate) fn put(&self, files: Vec<(String, DexBytes)>) -> std::thread::JoinHandle<()> {
        let (dir, same_path, origin) = (self.dir.clone(), self.same_path.clone(), self.origin.clone());
        std::thread::spawn(move || {
            let _ = store(&dir, &same_path, &origin, &files);
        })
    }
}

fn store(dir: &Path, same_path: &str, origin: &str, files: &[(String, DexBytes)]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(ORIGIN), origin)?;
    // Versiones anteriores del mismo APK.
    if let Some(root) = dir.parent() {
        for e in std::fs::read_dir(root)?.flatten() {
            if e.path() != dir && e.file_name().to_string_lossy().starts_with(same_path) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    for (name, bytes) in files {
        // El nombre definitivo aparece con el contenido ya en el disco: un
        // apagón a medias no deja código roto.
        let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
        let mut f = std::fs::File::create(&tmp)?;
        let written = std::io::Write::write_all(&mut f, (**bytes).as_ref()).and_then(|_| f.sync_data());
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
            return written;
        }
        std::fs::rename(&tmp, dir.join(name))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_and_forgets_old_versions() {
        let root = std::env::temp_dir().join(format!("asteroid-codigo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let apk = root.join("a.apk");
        std::fs::write(&apk, b"v1").unwrap();
        let cache = root.join("cache");
        let one = CodeCache::in_dir(&cache, &apk).unwrap();
        assert!(one.get("classes.dex", 3).is_none());
        let bytes: DexBytes = std::sync::Arc::new(b"abc".to_vec());
        one.put(vec![("classes.dex".into(), bytes.clone())]).join().unwrap();
        assert_eq!((*one.get("classes.dex", 3).unwrap()).as_ref(), b"abc");
        assert!(one.get("classes.dex", 4).is_none(), "a medio escribir");
        std::fs::write(&apk, b"v2 distinta").unwrap();
        let two = CodeCache::in_dir(&cache, &apk).unwrap();
        assert!(two.get("classes.dex", 3).is_none(), "otra versión del APK");
        two.put(vec![("classes.dex".into(), bytes)]).join().unwrap();
        assert!(one.get("classes.dex", 3).is_none(), "la versión vieja se borra");
        let _ = std::fs::remove_dir_all(&root);
    }
}
