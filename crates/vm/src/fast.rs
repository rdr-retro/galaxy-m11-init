//! Camino rápido del intérprete.
//!
//! El código se decodifica una vez en instrucciones compactas con los
//! registros ya comprobados, y cada llamada, campo, tipo o cadena recuerda lo
//! que resolvió la última vez (cachés directas por instrucción). Las cachés se
//! vacían solas cuando cambia el registro de clases (`ClassMap::generation`),
//! así que un cambio de perfil o una app nueva nunca ve datos de la anterior.
//! Lo que aquí no se sabe hacer sigue por el camino general de `lib.rs`.

use crate::fields::{ClassName, MethodName, Shape};
use crate::object::{FieldKey, Frame, MethodInfo, MethodKind, Object, ObjectKind, Outcome, VmError};
use crate::{hang, signature, Vm};
use asteroid_dex::opcode::{decode, DecodedInstruction};
use asteroid_dex::{CodeItem, DexFile};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Una instrucción decodificada. `w` = 0: hay que decodificarla de nuevo.
#[derive(Clone, Copy, Default)]
pub(crate) struct Insn { pub op: u8, pub w: u8, fast: bool, pub a: u32, pub b: u32, pub c: u32 }

/// Código de un método listo para ejecutar.
pub(crate) struct Code { insns: Box<[Insn]>, pub item: Arc<CodeItem>, pub dex: Arc<DexFile>, pub dex_id: usize }

/// Registros que ocupa cada operando (0: no es un registro).
fn operands(op: u8) -> (u32, u32, u32) {
    match op {
        0x04..=0x06 => (2, 2, 0),
        0x01..=0x09 => (1, 1, 0),
        0x0b | 0x16..=0x19 => (2, 0, 0),
        0x0a | 0x0c | 0x0d | 0x12..=0x15 | 0x38..=0x3d => (1, 0, 0),
        0x21 => (1, 1, 0),
        0x2d | 0x2e => (1, 1, 1),
        0x2f..=0x31 => (1, 2, 2),
        0x32..=0x37 => (1, 1, 0),
        0x45 | 0x4c => (2, 1, 1),
        0x44..=0x51 => (1, 1, 1),
        0x53 | 0x5a => (2, 1, 0),
        0x52..=0x5f => (1, 1, 0),
        0x61 | 0x68 => (2, 0, 0),
        0x60..=0x6d => (1, 0, 0),
        0x7d | 0x7e | 0x80 | 0x86 | 0x8b => (2, 2, 0),
        0x81 | 0x83 | 0x88 | 0x89 => (2, 1, 0),
        0x84 | 0x85 | 0x8a | 0x8c => (1, 2, 0),
        0x7b..=0x8f => (1, 1, 0),
        0x90..=0x9a | 0xa6..=0xaa => (1, 1, 1),
        0x9b..=0xa2 | 0xab..=0xaf => (2, 2, 2),
        0xa3..=0xa5 => (2, 2, 1),
        0xb0..=0xba | 0xc6..=0xca | 0xd0..=0xe2 => (1, 1, 0),
        0xbb..=0xc2 | 0xcb..=0xcf => (2, 2, 0),
        0xc3..=0xc5 => (2, 1, 0),
        _ => (0, 0, 0),
    }
}

/// Instrucciones que ejecuta `run_fast`.
fn has_fast_path(op: u8) -> bool {
    matches!(op, 0x00..=0x0d | 0x12..=0x19 | 0x21 | 0x28..=0x2a | 0x2d..=0x3d | 0x44..=0x6d | 0x7b..=0xe2)
}

/// Opcodes "quick" de dexopt: mismo formato que el normal.
pub(crate) fn unquicken(op: u8) -> u8 {
    match op {
        0xF1 | 0xF3 => 0x52,
        0xF2 => 0x53,
        0xF4 | 0xF6 => 0x59,
        0xF5 => 0x5a,
        0xF7 => 0x6E,
        0xF8 => 0x74,
        0xF9 => 0x6F,
        0xFA => 0x75,
        _ => op,
    }
}

impl Insn {
    fn pack(d: &DecodedInstruction, pc: usize, len: usize, regs: u32) -> Insn {
        let op = unquicken(d.opcode);
        let mut i = Insn { op, w: d.width() as u8, fast: false, a: d.v_a, b: d.v_b, c: d.v_c };
        match op {
            0x18 => (i.b, i.c) = (d.v_b_wide as u32, (d.v_b_wide >> 32) as u32),
            0x24 | 0x6e..=0x72 | 0xf0 => i.c = d.arg.iter().enumerate().fold(0, |v, (n, r)| v | (r & 15) << (4 * n)),
            _ => {}
        }
        let back = i.unpack(d);
        if (back.v_a, back.v_b, back.v_c, back.v_b_wide, back.arg) != (d.v_a, d.v_b, d.v_c, d.v_b_wide, d.arg) { return Insn::default(); }
        let (ra, rb, rc) = operands(op);
        let fits = |r: u32, n: u32| n == 0 || r as u64 + n as u64 <= regs as u64;
        let jump = match op { 0x28..=0x2a => i.a, 0x32..=0x37 => i.c, 0x38..=0x3d => i.b, _ => 0 };
        let lands = (0..len as i64).contains(&(pc as i64 + jump as i32 as i64));
        i.fast = has_fast_path(op) && fits(i.a, ra) && fits(i.b, rb) && fits(i.c, rc) && lands;
        i
    }

