//! Semántica de las instrucciones ARM64, una a una. Es la referencia, y el
//! respaldo del JIT para lo que no traduce. Codificaciones y resultados según
//! el manual de arquitectura de ARM (ARMv8-A).

use crate::cpu::Cpu;
use crate::simd;
use std::sync::atomic::{AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering::SeqCst};

/// Instrucción sin implementar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Undefined;

pub type Step = Result<(), Undefined>;

#[inline]
pub fn bits(i: u32, hi: u32, lo: u32) -> u32 {
    (i >> lo) & (((1u64 << (hi - lo + 1)) - 1) as u32)
}
#[inline]
pub fn bit(i: u32, n: u32) -> bool {
    i >> n & 1 != 0
}
#[inline]
pub fn sext(v: u64, n: u32) -> i64 {
    ((v << (64 - n)) as i64) >> (64 - n)
}

/// `DecodeBitMasks`: inmediato de las lógicas y campos de los bitfield.
pub fn bit_masks(n: u32, imms: u32, immr: u32, regs: u32) -> Option<(u64, u64)> {
    let v = n << 6 | (!imms & 0x3f);
    if v < 2 { return None; }
    let len = 31 - v.leading_zeros();
    let levels = (1u32 << len) - 1;
    let (s, r) = (imms & levels, immr & levels);
    let size = 1u32 << len;
    if size > regs { return None; }
    let ones = |n: u32| if n >= 64 { !0u64 } else { (1u64 << n) - 1 };
    let elem = ones(s + 1);
    let mask = ones(size);
    let rot = if r == 0 { elem } else { (elem >> r | elem << (size - r)) & mask };
    let d = s.wrapping_sub(r) & levels;
    let telem = ones(d + 1);
    let rep = |mut e: u64| {
        let mut n = size;
        while n < 64 { e |= e << n; n *= 2; }
        e
    };
    let cut = if regs == 32 { 0xffff_ffff } else { !0 };
    Some((rep(rot) & cut, rep(telem) & cut))
}

/// Suma con acarreo y banderas (la resta es a + !b + 1).
pub fn add_carry(c: &mut Cpu, a: u64, b: u64, carry: u64, sf: bool, set: bool) -> u64 {
    if sf {
        let (r, c1) = a.overflowing_add(b);
        let (r, c2) = r.overflowing_add(carry);
        if set { c.set_nzcv(r >> 63 != 0, r == 0, c1 | c2, (!(a ^ b) & (a ^ r)) >> 63 != 0); }
        r
    } else {
        let (a, b) = (a as u32, b as u32);
        let (r, c1) = a.overflowing_add(b);
        let (r, c2) = r.overflowing_add(carry as u32);
        if set { c.set_nzcv(r >> 31 != 0, r == 0, c1 | c2, (!(a ^ b) & (a ^ r)) >> 31 != 0); }
        r as u64
    }
}

pub fn shift(v: u64, kind: u32, n: u32, sf: bool) -> u64 {
    if sf {
        match kind {
            0 => v << n,
            1 => v >> n,
            2 => ((v as i64) >> n) as u64,
            _ => v.rotate_right(n),
        }
    } else {
        let v = v as u32;
        (match kind {
            0 => v << n,
            1 => v >> n,
            2 => ((v as i32) >> n) as u32,
            _ => v.rotate_right(n),
        }) as u64
    }
}

pub fn extend(v: u64, option: u32, n: u32) -> u64 {
    (match option {
        0 => v as u8 as u64,
        1 => v as u16 as u64,
        2 => v as u32 as u64,
        4 => v as i8 as i64 as u64,
        5 => v as i16 as i64 as u64,
        6 => v as i32 as i64 as u64,
        _ => v,
    }) << n
}

pub unsafe fn load(a: u64, size: u32) -> u64 {
    match size {
        0 => (a as *const u8).read_unaligned() as u64,
        1 => (a as *const u16).read_unaligned() as u64,
        2 => (a as *const u32).read_unaligned() as u64,
        _ => (a as *const u64).read_unaligned(),
    }
}
pub unsafe fn store(a: u64, size: u32, v: u64) {
    match size {
        0 => (a as *mut u8).write_unaligned(v as u8),
        1 => (a as *mut u16).write_unaligned(v as u16),
        2 => (a as *mut u32).write_unaligned(v as u32),
        _ => (a as *mut u64).write_unaligned(v),
    }
}

