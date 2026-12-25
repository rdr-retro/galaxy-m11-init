//! Coma flotante y NEON (Advanced SIMD) de ARM64.

use crate::cpu::Cpu;
use crate::interp::{bit, bits, load, sext, store, Step, Undefined};

/// Elemento `k` de `8 << es` bits.
#[inline]
fn get(v: u128, es: u32, k: u32) -> u64 {
    let b = 8 << es;
    (v >> (k * b)) as u64 & (!0u64 >> (64 - b))
}
#[inline]
fn put(v: &mut u128, es: u32, k: u32, x: u64) {
    let b = 8 << es;
    let m = (!0u64 >> (64 - b)) as u128;
    *v = *v & !(m << (k * b)) | (x as u128 & m) << (k * b);
}
fn sg(v: u128, es: u32, k: u32) -> i64 {
    sext(get(v, es, k), 8 << es)
}
fn build(es: u32, lanes: u32, mut f: impl FnMut(u32) -> u64) -> u128 {
    let mut r = 0;
    for k in 0..lanes { put(&mut r, es, k, f(k)); }
    r
}
fn ones(es: u32) -> u64 {
    !0u64 >> (64 - (8 << es))
}
fn mask(b: bool) -> u64 {
    if b { !0 } else { 0 }
}
/// Satura `v` a `8 << es` bits, con o sin signo.
fn sat(c: &mut Cpu, v: i128, es: u32, unsigned: bool) -> u64 {
    let b = 8 << es;
    let (lo, hi) = if unsigned { (0, (1i128 << b) - 1) } else { (-(1i128 << (b - 1)), (1i128 << (b - 1)) - 1) };
    let r = v.clamp(lo, hi);
    if r != v { c.fpsr |= 1 << 27; }
    r as u64
}

// ---- coma flotante ----

fn f32b(v: u64) -> f32 { f32::from_bits(v as u32) }
fn f64b(v: u64) -> f64 { f64::from_bits(v) }

/// Mínimo y máximo de ARM: un NaN gana, y -0 es menor que +0.
fn fminmax(a: f64, b: f64, max: bool, numeric: bool) -> f64 {
    if a.is_nan() || b.is_nan() {
        if numeric && !(a.is_nan() && b.is_nan()) { return if a.is_nan() { b } else { a }; }
        return if a.is_nan() { a } else { b };
    }
    if a == b { return if a.is_sign_negative() == max { b } else { a }; }
    if (a > b) == max { a } else { b }
}

/// Operación binaria de coma flotante de `es` 2 (f32) o 3 (f64).
fn fbin(op: u32, es: u32, a: u64, b: u64) -> u64 {
    if op <= DIV { return basic(op, es, a, b); }
    if op == NMUL { return fneg(es, basic(MUL, es, a, b)); }
    macro_rules! go {
        ($f:ident) => {{
            let (x, y) = ($f(a), $f(b));
            let z = match op {
                MULX => if (x == 0.0 && y.is_infinite()) || (x.is_infinite() && y == 0.0) {
                    if x.is_sign_negative() != y.is_sign_negative() { -2.0 } else { 2.0 }
                } else { x * y },
                ABD => (x - y).abs(),
                MAX => fminmax(x as f64, y as f64, true, false) as _,
                MIN => fminmax(x as f64, y as f64, false, false) as _,
                MAXNM => fminmax(x as f64, y as f64, true, true) as _,
                MINNM => fminmax(x as f64, y as f64, false, true) as _,
                RECPS => if (x == 0.0 && y.is_infinite()) || (x.is_infinite() && y == 0.0) { 2.0 } else { (-x).mul_add(y, 2.0) },
                _ => if (x == 0.0 && y.is_infinite()) || (x.is_infinite() && y == 0.0) { 1.5 } else { (-x).mul_add(y, 3.0) / 2.0 },
            };
            z.to_bits() as u64
        }};
    }
    if es == 2 { go!(f32b) } else { go!(f64b) }
}
const ADD: u32 = 0;
const SUB: u32 = 1;
const MUL: u32 = 2;
const DIV: u32 = 3;
const MULX: u32 = 4;
const ABD: u32 = 5;
const NMUL: u32 = 6;
const MAX: u32 = 7;
const MIN: u32 = 8;
const MAXNM: u32 = 9;
const MINNM: u32 = 10;
const RECPS: u32 = 11;
const RSQRTS: u32 = 12;

fn fcmp(es: u32, a: u64, b: u64) -> Option<std::cmp::Ordering> {
    if es == 2 { f32b(a).partial_cmp(&f32b(b)) } else { f64b(a).partial_cmp(&f64b(b)) }
}
fn fabs(es: u32, a: u64) -> u64 { a & (ones(es) >> 1) }
fn fneg(es: u32, a: u64) -> u64 { a ^ 1 << ((8 << es) - 1) }

/// ±a ± n·m con un solo redondeo. Con la instrucción del procesador, para que
/// los NaN salgan igual que en el código traducido.
fn fma(es: u32, a: u64, n: u64, m: u64, neg_a: bool, neg_n: bool) -> u64 {
    if !is_x86_feature_detected!("fma") {
        let a = if neg_a { fneg(es, a) } else { a };
        let n = if neg_n { fneg(es, n) } else { n };
        return if es == 2 { f32b(n).mul_add(f32b(m), f32b(a)).to_bits() as u64 } else { f64b(n).mul_add(f64b(m), f64b(a)).to_bits() };
    }
    macro_rules! go {
        ($i:literal, $f:ident) => {{
            let mut r = $f(a);
            unsafe { std::arch::asm!(concat!($i, " {}, {}, {}"), inout(xmm_reg) r, in(xmm_reg) $f(n), in(xmm_reg) $f(m), options(pure, nomem, nostack)); }
            r.to_bits() as u64
        }};
    }
    match (es, neg_a, neg_n) {
        (2, false, false) => go!("vfmadd231ss", f32b),
        (2, false, true) => go!("vfnmadd231ss", f32b),
        (2, true, false) => go!("vfmsub231ss", f32b),
        (2, true, true) => go!("vfnmsub231ss", f32b),
        (_, false, false) => go!("vfmadd231sd", f64b),
        (_, false, true) => go!("vfnmadd231sd", f64b),
        (_, true, false) => go!("vfmsub231sd", f64b),
        (_, true, true) => go!("vfnmsub231sd", f64b),
    }
}