    /// La instrucción completa; `like` solo aporta lo que no se guarda.
    fn unpack(&self, like: &DecodedInstruction) -> DecodedInstruction {
        let mut d = DecodedInstruction { v_a: self.a, v_b: self.b, v_b_wide: 0, v_c: self.c, arg: [0; 5], opcode: self.op, format: like.format };
        match self.op {
            0x18 => (d.v_b, d.v_c, d.v_b_wide) = (like.v_b, like.v_c, self.b as u64 | (self.c as u64) << 32),
            0x24 | 0x6e..=0x72 | 0xf0 => {
                d.v_c = like.v_c;
                for n in 0..5 { d.arg[n] = self.c >> (4 * n) & 15; }
            }
            _ => {}
        }
        d
    }
    #[inline]
    pub(crate) fn arg(&self, n: usize) -> usize { (self.c >> (4 * n) & 15) as usize }
}

impl Code {
    pub(crate) fn new(item: Arc<CodeItem>, dex: Arc<DexFile>, dex_id: usize) -> Code {
        let len = item.insns.len();
        let mut insns = vec![Insn::default(); len];
        // Una instrucción desconocida no estropea las demás: se salta y, si
        // se llega a ejecutar, `any` da el error en su sitio.
        let mut pc = 0;
        while pc < len {
            pc += match asteroid_dex::opcode::entry_at(&item.insns, pc) {
                Ok((entry, width)) => {
                    if let asteroid_dex::opcode::DisasmEntry::Instruction { decoded, .. } = entry {
                        insns[pc] = Insn::pack(&decoded, pc, len, item.registers_size as u32);
                    }
                    width.max(1)
                }
                Err(_) => 1,
            };
        }
        Code { insns: insns.into(), item, dex, dex_id }
    }
    #[inline]
    pub(crate) fn at(&self, pc: usize) -> Insn { self.insns.get(pc).copied().unwrap_or_default() }

    /// Como `at`, decodificando en el momento lo que `new` no pudo guardar.
    pub(crate) fn any(&self, pc: usize) -> Insn {
        let i = self.at(pc);
        if i.w != 0 { return i; }
        let n = self.item.insns.len();
        self.item.insns.get(pc..).and_then(|c| decode(c).ok()).map_or(i, |d| Insn::pack(&d, pc, n, self.item.registers_size as u32))
    }

    pub(crate) fn full(&self, pc: usize) -> Result<DecodedInstruction, VmError> {
        let mut d = decode(&self.item.insns[pc..]).map_err(VmError::Decode)?;
        d.opcode = unquicken(d.opcode);
        Ok(d)
    }
}

/// Método ya resuelto para una llamada.
pub(crate) struct Target {
    declaring: ClassName,
    method: MethodInfo,
    sig: String,
    name: &'static MethodName,
    code: Option<Arc<Code>>,
}

struct Call { site: u64, class: usize, target: Arc<Target> }

#[derive(Clone, Copy, PartialEq)]
enum Rule {
    None,
    /// El hueco manda: sin escribir, vale 0 al leer y se escribe tal cual.
    Slot,
    /// Solo si ya está escrito.
    IfSet,
    /// La forma no tiene ese campo.
    Zero,
}

#[derive(Clone, Copy)]
struct Field { site: u64, shape: usize, slot: u32, rule: Rule }
#[derive(Clone, Copy)]
struct Static { site: u64, narrow: u32, wide: u32 }
#[derive(Clone, Copy)]
struct TypeTest { site: u64, class: usize, yes: bool }
#[derive(Clone, Copy)]
struct New { site: u64, class: ClassName, shape: &'static Shape }

const NO_SITE: u64 = u64::MAX;
const SIZE: usize = 4096;

#[inline]
fn site(dex_id: usize, index: u32) -> u64 { (dex_id as u64) << 32 | index as u64 }
#[inline]
fn bucket(site: u64, with: usize) -> usize {
    ((site ^ (with as u64).rotate_left(17)).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 52) as usize
}

/// Lo que el intérprete recuerda por instrucción.
pub(crate) struct Caches {
    generation: u64,
    calls: Vec<Option<Call>>,
    gets: Vec<Field>,
    puts: Vec<Field>,
    statics: Vec<Static>,
    tests: Vec<TypeTest>,
    news: Vec<Option<New>>,
    strings: Vec<(u64, u32)>,
    /// Bancos de registros para reutilizar.
    regs: Vec<Vec<u32>>,
    /// Diagnóstico pedido: todo por el camino general.
    slow_calls: bool,
}

const NO_FIELD: Field = Field { site: NO_SITE, shape: 0, slot: 0, rule: Rule::None };
const NO_STATIC: Static = Static { site: NO_SITE, narrow: 0, wide: 0 };
const NO_TEST: TypeTest = TypeTest { site: NO_SITE, class: 0, yes: false };

impl Default for Caches {
    fn default() -> Caches {
        Caches {
            generation: 0,
            calls: (0..SIZE).map(|_| None).collect(),
            gets: vec![NO_FIELD; SIZE],
            puts: vec![NO_FIELD; SIZE],
            statics: vec![NO_STATIC; SIZE],
            tests: vec![NO_TEST; SIZE],
            news: vec![None; SIZE],
            strings: vec![(NO_SITE, 0); SIZE],
            regs: Vec::new(),
            slow_calls: crate::method_profile_enabled() || !crate::traced_methods().is_empty()
                || ["A2_TRACE", "A2_TRACE_ONLY"].iter().any(|v| std::env::var_os(v).is_some()),
        }
    }
}

impl Caches {
    #[cold]
    fn forget(&mut self, generation: u64) {
        self.generation = generation;
        self.calls.iter_mut().for_each(|c| *c = None);
        self.gets.fill(NO_FIELD);
        self.puts.fill(NO_FIELD);
        self.statics.fill(NO_STATIC);
        self.tests.fill(NO_TEST);
        self.news.fill(None);
    }
    /// Cadenas literales vivas: raíces del recolector.
    pub(crate) fn roots(&self) -> impl Iterator<Item = u32> + '_ { self.strings.iter().map(|s| s.1).filter(|h| *h != 0) }

