use asteroid_dex::opcode::{decode, disassemble, format_of, mnemonic, DecodeError, DisasmEntry, Format};

#[test]
fn decodes_basic_formats() {
    // nop (10x)
    let d = decode(&[0x0000]).unwrap();
    assert_eq!(d.mnemonic(), "nop");
    assert_eq!(d.format, Format::Fmt10x);
    assert_eq!(d.width(), 1);

    // return-void (10x)
    let d = decode(&[0x000e]).unwrap();
    assert_eq!(d.mnemonic(), "return-void");

    // move v1, v2 (12x): op | A<<8 | B<<12
    let d = decode(&[0x2101]).unwrap();
    assert_eq!(d.mnemonic(), "move");
    assert_eq!((d.v_a, d.v_b), (1, 2));

    // const/4 v0, #-1 (11n): B sign-extended from 4 bits
    let d = decode(&[0xf012]).unwrap();
    assert_eq!(d.mnemonic(), "const/4");
    assert_eq!(d.v_a, 0);
    assert_eq!(d.v_b_signed(), -1);

    // const-string v1, @0x1234 (21c)
    let d = decode(&[0x011a, 0x1234]).unwrap();
    assert_eq!(d.mnemonic(), "const-string");
    assert_eq!(d.v_a, 1);
    assert_eq!(d.v_b, 0x1234);
    assert_eq!(d.width(), 2);

    // goto/16 -2 (20t)
    let d = decode(&[0x0029, 0xfffe]).unwrap();
    assert_eq!(d.mnemonic(), "goto/16");
    assert_eq!(d.v_a as i32, -2);

    // if-eqz v3, -2 (21t)
    let d = decode(&[0x0338, 0xfffe]).unwrap();
    assert_eq!(d.mnemonic(), "if-eqz");
    assert_eq!(d.v_a, 3);
    assert_eq!(d.v_b_signed(), -2);
}

#[test]
fn decodes_invoke_formats() {
    // invoke-static {v0, v1, v2}, method@0x1234 (35c, count in B; reg nibbles LSB-first)
    let d = decode(&[0x3071, 0x1234, 0x0210]).unwrap();
    assert_eq!(d.mnemonic(), "invoke-static");
    assert_eq!(d.v_a, 3);
    assert_eq!(d.v_b, 0x1234);
    assert_eq!(d.arg, [0, 1, 2, 0, 0]);
    assert_eq!(d.width(), 3);

    // invoke-static/range {v5 .. v6}, method@9 (3rc)
    let d = decode(&[0x0277, 0x0009, 0x0005]).unwrap();
    assert_eq!(d.mnemonic(), "invoke-static/range");
    assert_eq!(d.v_a, 2);
    assert_eq!(d.v_b, 9);
    assert_eq!(d.v_c, 5);
}

#[test]
fn decodes_wide_constant() {
    // const-wide v1, #0x0123456789abcdef (51l)
    let d = decode(&[0x0118, 0xcdef, 0x89ab, 0x4567, 0x0123]).unwrap();
    assert_eq!(d.mnemonic(), "const-wide");
    assert_eq!(d.v_a, 1);
    assert_eq!(d.v_b_wide, 0x0123_4567_89ab_cdef);
    assert_eq!(d.width(), 5);
}

#[test]
fn rejects_unknown_and_truncated() {
    assert_eq!(decode(&[0x003e]), Err(DecodeError::UnknownOpcode(0x3e)));
    assert_eq!(
        decode(&[0x011a]),
        Err(DecodeError::Truncated { width: 2, available: 1 })
    );
    assert_eq!(format_of(0x3e), None);
    assert_eq!(mnemonic(0x6e), "invoke-virtual");
    assert_eq!(mnemonic(0x00), "nop");
}

#[test]
fn disassembles_linearly_skipping_switch_payload() {
    // 0: packed-switch v0, +4   (31t, 3 units)
    // 3: nop                    (padding to payload)
    // 4: packed-switch payload: sig, size=2, targets +6, +8 (ident+size+2*2 = 6 units)
    // 10: return-void
    let insns: Vec<u16> = vec![
        0x002b, 0x0004, 0x0000, //
        0x0000, //
        0x0100, 0x0002, 0x0006, 0x0000, 0x0008, 0x0000, //
        0x000e,
    ];
    let entries = disassemble(&insns).unwrap();
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[0].offset(), 0);
    match &entries[0] {
        DisasmEntry::Instruction { decoded, .. } => assert_eq!(decoded.mnemonic(), "packed-switch"),
        other => panic!("expected instruction, got {other:?}"),
    }
    assert_eq!(entries[1].offset(), 3);
    assert_eq!(entries[2], DisasmEntry::PackedSwitch { offset: 4, size: 2 });
    assert_eq!(entries[3].offset(), 10);
    match &entries[3] {
        DisasmEntry::Instruction { decoded, .. } => assert_eq!(decoded.mnemonic(), "return-void"),
        other => panic!("expected instruction, got {other:?}"),
    }
}