/// Suma, resta, producto y división, sin que el compilador cambie el orden.
fn basic(op: u32, es: u32, a: u64, b: u64) -> u64 {
    macro_rules! go {
        ($i:literal, $f:ident) => {{
            let mut r = $f(a);
            unsafe { std::arch::asm!(concat!($i, " {}, {}"), inout(xmm_reg) r, in(xmm_reg) $f(b), options(pure, nomem, nostack)); }
            r.to_bits() as u64
        }};
    }
    match (es, op) {
        (2, ADD) => go!("addss", f32b),
        (2, SUB) => go!("subss", f32b),
        (2, MUL) => go!("mulss", f32b),
        (2, _) => go!("divss", f32b),
        (_, ADD) => go!("addsd", f64b),
        (_, SUB) => go!("subsd", f64b),
        (_, MUL) => go!("mulsd", f64b),
        _ => go!("divsd", f64b),
    }
}

/// Redondeo: 0 al par, 1 a +inf, 2 a -inf, 3 a cero, 4 lejos del cero.
fn round(v: f64, mode: u32) -> f64 {
    match mode {
        0 => v.round_ties_even(),
        1 => v.ceil(),
        2 => v.floor(),
        3 => v.trunc(),
        _ => v.round(),
    }
}
fn wide(es: u32, a: u64) -> f64 { if es == 2 { f32b(a) as f64 } else { f64b(a) } }
fn frint(es: u32, a: u64, mode: u32) -> u64 {
    if es == 2 { (round(f32b(a) as f64, mode) as f32).to_bits() as u64 } else { round(f64b(a), mode).to_bits() }
}
/// A entero de 32 o 64 bits, saturando (un NaN da 0), con `fbits` decimales.
fn to_int(v: f64, mode: u32, unsigned: bool, wide: bool, fbits: u32) -> u64 {
    let v = round(if fbits == 0 { v } else { v * (fbits as f64).exp2() }, mode);
    match (unsigned, wide) {
        (false, false) => v as i32 as u32 as u64,
        (false, true) => v as i64 as u64,
        (true, false) => v as u32 as u64,
        (true, true) => v as u64,
    }
}
fn from_int(v: u64, unsigned: bool, src64: bool, es: u32, fbits: u32) -> u64 {
    let k = (-(fbits as f64)).exp2();
    macro_rules! go { ($t:ty) => { match (unsigned, src64) {
        (false, false) => v as i32 as $t, (false, true) => v as i64 as $t,
        (true, false) => v as u32 as $t, (true, true) => v as $t,
    } } }
    if es == 2 { (go!(f32) * k as f32).to_bits() as u64 } else { (go!(f64) * k).to_bits() }
}

fn half_to_single(h: u16) -> f32 {
    let (s, e, m) = ((h as u32 >> 15) << 31, h as u32 >> 10 & 31, h as u32 & 0x3ff);
    match e {
        0 => { let v = m as f32 / 16_777_216.0; f32::from_bits(v.to_bits() | s) }
        31 => f32::from_bits(s | 0x7f80_0000 | m << 13 | if m != 0 { 0x40_0000 } else { 0 }),
        _ => f32::from_bits(s | (e + 112) << 23 | m << 13),
    }
}
fn double_to_half(v: f64) -> u16 {
    let s = ((v.to_bits() >> 63) as u16) << 15;
    let a = v.abs();
    if v.is_nan() { return s | 0x7e00; }
    if a >= 65520.0 { return s | 0x7c00; }
    if a < 6.103515625e-05 { return s | (a * 16_777_216.0).round_ties_even() as u16; }
    let e = (a.to_bits() >> 52) as i32 - 1023;
    let m = (a / (e as f64).exp2() * 1024.0).round_ties_even() as u32; // 1024..=2048
    s | (((e + 15) as u32) << 10).wrapping_add(m - 1024) as u16
}
fn fcvt(from: u32, to: u32, v: u64) -> u64 {
    let d = match from { 1 => half_to_single(v as u16) as f64, 2 => f32b(v) as f64, _ => f64b(v) };
    match to { 1 => double_to_half(d) as u64, 2 => (d as f32).to_bits() as u64, _ => d.to_bits() }
}

fn recip_estimate(es: u32, v: u64) -> u64 {
    let x = wide(es, v);
    if x.is_nan() { return v; }
    let r = if x.is_infinite() { 0.0f64.copysign(x) } else if x == 0.0 { f64::INFINITY.copysign(x) } else {
        let m = x.abs().to_bits();
        if x.abs() < f64::MIN_POSITIVE { return if es == 2 { (1.0 / x as f32).to_bits() as u64 } else { (1.0 / x).to_bits() }; }
        let a = 256 + (m >> 44 & 0xff) as u32;
        let b = (1u32 << 19) / (a * 2 + 1);
        let est = (b + 1) / 2; // 256..511, en 1/512 de 2^-(e+1)
        let e = (m >> 52) as i32 - 1023;
        (est as f64 / 256.0 * (-(e as f64) - 1.0).exp2()).copysign(x)
    };
    if es == 2 { (r as f32).to_bits() as u64 } else { r.to_bits() }
}
fn rsqrt_estimate(es: u32, v: u64) -> u64 {
    let x = wide(es, v);
    let r = if x.is_nan() { return v } else if x == 0.0 { f64::INFINITY.copysign(x) } else if x < 0.0 { f64::NAN } else if x.is_infinite() { 0.0 } else {
        let m = x.to_bits();
        let e = (m >> 52) as i32 - 1023;
        let f = (m >> 45 & 0x7f) as u32 | 0x80; // 1.f en 8 bits
        // Mantisa en [0.25, 1): 128..511
        let (mut a, half) = if e & 1 != 0 { (f * 2, (e + 1) / 2) } else { (f, (e + 2) / 2) };
        if e & 1 != 0 { a |= (m >> 44 & 1) as u32; }
        a = if a < 256 { a * 2 + 1 } else { ((a >> 1 << 1) + 1) * 2 };
        let mut b = 512u64;
        while a as u64 * (b + 1) * (b + 1) < 1 << 28 { b += 1; }
        ((b + 1) / 2) as f64 / 256.0 * (-(half as f64)).exp2()
    };
    if es == 2 { (r as f32).to_bits() as u64 } else { r.to_bits() }
}

fn round_mode(c: &Cpu) -> u32 { (c.fpcr >> 22 & 3) as u32 }

fn expand_imm(imm8: u32, es: u32) -> u64 {
    let (s, e, m) = ((imm8 >> 7) as u64, imm8 >> 6 & 1, (imm8 & 0x3f) as u64);
    if es == 2 { s << 31 | (if e != 0 { 0x3e00_0000 } else { 0x4000_0000 }) | m << 19 }
    else { s << 63 | (if e != 0 { 0x3fc0_0000_0000_0000 } else { 0x4000_0000_0000_0000 }) | m << 48 }
}