    /// Registros para una llamada, con los argumentos al final.
    pub(crate) fn frame(&mut self, code: &CodeItem, incoming: &[u32]) -> Result<Frame, VmError> {
        let (n, ins) = (code.registers_size as usize, code.ins_size as usize);
        if incoming.len() != ins || ins > n { return Frame::new(code, incoming); }
        let mut regs = self.regs.pop().unwrap_or_default();
        regs.clear();
        regs.resize(n - ins, 0);
        regs.extend_from_slice(incoming);
        Ok(Frame { regs, pc: 0, result: 0, result_wide: 0, exception: 0, code_len: code.insns.len() })
    }
    pub(crate) fn recycle(&mut self, regs: Vec<u32>) {
        if self.regs.len() < 64 { self.regs.push(regs); }
    }
}

macro_rules! array {
    ($vm:expr, $h:expr) => {
        match $vm.heap.get($h.wrapping_sub(1) as usize) { Some(Object { kind: ObjectKind::Array { elems, .. }, .. }) => elems, _ => break }
    };
}

impl Vm {
    #[inline]
    fn fresh_caches(&mut self) {
        if self.fast.generation != self.classes.generation {
            let g = self.classes.generation;
            self.fast.forget(g);
        }
    }

    /// Ejecuta desde `frame.pc` mientras las instrucciones tengan camino
    /// rápido; vuelve con `frame.pc` en la primera que no lo tiene. Nada de
    /// lo que hace reserva objetos, lanza excepciones ni llama a métodos.
    #[inline]
    pub(crate) fn run_fast(&mut self, code: &Code, frame: &mut Frame, steps: &mut u64, limit: u64) {
        self.fresh_caches();
        debug_assert!(frame.regs.len() >= code.item.registers_size as usize);
        let regs = frame.regs.as_mut_ptr();
        let mut pc = frame.pc;
        let mut done = 0u64;
        // SAFETY: `Insn::fast` solo se pone si todos los registros de la
        // instrucción caben en `registers_size`, y el banco mide eso.
        macro_rules! r { ($i:expr) => { unsafe { *regs.add($i as usize) } } }
        macro_rules! w { ($i:expr, $v:expr) => { { let v: u32 = $v; unsafe { *regs.add($i as usize) = v } } } }
        macro_rules! rl { ($i:expr) => { unsafe { (regs.add($i as usize) as *const [u32; 2]).read() } } }
        macro_rules! rw { ($i:expr) => { { let [lo, hi] = rl!($i); lo as u64 | (hi as u64) << 32 } } }
        macro_rules! ww { ($i:expr, $v:expr) => { { let v: u64 = $v; unsafe { (regs.add($i as usize) as *mut [u32; 2]).write([v as u32, (v >> 32) as u32]) } } } }
        macro_rules! int { ($i:expr, $x:expr, $y:expr, |$a:ident, $b:ident| $e:expr) => { { let ($a, $b) = ($x as i32, $y as i32); w!($i.a, ($e) as u32) } } }
        macro_rules! long { ($i:expr, $x:expr, $y:expr, |$a:ident, $b:ident| $e:expr) => { { let ($a, $b) = ($x as i64, $y as i64); ww!($i.a, ($e) as u64) } } }
        macro_rules! float { ($i:expr, $x:expr, $y:expr, |$a:ident, $b:ident| $e:expr) => { { let ($a, $b) = (f32::from_bits($x), f32::from_bits($y)); w!($i.a, ($e).to_bits()) } } }
        macro_rules! double { ($i:expr, $x:expr, $y:expr, |$a:ident, $b:ident| $e:expr) => { { let ($a, $b) = (f64::from_bits($x), f64::from_bits($y)); ww!($i.a, ($e).to_bits()) } } }
        macro_rules! nonzero { ($v:expr) => { if $v == 0 { break } } }
        macro_rules! jump { ($off:expr) => { {
            pc = (pc as isize + $off as i32 as isize) as usize;
            done += 1;
            // De vez en cuando se mira si hay que parar o ceder el turno.
            if done & 63 == 0 {
                if hang::aborting() || *steps + done >= limit { break; }
                self.preempt();
                self.fresh_caches();
            }
            continue;
        } } }
        macro_rules! jump_if { ($c:expr, $off:expr) => { if $c { jump!($off) } } }

        loop {
            let Some(&i) = code.insns.get(pc) else { break };
            if !i.fast { break; }
            match i.op {
                0x00 => {}
                0x01..=0x03 | 0x07..=0x09 => w!(i.a, r!(i.b)),
                0x04..=0x06 => ww!(i.a, rw!(i.b)),
                0x0a | 0x0c => w!(i.a, frame.result),
                0x0b => ww!(i.a, frame.result_wide),
                0x0d => w!(i.a, frame.exception),
                0x12..=0x14 => w!(i.a, i.b),
                0x15 => w!(i.a, i.b << 16),
                0x16 | 0x17 => ww!(i.a, i.b as i32 as i64 as u64),
                0x18 => ww!(i.a, i.b as u64 | (i.c as u64) << 32),
                0x19 => ww!(i.a, (i.b as u64) << 48),
                0x21 => w!(i.a, array!(self, r!(i.b)).len() as u32),
                0x28..=0x2a => jump!(i.a),
                0x2d | 0x2e => w!(i.a, crate::cmp_floats(f32::from_bits(r!(i.b)), f32::from_bits(r!(i.c)), i.op == 0x2d) as u32),
                0x2f | 0x30 => w!(i.a, crate::cmp_doubles(f64::from_bits(rw!(i.b)), f64::from_bits(rw!(i.c)), i.op == 0x2f) as u32),
                0x31 => w!(i.a, (rw!(i.b) as i64).cmp(&(rw!(i.c) as i64)) as i32 as u32),
                0x32 => jump_if!(r!(i.a) == r!(i.b), i.c),
                0x33 => jump_if!(r!(i.a) != r!(i.b), i.c),
                0x34 => jump_if!((r!(i.a) as i32) < r!(i.b) as i32, i.c),
                0x35 => jump_if!(r!(i.a) as i32 >= r!(i.b) as i32, i.c),
                0x36 => jump_if!(r!(i.a) as i32 > r!(i.b) as i32, i.c),
                0x37 => jump_if!(r!(i.a) as i32 <= r!(i.b) as i32, i.c),
                0x38 => jump_if!(r!(i.a) == 0, i.b),
                0x39 => jump_if!(r!(i.a) != 0, i.b),
                0x3a => jump_if!((r!(i.a) as i32) < 0, i.b),
                0x3b => jump_if!(r!(i.a) as i32 >= 0, i.b),
                0x3c => jump_if!(r!(i.a) as i32 > 0, i.b),
                0x3d => jump_if!(r!(i.a) as i32 <= 0, i.b),
                0x44..=0x4a => {
                    let Some(v) = array!(self, r!(i.b)).get(r!(i.c) as usize) else { break };
                    match i.op {
                        0x45 => ww!(i.a, v),
                        0x48 => w!(i.a, v as i8 as i32 as u32),
                        0x49 => w!(i.a, v as u16 as u32),
                        0x4a => w!(i.a, v as i16 as i32 as u32),
                        _ => w!(i.a, v as u32),
                    }
                }
                0x4b..=0x51 => {
                    let v = match i.op {
                        0x4c => rw!(i.a),
                        0x4e => (r!(i.a) & 1) as u64,
                        0x4f => r!(i.a) as u8 as u64,
                        0x50 | 0x51 => r!(i.a) as u16 as u64,
                        _ => r!(i.a) as u64,
                    };
                    let Some(Object { kind: ObjectKind::Array { elems, .. }, .. }) = self.heap.get_mut(r!(i.b).wrapping_sub(1) as usize) else { break };
                    if !elems.set(r!(i.c) as usize, v) { break; }
                }
                0x52..=0x58 => {
                    let h = r!(i.b);
                    let Some(lo) = self.field_get(code, i.c, h, false) else { break };
                    if i.op == 0x53 {
                        let Some(hi) = self.field_get(code, i.c, h, true) else { break };
                        ww!(i.a, lo as u64 | (hi as u64) << 32);
                    } else {
                        w!(i.a, lo);
                    }
                }
                0x59..=0x5f => {
                    let h = r!(i.b);
                    if i.op == 0x5a {
                        let v = rw!(i.a);
                        if !self.field_put(code, i.c, h, false, v as u32) || !self.field_put(code, i.c, h, true, (v >> 32) as u32) { break; }
                    } else if !self.field_put(code, i.c, h, false, r!(i.a)) {
                        break;
                    }
                }
                0x60..=0x6d => {
                    let s = site(code.dex_id, i.b);
                    let e = self.fast.statics[bucket(s, 0)];
                    if e.site != s { break; }
                    let (n, wide) = (e.narrow as usize, e.wide as usize);
                    match i.op {
                        0x61 => {
                            let Some(v) = self.statics_wide.at(wide).or_else(|| self.statics.at(n).map(u64::from)) else { break };
                            ww!(i.a, v)
                        }
                        0x60..=0x66 => {
                            let Some(v) = self.statics.at(n) else { break };
                            w!(i.a, v)
                        }
                        0x68 => {
                            let v = rw!(i.a);
                            self.statics_wide.put_at(wide, v);
                            self.statics.put_at(n, v as u32);
                        }
                        _ => self.statics.put_at(n, r!(i.a)),
                    }
                }
                0x7b => w!(i.a, r!(i.b).wrapping_neg()),
                0x7c => w!(i.a, !r!(i.b)),
                0x7d => ww!(i.a, rw!(i.b).wrapping_neg()),
                0x7e => ww!(i.a, !rw!(i.b)),
                0x7f => w!(i.a, (-f32::from_bits(r!(i.b))).to_bits()),
                0x80 => ww!(i.a, (-f64::from_bits(rw!(i.b))).to_bits()),
                0x81 => ww!(i.a, r!(i.b) as i32 as i64 as u64),
                0x82 => w!(i.a, (r!(i.b) as i32 as f32).to_bits()),
                0x83 => ww!(i.a, (r!(i.b) as i32 as f64).to_bits()),
                0x84 => w!(i.a, rw!(i.b) as u32),
                0x85 => w!(i.a, (rw!(i.b) as i64 as f32).to_bits()),
                0x86 => ww!(i.a, (rw!(i.b) as i64 as f64).to_bits()),
                0x87 => w!(i.a, f32::from_bits(r!(i.b)) as i32 as u32),
                0x88 => ww!(i.a, f32::from_bits(r!(i.b)) as i64 as u64),
                0x89 => ww!(i.a, (f32::from_bits(r!(i.b)) as f64).to_bits()),
                0x8a => w!(i.a, f64::from_bits(rw!(i.b)) as i32 as u32),
                0x8b => ww!(i.a, f64::from_bits(rw!(i.b)) as i64 as u64),
                0x8c => w!(i.a, (f64::from_bits(rw!(i.b)) as f32).to_bits()),
                0x8d => w!(i.a, r!(i.b) as i8 as i32 as u32),
                0x8e => w!(i.a, r!(i.b) as u16 as u32),
                0x8f => w!(i.a, r!(i.b) as i16 as i32 as u32),
                0x90 => int!(i, r!(i.b), r!(i.c), |x, y| x.wrapping_add(y)),
                0x91 => int!(i, r!(i.b), r!(i.c), |x, y| x.wrapping_sub(y)),
                0x92 => int!(i, r!(i.b), r!(i.c), |x, y| x.wrapping_mul(y)),
                0x93 => { nonzero!(r!(i.c)); int!(i, r!(i.b), r!(i.c), |x, y| x.wrapping_div(y)) }
                0x94 => { nonzero!(r!(i.c)); int!(i, r!(i.b), r!(i.c), |x, y| x.wrapping_rem(y)) }
                0x95 => int!(i, r!(i.b), r!(i.c), |x, y| x & y),
                0x96 => int!(i, r!(i.b), r!(i.c), |x, y| x | y),
                0x97 => int!(i, r!(i.b), r!(i.c), |x, y| x ^ y),
                0x98 => int!(i, r!(i.b), r!(i.c), |x, y| x.wrapping_shl(y as u32)),
                0x99 => int!(i, r!(i.b), r!(i.c), |x, y| x.wrapping_shr(y as u32)),
                0x9a => int!(i, r!(i.b), r!(i.c), |x, y| (x as u32).wrapping_shr(y as u32)),
                0x9b => long!(i, rw!(i.b), rw!(i.c), |x, y| x.wrapping_add(y)),
                0x9c => long!(i, rw!(i.b), rw!(i.c), |x, y| x.wrapping_sub(y)),
                0x9d => long!(i, rw!(i.b), rw!(i.c), |x, y| x.wrapping_mul(y)),
                0x9e => { nonzero!(rw!(i.c)); long!(i, rw!(i.b), rw!(i.c), |x, y| x.wrapping_div(y)) }
                0x9f => { nonzero!(rw!(i.c)); long!(i, rw!(i.b), rw!(i.c), |x, y| x.wrapping_rem(y)) }
                0xa0 => long!(i, rw!(i.b), rw!(i.c), |x, y| x & y),
                0xa1 => long!(i, rw!(i.b), rw!(i.c), |x, y| x | y),
                0xa2 => long!(i, rw!(i.b), rw!(i.c), |x, y| x ^ y),
                0xa3 => long!(i, rw!(i.b), r!(i.c), |x, y| x.wrapping_shl(y as u32)),
                0xa4 => long!(i, rw!(i.b), r!(i.c), |x, y| x.wrapping_shr(y as u32)),
                0xa5 => long!(i, rw!(i.b), r!(i.c), |x, y| (x as u64).wrapping_shr(y as u32)),
                0xa6 => float!(i, r!(i.b), r!(i.c), |x, y| x + y),
                0xa7 => float!(i, r!(i.b), r!(i.c), |x, y| x - y),
                0xa8 => float!(i, r!(i.b), r!(i.c), |x, y| x * y),
                0xa9 => float!(i, r!(i.b), r!(i.c), |x, y| x / y),
                0xaa => float!(i, r!(i.b), r!(i.c), |x, y| x % y),
                0xab => double!(i, rw!(i.b), rw!(i.c), |x, y| x + y),
                0xac => double!(i, rw!(i.b), rw!(i.c), |x, y| x - y),
                0xad => double!(i, rw!(i.b), rw!(i.c), |x, y| x * y),
                0xae => double!(i, rw!(i.b), rw!(i.c), |x, y| x / y),
                0xaf => double!(i, rw!(i.b), rw!(i.c), |x, y| x % y),
                0xb0 => int!(i, r!(i.a), r!(i.b), |x, y| x.wrapping_add(y)),
                0xb1 => int!(i, r!(i.a), r!(i.b), |x, y| x.wrapping_sub(y)),
                0xb2 => int!(i, r!(i.a), r!(i.b), |x, y| x.wrapping_mul(y)),
                0xb3 => { nonzero!(r!(i.b)); int!(i, r!(i.a), r!(i.b), |x, y| x.wrapping_div(y)) }
                0xb4 => { nonzero!(r!(i.b)); int!(i, r!(i.a), r!(i.b), |x, y| x.wrapping_rem(y)) }
                0xb5 => int!(i, r!(i.a), r!(i.b), |x, y| x & y),
                0xb6 => int!(i, r!(i.a), r!(i.b), |x, y| x | y),
                0xb7 => int!(i, r!(i.a), r!(i.b), |x, y| x ^ y),
                0xb8 => int!(i, r!(i.a), r!(i.b), |x, y| x.wrapping_shl(y as u32)),
                0xb9 => int!(i, r!(i.a), r!(i.b), |x, y| x.wrapping_shr(y as u32)),
                0xba => int!(i, r!(i.a), r!(i.b), |x, y| (x as u32).wrapping_shr(y as u32)),
                0xbb => long!(i, rw!(i.a), rw!(i.b), |x, y| x.wrapping_add(y)),
                0xbc => long!(i, rw!(i.a), rw!(i.b), |x, y| x.wrapping_sub(y)),
                0xbd => long!(i, rw!(i.a), rw!(i.b), |x, y| x.wrapping_mul(y)),
                0xbe => { nonzero!(rw!(i.b)); long!(i, rw!(i.a), rw!(i.b), |x, y| x.wrapping_div(y)) }
                0xbf => { nonzero!(rw!(i.b)); long!(i, rw!(i.a), rw!(i.b), |x, y| x.wrapping_rem(y)) }
                0xc0 => long!(i, rw!(i.a), rw!(i.b), |x, y| x & y),
                0xc1 => long!(i, rw!(i.a), rw!(i.b), |x, y| x | y),
                0xc2 => long!(i, rw!(i.a), rw!(i.b), |x, y| x ^ y),
                0xc3 => long!(i, rw!(i.a), r!(i.b), |x, y| x.wrapping_shl(y as u32)),
                0xc4 => long!(i, rw!(i.a), r!(i.b), |x, y| x.wrapping_shr(y as u32)),
                0xc5 => long!(i, rw!(i.a), r!(i.b), |x, y| (x as u64).wrapping_shr(y as u32)),
                0xc6 => float!(i, r!(i.a), r!(i.b), |x, y| x + y),
                0xc7 => float!(i, r!(i.a), r!(i.b), |x, y| x - y),
                0xc8 => float!(i, r!(i.a), r!(i.b), |x, y| x * y),
                0xc9 => float!(i, r!(i.a), r!(i.b), |x, y| x / y),
                0xca => float!(i, r!(i.a), r!(i.b), |x, y| x % y),
                0xcb => double!(i, rw!(i.a), rw!(i.b), |x, y| x + y),
                0xcc => double!(i, rw!(i.a), rw!(i.b), |x, y| x - y),
                0xcd => double!(i, rw!(i.a), rw!(i.b), |x, y| x * y),
                0xce => double!(i, rw!(i.a), rw!(i.b), |x, y| x / y),
                0xcf => double!(i, rw!(i.a), rw!(i.b), |x, y| x % y),
                0xd0 | 0xd8 => int!(i, r!(i.b), i.c, |x, y| x.wrapping_add(y)),
                0xd1 | 0xd9 => int!(i, r!(i.b), i.c, |x, y| y.wrapping_sub(x)),
                0xd2 | 0xda => int!(i, r!(i.b), i.c, |x, y| x.wrapping_mul(y)),
                0xd3 | 0xdb => { nonzero!(i.c); int!(i, r!(i.b), i.c, |x, y| x.wrapping_div(y)) }
                0xd4 | 0xdc => { nonzero!(i.c); int!(i, r!(i.b), i.c, |x, y| x.wrapping_rem(y)) }
                0xd5 | 0xdd => int!(i, r!(i.b), i.c, |x, y| x & y),
                0xd6 | 0xde => int!(i, r!(i.b), i.c, |x, y| x | y),
                0xd7 | 0xdf => int!(i, r!(i.b), i.c, |x, y| x ^ y),
                0xe0 => int!(i, r!(i.b), i.c, |x, y| x.wrapping_shl(y as u32)),
                0xe1 => int!(i, r!(i.b), i.c, |x, y| x.wrapping_shr(y as u32)),
                0xe2 => int!(i, r!(i.b), i.c, |x, y| (x as u32).wrapping_shr(y as u32)),
                _ => break,
            }
            pc += i.w as usize;
            done += 1;
        }
        *steps += done;
        frame.pc = pc;
    }