/// Lectura y escritura de un registro vectorial de 1..16 bytes.
unsafe fn vload(c: &mut Cpu, t: u32, a: u64, size: u32) {
    c.v[t as usize] = if size == 4 { (a as *const u128).read_unaligned() } else { load(a, size) as u128 };
}
unsafe fn vstore(c: &Cpu, t: u32, a: u64, size: u32) {
    let v = c.v[t as usize];
    if size == 4 { (a as *mut u128).write_unaligned(v) } else { store(a, size, v as u64) }
}

unsafe fn cas(a: u64, size: u32, old: u64, new: u64) -> Result<u64, u64> {
    macro_rules! go {
        ($t:ty, $at:ty) => {
            (*(a as *const $at)).compare_exchange(old as $t, new as $t, SeqCst, SeqCst)
                .map(|v| v as u64).map_err(|v| v as u64)
        };
    }
    match size {
        0 => go!(u8, AtomicU8),
        1 => go!(u16, AtomicU16),
        2 => go!(u32, AtomicU32),
        _ => go!(u64, AtomicU64),
    }
}

unsafe fn cas128(a: u64, old: [u64; 2], new: [u64; 2]) -> Result<[u64; 2], [u64; 2]> {
    #[cfg(target_arch = "x86_64")]
    {
        let (mut lo, mut hi) = (old[0], old[1]);
        let ok: u8;
        std::arch::asm!(
            "xchg {nb}, rbx", "lock cmpxchg16b [{a}]", "sete {ok}", "mov rbx, {nb}",
            nb = inout(reg) new[0] => _, a = in(reg) a, ok = out(reg_byte) ok,
            inout("rax") lo, inout("rdx") hi, in("rcx") new[1],
        );
        if ok != 0 { Ok([lo, hi]) } else { Err([lo, hi]) }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (a, old, new);
        unimplemented!()
    }
}

/// Ejecuta la instrucción `i`, situada en `c.pc`, y deja en `pc` la siguiente.
///
/// # Safety
/// El código ARM accede a la memoria del proceso con sus propias direcciones.
pub unsafe fn step(c: &mut Cpu, i: u32) -> Step {
    let next = c.pc.wrapping_add(4);
    let r = match bits(i, 28, 25) {
        8 | 9 => dp_imm(c, i),
        10 | 11 => return branch(c, i),
        4 | 6 | 12 | 14 => load_store(c, i),
        5 | 13 => dp_reg(c, i),
        7 | 15 => simd::exec(c, i),
        _ => Err(Undefined),
    };
    if r.is_ok() { c.pc = next; }
    r
}