fn set_fcmp(c: &mut Cpu, es: u32, a: u64, b: u64) {
    use std::cmp::Ordering::*;
    match fcmp(es, a, b) {
        Some(Less) => c.set_nzcv(true, false, false, false),
        Some(Equal) => c.set_nzcv(false, true, true, false),
        Some(Greater) => c.set_nzcv(false, false, true, false),
        None => c.set_nzcv(false, false, true, true),
    }
}

fn scalar_fp(c: &mut Cpu, i: u32) -> Step {
    let (rd, rn, rm) = (bits(i, 4, 0) as usize, bits(i, 9, 5), bits(i, 20, 16));
    let ty = bits(i, 23, 22);
    let es = match ty { 0 => 2, 1 => 3, 3 => 1, _ => 9 };
    if bit(i, 24) {
        if es > 3 || es < 2 { return Err(Undefined); }
        let (n, m, a) = (get(c.v[rn as usize], es, 0), get(c.v[rm as usize], es, 0), get(c.v[bits(i, 14, 10) as usize], es, 0));
        let (o1, o0) = (bit(i, 21), bit(i, 15));
        // FMADD a+nm, FMSUB a-nm, FNMADD -a-nm, FNMSUB -a+nm
        let r = fma(es, a, n, m, o1, o1 != o0);
        c.v[rd] = r as u128;
        return Ok(());
    }
    if !bit(i, 21) || bits(i, 15, 10) == 0 {
        // Conversión con enteros (o coma fija).
        let sf = bit(i, 31);
        let (rmode, op) = (bits(i, 20, 19), bits(i, 18, 16));
        let fb = if bit(i, 21) { 0 } else { 64 - bits(i, 15, 10) };
        if ty == 2 && sf && rmode == 1 {
            // FMOV con la mitad alta.
            match op {
                6 => { let v = (c.v[rn as usize] >> 64) as u64; c.w(rd as u32, v) }
                7 => { let v = c.r(rn); put(&mut c.v[rd], 3, 1, v) }
                _ => return Err(Undefined),
            }
            return Ok(());
        }
        if es < 2 || es > 3 { return Err(Undefined); }
        let v = get(c.v[rn as usize], es, 0);
        match op {
            0 | 1 => { let r = to_int(wide(es, v), rmode, op == 1, sf, fb); c.w(rd as u32, r) }
            4 | 5 => { let r = to_int(wide(es, v), 4, op == 5, sf, fb); c.w(rd as u32, r) }
            2 | 3 => c.v[rd] = from_int(c.r(rn), op == 3, sf, es, fb) as u128,
            6 if rmode == 0 => c.w(rd as u32, v),
            7 if rmode == 0 => c.v[rd] = (c.r(rn) & ones(es)) as u128,
            _ => return Err(Undefined),
        }
        return Ok(());
    }
    let n = get(c.v[rn as usize], es.min(3), 0);
    match bits(i, 11, 10) {
        0 if bit(i, 12) => {
            if es < 2 || es > 3 { return Err(Undefined); }
            c.v[rd] = expand_imm(bits(i, 20, 13), es) as u128;
        }
        0 if bit(i, 13) => {
            if es < 2 || es > 3 { return Err(Undefined); }
            let m = if bit(i, 3) { 0 } else { get(c.v[rm as usize], es, 0) };
            set_fcmp(c, es, n, m);
        }
        0 if bit(i, 14) => {
            let op = bits(i, 20, 15);
            let r = match op {
                4 | 5 | 7 => {
                    let to = [2, 3, 9, 1][(op & 3) as usize];
                    if es > 3 { return Err(Undefined); }
                    fcvt(es, to, n)
                }
                _ if es < 2 || es > 3 => return Err(Undefined),
                0 => n,
                1 => fabs(es, n),
                2 => fneg(es, n),
                3 => if es == 2 { f32b(n).sqrt().to_bits() as u64 } else { f64b(n).sqrt().to_bits() },
                8..=11 => frint(es, n, op - 8),
                12 => frint(es, n, 4),
                14 | 15 => frint(es, n, round_mode(c)),
                _ => return Err(Undefined),
            };
            c.v[rd] = r as u128;
        }
        _ if es < 2 || es > 3 => return Err(Undefined),
        1 => {
            if c.cond(bits(i, 15, 12)) {
                let m = get(c.v[rm as usize], es, 0);
                set_fcmp(c, es, n, m);
            } else {
                c.set_nzcv_bits(bits(i, 3, 0) << 28);
            }
        }
        2 => {
            let op = *[MUL, DIV, ADD, SUB, MAX, MIN, MAXNM, MINNM, NMUL].get(bits(i, 15, 12) as usize).ok_or(Undefined)?;
            c.v[rd] = fbin(op, es, n, get(c.v[rm as usize], es, 0)) as u128;
        }
        3 => {
            let t = if c.cond(bits(i, 15, 12)) { n } else { get(c.v[rm as usize], es, 0) };
            c.v[rd] = t as u128;
        }
        _ => return Err(Undefined),
    }
    Ok(())
}

// ---- memoria ----

/// LD1..LD4, ST1..ST4: varios registros, un elemento o repetido.
pub unsafe fn structs(c: &mut Cpu, i: u32) -> Step {
    let (rt, rn, rm) = (bits(i, 4, 0), bits(i, 9, 5), bits(i, 20, 16));
    let q = bit(i, 30);
    let l = bit(i, 22);
    let base = c.x[rn as usize];
    let mut a = base;
    if bit(i, 31) { return Err(Undefined); }
    if !bit(i, 24) {
        let es = bits(i, 11, 10);
        let bytes = if q { 16 } else { 8 };
        let (regs, elems) = match bits(i, 15, 12) {
            0 => (1, 4), 2 => (4, 1), 4 => (1, 3), 6 => (3, 1), 7 => (1, 1), 8 => (1, 2), 10 => (2, 1),
            _ => return Err(Undefined),
        };
        for r in 0..regs {
            if elems == 1 {
                let t = ((rt + r) % 32) as usize;
                if l {
                    c.v[t] = if q { (a as *const u128).read_unaligned() } else { load(a, 3) as u128 };
                } else if q {
                    (a as *mut u128).write_unaligned(c.v[t]);
                } else {
                    store(a, 3, c.v[t] as u64);
                }
                a += bytes;
                continue;
            }
            let mut vals = [0u128; 4];
            for k in 0..(bytes as u32 >> es) {
                for e in 0..elems {
                    let t = ((rt + e) % 32) as usize;
                    if l { put(&mut vals[e as usize], es, k, load(a, es)) } else { store(a, es, get(c.v[t], es, k)) }
                    a += 1 << es;
                }
            }
            if l { for e in 0..elems { c.v[((rt + e) % 32) as usize] = vals[e as usize]; } }
        }
    } else {
        let op = bits(i, 15, 13);
        let elems = (op & 1) << 1 | bits(i, 21, 21);
        let size = bits(i, 11, 10);
        let (s, qb) = (bits(i, 12, 12), q as u32);
        if op >> 1 == 3 {
            if !l || s != 0 { return Err(Undefined); }
            for e in 0..=elems {
                let v = load(a, size);
                c.v[((rt + e) % 32) as usize] = build(size, (if q { 16 } else { 8 }) >> size, |_| v);
                a += 1 << size;
            }
        } else {
            let (es, idx) = match op >> 1 {
                0 => (0, qb << 3 | s << 2 | size),
                1 => (1, qb << 2 | s << 1 | size >> 1),
                _ if size & 1 == 0 => (2, qb << 1 | s),
                _ => (3, qb),
            };
            for e in 0..=elems {
                let t = ((rt + e) % 32) as usize;
                if l { put(&mut c.v[t], es, idx, load(a, es)) } else { store(a, es, get(c.v[t], es, idx)) }
                a += 1 << es;
            }
        }
    }
    if bit(i, 23) {
        c.x[rn as usize] = base.wrapping_add(if rm == 31 { a - base } else { c.x[rm as usize] });
    } else if rm != 0 {
        return Err(Undefined);
    }
    Ok(())
}