    #[inline]
    fn field_get(&mut self, code: &Code, index: u32, h: u32, hi: bool) -> Option<u32> {
        let fields = &self.heap.get(h.wrapping_sub(1) as usize)?.fields;
        let (s, shape) = (site(code.dex_id, index) | (hi as u64) << 63, fields.shape().id());
        let n = bucket(s, shape);
        let mut e = self.fast.gets[n];
        if e.site != s || e.shape != shape {
            e = self.learn_field(code, index, h, hi, false)?;
            self.fast.gets[n] = e;
        }
        let fields = &self.heap.get(h.wrapping_sub(1) as usize)?.fields;
        match e.rule {
            Rule::Slot => fields.at(e.slot as usize).or_else(|| fields.plain().then_some(0)),
            Rule::IfSet => fields.at(e.slot as usize),
            Rule::Zero => fields.plain().then_some(0),
            Rule::None => None,
        }
    }

    #[inline]
    fn field_put(&mut self, code: &Code, index: u32, h: u32, hi: bool, value: u32) -> bool {
        let Some(obj) = self.heap.get(h.wrapping_sub(1) as usize) else { return false };
        let (s, shape) = (site(code.dex_id, index) | (hi as u64) << 63, obj.fields.shape().id());
        let n = bucket(s, shape);
        let mut e = self.fast.puts[n];
        if e.site != s || e.shape != shape {
            let Some(new) = self.learn_field(code, index, h, hi, true) else { return false };
            e = new;
            self.fast.puts[n] = e;
        }
        let fields = &mut self.heap[h as usize - 1].fields;
        match e.rule {
            Rule::Slot if fields.plain() => fields.put_at(e.slot as usize, value),
            Rule::Slot | Rule::IfSet if fields.at(e.slot as usize).is_some() => fields.put_at(e.slot as usize, value),
            _ => return false,
        }
        true
    }