fn dp_imm(c: &mut Cpu, i: u32) -> Step {
    let sf = bit(i, 31);
    let (rd, rn) = (bits(i, 4, 0), bits(i, 9, 5));
    let cut = |v: u64| if sf { v } else { v as u32 as u64 };
    match bits(i, 25, 23) {
        0 | 1 => {
            let imm = sext((bits(i, 23, 5) << 2 | bits(i, 30, 29)) as u64, 21);
            let v = if sf { (c.pc & !0xfff).wrapping_add((imm << 12) as u64) } else { c.pc.wrapping_add(imm as u64) };
            c.w(rd, v);
        }
        2 => {
            let imm = (bits(i, 21, 10) as u64) << if bit(i, 22) { 12 } else { 0 };
            let set = bit(i, 29);
            let a = cut(c.x[rn as usize]);
            let r = if bit(i, 30) { add_carry(c, a, !imm, 1, sf, set) } else { add_carry(c, a, imm, 0, sf, set) };
            if set { c.w(rd, r) } else { c.x[rd as usize] = r }
        }
        4 => {
            let (m, _) = bit_masks(bits(i, 22, 22), bits(i, 15, 10), bits(i, 21, 16), if sf { 64 } else { 32 }).ok_or(Undefined)?;
            let a = c.r(rn);
            match bits(i, 30, 29) {
                0 => c.x[rd as usize] = cut(a & m),
                1 => c.x[rd as usize] = cut(a | m),
                2 => c.x[rd as usize] = cut(a ^ m),
                _ => {
                    let r = cut(a & m);
                    c.set_nzcv(if sf { r >> 63 != 0 } else { r >> 31 != 0 }, r == 0, false, false);
                    c.w(rd, r);
                }
            }
        }
        5 => {
            let sh = bits(i, 22, 21) * 16;
            if !sf && sh > 16 { return Err(Undefined); }
            let imm = (bits(i, 20, 5) as u64) << sh;
            let v = match bits(i, 30, 29) {
                0 => !imm,
                2 => imm,
                3 => c.r(rd) & !(0xffff << sh) | imm,
                _ => return Err(Undefined),
            };
            c.w(rd, cut(v));
        }
        6 => {
            let regs = if sf { 64 } else { 32 };
            if bit(i, 22) != sf || bits(i, 21, 16) >= regs { return Err(Undefined); }
            let (r, s) = (bits(i, 21, 16), bits(i, 15, 10));
            let (wm, tm) = bit_masks(bits(i, 22, 22), s, r, regs).ok_or(Undefined)?;
            let src = cut(c.r(rn));
            let rot = shift(src, 3, r & (regs - 1), sf);
            let v = match bits(i, 30, 29) {
                0 => {
                    let top = if src >> s & 1 != 0 { !0 } else { 0 };
                    top & !tm | rot & wm & tm
                }
                1 => {
                    let d = c.r(rd);
                    let bot = d & !wm | rot & wm;
                    d & !tm | bot & tm
                }
                2 => rot & wm & tm,
                _ => return Err(Undefined),
            };
            c.w(rd, cut(v));
        }
        7 => {
            let (a, b, n) = (c.r(rn), c.r(bits(i, 20, 16)), bits(i, 15, 10));
            if bit(i, 22) != sf || bit(i, 21) || bits(i, 30, 29) != 0 || (!sf && n > 31) { return Err(Undefined); }
            let v = if sf {
                if n == 0 { b } else { b >> n | a << (64 - n) }
            } else {
                (((a as u32 as u64) << 32 | b as u32 as u64) >> n) as u32 as u64
            };
            c.w(rd, v);
        }
        _ => return Err(Undefined),
    }
    Ok(())
}

fn branch(c: &mut Cpu, i: u32) -> Step {
    let pc = c.pc;
    let rel = |v: u32, n: u32| pc.wrapping_add((sext(v as u64, n) << 2) as u64);
    let next = pc.wrapping_add(4);
    c.pc = match bits(i, 31, 29) {
        0 | 4 => {
            if i >> 31 != 0 { c.x[30] = next; }
            rel(bits(i, 25, 0), 26)
        }
        1 | 5 => {
            let v = c.r(bits(i, 4, 0));
            if !bit(i, 25) {
                let v = if bit(i, 31) { v } else { v as u32 as u64 };
                if (v == 0) != bit(i, 24) { rel(bits(i, 23, 5), 19) } else { next }
            } else {
                let b = bits(i, 31, 31) << 5 | bits(i, 23, 19);
                if (v >> b & 1 != 0) == bit(i, 24) { rel(bits(i, 18, 5), 14) } else { next }
            }
        }
        2 => {
            if c.cond(bits(i, 3, 0)) { rel(bits(i, 23, 5), 19) } else { next }
        }
        6 => {
            if bit(i, 25) {
                // BR, BLR, RET y sus variantes con autenticación de puntero.
                let t = c.r(bits(i, 9, 5));
                match bits(i, 24, 21) {
                    0 | 2 => {}
                    1 => c.x[30] = next,
                    _ => return Err(Undefined),
                }
                t
            } else if bits(i, 25, 22) == 4 {
                system(c, i)?;
                next
            } else {
                return Err(Undefined);
            }
        }
        _ => return Err(Undefined),
    };
    Ok(())
}

