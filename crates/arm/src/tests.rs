use crate::cpu::Cpu;
use crate::{interp, run};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    /// Valores con casos límite frecuentes.
    fn value(&mut self) -> u64 {
        let v = self.next();
        match self.next() % 8 {
            0 => [0, 1, !0, 1 << 63, i64::MAX as u64, 0x8000_0000, 0x7fff_ffff, 0xffff_ffff][(v % 8) as usize],
            1 => v % 100,
            2 => ((v as i32 % 1000) as f32 / 8.0).to_bits() as u64 | (((v >> 32) as i32 % 9) as f32).to_bits() as u64 >> 0 << 32,
            3 | 4 => ((v as i32) as f64 / 64.0).to_bits(),
            _ => v,
        }
    }
}

/// (bits fijos, bits libres)
const FORMS: &[(u32, u32)] = &[
    (0x1000_0000, 0xe0ff_ffff), // ADR, ADRP
    (0x1100_0000, 0xe07f_ffff), (0x1200_0000, 0xe07f_ffff), (0x1280_0000, 0xe07f_ffff), (0x1300_0000, 0xe07f_ffff), (0x1380_0000, 0x801f_ffff),
    (0x1380_0000 | 1 << 31 | 1 << 22, 0x001f_ffff),
    (0x0a00_0000, 0xe0ff_ffff), (0x0b00_0000, 0xe0df_ffff), (0x0b20_0000, 0xe01f_ffff),
    (0x1a00_0000, 0xe01f_03ff), (0x3a40_0000, 0xc01f_fbef), (0x1a80_0000, 0xc01f_f7ff),
    (0x5ac0_0000, 0x8000_1fff), (0x1ac0_0000, 0x801f_3fff), (0x1b00_0000, 0x80ff_ffff), (0x9b00_0000, 0x00ff_ffff),
    (0x1e20_0000, 0x805f_ffff), (0x1e20_0400, 0x005f_ffff), (0x1e20_0c00, 0x005f_f3ff), (0x1e20_4000, 0x005f_83ff),
    (0x1e20_1000, 0x005f_e3e0 | 31), (0x1f00_0000, 0x007f_ffff), (0x1e20_0800, 0x005f_f3ff), (0x1e20_2000, 0x005f_03f8),
    (0x0e20_0400, 0x60df_fbff), (0x0e20_0000, 0x60df_ffff), (0x0e20_0800, 0x60c1_f3ff), (0x0e00_0400, 0x601f_7bff),
    (0x2e00_0000, 0x401f_7bff), (0x0e00_0800, 0x40df_73ff), (0x0e00_0000, 0x401f_73ff),
    (0x0f00_0400, 0x6007_fbff), (0x0f08_0400, 0x6077_fbff), (0x0f00_0000, 0x60ff_fbff), (0x0e30_0800, 0x60c1_f3ff),
    (0x5e20_0400, 0x20df_fbff), (0x5f08_0400, 0x2077_fbff),
    // Memoria, con x1 como base (rn se fija después).
    (0x3900_0020, 0xc4c0_7c1f), (0x3800_0020, 0xc4df_fc1f), (0x2800_0020, 0xc5ff_fc1f), (0x3820_0820, 0xc4df_f01f),
    (0x0800_7c20, 0xc0df_801f), (0x0c00_0020, 0x40c0_fc1f), (0x0d00_0020, 0x4060_fc1f), (0x3820_0020, 0xc0df_fc1f),
];

/// Iguales, salvo qué NaN se propaga.
fn same(a: u128, b: u128) -> bool {
    a == b || (0..2).all(|k| {
        let (a, b) = ((a >> (64 * k)) as u64, (b >> (64 * k)) as u64);
        a == b || (f64::from_bits(a).is_nan() && f64::from_bits(b).is_nan())
            || (0..2).all(|j| {
                let (a, b) = ((a >> (32 * j)) as u32, (b >> (32 * j)) as u32);
                a == b || (f32::from_bits(a).is_nan() && f32::from_bits(b).is_nan())
            })
    })
}

const WINDOW: usize = 2048;