    /// Dónde está el campo `index` en los objetos con la forma de `h`, con
    /// las mismas reglas que `get_field_by_keys` y `set_field_by_keys`.
    #[cold]
    fn learn_field(&self, code: &Code, index: u32, h: u32, hi: bool, put: bool) -> Option<Field> {
        let keys = self.field_keys(&code.dex, index as usize, hi)?;
        let fields = &self.object(h)?.fields;
        let shape = fields.shape();
        let mut e = Field { site: site(code.dex_id, index) | (hi as u64) << 63, shape: shape.id(), slot: 0, rule: Rule::None };
        let exact = shape.slot(&keys.exact);
        if let Some(owner) = &keys.owner {
            if let Some(slot) = shape.slot(owner) {
                e.slot = slot as u32;
                // Al leer, si no está escrito se mira también la clave tal
                // como la nombra el código (por una subclase).
                let other = !put && *owner != keys.exact && exact.is_some();
                e.rule = if other { Rule::IfSet } else { Rule::Slot };
            }
            return Some(e);
        }
        // Un campo que falta y se escribe cambia la forma: camino general.
        (e.slot, e.rule) = match (exact, shape.slots_like(&keys.exact.1, &keys.exact.2).as_slice()) {
            (Some(slot), [_]) => (slot as u32, Rule::Slot),
            (Some(slot), _) => (slot as u32, Rule::IfSet),
            (None, [slot]) => (*slot as u32, if put { Rule::IfSet } else { Rule::Slot }),
            (None, []) if !put => (0, Rule::Zero),
            _ => (0, Rule::None),
        };
        Some(e)
    }

