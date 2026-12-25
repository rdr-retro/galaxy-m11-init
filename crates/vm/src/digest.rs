//! Datos pendientes de java.security.MessageDigest y javax.crypto.Mac. Se
//! acumulan en el propio objeto: una app puede pasar un fichero entero a trozos.

use crate::object::ObjectKind;
use crate::Vm;

impl Vm {
    pub(crate) fn digest_push(&mut self, digest: u32, more: &[u8]) {
        let Some(o) = self.heap.get_mut((digest as usize).wrapping_sub(1)) else { return };
        match &mut o.kind {
            ObjectKind::DigestInput(data) => data.extend_from_slice(more),
            kind => *kind = ObjectKind::DigestInput(more.to_vec()),
        }
    }

    /// Lo acumulado; el objeto queda como nuevo.
    pub(crate) fn digest_take(&mut self, digest: u32) -> Vec<u8> {
        match self.heap.get_mut((digest as usize).wrapping_sub(1)).map(|o| &mut o.kind) {
            Some(ObjectKind::DigestInput(data)) => std::mem::take(data),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_trozos_se_suman_sin_ocupar_el_heap() {
        let mut vm = Vm::empty();
        let d = vm.alloc_object("Ljava/lang/Object;").unwrap();
        let before = vm.heap_stats().0;
        for _ in 0..1000 { vm.digest_push(d, b"ab"); }
        assert_eq!(vm.heap_stats().0, before);
        assert_eq!(vm.digest_take(d), b"ab".repeat(1000));
        assert!(vm.digest_take(d).is_empty());
    }
}
