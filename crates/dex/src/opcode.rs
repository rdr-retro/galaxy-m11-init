//! Dalvik opcode decoding, mirroring AOSP `dalvik/libdex/OpCode.h`,
//! `InstrUtils.h` (instruction formats) and `InstrUtils.c`
//! (`dexDecodeInstruction` / `dexCreateInstrFormatTable`), plus the
//! mnemonic table from `dalvik/dexdump/OpCodeNames.c`.

use crate::CodeItem;
use std::fmt;

pub const PACKED_SWITCH_SIGNATURE: u16 = 0x0100;
pub const SPARSE_SWITCH_SIGNATURE: u16 = 0x0200;
pub const ARRAY_DATA_SIGNATURE: u16 = 0x0300;

/// Instruction formats (`InstructionFormat` in InstrUtils.h).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Fmt10x,
    Fmt12x,
    Fmt11n,
    Fmt11x,
    Fmt10t,
    Fmt20bc,
    Fmt20t,
    Fmt22x,
    Fmt21t,
    Fmt21s,
    Fmt21h,
    Fmt21c,
    Fmt23x,
    Fmt22b,
    Fmt22t,
    Fmt22s,
    Fmt22c,
    Fmt22cs,
    Fmt32x,
    Fmt30t,
    Fmt31t,
    Fmt31i,
    Fmt31c,
    Fmt35c,
    Fmt35ms,
    Fmt35fs,
    Fmt3rc,
    Fmt3rms,
    Fmt3rfs,
    Fmt3inline,
    Fmt51l,
    Fmt45cc,
    Fmt4rcc,
}

impl Format {
    /// Instruction width in 16-bit code units.
    pub fn width(self) -> usize {
        use Format::*;
        match self {
            Fmt10x | Fmt12x | Fmt11n | Fmt11x | Fmt10t => 1,
            Fmt20bc | Fmt20t | Fmt22x | Fmt21t | Fmt21s | Fmt21h | Fmt21c | Fmt23x | Fmt22b
            | Fmt22t | Fmt22s | Fmt22c | Fmt22cs => 2,
            Fmt32x | Fmt30t | Fmt31t | Fmt31i | Fmt31c | Fmt35c | Fmt35ms | Fmt35fs | Fmt3rc
            | Fmt3rms | Fmt3rfs | Fmt3inline => 3,
            Fmt51l => 5,
            Fmt45cc | Fmt4rcc => 4,
        }
    }
}

/// Format of an opcode, following `dexCreateInstrFormatTable` in
/// `InstrUtils.c`. `None` for the `OP_UNUSED_*` slots.
pub fn format_of(opcode: u8) -> Option<Format> {
    use Format::*;
    Some(match opcode {
        0x28 => Fmt10t, // goto
        0x00 | 0x0e => Fmt10x, // nop, return-void
        0x12 => Fmt11n,        // const/4
        0x15 | 0x19 => Fmt21h, // const/high16, const-wide/high16
        0x0a..=0x0d | 0x0f..=0x11 | 0x1d | 0x1e | 0x27 => Fmt11x,
        0x01 | 0x04 | 0x07 | 0x21 | 0x7b..=0x8f | 0xb0..=0xcf => Fmt12x,
        0x29 => Fmt20t, // goto/16
        0x2a => Fmt30t, // goto/32
        0x1a | 0x1c | 0x1f | 0x22 | 0x60..=0x6d | 0xfe | 0xff => Fmt21c,
        0x13 | 0x16 => Fmt21s,
        0x38..=0x3d => Fmt21t,
        0x26 | 0x2b | 0x2c => Fmt31t,
        0xd8..=0xe2 => Fmt22b,
        0x20 | 0x23 | 0x52..=0x5f => Fmt22c,
        0xd0..=0xd7 => Fmt22s,
        0x32..=0x37 => Fmt22t,
        0x02 | 0x05 | 0x08 => Fmt22x,
        0x2d..=0x31 | 0x44..=0x51 | 0x90..=0xaf => Fmt23x,
        0x14 | 0x17 => Fmt31i,
        0x1b => Fmt31c,
        0x03 | 0x06 | 0x09 => Fmt32x,
        0x24 | 0x6e..=0x72 | 0xf0 | 0xfc => Fmt35c,
        0x25 | 0x74..=0x78 | 0xfd => Fmt3rc,
        0xfa => Fmt45cc, // invoke-polymorphic
        0xfb => Fmt4rcc, // invoke-polymorphic/range
        0x18 => Fmt51l,
        // Optimizer-only opcodes.
        0xed => Fmt20bc,
        0xf2..=0xf7 => Fmt22cs,
        0xf8 => Fmt35ms,
        0xf9 => Fmt3rms,
        0xee => Fmt3inline,
        _ => return None,
    })
}