    /// Recuerda el hueco de un campo estático ya resuelto e inicializado.
    pub(crate) fn learn_static(&mut self, code: &Code, index: u32, key: &FieldKey) {
        self.fresh_caches();
        if !self.initialized.contains(&key.0) { return; }
        let s = site(code.dex_id, index);
        let narrow = self.statics.slot(key.clone()) as u32;
        let wide = self.statics_wide.slot(key.clone()) as u32;
        self.fast.statics[bucket(s, 0)] = Static { site: s, narrow, wide };
    }

    /// Cadena literal: la misma instrucción da siempre el mismo objeto.
    pub(crate) fn literal(&mut self, code: &Code, index: u32) -> Result<u32, VmError> {
        let s = site(code.dex_id, index);
        let n = bucket(s, 0);
        if self.fast.strings[n].0 == s { return Ok(self.fast.strings[n].1); }
        let text = code.dex.strings.get(index as usize).ok_or(asteroid_dex::DexError::StringIndexOutOfBounds(index))?;
        let h = self.alloc_string(text);
        self.fast.strings[n] = (s, h);
        Ok(h)
    }

    /// `is_instance` contra el tipo `index`.
    pub(crate) fn is_type(&mut self, code: &Code, index: u32, h: u32) -> Result<bool, VmError> {
        self.fresh_caches();
        let class = match self.object(h) {
            Some(Object { kind: ObjectKind::RustProxy { .. }, .. }) | None => 0,
            Some(o) => o.class.id(),
        };
        let s = site(code.dex_id, index);
        let n = bucket(s, class);
        let e = self.fast.tests[n];
        if class != 0 && e.site == s && e.class == class { return Ok(e.yes); }
        let target = code.dex.types.get(index as usize).ok_or(asteroid_dex::DexError::IndexOutOfBounds { what: "type", index })?;
        let yes = self.is_instance(h, target);
        if class != 0 { self.fast.tests[n] = TypeTest { site: s, class, yes }; }
        Ok(yes)
    }

