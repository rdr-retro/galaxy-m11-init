//! Lo que hace falta para contar una caída desde el manejador de la señal:
//! de quién es una dirección y lo último que dijo el código nativo.
use std::collections::VecDeque;
use std::sync::Mutex;

static LAST_WORDS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
const KEPT: usize = 6;

pub(crate) fn said(line: String) {
    let mut all = LAST_WORDS.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() >= KEPT { all.pop_front(); }
    all.push_back(line);
}

/// Los últimos mensajes nativos, si nadie los tiene cogidos: desde una señal
/// no se puede esperar.
pub fn last_words(mut tell: impl FnMut(&str)) {
    if let Ok(all) = LAST_WORDS.try_lock() { all.iter().for_each(|l| tell(l)); }
}

/// Librería de una app a la que pertenece `addr` y su desplazamiento.
pub fn library_at(addr: usize) -> Option<(&'static std::ffi::CStr, usize)> {
    #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
    if let Some((name, base)) = crate::native::registry::lib_for_addr_now(addr) {
        // SAFETY: el registro guarda nombres terminados en cero que no se borran.
        return Some((unsafe { std::ffi::CStr::from_ptr(name) }, addr - base));
    }
    None
}