/// Mnemonic for opcode 0..=255 (`gOpNames` in dexdump/OpCodeNames.c).
pub fn mnemonic(opcode: u8) -> &'static str {
    NAMES[opcode as usize]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    Truncated { width: usize, available: usize },
    UnknownOpcode(u8),
    InvalidArgCount { opcode: u8, count: u32 },
    PseudoInstruction(u16),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Truncated { width, available } => {
                write!(f, "instruction needs {width} code units, only {available} available")
            }
            DecodeError::UnknownOpcode(op) => write!(f, "unknown opcode 0x{op:02x}"),
            DecodeError::InvalidArgCount { opcode, count } => {
                write!(f, "invalid argument count {count} for opcode 0x{opcode:02x}")
            }
            DecodeError::PseudoInstruction(sig) => {
                write!(f, "pseudo-instruction payload 0x{sig:04x}, not an opcode")
            }
        }
    }
}
impl std::error::Error for DecodeError {}

/// Mirror of `DecodedInstruction` in InstrUtils.h. Signed operand fields are
/// stored sign-extended in the `u32` slots, as in the C struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedInstruction {
    pub v_a: u32,
    pub v_b: u32,
    pub v_b_wide: u64,
    pub v_c: u32,
    pub arg: [u32; 5],
    pub opcode: u8,
    pub format: Format,
}

impl DecodedInstruction {
    pub fn mnemonic(&self) -> &'static str {
        mnemonic(self.opcode)
    }
    pub fn width(&self) -> usize {
        self.format.width()
    }
    /// Sign-extended view of `v_b` (branch targets, literals).
    pub fn v_b_signed(&self) -> i32 {
        self.v_b as i32
    }
}

fn inst_a(inst: u16) -> u32 {
    ((inst >> 8) & 0x0f) as u32
}
fn inst_b(inst: u16) -> u32 {
    (inst >> 12) as u32
}
fn inst_aa(inst: u16) -> u32 {
    (inst >> 8) as u32
}