    /// `new-instance` del tipo `index`.
    pub(crate) fn new_instance(&mut self, code: &Code, index: u32) -> Result<u32, VmError> {
        self.fresh_caches();
        let s = site(code.dex_id, index);
        let n = bucket(s, 0);
        if let Some(e) = self.fast.news[n].filter(|e| e.site == s) {
            return Ok(self.push_object(Object {
                class: e.class,
                fields: crate::fields::FieldMap::with_shape(e.shape),
                kind: ObjectKind::Ordinary,
                marked: false,
            }));
        }
        let desc = code.dex.types.get(index as usize).ok_or(asteroid_dex::DexError::IndexOutOfBounds { what: "type", index })?;
        let h = self.alloc_object(desc)?;
        if self.initialized.contains(desc.as_str()) {
            let (class, shape) = (self.heap[h as usize - 1].class, self.heap[h as usize - 1].fields.shape());
            self.fresh_caches();
            self.fast.news[n] = Some(New { site: s, class, shape });
        }
        Ok(h)
    }

    /// Forma de los objetos nuevos de una clase: los campos declarados por
    /// las clases de la app. Los del framework se nombran con más holgura
    /// (ver `app_field_owner`) y se añaden al escribirlos.
    pub(crate) fn class_shape(&mut self, class: ClassName) -> &'static Shape {
        if let Some((g, s)) = self.class_shapes.get(&class.id()) {
            if *g == self.classes.generation { return s; }
        }
        let mut chain: Vec<Vec<FieldKey>> = Vec::new();
        let mut cur = Some(class.to_string());
        while let Some(c) = cur.filter(|c| chain.len() < 64 && !crate::is_framework_name(c)) {
            let Some(info) = self.classes.get(c.as_str()) else { break };
            let mut own = Vec::with_capacity(info.instance_fields.len());
            for f in &info.instance_fields {
                own.push((c.clone(), f.name.clone(), f.type_desc.clone()));
                if matches!(f.type_desc.as_str(), "J" | "D") { own.push((c.clone(), format!("{}#hi", f.name), f.type_desc.clone())); }
            }
            chain.push(own);
            cur = info.superclass.clone();
        }
        let shape = Shape::of_fields(chain.into_iter().rev().flatten());
        self.class_shapes.insert(class.id(), (self.classes.generation, shape));
        shape
    }

