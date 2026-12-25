use asteroid_dex::{CodeItem, DexFile};
use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> (DexFile, Vm) {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = DexFile::parse(&data).expect("parse classes.dex (handlers included)");
    let vm = Vm::new(dex.clone());
    (dex, vm)
}

fn code(registers: u16, ins: u16, insns: Vec<u16>) -> CodeItem {
    CodeItem {
        registers_size: registers,
        ins_size: ins,
        outs_size: 0,
        tries_size: 0,
        debug_info_off: 0,
        insns,
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: Vec::new(),
        debug_file: None,
    }
}

fn signature_of(dex: &DexFile, proto_index: usize) -> String {
    let p = &dex.protos[proto_index];
    format!("({}){}", p.parameters.join(""), p.return_type)
}

fn method_idx(dex: &DexFile, class: &str, name: &str, sig: &str) -> u16 {
    dex.methods
        .iter()
        .position(|m| {
            m.class_type == class && m.name == name && signature_of(dex, m.proto_index) == sig
        })
        .unwrap_or_else(|| panic!("no ref {class}->{name}{sig} in classes.dex")) as u16
}

fn type_idx(dex: &DexFile, desc: &str) -> u16 {
    dex.types
        .iter()
        .position(|t| t == desc)
        .unwrap_or_else(|| panic!("no type {desc}")) as u16
}

/// Encode an invoke-* (35c): count in bits 12-15, 5th arg reg in bits 8-11.
fn invoke35(opcode: u16, method: u16, regs: &[u16]) -> Vec<u16> {
    let count = regs.len() as u16;
    assert!(count <= 5);
    let mut unit0 = opcode | (count << 12);
    if count == 5 {
        unit0 |= regs[4] << 8;
    }
    let mut list = 0u16;
    for (i, r) in regs.iter().take(4).enumerate() {
        list |= r << (4 * i);
    }
    vec![unit0, method, list]
}

fn const_string(dest: u16, idx: u16) -> Vec<u16> {
    vec![0x001a | (dest << 8), idx]
}

fn const4(dest: u16, lit: u16) -> u16 {
    0x0012 | (dest << 8) | ((lit & 0xf) << 12)
}