fn system(c: &mut Cpu, i: u32) -> Step {
    let rt = bits(i, 4, 0);
    // op0:op1:CRn:CRm:op2
    let reg = bits(i, 20, 5);
    if bit(i, 21) {
        let v = match reg {
            0xde82 => c.tpidr,
            0xde83 => 0,
            0xda10 => c.nzcv() as u64,
            0xda20 => c.fpcr,
            0xda21 => c.fpsr,
            0xd801 => 0x8444_c004, // CTR_EL0: líneas de 64 bytes
            0xd807 => 1 << 4,      // DCZID_EL0: DC ZVA prohibido
            0xdf00 => 1_000_000_000,
            0xdf01 | 0xdf02 => {
                let mut t: libc::timespec = unsafe { std::mem::zeroed() };
                unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
                t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
            }
            // Registros de identificación: sin extensiones opcionales.
            0xc000..=0xc07f => 0,
            _ => return Err(Undefined),
        };
        c.w(rt, v);
        return Ok(());
    }
    match reg {
        0xde82 => c.tpidr = c.r(rt),
        0xda10 => { let v = c.r(rt) as u32; c.set_nzcv_bits(v) }
        0xda20 => c.fpcr = c.r(rt),
        0xda21 => c.fpsr = c.r(rt),
        _ if bits(i, 20, 12) == 0x032 => {}                  // NOP, YIELD, BTI, PACIASP…
        _ if bits(i, 20, 12) == 0x033 => {
            if bits(i, 7, 5) == 2 { c.ex_addr = 0 }          // CLREX
            else { std::sync::atomic::fence(SeqCst) }        // DSB, DMB, ISB
        }
        0x5ba9 => crate::run::invalidate_range(c.r(rt) & !63, 64), // IC IVAU
        0x43a8 | 0x43a9 | 0x03a8 => crate::run::invalidate(),      // IC IALLU
        _ if bits(i, 20, 19) == 1 && bits(i, 15, 12) == 7 => {} // DC
        _ => return Err(Undefined),
    }
    Ok(())
}

unsafe fn load_store(c: &mut Cpu, i: u32) -> Step {
    let (rt, rn) = (bits(i, 4, 0), bits(i, 9, 5));
    let size = bits(i, 31, 30);
    let v = bit(i, 26);
    match bits(i, 29, 27) {
        1 if !v => return exclusive(c, i),
        1 => return simd::structs(c, i),
        3 if !bit(i, 24) => {
            let a = c.pc.wrapping_add((sext(bits(i, 23, 5) as u64, 19) << 2) as u64);
            match (v, size) {
                (true, 0..=2) => vload(c, rt, a, size + 2),
                (false, 0) => c.w(rt, load(a, 2)),
                (false, 1) => c.w(rt, load(a, 3)),
                (false, 2) => c.w(rt, load(a, 2) as i32 as i64 as u64),
                (false, _) => {}
                _ => return Err(Undefined),
            }
        }
        3 => {
            // LDAPUR, STLUR: orden más débil que el de x86.
            if v || bit(i, 21) || bits(i, 11, 10) != 0 { return Err(Undefined); }
            let a = c.x[rn as usize].wrapping_add(sext(bits(i, 20, 12) as u64, 9) as u64);
            return plain(c, rt, a, size, bits(i, 23, 22));
        }
        5 => {
            let mode = bits(i, 24, 23);
            let l = bit(i, 22);
            let rt2 = bits(i, 14, 10);
            let sz = if v { size + 2 } else { 2 + (size >> 1) };
            let off = (sext(bits(i, 21, 15) as u64, 7) << sz) as u64;
            let base = c.x[rn as usize];
            let a = if mode == 1 { base } else { base.wrapping_add(off) };
            let b = a.wrapping_add(1 << sz);
            match (v, l) {
                (true, true) => { vload(c, rt, a, sz); vload(c, rt2, b, sz) }
                (true, false) => { vstore(c, rt, a, sz); vstore(c, rt2, b, sz) }
                (false, true) => {
                    let (mut p, mut q) = (load(a, sz), load(b, sz));
                    if size == 1 { p = p as i32 as i64 as u64; q = q as i32 as i64 as u64; }
                    c.w(rt, p);
                    c.w(rt2, q);
                }
                (false, false) => { store(a, sz, c.r(rt)); store(b, sz, c.r(rt2)) }
            }
            if mode & 1 != 0 { c.x[rn as usize] = base.wrapping_add(off); }
        }
        7 => {
            let opc = bits(i, 23, 22);
            let scale = if v { (opc >> 1) << 2 | size } else { size };
            let base = c.x[rn as usize];
            let mut back = None;
            let a = if bit(i, 24) {
                base.wrapping_add((bits(i, 21, 10) as u64) << scale)
            } else if bit(i, 21) {
                match bits(i, 11, 10) {
                    0 if !v => return atomic(c, i),
                    2 => {
                        let n = if bit(i, 12) { scale } else { 0 };
                        base.wrapping_add(extend(c.r(bits(i, 20, 16)), bits(i, 15, 13), n))
                    }
                    _ => return Err(Undefined),
                }
            } else {
                let off = sext(bits(i, 20, 12) as u64, 9) as u64;
                let moved = base.wrapping_add(off);
                match bits(i, 11, 10) {
                    1 => { back = Some(moved); base }
                    3 => { back = Some(moved); moved }
                    _ => moved,
                }
            };
            if v {
                if scale > 4 { return Err(Undefined); }
                if opc & 1 != 0 { vload(c, rt, a, scale) } else { vstore(c, rt, a, scale) }
            } else {
                if size == 3 && opc == 2 && back.is_some() { return Err(Undefined); }
                plain(c, rt, a, size, opc)?;
            }
            if let Some(b) = back { c.x[rn as usize] = b; }
        }
        _ => return Err(Undefined),
    }
    Ok(())
}

