use asteroid_dex::opcode::{DisasmEntry, DecodedInstruction, Format};
use asteroid_dex::DexFile;
use std::process::exit;

fn resolve(dex: &DexFile, d: &DecodedInstruction) -> Option<String> {
    let idx = d.v_b as usize;
    match d.opcode {
        0x1a => dex.strings.get(idx).map(|s| format!("\"{s}\"")),
        0x1b => dex.strings.get(idx).map(|s| format!("\"{s}\" (jumbo)")),
        0x1c | 0x1f | 0x20 | 0x22 | 0x23 | 0x24 | 0x25 => dex.types.get(idx).cloned(),
        0x6e..=0x72 | 0x74..=0x78 => dex
            .methods
            .get(idx)
            .map(|m| format!("{}->{}", m.class_type, m.name)),
        0x52..=0x5f => dex
            .fields
            .get(d.v_c as usize)
            .map(|f| format!("{}->{}:{}", f.class_type, f.name, f.field_type)),
        0x60..=0x6d => dex
            .fields
            .get(d.v_b as usize)
            .map(|f| format!("{}->{}:{}", f.class_type, f.name, f.field_type)),
        _ => None,
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| {
        eprintln!("usage: dexdump <file.dex> [method-name-substring]");
        exit(2);
    });
    let filter = args.next();
    let data = std::fs::read(&path).unwrap_or_else(|e| {
        eprintln!("cannot read {path}: {e}");
        exit(1);
    });
    let dex = DexFile::parse(&data).unwrap_or_else(|e| {
        eprintln!("parse error: {e}");
        exit(1);
    });

    if let Some(filter) = &filter {
        for class in &dex.classes {
            let Some(cd) = &class.class_data else { continue };
            for m in cd.direct_methods.iter().chain(cd.virtual_methods.iter()) {
                let mref = &dex.methods[m.method_index];
                if !mref.name.contains(filter.as_str()) {
                    continue;
                }
                let proto = &dex.protos[mref.proto_index];
                println!(
                    "{}{} flags=0x{:x} proto=({}){}",
                    mref.class_type,
                    mref.name,
                    m.access_flags,
                    proto.parameters.join(","),
                    proto.return_type
                );
                let Some(code) = &m.code else {
                    println!("  <no code>");
                    continue;
                };
                match code.disassemble() {
                    Ok(entries) => {
                        for e in &entries {
                            match e {
                                DisasmEntry::Instruction { offset, decoded } => {
                                    let extra = resolve(&dex, decoded)
                                        .map(|r| format!("  ; {r}"))
                                        .unwrap_or_default();
                                    let nargs = match decoded.format {
                                        Format::Fmt35c | Format::Fmt35ms | Format::Fmt3inline
                                        | Format::Fmt3rc | Format::Fmt3rms => {
                                            decoded.v_a.min(5) as usize
                                        }
                                        _ => 0,
                                    };
                                    println!(
                                        "  {offset:04x}: {:22} vA={} vB={} vC={} arg={:?}{}",
                                        decoded.mnemonic(),
                                        decoded.v_a,
                                        decoded.v_b,
                                        decoded.v_c,
                                        &decoded.arg[..nargs],
                                        extra
                                    );
                                }
                                other => println!("  {:04x}: <{}>", other.offset(), match other {
                                    DisasmEntry::PackedSwitch { size, .. } => format!("packed-switch-payload size={size}"),
                                    DisasmEntry::SparseSwitch { size, .. } => format!("sparse-switch-payload size={size}"),
                                    DisasmEntry::ArrayData { element_width, size, .. } => format!("array-data width={element_width} size={size}"),
                                    DisasmEntry::Instruction { .. } => unreachable!(),
                                }),
                            }
                        }
                    }
                    Err(e) => println!("  <disasm error: {e}>"),
                }
            }
        }
        return;
    }

    println!("{path}");
    println!(
        "strings={} types={} protos={} fields={} methods={} classes={}",
        dex.strings.len(),
        dex.types.len(),
        dex.protos.len(),
        dex.fields.len(),
        dex.methods.len(),
        dex.classes.len()
    );
    for (i, class) in dex.classes.iter().take(5).enumerate() {
        println!(
            "class[{i}] {} super={:?} source={:?}",
            class.class_descriptor, class.superclass, class.source_file
        );
        if let Some(cd) = &class.class_data {
            for m in cd.direct_methods.iter().chain(cd.virtual_methods.iter()).take(3) {
                let mref = &dex.methods[m.method_index];
                let code = match &m.code {
                    Some(c) => format!("code({} insns, {} regs)", c.insns.len(), c.registers_size),
                    None => "no code".to_string(),
                };
                println!("  method {} {} flags=0x{:x} {code}", mref.class_type, mref.name, m.access_flags);
            }
        }
    }
}