// ---- NEON ----

pub fn exec(c: &mut Cpu, i: u32) -> Step {
    let top = bits(i, 31, 24);
    if top & 0x7e == 0x1e { return scalar_fp(c, i); }
    if top & 0x80 != 0 { return Err(Undefined); }
    if top & 0x5e == 0x5e { return vector(c, i, true); }
    if top & 0x1e == 0x0e { return vector(c, i, false); }
    Err(Undefined)
}

fn vector(c: &mut Cpu, i: u32, scalar: bool) -> Step {
    let q = bit(i, 30) && !scalar;
    let (rd, rn, rm) = (bits(i, 4, 0) as usize, bits(i, 9, 5) as usize, bits(i, 20, 16) as usize);
    let u = bit(i, 29);
    let size = bits(i, 23, 22);
    let bytes = if q { 16 } else { 8 };
    // En los escalares, un solo elemento.
    let lanes = |es: u32| if scalar { 1 } else { bytes >> es };
    let (n, m, d) = (c.v[rn], c.v[rm], c.v[rd]);

    if bit(i, 24) {
        if !bit(i, 10) { return by_element(c, i, scalar); }
        if bit(i, 23) { return Err(Undefined); }
        if bits(i, 22, 19) == 0 && !scalar { return mod_imm(c, i); }
        return shift_imm(c, i, scalar);
    }
    if bit(i, 21) {
        if bit(i, 10) { return three_same(c, i, scalar); }
        if !bit(i, 11) { return three_diff(c, i, scalar); }
        return match bits(i, 20, 17) {
            0 => two_misc(c, i, scalar),
            8 => across(c, i, scalar),
            _ => Err(Undefined), // criptografía: no se anuncia en HWCAP
        };
    }
    if bit(i, 15) {
        if bit(i, 10) && !scalar && bits(i, 14, 11) == 2 && size == 2 {
            // SDOT, UDOT
            c.v[rd] = build(2, lanes(2), |k| dot(get(d, 2, k), get(n, 2, k), get(m, 2, k), u));
            return Ok(());
        }
        return Err(Undefined);
    }
    if bit(i, 10) {
        // Copias entre elementos y registros.
        if size != 0 { return Err(Undefined); }
        let imm5 = bits(i, 20, 16);
        if imm5 & 15 == 0 { return Err(Undefined); }
        let es = imm5.trailing_zeros();
        let idx = imm5 >> (es + 1);
        let imm4 = bits(i, 14, 11);
        if u {
            let v = get(n, es, imm4 >> es);
            put(&mut c.v[rd], es, idx, v);
            return Ok(());
        }
        match imm4 {
            0 => { let v = get(n, es, idx); c.v[rd] = build(es, lanes(es), |_| v) }
            1 => { let v = c.r(rn as u32); c.v[rd] = build(es, lanes(es), |_| v) }
            3 => { let v = c.r(rn as u32); put(&mut c.v[rd], es, idx, v) }
            5 if es < 2 || (es == 2 && q) => { let v = sg(n, es, idx) as u64; c.w(rd as u32, if q { v } else { v as u32 as u64 }) }
            7 if q == (es == 3) => c.w(rd as u32, get(n, es, idx)),
            _ => return Err(Undefined),
        }
        return Ok(());
    }
    if scalar { return Err(Undefined); }
    if u {
        // EXT
        let k = bits(i, 14, 11);
        if size != 0 || (!q && k > 7) { return Err(Undefined); }
        c.v[rd] = build(0, bytes, |j| { let p = j + k; if p < bytes { get(n, 0, p) } else { get(m, 0, p - bytes) } });
        return Ok(());
    }
    if bit(i, 11) {
        let es = size;
        let l = lanes(es);
        let odd = bit(i, 14) as u32;
        c.v[rd] = match bits(i, 13, 12) {
            1 => build(es, l, |k| { let p = k * 2 + odd; if p < l { get(n, es, p) } else { get(m, es, p - l) } }),
            2 => build(es, l, |k| get(if k & 1 == 0 { n } else { m }, es, (k & !1) + odd)),
            3 => build(es, l, |k| get(if k & 1 == 0 { n } else { m }, es, k / 2 + odd * l / 2)),
            _ => return Err(Undefined),
        };
        return Ok(());
    }
    // TBL, TBX
    if size != 0 { return Err(Undefined); }
    let len = bits(i, 14, 13) + 1;
    let regs = [n, c.v[(rn + 1) % 32], c.v[(rn + 2) % 32], c.v[(rn + 3) % 32]];
    c.v[rd] = build(0, bytes, |k| {
        let j = get(m, 0, k) as u32;
        if j < 16 * len { get(regs[(j / 16) as usize], 0, j % 16) } else if bit(i, 12) { get(d, 0, k) } else { 0 }
    });
    Ok(())
}

fn dot(d: u64, a: u64, b: u64, u: bool) -> u64 {
    (0..4).fold(d as u32, |s, k| {
        let (x, y) = ((a >> (8 * k)) as u8, (b >> (8 * k)) as u8);
        s.wrapping_add(if u { x as u32 * y as u32 } else { (x as i8 as i32 * y as i8 as i32) as u32 })
    }) as u64
}

