//! Calling native code with the platform C ABI (System V x86-64 or
//! AAPCS64), without emulation: arguments are classified into integer
//! registers, floating-point registers and stack slots exactly as a C
//! compiler does, then passed through a function pointer whose
//! prototype has every register plus 24 stack words. Extra words are
//! ignored by the callee (the caller owns the stack).
//!
//! The same register image receives C variadic calls (`...`): on both
//! ABIs (Linux) variadic arguments use the same registers/stack slots.

#[cfg(target_arch = "x86_64")]
pub const NI: usize = 6;
#[cfg(target_arch = "aarch64")]
pub const NI: usize = 8;
pub const NF: usize = 8;
pub const NS: usize = 24;

/// Outgoing arguments, classified.
#[derive(Clone)]
pub struct Args {
    pub ints: [u64; NI],
    pub fps: [f64; NF],
    pub stack: [u64; NS],
    ni: usize,
    nf: usize,
    ns: usize,
}

impl Default for Args {
    fn default() -> Self {
        Args { ints: [0; NI], fps: [0.0; NF], stack: [0; NS], ni: 0, nf: 0, ns: 0 }
    }
}

impl Args {
    fn push_stack(&mut self, v: u64) -> Result<(), String> {
        if self.ns >= NS {
            return Err(format!("más de {NS} argumentos en pila"));
        }
        self.stack[self.ns] = v;
        self.ns += 1;
        Ok(())
    }
    pub fn int(&mut self, v: u64) -> Result<(), String> {
        if self.ni < NI {
            self.ints[self.ni] = v;
            self.ni += 1;
            Ok(())
        } else {
            self.push_stack(v)
        }
    }
    pub fn f32(&mut self, v: f32) -> Result<(), String> {
        if self.nf < NF {
            self.fps[self.nf] = f64::from_bits(v.to_bits() as u64);
            self.nf += 1;
            Ok(())
        } else {
            self.push_stack(v.to_bits() as u64)
        }
    }
    pub fn f64(&mut self, v: f64) -> Result<(), String> {
        if self.nf < NF {
            self.fps[self.nf] = v;
            self.nf += 1;
            Ok(())
        } else {
            self.push_stack(v.to_bits())
        }
    }
}

/// Call `f` returning the integer register (rax / x0).
///
/// # Safety
/// `f` must be a C function whose parameters match the classified args.
pub unsafe fn call_int(f: usize, a: &Args) -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        let g: extern "C" fn(u64, u64, u64, u64, u64, u64, f64, f64, f64, f64, f64, f64, f64, f64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(f) };
        g(a.ints[0], a.ints[1], a.ints[2], a.ints[3], a.ints[4], a.ints[5], a.fps[0], a.fps[1], a.fps[2], a.fps[3], a.fps[4], a.fps[5], a.fps[6], a.fps[7], a.stack[0], a.stack[1], a.stack[2], a.stack[3], a.stack[4], a.stack[5], a.stack[6], a.stack[7], a.stack[8], a.stack[9], a.stack[10], a.stack[11], a.stack[12], a.stack[13], a.stack[14], a.stack[15], a.stack[16], a.stack[17], a.stack[18], a.stack[19], a.stack[20], a.stack[21], a.stack[22], a.stack[23])
    }
    #[cfg(target_arch = "aarch64")]
    {
        let g: extern "C" fn(u64, u64, u64, u64, u64, u64, u64, u64, f64, f64, f64, f64, f64, f64, f64, f64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(f) };
        g(a.ints[0], a.ints[1], a.ints[2], a.ints[3], a.ints[4], a.ints[5], a.ints[6], a.ints[7], a.fps[0], a.fps[1], a.fps[2], a.fps[3], a.fps[4], a.fps[5], a.fps[6], a.fps[7], a.stack[0], a.stack[1], a.stack[2], a.stack[3], a.stack[4], a.stack[5], a.stack[6], a.stack[7], a.stack[8], a.stack[9], a.stack[10], a.stack[11], a.stack[12], a.stack[13], a.stack[14], a.stack[15], a.stack[16], a.stack[17], a.stack[18], a.stack[19], a.stack[20], a.stack[21], a.stack[22], a.stack[23])
    }
}