unsafe fn plain(c: &mut Cpu, rt: u32, a: u64, size: u32, opc: u32) -> Step {
    match opc {
        0 => store(a, size, c.r(rt)),
        1 => c.w(rt, load(a, size)),
        _ if size == 3 => {} // PRFM
        2 => c.w(rt, sext(load(a, size), 8 << size) as u64),
        _ if size == 2 => return Err(Undefined),
        _ => c.w(rt, sext(load(a, size), 8 << size) as u32 as u64),
    }
    Ok(())
}

unsafe fn exclusive(c: &mut Cpu, i: u32) -> Step {
    let (rt, rn, rt2, rs) = (bits(i, 4, 0), bits(i, 9, 5), bits(i, 14, 10), bits(i, 20, 16));
    let size = bits(i, 31, 30);
    let a = c.x[rn as usize];
    let l = bit(i, 22);
    match (bit(i, 23), bit(i, 21)) {
        (false, false) if l => {
            let v = load(a, size);
            std::sync::atomic::fence(SeqCst);
            c.ex_addr = a;
            c.ex_val = [v, 0];
            c.w(rt, v);
        }
        (false, false) => {
            let ok = c.ex_addr == a && a != 0 && cas(a, size, c.ex_val[0], c.r(rt)).is_ok();
            c.ex_addr = 0;
            c.w(rs, !ok as u64);
        }
        (false, true) if size >= 2 => {
            if l {
                let v = if size == 3 {
                    // Lectura atómica de 16 bytes.
                    match cas128(a, [0, 0], [0, 0]) { Ok(v) | Err(v) => v }
                } else {
                    let v = load(a, 3);
                    [v as u32 as u64, v >> 32]
                };
                c.ex_addr = a;
                c.ex_val = v;
                c.w(rt, v[0]);
                c.w(rt2, v[1]);
            } else {
                let (p, q) = (c.r(rt), c.r(rt2));
                let ok = c.ex_addr == a && a != 0 && if size == 3 {
                    cas128(a, c.ex_val, [p, q]).is_ok()
                } else {
                    cas(a, 3, c.ex_val[0] | c.ex_val[1] << 32, p as u32 as u64 | q << 32).is_ok()
                };
                c.ex_addr = 0;
                c.w(rs, !ok as u64);
            }
        }
        (false, true) => {
            // CASP
            if rs & 1 != 0 || rt & 1 != 0 { return Err(Undefined); }
            let (o, n) = ([c.r(rs), c.r(rs + 1)], [c.r(rt), c.r(rt + 1)]);
            let v = if size == 1 {
                match cas128(a, o, n) { Ok(v) | Err(v) => v }
            } else {
                let v = match cas(a, 3, o[0] as u32 as u64 | o[1] << 32, n[0] as u32 as u64 | n[1] << 32) { Ok(v) | Err(v) => v };
                [v as u32 as u64, v >> 32]
            };
            c.w(rs, v[0]);
            c.w(rs + 1, v[1]);
        }
        (true, false) => {
            if l {
                let v = load(a, size);
                std::sync::atomic::fence(SeqCst);
                c.w(rt, v);
            } else {
                std::sync::atomic::fence(SeqCst);
                store(a, size, c.r(rt));
                std::sync::atomic::fence(SeqCst);
            }
        }
        (true, true) => {
            let v = match cas(a, size, c.r(rs), c.r(rt)) { Ok(v) | Err(v) => v };
            c.w(rs, v);
        }
    }
    Ok(())
}