fn mod_imm(c: &mut Cpu, i: u32) -> Step {
    let q = bit(i, 30);
    let op = bit(i, 29);
    let rd = bits(i, 4, 0) as usize;
    let b = (bits(i, 18, 16) << 5 | bits(i, 9, 5)) as u64;
    let cm = bits(i, 15, 12);
    let r2 = |v: u64| v << 32 | v;
    let r4 = |v: u64| r2(v << 16 | v);
    if bit(i, 11) && cm != 15 { return Err(Undefined); }
    let v = match cm {
        0..=7 => r2(b << (8 * (cm >> 1))),
        8..=11 => r4(b << (8 * (cm >> 1 & 1))),
        12 => r2(b << 8 | 0xff),
        13 => r2(b << 16 | 0xffff),
        14 if op => (0..8).fold(0, |v, k| v | if b >> k & 1 != 0 { 0xff << (8 * k) } else { 0 }),
        14 => r4(b << 8 | b),
        _ if op => expand_imm(b as u32, 3),
        _ => r2(expand_imm(b as u32, 2)),
    };
    let w = v as u128 | (v as u128) << 64;
    let d = c.v[rd];
    let r = if cm < 12 && cm & 1 != 0 { if op { d & !w } else { d | w } } else if op && cm < 14 { !w } else { w };
    c.v[rd] = if q { r } else { r as u64 as u128 };
    Ok(())
}

/// Desplaza a la derecha con redondeo opcional, sin perder precisión.
fn shr(v: i128, n: u32, rnd: bool) -> i128 {
    if rnd && n > 0 { (v + (1i128 << (n - 1))) >> n } else { v >> n }
}

fn shift_imm(c: &mut Cpu, i: u32, scalar: bool) -> Step {
    let q = bit(i, 30) && !scalar;
    let u = bit(i, 29);
    let (rd, rn) = (bits(i, 4, 0) as usize, bits(i, 9, 5) as usize);
    let immhb = bits(i, 22, 16);
    let immh = immhb >> 3;
    if immh == 0 { return Err(Undefined); }
    let es = 31 - immh.leading_zeros();
    let b = 8u32 << es;
    let right = 2 * b - immhb;
    let left = immhb - b;
    let lanes = if scalar { 1 } else { (if q { 16 } else { 8 }) >> es };
    let (n, d) = (c.v[rn], c.v[rd]);
    let val = |k: u32| if u { get(n, es, k) as i128 } else { sg(n, es, k) as i128 };
    let op = bits(i, 15, 11);
    let r = match op {
        0 | 2 | 4 | 6 => build(es, lanes, |k| {
            let s = shr(val(k), right, op & 4 != 0) as u64;
            if op & 2 != 0 { get(d, es, k).wrapping_add(s) } else { s }
        }),
        8 if u => build(es, lanes, |k| {
            let keep = if right == b { ones(es) } else { !(ones(es) >> right) };
            get(d, es, k) & keep | if right == b { 0 } else { get(n, es, k) >> right }
        }),
        10 => build(es, lanes, |k| get(n, es, k) << left | if u { get(d, es, k) & ((1u64 << left) - 1) } else { 0 }),
        12 | 14 => {
            let mut r = 0;
            for k in 0..lanes {
                let v = if op == 12 { sg(n, es, k) as i128 } else { val(k) };
                let s = sat(c, v << left, es, u);
                put(&mut r, es, k, s);
            }
            r
        }
        16..=19 => {
            if es > 2 { return Err(Undefined); }
            // Estrechar: el origen tiene el doble de ancho.
            let mut r = if bit(i, 30) && !scalar { d as u64 as u128 } else { 0 };
            let from = if bit(i, 30) && !scalar { 8 >> es } else { 0 };
            for k in 0..if scalar { 1 } else { 8 >> es } {
                let rnd = op & 1 != 0;
                let s = match op {
                    16 | 17 if !u => shr(get(n, es + 1, k) as i128, right, rnd) as u64,
                    16 | 17 => sat(c, shr(sg(n, es + 1, k) as i128, right, rnd), es, true),
                    _ if u => sat(c, shr(get(n, es + 1, k) as i128, right, rnd), es, true),
                    _ => sat(c, shr(sg(n, es + 1, k) as i128, right, rnd), es, false),
                };
                put(&mut r, es, from + k, s);
            }
            r
        }
        20 => {
            if es > 2 || scalar { return Err(Undefined); }
            let from = if bit(i, 30) { 8 >> es } else { 0 };
            build(es + 1, 8 >> es, |k| (val(from + k) as u64) << left)
        }
        28 if es >= 2 => build(es, lanes, |k| from_int(get(n, es, k), u, es == 3, es, right)),
        31 if es >= 2 => build(es, lanes, |k| to_int(wide(es, get(n, es, k)), 3, u, es == 3, right)),
        _ => return Err(Undefined),
    };
    c.v[rd] = r;
    Ok(())
}