/// Call `f` returning the floating-point register (xmm0 / v0) as raw
/// bits of a double (a `float` result is in the low 32 bits).
///
/// # Safety
/// As `call_int`.
pub unsafe fn call_fp(f: usize, a: &Args) -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        let g: extern "C" fn(u64, u64, u64, u64, u64, u64, f64, f64, f64, f64, f64, f64, f64, f64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> f64 = unsafe { std::mem::transmute(f) };
        g(a.ints[0], a.ints[1], a.ints[2], a.ints[3], a.ints[4], a.ints[5], a.fps[0], a.fps[1], a.fps[2], a.fps[3], a.fps[4], a.fps[5], a.fps[6], a.fps[7], a.stack[0], a.stack[1], a.stack[2], a.stack[3], a.stack[4], a.stack[5], a.stack[6], a.stack[7], a.stack[8], a.stack[9], a.stack[10], a.stack[11], a.stack[12], a.stack[13], a.stack[14], a.stack[15], a.stack[16], a.stack[17], a.stack[18], a.stack[19], a.stack[20], a.stack[21], a.stack[22], a.stack[23]).to_bits()
    }
    #[cfg(target_arch = "aarch64")]
    {
        let g: extern "C" fn(u64, u64, u64, u64, u64, u64, u64, u64, f64, f64, f64, f64, f64, f64, f64, f64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> f64 = unsafe { std::mem::transmute(f) };
        g(a.ints[0], a.ints[1], a.ints[2], a.ints[3], a.ints[4], a.ints[5], a.ints[6], a.ints[7], a.fps[0], a.fps[1], a.fps[2], a.fps[3], a.fps[4], a.fps[5], a.fps[6], a.fps[7], a.stack[0], a.stack[1], a.stack[2], a.stack[3], a.stack[4], a.stack[5], a.stack[6], a.stack[7], a.stack[8], a.stack[9], a.stack[10], a.stack[11], a.stack[12], a.stack[13], a.stack[14], a.stack[15], a.stack[16], a.stack[17], a.stack[18], a.stack[19], a.stack[20], a.stack[21], a.stack[22], a.stack[23]).to_bits()
    }
}

/// Register image of an incoming C call (fixed + variadic arguments).
pub struct Regs {
    pub ints: [u64; NI],
    pub fps: [f64; NF],
    pub stack: [u64; NS],
}

/// Reads arguments from a `Regs` image in C ABI order.
pub struct RegsReader<'a> {
    r: &'a Regs,
    gi: usize,
    fi: usize,
    si: usize,
}

impl<'a> RegsReader<'a> {
    /// Start after `fixed` integer-class arguments.
    pub fn new(r: &'a Regs, fixed: usize) -> Self {
        RegsReader { r, gi: fixed, fi: 0, si: 0 }
    }
    pub fn int(&mut self) -> u64 {
        if self.gi < NI {
            self.gi += 1;
            self.r.ints[self.gi - 1]
        } else {
            self.si += 1;
            self.r.stack.get(self.si - 1).copied().unwrap_or(0)
        }
    }
    /// A double (variadic `float`s arrive promoted to double).
    pub fn fp(&mut self) -> f64 {
        if self.fi < NF {
            self.fi += 1;
            self.r.fps[self.fi - 1]
        } else {
            self.si += 1;
            f64::from_bits(self.r.stack.get(self.si - 1).copied().unwrap_or(0))
        }
    }
}

/// Define `extern "C"` functions receiving the full register image.
/// `$name` gets a `Regs` and returns `$ret`.
#[macro_export]
#[doc(hidden)]
macro_rules! a2_regs_fn {
    ($vis:vis fn $name:ident -> $ret:ty, $body:expr) => {
        #[cfg(target_arch = "x86_64")]
        #[allow(clippy::too_many_arguments)]
        $vis unsafe extern "C" fn $name(a0: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, f0: f64, f1: f64, f2: f64, f3: f64, f4: f64, f5: f64, f6: f64, f7: f64, s0: u64, s1: u64, s2: u64, s3: u64, s4: u64, s5: u64, s6: u64, s7: u64, s8: u64, s9: u64, s10: u64, s11: u64, s12: u64, s13: u64, s14: u64, s15: u64, s16: u64, s17: u64, s18: u64, s19: u64, s20: u64, s21: u64, s22: u64, s23: u64) -> $ret {
            let regs = $crate::native::call::Regs { ints: [a0, a1, a2, a3, a4, a5], fps: [f0, f1, f2, f3, f4, f5, f6, f7], stack: [s0, s1, s2, s3, s4, s5, s6, s7, s8, s9, s10, s11, s12, s13, s14, s15, s16, s17, s18, s19, s20, s21, s22, s23] };
            let f: fn(&$crate::native::call::Regs) -> $ret = $body;
            f(&regs)
        }
        #[cfg(target_arch = "aarch64")]
        #[allow(clippy::too_many_arguments)]
        $vis unsafe extern "C" fn $name(a0: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, a6: u64, a7: u64, f0: f64, f1: f64, f2: f64, f3: f64, f4: f64, f5: f64, f6: f64, f7: f64, s0: u64, s1: u64, s2: u64, s3: u64, s4: u64, s5: u64, s6: u64, s7: u64, s8: u64, s9: u64, s10: u64, s11: u64, s12: u64, s13: u64, s14: u64, s15: u64, s16: u64, s17: u64, s18: u64, s19: u64, s20: u64, s21: u64, s22: u64, s23: u64) -> $ret {
            let regs = $crate::native::call::Regs { ints: [a0, a1, a2, a3, a4, a5, a6, a7], fps: [f0, f1, f2, f3, f4, f5, f6, f7], stack: [s0, s1, s2, s3, s4, s5, s6, s7, s8, s9, s10, s11, s12, s13, s14, s15, s16, s17, s18, s19, s20, s21, s22, s23] };
            let f: fn(&$crate::native::call::Regs) -> $ret = $body;
            f(&regs)
        }
    };
}

