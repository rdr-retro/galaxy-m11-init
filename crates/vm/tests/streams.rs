use asteroid_dex::{CatchEntry, CatchHandler, CodeItem, DexFile, TryItem};
use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> (DexFile, Vm) {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = DexFile::parse(&data).expect("parse classes.dex (handlers included)");
    let vm = Vm::new(dex.clone());
    (dex, vm)
}
fn tmp_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("asteroid_{}_{}", std::process::id(), name))
}
fn invoke35(opcode: u16, method: u16, regs: &[u16]) -> Vec<u16> {
    let count = regs.len() as u16;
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
fn type_idx(dex: &DexFile, desc: &str) -> u16 {
    dex.types
        .iter()
        .position(|t| t == desc)
        .unwrap_or_else(|| panic!("no type {desc}")) as u16
}
fn method_idx(dex: &DexFile, class: &str, name: &str, sig: &str) -> u16 {
    dex.methods
        .iter()
        .position(|m| {
            if m.class_type != class || m.name != name {
                return false;
            }
            let p = &dex.protos[m.proto_index];
            format!("({}){}", p.parameters.join(""), p.return_type) == sig
        })
        .unwrap_or_else(|| panic!("no ref {class}-_{name}{sig}")) as u16
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn file_output_then_input_roundtrip_on_host_filesystem() {
    let (_dex, mut vm) = load();
    let path = tmp_path("roundtrip.txt");
    let _ = std::fs::remove_file(&path);
    let path_h = vm.alloc_string(path.to_str().unwrap());

    let out = vm.alloc_object("Ljava/io/FileOutputStream;").unwrap();
    assert_eq!(
        vm.call_instance(out, "<init>", "(Ljava/lang/String;)V", &[out, path_h])
            .unwrap(),
        Outcome::ReturnVoid
    );
    let buf = vm.alloc_array("[B", 4).unwrap();
    for (i, b) in b"hola".iter().enumerate() {
        vm.array_set_at(buf, i, *b as u64).unwrap();
    }
    assert_eq!(
        vm.call_instance(out, "write", "([BII)V", &[out, buf, 0, 4])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(out, "write", "(I)V", &[out, b'!' as u32])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(out, "write", "([B)V", &[out, buf])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(out, "close", "()V", &[out]).unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"hola!hola");

    let inp = vm.alloc_object("Ljava/io/FileInputStream;").unwrap();
    assert_eq!(
        vm.call_instance(inp, "<init>", "(Ljava/lang/String;)V", &[inp, path_h])
            .unwrap(),
        Outcome::ReturnVoid
    );
    let readbuf = vm.alloc_array("[B", 512).unwrap();
    assert_eq!(
        vm.call_instance(inp, "read", "([B)I", &[inp, readbuf])
            .unwrap(),
        Outcome::ReturnInt(9)
    );
    let got: Vec<u8> = (0..9)
        .map(|i| vm.array_get_at(readbuf, i).unwrap() as u8)
        .collect();
    assert_eq!(got, b"hola!hola");
    assert_eq!(
        vm.call_instance(inp, "read", "([B)I", &[inp, readbuf])
            .unwrap(),
        Outcome::ReturnInt(-1)
    );
    let _ = std::fs::remove_file(&path);
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn missing_input_file_raises_catchable_file_not_found() {
    let (dex, mut vm) = load();
    let fis_type = type_idx(&dex, "Ljava/io/FileInputStream;");
    let init_idx = method_idx(
        &dex,
        "Ljava/io/FileInputStream;",
        "<init>",
        "(Ljava/lang/String;)V",
    );
    let io_type = dex
        .types
        .iter()
        .position(|t| t == "Ljava/io/IOException;")
        .expect("IOException type ref") as u32;

    // regs=3, ins=1 -> path handle in v2.
    // 0: new-instance v0, FIS ; 2: invoke-direct &init_(path) < 5: return-void ;
    // handler 6: move-exception v0 | 7: return-object v0
    let mut insns = vec![0x0022, fis_type];
    insns.extend(invoke35(0x70, init_idx, &[0, 2]));
    insns.extend([0x000e, 0x000d, 0x0011]);
    let c = CodeItem {
        registers_size: 3,
        ins_size: 1,
        outs_size: 0,
        tries_size: 1,
        debug_info_off: 0,
        insns,
        tries: vec![TryItem {
            start_addr: 0,
            insn_count: 6,
            handler_off: 0,
        }],
        handlers: vec![CatchHandler {
            offset: 0,
            entries: vec![CatchEntry {
                type_idx: io_type,
                address: 6,
            }],
            catch_all: None,
        }],
        line_table: Vec::new(),
        debug_file: None,
    };
    let bad = vm.alloc_string("/nonexistent_dir_asteroid_xyz/nope.txt");
    match vm.execute_code(&c, &[bad]).unwrap() {
        Outcome::ReturnObject(h) => {
            assert_eq!(vm.object_class(h), Some("Ljava/io/FileNotFoundException;"))
        }
        other => panic!("expected exception object, got {other:?}"),
    }
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn arraylist_and_hashmap_bootstrap_collections() {
    let (_dex, mut vm) = load();
    let a = vm.alloc_string("alpha");
    let b = vm.alloc_string("beta");
    let c = vm.alloc_string("gamma");

    let list = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
    assert_eq!(
        vm.call_instance(list, "<init>", "()V", &[list]).unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, a])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, b])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(list, "size", "()I", &[list]).unwrap(),
        Outcome::ReturnInt(2)
    );
    match vm
        .call_instance(list, "get", "(I)Ljava/lang/Object;", &[list, 1])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("beta")),
        other => panic!("expected object, got {other:?}"),
    }
    // set returns the previous element.
    match vm
        .call_instance(
            list,
            "set",
            "(ILjava/lang/Object;)Ljava/lang/Object;",
            &[list, 0, c],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("alpha")),
        other => panic!("expected object, got {other:?}"),
    }
    assert_eq!(
        vm.call_instance(list, "contains", "(Ljava/lang/Object;)Z", &[list, c])
            .unwrap(),
        Outcome::ReturnInt(1)
    );

    // remove(Object) with equal-but-distinct String handle (value equality).
    let gamma2 = vm.alloc_string("gamma");
    assert_eq!(
        vm.call_instance(list, "remove", "(Ljava/lang/Object;)Z", &[list, gamma2])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(list, "size", "()I", &[list]).unwrap(),
        Outcome::ReturnInt(1)
    );
    let _ = b;
    assert_eq!(
        vm.call_instance(list, "clear", "()V", &[list]).unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(list, "isEmpty", "()Z", &[list]).unwrap(),
        Outcome::ReturnInt(1)
    );

    // HashMap with String keys (value equality across distinct handles).
    let map = vm.alloc_object("Ljava/util/HashMap;").unwrap();
    assert_eq!(
        vm.call_instance(map, "<init>", "()V", &[map]).unwrap(),
        Outcome::ReturnVoid
    );
    let k1 = vm.alloc_string("key");
    let k1_dup = vm.alloc_string("key");
    assert_eq!(
        vm.call_instance(
            map,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[map, k1, a]
        )
        .unwrap(),
        Outcome::ReturnObject(0)
    );
    // Same key value via a different handle overwrites and returns previous.
    assert_eq!(
        vm.call_instance(
            map,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[map, k1_dup, b]
        )
        .unwrap(),
        Outcome::ReturnObject(a)
    );
    match vm
        .call_instance(
            map,
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[map, k1],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("beta")),
        other => panic!("expected object, got {other:?}"),
    }
    assert_eq!(
        vm.call_instance(map, "containsKey", "(Ljava/lang/Object;)Z", &[map, k1_dup])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(map, "size", "()I", &[map]).unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(
            map,
            "remove",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[map, k1]
        )
        .unwrap(),
        Outcome::ReturnObject(b)
    );
    assert_eq!(
        vm.call_instance(map, "size", "()I", &[map]).unwrap(),
        Outcome::ReturnInt(0)
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn executes_real_sparsearray_class() {
    let (_dex, mut vm) = load();
    let sa = vm.alloc_object("Landroid/util/SparseArray;").unwrap();
    assert_eq!(
        vm.call_instance(sa, "<init>", "()V", &[sa]).unwrap(),
        Outcome::ReturnVoid
    );
    let siete = vm.alloc_string("siete");
    let tres = vm.alloc_string("tres");
    for (key, val) in [(7u32, siete), (3u32, tres)] {
        assert_eq!(
            vm.call_instance(sa, "put", "(ILjava/lang/Object;)V", &[sa, key, val])
                .unwrap(),
            Outcome::ReturnVoid
        );
    }
    for (key, expected) in [(7u32, "siete"), (3u32, "tres")] {
        match vm
            .call_instance(sa, "get", "(I)Ljava/lang/Object;", &[sa, key])
            .unwrap()
        {
            Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some(expected)),
            other => panic!("expected object, got {other:?}"),
        }
    }
    assert_eq!(
        vm.call_instance(sa, "size", "()I", &[sa]).unwrap(),
        Outcome::ReturnInt(2)
    );
    assert_eq!(
        vm.call_instance(sa, "get", "(I)Ljava/lang/Object;", &[sa, 99])
            .unwrap(),
        Outcome::ReturnObject(0)
    );
}
fn expect_string(vm: &Vm, outcome: Outcome) -> String {
    match outcome {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("expected object, got {other:?}"),
    }
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn arraylist_iterator_and_entry_set_iteration() {
    let (_dex, mut vm) = load();
    let list = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
    vm.call_instance(list, "<init>", "()V", &[list]).unwrap();
    for s in ["alpha", "beta", "gamma"] {
        let h = vm.alloc_string(s);
        vm.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, h])
            .unwrap();
    }
    let it = match vm
        .call_instance(list, "iterator", "()Ljava/util/Iterator;", &[list])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("expected iterator, got {other:?}"),
    };
    let mut seen = Vec::new();
    loop {
        assert_eq!(
            vm.call_instance(it, "hasNext", "()Z", &[it]).unwrap(),
            Outcome::ReturnInt((seen.len() < 3) as i32)
        );
        if seen.len() == 3 {
            break;
        }
        let item = vm
            .call_instance(it, "next", "()Ljava/lang/Object;", &[it])
            .unwrap();
        seen.push(expect_string(&vm, item));
    }
    assert_eq!(seen, ["alpha", "beta", "gamma"]);
    assert_eq!(
        vm.call_instance(it, "next", "()Ljava/lang/Object;", &[it])
            .unwrap_err(),
        asteroid_vm::VmError::NoSuchElement
    );

    // HashMap entrySet iteration with getKey/getValue on each entry.
    let map = vm.alloc_object("Ljava/util/HashMap;").unwrap();
    vm.call_instance(map, "<init>", "()V", &[map]).unwrap();
    for (k, v) in [("one", "uno"), ("two", "dos")] {
        let (kh, vh) = (vm.alloc_string(k), vm.alloc_string(v));
        vm.call_instance(
            map,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[map, kh, vh],
        )
        .unwrap();
    }
    let entries = match vm
        .call_instance(map, "entrySet", "()Ljava/util/Set;", &[map])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("expected entry set, got {other:?}"),
    };
    assert_eq!(
        vm.call_instance(entries, "size", "()I", &[entries])
            .unwrap(),
        Outcome::ReturnInt(2)
    );
    let it = match vm
        .call_instance(entries, "iterator", "()Ljava/util/Iterator;", &[entries])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("expected iterator, got {other:?}"),
    };
    let mut collected = std::collections::HashMap::new();
    while vm.call_instance(it, "hasNext", "()Z", &[it]).unwrap() == Outcome::ReturnInt(1) {
        let entry = match vm
            .call_instance(it, "next", "()Ljava/lang/Object;", &[it])
            .unwrap()
        {
            Outcome::ReturnObject(h) => h,
            other => panic!("expected entry, got {other:?}"),
        };
        let k_out = vm
            .call_instance(entry, "getKey", "()Ljava/lang/Object;", &[entry])
            .unwrap();
        let k = expect_string(&vm, k_out);

        let v_out = vm
            .call_instance(entry, "getValue", "()Ljava/lang/Object;", &[entry])
            .unwrap();
        let v = expect_string(&vm, v_out);

        collected.insert(k, v);
    }
    assert_eq!(collected.len(), 2);
    assert_eq!(collected.get("one").map(|s| s.as_str()), Some("uno"));
    assert_eq!(collected.get("two").map(|s| s.as_str()), Some("dos"));
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn buffered_streams_wrap_underlying_streams() {
    let (_dex, mut vm) = load();

    // BufferedOutputStream over ByteArrayOutputStream: bytes stay in the
    // buffer until flush/close.
    let baos = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    vm.call_instance(baos, "<init>", "()V", &[baos]).unwrap();
    let bos = vm.alloc_object("Ljava/io/BufferedOutputStream;").unwrap();
    vm.call_instance(bos, "<init>", "(Ljava/io/OutputStream;)V", &[bos, baos])
        .unwrap();
    let buf = vm.alloc_array("[B", 3).unwrap();
    for (i, b) in b"abc".iter().enumerate() {
        vm.array_set_at(buf, i, *b as u64).unwrap();
    }
    vm.call_instance(bos, "write", "([B)V", &[bos, buf])
        .unwrap();
    let so_far_out = vm
        .call_instance(baos, "toString", "()Ljava/lang/String;", &[baos])
        .unwrap();
    let so_far = expect_string(&vm, so_far_out);

    assert_eq!(so_far, "");
    vm.call_instance(bos, "write", "(I)V", &[bos, b'd' as u32])
        .unwrap();
    vm.call_instance(bos, "close", "()V", &[bos]).unwrap();
    let done_out = vm
        .call_instance(baos, "toString", "()Ljava/lang/String;", &[baos])
        .unwrap();
    let done = expect_string(&vm, done_out);

    assert_eq!(done, "abcd");

    // BufferedInputStream over FileInputStream.
    let path = tmp_path("buffered.txt");
    std::fs::write(&path, b"buffered-data").unwrap();
    let path_h = vm.alloc_string(path.to_str().unwrap());
    let fis = vm.alloc_object("Ljava/io/FileInputStream;").unwrap();
    vm.call_instance(fis, "<init>", "(Ljava/lang/String;)V", &[fis, path_h])
        .unwrap();
    let bis = vm.alloc_object("Ljava/io/BufferedInputStream;").unwrap();
    vm.call_instance(bis, "<init>", "(Ljava/io/InputStream;)V", &[bis, fis])
        .unwrap();
    let readbuf = vm.alloc_array("[B", 64).unwrap();
    assert_eq!(
        vm.call_instance(bis, "read", "([B)I", &[bis, readbuf])
            .unwrap(),
        Outcome::ReturnInt(13)
    );
    let got: Vec<u8> = (0..13)
        .map(|i| vm.array_get_at(readbuf, i).unwrap() as u8)
        .collect();
    assert_eq!(got, b"buffered-data");
    let _ = std::fs::remove_file(&path);
}
fn call_math_double(vm: &mut Vm, dex: &DexFile, name: &str, sig: &str, xs: &[f64]) -> f64 {
    // invoke-static name(xs...) with wide args in v2.. (regs=2+2*nin, ins=2*n)
    let idx = method_idx(dex, "Ljava/lang/Math;", name, sig);
    let regs_arg = [2, 3, 4, 5][..xs.len() * 2].to_vec();
    let mut insns = invoke35(0x71, idx, &regs_arg);

    insns.extend([0x000b, 0x0010]); // move-result-wide v0; return-wide v0
    let n_in = (xs.len() * 2) as u16;
    let c = CodeItem {
        registers_size: 2 + n_in,
        ins_size: n_in,
        outs_size: 0,
        tries_size: 0,
        debug_info_off: 0,
        insns,
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: Vec::new(),
        debug_file: None,
    };
    let mut incoming = Vec::new();
    for x in xs {
        let bits = x.to_bits();
        incoming.push(bits as u32);
        incoming.push((bits >> 32) as u32);
    }
    match vm.execute_code(&c, &incoming).unwrap() {
        Outcome::ReturnWide(bits) => f64::from_bits(bits as u64),
        other => panic!("expected wide, got {other:?}"),
    }
}
fn call_math_static(vm: &mut Vm, name: &str, x: f64) -> f64 {
    let bits = x.to_bits();
    match vm
        .call_static(
            "Ljava/lang/Math;",
            name,
            &[bits as u32, (bits >> 32) as u32],
        )
        .unwrap()
    {
        Outcome::ReturnWide(b) => f64::from_bits(b as u64),
        other => panic!("expected wide, got {other:?}"),
    }
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn math_trig_pow_exp_log() {
    let (dex, mut vm) = load();
    let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
    assert!(near(
        call_math_double(&mut vm, &dex, "sin", "(D)D", &[0.0]),
        0.0
    ));
    assert!(near(
        call_math_double(&mut vm, &dex, "cos", "(D)D", &[std::f64::consts::PI]),
        -1.0
    ));
    assert!(near(
        call_math_double(&mut vm, &dex, "pow", "(DD)D", &[2.0, 10.0]),
        1024.0
    ));
    assert!(near(
        call_math_double(&mut vm, &dex, "exp", "(D)D", &[1.0]),
        std::f64::consts::E
    ));
    assert!(near(
        call_math_double(&mut vm, &dex, "atan", "(D)D", &[1.0]),
        std::f64::consts::FRAC_PI_4
    ));

    assert!(near(
        call_math_double(&mut vm, &dex, "atan2", "(DD)D", &[1.0, 1.0]),
        std::f64::consts::FRAC_PI_4
    ));
    assert!(near(
        call_math_double(&mut vm, &dex, "toDegrees", "(D)D", &[std::f64::consts::PI]),
        180.0
    ));
    assert!(near(
        call_math_double(&mut vm, &dex, "hypot", "(DD)D", &[3.0, 4.0]),
        5.0
    ));
    // log/toRadians/tanh have no method-ref in classes.dex; call natives host-side.
    assert!(near(
        call_math_static(&mut vm, "log", std::f64::consts::E),
        1.0
    ));
    assert!(near(
        call_math_static(&mut vm, "toRadians", 180.0),
        std::f64::consts::PI
    ));
    assert!(near(call_math_static(&mut vm, "tanh", 0.0), 0.0))
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn executes_real_textutils_is_empty() {
    let (_dex, mut vm) = load();
    assert_eq!(
        vm.call_static("Landroid/text/TextUtils;", "isEmpty", &[0])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    let empty = vm.alloc_string("");
    assert_eq!(
        vm.call_static("Landroid/text/TextUtils;", "isEmpty", &[empty])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    let non_empty = vm.alloc_string("x");
    assert_eq!(
        vm.call_static("Landroid/text/TextUtils;", "isEmpty", &[non_empty])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn executes_real_sparsebooleanarray_class() {
    let (_dex, mut vm) = load();
    let sa = vm
        .alloc_object("Landroid/util/SparseBooleanArray;")
        .unwrap();
    assert_eq!(
        vm.call_instance(sa, "<init>", "()V", &[sa]).unwrap(),
        Outcome::ReturnVoid
    );
    for (key, val) in [(5u32, 1u32), (9u32, 0u32)] {
        assert_eq!(
            vm.call_instance(sa, "put", "(IZ)V", &[sa, key, val])
                .unwrap(),
            Outcome::ReturnVoid
        );
    }
    assert_eq!(
        vm.call_instance(sa, "get", "(I)Z", &[sa, 5]).unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(sa, "get", "(I)Z", &[sa, 9]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(sa, "get", "(I)Z", &[sa, 7]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(sa, "size", "()I", &[sa]).unwrap(),
        Outcome::ReturnInt(2)
    );
}
#[test]
fn filter_streams_delegate_to_underlying_streams() {
    // FilterOutputStream over ByteArrayOutputStream.
    let mut vm = Vm::empty();
    let baos = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    assert_eq!(
        vm.call_instance(baos, "<init>", "()V", &[baos]).unwrap(),
        Outcome::ReturnVoid
    );
    let fos = vm.alloc_object("Ljava/io/FilterOutputStream;").unwrap();
    assert_eq!(
        vm.call_instance(fos, "<init>", "(Ljava/io/OutputStream;)V", &[fos, baos])
            .unwrap(),
        Outcome::ReturnVoid
    );
    let buf = vm.alloc_array("[B", 3).unwrap();
    for (i, b) in b"abc".iter().enumerate() {
        vm.array_set_at(buf, i, *b as u64).unwrap();
    }
    assert_eq!(
        vm.call_instance(fos, "write", "([BII)V", &[fos, buf, 0, 3])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(fos, "write", "(I)V", &[fos, b'd' as u32])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(fos, "close", "()V", &[fos]).unwrap(),
        Outcome::ReturnVoid
    );
    match vm
        .call_instance(baos, "toString", "()Ljava/lang/String;", &[baos])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("abcd")),
        other => panic!("expected string, got {other:?}"),
    }

    // FilterInputStream over ByteArrayInputStream.
    let bais = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
    assert_eq!(
        vm.call_instance(bais, "<init>", "([B)V", &[bais, buf])
            .unwrap(),
        Outcome::ReturnVoid
    );
    let fis = vm.alloc_object("Ljava/io/FilterInputStream;").unwrap();
    assert_eq!(
        vm.call_instance(fis, "<init>", "(Ljava/io/InputStream;)V", &[fis, bais])
            .unwrap(),
        Outcome::ReturnVoid
    );
    let readbuf = vm.alloc_array("[B", 4).unwrap();
    assert_eq!(
        vm.call_instance(fis, "read", "([B)I", &[fis, readbuf])
            .unwrap(),
        Outcome::ReturnInt(3)
    );
    let got: Vec<u8> = (0..3)
        .map(|i| vm.array_get_at(readbuf, i).unwrap() as u8)
        .collect();
    assert_eq!(got, b"abc");
    assert_eq!(
        vm.call_instance(fis, "read", "([B)I", &[fis, readbuf])
            .unwrap(),
        Outcome::ReturnInt(-1)
    );
    assert_eq!(
        vm.call_instance(fis, "available", "()I", &[fis]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(fis, "markSupported", "()Z", &[fis])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
}
#[test]
fn print_writer_prints_formats_and_appends() {
    let mut vm = Vm::empty();
    // StringWriter as the capture target.
    let sw = vm.alloc_object("Ljava/io/StringWriter;").unwrap();
    assert_eq!(
        vm.call_instance(sw, "<init>", "()V", &[sw]).unwrap(),
        Outcome::ReturnVoid
    );
    let pw = vm.alloc_object("Ljava/io/PrintWriter;").unwrap();
    assert_eq!(
        vm.call_instance(pw, "<init>", "(Ljava/io/Writer;)V", &[pw, sw])
            .unwrap(),
        Outcome::ReturnVoid
    );
    // print of various types.
    let hola = vm.alloc_string("hola");
    assert_eq!(
        vm.call_instance(pw, "print", "(Ljava/lang/String;)V", &[pw, hola])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(pw, "print", "(Z)V", &[pw, 1]).unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(pw, "print", "(C)V", &[pw, 'X' as u32])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(pw, "print", "(I)V", &[pw, 42]).unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(pw, "print", "(J)V", &[pw, 0x1234, 0x5678])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(pw, "print", "(F)V", &[pw, 1.5f32.to_bits()])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(
            pw,
            "print",
            "(D)V",
            &[pw, 2.5f64.to_bits() as u32, (2.5f64.to_bits() >> 32) as u32]
        )
        .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(pw, "println", "()V", &[pw]).unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(pw, "println", "(I)V", &[pw, 7]).unwrap(),
        Outcome::ReturnVoid
    );
    // printf / format return the PrintWriter itself.
    let fmt = vm.alloc_string("name=%s");
    let args = vm.alloc_array("[Ljava/lang/Object;", 1).unwrap();
    let juan = vm.alloc_string("juan");
    vm.array_set_at(args, 0, juan as u64).unwrap();
    match vm
        .call_instance(
            pw,
            "printf",
            "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/io/PrintWriter;",
            &[pw, fmt, args],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(h, pw),
        other => panic!("expected PrintWriter, got {other:?}"),
    }
    // append.
    let z = 'Z' as u32;
    assert_eq!(
        vm.call_instance(pw, "append", "(C)Ljava/io/PrintWriter;", &[pw, z])
            .unwrap(),
        Outcome::ReturnObject(pw)
    );
    let end = vm.alloc_string("end");
    assert_eq!(
        vm.call_instance(
            pw,
            "append",
            "(Ljava/lang/CharSequence;)Ljava/io/PrintWriter;",
            &[pw, end]
        )
        .unwrap(),
        Outcome::ReturnObject(pw)
    );
    assert_eq!(
        vm.call_instance(pw, "checkError", "()Z", &[pw]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(pw, "flush", "()V", &[pw]).unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(pw, "close", "()V", &[pw]).unwrap(),
        Outcome::ReturnVoid
    );
    match vm
        .call_instance(sw, "toString", "()Ljava/lang/String;", &[sw])
        .unwrap()
    {
        Outcome::ReturnObject(h) => {
            let s = vm.string_value(h).unwrap();
            assert!(s.contains("hola"), "missing hola: {s:?}");
            assert!(s.contains("true"), "missing true: {s:?}");
            assert!(s.contains('X'), "missing X: {s:?}");
            assert!(s.contains("42"), "missing 42: {s:?}");
            assert!(s.contains("1.5"), "missing 1.5: {s:?}");
            assert!(s.contains("2.5"), "missing 2.5: {s:?}");
            assert!(s.contains("name=juan"), "missing printf: {s:?}");
            assert!(s.ends_with("Zend"), "missing append: {s:?}");
        }
        other => panic!("expected string, got {other:?}"),
    }
}
#[test]
fn file_bootstrap_common_methods() {
    let mut vm = Vm::empty();
    let path = tmp_path("file_bootstrap.txt");
    let _ = std::fs::remove_file(&path);
    let path_h = vm.alloc_string(path.to_str().unwrap());
    let fh = vm.alloc_object("Ljava/io/File;").unwrap();
    assert_eq!(
        vm.call_instance(fh, "<init>", "(Ljava/lang/String;)V", &[fh, path_h])
            .unwrap(),
        Outcome::ReturnVoid
    );
    // createNewFile on nonexistent file returns true and creates it.
    assert_eq!(
        vm.call_instance(fh, "createNewFile", "()Z", &[fh]).unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(fh, "exists", "()Z", &[fh]).unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(fh, "isFile", "()Z", &[fh]).unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(fh, "isDirectory", "()Z", &[fh]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(fh, "isHidden", "()Z", &[fh]).unwrap(),
        Outcome::ReturnInt(0)
    );
    // setLastModified updates mtime.
    assert_eq!(
        vm.call_instance(fh, "setLastModified", "(J)Z", &[fh, 0x5a5a5a5a, 0x00000000])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(fh, "lastModified", "()J", &[fh]).unwrap(),
        Outcome::ReturnWide(0x5a5a5a5a)
    );
    // setReadOnly returns true.
    assert_eq!(
        vm.call_instance(fh, "setReadOnly", "()Z", &[fh]).unwrap(),
        Outcome::ReturnInt(1)
    );
    // compareTo with equal path returns 0; with greater path returns <0.
    let path_h2 = vm.alloc_string(path.to_str().unwrap());
    let fh2 = vm.alloc_object("Ljava/io/File;").unwrap();
    assert_eq!(
        vm.call_instance(fh2, "<init>", "(Ljava/lang/String;)V", &[fh2, path_h2])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(fh, "compareTo", "(Ljava/lang/Object;)I", &[fh, fh2])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
    let zzz_h = vm.alloc_string("zzz");
    let fh3 = vm.alloc_object("Ljava/io/File;").unwrap();
    assert_eq!(
        vm.call_instance(fh3, "<init>", "(Ljava/lang/String;)V", &[fh3, zzz_h])
            .unwrap(),
        Outcome::ReturnVoid
    );
    match vm
        .call_instance(fh, "compareTo", "(Ljava/lang/Object;)I", &[fh, fh3])
        .unwrap()
    {
        Outcome::ReturnInt(c) => assert!(c < 0, "expected negative, got {c}"),
        other => panic!("expected int, got {other:?}"),
    }
    // toString returns the path.
    match vm
        .call_instance(fh, "toString", "()Ljava/lang/String;", &[fh])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some(path.to_str().unwrap())),
        other => panic!("expected string, got {other:?}"),
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn file_bootstrap_additional_methods() {
    let mut vm = Vm::empty();
    let dir = tmp_path("file_extra_dir");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file_a = dir.join("a.txt");
    let file_b = dir.join("b.txt");
    std::fs::write(&file_a, "hello").unwrap();
    std::fs::write(&file_b, "world").unwrap();

    let dir_h = vm.alloc_string(dir.to_str().unwrap());
    let fh = vm.alloc_object("Ljava/io/File;").unwrap();
    vm.call_instance(fh, "<init>", "(Ljava/lang/String;)V", &[fh, dir_h])
        .unwrap();

    // isAbsolute
    assert_eq!(
        vm.call_instance(fh, "isAbsolute", "()Z", &[fh]).unwrap(),
        Outcome::ReturnInt(1)
    );

    // listFiles returns array of File objects.
    match vm
        .call_instance(fh, "listFiles", "()[Ljava/io/File;", &[fh])
        .unwrap()
    {
        Outcome::ReturnObject(arr) => {
            let n = vm.array_len(arr).unwrap();
            assert_eq!(n, 2, "expected 2 files, got {n}");
        }
        other => panic!("expected array, got {other:?}"),
    }

    // renameTo: rename file_a to renamed.txt (sibling in same dir).
    let renamed = dir.join("renamed.txt");
    let renamed_h = vm.alloc_string(renamed.to_str().unwrap());
    let fh2 = vm.alloc_object("Ljava/io/File;").unwrap();
    vm.call_instance(fh2, "<init>", "(Ljava/lang/String;)V", &[fh2, renamed_h])
        .unwrap();
    let fa_h = vm.alloc_string(file_a.to_str().unwrap());
    let fh_fa = vm.alloc_object("Ljava/io/File;").unwrap();
    vm.call_instance(fh_fa, "<init>", "(Ljava/lang/String;)V", &[fh_fa, fa_h])
        .unwrap();
    assert_eq!(
        vm.call_instance(fh_fa, "renameTo", "(Ljava/io/File;)Z", &[fh_fa, fh2])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert!(renamed.exists());
    assert!(!file_a.exists());

    // getCanonicalPath
    match vm
        .call_instance(fh2, "getCanonicalPath", "()Ljava/lang/String;", &[fh2])
        .unwrap()
    {
        Outcome::ReturnObject(h) => {
            let canon = vm.string_value(h).unwrap();
            assert!(canon.contains("renamed.txt"), "canonical: {canon:?}");
        }
        other => panic!("expected string, got {other:?}"),
    }

    // deleteOnExit
    assert_eq!(
        vm.call_instance(fh2, "deleteOnExit", "()V", &[fh2])
            .unwrap(),
        Outcome::ReturnVoid
    );

    // setWritable/setReadable/setExecutable on a temp file
    let tmp_file = dir.join("perm_test.txt");
    std::fs::write(&tmp_file, "data").unwrap();
    let tmp_h = vm.alloc_string(tmp_file.to_str().unwrap());
    let fh3 = vm.alloc_object("Ljava/io/File;").unwrap();
    vm.call_instance(fh3, "<init>", "(Ljava/lang/String;)V", &[fh3, tmp_h])
        .unwrap();
    assert_eq!(
        vm.call_instance(fh3, "setWritable", "(Z)Z", &[fh3, 1])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(fh3, "setReadable", "(Z)Z", &[fh3, 1])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(fh3, "setExecutable", "(Z)Z", &[fh3, 0])
            .unwrap(),
        Outcome::ReturnInt(1)
    );

    // getFreeSpace/getTotalSpace/getUsableSpace return non-negative longs.
    for m in ["getFreeSpace", "getTotalSpace", "getUsableSpace"] {
        match vm.call_instance(fh3, m, "()J", &[fh3]).unwrap() {
            Outcome::ReturnWide(v) => assert!(v >= 0, "{m} returned {v}"),
            other => panic!("expected wide for {m}, got {other:?}"),
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn baos_write_byte_array_and_protected_buf_count() {
    // BouncyCastle's HandshakeMessage extends ByteArrayOutputStream and
    // manipulates the protected buf/count fields directly: it writes
    // the message type, bumps count by 3 to reserve the length, then
    // writes the body and reads count-4. write(byte[]) must append the
    // whole array (not one byte), and count must stay in sync.
    let (_dex, mut vm) = load();
    let baos = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    vm.call_instance(baos, "<init>", "(I)V", &[baos, 64]).unwrap();
    vm.call_instance(baos, "write", "(I)V", &[baos, 1]).unwrap();
    // Reserve 3 length bytes like HandshakeMessage: count += 3.
    let count_field = asteroid_dex::FieldRef {
        class_type: "Ljava/io/ByteArrayOutputStream;".into(),
        name: "count".into(),
        field_type: "I".into(),
    };
    vm.set_field(baos, &count_field, 4).unwrap();
    let body = vm.alloc_array("[B", 3).unwrap();
    for (i, b) in [9u64, 8, 7].iter().enumerate() {
        vm.array_set_at(body, i, *b).unwrap();
    }
    vm.call_instance(baos, "write", "([B)V", &[baos, body]).unwrap();
    assert_eq!(
        vm.call_instance(baos, "size", "()I", &[baos]).unwrap(),
        Outcome::ReturnInt(7)
    );
    let out = match vm.call_instance(baos, "toByteArray", "()[B", &[baos]).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("toByteArray: {other:?}"),
    };
    let bytes: Vec<u8> = (0..7)
        .map(|i| vm.array_get_at(out, i).unwrap() as u8)
        .collect();
    assert_eq!(bytes, vec![1, 0, 0, 0, 9, 8, 7]);
}

#[test]
fn buffered_input_reads_wrapped_stream_lazily_and_keeps_unread_bytes() {
    // A FilterInputStream, like a DEX-defined stream, has a virtual
    // read implementation rather than an in-memory InputStream payload.
    let mut vm = Vm::empty();
    let bytes = vm.alloc_array("[B", 5).unwrap();
    for (i, b) in [255u64, 1, 2, 3, 4].into_iter().enumerate() {
        vm.array_set_at(bytes, i, b).unwrap();
    }
    let source = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
    vm.call_instance(source, "<init>", "([B)V", &[source, bytes])
        .unwrap();
    let filter = vm.alloc_object("Ljava/io/FilterInputStream;").unwrap();
    vm.call_instance(
        filter,
        "<init>",
        "(Ljava/io/InputStream;)V",
        &[filter, source],
    )
    .unwrap();
    let bis = vm.alloc_object("Ljava/io/BufferedInputStream;").unwrap();
    vm.call_instance(
        bis,
        "<init>",
        "(Ljava/io/InputStream;I)V",
        &[bis, filter, 3],
    )
    .unwrap();
    assert_eq!(
        vm.call_instance(source, "available", "()I", &[source])
            .unwrap(),
        Outcome::ReturnInt(5)
    );
    assert_eq!(
        vm.call_instance(bis, "read", "()I", &[bis]).unwrap(),
        Outcome::ReturnInt(255)
    );
    assert_eq!(
        vm.call_instance(source, "available", "()I", &[source])
            .unwrap(),
        Outcome::ReturnInt(2)
    );
    assert_eq!(
        vm.call_instance(bis, "available", "()I", &[bis]).unwrap(),
        Outcome::ReturnInt(4)
    );
    assert_eq!(
        vm.call_instance(bis, "markSupported", "()Z", &[bis])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert!(vm.call_instance(bis, "reset", "()V", &[bis]).is_err());
    let out = vm.alloc_array("[B", 6).unwrap();
    assert_eq!(
        vm.call_instance(bis, "read", "([BII)I", &[bis, out, 1, 4])
            .unwrap(),
        Outcome::ReturnInt(4)
    );
    let got: Vec<_> = (0..6).map(|i| vm.array_get_at(out, i).unwrap()).collect();
    assert_eq!(got, [0, 1, 2, 3, 4, 0]);
    assert_eq!(
        vm.call_instance(bis, "read", "([BII)I", &[bis, out, 0, 0])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(bis, "read", "([B)I", &[bis, out]).unwrap(),
        Outcome::ReturnInt(-1)
    );
    vm.call_instance(bis, "close", "()V", &[bis]).unwrap();
    assert!(vm.call_instance(bis, "read", "()I", &[bis]).is_err());
}

#[test]
fn buffered_output_flush_propagates_through_nested_streams() {
    let mut vm = Vm::empty();
    let sink = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    vm.call_instance(sink, "<init>", "()V", &[sink]).unwrap();
    let mut outer = sink;
    for _ in 0..2 {
        let stream = vm.alloc_object("Ljava/io/BufferedOutputStream;").unwrap();
        vm.call_instance(
            stream,
            "<init>",
            "(Ljava/io/OutputStream;)V",
            &[stream, outer],
        )
        .unwrap();
        outer = stream;
    }
    // Inherit OutputStream.write(byte[]) and dispatch to the actual
    // stream's write(byte[], offset, count), also used by DEX streams.
    let bytes = vm.alloc_array("[B", 2).unwrap();
    vm.call_instance(outer, "write", "([B)V", &[outer, bytes])
        .unwrap();
    vm.call_instance(outer, "flush", "()V", &[outer]).unwrap();
    assert_eq!(
        vm.call_instance(sink, "size", "()I", &[sink]).unwrap(),
        Outcome::ReturnInt(2)
    );
}

#[test]
fn socket_timeout_stays_within_ui_budget() {
    let mut vm = Vm::empty();
    let socket = vm.alloc_object("Ljava/net/Socket;").unwrap();
    vm.call_instance(socket, "<init>", "()V", &[socket])
        .unwrap();
    for (requested, actual) in [(12_000, 5000), (0, 5000), (750, 750)] {
        vm.call_instance(socket, "setSoTimeout", "(I)V", &[socket, requested])
            .unwrap();
        assert_eq!(
            vm.call_instance(socket, "getSoTimeout", "()I", &[socket])
                .unwrap(),
            Outcome::ReturnInt(actual)
        );
    }
}