fn three_same(c: &mut Cpu, i: u32, scalar: bool) -> Step {
    let q = bit(i, 30) && !scalar;
    let u = bit(i, 29);
    let (rd, rn, rm) = (bits(i, 4, 0) as usize, bits(i, 9, 5) as usize, bits(i, 20, 16) as usize);
    let size = bits(i, 23, 22);
    let (n, m, d) = (c.v[rn], c.v[rm], c.v[rd]);
    let bytes = if q { 16 } else { 8 };
    let op = bits(i, 15, 11);
    let cut = |v: u128| if q { v } else { v as u64 as u128 };
    if op == 3 {
        c.v[rd] = cut(match (u, size) {
            (false, 0) => n & m,
            (false, 1) => n & !m,
            (false, 2) => n | m,
            (false, _) => n | !m,
            (true, 0) => n ^ m,
            (true, 1) => d & n | !d & m,
            (true, 2) => d & !m | n & m,
            (true, _) => d & m | n & !m,
        });
        return Ok(());
    }
    if op >= 24 {
        let es = 2 + (size & 1);
        let a = size >> 1 != 0;
        let l = if scalar { 1 } else { bytes >> es };
        let (gn, gm, gd) = (|k| get(n, es, k), |k| get(m, es, k), |k| get(d, es, k));
        let bin = |o: u32| build(es, l, |k| fbin(o, es, gn(k), gm(k)));
        let pair = |o: u32| build(es, l, |k| {
            let p = 2 * k;
            let at = |p: u32| if p < l { gn(p) } else { gm(p - l) };
            fbin(o, es, at(p), at(p + 1))
        });
        use std::cmp::Ordering::*;
        c.v[rd] = match (op, u, a) {
            (24, false, false) => bin(MAXNM),
            (24, false, true) => bin(MINNM),
            (24, true, false) => pair(MAXNM),
            (24, true, true) => pair(MINNM),
            (25, false, _) => build(es, l, |k| fma(es, gd(k), gn(k), gm(k), false, a)),
            (26, false, false) => bin(ADD),
            (26, false, true) => bin(SUB),
            (26, true, false) => pair(ADD),
            (26, true, true) => bin(ABD),
            (27, false, false) => bin(MULX),
            (27, true, false) => bin(MUL),
            (28, false, false) => build(es, l, |k| mask(fcmp(es, gn(k), gm(k)) == Some(Equal))),
            (28, true, false) => build(es, l, |k| mask(matches!(fcmp(es, gn(k), gm(k)), Some(Equal | Greater)))),
            (28, true, true) => build(es, l, |k| mask(fcmp(es, gn(k), gm(k)) == Some(Greater))),
            (29, true, false) => build(es, l, |k| mask(matches!(fcmp(es, fabs(es, gn(k)), fabs(es, gm(k))), Some(Equal | Greater)))),
            (29, true, true) => build(es, l, |k| mask(fcmp(es, fabs(es, gn(k)), fabs(es, gm(k))) == Some(Greater))),
            (30, false, false) => bin(MAX),
            (30, false, true) => bin(MIN),
            (30, true, false) => pair(MAX),
            (30, true, true) => pair(MIN),
            (31, false, false) => bin(RECPS),
            (31, false, true) => bin(RSQRTS),
            (31, true, false) => bin(DIV),
            _ => return Err(Undefined),
        };
        return Ok(());
    }
    let es = size;
    if es == 3 && !q && !scalar { return Err(Undefined); }
    let l = if scalar { 1 } else { bytes >> es };
    let (gn, gm, gd) = (|k| get(n, es, k), |k| get(m, es, k), |k| get(d, es, k));
    let wn = |k| if u { get(n, es, k) as i128 } else { sg(n, es, k) as i128 };
    let wm = |k| if u { get(m, es, k) as i128 } else { sg(m, es, k) as i128 };
    let at = |p: u32| if p < l { wn(p) } else { wm(p - l) };
    let r = match op {
        0 => build(es, l, |k| ((wn(k) + wm(k)) >> 1) as u64),
        2 => build(es, l, |k| ((wn(k) + wm(k) + 1) >> 1) as u64),
        4 => build(es, l, |k| ((wn(k) - wm(k)) >> 1) as u64),
        1 | 5 => {
            let mut r = 0;
            for k in 0..l {
                let v = if op == 1 { wn(k) + wm(k) } else { wn(k) - wm(k) };
                let s = sat(c, v, es, u);
                put(&mut r, es, k, s);
            }
            r
        }
        6 => build(es, l, |k| mask(wn(k) > wm(k))),
        7 => build(es, l, |k| mask(wn(k) >= wm(k))),
        8..=11 => {
            let mut r = 0;
            for k in 0..l {
                let sh = gm(k) as i8 as i32;
                let v = wn(k);
                let (sats, rnd) = (op & 1 != 0, op & 2 != 0);
                let b = 8i32 << es;
                let s = if sh >= 0 {
                    if sats {
                        if sh >= b { if v == 0 { 0 } else { sat(c, if v < 0 { i128::MIN } else { i128::MAX }, es, u) } }
                        else { sat(c, v << sh, es, u) }
                    } else if sh >= b { 0 } else { (v << sh) as u64 }
                } else {
                    let s = shr(v, (-sh).min(100) as u32, rnd);
                    if sats { sat(c, s, es, u) } else { s as u64 }
                };
                put(&mut r, es, k, s);
            }
            r
        }
        12 => build(es, l, |k| wn(k).max(wm(k)) as u64),
        13 => build(es, l, |k| wn(k).min(wm(k)) as u64),
        14 => build(es, l, |k| (wn(k) - wm(k)).unsigned_abs() as u64),
        15 => build(es, l, |k| gd(k).wrapping_add((wn(k) - wm(k)).unsigned_abs() as u64)),
        16 => build(es, l, |k| if u { gn(k).wrapping_sub(gm(k)) } else { gn(k).wrapping_add(gm(k)) }),
        17 => build(es, l, |k| mask(if u { gn(k) == gm(k) } else { gn(k) & gm(k) != 0 })),
        18 => build(es, l, |k| { let p = gn(k).wrapping_mul(gm(k)); if u { gd(k).wrapping_sub(p) } else { gd(k).wrapping_add(p) } }),
        19 if u && es == 0 => build(0, l, |k| clmul(gn(k), gm(k)) as u64),
        19 if !u => build(es, l, |k| gn(k).wrapping_mul(gm(k))),
        20 => build(es, l, |k| at(2 * k).max(at(2 * k + 1)) as u64),
        21 => build(es, l, |k| at(2 * k).min(at(2 * k + 1)) as u64),
        22 if es == 1 || es == 2 => {
            let mut r = 0;
            for k in 0..l { let s = qdmulh(c, sg(n, es, k), sg(m, es, k), es, u); put(&mut r, es, k, s) }
            r
        }
        23 if !u => build(es, l, |k| at(2 * k).wrapping_add(at(2 * k + 1)) as u64),
        _ => return Err(Undefined),
    };
    c.v[rd] = r;
    Ok(())
}

fn qdmulh(c: &mut Cpu, a: i64, b: i64, es: u32, rnd: bool) -> u64 {
    let bitsn = 8 << es;
    let p = 2 * a as i128 * b as i128 + if rnd { 1i128 << (bitsn - 1) } else { 0 };
    sat(c, p >> bitsn, es, false)
}

fn clmul(a: u64, b: u64) -> u128 {
    (0..64).fold(0, |r, k| if b >> k & 1 != 0 { r ^ (a as u128) << k } else { r })
}

fn three_diff(c: &mut Cpu, i: u32, scalar: bool) -> Step {
    let hi = bit(i, 30) && !scalar;
    let u = bit(i, 29);
    let (rd, rn, rm) = (bits(i, 4, 0) as usize, bits(i, 9, 5) as usize, bits(i, 20, 16) as usize);
    let es = bits(i, 23, 22);
    let (n, m, d) = (c.v[rn], c.v[rm], c.v[rd]);
    let op = bits(i, 15, 12);
    if op == 14 {
        let (a, b) = if hi { (n >> 64, m >> 64) } else { (n, m) };
        c.v[rd] = match es {
            0 => build(1, 8, |k| clmul(get(a, 0, k), get(b, 0, k)) as u64),
            3 => clmul(a as u64, b as u64),
            _ => return Err(Undefined),
        };
        return Ok(());
    }
    if es == 3 { return Err(Undefined); }
    let l = if scalar { 1 } else { 8 >> es };
    let from = if hi { l } else { 0 };
    let g = |v: u128, es: u32, k: u32| if u { get(v, es, k) as i128 } else { sg(v, es, k) as i128 };
    if op == 4 || op == 6 {
        let mut r = if hi { d as u64 as u128 } else { 0 };
        let b = 8 << es;
        for k in 0..l {
            let (x, y) = (get(n, es + 1, k), get(m, es + 1, k));
            let s = if op == 4 { x.wrapping_add(y) } else { x.wrapping_sub(y) };
            let s = if u { s.wrapping_add(1 << (b - 1)) } else { s };
            put(&mut r, es, from + k, s >> b);
        }
        c.v[rd] = r;
        return Ok(());
    }
    if matches!(op, 9 | 11 | 13) && (u || es == 0) { return Err(Undefined); }
    let mut r = 0;
    for k in 0..l {
        let (x, y) = (g(n, es, from + k), g(m, es, from + k));
        let a = g(d, es + 1, k);
        let v = match op {
            0 => x + y,
            1 => g(n, es + 1, k) + y,
            2 => x - y,
            3 => g(n, es + 1, k) - y,
            5 => a + (x - y).abs(),
            7 => (x - y).abs(),
            8 => a + x * y,
            10 => a - x * y,
            12 => x * y,
            9 | 11 | 13 => {
                let p = sat(c, 2 * x * y, es + 1, false);
                let p = sext(p, 16 << es) as i128;
                let v = match op { 9 => a + p, 11 => a - p, _ => p };
                sat(c, v, es + 1, false) as i128
            }
            _ => return Err(Undefined),
        };
        put(&mut r, es + 1, k, v as u64);
    }
    c.v[rd] = r;
    Ok(())
}