    /// Llamada desde bytecode: la resuelve la primera vez y la recuerda.
    #[inline]
    pub(crate) fn invoke_site(&mut self, code: &Code, index: u32, args: &[u32], pc: usize, op: u8) -> Result<Outcome, VmError> {
        self.fresh_caches();
        let class = if matches!(op, 0x6e | 0x72 | 0x74 | 0x78) {
            match args.first().and_then(|h| self.object(*h)) {
                Some(Object { kind: ObjectKind::RustProxy { .. }, .. }) => return self.invoke(code, index, args, pc, op),
                Some(o) => o.class.id(),
                None => 0,
            }
        } else {
            1 // sin receptor: no coincide con ningún puntero
        };
        let s = site(code.dex_id, index);
        if let Some(c) = &self.fast.calls[bucket(s, class)] {
            if c.site == s && c.class == class {
                let target = c.target.clone();
                return self.call_target(&target, args, pc);
            }
        }
        self.invoke(code, index, args, pc, op)
    }

    fn call_target(&mut self, t: &Target, args: &[u32], pc: usize) -> Result<Outcome, VmError> {
        if let Some(code) = &t.code {
            if !self.fast.slow_calls && hang::SAMPLE_LEFT.load(Ordering::Relaxed) == 0 && !hang::aborting() {
                self.pending_trace = None;
                return self.run_code(code, args, crate::step_limit(), Some(t.name));
            }
            self.pending_trace = Some(crate::TraceFrame { method: t.name, pc: 0 });
        }
        self.exec_method(&t.declaring, &t.method, &t.sig, args, pc)
    }

    /// Recuerda (y ejecuta) una llamada que `invoke` acaba de resolver.
    pub(crate) fn call_resolved(&mut self, code: &Code, index: u32, args: &[u32], pc: usize, op: u8, declaring: String, method: MethodInfo, sig: String) -> Result<Outcome, VmError> {
        let receiver = matches!(op, 0x6e | 0x72 | 0x74 | 0x78);
        let class = if !receiver { 1 } else { args.first().and_then(|h| self.object(*h)).map_or(0, |o| o.class.id()) };
        let mref = &code.dex.methods[index as usize];
        let body = match &method.kind {
            MethodKind::Code { code, dex } => Some(self.predecoded(code.clone(), *dex)),
            _ => None,
        };
        let name = MethodName::new(&declaring, &mref.name, &sig);
        let target = Arc::new(Target { declaring: ClassName::new(&declaring), method, sig, name, code: body });
        // Una estática exige su clase inicializada cada vez que se llama.
        if !matches!(op, 0x71 | 0x77) || self.initialized.contains(&mref.class_type) {
            self.fresh_caches();
            let s = site(code.dex_id, index);
            self.fast.calls[bucket(s, class)] = Some(Call { site: s, class, target: target.clone() });
        }
        self.call_target(&target, args, pc)
    }

    /// Código listo para ejecutar de un método. La caché retiene el
    /// `CodeItem`, así que su dirección lo identifica.
    pub(crate) fn predecoded(&mut self, item: Arc<CodeItem>, dex_id: usize) -> Arc<Code> {
        if let Some(c) = self.decoded_code.get(&(Arc::as_ptr(&item) as usize)) { return c.clone(); }
        let dex = self.dexes.get(dex_id).cloned().unwrap_or_else(|| self.dex.clone());
        let key = Arc::as_ptr(&item) as usize;
        let code = Arc::new(Code::new(item, dex, dex_id));
        self.decoded_code.insert(key, code.clone());
        code
    }

    pub(crate) fn proto_signature(code: &Code, index: u32) -> Result<String, VmError> {
        let what = |what, index| asteroid_dex::DexError::IndexOutOfBounds { what, index };
        let m = code.dex.methods.get(index as usize).ok_or(what("method", index))?;
        let p = code.dex.protos.get(m.proto_index).ok_or(what("proto", m.proto_index as u32))?;
        Ok(signature(&p.parameters, &p.return_type))
    }
}