/// Decode one instruction at the start of `insns` (code units), exactly like
/// `dexDecodeInstruction` in InstrUtils.c.
pub fn decode(insns: &[u16]) -> Result<DecodedInstruction, DecodeError> {
    let &inst = insns.first().ok_or(DecodeError::Truncated { width: 1, available: 0 })?;
    if matches!(inst, PACKED_SWITCH_SIGNATURE | SPARSE_SWITCH_SIGNATURE | ARRAY_DATA_SIGNATURE) {
        return Err(DecodeError::PseudoInstruction(inst));
    }
    let opcode = (inst & 0xff) as u8;
    let format = format_of(opcode).ok_or(DecodeError::UnknownOpcode(opcode))?;
    let width = format.width();
    if insns.len() < width {
        return Err(DecodeError::Truncated { width, available: insns.len() });
    }
    let fetch = |i: usize| insns[i] as u32;
    let mut dec = DecodedInstruction {
        v_a: 0,
        v_b: 0,
        v_b_wide: 0,
        v_c: 0,
        arg: [0; 5],
        opcode,
        format,
    };
    use Format::*;
    match format {
        Fmt10x | Fmt11x => dec.v_a = inst_aa(inst),
        Fmt12x => {
            dec.v_a = inst_a(inst);
            dec.v_b = inst_b(inst);
        }
        Fmt11n => {
            dec.v_a = inst_a(inst);
            dec.v_b = ((inst_b(inst) << 28) as i32 >> 28) as u32;
        }
        Fmt10t => dec.v_a = (inst_aa(inst) as u8 as i8) as i32 as u32,
        Fmt20t => dec.v_a = (fetch(1) as u16 as i16) as i32 as u32,
        Fmt20bc | Fmt21c | Fmt22x => {
            dec.v_a = inst_aa(inst);
            dec.v_b = fetch(1);
        }
        Fmt21s | Fmt21t => {
            dec.v_a = inst_aa(inst);
            dec.v_b = (fetch(1) as u16 as i16) as i32 as u32;
        }
        Fmt21h => {
            dec.v_a = inst_aa(inst);
            dec.v_b = fetch(1);
        }
        Fmt23x => {
            dec.v_a = inst_aa(inst);
            dec.v_b = fetch(1) & 0xff;
            dec.v_c = fetch(1) >> 8;
        }
        Fmt22b => {
            dec.v_a = inst_aa(inst);
            dec.v_b = fetch(1) & 0xff;
            dec.v_c = (((fetch(1) >> 8) as u8 as i8) as i32) as u32;
        }
        Fmt22s | Fmt22t => {
            dec.v_a = inst_a(inst);
            dec.v_b = inst_b(inst);
            dec.v_c = (fetch(1) as u16 as i16) as i32 as u32;
        }
        Fmt22c | Fmt22cs => {
            dec.v_a = inst_a(inst);
            dec.v_b = inst_b(inst);
            dec.v_c = fetch(1);
        }
        Fmt30t => dec.v_a = fetch(1) | (fetch(2) << 16),
        Fmt31t | Fmt31c | Fmt31i => {
            dec.v_a = inst_aa(inst);
            dec.v_b = fetch(1) | (fetch(2) << 16);
        }
        Fmt32x => {
            dec.v_a = fetch(1);
            dec.v_b = fetch(2);
        }
        Fmt35c | Fmt35ms => {
            dec.v_a = inst_b(inst);
            dec.v_b = fetch(1);
            let mut reg_list = fetch(2);
            if dec.v_a > 5 {
                return Err(DecodeError::InvalidArgCount { opcode, count: dec.v_a });
            }
            let mut count = dec.v_a as usize;
            if count == 5 {
                dec.arg[4] = inst_a(inst);
                count -= 1;
            }
            for arg in dec.arg.iter_mut().take(count) {
                *arg = reg_list & 0x0f;
                reg_list >>= 4;
            }
            if dec.v_a > 0 {
                dec.v_c = dec.arg[0];
            }
        }
        Fmt3inline => {
            dec.v_a = inst_b(inst);
            dec.v_b = fetch(1);
            let mut reg_list = fetch(2);
            if dec.v_a > 4 {
                return Err(DecodeError::InvalidArgCount { opcode, count: dec.v_a });
            }
            for arg in dec.arg.iter_mut().take(dec.v_a as usize) {
                *arg = reg_list & 0x0f;
                reg_list >>= 4;
            }
            if dec.v_a > 0 {
                dec.v_c = dec.arg[0];
            }
        }
        Fmt3rc | Fmt3rms => {
            dec.v_a = inst_aa(inst);
            dec.v_b = fetch(1);
            dec.v_c = fetch(2);
        }
        Fmt51l => {
            dec.v_a = inst_aa(inst);
            dec.v_b_wide = fetch(1) as u64
                | ((fetch(2) as u64) << 16)
                | ((fetch(3) as u64) << 32)
                | ((fetch(4) as u64) << 48);
        }
        Fmt45cc => {
            // invoke-polymorphic: como 35c + proto_idx en 4ª unidad (v_c=proto)
            dec.v_a = inst_b(inst); dec.v_b = fetch(1);
            let mut reg_list = fetch(2);
            if dec.v_a > 5 { return Err(DecodeError::InvalidArgCount { opcode, count: dec.v_a }); }
            let mut count = dec.v_a as usize;
            if count == 5 { dec.arg[4] = inst_a(inst); count -= 1; }
            for arg in dec.arg.iter_mut().take(count) { *arg = reg_list & 0x0f; reg_list >>= 4; }
            dec.v_c = fetch(3);
        }
        Fmt4rcc => { dec.v_a = inst_aa(inst); dec.v_b = fetch(1); dec.v_c = fetch(3); }
        Fmt35fs | Fmt3rfs => return Err(DecodeError::UnknownOpcode(opcode)),
    }
    Ok(dec)
}