fn by_element(c: &mut Cpu, i: u32, scalar: bool) -> Step {
    let hi = bit(i, 30) && !scalar;
    let u = bit(i, 29);
    let (rd, rn) = (bits(i, 4, 0) as usize, bits(i, 9, 5) as usize);
    let size = bits(i, 23, 22);
    let op = bits(i, 15, 12);
    let (h, l, mb) = (bits(i, 11, 11), bits(i, 21, 21), bits(i, 20, 20));
    let bytes = if hi { 16 } else { 8 };
    let (n, d) = (c.v[rn], c.v[rd]);
    if matches!(op, 1 | 5 | 9) {
        if size < 2 { return Err(Undefined); }
        let es = size;
        let rm = (mb << 4 | bits(i, 19, 16)) as usize;
        let e = get(c.v[rm], es, if es == 2 { h << 1 | l } else { h });
        let lanes = if scalar { 1 } else { bytes >> es };
        c.v[rd] = build(es, lanes, |k| {
            let x = get(n, es, k);
            match op {
                9 => fbin(if u { MULX } else { MUL }, es, x, e),
                _ => fma(es, get(d, es, k), e, x, false, op == 5),
            }
        });
        return Ok(());
    }
    if op == 14 {
        let rm = (mb << 4 | bits(i, 19, 16)) as usize;
        let e = get(c.v[rm], 2, h << 1 | l);
        c.v[rd] = build(2, bytes >> 2, |k| dot(get(d, 2, k), get(n, 2, k), e, u));
        return Ok(());
    }
    let es = size;
    let (rm, idx) = match es {
        1 => (bits(i, 19, 16), h << 2 | l << 1 | mb),
        2 => (mb << 4 | bits(i, 19, 16), h << 1 | l),
        _ => return Err(Undefined),
    };
    let e = c.v[rm as usize];
    match op {
        0 | 4 | 8 => {
            if (op == 8) == u { return Err(Undefined); }
            let y = get(e, es, idx);
            c.v[rd] = build(es, bytes >> es, |k| {
                let p = get(n, es, k).wrapping_mul(y);
                match op { 0 => get(d, es, k).wrapping_add(p), 4 => get(d, es, k).wrapping_sub(p), _ => p }
            });
        }
        12 | 13 if !u => {
            let y = sg(e, es, idx);
            let mut r = 0;
            for k in 0..if scalar { 1 } else { bytes >> es } {
                let s = qdmulh(c, sg(n, es, k), y, es, op == 13);
                put(&mut r, es, k, s);
            }
            c.v[rd] = r;
        }
        2 | 3 | 6 | 7 | 10 | 11 => {
            let lanes = if scalar { 1 } else { 8 >> es };
            let from = if hi { lanes } else { 0 };
            let g = |v: u128, es: u32, k: u32| if u { get(v, es, k) as i128 } else { sg(v, es, k) as i128 };
            let y = g(e, es, idx);
            let mut r = 0;
            for k in 0..lanes {
                let x = g(n, es, from + k);
                let a = g(d, es + 1, k);
                let v = match op {
                    2 => a + x * y,
                    6 => a - x * y,
                    10 => x * y,
                    _ => {
                        let p = sat(c, 2 * x * y, es + 1, false);
                        let p = sext(p, 16 << es) as i128;
                        let v = match op { 3 => a + p, 7 => a - p, _ => p };
                        sat(c, v, es + 1, false) as i128
                    }
                };
                put(&mut r, es + 1, k, v as u64);
            }
            c.v[rd] = r;
        }
        _ => return Err(Undefined),
    }
    Ok(())
}

