//! Ficheros mapeados: el sistema lee solo las páginas que se usan y puede
//! soltarlas cuando falta memoria. Los APK se sustituyen con `rename`, así
//! que el fichero mapeado no cambia por debajo.

use asteroid_dex::DexBytes;
use std::path::Path;
use std::sync::Arc;

#[cfg(unix)]
struct Mapped(*mut libc::c_void, usize);
#[cfg(unix)]
// Memoria de solo lectura durante toda la vida del valor.
unsafe impl Send for Mapped {}
#[cfg(unix)]
unsafe impl Sync for Mapped {}
#[cfg(unix)]
impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] { unsafe { std::slice::from_raw_parts(self.0 as *const u8, self.1) } }
}
#[cfg(unix)]
impl Drop for Mapped {
    fn drop(&mut self) { unsafe { libc::munmap(self.0, self.1); } }
}

/// Bytes de un fichero, mapeados si se puede.
pub fn file_bytes(path: &Path) -> std::io::Result<DexBytes> {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let file = std::fs::File::open(path)?;
        let len = file.metadata()?.len() as usize;
        if len > 0 {
            let p = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_PRIVATE, file.as_raw_fd(), 0) };
            if p != libc::MAP_FAILED { return Ok(Arc::new(Mapped(p, len))); }
        }
    }
    Ok(Arc::new(std::fs::read(path)?))
}