/// One step of a linear disassembly: a real instruction or an inline
/// pseudo-instruction payload (switch tables / array data).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisasmEntry {
    Instruction { offset: usize, decoded: DecodedInstruction },
    PackedSwitch { offset: usize, size: u16 },
    SparseSwitch { offset: usize, size: u16 },
    ArrayData { offset: usize, element_width: u16, size: u32 },
}

impl DisasmEntry {
    pub fn offset(&self) -> usize {
        match self {
            DisasmEntry::Instruction { offset, .. }
            | DisasmEntry::PackedSwitch { offset, .. }
            | DisasmEntry::SparseSwitch { offset, .. }
            | DisasmEntry::ArrayData { offset, .. } => *offset,
        }
    }
    pub fn width(&self, insns: &[u16]) -> Result<usize, DecodeError> {
        Ok(match self {
            DisasmEntry::Instruction { decoded, .. } => decoded.width(),
            DisasmEntry::PackedSwitch { size, .. } => 2 + 2 * *size as usize,
            DisasmEntry::SparseSwitch { size, .. } => 2 + 4 * *size as usize,
            DisasmEntry::ArrayData { element_width, size, .. } => {
                let bytes = *size as usize * *element_width as usize;
                4 + bytes.div_ceil(2)
            }
        })
        .and_then(|w| {
            if insns.len() < w {
                Err(DecodeError::Truncated { width: w, available: insns.len() })
            } else {
                Ok(w)
            }
        })
    }
}

/// Linearly disassemble a whole code item, skipping pseudo-instruction
/// payloads by their computed widths (`dexGetInstrOrTableWidthAbs` logic).
pub fn disassemble(insns: &[u16]) -> Result<Vec<DisasmEntry>, DecodeError> {
    let mut out = Vec::new();
    let mut pc = 0usize;
    while pc < insns.len() {
        let (entry, width) = entry_at(insns, pc)?;
        out.push(entry);
        pc += width;
    }
    Ok(out)
}

/// The entry that starts at `pc`, with its width in code units.
pub fn entry_at(insns: &[u16], pc: usize) -> Result<(DisasmEntry, usize), DecodeError> {
    let first = *insns.get(pc).ok_or(DecodeError::Truncated { width: 1, available: 0 })?;
    let entry = match first {
        PACKED_SWITCH_SIGNATURE => {
            let size = *insns
                .get(pc + 1)
                .ok_or(DecodeError::Truncated { width: 2, available: insns.len() - pc })?;
            DisasmEntry::PackedSwitch { offset: pc, size }
        }
        SPARSE_SWITCH_SIGNATURE => {
            let size = *insns
                .get(pc + 1)
                .ok_or(DecodeError::Truncated { width: 2, available: insns.len() - pc })?;
            DisasmEntry::SparseSwitch { offset: pc, size }
        }
        ARRAY_DATA_SIGNATURE => {
            let element_width = *insns
                .get(pc + 1)
                .ok_or(DecodeError::Truncated { width: 4, available: insns.len() - pc })?;
            let lo = *insns
                .get(pc + 2)
                .ok_or(DecodeError::Truncated { width: 4, available: insns.len() - pc })?
                as u32;
            let hi = *insns
                .get(pc + 3)
                .ok_or(DecodeError::Truncated { width: 4, available: insns.len() - pc })?
                as u32;
            DisasmEntry::ArrayData { offset: pc, element_width, size: lo | (hi << 16) }
        }
        _ => DisasmEntry::Instruction { offset: pc, decoded: decode(&insns[pc..])? },
    };
    let width = entry.width(&insns[pc..])?;
    Ok((entry, width))
}

impl CodeItem {
    /// Linear disassembly of this code item's instruction stream.
    pub fn disassemble(&self) -> Result<Vec<DisasmEntry>, DecodeError> {
        disassemble(&self.insns)
    }
}