fn two_misc(c: &mut Cpu, i: u32, scalar: bool) -> Step {
    let q = bit(i, 30) && !scalar;
    let u = bit(i, 29);
    let (rd, rn) = (bits(i, 4, 0) as usize, bits(i, 9, 5) as usize);
    let size = bits(i, 23, 22);
    let op = bits(i, 16, 12);
    let bytes = if q { 16 } else { 8 };
    let (n, d) = (c.v[rn], c.v[rd]);
    let es = size;
    let l = if scalar { 1 } else { bytes >> es };
    let gn = |k| get(n, es, k);
    let sn = |k| sg(n, es, k);
    let fes = 2 + (size & 1);
    let a = size >> 1 != 0;
    let fl = if scalar { 1 } else { bytes >> fes };
    let fnn = |k| get(n, fes, k);
    use std::cmp::Ordering::*;
    let fcm = |f: &dyn Fn(Option<std::cmp::Ordering>) -> bool| build(fes, fl, |k| mask(f(fcmp(fes, fnn(k), 0))));
    let r = match op {
        0 | 1 => {
            // REV64, REV32, REV16
            let g = match (op, u) { (0, false) => 3, (0, true) => 2, (1, false) => 1, _ => return Err(Undefined) };
            if es >= g { return Err(Undefined); }
            let per = 1 << (g - es);
            build(es, l, |k| gn(k ^ (per - 1)))
        }
        2 | 6 => {
            if es == 3 { return Err(Undefined); }
            let w = |k: u32| if u { gn(k) as i128 } else { sn(k) as i128 };
            build(es + 1, l / 2, |k| {
                let s = (w(2 * k) + w(2 * k + 1)) as u64;
                if op == 6 { get(d, es + 1, k).wrapping_add(s) } else { s }
            })
        }
        3 => {
            let mut r = 0;
            for k in 0..l {
                let v = if u { get(d, es, k) as i128 + sn(k) as i128 } else { sg(d, es, k) as i128 + gn(k) as i128 };
                let s = sat(c, v, es, u);
                put(&mut r, es, k, s);
            }
            r
        }
        4 => {
            let b = 8 << es;
            build(es, l, |k| {
                let v = gn(k);
                let z = |v: u64| (v << (64 - b)).leading_zeros().min(b) as u64;
                if u { z(v) } else { z((v ^ (sn(k) >> 1) as u64) & (ones(es) >> 1)) - 1 }
            })
        }
        5 if !u => build(0, bytes, |k| (get(n, 0, k) as u8).count_ones() as u64),
        5 if size == 0 => if q { !n } else { !n as u64 as u128 },
        5 => build(0, bytes, |k| (get(n, 0, k) as u8).reverse_bits() as u64),
        7 => {
            let mut r = 0;
            for k in 0..l {
                let v = sn(k) as i128;
                let s = sat(c, if u { -v } else { v.abs() }, es, false);
                put(&mut r, es, k, s);
            }
            r
        }
        8 => build(es, l, |k| mask(if u { sn(k) >= 0 } else { sn(k) > 0 })),
        9 => build(es, l, |k| mask(if u { sn(k) <= 0 } else { sn(k) == 0 })),
        10 if !u => build(es, l, |k| mask(sn(k) < 0)),
        11 => build(es, l, |k| if u { sn(k).wrapping_neg() } else { sn(k).wrapping_abs() } as u64),
        18 | 20 => {
            if es == 3 { return Err(Undefined); }
            let mut r = if q { d as u64 as u128 } else { 0 };
            let from = if q { 8 >> es } else { 0 };
            for k in 0..if scalar { 1 } else { 8 >> es } {
                let s = match (op, u) {
                    (18, false) => get(n, es + 1, k),
                    (18, true) => sat(c, sg(n, es + 1, k) as i128, es, true),
                    (_, false) => sat(c, sg(n, es + 1, k) as i128, es, false),
                    _ => sat(c, get(n, es + 1, k) as i128, es, true),
                };
                put(&mut r, es, from + k, s);
            }
            r
        }
        19 if u && es < 3 => {
            let from = if q { 8 >> es } else { 0 };
            build(es + 1, 8 >> es, |k| gn(from + k) << (8 << es))
        }
        12 if a => fcm(&|o| if u { matches!(o, Some(Equal | Greater)) } else { o == Some(Greater) }),
        13 if a => fcm(&|o| if u { matches!(o, Some(Equal | Less)) } else { o == Some(Equal) }),
        14 if a && !u => fcm(&|o| o == Some(Less)),
        15 if a => build(fes, fl, |k| if u { fneg(fes, fnn(k)) } else { fabs(fes, fnn(k)) }),
        22 if !a => {
            // FCVTN: a la mitad del ancho.
            let to = 1 + (size & 1);
            let mut r = if q { d as u64 as u128 } else { 0 };
            let from = if q { 8 >> to } else { 0 };
            for k in 0..if scalar { 1 } else { 8 >> to } { put(&mut r, to, from + k, fcvt(to + 1, to, get(n, to + 1, k))); }
            r
        }
        23 if !a && !u => {
            let fr = 1 + (size & 1);
            let from = if q { 8 >> fr } else { 0 };
            build(fr + 1, 8 >> fr, |k| fcvt(fr, fr + 1, get(n, fr, from + k)))
        }
        24 | 25 => {
            let mode = match (op, u, a) {
                (24, false, false) => 0,
                (24, true, false) => 4,
                (24, false, true) => 1,
                (25, false, false) => 2,
                (25, false, true) => 3,
                (25, true, _) => round_mode(c),
                _ => return Err(Undefined),
            };
            build(fes, fl, |k| frint(fes, fnn(k), mode))
        }
        26 | 27 => {
            let mode = (op - 26) * 2 + a as u32;
            build(fes, fl, |k| to_int(wide(fes, fnn(k)), mode, u, fes == 3, 0))
        }
        28 if !a => build(fes, fl, |k| to_int(wide(fes, fnn(k)), 4, u, fes == 3, 0)),
        29 if !a => build(fes, fl, |k| from_int(fnn(k), u, fes == 3, fes, 0)),
        29 => build(fes, fl, |k| if u { rsqrt_estimate(fes, fnn(k)) } else { recip_estimate(fes, fnn(k)) }),
        31 if a && u && !scalar => build(fes, fl, |k| if fes == 2 { f32b(fnn(k)).sqrt().to_bits() as u64 } else { f64b(fnn(k)).sqrt().to_bits() }),
        _ => return Err(Undefined),
    };
    c.v[rd] = r;
    Ok(())
}

fn across(c: &mut Cpu, i: u32, scalar: bool) -> Step {
    let q = bit(i, 30) && !scalar;
    let u = bit(i, 29);
    let (rd, rn) = (bits(i, 4, 0) as usize, bits(i, 9, 5) as usize);
    let size = bits(i, 23, 22);
    let op = bits(i, 16, 12);
    let n = c.v[rn];
    if scalar {
        // Pares: suma, máximo o mínimo de los dos elementos.
        if op == 27 && !u && size == 3 {
            c.v[rd] = get(n, 3, 0).wrapping_add(get(n, 3, 1)) as u128;
            return Ok(());
        }
        if !u { return Err(Undefined); }
        let es = 2 + (size & 1);
        let o = match (op, size >> 1) { (12, 0) => MAXNM, (12, _) => MINNM, (13, 0) => ADD, (15, 0) => MAX, (15, _) => MIN, _ => return Err(Undefined) };
        c.v[rd] = fbin(o, es, get(n, es, 0), get(n, es, 1)) as u128;
        return Ok(());
    }
    let l = (if q { 16u32 } else { 8 }) >> size;
    let w = |k: u32| if u { get(n, size, k) as i128 } else { sg(n, size, k) as i128 };
    let r = match op {
        3 if size < 3 => { let s: i128 = (0..l).map(w).sum(); s as u64 & ones(size + 1) }
        10 => (0..l).map(w).max().unwrap() as u64 & ones(size),
        26 => (0..l).map(w).min().unwrap() as u64 & ones(size),
        27 if !u => (0..l).map(w).sum::<i128>() as u64 & ones(size),
        12 | 15 if u && size & 1 == 0 && q => {
            let o = match (op, size >> 1) { (12, 0) => MAXNM, (12, _) => MINNM, (_, 0) => MAX, _ => MIN };
            let p = fbin(o, 2, get(n, 2, 0), get(n, 2, 1));
            let s = fbin(o, 2, get(n, 2, 2), get(n, 2, 3));
            fbin(o, 2, p, s)
        }
        _ => return Err(Undefined),
    };
    c.v[rd] = r as u128;
    Ok(())
}