/// Compara el JIT con el intérprete en bloques aleatorios de `len`
/// instrucciones, y dice qué formas han fallado.
fn compare(seed: u64, rounds: usize, len: usize) {
    let mut rng = Rng(seed);
    let mut buf = vec![0u128; WINDOW / 2];
    let base = buf.as_mut_ptr() as u64 + WINDOW as u64 * 4;
    let mem_ptr = buf.as_mut_ptr() as *mut u64;
    let buf = unsafe { std::slice::from_raw_parts_mut(mem_ptr, WINDOW) };
    let mut done = vec![0u32; FORMS.len()];
    let mut bad: Vec<String> = Vec::new();
    let code = unsafe { libc::mmap(std::ptr::null_mut(), 256 << 20, 3, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0) as *mut u32 };
    let mut at = 0;
    for round in 0..rounds {
        let mut start = Cpu::default();
        for r in 0..31 { start.x[r] = rng.value(); }
        for r in 0..32 { start.v[r] = rng.value() as u128 | (rng.value() as u128) << 64; }
        start.x[1] = base;
        start.x[31] = base + 512;
        start.set_nzcv_bits(rng.next() as u32);
        for w in buf.iter_mut() { *w = rng.value(); }
        let mem = buf.to_vec();
        let pc = unsafe { code.add(at) as u64 };
        let mut a = unsafe { std::ptr::read(&start) };
        a.pc = pc;
        let mut list = Vec::new();
        for n in 0..len * 4 {
            if list.len() == len { break; }
            let k = if len == 1 { round % FORMS.len() } else { rng.next() as usize % FORMS.len() };
            let (fix, free) = FORMS[k];
            let mut i = fix | rng.next() as u32 & free;
            if len > 1 {
                // x1 es siempre la base de la memoria.
                if i & 31 == 1 { i ^= 2; }
                if i & 0x3f00_0000 == 0x0800_0000 && (i >> 16 & 31 <= 1 || i >> 10 & 31 == 1) { continue; }
                if i & 0x3a00_0000 == 0x2800_0000 && i >> 10 & 31 == 1 { continue; }
                if i & 0x3c80_0000 == 0x0c80_0000 && i >> 16 & 31 != 31 { continue; }
                if n % 7 == 6 { i = 0x5400_0040 | rng.next() as u32 & 15; } // B.cond +8
            }
            if i & 0x3b20_0c00 == 0x3820_0800 {
                if len > 1 { i |= 31 << 16; }
                if i >> 16 & 31 == 1 { i ^= 3 << 16; }
                let m = (i >> 16 & 31) as usize;
                if m != 31 { a.x[m] &= 0xff; start.x[m] &= 0xff; }
            }
            unsafe {
                *code.add(at + list.len()) = i;
                let mut probe = std::ptr::read(&a);
                let keep = buf.to_vec();
                if interp::step(&mut probe, i).is_err() { continue; }
                buf.copy_from_slice(&keep);
                // Solo post-índices que dejan la base en su sitio.
                if len > 1 && (probe.x[1] != base || probe.x[31] != base + 512) { continue; }
            }
            if i & 0xff00_0000 != 0x5400_0000 { done[k] += 1; }
            list.push(i);
        }
        unsafe {
            *code.add(at + list.len()) = 0;
            *code.add(at + list.len() + 1) = 0;
            at += list.len() + 2;
            while *(a.pc as *const u32) != 0 { let i = *(a.pc as *const u32); interp::step(&mut a, i).unwrap(); }
            let after = buf.to_vec();
            buf.copy_from_slice(&mem);
            let b = run::state(&start, pc);
            let mut why = String::new();
            if let Some(j) = (0..buf.len()).find(|&j| buf[j] != after[j] && !same(buf[j] as u128, after[j] as u128)) {
                why += &format!(" mem+{}: {:x} / {:x}", j as i64 * 8 - WINDOW as i64 * 4, after[j], buf[j]);
            }
            for r in 0..32 {
                if a.x[r] != b.x[r] { why += &format!(" x{r}: {:x} / {:x}", a.x[r], b.x[r]); }
                if !same(a.v[r], b.v[r]) { why += &format!(" v{r}: {:x} / {:x}", a.v[r], b.v[r]); if len == 5 { why += &format!(" {:x?}", start.v); } }
            }
            if a.nzcv() != b.nzcv() { why += &format!(" nzcv {:x} / {:x}", a.nzcv(), b.nzcv()); }
            if !why.is_empty() { bad.push(format!("{why} {:08x?}", list)); }
        }
    }
    bad.sort_by_key(|b| b.len());
    for l in bad.iter().take(16) { eprintln!("{l}"); }
    assert!(bad.is_empty(), "{} de {rounds}", bad.len());
    for (k, f) in FORMS.iter().enumerate() { assert!(done[k] > 20, "forma {:08x} casi sin probar: {}", f.0, done[k]); }
}

#[test]
fn una_a_una() { compare(0x1234_5678_9abc_def1, 150_000, 1); }
#[test]
fn bloques_cortos() { compare(77, 40_000, 5); }
#[test]
fn bloques_largos() { compare(99, 8_000, 40); }

/// Código que se cambia mientras funciona, como el que genera JavaScript: el
/// que salta a él de forma directa tiene que ver siempre lo último.
#[test]
fn codigo_cambiado() {
    unsafe {
        let p = libc::mmap(std::ptr::null_mut(), 8192, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0) as *mut u32;
        let (caller, code) = (p, p.add(1024));
        // caller: nop; b code. En la página siguiente, code: mov w0, #n; ret.
        caller.write(0xd503_201f);
        caller.add(1).write(0x1400_0000 | 1023);
        code.add(1).write(0xd65f_03c0);
        for n in 1..200u32 {
            code.write(0x5280_0000 | n << 5);
            crate::run::invalidate_range(code as u64, 4);
            for _ in 0..3 { assert_eq!(crate::run::call_with(caller as u64, |_| {}).0, n as u64); }
            assert_eq!(crate::run::call_with(code as u64, |_| {}).0, n as u64);
        }
        // Lo de al lado no se olvida.
        let before = crate::run::blocks().len();
        crate::run::invalidate_range(code as u64 + 64, 64);
        assert!(crate::run::blocks().len() >= before);
    }
}