static NAMES: [&str; 256] = [
    "nop","move","move/from16","move/16","move-wide","move-wide/from16","move-wide/16","move-object",
    "move-object/from16","move-object/16","move-result","move-result-wide","move-result-object","move-exception","return-void","return",
    "return-wide","return-object","const/4","const/16","const","const/high16","const-wide/16","const-wide/32",
    "const-wide","const-wide/high16","const-string","const-string/jumbo","const-class","monitor-enter","monitor-exit","check-cast",
    "instance-of","array-length","new-instance","new-array","filled-new-array","filled-new-array/range","fill-array-data","throw",
    "goto","goto/16","goto/32","packed-switch","sparse-switch","cmpl-float","cmpg-float","cmpl-double",
    "cmpg-double","cmp-long","if-eq","if-ne","if-lt","if-ge","if-gt","if-le",
    "if-eqz","if-nez","if-ltz","if-gez","if-gtz","if-lez","UNUSED","UNUSED",
    "UNUSED","UNUSED","UNUSED","UNUSED","aget","aget-wide","aget-object","aget-boolean",
    "aget-byte","aget-char","aget-short","aput","aput-wide","aput-object","aput-boolean","aput-byte",
    "aput-char","aput-short","iget","iget-wide","iget-object","iget-boolean","iget-byte","iget-char",
    "iget-short","iput","iput-wide","iput-object","iput-boolean","iput-byte","iput-char","iput-short",
    "sget","sget-wide","sget-object","sget-boolean","sget-byte","sget-char","sget-short","sput",
    "sput-wide","sput-object","sput-boolean","sput-byte","sput-char","sput-short","invoke-virtual","invoke-super",
    "invoke-direct","invoke-static","invoke-interface","UNUSED","invoke-virtual/range","invoke-super/range","invoke-direct/range","invoke-static/range",
    "invoke-interface/range","UNUSED","UNUSED","neg-int","not-int","neg-long","not-long","neg-float",
    "neg-double","int-to-long","int-to-float","int-to-double","long-to-int","long-to-float","long-to-double","float-to-int",
    "float-to-long","float-to-double","double-to-int","double-to-long","double-to-float","int-to-byte","int-to-char","int-to-short",
    "add-int","sub-int","mul-int","div-int","rem-int","and-int","or-int","xor-int",
    "shl-int","shr-int","ushr-int","add-long","sub-long","mul-long","div-long","rem-long",
    "and-long","or-long","xor-long","shl-long","shr-long","ushr-long","add-float","sub-float",
    "mul-float","div-float","rem-float","add-double","sub-double","mul-double","div-double","rem-double",
    "add-int/2addr","sub-int/2addr","mul-int/2addr","div-int/2addr","rem-int/2addr","and-int/2addr","or-int/2addr","xor-int/2addr",
    "shl-int/2addr","shr-int/2addr","ushr-int/2addr","add-long/2addr","sub-long/2addr","mul-long/2addr","div-long/2addr","rem-long/2addr",
    "and-long/2addr","or-long/2addr","xor-long/2addr","shl-long/2addr","shr-long/2addr","ushr-long/2addr","add-float/2addr","sub-float/2addr",
    "mul-float/2addr","div-float/2addr","rem-float/2addr","add-double/2addr","sub-double/2addr","mul-double/2addr","div-double/2addr","rem-double/2addr",
    "add-int/lit16","rsub-int","mul-int/lit16","div-int/lit16","rem-int/lit16","and-int/lit16","or-int/lit16","xor-int/lit16",
    "add-int/lit8","rsub-int/lit8","mul-int/lit8","div-int/lit8","rem-int/lit8","and-int/lit8","or-int/lit8","xor-int/lit8",
    "shl-int/lit8","shr-int/lit8","ushr-int/lit8","UNUSED","UNUSED","UNUSED","UNUSED","UNUSED",
    "UNUSED","UNUSED","UNUSED","UNUSED","UNUSED","+execute-inline","UNUSED","+invoke-direct-empty",
    "UNUSED","+iget-quick","+iget-wide-quick","+iget-object-quick","+iput-quick","+iput-wide-quick","+iput-object-quick","+invoke-virtual-quick",
    "+invoke-virtual-quick/range","+invoke-super-quick","invoke-polymorphic","invoke-polymorphic/range","invoke-custom","invoke-custom/range","const-method-handle","const-method-type",
];