/// regs=4, ins=2 -> incoming [arg, recv] in v2, v3; call op(arg) on recv.
fn call1(vm: &mut Vm, c: &CodeItem, recv: u32, arg: u32) -> Outcome {
    vm.execute_code(c, &[arg, recv]).unwrap()
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_length_and_char_at() {
    let (dex, mut vm) = load();
    let s = vm.alloc_string("hola");

    let len_idx = method_idx(&dex, "Ljava/lang/String;", "length", "()I");
    // regs=3, ins=1 -> receiver in v2
    let mut insns = invoke35(0x6e, len_idx, &[2]);
    insns.push(0x000a); // move-result v0
    insns.push(0x000f); // return v0
    let c = code(3, 1, insns);
    assert_eq!(vm.execute_code(&c, &[s]).unwrap(), Outcome::ReturnInt(4));

    let char_idx = method_idx(&dex, "Ljava/lang/String;", "charAt", "(I)C");
    let mut insns = vec![const4(1, 1)]; // v1 = 1
    insns.extend(invoke35(0x6e, char_idx, &[2, 1]));
    insns.push(0x000a);
    insns.push(0x000f);
    let c = code(3, 1, insns);
    assert_eq!(
        vm.execute_code(&c, &[s]).unwrap(),
        Outcome::ReturnInt('o' as i32)
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_equals_indexof_tostring() {
    let (dex, mut vm) = load();
    let s = vm.alloc_string("hola mundo");

    // equals(arg) with arg passed as incoming v2, receiver v3
    let eq_idx = method_idx(
        &dex,
        "Ljava/lang/String;",
        "equals",
        "(Ljava/lang/Object;)Z",
    );
    let mut insns = invoke35(0x6e, eq_idx, &[3, 2]);
    insns.push(0x000a);
    insns.push(0x000f);
    let c = code(4, 2, insns);
    let same = vm.alloc_string("hola mundo");
    let diff = vm.alloc_string("adios");
    assert_eq!(call1(&mut vm, &c, s, same), Outcome::ReturnInt(1));
    assert_eq!(call1(&mut vm, &c, s, diff), Outcome::ReturnInt(0));

    // indexOf("mundo") -> 5
    let idx_idx = method_idx(
        &dex,
        "Ljava/lang/String;",
        "indexOf",
        "(Ljava/lang/String;)I",
    );
    let mut insns = invoke35(0x6e, idx_idx, &[3, 2]);
    insns.push(0x000a);
    insns.push(0x000f);
    let c = code(4, 2, insns);
    let needle = vm.alloc_string("mundo");
    assert_eq!(call1(&mut vm, &c, s, needle), Outcome::ReturnInt(5));

    // String.toString() returns the receiver itself
    let ts_idx = method_idx(
        &dex,
        "Ljava/lang/String;",
        "toString",
        "()Ljava/lang/String;",
    );
    let mut insns = invoke35(0x6e, ts_idx, &[2]);
    insns.push(0x000c); // move-result-object v0
    insns.push(0x0011); // return-object v0
    let c = code(3, 1, insns);
    match vm.execute_code(&c, &[s]).unwrap() {
        Outcome::ReturnObject(h) => {
            assert_eq!(h, s);
            assert_eq!(vm.string_value(h), Some("hola mundo"));
        }
        other => panic!("expected object, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_substring() {
    let (dex, mut vm) = load();
    let s = vm.alloc_string("hola");
    let sub_idx = method_idx(
        &dex,
        "Ljava/lang/String;",
        "substring",
        "(II)Ljava/lang/String;",
    );
    // regs=3, ins=1 -> receiver v2; v0=1, v1=3, substring(1,3) -> "ol"
    let mut insns = vec![const4(0, 1), const4(1, 3)];
    insns.extend(invoke35(0x6e, sub_idx, &[2, 0, 1]));
    insns.push(0x000c);
    insns.push(0x0011);
    let c = code(3, 1, insns);
    match vm.execute_code(&c, &[s]).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("ol")),
        other => panic!("expected object, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_builder_via_bytecode() {
    let (dex, mut vm) = load();
    // Take two real string literals from this dex (deterministic first hits).
    let (i1, s1) = dex
        .strings
        .iter()
        .enumerate()
        .find(|(_, s)| s.len() == 2 && s.chars().all(|c| c.is_ascii_alphabetic()))
        .unwrap();
    let (i2, s2) = dex
        .strings
        .iter()
        .enumerate()
        .find(|(_, s)| s.len() == 3 && s.chars().all(|c| c.is_ascii_alphabetic()))
        .unwrap();
    let expected = format!("{s1}{s2}7");

    let sb_type = type_idx(&dex, "Ljava/lang/StringBuilder;");
    let init_idx = method_idx(&dex, "Ljava/lang/StringBuilder;", "<init>", "()V");
    let append_idx = method_idx(
        &dex,
        "Ljava/lang/StringBuilder;",
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
    );
    let append_int_idx = method_idx(
        &dex,
        "Ljava/lang/StringBuilder;",
        "append",
        "(I)Ljava/lang/StringBuilder;",
    );
    let tostring_idx = method_idx(
        &dex,
        "Ljava/lang/StringBuilder;",
        "toString",
        "()Ljava/lang/String;",
    );

    let mut insns = vec![0x0022, sb_type]; // new-instance v0, @SB
    insns.extend(invoke35(0x70, init_idx, &[0])); // invoke-direct <init>
    insns.extend(const_string(1, i1 as u16));
    insns.extend(invoke35(0x6e, append_idx, &[0, 1]));
    insns.push(0x000c); // move-result-object v0 (this)
    insns.extend(const_string(1, i2 as u16));
    insns.extend(invoke35(0x6e, append_idx, &[0, 1]));
    insns.push(0x000c);
    insns.push(const4(1, 7)); // append(7)
    insns.extend(invoke35(0x6e, append_int_idx, &[0, 1]));
    insns.push(0x000c);
    insns.extend(invoke35(0x6e, tostring_idx, &[0]));
    insns.push(0x000c);
    insns.push(0x0011); // return-object v0
    let c = code(2, 0, insns);
    match vm.execute_code(&c, &[]).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some(expected.as_str())),
        other => panic!("expected object, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn invoke_interface_dispatches_to_receiver_class() {
    let (dex, mut vm) = load();
    // mref class is OutputStream (no methods registered there); the write
    // implementation lives on the receiver's class ByteArrayOutputStream.
    let write_idx = method_idx(&dex, "Ljava/io/OutputStream;", "write", "([BII)V");
    let tostring_idx = method_idx(
        &dex,
        "Ljava/io/ByteArrayOutputStream;",
        "toString",
        "()Ljava/lang/String;",
    );

    let baos = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    let buf = vm.alloc_array("[B", 1).unwrap();
    vm.array_set_at(buf, 0, b'x' as u64).unwrap();

    // regs=5, ins=2 -> incoming [buf, baos] land in v3, v4
    let mut insns = vec![const4(0, 0), const4(1, 1)];
    insns.extend(invoke35(0x72, write_idx, &[4, 3, 0, 1])); // invoke-interface
    insns.extend(invoke35(0x6e, tostring_idx, &[4])); // invoke-virtual toString
    insns.push(0x000c); // move-result-object v0
    insns.push(0x0011); // return-object v0
    let c = code(5, 2, insns);
    match vm.execute_code(&c, &[buf, baos]).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("x")),
        other => panic!("expected object, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_is_empty_contains_content_equals_compare_to_ignore_case() {
    let (_dex, mut vm) = load();
    let s = vm.alloc_string("Hello World");
    let empty = vm.alloc_string("");
    let other = vm.alloc_string("hello world");
    let needle = vm.alloc_string("World");
    let missing = vm.alloc_string("zzz");

    // isEmpty
    assert_eq!(
        vm.call_instance(s, "isEmpty", "()Z", &[s]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(empty, "isEmpty", "()Z", &[empty]).unwrap(),
        Outcome::ReturnInt(1)
    );

    // contains(CharSequence)
    assert_eq!(
        vm.call_instance(s, "contains", "(Ljava/lang/CharSequence;)Z", &[s, needle])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(s, "contains", "(Ljava/lang/CharSequence;)Z", &[s, missing])
            .unwrap(),
        Outcome::ReturnInt(0)
    );

    // contentEquals(CharSequence) - case-sensitive
    let same = vm.alloc_string("Hello World");
    assert_eq!(
        vm.call_instance(
            s,
            "contentEquals",
            "(Ljava/lang/CharSequence;)Z",
            &[s, same]
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(
            s,
            "contentEquals",
            "(Ljava/lang/CharSequence;)Z",
            &[s, other]
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );

    // compareToIgnoreCase
    assert_eq!(
        vm.call_instance(
            s,
            "compareToIgnoreCase",
            "(Ljava/lang/String;)I",
            &[s, other]
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    let b = vm.alloc_string("AAA");
    let z = vm.alloc_string("zzz");
    assert!(
        matches!(vm.call_instance(s, "compareToIgnoreCase", "(Ljava/lang/String;)I", &[s, b]).unwrap(), Outcome::ReturnInt(v) if v > 0)
    );
    assert!(
        matches!(vm.call_instance(s, "compareToIgnoreCase", "(Ljava/lang/String;)I", &[s, z]).unwrap(), Outcome::ReturnInt(v) if v < 0)
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_copy_value_of() {
    let (_dex, mut vm) = load();
    let arr = vm.alloc_array("[C", 5).unwrap();
    for (i, ch) in ['h', 'e', 'l', 'l', 'o'].iter().enumerate() {
        vm.array_set_at(arr, i, *ch as u32 as u64).unwrap();
    }
    match vm
        .call_static_sig(
            "Ljava/lang/String;",
            "copyValueOf",
            "([C)Ljava/lang/String;",
            &[arr],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("hello")),
        other => panic!("{other:?}"),
    }
    match vm
        .call_static_sig(
            "Ljava/lang/String;",
            "copyValueOf",
            "([CII)Ljava/lang/String;",
            &[arr, 1, 3],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("ell")),
        other => panic!("{other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_replace_char_and_charsequence() {
    let (_dex, mut vm) = load();
    let s = vm.alloc_string("banana");
    // replace(char, char)
    match vm
        .call_instance(
            s,
            "replace",
            "(CC)Ljava/lang/String;",
            &[s, 'a' as u32, 'o' as u32],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("bonono")),
        other => panic!("{other:?}"),
    }
    // replace(CharSequence, CharSequence)
    let from = vm.alloc_string("an");
    let to = vm.alloc_string("X");
    match vm
        .call_instance(
            s,
            "replace",
            "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Ljava/lang/String;",
            &[s, from, to],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("bXXa")),
        other => panic!("{other:?}"),
    }
    // empty target replacement: Java inserts around every char and at ends
    let ab = vm.alloc_string("ab");
    let empty = vm.alloc_string("");
    let dash = vm.alloc_string("-");
    match vm
        .call_instance(
            ab,
            "replace",
            "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Ljava/lang/String;",
            &[ab, empty, dash],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("-a-b-")),
        other => panic!("{other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_builder_append_boolean() {
    let (_dex, mut vm) = load();
    let sb = vm.alloc_object("Ljava/lang/StringBuilder;").unwrap();
    vm.call_instance(sb, "<init>", "()V", &[sb]).unwrap();
    vm.call_instance(sb, "append", "(Z)Ljava/lang/StringBuilder;", &[sb, 1])
        .unwrap();
    let dash = vm.alloc_string("-");
    vm.call_instance(
        sb,
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        &[sb, dash],
    )
    .unwrap();
    vm.call_instance(sb, "append", "(Z)Ljava/lang/StringBuilder;", &[sb, 0])
        .unwrap();
    match vm
        .call_instance(sb, "toString", "()Ljava/lang/String;", &[sb])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("true-false")),
        other => panic!("{other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_builder_append_char_array() {
    let (_dex, mut vm) = load();
    let sb = vm.alloc_object("Ljava/lang/StringBuilder;").unwrap();
    vm.call_instance(sb, "<init>", "()V", &[sb]).unwrap();
    let arr = vm.alloc_array("[C", 5).unwrap();
    for (i, ch) in ['h', 'e', 'l', 'l', 'o'].iter().enumerate() {
        vm.array_set_at(arr, i, *ch as u32 as u64).unwrap();
    }
    vm.call_instance(sb, "append", "([C)Ljava/lang/StringBuilder;", &[sb, arr])
        .unwrap();
    let sp = vm.alloc_string(" ");
    vm.call_instance(
        sb,
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        &[sb, sp],
    )
    .unwrap();
    vm.call_instance(
        sb,
        "append",
        "([CII)Ljava/lang/StringBuilder;",
        &[sb, arr, 1, 3],
    )
    .unwrap();
    match vm
        .call_instance(sb, "toString", "()Ljava/lang/String;", &[sb])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("hello ell")),
        other => panic!("{other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_builder_append_char_sequence_range() {
    let (_dex, mut vm) = load();
    let sb = vm.alloc_object("Ljava/lang/StringBuilder;").unwrap();
    vm.call_instance(sb, "<init>", "()V", &[sb]).unwrap();
    let src = vm.alloc_string("HelloWorld");
    // append src[2..7] -> "lloWo"
    vm.call_instance(
        sb,
        "append",
        "(Ljava/lang/CharSequence;II)Ljava/lang/StringBuilder;",
        &[sb, src, 2, 7],
    )
    .unwrap();
    let dash = vm.alloc_string("-");
    vm.call_instance(
        sb,
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        &[sb, dash],
    )
    .unwrap();
    // append src[0..5] -> "Hello"
    vm.call_instance(
        sb,
        "append",
        "(Ljava/lang/CharSequence;II)Ljava/lang/StringBuilder;",
        &[sb, src, 0, 5],
    )
    .unwrap();
    match vm
        .call_instance(sb, "toString", "()Ljava/lang/String;", &[sb])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("lloWo-Hello")),
        other => panic!("{other:?}"),
    }
    // out-of-range end raises
    assert!(vm
        .call_instance(
            sb,
            "append",
            "(Ljava/lang/CharSequence;II)Ljava/lang/StringBuilder;",
            &[sb, src, 0, 999],
        )
        .is_err());
    // null source raises
    assert!(vm
        .call_instance(
            sb,
            "append",
            "(Ljava/lang/CharSequence;II)Ljava/lang/StringBuilder;",
            &[sb, 0, 0, 3],
        )
        .is_err());
}
