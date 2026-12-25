//! Ensamblador x86-64 mínimo.

pub const RAX: u8 = 0;
pub const RCX: u8 = 1;
pub const RDX: u8 = 2;
pub const RBX: u8 = 3;
pub const RBP: u8 = 5;
pub const RSI: u8 = 6;
pub const RDI: u8 = 7;

#[derive(Clone, Copy)]
pub enum Rm {
    R(u8),
    /// [base + desplazamiento]
    M(u8, i32),
    /// [base + índice << escala + desplazamiento]
    X(u8, u8, u8, i32),
}
use Rm::*;

/// Condiciones de x86 (`jcc`, `setcc`, `cmovcc`).
pub mod cc {
    pub const O: u8 = 0;
    pub const B: u8 = 2;
    pub const E: u8 = 4;
    pub const NE: u8 = 5;
    pub const A: u8 = 7;
    pub const S: u8 = 8;
    pub const GE: u8 = 13;
    pub const G: u8 = 15;
}

pub struct Asm {
    pub at: *mut u8,
}

impl Asm {
    pub fn b(&mut self, v: u8) {
        unsafe { *self.at = v; self.at = self.at.add(1); }
    }
    pub fn d(&mut self, v: u32) {
        for x in v.to_le_bytes() { self.b(x); }
    }
    fn tail(&mut self, reg: u8, rm: Rm) {
        let g = (reg & 7) << 3;
        let disp = |a: &mut Asm, base: u8, disp: i32, low: u8, sib: Option<u8>| {
            let (m, n) = if disp == 0 && base & 7 != 5 { (0, 0) } else if disp as i8 as i32 == disp { (0x40, 1) } else { (0x80, 4) };
            a.b(m | g | low);
            if let Some(s) = sib { a.b(s); }
            for x in &disp.to_le_bytes()[..n] { a.b(*x); }
        };
        match rm {
            R(r) => self.b(0xc0 | g | r & 7),
            M(b, d) if b & 7 == 4 => disp(self, b, d, 4, Some(0x24)),
            M(b, d) => disp(self, b, d, b & 7, None),
            X(b, x, s, d) => disp(self, b, d, 4, Some(s << 6 | (x & 7) << 3 | b & 7)),
        }
    }
    /// Instrucción con prefijo `pre` (0: ninguno), REX si hace falta y ModRM.
    /// `byte`: los registros de 8 bits usan siempre la forma con REX.
    pub fn ins(&mut self, pre: u8, w: bool, op: &[u8], reg: u8, rm: Rm, byte: bool) {
        if pre != 0 { self.b(pre); }
        let (x, b) = match rm { R(r) => (0, r), M(b, _) => (0, b), X(b, x, _, _) => (x, b) };
        let rex = 0x40 | (w as u8) << 3 | (reg >> 3) << 2 | (x >> 3) << 1 | b >> 3;
        if rex != 0x40 || byte { self.b(rex); }
        for o in op { self.b(*o); }
        self.tail(reg, rm);
    }
    /// Instrucción VEX de 128 bits. `map`: 1 0F, 2 0F38, 3 0F3A; `pp`: 1 66, 2 F3, 3 F2.
    pub fn vex(&mut self, map: u8, pp: u8, w: bool, op: u8, reg: u8, v: u8, rm: Rm) {
        let (x, b) = match rm { R(r) => (0, r), M(b, _) => (0, b), X(b, x, _, _) => (x, b) };
        self.b(0xc4);
        self.b((!(reg >> 3) & 1) << 7 | (!(x >> 3) & 1) << 6 | (!(b >> 3) & 1) << 5 | map);
        self.b((w as u8) << 7 | (!v & 15) << 3 | pp);
        self.b(op);
        self.tail(reg, rm);
    }
    pub fn mov(&mut self, w: bool, d: u8, s: u8) {
        if d != s || !w { self.ins(0, w, &[0x8b], d, R(s), false); }
    }
    pub fn load(&mut self, w: bool, d: u8, m: Rm) { self.ins(0, w, &[0x8b], d, m, false); }
    pub fn store(&mut self, w: bool, m: Rm, s: u8) { self.ins(0, w, &[0x89], s, m, false); }
    pub fn lea(&mut self, w: bool, d: u8, m: Rm) { self.ins(0, w, &[0x8d], d, m, false); }
    /// No toca las banderas.
    pub fn imm(&mut self, d: u8, v: u64) {
        if v >> 32 == 0 {
            if d > 7 { self.b(0x41); }
            self.b(0xb8 | d & 7);
            self.d(v as u32);
        } else if v as i32 as i64 as u64 == v {
            self.ins(0, true, &[0xc7], 0, R(d), false);
            self.d(v as u32);
        } else {
            self.b(0x48 | d >> 3);
            self.b(0xb8 | d & 7);
            for x in v.to_le_bytes() { self.b(x); }
        }
    }
    /// Grupo aritmético: 0 add, 1 or, 2 adc, 3 sbb, 4 and, 5 sub, 6 xor, 7 cmp.
    pub fn alu(&mut self, w: bool, op: u8, d: u8, s: Rm) {
        self.ins(0, w, &[op << 3 | 3], d, s, false);
    }
    pub fn alui(&mut self, w: bool, op: u8, d: Rm, v: i32) {
        if v as i8 as i32 == v {
            self.ins(0, w, &[0x83], op, d, false);
            self.b(v as u8);
        } else {
            self.ins(0, w, &[0x81], op, d, false);
            self.d(v as u32);
        }
    }
    pub fn test(&mut self, w: bool, a: u8, b: u8) { self.ins(0, w, &[0x85], b, R(a), false); }
    /// 1 ror, 4 shl, 5 shr, 7 sar.
    pub fn shifti(&mut self, w: bool, op: u8, d: u8, n: u8) {
        if n != 0 { self.ins(0, w, &[0xc1], op, R(d), false); self.b(n); }
    }
    pub fn shiftcl(&mut self, w: bool, op: u8, d: u8) { self.ins(0, w, &[0xd3], op, R(d), false); }
    /// Salto condicional hacia delante; se cierra con `here`.
    pub fn jcc(&mut self, c: u8) -> *mut u8 {
        self.b(0x0f);
        self.b(0x80 | c);
        self.d(0);
        self.at
    }
    pub fn jmp(&mut self) -> *mut u8 {
        self.b(0xe9);
        self.d(0);
        self.at
    }
    pub fn here(&mut self, from: *mut u8) {
        unsafe { (from.sub(4) as *mut i32).write_unaligned(self.at.offset_from(from) as i32) }
    }
    pub fn jmp_to(&mut self, to: *const u8) {
        let f = self.jmp();
        unsafe { (f.sub(4) as *mut i32).write_unaligned(to.offset_from(f) as i32) }
    }
    pub fn call_abs(&mut self, f: usize) {
        self.imm(RAX, f as u64);
        self.b(0xff);
        self.b(0xd0);
    }
}
