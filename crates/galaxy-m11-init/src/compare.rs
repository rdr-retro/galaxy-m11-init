//! `memcmp` de la biblioteca de C del móvil va de byte en byte, y comparar
//! textos es de lo que más hace el sistema: esta va de ocho en ocho.

/// # Safety
/// `a` y `b` tienen al menos `n` bytes legibles.
#[inline(always)]
pub unsafe fn compare(a: *const u8, b: *const u8, n: usize) -> i32 {
    // SAFETY: cada lectura cae dentro de los `n` bytes.
    unsafe {
        let word = |p: *const u8, at: usize| u64::from_be(p.add(at).cast::<u64>().read_unaligned());
        let half = |p: *const u8, at: usize| u32::from_be(p.add(at).cast::<u32>().read_unaligned()) as u64;
        let order = |x: u64, y: u64| if x < y { -1 } else { 1 };
        if n >= 8 {
            let mut at = 0;
            while at + 8 <= n {
                let (x, y) = (word(a, at), word(b, at));
                if x != y { return order(x, y); }
                at += 8;
            }
            if at == n { return 0; }
            // Los últimos ocho, aunque repitan alguno ya visto.
            let (x, y) = (word(a, n - 8), word(b, n - 8));
            return if x == y { 0 } else { order(x, y) };
        }
        if n >= 4 {
            let (x, y) = (half(a, 0) << 32 | half(a, n - 4), half(b, 0) << 32 | half(b, n - 4));
            return if x == y { 0 } else { order(x, y) };
        }
        let mut at = 0;
        while at < n {
            let (x, y) = (*a.add(at), *b.add(at));
            if x != y { return x as i32 - y as i32; }
            at += 1;
        }
        0
    }
}

#[cfg(all(target_env = "musl", target_arch = "aarch64"))]
mod own {
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 { unsafe { super::compare(a, b, n) } }
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bcmp(a: *const u8, b: *const u8, n: usize) -> i32 { unsafe { super::compare(a, b, n) } }
}

#[cfg(test)]
mod tests {
    use super::compare;

    #[test]
    fn same_order_as_the_slices() {
        let mut seed = 7u32;
        let mut dice = |n: u32| { seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (seed >> 12) % n };
        for _ in 0..200_000 {
            let n = dice(40) as usize;
            let a: Vec<u8> = (0..n + 3).map(|_| dice(256) as u8).collect();
            let mut b = a.clone();
            for _ in 0..dice(3) { let i = dice(n as u32 + 3) as usize; b[i] = dice(256) as u8; }
            let off = dice(4) as usize;
            let (x, y) = (&a[off.min(n)..n], &b[off.min(n)..n]);
            let got = unsafe { compare(x.as_ptr(), y.as_ptr(), x.len()) };
            assert_eq!(got.signum(), x.cmp(y) as i32, "{x:?} {y:?}");
        }
    }
}
