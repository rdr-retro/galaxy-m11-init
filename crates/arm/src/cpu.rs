//! Estado de un procesador ARM64.

#[repr(C, align(16))]
pub struct Cpu {
    /// x0..x30 y, en el 31, SP.
    pub x: [u64; 32],
    pub v: [u128; 32],
    pub pc: u64,
    /// NZCV tal como lo deja x86: N en el bit 15, Z en el 14, C en el 8 y V en
    /// el 0 (`lahf` + `seto al`). C ya va con el sentido de ARM.
    pub flags: u64,
    pub fpcr: u64,
    pub fpsr: u64,
    pub tpidr: u64,
    /// Reserva de LDXR: dirección (o 0) y valor leído.
    pub ex_addr: u64,
    pub ex_val: [u64; 2],
    /// Salto directo que pide el JIT enlazar al volver al despachador.
    pub link: u64,
    pub scratch: u64,
    /// Tabla pc → código de este hilo.
    pub table: u64,
}

pub const N: u64 = 1 << 15;
pub const Z: u64 = 1 << 14;
pub const C: u64 = 1 << 8;
pub const V: u64 = 1;

impl Default for Cpu {
    fn default() -> Self {
        Cpu {
            x: [0; 32], v: [0; 32], pc: 0, flags: 0, fpcr: 0, fpsr: 0, tpidr: 0,
            ex_addr: 0, ex_val: [0; 2], link: 0, scratch: 0, table: 0,
        }
    }
}

impl Cpu {
    #[inline]
    pub fn r(&self, n: u32) -> u64 {
        if n == 31 { 0 } else { self.x[n as usize] }
    }
    #[inline]
    pub fn w(&mut self, n: u32, v: u64) {
        if n != 31 { self.x[n as usize] = v; }
    }
    pub fn set_nzcv(&mut self, n: bool, z: bool, c: bool, v: bool) {
        self.flags = (n as u64) << 15 | (z as u64) << 14 | (c as u64) << 8 | v as u64;
    }
    /// NZCV en el formato de ARM (bits 31..28).
    pub fn nzcv(&self) -> u32 {
        let f = self.flags as u32;
        (f >> 15 & 1) << 31 | (f >> 14 & 1) << 30 | (f >> 8 & 1) << 29 | (f & 1) << 28
    }
    pub fn set_nzcv_bits(&mut self, v: u32) {
        self.set_nzcv(v >> 31 & 1 != 0, v >> 30 & 1 != 0, v >> 29 & 1 != 0, v >> 28 & 1 != 0);
    }
    pub fn cond(&self, c: u32) -> bool {
        let f = self.flags;
        let (n, z, cy, v) = (f & N != 0, f & Z != 0, f & C != 0, f & V != 0);
        let r = match c >> 1 {
            0 => z,
            1 => cy,
            2 => n,
            3 => v,
            4 => cy && !z,
            5 => n == v,
            6 => n == v && !z,
            _ => return true,
        };
        r != (c & 1 != 0)
    }
}