unsafe fn atomic(c: &mut Cpu, i: u32) -> Step {
    let (rt, rn, rs) = (bits(i, 4, 0), bits(i, 9, 5), bits(i, 20, 16));
    let size = bits(i, 31, 30);
    let a = c.x[rn as usize];
    let op = bits(i, 15, 12);
    if op == 12 {
        // LDAPR
        let v = load(a, size);
        c.w(rt, v);
        return Ok(());
    }
    if op > 8 { return Err(Undefined); }
    let s = c.r(rs);
    let n = 8 << size;
    let mut old = load(a, size);
    loop {
        let (so, ss) = (sext(old, n), sext(s, n));
        let (uo, us) = (old, if n == 64 { s } else { s & ((1 << n) - 1) });
        let new = match op {
            0 => old.wrapping_add(s),
            1 => old & !s,
            2 => old ^ s,
            3 => old | s,
            4 => so.max(ss) as u64,
            5 => so.min(ss) as u64,
            6 => uo.max(us),
            7 => uo.min(us),
            _ => s,
        };
        match cas(a, size, old, new) {
            Ok(_) => break,
            Err(v) => old = v,
        }
    }
    c.w(rt, old);
    Ok(())
}

fn crc32(mut crc: u32, v: u64, bytes: u32, poly: u32) -> u32 {
    for k in 0..bytes {
        crc ^= (v >> (8 * k)) as u8 as u32;
        for _ in 0..8 { crc = crc >> 1 ^ if crc & 1 != 0 { poly } else { 0 }; }
    }
    crc
}

