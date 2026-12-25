//! Ajustes de compatibilidad al código de una biblioteca, ya en memoria.
//!
//! El motor web pinta por software cada capa con dos rectángulos: el trozo que
//! tiene contenido y la capa entera como textura. Cuando no coinciden encoge
//! la capa hasta que quepa en el trozo, y los textos salen aplastados. Con
//! GPU, que es como suele pintar un teléfono, ese camino no se usa. Aquí se
//! hace que el destino sea también la capa entera, que el mismo dibujo guarda
//! en `content_rect` (0x50) y no en `rect` (0xc).
//!
//! Solo se toca si todo lo que rodea a la instrucción es lo esperado; con otra
//! versión del motor no se cambia nada.

struct Fix {
    lib: &'static str,
    at: usize,
    /// Código que debe haber desde `at`.
    code: [u32; 6],
    word: usize,
    new: u32,
}

const FIXES: &[Fix] = &[Fix {
    lib: "libwebviewchromium.so",
    at: 0x79a_4b88,
    // ldr x23,[x19,#0x3e8]; mov x22,x0; add x0,x0,#0x3c; bl …; add x0,x22,#0xc; str s0,[sp,#0x2f0]
    code: [0xf941_f677, 0xaa00_03f6, 0x9100_f000, 0x96b2_f85f, 0x9100_32c0, 0xbd02_f3e0],
    word: 4,
    new: 0x9101_42c0, // add x0, x22, #0x50
}];

/// Aplica los ajustes de `lib` sobre su imagen (`bias` = desplazamiento).
///
/// # Safety
/// `base..base + size` es la imagen de la biblioteca, todavía escribible.
pub(super) unsafe fn apply(lib: &str, bias: usize, base: usize, size: usize) {
    for f in FIXES {
        if !lib.ends_with(f.lib) { continue; }
        let at = bias + f.at;
        if at < base || at + 4 * f.code.len() > base + size { continue; }
        let p = at as *mut u32;
        if (0..f.code.len()).all(|i| p.add(i).read_unaligned() == f.code[i]) {
            p.add(f.word).write_unaligned(f.new);
        } else {
            eprintln!("ASTEROID: {lib}: otra versión del motor; las capas de texto pueden verse aplastadas");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_cambia_el_codigo_esperado() {
        let f = &FIXES[0];
        let size = f.at + 64;
        let mut image = vec![0u32; size / 4];
        let base = image.as_mut_ptr() as usize;
        unsafe { apply(f.lib, base, base, size) };
        assert!(image.iter().all(|w| *w == 0));
        image[f.at / 4..f.at / 4 + 6].copy_from_slice(&f.code);
        unsafe { apply("otra.so", base, base, size) };
        assert_eq!(image[f.at / 4 + f.word], f.code[f.word]);
        unsafe { apply(f.lib, base, base, size) };
        assert_eq!(image[f.at / 4 + f.word], f.new);
        assert_eq!(image[f.at / 4 + 5], f.code[5]);
    }
}
