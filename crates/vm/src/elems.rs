//! Los elementos de un array, con el ancho de su tipo: un `byte[]` de 5 MB
//! ocupa 5 MB. Al leer salen sin signo en 64 bits, como los deja `aput`.

#[derive(Debug, Clone, PartialEq)]
pub enum Elems { W1(Vec<u8>), W2(Vec<u16>), W4(Vec<u32>), W8(Vec<u64>) }

macro_rules! each {
    ($e:expr, $v:ident => $body:expr) => { match $e { Elems::W1($v) => $body, Elems::W2($v) => $body, Elems::W4($v) => $body, Elems::W8($v) => $body } };
}

impl Elems {
    /// `kind`: el descriptor del elemento, sin el `[`.
    pub fn new(kind: &str, len: usize) -> Elems {
        match kind.as_bytes().first() {
            Some(b'B' | b'Z') => Elems::W1(vec![0; len]),
            Some(b'S' | b'C') => Elems::W2(vec![0; len]),
            Some(b'J' | b'D') => Elems::W8(vec![0; len]),
            _ => Elems::W4(vec![0; len]),
        }
    }
    pub fn len(&self) -> usize { each!(self, v => v.len()) }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn width(&self) -> usize { match self { Elems::W1(_) => 1, Elems::W2(_) => 2, Elems::W4(_) => 4, Elems::W8(_) => 8 } }
    /// Memoria que ocupan.
    pub fn size(&self) -> usize { self.len() * self.width() }

    #[inline(always)]
    pub fn get(&self, i: usize) -> Option<u64> { each!(self, v => v.get(i).map(|x| *x as u64)) }
    /// False si no hay tal elemento.
    #[inline(always)]
    pub fn set(&mut self, i: usize, value: u64) -> bool { each!(self, v => match v.get_mut(i) { Some(x) => { *x = value as _; true } None => false }) }
    pub fn iter(&self) -> impl Iterator<Item = u64> + '_ { (0..self.len()).map(|i| self.get(i).unwrap_or(0)) }
    /// Cambia el contenido y la longitud; el ancho se queda.
    pub fn replace(&mut self, all: &[u64]) { each!(self, v => { v.resize(all.len(), 0); for (d, x) in v.iter_mut().zip(all) { *d = *x as _; } }) }

    pub fn bytes(&self) -> Option<&[u8]> { match self { Elems::W1(v) => Some(v), _ => None } }
    pub fn words(&self) -> Option<&[u32]> { match self { Elems::W4(v) => Some(v), _ => None } }

    /// Trozo `at..at+n`, con cada elemento en `w` bytes, el menos significativo primero.
    pub fn read_le(&self, at: usize, n: usize, w: usize) -> Vec<u8> {
        let end = (at + n).min(self.len());
        if at >= end { return Vec::new(); }
        if w != self.width() { return (at..end).flat_map(|i| self.get(i).unwrap_or(0).to_le_bytes().into_iter().take(w)).collect(); }
        match self {
            Elems::W1(v) => v[at..end].to_vec(),
            Elems::W2(v) => v[at..end].iter().flat_map(|x| x.to_le_bytes()).collect(),
            Elems::W4(v) => v[at..end].iter().flat_map(|x| x.to_le_bytes()).collect(),
            Elems::W8(v) => v[at..end].iter().flat_map(|x| x.to_le_bytes()).collect(),
        }
    }

    /// Escribe `bytes` desde el elemento `at`; lo que no cabe se ignora.
    pub fn write_bytes(&mut self, at: usize, bytes: &[u8]) {
        let n = bytes.len().min(self.len().saturating_sub(at));
        match self {
            Elems::W1(v) => if n > 0 { v[at..at + n].copy_from_slice(&bytes[..n]) },
            _ => for (i, b) in bytes[..n].iter().enumerate() { self.set(at + i, *b as u64); },
        }
    }

    /// Copia dentro del mismo array, como `System.arraycopy`.
    pub fn copy_within(&mut self, from: usize, to: usize, n: usize) { each!(self, v => v.copy_within(from..from + n, to)) }

    /// Copia de otro array. Los rangos ya están comprobados.
    pub fn copy_from(&mut self, src: &Elems, from: usize, to: usize, n: usize) {
        match (self, src) {
            (Elems::W1(d), Elems::W1(s)) => d[to..to + n].copy_from_slice(&s[from..from + n]),
            (Elems::W2(d), Elems::W2(s)) => d[to..to + n].copy_from_slice(&s[from..from + n]),
            (Elems::W4(d), Elems::W4(s)) => d[to..to + n].copy_from_slice(&s[from..from + n]),
            (Elems::W8(d), Elems::W8(s)) => d[to..to + n].copy_from_slice(&s[from..from + n]),
            (d, s) => for i in 0..n { d.set(to + i, s.get(from + i).unwrap_or(0)); },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_uses_its_width_and_keeps_its_bits() {
        for (kind, width, max) in [("B", 1, 0xffu64), ("Z", 1, 1), ("C", 2, 0xffff), ("S", 2, 0xffff), ("I", 4, 0xffff_ffff), ("F", 4, 0xffff_ffff), ("Ljava/lang/String;", 4, 0xffff_ffff), ("[B", 4, 7), ("J", 8, u64::MAX), ("D", 8, u64::MAX)] {
            let mut e = Elems::new(kind, 5);
            assert_eq!((e.width(), e.len(), e.size()), (width, 5, 5 * width), "{kind}");
            assert!(e.set(4, max) && !e.set(5, 1));
            assert_eq!((e.get(4), e.get(3), e.get(5)), (Some(max), Some(0), None));
        }
        let mut e = Elems::new("B", 1);
        e.set(0, -3i64 as u64);
        assert_eq!(e.get(0).unwrap() as i8, -3);
    }

    #[test]
    fn copies_overlap_like_java() {
        for kind in ["B", "C", "I", "J"] {
            let mut e = Elems::new(kind, 6);
            e.replace(&[1, 2, 3, 4, 5, 6]);
            e.copy_within(0, 2, 4);
            assert_eq!(e.iter().collect::<Vec<_>>(), [1, 2, 1, 2, 3, 4], "{kind}");
            let mut d = Elems::new(kind, 3);
            d.copy_from(&e, 3, 1, 2);
            assert_eq!(d.iter().collect::<Vec<_>>(), [0, 2, 3], "{kind}");
        }
    }

    #[test]
    fn bytes_in_and_out() {
        let mut e = Elems::new("S", 3);
        e.replace(&[0x0102, 0xfffe, 7]);
        assert_eq!(e.read_le(0, 2, 2), [2, 1, 0xfe, 0xff]);
        assert_eq!(e.read_le(2, 9, 2), [7, 0]);
        let mut b = Elems::new("B", 4);
        b.write_bytes(1, &[9, 8, 7, 6]);
        assert_eq!(b.bytes().unwrap(), [0, 9, 8, 7]);
        b.write_bytes(9, &[1]);
    }
}