fn dp_reg(c: &mut Cpu, i: u32) -> Step {
    let sf = bit(i, 31);
    let (rd, rn, rm) = (bits(i, 4, 0), bits(i, 9, 5), bits(i, 20, 16));
    let cut = |v: u64| if sf { v } else { v as u32 as u64 };
    let top = if sf { 63 } else { 31 };
    match bits(i, 28, 24) {
        0b01010 => {
            let n = bits(i, 15, 10);
            if n > top { return Err(Undefined); }
            let mut b = shift(c.r(rm), bits(i, 23, 22), n, sf);
            if bit(i, 21) { b = !b; }
            let a = c.r(rn);
            let op = bits(i, 30, 29);
            let r = cut(match op { 1 => a | b, 2 => a ^ b, _ => a & b });
            if op == 3 { c.set_nzcv(r >> top & 1 != 0, r == 0, false, false); }
            c.w(rd, r);
        }
        0b01011 => {
            let (sub, set) = (bit(i, 30), bit(i, 29));
            let ext = bit(i, 21);
            let b = if ext {
                if bits(i, 12, 10) > 4 { return Err(Undefined); }
                extend(c.r(rm), bits(i, 15, 13), bits(i, 12, 10))
            } else {
                if bits(i, 23, 22) == 3 || bits(i, 15, 10) > top { return Err(Undefined); }
                shift(c.r(rm), bits(i, 23, 22), bits(i, 15, 10), sf)
            };
            let a = if ext { c.x[rn as usize] } else { c.r(rn) };
            let r = if sub { add_carry(c, a, !b, 1, sf, set) } else { add_carry(c, a, b, 0, sf, set) };
            if ext && !set { c.x[rd as usize] = r } else { c.w(rd, r) }
        }
        0b11010 => match bits(i, 23, 21) {
            0 if bits(i, 15, 10) == 0 => {
                let b = c.r(rm);
                let carry = (c.flags & crate::cpu::C != 0) as u64;
                let a = c.r(rn);
                let r = add_carry(c, a, if bit(i, 30) { !b } else { b }, carry, sf, bit(i, 29));
                c.w(rd, r);
            }
            2 => {
                if c.cond(bits(i, 15, 12)) {
                    let b = if bit(i, 11) { rm as u64 } else { c.r(rm) };
                    let a = c.r(rn);
                    if bit(i, 30) { add_carry(c, a, !b, 1, sf, true) } else { add_carry(c, a, b, 0, sf, true) };
                } else {
                    c.set_nzcv_bits(bits(i, 3, 0) << 28);
                }
            }
            4 => {
                let v = if c.cond(bits(i, 15, 12)) {
                    c.r(rn)
                } else {
                    let b = c.r(rm);
                    match (bit(i, 30), bit(i, 10)) {
                        (false, false) => b,
                        (false, true) => b.wrapping_add(1),
                        (true, false) => !b,
                        (true, true) => b.wrapping_neg(),
                    }
                };
                c.w(rd, cut(v));
            }
            6 if bit(i, 30) => {
                let a = cut(c.r(rn));
                if rm != 0 {
                    // PACIA y familia sin autenticación: no hacen nada.
                    return if rm == 1 { Ok(()) } else { Err(Undefined) };
                }
                let v = match bits(i, 15, 10) {
                    0 => if sf { a.reverse_bits() } else { (a as u32).reverse_bits() as u64 },
                    1 => (a >> 8 & 0x00ff_00ff_00ff_00ff) | (a & 0x00ff_00ff_00ff_00ff) << 8,
                    2 if sf => (a as u32).swap_bytes() as u64 | ((a >> 32) as u32).swap_bytes() as u64 >> 0 << 32,
                    2 => (a as u32).swap_bytes() as u64,
                    3 if sf => a.swap_bytes(),
                    4 => if sf { a.leading_zeros() as u64 } else { (a as u32).leading_zeros() as u64 },
                    5 => {
                        if sf { ((a ^ ((a as i64) >> 1) as u64) & (!0 >> 1)).leading_zeros() as u64 - 1 }
                        else { let a = a as u32; ((a ^ ((a as i32) >> 1) as u32) & (!0 >> 1)).leading_zeros() as u64 - 1 }
                    }
                    _ => return Err(Undefined),
                };
                c.w(rd, v);
            }
            6 => {
                let (a, b) = (cut(c.r(rn)), cut(c.r(rm)));
                let v = match bits(i, 15, 10) {
                    2 => if b == 0 { 0 } else { a / b },
                    3 if sf => if b == 0 { 0 } else { (a as i64).wrapping_div(b as i64) as u64 },
                    3 => if b == 0 { 0 } else { (a as i32).wrapping_div(b as i32) as u32 as u64 },
                    op @ 8..=11 => shift(a, op - 8, b as u32 & top, sf),
                    op @ 16..=19 => crc32(a as u32, c.r(rm), 1 << (op & 3), 0xedb8_8320) as u64,
                    op @ 20..=23 => crc32(a as u32, c.r(rm), 1 << (op & 3), 0x82f6_3b78) as u64,
                    _ => return Err(Undefined),
                };
                c.w(rd, v);
            }
            _ => return Err(Undefined),
        },
        0b11011 => {
            let ra = c.r(bits(i, 14, 10));
            let (a, b) = (c.r(rn), c.r(rm));
            let sub = bit(i, 15);
            let acc = |p: u64| if sub { ra.wrapping_sub(p) } else { ra.wrapping_add(p) };
            let v = match bits(i, 23, 21) {
                0 => cut(acc(a.wrapping_mul(b))),
                1 => acc((a as i32 as i64).wrapping_mul(b as i32 as i64) as u64),
                2 => (((a as i64 as i128) * (b as i64 as i128)) >> 64) as u64,
                5 => acc((a as u32 as u64).wrapping_mul(b as u32 as u64)),
                6 => (((a as u128) * (b as u128)) >> 64) as u64,
                _ => return Err(Undefined),
            };
            c.w(rd, v);
        }
        _ => return Err(Undefined),
    }
    Ok(())
}
