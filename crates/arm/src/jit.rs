//! Traductor de bloques ARM64 a x86-64.
//!
//! `rbp` apunta al `Cpu`. Dentro de un bloque los registros ARM que se usan
//! viven en registros x86 y vuelven a memoria al salir o al llamar fuera. Lo
//! que no se traduce aquí lo hace `interp::step`, llamado desde el bloque.

use crate::cpu::Cpu;
use crate::interp::{bit, bit_masks, bits, sext};
use crate::x86::{cc, Asm, Rm, Rm::*, RAX, RBP, RCX, RDX};
use std::mem::offset_of;

const POOL: [u8; 11] = [3, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
const PC: i32 = offset_of!(Cpu, pc) as i32;
const FLAGS: i32 = offset_of!(Cpu, flags) as i32;
const LINK: i32 = offset_of!(Cpu, link) as i32;
const TRAP: i32 = offset_of!(Cpu, scratch) as i32;
const TABLE: i32 = offset_of!(Cpu, table) as i32;
const TPIDR: i32 = offset_of!(Cpu, tpidr) as i32;
const EX_ADDR: i32 = offset_of!(Cpu, ex_addr) as i32;
const EX_VAL: i32 = offset_of!(Cpu, ex_val) as i32;
const MAX: u32 = 96;

fn vr(n: u32) -> Rm { M(RBP, offset_of!(Cpu, v) as i32 + n as i32 * 16) }
fn vrh(n: u32) -> Rm { M(RBP, offset_of!(Cpu, v) as i32 + n as i32 * 16 + 8) }

#[derive(Clone, Copy, Default)]
struct Slot {
    guest: Option<u32>,
    dirty: bool,
    used: u32,
}

/// Qué banderas x86 siguen vivas de la instrucción anterior.
#[derive(Clone, Copy, PartialEq)]
enum Live {
    None,
    /// CF ya con el sentido de ARM.
    Sub,
    Other,
}

enum Out {
    Next,
    End,
    Helper,
}

pub struct Env<'a> {
    pub exit: usize,
    pub step: usize,
    pub lookup: &'a dyn Fn(u64) -> Option<usize>,
    /// Máscara de la tabla pc → código de cada hilo.
    pub mask: u32,
    pub fma: bool,
}

struct Tr<'a> {
    a: Asm,
    s: [Slot; 11],
    tick: u32,
    live: Live,
    pc: u64,
    env: &'a Env<'a>,
}

/// Traduce el bloque que empieza en `pc`. Devuelve el final del código y el
/// de las instrucciones ARM que contiene.
///
/// # Safety
/// `pc` debe ser código ARM legible y `at` tener sitio de sobra.
pub unsafe fn translate(pc: u64, at: *mut u8, env: &Env) -> (*mut u8, u64) {
    let mut t = Tr { a: Asm { at }, s: Default::default(), tick: 1, live: Live::None, pc, env };
    for _ in 0..MAX {
        let i = (t.pc as *const u32).read_unaligned();
        t.tick += 1;
        match t.one(i) {
            Out::Next => {}
            Out::End => return (t.a.at, t.pc + 4),
            Out::Helper => {
                t.helper(i);
                // UDF, SVC y BRK siempre paran aquí.
                if i >> 16 == 0 || i >> 24 == 0xd4 { return (t.a.at, t.pc + 4); }
                // Saltos y sistema: el `pc` lo decide la instrucción.
                if matches!(bits(i, 28, 25), 10 | 11) && !(i >> 22 == 0x354) {
                    t.a.load(true, RAX, M(RBP, PC));
                    t.indirect();
                    return (t.a.at, t.pc + 4);
                }
            }
        }
        t.pc += 4;
    }
    let next = t.pc;
    t.goto(next);
    (t.a.at, next)
}

