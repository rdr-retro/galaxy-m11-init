use asteroid_dex::{DexError, DexFile};

fn put_u32(buf: &mut [u8], off: usize, val: u32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

/// Build a minimal DEX v035 with three strings:
/// 0: "Ljava/lang/String;"  1: "a\0b" (modified UTF-8)  2: U+1F600 (CESU-8)
/// and one type_id pointing at string 0.
fn sample_dex() -> Vec<u8> {
    let mut buf = vec![0u8; 162];
    buf[0..8].copy_from_slice(b"dex\n035\0");
    put_u32(&mut buf, 32, 162); // file_size
    put_u32(&mut buf, 36, 112); // header_size
    put_u32(&mut buf, 40, 0x1234_5678); // endian_tag
    put_u32(&mut buf, 56, 3); // string_ids_size
    put_u32(&mut buf, 60, 112); // string_ids_off
    put_u32(&mut buf, 64, 1); // type_ids_size
    put_u32(&mut buf, 68, 124); // type_ids_off

    // string_ids: offsets into string_data
    put_u32(&mut buf, 112, 128);
    put_u32(&mut buf, 116, 148);
    put_u32(&mut buf, 120, 154);
    // type_ids[0] -> string 0
    put_u32(&mut buf, 124, 0);

    // string_data 0: uleb128(18) + bytes + NUL
    buf[128] = 18;
    buf[129..147].copy_from_slice(b"Ljava/lang/String;");
    // string_data 1: uleb128(3) + 'a', 0xC0 0x80, 'b' + NUL
    buf[148] = 3;
    buf[149] = b'a';
    buf[150] = 0xc0;
    buf[151] = 0x80;
    buf[152] = b'b';
    // string_data 2: uleb128(2) + CESU-8 for U+1F600 (D83D DE00) + NUL
    buf[154] = 2;
    buf[155..161].copy_from_slice(&[0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]);
    buf
}

#[test]
fn parses_header_strings_and_types() {
    let dex = DexFile::parse(&sample_dex()).expect("valid dex");
    assert_eq!(dex.header.string_ids_size, 3);
    assert_eq!(dex.header.type_ids_size, 1);
    assert_eq!(dex.strings, vec!["Ljava/lang/String;", "a\0b", "\u{1F600}"]);
    assert_eq!(dex.types, vec!["Ljava/lang/String;"]);
}

#[test]
fn rejects_bad_magic_and_short_files() {
    assert_eq!(DexFile::parse(&[]), Err(DexError::TooShort));
    let mut buf = sample_dex();
    buf[0] = b'X';
    assert_eq!(DexFile::parse(&buf), Err(DexError::BadMagic));
}

fn push_uleb(buf: &mut Vec<u8>, mut val: u32) {
    loop {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn push_u16(buf: &mut Vec<u8>, val: u16) {
    buf.extend_from_slice(&val.to_le_bytes());
}

fn push_u32(buf: &mut Vec<u8>, val: u32) {
    buf.extend_from_slice(&val.to_le_bytes());
}

/// DEX with 8 strings, 5 types, 1 proto `(I)V`, 1 field, 2 methods and
/// 1 class `LTest;` with a static field, a direct method with a code item
/// (3 insns + 1 try) and a virtual method without code.
fn sample_dex_full() -> Vec<u8> {
    let strings: Vec<&str> = vec![
        "Ljava/lang/String;", // 0
        "Ljava/lang/Object;", // 1
        "V",                  // 2
        "I",                  // 3
        "value",              // 4
        "getValue",           // 5
        "Test.java",          // 6
        "LTest;",             // 7
    ];
    let mut buf = vec![0u8; 112];
    buf[0..8].copy_from_slice(b"dex\n035\0");

    let string_ids_off = buf.len();
    buf.resize(buf.len() + strings.len() * 4, 0); // placeholder, patched below

    let type_ids_off = buf.len();
    for idx in [0u32, 1, 2, 3, 7] {
        push_u32(&mut buf, idx);
    }

    let proto_ids_off = buf.len();
    push_u32(&mut buf, 2); // shorty -> "V"
    push_u32(&mut buf, 2); // return type -> "V"
    push_u32(&mut buf, 0); // parametersOff, patched below

    let field_ids_off = buf.len();
    push_u16(&mut buf, 4); // class -> LTest;
    push_u16(&mut buf, 3); // type -> I
    push_u32(&mut buf, 4); // name -> "value"

    let method_ids_off = buf.len();
    push_u16(&mut buf, 4); // class LTest;
    push_u16(&mut buf, 0); // proto 0
    push_u32(&mut buf, 5); // name getValue
    push_u16(&mut buf, 0); // class Ljava/lang/String;
    push_u16(&mut buf, 0);
    push_u32(&mut buf, 5);

    let class_defs_off = buf.len();
    let class_def = [
        4u32, // class LTest;
        1,    // access public
        1,    // superclass Ljava/lang/Object;
        0,    // interfacesOff
        6,    // source Test.java
        0,    // annotationsOff
        0,    // classDataOff, patched below
        0,    // staticValuesOff
    ];
    for v in class_def {
        push_u32(&mut buf, v);
    }

    // parameters type_list: [I]
    let parameters_off = buf.len();
    push_u32(&mut buf, 1);
    push_u16(&mut buf, 3);
    push_u16(&mut buf, 0); // padding
    put_u32(&mut buf, proto_ids_off + 8, parameters_off as u32);

    // string_data items
    let mut string_offsets = Vec::new();
    for s in &strings {
        string_offsets.push(buf.len());
        push_uleb(&mut buf, s.len() as u32); // all ASCII: utf16 length == byte length
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
    }
    for (i, off) in string_offsets.iter().enumerate() {
        put_u32(&mut buf, string_ids_off + i * 4, *off as u32);
    }

    // code_item (4-aligned)
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
    let code_off = buf.len();
    push_u16(&mut buf, 2); // registersSize
    push_u16(&mut buf, 1); // insSize
    push_u16(&mut buf, 1); // outsSize
    push_u16(&mut buf, 1); // triesSize
    push_u32(&mut buf, 0); // debugInfoOff
    push_u32(&mut buf, 3); // insnsSize (odd -> padding u2 before tries)
    for insn in [0x000eu16, 0x1234, 0x0012] {
        push_u16(&mut buf, insn);
    }
    push_u16(&mut buf, 0); // padding
    push_u32(&mut buf, 0); // try startAddr
    push_u16(&mut buf, 1); // try insnCount
    push_u16(&mut buf, 1); // try handlerOff (=1: after the handlers-size uleb)
    // encoded catch handler list: size=1, sleb count=+1, type_idx=1, address=0
    push_uleb(&mut buf, 1);
    buf.push(0x01);
    push_uleb(&mut buf, 1);
    push_uleb(&mut buf, 0);

    // class_data_item
    let class_data_off = buf.len();
    put_u32(&mut buf, class_defs_off + 24, class_data_off as u32);
    push_uleb(&mut buf, 1); // static_fields_size
    push_uleb(&mut buf, 0); // instance_fields_size
    push_uleb(&mut buf, 1); // direct_methods_size
    push_uleb(&mut buf, 1); // virtual_methods_size
    push_uleb(&mut buf, 0); // static field diff -> field 0
    push_uleb(&mut buf, 9); // public|static
    push_uleb(&mut buf, 0); // direct method diff -> method 0
    push_uleb(&mut buf, 1); // public
    push_uleb(&mut buf, code_off as u32);
    push_uleb(&mut buf, 1); // virtual method diff -> method 1
    push_uleb(&mut buf, 1); // public
    push_uleb(&mut buf, 0); // no code

    // header
    let file_size = buf.len() as u32;
    put_u32(&mut buf, 32, file_size);
    put_u32(&mut buf, 36, 112);
    put_u32(&mut buf, 40, 0x1234_5678);
    put_u32(&mut buf, 56, strings.len() as u32);
    put_u32(&mut buf, 60, string_ids_off as u32);
    put_u32(&mut buf, 64, 5);
    put_u32(&mut buf, 68, type_ids_off as u32);
    put_u32(&mut buf, 72, 1);
    put_u32(&mut buf, 76, proto_ids_off as u32);
    put_u32(&mut buf, 80, 1);
    put_u32(&mut buf, 84, field_ids_off as u32);
    put_u32(&mut buf, 88, 2);
    put_u32(&mut buf, 92, method_ids_off as u32);
    put_u32(&mut buf, 96, 1);
    put_u32(&mut buf, 100, class_defs_off as u32);
    buf
}

#[test]
fn parses_protos_fields_methods_classes_and_code() {
    let dex = DexFile::parse(&sample_dex_full()).expect("valid dex");

    assert_eq!(dex.protos.len(), 1);
    assert_eq!(dex.protos[0].shorty, "V");
    assert_eq!(dex.protos[0].return_type, "V");
    assert_eq!(dex.protos[0].parameters, vec!["I"]);

    assert_eq!(dex.fields[0].class_type, "LTest;");
    assert_eq!(dex.fields[0].field_type, "I");
    assert_eq!(dex.fields[0].name, "value");

    assert_eq!(dex.methods[0].class_type, "LTest;");
    assert_eq!(dex.methods[0].name, "getValue");
    assert_eq!(dex.methods[0].proto_index, 0);
    assert_eq!(dex.methods[1].class_type, "Ljava/lang/String;");

    assert_eq!(dex.classes.len(), 1);
    let class = &dex.classes[0];
    assert_eq!(class.class_descriptor, "LTest;");
    assert_eq!(class.access_flags, 0x0001);
    assert_eq!(class.superclass.as_deref(), Some("Ljava/lang/Object;"));
    assert_eq!(class.source_file.as_deref(), Some("Test.java"));
    assert!(class.interfaces.is_empty());

    let data = class.class_data.as_ref().expect("class data");
    assert_eq!(data.static_fields.len(), 1);
    assert_eq!(data.static_fields[0].field_index, 0);
    assert_eq!(data.static_fields[0].access_flags, 0x0009);
    assert!(data.instance_fields.is_empty());

    assert_eq!(data.direct_methods.len(), 1);
    assert_eq!(data.direct_methods[0].method_index, 0);
    let code = data.direct_methods[0].code.as_ref().expect("code item");
    assert_eq!(code.registers_size, 2);
    assert_eq!(code.ins_size, 1);
    assert_eq!(code.insns, vec![0x000e, 0x1234, 0x0012]);
    assert_eq!(code.tries.len(), 1);
    assert_eq!(code.tries[0].start_addr, 0);
    assert_eq!(code.tries[0].insn_count, 1);
    assert_eq!(code.handlers.len(), 1);
    assert_eq!(code.handlers[0].offset, 1);
    assert_eq!(code.handlers[0].entries.len(), 1);
    assert_eq!(code.handlers[0].entries[0].type_idx, 1);
    assert_eq!(code.handlers[0].entries[0].address, 0);
    assert_eq!(code.handlers[0].catch_all, None);

    assert_eq!(data.virtual_methods.len(), 1);
    assert_eq!(data.virtual_methods[0].method_index, 1);
    assert!(data.virtual_methods[0].code.is_none());
}