/// Reads arguments from a C `va_list` (passed as a pointer on both ABIs).
pub struct VaReader {
    p: *mut u8,
}

impl VaReader {
    /// # Safety
    /// `p` must point to a live `va_list` of the platform ABI.
    pub unsafe fn new(p: *mut u8) -> Self {
        VaReader { p }
    }

    #[cfg(target_arch = "x86_64")]
    pub fn int(&mut self) -> u64 {
        // struct { u32 gp_offset; u32 fp_offset; void* overflow; void* reg_save; }
        unsafe {
            let gp = self.p as *mut u32;
            let overflow = self.p.add(8) as *mut *mut u64;
            let save = *(self.p.add(16) as *const *const u8);
            if *gp < 48 {
                let v = *(save.add(*gp as usize) as *const u64);
                *gp += 8;
                v
            } else {
                let v = **overflow;
                *overflow = (*overflow).add(1);
                v
            }
        }
    }
    #[cfg(target_arch = "x86_64")]
    pub fn fp(&mut self) -> f64 {
        unsafe {
            let fpo = self.p.add(4) as *mut u32;
            let overflow = self.p.add(8) as *mut *mut u64;
            let save = *(self.p.add(16) as *const *const u8);
            if *fpo < 176 {
                let v = *(save.add(*fpo as usize) as *const f64);
                *fpo += 16;
                v
            } else {
                let v = f64::from_bits(**overflow);
                *overflow = (*overflow).add(1);
                v
            }
        }
    }

    #[cfg(target_arch = "aarch64")]
    pub fn int(&mut self) -> u64 {
        // struct { void* stack; void* gr_top; void* vr_top; i32 gr_offs; i32 vr_offs; }
        unsafe {
            let stack = self.p as *mut *mut u64;
            let gr_top = *(self.p.add(8) as *const *const u8);
            let gr_offs = self.p.add(24) as *mut i32;
            if *gr_offs < 0 {
                let v = *(gr_top.offset(*gr_offs as isize) as *const u64);
                *gr_offs += 8;
                v
            } else {
                let v = **stack;
                *stack = (*stack).add(1);
                v
            }
        }
    }
    #[cfg(target_arch = "aarch64")]
    pub fn fp(&mut self) -> f64 {
        unsafe {
            let stack = self.p as *mut *mut u64;
            let vr_top = *(self.p.add(16) as *const *const u8);
            let vr_offs = self.p.add(28) as *mut i32;
            if *vr_offs < 0 {
                let v = *(vr_top.offset(*vr_offs as isize) as *const f64);
                *vr_offs += 16;
                v
            } else {
                let v = f64::from_bits(**stack);
                *stack = (*stack).add(1);
                v
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    extern "C" fn many(a: i32, b: f64, c: i64, d: f32, e: i32, f: i32, g: i32, h: i32, i: f64, j: f32, k: i32, l: i32, m: i32) -> f64 {
        a as f64 + b + c as f64 + d as f64 + e as f64 + f as f64 + g as f64 + h as f64 + i + j as f64 + k as f64 + l as f64 + m as f64
    }
    extern "C" fn ret_float(x: f32) -> f32 {
        x * 2.0
    }

    #[test]
    fn classify_and_call() {
        let mut a = Args::default();
        a.int(1).unwrap();
        a.f64(2.5).unwrap();
        a.int(3).unwrap();
        a.f32(4.5).unwrap();
        for v in [5u64, 6, 7, 8] {
            a.int(v).unwrap();
        }
        a.f64(9.0).unwrap();
        a.f32(10.0).unwrap();
        for v in [11u64, 12, 13] {
            a.int(v).unwrap();
        }
        let r = f64::from_bits(unsafe { call_fp(many as usize, &a) });
        assert_eq!(r, 1.0 + 2.5 + 3.0 + 4.5 + 5.0 + 6.0 + 7.0 + 8.0 + 9.0 + 10.0 + 11.0 + 12.0 + 13.0);
        let mut b = Args::default();
        b.f32(1.25).unwrap();
        let bits = unsafe { call_fp(ret_float as usize, &b) };
        assert_eq!(f32::from_bits(bits as u32), 2.5);
    }
}