impl Tr<'_> {
    // ---- registros ----

    fn xm(g: u32) -> Rm { M(RBP, g as i32 * 8) }

    fn slot(&mut self, g: u32) -> (usize, bool) {
        if let Some(k) = self.s.iter().position(|s| s.guest == Some(g)) {
            self.s[k].used = self.tick;
            return (k, true);
        }
        let k = (0..11).min_by_key(|&k| if self.s[k].guest.is_none() { 0 } else { self.s[k].used }).unwrap();
        if let (Some(o), true) = (self.s[k].guest, self.s[k].dirty) { self.a.store(true, Self::xm(o), POOL[k]); }
        self.s[k] = Slot { guest: Some(g), dirty: false, used: self.tick };
        (k, false)
    }
    /// Registro con el valor de `g` (31 = SP).
    fn get(&mut self, g: u32) -> u8 {
        let (k, had) = self.slot(g);
        if !had { self.a.load(true, POOL[k], Self::xm(g)); }
        POOL[k]
    }
    /// Como `get`, pero 31 es cero (en `tmp`).
    fn getz(&mut self, g: u32, tmp: u8) -> u8 {
        if g == 31 { self.a.imm(tmp, 0); tmp } else { self.get(g) }
    }
    /// Registro donde dejar un valor nuevo de `g`.
    fn def(&mut self, g: u32) -> u8 {
        let (k, _) = self.slot(g);
        self.s[k].dirty = true;
        POOL[k]
    }
    /// Escribe `r` en `g`, salvo que `g` sea XZR.
    fn set(&mut self, w: bool, g: u32, r: u8) {
        if g != 31 { let d = self.def(g); self.a.mov(w, d, r); }
    }
    /// Guarda todo en memoria sin olvidar lo que hay en cada registro.
    fn flush(&mut self) {
        for k in 0..11 {
            if let (Some(g), true) = (self.s[k].guest, self.s[k].dirty) {
                self.a.store(true, Self::xm(g), POOL[k]);
                self.s[k].dirty = false;
            }
        }
    }
    fn forget(&mut self) { self.s = Default::default(); }

    // ---- salidas ----

    fn goto(&mut self, target: u64) {
        self.flush();
        if let Some(h) = (self.env.lookup)(target) { return self.a.jmp_to(h as *const u8); }
        // El destino se parchea cuando exista: alineado, para que sea atómico.
        while (self.a.at as usize + 1) & 3 != 0 { self.a.b(0x90); }
        let j = self.a.jmp();
        self.a.here(j);
        self.a.imm(RAX, target);
        self.a.store(true, M(RBP, PC), RAX);
        self.a.imm(RAX, j as u64 - 4);
        self.a.store(true, M(RBP, LINK), RAX);
        self.a.jmp_to(self.env.exit as *const u8);
    }
    /// Salta a la dirección ARM que hay en `rax`.
    fn indirect(&mut self) {
        self.flush();
        self.a.mov(false, RCX, RAX);
        self.a.shifti(false, 5, RCX, 2);
        self.a.alui(false, 4, R(RCX), self.env.mask as i32);
        self.a.shifti(false, 4, RCX, 4);
        self.a.load(true, RDX, M(RBP, TABLE));
        self.a.alu(true, 7, RAX, X(RDX, RCX, 0, 0));
        let miss = self.a.jcc(cc::NE);
        self.a.ins(0, false, &[0xff], 4, X(RDX, RCX, 0, 8), false);
        self.a.here(miss);
        self.a.store(true, M(RBP, PC), RAX);
        self.a.jmp_to(self.env.exit as *const u8);
    }
    fn helper(&mut self, i: u32) {
        self.flush();
        self.forget();
        self.a.imm(RAX, self.pc);
        self.a.store(true, M(RBP, PC), RAX);
        self.a.mov(true, crate::x86::RDI, RBP);
        self.a.imm(crate::x86::RSI, i as u64);
        self.a.call_abs(self.env.step);
        self.a.test(false, RAX, RAX);
        let ok = self.a.jcc(cc::E);
        self.a.store(true, M(RBP, TRAP), RAX);
        self.a.jmp_to(self.env.exit as *const u8);
        self.a.here(ok);
    }

    // ---- banderas ----

    /// Guarda las banderas x86 recién calculadas. Destruye `rax`.
    fn save_flags(&mut self, sub: bool) {
        if sub { self.a.b(0xf5); } // cmc
        self.a.b(0x9f); // lahf
        self.a.ins(0, false, &[0x0f, 0x90], 0, R(RAX), false); // seto al
        self.a.b(0x66);
        self.a.store(false, M(RBP, FLAGS), RAX);
        self.live = if sub { Live::Sub } else { Live::Other };
    }
    /// Condición x86 equivalente a la de ARM. `None`: siempre.
    /// Puede usar `rax` y `rcx`.
    fn cond(&mut self, c: u32, live: Live) -> Option<u8> {
        let neg = (c & 1) as u8;
        let kind = c >> 1;
        if kind == 7 { return None; }
        if live != Live::None {
            match kind {
                4 => if live == Live::Sub {
                    self.a.b(0xf5);
                    self.live = Live::None;
                    return Some(cc::A ^ neg);
                },
                _ => return Some([cc::E, cc::B, cc::S, cc::O, 0, cc::GE, cc::G][kind as usize] ^ neg),
            }
        }
        self.live = Live::None;
        let test = |a: &mut Asm, off: i32, m: u8| { a.ins(0, false, &[0xf6], 0, M(RBP, off), false); a.b(m); };
        let hi = |a: &mut Asm, r: u8| a.ins(0, false, &[0x0f, 0xb6], r, M(RBP, FLAGS + 1), false);
        Some(match kind {
            0 => { test(&mut self.a, FLAGS + 1, 0x40); cc::NE }
            1 => { test(&mut self.a, FLAGS + 1, 1); cc::NE }
            2 => { test(&mut self.a, FLAGS + 1, 0x80); cc::NE }
            3 => { test(&mut self.a, FLAGS, 1); cc::NE }
            4 => {
                hi(&mut self.a, RAX);
                self.a.alui(false, 4, R(RAX), 0x41);
                self.a.alui(false, 7, R(RAX), 1);
                cc::E
            }
            _ => {
                hi(&mut self.a, RAX);
                if kind == 6 { self.a.mov(false, RCX, RAX); }
                self.a.shifti(false, 5, RAX, 7);
                self.a.ins(0, false, &[0x32], RAX, M(RBP, FLAGS), false);
                if kind == 6 {
                    self.a.alui(false, 4, R(RCX), 0x40);
                    self.a.alu(false, 1, RAX, R(RCX));
                }
                cc::E
            }
        } ^ neg)
    }

    fn one(&mut self, i: u32) -> Out {
        let live = std::mem::replace(&mut self.live, Live::None);
        match bits(i, 28, 25) {
            8 | 9 => self.dp_imm(i),
            10 | 11 => self.branch(i, live),
            4 | 6 | 12 | 14 => self.load_store(i),
            5 | 13 => self.dp_reg(i, live),
            7 | 15 => self.simd(i, live),
            _ => Out::Helper,
        }
    }

    fn dp_imm(&mut self, i: u32) -> Out {
        let w = bit(i, 31);
        let (rd, rn) = (bits(i, 4, 0), bits(i, 9, 5));
        match bits(i, 25, 23) {
            0 | 1 => {
                let imm = sext((bits(i, 23, 5) << 2 | bits(i, 30, 29)) as u64, 21);
                let v = if w { (self.pc & !0xfff).wrapping_add((imm << 12) as u64) } else { self.pc.wrapping_add(imm as u64) };
                if rd != 31 { let d = self.def(rd); self.a.imm(d, v); }
            }
            2 => {
                let imm = (bits(i, 21, 10) << if bit(i, 22) { 12 } else { 0 }) as i32;
                let sub = bit(i, 30);
                let n = self.get(rn);
                if bit(i, 29) {
                    if rd == 31 && sub {
                        self.a.alui(w, 7, R(n), imm);
                    } else {
                        self.a.mov(w, RAX, n);
                        self.a.alui(w, if sub { 5 } else { 0 }, R(RAX), imm);
                        self.set(w, rd, RAX);
                    }
                    self.save_flags(sub);
                } else {
                    let d = self.def(rd);
                    if imm == 0 { self.a.mov(w, d, n) } else { self.a.lea(w, d, M(n, if sub { -imm } else { imm })) }
                }
            }
            4 => {
                let Some((m, _)) = bit_masks(bits(i, 22, 22), bits(i, 15, 10), bits(i, 21, 16), if w { 64 } else { 32 }) else { return Out::Helper };
                let op = bits(i, 30, 29);
                if op == 1 && rn == 31 {
                    let d = self.def(rd);
                    self.a.imm(d, m);
                    return Out::Next;
                }
                let x = [4, 1, 6, 4][op as usize];
                let n = self.getz(rn, RAX);
                self.a.mov(w, RAX, n);
                if !w || m as i32 as i64 as u64 == m {
                    self.a.alui(w, x, R(RAX), m as i32);
                } else {
                    self.a.imm(RCX, m);
                    self.a.alu(true, x, RAX, R(RCX));
                }
                if op == 3 {
                    self.set(w, rd, RAX);
                    self.save_flags(false);
                } else {
                    let d = self.def(rd);
                    self.a.mov(w, d, RAX);
                }
            }
            5 => {
                let sh = bits(i, 22, 21) * 16;
                if !w && sh > 16 { return Out::Helper; }
                let imm = (bits(i, 20, 5) as u64) << sh;
                if rd == 31 { return Out::Next; }
                match bits(i, 30, 29) {
                    0 => { let d = self.def(rd); self.a.imm(d, if w { !imm } else { !imm as u32 as u64 }) }
                    2 => { let d = self.def(rd); self.a.imm(d, imm) }
                    3 => {
                        self.get(rd);
                        let d = self.def(rd);
                        let keep = !(0xffffu64 << sh);
                        if !w || sh == 0 {
                            // Los 32 bits altos se ponen a cero solo en la forma W.
                            if !w { self.a.alui(false, 4, R(d), keep as i32) } else { self.a.alui(true, 4, R(d), !0xffff) }
                            self.a.alui(w, 1, R(d), imm as u32 as i32);
                        } else {
                            self.a.imm(RAX, keep);
                            self.a.alu(true, 4, d, R(RAX));
                            self.a.imm(RAX, imm);
                            self.a.alu(true, 1, d, R(RAX));
                        }
                    }
                    _ => return Out::Helper,
                }
            }
            6 => return self.bitfield(i, w, rd, rn),
            7 => {
                let k = bits(i, 15, 10) as u8;
                if bit(i, 22) != w || bit(i, 21) || bits(i, 30, 29) != 0 || (!w && k > 31) { return Out::Helper; }
                if rd == 31 { return Out::Next; }
                let b = self.getz(bits(i, 20, 16), RCX);
                let a = self.getz(rn, RAX);
                self.a.mov(w, RCX, b);
                if a != RAX { self.a.mov(w, RAX, a); }
                // shrd rcx, rax, k
                if k != 0 { self.a.ins(0, w, &[0x0f, 0xac], RAX, R(RCX), false); self.a.b(k); }
                self.set(w, rd, RCX);
            }
            _ => return Out::Helper,
        }
        Out::Next
    }

    fn bitfield(&mut self, i: u32, w: bool, rd: u32, rn: u32) -> Out {
        let regs = if w { 64 } else { 32 };
        let (r, s) = (bits(i, 21, 16), bits(i, 15, 10));
        if r >= regs || s >= regs || bit(i, 22) != w { return Out::Helper; }
        if rd == 31 { return Out::Next; }
        let n = self.getz(rn, RAX);
        match bits(i, 30, 29) {
            op @ (0 | 2) => {
                let signed = op == 0;
                let right = if signed { 7 } else { 5 };
                if s >= r {
                    // Extrae s-r+1 bits desde r.
                    if r == 0 && matches!(s, 7 | 15) {
                        let o = if signed { 0xbe } else { 0xb6 } + (s == 15) as u8;
                        let d = self.def(rd);
                        self.a.ins(0, w && signed, &[0x0f, o], d, R(n), s == 7);
                        return Out::Next;
                    }
                    if r == 0 && s == 31 && w {
                        let d = self.def(rd);
                        if signed { self.a.ins(0, true, &[0x63], d, R(n), false) } else { self.a.ins(0, false, &[0x8b], d, R(n), false) }
                        return Out::Next;
                    }
                    self.a.mov(w, RAX, n);
                    let up = regs - 1 - s;
                    self.a.shifti(w, 4, RAX, up as u8);
                    self.a.shifti(w, right, RAX, (up + r) as u8);
                } else {
                    // Coloca s+1 bits en regs-r.
                    self.a.mov(w, RAX, n);
                    let up = regs - 1 - s;
                    self.a.shifti(w, 4, RAX, up as u8);
                    self.a.shifti(w, right, RAX, (up - (regs - r)) as u8);
                }
                self.set(w, rd, RAX);
            }
            1 => {
                let (len, src, dst) = if s >= r { (s - r + 1, r, 0) } else { (s + 1, 0, regs - r) };
                let m = if len >= 64 { !0 } else { (1u64 << len) - 1 };
                self.a.mov(w, RAX, n);
                self.a.shifti(w, 5, RAX, src as u8);
                self.a.imm(RCX, m);
                self.a.alu(w, 4, RAX, R(RCX));
                self.a.shifti(w, 4, RAX, dst as u8);
                self.get(rd);
                let d = self.def(rd);
                let keep = !(m << dst);
                self.a.imm(RCX, if w { keep } else { keep as u32 as u64 });
                self.a.alu(w, 4, d, R(RCX));
                self.a.alu(w, 1, d, R(RAX));
            }
            _ => return Out::Helper,
        }
        Out::Next
    }

    fn branch(&mut self, i: u32, live: Live) -> Out {
        let pc = self.pc;
        let rel = |v: u32, n: u32| pc.wrapping_add((sext(v as u64, n) << 2) as u64);
        let next = pc + 4;
        let taken;
        let skip;
        match bits(i, 31, 29) {
            0 | 4 => {
                if i >> 31 != 0 { let d = self.def(30); self.a.imm(d, next); }
                self.goto(rel(bits(i, 25, 0), 26));
                return Out::End;
            }
            1 | 5 => {
                let t = self.getz(bits(i, 4, 0), RAX);
                self.flush();
                if !bit(i, 25) {
                    taken = rel(bits(i, 23, 5), 19);
                    self.a.test(bit(i, 31), t, t);
                    skip = if bit(i, 24) { cc::E } else { cc::NE };
                } else {
                    taken = rel(bits(i, 18, 5), 14);
                    let b = bits(i, 31, 31) << 5 | bits(i, 23, 19);
                    self.a.ins(0, true, &[0x0f, 0xba], 4, R(t), false); // bt
                    self.a.b(b as u8);
                    skip = if bit(i, 24) { cc::B ^ 1 } else { cc::B };
                }
            }
            2 => {
                taken = rel(bits(i, 23, 5), 19);
                self.flush();
                match self.cond(bits(i, 3, 0), live) {
                    Some(c) => skip = c ^ 1,
                    None => { self.goto(taken); return Out::End; }
                }
            }
            6 if bit(i, 25) => {
                let op = bits(i, 24, 21);
                if op > 2 || bits(i, 11, 11) != 0 { return Out::Helper; }
                let t = self.getz(bits(i, 9, 5), RAX);
                self.a.mov(true, RAX, t);
                if op == 1 { let d = self.def(30); self.a.imm(d, next); }
                self.indirect();
                return Out::End;
            }
            6 if bits(i, 25, 22) == 4 => {
                let (rt, reg) = (bits(i, 4, 0), bits(i, 20, 5));
                if bit(i, 21) && reg == 0xde82 {
                    if rt != 31 { let d = self.def(rt); self.a.load(true, d, M(RBP, TPIDR)); }
                    return Out::Next;
                }
                if !bit(i, 21) && bits(i, 20, 12) == 0x032 { return Out::Next; }
                if !bit(i, 21) && bits(i, 20, 12) == 0x033 && bits(i, 7, 5) != 2 {
                    // Solo la barrera completa cuesta algo en x86.
                    if bits(i, 9, 8) == 3 { for b in [0x0f, 0xae, 0xf0] { self.a.b(b); } }
                    return Out::Next;
                }
                return Out::Helper;
            }
            _ => return Out::Helper,
        }
        let j = self.a.jcc(skip);
        self.goto(taken);
        self.a.here(j);
        self.goto(next);
        Out::End
    }

    /// Operando desplazado en `rcx` o en su propio registro.
    fn shifted(&mut self, i: u32, w: bool) -> u8 {
        let n = bits(i, 15, 10) as u8;
        let m = self.getz(bits(i, 20, 16), RCX);
        if n == 0 { return m; }
        self.a.mov(w, RCX, m);
        self.a.shifti(w, [4, 5, 7, 1][bits(i, 23, 22) as usize], RCX, n);
        RCX
    }
    fn extended(&mut self, m: u32, option: u32, tmp: u8) -> u8 {
        let r = self.getz(m, tmp);
        match option {
            0 | 4 => self.a.ins(0, option == 4, &[0x0f, if option == 4 { 0xbe } else { 0xb6 }], tmp, R(r), true),
            1 | 5 => self.a.ins(0, option == 5, &[0x0f, if option == 5 { 0xbf } else { 0xb7 }], tmp, R(r), false),
            2 => self.a.ins(0, false, &[0x8b], tmp, R(r), false),
            6 => self.a.ins(0, true, &[0x63], tmp, R(r), false),
            _ => return r,
        }
        tmp
    }

    fn dp_reg(&mut self, i: u32, live: Live) -> Out {
        let w = bit(i, 31);
        let (rd, rn, rm) = (bits(i, 4, 0), bits(i, 9, 5), bits(i, 20, 16));
        match bits(i, 28, 24) {
            0b01010 => {
                if !w && bit(i, 15) { return Out::Helper; }
                let (op, inv) = (bits(i, 30, 29), bit(i, 21));
                if op == 1 && !inv && rn == 31 && bits(i, 15, 10) == 0 {
                    if rd != 31 {
                        if rm == 31 { let d = self.def(rd); self.a.imm(d, 0); }
                        else { let m = self.get(rm); let d = self.def(rd); self.a.mov(w, d, m); }
                    }
                    return Out::Next;
                }
                let mut b = self.shifted(i, w);
                if inv {
                    self.a.mov(w, RCX, b);
                    self.a.ins(0, w, &[0xf7], 2, R(RCX), false);
                    b = RCX;
                }
                let a = self.getz(rn, RAX);
                if op == 3 && rd == 31 {
                    self.a.test(w, a, b);
                } else {
                    self.a.mov(w, RAX, a);
                    self.a.alu(w, [4, 1, 6, 4][op as usize], RAX, R(b));
                    self.set(w, rd, RAX);
                }
                if op == 3 { self.save_flags(false); }
            }
            0b01011 => {
                let (sub, set, ext) = (bit(i, 30), bit(i, 29), bit(i, 21));
                let b = if ext {
                    let sh = bits(i, 12, 10);
                    if sh > 4 { return Out::Helper; }
                    let r = self.extended(rm, bits(i, 15, 13), RCX);
                    if sh != 0 { self.a.mov(true, RCX, r); self.a.shifti(true, 4, RCX, sh as u8); RCX } else { r }
                } else {
                    if bits(i, 23, 22) == 3 || (!w && bit(i, 15)) { return Out::Helper; }
                    self.shifted(i, w)
                };
                let a = if ext { self.get(rn) } else { self.getz(rn, RAX) };
                if set && sub && rd == 31 {
                    self.a.alu(w, 7, a, R(b));
                    self.save_flags(true);
                    return Out::Next;
                }
                if !set && !sub {
                    let d = if ext || rd != 31 { self.def(rd) } else { return Out::Next };
                    self.a.lea(w, d, X(a, b, 0, 0));
                    return Out::Next;
                }
                self.a.mov(w, RAX, a);
                self.a.alu(w, if sub { 5 } else { 0 }, RAX, R(b));
                if set {
                    self.set(w, rd, RAX);
                    self.save_flags(sub);
                } else if ext || rd != 31 {
                    let d = self.def(rd);
                    self.a.mov(w, d, RAX);
                }
            }
            0b11010 => match bits(i, 23, 21) {
                0 if bits(i, 15, 10) == 0 => {
                    let sub = bit(i, 30);
                    let b = self.getz(rm, RDX);
                    let a = self.getz(rn, RAX);
                    self.a.mov(w, RAX, a);
                    self.a.ins(0, false, &[0x0f, 0xba], 4, M(RBP, FLAGS), false); // bt [flags], 8
                    self.a.b(8);
                    if sub { self.a.b(0xf5); }
                    self.a.alu(w, if sub { 3 } else { 2 }, RAX, R(b));
                    self.set(w, rd, RAX);
                    if bit(i, 29) { self.save_flags(sub); }
                }
                2 => {
                    let b = if bit(i, 11) { None } else { Some(self.getz(rm, RDX)) };
                    let a = if rn == 31 { None } else { Some(self.get(rn)) };
                    let sub = bit(i, 30);
                    let c = self.cond(bits(i, 15, 12), live);
                    let j = c.map(|c| self.a.jcc(c ^ 1));
                    match a { Some(a) => self.a.mov(w, RAX, a), None => self.a.imm(RAX, 0) }
                    let op = if sub { 5 } else { 0 };
                    match b { Some(b) => self.a.alu(w, op, RAX, R(b)), None => self.a.alui(w, op, R(RAX), rm as i32) }
                    self.save_flags(sub);
                    if let Some(j) = j {
                        let end = self.a.jmp();
                        self.a.here(j);
                        let f = bits(i, 3, 0);
                        let v = (f >> 3 & 1) << 15 | (f >> 2 & 1) << 14 | (f >> 1 & 1) << 8 | f & 1;
                        self.a.ins(0x66, false, &[0xc7], 0, M(RBP, FLAGS), false);
                        self.a.b(v as u8);
                        self.a.b((v >> 8) as u8);
                        self.a.here(end);
                        self.live = Live::None;
                    }
                }
                4 => {
                    if rd == 31 { return Out::Next; }
                    let (op, o2) = (bit(i, 30), bit(i, 10));
                    let n = if rn == 31 { None } else { Some(self.get(rn)) };
                    let m = if rm == 31 { None } else { Some(self.get(rm)) };
                    self.live = live;
                    let c = self.cond(bits(i, 15, 12), live);
                    // rdx = valor si se cumple; rcx = si no.
                    match n { Some(n) => self.a.mov(w, RDX, n), None => self.a.imm(RDX, 0) }
                    match m { Some(m) => self.a.mov(w, RCX, m), None => self.a.imm(RCX, 0) }
                    if op { self.a.ins(0, w, &[0xf7], 2, R(RCX), false); }
                    if o2 { self.a.lea(w, RCX, M(RCX, 1)); }
                    if let Some(c) = c { self.a.ins(0, w, &[0x0f, 0x40 | c ^ 1], RDX, R(RCX), false); }
                    self.set(w, rd, RDX);
                }
                6 if bit(i, 30) && rm == 0 => {
                    if rd == 31 { return Out::Next; }
                    let n = self.getz(rn, RAX);
                    match bits(i, 15, 10) {
                        2 if !w => { self.a.mov(false, RAX, n); self.a.b(0x0f); self.a.b(0xc8); }
                        3 if w => { self.a.mov(true, RAX, n); self.a.b(0x48); self.a.b(0x0f); self.a.b(0xc8); }
                        4 => self.a.ins(0xf3, w, &[0x0f, 0xbd], RAX, R(n), false), // lzcnt
                        _ => return Out::Helper,
                    }
                    self.set(w, rd, RAX);
                }
                6 if !bit(i, 30) => {
                    if rd == 31 { return Out::Next; }
                    match bits(i, 15, 10) {
                        op @ 8..=11 => {
                            let m = self.getz(rm, RCX);
                            let n = self.getz(rn, RAX);
                            self.a.mov(true, RCX, m);
                            self.a.mov(w, RAX, n);
                            self.a.shiftcl(w, [4, 5, 7, 1][op as usize - 8], RAX);
                            self.set(w, rd, RAX);
                        }
                        op @ (2 | 3) => {
                            let m = self.getz(rm, RCX);
                            let n = self.getz(rn, RAX);
                            self.a.mov(w, RCX, m);
                            self.a.mov(w, RAX, n);
                            // Entre 0 da 0; entre -1 es cambiar de signo.
                            self.a.imm(RDX, 0);
                            self.a.test(w, RCX, RCX);
                            let zero = self.a.jcc(cc::E);
                            let mut neg = None;
                            if op == 3 {
                                self.a.alui(w, 7, R(RCX), -1);
                                let normal = self.a.jcc(cc::NE);
                                self.a.ins(0, w, &[0xf7], 3, R(RAX), false);
                                self.a.mov(w, RDX, RAX);
                                neg = Some(self.a.jmp());
                                self.a.here(normal);
                                if w { self.a.b(0x48); }
                                self.a.b(0x99); // cqo
                            }
                            self.a.ins(0, w, &[0xf7], if op == 3 { 7 } else { 6 }, R(RCX), false);
                            self.a.mov(w, RDX, RAX);
                            self.a.here(zero);
                            if let Some(n) = neg { self.a.here(n); }
                            self.set(w, rd, RDX);
                        }
                        _ => return Out::Helper,
                    }
                }
                _ => return Out::Helper,
            },
            0b11011 => {
                if rd == 31 { return Out::Next; }
                let ra = bits(i, 14, 10);
                let kind = bits(i, 23, 21);
                match kind {
                    0 | 1 | 5 => {
                        let ww = kind != 0 || w;
                        let n = self.getz(rn, RAX);
                        let m = self.getz(rm, RCX);
                        match kind {
                            0 => { self.a.mov(w, RAX, n); self.a.mov(w, RCX, m); }
                            1 => { self.a.ins(0, true, &[0x63], RAX, R(n), false); self.a.ins(0, true, &[0x63], RCX, R(m), false); }
                            _ => { self.a.ins(0, false, &[0x8b], RAX, R(n), false); self.a.ins(0, false, &[0x8b], RCX, R(m), false); }
                        }
                        self.a.ins(0, ww, &[0x0f, 0xaf], RAX, R(RCX), false);
                        if bit(i, 15) { self.a.ins(0, ww, &[0xf7], 3, R(RAX), false); }
                        if ra != 31 { let r = self.get(ra); self.a.alu(ww, 0, RAX, R(r)); }
                        self.set(ww, rd, RAX);
                    }
                    2 | 6 => {
                        let n = self.getz(rn, RAX);
                        let m = self.getz(rm, RCX);
                        self.a.mov(true, RAX, n);
                        self.a.ins(0, true, &[0xf7], if kind == 2 { 5 } else { 4 }, R(m), false);
                        self.set(true, rd, RDX);
                    }
                    _ => return Out::Helper,
                }
            }
            _ => return Out::Helper,
        }
        Out::Next
    }

    // ---- memoria ----

    fn ld(&mut self, d: u8, m: Rm, size: u32, opc: u32) {
        match (size, opc) {
            (3, _) => self.a.load(true, d, m),
            (2, 1) => self.a.load(false, d, m),
            (2, _) => self.a.ins(0, true, &[0x63], d, m, false),
            (_, 1) => self.a.ins(0, false, &[0x0f, 0xb6 + size as u8], d, m, false),
            _ => self.a.ins(0, opc == 2, &[0x0f, 0xbe + size as u8], d, m, false),
        }
    }
    fn st(&mut self, m: Rm, s: u8, size: u32) {
        match size {
            0 => self.a.ins(0, false, &[0x88], s, m, true),
            1 => self.a.ins(0x66, false, &[0x89], s, m, false),
            _ => self.a.store(size == 3, m, s),
        }
    }
    /// Registro vectorial ← memoria, a través de xmm0.
    fn vld(&mut self, t: u32, m: Rm, sz: u32) -> bool {
        match sz {
            4 => self.a.ins(0, false, &[0x0f, 0x10], 0, m, false),
            3 => self.a.ins(0xf3, false, &[0x0f, 0x7e], 0, m, false),
            2 => self.a.ins(0x66, false, &[0x0f, 0x6e], 0, m, false),
            _ => {
                self.a.ins(0, false, &[0x0f, 0xb6 + sz as u8], RAX, m, false);
                self.a.ins(0x66, false, &[0x0f, 0x6e], 0, R(RAX), false);
            }
        }
        self.putv(t);
        true
    }
    fn vst(&mut self, t: u32, m: Rm, sz: u32) {
        if sz == 4 {
            self.a.ins(0, false, &[0x0f, 0x10], 0, vr(t), false);
            self.a.ins(0, false, &[0x0f, 0x11], 0, m, false);
        } else {
            self.a.load(sz == 3, RAX, vr(t));
            self.st(m, RAX, sz);
        }
    }

    fn load_store(&mut self, i: u32) -> Out {
        let (rt, rn) = (bits(i, 4, 0), bits(i, 9, 5));
        let size = bits(i, 31, 30);
        let v = bit(i, 26);
        match bits(i, 29, 27) {
            1 if v => return self.ld1(i),
            1 => return self.exclusive(i),
            3 if !bit(i, 24) => {
                let a = self.pc.wrapping_add((sext(bits(i, 23, 5) as u64, 19) << 2) as u64);
                if size == 3 { return if v { Out::Helper } else { Out::Next }; }
                self.a.imm(RCX, a);
                if v { self.vld(rt, M(RCX, 0), size + 2); return Out::Next; }
                if rt == 31 { return Out::Next; }
                let d = self.def(rt);
                match size { 0 => self.ld(d, M(RCX, 0), 2, 1), 1 => self.ld(d, M(RCX, 0), 3, 1), _ => self.ld(d, M(RCX, 0), 2, 2) }
            }
            5 => {
                let mode = bits(i, 24, 23);
                let l = bit(i, 22);
                let rt2 = bits(i, 14, 10);
                if !v && (size == 3 || (size == 1 && !l)) { return Out::Helper; }
                if v && size == 3 { return Out::Helper; }
                let sz = if v { size + 2 } else { 2 + (size >> 1) };
                let off = (sext(bits(i, 21, 15) as u64, 7) << sz) as i32;
                let step = 1 << sz;
                let n = self.get(rn);
                let (mut b, at) = (n, if mode == 1 { 0 } else { off });
                if l && !v && (rt == rn || rt2 == rn) { self.a.mov(true, RCX, n); b = RCX; }
                match (v, l) {
                    (true, true) => { self.vld(rt, M(b, at), sz); self.vld(rt2, M(b, at + step), sz); }
                    (true, false) => { self.vst(rt, M(b, at), sz); self.vst(rt2, M(b, at + step), sz); }
                    (false, true) => {
                        let opc = if size == 1 { 2 } else { 1 };
                        for (t, o) in [(rt, at), (rt2, at + step)] {
                            let d = if t == 31 { RAX } else { self.def(t) };
                            self.ld(d, M(b, o), sz, opc);
                        }
                    }
                    (false, false) => {
                        for (t, o) in [(rt, at), (rt2, at + step)] {
                            let s = self.getz(t, RAX);
                            self.st(M(b, o), s, sz);
                        }
                    }
                }
                if mode & 1 != 0 {
                    // El registro base puede haber cambiado de sitio, no de valor.
                    let d = if b == RCX { b } else { self.get(rn) };
                    let n = self.def(rn);
                    self.a.lea(true, n, M(d, off));
                }
            }
            7 => {
                let opc = bits(i, 23, 22);
                let scale = if v { (opc >> 1) << 2 | size } else { size };
                if scale > 4 { return Out::Helper; }
                if !v && ((size == 3 && opc >= 2) || (size == 2 && opc == 3)) {
                    let hint = bit(i, 24) || (bit(i, 21) && bits(i, 11, 10) == 2) || (!bit(i, 21) && bits(i, 11, 10) == 0);
                    return if size == 3 && opc == 2 && hint { Out::Next } else { Out::Helper };
                }
                let mut back = None;
                let m = if bit(i, 24) {
                    let n = self.get(rn);
                    M(n, (bits(i, 21, 10) << scale) as i32)
                } else if bit(i, 21) {
                    if bits(i, 11, 10) != 2 { return Out::Helper; }
                    let sh = if bit(i, 12) { scale as u8 } else { 0 };
                    let x = self.extended(bits(i, 20, 16), bits(i, 15, 13), RCX);
                    let n = self.get(rn);
                    if sh > 3 {
                        self.a.mov(true, RCX, x);
                        self.a.shifti(true, 4, RCX, sh);
                        X(n, RCX, 0, 0)
                    } else {
                        X(n, x, sh, 0)
                    }
                } else {
                    let off = sext(bits(i, 20, 12) as u64, 9) as i32;
                    let n = self.get(rn);
                    match bits(i, 11, 10) {
                        1 => { back = Some(off); M(n, 0) }
                        3 => { back = Some(off); M(n, off) }
                        _ => M(n, off),
                    }
                };
                if back.is_some() && rt == rn && !v { return Out::Helper; }
                if v {
                    if opc & 1 != 0 { self.vld(rt, m, scale); } else { self.vst(rt, m, scale); }
                } else if opc == 0 {
                    // `rcx` puede estar en la dirección: el cero va en `rax`.
                    let s = self.getz(rt, RAX);
                    self.st(m, s, size);
                } else {
                    let d = if rt == 31 { RAX } else { self.def(rt) };
                    self.ld(d, m, size, opc);
                }
                if let Some(o) = back {
                    let n = self.get(rn);
                    let d = self.def(rn);
                    self.a.lea(true, d, M(n, o));
                }
            }
            _ => return Out::Helper,
        }
        Out::Next
    }

    fn exclusive(&mut self, i: u32) -> Out {
        let (rt, rn, rs) = (bits(i, 4, 0), bits(i, 9, 5), bits(i, 20, 16));
        let size = bits(i, 31, 30);
        let l = bit(i, 22);
        match (bit(i, 23), bit(i, 21)) {
            (true, false) if l => {
                let n = self.get(rn);
                let d = if rt == 31 { RAX } else { self.def(rt) };
                self.ld(d, M(n, 0), size, 1);
            }
            (true, false) => {
                let n = self.get(rn);
                let s = self.getz(rt, RAX);
                self.a.mov(true, RAX, s);
                // xchg: la escritura es además una barrera.
                match size {
                    0 => self.a.ins(0, false, &[0x86], RAX, M(n, 0), true),
                    1 => self.a.ins(0x66, false, &[0x87], RAX, M(n, 0), false),
                    _ => self.a.ins(0, size == 3, &[0x87], RAX, M(n, 0), false),
                }
            }
            (false, false) if l => {
                let n = self.get(rn);
                self.a.store(true, M(RBP, EX_ADDR), n);
                self.ld(RAX, M(n, 0), size, 1);
                self.a.store(true, M(RBP, EX_VAL), RAX);
                self.set(true, rt, RAX);
            }
            (false, false) => {
                let n = self.get(rn);
                let s = self.getz(rt, RDX);
                self.a.mov(true, RDX, s);
                self.a.imm(RCX, 1);
                self.a.alu(true, 7, n, M(RBP, EX_ADDR));
                let no = self.a.jcc(cc::NE);
                self.a.load(true, RAX, M(RBP, EX_VAL));
                match size {
                    0 => { self.a.b(0xf0); self.a.ins(0, false, &[0x0f, 0xb0], RDX, M(n, 0), true) }
                    1 => { self.a.b(0xf0); self.a.ins(0x66, false, &[0x0f, 0xb1], RDX, M(n, 0), false) }
                    _ => { self.a.b(0xf0); self.a.ins(0, size == 3, &[0x0f, 0xb1], RDX, M(n, 0), false) }
                }
                self.a.ins(0, false, &[0x0f, 0x95], 0, R(RCX), true); // setne cl
                self.a.here(no);
                self.a.ins(0, true, &[0xc7], 0, M(RBP, EX_ADDR), false);
                self.a.d(0);
                if rs != 31 { let d = self.def(rs); self.a.mov(false, d, RCX); }
            }
            _ => return Out::Helper,
        }
        Out::Next
    }

    /// LD1/ST1 de registros enteros, sin entrelazar.
    fn ld1(&mut self, i: u32) -> Out {
        let regs = match bits(i, 15, 12) { 7 => 1, 10 => 2, 6 => 3, 2 => 4, _ => return Out::Helper };
        if bit(i, 24) || bit(i, 31) || bit(i, 21) { return Out::Helper; }
        let (rt, rn, rm) = (bits(i, 4, 0), bits(i, 9, 5), bits(i, 20, 16));
        let sz = if bit(i, 30) { 4 } else { 3 };
        let n = self.get(rn);
        for k in 0..regs {
            let (t, m) = ((rt + k) % 32, M(n, (k << sz) as i32));
            if bit(i, 22) { self.vld(t, m, sz); } else { self.vst(t, m, sz); }
        }
        if bit(i, 23) {
            if rm == 31 {
                let d = self.def(rn);
                self.a.lea(true, d, M(n, (regs << sz) as i32));
            } else {
                let m = self.get(rm);
                let d = self.def(rn);
                self.a.lea(true, d, X(n, m, 0, 0));
            }
        }
        Out::Next
    }

    // ---- coma flotante y NEON ----

    fn getv(&mut self, x: u8, n: u32) { self.a.ins(0, false, &[0x0f, 0x10], x, vr(n), false); }
    /// xmm0 → registro ARM entero.
    fn putv(&mut self, n: u32) { self.a.ins(0, false, &[0x0f, 0x11], 0, vr(n), false); }
    /// xmm0 → registro ARM, con la mitad alta a cero si `!q`.
    fn putq(&mut self, n: u32, q: bool) {
        if !q { self.a.ins(0xf3, false, &[0x0f, 0x7e], 0, R(0), false); }
        self.putv(n);
    }
    /// Un f32 o f64 en xmm`x`, con el resto a cero.
    fn getf(&mut self, x: u8, n: u32, dbl: bool) {
        if dbl { self.a.ins(0xf3, false, &[0x0f, 0x7e], x, vr(n), false) } else { self.a.ins(0x66, false, &[0x0f, 0x6e], x, vr(n), false) }
    }

    fn simd(&mut self, i: u32, live: Live) -> Out {
        let top = i >> 24;
        if top & 0x7e == 0x1e { return self.scalar_fp(i, live); }
        if top & 0x9e == 0x0e { return self.vector(i); }
        Out::Helper
    }

    fn scalar_fp(&mut self, i: u32, live: Live) -> Out {
        let (rd, rn, rm) = (bits(i, 4, 0), bits(i, 9, 5), bits(i, 20, 16));
        let ty = bits(i, 23, 22);
        if ty > 1 { return Out::Helper; }
        let dbl = ty == 1;
        let p = if dbl { 0xf2 } else { 0xf3 };
        if bit(i, 24) {
            if !self.env.fma { return Out::Helper; }
            // xmm0 = a, xmm1 = n; m en memoria.
            self.getf(0, bits(i, 14, 10), dbl);
            self.getf(1, rn, dbl);
            // vfmadd231, vfnmadd231, vfnmsub231, vfmsub231
            let op = match (bit(i, 21), bit(i, 15)) { (false, false) => 0xb9, (false, true) => 0xbd, (true, false) => 0xbf, (true, true) => 0xbb };
            self.a.vex(2, 1, dbl, op, 0, 1, vr(rm));
            self.putv(rd);
            return Out::Next;
        }
        if !bit(i, 21) { return Out::Helper; }
        if bits(i, 15, 10) == 0 {
            let w = bit(i, 31);
            match (bits(i, 20, 19), bits(i, 18, 16)) {
                (0, 6) if w == dbl => {
                    if rd != 31 { let d = self.def(rd); self.a.load(w, d, vr(rn)); }
                }
                (0, 7) if w == dbl => {
                    let n = self.getz(rn, RAX);
                    self.a.ins(0x66, w, &[0x0f, 0x6e], 0, R(n), false);
                    self.putv(rd);
                }
                (0, k @ (2 | 3)) if k == 2 || !w => {
                    let mut n = self.getz(rn, RAX);
                    if k == 3 { self.a.ins(0, false, &[0x8b], RAX, R(n), false); n = RAX; }
                    self.a.ins(0, false, &[0x0f, 0x57], 0, R(0), false); // xorps
                    self.a.ins(p, w || k == 3, &[0x0f, 0x2a], 0, R(n), false);
                    self.putv(rd);
                }
                (3, 0) => {
                    if rd == 31 { return Out::Next; }
                    // cvttsd2si; fuera de rango da 0x80…0 y se resuelve aparte.
                    self.getf(0, rn, dbl);
                    self.a.ins(p, w, &[0x0f, 0x2c], RAX, R(0), false);
                    self.a.mov(w, RCX, RAX);
                    self.a.alui(w, 7, R(RCX), 1); // cmp x, 1: desborda solo con el mínimo
                    let ok = self.a.jcc(cc::O ^ 1);
                    // NaN → 0; positivo → máximo; negativo → mínimo.
                    self.a.ins(0, false, &[0x0f, 0x57], 1, R(1), false);
                    self.a.ins(if dbl { 0x66 } else { 0 }, false, &[0x0f, 0x2e], 0, R(1), false); // ucomis
                    let min = self.a.jcc(cc::B);
                    self.a.imm(RAX, if w { i64::MAX as u64 } else { i32::MAX as u64 });
                    self.a.here(min);
                    self.a.imm(RCX, 0);
                    self.a.ins(if dbl { 0x66 } else { 0 }, false, &[0x0f, 0x2e], 0, R(0), false);
                    self.a.ins(0, w, &[0x0f, 0x4a], RAX, R(RCX), false); // cmovp
                    self.a.here(ok);
                    self.set(w, rd, RAX);
                }
                _ => return Out::Helper,
            }
            return Out::Next;
        }
        match bits(i, 11, 10) {
            0 if bit(i, 12) => {
                let imm = bits(i, 20, 13) as u64;
                let e = imm >> 6 & 1;
                let v = if dbl { (imm >> 7) << 63 | (if e != 0 { 0x3fc0u64 } else { 0x4000 }) << 48 | (imm & 0x3f) << 48 }
                    else { (imm >> 7) << 31 | (if e != 0 { 0x3e00_0000 } else { 0x4000_0000 }) | (imm & 0x3f) << 19 };
                self.a.imm(RAX, v);
                self.a.ins(0x66, true, &[0x0f, 0x6e], 0, R(RAX), false);
                self.putv(rd);
            }
            0 if bit(i, 13) => {
                self.getf(0, rn, dbl);
                if bit(i, 3) { self.a.ins(0, false, &[0x0f, 0x57], 1, R(1), false) } else { self.getf(1, rm, dbl) }
                self.a.ins(if dbl { 0x66 } else { 0 }, false, &[0x0f, 0x2e], 0, R(1), false);
                // ucomis: ZF,PF,CF = 111 sin orden, 001 menor, 100 igual, 000 mayor.
                // ARM NZCV: 0011, 1000, 0110, 0010.
                self.a.imm(RAX, 0);
                self.a.ins(0, false, &[0x0f, 0x90 | 10], 0, R(RAX), true); // setp al → V
                self.a.imm(RCX, 0x0100);
                self.a.imm(RDX, 0x8000);
                self.a.ins(0, false, &[0x0f, 0x42], RCX, R(RDX), false); // cmovb
                self.a.imm(RDX, 0x4100);
                self.a.ins(0, false, &[0x0f, 0x44], RCX, R(RDX), false); // cmove
                self.a.imm(RDX, 0x0100);
                self.a.ins(0, false, &[0x0f, 0x4a], RCX, R(RDX), false); // cmovp
                self.a.alu(false, 1, RAX, R(RCX));
                self.a.b(0x66);
                self.a.store(false, M(RBP, FLAGS), RAX);
            }
            0 if bit(i, 14) => {
                let op = bits(i, 20, 15);
                match op {
                    0 => self.getf(0, rn, dbl),
                    1 | 2 => {
                        self.a.load(dbl, RAX, vr(rn));
                        let b = if dbl { 63 } else { 31 };
                        self.a.ins(0, dbl, &[0x0f, 0xba], if op == 1 { 6 } else { 7 }, R(RAX), false); // btr, btc
                        self.a.b(b);
                        self.a.ins(0x66, true, &[0x0f, 0x6e], 0, R(RAX), false);
                    }
                    3 => {
                        self.getf(1, rn, dbl);
                        self.a.ins(0, false, &[0x0f, 0x57], 0, R(0), false);
                        self.a.ins(p, false, &[0x0f, 0x51], 0, R(1), false);
                    }
                    4 if dbl => {
                        self.getf(1, rn, true);
                        self.a.ins(0, false, &[0x0f, 0x57], 0, R(0), false);
                        self.a.ins(p, false, &[0x0f, 0x5a], 0, R(1), false);
                    }
                    5 if !dbl => {
                        self.getf(1, rn, false);
                        self.a.ins(0, false, &[0x0f, 0x57], 0, R(0), false);
                        self.a.ins(p, false, &[0x0f, 0x5a], 0, R(1), false);
                    }
                    8..=11 => {
                        self.getf(0, rn, dbl);
                        // roundss/sd: 0 al par, 2 arriba, 1 abajo, 3 a cero.
                        self.a.ins(0x66, false, &[0x0f, 0x3a, if dbl { 0x0b } else { 0x0a }], 0, R(0), false);
                        self.a.b(8 | [0, 2, 1, 3][op as usize - 8]);
                    }
                    _ => return Out::Helper,
                }
                self.putv(rd);
            }
            2 => {
                let op = match bits(i, 15, 12) { 0 | 8 => 0x59, 1 => 0x5e, 2 => 0x58, 3 => 0x5c, _ => return Out::Helper };
                self.getf(0, rn, dbl);
                self.a.ins(p, false, &[0x0f, op], 0, vr(rm), false);
                if bits(i, 15, 12) == 8 {
                    self.a.ins(0x66, true, &[0x0f, 0x7e], 0, R(RAX), false);
                    self.a.ins(0, dbl, &[0x0f, 0xba], 7, R(RAX), false);
                    self.a.b(if dbl { 63 } else { 31 });
                    self.a.ins(0x66, true, &[0x0f, 0x6e], 0, R(RAX), false);
                }
                self.putv(rd);
            }
            3 => {
                let c = self.cond(bits(i, 15, 12), live);
                self.a.load(dbl, RAX, vr(rn));
                if let Some(c) = c { self.a.ins(0, dbl, &[0x0f, 0x40 | c ^ 1], RAX, vr(rm), false); }
                self.a.ins(0x66, true, &[0x0f, 0x6e], 0, R(RAX), false);
                self.putv(rd);
            }
            _ => return Out::Helper,
        }
        Out::Next
    }

    fn vector(&mut self, i: u32) -> Out {
        let q = bit(i, 30);
        let u = bit(i, 29);
        let (rd, rn, rm) = (bits(i, 4, 0), bits(i, 9, 5), bits(i, 20, 16));
        let size = bits(i, 23, 22);
        // op xmm0, [mem] con prefijo 66.
        macro_rules! sse { ($op:expr) => { self.a.ins(0x66, false, $op, 0, vr(rm), false) } }
        if bit(i, 24) {
            if !bit(i, 10) {
                // FMUL, FMLA, FMLS por elemento.
                let op = bits(i, 15, 12);
                if u || size < 2 || !matches!(op, 1 | 5 | 9) || !self.env.fma || (size == 3 && !q) { return Out::Helper; }
                let (h, l) = (bits(i, 11, 11), bits(i, 21, 21));
                let dbl = size == 3;
                self.getv(1, rm);
                if dbl {
                    self.a.ins(0x66, false, &[0x0f, 0x70], 1, R(1), false);
                    self.a.b(if h != 0 { 0xee } else { 0x44 });
                } else {
                    self.a.ins(0x66, false, &[0x0f, 0x70], 1, R(1), false);
                    self.a.b(((h << 1 | l) * 0x55) as u8);
                }
                if op == 9 {
                    self.getv(0, rn);
                    self.a.ins(if dbl { 0x66 } else { 0 }, false, &[0x0f, 0x59], 0, R(1), false);
                } else {
                    self.getv(0, rd);
                    self.a.vex(2, 1, dbl, if op == 1 { 0xb8 } else { 0xbc }, 0, 1, vr(rn));
                }
                self.putq(rd, q);
                return Out::Next;
            }
            if bits(i, 23, 19) == 0 {
                // MOVI y familia: el intérprete da la constante.
                let cm = bits(i, 15, 12);
                if cm < 12 && cm & 1 != 0 { return Out::Helper; }
                let mut c = Cpu::default();
                if crate::simd::exec(&mut c, i).is_err() { return Out::Helper; }
                let v = c.v[rd as usize];
                if v == 0 {
                    self.a.ins(0, false, &[0x0f, 0x57], 0, R(0), false);
                    self.putv(rd);
                } else {
                    self.a.imm(RAX, v as u64);
                    self.a.store(true, vr(rd), RAX);
                    if (v >> 64) as u64 != v as u64 { self.a.imm(RAX, (v >> 64) as u64); }
                    self.a.store(true, vrh(rd), RAX);
                }
                return Out::Next;
            }
            if bit(i, 23) { return Out::Helper; }
            let immhb = bits(i, 22, 16);
            let es = 31 - (immhb >> 3).leading_zeros();
            let b = 8u32 << es;
            match bits(i, 15, 11) {
                op @ (0 | 10) if es > 0 => {
                    if op == 10 && u { return Out::Helper; }
                    let n = if op == 0 { 2 * b - immhb } else { immhb - b };
                    if op == 0 && !u && es == 3 { return Out::Helper; }
                    let n = if op == 0 && !u { n.min(b - 1) } else { n };
                    self.getv(0, rn);
                    self.a.ins(0x66, false, &[0x0f, 0x70 + es as u8], if op == 10 { 6 } else if u { 2 } else { 4 }, R(0), false);
                    self.a.b(n as u8);
                    self.putq(rd, q);
                }
                20 => {
                    // SSHLL, USHLL
                    if es > 2 { return Out::Helper; }
                    let n = immhb - b;
                    self.a.ins(0x66, false, &[0x0f, 0x38, (if u { 0x30 } else { 0x20 }) + [0, 3, 5][es as usize]], 0, if q { vrh(rn) } else { vr(rn) }, false);
                    if n != 0 { self.a.ins(0x66, false, &[0x0f, 0x71 + es as u8], 6, R(0), false); self.a.b(n as u8); }
                    self.putv(rd);
                }
                _ => return Out::Helper,
            }
            return Out::Next;
        }
        if bit(i, 21) && bit(i, 10) {
            let op = bits(i, 15, 11);
            if op == 3 {
                match (u, size) {
                    (false, 0) => { self.getv(0, rn); sse!(&[0x0f, 0xdb]) }
                    (false, 1) => { self.getv(0, rm); self.a.ins(0x66, false, &[0x0f, 0xdf], 0, vr(rn), false) }
                    (false, 2) => { self.getv(0, rn); sse!(&[0x0f, 0xeb]) }
                    (true, 0) => { self.getv(0, rn); sse!(&[0x0f, 0xef]) }
                    (true, k) => {
                        // BSL, BIT, BIF: a ^ ((a ^ b) & máscara)
                        let (a, b, m) = match k { 1 => (rm, rn, rd), 2 => (rd, rn, rm), _ => (rn, rd, rm) };
                        self.getv(0, a);
                        self.a.ins(0x66, false, &[0x0f, 0xef], 0, vr(b), false);
                        self.a.ins(0x66, false, &[0x0f, 0xdb], 0, vr(m), false);
                        self.a.ins(0x66, false, &[0x0f, 0xef], 0, vr(a), false);
                    }
                    _ => return Out::Helper,
                }
                self.putq(rd, q);
                return Out::Next;
            }
            if op >= 24 {
                let dbl = size & 1 != 0;
                let a = size >> 1 != 0;
                let p = if dbl { 0x66 } else { 0 };
                if dbl && !q { return Out::Helper; }
                match (op, u, a) {
                    (26, false, _) | (27, true, false) | (31, true, false) => {
                        let o = match (op, a) { (26, false) => 0x58, (26, true) => 0x5c, (27, _) => 0x59, _ => 0x5e };
                        self.getv(0, rn);
                        self.a.ins(p, false, &[0x0f, o], 0, vr(rm), false);
                    }
                    (25, false, _) if self.env.fma => {
                        self.getv(0, rd);
                        self.getv(1, rn);
                        self.a.vex(2, 1, dbl, if a { 0xbc } else { 0xb8 }, 0, 1, vr(rm));
                    }
                    (28, _, _) if u || !a => {
                        // FCMEQ, FCMGE, FCMGT: cmpps con los operandos cambiados.
                        self.getv(0, rm);
                        self.a.ins(p, false, &[0x0f, 0xc2], 0, vr(rn), false);
                        self.a.b(if !u { 0 } else if a { 1 } else { 2 });
                    }
                    (26, true, false) => {
                        if !q { return Out::Helper; }
                        self.getv(0, rn);
                        self.a.ins(if dbl { 0x66 } else { 0xf2 }, false, &[0x0f, 0x7c], 0, vr(rm), false); // haddp
                    }
                    _ => return Out::Helper,
                }
                self.putq(rd, q);
                return Out::Next;
            }
            let es = size as u8;
            if es == 3 && !q { return Out::Helper; }
            let code: &[u8] = match (op, u) {
                (16, false) => &[[0x0f, 0xfc], [0x0f, 0xfd], [0x0f, 0xfe], [0x0f, 0xd4]][es as usize],
                (16, true) => &[[0x0f, 0xf8], [0x0f, 0xf9], [0x0f, 0xfa], [0x0f, 0xfb]][es as usize],
                (17, true) if es == 3 => &[0x0f, 0x38, 0x29],
                (17, true) => &[[0x0f, 0x74], [0x0f, 0x75], [0x0f, 0x76]][es as usize],
                (6, false) if es < 3 => &[[0x0f, 0x64], [0x0f, 0x65], [0x0f, 0x66]][es as usize],
                (6, false) => &[0x0f, 0x38, 0x37],
                (12, _) if es < 3 => match (es, u) {
                    (0, false) => &[0x0f, 0x38, 0x3c], (1, false) => &[0x0f, 0xee], (2, false) => &[0x0f, 0x38, 0x3d],
                    (0, true) => &[0x0f, 0xde], (1, true) => &[0x0f, 0x38, 0x3e], _ => &[0x0f, 0x38, 0x3f],
                },
                (13, _) if es < 3 => match (es, u) {
                    (0, false) => &[0x0f, 0x38, 0x38], (1, false) => &[0x0f, 0xea], (2, false) => &[0x0f, 0x38, 0x39],
                    (0, true) => &[0x0f, 0xda], (1, true) => &[0x0f, 0x38, 0x3a], _ => &[0x0f, 0x38, 0x3b],
                },
                (19, false) if es == 1 => &[0x0f, 0xd5],
                (19, false) if es == 2 => &[0x0f, 0x38, 0x40],
                (18, _) if es == 1 || es == 2 => {
                    self.getv(1, rn);
                    let m: &[u8] = if es == 1 { &[0x0f, 0xd5] } else { &[0x0f, 0x38, 0x40] };
                    self.a.ins(0x66, false, m, 1, vr(rm), false);
                    self.getv(0, rd);
                    let o = match (u, es) { (false, 1) => 0xfd, (false, _) => 0xfe, (true, 1) => 0xf9, _ => 0xfa };
                    self.a.ins(0x66, false, &[0x0f, o], 0, R(1), false);
                    self.putq(rd, q);
                    return Out::Next;
                }
                _ => return Out::Helper,
            };
            self.getv(0, rn);
            sse!(code);
            self.putq(rd, q);
            return Out::Next;
        }
        if !bit(i, 21) && !bit(i, 15) && bit(i, 10) && size == 0 {
            let imm5 = rm;
            if imm5 & 15 == 0 { return Out::Helper; }
            let es = imm5.trailing_zeros();
            let idx = imm5 >> (es + 1);
            let imm4 = bits(i, 14, 11);
            let at = |r: u32, k: u32| M(RBP, offset_of!(Cpu, v) as i32 + r as i32 * 16 + (k << es) as i32);
            if u {
                self.ld(RAX, at(rn, imm4 >> es), es, 1);
                self.st(at(rd, idx), RAX, es);
                return Out::Next;
            }
            match imm4 {
                0 | 1 => {
                    if imm4 == 0 { self.ld(RAX, at(rn, idx), es, 1); } else { let n = self.getz(rn, RAX); self.a.mov(true, RAX, n); }
                    self.a.ins(0x66, true, &[0x0f, 0x6e], 0, R(RAX), false);
                    match es {
                        0 => {
                            self.a.ins(0, false, &[0x0f, 0x57], 1, R(1), false);
                            self.a.ins(0x66, false, &[0x0f, 0x38, 0x00], 0, R(1), false); // pshufb con ceros
                        }
                        1 => {
                            self.a.ins(0xf2, false, &[0x0f, 0x70], 0, R(0), false);
                            self.a.b(0);
                            self.a.ins(0x66, false, &[0x0f, 0x70], 0, R(0), false);
                            self.a.b(0);
                        }
                        2 => { self.a.ins(0x66, false, &[0x0f, 0x70], 0, R(0), false); self.a.b(0); }
                        _ => { self.a.ins(0x66, false, &[0x0f, 0x70], 0, R(0), false); self.a.b(0x44); }
                    }
                    self.putq(rd, q);
                }
                3 => { let n = self.getz(rn, RAX); self.st(at(rd, idx), n, es); }
                7 if q != (es == 3) => return Out::Helper,
                5 if es > 2 || (es == 2 && !q) => return Out::Helper,
                7 | 5 => {
                    if rd == 31 { return Out::Next; }
                    let d = self.def(rd);
                    self.ld(d, at(rn, idx), es, if imm4 == 7 { 1 } else if q { 2 } else { 3 });
                }
                _ => return Out::Helper,
            }
            return Out::Next;
        }
        if !bit(i, 21) && !bit(i, 15) && !bit(i, 10) {
            if u {
                if !q || size != 0 { return Out::Helper; }
                self.getv(0, rm);
                self.a.ins(0x66, false, &[0x0f, 0x3a, 0x0f], 0, vr(rn), false); // palignr
                self.a.b(bits(i, 14, 11) as u8);
                self.putv(rd);
                return Out::Next;
            }
            if bit(i, 11) && bits(i, 13, 12) == 3 && q {
                let hi = bit(i, 14) as u8 * 8;
                self.getv(0, rn);
                let o = if size == 3 { 0x6c + (hi >> 3) } else { 0x60 + size as u8 + hi };
                self.a.ins(0x66, false, &[0x0f, o], 0, vr(rm), false);
                self.putv(rd);
                return Out::Next;
            }
        }
        if bit(i, 21) && bits(i, 20, 17) == 0 && bits(i, 11, 10) == 2 {
            let op = bits(i, 16, 12);
            let dbl = size & 1 != 0;
            if dbl && !q && size >= 1 && matches!(op, 15 | 29 | 31) { return Out::Helper; }
            match (op, u, size >> 1) {
                (5, true, 0) if size == 0 => {
                    self.a.ins(0x66, false, &[0x0f, 0x76], 0, R(0), false); // todo a unos
                    self.a.ins(0x66, false, &[0x0f, 0xef], 0, vr(rn), false);
                }
                (15, _, 1) => {
                    // Máscara de signo a partir de todo unos.
                    let sh = if dbl { 0x73 } else { 0x72 };
                    self.a.ins(0x66, false, &[0x0f, 0x76], 0, R(0), false);
                    self.a.ins(0x66, false, &[0x0f, sh], if u { 6 } else { 2 }, R(0), false);
                    self.a.b(if u { if dbl { 63 } else { 31 } } else { 1 });
                    self.a.ins(0x66, false, &[0x0f, if u { 0xef } else { 0xdb }], 0, vr(rn), false);
                }
                (31, true, 1) => {
                    self.getv(1, rn);
                    self.a.ins(if dbl { 0x66 } else { 0 }, false, &[0x0f, 0x51], 0, R(1), false);
                }
                (29, false, 0) if !dbl => {
                    self.getv(1, rn);
                    self.a.ins(0, false, &[0x0f, 0x5b], 0, R(1), false);
                }
                _ => return Out::Helper,
            }
            self.putq(rd, q);
            return Out::Next;
        }
        Out::Helper
    }
}
