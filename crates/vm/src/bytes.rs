//! Memoria de los buffers de `java.nio`. Todas las vistas de un buffer
//! (`slice`, `duplicate`, `asIntBuffer`…) y el código nativo que pide su
//! dirección ven los mismos bytes, como en Android. Clonar no copia: da otra
//! vista. Para una copia, `to_vec()`.
use std::ops::{Deref, DerefMut, Range};
use std::sync::Arc;

struct Block(*mut [u8]);

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: viene de `Box::into_raw` en `From<Vec<u8>>`.
        drop(unsafe { Box::from_raw(self.0) });
    }
}

#[derive(Clone)]
pub struct SharedBytes {
    /// `None`: la memoria es de la app nativa (`NewDirectByteBuffer`), que
    /// garantiza que vive mientras se use el buffer.
    block: Option<Arc<Block>>,
    ptr: *mut u8,
    len: usize,
    pub(crate) direct: bool,
}

// SAFETY: el montículo solo se toca con el cerrojo de la VM tomado; lo que el
// código nativo haga con la dirección es cosa suya, igual que en Android.
unsafe impl Send for SharedBytes {}
unsafe impl Sync for SharedBytes {}

impl SharedBytes {
    /// # Safety
    /// `ptr..ptr+len` tiene que seguir siendo memoria válida mientras viva.
    pub(crate) unsafe fn foreign(ptr: *mut u8, len: usize) -> Self {
        SharedBytes { block: None, ptr, len, direct: true }
    }

    pub(crate) fn is_foreign(&self) -> bool {
        self.block.is_none()
    }

    /// Un trozo de la misma memoria; el rango se recorta a lo que hay.
    pub(crate) fn view(&self, r: Range<usize>) -> Self {
        let start = r.start.min(self.len);
        let end = r.end.clamp(start, self.len);
        // SAFETY: `start <= len`.
        SharedBytes { block: self.block.clone(), ptr: unsafe { self.ptr.add(start) }, len: end - start, direct: self.direct }
    }
}

impl From<Vec<u8>> for SharedBytes {
    fn from(v: Vec<u8>) -> Self {
        let raw = Box::into_raw(v.into_boxed_slice());
        SharedBytes { len: raw.len(), ptr: raw.cast(), block: Some(Arc::new(Block(raw))), direct: false }
    }
}

impl FromIterator<u8> for SharedBytes {
    fn from_iter<T: IntoIterator<Item = u8>>(it: T) -> Self {
        it.into_iter().collect::<Vec<u8>>().into()
    }
}

impl Deref for SharedBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        if self.len == 0 { return &[]; }
        // SAFETY: rango válido por construcción.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl DerefMut for SharedBytes {
    fn deref_mut(&mut self) -> &mut [u8] {
        if self.len == 0 { return &mut []; }
        // SAFETY: rango válido por construcción; un solo hilo a la vez.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl std::fmt::Debug for SharedBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SharedBytes({} bytes)", self.len)
    }
}

impl PartialEq for SharedBytes {
    fn eq(&self, o: &Self) -> bool {
        **self == **o
    }
}
impl Eq for SharedBytes {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_share_memory() {
        let mut all: SharedBytes = vec![0u8; 8].into();
        let mut tail = all.view(4..8);
        tail[0] = 7;
        assert_eq!(all[4], 7);
        all[7] = 9;
        assert_eq!(&*tail, &[7, 0, 0, 9]);
        drop(all);
        assert_eq!(tail[3], 9);
        assert_eq!(tail.view(2..99).len(), 2);
        assert!(tail.view(9..1).is_empty());
    }

    #[test]
    fn native_memory_is_not_copied() {
        let mut mem = [1u8, 2, 3];
        // SAFETY: `mem` vive hasta el final.
        let mut b = unsafe { SharedBytes::foreign(mem.as_mut_ptr(), 3) };
        b[1] = 5;
        assert!(b.is_foreign());
        drop(b);
        assert_eq!(mem, [1, 5, 3]);
    }
}
