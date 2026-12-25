use asteroid_dex::{
    CatchHandler, ClassData, ClassDef, CodeItem, DexFile, EncodedMethod, Header, MethodRef, Proto,
    TryItem,
};
use asteroid_vm::{Outcome, Vm, VmError};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> (DexFile, Vm) {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = DexFile::parse(&data).expect("parse classes.dex (handlers included)");
    let vm = Vm::new(dex.clone());
    (dex, vm)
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
fn expect_string(vm: &Vm, outcome: Outcome) -> String {
    match outcome {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("expected object, got {other:?}"),
    }
}
fn bs_int(vm: &mut Vm, obj: u32, name: &str, sig: &str, args: &[u32]) -> i32 {
    match vm.call_instance(obj, name, sig, args).unwrap() {
        Outcome::ReturnInt(i) => i,
        other => panic!("{name}{sig}: expected ReturnInt, got {other:?}"),
    }
}
fn inst_str(vm: &mut Vm, obj: u32, name: &str, sig: &str, args: &[u32]) -> String {
    let out = vm.call_instance(obj, name, sig, args).unwrap();
    expect_string(vm, out)
}
fn boxed_int(vm: &mut Vm, v: i32) -> u32 {
    expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Integer;",
            "valueOf",
            "(I)Ljava/lang/Integer;",
            &[v as u32],
        )
        .unwrap(),
    )
}
fn obtain_parcel(vm: &mut Vm) -> u32 {
    expect_handle(
        vm.call_static_sig(
            "Landroid/os/Parcel;",
            "obtain",
            "()Landroid/os/Parcel;",
            &[],
        )
        .unwrap(),
    )
}
fn expect_handle(outcome: Outcome) -> u32 {
    match outcome {
        Outcome::ReturnObject(h) => h,
        other => panic!("expected object, got {other:?}"),
    }
}
fn int_array(vm: &mut Vm, vals: &[i32]) -> u32 {
    let a = vm.alloc_array("[I", vals.len()).unwrap();
    for (i, v) in vals.iter().enumerate() {
        vm.array_set_at(a, i, *v as u32 as u64).unwrap();
    }
    a
}
fn elems_i32(vm: &Vm, a: u32) -> Vec<i32> {
    let len = vm.array_len(a).unwrap();
    (0..len)
        .map(|i| vm.array_get_at(a, i).unwrap() as u32 as i32)
        .collect()
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn object_and_class_natives() {
    let (_dex, mut vm) = load();
    let s = vm.alloc_string("hola");

    let cls = expect_handle(
        vm.call_instance(s, "getClass", "()Ljava/lang/Class;", &[s])
            .unwrap(),
    );
    assert_eq!(vm.object_class(cls), Some("Ljava/lang/Class;"));
    let name_out = vm
        .call_instance(cls, "getName", "()Ljava/lang/String;", &[cls])
        .unwrap();
    assert_eq!(expect_string(&vm, name_out), "java.lang.String");

    // Object.hashCode is handle identity in this model.
    let plain = vm.alloc_object("Ljava/lang/Object;").unwrap();
    assert_eq!(
        vm.call_instance(plain, "hashCode", "()I", &[plain])
            .unwrap(),
        Outcome::ReturnInt(plain as i32)
    );

    // Object.equals is identity for plain objects.
    let o1 = vm.alloc_object("Ljava/lang/Object;").unwrap();
    let o2 = vm.alloc_object("Ljava/lang/Object;").unwrap();
    assert_eq!(
        vm.call_instance(o1, "equals", "(Ljava/lang/Object;)Z", &[o1, o1])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(o1, "equals", "(Ljava/lang/Object;)Z", &[o1, o2])
            .unwrap(),
        Outcome::ReturnInt(0)
    );

    // Class.forName resolves loaded classes| unknown names raise ClassNotFound.
    let rect_name = vm.alloc_string("android.graphics.Rect");
    let rect_cls = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Class;",
            "forName",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[rect_name],
        )
        .unwrap(),
    );
    let out = vm
        .call_instance(rect_cls, "getName", "()Ljava/lang/String;", &[rect_cls])
        .unwrap();
    assert_eq!(expect_string(&vm, out), "android.graphics.Rect");

    let bad = vm.alloc_string("no.such.Clazz");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Class;",
            "forName",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[bad],
        )
        .unwrap_err(),
        VmError::ClassNotFound("no.such.Clazz".into())
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn system_time_math_random_and_numeric_parsing() {
    let (dex, mut vm) = load();

    match vm
        .call_static_sig("Ljava/lang/System;", "currentTimeMillis", "()J", &[])
        .unwrap()
    {
        Outcome::ReturnWide(ms) => assert!(ms > 1_000_000_000_000, "millis {ms}"),
        other => panic!("expected wide, got {other:?}"),
    }
    match vm
        .call_static_sig("Ljava/lang/System;", "nanoTime", "()J", &[])
        .unwrap()
    {
        Outcome::ReturnWide(ns) => assert!(ns > 0),
        other => panic!("expected wide, got {other:?}"),
    }
    let s = vm.alloc_string("x");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/System;",
            "identityHashCode",
            "(Ljava/lang/Object;)I",
            &[s],
        )
        .unwrap(),
        Outcome::ReturnInt(s as i32)
    );
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/System;",
            "identityHashCode",
            "(Ljava/lang/Object;)I",
            &[0],
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );

    // Math.random through a real bytecode invoke (ref exists in classes.dex).
    let idx = method_idx(&dex, "Ljava/lang/Math;", "random", "()D");
    let mut insns = invoke35(0x71, idx, &[]);
    insns.extend([0x000b, 0x0010]); // move-result-wide v0; return-wide v0
    let c = CodeItem {
        registers_size: 2,
        ins_size: 0,
        outs_size: 0,
        tries_size: 0,
        debug_info_off: 0,
        insns,
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: Vec::new(),
        debug_file: None,
    };
    let mut seen = Vec::new();
    for _ in 0..3 {
        match vm.execute_code(&c, &[]).unwrap() {
            Outcome::ReturnWide(b) => {
                let d = f64::from_bits(b as u64);
                assert!((0.0..1.0).contains(&d), "random {d} out of range");
                seen.push(b);
            }
            other => panic!("expected wide, got {other:?}"),
        }
    }
    assert!(seen.windows(2).any(|w| w[0] != w[1]));

    // StrictMath mirrors Math's native implementations.
    let arg = 0.5f64.to_bits();
    let sin = vm.call_static_sig(
        "Ljava/lang/StrictMath;",
        "sin",
        "(D)D",
        &[arg as u32, (arg >> 32) as u32],
    );
    match sin.unwrap() {
        Outcome::ReturnWide(b) => {
            let d = f64::from_bits(b as u64);
            assert!((d - 0.479425538604203).abs() < 1e-10, "sin(0.5)={d}");
        }
        other => panic!("expected wide, got {other:?}"),
    }
    let abs = vm.call_static_sig("Ljava/lang/StrictMath;", "abs", "(I)I", &[-5i32 as u32]);
    assert_eq!(abs.unwrap(), Outcome::ReturnInt(5));
    let floor = vm.call_static_sig(
        "Ljava/lang/StrictMath;",
        "floor",
        "(D)D",
        &[2.9f64.to_bits() as u32, (2.9f64.to_bits() >> 32) as u32],
    );
    match floor.unwrap() {
        Outcome::ReturnWide(b) => assert_eq!(f64::from_bits(b as u64), 2.0),
        other => panic!("expected wide, got {other:?}"),
    }
    let pow = vm.call_static_sig(
        "Ljava/lang/StrictMath;",
        "pow",
        "(DD)D",
        &[
            2f64.to_bits() as u32,
            (2f64.to_bits() >> 32) as u32,
            10f64.to_bits() as u32,
            (10f64.to_bits() >> 32) as u32,
        ],
    );
    match pow.unwrap() {
        Outcome::ReturnWide(b) => assert!((f64::from_bits(b as u64) - 1024.0).abs() < 1e-6),
        other => panic!("expected wide, got {other:?}"),
    }

    // Integer.parseInt / valueOf(String) / instance toString / compareTo.
    let n = vm.alloc_string("4242");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Integer;",
            "parseInt",
            "(Ljava/lang/String;)I",
            &[n]
        )
        .unwrap(),
        Outcome::ReturnInt(4242)
    );
    let bad = vm.alloc_string("12x");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Integer;",
            "parseInt",
            "(Ljava/lang/String;)I",
            &[bad]
        )
        .unwrap_err(),
        VmError::NumberFormat("12x".into())
    );
    let boxed = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Integer;",
            "valueOf",
            "(Ljava/lang/String;)Ljava/lang/Integer;",
            &[n],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(boxed, "intValue", "()I", &[boxed])
            .unwrap(),
        Outcome::ReturnInt(4242)
    );
    let ts = vm
        .call_instance(boxed, "toString", "()Ljava/lang/String;", &[boxed])
        .unwrap();
    assert_eq!(expect_string(&vm, ts), "4242");

    let bi = vm.alloc_object("Ljava/lang/Integer;").unwrap();
    vm.call_instance(bi, "<init>", "(I)V", &[bi, 7]).unwrap();
    let bj = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Integer;",
            "valueOf",
            "(I)Ljava/lang/Integer;",
            &[9],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(bi, "compareTo", "(Ljava/lang/Object;)I", &[bi, bj])
            .unwrap(),
        Outcome::ReturnInt(-1)
    );

    // Long.parseLong.
    let big = vm.alloc_string("1234567890123");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Long;",
            "parseLong",
            "(Ljava/lang/String;)J",
            &[big],
        )
        .unwrap(),
        Outcome::ReturnWide(1234567890123)
    );

    // Boolean valueOf / booleanValue / static toString(Z).
    let bt = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Boolean;",
            "valueOf",
            "(Z)Ljava/lang/Boolean;",
            &[1],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(bt, "booleanValue", "()Z", &[bt]).unwrap(),
        Outcome::ReturnInt(1)
    );
    let bts = vm
        .call_static_sig(
            "Ljava/lang/Boolean;",
            "toString",
            "(Z)Ljava/lang/String;",
            &[0],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, bts), "false");

    // Float/Double parsing and boxing round-trips.
    let f15 = vm.alloc_string("1.5");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Float;",
            "parseFloat",
            "(Ljava/lang/String;)F",
            &[f15],
        )
        .unwrap(),
        Outcome::ReturnInt(1.5f32.to_bits() as i32)
    );
    let d25 = vm.alloc_string("2.5");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Double;",
            "parseDouble",
            "(Ljava/lang/String;)D",
            &[d25],
        )
        .unwrap(),
        Outcome::ReturnWide(2.5f64.to_bits() as i64)
    );
    let fb = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Float;",
            "valueOf",
            "(F)Ljava/lang/Float;",
            &[1.5f32.to_bits()],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(fb, "floatValue", "()F", &[fb]).unwrap(),
        Outcome::ReturnInt(1.5f32.to_bits() as i32)
    );
    let fts = vm
        .call_instance(fb, "toString", "()Ljava/lang/String;", &[fb])
        .unwrap();
    assert_eq!(expect_string(&vm, fts), "1.5");

    let dbits = 2.5f64.to_bits();
    let db = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Double;",
            "valueOf",
            "(D)Ljava/lang/Double;",
            &[dbits as u32, (dbits >> 32) as u32],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(db, "doubleValue", "()D", &[db]).unwrap(),
        Outcome::ReturnWide(dbits as i64)
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn byte_short_void_wrappers() {
    let (_dex, mut vm) = load();

    // Byte.valueOf(byte) / byteValue / <init>(B) with i8 truncation.
    let bneg = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Byte;",
            "valueOf",
            "(B)Ljava/lang/Byte;",
            &[0xFFFF_FFC8],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(bneg, "byteValue", "()B", &[bneg]).unwrap(),
        Outcome::ReturnInt(-56)
    );
    let bi = vm.alloc_object("Ljava/lang/Byte;").unwrap();
    vm.call_instance(bi, "<init>", "(B)V", &[bi, 7]).unwrap();
    let bj = expect_handle(
        vm.call_static_sig("Ljava/lang/Byte;", "valueOf", "(B)Ljava/lang/Byte;", &[9])
            .unwrap(),
    );
    assert_eq!(
        vm.call_instance(bi, "compareTo", "(Ljava/lang/Object;)I", &[bi, bj])
            .unwrap(),
        Outcome::ReturnInt(-1)
    );

    // Byte.parseByte returns a primitive byte; out-of-range is NumberFormat.
    for (text, want) in [("127", 127), ("-128", -128), ("+42", 42)] {
        let s = vm.alloc_string(text);
        assert_eq!(
            vm.call_static_sig(
                "Ljava/lang/Byte;",
                "parseByte",
                "(Ljava/lang/String;)B",
                &[s]
            )
            .unwrap(),
            Outcome::ReturnInt(want),
            "parseByte({text})"
        );
    }
    for text in ["128", "-129", "12x", ""] {
        let s = vm.alloc_string(text);
        assert_eq!(
            vm.call_static_sig(
                "Ljava/lang/Byte;",
                "parseByte",
                "(Ljava/lang/String;)B",
                &[s]
            )
            .unwrap_err(),
            VmError::NumberFormat(text.into()),
            "parseByte({text:?})"
        );
    }
    // Radix forms: parseByte(String,int) primitive, valueOf(String,int) boxed.
    let hex = vm.alloc_string("-80");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Byte;",
            "parseByte",
            "(Ljava/lang/String;I)B",
            &[hex, 16],
        )
        .unwrap(),
        Outcome::ReturnInt(-128)
    );
    let bin = vm.alloc_string("101");
    let vb = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Byte;",
            "valueOf",
            "(Ljava/lang/String;I)Ljava/lang/Byte;",
            &[bin, 2],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(vb, "byteValue", "()B", &[vb]).unwrap(),
        Outcome::ReturnInt(5)
    );
    let bad_radix = vm.alloc_string("10");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Byte;",
            "parseByte",
            "(Ljava/lang/String;I)B",
            &[bad_radix, 1],
        )
        .unwrap_err(),
        VmError::NumberFormat("10".into())
    );

    // Byte.valueOf(String) and decode (hex/octal/# forms, range-checked).
    let s42 = vm.alloc_string("42");
    let v42 = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Byte;",
            "valueOf",
            "(Ljava/lang/String;)Ljava/lang/Byte;",
            &[s42],
        )
        .unwrap(),
    );
    let v42ts = vm
        .call_instance(v42, "toString", "()Ljava/lang/String;", &[v42])
        .unwrap();
    assert_eq!(expect_string(&vm, v42ts), "42");
    for (text, want) in [("0x1F", 31), ("#18", 24), ("017", 15), ("-128", -128)] {
        let s = vm.alloc_string(text);
        let d = expect_handle(
            vm.call_static_sig(
                "Ljava/lang/Byte;",
                "decode",
                "(Ljava/lang/String;)Ljava/lang/Byte;",
                &[s],
            )
            .unwrap(),
        );
        assert_eq!(
            vm.call_instance(d, "byteValue", "()B", &[d]).unwrap(),
            Outcome::ReturnInt(want),
            "decode({text})"
        );
    }
    let s128 = vm.alloc_string("128");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Byte;",
            "decode",
            "(Ljava/lang/String;)Ljava/lang/Byte;",
            &[s128]
        )
        .unwrap_err(),
        VmError::NumberFormat("128".into())
    );
    // Byte.toString(byte) static.
    let ts = vm
        .call_static_sig(
            "Ljava/lang/Byte;",
            "toString",
            "(B)Ljava/lang/String;",
            &[0xFFFF_FFFB],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, ts), "-5");

    // Byte statics: MAX_VALUE/MIN_VALUE/SIZE/TYPE.
    assert_eq!(vm.get_static("Ljava/lang/Byte;", "MAX_VALUE", "B"), 127);
    assert_eq!(
        vm.get_static("Ljava/lang/Byte;", "MIN_VALUE", "B"),
        0xFFFF_FF80
    );
    assert_eq!(vm.get_static("Ljava/lang/Byte;", "SIZE", "I"), 8);
    let byte_type = vm.get_static("Ljava/lang/Byte;", "TYPE", "Ljava/lang/Class;");
    assert_ne!(byte_type, 0);
    let tn = vm
        .call_instance(byte_type, "getName", "()Ljava/lang/String;", &[byte_type])
        .unwrap();
    assert_eq!(expect_string(&vm, tn), "byte");

    // Short: valueOf/shortValue, parseShort range, decode range, radix.
    let sh = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Short;",
            "valueOf",
            "(S)Ljava/lang/Short;",
            &[0xFFFF_8001],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(sh, "shortValue", "()S", &[sh]).unwrap(),
        Outcome::ReturnInt(-32767)
    );
    let smax = vm.alloc_string("32767");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Short;",
            "parseShort",
            "(Ljava/lang/String;)S",
            &[smax]
        )
        .unwrap(),
        Outcome::ReturnInt(32767)
    );
    let smin = vm.alloc_string("-32768");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Short;",
            "parseShort",
            "(Ljava/lang/String;)S",
            &[smin]
        )
        .unwrap(),
        Outcome::ReturnInt(-32768)
    );
    let sover = vm.alloc_string("32768");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Short;",
            "parseShort",
            "(Ljava/lang/String;)S",
            &[sover]
        )
        .unwrap_err(),
        VmError::NumberFormat("32768".into())
    );
    let shex = vm.alloc_string("0x7FFF");
    let sd = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Short;",
            "decode",
            "(Ljava/lang/String;)Ljava/lang/Short;",
            &[shex],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(sd, "shortValue", "()S", &[sd]).unwrap(),
        Outcome::ReturnInt(32767)
    );
    let shex_over = vm.alloc_string("0x8000");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Short;",
            "decode",
            "(Ljava/lang/String;)Ljava/lang/Short;",
            &[shex_over]
        )
        .unwrap_err(),
        VmError::NumberFormat("0x8000".into())
    );
    let sts = vm
        .call_static_sig(
            "Ljava/lang/Short;",
            "toString",
            "(S)Ljava/lang/String;",
            &[7],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, sts), "7");
    assert_eq!(vm.get_static("Ljava/lang/Short;", "MAX_VALUE", "S"), 32767);
    assert_eq!(
        vm.get_static("Ljava/lang/Short;", "MIN_VALUE", "S"),
        0xFFFF_8000
    );
    assert_eq!(vm.get_static("Ljava/lang/Short;", "SIZE", "I"), 16);
    let short_type = vm.get_static("Ljava/lang/Short;", "TYPE", "Ljava/lang/Class;");
    let tn = vm
        .call_instance(short_type, "getName", "()Ljava/lang/String;", &[short_type])
        .unwrap();
    assert_eq!(expect_string(&vm, tn), "short");

    // Void.TYPE is the class object for the primitive void type.
    let void_type = vm.get_static("Ljava/lang/Void;", "TYPE", "Ljava/lang/Class;");
    assert_ne!(void_type, 0);
    assert_eq!(vm.object_class(void_type), Some("Ljava/lang/Class;"));
    let tn = vm
        .call_instance(void_type, "getName", "()Ljava/lang/String;", &[void_type])
        .unwrap();
    assert_eq!(expect_string(&vm, tn), "void");

    // Boxed Byte keys compare by value in HashMap (key_equals).
    let hm = vm.alloc_object("Ljava/util/HashMap;").unwrap();
    vm.call_instance(hm, "<init>", "()V", &[hm]).unwrap();
    let k1 = expect_handle(
        vm.call_static_sig("Ljava/lang/Byte;", "valueOf", "(B)Ljava/lang/Byte;", &[5])
            .unwrap(),
    );
    let k2 = expect_handle(
        vm.call_static_sig("Ljava/lang/Byte;", "valueOf", "(B)Ljava/lang/Byte;", &[5])
            .unwrap(),
    );
    assert_ne!(k1, k2);
    let val = vm.alloc_string("five");
    vm.call_instance(
        hm,
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[hm, k1, val],
    )
    .unwrap();
    let got = vm
        .call_instance(
            hm,
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[hm, k2],
        )
        .unwrap();
    assert_eq!(got, Outcome::ReturnObject(val));
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn number_hierarchy_and_type_statics() {
    let (_dex, mut vm) = load();

    // Integer(300): byteValue truncates, long/float/double widen.
    let i300 = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Integer;",
            "valueOf",
            "(I)Ljava/lang/Integer;",
            &[300],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, i300, "byteValue", "()B", &[i300]), 44);
    assert_eq!(bs_int(&mut vm, i300, "shortValue", "()S", &[i300]), 300);
    assert_eq!(
        vm.call_instance(i300, "longValue", "()J", &[i300]).unwrap(),
        Outcome::ReturnWide(300)
    );
    assert_eq!(
        vm.call_instance(i300, "floatValue", "()F", &[i300])
            .unwrap(),
        Outcome::ReturnInt(300f32.to_bits() as i32)
    );
    assert_eq!(
        vm.call_instance(i300, "doubleValue", "()D", &[i300])
            .unwrap(),
        Outcome::ReturnWide(300f64.to_bits() as i64)
    );

    // Long(2^32+1): intValue/byteValue truncate.
    let lv = 0x1_0000_0001u64;
    let lobj = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Long;",
            "valueOf",
            "(J)Ljava/lang/Long;",
            &[lv as u32, (lv >> 32) as u32],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, lobj, "intValue", "()I", &[lobj]), 1);
    assert_eq!(bs_int(&mut vm, lobj, "byteValue", "()B", &[lobj]), 1);

    // Float conversions go through int/long (saturating, NaN -> 0).
    let f300 = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Float;",
            "valueOf",
            "(F)Ljava/lang/Float;",
            &[300f32.to_bits()],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, f300, "byteValue", "()B", &[f300]), 44);
    assert_eq!(bs_int(&mut vm, f300, "intValue", "()I", &[f300]), 300);
    let fnan = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Float;",
            "valueOf",
            "(F)Ljava/lang/Float;",
            &[f32::NAN.to_bits()],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, fnan, "intValue", "()I", &[fnan]), 0);
    assert_eq!(
        vm.call_instance(fnan, "longValue", "()J", &[fnan]).unwrap(),
        Outcome::ReturnWide(0)
    );
    let fbig = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Float;",
            "valueOf",
            "(F)Ljava/lang/Float;",
            &[3e9f32.to_bits()],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, fbig, "intValue", "()I", &[fbig]), i32::MAX);

    // Double(-1.9).intValue() truncates toward zero.
    let dneg = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Double;",
            "valueOf",
            "(D)Ljava/lang/Double;",
            &[
                (-1.9f64).to_bits() as u32,
                ((-1.9f64).to_bits() >> 32) as u32,
            ],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, dneg, "intValue", "()I", &[dneg]), -1);
    assert_eq!(
        vm.call_instance(dneg, "floatValue", "()F", &[dneg])
            .unwrap(),
        Outcome::ReturnInt((-1.9f64 as f32).to_bits() as i32)
    );

    // Byte/Short widen through the generic Number accessors.
    let bneg = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Byte;",
            "valueOf",
            "(B)Ljava/lang/Byte;",
            &[0xFFFF_FFFB],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(bneg, "doubleValue", "()D", &[bneg])
            .unwrap(),
        Outcome::ReturnWide((-5f64).to_bits() as i64)
    );
    assert_eq!(bs_int(&mut vm, bneg, "intValue", "()I", &[bneg]), -5);
    let s7 = expect_handle(
        vm.call_static_sig("Ljava/lang/Short;", "valueOf", "(S)Ljava/lang/Short;", &[7])
            .unwrap(),
    );
    assert_eq!(
        vm.call_instance(s7, "floatValue", "()F", &[s7]).unwrap(),
        Outcome::ReturnInt(7f32.to_bits() as i32)
    );

    // Number accessors dispatch through the superclass binding:
    // AtomicInteger only declares intValue, longValue comes from Number.
    let ai = vm
        .alloc_object("Ljava/util/concurrent/atomic/AtomicInteger;")
        .unwrap();
    vm.call_instance(ai, "<init>", "(I)V", &[ai, 12]).unwrap();
    assert_eq!(
        vm.call_instance(ai, "longValue", "()J", &[ai]).unwrap(),
        Outcome::ReturnWide(12)
    );

    // TYPE statics for the remaining wrappers + superclass chain.
    for (class, want) in [
        ("Ljava/lang/Integer;", "int"),
        ("Ljava/lang/Long;", "long"),
        ("Ljava/lang/Boolean;", "boolean"),
        ("Ljava/lang/Float;", "float"),
        ("Ljava/lang/Double;", "double"),
        ("Ljava/lang/Character;", "char"),
    ] {
        let ty = vm.get_static(class, "TYPE", "Ljava/lang/Class;");
        assert_ne!(ty, 0, "{class}.TYPE");
        let name = vm
            .call_instance(ty, "getName", "()Ljava/lang/String;", &[ty])
            .unwrap();
        assert_eq!(expect_string(&vm, name), want, "{class}.TYPE getName");
    }
    // Wrapper classes extend Number (Boolean does not); check via
    // Class.forName(...).getSuperclass() — TYPE is the primitive class,
    // whose superclass is null.
    let superclass_name = |vm: &mut Vm, dotted: &str| -> String {
        let n = vm.alloc_string(dotted);
        let cls = expect_handle(
            vm.call_static_sig(
                "Ljava/lang/Class;",
                "forName",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[n],
            )
            .unwrap(),
        );
        let sup = expect_handle(
            vm.call_instance(cls, "getSuperclass", "()Ljava/lang/Class;", &[cls])
                .unwrap(),
        );
        let name = vm
            .call_instance(sup, "getName", "()Ljava/lang/String;", &[sup])
            .unwrap();
        expect_string(vm, name)
    };
    for dotted in [
        "java.lang.Integer",
        "java.lang.Long",
        "java.lang.Float",
        "java.lang.Double",
        "java.lang.Byte",
        "java.lang.Short",
    ] {
        assert_eq!(
            superclass_name(&mut vm, dotted),
            "java.lang.Number",
            "{dotted} superclass"
        );
    }
    assert_eq!(
        superclass_name(&mut vm, "java.lang.Boolean"),
        "java.lang.Object"
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn wrapper_string_constructors() {
    let (_dex, mut vm) = load();
    let init_str = |vm: &mut Vm, class: &str, text: &str| -> Result<u32, VmError> {
        let obj = vm.alloc_object(class).unwrap();
        let s = vm.alloc_string(text);
        vm.call_instance(obj, "<init>", "(Ljava/lang/String;)V", &[obj, s])?;
        Ok(obj)
    };

    let i = init_str(&mut vm, "Ljava/lang/Integer;", "-42").unwrap();
    assert_eq!(bs_int(&mut vm, i, "intValue", "()I", &[i]), -42);
    assert_eq!(
        init_str(&mut vm, "Ljava/lang/Integer;", "12x"),
        Err(VmError::NumberFormat("12x".into()))
    );
    let l = init_str(&mut vm, "Ljava/lang/Long;", "1234567890123").unwrap();
    assert_eq!(
        vm.call_instance(l, "longValue", "()J", &[l]).unwrap(),
        Outcome::ReturnWide(1234567890123)
    );
    let b = init_str(&mut vm, "Ljava/lang/Byte;", "127").unwrap();
    assert_eq!(bs_int(&mut vm, b, "byteValue", "()B", &[b]), 127);
    assert_eq!(
        init_str(&mut vm, "Ljava/lang/Byte;", "128"),
        Err(VmError::NumberFormat("128".into()))
    );
    let s = init_str(&mut vm, "Ljava/lang/Short;", "-32768").unwrap();
    assert_eq!(bs_int(&mut vm, s, "shortValue", "()S", &[s]), -32768);
    let f = init_str(&mut vm, "Ljava/lang/Float;", "1.5").unwrap();
    assert_eq!(
        vm.call_instance(f, "floatValue", "()F", &[f]).unwrap(),
        Outcome::ReturnInt(1.5f32.to_bits() as i32)
    );
    let d = init_str(&mut vm, "Ljava/lang/Double;", "-2.5").unwrap();
    assert_eq!(
        vm.call_instance(d, "doubleValue", "()D", &[d]).unwrap(),
        Outcome::ReturnWide((-2.5f64).to_bits() as i64)
    );

    // Boolean(String): only case-insensitive "true" is true.
    let bt = init_str(&mut vm, "Ljava/lang/Boolean;", "TRUE").unwrap();
    assert_eq!(
        vm.call_instance(bt, "booleanValue", "()Z", &[bt]).unwrap(),
        Outcome::ReturnInt(1)
    );
    let bf = init_str(&mut vm, "Ljava/lang/Boolean;", "yes").unwrap();
    assert_eq!(
        vm.call_instance(bf, "booleanValue", "()Z", &[bf]).unwrap(),
        Outcome::ReturnInt(0)
    );

    // Boolean.parseBoolean / valueOf(String), including null -> false.
    let st = vm.alloc_string("true");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Boolean;",
            "parseBoolean",
            "(Ljava/lang/String;)Z",
            &[st]
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_static_sig(
            "Ljava/lang/Boolean;",
            "parseBoolean",
            "(Ljava/lang/String;)Z",
            &[0]
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    let vb = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Boolean;",
            "valueOf",
            "(Ljava/lang/String;)Ljava/lang/Boolean;",
            &[st],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(vb, "booleanValue", "()Z", &[vb]).unwrap(),
        Outcome::ReturnInt(1)
    );
    let vn = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Boolean;",
            "valueOf",
            "(Ljava/lang/String;)Ljava/lang/Boolean;",
            &[0],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(vn, "booleanValue", "()Z", &[vn]).unwrap(),
        Outcome::ReturnInt(0)
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn boxed_equals_hashcode() {
    let (_dex, mut vm) = load();
    let eq = |vm: &mut Vm, a: u32, b: u32| -> i32 {
        match vm
            .call_instance(a, "equals", "(Ljava/lang/Object;)Z", &[a, b])
            .unwrap()
        {
            Outcome::ReturnInt(v) => v,
            other => panic!("equals: {other:?}"),
        }
    };
    let hc = |vm: &mut Vm, a: u32| -> i32 {
        match vm.call_instance(a, "hashCode", "()I", &[a]).unwrap() {
            Outcome::ReturnInt(v) => v,
            other => panic!("hashCode: {other:?}"),
        }
    };
    let int_of = |vm: &mut Vm, v: i32| {
        expect_handle(
            vm.call_static_sig(
                "Ljava/lang/Integer;",
                "valueOf",
                "(I)Ljava/lang/Integer;",
                &[v as u32],
            )
            .unwrap(),
        )
    };

    // Integer: value equality, hashCode is the value; cross-type is false.
    let i5a = int_of(&mut vm, 5);
    let i5b = int_of(&mut vm, 5);
    let i6 = int_of(&mut vm, 6);
    assert_ne!(i5a, i5b);
    assert_eq!(eq(&mut vm, i5a, i5b), 1);
    assert_eq!(eq(&mut vm, i5a, i6), 0);
    assert_eq!(eq(&mut vm, i5a, 0), 0);
    assert_eq!(eq(&mut vm, i5a, i5a), 1);
    assert_eq!(hc(&mut vm, i5a), 5);
    let l5 = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Long;",
            "valueOf",
            "(J)Ljava/lang/Long;",
            &[5, 0],
        )
        .unwrap(),
    );
    assert_eq!(eq(&mut vm, i5a, l5), 0);

    // Long hashCode folds high word: (2^32+1) -> 0, -1 -> 0.
    let l1 = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Long;",
            "valueOf",
            "(J)Ljava/lang/Long;",
            &[1, 1],
        )
        .unwrap(),
    );
    assert_eq!(hc(&mut vm, l1), 0);
    let lneg = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Long;",
            "valueOf",
            "(J)Ljava/lang/Long;",
            &[0xFFFF_FFFF, 0xFFFF_FFFF],
        )
        .unwrap(),
    );
    assert_eq!(hc(&mut vm, lneg), 0);

    // Byte/Short: hashCode is the (signed) value; Byte(5) != Short(5).
    let b5 = expect_handle(
        vm.call_static_sig("Ljava/lang/Byte;", "valueOf", "(B)Ljava/lang/Byte;", &[5])
            .unwrap(),
    );
    let s5 = expect_handle(
        vm.call_static_sig("Ljava/lang/Short;", "valueOf", "(S)Ljava/lang/Short;", &[5])
            .unwrap(),
    );
    assert_eq!(hc(&mut vm, b5), 5);
    assert_eq!(hc(&mut vm, s5), 5);
    assert_eq!(eq(&mut vm, b5, s5), 0);
    let bneg = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Byte;",
            "valueOf",
            "(B)Ljava/lang/Byte;",
            &[0xFFFF_FFC8],
        )
        .unwrap(),
    );
    assert_eq!(hc(&mut vm, bneg), -56);

    // Boolean: 1231 / 1237.
    let bt = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Boolean;",
            "valueOf",
            "(Z)Ljava/lang/Boolean;",
            &[1],
        )
        .unwrap(),
    );
    let bf = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Boolean;",
            "valueOf",
            "(Z)Ljava/lang/Boolean;",
            &[0],
        )
        .unwrap(),
    );
    assert_eq!(hc(&mut vm, bt), 1231);
    assert_eq!(hc(&mut vm, bf), 1237);
    assert_eq!(eq(&mut vm, bt, bf), 0);

    // Float: NaN equals NaN (canonical bits), +0.0 != -0.0.
    let fnan = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Float;",
            "valueOf",
            "(F)Ljava/lang/Float;",
            &[f32::NAN.to_bits()],
        )
        .unwrap(),
    );
    assert_eq!(eq(&mut vm, fnan, fnan), 1);
    assert_eq!(hc(&mut vm, fnan), 0x7fc0_0000);
    let fpos0 = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Float;",
            "valueOf",
            "(F)Ljava/lang/Float;",
            &[0.0f32.to_bits()],
        )
        .unwrap(),
    );
    let fneg0 = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Float;",
            "valueOf",
            "(F)Ljava/lang/Float;",
            &[(-0.0f32).to_bits()],
        )
        .unwrap(),
    );
    assert_eq!(eq(&mut vm, fpos0, fneg0), 0);
    assert_eq!(hc(&mut vm, fpos0), 0);

    // Double: NaN equals NaN; hash folds the canonical bits.
    let dnan = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Double;",
            "valueOf",
            "(D)Ljava/lang/Double;",
            &[0, 0x7ff8_0000],
        )
        .unwrap(),
    );
    let dnan2 = expect_handle(
        vm.call_static_sig(
            "Ljava/lang/Double;",
            "valueOf",
            "(D)Ljava/lang/Double;",
            &[1, 0xfff8_0001],
        )
        .unwrap(),
    );
    assert_eq!(eq(&mut vm, dnan, dnan2), 1);
    assert_eq!(hc(&mut vm, dnan), hc(&mut vm, dnan2));

    // HashMap lookup by a distinct but equal Float key (canonical NaN).
    let hm = vm.alloc_object("Ljava/util/HashMap;").unwrap();
    vm.call_instance(hm, "<init>", "()V", &[hm]).unwrap();
    let val = vm.alloc_string("nan-key");
    vm.call_instance(
        hm,
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[hm, fnan, val],
    )
    .unwrap();
    let got = vm
        .call_instance(
            hm,
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[hm, fnan],
        )
        .unwrap();
    assert_eq!(got, Outcome::ReturnObject(val));
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn char_array_reader_writer() {
    let (_dex, mut vm) = load();
    let char_array = |vm: &mut Vm, units: &[u16]| -> u32 {
        let a = vm.alloc_array("[C", units.len()).unwrap();
        for (i, u) in units.iter().enumerate() {
            vm.array_set_at(a, i, *u as u64).unwrap();
        }
        a
    };
    let read_all = |vm: &mut Vm, r: u32| -> Vec<u16> {
        let mut out = Vec::new();
        loop {
            match vm.call_instance(r, "read", "()I", &[r]).unwrap() {
                Outcome::ReturnInt(-1) => break,
                Outcome::ReturnInt(c) => out.push(c as u16),
                other => panic!("read: {other:?}"),
            }
        }
        out
    };

    // CharArrayReader over "hello world": single reads, bulk reads,
    // mark/reset, skip, EOF.
    let hello: Vec<u16> = "hello world".chars().map(|c| c as u16).collect();
    let arr = char_array(&mut vm, &hello);
    let r = vm.alloc_object("Ljava/io/CharArrayReader;").unwrap();
    vm.call_instance(r, "<init>", "([C)V", &[r, arr]).unwrap();
    for want in [b'h' as i32, b'e' as i32, b'l' as i32] {
        assert_eq!(
            vm.call_instance(r, "read", "()I", &[r]).unwrap(),
            Outcome::ReturnInt(want)
        );
    }
    let dst = vm.alloc_array("[C", 8).unwrap();
    assert_eq!(
        vm.call_instance(r, "read", "([CII)I", &[r, dst, 1, 4])
            .unwrap(),
        Outcome::ReturnInt(4)
    );
    let got: Vec<u16> = (0..4)
        .map(|i| vm.array_get_at(dst, 1 + i).unwrap() as u16)
        .collect();
    assert_eq!(
        got,
        vec![b'l' as u16, b'o' as u16, b' ' as u16, b'w' as u16]
    );
    assert_eq!(
        vm.call_instance(r, "markSupported", "()Z", &[r]).unwrap(),
        Outcome::ReturnInt(1)
    );
    vm.call_instance(r, "mark", "(I)V", &[r, 0]).unwrap();
    assert_eq!(
        vm.call_instance(r, "read", "()I", &[r]).unwrap(),
        Outcome::ReturnInt(b'o' as i32)
    );
    vm.call_instance(r, "reset", "()V", &[r]).unwrap();
    assert_eq!(
        vm.call_instance(r, "read", "()I", &[r]).unwrap(),
        Outcome::ReturnInt(b'o' as i32)
    );
    // pos is now 8 (second 'o'); skip(2) over "rl" leaves only 'd'.
    assert_eq!(
        vm.call_instance(r, "skip", "(J)J", &[r, 2, 0]).unwrap(),
        Outcome::ReturnWide(2)
    );
    assert_eq!(read_all(&mut vm, r), vec![b'd' as u16]);
    assert_eq!(
        vm.call_instance(r, "skip", "(J)J", &[r, 5, 0]).unwrap(),
        Outcome::ReturnWide(0)
    );
    assert_eq!(
        vm.call_instance(r, "ready", "()Z", &[r]).unwrap(),
        Outcome::ReturnInt(1)
    );

    // Window constructor: offset 6 length 5 reads "world"; reset
    // returns to the offset, not to 0.
    let r2 = vm.alloc_object("Ljava/io/CharArrayReader;").unwrap();
    vm.call_instance(r2, "<init>", "([CII)V", &[r2, arr, 6, 5])
        .unwrap();
    assert_eq!(read_all(&mut vm, r2), vec![119u16, 111, 114, 108, 100]);
    vm.call_instance(r2, "reset", "()V", &[r2]).unwrap();
    assert_eq!(
        vm.call_instance(r2, "read", "()I", &[r2]).unwrap(),
        Outcome::ReturnInt(b'w' as i32)
    );

    // Constructor and read validation.
    let bad = vm.alloc_object("Ljava/io/CharArrayReader;").unwrap();
    assert!(matches!(
        vm.call_instance(bad, "<init>", "([CII)V", &[bad, arr, 0xFFFF_FFFF, 1])
            .unwrap_err(),
        VmError::IllegalArgument(_)
    ));
    let bad2 = vm.alloc_object("Ljava/io/CharArrayReader;").unwrap();
    assert_eq!(
        vm.call_instance(bad2, "<init>", "([C)V", &[bad2, 0])
            .unwrap_err(),
        VmError::NullPointer { pc: 0 }
    );
    let r3 = vm.alloc_object("Ljava/io/CharArrayReader;").unwrap();
    vm.call_instance(r3, "<init>", "([C)V", &[r3, arr]).unwrap();
    assert!(matches!(
        vm.call_instance(r3, "read", "([CII)I", &[r3, dst, 6, 4])
            .unwrap_err(),
        VmError::ArrayIndexOutOfBounds { .. }
    ));
    assert_eq!(
        vm.call_instance(r3, "read", "([CII)I", &[r3, 0, 0, 1])
            .unwrap_err(),
        VmError::NullPointer { pc: 0 }
    );
    // After close() reads and ready() fail with IOException.
    vm.call_instance(r3, "close", "()V", &[r3]).unwrap();
    assert!(matches!(
        vm.call_instance(r3, "read", "()I", &[r3]).unwrap_err(),
        VmError::Io(_)
    ));
    assert!(matches!(
        vm.call_instance(r3, "ready", "()Z", &[r3]).unwrap_err(),
        VmError::Io(_)
    ));

    // CharArrayWriter: all write forms land in one buffer.
    let w = vm.alloc_object("Ljava/io/CharArrayWriter;").unwrap();
    vm.call_instance(w, "<init>", "()V", &[w]).unwrap();
    vm.call_instance(w, "write", "(I)V", &[w, b'a' as u32])
        .unwrap();
    let sbc = vm.alloc_string("bc");
    vm.call_instance(w, "write", "(Ljava/lang/String;)V", &[w, sbc])
        .unwrap();
    let xdefy = char_array(
        &mut vm,
        &[
            b'x' as u16,
            b'd' as u16,
            b'e' as u16,
            b'f' as u16,
            b'y' as u16,
        ],
    );
    vm.call_instance(w, "write", "([CII)V", &[w, xdefy, 1, 3])
        .unwrap();
    let zghw = vm.alloc_string("zghw");
    vm.call_instance(w, "write", "(Ljava/lang/String;II)V", &[w, zghw, 1, 2])
        .unwrap();
    assert_eq!(
        vm.call_instance(w, "size", "()I", &[w]).unwrap(),
        Outcome::ReturnInt(8)
    );
    let ts = vm
        .call_instance(w, "toString", "()Ljava/lang/String;", &[w])
        .unwrap();
    assert_eq!(expect_string(&vm, ts), "abcdefgh");
    let ca = expect_handle(vm.call_instance(w, "toCharArray", "()[C", &[w]).unwrap());
    assert_eq!(vm.array_len(ca), Some(8));
    assert_eq!(vm.array_get_at(ca, 7).unwrap(), b'h' as u64);

    // append returns the writer itself; null CharSequence spells "null".
    assert_eq!(
        vm.call_instance(
            w,
            "append",
            "(C)Ljava/io/CharArrayWriter;",
            &[w, b'!' as u32]
        )
        .unwrap(),
        Outcome::ReturnObject(w)
    );
    vm.call_instance(
        w,
        "append",
        "(Ljava/lang/CharSequence;)Ljava/io/CharArrayWriter;",
        &[w, 0],
    )
    .unwrap();
    let ts = vm
        .call_instance(w, "toString", "()Ljava/lang/String;", &[w])
        .unwrap();
    assert_eq!(expect_string(&vm, ts), "abcdefgh!null");

    // writeTo forwards the buffer to another Writer.
    let sw = vm.alloc_object("Ljava/io/StringWriter;").unwrap();
    vm.call_instance(sw, "<init>", "()V", &[sw]).unwrap();
    vm.call_instance(w, "writeTo", "(Ljava/io/Writer;)V", &[w, sw])
        .unwrap();
    let ts = vm
        .call_instance(sw, "toString", "()Ljava/lang/String;", &[sw])
        .unwrap();
    assert_eq!(expect_string(&vm, ts), "abcdefgh!null");

    // reset empties; write errors are checked.
    vm.call_instance(w, "reset", "()V", &[w]).unwrap();
    assert_eq!(
        vm.call_instance(w, "size", "()I", &[w]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert!(matches!(
        vm.call_instance(w, "write", "([CII)V", &[w, xdefy, 3, 4])
            .unwrap_err(),
        VmError::IndexOutOfBounds(_)
    ));
    assert_eq!(
        vm.call_instance(w, "write", "(Ljava/lang/String;)V", &[w, 0])
            .unwrap_err(),
        VmError::NullPointer { pc: 0 }
    );
    let badw = vm.alloc_object("Ljava/io/CharArrayWriter;").unwrap();
    assert_eq!(
        vm.call_instance(badw, "<init>", "(I)V", &[badw, 0xFFFF_FFFF])
            .unwrap_err(),
        VmError::NegativeArraySize(-1)
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn pushback_streams() {
    let (_dex, mut vm) = load();
    let byte_array = |vm: &mut Vm, bytes: &[u8]| -> u32 {
        let a = vm.alloc_array("[B", bytes.len()).unwrap();
        for (i, b) in bytes.iter().enumerate() {
            vm.array_set_at(a, i, *b as u64).unwrap();
        }
        a
    };
    let bais = |vm: &mut Vm, bytes: &[u8]| -> u32 {
        let arr = byte_array(vm, bytes);
        let s = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
        vm.call_instance(s, "<init>", "([B)V", &[s, arr]).unwrap();
        s
    };

    // PushbackInputStream, default capacity 1.
    let inner = bais(&mut vm, b"abcdef");
    let p = vm.alloc_object("Ljava/io/PushbackInputStream;").unwrap();
    vm.call_instance(p, "<init>", "(Ljava/io/InputStream;)V", &[p, inner])
        .unwrap();
    let rd = |vm: &mut Vm| vm.call_instance(p, "read", "()I", &[p]).unwrap();
    assert_eq!(rd(&mut vm), Outcome::ReturnInt(b'a' as i32));
    vm.call_instance(p, "unread", "(I)V", &[p, b'a' as u32])
        .unwrap();
    assert_eq!(rd(&mut vm), Outcome::ReturnInt(b'a' as i32));
    vm.call_instance(p, "unread", "(I)V", &[p, b'x' as u32])
        .unwrap();
    // Buffer full (capacity 1): second unread is an IOException.
    assert!(matches!(
        vm.call_instance(p, "unread", "(I)V", &[p, b'y' as u32])
            .unwrap_err(),
        VmError::Io(_)
    ));
    assert_eq!(rd(&mut vm), Outcome::ReturnInt(b'x' as i32));
    let buf = vm.alloc_array("[B", 8).unwrap();
    assert_eq!(
        vm.call_instance(p, "read", "([BII)I", &[p, buf, 0, 4])
            .unwrap(),
        Outcome::ReturnInt(4)
    );
    let got: Vec<u8> = (0..4)
        .map(|i| vm.array_get_at(buf, i).unwrap() as u8)
        .collect();
    assert_eq!(got, b"bcde".to_vec());
    assert_eq!(
        vm.call_instance(p, "available", "()I", &[p]).unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(p, "skip", "(J)J", &[p, 1, 0]).unwrap(),
        Outcome::ReturnWide(1)
    );
    assert_eq!(rd(&mut vm), Outcome::ReturnInt(-1));
    assert_eq!(
        vm.call_instance(p, "read", "([BII)I", &[p, buf, 0, 3])
            .unwrap(),
        Outcome::ReturnInt(-1)
    );
    assert_eq!(
        vm.call_instance(p, "skip", "(J)J", &[p, 0xFFFF_FFFF, 0xFFFF_FFFF])
            .unwrap(),
        Outcome::ReturnWide(0)
    );
    assert_eq!(
        vm.call_instance(p, "markSupported", "()Z", &[p]).unwrap(),
        Outcome::ReturnInt(0)
    );
    vm.call_instance(p, "mark", "(I)V", &[p, 10]).unwrap();
    assert!(matches!(
        vm.call_instance(p, "reset", "()V", &[p]).unwrap_err(),
        VmError::Io(_)
    ));
    assert!(matches!(
        vm.call_instance(p, "read", "([BII)I", &[p, buf, 6, 4])
            .unwrap_err(),
        VmError::ArrayIndexOutOfBounds { .. }
    ));
    assert_eq!(
        vm.call_instance(p, "read", "([BII)I", &[p, 0, 0, 1])
            .unwrap_err(),
        VmError::NullPointer { pc: 0 }
    );
    vm.call_instance(p, "close", "()V", &[p]).unwrap();
    assert!(matches!(
        vm.call_instance(p, "read", "()I", &[p]).unwrap_err(),
        VmError::Io(_)
    ));

    // unread(byte[],off,len) ordering + overflow with capacity 8.
    let inner2 = bais(&mut vm, b"12");
    let p2 = vm.alloc_object("Ljava/io/PushbackInputStream;").unwrap();
    vm.call_instance(p2, "<init>", "(Ljava/io/InputStream;I)V", &[p2, inner2, 8])
        .unwrap();
    let xyz = byte_array(&mut vm, b"aXYZb");
    vm.call_instance(p2, "unread", "([BII)V", &[p2, xyz, 1, 3])
        .unwrap();
    let mut got = Vec::new();
    loop {
        match vm.call_instance(p2, "read", "()I", &[p2]).unwrap() {
            Outcome::ReturnInt(-1) => break,
            Outcome::ReturnInt(b) => got.push(b as u8),
            other => panic!("read: {other:?}"),
        }
    }
    assert_eq!(got, b"XYZ12".to_vec());
    // Constructor size validation and null-inner tolerance.
    let bad = vm.alloc_object("Ljava/io/PushbackInputStream;").unwrap();
    let some_in = bais(&mut vm, b"z");
    assert!(matches!(
        vm.call_instance(
            bad,
            "<init>",
            "(Ljava/io/InputStream;I)V",
            &[bad, some_in, 0]
        )
        .unwrap_err(),
        VmError::IllegalArgument(_)
    ));
    let pn = vm.alloc_object("Ljava/io/PushbackInputStream;").unwrap();
    vm.call_instance(pn, "<init>", "(Ljava/io/InputStream;)V", &[pn, 0])
        .unwrap();
    assert!(matches!(
        vm.call_instance(pn, "read", "()I", &[pn]).unwrap_err(),
        VmError::Io(_)
    ));

    // PushbackReader over a StringReader, default capacity 1.
    let sr_text = vm.alloc_string("hello");
    let sr = vm.alloc_object("Ljava/io/StringReader;").unwrap();
    vm.call_instance(sr, "<init>", "(Ljava/lang/String;)V", &[sr, sr_text])
        .unwrap();
    let pr = vm.alloc_object("Ljava/io/PushbackReader;").unwrap();
    vm.call_instance(pr, "<init>", "(Ljava/io/Reader;)V", &[pr, sr])
        .unwrap();
    assert_eq!(
        vm.call_instance(pr, "ready", "()Z", &[pr]).unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(pr, "read", "()I", &[pr]).unwrap(),
        Outcome::ReturnInt(b'h' as i32)
    );
    vm.call_instance(pr, "unread", "(I)V", &[pr, b'h' as u32])
        .unwrap();
    assert_eq!(
        vm.call_instance(pr, "read", "()I", &[pr]).unwrap(),
        Outcome::ReturnInt(b'h' as i32)
    );
    let xy = vm.alloc_array("[C", 2).unwrap();
    vm.array_set_at(xy, 0, b'X' as u64).unwrap();
    vm.array_set_at(xy, 1, b'Y' as u64).unwrap();
    assert!(matches!(
        vm.call_instance(pr, "unread", "([C)V", &[pr, xy])
            .unwrap_err(),
        VmError::Io(_)
    ));
    let dst = vm.alloc_array("[C", 8).unwrap();
    assert_eq!(
        vm.call_instance(pr, "read", "([CII)I", &[pr, dst, 0, 3])
            .unwrap(),
        Outcome::ReturnInt(3)
    );
    let got: Vec<u16> = (0..3)
        .map(|i| vm.array_get_at(dst, i).unwrap() as u16)
        .collect();
    assert_eq!(got, vec![b'e' as u16, b'l' as u16, b'l' as u16]);
    assert!(matches!(
        vm.call_instance(pr, "skip", "(J)J", &[pr, 0xFFFF_FFFF, 0xFFFF_FFFF])
            .unwrap_err(),
        VmError::IllegalArgument(_)
    ));
    assert_eq!(
        vm.call_instance(pr, "skip", "(J)J", &[pr, 1, 0]).unwrap(),
        Outcome::ReturnWide(1)
    );
    assert_eq!(
        vm.call_instance(pr, "ready", "()Z", &[pr]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(pr, "read", "()I", &[pr]).unwrap(),
        Outcome::ReturnInt(-1)
    );
    assert_eq!(
        vm.call_instance(pr, "markSupported", "()Z", &[pr]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert!(matches!(
        vm.call_instance(pr, "reset", "()V", &[pr]).unwrap_err(),
        VmError::Io(_)
    ));
    vm.call_instance(pr, "close", "()V", &[pr]).unwrap();
    assert!(matches!(
        vm.call_instance(pr, "read", "()I", &[pr]).unwrap_err(),
        VmError::Io(_)
    ));
    assert!(matches!(
        vm.call_instance(pr, "ready", "()Z", &[pr]).unwrap_err(),
        VmError::Io(_)
    ));

    // unread(char[]) ordering with capacity 4.
    let sr2_text = vm.alloc_string("12");
    let sr2 = vm.alloc_object("Ljava/io/StringReader;").unwrap();
    vm.call_instance(sr2, "<init>", "(Ljava/lang/String;)V", &[sr2, sr2_text])
        .unwrap();
    let pr2 = vm.alloc_object("Ljava/io/PushbackReader;").unwrap();
    vm.call_instance(pr2, "<init>", "(Ljava/io/Reader;I)V", &[pr2, sr2, 4])
        .unwrap();
    vm.call_instance(pr2, "unread", "([C)V", &[pr2, xy])
        .unwrap();
    let mut got = Vec::new();
    loop {
        match vm.call_instance(pr2, "read", "()I", &[pr2]).unwrap() {
            Outcome::ReturnInt(-1) => break,
            Outcome::ReturnInt(c) => got.push(c as u16),
            other => panic!("read: {other:?}"),
        }
    }
    assert_eq!(
        got,
        vec![b'X' as u16, b'Y' as u16, b'1' as u16, b'2' as u16]
    );

    // Regression: single-char read()I dispatch in StringReader /
    // InputStreamReader / BufferedReader (sig "()I", not "()").
    let sr3_text = vm.alloc_string("hi");
    let sr3 = vm.alloc_object("Ljava/io/StringReader;").unwrap();
    vm.call_instance(sr3, "<init>", "(Ljava/lang/String;)V", &[sr3, sr3_text])
        .unwrap();
    assert_eq!(
        vm.call_instance(sr3, "read", "()I", &[sr3]).unwrap(),
        Outcome::ReturnInt(b'h' as i32)
    );
    let bais3 = bais(&mut vm, b"xy");
    let isr = vm.alloc_object("Ljava/io/InputStreamReader;").unwrap();
    vm.call_instance(isr, "<init>", "(Ljava/io/InputStream;)V", &[isr, bais3])
        .unwrap();
    assert_eq!(
        vm.call_instance(isr, "read", "()I", &[isr]).unwrap(),
        Outcome::ReturnInt(b'x' as i32)
    );
    let sr4_text = vm.alloc_string("line1\nline2");
    let sr4 = vm.alloc_object("Ljava/io/StringReader;").unwrap();
    vm.call_instance(sr4, "<init>", "(Ljava/lang/String;)V", &[sr4, sr4_text])
        .unwrap();
    let br = vm.alloc_object("Ljava/io/BufferedReader;").unwrap();
    vm.call_instance(br, "<init>", "(Ljava/io/Reader;)V", &[br, sr4])
        .unwrap();
    assert_eq!(
        vm.call_instance(br, "read", "()I", &[br]).unwrap(),
        Outcome::ReturnInt(b'l' as i32)
    );
    let line = vm
        .call_instance(br, "readLine", "()Ljava/lang/String;", &[br])
        .unwrap();
    assert_eq!(expect_string(&vm, line), "ine1");
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_bytes_last_index_of_buffer_variants() {
    let (_dex, mut vm) = load();
    let s = vm.alloc_string("héllo");

    let bytes_h = expect_handle(vm.call_instance(s, "getBytes", "()[B", &[s]).unwrap());
    let got: Vec<u8> = (0..6)
        .map(|i| vm.array_get_at(bytes_h, i).unwrap() as u8)
        .collect();
    assert_eq!(got, "héllo".as_bytes());

    // String([BII) decodes a slice back to a Rust string.
    let slice = vm.alloc_object("Ljava/lang/String;").unwrap();
    vm.call_instance(slice, "<init>", "([BII)V", &[slice, bytes_h, 1, 4])
        .unwrap();
    assert_eq!(vm.string_value(slice), Some("éll"));

    // lastIndexOf overloads (String, char+fromIndex, String+fromIndex).
    let l_h = vm.alloc_string("l");
    let ll_h = vm.alloc_string("ll");
    assert_eq!(
        vm.call_instance(s, "lastIndexOf", "(Ljava/lang/String;)I", &[s, l_h])
            .unwrap(),
        Outcome::ReturnInt(3)
    );
    assert_eq!(
        vm.call_instance(s, "lastIndexOf", "(CI)I", &[s, 'l' as u32, 2])
            .unwrap(),
        Outcome::ReturnInt(2)
    );
    assert_eq!(
        vm.call_instance(s, "lastIndexOf", "(Ljava/lang/String;I)I", &[s, ll_h, 3])
            .unwrap(),
        Outcome::ReturnInt(2)
    );
    assert_eq!(
        vm.call_instance(s, "lastIndexOf", "(Ljava/lang/String;I)I", &[s, ll_h, 1])
            .unwrap(),
        Outcome::ReturnInt(-1)
    );

    // StringBuffer mirrors StringBuilder over the same backing kind.
    let buf = vm.alloc_object("Ljava/lang/StringBuffer;").unwrap();
    vm.call_instance(buf, "<init>", "()V", &[buf]).unwrap();
    let ab = vm.alloc_string("ab");
    vm.call_instance(
        buf,
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuffer;",
        &[buf, ab],
    )
    .unwrap();
    vm.call_instance(buf, "append", "(I)Ljava/lang/StringBuffer;", &[buf, 3])
        .unwrap();
    vm.call_instance(
        buf,
        "append",
        "(F)Ljava/lang/StringBuffer;",
        &[buf, 1.5f32.to_bits()],
    )
    .unwrap();
    vm.call_instance(buf, "append", "(J)Ljava/lang/StringBuffer;", &[buf, 9, 0])
        .unwrap();
    assert_eq!(
        vm.call_instance(buf, "length", "()I", &[buf]).unwrap(),
        Outcome::ReturnInt(7)
    );
    let out = vm
        .call_instance(buf, "toString", "()Ljava/lang/String;", &[buf])
        .unwrap();
    assert_eq!(expect_string(&vm, out), "ab31.59");

    // ByteArrayInputStream copies a byte[] and reads through InputStream.read.
    let src = vm.alloc_array("[B", 6).unwrap();
    for (i, b) in b"stream".iter().enumerate() {
        vm.array_set_at(src, i, *b as u64).unwrap();
    }
    let bais = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
    vm.call_instance(bais, "<init>", "([B)V", &[bais, src])
        .unwrap();
    let rbuf = vm.alloc_array("[B", 16).unwrap();
    assert_eq!(
        vm.call_instance(bais, "read", "([B)I", &[bais, rbuf])
            .unwrap(),
        Outcome::ReturnInt(6)
    );
    let got: Vec<u8> = (0..6)
        .map(|i| vm.array_get_at(rbuf, i).unwrap() as u8)
        .collect();
    assert_eq!(got, b"stream");
    assert_eq!(
        vm.call_instance(bais, "read", "([B)I", &[bais, rbuf])
            .unwrap(),
        Outcome::ReturnInt(-1)
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn arrays_sort_search_equals_tostring() {
    let (_dex, mut vm) = load();

    let a = int_array(&mut vm, &[5, 3, 9, 1]);
    vm.call_static_sig("Ljava/util/Arrays;", "sort", "([I)V", &[a])
        .unwrap();
    assert_eq!(elems_i32(&vm, a), [1, 3, 5, 9]);
    assert_eq!(
        vm.call_static_sig("Ljava/util/Arrays;", "binarySearch", "([I,I)I", &[a, 9])
            .unwrap(),
        Outcome::ReturnInt(3)
    );
    assert_eq!(
        vm.call_static_sig("Ljava/util/Arrays;", "binarySearch", "([I,I)I", &[a, 4])
            .unwrap(),
        Outcome::ReturnInt(-3)
    );
    let b = int_array(&mut vm, &[1, 3, 5, 9]);
    assert_eq!(
        vm.call_static_sig("Ljava/util/Arrays;", "equals", "([I[I)Z", &[a, b])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    let ts = vm
        .call_static_sig(
            "Ljava/util/Arrays;",
            "toString",
            "([I)Ljava/lang/String;",
            &[a],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, ts), "[1, 3, 5, 9]");

    // Float sort: NaN is greatest, -0.0 sorts before 0.0.
    let fa = vm.alloc_array("[F", 4).unwrap();
    for (i, f) in [f32::NAN, 2.5f32, -0.0f32, 0.0f32].iter().enumerate() {
        vm.array_set_at(fa, i, f.to_bits() as u64).unwrap();
    }
    vm.call_static_sig("Ljava/util/Arrays;", "sort", "([F)V", &[fa])
        .unwrap();
    let fts = vm
        .call_static_sig(
            "Ljava/util/Arrays;",
            "toString",
            "([F)Ljava/lang/String;",
            &[fa],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, fts), "[-0.0, 0.0, 2.5, NaN]");

    // Object[] sorting goes through String.compareTo.
    let oarr = vm.alloc_array("[Ljava/lang/Object;", 3).unwrap();
    for (i, w) in ["pear", "apple", "kiwi"].iter().enumerate() {
        let h = vm.alloc_string(w);
        vm.array_set_at(oarr, i, h as u64).unwrap();
    }
    vm.call_static_sig(
        "Ljava/util/Arrays;",
        "sort",
        "([Ljava/lang/Object;)V",
        &[oarr],
    )
    .unwrap();
    let word = |i: usize| {
        vm.string_value(vm.array_get_at(oarr, i).unwrap() as u32)
            .unwrap()
            .to_string()
    };
    assert_eq!(word(0), "apple");
    assert_eq!(word(1), "kiwi");
    assert_eq!(word(2), "pear");
    let key = vm.alloc_string("kiwi");
    assert_eq!(
        vm.call_static_sig(
            "Ljava/util/Arrays;",
            "binarySearch",
            "([Ljava/lang/Object;Ljava/lang/Object;)I",
            &[oarr, key],
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn monitor_reentrant_and_illegal_exit() {
    let (_dex, mut vm) = load();
    let o = vm.alloc_object("Ljava/lang/Object;").unwrap();

    // enter, enter, exit, exit, return 7.
    let prog = CodeItem {
        registers_size: 1,
        ins_size: 1,
        outs_size: 0,
        tries_size: 0,
        debug_info_off: 0,
        insns: vec![0x001d, 0x001d, 0x001e, 0x001e, 0x7012, 0x000f],
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: Vec::new(),
        debug_file: None,
    };
    assert_eq!(vm.execute_code(&prog, &[o]).unwrap(), Outcome::ReturnInt(7));

    // exit without enter -> Uncaught/IllegalMonitorStateException.
    let bad = CodeItem {
        registers_size: 1,
        ins_size: 1,
        outs_size: 0,
        tries_size: 0,
        debug_info_off: 0,
        insns: vec![0x001e, 0x000f],
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: Vec::new(),
        debug_file: None,
    };
    match vm.execute_code(&bad, &[o]).unwrap_err() {
        VmError::UncaughtException(h) => {
            assert_eq!(
                vm.object_class(h),
                Some("Ljava/lang/IllegalMonitorStateException;")
            );
        }
        other => panic!("expected uncaught IllegalMonitorState, got {other:?}"),
    };
    // catch-all handler converts the illegal exit into return 7.
    // 0: monitor-exit v0| 1: const/4 v0,#-1| 2: return v0;
    // 3: move-exception v0| 4: const/4 v0,#7| 5: return v0
    let caught = CodeItem {
        registers_size: 1,
        ins_size: 1,
        outs_size: 0,
        tries_size: 1,
        debug_info_off: 0,
        insns: vec![0x001e, 0xf012, 0x000f, 0x000d, 0x7012, 0x000f],
        tries: vec![TryItem {
            start_addr: 0,
            insn_count: 1,
            handler_off: 0,
        }],
        handlers: vec![CatchHandler {
            offset: 0,
            entries: Vec::new(),
            catch_all: Some(3),
        }],
        line_table: Vec::new(),
        debug_file: None,
    };
    assert_eq!(
        vm.execute_code(&caught, &[o]).unwrap(),
        Outcome::ReturnInt(7)
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn executes_real_sparseintarray_rectf_textutils() {
    let (_dex, mut vm) = load();

    // SparseIntArray: real constructor/put/get/size over int[] storage.
    let sia = vm.alloc_object("Landroid/util/SparseIntArray;").unwrap();
    assert_eq!(
        vm.call_instance(sia, "<init>", "()V", &[sia]).unwrap(),
        Outcome::ReturnVoid
    );
    vm.call_instance(sia, "put", "(II)V", &[sia, 7, 70])
        .unwrap();
    vm.call_instance(sia, "put", "(II)V", &[sia, 3, 30])
        .unwrap();
    assert_eq!(
        vm.call_instance(sia, "get", "(I)I", &[sia, 7]).unwrap(),
        Outcome::ReturnInt(70)
    );
    assert_eq!(
        vm.call_instance(sia, "get", "(I)I", &[sia, 99]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(sia, "size", "()I", &[sia]).unwrap(),
        Outcome::ReturnInt(2)
    );
    vm.call_instance(sia, "put", "(II)V", &[sia, 7, 71])
        .unwrap();
    assert_eq!(
        vm.call_instance(sia, "get", "(I)I", &[sia, 7]).unwrap(),
        Outcome::ReturnInt(71)
    );
    assert_eq!(
        vm.call_instance(sia, "size", "()I", &[sia]).unwrap(),
        Outcome::ReturnInt(2)
    );

    // RectF._init_(FFFF) + toString via StringBuilder.append(F).
    let rf = vm.alloc_object("Landroid/graphics/RectF;").unwrap();
    assert_eq!(
        vm.call_instance(
            rf,
            "<init>",
            "(FFFF)V",
            &[
                rf,
                1.5f32.to_bits(),
                (-2.0f32).to_bits(),
                3.25f32.to_bits(),
                4.0f32.to_bits(),
            ],
        )
        .unwrap(),
        Outcome::ReturnVoid
    );
    let out = vm
        .call_instance(rf, "toString", "()Ljava/lang/String;", &[rf])
        .unwrap();
    assert_eq!(expect_string(&vm, out), "RectF(1.5, -2.0, 3.25, 4.0)");

    // TextUtils.join over a bootstrap ArrayList (Iterable overload).
    let delim = vm.alloc_string("-");
    let list = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
    vm.call_instance(list, "<init>", "()V", &[list]).unwrap();
    for w in ["alpha", "beta", "gamma"] {
        let h = vm.alloc_string(w);
        vm.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, h])
            .unwrap();
    }
    let joined = vm
        .call_static_sig(
            "Landroid/text/TextUtils;",
            "join",
            "(Ljava/lang/CharSequence;Ljava/lang/Iterable;)Ljava/lang/String;",
            &[delim, list],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, joined), "alpha-beta-gamma");

    // TextUtils.join over Object[].
    let arr = vm.alloc_array("[Ljava/lang/Object;", 2).unwrap();
    let one = vm.alloc_string("one");
    let two = vm.alloc_string("two");
    vm.array_set_at(arr, 0, one as u64).unwrap();
    vm.array_set_at(arr, 1, two as u64).unwrap();
    let joined2 = vm
        .call_static_sig(
            "Landroid/text/TextUtils;",
            "join",
            "(Ljava/lang/CharSequence;[Ljava/lang/Object;)Ljava/lang/String;",
            &[delim, arr],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, joined2), "one-two");

    // TextUtils.lastIndexOf(CharSequence,C,I) via Object.getClass + String.
    let hello = vm.alloc_string("héllo");
    assert_eq!(
        vm.call_static_sig(
            "Landroid/text/TextUtils;",
            "lastIndexOf",
            "(Ljava/lang/CharSequence;CI)I",
            &[hello, 'l' as u32, 2],
        )
        .unwrap(),
        Outcome::ReturnInt(2)
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn log_overlay_and_pointf_real_class() {
    let (_dex, mut vm) = load();

    // android.util.Log.d is real dex code calling the overlaid native
    // println| output lands in the VM output buffer.
    let tag = vm.alloc_string("MyTag");
    let msg = vm.alloc_string("hello log");
    let n = vm
        .call_static("Landroid/util/Log;", "d", &[tag, msg])
        .unwrap();
    assert!(matches!(n, Outcome::ReturnInt(v) if v > 0), "got {n:?}");
    assert!(
        vm.output().contains("D/MyTag: hello log\n"),
        "output: {:?}",
        vm.output()
    );
    let tag2 = vm.alloc_string("T");
    assert_eq!(
        vm.call_static_sig(
            "Landroid/util/Log;",
            "isLoggable",
            "(Ljava/lang/String;I)Z",
            &[tag2, 2],
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_static_sig(
            "Landroid/util/Log;",
            "isLoggable",
            "(Ljava/lang/String;I)Z",
            &[tag2, 3],
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );

    // PointF real class: constructor, length() through the overlaid
    // FloatMath.sqrt native, set/equals/negate over float fields.
    let pf = vm.alloc_object("Landroid/graphics/PointF;").unwrap();
    vm.call_instance(
        pf,
        "<init>",
        "(FF)V",
        &[pf, 3.0f32.to_bits(), 4.0f32.to_bits()],
    )
    .unwrap();
    assert_eq!(
        vm.call_instance(pf, "length", "()F", &[pf]).unwrap(),
        Outcome::ReturnInt(5.0f32.to_bits() as i32)
    );
    vm.call_instance(
        pf,
        "set",
        "(FF)V",
        &[pf, 1.0f32.to_bits(), 2.0f32.to_bits()],
    )
    .unwrap();
    assert_eq!(
        vm.call_instance(
            pf,
            "equals",
            "(FF)Z",
            &[pf, 1.0f32.to_bits(), 2.0f32.to_bits()],
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(
            pf,
            "equals",
            "(FF)Z",
            &[pf, 1.0f32.to_bits(), 3.0f32.to_bits()],
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    vm.call_instance(pf, "negate", "()V", &[pf]).unwrap();
    assert_eq!(
        vm.call_instance(
            pf,
            "equals",
            "(FF)Z",
            &[pf, (-1.0f32).to_bits(), (-2.0f32).to_bits()],
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );

    // TextUtils.equals(CharSequence, CharSequence): identity shortcut,
    // null handling, then Object.equals on the first argument.
    let eq_sig = concat!("(Ljava/lang/CharSequence;", "Ljava/lang/CharSequence;)Z");
    let a1 = vm.alloc_string("abc");
    let a2 = vm.alloc_string("abc");
    assert_eq!(
        vm.call_static_sig("Landroid/text/TextUtils;", "equals", eq_sig, &[a1, a2])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_static_sig("Landroid/text/TextUtils;", "equals", eq_sig, &[0, 0])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_static_sig("Landroid/text/TextUtils;", "equals", eq_sig, &[a1, 0])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
}
fn tm_new(vm: &mut Vm, sig: &str, extra: &[u32]) -> u32 {
    let m = vm.alloc_object("Ljava/util/TreeMap;").unwrap();
    let mut args = vec![m];
    args.extend_from_slice(extra);
    vm.call_instance(m, "<init>", sig, &args).unwrap();
    m
}
fn ts_new(vm: &mut Vm, sig: &str, extra: &[u32]) -> u32 {
    let s = vm.alloc_object("Ljava/util/TreeSet;").unwrap();
    let mut args = vec![s];
    args.extend_from_slice(extra);
    vm.call_instance(s, "<init>", sig, &args).unwrap();
    s
}
fn tm_put(vm: &mut Vm, m: u32, k: &str, v: &str) -> u32 {
    let kh = vm.alloc_string(k);
    let vh = vm.alloc_string(v);
    match vm
        .call_instance(
            m,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[m, kh, vh],
        )
        .unwrap()
    {
        Outcome::ReturnObject(old) => old,
        other => panic!("put: {other:?}"),
    }
}
fn tm_get_str(vm: &mut Vm, m: u32, k: &str) -> Option<String> {
    let kh = vm.alloc_string(k);
    match vm
        .call_instance(m, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[m, kh])
        .unwrap()
    {
        Outcome::ReturnObject(0) => None,
        Outcome::ReturnObject(h) => vm.string_value(h).map(|s| s.to_string()),
        other => panic!("get: {other:?}"),
    }
}
fn iter_strings(vm: &mut Vm, it: u32) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        let has = vm.call_instance(it, "hasNext", "()Z", &[it]).unwrap();
        if has != Outcome::ReturnInt(1) {
            break;
        }
        let n = vm
            .call_instance(it, "next", "()Ljava/lang/Object;", &[it])
            .unwrap();
        out.push(expect_string(vm, n));
    }
    out
}
fn tm_contains(vm: &mut Vm, m: u32, k: &str) -> i32 {
    let h = vm.alloc_string(k);
    bs_int(vm, m, "containsKey", "(Ljava/lang/Object;)Z", &[m, h])
}
fn ts_contains(vm: &mut Vm, s: u32, k: &str) -> i32 {
    let h = vm.alloc_string(k);
    bs_int(vm, s, "contains", "(Ljava/lang/Object;)Z", &[s, h])
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn treemap_basics() {
    let (_dex, mut vm) = load();
    let m = tm_new(&mut vm, "()V", &[]);
    assert_eq!(tm_put(&mut vm, m, "b", "2"), 0);
    assert_eq!(tm_put(&mut vm, m, "a", "1"), 0);
    assert_eq!(tm_put(&mut vm, m, "c", "3"), 0);
    let old = tm_put(&mut vm, m, "b", "B");
    assert_eq!(vm.string_value(old), Some("2"));
    assert_eq!(bs_int(&mut vm, m, "size", "()I", &[m]), 3);
    assert_eq!(bs_int(&mut vm, m, "isEmpty", "()Z", &[m]), 0);
    assert_eq!(tm_get_str(&mut vm, m, "b"), Some("B".to_string()));
    assert_eq!(tm_get_str(&mut vm, m, "z"), None);
    assert_eq!(
        inst_str(&mut vm, m, "firstKey", "()Ljava/lang/Object;", &[m]),
        "a"
    );
    assert_eq!(
        inst_str(&mut vm, m, "lastKey", "()Ljava/lang/Object;", &[m]),
        "c"
    );
    let h_a = vm.alloc_string("a");
    assert_eq!(
        bs_int(
            &mut vm,
            m,
            "containsKey",
            "(Ljava/lang/Object;)Z",
            &[m, h_a]
        ),
        1
    );
    let h_z = vm.alloc_string("z");
    assert_eq!(
        bs_int(
            &mut vm,
            m,
            "containsKey",
            "(Ljava/lang/Object;)Z",
            &[m, h_z]
        ),
        0
    );
    let val_b = vm.alloc_string("B");
    assert_eq!(
        bs_int(
            &mut vm,
            m,
            "containsValue",
            "(Ljava/lang/Object;)Z",
            &[m, val_b]
        ),
        1
    );
    assert_eq!(
        vm.call_instance(m, "comparator", "()Ljava/util/Comparator;", &[m])
            .unwrap(),
        Outcome::ReturnObject(0)
    );

    // keySet iteration is in sorted order.
    let ks = expect_handle(
        vm.call_instance(m, "keySet", "()Ljava/util/Set;", &[m])
            .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, ks, "size", "()I", &[ks]), 3);
    let it = expect_handle(
        vm.call_instance(ks, "iterator", "()Ljava/util/Iterator;", &[ks])
            .unwrap(),
    );
    assert_eq!(iter_strings(&mut vm, it), vec!["a", "b", "c"]);

    // entrySet iteration yields sorted Map.Entry objects.
    let es = expect_handle(
        vm.call_instance(m, "entrySet", "()Ljava/util/Set;", &[m])
            .unwrap(),
    );
    let it = expect_handle(
        vm.call_instance(es, "iterator", "()Ljava/util/Iterator;", &[es])
            .unwrap(),
    );
    let mut pairs: Vec<(String, String)> = Vec::new();
    while vm.call_instance(it, "hasNext", "()Z", &[it]).unwrap() == Outcome::ReturnInt(1) {
        let e = expect_handle(
            vm.call_instance(it, "next", "()Ljava/lang/Object;", &[it])
                .unwrap(),
        );
        let k_out = vm
            .call_instance(e, "getKey", "()Ljava/lang/Object;", &[e])
            .unwrap();
        let k = expect_string(&vm, k_out);
        let v_out = vm
            .call_instance(e, "getValue", "()Ljava/lang/Object;", &[e])
            .unwrap();
        let v = expect_string(&vm, v_out);
        pairs.push((k, v));
    }
    assert_eq!(
        pairs,
        vec![
            ("a".to_string(), "1".to_string()),
            ("b".to_string(), "B".to_string()),
            ("c".to_string(), "3".to_string())
        ]
    );

    // remove returns the old value.
    let kh = vm.alloc_string("b");
    let removed = vm
        .call_instance(
            m,
            "remove",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[m, kh],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, removed), "B");
    assert_eq!(bs_int(&mut vm, m, "size", "()I", &[m]), 2);
    assert_eq!(tm_get_str(&mut vm, m, "b"), None);

    // Range views are sorted snapshots over [from, to).
    let r = tm_new(&mut vm, "()V", &[]);
    for (k, v) in [("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")] {
        tm_put(&mut vm, r, k, v);
    }
    let (sub_from, sub_to) = (vm.alloc_string("b"), vm.alloc_string("d"));
    let sub = expect_handle(
        vm.call_instance(
            r,
            "subMap",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/SortedMap;",
            &[r, sub_from, sub_to],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, sub, "size", "()I", &[sub]), 2);
    assert_eq!(
        inst_str(&mut vm, sub, "firstKey", "()Ljava/lang/Object;", &[sub]),
        "b"
    );
    assert_eq!(
        inst_str(&mut vm, sub, "lastKey", "()Ljava/lang/Object;", &[sub]),
        "c"
    );
    let head_bound = vm.alloc_string("b");
    let head = expect_handle(
        vm.call_instance(
            r,
            "headMap",
            "(Ljava/lang/Object;)Ljava/util/SortedMap;",
            &[r, head_bound],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, head, "size", "()I", &[head]), 1);
    let tail_bound = vm.alloc_string("c");
    let tail = expect_handle(
        vm.call_instance(
            r,
            "tailMap",
            "(Ljava/lang/Object;)Ljava/util/SortedMap;",
            &[r, tail_bound],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, tail, "size", "()I", &[tail]), 2);
    let (sub_from2, sub_to2) = (vm.alloc_string("d"), vm.alloc_string("b"));
    let err = vm
        .call_instance(
            r,
            "subMap",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/SortedMap;",
            &[r, sub_from2, sub_to2],
        )
        .unwrap_err();
    assert!(matches!(err, VmError::IllegalArgument(_)), "{err:?}");

    // clone is independent| equals/hashCode follow AbstractMap.
    let clone = expect_handle(
        vm.call_instance(r, "clone", "()Ljava/lang/Object;", &[r])
            .unwrap(),
    );
    assert_eq!(
        bs_int(
            &mut vm,
            clone,
            "equals",
            "(Ljava/lang/Object;)Z",
            &[clone, r]
        ),
        1
    );
    assert_eq!(
        bs_int(&mut vm, clone, "hashCode", "()I", &[clone]),
        bs_int(&mut vm, r, "hashCode", "()I", &[r])
    );
    tm_put(&mut vm, clone, "z", "26");
    assert_eq!(tm_contains(&mut vm, r, "z"), 0);
    assert_eq!(
        bs_int(
            &mut vm,
            clone,
            "equals",
            "(Ljava/lang/Object;)Z",
            &[clone, r]
        ),
        0
    );
    assert_eq!(
        bs_int(&mut vm, r, "equals", "(Ljava/lang/Object;)Z", &[r, 0]),
        0
    );
    let s = vm.alloc_string("x");
    assert_eq!(
        bs_int(&mut vm, r, "equals", "(Ljava/lang/Object;)Z", &[r, s]),
        0
    );
    let empty_hm = tm_new(&mut vm, "()V", &[]);
    assert_eq!(bs_int(&mut vm, empty_hm, "hashCode", "()I", &[empty_hm]), 0);

    // Empty-map first/last raise NoSuchElementException.
    let empty = tm_new(&mut vm, "()V", &[]);
    let f = empty;
    let err = vm
        .call_instance(f, "firstKey", "()Ljava/lang/Object;", &[f])
        .unwrap_err();
    assert!(matches!(err, VmError::NoSuchElement), "{err:?}");
    let err = vm
        .call_instance(f, "lastKey", "()Ljava/lang/Object;", &[f])
        .unwrap_err();
    assert!(matches!(err, VmError::NoSuchElement), "{err:?}");
    assert_eq!(tm_get_str(&mut vm, empty, "a"), None);

    // putAll and the (Map) ctor sort the source entries.
    let hm = vm.alloc_object("Ljava/util/HashMap;").unwrap();
    vm.call_instance(hm, "<init>", "()V", &[hm]).unwrap();
    for (k, v) in [("y", "25"), ("x", "24")] {
        let (kh, vh) = (vm.alloc_string(k), vm.alloc_string(v));
        vm.call_instance(
            hm,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[hm, kh, vh],
        )
        .unwrap();
    }
    let from_map = tm_new(&mut vm, "(Ljava/util/Map;)V", &[hm]);
    assert_eq!(
        inst_str(
            &mut vm,
            from_map,
            "firstKey",
            "()Ljava/lang/Object;",
            &[from_map]
        ),
        "x"
    );
    let dest = tm_new(&mut vm, "()V", &[]);
    tm_put(&mut vm, dest, "x", "0");
    vm.call_instance(dest, "putAll", "(Ljava/util/Map;)V", &[dest, hm])
        .unwrap();
    assert_eq!(tm_get_str(&mut vm, dest, "x"), Some("24".to_string()));
    assert_eq!(bs_int(&mut vm, dest, "size", "()I", &[dest]), 2);

    // Boxed integer keys order numerically via Comparable.
    let im = tm_new(&mut vm, "()V", &[]);
    let mut vh200 = 0;
    for n in [10i32, 2, 33] {
        let kh = boxed_int(&mut vm, n);
        let vh = boxed_int(&mut vm, n * 100);
        if n == 2 {
            vh200 = vh;
        }
        vm.call_instance(
            im,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[im, kh, vh],
        )
        .unwrap();
    }
    let two = boxed_int(&mut vm, 2);
    assert_eq!(
        vm.call_instance(
            im,
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[im, two]
        )
        .unwrap(),
        Outcome::ReturnObject(vh200)
    );

    // Incompatible key types raise ClassCastException| null searches on a
    // non-empty natural map raise NullPointerException.
    let i5 = boxed_int(&mut vm, 5);
    let err = vm
        .call_instance(r, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[r, i5])
        .unwrap_err();
    assert!(matches!(err, VmError::ClassCast(_)), "{err:?}");
    let err = vm
        .call_instance(r, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[r, 0])
        .unwrap_err();
    assert!(matches!(err, VmError::NullPointer { .. }), "{err:?}");

    // Reverse-order comparator via Collections.reverseOrder().
    let rc = expect_handle(
        vm.call_static_sig(
            "Ljava/util/Collections;",
            "reverseOrder",
            "()Ljava/util/Comparator;",
            &[],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.object_class(rc),
        Some("Ljava/util/Collections$ReverseComparator;")
    );
    let rev = tm_new(&mut vm, "(Ljava/util/Comparator;)V", &[rc]);
    for (k, v) in [("a", "1"), ("c", "3"), ("b", "2")] {
        tm_put(&mut vm, rev, k, v);
    }
    assert_eq!(
        inst_str(&mut vm, rev, "firstKey", "()Ljava/lang/Object;", &[rev]),
        "c"
    );
    assert_eq!(
        inst_str(&mut vm, rev, "lastKey", "()Ljava/lang/Object;", &[rev]),
        "a"
    );
    assert_eq!(
        vm.call_instance(rev, "comparator", "()Ljava/util/Comparator;", &[rev])
            .unwrap(),
        Outcome::ReturnObject(rc)
    );

    // clear/size/isEmpty.
    vm.call_instance(rev, "clear", "()V", &[rev]).unwrap();
    assert_eq!(bs_int(&mut vm, rev, "isEmpty", "()Z", &[rev]), 1);
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn treeset_basics() {
    let (_dex, mut vm) = load();
    let s = ts_new(&mut vm, "()V", &[]);
    let add = |vm: &mut Vm, set: u32, v: &str| {
        let h = vm.alloc_string(v);
        bs_int(vm, set, "add", "(Ljava/lang/Object;)Z", &[set, h])
    };
    assert_eq!(add(&mut vm, s, "b"), 1);
    assert_eq!(add(&mut vm, s, "a"), 1);
    assert_eq!(add(&mut vm, s, "b"), 0); // dedup by compareTo, not identity
    assert_eq!(add(&mut vm, s, "c"), 1);
    assert_eq!(bs_int(&mut vm, s, "size", "()I", &[s]), 3);
    assert_eq!(
        inst_str(&mut vm, s, "first", "()Ljava/lang/Object;", &[s]),
        "a"
    );
    assert_eq!(
        inst_str(&mut vm, s, "last", "()Ljava/lang/Object;", &[s]),
        "c"
    );
    let h_b = vm.alloc_string("b");
    assert_eq!(
        bs_int(&mut vm, s, "contains", "(Ljava/lang/Object;)Z", &[s, h_b]),
        1
    );
    let h_z = vm.alloc_string("z");
    assert_eq!(
        bs_int(&mut vm, s, "contains", "(Ljava/lang/Object;)Z", &[s, h_z]),
        0
    );

    let it = expect_handle(
        vm.call_instance(s, "iterator", "()Ljava/util/Iterator;", &[s])
            .unwrap(),
    );
    assert_eq!(iter_strings(&mut vm, it), vec!["a", "b", "c"]);

    // Iterator.remove writes through via the parent set.
    let it = expect_handle(
        vm.call_instance(s, "iterator", "()Ljava/util/Iterator;", &[s])
            .unwrap(),
    );
    let first = vm
        .call_instance(it, "next", "()Ljava/lang/Object;", &[it])
        .unwrap();
    assert_eq!(expect_string(&vm, first), "a");
    vm.call_instance(it, "remove", "()V", &[it]).unwrap();
    let h_a = vm.alloc_string("a");
    assert_eq!(
        bs_int(&mut vm, s, "contains", "(Ljava/lang/Object;)Z", &[s, h_a]),
        0
    );
    assert_eq!(bs_int(&mut vm, s, "size", "()I", &[s]), 2);
    // remove before next raises IllegalStateException.
    let it2 = expect_handle(
        vm.call_instance(s, "iterator", "()Ljava/util/Iterator;", &[s])
            .unwrap(),
    );
    let err = vm.call_instance(it2, "remove", "()V", &[it2]).unwrap_err();
    assert!(matches!(err, VmError::IllegalState(_)), "{err:?}");

    let b_bound = vm.alloc_string("b");
    assert_eq!(
        bs_int(&mut vm, s, "remove", "(Ljava/lang/Object;)Z", &[s, b_bound]),
        1
    );
    assert_eq!(
        bs_int(&mut vm, s, "remove", "(Ljava/lang/Object;)Z", &[s, b_bound]),
        0
    );

    // Range views.
    let t = ts_new(&mut vm, "()V", &[]);
    for v in ["a", "b", "c", "d"] {
        add(&mut vm, t, v);
    }
    let head_bound = vm.alloc_string("c");
    let head = expect_handle(
        vm.call_instance(
            t,
            "headSet",
            "(Ljava/lang/Object;)Ljava/util/SortedSet;",
            &[t, head_bound],
        )
        .unwrap(),
    );
    let it = expect_handle(
        vm.call_instance(head, "iterator", "()Ljava/util/Iterator;", &[head])
            .unwrap(),
    );
    assert_eq!(iter_strings(&mut vm, it), vec!["a", "b"]);
    let tail_bound = vm.alloc_string("c");
    let tail = expect_handle(
        vm.call_instance(
            t,
            "tailSet",
            "(Ljava/lang/Object;)Ljava/util/SortedSet;",
            &[t, tail_bound],
        )
        .unwrap(),
    );
    let it = expect_handle(
        vm.call_instance(tail, "iterator", "()Ljava/util/Iterator;", &[tail])
            .unwrap(),
    );
    assert_eq!(iter_strings(&mut vm, it), vec!["c", "d"]);
    let (sub_from, sub_to) = (vm.alloc_string("b"), vm.alloc_string("d"));
    let sub = expect_handle(
        vm.call_instance(
            t,
            "subSet",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/SortedSet;",
            &[t, sub_from, sub_to],
        )
        .unwrap(),
    );
    let it = expect_handle(
        vm.call_instance(sub, "iterator", "()Ljava/util/Iterator;", &[sub])
            .unwrap(),
    );
    assert_eq!(iter_strings(&mut vm, it), vec!["b", "c"]);
    let (sub_from2, sub_to2) = (vm.alloc_string("d"), vm.alloc_string("b"));
    let err = vm
        .call_instance(
            t,
            "subSet",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/SortedSet;",
            &[t, sub_from2, sub_to2],
        )
        .unwrap_err();
    assert!(matches!(err, VmError::IllegalArgument(_)), "{err:?}");

    // clone/equals/hashCode (AbstractSet sum of element hash codes).
    let clone = expect_handle(
        vm.call_instance(t, "clone", "()Ljava/lang/Object;", &[t])
            .unwrap(),
    );
    assert_eq!(
        bs_int(
            &mut vm,
            clone,
            "equals",
            "(Ljava/lang/Object;)Z",
            &[clone, t]
        ),
        1
    );
    assert_eq!(
        bs_int(&mut vm, clone, "hashCode", "()I", &[clone]),
        bs_int(&mut vm, t, "hashCode", "()I", &[t])
    );
    add(&mut vm, clone, "z");
    assert_eq!(ts_contains(&mut vm, t, "z"), 0);
    assert_eq!(
        bs_int(
            &mut vm,
            clone,
            "equals",
            "(Ljava/lang/Object;)Z",
            &[clone, t]
        ),
        0
    );

    // Empty first/last raise NoSuchElementException.
    let empty = ts_new(&mut vm, "()V", &[]);
    let e = empty;
    let err = vm
        .call_instance(e, "first", "()Ljava/lang/Object;", &[e])
        .unwrap_err();
    assert!(matches!(err, VmError::NoSuchElement), "{err:?}");
    assert_eq!(
        bs_int(
            &mut vm,
            empty,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[empty, 0]
        ),
        0
    );

    // (Collection) ctor and addAll from an ArrayList.
    let list = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
    vm.call_instance(list, "<init>", "()V", &[list]).unwrap();
    for v in ["m", "a", "m"] {
        let h = vm.alloc_string(v);
        vm.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, h])
            .unwrap();
    }
    let from_coll = ts_new(&mut vm, "(Ljava/util/Collection;)V", &[list]);
    assert_eq!(bs_int(&mut vm, from_coll, "size", "()I", &[from_coll]), 2);
    assert_eq!(
        inst_str(
            &mut vm,
            from_coll,
            "first",
            "()Ljava/lang/Object;",
            &[from_coll]
        ),
        "a"
    );
    let dest = ts_new(&mut vm, "()V", &[]);
    assert_eq!(
        bs_int(
            &mut vm,
            dest,
            "addAll",
            "(Ljava/util/Collection;)Z",
            &[dest, list]
        ),
        1
    );
    assert_eq!(
        bs_int(
            &mut vm,
            dest,
            "addAll",
            "(Ljava/util/Collection;)Z",
            &[dest, list]
        ),
        0
    );

    // Reverse-order comparator.
    let rc = expect_handle(
        vm.call_static_sig(
            "Ljava/util/Collections;",
            "reverseOrder",
            "()Ljava/util/Comparator;",
            &[],
        )
        .unwrap(),
    );
    let rev = ts_new(&mut vm, "(Ljava/util/Comparator;)V", &[rc]);
    for v in ["a", "b", "c"] {
        add(&mut vm, rev, v);
    }
    assert_eq!(
        inst_str(&mut vm, rev, "first", "()Ljava/lang/Object;", &[rev]),
        "c"
    );
    assert_eq!(
        vm.call_instance(rev, "comparator", "()Ljava/util/Comparator;", &[rev])
            .unwrap(),
        Outcome::ReturnObject(rc)
    );
    let it = expect_handle(
        vm.call_instance(rev, "iterator", "()Ljava/util/Iterator;", &[rev])
            .unwrap(),
    );
    assert_eq!(iter_strings(&mut vm, it), vec!["c", "b", "a"]);

    // Incompatible element type raises ClassCastException.
    let i5 = boxed_int(&mut vm, 5);
    let err = vm
        .call_instance(t, "add", "(Ljava/lang/Object;)Z", &[t, i5])
        .unwrap_err();
    assert!(matches!(err, VmError::ClassCast(_)), "{err:?}");
}

const MODE: &str = "Landroid/graphics/PorterDuff$Mode;";

fn mode_const(vm: &mut Vm, name: &str) -> u32 {
    let _probe = vm.alloc_object(MODE).unwrap();
    let h = vm.get_static(MODE, name, MODE);
    assert_ne!(h, 0, "constant {name}");
    h
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn enumset_enummap_basics() {
    let (_dex, mut vm) = load();
    let clear = mode_const(&mut vm, "CLEAR");
    let src = mode_const(&mut vm, "SRC");
    let dst_over = mode_const(&mut vm, "DST_OVER");
    let src_over = mode_const(&mut vm, "SRC_OVER");
    let screen = mode_const(&mut vm, "SCREEN");
    let mode_class = expect_handle(
        vm.call_instance(clear, "getClass", "()Ljava/lang/Class;", &[clear])
            .unwrap(),
    );
    assert_eq!(
        bs_int(&mut vm, mode_class, "isEnum", "()Z", &[mode_class]),
        1
    );
    let consts = expect_handle(
        vm.call_instance(
            mode_class,
            "getEnumConstants",
            "()[Ljava/lang/Object;",
            &[mode_class],
        )
        .unwrap(),
    );
    assert_eq!(vm.array_len(consts), Some(16));
    assert_eq!(vm.array_get_at(consts, 0).unwrap(), clear as u64);
    assert_eq!(vm.array_get_at(consts, 3).unwrap(), src_over as u64);
    assert_eq!(vm.array_get_at(consts, 15).unwrap(), screen as u64);
    let str_h = vm.alloc_string("x");
    let str_class = expect_handle(
        vm.call_instance(str_h, "getClass", "()Ljava/lang/Class;", &[str_h])
            .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, str_class, "isEnum", "()Z", &[str_class]), 0);
    assert_eq!(
        vm.call_instance(
            str_class,
            "getEnumConstants",
            "()[Ljava/lang/Object;",
            &[str_class]
        )
        .unwrap(),
        Outcome::ReturnObject(0)
    );

    let none = expect_handle(
        vm.call_static_sig(
            "Ljava/util/EnumSet;",
            "noneOf",
            "(Ljava/lang/Class;)Ljava/util/EnumSet;",
            &[mode_class],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, none, "size", "()I", &[none]), 0);
    assert_eq!(bs_int(&mut vm, none, "isEmpty", "()Z", &[none]), 1);
    assert_eq!(
        bs_int(
            &mut vm,
            none,
            "add",
            "(Ljava/lang/Object;)Z",
            &[none, src_over]
        ),
        1
    );
    assert_eq!(
        bs_int(
            &mut vm,
            none,
            "add",
            "(Ljava/lang/Object;)Z",
            &[none, clear]
        ),
        1
    );
    assert_eq!(
        bs_int(
            &mut vm,
            none,
            "add",
            "(Ljava/lang/Object;)Z",
            &[none, src_over]
        ),
        0
    );
    assert_eq!(bs_int(&mut vm, none, "size", "()I", &[none]), 2);
    assert_eq!(
        bs_int(
            &mut vm,
            none,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[none, dst_over]
        ),
        0
    );
    assert_eq!(
        bs_int(
            &mut vm,
            none,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[none, 0]
        ),
        0
    );
    assert_eq!(
        bs_int(
            &mut vm,
            none,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[none, str_h]
        ),
        0
    );
    let it = expect_handle(
        vm.call_instance(none, "iterator", "()Ljava/util/Iterator;", &[none])
            .unwrap(),
    );
    let names: Vec<String> = {
        let mut v = Vec::new();
        while vm.call_instance(it, "hasNext", "()Z", &[it]).unwrap() == Outcome::ReturnInt(1) {
            let e = expect_handle(
                vm.call_instance(it, "next", "()Ljava/lang/Object;", &[it])
                    .unwrap(),
            );
            let n = vm
                .call_instance(e, "name", "()Ljava/lang/String;", &[e])
                .unwrap();
            v.push(expect_string(&vm, n));
        }
        v
    };
    assert_eq!(names, vec!["CLEAR", "SRC_OVER"]);
    let err = vm
        .call_instance(none, "add", "(Ljava/lang/Object;)Z", &[none, 0])
        .unwrap_err();
    assert!(matches!(err, VmError::NullPointer { .. }), "{err:?}");
    let err = vm
        .call_instance(none, "add", "(Ljava/lang/Object;)Z", &[none, str_h])
        .unwrap_err();
    assert!(matches!(err, VmError::ClassCast(_)), "{err:?}");
    assert_eq!(
        bs_int(
            &mut vm,
            none,
            "remove",
            "(Ljava/lang/Object;)Z",
            &[none, clear]
        ),
        1
    );
    assert_eq!(
        bs_int(
            &mut vm,
            none,
            "remove",
            "(Ljava/lang/Object;)Z",
            &[none, clear]
        ),
        0
    );
    vm.call_instance(none, "clear", "()V", &[none]).unwrap();
    assert_eq!(bs_int(&mut vm, none, "isEmpty", "()Z", &[none]), 1);

    // noneOf on a non-enum class raises ClassCastException.
    let err = vm
        .call_static_sig(
            "Ljava/util/EnumSet;",
            "noneOf",
            "(Ljava/lang/Class;)Ljava/util/EnumSet;",
            &[str_class],
        )
        .unwrap_err();
    assert!(matches!(err, VmError::ClassCast(_)), "{err:?}");

    // allOf / of(...) / range / complementOf / copyOf.
    let all = expect_handle(
        vm.call_static_sig(
            "Ljava/util/EnumSet;",
            "allOf",
            "(Ljava/lang/Class;)Ljava/util/EnumSet;",
            &[mode_class],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, all, "size", "()I", &[all]), 16);

    let one = expect_handle(
        vm.call_static_sig(
            "Ljava/util/EnumSet;",
            "of",
            "(Ljava/lang/Object;)Ljava/util/EnumSet;",
            &[src_over],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, one, "size", "()I", &[one]), 1);
    let two = expect_handle(
        vm.call_static_sig(
            "Ljava/util/EnumSet;",
            "of",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/EnumSet;",
            &[screen, clear],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, two, "size", "()I", &[two]), 2);
    assert_eq!(
        bs_int(
            &mut vm,
            two,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[two, clear]
        ),
        1
    );
    let varr = vm.alloc_array("[Ljava/lang/Object;", 2).unwrap();
    vm.array_set_at(varr, 0, screen as u64).unwrap();
    vm.array_set_at(varr, 1, clear as u64).unwrap();
    let var = expect_handle(
        vm.call_static_sig(
            "Ljava/util/EnumSet;",
            "of",
            "([Ljava/lang/Object;)Ljava/util/EnumSet;",
            &[varr],
        )
        .unwrap(),
    );
    assert_eq!(
        bs_int(&mut vm, var, "equals", "(Ljava/lang/Object;)Z", &[var, two]),
        1
    );
    assert_eq!(
        bs_int(&mut vm, var, "hashCode", "()I", &[var]),
        bs_int(&mut vm, two, "hashCode", "()I", &[two])
    );
    assert_eq!(
        bs_int(&mut vm, two, "equals", "(Ljava/lang/Object;)Z", &[two, 0]),
        0
    );

    let range = expect_handle(
        vm.call_static_sig(
            "Ljava/util/EnumSet;",
            "range",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/EnumSet;",
            &[clear, src_over],
        )
        .unwrap(),
    );
    assert_eq!(bs_int(&mut vm, range, "size", "()I", &[range]), 4);
    assert_eq!(
        bs_int(
            &mut vm,
            range,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[range, src_over]
        ),
        1
    );
    assert_eq!(
        bs_int(
            &mut vm,
            range,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[range, dst_over]
        ),
        0
    );
    let err = vm
        .call_static_sig(
            "Ljava/util/EnumSet;",
            "range",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/EnumSet;",
            &[src_over, clear],
        )
        .unwrap_err();
    assert!(matches!(err, VmError::IllegalArgument(_)), "{err:?}");

    let only_clear = expect_handle(
        vm.call_static_sig(
            "Ljava/util/EnumSet;",
            "of",
            "(Ljava/lang/Object;)Ljava/util/EnumSet;",
            &[clear],
        )
        .unwrap(),
    );
    let complement = expect_handle(
        vm.call_static_sig(
            "Ljava/util/EnumSet;",
            "complementOf",
            "(Ljava/util/EnumSet;)Ljava/util/EnumSet;",
            &[only_clear],
        )
        .unwrap(),
    );
    assert_eq!(
        bs_int(&mut vm, complement, "size", "()I", &[complement]),
        15
    );
    assert_eq!(
        bs_int(
            &mut vm,
            complement,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[complement, clear]
        ),
        0
    );
    assert_eq!(
        bs_int(
            &mut vm,
            complement,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[complement, screen]
        ),
        1
    );

    let copied = expect_handle(
        vm.call_static_sig(
            "Ljava/util/EnumSet;",
            "copyOf",
            "(Ljava/util/EnumSet;)Ljava/util/EnumSet;",
            &[two],
        )
        .unwrap(),
    );
    assert_eq!(
        bs_int(
            &mut vm,
            copied,
            "equals",
            "(Ljava/lang/Object;)Z",
            &[copied, two]
        ),
        1
    );
    vm.call_instance(copied, "add", "(Ljava/lang/Object;)Z", &[copied, src])
        .unwrap();
    assert_eq!(
        bs_int(
            &mut vm,
            two,
            "contains",
            "(Ljava/lang/Object;)Z",
            &[two, src]
        ),
        0
    );

    let list = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
    vm.call_instance(list, "<init>", "()V", &[list]).unwrap();
    vm.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, screen])
        .unwrap();
    vm.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, clear])
        .unwrap();
    let from_coll = expect_handle(
        vm.call_static_sig(
            "Ljava/util/EnumSet;",
            "copyOf",
            "(Ljava/util/Collection;)Ljava/util/EnumSet;",
            &[list],
        )
        .unwrap(),
    );
    assert_eq!(
        bs_int(
            &mut vm,
            from_coll,
            "equals",
            "(Ljava/lang/Object;)Z",
            &[from_coll, two]
        ),
        1
    );
    let empty_list = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
    vm.call_instance(empty_list, "<init>", "()V", &[empty_list])
        .unwrap();
    let err = vm
        .call_static_sig(
            "Ljava/util/EnumSet;",
            "copyOf",
            "(Ljava/util/Collection;)Ljava/util/EnumSet;",
            &[empty_list],
        )
        .unwrap_err();
    assert!(matches!(err, VmError::IllegalArgument(_)), "{err:?}");

    // ---- EnumMap ----
    let em = vm.alloc_object("Ljava/util/EnumMap;").unwrap();
    vm.call_instance(em, "<init>", "(Ljava/lang/Class;)V", &[em, mode_class])
        .unwrap();
    let put = |vm: &mut Vm, m: u32, k: u32, v: &str| {
        let vh = vm.alloc_string(v);
        match vm
            .call_instance(
                m,
                "put",
                "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                &[m, k, vh],
            )
            .unwrap()
        {
            Outcome::ReturnObject(old) => old,
            other => panic!("put: {other:?}"),
        }
    };
    assert_eq!(put(&mut vm, em, src_over, "s"), 0);
    assert_eq!(put(&mut vm, em, clear, "c"), 0);
    let old = put(&mut vm, em, clear, "C");
    assert_eq!(expect_string(&vm, Outcome::ReturnObject(old)), "c");
    assert_eq!(bs_int(&mut vm, em, "size", "()I", &[em]), 2);
    let got = vm
        .call_instance(
            em,
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[em, clear],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, got), "C");
    assert_eq!(
        vm.call_instance(
            em,
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[em, dst_over]
        )
        .unwrap(),
        Outcome::ReturnObject(0)
    );
    // Invalid key types are soft misses for get/containsKey, not errors.
    assert_eq!(
        vm.call_instance(
            em,
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[em, 0]
        )
        .unwrap(),
        Outcome::ReturnObject(0)
    );
    assert_eq!(
        vm.call_instance(
            em,
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[em, str_h]
        )
        .unwrap(),
        Outcome::ReturnObject(0)
    );
    assert_eq!(
        bs_int(
            &mut vm,
            em,
            "containsKey",
            "(Ljava/lang/Object;)Z",
            &[em, src_over]
        ),
        1
    );
    assert_eq!(
        bs_int(
            &mut vm,
            em,
            "containsKey",
            "(Ljava/lang/Object;)Z",
            &[em, 0]
        ),
        0
    );
    let val_c = vm.alloc_string("C");
    assert_eq!(
        bs_int(
            &mut vm,
            em,
            "containsValue",
            "(Ljava/lang/Object;)Z",
            &[em, val_c]
        ),
        1
    );
    assert_eq!(
        bs_int(
            &mut vm,
            em,
            "containsValue",
            "(Ljava/lang/Object;)Z",
            &[em, 0]
        ),
        0
    );

    // keySet iterates in declaration (ordinal) order.
    let ks = expect_handle(
        vm.call_instance(em, "keySet", "()Ljava/util/Set;", &[em])
            .unwrap(),
    );
    let it = expect_handle(
        vm.call_instance(ks, "iterator", "()Ljava/util/Iterator;", &[ks])
            .unwrap(),
    );
    let mut knames = Vec::new();
    while vm.call_instance(it, "hasNext", "()Z", &[it]).unwrap() == Outcome::ReturnInt(1) {
        let e = expect_handle(
            vm.call_instance(it, "next", "()Ljava/lang/Object;", &[it])
                .unwrap(),
        );
        let n = vm
            .call_instance(e, "name", "()Ljava/lang/String;", &[e])
            .unwrap();
        knames.push(expect_string(&vm, n));
    }
    assert_eq!(knames, vec!["CLEAR", "SRC_OVER"]);

    let err = vm
        .call_instance(
            em,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[em, 0, val_c],
        )
        .unwrap_err();
    assert!(matches!(err, VmError::NullPointer { .. }), "{err:?}");
    let err = vm
        .call_instance(
            em,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[em, str_h, val_c],
        )
        .unwrap_err();
    assert!(matches!(err, VmError::ClassCast(_)), "{err:?}");

    // Null values count as mappings (Harmony's hasMapping flags).
    vm.call_instance(
        em,
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[em, dst_over, 0],
    )
    .unwrap();
    assert_eq!(bs_int(&mut vm, em, "size", "()I", &[em]), 3);
    assert_eq!(
        bs_int(
            &mut vm,
            em,
            "containsValue",
            "(Ljava/lang/Object;)Z",
            &[em, 0]
        ),
        1
    );
    assert_eq!(
        vm.call_instance(
            em,
            "remove",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[em, dst_over]
        )
        .unwrap(),
        Outcome::ReturnObject(0)
    );
    assert_eq!(bs_int(&mut vm, em, "size", "()I", &[em]), 2);

    // clone/equals/hashCode and the copying ctors.
    let clone = expect_handle(
        vm.call_instance(em, "clone", "()Ljava/lang/Object;", &[em])
            .unwrap(),
    );
    assert_eq!(
        bs_int(
            &mut vm,
            clone,
            "equals",
            "(Ljava/lang/Object;)Z",
            &[clone, em]
        ),
        1
    );
    assert_eq!(
        bs_int(&mut vm, clone, "hashCode", "()I", &[clone]),
        bs_int(&mut vm, em, "hashCode", "()I", &[em])
    );
    put(&mut vm, clone, screen, "scr");
    assert_eq!(
        bs_int(
            &mut vm,
            em,
            "containsKey",
            "(Ljava/lang/Object;)Z",
            &[em, screen]
        ),
        0
    );
    assert_eq!(
        bs_int(
            &mut vm,
            clone,
            "equals",
            "(Ljava/lang/Object;)Z",
            &[clone, em]
        ),
        0
    );
    assert_eq!(
        bs_int(&mut vm, em, "equals", "(Ljava/lang/Object;)Z", &[em, 0]),
        0
    );

    let copy_ctor = vm.alloc_object("Ljava/util/EnumMap;").unwrap();
    vm.call_instance(
        copy_ctor,
        "<init>",
        "(Ljava/util/EnumMap;)V",
        &[copy_ctor, em],
    )
    .unwrap();
    assert_eq!(
        bs_int(
            &mut vm,
            copy_ctor,
            "equals",
            "(Ljava/lang/Object;)Z",
            &[copy_ctor, em]
        ),
        1
    );

    let hm = vm.alloc_object("Ljava/util/HashMap;").unwrap();
    vm.call_instance(hm, "<init>", "()V", &[hm]).unwrap();
    let v_scr = vm.alloc_string("scr");
    vm.call_instance(
        hm,
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[hm, screen, v_scr],
    )
    .unwrap();
    let v_cl = vm.alloc_string("cl");
    vm.call_instance(
        hm,
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[hm, clear, v_cl],
    )
    .unwrap();
    let from_map = vm.alloc_object("Ljava/util/EnumMap;").unwrap();
    vm.call_instance(from_map, "<init>", "(Ljava/util/Map;)V", &[from_map, hm])
        .unwrap();
    assert_eq!(bs_int(&mut vm, from_map, "size", "()I", &[from_map]), 2);
    let got = vm
        .call_instance(
            from_map,
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[from_map, screen],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, got), "scr");
    let empty_hm = vm.alloc_object("Ljava/util/HashMap;").unwrap();
    vm.call_instance(empty_hm, "<init>", "()V", &[empty_hm])
        .unwrap();
    let bad = vm.alloc_object("Ljava/util/EnumMap;").unwrap();
    let err = vm
        .call_instance(bad, "<init>", "(Ljava/util/Map;)V", &[bad, empty_hm])
        .unwrap_err();
    assert!(matches!(err, VmError::IllegalArgument(_)), "{err:?}");

    vm.call_instance(em, "clear", "()V", &[em]).unwrap();
    assert_eq!(bs_int(&mut vm, em, "isEmpty", "()Z", &[em]), 1);
}

fn observer_log(vm: &Vm, rec: u32) -> Vec<(u32, u32)> {
    match vm.object(rec).map(|o| &o.kind) {
        Some(asteroid_vm::ObjectKind::RustObserverLog(pairs)) => pairs.clone(),
        other => panic!("expected observer log, got {other:?}"),
    }
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn observable_basics() {
    let (_dex, mut vm) = load();
    let new_observer = |vm: &mut Vm| -> u32 {
        let o = vm.alloc_object("Ljava/util/Observer;").unwrap();
        // Give the recording stub its log kind up front.
        vm.call_instance(
            o,
            "update",
            "(Ljava/util/Observable;Ljava/lang/Object;)V",
            &[o, 0, 0],
        )
        .unwrap();
        o
    };
    let obs = vm.alloc_object("Ljava/util/Observable;").unwrap();
    vm.call_instance(obs, "<init>", "()V", &[obs]).unwrap();
    assert_eq!(bs_int(&mut vm, obs, "countObservers", "()I", &[obs]), 0);
    assert_eq!(bs_int(&mut vm, obs, "hasChanged", "()Z", &[obs]), 0);

    let err = vm
        .call_instance(obs, "addObserver", "(Ljava/util/Observer;)V", &[obs, 0])
        .unwrap_err();
    assert!(matches!(err, VmError::NullPointer { .. }), "{err:?}");

    let rec1 = new_observer(&mut vm);
    let rec2 = new_observer(&mut vm);
    // Drop the priming entries recorded by new_observer's probe update.
    for rec in [rec1, rec2] {
        if let Some(obj) = vm.object(rec) {
            let _ = obj;
        }
    }
    vm.call_instance(obs, "addObserver", "(Ljava/util/Observer;)V", &[obs, rec1])
        .unwrap();
    vm.call_instance(obs, "addObserver", "(Ljava/util/Observer;)V", &[obs, rec1])
        .unwrap();
    vm.call_instance(obs, "addObserver", "(Ljava/util/Observer;)V", &[obs, rec2])
        .unwrap();
    assert_eq!(bs_int(&mut vm, obs, "countObservers", "()I", &[obs]), 2);

    // Without setChanged, notifyObservers is a no-op.
    let data = vm.alloc_string("payload");
    vm.call_instance(
        obs,
        "notifyObservers",
        "(Ljava/lang/Object;)V",
        &[obs, data],
    )
    .unwrap();
    assert_eq!(observer_log(&vm, rec1).len(), 1); // only the priming entry
    assert_eq!(observer_log(&vm, rec2).len(), 1);

    vm.call_instance(obs, "setChanged", "()V", &[obs]).unwrap();
    assert_eq!(bs_int(&mut vm, obs, "hasChanged", "()Z", &[obs]), 1);
    vm.call_instance(
        obs,
        "notifyObservers",
        "(Ljava/lang/Object;)V",
        &[obs, data],
    )
    .unwrap();
    assert_eq!(bs_int(&mut vm, obs, "hasChanged", "()Z", &[obs]), 0);
    assert_eq!(observer_log(&vm, rec1), vec![(0, 0), (obs, data)]);
    assert_eq!(observer_log(&vm, rec2), vec![(0, 0), (obs, data)]);

    // clearChanged suppresses the next notification round.
    vm.call_instance(obs, "setChanged", "()V", &[obs]).unwrap();
    vm.call_instance(obs, "clearChanged", "()V", &[obs])
        .unwrap();
    vm.call_instance(obs, "notifyObservers", "()V", &[obs])
        .unwrap();
    assert_eq!(observer_log(&vm, rec1).len(), 2);

    // deleteObserver(null) is a no-op| deleting rec1 stops its updates.
    vm.call_instance(obs, "deleteObserver", "(Ljava/util/Observer;)V", &[obs, 0])
        .unwrap();
    assert_eq!(bs_int(&mut vm, obs, "countObservers", "()I", &[obs]), 2);
    vm.call_instance(
        obs,
        "deleteObserver",
        "(Ljava/util/Observer;)V",
        &[obs, rec1],
    )
    .unwrap();
    assert_eq!(bs_int(&mut vm, obs, "countObservers", "()I", &[obs]), 1);
    vm.call_instance(obs, "setChanged", "()V", &[obs]).unwrap();
    vm.call_instance(obs, "notifyObservers", "()V", &[obs])
        .unwrap();
    assert_eq!(observer_log(&vm, rec1).len(), 2);
    assert_eq!(observer_log(&vm, rec2), vec![(0, 0), (obs, data), (obs, 0)]);

    vm.call_instance(obs, "deleteObservers", "()V", &[obs])
        .unwrap();
    assert_eq!(bs_int(&mut vm, obs, "countObservers", "()I", &[obs]), 0);
    vm.call_instance(obs, "setChanged", "()V", &[obs]).unwrap();
    vm.call_instance(obs, "notifyObservers", "()V", &[obs])
        .unwrap();
    assert_eq!(observer_log(&vm, rec2).len(), 3);

    // Real framework subclass from classes.dex: ContentQueryMap extends
    // java.util.Observable, so inherited dispatch reaches the bootstrap
    // Observable state machine (its Cursor-taking &init| is not run).
    let cqm = vm
        .alloc_object("Landroid/content/ContentQueryMap;")
        .unwrap();
    let rec3 = new_observer(&mut vm);
    vm.call_instance(cqm, "addObserver", "(Ljava/util/Observer;)V", &[cqm, rec3])
        .unwrap();
    assert_eq!(bs_int(&mut vm, cqm, "countObservers", "()I", &[cqm]), 1);
    vm.call_instance(cqm, "setChanged", "()V", &[cqm]).unwrap();
    assert_eq!(bs_int(&mut vm, cqm, "hasChanged", "()Z", &[cqm]), 1);
    vm.call_instance(cqm, "notifyObservers", "()V", &[cqm])
        .unwrap();
    assert_eq!(observer_log(&vm, rec3), vec![(0, 0), (cqm, 0)]);
    assert_eq!(bs_int(&mut vm, cqm, "hasChanged", "()Z", &[cqm]), 0);
}

fn fmt_new(vm: &mut Vm, sig: &str, extra: &[u32]) -> u32 {
    let f = vm.alloc_object("Ljava/util/Formatter;").unwrap();
    let mut args = vec![f];
    args.extend_from_slice(extra);
    vm.call_instance(f, "<init>", sig, &args).unwrap();
    f
}
fn fmt_format(vm: &mut Vm, f: u32, fmt: &str, arg_strs: &[&str]) -> u32 {
    let fmt_h = vm.alloc_string(fmt);
    let arr = vm
        .alloc_array("[Ljava/lang/Object;", arg_strs.len())
        .unwrap();
    for (i, s) in arg_strs.iter().enumerate() {
        let h = vm.alloc_string(s);
        vm.array_set_at(arr, i, h as u64).unwrap();
    }
    match vm
        .call_instance(
            f,
            "format",
            "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/util/Formatter;",
            &[f, fmt_h, arr],
        )
        .unwrap()
    {
        Outcome::ReturnObject(ret) => ret,
        other => panic!("format: {other:?}"),
    }
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn formatter_basics() {
    let (_dex, mut vm) = load();

    // Default ctor: internal StringBuilder, default locale.
    let f = fmt_new(&mut vm, "()V", &[]);
    let fmt_h = vm.alloc_string("%s=%03d");
    let arr = vm.alloc_array("[Ljava/lang/Object;", 2).unwrap();
    let name_h = vm.alloc_string("n");
    vm.array_set_at(arr, 0, name_h as u64).unwrap();
    let seven = boxed_int(&mut vm, 7);
    vm.array_set_at(arr, 1, seven as u64).unwrap();
    let ret = vm
        .call_instance(
            f,
            "format",
            "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/util/Formatter;",
            &[f, fmt_h, arr],
        )
        .unwrap();
    assert_eq!(ret, Outcome::ReturnObject(f));
    assert_eq!(fmt_format(&mut vm, f, " %s", &["end"]), f);
    assert_eq!(
        inst_str(&mut vm, f, "toString", "()Ljava/lang/String;", &[f]),
        "n=007 end"
    );
    let out_h = expect_handle(
        vm.call_instance(f, "out", "()Ljava/lang/Appendable;", &[f])
            .unwrap(),
    );
    assert_eq!(vm.object_class(out_h), Some("Ljava/lang/StringBuilder;"));
    assert_eq!(
        inst_str(&mut vm, out_h, "toString", "()Ljava/lang/String;", &[out_h]),
        "n=007 end"
    );
    let loc = expect_handle(
        vm.call_instance(f, "locale", "()Ljava/util/Locale;", &[f])
            .unwrap(),
    );
    let def_loc = expect_handle(
        vm.call_static_sig(
            "Ljava/util/Locale;",
            "getDefault",
            "()Ljava/util/Locale;",
            &[],
        )
        .unwrap(),
    );
    assert_eq!(loc, def_loc);
    assert_eq!(
        vm.call_instance(f, "ioException", "()Ljava/io/IOException;", &[f])
            .unwrap(),
        Outcome::ReturnObject(0)
    );
    vm.call_instance(f, "flush", "()V", &[f]).unwrap();

    // Explicit locale is retained verbatim.
    let fr = vm.alloc_object("Ljava/util/Locale;").unwrap();
    let (en, frc) = (vm.alloc_string("fr"), vm.alloc_string("FR"));
    vm.call_instance(
        fr,
        "<init>",
        "(Ljava/lang/String;Ljava/lang/String;)V",
        &[fr, en, frc],
    )
    .unwrap();
    let fl = fmt_new(&mut vm, "(Ljava/util/Locale;)V", &[fr]);
    assert_eq!(
        vm.call_instance(fl, "locale", "()Ljava/util/Locale;", &[fl])
            .unwrap(),
        Outcome::ReturnObject(fr)
    );

    // External Appendable (StringBuilder) receives the output.
    let sb = vm.alloc_object("Ljava/lang/StringBuilder;").unwrap();
    vm.call_instance(sb, "<init>", "()V", &[sb]).unwrap();
    let fe = fmt_new(
        &mut vm,
        "(Ljava/lang/Appendable;Ljava/util/Locale;)V",
        &[sb, fr],
    );
    fmt_format(&mut vm, fe, "[%s]", &["x"]);
    assert_eq!(
        inst_str(&mut vm, sb, "toString", "()Ljava/lang/String;", &[sb]),
        "[x]"
    );
    assert_eq!(
        inst_str(&mut vm, fe, "toString", "()Ljava/lang/String;", &[fe]),
        "[x]"
    );
    assert_eq!(
        vm.call_instance(fe, "out", "()Ljava/lang/Appendable;", &[fe])
            .unwrap(),
        Outcome::ReturnObject(sb)
    );

    // Null Appendable falls back to a fresh StringBuilder| null
    // PrintStream is rejected with NPE.
    let fnull = fmt_new(&mut vm, "(Ljava/lang/Appendable;)V", &[0]);
    fmt_format(&mut vm, fnull, "y=%s", &["2"]);
    assert_eq!(
        inst_str(&mut vm, fnull, "toString", "()Ljava/lang/String;", &[fnull]),
        "y=2"
    );
    let bad = vm.alloc_object("Ljava/util/Formatter;").unwrap();
    let err = vm
        .call_instance(bad, "<init>", "(Ljava/io/PrintStream;)V", &[bad, 0])
        .unwrap_err();
    assert!(matches!(err, VmError::NullPointer { .. }), "{err:?}");

    // PrintStream target (System.out): format returns this, out() is it.
    let ps = vm.get_static("Ljava/lang/System;", "out", "Ljava/io/PrintStream;");
    assert_ne!(ps, 0);
    let fp = fmt_new(&mut vm, "(Ljava/io/PrintStream;)V", &[ps]);
    assert_eq!(fmt_format(&mut vm, fp, "ps=%s", &["1"]), fp);
    assert_eq!(
        vm.call_instance(fp, "out", "()Ljava/lang/Appendable;", &[fp])
            .unwrap(),
        Outcome::ReturnObject(ps)
    );
    vm.call_instance(fp, "flush", "()V", &[fp]).unwrap();

    // OutputStream target: bytes land in the underlying stream.
    let baos = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    vm.call_instance(baos, "<init>", "()V", &[baos]).unwrap();
    let fo = fmt_new(&mut vm, "(Ljava/io/OutputStream;)V", &[baos]);
    fmt_format(&mut vm, fo, "y=%s", &["9"]);
    vm.call_instance(fo, "flush", "()V", &[fo]).unwrap();
    assert_eq!(
        inst_str(&mut vm, baos, "toString", "()Ljava/lang/String;", &[baos]),
        "y=9"
    );

    // File-name and File ctors write to disk.
    let dir = std::env::temp_dir();
    let path1 = dir.join(format!(
        "android2_formatter_test_{}.txt",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path1);
    let p1 = path1.to_string_lossy().to_string();
    let p1_h = vm.alloc_string(&p1);
    let ff = fmt_new(&mut vm, "(Ljava/lang/String;)V", &[p1_h]);
    fmt_format(&mut vm, ff, "v=%s", &["1"]);
    vm.call_instance(ff, "close", "()V", &[ff]).unwrap();
    assert_eq!(std::fs::read_to_string(&path1).unwrap(), "v=1");

    let path2 = dir.join(format!(
        "android2_formatter_file_{}.txt",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path2);
    let file_obj = vm.alloc_object("Ljava/io/File;").unwrap();
    let p2_h = vm.alloc_string(&path2.to_string_lossy());
    vm.call_instance(
        file_obj,
        "<init>",
        "(Ljava/lang/String;)V",
        &[file_obj, p2_h],
    )
    .unwrap();
    let ff2 = fmt_new(&mut vm, "(Ljava/io/File;)V", &[file_obj]);
    fmt_format(&mut vm, ff2, "w=%s", &["2"]);
    vm.call_instance(ff2, "close", "()V", &[ff2]).unwrap();
    assert_eq!(std::fs::read_to_string(&path2).unwrap(), "w=2");
    let _ = std::fs::remove_file(&path1);
    let _ = std::fs::remove_file(&path2);

    // Closed formatter: everything but close/ioException raises
    // FormatterClosedException| close is idempotent.
    let fc = fmt_new(&mut vm, "()V", &[]);
    vm.call_instance(fc, "close", "()V", &[fc]).unwrap();
    let err = vm
        .call_instance(
            fc,
            "format",
            "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/util/Formatter;",
            &[fc, 0, 0],
        )
        .unwrap_err();
    assert!(matches!(err, VmError::FormatterClosed), "{err:?}");
    let err = vm
        .call_instance(fc, "locale", "()Ljava/util/Locale;", &[fc])
        .unwrap_err();
    assert!(matches!(err, VmError::FormatterClosed), "{err:?}");
    let err = vm
        .call_instance(fc, "out", "()Ljava/lang/Appendable;", &[fc])
        .unwrap_err();
    assert!(matches!(err, VmError::FormatterClosed), "{err:?}");
    let err = vm
        .call_instance(fc, "toString", "()Ljava/lang/String;", &[fc])
        .unwrap_err();
    assert!(matches!(err, VmError::FormatterClosed), "{err:?}");
    let err = vm.call_instance(fc, "flush", "()V", &[fc]).unwrap_err();
    assert!(matches!(err, VmError::FormatterClosed), "{err:?}");
    vm.call_instance(fc, "close", "()V", &[fc]).unwrap();
    assert_eq!(
        vm.call_instance(fc, "ioException", "()Ljava/io/IOException;", &[fc])
            .unwrap(),
        Outcome::ReturnObject(0)
    );
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn color_basics() {
    let (_dex, mut vm) = load();
    let color = "Landroid/graphics/Color;";

    // Pure-Java channel helpers from the real dex bytecode.
    assert_eq!(
        vm.call_static_sig(color, "alpha", "(I)I", &[0x80112233])
            .unwrap(),
        Outcome::ReturnInt(0x80)
    );
    assert_eq!(
        vm.call_static_sig(color, "red", "(I)I", &[0x80112233])
            .unwrap(),
        Outcome::ReturnInt(0x11)
    );
    assert_eq!(
        vm.call_static_sig(color, "green", "(I)I", &[0x80112233])
            .unwrap(),
        Outcome::ReturnInt(0x22)
    );
    assert_eq!(
        vm.call_static_sig(color, "blue", "(I)I", &[0x80112233])
            .unwrap(),
        Outcome::ReturnInt(0x33)
    );
    assert_eq!(
        vm.call_static_sig(color, "argb", "(IIII)I", &[0x80, 1, 2, 3])
            .unwrap(),
        Outcome::ReturnInt(0x80010203u32 as i32)
    );
    assert_eq!(
        vm.call_static_sig(color, "rgb", "(III)I", &[255, 0, 128])
            .unwrap(),
        Outcome::ReturnInt(0xFFFF0080u32 as i32)
    );

    // parseColor: hex forms and named colors (named path runs
    // String.toLowerCase(Locale.US) real bytecode).
    let h = vm.alloc_string("#112233");
    assert_eq!(
        vm.call_static_sig(color, "parseColor", "(Ljava/lang/String;)I", &[h])
            .unwrap(),
        Outcome::ReturnInt(0xFF112233u32 as i32)
    );
    let h = vm.alloc_string("#80FF0000");
    assert_eq!(
        vm.call_static_sig(color, "parseColor", "(Ljava/lang/String;)I", &[h])
            .unwrap(),
        Outcome::ReturnInt(0x80FF0000u32 as i32)
    );
    let h = vm.alloc_string("RED");
    assert_eq!(
        vm.call_static_sig(color, "parseColor", "(Ljava/lang/String;)I", &[h])
            .unwrap(),
        Outcome::ReturnInt(0xFFFF0000u32 as i32)
    );
    let h = vm.alloc_string("bogus");
    match vm.call_static_sig(color, "parseColor", "(Ljava/lang/String;)I", &[h]) {
        Err(VmError::UncaughtException(ex)) => {
            assert_eq!(
                vm.object_class(ex),
                Some("Ljava/lang/IllegalArgumentException;")
            );
        }
        other => panic!("expected IllegalArgumentException, got {other:?}"),
    };
    // RGBToHSV via the Skia overlay (nativeRGBToHSV).
    let hsv = vm.alloc_array("[F", 3).unwrap();
    vm.call_static_sig(color, "RGBToHSV", "(III[F)V", &[255, 0, 0, hsv])
        .unwrap();
    assert_eq!(vm.array_get_at(hsv, 0).unwrap(), 0.0f32.to_bits() as u64);
    assert_eq!(vm.array_get_at(hsv, 1).unwrap(), 1.0f32.to_bits() as u64);
    assert_eq!(vm.array_get_at(hsv, 2).unwrap(), 1.0f32.to_bits() as u64);

    vm.call_static_sig(color, "RGBToHSV", "(III[F)V", &[0, 255, 0, hsv])
        .unwrap();
    assert_eq!(vm.array_get_at(hsv, 0).unwrap(), 120.0f32.to_bits() as u64);

    vm.call_static_sig(color, "RGBToHSV", "(III[F)V", &[0, 0, 255, hsv])
        .unwrap();
    assert_eq!(vm.array_get_at(hsv, 0).unwrap(), 240.0f32.to_bits() as u64);

    vm.call_static_sig(color, "RGBToHSV", "(III[F)V", &[128, 128, 128, hsv])
        .unwrap();
    assert_eq!(vm.array_get_at(hsv, 0).unwrap(), 0.0f32.to_bits() as u64);
    assert_eq!(vm.array_get_at(hsv, 1).unwrap(), 0.0f32.to_bits() as u64);
    assert_eq!(
        vm.array_get_at(hsv, 2).unwrap(),
        (128.0f32 / 255.0).to_bits() as u64
    );

    // HSVToColor via the Skia overlay (nativeHSVToColor), both overloads.
    let set_hsv = |vm: &mut Vm, h: f32, s: f32, v: f32| {
        let arr = vm.alloc_array("[F", 3).unwrap();
        vm.array_set_at(arr, 0, h.to_bits() as u64).unwrap();
        vm.array_set_at(arr, 1, s.to_bits() as u64).unwrap();
        vm.array_set_at(arr, 2, v.to_bits() as u64).unwrap();
        arr
    };
    let arr = set_hsv(&mut vm, 0.0, 1.0, 1.0);
    assert_eq!(
        vm.call_static_sig(color, "HSVToColor", "(I[F)I", &[0xFF, arr])
            .unwrap(),
        Outcome::ReturnInt(0xFFFF0000u32 as i32)
    );
    let arr = set_hsv(&mut vm, 120.0, 1.0, 1.0);
    assert_eq!(
        vm.call_static_sig(color, "HSVToColor", "([F)I", &[arr])
            .unwrap(),
        Outcome::ReturnInt(0xFF00FF00u32 as i32)
    );
    let arr = set_hsv(&mut vm, 240.0, 1.0, 1.0);
    assert_eq!(
        vm.call_static_sig(color, "HSVToColor", "(I[F)I", &[0x80, arr])
            .unwrap(),
        Outcome::ReturnInt(0x800000FFu32 as i32)
    );
    // Saturation 0: shade of gray, v=0.5 -> byte 128.
    let arr = set_hsv(&mut vm, 0.0, 0.0, 0.5);
    assert_eq!(
        vm.call_static_sig(color, "HSVToColor", "(I[F)I", &[0xFF, arr])
            .unwrap(),
        Outcome::ReturnInt(0xFF808080u32 as i32)
    );

    // Round trip RGB -> HSV -> RGB is exact for this color.
    vm.call_static_sig(color, "RGBToHSV", "(III[F)V", &[0x11, 0x22, 0x33, hsv])
        .unwrap();
    assert_eq!(
        vm.call_static_sig(color, "HSVToColor", "(I[F)I", &[0xFF, hsv])
            .unwrap(),
        Outcome::ReturnInt(0xFF112233u32 as i32)
    );
}
fn prop_new(vm: &mut Vm, defaults: u32) -> u32 {
    let p = vm.alloc_object("Ljava/util/Properties;").unwrap();
    if defaults == 0 {
        vm.call_instance(p, "<init>", "()V", &[p]).unwrap();
    } else {
        vm.call_instance(p, "<init>", "(Ljava/util/Properties;)V", &[p, defaults])
            .unwrap();
    }
    p
}
fn prop_set(vm: &mut Vm, p: u32, key: &str, value: &str) -> u32 {
    let kh = vm.alloc_string(key);
    let vh = vm.alloc_string(value);
    match vm
        .call_instance(
            p,
            "setProperty",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Object;",
            &[p, kh, vh],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("setProperty: {other:?}"),
    }
}
fn prop_get(vm: &mut Vm, p: u32, key: &str) -> Option<String> {
    let kh = vm.alloc_string(key);
    let out = vm
        .call_instance(
            p,
            "getProperty",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[p, kh],
        )
        .unwrap();
    match out {
        Outcome::ReturnObject(0) => None,
        Outcome::ReturnObject(h) => Some(vm.string_value(h).unwrap().to_string()),
        other => panic!("getProperty: {other:?}"),
    }
}
fn prop_load_str(vm: &mut Vm, p: u32, text: &str) {
    let bytes = text.as_bytes();
    let arr = vm.alloc_array("[B", bytes.len()).unwrap();
    for (i, b) in bytes.iter().enumerate() {
        vm.array_set_at(arr, i, *b as u64).unwrap();
    }
    let bais = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
    vm.call_instance(bais, "<init>", "([B)V", &[bais, arr])
        .unwrap();
    vm.call_instance(p, "load", "(Ljava/io/InputStream;)V", &[p, bais])
        .unwrap();
}
fn prop_names(vm: &mut Vm, p: u32) -> Vec<String> {
    let en = match vm
        .call_instance(p, "propertyNames", "()Ljava/util/Enumeration;", &[p])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("propertyNames: {other:?}"),
    };
    let mut names = Vec::new();
    loop {
        let more = vm
            .call_instance(en, "hasMoreElements", "()Z", &[en])
            .unwrap();
        if more == Outcome::ReturnInt(0) {
            break;
        }
        let next = vm
            .call_instance(en, "nextElement", "()Ljava/lang/Object;", &[en])
            .unwrap();
        names.push(expect_string(vm, next));
    }
    names
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn properties_basics() {
    let (_dex, mut vm) = load();

    // setProperty returns the previous value| getProperty variants.
    let p = prop_new(&mut vm, 0);
    assert_eq!(prop_set(&mut vm, p, "k", "v1"), 0);
    let prev = prop_set(&mut vm, p, "k", "v2");
    assert_eq!(vm.string_value(prev).unwrap(), "v1");
    assert_eq!(prop_get(&mut vm, p, "k").as_deref(), Some("v2"));
    assert_eq!(prop_get(&mut vm, p, "missing"), None);
    let kh = vm.alloc_string("missing");
    let df = vm.alloc_string("fallback");
    let out = vm
        .call_instance(
            p,
            "getProperty",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[p, kh, df],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, out), "fallback");
    // Null keys/values raise catchable NPE (Hashtable rules).
    let kh = vm.alloc_string("x");
    assert!(matches!(
        vm.call_instance(
            p,
            "getProperty",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[p, 0]
        )
        .unwrap_err(),
        VmError::NullPointer { .. }
    ));
    assert!(matches!(
        vm.call_instance(
            p,
            "setProperty",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Object;",
            &[p, 0, kh]
        )
        .unwrap_err(),
        VmError::NullPointer { .. }
    ));
    assert!(matches!(
        vm.call_instance(
            p,
            "setProperty",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Object;",
            &[p, kh, 0]
        )
        .unwrap_err(),
        VmError::NullPointer { .. }
    ));

    // Defaults chain: fallback reads, shadowing, propertyNames union.
    let parent = prop_new(&mut vm, 0);
    prop_set(&mut vm, parent, "a", "1");
    prop_set(&mut vm, parent, "b", "2");
    let child = prop_new(&mut vm, parent);
    prop_set(&mut vm, child, "b", "20");
    prop_set(&mut vm, child, "c", "3");
    assert_eq!(prop_get(&mut vm, child, "a").as_deref(), Some("1"));
    assert_eq!(prop_get(&mut vm, child, "b").as_deref(), Some("20"));
    assert_eq!(prop_get(&mut vm, child, "c").as_deref(), Some("3"));
    assert_eq!(prop_get(&mut vm, parent, "c"), None);
    assert_eq!(
        prop_names(&mut vm, child),
        vec!["a".to_string(), "b".to_string(), "c".to_string()]
    );
    assert_eq!(
        prop_names(&mut vm, parent),
        vec!["a".to_string(), "b".to_string()]
    );

    // load: comments, separators, escapes, continuation, duplicates.
    let lp = prop_new(&mut vm, 0);
    prop_load_str(
        &mut vm,
        lp,
        "# comment\n! another comment\n   # indented comment\na=1\nb:2\nc 3\nd\t4\ne = 5\nkey\\ with\\ spaces = value\\ with\\ trailing\\ \nuni=\\u00e9\\u0041\ncont=line1\\\n   line2\nempty=\nkeyonly\n=v-emptykey\ndup=first\ndup=second\nesc\\=key=val\nhash#key=val#ue\n",
    );
    assert_eq!(prop_get(&mut vm, lp, "a").as_deref(), Some("1"));
    assert_eq!(prop_get(&mut vm, lp, "b").as_deref(), Some("2"));
    assert_eq!(prop_get(&mut vm, lp, "c").as_deref(), Some("3"));
    assert_eq!(prop_get(&mut vm, lp, "d").as_deref(), Some("4"));
    assert_eq!(prop_get(&mut vm, lp, "e").as_deref(), Some("5"));
    assert_eq!(
        prop_get(&mut vm, lp, "key with spaces").as_deref(),
        Some("value with trailing ")
    );
    assert_eq!(prop_get(&mut vm, lp, "uni").as_deref(), Some("éA"));
    assert_eq!(prop_get(&mut vm, lp, "cont").as_deref(), Some("line1line2"));
    assert_eq!(prop_get(&mut vm, lp, "empty").as_deref(), Some(""));
    assert_eq!(prop_get(&mut vm, lp, "keyonly").as_deref(), Some(""));
    assert_eq!(prop_get(&mut vm, lp, "").as_deref(), Some("v-emptykey"));
    assert_eq!(prop_get(&mut vm, lp, "dup").as_deref(), Some("second"));
    assert_eq!(prop_get(&mut vm, lp, "esc=key").as_deref(), Some("val"));
    assert_eq!(prop_get(&mut vm, lp, "hash#key").as_deref(), Some("val#ue"));

    // load errors: bad/truncated unicode escapes, null stream.
    let ep = prop_new(&mut vm, 0);
    let arr = vm.alloc_array("[B", 10).unwrap();
    for (i, b) in b"bad=\\u12G4".iter().enumerate() {
        vm.array_set_at(arr, i, *b as u64).unwrap();
    }
    let bais = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
    vm.call_instance(bais, "<init>", "([B)V", &[bais, arr])
        .unwrap();
    assert!(matches!(
        vm.call_instance(ep, "load", "(Ljava/io/InputStream;)V", &[ep, bais])
            .unwrap_err(),
        VmError::IllegalArgument(_)
    ));
    let arr = vm.alloc_array("[B", 7).unwrap();
    for (i, b) in b"bad=\\u1".iter().enumerate() {
        vm.array_set_at(arr, i, *b as u64).unwrap();
    }
    let bais = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
    vm.call_instance(bais, "<init>", "([B)V", &[bais, arr])
        .unwrap();
    assert!(matches!(
        vm.call_instance(ep, "load", "(Ljava/io/InputStream;)V", &[ep, bais])
            .unwrap_err(),
        VmError::IllegalArgument(_)
    ));
    assert!(matches!(
        vm.call_instance(ep, "load", "(Ljava/io/InputStream;)V", &[ep, 0])
            .unwrap_err(),
        VmError::NullPointer { .. }
    ));

    // store: comment + date lines, escaped entries, round-trip via load.
    let sp = prop_new(&mut vm, 0);
    prop_set(&mut vm, sp, "a b", " x");
    prop_set(&mut vm, sp, "uni", "é");
    prop_set(&mut vm, sp, "eq=key", "v#1");
    prop_set(&mut vm, sp, "tab\tk", "line\nfeed");
    let baos = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    vm.call_instance(baos, "<init>", "()V", &[baos]).unwrap();
    let comment = vm.alloc_string("my comment");
    vm.call_instance(
        sp,
        "store",
        "(Ljava/io/OutputStream;Ljava/lang/String;)V",
        &[sp, baos, comment],
    )
    .unwrap();
    let stored = inst_str(&mut vm, baos, "toString", "()Ljava/lang/String;", &[baos]);
    assert!(stored.starts_with("#my comment\n#"), "{stored:?}");
    assert!(stored.contains("a\\ b=\\ x\n"), "{stored:?}");
    assert!(stored.contains("uni=\\u00e9\n"), "{stored:?}");
    assert!(stored.contains("eq\\=key=v\\#1\n"), "{stored:?}");
    assert!(stored.contains("tab\\tk=line\\nfeed\n"), "{stored:?}");
    let rp = prop_new(&mut vm, 0);
    prop_load_str(&mut vm, rp, &stored);
    assert_eq!(prop_get(&mut vm, rp, "a b").as_deref(), Some(" x"));
    assert_eq!(prop_get(&mut vm, rp, "uni").as_deref(), Some("é"));
    assert_eq!(prop_get(&mut vm, rp, "eq=key").as_deref(), Some("v#1"));
    assert_eq!(
        prop_get(&mut vm, rp, "tab\tk").as_deref(),
        Some("line\nfeed")
    );

    // save writes like store but tolerates a null comment.
    let baos2 = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    vm.call_instance(baos2, "<init>", "()V", &[baos2]).unwrap();
    vm.call_instance(
        sp,
        "save",
        "(Ljava/io/OutputStream;Ljava/lang/String;)V",
        &[sp, baos2, 0],
    )
    .unwrap();
    let saved = inst_str(&mut vm, baos2, "toString", "()Ljava/lang/String;", &[baos2]);
    assert!(
        saved.starts_with('#') && saved.contains("uni=\\u00e9\n"),
        "{saved:?}"
    );

    // store with a non-String value raises catchable ClassCastException,
    // and save does not swallow it.
    let cp = prop_new(&mut vm, 0);
    let kh = vm.alloc_string("num");
    let forty_two = match vm
        .call_static_sig(
            "Ljava/lang/Integer;",
            "valueOf",
            "(I)Ljava/lang/Integer;",
            &[42],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("valueOf: {other:?}"),
    };
    vm.call_instance(
        cp,
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[cp, kh, forty_two],
    )
    .unwrap();
    let baos3 = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    vm.call_instance(baos3, "<init>", "()V", &[baos3]).unwrap();
    assert!(matches!(
        vm.call_instance(
            cp,
            "store",
            "(Ljava/io/OutputStream;Ljava/lang/String;)V",
            &[cp, baos3, 0]
        )
        .unwrap_err(),
        VmError::ClassCast(_)
    ));
    assert!(matches!(
        vm.call_instance(
            cp,
            "save",
            "(Ljava/io/OutputStream;Ljava/lang/String;)V",
            &[cp, baos3, 0]
        )
        .unwrap_err(),
        VmError::ClassCast(_)
    ));

    // list(PrintWriter) with 40-char truncation| defaults values included.
    let lp2 = prop_new(&mut vm, parent);
    prop_set(&mut vm, lp2, "long", &"x".repeat(50));
    let sw = vm.alloc_object("Ljava/io/StringWriter;").unwrap();
    vm.call_instance(sw, "<init>", "()V", &[sw]).unwrap();
    let pw = vm.alloc_object("Ljava/io/PrintWriter;").unwrap();
    vm.call_instance(pw, "<init>", "(Ljava/io/Writer;)V", &[pw, sw])
        .unwrap();
    vm.call_instance(lp2, "list", "(Ljava/io/PrintWriter;)V", &[lp2, pw])
        .unwrap();
    let listed = inst_str(&mut vm, sw, "toString", "()Ljava/lang/String;", &[sw]);
    assert!(listed.contains("a=1\n"), "{listed:?}");
    assert!(listed.contains("b=2\n"), "{listed:?}");
    assert!(
        listed.contains(&format!("long={}...\n", "x".repeat(37))),
        "{listed:?}"
    );
    assert!(matches!(
        vm.call_instance(lp2, "list", "(Ljava/io/PrintWriter;)V", &[lp2, 0])
            .unwrap_err(),
        VmError::NullPointer { .. }
    ));
    assert!(matches!(
        vm.call_instance(lp2, "list", "(Ljava/io/PrintStream;)V", &[lp2, 0])
            .unwrap_err(),
        VmError::NullPointer { .. }
    ));
}
fn lhm_new(vm: &mut Vm, sig: &str, extra: &[u32]) -> u32 {
    let m = vm.alloc_object("Ljava/util/LinkedHashMap;").unwrap();
    let mut args = vec![m];
    args.extend_from_slice(extra);
    vm.call_instance(m, "<init>", sig, &args).unwrap();
    m
}
fn lhm_keys(vm: &mut Vm, m: u32) -> Vec<String> {
    let ks = expect_handle(
        vm.call_instance(m, "keySet", "()Ljava/util/Set;", &[m])
            .unwrap(),
    );
    let it = expect_handle(
        vm.call_instance(ks, "iterator", "()Ljava/util/Iterator;", &[ks])
            .unwrap(),
    );
    iter_strings(vm, it)
}
fn lhm_size(vm: &mut Vm, m: u32) -> i32 {
    match vm.call_instance(m, "size", "()I", &[m]).unwrap() {
        Outcome::ReturnInt(n) => n,
        other => panic!("size: {other:?}"),
    }
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn linked_hashmap_basics() {
    let (_dex, mut vm) = load();

    // Insertion order (default): get/put-existing do not reorder.
    let m = lhm_new(&mut vm, "()V", &[]);
    tm_put(&mut vm, m, "b", "2");
    tm_put(&mut vm, m, "a", "1");
    tm_put(&mut vm, m, "c", "3");
    assert_eq!(lhm_keys(&mut vm, m), vec!["b", "a", "c"]);
    assert_eq!(tm_get_str(&mut vm, m, "b").as_deref(), Some("2"));
    assert_eq!(lhm_keys(&mut vm, m), vec!["b", "a", "c"]);
    let prev = tm_put(&mut vm, m, "a", "10");
    assert_eq!(vm.string_value(prev).unwrap(), "1");
    assert_eq!(lhm_keys(&mut vm, m), vec!["b", "a", "c"]);

    // Default removeEldestEntry never evicts.
    let entry = vm.alloc_object("Ljava/util/HashMap$Entry;").unwrap();
    assert_eq!(
        vm.call_instance(
            m,
            "removeEldestEntry",
            "(Ljava/util/Map$Entry;)Z",
            &[m, entry]
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(lhm_size(&mut vm, m), 3);

    // Access order: get and put-existing move the entry to the tail;
    // containsKey does not.
    let lf = 0.75f32.to_bits();
    let am = lhm_new(&mut vm, "(IFZ)V", &[16, lf, 1]);
    tm_put(&mut vm, am, "b", "2");
    tm_put(&mut vm, am, "a", "1");
    tm_put(&mut vm, am, "c", "3");
    assert_eq!(lhm_keys(&mut vm, am), vec!["b", "a", "c"]);
    assert_eq!(tm_get_str(&mut vm, am, "b").as_deref(), Some("2"));
    assert_eq!(lhm_keys(&mut vm, am), vec!["a", "c", "b"]);
    tm_put(&mut vm, am, "a", "11");
    assert_eq!(lhm_keys(&mut vm, am), vec!["c", "b", "a"]);
    assert_eq!(tm_contains(&mut vm, am, "c"), 1);
    assert_eq!(lhm_keys(&mut vm, am), vec!["c", "b", "a"]);
    assert_eq!(tm_get_str(&mut vm, am, "missing"), None);
    assert_eq!(lhm_keys(&mut vm, am), vec!["c", "b", "a"]);

    // putAll goes through put: access-order moves apply per entry.
    let src = lhm_new(&mut vm, "()V", &[]);
    tm_put(&mut vm, src, "p", "1");
    tm_put(&mut vm, src, "q", "2");
    let dst = lhm_new(&mut vm, "(IFZ)V", &[16, lf, 1]);
    tm_put(&mut vm, dst, "p", "0");
    tm_put(&mut vm, dst, "r", "9");
    vm.call_instance(dst, "putAll", "(Ljava/util/Map;)V", &[dst, src])
        .unwrap();
    assert_eq!(lhm_keys(&mut vm, dst), vec!["r", "p", "q"]);

    // (Map) ctor copies in source iteration order, insertion-ordered.
    let cp = lhm_new(&mut vm, "(Ljava/util/Map;)V", &[src]);
    assert_eq!(lhm_keys(&mut vm, cp), vec!["p", "q"]);
    assert_eq!(tm_get_str(&mut vm, cp, "p").as_deref(), Some("1"));
    assert_eq!(lhm_keys(&mut vm, cp), vec!["p", "q"]);

    // Ctor validation follows Harmony HashMap rules.
    let raw = vm.alloc_object("Ljava/util/LinkedHashMap;").unwrap();
    assert!(matches!(
        vm.call_instance(raw, "<init>", "(I)V", &[raw, u32::MAX])
            .unwrap_err(),
        VmError::IllegalArgument(_)
    ));
    let raw = vm.alloc_object("Ljava/util/LinkedHashMap;").unwrap();
    assert!(matches!(
        vm.call_instance(raw, "<init>", "(IF)V", &[raw, 1, 0.0f32.to_bits()])
            .unwrap_err(),
        VmError::IllegalArgument(_)
    ));
    let raw = vm.alloc_object("Ljava/util/LinkedHashMap;").unwrap();
    assert!(matches!(
        vm.call_instance(raw, "<init>", "(Ljava/util/Map;)V", &[raw, 0])
            .unwrap_err(),
        VmError::NullPointer { .. }
    ));
}
fn lru_map_dex() -> DexFile {
    // LLruMap extends LinkedHashMap| removeEldestEntry always returns true:
    // const/4 v0,#1 | return v0  (registers=3, ins=2: this, entry)
    let code = CodeItem {
        registers_size: 3,
        ins_size: 2,
        outs_size: 0,
        tries_size: 0,
        debug_info_off: 0,
        insns: vec![0x1012, 0x000f],
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: Vec::new(),
        debug_file: None,
    };
    DexFile {
        header: Header {
            file_size: 0,
            header_size: 0,
            endian_tag: 0,
            string_ids_size: 0,
            string_ids_off: 0,
            type_ids_size: 0,
            type_ids_off: 0,
            proto_ids_size: 0,
            proto_ids_off: 0,
            field_ids_size: 0,
            field_ids_off: 0,
            method_ids_size: 0,
            method_ids_off: 0,
            class_defs_size: 0,
            class_defs_off: 0,
            data_size: 0,
            data_off: 0,
        },
        strings: Default::default(),
        types: vec![
            "LLruMap;".into(),
            "Ljava/util/LinkedHashMap;".into(),
            "Ljava/util/Map$Entry;".into(),
        ].into(),
        protos: vec![Proto {
            shorty: "Z".into(),
            return_type: "Z".into(),
            parameters: vec!["Ljava/util/Map$Entry;".into()],
        }].into(),
        fields: Default::default(),
        methods: vec![MethodRef {
            class_type: "LLruMap;".into(),
            name: "removeEldestEntry".into(),
            proto_index: 0,
        }].into(),
        classes: vec![ClassDef {
            class_descriptor: "LLruMap;".into(),
            access_flags: 0x0001,
            superclass: Some("Ljava/util/LinkedHashMap;".into()),
            interfaces: Vec::new(),
            source_file: None,
            annotations_off: 0,
            class_data: Some(ClassData {
                static_fields: Vec::new(),
                instance_fields: Vec::new(),
                direct_methods: Vec::new(),
                virtual_methods: vec![EncodedMethod {
                    method_index: 0,
                    access_flags: 0x0004,
                    code: Some(code),
                }],
            }),
            static_values_off: 0,
                static_values: Vec::new(),
        }].into(),
        raw: None,
    }
}
#[test]
fn linked_hashmap_eldest_eviction() {
    let mut vm = Vm::new(lru_map_dex());
    let m = vm.alloc_object("LLruMap;").unwrap();
    vm.call_instance(m, "<init>", "()V", &[m]).unwrap();
    // removeEldestEntry()==true: each new-key put on a non-empty map
    // evicts the eldest (first) entry before inserting.
    tm_put(&mut vm, m, "a", "1");
    assert_eq!(lhm_size(&mut vm, m), 1);
    tm_put(&mut vm, m, "b", "2");
    assert_eq!(lhm_size(&mut vm, m), 1);
    assert_eq!(tm_get_str(&mut vm, m, "a"), None);
    assert_eq!(tm_get_str(&mut vm, m, "b").as_deref(), Some("2"));
    tm_put(&mut vm, m, "c", "3");
    assert_eq!(lhm_size(&mut vm, m), 1);
    assert_eq!(tm_get_str(&mut vm, m, "b"), None);
    assert_eq!(tm_get_str(&mut vm, m, "c").as_deref(), Some("3"));
    // Replacing an existing key never consults removeEldestEntry.
    tm_put(&mut vm, m, "c", "33");
    assert_eq!(lhm_size(&mut vm, m), 1);
    assert_eq!(tm_get_str(&mut vm, m, "c").as_deref(), Some("33"));
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn linked_hashset_basics() {
    let (_dex, mut vm) = load();

    // (Collection) ctor dedups in iteration order.
    let list = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
    vm.call_instance(list, "<init>", "()V", &[list]).unwrap();
    for s in ["a", "b", "a", "c"] {
        let h = vm.alloc_string(s);
        vm.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, h])
            .unwrap();
    }
    let set = vm.alloc_object("Ljava/util/LinkedHashSet;").unwrap();
    vm.call_instance(set, "<init>", "(Ljava/util/Collection;)V", &[set, list])
        .unwrap();
    let it = expect_handle(
        vm.call_instance(set, "iterator", "()Ljava/util/Iterator;", &[set])
            .unwrap(),
    );
    assert_eq!(iter_strings(&mut vm, it), vec!["a", "b", "c"]);
    assert_eq!(lhm_size(&mut vm, set), 3);

    // Default ctor: add preserves insertion order, remove unlinks.
    let set2 = vm.alloc_object("Ljava/util/LinkedHashSet;").unwrap();
    vm.call_instance(set2, "<init>", "()V", &[set2]).unwrap();
    for s in ["x", "y", "x", "z"] {
        let h = vm.alloc_string(s);
        vm.call_instance(set2, "add", "(Ljava/lang/Object;)Z", &[set2, h])
            .unwrap();
    }
    let xh = vm.alloc_string("x");
    assert_eq!(
        vm.call_instance(set2, "contains", "(Ljava/lang/Object;)Z", &[set2, xh])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    let yh = vm.alloc_string("y");
    assert_eq!(
        vm.call_instance(set2, "remove", "(Ljava/lang/Object;)Z", &[set2, yh])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    let it = expect_handle(
        vm.call_instance(set2, "iterator", "()Ljava/util/Iterator;", &[set2])
            .unwrap(),
    );
    assert_eq!(iter_strings(&mut vm, it), vec!["x", "z"]);

    // HashSet (Collection) ctor shares the dedup-in-order init.
    let hs = vm.alloc_object("Ljava/util/HashSet;").unwrap();
    vm.call_instance(hs, "<init>", "(Ljava/util/Collection;)V", &[hs, list])
        .unwrap();
    assert_eq!(lhm_size(&mut vm, hs), 3);
}
fn mat_new(vm: &mut Vm) -> u32 {
    let m = vm.alloc_object("Landroid/graphics/Matrix;").unwrap();
    vm.call_instance(m, "<init>", "()V", &[m]).unwrap();
    m
}
fn mat_values(vm: &mut Vm, m: u32) -> [f32; 9] {
    let arr = vm.alloc_array("[F", 9).unwrap();
    vm.call_instance(m, "getValues", "([F)V", &[m, arr])
        .unwrap();
    let mut out = [0.0f32; 9];
    for (i, o) in out.iter_mut().enumerate() {
        *o = f32::from_bits(vm.array_get_at(arr, i).unwrap() as u32);
    }
    out
}
fn mat_call(vm: &mut Vm, m: u32, name: &str, sig: &str, extra: &[u32]) -> Outcome {
    let mut args = vec![m];
    args.extend_from_slice(extra);
    match vm.call_instance(m, name, sig, &args) {
        Ok(o) => o,
        Err(VmError::UncaughtException(ex)) => {
            panic!("{name}{sig} threw {:?}", vm.object_class(ex))
        }
        Err(e) => panic!("{name}{sig} failed: {e:?}"),
    }
}
fn farr(vm: &mut Vm, vals: &[f32]) -> u32 {
    let arr = vm.alloc_array("[F", vals.len()).unwrap();
    for (i, v) in vals.iter().enumerate() {
        vm.array_set_at(arr, i, v.to_bits() as u64).unwrap();
    }
    arr
}
fn arr_f32s(vm: &Vm, arr: u32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| f32::from_bits(vm.array_get_at(arr, i).unwrap() as u32))
        .collect()
}
fn assert_mat_close(got: &[f32; 9], want: &[f32; 9]) {
    for i in 0..9 {
        assert!(
            (got[i] - want[i]).abs() < 1e-4,
            "index {i}: got {}, want {} (got {got:?}, want {want:?})",
            got[i],
            want[i]
        );
    }
}
fn rectf_new(vm: &mut Vm, l: f32, t: f32, r: f32, b: f32) -> u32 {
    let rect = vm.alloc_object("Landroid/graphics/RectF;").unwrap();
    vm.call_instance(
        rect,
        "<init>",
        "(FFFF)V",
        &[rect, l.to_bits(), t.to_bits(), r.to_bits(), b.to_bits()],
    )
    .unwrap();
    rect
}
fn rectf_vals(vm: &Vm, rect: u32) -> [f32; 4] {
    let obj = vm.object(rect).unwrap();
    let mut out = [0.0f32; 4];
    for (i, name) in ["left", "top", "right", "bottom"].iter().enumerate() {
        let key = (
            "Landroid/graphics/RectF;".to_string(),
            name.to_string(),
            "F".to_string(),
        );
        out[i] = f32::from_bits(obj.fields.get(&key).copied().unwrap_or(0));
    }
    out
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn matrix_basics() {
    let (_dex, mut vm) = load();
    let ident = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

    // Identity default, setTranslate, reset, copy via set/equals.
    let m = mat_new(&mut vm);
    assert_eq!(mat_values(&mut vm, m), ident);
    assert_eq!(
        mat_call(&mut vm, m, "isIdentity", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    mat_call(
        &mut vm,
        m,
        "setTranslate",
        "(FF)V",
        &[10.0f32.to_bits(), 20.0f32.to_bits()],
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [1.0, 0.0, 10.0, 0.0, 1.0, 20.0, 0.0, 0.0, 1.0]
    );
    assert_eq!(
        mat_call(&mut vm, m, "isIdentity", "()Z", &[]),
        Outcome::ReturnInt(0)
    );

    // mapPoints through the in-place overload.
    let pts = farr(&mut vm, &[1.0, 2.0, -1.0, 0.5]);
    vm.call_instance(m, "mapPoints", "([F)V", &[m, pts])
        .unwrap();
    assert_eq!(arr_f32s(&vm, pts, 4), vec![11.0, 22.0, 9.0, 20.5]);

    // Copy ctor + equals + set.
    let copy = vm.alloc_object("Landroid/graphics/Matrix;").unwrap();
    vm.call_instance(copy, "<init>", "(Landroid/graphics/Matrix;)V", &[copy, m])
        .unwrap();
    assert_eq!(
        mat_call(&mut vm, copy, "equals", "(Ljava/lang/Object;)Z", &[m]),
        Outcome::ReturnInt(1)
    );
    assert_eq!(mat_values(&mut vm, copy), mat_values(&mut vm, m));
    mat_call(&mut vm, copy, "reset", "()V", &[]);
    assert_eq!(mat_values(&mut vm, copy), ident);
    assert_eq!(
        mat_call(&mut vm, copy, "equals", "(Ljava/lang/Object;)Z", &[m]),
        Outcome::ReturnInt(0)
    );

    // postTranslate appends after scale| preTranslate is pre-multiplied.
    mat_call(
        &mut vm,
        m,
        "setScale",
        "(FF)V",
        &[2.0f32.to_bits(), 3.0f32.to_bits()],
    );
    mat_call(
        &mut vm,
        m,
        "postTranslate",
        "(FF)Z",
        &[5.0f32.to_bits(), 7.0f32.to_bits()],
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [2.0, 0.0, 5.0, 0.0, 3.0, 7.0, 0.0, 0.0, 1.0]
    );
    mat_call(&mut vm, m, "reset", "()V", &[]);
    mat_call(
        &mut vm,
        m,
        "setScale",
        "(FF)V",
        &[2.0f32.to_bits(), 3.0f32.to_bits()],
    );
    mat_call(
        &mut vm,
        m,
        "preTranslate",
        "(FF)Z",
        &[5.0f32.to_bits(), 7.0f32.to_bits()],
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [2.0, 0.0, 10.0, 0.0, 3.0, 21.0, 0.0, 0.0, 1.0]
    );

    // setScale with pivot, setSinCos exact, setRotate approx, setSkew pivot.
    mat_call(
        &mut vm,
        m,
        "setScale",
        "(FFFF)V",
        &[
            2.0f32.to_bits(),
            4.0f32.to_bits(),
            10.0f32.to_bits(),
            10.0f32.to_bits(),
        ],
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [2.0, 0.0, -10.0, 0.0, 4.0, -30.0, 0.0, 0.0, 1.0]
    );
    mat_call(
        &mut vm,
        m,
        "setSinCos",
        "(FF)V",
        &[0.6f32.to_bits(), 0.8f32.to_bits()],
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [0.8f32, -0.6f32, 0.0, 0.6f32, 0.8f32, 0.0, 0.0, 0.0, 1.0]
    );
    mat_call(
        &mut vm,
        m,
        "setRotate",
        "(FFF)V",
        &[90.0f32.to_bits(), 10.0f32.to_bits(), 0.0f32.to_bits()],
    );
    assert_mat_close(
        &mat_values(&mut vm, m),
        &[0.0, -1.0, 10.0, 1.0, 0.0, -10.0, 0.0, 0.0, 1.0],
    );
    mat_call(
        &mut vm,
        m,
        "setSkew",
        "(FFFF)V",
        &[
            0.5f32.to_bits(),
            (-0.25f32).to_bits(),
            4.0f32.to_bits(),
            8.0f32.to_bits(),
        ],
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [1.0, 0.5, -4.0, -0.25, 1.0, 1.0, 0.0, 0.0, 1.0]
    );

    // setConcat / postConcat / preConcat ordering.
    let a = mat_new(&mut vm);
    mat_call(
        &mut vm,
        a,
        "setTranslate",
        "(FF)V",
        &[10.0f32.to_bits(), 0.0f32.to_bits()],
    );
    let b = mat_new(&mut vm);
    mat_call(
        &mut vm,
        b,
        "setScale",
        "(FF)V",
        &[2.0f32.to_bits(), 2.0f32.to_bits()],
    );
    mat_call(
        &mut vm,
        m,
        "setConcat",
        "(Landroid/graphics/Matrix;Landroid/graphics/Matrix;)Z",
        &[a, b],
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [2.0, 0.0, 10.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0]
    );
    // postConcat(other): m = other * m  (scale after translate)
    mat_call(
        &mut vm,
        m,
        "postConcat",
        "(Landroid/graphics/Matrix;)Z",
        &[b],
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [4.0, 0.0, 20.0, 0.0, 4.0, 0.0, 0.0, 0.0, 1.0]
    );
    // preConcat(other): m = m * other
    mat_call(
        &mut vm,
        m,
        "setConcat",
        "(Landroid/graphics/Matrix;Landroid/graphics/Matrix;)Z",
        &[a, a],
    );
    mat_call(
        &mut vm,
        m,
        "preConcat",
        "(Landroid/graphics/Matrix;)Z",
        &[b],
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [2.0, 0.0, 20.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0]
    );

    // invert round-trip and singular failure (target unchanged).
    mat_call(
        &mut vm,
        m,
        "setScale",
        "(FF)V",
        &[2.0f32.to_bits(), 4.0f32.to_bits()],
    );
    mat_call(
        &mut vm,
        m,
        "postTranslate",
        "(FF)Z",
        &[10.0f32.to_bits(), 20.0f32.to_bits()],
    );
    let inv = mat_new(&mut vm);
    assert_eq!(
        mat_call(&mut vm, m, "invert", "(Landroid/graphics/Matrix;)Z", &[inv]),
        Outcome::ReturnInt(1)
    );
    let pts = farr(&mut vm, &[1.0, 1.0]);
    vm.call_instance(m, "mapPoints", "([F)V", &[m, pts])
        .unwrap();
    assert_eq!(arr_f32s(&vm, pts, 2), vec![12.0, 24.0]);
    vm.call_instance(inv, "mapPoints", "([F)V", &[inv, pts])
        .unwrap();
    assert_eq!(arr_f32s(&vm, pts, 2), vec![1.0, 1.0]);

    mat_call(
        &mut vm,
        m,
        "setScale",
        "(FF)V",
        &[0.0f32.to_bits(), 1.0f32.to_bits()],
    );
    let keep = mat_values(&mut vm, inv);
    assert_eq!(
        mat_call(&mut vm, m, "invert", "(Landroid/graphics/Matrix;)Z", &[inv]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(mat_values(&mut vm, inv), keep);

    // rectStaysRect / mapRect / mapRadius.
    mat_call(
        &mut vm,
        m,
        "setScale",
        "(FF)V",
        &[2.0f32.to_bits(), 3.0f32.to_bits()],
    );
    assert_eq!(
        mat_call(&mut vm, m, "rectStaysRect", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    let src = rectf_new(&mut vm, 1.0, 1.0, 2.0, 2.0);
    let dst = rectf_new(&mut vm, 0.0, 0.0, 0.0, 0.0);
    assert_eq!(
        mat_call(
            &mut vm,
            m,
            "mapRect",
            "(Landroid/graphics/RectF;Landroid/graphics/RectF;)Z",
            &[dst, src]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(rectf_vals(&vm, dst), [2.0, 3.0, 4.0, 6.0]);
    assert_eq!(
        mat_call(&mut vm, m, "mapRadius", "(F)F", &[10.0f32.to_bits()]),
        Outcome::ReturnInt(30.0f32.to_bits() as i32)
    );
    mat_call(
        &mut vm,
        m,
        "setSkew",
        "(FF)V",
        &[0.5f32.to_bits(), 0.0f32.to_bits()],
    );
    assert_eq!(
        mat_call(&mut vm, m, "rectStaysRect", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    mat_call(&mut vm, m, "setRotate", "(F)V", &[45.0f32.to_bits()]);
    let src = rectf_new(&mut vm, 0.0, 0.0, 10.0, 10.0);
    let dst = rectf_new(&mut vm, 0.0, 0.0, 0.0, 0.0);
    assert_eq!(
        mat_call(
            &mut vm,
            m,
            "mapRect",
            "(Landroid/graphics/RectF;Landroid/graphics/RectF;)Z",
            &[dst, src]
        ),
        Outcome::ReturnInt(0)
    );
    let d = rectf_vals(&vm, dst);
    let s = 10.0f32 / std::f32::consts::SQRT_2;
    assert!(
        (d[0] + s).abs() < 1e-3
            && d[1].abs() < 1e-3
            && (d[2] - s).abs() < 1e-3
            && (d[3] - 2.0 * s).abs() < 1e-3,
        "{d:?}"
    );

    // setRectToRect FILL and CENTER (ScaleToFit resolved via values()).
    let all = match vm
        .call_static_sig(
            "Landroid/graphics/Matrix$ScaleToFit;",
            "values",
            "()[Landroid/graphics/Matrix$ScaleToFit;",
            &[],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("values: {other:?}"),
    };
    let center = vm.array_get_at(all, 2).unwrap() as u32;
    let src = rectf_new(&mut vm, 0.0, 0.0, 100.0, 100.0);
    let dst = rectf_new(&mut vm, 0.0, 0.0, 300.0, 100.0);
    assert_eq!(
        mat_call(
            &mut vm,
            m,
            "setRectToRect",
            "(Landroid/graphics/RectF;Landroid/graphics/RectF;Landroid/graphics/Matrix$ScaleToFit;)Z",
            &[src, dst, center]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [1.0, 0.0, 100.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
    );
    // Empty src -> false + identity.
    let esrc = rectf_new(&mut vm, 5.0, 5.0, 5.0, 9.0);
    assert_eq!(
        mat_call(
            &mut vm,
            m,
            "setRectToRect",
            "(Landroid/graphics/RectF;Landroid/graphics/RectF;Landroid/graphics/Matrix$ScaleToFit;)Z",
            &[esrc, dst, center]
        ),
        Outcome::ReturnInt(0)
    );
    assert_eq!(mat_values(&mut vm, m), ident);

    // setPolyToPoly: affine (3 pts exact), projective (4 pts), failures.
    let src_pts = farr(&mut vm, &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]);
    let dst_pts = farr(&mut vm, &[10.0, 20.0, 12.0, 20.0, 10.0, 23.0]);
    assert_eq!(
        mat_call(
            &mut vm,
            m,
            "setPolyToPoly",
            "([FI[FII)Z",
            &[src_pts, 0, dst_pts, 0, 3]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        mat_values(&mut vm, m),
        [2.0, 0.0, 10.0, 0.0, 3.0, 20.0, 0.0, 0.0, 1.0]
    );

    let src_pts = farr(&mut vm, &[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]);
    let dst_pts = farr(&mut vm, &[0.0, 0.0, 2.0, 0.0, 3.0, 1.0, 0.0, 1.0]);
    assert_eq!(
        mat_call(
            &mut vm,
            m,
            "setPolyToPoly",
            "([FI[FII)Z",
            &[src_pts, 0, dst_pts, 0, 4]
        ),
        Outcome::ReturnInt(1)
    );
    let probe = farr(&mut vm, &[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]);
    let mapped = farr(&mut vm, &[0.0; 8]);
    vm.call_instance(m, "mapPoints", "([FI[FII)V", &[m, mapped, 0, probe, 0, 4])
        .unwrap();
    let got = arr_f32s(&vm, mapped, 8);
    for (g, w) in got
        .iter()
        .zip([0.0f32, 0.0, 2.0, 0.0, 3.0, 1.0, 0.0, 1.0].iter())
    {
        assert!((g - w).abs() < 1e-4, "got {got:?}");
    }
    // 5 points: the Java wrapper throws IllegalArgumentException
    // before reaching the native| matrix unchanged.
    let before = mat_values(&mut vm, m);
    let five = farr(&mut vm, &[0.0; 10]);
    match vm.call_instance(m, "setPolyToPoly", "([FI[FII)Z", &[m, five, 0, five, 0, 5]) {
        Err(VmError::UncaughtException(ex)) => {
            assert_eq!(
                vm.object_class(ex),
                Some("Ljava/lang/IllegalArgumentException;")
            );
        }
        other => panic!("expected IllegalArgumentException, got {other:?}"),
    }
    assert_eq!(mat_values(&mut vm, m), before);
    // Collinear src (3 pts) is singular.
    let src_pts = farr(&mut vm, &[0.0, 0.0, 1.0, 0.0, 2.0, 0.0]);
    let dst_pts = farr(&mut vm, &[0.0, 0.0, 1.0, 1.0, 2.0, 2.0]);
    assert_eq!(
        mat_call(
            &mut vm,
            m,
            "setPolyToPoly",
            "([FI[FII)Z",
            &[src_pts, 0, dst_pts, 0, 3]
        ),
        Outcome::ReturnInt(0)
    );
    assert_eq!(mat_values(&mut vm, m), before);

    // setValues/getValues round trip.
    let vals = farr(&mut vm, &[2.0, 0.5, 7.0, -0.5, 3.0, 8.0, 0.0, 0.0, 1.0]);
    mat_call(&mut vm, m, "setValues", "([F)V", &[vals]);
    assert_eq!(
        mat_values(&mut vm, m),
        [2.0, 0.5, 7.0, -0.5, 3.0, 8.0, 0.0, 0.0, 1.0]
    );
}

fn idhm_new(vm: &mut Vm, sig: &str, extra: &[u32]) -> u32 {
    let m = vm.alloc_object("Ljava/util/IdentityHashMap;").unwrap();
    let mut args = vec![m];
    args.extend_from_slice(extra);
    vm.call_instance(m, "<init>", sig, &args).unwrap();
    m
}

fn idhm_put_h(vm: &mut Vm, m: u32, k: u32, v: u32) -> u32 {
    match vm
        .call_instance(
            m,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[m, k, v],
        )
        .unwrap()
    {
        Outcome::ReturnObject(old) => old,
        other => panic!("put: {other:?}"),
    }
}

fn idhm_get_h(vm: &mut Vm, m: u32, k: u32) -> u32 {
    match vm
        .call_instance(m, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[m, k])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("get: {other:?}"),
    }
}

fn idhm_bool(vm: &mut Vm, m: u32, name: &str, x: u32) -> i32 {
    match vm
        .call_instance(m, name, "(Ljava/lang/Object;)Z", &[m, x])
        .unwrap()
    {
        Outcome::ReturnInt(b) => b,
        other => panic!("{name}: {other:?}"),
    }
}

fn idhm_size(vm: &mut Vm, m: u32) -> i32 {
    match vm.call_instance(m, "size", "()I", &[m]).unwrap() {
        Outcome::ReturnInt(n) => n,
        other => panic!("size: {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn identityhashmap_basics() {
    let (_dex, mut vm) = load();
    let m = idhm_new(&mut vm, "()V", &[]);

    // Equal-content strings are distinct keys (identity, not equals).
    let k1 = vm.alloc_string("k");
    let k2 = vm.alloc_string("k");
    assert_ne!(k1, k2);
    let v_one = vm.alloc_string("one");
    let v_two = vm.alloc_string("two");
    assert_eq!(idhm_put_h(&mut vm, m, k1, v_one), 0);
    assert_eq!(idhm_get_h(&mut vm, m, k2), 0);
    assert_eq!(idhm_get_h(&mut vm, m, k1), v_one);
    assert_eq!(idhm_put_h(&mut vm, m, k2, v_two), 0);
    assert_eq!(idhm_size(&mut vm, m), 2);
    let v_uno = vm.alloc_string("uno");
    assert_eq!(idhm_put_h(&mut vm, m, k1, v_uno), v_one);
    assert_eq!(idhm_size(&mut vm, m), 2);
    assert_eq!(idhm_bool(&mut vm, m, "containsKey", k1), 1);
    assert_eq!(idhm_bool(&mut vm, m, "containsKey", k2), 1);
    let k3 = vm.alloc_string("k");
    assert_eq!(idhm_bool(&mut vm, m, "containsKey", k3), 0);

    // containsValue is identity-based too (Harmony == on values).
    let va = vm.alloc_string("v");
    let vb = vm.alloc_string("v");
    assert_ne!(va, vb);
    idhm_put_h(&mut vm, m, k1, va);
    assert_eq!(idhm_bool(&mut vm, m, "containsValue", va), 1);
    assert_eq!(idhm_bool(&mut vm, m, "containsValue", vb), 0);

    // Null key is a regular key; null value distinguished via containsKey.
    let nv = vm.alloc_string("nullval");
    assert_eq!(idhm_put_h(&mut vm, m, 0, nv), 0);
    assert_eq!(idhm_get_h(&mut vm, m, 0), nv);
    assert_eq!(idhm_bool(&mut vm, m, "containsKey", 0), 1);
    let nv2 = vm.alloc_string("nv2");
    assert_eq!(idhm_put_h(&mut vm, m, 0, nv2), nv);
    assert_eq!(idhm_put_h(&mut vm, m, k1, 0), va);
    assert_eq!(idhm_get_h(&mut vm, m, k1), 0);
    assert_eq!(idhm_bool(&mut vm, m, "containsKey", k1), 1);
    assert_eq!(idhm_bool(&mut vm, m, "containsValue", 0), 1);

    // remove by identity.
    assert_eq!(idhm_put_h(&mut vm, m, k1, va), 0);
    let removed = match vm
        .call_instance(
            m,
            "remove",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[m, k1],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("remove: {other:?}"),
    };
    assert_eq!(removed, va);
    assert_eq!(idhm_bool(&mut vm, m, "containsKey", k1), 0);
    assert_eq!(idhm_bool(&mut vm, m, "containsKey", k2), 1);
    let removed = match vm
        .call_instance(
            m,
            "remove",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[m, k1],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("remove: {other:?}"),
    };
    assert_eq!(removed, 0);

    // Views: keySet/values contains is identity-based; entrySet iterates
    // snapshot entries whose keys are the identical handles.
    let ks = expect_handle(
        vm.call_instance(m, "keySet", "()Ljava/util/Set;", &[m])
            .unwrap(),
    );
    assert_eq!(idhm_bool(&mut vm, ks, "contains", k2), 1);
    let fresh = vm.alloc_string("k");
    assert_eq!(idhm_bool(&mut vm, ks, "contains", fresh), 0);
    let vs = expect_handle(
        vm.call_instance(m, "values", "()Ljava/util/Collection;", &[m])
            .unwrap(),
    );
    assert_eq!(idhm_bool(&mut vm, vs, "contains", v_two), 1);
    assert_eq!(idhm_bool(&mut vm, vs, "contains", vb), 0);

    let es = expect_handle(
        vm.call_instance(m, "entrySet", "()Ljava/util/Set;", &[m])
            .unwrap(),
    );
    let it = expect_handle(
        vm.call_instance(es, "iterator", "()Ljava/util/Iterator;", &[es])
            .unwrap(),
    );
    let entry = match vm
        .call_instance(it, "next", "()Ljava/lang/Object;", &[it])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("next: {other:?}"),
    };
    let ekey = match vm
        .call_instance(entry, "getKey", "()Ljava/lang/Object;", &[entry])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getKey: {other:?}"),
    };
    assert_eq!(ekey, k2);
    assert_eq!(idhm_bool(&mut vm, es, "contains", entry), 1);

    // clear/size/isEmpty.
    vm.call_instance(m, "clear", "()V", &[m]).unwrap();
    assert_eq!(idhm_size(&mut vm, m), 0);
    assert_eq!(
        vm.call_instance(m, "isEmpty", "()Z", &[m]).unwrap(),
        Outcome::ReturnInt(1)
    );

    // Ctors: negative capacity -> IAE; (Map) copies by identity; nulls -> NPE.
    let raw = vm.alloc_object("Ljava/util/IdentityHashMap;").unwrap();
    assert!(matches!(
        vm.call_instance(raw, "<init>", "(I)V", &[raw, u32::MAX])
            .unwrap_err(),
        VmError::IllegalArgument(_)
    ));
    let raw = vm.alloc_object("Ljava/util/IdentityHashMap;").unwrap();
    assert!(matches!(
        vm.call_instance(raw, "<init>", "(Ljava/util/Map;)V", &[raw, 0])
            .unwrap_err(),
        VmError::NullPointer { .. }
    ));
    assert!(matches!(
        vm.call_instance(m, "putAll", "(Ljava/util/Map;)V", &[m, 0])
            .unwrap_err(),
        VmError::NullPointer { .. }
    ));

    let hm = vm.alloc_object("Ljava/util/HashMap;").unwrap();
    vm.call_instance(hm, "<init>", "()V", &[hm]).unwrap();
    let hk = vm.alloc_string("hk");
    let hv = vm.alloc_string("hv");
    idhm_put_h(&mut vm, hm, hk, hv);
    let copy = idhm_new(&mut vm, "(Ljava/util/Map;)V", &[hm]);
    assert_eq!(idhm_size(&mut vm, copy), 1);
    assert_eq!(idhm_get_h(&mut vm, copy, hk), hv);
    let hk_fresh = vm.alloc_string("hk");
    assert_eq!(idhm_get_h(&mut vm, copy, hk_fresh), 0);

    // putAll from a HashMap.
    let target = idhm_new(&mut vm, "()V", &[]);
    vm.call_instance(target, "putAll", "(Ljava/util/Map;)V", &[target, hm])
        .unwrap();
    assert_eq!(idhm_get_h(&mut vm, target, hk), hv);
    assert_eq!(idhm_size(&mut vm, target), 1);
}

fn fb(v: f32) -> u32 {
    v.to_bits()
}

fn path_new(vm: &mut Vm) -> u32 {
    let p = vm.alloc_object("Landroid/graphics/Path;").unwrap();
    vm.call_instance(p, "<init>", "()V", &[p]).unwrap();
    p
}

fn path_call(vm: &mut Vm, p: u32, name: &str, sig: &str, extra: &[u32]) -> Outcome {
    let mut args = vec![p];
    args.extend_from_slice(extra);
    match vm.call_instance(p, name, sig, &args) {
        Ok(o) => o,
        Err(VmError::UncaughtException(ex)) => {
            panic!("{name}{sig} threw {:?}", vm.object_class(ex))
        }
        Err(e) => panic!("{name}{sig} failed: {e:?}"),
    }
}

fn path_bounds(vm: &mut Vm, p: u32) -> [f32; 4] {
    let rect = rectf_new(vm, 0.0, 0.0, 0.0, 0.0);
    vm.call_instance(
        p,
        "computeBounds",
        "(Landroid/graphics/RectF;Z)V",
        &[p, rect, 0],
    )
    .unwrap();
    rectf_vals(vm, rect)
}

fn assert_bounds_close(got: [f32; 4], want: [f32; 4]) {
    for i in 0..4 {
        assert!(
            (got[i] - want[i]).abs() < 1e-4,
            "bounds[{i}]: got {}, want {} (got {got:?})",
            got[i],
            want[i]
        );
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn path_basics() {
    let (_dex, mut vm) = load();
    // alloc runs <clinit> so the enum constants exist for get_static.
    let _ = vm
        .alloc_object("Landroid/graphics/Path$Direction;")
        .unwrap();
    let cw = vm.get_static(
        "Landroid/graphics/Path$Direction;",
        "CW",
        "Landroid/graphics/Path$Direction;",
    );
    let ccw = vm.get_static(
        "Landroid/graphics/Path$Direction;",
        "CCW",
        "Landroid/graphics/Path$Direction;",
    );
    let empty = |vm: &mut Vm, p: u32| {
        assert_eq!(
            path_call(vm, p, "isEmpty", "()Z", &[]),
            Outcome::ReturnInt(1)
        );
        assert_eq!(path_bounds(vm, p), [0.0, 0.0, 0.0, 0.0]);
    };

    // Empty state, single moveTo still empty and zero bounds.
    let p = path_new(&mut vm);
    empty(&mut vm, p);
    path_call(&mut vm, p, "moveTo", "(FF)V", &[fb(3.0), fb(4.0)]);
    empty(&mut vm, p);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(10.0), fb(4.0)]);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(10.0), fb(20.0)]);
    assert_eq!(
        path_call(&mut vm, p, "isEmpty", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(path_bounds(&mut vm, p), [3.0, 4.0, 10.0, 20.0]);

    // Second moveTo replaces the first point when last verb is Move.
    let p = path_new(&mut vm);
    path_call(&mut vm, p, "moveTo", "(FF)V", &[fb(1.0), fb(1.0)]);
    path_call(&mut vm, p, "moveTo", "(FF)V", &[fb(5.0), fb(5.0)]);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(5.0), fb(9.0)]);
    assert_eq!(path_bounds(&mut vm, p), [5.0, 5.0, 5.0, 9.0]);

    // Relative commands resolve against the last point (0,0 when empty).
    let p = path_new(&mut vm);
    path_call(&mut vm, p, "rMoveTo", "(FF)V", &[fb(10.0), fb(10.0)]);
    path_call(&mut vm, p, "rLineTo", "(FF)V", &[fb(5.0), fb(-3.0)]);
    path_call(&mut vm, p, "rMoveTo", "(FF)V", &[fb(1.0), fb(1.0)]);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(16.0), fb(20.0)]);
    assert_eq!(path_bounds(&mut vm, p), [10.0, 7.0, 16.0, 20.0]);

    // Bounds are over control points too (fast bounds, not exact curve bounds).
    let p = path_new(&mut vm);
    path_call(&mut vm, p, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(
        &mut vm,
        p,
        "quadTo",
        "(FFFF)V",
        &[fb(10.0), fb(20.0), fb(5.0), fb(5.0)],
    );
    assert_eq!(path_bounds(&mut vm, p), [0.0, 0.0, 10.0, 20.0]);
    let p = path_new(&mut vm);
    path_call(&mut vm, p, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(
        &mut vm,
        p,
        "cubicTo",
        "(FFFFFF)V",
        &[fb(1.0), fb(30.0), fb(40.0), fb(2.0), fb(10.0), fb(10.0)],
    );
    assert_eq!(path_bounds(&mut vm, p), [0.0, 0.0, 40.0, 30.0]);

    // close() on empty / move-only path is a no-op.
    let p = path_new(&mut vm);
    path_call(&mut vm, p, "close", "()V", &[]);
    empty(&mut vm, p);

    // addRect floats + RectF overloads, both directions; isRect is unimplemented (false).
    let p = path_new(&mut vm);
    path_call(
        &mut vm,
        p,
        "addRect",
        "(FFFFLandroid/graphics/Path$Direction;)V",
        &[fb(2.0), fb(3.0), fb(12.0), fb(23.0), cw],
    );
    assert_eq!(path_bounds(&mut vm, p), [2.0, 3.0, 12.0, 23.0]);
    let rect = rectf_new(&mut vm, 2.0, 3.0, 12.0, 23.0);
    assert_eq!(
        path_call(&mut vm, p, "isRect", "(Landroid/graphics/RectF;)Z", &[rect]),
        Outcome::ReturnInt(0)
    );
    let p = path_new(&mut vm);
    path_call(
        &mut vm,
        p,
        "addRect",
        "(Landroid/graphics/RectF;Landroid/graphics/Path$Direction;)V",
        &[rect, ccw],
    );
    assert_eq!(path_bounds(&mut vm, p), [2.0, 3.0, 12.0, 23.0]);

    // addCircle / addOval.
    let p = path_new(&mut vm);
    path_call(
        &mut vm,
        p,
        "addCircle",
        "(FFFLandroid/graphics/Path$Direction;)V",
        &[fb(10.0), fb(10.0), fb(5.0), cw],
    );
    assert_eq!(path_bounds(&mut vm, p), [5.0, 5.0, 15.0, 15.0]);
    let p = path_new(&mut vm);
    let oval = rectf_new(&mut vm, 0.0, 0.0, 20.0, 10.0);
    path_call(
        &mut vm,
        p,
        "addOval",
        "(Landroid/graphics/RectF;Landroid/graphics/Path$Direction;)V",
        &[oval, ccw],
    );
    assert_eq!(path_bounds(&mut vm, p), [0.0, 0.0, 20.0, 10.0]);

    // addArc quarter and full-circle sweep.
    let p = path_new(&mut vm);
    let oval = rectf_new(&mut vm, 0.0, 0.0, 20.0, 20.0);
    path_call(
        &mut vm,
        p,
        "addArc",
        "(Landroid/graphics/RectF;FF)V",
        &[oval, fb(0.0), fb(90.0)],
    );
    assert_bounds_close(path_bounds(&mut vm, p), [10.0, 10.0, 20.0, 20.0]);
    let p = path_new(&mut vm);
    path_call(
        &mut vm,
        p,
        "addArc",
        "(Landroid/graphics/RectF;FF)V",
        &[oval, fb(0.0), fb(360.0)],
    );
    assert_eq!(path_bounds(&mut vm, p), [0.0, 0.0, 20.0, 20.0]);

    // arcTo on an empty path behaves like moveTo for the first arc point.
    let p = path_new(&mut vm);
    path_call(
        &mut vm,
        p,
        "arcTo",
        "(Landroid/graphics/RectF;FF)V",
        &[oval, fb(180.0), fb(90.0)],
    );
    assert_bounds_close(path_bounds(&mut vm, p), [0.0, 0.0, 10.0, 10.0]);

    // addRoundRect xy and radii overloads.
    let p = path_new(&mut vm);
    path_call(
        &mut vm,
        p,
        "addRoundRect",
        "(Landroid/graphics/RectF;FFLandroid/graphics/Path$Direction;)V",
        &[oval, fb(5.0), fb(5.0), cw],
    );
    assert_eq!(path_bounds(&mut vm, p), [0.0, 0.0, 20.0, 20.0]);
    let p = path_new(&mut vm);
    let radii = farr(&mut vm, &[4.0, 4.0, 4.0, 4.0, 4.0, 4.0, 4.0, 4.0]);
    path_call(
        &mut vm,
        p,
        "addRoundRect",
        "(Landroid/graphics/RectF;[FLandroid/graphics/Path$Direction;)V",
        &[oval, radii, ccw],
    );
    assert_eq!(path_bounds(&mut vm, p), [0.0, 0.0, 20.0, 20.0]);

    // addPath plain, offset, and with matrix; offset into dst and into null.
    let src = path_new(&mut vm);
    path_call(&mut vm, src, "moveTo", "(FF)V", &[fb(1.0), fb(1.0)]);
    path_call(&mut vm, src, "lineTo", "(FF)V", &[fb(4.0), fb(5.0)]);
    let dst = path_new(&mut vm);
    path_call(
        &mut vm,
        dst,
        "addPath",
        "(Landroid/graphics/Path;FF)V",
        &[src, fb(10.0), fb(20.0)],
    );
    assert_eq!(path_bounds(&mut vm, dst), [11.0, 21.0, 14.0, 25.0]);
    let dst = path_new(&mut vm);
    path_call(
        &mut vm,
        dst,
        "addPath",
        "(Landroid/graphics/Path;)V",
        &[src],
    );
    assert_eq!(path_bounds(&mut vm, dst), [1.0, 1.0, 4.0, 5.0]);
    let m = mat_new(&mut vm);
    mat_call(&mut vm, m, "setTranslate", "(FF)V", &[fb(100.0), fb(0.0)]);
    let dst = path_new(&mut vm);
    path_call(
        &mut vm,
        dst,
        "addPath",
        "(Landroid/graphics/Path;Landroid/graphics/Matrix;)V",
        &[src, m],
    );
    assert_eq!(path_bounds(&mut vm, dst), [101.0, 1.0, 104.0, 5.0]);

    let p = path_new(&mut vm);
    path_call(&mut vm, p, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(10.0), fb(10.0)]);
    path_call(
        &mut vm,
        p,
        "offset",
        "(FFLandroid/graphics/Path;)V",
        &[fb(1.0), fb(1.0), 0],
    );
    assert_eq!(path_bounds(&mut vm, p), [1.0, 1.0, 11.0, 11.0]);
    let dst = path_new(&mut vm);
    path_call(
        &mut vm,
        p,
        "offset",
        "(FFLandroid/graphics/Path;)V",
        &[fb(3.0), fb(-2.0), dst],
    );
    assert_eq!(path_bounds(&mut vm, dst), [4.0, -1.0, 14.0, 9.0]);
    assert_eq!(path_bounds(&mut vm, p), [1.0, 1.0, 11.0, 11.0]);

    // transform affine in place, into dst, and with null dst; perspective subdivides.
    let m = mat_new(&mut vm);
    mat_call(&mut vm, m, "setScale", "(FF)V", &[fb(2.0), fb(3.0)]);
    path_call(
        &mut vm,
        p,
        "transform",
        "(Landroid/graphics/Matrix;Landroid/graphics/Path;)V",
        &[m, 0],
    );
    assert_eq!(path_bounds(&mut vm, p), [2.0, 3.0, 22.0, 33.0]);
    let dst = path_new(&mut vm);
    mat_call(&mut vm, m, "setTranslate", "(FF)V", &[fb(-2.0), fb(-3.0)]);
    path_call(
        &mut vm,
        p,
        "transform",
        "(Landroid/graphics/Matrix;Landroid/graphics/Path;)V",
        &[m, dst],
    );
    assert_eq!(path_bounds(&mut vm, dst), [0.0, 0.0, 20.0, 30.0]);

    let p = path_new(&mut vm);
    path_call(&mut vm, p, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(10.0), fb(0.0)]);
    path_call(
        &mut vm,
        p,
        "quadTo",
        "(FFFF)V",
        &[fb(10.0), fb(10.0), fb(0.0), fb(10.0)],
    );
    let mp = mat_new(&mut vm);
    let vals = farr(&mut vm, &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.1, 0.0, 1.0]);
    mat_call(&mut vm, mp, "setValues", "([F)V", &[vals]);
    path_call(
        &mut vm,
        p,
        "transform",
        "(Landroid/graphics/Matrix;)V",
        &[mp],
    );
    assert_bounds_close(path_bounds(&mut vm, p), [0.0, 0.0, 5.0, 10.0]);

    // setLastPoint replaces the last point; on an empty path it moves.
    let p = path_new(&mut vm);
    path_call(&mut vm, p, "setLastPoint", "(FF)V", &[fb(4.0), fb(4.0)]);
    empty(&mut vm, p);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(6.0), fb(6.0)]);
    path_call(&mut vm, p, "setLastPoint", "(FF)V", &[fb(9.0), fb(3.0)]);
    assert_eq!(path_bounds(&mut vm, p), [4.0, 3.0, 9.0, 4.0]);

    // FillType round-trip; reset/rewind keep the fill type.
    let _ = vm.alloc_object("Landroid/graphics/Path$FillType;").unwrap();
    let winding = vm.get_static(
        "Landroid/graphics/Path$FillType;",
        "WINDING",
        "Landroid/graphics/Path$FillType;",
    );
    let even_odd = vm.get_static(
        "Landroid/graphics/Path$FillType;",
        "EVEN_ODD",
        "Landroid/graphics/Path$FillType;",
    );
    let p = path_new(&mut vm);
    assert_eq!(
        path_call(
            &mut vm,
            p,
            "getFillType",
            "()Landroid/graphics/Path$FillType;",
            &[]
        ),
        Outcome::ReturnObject(winding)
    );
    path_call(
        &mut vm,
        p,
        "setFillType",
        "(Landroid/graphics/Path$FillType;)V",
        &[even_odd],
    );
    assert_eq!(
        path_call(
            &mut vm,
            p,
            "getFillType",
            "()Landroid/graphics/Path$FillType;",
            &[]
        ),
        Outcome::ReturnObject(even_odd)
    );
    path_call(&mut vm, p, "moveTo", "(FF)V", &[fb(1.0), fb(1.0)]);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(2.0), fb(2.0)]);
    path_call(&mut vm, p, "reset", "()V", &[]);
    empty(&mut vm, p);
    assert_eq!(
        path_call(
            &mut vm,
            p,
            "getFillType",
            "()Landroid/graphics/Path$FillType;",
            &[]
        ),
        Outcome::ReturnObject(even_odd)
    );

    // Copy constructor and set() copy points and fill type.
    let src = path_new(&mut vm);
    path_call(&mut vm, src, "moveTo", "(FF)V", &[fb(1.0), fb(2.0)]);
    path_call(&mut vm, src, "lineTo", "(FF)V", &[fb(8.0), fb(9.0)]);
    path_call(
        &mut vm,
        src,
        "setFillType",
        "(Landroid/graphics/Path$FillType;)V",
        &[even_odd],
    );
    let copy = vm.alloc_object("Landroid/graphics/Path;").unwrap();
    vm.call_instance(copy, "<init>", "(Landroid/graphics/Path;)V", &[copy, src])
        .unwrap();
    assert_eq!(path_bounds(&mut vm, copy), [1.0, 2.0, 8.0, 9.0]);
    assert_eq!(
        path_call(
            &mut vm,
            copy,
            "getFillType",
            "()Landroid/graphics/Path$FillType;",
            &[]
        ),
        Outcome::ReturnObject(even_odd)
    );
    let dst = path_new(&mut vm);
    path_call(&mut vm, dst, "set", "(Landroid/graphics/Path;)V", &[src]);
    assert_eq!(path_bounds(&mut vm, dst), [1.0, 2.0, 8.0, 9.0]);
    path_call(&mut vm, dst, "rewind", "()V", &[]);
    empty(&mut vm, dst);
    assert_eq!(path_bounds(&mut vm, src), [1.0, 2.0, 8.0, 9.0]);
}

fn rect_new(vm: &mut Vm, l: i32, t: i32, r: i32, b: i32) -> u32 {
    let rect = vm.alloc_object("Landroid/graphics/Rect;").unwrap();
    vm.call_instance(
        rect,
        "<init>",
        "(IIII)V",
        &[rect, l as u32, t as u32, r as u32, b as u32],
    )
    .unwrap();
    rect
}

fn rect_vals(vm: &Vm, rect: u32) -> [i32; 4] {
    let obj = vm.object(rect).unwrap();
    let mut out = [0i32; 4];
    for (i, name) in ["left", "top", "right", "bottom"].iter().enumerate() {
        let key = (
            "Landroid/graphics/Rect;".to_string(),
            name.to_string(),
            "I".to_string(),
        );
        out[i] = obj.fields.get(&key).copied().unwrap_or(0) as i32;
    }
    out
}

fn region_new(vm: &mut Vm) -> u32 {
    let r = vm.alloc_object("Landroid/graphics/Region;").unwrap();
    vm.call_instance(r, "<init>", "()V", &[r]).unwrap();
    r
}

fn region_rect(vm: &mut Vm, l: i32, t: i32, r: i32, b: i32) -> u32 {
    let rect = rect_new(vm, l, t, r, b);
    let rgn = vm.alloc_object("Landroid/graphics/Region;").unwrap();
    vm.call_instance(rgn, "<init>", "(Landroid/graphics/Rect;)V", &[rgn, rect])
        .unwrap();
    rgn
}

fn region_call(vm: &mut Vm, r: u32, name: &str, sig: &str, extra: &[u32]) -> Outcome {
    let mut args = vec![r];
    args.extend_from_slice(extra);
    match vm.call_instance(r, name, sig, &args) {
        Ok(o) => o,
        Err(VmError::UncaughtException(ex)) => {
            panic!("{name}{sig} threw {:?}", vm.object_class(ex))
        }
        Err(e) => panic!("{name}{sig} failed: {e:?}"),
    }
}

fn region_bounds(vm: &mut Vm, r: u32) -> [i32; 4] {
    match region_call(vm, r, "getBounds", "()Landroid/graphics/Rect;", &[]) {
        Outcome::ReturnObject(rect) => rect_vals(vm, rect),
        other => panic!("getBounds returned {other:?}"),
    }
}

fn region_contains(vm: &mut Vm, r: u32, x: i32, y: i32) -> bool {
    region_call(vm, r, "contains", "(II)Z", &[x as u32, y as u32]) == Outcome::ReturnInt(1)
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn region_basics() {
    let (_dex, mut vm) = load();
    let _ = vm.alloc_object("Landroid/graphics/Region$Op;").unwrap();
    let op_of = |vm: &Vm, name: &str| {
        vm.get_static(
            "Landroid/graphics/Region$Op;",
            name,
            "Landroid/graphics/Region$Op;",
        )
    };
    let (diff, inter, union, xor, rev_diff, replace) = (
        op_of(&vm, "DIFFERENCE"),
        op_of(&vm, "INTERSECT"),
        op_of(&vm, "UNION"),
        op_of(&vm, "XOR"),
        op_of(&vm, "REVERSE_DIFFERENCE"),
        op_of(&vm, "REPLACE"),
    );

    // Empty state and bounds.
    let r = region_new(&mut vm);
    assert_eq!(
        region_call(&mut vm, r, "isEmpty", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        region_call(&mut vm, r, "isRect", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        region_call(&mut vm, r, "isComplex", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(region_bounds(&mut vm, r), [0, 0, 0, 0]);
    let probe = rect_new(&mut vm, 9, 9, 9, 9);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "getBounds",
            "(Landroid/graphics/Rect;)Z",
            &[probe]
        ),
        Outcome::ReturnInt(0)
    );
    assert_eq!(rect_vals(&vm, probe), [0, 0, 0, 0]);

    // Rect ctor + contains (right/bottom exclusive).
    let r = region_rect(&mut vm, 1, 2, 11, 12);
    assert_eq!(
        region_call(&mut vm, r, "isRect", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    assert_eq!(region_bounds(&mut vm, r), [1, 2, 11, 12]);
    assert!(region_contains(&mut vm, r, 1, 2));
    assert!(region_contains(&mut vm, r, 10, 11));
    assert!(!region_contains(&mut vm, r, 11, 12));
    assert!(!region_contains(&mut vm, r, 0, 2));

    // (IIII) ctor, degenerate set, setEmpty.
    let r = vm.alloc_object("Landroid/graphics/Region;").unwrap();
    vm.call_instance(r, "<init>", "(IIII)V", &[r, 0, 0, 10, 10])
        .unwrap();
    assert_eq!(region_bounds(&mut vm, r), [0, 0, 10, 10]);
    assert_eq!(
        region_call(&mut vm, r, "set", "(IIII)Z", &[5, 5, 5, 9]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        region_call(&mut vm, r, "isEmpty", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    region_call(&mut vm, r, "set", "(IIII)Z", &[0, 0, 4, 4]);
    region_call(&mut vm, r, "setEmpty", "()V", &[]);
    assert_eq!(
        region_call(&mut vm, r, "isEmpty", "()Z", &[]),
        Outcome::ReturnInt(1)
    );

    // Copy ctor + set(Region) + equals.
    let src = region_rect(&mut vm, 0, 0, 10, 10);
    let copy = vm.alloc_object("Landroid/graphics/Region;").unwrap();
    vm.call_instance(copy, "<init>", "(Landroid/graphics/Region;)V", &[copy, src])
        .unwrap();
    assert_eq!(region_bounds(&mut vm, copy), [0, 0, 10, 10]);
    assert_eq!(region_bounds(&mut vm, src), [0, 0, 10, 10]);
    // This dex's Region does not override equals(): identity semantics.
    assert_eq!(
        region_call(&mut vm, copy, "equals", "(Ljava/lang/Object;)Z", &[copy]),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        region_call(&mut vm, copy, "equals", "(Ljava/lang/Object;)Z", &[src]),
        Outcome::ReturnInt(0)
    );
    region_call(&mut vm, copy, "set", "(IIII)Z", &[0, 0, 3, 3]);
    assert_eq!(
        region_call(&mut vm, copy, "equals", "(Ljava/lang/Object;)Z", &[src]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(region_bounds(&mut vm, src), [0, 0, 10, 10]);

    // UNION with a Rect (instance op form): L shape, complex.
    let r = region_rect(&mut vm, 0, 0, 10, 10);
    let rect = rect_new(&mut vm, 5, 5, 15, 15);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "op",
            "(Landroid/graphics/Rect;Landroid/graphics/Region$Op;)Z",
            &[rect, union]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(region_bounds(&mut vm, r), [0, 0, 15, 15]);
    assert_eq!(
        region_call(&mut vm, r, "isComplex", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    assert!(region_contains(&mut vm, r, 12, 12));
    assert!(region_contains(&mut vm, r, 7, 7));
    assert!(!region_contains(&mut vm, r, 12, 2));
    assert!(!region_contains(&mut vm, r, 2, 12));

    // INTERSECT via op(Rect, Region, Op).
    let a = region_rect(&mut vm, 0, 0, 10, 10);
    let b = region_rect(&mut vm, 7, 0, 20, 20);
    let dst = region_new(&mut vm);
    let rect = rect_new(&mut vm, 5, 5, 15, 15);
    assert_eq!(
        region_call(
            &mut vm,
            dst,
            "op",
            "(Landroid/graphics/Rect;Landroid/graphics/Region;Landroid/graphics/Region$Op;)Z",
            &[rect, b, inter]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(region_bounds(&mut vm, dst), [7, 5, 15, 15]);
    assert_eq!(
        region_call(&mut vm, dst, "isRect", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    let _ = a;

    // DIFFERENCE punches a hole.
    let r = region_rect(&mut vm, 0, 0, 10, 10);
    let hole = rect_new(&mut vm, 3, 3, 7, 7);
    region_call(
        &mut vm,
        r,
        "op",
        "(Landroid/graphics/Rect;Landroid/graphics/Region$Op;)Z",
        &[hole, diff],
    );
    assert!(!region_contains(&mut vm, r, 5, 5));
    assert!(region_contains(&mut vm, r, 0, 0));
    assert!(region_contains(&mut vm, r, 9, 9));
    assert_eq!(region_bounds(&mut vm, r), [0, 0, 10, 10]);

    // XOR and REVERSE_DIFFERENCE via op(Region, Region, Op); REPLACE copies B.
    let a = region_rect(&mut vm, 0, 0, 10, 10);
    let b = region_rect(&mut vm, 5, 0, 15, 10);
    let dst = region_new(&mut vm);
    region_call(
        &mut vm,
        dst,
        "op",
        "(Landroid/graphics/Region;Landroid/graphics/Region;Landroid/graphics/Region$Op;)Z",
        &[a, b, xor],
    );
    assert!(region_contains(&mut vm, dst, 2, 5));
    assert!(region_contains(&mut vm, dst, 12, 5));
    assert!(!region_contains(&mut vm, dst, 7, 5));
    assert_eq!(region_bounds(&mut vm, dst), [0, 0, 15, 10]);
    region_call(
        &mut vm,
        dst,
        "op",
        "(Landroid/graphics/Region;Landroid/graphics/Region;Landroid/graphics/Region$Op;)Z",
        &[a, b, rev_diff],
    );
    assert!(region_contains(&mut vm, dst, 12, 5));
    assert!(!region_contains(&mut vm, dst, 2, 5));
    assert_eq!(region_bounds(&mut vm, dst), [10, 0, 15, 10]);
    region_call(
        &mut vm,
        dst,
        "op",
        "(Landroid/graphics/Region;Landroid/graphics/Region;Landroid/graphics/Region$Op;)Z",
        &[a, b, replace],
    );
    assert_eq!(region_bounds(&mut vm, dst), [5, 0, 15, 10]);

    // op(Region, Op) instance form.
    let r = region_rect(&mut vm, 0, 0, 5, 5);
    let other = region_rect(&mut vm, 5, 0, 10, 5);
    region_call(
        &mut vm,
        r,
        "op",
        "(Landroid/graphics/Region;Landroid/graphics/Region$Op;)Z",
        &[other, union],
    );
    assert_eq!(region_bounds(&mut vm, r), [0, 0, 10, 5]);
    assert_eq!(
        region_call(&mut vm, r, "isRect", "()Z", &[]),
        Outcome::ReturnInt(1)
    );

    // quickContains only guaranteed for single-rect regions; quickReject by bounds.
    let r = region_rect(&mut vm, 0, 0, 10, 10);
    let inner = rect_new(&mut vm, 2, 2, 8, 8);
    let outer = rect_new(&mut vm, 0, 0, 20, 20);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "quickContains",
            "(Landroid/graphics/Rect;)Z",
            &[inner]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "quickContains",
            "(Landroid/graphics/Rect;)Z",
            &[outer]
        ),
        Outcome::ReturnInt(0)
    );
    let far = rect_new(&mut vm, 20, 20, 30, 30);
    let near = rect_new(&mut vm, 5, 5, 20, 20);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "quickReject",
            "(Landroid/graphics/Rect;)Z",
            &[far]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "quickReject",
            "(Landroid/graphics/Rect;)Z",
            &[near]
        ),
        Outcome::ReturnInt(0)
    );
    let far_rgn = region_rect(&mut vm, 20, 20, 30, 30);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "quickReject",
            "(Landroid/graphics/Region;)Z",
            &[far_rgn]
        ),
        Outcome::ReturnInt(1)
    );
    let empty_rgn = region_new(&mut vm);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "quickReject",
            "(Landroid/graphics/Region;)Z",
            &[empty_rgn]
        ),
        Outcome::ReturnInt(1)
    );

    // translate in place and into dst. (scale() was removed from Region
    // in the newer framework revision this dex was built from.)
    let r = region_rect(&mut vm, 0, 0, 10, 10);
    region_call(&mut vm, r, "translate", "(II)V", &[3, (-2i32) as u32]);
    assert_eq!(region_bounds(&mut vm, r), [3, -2, 13, 8]);
    let dst = region_new(&mut vm);
    region_call(
        &mut vm,
        r,
        "translate",
        "(IILandroid/graphics/Region;)V",
        &[1, 1, dst],
    );
    assert_eq!(region_bounds(&mut vm, dst), [4, -1, 14, 9]);
    assert_eq!(region_bounds(&mut vm, r), [3, -2, 13, 8]);

    // setPath: rectilinear path becomes the exact rect.
    let clip = region_rect(&mut vm, 0, 0, 100, 100);
    let p = path_new(&mut vm);
    path_call(&mut vm, p, "moveTo", "(FF)V", &[fb(2.0), fb(3.0)]);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(12.0), fb(3.0)]);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(12.0), fb(13.0)]);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(2.0), fb(13.0)]);
    path_call(&mut vm, p, "close", "()V", &[]);
    let r = region_new(&mut vm);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "setPath",
            "(Landroid/graphics/Path;Landroid/graphics/Region;)Z",
            &[p, clip]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(region_bounds(&mut vm, r), [2, 3, 12, 13]);
    assert_eq!(
        region_call(&mut vm, r, "isRect", "()Z", &[]),
        Outcome::ReturnInt(1)
    );

    // setPath intersects with the clip region.
    let clip2 = region_rect(&mut vm, 5, 0, 8, 100);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "setPath",
            "(Landroid/graphics/Path;Landroid/graphics/Region;)Z",
            &[p, clip2]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(region_bounds(&mut vm, r), [5, 3, 8, 13]);
    assert!(!region_contains(&mut vm, r, 4, 5));
    assert!(region_contains(&mut vm, r, 6, 5));

    // setPath triangle: pixel-center coverage.
    let tri = path_new(&mut vm);
    path_call(&mut vm, tri, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, tri, "lineTo", "(FF)V", &[fb(10.0), fb(0.0)]);
    path_call(&mut vm, tri, "lineTo", "(FF)V", &[fb(0.0), fb(10.0)]);
    path_call(&mut vm, tri, "close", "()V", &[]);
    region_call(
        &mut vm,
        r,
        "setPath",
        "(Landroid/graphics/Path;Landroid/graphics/Region;)Z",
        &[tri, clip],
    );
    assert!(region_contains(&mut vm, r, 1, 1));
    assert!(region_contains(&mut vm, r, 8, 0));
    assert!(!region_contains(&mut vm, r, 8, 8));
    assert!(!region_contains(&mut vm, r, 9, 0));
    assert_eq!(region_bounds(&mut vm, r), [0, 0, 9, 9]);

    // Winding hole: outer CW + inner CCW cancels under WINDING.
    let donut = path_new(&mut vm);
    path_call(&mut vm, donut, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, donut, "lineTo", "(FF)V", &[fb(20.0), fb(0.0)]);
    path_call(&mut vm, donut, "lineTo", "(FF)V", &[fb(20.0), fb(20.0)]);
    path_call(&mut vm, donut, "lineTo", "(FF)V", &[fb(0.0), fb(20.0)]);
    path_call(&mut vm, donut, "close", "()V", &[]);
    path_call(&mut vm, donut, "moveTo", "(FF)V", &[fb(5.0), fb(5.0)]);
    path_call(&mut vm, donut, "lineTo", "(FF)V", &[fb(5.0), fb(15.0)]);
    path_call(&mut vm, donut, "lineTo", "(FF)V", &[fb(15.0), fb(15.0)]);
    path_call(&mut vm, donut, "lineTo", "(FF)V", &[fb(15.0), fb(5.0)]);
    path_call(&mut vm, donut, "close", "()V", &[]);
    region_call(
        &mut vm,
        r,
        "setPath",
        "(Landroid/graphics/Path;Landroid/graphics/Region;)Z",
        &[donut, clip],
    );
    assert!(region_contains(&mut vm, r, 2, 2));
    assert!(!region_contains(&mut vm, r, 10, 10));
    assert_eq!(region_bounds(&mut vm, r), [0, 0, 20, 20]);

    // Empty path: normal fill empties; inverse fill yields the clip.
    let empty_path = path_new(&mut vm);
    let inv = vm.get_static(
        "Landroid/graphics/Path$FillType;",
        "INVERSE_WINDING",
        "Landroid/graphics/Path$FillType;",
    );
    path_call(
        &mut vm,
        empty_path,
        "setFillType",
        "(Landroid/graphics/Path$FillType;)V",
        &[inv],
    );
    let clip3 = region_rect(&mut vm, 1, 1, 6, 6);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "setPath",
            "(Landroid/graphics/Path;Landroid/graphics/Region;)Z",
            &[empty_path, clip3]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(region_bounds(&mut vm, r), [1, 1, 6, 6]);
    let plain_empty = path_new(&mut vm);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "setPath",
            "(Landroid/graphics/Path;Landroid/graphics/Region;)Z",
            &[plain_empty, clip3]
        ),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        region_call(&mut vm, r, "isEmpty", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    // Empty clip empties regardless of the path.
    let empty_clip = region_new(&mut vm);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "setPath",
            "(Landroid/graphics/Path;Landroid/graphics/Region;)Z",
            &[tri, empty_clip]
        ),
        Outcome::ReturnInt(0)
    );

    // getBoundaryPath: simple rect region and empty region.
    let r = region_rect(&mut vm, 2, 3, 12, 13);
    let bp = path_new(&mut vm);
    assert_eq!(
        region_call(
            &mut vm,
            r,
            "getBoundaryPath",
            "(Landroid/graphics/Path;)Z",
            &[bp]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(path_bounds(&mut vm, bp), [2.0, 3.0, 12.0, 13.0]);
    let empty_rgn = region_new(&mut vm);
    let bp2 = path_new(&mut vm);
    assert_eq!(
        region_call(
            &mut vm,
            empty_rgn,
            "getBoundaryPath",
            "(Landroid/graphics/Path;)Z",
            &[bp2]
        ),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        path_call(&mut vm, bp2, "isEmpty", "()Z", &[]),
        Outcome::ReturnInt(1)
    );

    // RegionIterator walks canonical rects in band order.
    let r = region_rect(&mut vm, 0, 0, 10, 10);
    let rect = rect_new(&mut vm, 5, 5, 15, 15);
    region_call(
        &mut vm,
        r,
        "op",
        "(Landroid/graphics/Rect;Landroid/graphics/Region$Op;)Z",
        &[rect, union],
    );
    let iter = vm
        .alloc_object("Landroid/graphics/RegionIterator;")
        .unwrap();
    vm.call_instance(iter, "<init>", "(Landroid/graphics/Region;)V", &[iter, r])
        .unwrap();
    let probe = rect_new(&mut vm, 9, 9, 9, 9);
    for want in [[0, 0, 10, 5], [0, 5, 15, 10], [5, 10, 15, 15]] {
        assert_eq!(
            vm.call_instance(iter, "next", "(Landroid/graphics/Rect;)Z", &[iter, probe])
                .unwrap(),
            Outcome::ReturnInt(1)
        );
        assert_eq!(rect_vals(&vm, probe), want);
    }
    assert_eq!(
        vm.call_instance(iter, "next", "(Landroid/graphics/Rect;)Z", &[iter, probe])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(rect_vals(&vm, probe), [5, 10, 15, 15]);

    // Parcel round-trip through CREATOR (complex and empty regions).
    let parcel = obtain_parcel(&mut vm);
    region_call(
        &mut vm,
        r,
        "writeToParcel",
        "(Landroid/os/Parcel;I)V",
        &[parcel, 0],
    );
    vm.call_instance(parcel, "setDataPosition", "(I)V", &[parcel, 0])
        .unwrap();
    let creator = vm.get_static(
        "Landroid/graphics/Region;",
        "CREATOR",
        "Landroid/os/Parcelable$Creator;",
    );
    assert_ne!(creator, 0);
    let restored = match vm
        .call_instance(
            creator,
            "createFromParcel",
            "(Landroid/os/Parcel;)Landroid/graphics/Region;",
            &[creator, parcel],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("createFromParcel returned {other:?}"),
    };
    assert_eq!(region_bounds(&mut vm, restored), [0, 0, 15, 15]);
    assert!(region_contains(&mut vm, restored, 12, 12));

    let empty_rgn = region_new(&mut vm);
    let parcel2 = obtain_parcel(&mut vm);
    region_call(
        &mut vm,
        empty_rgn,
        "writeToParcel",
        "(Landroid/os/Parcel;I)V",
        &[parcel2, 0],
    );
    vm.call_instance(parcel2, "setDataPosition", "(I)V", &[parcel2, 0])
        .unwrap();
    let restored_empty = match vm
        .call_instance(
            creator,
            "createFromParcel",
            "(Landroid/os/Parcel;)Landroid/graphics/Region;",
            &[creator, parcel2],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("createFromParcel returned {other:?}"),
    };
    assert_eq!(
        region_call(&mut vm, restored_empty, "isEmpty", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
}

fn pm_new(vm: &mut Vm) -> u32 {
    let pm = vm.alloc_object("Landroid/graphics/PathMeasure;").unwrap();
    vm.call_instance(pm, "<init>", "()V", &[pm]).unwrap();
    pm
}

fn pm_for_path(vm: &mut Vm, p: u32, force_closed: bool) -> u32 {
    let pm = vm.alloc_object("Landroid/graphics/PathMeasure;").unwrap();
    vm.call_instance(
        pm,
        "<init>",
        "(Landroid/graphics/Path;Z)V",
        &[pm, p, force_closed as u32],
    )
    .unwrap();
    pm
}

fn pm_call(vm: &mut Vm, pm: u32, name: &str, sig: &str, extra: &[u32]) -> Outcome {
    let mut args = vec![pm];
    args.extend_from_slice(extra);
    match vm.call_instance(pm, name, sig, &args) {
        Ok(o) => o,
        Err(VmError::UncaughtException(ex)) => {
            panic!("{name}{sig} threw {:?}", vm.object_class(ex))
        }
        Err(e) => panic!("{name}{sig} failed: {e:?}"),
    }
}

fn pm_float(outcome: Outcome) -> f32 {
    match outcome {
        Outcome::ReturnInt(bits) => f32::from_bits(bits as u32),
        other => panic!("expected float return, got {other:?}"),
    }
}

fn pm_len(vm: &mut Vm, pm: u32) -> f32 {
    pm_float(pm_call(vm, pm, "getLength", "()F", &[]))
}

fn pm_pos_tan(vm: &mut Vm, pm: u32, d: f32) -> (bool, [f32; 2], [f32; 2]) {
    let pos = vm.alloc_array("[F", 2).unwrap();
    let tan = vm.alloc_array("[F", 2).unwrap();
    for h in [pos, tan] {
        vm.array_set_at(h, 0, 99.0f32.to_bits() as u64).unwrap();
        vm.array_set_at(h, 1, 99.0f32.to_bits() as u64).unwrap();
    }
    let ok = pm_call(vm, pm, "getPosTan", "(F[F[F)Z", &[fb(d), pos, tan]) == Outcome::ReturnInt(1);
    let read = |h: u32| {
        [
            f32::from_bits(vm.array_get_at(h, 0).unwrap() as u32),
            f32::from_bits(vm.array_get_at(h, 1).unwrap() as u32),
        ]
    };
    (ok, read(pos), read(tan))
}

fn pm_close(got: f32, want: f32, eps: f32) {
    assert!(
        (got - want).abs() < eps,
        "float mismatch: got {got}, want {want} (eps {eps})"
    );
}

fn pm_close2(got: [f32; 2], want: [f32; 2], eps: f32) {
    pm_close(got[0], want[0], eps);
    pm_close(got[1], want[1], eps);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn pathmeasure_basics() {
    let (_dex, mut vm) = load();

    // Empty measure: everything is a no-op / false.
    let pm = pm_new(&mut vm);
    assert_eq!(pm_len(&mut vm, pm), 0.0);
    assert_eq!(
        pm_call(&mut vm, pm, "isClosed", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        pm_call(&mut vm, pm, "nextContour", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    let (ok, pos, tan) = pm_pos_tan(&mut vm, pm, 0.0);
    assert!(!ok);
    assert_eq!(pos, [99.0, 99.0]);
    assert_eq!(tan, [99.0, 99.0]);
    let m = mat_new(&mut vm);
    assert_eq!(
        pm_call(
            &mut vm,
            pm,
            "getMatrix",
            "(FLandroid/graphics/Matrix;I)Z",
            &[fb(0.0), m, 3]
        ),
        Outcome::ReturnInt(0)
    );
    let dst0 = path_new(&mut vm);
    assert_eq!(
        pm_call(
            &mut vm,
            pm,
            "getSegment",
            "(FFLandroid/graphics/Path;Z)Z",
            &[fb(0.0), fb(1.0), dst0, 1]
        ),
        Outcome::ReturnInt(0)
    );

    // Straight line (0,0)->(3,4): length 5, pinned sampling at both ends.
    let p = path_new(&mut vm);
    path_call(&mut vm, p, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, p, "lineTo", "(FF)V", &[fb(3.0), fb(4.0)]);
    let pm = pm_for_path(&mut vm, p, false);
    assert_eq!(pm_len(&mut vm, pm), 5.0);
    assert_eq!(
        pm_call(&mut vm, pm, "isClosed", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    let (ok, pos, tan) = pm_pos_tan(&mut vm, pm, 0.0);
    assert!(ok);
    pm_close2(pos, [0.0, 0.0], 1e-6);
    pm_close2(tan, [0.6, 0.8], 1e-6);
    let (ok, pos, tan) = pm_pos_tan(&mut vm, pm, 2.5);
    assert!(ok);
    pm_close2(pos, [1.5, 2.0], 1e-6);
    pm_close2(tan, [0.6, 0.8], 1e-6);
    let (ok, pos, _) = pm_pos_tan(&mut vm, pm, 100.0);
    assert!(ok);
    pm_close2(pos, [3.0, 4.0], 1e-4);
    let (ok, pos, _) = pm_pos_tan(&mut vm, pm, -5.0);
    assert!(ok);
    pm_close2(pos, [0.0, 0.0], 1e-6);
    // Null arrays are accepted.
    assert_eq!(
        pm_call(&mut vm, pm, "getPosTan", "(F[F[F)Z", &[fb(1.0), 0, 0]),
        Outcome::ReturnInt(1)
    );
    // Short arrays throw from the Java wrapper.
    let short = vm.alloc_array("[F", 1).unwrap();
    match vm.call_instance(pm, "getPosTan", "(F[F[F)Z", &[pm, fb(0.0), short, 0]) {
        Err(VmError::UncaughtException(ex)) => {
            assert_eq!(
                vm.object_class(ex),
                Some("Ljava/lang/ArrayIndexOutOfBoundsException;")
            );
        }
        other => panic!("short array getPosTan returned {other:?}"),
    }

    // getMatrix flag combinations at d=2.5 (pos (1.5,2), tan (0.6,0.8)).
    let get_mat = |vm: &mut Vm, pm: u32, flags: u32| {
        let m = mat_new(vm);
        assert_eq!(
            pm_call(
                vm,
                pm,
                "getMatrix",
                "(FLandroid/graphics/Matrix;I)Z",
                &[fb(2.5), m, flags]
            ),
            Outcome::ReturnInt(1)
        );
        mat_values(vm, m)
    };
    let v = get_mat(&mut vm, pm, 3);
    pm_close(v[0], 0.6, 1e-6);
    pm_close(v[1], -0.8, 1e-6);
    pm_close(v[2], 1.5, 1e-6);
    pm_close(v[3], 0.8, 1e-6);
    pm_close(v[4], 0.6, 1e-6);
    pm_close(v[5], 2.0, 1e-6);
    assert_eq!([v[6], v[7], v[8]], [0.0, 0.0, 1.0]);
    let v = get_mat(&mut vm, pm, 1);
    assert_eq!(
        [v[0], v[1], v[3], v[4], v[6], v[7], v[8]],
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0]
    );
    pm_close(v[2], 1.5, 1e-6);
    pm_close(v[5], 2.0, 1e-6);
    let v = get_mat(&mut vm, pm, 2);
    pm_close(v[0], 0.6, 1e-6);
    pm_close(v[1], -0.8, 1e-6);
    assert_eq!([v[2], v[5]], [0.0, 0.0]);
    let v = get_mat(&mut vm, pm, 0);
    assert_eq!(v, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);

    // getSegment over an L-shaped path (0,0)->(10,0)->(10,10), length 20.
    let lp = path_new(&mut vm);
    path_call(&mut vm, lp, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, lp, "lineTo", "(FF)V", &[fb(10.0), fb(0.0)]);
    path_call(&mut vm, lp, "lineTo", "(FF)V", &[fb(10.0), fb(10.0)]);
    let lpm = pm_for_path(&mut vm, lp, false);
    assert_eq!(pm_len(&mut vm, lpm), 20.0);

    let dst = path_new(&mut vm);
    assert_eq!(
        pm_call(
            &mut vm,
            lpm,
            "getSegment",
            "(FFLandroid/graphics/Path;Z)Z",
            &[fb(5.0), fb(15.0), dst, 1]
        ),
        Outcome::ReturnInt(1)
    );
    let dpm = pm_for_path(&mut vm, dst, false);
    assert_eq!(pm_len(&mut vm, dpm), 10.0);
    let (ok, pos, _) = pm_pos_tan(&mut vm, dpm, 0.0);
    assert!(ok);
    pm_close2(pos, [5.0, 0.0], 1e-4);
    let (ok, pos, tan) = pm_pos_tan(&mut vm, dpm, 7.5);
    assert!(ok);
    pm_close2(pos, [10.0, 2.5], 1e-4);
    pm_close2(tan, [0.0, 1.0], 1e-6);

    // Without startWithMoveTo the first lineTo lands at (0,0) on an empty dst.
    let dst2 = path_new(&mut vm);
    assert_eq!(
        pm_call(
            &mut vm,
            lpm,
            "getSegment",
            "(FFLandroid/graphics/Path;Z)Z",
            &[fb(5.0), fb(15.0), dst2, 0]
        ),
        Outcome::ReturnInt(1)
    );
    let dpm2 = pm_for_path(&mut vm, dst2, false);
    pm_close(pm_len(&mut vm, dpm2), 15.0, 1e-4);
    let (ok, pos, _) = pm_pos_tan(&mut vm, dpm2, 0.0);
    assert!(ok);
    pm_close2(pos, [0.0, 0.0], 1e-6);

    // Reversed / empty ranges return false and leave dst untouched.
    assert_eq!(
        pm_call(
            &mut vm,
            lpm,
            "getSegment",
            "(FFLandroid/graphics/Path;Z)Z",
            &[fb(15.0), fb(5.0), dst2, 1]
        ),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        pm_call(
            &mut vm,
            lpm,
            "getSegment",
            "(FFLandroid/graphics/Path;Z)Z",
            &[fb(5.0), fb(5.0), dst2, 1]
        ),
        Outcome::ReturnInt(0)
    );
    pm_close(pm_len(&mut vm, dpm2), 15.0, 1e-4);

    // Out-of-range distances pin to the full contour.
    let dst3 = path_new(&mut vm);
    assert_eq!(
        pm_call(
            &mut vm,
            lpm,
            "getSegment",
            "(FFLandroid/graphics/Path;Z)Z",
            &[fb(-10.0), fb(100.0), dst3, 1]
        ),
        Outcome::ReturnInt(1)
    );
    let dst3pm = pm_for_path(&mut vm, dst3, false);
    pm_close(pm_len(&mut vm, dst3pm), 20.0, 1e-4);

    // getSegment appends to a non-empty dst.
    let dst4 = path_new(&mut vm);
    path_call(&mut vm, dst4, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, dst4, "lineTo", "(FF)V", &[fb(1.0), fb(0.0)]);
    let hpm = pm_for_path(&mut vm, lp, false);
    assert_eq!(
        pm_call(
            &mut vm,
            hpm,
            "getSegment",
            "(FFLandroid/graphics/Path;Z)Z",
            &[fb(0.0), fb(5.0), dst4, 0]
        ),
        Outcome::ReturnInt(1)
    );
    let dst4pm = pm_for_path(&mut vm, dst4, false);
    pm_close(pm_len(&mut vm, dst4pm), 5.0, 1e-4);

    // Quadratic (0,0) Q(0,10)(10,10): chopped-chord length and tangents.
    let qp = path_new(&mut vm);
    path_call(&mut vm, qp, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(
        &mut vm,
        qp,
        "quadTo",
        "(FFFF)V",
        &[fb(0.0), fb(10.0), fb(10.0), fb(10.0)],
    );
    let qpm = pm_for_path(&mut vm, qp, false);
    let qlen = pm_len(&mut vm, qpm);
    assert!(qlen > 16.0 && qlen < 16.4, "quad length {qlen}");
    let (ok, pos, tan) = pm_pos_tan(&mut vm, qpm, 0.0);
    assert!(ok);
    pm_close2(pos, [0.0, 0.0], 1e-6);
    pm_close2(tan, [0.0, 1.0], 1e-6);
    let (ok, pos, _) = pm_pos_tan(&mut vm, qpm, qlen);
    assert!(ok);
    pm_close2(pos, [10.0, 10.0], 1e-3);
    let (ok, pos, tan) = pm_pos_tan(&mut vm, qpm, qlen / 2.0);
    assert!(ok);
    pm_close2(pos, [2.5, 7.5], 0.1);
    pm_close2(
        tan,
        [
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        ],
        0.05,
    );

    // Half of the quad as a segment ends at the curve midpoint.
    let qdst = path_new(&mut vm);
    assert_eq!(
        pm_call(
            &mut vm,
            qpm,
            "getSegment",
            "(FFLandroid/graphics/Path;Z)Z",
            &[fb(0.0), fb(qlen / 2.0), qdst, 1]
        ),
        Outcome::ReturnInt(1)
    );
    let qdpm = pm_for_path(&mut vm, qdst, false);
    let qdlen = pm_len(&mut vm, qdpm);
    assert!(
        (qdlen - qlen / 2.0).abs() < 0.2,
        "quad segment length {qdlen} vs {qlen}"
    );
    let (ok, pos, _) = pm_pos_tan(&mut vm, qdpm, qdlen);
    assert!(ok);
    pm_close2(pos, [2.5, 7.5], 0.1);

    // Cubic (0,0) C(0,10)(10,10)(10,0): end tangents and symmetric midpoint.
    let cp = path_new(&mut vm);
    path_call(&mut vm, cp, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(
        &mut vm,
        cp,
        "cubicTo",
        "(FFFFFF)V",
        &[fb(0.0), fb(10.0), fb(10.0), fb(10.0), fb(10.0), fb(0.0)],
    );
    let cpm = pm_for_path(&mut vm, cp, false);
    let clen = pm_len(&mut vm, cpm);
    assert!(clen > 19.0 && clen < 20.5, "cubic length {clen}");
    let (ok, _, tan) = pm_pos_tan(&mut vm, cpm, 0.0);
    assert!(ok);
    pm_close2(tan, [0.0, 1.0], 1e-6);
    let (ok, pos, tan) = pm_pos_tan(&mut vm, cpm, clen);
    assert!(ok);
    pm_close2(pos, [10.0, 0.0], 1e-3);
    pm_close2(tan, [0.0, -1.0], 1e-3);
    let (ok, pos, tan) = pm_pos_tan(&mut vm, cpm, clen / 2.0);
    assert!(ok);
    pm_close2(pos, [5.0, 7.5], 0.1);
    pm_close2(tan, [1.0, 0.0], 0.05);

    // The second half of the cubic as a segment via mid-curve chop.
    let cdst = path_new(&mut vm);
    assert_eq!(
        pm_call(
            &mut vm,
            cpm,
            "getSegment",
            "(FFLandroid/graphics/Path;Z)Z",
            &[fb(clen / 2.0), fb(clen), cdst, 1]
        ),
        Outcome::ReturnInt(1)
    );
    let cdpm = pm_for_path(&mut vm, cdst, false);
    let cdlen = pm_len(&mut vm, cdpm);
    assert!(
        (cdlen - clen / 2.0).abs() < 0.2,
        "cubic segment length {cdlen} vs {clen}"
    );
    let (ok, pos, _) = pm_pos_tan(&mut vm, cdpm, 0.0);
    assert!(ok);
    pm_close2(pos, [5.0, 7.5], 0.1);
    let (ok, pos, _) = pm_pos_tan(&mut vm, cdpm, cdlen);
    assert!(ok);
    pm_close2(pos, [10.0, 0.0], 0.05);

    // Closed triangle: the closing segment is measured.
    let tp = path_new(&mut vm);
    path_call(&mut vm, tp, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, tp, "lineTo", "(FF)V", &[fb(10.0), fb(0.0)]);
    path_call(&mut vm, tp, "lineTo", "(FF)V", &[fb(10.0), fb(10.0)]);
    path_call(&mut vm, tp, "close", "()V", &[]);
    let tpm = pm_for_path(&mut vm, tp, false);
    assert_eq!(
        pm_call(&mut vm, tpm, "isClosed", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    pm_close(pm_len(&mut vm, tpm), 34.1421, 1e-3);
    let (ok, pos, tan) = pm_pos_tan(&mut vm, tpm, 25.0);
    assert!(ok);
    pm_close2(pos, [6.4645, 6.4645], 1e-3);
    pm_close2(
        tan,
        [
            -std::f32::consts::FRAC_1_SQRT_2,
            -std::f32::consts::FRAC_1_SQRT_2,
        ],
        1e-5,
    );

    // forceClosed on the unclosed triangle adds the same closing segment.
    let tp2 = path_new(&mut vm);
    path_call(&mut vm, tp2, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, tp2, "lineTo", "(FF)V", &[fb(10.0), fb(0.0)]);
    path_call(&mut vm, tp2, "lineTo", "(FF)V", &[fb(10.0), fb(10.0)]);
    let fpm = pm_for_path(&mut vm, tp2, true);
    assert_eq!(
        pm_call(&mut vm, fpm, "isClosed", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    pm_close(pm_len(&mut vm, fpm), 34.1421, 1e-3);
    let upm = pm_for_path(&mut vm, tp2, false);
    assert_eq!(
        pm_call(&mut vm, upm, "isClosed", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(pm_len(&mut vm, upm), 20.0);

    // Multiple contours: advance one by one until exhausted.
    let mp = path_new(&mut vm);
    path_call(&mut vm, mp, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, mp, "lineTo", "(FF)V", &[fb(3.0), fb(4.0)]);
    path_call(&mut vm, mp, "moveTo", "(FF)V", &[fb(100.0), fb(100.0)]);
    path_call(&mut vm, mp, "lineTo", "(FF)V", &[fb(103.0), fb(100.0)]);
    let mpm = pm_for_path(&mut vm, mp, false);
    assert_eq!(pm_len(&mut vm, mpm), 5.0);
    assert_eq!(
        pm_call(&mut vm, mpm, "nextContour", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    assert_eq!(pm_len(&mut vm, mpm), 3.0);
    let (ok, pos, _) = pm_pos_tan(&mut vm, mpm, 0.0);
    assert!(ok);
    pm_close2(pos, [100.0, 100.0], 1e-6);
    assert_eq!(
        pm_call(&mut vm, mpm, "nextContour", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(pm_len(&mut vm, mpm), 0.0);
    assert_eq!(
        pm_call(&mut vm, mpm, "nextContour", "()Z", &[]),
        Outcome::ReturnInt(0)
    );

    // setPath replaces the snapshot and resets to the first contour;
    // the measure keeps its own copy until then.
    let sp = path_new(&mut vm);
    path_call(&mut vm, sp, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, sp, "lineTo", "(FF)V", &[fb(3.0), fb(4.0)]);
    let spm = pm_for_path(&mut vm, sp, false);
    path_call(&mut vm, sp, "lineTo", "(FF)V", &[fb(3.0), fb(9.0)]);
    assert_eq!(pm_len(&mut vm, spm), 5.0);
    pm_call(
        &mut vm,
        spm,
        "setPath",
        "(Landroid/graphics/Path;Z)V",
        &[sp, 0],
    );
    assert_eq!(pm_len(&mut vm, spm), 10.0);
    pm_call(
        &mut vm,
        spm,
        "setPath",
        "(Landroid/graphics/Path;Z)V",
        &[0, 0],
    );
    assert_eq!(pm_len(&mut vm, spm), 0.0);
    let (ok, _, _) = pm_pos_tan(&mut vm, spm, 0.0);
    assert!(!ok);
}

fn paint_new(vm: &mut Vm) -> u32 {
    let p = vm.alloc_object("Landroid/graphics/Paint;").unwrap();
    vm.call_instance(p, "<init>", "()V", &[p]).unwrap();
    p
}

fn paint_call(vm: &mut Vm, p: u32, name: &str, sig: &str, extra: &[u32]) -> Outcome {
    let mut args = vec![p];
    args.extend_from_slice(extra);
    match vm.call_instance(p, name, sig, &args) {
        Ok(o) => o,
        Err(VmError::UncaughtException(ex)) => {
            panic!("{name}{sig} threw {:?}", vm.object_class(ex))
        }
        Err(e) => panic!("{name}{sig} failed: {e:?}"),
    }
}

fn paint_int(vm: &mut Vm, p: u32, name: &str) -> i32 {
    match paint_call(vm, p, name, "()I", &[]) {
        Outcome::ReturnInt(v) => v,
        other => panic!("{name} returned {other:?}"),
    }
}

fn paint_float_get(vm: &mut Vm, p: u32, name: &str) -> f32 {
    pm_float(paint_call(vm, p, name, "()F", &[]))
}

fn paint_enum_const(vm: &mut Vm, class: &str, name: &str) -> u32 {
    let _probe = vm.alloc_object(class).unwrap();
    let h = vm.get_static(class, name, class);
    assert_ne!(h, 0, "enum constant {class}->{name}");
    h
}

fn paint_metrics_floats(vm: &Vm, fm: u32) -> [f32; 5] {
    let obj = vm.object(fm).unwrap();
    let mut out = [0.0f32; 5];
    for (i, name) in ["top", "ascent", "descent", "bottom", "leading"]
        .iter()
        .enumerate()
    {
        let key = (
            "Landroid/graphics/Paint$FontMetrics;".to_string(),
            name.to_string(),
            "F".to_string(),
        );
        out[i] = f32::from_bits(obj.fields.get(&key).copied().unwrap_or(0));
    }
    out
}

fn paint_metrics_ints(vm: &Vm, fm: u32) -> [i32; 5] {
    let obj = vm.object(fm).unwrap();
    let mut out = [0i32; 5];
    for (i, name) in ["top", "ascent", "descent", "bottom", "leading"]
        .iter()
        .enumerate()
    {
        let key = (
            "Landroid/graphics/Paint$FontMetricsInt;".to_string(),
            name.to_string(),
            "I".to_string(),
        );
        out[i] = obj.fields.get(&key).copied().unwrap_or(0) as i32;
    }
    out
}

fn paint_char_array(vm: &mut Vm, s: &str) -> u32 {
    let codes: Vec<u32> = s.encode_utf16().map(u32::from).collect();
    let arr = vm.alloc_array("[C", codes.len()).unwrap();
    for (i, c) in codes.iter().enumerate() {
        vm.array_set_at(arr, i, *c as u64).unwrap();
    }
    arr
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn paint_basics() {
    let (_dex, mut vm) = load();

    // SkPaint defaults.
    let p = paint_new(&mut vm);
    assert_eq!(paint_int(&mut vm, p, "getColor"), -16777216);
    assert_eq!(paint_int(&mut vm, p, "getAlpha"), 255);
    // Java ctor: this(0) -> setFlags(flags | 256)
    assert_eq!(paint_int(&mut vm, p, "getFlags"), 256);
    assert_eq!(paint_float_get(&mut vm, p, "getTextSize"), 12.0);
    assert_eq!(paint_float_get(&mut vm, p, "getTextScaleX"), 1.0);
    assert_eq!(paint_float_get(&mut vm, p, "getTextSkewX"), 0.0);
    assert_eq!(paint_float_get(&mut vm, p, "getStrokeWidth"), 0.0);
    assert_eq!(paint_float_get(&mut vm, p, "getStrokeMiter"), 4.0);
    assert_eq!(paint_float_get(&mut vm, p, "ascent"), -12.0);
    assert_eq!(paint_float_get(&mut vm, p, "descent"), 0.0);
    let style_fill = paint_enum_const(&mut vm, "Landroid/graphics/Paint$Style;", "FILL");
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getStyle",
            "()Landroid/graphics/Paint$Style;",
            &[]
        ),
        Outcome::ReturnObject(style_fill)
    );
    let cap_butt = paint_enum_const(&mut vm, "Landroid/graphics/Paint$Cap;", "BUTT");
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getStrokeCap",
            "()Landroid/graphics/Paint$Cap;",
            &[]
        ),
        Outcome::ReturnObject(cap_butt)
    );
    let join_miter = paint_enum_const(&mut vm, "Landroid/graphics/Paint$Join;", "MITER");
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getStrokeJoin",
            "()Landroid/graphics/Paint$Join;",
            &[]
        ),
        Outcome::ReturnObject(join_miter)
    );
    let align_left = paint_enum_const(&mut vm, "Landroid/graphics/Paint$Align;", "LEFT");
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getTextAlign",
            "()Landroid/graphics/Paint$Align;",
            &[]
        ),
        Outcome::ReturnObject(align_left)
    );

    // Color/alpha/flags round trips.
    paint_call(&mut vm, p, "setColor", "(I)V", &[0x8011_2233u32]);
    assert_eq!(paint_int(&mut vm, p, "getColor"), 0x8011_2233u32 as i32);
    assert_eq!(paint_int(&mut vm, p, "getAlpha"), 0x80);
    paint_call(&mut vm, p, "setAlpha", "(I)V", &[0x40]);
    assert_eq!(paint_int(&mut vm, p, "getColor"), 0x4011_2233u32 as i32);
    assert_eq!(paint_int(&mut vm, p, "getAlpha"), 0x40);
    paint_call(&mut vm, p, "setFlags", "(I)V", &[0]);
    paint_call(&mut vm, p, "setAntiAlias", "(Z)V", &[1]);
    assert_eq!(paint_int(&mut vm, p, "getFlags"), 0x01);
    assert_eq!(
        paint_call(&mut vm, p, "isAntiAlias", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    paint_call(&mut vm, p, "setFilterBitmap", "(Z)V", &[1]);
    paint_call(&mut vm, p, "setUnderlineText", "(Z)V", &[1]);
    paint_call(&mut vm, p, "setDither", "(Z)V", &[1]);
    assert_eq!(paint_int(&mut vm, p, "getFlags"), 0x01 | 0x02 | 0x08 | 0x04);
    paint_call(&mut vm, p, "setAntiAlias", "(Z)V", &[0]);
    assert_eq!(paint_int(&mut vm, p, "getFlags"), 0x02 | 0x08 | 0x04);

    // Float properties.
    paint_call(&mut vm, p, "setTextSize", "(F)V", &[fb(20.0)]);
    assert_eq!(paint_float_get(&mut vm, p, "getTextSize"), 20.0);
    paint_call(&mut vm, p, "setTextScaleX", "(F)V", &[fb(2.0)]);
    assert_eq!(paint_float_get(&mut vm, p, "getTextScaleX"), 2.0);
    paint_call(&mut vm, p, "setTextSkewX", "(F)V", &[fb(0.25)]);
    assert_eq!(paint_float_get(&mut vm, p, "getTextSkewX"), 0.25);
    paint_call(&mut vm, p, "setStrokeWidth", "(F)V", &[fb(3.5)]);
    assert_eq!(paint_float_get(&mut vm, p, "getStrokeWidth"), 3.5);
    paint_call(&mut vm, p, "setStrokeMiter", "(F)V", &[fb(7.0)]);
    assert_eq!(paint_float_get(&mut vm, p, "getStrokeMiter"), 7.0);
    assert_eq!(paint_float_get(&mut vm, p, "ascent"), -20.0);

    // Enum setters round trip through the Java API.
    let style_stroke = paint_enum_const(&mut vm, "Landroid/graphics/Paint$Style;", "STROKE");
    paint_call(
        &mut vm,
        p,
        "setStyle",
        "(Landroid/graphics/Paint$Style;)V",
        &[style_stroke],
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getStyle",
            "()Landroid/graphics/Paint$Style;",
            &[]
        ),
        Outcome::ReturnObject(style_stroke)
    );
    let cap_round = paint_enum_const(&mut vm, "Landroid/graphics/Paint$Cap;", "ROUND");
    paint_call(
        &mut vm,
        p,
        "setStrokeCap",
        "(Landroid/graphics/Paint$Cap;)V",
        &[cap_round],
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getStrokeCap",
            "()Landroid/graphics/Paint$Cap;",
            &[]
        ),
        Outcome::ReturnObject(cap_round)
    );
    let join_bevel = paint_enum_const(&mut vm, "Landroid/graphics/Paint$Join;", "BEVEL");
    paint_call(
        &mut vm,
        p,
        "setStrokeJoin",
        "(Landroid/graphics/Paint$Join;)V",
        &[join_bevel],
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getStrokeJoin",
            "()Landroid/graphics/Paint$Join;",
            &[]
        ),
        Outcome::ReturnObject(join_bevel)
    );
    let align_center = paint_enum_const(&mut vm, "Landroid/graphics/Paint$Align;", "CENTER");
    paint_call(
        &mut vm,
        p,
        "setTextAlign",
        "(Landroid/graphics/Paint$Align;)V",
        &[align_center],
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getTextAlign",
            "()Landroid/graphics/Paint$Align;",
            &[]
        ),
        Outcome::ReturnObject(align_center)
    );

    // reset() restores SkPaint defaults; Java reset() then reapplies
    // DEFAULT_PAINT_FLAGS (DEV_KERN_TEXT_FLAG = 0x100), as in the ctor.
    paint_call(&mut vm, p, "reset", "()V", &[]);
    assert_eq!(paint_int(&mut vm, p, "getColor"), -16777216);
    assert_eq!(paint_int(&mut vm, p, "getFlags"), 256);
    assert_eq!(paint_float_get(&mut vm, p, "getTextSize"), 12.0);
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getStyle",
            "()Landroid/graphics/Paint$Style;",
            &[]
        ),
        Outcome::ReturnObject(style_fill)
    );

    // Copy constructor and set(Paint) copy the native state.
    paint_call(&mut vm, p, "setColor", "(I)V", &[0x1234_5678u32]);
    paint_call(&mut vm, p, "setTextSize", "(F)V", &[fb(30.0)]);
    let p2 = vm.alloc_object("Landroid/graphics/Paint;").unwrap();
    vm.call_instance(p2, "<init>", "(Landroid/graphics/Paint;)V", &[p2, p])
        .unwrap();
    assert_eq!(paint_int(&mut vm, p2, "getColor"), 0x1234_5678u32 as i32);
    assert_eq!(paint_float_get(&mut vm, p2, "getTextSize"), 30.0);
    paint_call(&mut vm, p2, "setColor", "(I)V", &[0x0102_0304u32]);
    assert_eq!(paint_int(&mut vm, p, "getColor"), 0x1234_5678u32 as i32);
    let p3 = paint_new(&mut vm);
    paint_call(&mut vm, p3, "set", "(Landroid/graphics/Paint;)V", &[p2]);
    assert_eq!(paint_int(&mut vm, p3, "getColor"), 0x0102_0304u32 as i32);
    assert_eq!(paint_float_get(&mut vm, p3, "getTextSize"), 30.0);

    // Text measurement model: advance = textSize * 0.5 * textScaleX.
    paint_call(&mut vm, p, "setTextSize", "(F)V", &[fb(20.0)]);
    paint_call(&mut vm, p, "setTextScaleX", "(F)V", &[fb(1.0)]);
    let hello = vm.alloc_string("hello");
    assert_eq!(
        pm_float(paint_call(
            &mut vm,
            p,
            "measureText",
            "(Ljava/lang/String;)F",
            &[hello]
        )),
        50.0
    );
    assert_eq!(
        pm_float(paint_call(
            &mut vm,
            p,
            "measureText",
            "(Ljava/lang/String;II)F",
            &[hello, 1, 4]
        )),
        30.0
    );
    let chars = paint_char_array(&mut vm, "hello");
    assert_eq!(
        pm_float(paint_call(
            &mut vm,
            p,
            "measureText",
            "([CII)F",
            &[chars, 0, 5]
        )),
        50.0
    );
    paint_call(&mut vm, p, "setTextScaleX", "(F)V", &[fb(2.0)]);
    assert_eq!(
        pm_float(paint_call(
            &mut vm,
            p,
            "measureText",
            "(Ljava/lang/String;)F",
            &[hello]
        )),
        100.0
    );
    paint_call(&mut vm, p, "setTextScaleX", "(F)V", &[fb(1.0)]);
    // Bad ranges raise the VM errors that `raise_at` maps to catchable
    // IndexOutOfBoundsException / ArrayIndexOutOfBoundsException when the
    // call comes from bytecode; direct host calls see the raw VmError.
    match vm.call_instance(
        p,
        "measureText",
        "(Ljava/lang/String;II)F",
        &[p, hello, 4, 2],
    ) {
        Err(VmError::IndexOutOfBounds(_)) => {}
        other => panic!("bad range measureText returned {other:?}"),
    }
    match vm.call_instance(p, "measureText", "([CII)F", &[p, chars, 0, 6]) {
        Err(VmError::ArrayIndexOutOfBounds { .. }) => {}
        other => panic!("bad range measureText returned {other:?}"),
    }

    // getTextWidths fills per-char advances and returns the char count.
    let widths = vm.alloc_array("[F", 5).unwrap();
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getTextWidths",
            "(Ljava/lang/String;[F)I",
            &[hello, widths]
        ),
        Outcome::ReturnInt(5)
    );
    for i in 0..5 {
        assert_eq!(
            f32::from_bits(vm.array_get_at(widths, i).unwrap() as u32),
            10.0
        );
    }
    let widths2 = vm.alloc_array("[F", 3).unwrap();
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getTextWidths",
            "([CII[F)I",
            &[chars, 1, 3, widths2]
        ),
        Outcome::ReturnInt(3)
    );

    // breakText fits whole characters into the width budget.
    let hello_world = vm.alloc_string("hello world");
    let measured = vm.alloc_array("[F", 1).unwrap();
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "breakText",
            "(Ljava/lang/String;ZF[F)I",
            &[hello_world, 1, fb(35.0), measured]
        ),
        Outcome::ReturnInt(3)
    );
    assert_eq!(
        f32::from_bits(vm.array_get_at(measured, 0).unwrap() as u32),
        30.0
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "breakText",
            "(Ljava/lang/String;ZF[F)I",
            &[hello_world, 1, fb(1000.0), measured]
        ),
        Outcome::ReturnInt(11)
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "breakText",
            "(Ljava/lang/String;ZF[F)I",
            &[hello_world, 1, fb(5.0), measured]
        ),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        f32::from_bits(vm.array_get_at(measured, 0).unwrap() as u32),
        0.0
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "breakText",
            "(Ljava/lang/String;ZF[F)I",
            &[hello, 0, fb(25.0), measured]
        ),
        Outcome::ReturnInt(2)
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "breakText",
            "([CIIF[F)I",
            &[chars, 0, 4, fb(25.0), measured]
        ),
        Outcome::ReturnInt(2)
    );

    // Font metrics follow the deterministic model (ascent=-textSize).
    let fm = vm
        .alloc_object("Landroid/graphics/Paint$FontMetrics;")
        .unwrap();
    assert_eq!(
        pm_float(paint_call(
            &mut vm,
            p,
            "getFontMetrics",
            "(Landroid/graphics/Paint$FontMetrics;)F",
            &[fm]
        )),
        20.0
    );
    assert_eq!(paint_metrics_floats(&vm, fm), [-20.0, -20.0, 0.0, 0.0, 0.0]);
    let fmi = vm
        .alloc_object("Landroid/graphics/Paint$FontMetricsInt;")
        .unwrap();
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getFontMetricsInt",
            "(Landroid/graphics/Paint$FontMetricsInt;)I",
            &[fmi]
        ),
        Outcome::ReturnInt(20)
    );
    assert_eq!(paint_metrics_ints(&vm, fmi), [-20, -20, 0, 0, 0]);

    // Text bounds respect the current alignment.
    let rect = rect_new(&mut vm, 0, 0, 0, 0);
    paint_call(
        &mut vm,
        p,
        "getTextBounds",
        "(Ljava/lang/String;IILandroid/graphics/Rect;)V",
        &[hello, 0, 5, rect],
    );
    assert_eq!(rect_vals(&vm, rect), [0, -20, 50, 0]);
    paint_call(
        &mut vm,
        p,
        "setTextAlign",
        "(Landroid/graphics/Paint$Align;)V",
        &[align_center],
    );
    paint_call(
        &mut vm,
        p,
        "getTextBounds",
        "(Ljava/lang/String;IILandroid/graphics/Rect;)V",
        &[hello, 0, 5, rect],
    );
    assert_eq!(rect_vals(&vm, rect), [-25, -20, 25, 0]);
    let align_right = paint_enum_const(&mut vm, "Landroid/graphics/Paint$Align;", "RIGHT");
    paint_call(
        &mut vm,
        p,
        "setTextAlign",
        "(Landroid/graphics/Paint$Align;)V",
        &[align_right],
    );
    paint_call(
        &mut vm,
        p,
        "getTextBounds",
        "([CIILandroid/graphics/Rect;)V",
        &[chars, 0, 5, rect],
    );
    assert_eq!(rect_vals(&vm, rect), [-50, -20, 0, 0]);
    paint_call(
        &mut vm,
        p,
        "setTextAlign",
        "(Landroid/graphics/Paint$Align;)V",
        &[align_left],
    );

    // getTextPath lays out one box per character at the origin offset.
    let tpath = path_new(&mut vm);
    paint_call(
        &mut vm,
        p,
        "getTextPath",
        "(Ljava/lang/String;IIFFLandroid/graphics/Path;)V",
        &[hello, 0, 2, fb(10.0), fb(20.0), tpath],
    );
    assert_bounds_close(path_bounds(&mut vm, tpath), [10.0, 0.0, 30.0, 20.0]);

    // Object-valued setters keep the previous value in the Java field.
    // setColorFilter returns its parameter (not the previous filter).
    let cf = vm.alloc_object("Landroid/graphics/ColorFilter;").unwrap();
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "setColorFilter",
            "(Landroid/graphics/ColorFilter;)Landroid/graphics/ColorFilter;",
            &[cf]
        ),
        Outcome::ReturnObject(cf)
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getColorFilter",
            "()Landroid/graphics/ColorFilter;",
            &[]
        ),
        Outcome::ReturnObject(cf)
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "setColorFilter",
            "(Landroid/graphics/ColorFilter;)Landroid/graphics/ColorFilter;",
            &[0]
        ),
        Outcome::ReturnObject(0)
    );

    // getFillPath: FILL style and hairline stroke copy the source path.
    let sp = paint_new(&mut vm);
    let src = path_new(&mut vm);
    path_call(&mut vm, src, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, src, "lineTo", "(FF)V", &[fb(10.0), fb(10.0)]);
    let dst = path_new(&mut vm);
    path_call(&mut vm, dst, "moveTo", "(FF)V", &[fb(99.0), fb(99.0)]);
    path_call(&mut vm, dst, "lineTo", "(FF)V", &[fb(100.0), fb(100.0)]);
    assert_eq!(
        paint_call(
            &mut vm,
            sp,
            "getFillPath",
            "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
            &[src, dst]
        ),
        Outcome::ReturnInt(1)
    );
    assert_bounds_close(path_bounds(&mut vm, dst), [0.0, 0.0, 10.0, 10.0]);
    let style_stroke_and_fill =
        paint_enum_const(&mut vm, "Landroid/graphics/Paint$Style;", "FILL_AND_STROKE");
    paint_call(
        &mut vm,
        sp,
        "setStyle",
        "(Landroid/graphics/Paint$Style;)V",
        &[style_stroke],
    );
    assert_eq!(
        paint_call(
            &mut vm,
            sp,
            "getFillPath",
            "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
            &[src, dst]
        ),
        Outcome::ReturnInt(0)
    );
    assert_bounds_close(path_bounds(&mut vm, dst), [0.0, 0.0, 10.0, 10.0]);
    paint_call(
        &mut vm,
        sp,
        "setStyle",
        "(Landroid/graphics/Paint$Style;)V",
        &[style_stroke_and_fill],
    );
    paint_call(&mut vm, sp, "setStrokeWidth", "(F)V", &[fb(2.0)]);
    assert_eq!(
        paint_call(
            &mut vm,
            sp,
            "getFillPath",
            "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
            &[src, dst]
        ),
        Outcome::ReturnInt(1)
    );
    let s = std::f32::consts::FRAC_1_SQRT_2;
    assert_bounds_close(path_bounds(&mut vm, dst), [-s, -s, 10.0 + s, 10.0 + s]);

    // Stroked horizontal line: butt, square and round caps.
    let lp = path_new(&mut vm);
    path_call(&mut vm, lp, "moveTo", "(FF)V", &[fb(10.0), fb(10.0)]);
    path_call(&mut vm, lp, "lineTo", "(FF)V", &[fb(30.0), fb(10.0)]);
    paint_call(
        &mut vm,
        sp,
        "setStyle",
        "(Landroid/graphics/Paint$Style;)V",
        &[style_stroke],
    );
    paint_call(&mut vm, sp, "setStrokeWidth", "(F)V", &[fb(4.0)]);
    let cap_square = paint_enum_const(&mut vm, "Landroid/graphics/Paint$Cap;", "SQUARE");
    assert_eq!(
        paint_call(
            &mut vm,
            sp,
            "getFillPath",
            "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
            &[lp, dst]
        ),
        Outcome::ReturnInt(1)
    );
    assert_bounds_close(path_bounds(&mut vm, dst), [10.0, 8.0, 30.0, 12.0]);
    paint_call(
        &mut vm,
        sp,
        "setStrokeCap",
        "(Landroid/graphics/Paint$Cap;)V",
        &[cap_square],
    );
    paint_call(
        &mut vm,
        sp,
        "getFillPath",
        "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
        &[lp, dst],
    );
    assert_bounds_close(path_bounds(&mut vm, dst), [8.0, 8.0, 32.0, 12.0]);
    paint_call(
        &mut vm,
        sp,
        "setStrokeCap",
        "(Landroid/graphics/Paint$Cap;)V",
        &[cap_round],
    );
    paint_call(
        &mut vm,
        sp,
        "getFillPath",
        "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
        &[lp, dst],
    );
    assert_bounds_close(path_bounds(&mut vm, dst), [8.0, 8.0, 32.0, 12.0]);

    // L-shaped stroke: miter join pokes out to (9,11), inner side via pivot.
    let lshape = path_new(&mut vm);
    path_call(&mut vm, lshape, "moveTo", "(FF)V", &[fb(0.0), fb(10.0)]);
    path_call(&mut vm, lshape, "lineTo", "(FF)V", &[fb(10.0), fb(10.0)]);
    path_call(&mut vm, lshape, "lineTo", "(FF)V", &[fb(10.0), fb(20.0)]);
    paint_call(
        &mut vm,
        sp,
        "setStrokeCap",
        "(Landroid/graphics/Paint$Cap;)V",
        &[cap_butt],
    );
    paint_call(&mut vm, sp, "setStrokeWidth", "(F)V", &[fb(2.0)]);
    paint_call(
        &mut vm,
        sp,
        "getFillPath",
        "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
        &[lshape, dst],
    );
    assert_bounds_close(path_bounds(&mut vm, dst), [0.0, 9.0, 11.0, 20.0]);

    // Acute turn: miter spike extends the bounds unless the miter limit
    // forces bevel semantics. (Start x=11 so the spike at x=12.4142 is
    // what extends xmax, past both endpoints and the far cap offset.)
    let acute = path_new(&mut vm);
    path_call(&mut vm, acute, "moveTo", "(FF)V", &[fb(11.0), fb(10.0)]);
    path_call(&mut vm, acute, "lineTo", "(FF)V", &[fb(10.0), fb(10.0)]);
    path_call(&mut vm, acute, "lineTo", "(FF)V", &[fb(11.0), fb(11.0)]);
    paint_call(
        &mut vm,
        sp,
        "getFillPath",
        "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
        &[acute, dst],
    );
    assert_bounds_close(path_bounds(&mut vm, dst), [10.0, 9.0, 12.4142, 11.7071]);
    paint_call(&mut vm, sp, "setStrokeMiter", "(F)V", &[fb(2.0)]);
    paint_call(
        &mut vm,
        sp,
        "getFillPath",
        "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
        &[acute, dst],
    );
    assert_bounds_close(path_bounds(&mut vm, dst), [10.0, 9.0, 11.7071, 11.7071]);
    paint_call(&mut vm, sp, "setStrokeMiter", "(F)V", &[fb(4.0)]);
    paint_call(
        &mut vm,
        sp,
        "setStrokeJoin",
        "(Landroid/graphics/Paint$Join;)V",
        &[join_bevel],
    );
    paint_call(
        &mut vm,
        sp,
        "getFillPath",
        "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
        &[acute, dst],
    );
    assert_bounds_close(path_bounds(&mut vm, dst), [10.0, 9.0, 11.7071, 11.7071]);

    // Closed rectangle stroke insets/outsets by half the width.
    let rect_path = path_new(&mut vm);
    path_call(&mut vm, rect_path, "moveTo", "(FF)V", &[fb(10.0), fb(10.0)]);
    path_call(&mut vm, rect_path, "lineTo", "(FF)V", &[fb(20.0), fb(10.0)]);
    path_call(&mut vm, rect_path, "lineTo", "(FF)V", &[fb(20.0), fb(20.0)]);
    path_call(&mut vm, rect_path, "lineTo", "(FF)V", &[fb(10.0), fb(20.0)]);
    path_call(&mut vm, rect_path, "close", "()V", &[]);
    paint_call(
        &mut vm,
        sp,
        "setStrokeJoin",
        "(Landroid/graphics/Paint$Join;)V",
        &[join_miter],
    );
    paint_call(
        &mut vm,
        sp,
        "getFillPath",
        "(Landroid/graphics/Path;Landroid/graphics/Path;)Z",
        &[rect_path, dst],
    );
    assert_bounds_close(path_bounds(&mut vm, dst), [9.0, 9.0, 21.0, 21.0]);
}

fn named_field(vm: &Vm, obj: u32, name: &str) -> u32 {
    vm.object(obj)
        .unwrap()
        .fields
        .iter()
        .find(|((_, n, _), _)| n == name)
        .map(|(_, v)| *v)
        .unwrap_or(0)
}

fn iarr(vm: &mut Vm, vals: &[i32]) -> u32 {
    let arr = vm.alloc_array("[I", vals.len()).unwrap();
    for (i, v) in vals.iter().enumerate() {
        vm.array_set_at(arr, i, *v as u64).unwrap();
    }
    arr
}

fn cm_array(vm: &Vm, cm: u32) -> Vec<f32> {
    let arr = {
        let obj = vm.object(cm).unwrap();
        obj.fields
            .iter()
            .find(|((_, n, _), _)| n == "mArray")
            .map(|(_, v)| *v)
            .unwrap_or(0)
    };
    arr_f32s(vm, arr, 20)
}

fn cm_new(vm: &mut Vm) -> u32 {
    let cm = vm.alloc_object("Landroid/graphics/ColorMatrix;").unwrap();
    vm.call_instance(cm, "<init>", "()V", &[cm]).unwrap();
    cm
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn shader_and_colorfilter_basics() {
    use asteroid_vm::{ObjectKind, ShaderGeom};

    let (_dex, mut vm) = load();

    // Real ColorMatrix dex code: identity, scale, saturation, rotate,
    // concat, copy ctor and set([F).
    let cm = cm_new(&mut vm);
    assert_eq!(
        cm_array(&vm, cm),
        vec![
            1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0
        ]
    );
    vm.call_instance(
        cm,
        "setScale",
        "(FFFF)V",
        &[cm, fb(2.0), fb(3.0), fb(4.0), fb(5.0)],
    )
    .unwrap();
    let a = cm_array(&vm, cm);
    assert_eq!([a[0], a[6], a[12], a[18]], [2.0, 3.0, 4.0, 5.0]);
    vm.call_instance(cm, "setSaturation", "(F)V", &[cm, fb(0.0)])
        .unwrap();
    let a = cm_array(&vm, cm);
    assert!(
        (a[0] - 0.213).abs() < 1e-6 && (a[1] - 0.715).abs() < 1e-6 && (a[2] - 0.072).abs() < 1e-6
    );
    vm.call_instance(cm, "setRotate", "(IF)V", &[cm, 0, fb(90.0)])
        .unwrap();
    let a = cm_array(&vm, cm);
    assert!(
        a[6].abs() < 1e-6
            && a[12].abs() < 1e-6
            && (a[7] - 1.0).abs() < 1e-6
            && (a[11] + 1.0).abs() < 1e-6,
        "rotate90: {a:?}"
    );
    let scale2 = cm_new(&mut vm);
    vm.call_instance(
        scale2,
        "setScale",
        "(FFFF)V",
        &[scale2, fb(2.0), fb(2.0), fb(2.0), fb(2.0)],
    )
    .unwrap();
    let scale3 = cm_new(&mut vm);
    vm.call_instance(
        scale3,
        "setScale",
        "(FFFF)V",
        &[scale3, fb(3.0), fb(3.0), fb(3.0), fb(3.0)],
    )
    .unwrap();
    vm.call_instance(
        cm,
        "setConcat",
        "(Landroid/graphics/ColorMatrix;Landroid/graphics/ColorMatrix;)V",
        &[cm, scale2, scale3],
    )
    .unwrap();
    let a = cm_array(&vm, cm);
    assert_eq!([a[0], a[6], a[12], a[18]], [6.0, 6.0, 6.0, 6.0]);
    let copy = vm.alloc_object("Landroid/graphics/ColorMatrix;").unwrap();
    vm.call_instance(
        copy,
        "<init>",
        "(Landroid/graphics/ColorMatrix;)V",
        &[copy, cm],
    )
    .unwrap();
    assert_eq!(cm_array(&vm, copy), cm_array(&vm, cm));

    // ColorMatrixColorFilter copies the 20 floats into the native handle;
    // the [F ctor rejects short arrays in Java before the native runs.
    let src20: Vec<f32> = (0..20).map(|i| i as f32).collect();
    let src_arr = farr(&mut vm, &src20);
    let cm2 = vm.alloc_object("Landroid/graphics/ColorMatrix;").unwrap();
    vm.call_instance(cm2, "<init>", "([F)V", &[cm2, src_arr])
        .unwrap();
    let cf = vm
        .alloc_object("Landroid/graphics/ColorMatrixColorFilter;")
        .unwrap();
    vm.call_instance(
        cf,
        "<init>",
        "(Landroid/graphics/ColorMatrix;)V",
        &[cf, cm2],
    )
    .unwrap();
    let cf_native = named_field(&vm, cf, "native_instance");
    assert_ne!(cf_native, 0);
    match &vm.object(cf_native).unwrap().kind {
        ObjectKind::RustColorFilter(b) => {
            let m: Vec<f32> = b
                .matrix
                .unwrap()
                .iter()
                .map(|w| f32::from_bits(*w))
                .collect();
            assert_eq!(m, src20);
            assert_eq!(b.mul_add, None);
            assert_eq!(b.porter_duff, None);
        }
        other => panic!("unexpected filter kind {other:?}"),
    }
    let cf2 = vm
        .alloc_object("Landroid/graphics/ColorMatrixColorFilter;")
        .unwrap();
    vm.call_instance(cf2, "<init>", "([F)V", &[cf2, src_arr])
        .unwrap();
    let short = farr(&mut vm, &[1.0, 2.0]);
    let bad_filter = vm
        .alloc_object("Landroid/graphics/ColorMatrixColorFilter;")
        .unwrap();
    match vm.call_instance(bad_filter, "<init>", "([F)V", &[bad_filter, short]) {
        Err(VmError::UncaughtException(ex)) => {
            assert_eq!(
                vm.object_class(ex),
                Some("Ljava/lang/ArrayIndexOutOfBoundsException;")
            );
        }
        other => panic!("short array filter ctor returned {other:?}"),
    }
    // Paint keeps the Java object and returns the parameter.
    let p = paint_new(&mut vm);
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "setColorFilter",
            "(Landroid/graphics/ColorFilter;)Landroid/graphics/ColorFilter;",
            &[cf]
        ),
        Outcome::ReturnObject(cf)
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getColorFilter",
            "()Landroid/graphics/ColorFilter;",
            &[]
        ),
        Outcome::ReturnObject(cf)
    );

    // Lighting and PorterDuff color filters store their parameters.
    let lf = vm
        .alloc_object("Landroid/graphics/LightingColorFilter;")
        .unwrap();
    vm.call_instance(lf, "<init>", "(II)V", &[lf, 0x1122_3344u32, 0x5566_7788u32])
        .unwrap();
    let lf_native = named_field(&vm, lf, "native_instance");
    match &vm.object(lf_native).unwrap().kind {
        ObjectKind::RustColorFilter(b) => {
            assert_eq!(
                b.mul_add,
                Some((0x1122_3344u32 as i32, 0x5566_7788u32 as i32))
            );
        }
        other => panic!("unexpected lighting kind {other:?}"),
    }
    let src_over = paint_enum_const(&mut vm, "Landroid/graphics/PorterDuff$Mode;", "SRC_OVER");
    let mode_native = named_field(&vm, src_over, "nativeInt") as i32;
    let pf = vm
        .alloc_object("Landroid/graphics/PorterDuffColorFilter;")
        .unwrap();
    vm.call_instance(
        pf,
        "<init>",
        "(ILandroid/graphics/PorterDuff$Mode;)V",
        &[pf, 0xAABB_CCDDu32, src_over],
    )
    .unwrap();
    let pf_native = named_field(&vm, pf, "native_instance");
    match &vm.object(pf_native).unwrap().kind {
        ObjectKind::RustColorFilter(b) => {
            assert_eq!(b.porter_duff, Some((0xAABB_CCDDu32 as i32, mode_native)));
        }
        other => panic!("unexpected porterduff filter kind {other:?}"),
    }

    // LinearGradient: array ctor, two-color ctor, single-color expansion.
    let mirror = paint_enum_const(&mut vm, "Landroid/graphics/Shader$TileMode;", "MIRROR");
    let tile_native = named_field(&vm, mirror, "nativeInt") as i32;
    let colors = iarr(&mut vm, &[0xFFFF_0000u32 as i32, 0xFF00_00FFu32 as i32]);
    let positions = farr(&mut vm, &[0.25, 0.75]);
    let lg = vm
        .alloc_object("Landroid/graphics/LinearGradient;")
        .unwrap();
    vm.call_instance(
        lg,
        "<init>",
        "(FFFF[I[FLandroid/graphics/Shader$TileMode;)V",
        &[
            lg,
            fb(0.0),
            fb(0.0),
            fb(10.0),
            fb(0.0),
            colors,
            positions,
            mirror,
        ],
    )
    .unwrap();
    let lg_native = named_field(&vm, lg, "native_instance");
    match &vm.object(lg_native).unwrap().kind {
        ObjectKind::RustShader(b) => {
            assert_eq!(
                b.geom,
                ShaderGeom::Linear {
                    x0: fb(0.0),
                    y0: fb(0.0),
                    x1: fb(10.0),
                    y1: fb(0.0)
                }
            );
            assert_eq!(b.colors, vec![0xFFFF_0000u32 as i32, 0xFF00_00FFu32 as i32]);
            assert_eq!(b.positions, vec![fb(0.25), fb(0.75)]);
            assert_eq!(b.tile, tile_native);
            assert_eq!(b.local, None);
        }
        other => panic!("unexpected linear kind {other:?}"),
    }
    let lg2 = vm
        .alloc_object("Landroid/graphics/LinearGradient;")
        .unwrap();
    vm.call_instance(
        lg2,
        "<init>",
        "(FFFFIILandroid/graphics/Shader$TileMode;)V",
        &[
            lg2,
            fb(1.0),
            fb(2.0),
            fb(3.0),
            fb(4.0),
            0x1111_2222u32,
            0x3333_4444u32,
            mirror,
        ],
    )
    .unwrap();
    // Single-color expansion is a Skia-level (EXPAND_1_COLOR) behavior:
    // the dex Java ctor rejects <2 colors itself, so exercise the native
    // directly. One color becomes a duplicated pair with no positions.
    let one = iarr(&mut vm, &[0x7777_8888u32 as i32]);
    let one_pos = farr(&mut vm, &[0.5]);
    let lg1_native = match vm
        .call_static_sig(
            "Landroid/graphics/LinearGradient;",
            "nativeCreate1",
            "(FFFF[I[FI)I",
            &[
                fb(0.0),
                fb(0.0),
                fb(1.0),
                fb(1.0),
                one,
                one_pos,
                tile_native as u32,
            ],
        )
        .unwrap()
    {
        Outcome::ReturnInt(h) => h as u32,
        other => panic!("nativeCreate1 returned {other:?}"),
    };
    match &vm.object(lg1_native).unwrap().kind {
        ObjectKind::RustShader(b) => {
            assert_eq!(b.colors, vec![0x7777_8888u32 as i32, 0x7777_8888u32 as i32]);
            assert!(b.positions.is_empty());
        }
        other => panic!("unexpected single-color kind {other:?}"),
    }
    // Empty colors -> IllegalArgumentException from the JNI glue.
    let empty = iarr(&mut vm, &[]);
    let bad = vm
        .alloc_object("Landroid/graphics/LinearGradient;")
        .unwrap();
    match vm.call_instance(
        bad,
        "<init>",
        "(FFFF[I[FLandroid/graphics/Shader$TileMode;)V",
        &[bad, fb(0.0), fb(0.0), fb(1.0), fb(1.0), empty, 0, mirror],
    ) {
        Err(VmError::UncaughtException(ex)) => {
            assert_eq!(
                vm.object_class(ex),
                Some("Ljava/lang/IllegalArgumentException;")
            );
        }
        other => panic!("empty colors returned {other:?}"),
    }

    // Radial (radius <= 0 rejected) and Sweep gradients.
    let rg = vm
        .alloc_object("Landroid/graphics/RadialGradient;")
        .unwrap();
    vm.call_instance(
        rg,
        "<init>",
        "(FFF[I[FLandroid/graphics/Shader$TileMode;)V",
        &[rg, fb(5.0), fb(6.0), fb(7.0), colors, positions, mirror],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, rg, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustShader(b) => {
            assert_eq!(
                b.geom,
                ShaderGeom::Radial {
                    x: fb(5.0),
                    y: fb(6.0),
                    radius: fb(7.0)
                }
            );
        }
        other => panic!("unexpected radial kind {other:?}"),
    }
    let rg_bad = vm
        .alloc_object("Landroid/graphics/RadialGradient;")
        .unwrap();
    match vm.call_instance(
        rg_bad,
        "<init>",
        "(FFF[I[FLandroid/graphics/Shader$TileMode;)V",
        &[rg_bad, fb(0.0), fb(0.0), fb(0.0), colors, positions, mirror],
    ) {
        Err(VmError::UncaughtException(ex)) => {
            assert_eq!(
                vm.object_class(ex),
                Some("Ljava/lang/IllegalArgumentException;")
            );
        }
        other => panic!("zero radius returned {other:?}"),
    }
    let sg = vm.alloc_object("Landroid/graphics/SweepGradient;").unwrap();
    vm.call_instance(
        sg,
        "<init>",
        "(FF[I[F)V",
        &[sg, fb(3.0), fb(4.0), colors, positions],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, sg, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustShader(b) => {
            assert_eq!(
                b.geom,
                ShaderGeom::Sweep {
                    x: fb(3.0),
                    y: fb(4.0)
                }
            );
            assert_eq!(b.tile, 0);
        }
        other => panic!("unexpected sweep kind {other:?}"),
    }

    // Shader local matrix: non-identity is stored, identity/null clears.
    let m = mat_new(&mut vm);
    mat_call(&mut vm, m, "setTranslate", "(FF)V", &[fb(5.0), fb(7.0)]);
    let ident = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let translated = [1.0, 0.0, 5.0, 0.0, 1.0, 7.0, 0.0, 0.0, 1.0];
    vm.call_instance(
        lg,
        "setLocalMatrix",
        "(Landroid/graphics/Matrix;)V",
        &[lg, m],
    )
    .unwrap();
    let out_m = mat_new(&mut vm);
    assert_eq!(
        vm.call_instance(
            lg,
            "getLocalMatrix",
            "(Landroid/graphics/Matrix;)Z",
            &[lg, out_m]
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(mat_values(&mut vm, out_m), translated);
    let ident_m = mat_new(&mut vm);
    vm.call_instance(
        lg,
        "setLocalMatrix",
        "(Landroid/graphics/Matrix;)V",
        &[lg, ident_m],
    )
    .unwrap();
    assert_eq!(
        vm.call_instance(
            lg,
            "getLocalMatrix",
            "(Landroid/graphics/Matrix;)Z",
            &[lg, out_m]
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(mat_values(&mut vm, out_m), ident);
    vm.call_instance(
        lg,
        "setLocalMatrix",
        "(Landroid/graphics/Matrix;)V",
        &[lg, m],
    )
    .unwrap();
    vm.call_instance(
        lg,
        "setLocalMatrix",
        "(Landroid/graphics/Matrix;)V",
        &[lg, 0],
    )
    .unwrap();
    assert_eq!(
        vm.call_instance(
            lg,
            "getLocalMatrix",
            "(Landroid/graphics/Matrix;)Z",
            &[lg, out_m]
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );

    // Xfermodes: PorterDuff, PixelXor and Avoid, plus Paint integration.
    let pd_mode = paint_enum_const(&mut vm, "Landroid/graphics/PorterDuff$Mode;", "SRC");
    let xf = vm
        .alloc_object("Landroid/graphics/PorterDuffXfermode;")
        .unwrap();
    vm.call_instance(
        xf,
        "<init>",
        "(Landroid/graphics/PorterDuff$Mode;)V",
        &[xf, pd_mode],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, xf, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustXfermode {
            kind,
            a,
            b: _,
            c: _,
        } => {
            assert_eq!(
                (*kind, *a),
                (0, named_field(&vm, pd_mode, "nativeInt") as i32)
            );
        }
        other => panic!("unexpected porterduff xfer kind {other:?}"),
    }
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "setXfermode",
            "(Landroid/graphics/Xfermode;)Landroid/graphics/Xfermode;",
            &[xf]
        ),
        Outcome::ReturnObject(xf)
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getXfermode",
            "()Landroid/graphics/Xfermode;",
            &[]
        ),
        Outcome::ReturnObject(xf)
    );
    let px = vm
        .alloc_object("Landroid/graphics/PixelXorXfermode;")
        .unwrap();
    vm.call_instance(px, "<init>", "(I)V", &[px, 0xFF00u32])
        .unwrap();
    match &vm
        .object(named_field(&vm, px, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustXfermode {
            kind,
            a,
            b: _,
            c: _,
        } => assert_eq!((*kind, *a), (1, 0xFF00)),
        other => panic!("unexpected pixelxor kind {other:?}"),
    }
    let avoid_mode = paint_enum_const(&mut vm, "Landroid/graphics/AvoidXfermode$Mode;", "AVOID");
    let ax = vm.alloc_object("Landroid/graphics/AvoidXfermode;").unwrap();
    vm.call_instance(
        ax,
        "<init>",
        "(IILandroid/graphics/AvoidXfermode$Mode;)V",
        &[ax, 0x1234u32, 16, avoid_mode],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, ax, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustXfermode { kind, a, b, c } => {
            assert_eq!(
                (*kind, *a, *b, *c),
                (
                    2,
                    0x1234,
                    16,
                    named_field(&vm, avoid_mode, "nativeInt") as i32
                )
            );
        }
        other => panic!("unexpected avoid kind {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn patheffect_and_friends_basics() {
    use asteroid_vm::{MaskFilterBits, ObjectKind, PathEffectBits, ShaderGeom};

    let (_dex, mut vm) = load();
    let p = paint_new(&mut vm);

    // CornerPathEffect + Paint integration (setPathEffect returns param).
    let corner = vm
        .alloc_object("Landroid/graphics/CornerPathEffect;")
        .unwrap();
    vm.call_instance(corner, "<init>", "(F)V", &[corner, fb(2.5)])
        .unwrap();
    match &vm
        .object(named_field(&vm, corner, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustPathEffect(PathEffectBits::Corner { radius }) => {
            assert_eq!(*radius, fb(2.5));
        }
        other => panic!("unexpected corner kind {other:?}"),
    }
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "setPathEffect",
            "(Landroid/graphics/PathEffect;)Landroid/graphics/PathEffect;",
            &[corner]
        ),
        Outcome::ReturnObject(corner)
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getPathEffect",
            "()Landroid/graphics/PathEffect;",
            &[]
        ),
        Outcome::ReturnObject(corner)
    );

    // DashPathEffect: odd interval count is truncated to even (JNI glue),
    // while the Java ctor itself rejects < 2 entries.
    let dash = vm
        .alloc_object("Landroid/graphics/DashPathEffect;")
        .unwrap();
    let intervals = farr(&mut vm, &[10.0, 5.0, 2.0]);
    vm.call_instance(dash, "<init>", "([FF)V", &[dash, intervals, fb(1.0)])
        .unwrap();
    match &vm
        .object(named_field(&vm, dash, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustPathEffect(PathEffectBits::Dash {
            intervals: iv,
            phase,
        }) => {
            assert_eq!(*iv, vec![fb(10.0), fb(5.0)]);
            assert_eq!(*phase, fb(1.0));
        }
        other => panic!("unexpected dash kind {other:?}"),
    }
    let bad_dash = vm
        .alloc_object("Landroid/graphics/DashPathEffect;")
        .unwrap();
    let one_interval = farr(&mut vm, &[3.0]);
    match vm.call_instance(
        bad_dash,
        "<init>",
        "([FF)V",
        &[bad_dash, one_interval, fb(0.0)],
    ) {
        Err(VmError::UncaughtException(ex)) => {
            assert_eq!(
                vm.object_class(ex),
                Some("Ljava/lang/ArrayIndexOutOfBoundsException;")
            );
        }
        other => panic!("one-interval dash returned {other:?}"),
    }

    // DiscretePathEffect, then the Compose/Sum pair effects.
    let discrete = vm
        .alloc_object("Landroid/graphics/DiscretePathEffect;")
        .unwrap();
    vm.call_instance(discrete, "<init>", "(FF)V", &[discrete, fb(4.0), fb(0.5)])
        .unwrap();
    match &vm
        .object(named_field(&vm, discrete, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustPathEffect(PathEffectBits::Discrete { length, deviation }) => {
            assert_eq!((*length, *deviation), (fb(4.0), fb(0.5)));
        }
        other => panic!("unexpected discrete kind {other:?}"),
    }
    let compose = vm
        .alloc_object("Landroid/graphics/ComposePathEffect;")
        .unwrap();
    vm.call_instance(
        compose,
        "<init>",
        "(Landroid/graphics/PathEffect;Landroid/graphics/PathEffect;)V",
        &[compose, corner, dash],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, compose, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustPathEffect(PathEffectBits::Compose { outer, inner }) => {
            assert_eq!(*outer, named_field(&vm, corner, "native_instance"));
            assert_eq!(*inner, named_field(&vm, dash, "native_instance"));
        }
        other => panic!("unexpected compose kind {other:?}"),
    }
    let sum = vm.alloc_object("Landroid/graphics/SumPathEffect;").unwrap();
    vm.call_instance(
        sum,
        "<init>",
        "(Landroid/graphics/PathEffect;Landroid/graphics/PathEffect;)V",
        &[sum, dash, discrete],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, sum, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustPathEffect(PathEffectBits::Sum { first, second }) => {
            assert_eq!(*first, named_field(&vm, dash, "native_instance"));
            assert_eq!(*second, named_field(&vm, discrete, "native_instance"));
        }
        other => panic!("unexpected sum kind {other:?}"),
    }

    // PathDashPathEffect copies the shape path at construction time.
    let shape = path_new(&mut vm);
    path_call(&mut vm, shape, "moveTo", "(FF)V", &[fb(0.0), fb(0.0)]);
    path_call(&mut vm, shape, "lineTo", "(FF)V", &[fb(6.0), fb(0.0)]);
    path_call(&mut vm, shape, "lineTo", "(FF)V", &[fb(6.0), fb(6.0)]);
    path_call(&mut vm, shape, "close", "()V", &[]);
    let rotate = paint_enum_const(
        &mut vm,
        "Landroid/graphics/PathDashPathEffect$Style;",
        "ROTATE",
    );
    let pd = vm
        .alloc_object("Landroid/graphics/PathDashPathEffect;")
        .unwrap();
    vm.call_instance(
        pd,
        "<init>",
        "(Landroid/graphics/Path;FFLandroid/graphics/PathDashPathEffect$Style;)V",
        &[pd, shape, fb(8.0), fb(1.5), rotate],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, pd, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustPathEffect(PathEffectBits::PathDash {
            verbs,
            pts,
            advance,
            phase,
            style,
        }) => {
            assert_eq!(*verbs, vec![0u8, 1, 1, 4]);
            assert_eq!(pts.len(), 3);
            assert_eq!(pts[1], (fb(6.0), fb(0.0)));
            assert_eq!((*advance, *phase), (fb(8.0), fb(1.5)));
            assert_eq!(*style, named_field(&vm, rotate, "native_style") as i32);
        }
        other => panic!("unexpected pathdash kind {other:?}"),
    }

    // BlurMaskFilter: radius must be > 0 (Skia returns NULL -> IAE).
    let normal = paint_enum_const(&mut vm, "Landroid/graphics/BlurMaskFilter$Blur;", "NORMAL");
    let blur = vm
        .alloc_object("Landroid/graphics/BlurMaskFilter;")
        .unwrap();
    vm.call_instance(
        blur,
        "<init>",
        "(FLandroid/graphics/BlurMaskFilter$Blur;)V",
        &[blur, fb(3.0), normal],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, blur, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustMaskFilter(MaskFilterBits::Blur { radius, style }) => {
            assert_eq!(*radius, fb(3.0));
            assert_eq!(*style, named_field(&vm, normal, "native_int") as i32);
        }
        other => panic!("unexpected blur kind {other:?}"),
    }
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "setMaskFilter",
            "(Landroid/graphics/MaskFilter;)Landroid/graphics/MaskFilter;",
            &[blur]
        ),
        Outcome::ReturnObject(blur)
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getMaskFilter",
            "()Landroid/graphics/MaskFilter;",
            &[]
        ),
        Outcome::ReturnObject(blur)
    );
    let blur0 = vm
        .alloc_object("Landroid/graphics/BlurMaskFilter;")
        .unwrap();
    match vm.call_instance(
        blur0,
        "<init>",
        "(FLandroid/graphics/BlurMaskFilter$Blur;)V",
        &[blur0, fb(0.0), normal],
    ) {
        Err(VmError::UncaughtException(ex)) => {
            assert_eq!(
                vm.object_class(ex),
                Some("Ljava/lang/IllegalArgumentException;")
            );
        }
        other => panic!("zero blur radius returned {other:?}"),
    }

    // EmbossMaskFilter: direction stored normalized, ambient/specular as
    // clamped bytes; short direction arrays rejected by the Java ctor.
    let emboss = vm
        .alloc_object("Landroid/graphics/EmbossMaskFilter;")
        .unwrap();
    let dir = farr(&mut vm, &[1.0, 1.0, 1.0]);
    vm.call_instance(
        emboss,
        "<init>",
        "([FFFF)V",
        &[emboss, dir, fb(0.5), fb(2.0), fb(4.0)],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, emboss, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustMaskFilter(MaskFilterBits::Emboss {
            direction,
            ambient,
            specular,
            blur_radius,
        }) => {
            let want = 1.0f32 / 3.0f32.sqrt();
            for w in direction {
                assert!((f32::from_bits(*w) - want).abs() < 1e-6, "dir {w:?}");
            }
            assert_eq!((*ambient, *specular, *blur_radius), (128, 32, fb(4.0)));
        }
        other => panic!("unexpected emboss kind {other:?}"),
    }
    let emboss_bad = vm
        .alloc_object("Landroid/graphics/EmbossMaskFilter;")
        .unwrap();
    let short_dir = farr(&mut vm, &[1.0, 0.0]);
    match vm.call_instance(
        emboss_bad,
        "<init>",
        "([FFFF)V",
        &[emboss_bad, short_dir, fb(0.5), fb(1.0), fb(2.0)],
    ) {
        Err(VmError::UncaughtException(ex)) => {
            assert_eq!(
                vm.object_class(ex),
                Some("Ljava/lang/ArrayIndexOutOfBoundsException;")
            );
        }
        other => panic!("short emboss dir returned {other:?}"),
    }

    // LayerRasterizer snapshots the paint at addLayer time.
    let layer_paint = paint_new(&mut vm);
    paint_call(&mut vm, layer_paint, "setColor", "(I)V", &[0x11223344u32]);
    let lr = vm
        .alloc_object("Landroid/graphics/LayerRasterizer;")
        .unwrap();
    vm.call_instance(lr, "<init>", "()V", &[lr]).unwrap();
    vm.call_instance(
        lr,
        "addLayer",
        "(Landroid/graphics/Paint;)V",
        &[lr, layer_paint],
    )
    .unwrap();
    vm.call_instance(
        lr,
        "addLayer",
        "(Landroid/graphics/Paint;FF)V",
        &[lr, layer_paint, fb(3.0), fb(-2.0)],
    )
    .unwrap();
    paint_call(&mut vm, layer_paint, "setColor", "(I)V", &[0x55667788u32]);
    let lr_native = named_field(&vm, lr, "native_instance");
    match &vm.object(lr_native).unwrap().kind {
        ObjectKind::RustLayerRasterizer(layers) => {
            assert_eq!(layers.len(), 2);
            assert_eq!(layers[0].0.color as u32, 0x11223344);
            assert_eq!((layers[0].1, layers[0].2), (fb(0.0), fb(0.0)));
            assert_eq!((layers[1].1, layers[1].2), (fb(3.0), fb(-2.0)));
            assert_eq!(layers[1].0.color as u32, 0x11223344);
        }
        other => panic!("unexpected layer kind {other:?}"),
    }
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "setRasterizer",
            "(Landroid/graphics/Rasterizer;)Landroid/graphics/Rasterizer;",
            &[lr]
        ),
        Outcome::ReturnObject(lr)
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getRasterizer",
            "()Landroid/graphics/Rasterizer;",
            &[]
        ),
        Outcome::ReturnObject(lr)
    );

    // PaintFlagsDrawFilter: flags masked with SkPaint::kAllFlags (0x3FF);
    // all-zero after masking yields a null native handle.
    let df = vm
        .alloc_object("Landroid/graphics/PaintFlagsDrawFilter;")
        .unwrap();
    vm.call_instance(df, "<init>", "(II)V", &[df, 0xFFFFu32, 0x41u32])
        .unwrap();
    match &vm.object(named_field(&vm, df, "mNativeInt")).unwrap().kind {
        ObjectKind::RustDrawFilter { clear, set } => assert_eq!((*clear, *set), (0x3FF, 0x41)),
        other => panic!("unexpected drawfilter kind {other:?}"),
    }
    let df0 = vm
        .alloc_object("Landroid/graphics/PaintFlagsDrawFilter;")
        .unwrap();
    vm.call_instance(df0, "<init>", "(II)V", &[df0, 0xFFFF0000u32, 0])
        .unwrap();
    assert_eq!(named_field(&vm, df0, "mNativeInt"), 0);

    // ComposeShader over two gradient shaders, both ctor forms.
    let colors = iarr(&mut vm, &[0xFFFF_0000u32 as i32, 0xFF00_00FFu32 as i32]);
    let positions = farr(&mut vm, &[0.0, 1.0]);
    let clamp = paint_enum_const(&mut vm, "Landroid/graphics/Shader$TileMode;", "CLAMP");
    let lg = vm
        .alloc_object("Landroid/graphics/LinearGradient;")
        .unwrap();
    vm.call_instance(
        lg,
        "<init>",
        "(FFFF[I[FLandroid/graphics/Shader$TileMode;)V",
        &[
            lg,
            fb(0.0),
            fb(0.0),
            fb(10.0),
            fb(0.0),
            colors,
            positions,
            clamp,
        ],
    )
    .unwrap();
    let sg = vm.alloc_object("Landroid/graphics/SweepGradient;").unwrap();
    vm.call_instance(
        sg,
        "<init>",
        "(FF[I[F)V",
        &[sg, fb(3.0), fb(4.0), colors, positions],
    )
    .unwrap();
    let lg_h = named_field(&vm, lg, "native_instance");
    let sg_h = named_field(&vm, sg, "native_instance");

    let src_over = paint_enum_const(&mut vm, "Landroid/graphics/PorterDuff$Mode;", "SRC_OVER");
    let cs = vm.alloc_object("Landroid/graphics/ComposeShader;").unwrap();
    vm.call_instance(
        cs,
        "<init>",
        "(Landroid/graphics/Shader;Landroid/graphics/Shader;Landroid/graphics/PorterDuff$Mode;)V",
        &[cs, lg, sg, src_over],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, cs, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustShader(b) => {
            assert_eq!(
                b.geom,
                ShaderGeom::Compose {
                    shader_a: lg_h,
                    shader_b: sg_h,
                    xfermode: 0,
                    porter_duff: named_field(&vm, src_over, "nativeInt") as i32,
                }
            );
        }
        other => panic!("unexpected compose shader kind {other:?}"),
    }
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "setShader",
            "(Landroid/graphics/Shader;)Landroid/graphics/Shader;",
            &[cs]
        ),
        Outcome::ReturnObject(cs)
    );
    assert_eq!(
        paint_call(&mut vm, p, "getShader", "()Landroid/graphics/Shader;", &[]),
        Outcome::ReturnObject(cs)
    );

    let pd_mode = paint_enum_const(&mut vm, "Landroid/graphics/PorterDuff$Mode;", "MULTIPLY");
    let xf = vm
        .alloc_object("Landroid/graphics/PorterDuffXfermode;")
        .unwrap();
    vm.call_instance(
        xf,
        "<init>",
        "(Landroid/graphics/PorterDuff$Mode;)V",
        &[xf, pd_mode],
    )
    .unwrap();
    let cs2 = vm.alloc_object("Landroid/graphics/ComposeShader;").unwrap();
    vm.call_instance(
        cs2,
        "<init>",
        "(Landroid/graphics/Shader;Landroid/graphics/Shader;Landroid/graphics/Xfermode;)V",
        &[cs2, sg, lg, xf],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, cs2, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustShader(b) => {
            assert_eq!(
                b.geom,
                ShaderGeom::Compose {
                    shader_a: sg_h,
                    shader_b: lg_h,
                    xfermode: named_field(&vm, xf, "native_instance") as i32,
                    porter_duff: -1,
                }
            );
        }
        other => panic!("unexpected compose2 kind {other:?}"),
    }
    let cs3 = vm.alloc_object("Landroid/graphics/ComposeShader;").unwrap();
    vm.call_instance(
        cs3,
        "<init>",
        "(Landroid/graphics/Shader;Landroid/graphics/Shader;Landroid/graphics/Xfermode;)V",
        &[cs3, lg, sg, 0],
    )
    .unwrap();
    match &vm
        .object(named_field(&vm, cs3, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustShader(b) => {
            assert_eq!(
                b.geom,
                ShaderGeom::Compose {
                    shader_a: lg_h,
                    shader_b: sg_h,
                    xfermode: 0,
                    porter_duff: -1
                }
            );
        }
        other => panic!("unexpected compose3 kind {other:?}"),
    }
}

fn ret_float(outcome: Outcome) -> f32 {
    match outcome {
        Outcome::ReturnInt(i) => f32::from_bits(i as u32),
        other => panic!("expected float return, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn camera_typeface_interpolator_basics() {
    use asteroid_vm::ObjectKind;

    let (_dex, mut vm) = load();
    let ident = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

    // --- Camera: identity default, translate, save/restore, rotations.
    let cam = vm.alloc_object("Landroid/graphics/Camera;").unwrap();
    vm.call_instance(cam, "<init>", "()V", &[cam]).unwrap();
    assert_ne!(named_field(&vm, cam, "native_instance"), 0);
    let m = mat_new(&mut vm);
    vm.call_instance(cam, "getMatrix", "(Landroid/graphics/Matrix;)V", &[cam, m])
        .unwrap();
    assert_eq!(mat_values(&mut vm, m), ident);
    // Fresh camera: patch normal points to -Z.
    assert_eq!(
        ret_float(
            vm.call_instance(
                cam,
                "dotWithNormal",
                "(FFF)F",
                &[cam, fb(0.0), fb(0.0), fb(1.0)]
            )
            .unwrap()
        ),
        -1.0
    );

    vm.call_instance(
        cam,
        "translate",
        "(FFF)V",
        &[cam, fb(10.0), fb(20.0), fb(30.0)],
    )
    .unwrap();
    let d = 606.0f32;
    let translated = [
        576.0 / d,
        0.0,
        5760.0 / d,
        0.0,
        576.0 / d,
        -11520.0 / d,
        0.0,
        0.0,
        1.0,
    ];
    vm.call_instance(cam, "getMatrix", "(Landroid/graphics/Matrix;)V", &[cam, m])
        .unwrap();
    assert_mat_close(&mat_values(&mut vm, m), &translated);

    vm.call_instance(cam, "save", "()V", &[cam]).unwrap();
    vm.call_instance(cam, "rotateZ", "(F)V", &[cam, fb(90.0)])
        .unwrap();
    vm.call_instance(cam, "getMatrix", "(Landroid/graphics/Matrix;)V", &[cam, m])
        .unwrap();
    assert_mat_close(
        &mat_values(&mut vm, m),
        &[
            0.0,
            576.0 / d,
            5760.0 / d,
            -576.0 / d,
            0.0,
            -11520.0 / d,
            0.0,
            0.0,
            1.0,
        ],
    );
    vm.call_instance(cam, "restore", "()V", &[cam]).unwrap();
    vm.call_instance(cam, "getMatrix", "(Landroid/graphics/Matrix;)V", &[cam, m])
        .unwrap();
    assert_mat_close(&mat_values(&mut vm, m), &translated);

    let cam2 = vm.alloc_object("Landroid/graphics/Camera;").unwrap();
    vm.call_instance(cam2, "<init>", "()V", &[cam2]).unwrap();
    vm.call_instance(cam2, "rotateY", "(F)V", &[cam2, fb(90.0)])
        .unwrap();
    let dot = ret_float(
        vm.call_instance(
            cam2,
            "dotWithNormal",
            "(FFF)F",
            &[cam2, fb(1.0), fb(0.0), fb(0.0)],
        )
        .unwrap(),
    );
    assert!((dot - 1.0).abs() < 1e-4, "rotateY dot {dot}");
    // no Canvas overlay yet: applying to a null native canvas is a no-op.
    assert_eq!(
        vm.call_instance(cam2, "nativeApplyToCanvas", "(I)V", &[cam2, 0])
            .unwrap(),
        Outcome::ReturnVoid
    );

    // --- Typeface: clinit defaults, create/createFromTypeface styles.
    let _ = vm.alloc_object("Landroid/graphics/Typeface;").unwrap();
    let default_tf = vm.get_static(
        "Landroid/graphics/Typeface;",
        "DEFAULT",
        "Landroid/graphics/Typeface;",
    );
    let default_bold = vm.get_static(
        "Landroid/graphics/Typeface;",
        "DEFAULT_BOLD",
        "Landroid/graphics/Typeface;",
    );
    assert_eq!(
        vm.call_instance(default_tf, "getStyle", "()I", &[default_tf])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(default_bold, "getStyle", "()I", &[default_bold])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(default_bold, "isBold", "()Z", &[default_bold])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(default_bold, "isItalic", "()Z", &[default_bold])
            .unwrap(),
        Outcome::ReturnInt(0)
    );

    let serif = vm.alloc_string("serif");
    let tf = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Typeface;",
            "create",
            "(Ljava/lang/String;I)Landroid/graphics/Typeface;",
            &[serif, 3],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(tf, "getStyle", "()I", &[tf]).unwrap(),
        Outcome::ReturnInt(3)
    );
    assert_eq!(
        vm.call_instance(tf, "isItalic", "()Z", &[tf]).unwrap(),
        Outcome::ReturnInt(1)
    );
    match &vm
        .object(named_field(&vm, tf, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustTypeface {
            family,
            style,
            file,
        } => {
            assert_eq!(family.as_deref(), Some("serif"));
            assert_eq!((*style, file.clone()), (3, None));
        }
        other => panic!("unexpected typeface kind {other:?}"),
    }
    let tf2 = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Typeface;",
            "create",
            "(Landroid/graphics/Typeface;I)Landroid/graphics/Typeface;",
            &[tf, 1],
        )
        .unwrap(),
    );
    match &vm
        .object(named_field(&vm, tf2, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustTypeface { family, style, .. } => {
            assert_eq!(family.as_deref(), Some("serif"));
            assert_eq!(*style, 1);
        }
        other => panic!("unexpected derived typeface kind {other:?}"),
    }
    let path = vm.alloc_string("fonts/custom.ttf");
    let mgr = vm.alloc_string("mgr");
    let tf3 = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Typeface;",
            "createFromAsset",
            "(Landroid/content/res/AssetManager;Ljava/lang/String;)Landroid/graphics/Typeface;",
            &[mgr, path],
        )
        .unwrap(),
    );
    match &vm
        .object(named_field(&vm, tf3, "native_instance"))
        .unwrap()
        .kind
    {
        ObjectKind::RustTypeface {
            family,
            style,
            file,
        } => {
            assert_eq!(
                (family.clone(), *style, file.as_deref()),
                (None, 0, Some("fonts/custom.ttf"))
            );
        }
        other => panic!("unexpected asset typeface kind {other:?}"),
    }
    // Null manager/path yields a null native handle (NPE_CHECK_RETURN_ZERO).
    assert_eq!(
        vm.call_static_sig(
            "Landroid/graphics/Typeface;",
            "nativeCreateFromAsset",
            "(Landroid/content/res/AssetManager;Ljava/lang/String;)I",
            &[0, path],
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    // Paint integration.
    let p = paint_new(&mut vm);
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "setTypeface",
            "(Landroid/graphics/Typeface;)Landroid/graphics/Typeface;",
            &[tf]
        ),
        Outcome::ReturnObject(tf)
    );
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "getTypeface",
            "()Landroid/graphics/Typeface;",
            &[]
        ),
        Outcome::ReturnObject(tf)
    );

    // --- Interpolator: key frames, freeze states, repeat/mirror, blend.
    let interp = vm.alloc_object("Landroid/graphics/Interpolator;").unwrap();
    vm.call_instance(interp, "<init>", "(I)V", &[interp, 3])
        .unwrap();
    assert_eq!(
        vm.call_instance(interp, "getValueCount", "()I", &[interp])
            .unwrap(),
        Outcome::ReturnInt(3)
    );
    assert_eq!(
        vm.call_instance(interp, "getKeyFrameCount", "()I", &[interp])
            .unwrap(),
        Outcome::ReturnInt(2)
    );
    let set_frame = |vm: &mut Vm, msec: i32, vals: [f32; 3], index: u32| {
        let arr = farr(vm, &vals);
        vm.call_instance(
            interp,
            "setKeyFrame",
            "(II[F)V",
            &[interp, index, msec as u32, arr],
        )
        .unwrap();
    };
    set_frame(&mut vm, 100, [10.0, 20.0, 30.0], 0);
    set_frame(&mut vm, 200, [110.0, 220.0, 330.0], 1);
    let interp_native = named_field(&vm, interp, "native_instance");
    let sample = |vm: &mut Vm, msec: i32| -> (i32, Vec<f32>) {
        let out = farr(vm, &[0.0, 0.0, 0.0]);
        let code = match vm
            .call_static_sig(
                "Landroid/graphics/Interpolator;",
                "nativeTimeToValues",
                "(II[F)I",
                &[interp_native, msec as u32, out],
            )
            .unwrap()
        {
            Outcome::ReturnInt(i) => i,
            other => panic!("timeToValues returned {other:?}"),
        };
        (code, arr_f32s(vm, out, 3))
    };
    assert_eq!(sample(&mut vm, 0), (1, vec![10.0, 20.0, 30.0]));
    assert_eq!(sample(&mut vm, 100), (0, vec![10.0, 20.0, 30.0]));
    assert_eq!(sample(&mut vm, 200), (0, vec![110.0, 220.0, 330.0]));
    assert_eq!(sample(&mut vm, 201), (2, vec![110.0, 220.0, 330.0]));
    let (code, vals) = sample(&mut vm, 150);
    assert_eq!(code, 0);
    for (got, want) in vals.iter().zip([60.0, 120.0, 180.0]) {
        assert!((got - want).abs() < 0.1, "midpoint {vals:?}");
    }
    // Java wrapper maps codes to Result enum constants.
    let freeze_start = paint_enum_const(
        &mut vm,
        "Landroid/graphics/Interpolator$Result;",
        "FREEZE_START",
    );
    let out = farr(&mut vm, &[0.0, 0.0, 0.0]);
    assert_eq!(
        vm.call_instance(
            interp,
            "timeToValues",
            "(I[F)Landroid/graphics/Interpolator$Result;",
            &[interp, 0, out]
        )
        .unwrap(),
        Outcome::ReturnObject(freeze_start)
    );
    // Repeat without mirror: t wraps within the duration; past
    // repeat*total the value freezes at the end.
    vm.call_instance(interp, "setRepeatMirror", "(FZ)V", &[interp, fb(2.0), 0])
        .unwrap();
    let (code, vals) = sample(&mut vm, 250);
    assert_eq!(code, 0);
    for (got, want) in vals.iter().zip([60.0, 120.0, 180.0]) {
        assert!((got - want).abs() < 0.1, "repeat midpoint {vals:?}");
    }
    assert_eq!(sample(&mut vm, 350), (2, vec![110.0, 220.0, 330.0]));
    // Mirror: second pass runs backwards.
    vm.call_instance(interp, "setRepeatMirror", "(FZ)V", &[interp, fb(2.0), 1])
        .unwrap();
    let (code, vals) = sample(&mut vm, 275);
    assert_eq!(code, 0);
    for (got, want) in vals.iter().zip([35.0, 70.0, 105.0]) {
        assert!((got - want).abs() < 0.1, "mirror quarter {vals:?}");
    }
    // Custom blend [0,0,0,1] on frame 0, repeat cleared: the X cubic is
    // t^3, so raw 0.25 inverts to t=0.62996 and Y (3t^2-2t^3) = 0.69055.
    vm.call_instance(interp, "setRepeatMirror", "(FZ)V", &[interp, fb(1.0), 0])
        .unwrap();
    let blend_arr = farr(&mut vm, &[0.0, 0.0, 0.0, 1.0]);
    let v0 = farr(&mut vm, &[10.0, 20.0, 30.0]);
    vm.call_instance(
        interp,
        "setKeyFrame",
        "(II[F[F)V",
        &[interp, 0, 100, v0, blend_arr],
    )
    .unwrap();
    let (code, vals) = sample(&mut vm, 125);
    assert_eq!(code, 0);
    for (got, want) in vals.iter().zip([79.055, 158.11, 237.165]) {
        assert!((got - want).abs() < 0.5, "cubic blend quarter {vals:?}");
    }
    // reset() reallocates frames/values through the Java API.
    vm.call_instance(interp, "reset", "(I)V", &[interp, 2])
        .unwrap();
    assert_eq!(
        vm.call_instance(interp, "getValueCount", "()I", &[interp])
            .unwrap(),
        Outcome::ReturnInt(2)
    );
    let interp_native = named_field(&vm, interp, "native_instance");
    let arr2 = |vm: &mut Vm, vals: [f32; 2]| farr(vm, &vals);
    let a0 = arr2(&mut vm, [1.0, 2.0]);
    vm.call_instance(interp, "setKeyFrame", "(II[F)V", &[interp, 0, 50, a0])
        .unwrap();
    let a1 = arr2(&mut vm, [3.0, 4.0]);
    vm.call_instance(interp, "setKeyFrame", "(II[F)V", &[interp, 1, 60, a1])
        .unwrap();
    let out2 = farr(&mut vm, &[0.0, 0.0]);
    assert_eq!(
        vm.call_static_sig(
            "Landroid/graphics/Interpolator;",
            "nativeTimeToValues",
            "(II[F)I",
            &[interp_native, 55, out2],
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    let vals = arr_f32s(&vm, out2, 2);
    for (got, want) in vals.iter().zip([2.0, 3.0]) {
        assert!((got - want).abs() < 0.1, "reset midpoint {vals:?}");
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn bitmap_basics() {
    use asteroid_vm::ObjectKind;

    let (_dex, mut vm) = load();
    let cfg_argb = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "ARGB_8888");
    let cfg_565 = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "RGB_565");
    let cfg_a8 = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "ALPHA_8");
    let call = |vm: &mut Vm, obj: u32, name: &str, sig: &str, args: &[u32]| {
        let mut full = vec![obj];
        full.extend_from_slice(args);
        vm.call_instance(obj, name, sig, &full).unwrap_or_else(|e| {
            let exc = match &e {
                VmError::UncaughtException(h) => {
                    let msg = vm
                        .call_instance(*h, "getMessage", "()Ljava/lang/String;", &[*h])
                        .ok()
                        .and_then(|o| match o {
                            Outcome::ReturnObject(s) => vm.string_value(s).map(|x| x.to_string()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    format!("{}: {msg}", vm.object_class(*h).unwrap_or("?"))
                }
                other => format!("{other:?}"),
            };
            panic!("Bitmap.{name}{sig} failed: {exc}")
        })
    };
    let create_colors = |vm: &mut Vm, vals: &[i32], w: i32, h: i32, cfg: u32| {
        let arr = int_array(vm, vals);
        expect_handle(
            vm.call_static_sig(
                "Landroid/graphics/Bitmap;",
                "createBitmap",
                "([IIIIILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
                &[arr, 0, w as u32, w as u32, h as u32, cfg],
            )
            .unwrap(),
        )
    };

    // Immutable bitmap from colors (constructor path through the real
    // Java wrapper and the nativeCreate overlay).
    let colors: [i32; 4] = [
        0xFFFF0000u32 as i32,
        0xFF00FF00u32 as i32,
        0xFF0000FFu32 as i32,
        0x80FFFFFFu32 as i32,
    ];
    let bm = create_colors(&mut vm, &colors, 2, 2, cfg_argb);
    assert_eq!(vm.object_class(bm), Some("Landroid/graphics/Bitmap;"));
    assert_eq!(
        call(&mut vm, bm, "getWidth", "()I", &[]),
        Outcome::ReturnInt(2)
    );
    assert_eq!(
        call(&mut vm, bm, "getHeight", "()I", &[]),
        Outcome::ReturnInt(2)
    );
    assert_eq!(
        call(
            &mut vm,
            bm,
            "getConfig",
            "()Landroid/graphics/Bitmap$Config;",
            &[]
        ),
        Outcome::ReturnObject(cfg_argb)
    );
    assert_eq!(
        call(&mut vm, bm, "isMutable", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        call(&mut vm, bm, "hasAlpha", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    for (x, y, want) in [
        (0, 0, colors[0]),
        (1, 0, colors[1]),
        (0, 1, colors[2]),
        (1, 1, colors[3]),
    ] {
        assert_eq!(
            call(&mut vm, bm, "getPixel", "(II)I", &[x as u32, y as u32]),
            Outcome::ReturnInt(want),
            "getPixel({x},{y})"
        );
    }
    let out = vm.alloc_array("[I", 4).unwrap();
    call(
        &mut vm,
        bm,
        "getPixels",
        "([IIIIIII)V",
        &[out, 0, 2, 0, 0, 2, 2],
    );
    assert_eq!(elems_i32(&vm, out), colors);

    // Mutable bitmap: eraseColor, setPixel, setPixels.
    let bm2 = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Bitmap;",
            "createBitmap",
            "(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
            &[3, 2, cfg_argb],
        )
        .unwrap(),
    );
    call(&mut vm, bm2, "eraseColor", "(I)V", &[0xFF112233]);
    assert_eq!(
        call(&mut vm, bm2, "getPixel", "(II)I", &[2, 1]),
        Outcome::ReturnInt(0xFF112233u32 as i32)
    );
    call(&mut vm, bm2, "setPixel", "(III)V", &[1, 0, 0xFF445566]);
    assert_eq!(
        call(&mut vm, bm2, "getPixel", "(II)I", &[1, 0]),
        Outcome::ReturnInt(0xFF445566u32 as i32)
    );
    let px = int_array(
        &mut vm,
        &[
            0xFF010203u32 as i32,
            0xFF040506u32 as i32,
            0xFF070809u32 as i32,
        ],
    );
    call(
        &mut vm,
        bm2,
        "setPixels",
        "([IIIIIII)V",
        &[px, 0, 3, 0, 1, 3, 1],
    );
    assert_eq!(
        call(&mut vm, bm2, "getPixel", "(II)I", &[2, 1]),
        Outcome::ReturnInt(0xFF070809u32 as i32)
    );

    // copy() across configs: pure primaries survive RGB_565 exactly,
    // the translucent white becomes opaque white.
    let cp = expect_handle(call(
        &mut vm,
        bm,
        "copy",
        "(Landroid/graphics/Bitmap$Config;Z)Landroid/graphics/Bitmap;",
        &[cfg_565, 1],
    ));
    assert_eq!(
        call(
            &mut vm,
            cp,
            "getConfig",
            "()Landroid/graphics/Bitmap$Config;",
            &[]
        ),
        Outcome::ReturnObject(cfg_565)
    );
    assert_eq!(
        call(&mut vm, cp, "isMutable", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        call(&mut vm, cp, "getPixel", "(II)I", &[0, 0]),
        Outcome::ReturnInt(0xFFFF0000u32 as i32)
    );
    assert_eq!(
        call(&mut vm, cp, "getPixel", "(II)I", &[1, 1]),
        Outcome::ReturnInt(-1)
    );

    // extractAlpha(): ALPHA_8 bitmap holding the raw alpha bytes.
    let alpha = expect_handle(call(
        &mut vm,
        bm,
        "extractAlpha",
        "()Landroid/graphics/Bitmap;",
        &[],
    ));
    assert_eq!(
        call(
            &mut vm,
            alpha,
            "getConfig",
            "()Landroid/graphics/Bitmap$Config;",
            &[]
        ),
        Outcome::ReturnObject(cfg_a8)
    );
    match &vm
        .object(named_field(&vm, alpha, "mNativeBitmap"))
        .unwrap()
        .kind
    {
        ObjectKind::RustBitmap(b) => {
            assert_eq!(b.config, 2);
            assert_eq!(b.pixels, vec![255, 255, 255, 128]);
        }
        other => panic!("unexpected alpha kind {other:?}"),
    }

    // compress(PNG) writes a real PNG (signature + IHDR dimensions).
    let png_const = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$CompressFormat;", "PNG");
    let baos = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    vm.call_instance(baos, "<init>", "()V", &[baos]).unwrap();
    assert_eq!(
        call(
            &mut vm,
            bm,
            "compress",
            "(Landroid/graphics/Bitmap$CompressFormat;ILjava/io/OutputStream;)Z",
            &[png_const, 100, baos],
        ),
        Outcome::ReturnInt(1)
    );
    let png = expect_handle(call(&mut vm, baos, "toByteArray", "()[B", &[]));
    let byte_at = |vm: &Vm, a: u32, i: usize| vm.array_get_at(a, i).unwrap() as u8;
    assert_eq!(
        (0..8).map(|i| byte_at(&vm, png, i)).collect::<Vec<_>>(),
        vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    );
    assert_eq!(
        (0..4)
            .map(|i| byte_at(&vm, png, 12 + i))
            .collect::<Vec<_>>(),
        vec![b'I', b'H', b'D', b'R']
    );
    let be32 = |vm: &Vm, a: u32, at: usize| {
        (0..4).fold(0u32, |acc, i| (acc << 8) | byte_at(vm, a, at + i) as u32)
    };
    assert_eq!((be32(&vm, png, 16), be32(&vm, png, 20)), (2, 2));

    // copyPixelsToBuffer / copyPixelsFromBuffer through a ByteBuffer.
    let bb = expect_handle(
        vm.call_static_sig(
            "Ljava/nio/ByteBuffer;",
            "allocate",
            "(I)Ljava/nio/ByteBuffer;",
            &[16],
        )
        .unwrap(),
    );
    call(
        &mut vm,
        bm,
        "copyPixelsToBuffer",
        "(Ljava/nio/Buffer;)V",
        &[bb],
    );
    assert_eq!(
        vm.call_instance(bb, "position", "()I", &[bb]).unwrap(),
        Outcome::ReturnInt(16)
    );
    let raw = expect_handle(vm.call_instance(bb, "array", "()[B", &[bb]).unwrap());
    assert_eq!(
        (0..4).map(|i| byte_at(&vm, raw, i)).collect::<Vec<_>>(),
        vec![0x00, 0x00, 0xFF, 0xFF]
    );

    // Parcel round-trip through the Java CREATOR.
    let parcel = obtain_parcel(&mut vm);
    call(
        &mut vm,
        bm,
        "writeToParcel",
        "(Landroid/os/Parcel;I)V",
        &[parcel, 0],
    );
    vm.call_instance(parcel, "setDataPosition", "(I)V", &[parcel, 0])
        .unwrap();
    let creator = vm.get_static(
        "Landroid/graphics/Bitmap;",
        "CREATOR",
        "Landroid/os/Parcelable$Creator;",
    );
    assert_ne!(creator, 0);
    let restored = expect_handle(
        vm.call_instance(
            creator,
            "createFromParcel",
            "(Landroid/os/Parcel;)Landroid/graphics/Bitmap;",
            &[creator, parcel],
        )
        .unwrap(),
    );
    assert_eq!(
        call(&mut vm, restored, "getPixel", "(II)I", &[1, 1]),
        Outcome::ReturnInt(colors[3])
    );

    // recycle() empties the backing store and flips isRecycled.
    call(&mut vm, bm2, "recycle", "()V", &[]);
    assert_eq!(
        call(&mut vm, bm2, "isRecycled", "()Z", &[]),
        Outcome::ReturnInt(1)
    );
    match &vm
        .object(named_field(&vm, bm2, "mNativeBitmap"))
        .unwrap()
        .kind
    {
        ObjectKind::RustBitmap(b) => assert!(b.pixels.is_empty()),
        other => panic!("unexpected recycled kind {other:?}"),
    }

    // createBitmap rejects non-positive dimensions in the Java wrapper.
    assert!(vm
        .call_static_sig(
            "Landroid/graphics/Bitmap;",
            "createBitmap",
            "(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
            &[0, 2, cfg_argb],
        )
        .is_err());
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn bitmap_factory_and_shader_basics() {
    use asteroid_dex::FieldRef;
    use asteroid_vm::{ObjectKind, ShaderGeom};

    let (_dex, mut vm) = load();
    let cfg_argb = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "ARGB_8888");
    let cfg_565 = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "RGB_565");
    let colors: [i32; 4] = [
        0xFFFF0000u32 as i32,
        0xFF00FF00u32 as i32,
        0xFF0000FFu32 as i32,
        0x80FFFFFFu32 as i32,
    ];
    let arr = int_array(&mut vm, &colors);
    let bm = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Bitmap;",
            "createBitmap",
            "([IIIIILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
            &[arr, 0, 2, 2, 2, cfg_argb],
        )
        .unwrap(),
    );

    // Encode to PNG through Bitmap.compress, then decode it back.
    let png_const = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$CompressFormat;", "PNG");
    let baos = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    vm.call_instance(baos, "<init>", "()V", &[baos]).unwrap();
    assert_eq!(
        vm.call_instance(
            bm,
            "compress",
            "(Landroid/graphics/Bitmap$CompressFormat;ILjava/io/OutputStream;)Z",
            &[bm, png_const, 100, baos],
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
    let png = expect_handle(
        vm.call_instance(baos, "toByteArray", "()[B", &[baos])
            .unwrap(),
    );
    let png_len = vm.array_len(png).unwrap() as u32;
    let decode = |vm: &mut Vm, opts: u32, data: u32, len: u32| {
        vm.call_static_sig(
            "Landroid/graphics/BitmapFactory;",
            "decodeByteArray",
            "([BIILandroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;",
            &[data, 0, len, opts],
        )
        .unwrap()
    };
    let decoded = expect_handle(decode(&mut vm, 0, png, png_len));
    assert_eq!(
        vm.call_instance(
            decoded,
            "getConfig",
            "()Landroid/graphics/Bitmap$Config;",
            &[decoded]
        )
        .unwrap(),
        Outcome::ReturnObject(cfg_argb)
    );
    for (x, y, want) in [
        (0, 0, colors[0]),
        (1, 0, colors[1]),
        (0, 1, colors[2]),
        (1, 1, colors[3]),
    ] {
        assert_eq!(
            vm.call_instance(decoded, "getPixel", "(II)I", &[decoded, x, y])
                .unwrap(),
            Outcome::ReturnInt(want),
            "decoded pixel ({x},{y})"
        );
    }

    // Undecodable data yields null, as in AOSP.
    let garbage = vm.alloc_array("[B", 4).unwrap();
    assert_eq!(decode(&mut vm, 0, garbage, 4), Outcome::ReturnObject(0));

    let set_opt = |vm: &mut Vm, opts: u32, name: &str, ty: &str, value: u32| {
        vm.set_field(
            opts,
            &FieldRef {
                class_type: "Landroid/graphics/BitmapFactory$Options;".into(),
                field_type: ty.into(),
                name: name.into(),
            },
            value,
        )
        .unwrap();
    };
    let new_opts = |vm: &mut Vm| {
        let o = vm
            .alloc_object("Landroid/graphics/BitmapFactory$Options;")
            .unwrap();
        vm.call_instance(o, "<init>", "()V", &[o]).unwrap();
        o
    };

    // inJustDecodeBounds: null result, dimensions + mime type filled in.
    let opts = new_opts(&mut vm);
    set_opt(&mut vm, opts, "inJustDecodeBounds", "Z", 1);
    assert_eq!(
        decode(&mut vm, opts, png, png_len),
        Outcome::ReturnObject(0)
    );
    assert_eq!(named_field(&vm, opts, "outWidth"), 2);
    assert_eq!(named_field(&vm, opts, "outHeight"), 2);
    assert_eq!(
        vm.string_value(named_field(&vm, opts, "outMimeType")),
        Some("image/png")
    );

    // inPreferredConfig RGB_565 converts the decoded pixels.
    let opts565 = new_opts(&mut vm);
    set_opt(
        &mut vm,
        opts565,
        "inPreferredConfig",
        "Landroid/graphics/Bitmap$Config;",
        cfg_565,
    );
    let dec565 = expect_handle(decode(&mut vm, opts565, png, png_len));
    assert_eq!(
        vm.call_instance(
            dec565,
            "getConfig",
            "()Landroid/graphics/Bitmap$Config;",
            &[dec565]
        )
        .unwrap(),
        Outcome::ReturnObject(cfg_565)
    );
    assert_eq!(
        vm.call_instance(dec565, "getPixel", "(II)I", &[dec565, 0, 0])
            .unwrap(),
        Outcome::ReturnInt(colors[0])
    );

    // inSampleSize=2 shrinks 2x2 to the top-left 1x1 pixel.
    let opts_s = new_opts(&mut vm);
    set_opt(&mut vm, opts_s, "inSampleSize", "I", 2);
    let dec_s = expect_handle(decode(&mut vm, opts_s, png, png_len));
    assert_eq!(
        vm.call_instance(dec_s, "getWidth", "()I", &[dec_s])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(dec_s, "getPixel", "(II)I", &[dec_s, 0, 0])
            .unwrap(),
        Outcome::ReturnInt(colors[0])
    );

    // decodeStream(Java wrapper -> nativeDecodeStream over read([B)I).
    let bais = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
    vm.call_instance(bais, "<init>", "([B)V", &[bais, png])
        .unwrap();
    let dec_stream = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/BitmapFactory;",
            "decodeStream",
            "(Ljava/io/InputStream;)Landroid/graphics/Bitmap;",
            &[bais],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(dec_stream, "getPixel", "(II)I", &[dec_stream, 1, 0])
            .unwrap(),
        Outcome::ReturnInt(colors[1])
    );

    // BitmapShader snapshots the bitmap with per-axis tile modes.
    let repeat = paint_enum_const(&mut vm, "Landroid/graphics/Shader$TileMode;", "REPEAT");
    let clamp = paint_enum_const(&mut vm, "Landroid/graphics/Shader$TileMode;", "CLAMP");
    let shader = vm.alloc_object("Landroid/graphics/BitmapShader;").unwrap();
    vm.call_instance(
        shader,
        "<init>",
        "(Landroid/graphics/Bitmap;Landroid/graphics/Shader$TileMode;Landroid/graphics/Shader$TileMode;)V",
        &[shader, bm, repeat, clamp],
    )
    .unwrap();
    let native_h = named_field(&vm, shader, "native_instance");
    assert_ne!(native_h, 0);
    match &vm.object(native_h).unwrap().kind {
        ObjectKind::RustShader(b) => match &b.geom {
            ShaderGeom::Bitmap {
                bits,
                tile_x,
                tile_y,
            } => {
                assert_eq!((*tile_x, *tile_y), (1, 0));
                assert_eq!((bits.width, bits.height, bits.config), (2, 2, 6));
                assert_eq!(bits.pixels.len(), 4);
            }
            other => panic!("unexpected shader geom {other:?}"),
        },
        other => panic!("unexpected shader kind {other:?}"),
    }
    let p = paint_new(&mut vm);
    assert_eq!(
        paint_call(
            &mut vm,
            p,
            "setShader",
            "(Landroid/graphics/Shader;)Landroid/graphics/Shader;",
            &[shader]
        ),
        Outcome::ReturnObject(shader)
    );
    // Out-of-range tile mode is rejected by the native constructor.
    let bmp_h = named_field(&vm, bm, "mNativeBitmap");
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/graphics/BitmapShader;",
            "nativeCreate",
            "(III)I",
            &[bmp_h, 7, 0],
        ),
        Err(VmError::IllegalArgument(_))
    ));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn canvas_basics() {
    let (_dex, mut vm) = load();
    let cfg_argb = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "ARGB_8888");
    let make_canvas = |vm: &mut Vm, w: i32, h: i32| -> (u32, u32) {
        let bm = expect_handle(
            vm.call_static_sig(
                "Landroid/graphics/Bitmap;",
                "createBitmap",
                "(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
                &[w as u32, h as u32, cfg_argb],
            )
            .unwrap(),
        );
        let c = vm.alloc_object("Landroid/graphics/Canvas;").unwrap();
        vm.call_instance(c, "<init>", "(Landroid/graphics/Bitmap;)V", &[c, bm])
            .unwrap();
        (c, bm)
    };
    let pixel = |vm: &mut Vm, bm: u32, x: u32, y: u32| {
        vm.call_instance(bm, "getPixel", "(II)I", &[bm, x, y])
            .unwrap()
    };
    let color_paint = |vm: &mut Vm, color: u32| {
        let p = paint_new(vm);
        paint_call(vm, p, "setColor", "(I)V", &[color]);
        p
    };

    // Raster canvas bound to a bitmap: dims, drawColor.
    let (c, bm) = make_canvas(&mut vm, 8, 8);
    assert_ne!(named_field(&vm, c, "mNativeCanvas"), 0);
    assert_eq!(
        vm.call_instance(c, "getWidth", "()I", &[c]).unwrap(),
        Outcome::ReturnInt(8)
    );
    assert_eq!(
        vm.call_instance(c, "getHeight", "()I", &[c]).unwrap(),
        Outcome::ReturnInt(8)
    );
    let blue = 0xFF112233u32;
    vm.call_instance(c, "drawColor", "(I)V", &[c, blue])
        .unwrap();
    assert_eq!(pixel(&mut vm, bm, 0, 0), Outcome::ReturnInt(blue as i32));
    assert_eq!(pixel(&mut vm, bm, 7, 7), Outcome::ReturnInt(blue as i32));

    // save/translate/drawRect/restore with matrix introspection.
    let red_paint = color_paint(&mut vm, 0xFFFF0000);
    assert_eq!(
        vm.call_instance(c, "getSaveCount", "()I", &[c]).unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(c, "save", "()I", &[c]).unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_instance(c, "getSaveCount", "()I", &[c]).unwrap(),
        Outcome::ReturnInt(2)
    );
    vm.call_instance(c, "translate", "(FF)V", &[c, fb(2.0), fb(2.0)])
        .unwrap();
    let m = mat_new(&mut vm);
    vm.call_instance(c, "getMatrix", "(Landroid/graphics/Matrix;)V", &[c, m])
        .unwrap();
    assert_eq!(
        mat_values(&mut vm, m),
        [1.0, 0.0, 2.0, 0.0, 1.0, 2.0, 0.0, 0.0, 1.0]
    );
    vm.call_instance(
        c,
        "drawRect",
        "(FFFFLandroid/graphics/Paint;)V",
        &[c, fb(0.0), fb(0.0), fb(3.0), fb(3.0), red_paint],
    )
    .unwrap();
    assert_eq!(
        pixel(&mut vm, bm, 2, 2),
        Outcome::ReturnInt(0xFFFF0000u32 as i32)
    );
    assert_eq!(
        pixel(&mut vm, bm, 4, 4),
        Outcome::ReturnInt(0xFFFF0000u32 as i32)
    );
    assert_eq!(pixel(&mut vm, bm, 1, 1), Outcome::ReturnInt(blue as i32));
    vm.call_instance(c, "restore", "()V", &[c]).unwrap();
    assert_eq!(
        vm.call_instance(c, "getSaveCount", "()I", &[c]).unwrap(),
        Outcome::ReturnInt(1)
    );
    let m2 = mat_new(&mut vm);
    vm.call_instance(c, "getMatrix", "(Landroid/graphics/Matrix;)V", &[c, m2])
        .unwrap();
    assert_eq!(
        mat_values(&mut vm, m2),
        [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
    );

    // clipRect intersects, getClipBounds reports the device clip.
    assert_eq!(
        vm.call_instance(
            c,
            "clipRect",
            "(FFFF)Z",
            &[c, fb(2.0), fb(2.0), fb(5.0), fb(5.0)]
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
    let bounds = expect_handle(
        vm.call_instance(c, "getClipBounds", "()Landroid/graphics/Rect;", &[c])
            .unwrap(),
    );
    assert_eq!(named_field(&vm, bounds, "left"), 2);
    assert_eq!(named_field(&vm, bounds, "top"), 2);
    assert_eq!(named_field(&vm, bounds, "right"), 5);
    assert_eq!(named_field(&vm, bounds, "bottom"), 5);
    vm.call_instance(c, "drawColor", "(I)V", &[c, 0xFF00FF00])
        .unwrap();
    assert_eq!(
        pixel(&mut vm, bm, 3, 3),
        Outcome::ReturnInt(0xFF00FF00u32 as i32)
    );
    assert_eq!(pixel(&mut vm, bm, 0, 0), Outcome::ReturnInt(blue as i32));

    // drawCircle and drawPath fills.
    let restore_all = |vm: &mut Vm, c: u32| {
        let n = match vm.call_instance(c, "getSaveCount", "()I", &[c]).unwrap() {
            Outcome::ReturnInt(i) => i,
            other => panic!("{other:?}"),
        };
        vm.call_instance(c, "restoreToCount", "(I)V", &[c, 1])
            .unwrap();
        assert_eq!(
            vm.call_instance(c, "getSaveCount", "()I", &[c]).unwrap(),
            Outcome::ReturnInt(1)
        );
        let _ = n;
    };
    let (c2, bm2) = make_canvas(&mut vm, 8, 8);
    let green_paint = color_paint(&mut vm, 0xFF00FF00);
    vm.call_instance(
        c2,
        "drawCircle",
        "(FFFLandroid/graphics/Paint;)V",
        &[c2, fb(4.0), fb(4.0), fb(2.0), green_paint],
    )
    .unwrap();
    assert_eq!(
        pixel(&mut vm, bm2, 4, 4),
        Outcome::ReturnInt(0xFF00FF00u32 as i32)
    );
    assert_eq!(
        pixel(&mut vm, bm2, 4, 2),
        Outcome::ReturnInt(0xFF00FF00u32 as i32)
    );
    assert_eq!(pixel(&mut vm, bm2, 0, 0), Outcome::ReturnInt(0));
    let path = vm.alloc_object("Landroid/graphics/Path;").unwrap();
    vm.call_instance(path, "<init>", "()V", &[path]).unwrap();
    path_call(&mut vm, path, "moveTo", "(FF)V", &[fb(1.0), fb(1.0)]);
    path_call(&mut vm, path, "lineTo", "(FF)V", &[fb(6.0), fb(1.0)]);
    path_call(&mut vm, path, "lineTo", "(FF)V", &[fb(6.0), fb(6.0)]);
    path_call(&mut vm, path, "lineTo", "(FF)V", &[fb(1.0), fb(6.0)]);
    path_call(&mut vm, path, "close", "()V", &[]);
    let yellow_paint = color_paint(&mut vm, 0xFFFFFF00);
    vm.call_instance(
        c2,
        "drawPath",
        "(Landroid/graphics/Path;Landroid/graphics/Paint;)V",
        &[c2, path, yellow_paint],
    )
    .unwrap();
    assert_eq!(
        pixel(&mut vm, bm2, 3, 3),
        Outcome::ReturnInt(0xFFFFFF00u32 as i32)
    );
    assert_eq!(pixel(&mut vm, bm2, 0, 0), Outcome::ReturnInt(0));

    // drawBitmap at an offset, then scaled Rect->RectF.
    let src_colors: [i32; 4] = [
        0xFFFF0000u32 as i32,
        0xFF00FF00u32 as i32,
        0xFF0000FFu32 as i32,
        0xFFFFFFFFu32 as i32,
    ];
    let src_arr = int_array(&mut vm, &src_colors);
    let src = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Bitmap;",
            "createBitmap",
            "([IIIIILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
            &[src_arr, 0, 2, 2, 2, cfg_argb],
        )
        .unwrap(),
    );
    let (c3, bm3) = make_canvas(&mut vm, 8, 8);
    let plain_paint = paint_new(&mut vm);
    vm.call_instance(
        c3,
        "drawBitmap",
        "(Landroid/graphics/Bitmap;FFLandroid/graphics/Paint;)V",
        &[c3, src, fb(0.0), fb(0.0), plain_paint],
    )
    .unwrap();
    assert_eq!(pixel(&mut vm, bm3, 0, 0), Outcome::ReturnInt(src_colors[0]));
    assert_eq!(pixel(&mut vm, bm3, 1, 1), Outcome::ReturnInt(src_colors[3]));
    assert_eq!(pixel(&mut vm, bm3, 2, 2), Outcome::ReturnInt(0));
    let srect = vm.alloc_object("Landroid/graphics/Rect;").unwrap();
    vm.call_instance(srect, "<init>", "()V", &[srect]).unwrap();
    vm.call_instance(srect, "set", "(IIII)V", &[srect, 0, 0, 2, 2])
        .unwrap();
    let drect = vm.alloc_object("Landroid/graphics/RectF;").unwrap();
    vm.call_instance(drect, "<init>", "()V", &[drect]).unwrap();
    vm.call_instance(
        drect,
        "set",
        "(FFFF)V",
        &[drect, fb(0.0), fb(0.0), fb(8.0), fb(8.0)],
    )
    .unwrap();
    vm.call_instance(c3, "drawBitmap", "(Landroid/graphics/Bitmap;Landroid/graphics/Rect;Landroid/graphics/RectF;Landroid/graphics/Paint;)V", &[c3, src, srect, drect, plain_paint]).unwrap();
    assert_eq!(pixel(&mut vm, bm3, 0, 0), Outcome::ReturnInt(src_colors[0]));
    assert_eq!(pixel(&mut vm, bm3, 7, 0), Outcome::ReturnInt(src_colors[1]));
    assert_eq!(pixel(&mut vm, bm3, 0, 7), Outcome::ReturnInt(src_colors[2]));
    assert_eq!(pixel(&mut vm, bm3, 7, 7), Outcome::ReturnInt(src_colors[3]));

    // Unbound canvas, then setBitmap.
    let c4 = vm.alloc_object("Landroid/graphics/Canvas;").unwrap();
    vm.call_instance(c4, "<init>", "()V", &[c4]).unwrap();
    assert_eq!(
        vm.call_instance(c4, "getWidth", "()I", &[c4]).unwrap(),
        Outcome::ReturnInt(0)
    );
    vm.call_instance(c4, "drawColor", "(I)V", &[c4, 0xFFFF0000])
        .unwrap();
    vm.call_instance(c4, "setBitmap", "(Landroid/graphics/Bitmap;)V", &[c4, bm3])
        .unwrap();
    assert_eq!(
        vm.call_instance(c4, "getWidth", "()I", &[c4]).unwrap(),
        Outcome::ReturnInt(8)
    );

    // PorterDuff CLEAR via drawColor(color, mode).
    let clear = paint_enum_const(&mut vm, "Landroid/graphics/PorterDuff$Mode;", "CLEAR");
    vm.call_instance(
        c4,
        "drawColor",
        "(ILandroid/graphics/PorterDuff$Mode;)V",
        &[c4, 0, clear],
    )
    .unwrap();
    assert_eq!(pixel(&mut vm, bm3, 0, 0), Outcome::ReturnInt(0));

    // concat post-multiplies: T(1,0) then scale(2,2) gives [2,0,1; ...].
    let (c5, _bm5) = make_canvas(&mut vm, 8, 8);
    vm.call_instance(c5, "translate", "(FF)V", &[c5, fb(1.0), fb(0.0)])
        .unwrap();
    let sm = mat_new(&mut vm);
    vm.call_instance(sm, "setScale", "(FF)V", &[sm, fb(2.0), fb(2.0)])
        .unwrap();
    vm.call_instance(c5, "concat", "(Landroid/graphics/Matrix;)V", &[c5, sm])
        .unwrap();
    let m5 = mat_new(&mut vm);
    vm.call_instance(c5, "getMatrix", "(Landroid/graphics/Matrix;)V", &[c5, m5])
        .unwrap();
    assert_eq!(
        mat_values(&mut vm, m5),
        [2.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0]
    );

    // saveLayer returns a count restoreToCount can unwind.
    let layer_rect = vm.alloc_object("Landroid/graphics/RectF;").unwrap();
    vm.call_instance(layer_rect, "<init>", "()V", &[layer_rect])
        .unwrap();
    vm.call_instance(
        layer_rect,
        "set",
        "(FFFF)V",
        &[layer_rect, fb(0.0), fb(0.0), fb(8.0), fb(8.0)],
    )
    .unwrap();
    let saved = vm
        .call_instance(
            c5,
            "saveLayer",
            "(Landroid/graphics/RectF;Landroid/graphics/Paint;I)I",
            &[c5, layer_rect, plain_paint, 0x1F],
        )
        .unwrap();
    assert_eq!(saved, Outcome::ReturnInt(1));
    vm.call_instance(c5, "translate", "(FF)V", &[c5, fb(3.0), fb(0.0)])
        .unwrap();
    vm.call_instance(c5, "restoreToCount", "(I)V", &[c5, 1])
        .unwrap();
    let m6 = mat_new(&mut vm);
    vm.call_instance(c5, "getMatrix", "(Landroid/graphics/Matrix;)V", &[c5, m6])
        .unwrap();
    assert_eq!(
        mat_values(&mut vm, m6),
        [2.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0]
    );
    restore_all(&mut vm, c5);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn ninepatch_and_picture_basics() {
    use asteroid_vm::ObjectKind;

    let (_dex, mut vm) = load();
    let cfg_argb = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "ARGB_8888");
    let make_canvas = |vm: &mut Vm, w: i32, h: i32| -> (u32, u32) {
        let bm = expect_handle(
            vm.call_static_sig(
                "Landroid/graphics/Bitmap;",
                "createBitmap",
                "(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
                &[w as u32, h as u32, cfg_argb],
            )
            .unwrap(),
        );
        let c = vm.alloc_object("Landroid/graphics/Canvas;").unwrap();
        vm.call_instance(c, "<init>", "(Landroid/graphics/Bitmap;)V", &[c, bm])
            .unwrap();
        (c, bm)
    };
    let pixel = |vm: &mut Vm, bm: u32, x: u32, y: u32| {
        vm.call_instance(bm, "getPixel", "(II)I", &[bm, x, y])
            .unwrap()
    };
    let color_paint = |vm: &mut Vm, color: u32| {
        let p = paint_new(vm);
        paint_call(vm, p, "setColor", "(I)V", &[color]);
        p
    };

    // 5x5 source with a per-pixel pattern: r = x*50, g = y*50.
    let mut src_colors = [0i32; 25];
    for y in 0..5 {
        for x in 0..5 {
            src_colors[y * 5 + x] =
                (0xFF000000u32 | ((x as u32 * 50) << 16) | ((y as u32 * 50) << 8) | 0x40) as i32;
        }
    }
    let src_arr = int_array(&mut vm, &src_colors);
    let src = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Bitmap;",
            "createBitmap",
            "([IIIIILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
            &[src_arr, 0, 5, 5, 5, cfg_argb],
        )
        .unwrap(),
    );

    // Serialized Res_png_9patch chunk: stretch x/y in [1,3), center
    // cell (1,1) transparent, everything else NO_COLOR (sampled).
    let mut chunk_bytes: Vec<u8> = vec![0u8; 32];
    chunk_bytes[1] = 2;
    chunk_bytes[2] = 2;
    chunk_bytes[3] = 9;
    for v in [1i32, 3] {
        chunk_bytes.extend_from_slice(&v.to_le_bytes());
    }
    for v in [1i32, 3] {
        chunk_bytes.extend_from_slice(&v.to_le_bytes());
    }
    for v in [1u32, 1, 1, 1, 0, 1, 1, 1, 1] {
        chunk_bytes.extend_from_slice(&v.to_le_bytes());
    }
    let chunk = vm.alloc_array("[B", chunk_bytes.len()).unwrap();
    for (i, b) in chunk_bytes.iter().enumerate() {
        vm.array_set_at(chunk, i, *b as u64).unwrap();
    }
    assert_eq!(
        vm.call_static_sig(
            "Landroid/graphics/NinePatch;",
            "isNinePatchChunk",
            "([B)Z",
            &[chunk]
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
    let short_chunk = vm.alloc_array("[B", 2).unwrap();
    assert_eq!(
        vm.call_static_sig(
            "Landroid/graphics/NinePatch;",
            "isNinePatchChunk",
            "([B)Z",
            &[short_chunk]
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    let np_bad = vm.alloc_object("Landroid/graphics/NinePatch;").unwrap();
    match vm.call_instance(
        np_bad,
        "<init>",
        "(Landroid/graphics/Bitmap;[BLjava/lang/String;)V",
        &[np_bad, src, short_chunk, 0],
    ) {
        Err(VmError::UncaughtException(h)) => {
            assert_eq!(vm.object_class(h), Some("Ljava/lang/RuntimeException;"));
        }
        other => panic!("short chunk ctor returned {other:?}"),
    }

    let np = vm.alloc_object("Landroid/graphics/NinePatch;").unwrap();
    vm.call_instance(
        np,
        "<init>",
        "(Landroid/graphics/Bitmap;[BLjava/lang/String;)V",
        &[np, src, chunk, 0],
    )
    .unwrap();
    assert_eq!(
        vm.call_instance(np, "getWidth", "()I", &[np]).unwrap(),
        Outcome::ReturnInt(5)
    );

    let trect = vm.alloc_object("Landroid/graphics/Rect;").unwrap();
    vm.call_instance(trect, "<init>", "()V", &[trect]).unwrap();
    vm.call_instance(trect, "set", "(IIII)V", &[trect, 0, 0, 8, 8])
        .unwrap();
    let region = expect_handle(
        vm.call_instance(
            np,
            "getTransparentRegion",
            "(Landroid/graphics/Rect;)Landroid/graphics/Region;",
            &[np, trect],
        )
        .unwrap(),
    );
    match &vm
        .object(named_field(&vm, region, "mNativeRegion"))
        .unwrap()
        .kind
    {
        ObjectKind::RustRegion(rects) => assert_eq!(*rects, vec![[1, 1, 6, 6]]),
        other => panic!("unexpected region kind {other:?}"),
    }

    let (c, bm) = make_canvas(&mut vm, 8, 8);
    let dst_rect = vm.alloc_object("Landroid/graphics/Rect;").unwrap();
    vm.call_instance(dst_rect, "<init>", "()V", &[dst_rect])
        .unwrap();
    vm.call_instance(dst_rect, "set", "(IIII)V", &[dst_rect, 0, 0, 8, 8])
        .unwrap();
    vm.call_instance(
        np,
        "draw",
        "(Landroid/graphics/Canvas;Landroid/graphics/Rect;)V",
        &[np, c, dst_rect],
    )
    .unwrap();
    for (dx, dy, sx, sy) in [
        (0, 0, 0, 0),
        (1, 0, 1, 0),
        (6, 0, 3, 0),
        (0, 6, 0, 3),
        (7, 7, 4, 4),
        (2, 6, 1, 3),
    ] {
        assert_eq!(
            pixel(&mut vm, bm, dx, dy),
            pixel(&mut vm, src, sx, sy),
            "ninepatch ({dx},{dy}) <- src ({sx},{sy})"
        );
    }
    assert_eq!(
        pixel(&mut vm, bm, 3, 3),
        Outcome::ReturnInt(0),
        "transparent center cell"
    );

    // Picture recording -> playback, copy ctor, stream roundtrip.
    let dot_colors: [i32; 4] = [
        0xFF102030u32 as i32,
        0xFF405060u32 as i32,
        0xFF708090u32 as i32,
        0xFFA0B0C0u32 as i32,
    ];
    let dot_arr = int_array(&mut vm, &dot_colors);
    let dot = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Bitmap;",
            "createBitmap",
            "([IIIIILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
            &[dot_arr, 0, 2, 2, 2, cfg_argb],
        )
        .unwrap(),
    );
    let pic = vm.alloc_object("Landroid/graphics/Picture;").unwrap();
    vm.call_instance(pic, "<init>", "()V", &[pic]).unwrap();
    let rc = expect_handle(
        vm.call_instance(
            pic,
            "beginRecording",
            "(II)Landroid/graphics/Canvas;",
            &[pic, 8, 8],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(pic, "getWidth", "()I", &[pic]).unwrap(),
        Outcome::ReturnInt(8)
    );
    vm.call_instance(rc, "drawColor", "(I)V", &[rc, 0xFF112233])
        .unwrap();
    vm.call_instance(rc, "save", "()I", &[rc]).unwrap();
    vm.call_instance(rc, "translate", "(FF)V", &[rc, fb(2.0), fb(2.0)])
        .unwrap();
    let red_paint = color_paint(&mut vm, 0xFFFF0000);
    vm.call_instance(
        rc,
        "drawRect",
        "(FFFFLandroid/graphics/Paint;)V",
        &[rc, fb(0.0), fb(0.0), fb(3.0), fb(3.0), red_paint],
    )
    .unwrap();
    vm.call_instance(rc, "restore", "()V", &[rc]).unwrap();
    let plain_paint = paint_new(&mut vm);
    vm.call_instance(
        rc,
        "drawBitmap",
        "(Landroid/graphics/Bitmap;FFLandroid/graphics/Paint;)V",
        &[rc, dot, fb(5.0), fb(5.0), plain_paint],
    )
    .unwrap();
    vm.call_instance(pic, "endRecording", "()V", &[pic])
        .unwrap();

    let (c2, bm2) = make_canvas(&mut vm, 8, 8);
    vm.call_instance(pic, "draw", "(Landroid/graphics/Canvas;)V", &[pic, c2])
        .unwrap();
    assert_eq!(
        pixel(&mut vm, bm2, 0, 0),
        Outcome::ReturnInt(0xFF112233u32 as i32)
    );
    assert_eq!(
        pixel(&mut vm, bm2, 2, 2),
        Outcome::ReturnInt(0xFFFF0000u32 as i32)
    );
    assert_eq!(pixel(&mut vm, bm2, 5, 5), Outcome::ReturnInt(dot_colors[0]));
    assert_eq!(pixel(&mut vm, bm2, 6, 6), Outcome::ReturnInt(dot_colors[3]));

    // Playback under a translated canvas CTM.
    let (c3, bm3) = make_canvas(&mut vm, 8, 8);
    vm.call_instance(c3, "translate", "(FF)V", &[c3, fb(3.0), fb(0.0)])
        .unwrap();
    vm.call_instance(
        c3,
        "drawPicture",
        "(Landroid/graphics/Picture;)V",
        &[c3, pic],
    )
    .unwrap();
    assert_eq!(
        pixel(&mut vm, bm3, 5, 2),
        Outcome::ReturnInt(0xFFFF0000u32 as i32)
    );
    // Picture bounds shift with the base CTM: fill covers x>=3, not x=2.
    assert_eq!(pixel(&mut vm, bm3, 2, 2), Outcome::ReturnInt(0));
    assert_eq!(
        pixel(&mut vm, bm3, 3, 2),
        Outcome::ReturnInt(0xFF112233u32 as i32)
    );

    // Copy constructor clones the recording.
    let pic2 = vm.alloc_object("Landroid/graphics/Picture;").unwrap();
    vm.call_instance(
        pic2,
        "<init>",
        "(Landroid/graphics/Picture;)V",
        &[pic2, pic],
    )
    .unwrap();
    let (c4, bm4) = make_canvas(&mut vm, 8, 8);
    vm.call_instance(pic2, "draw", "(Landroid/graphics/Canvas;)V", &[pic2, c4])
        .unwrap();
    assert_eq!(
        pixel(&mut vm, bm4, 2, 2),
        Outcome::ReturnInt(0xFFFF0000u32 as i32)
    );

    // writeToStream -> createFromStream roundtrip.
    let baos = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    vm.call_instance(baos, "<init>", "()V", &[baos]).unwrap();
    vm.call_instance(
        pic,
        "writeToStream",
        "(Ljava/io/OutputStream;)V",
        &[pic, baos],
    )
    .unwrap();
    let bytes = expect_handle(
        vm.call_instance(baos, "toByteArray", "()[B", &[baos])
            .unwrap(),
    );
    let bais = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
    vm.call_instance(bais, "<init>", "([B)V", &[bais, bytes])
        .unwrap();
    let pic3 = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Picture;",
            "createFromStream",
            "(Ljava/io/InputStream;)Landroid/graphics/Picture;",
            &[bais],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(pic3, "getHeight", "()I", &[pic3]).unwrap(),
        Outcome::ReturnInt(8)
    );
    let (c5, bm5) = make_canvas(&mut vm, 8, 8);
    vm.call_instance(pic3, "draw", "(Landroid/graphics/Canvas;)V", &[pic3, c5])
        .unwrap();
    assert_eq!(
        pixel(&mut vm, bm5, 2, 2),
        Outcome::ReturnInt(0xFFFF0000u32 as i32)
    );
    assert_eq!(pixel(&mut vm, bm5, 6, 6), Outcome::ReturnInt(dot_colors[3]));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn movie_gif_overlay() {
    let (_dex, mut vm) = load();
    let cfg_argb = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "ARGB_8888");
    let make_canvas = |vm: &mut Vm, w: i32, h: i32| -> (u32, u32) {
        let bm = expect_handle(
            vm.call_static_sig(
                "Landroid/graphics/Bitmap;",
                "createBitmap",
                "(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
                &[w as u32, h as u32, cfg_argb],
            )
            .unwrap(),
        );
        let c = vm.alloc_object("Landroid/graphics/Canvas;").unwrap();
        vm.call_instance(c, "<init>", "(Landroid/graphics/Bitmap;)V", &[c, bm])
            .unwrap();
        (c, bm)
    };
    let pixel = |vm: &mut Vm, bm: u32, x: u32, y: u32| {
        vm.call_instance(bm, "getPixel", "(II)I", &[bm, x, y])
            .unwrap()
    };
    let byte_array = |vm: &mut Vm, bytes: &[u8]| {
        let a = vm.alloc_array("[B", bytes.len()).unwrap();
        for (i, b) in bytes.iter().enumerate() {
            vm.array_set_at(a, i, *b as u64).unwrap();
        }
        a
    };

    // GIF89a 4x2, global palette [black, red, green, blue]:
    // frame 0 (100 ms) indices [1,2,3,0, 0,1,2,3],
    // frame 1 (50 ms, transparent index 0) indices [2,2,2,2, 0,3,3,0].
    const GIF_A: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x04, 0x00, 0x02, 0x00, 0x81, 0x00, 0x00, 0x00, 0x00,
        0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x21, 0xf9, 0x04, 0x00, 0x0a,
        0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x02, 0x00, 0x00, 0x02, 0x04,
        0x8c, 0x06, 0x60, 0x53, 0x00, 0x21, 0xf9, 0x04, 0x01, 0x05, 0x00, 0x00, 0x00, 0x2c, 0x00,
        0x00, 0x00, 0x00, 0x04, 0x00, 0x02, 0x00, 0x00, 0x02, 0x04, 0x94, 0x05, 0x33, 0x50, 0x00,
        0x3b,
    ];
    let arr = byte_array(&mut vm, GIF_A);
    let mov = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Movie;",
            "decodeByteArray",
            "([BII)Landroid/graphics/Movie;",
            &[arr, 0, GIF_A.len() as u32],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(mov, "width", "()I", &[mov]).unwrap(),
        Outcome::ReturnInt(4)
    );
    assert_eq!(
        vm.call_instance(mov, "height", "()I", &[mov]).unwrap(),
        Outcome::ReturnInt(2)
    );
    assert_eq!(
        vm.call_instance(mov, "duration", "()I", &[mov]).unwrap(),
        Outcome::ReturnInt(150)
    );
    assert_eq!(
        vm.call_instance(mov, "isOpaque", "()Z", &[mov]).unwrap(),
        Outcome::ReturnInt(0)
    );

    // SkMovie::setTime state machine: first call changes, same-time
    // and same-frame calls do not, times clamp to the duration.
    let set_time = |vm: &mut Vm, ms: u32| {
        vm.call_instance(mov, "setTime", "(I)Z", &[mov, ms])
            .unwrap()
    };
    assert_eq!(set_time(&mut vm, 0), Outcome::ReturnInt(1));
    assert_eq!(set_time(&mut vm, 0), Outcome::ReturnInt(0));
    assert_eq!(set_time(&mut vm, 100), Outcome::ReturnInt(0));
    assert_eq!(set_time(&mut vm, 101), Outcome::ReturnInt(1));
    assert_eq!(set_time(&mut vm, 150), Outcome::ReturnInt(0));
    assert_eq!(set_time(&mut vm, 9999), Outcome::ReturnInt(0));
    assert_eq!(set_time(&mut vm, 0), Outcome::ReturnInt(1));

    // Frame 0 through the dex draw(Canvas,FF)V overload (null paint).
    let (c, bm) = make_canvas(&mut vm, 4, 2);
    vm.call_instance(
        mov,
        "draw",
        "(Landroid/graphics/Canvas;FF)V",
        &[mov, c, fb(0.0), fb(0.0)],
    )
    .unwrap();
    let red = 0xFFFF0000u32 as i32;
    let green = 0xFF00FF00u32 as i32;
    let blue = 0xFF0000FFu32 as i32;
    let black = 0xFF000000u32 as i32;
    for (x, y, want) in [
        (0, 0, red),
        (1, 0, green),
        (2, 0, blue),
        (3, 0, black),
        (0, 1, black),
        (1, 1, red),
        (2, 1, green),
        (3, 1, blue),
    ] {
        assert_eq!(
            pixel(&mut vm, bm, x, y),
            Outcome::ReturnInt(want),
            "frame0 ({x},{y})"
        );
    }

    // Frame 1 over it (native 4-arg draw with a real Paint): the
    // transparent index leaves the previous pixels untouched.
    assert_eq!(set_time(&mut vm, 101), Outcome::ReturnInt(1));
    let paint = paint_new(&mut vm);
    vm.call_instance(
        mov,
        "draw",
        "(Landroid/graphics/Canvas;FFLandroid/graphics/Paint;)V",
        &[mov, c, fb(0.0), fb(0.0), paint],
    )
    .unwrap();
    for (x, y, want) in [
        (0, 0, green),
        (1, 0, green),
        (2, 0, green),
        (3, 0, green),
        (0, 1, black),
        (1, 1, blue),
        (2, 1, blue),
        (3, 1, blue),
    ] {
        assert_eq!(
            pixel(&mut vm, bm, x, y),
            Outcome::ReturnInt(want),
            "frame1 ({x},{y})"
        );
    }

    // A fresh movie drawn without setTime shows the t=0 frame
    // (SkMovie::bitmap forces setTime(0)).
    let mov2 = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Movie;",
            "decodeByteArray",
            "([BII)Landroid/graphics/Movie;",
            &[arr, 0, GIF_A.len() as u32],
        )
        .unwrap(),
    );
    let (c2, bm2) = make_canvas(&mut vm, 4, 2);
    vm.call_instance(
        mov2,
        "draw",
        "(Landroid/graphics/Canvas;FF)V",
        &[mov2, c2, fb(0.0), fb(0.0)],
    )
    .unwrap();
    assert_eq!(pixel(&mut vm, bm2, 0, 0), Outcome::ReturnInt(red));
    assert_eq!(pixel(&mut vm, bm2, 3, 1), Outcome::ReturnInt(blue));

    // decodeStream drains a real InputStream.
    let bais = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
    vm.call_instance(bais, "<init>", "([B)V", &[bais, arr])
        .unwrap();
    let mov3 = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Movie;",
            "decodeStream",
            "(Ljava/io/InputStream;)Landroid/graphics/Movie;",
            &[bais],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(mov3, "duration", "()I", &[mov3]).unwrap(),
        Outcome::ReturnInt(150)
    );

    // decodeFile / decodeTempStream are real dex bytecode over the
    // FileInputStream native; a missing file decodes to null.
    let path = std::env::temp_dir().join("android2_movie_test.gif");
    std::fs::write(&path, GIF_A).unwrap();
    let path_s = vm.alloc_string(path.to_str().unwrap());
    let mov4 = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Movie;",
            "decodeFile",
            "(Ljava/lang/String;)Landroid/graphics/Movie;",
            &[path_s],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(mov4, "width", "()I", &[mov4]).unwrap(),
        Outcome::ReturnInt(4)
    );
    let missing_s = vm.alloc_string("/nonexistent/android2_movie_test.gif");
    assert_eq!(
        vm.call_static_sig(
            "Landroid/graphics/Movie;",
            "decodeFile",
            "(Ljava/lang/String;)Landroid/graphics/Movie;",
            &[missing_s],
        )
        .unwrap(),
        Outcome::ReturnObject(0)
    );
    let _ = std::fs::remove_file(&path);

    // Out-of-bounds decodeByteArray ranges raise
    // ArrayIndexOutOfBoundsException (the JNI bounds check); at the
    // host boundary the native VmError surfaces raw, exactly like
    // NinePatch's validateNinePatchChunk RuntimeException does when
    // driven through dex bytecode.
    for (off, len) in [(0u32, GIF_A.len() as u32 + 1), (u32::MAX, 4)] {
        match vm.call_static_sig(
            "Landroid/graphics/Movie;",
            "decodeByteArray",
            "([BII)Landroid/graphics/Movie;",
            &[arr, off, len],
        ) {
            Err(VmError::ArrayIndexOutOfBounds { len: blen, .. }) => {
                assert_eq!(blen, GIF_A.len());
            }
            other => panic!("bounds ({off},{len}) returned {other:?}"),
        }
    }

    // Non-GIF bytes decode to null (factory stamp check).
    let junk = byte_array(&mut vm, b"NOPE not a gif at all");
    assert_eq!(
        vm.call_static_sig(
            "Landroid/graphics/Movie;",
            "decodeByteArray",
            "([BII)Landroid/graphics/Movie;",
            &[junk, 0, 20],
        )
        .unwrap(),
        Outcome::ReturnObject(0)
    );

    // Stamp matches but the body is truncated: DGifSlurp fails, so
    // the movie exists with zeroed info and draws nothing.
    const GIF_D: &[u8] = &[0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x04, 0x00];
    let darr = byte_array(&mut vm, GIF_D);
    let movd = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Movie;",
            "decodeByteArray",
            "([BII)Landroid/graphics/Movie;",
            &[darr, 0, GIF_D.len() as u32],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(movd, "width", "()I", &[movd]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(movd, "duration", "()I", &[movd]).unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(movd, "setTime", "(I)Z", &[movd, 0])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
    let (cd, bd) = make_canvas(&mut vm, 2, 2);
    vm.call_instance(
        movd,
        "draw",
        "(Landroid/graphics/Canvas;FF)V",
        &[movd, cd, fb(0.0), fb(0.0)],
    )
    .unwrap();
    assert_eq!(pixel(&mut vm, bd, 0, 0), Outcome::ReturnInt(0));

    // Interlaced single frame (2x8): file rows arrive in passes
    // 0,4,2,6,1,3,5,7 and SkMovie deinterlaces them (the only —
    // hence last — frame carries the interlace flag).
    const GIF_B: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x02, 0x00, 0x08, 0x00, 0x82, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x24, 0x24, 0x24, 0x48, 0x48, 0x48, 0x6c, 0x6c, 0x6c, 0x90, 0x90, 0x90, 0xb4, 0xb4,
        0xb4, 0xd8, 0xd8, 0xd8, 0xfc, 0xfc, 0xfc, 0x21, 0xf9, 0x04, 0x00, 0x0a, 0x00, 0x00, 0x00,
        0x2c, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x08, 0x00, 0x40, 0x03, 0x0b, 0x08, 0x40, 0x24,
        0x62, 0x26, 0x84, 0x31, 0x4a, 0x39, 0x27, 0x01, 0x00, 0x3b,
    ];
    let barr = byte_array(&mut vm, GIF_B);
    let movb = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Movie;",
            "decodeByteArray",
            "([BII)Landroid/graphics/Movie;",
            &[barr, 0, GIF_B.len() as u32],
        )
        .unwrap(),
    );
    assert_eq!(
        vm.call_instance(movb, "duration", "()I", &[movb]).unwrap(),
        Outcome::ReturnInt(100)
    );
    let (cb, bb) = make_canvas(&mut vm, 2, 8);
    vm.call_instance(
        movb,
        "draw",
        "(Landroid/graphics/Canvas;FF)V",
        &[movb, cb, fb(0.0), fb(0.0)],
    )
    .unwrap();
    for y in 0..8u32 {
        let v = y * 36;
        let want = (0xFF00_0000u32 | (v << 16) | (v << 8) | v) as i32;
        assert_eq!(
            pixel(&mut vm, bb, 0, y),
            Outcome::ReturnInt(want),
            "interlaced row {y}"
        );
        assert_eq!(
            pixel(&mut vm, bb, 1, y),
            Outcome::ReturnInt(want),
            "interlaced row {y}"
        );
    }

    // SkMovie prefers the GLOBAL color map over a frame's local one:
    // index 1 is red globally but green locally, so grazing the
    // local map would draw green — Skia draws red.
    const GIF_C: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x02, 0x00, 0x01, 0x00, 0x81, 0x00, 0x00, 0x00, 0x00,
        0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x2c, 0x00, 0x00, 0x00, 0x00,
        0x02, 0x00, 0x01, 0x00, 0x81, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00,
        0xff, 0xff, 0x02, 0x02, 0x0c, 0x0a, 0x00, 0x3b,
    ];
    let carr = byte_array(&mut vm, GIF_C);
    let movc = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Movie;",
            "decodeByteArray",
            "([BII)Landroid/graphics/Movie;",
            &[carr, 0, GIF_C.len() as u32],
        )
        .unwrap(),
    );
    let (cc, bc) = make_canvas(&mut vm, 2, 1);
    vm.call_instance(
        movc,
        "draw",
        "(Landroid/graphics/Canvas;FF)V",
        &[movc, cc, fb(0.0), fb(0.0)],
    )
    .unwrap();
    assert_eq!(
        pixel(&mut vm, bc, 0, 0),
        Outcome::ReturnInt(red),
        "global cmap wins over local"
    );
    assert_eq!(pixel(&mut vm, bc, 1, 0), Outcome::ReturnInt(black));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn bitmap_factory_gif_bmp() {
    use asteroid_dex::FieldRef;
    let (_dex, mut vm) = load();
    let cfg_argb = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "ARGB_8888");
    let cfg_565 = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "RGB_565");
    let byte_array = |vm: &mut Vm, bytes: &[u8]| {
        let a = vm.alloc_array("[B", bytes.len()).unwrap();
        for (i, b) in bytes.iter().enumerate() {
            vm.array_set_at(a, i, *b as u64).unwrap();
        }
        a
    };
    let decode = |vm: &mut Vm, opts: u32, data: u32, len: u32| {
        vm.call_static_sig(
            "Landroid/graphics/BitmapFactory;",
            "decodeByteArray",
            "([BIILandroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;",
            &[data, 0, len, opts],
        )
        .unwrap()
    };
    let pixel = |vm: &mut Vm, bm: u32, x: u32, y: u32| {
        vm.call_instance(bm, "getPixel", "(II)I", &[bm, x, y])
            .unwrap()
    };
    let set_opt = |vm: &mut Vm, opts: u32, name: &str, ty: &str, value: u32| {
        vm.set_field(
            opts,
            &FieldRef {
                class_type: "Landroid/graphics/BitmapFactory$Options;".into(),
                field_type: ty.into(),
                name: name.into(),
            },
            value,
        )
        .unwrap();
    };
    let new_opts = |vm: &mut Vm| {
        let o = vm
            .alloc_object("Landroid/graphics/BitmapFactory$Options;")
            .unwrap();
        vm.call_instance(o, "<init>", "()V", &[o]).unwrap();
        o
    };
    let red = 0xFFFF0000u32 as i32;
    let green = 0xFF00FF00u32 as i32;
    let blue = 0xFF0000FFu32 as i32;
    let black = 0xFF000000u32 as i32;
    let white = 0xFFFFFFFFu32 as i32;

    // GIF_A (same fixture as the Movie test): BitmapFactory decodes
    // the FIRST frame only, opaque (its GCE carries no transparency).
    const GIF_A: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x04, 0x00, 0x02, 0x00, 0x81, 0x00, 0x00, 0x00, 0x00,
        0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x21, 0xf9, 0x04, 0x00, 0x0a,
        0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x02, 0x00, 0x00, 0x02, 0x04,
        0x8c, 0x06, 0x60, 0x53, 0x00, 0x21, 0xf9, 0x04, 0x01, 0x05, 0x00, 0x00, 0x00, 0x2c, 0x00,
        0x00, 0x00, 0x00, 0x04, 0x00, 0x02, 0x00, 0x00, 0x02, 0x04, 0x94, 0x05, 0x33, 0x50, 0x00,
        0x3b,
    ];
    let arr = byte_array(&mut vm, GIF_A);
    let bm = expect_handle(decode(&mut vm, 0, arr, GIF_A.len() as u32));
    assert_eq!(
        vm.call_instance(bm, "getConfig", "()Landroid/graphics/Bitmap$Config;", &[bm])
            .unwrap(),
        Outcome::ReturnObject(cfg_argb)
    );
    for (x, y, want) in [
        (0, 0, red),
        (1, 0, green),
        (2, 0, blue),
        (3, 0, black),
        (0, 1, black),
        (1, 1, red),
        (2, 1, green),
        (3, 1, blue),
    ] {
        assert_eq!(
            pixel(&mut vm, bm, x, y),
            Outcome::ReturnInt(want),
            "gif frame0 ({x},{y})"
        );
    }

    // Bounds-only decode reports logical-screen dims and the GIF mime.
    let opts = new_opts(&mut vm);
    set_opt(&mut vm, opts, "inJustDecodeBounds", "Z", 1);
    assert_eq!(
        decode(&mut vm, opts, arr, GIF_A.len() as u32),
        Outcome::ReturnObject(0)
    );
    assert_eq!(named_field(&vm, opts, "outWidth"), 4);
    assert_eq!(named_field(&vm, opts, "outHeight"), 2);
    assert_eq!(
        vm.string_value(named_field(&vm, opts, "outMimeType")),
        Some("image/gif")
    );

    // GIF_C has a local map (green at 1) vs global (red at 1):
    // BitmapFactory prefers the LOCAL map (SkMovie prefers global).
    const GIF_C: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x02, 0x00, 0x01, 0x00, 0x81, 0x00, 0x00, 0x00, 0x00,
        0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x2c, 0x00, 0x00, 0x00, 0x00,
        0x02, 0x00, 0x01, 0x00, 0x81, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00,
        0xff, 0xff, 0x02, 0x02, 0x0c, 0x0a, 0x00, 0x3b,
    ];
    let carr = byte_array(&mut vm, GIF_C);
    let bmc = expect_handle(decode(&mut vm, 0, carr, GIF_C.len() as u32));
    assert_eq!(
        pixel(&mut vm, bmc, 0, 0),
        Outcome::ReturnInt(green),
        "local cmap wins here"
    );
    assert_eq!(pixel(&mut vm, bmc, 1, 0), Outcome::ReturnInt(black));

    // GIF_E: 2x2 frame at (1,1) inside a 4x3 logical screen whose
    // background index is green: the decoder fills the rest green.
    const GIF_E: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x04, 0x00, 0x03, 0x00, 0x81, 0x02, 0x00, 0x00, 0x00,
        0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x2c, 0x01, 0x00, 0x01, 0x00,
        0x02, 0x00, 0x02, 0x00, 0x00, 0x02, 0x03, 0xcc, 0x16, 0x05, 0x00, 0x3b,
    ];
    let earr = byte_array(&mut vm, GIF_E);
    let bme = expect_handle(decode(&mut vm, 0, earr, GIF_E.len() as u32));
    for (x, y, want) in [
        (0, 0, green),
        (3, 0, green),
        (0, 2, green),
        (1, 1, red),
        (2, 1, blue),
        (1, 2, blue),
        (2, 2, red),
        (3, 2, green),
    ] {
        assert_eq!(
            pixel(&mut vm, bme, x, y),
            Outcome::ReturnInt(want),
            "gif subset ({x},{y})"
        );
    }

    // Interlaced GIF_B decodes with per-frame deinterlacing.
    const GIF_B: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x02, 0x00, 0x08, 0x00, 0x82, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x24, 0x24, 0x24, 0x48, 0x48, 0x48, 0x6c, 0x6c, 0x6c, 0x90, 0x90, 0x90, 0xb4, 0xb4,
        0xb4, 0xd8, 0xd8, 0xd8, 0xfc, 0xfc, 0xfc, 0x21, 0xf9, 0x04, 0x00, 0x0a, 0x00, 0x00, 0x00,
        0x2c, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x08, 0x00, 0x40, 0x03, 0x0b, 0x08, 0x40, 0x24,
        0x62, 0x26, 0x84, 0x31, 0x4a, 0x39, 0x27, 0x01, 0x00, 0x3b,
    ];
    let barr = byte_array(&mut vm, GIF_B);
    let bmb = expect_handle(decode(&mut vm, 0, barr, GIF_B.len() as u32));
    for y in 0..8u32 {
        let v = y * 36;
        let want = (0xFF00_0000u32 | (v << 16) | (v << 8) | v) as i32;
        assert_eq!(
            pixel(&mut vm, bmb, 1, y),
            Outcome::ReturnInt(want),
            "gif interlaced row {y}"
        );
    }

    // Truncated GIF (cut inside the first frame) decodes to null.
    let trunc = byte_array(&mut vm, &GIF_A[..30]);
    assert_eq!(decode(&mut vm, 0, trunc, 30), Outcome::ReturnObject(0));

    // BMP24 2x2 bottom-up: file rows [blue,white] then [red,green].
    const BMP24: &[u8] = &[
        0x42, 0x4d, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x36, 0x00, 0x00, 0x00, 0x28,
        0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x18, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x13, 0x0b, 0x00, 0x00, 0x13, 0x0b, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0xff, 0xff, 0xff,
        0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0xff, 0x00, 0x00, 0x00,
    ];
    let parr = byte_array(&mut vm, BMP24);
    let bmp = expect_handle(decode(&mut vm, 0, parr, BMP24.len() as u32));
    for (x, y, want) in [(0, 0, red), (1, 0, green), (0, 1, blue), (1, 1, white)] {
        assert_eq!(
            pixel(&mut vm, bmp, x, y),
            Outcome::ReturnInt(want),
            "bmp24 ({x},{y})"
        );
    }

    // BMP bounds report + RGB_565 preference go through finish().
    let opts = new_opts(&mut vm);
    set_opt(&mut vm, opts, "inJustDecodeBounds", "Z", 1);
    assert_eq!(
        decode(&mut vm, opts, parr, BMP24.len() as u32),
        Outcome::ReturnObject(0)
    );
    assert_eq!(named_field(&vm, opts, "outWidth"), 2);
    assert_eq!(
        vm.string_value(named_field(&vm, opts, "outMimeType")),
        Some("image/bmp")
    );
    let opts565 = new_opts(&mut vm);
    set_opt(
        &mut vm,
        opts565,
        "inPreferredConfig",
        "Landroid/graphics/Bitmap$Config;",
        cfg_565,
    );
    let bmp565 = expect_handle(decode(&mut vm, opts565, parr, BMP24.len() as u32));
    assert_eq!(
        vm.call_instance(
            bmp565,
            "getConfig",
            "()Landroid/graphics/Bitmap$Config;",
            &[bmp565]
        )
        .unwrap(),
        Outcome::ReturnObject(cfg_565)
    );
    assert_eq!(pixel(&mut vm, bmp565, 0, 0), Outcome::ReturnInt(red));

    // BMP32 skips the alpha byte; BMP16 expands 5-bit fields by
    // shifting (no bit replication): 31 -> 248.
    const BMP32: &[u8] = &[
        0x42, 0x4d, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x36, 0x00, 0x00, 0x00, 0x28,
        0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x20, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x13, 0x0b, 0x00, 0x00, 0x13, 0x0b, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0a, 0x14, 0x1e, 0x28, 0x32, 0x3c,
        0x46, 0x50,
    ];
    let a32 = byte_array(&mut vm, BMP32);
    let b32 = expect_handle(decode(&mut vm, 0, a32, BMP32.len() as u32));
    assert_eq!(
        pixel(&mut vm, b32, 0, 0),
        Outcome::ReturnInt(0xFF1E140Au32 as i32)
    );
    assert_eq!(
        pixel(&mut vm, b32, 1, 0),
        Outcome::ReturnInt(0xFF463C32u32 as i32)
    );

    const BMP16: &[u8] = &[
        0x42, 0x4d, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x36, 0x00, 0x00, 0x00, 0x28,
        0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x10, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x13, 0x0b, 0x00, 0x00, 0x13, 0x0b, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7c, 0xe0, 0x03,
    ];
    let a16 = byte_array(&mut vm, BMP16);
    let b16 = expect_handle(decode(&mut vm, 0, a16, BMP16.len() as u32));
    assert_eq!(
        pixel(&mut vm, b16, 0, 0),
        Outcome::ReturnInt(0xFFF80000u32 as i32)
    );
    assert_eq!(
        pixel(&mut vm, b16, 1, 0),
        Outcome::ReturnInt(0xFF00F800u32 as i32)
    );

    // BMP8 with an explicit 3-entry palette, indices [0,1,2].
    const BMP8S: &[u8] = &[
        0x42, 0x4d, 0x46, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x42, 0x00, 0x00, 0x00, 0x28,
        0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x13, 0x0b, 0x00, 0x00, 0x13, 0x0b, 0x00,
        0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0xff,
        0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x00,
    ];
    let a8 = byte_array(&mut vm, BMP8S);
    let b8 = expect_handle(decode(&mut vm, 0, a8, BMP8S.len() as u32));
    assert_eq!(pixel(&mut vm, b8, 0, 0), Outcome::ReturnInt(red));
    assert_eq!(pixel(&mut vm, b8, 1, 0), Outcome::ReturnInt(green));
    assert_eq!(pixel(&mut vm, b8, 2, 0), Outcome::ReturnInt(blue));

    // Top-down (negative height) BMP24: rows are stored top-first.
    const BMP24TD: &[u8] = &[
        0x42, 0x4d, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x36, 0x00, 0x00, 0x00, 0x28,
        0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0x01, 0x00, 0x18, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x13, 0x0b, 0x00, 0x00, 0x13, 0x0b, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0xff, 0x00,
        0x00, 0x00,
    ];
    let atd = byte_array(&mut vm, BMP24TD);
    let btd = expect_handle(decode(&mut vm, 0, atd, BMP24TD.len() as u32));
    assert_eq!(pixel(&mut vm, btd, 0, 0), Outcome::ReturnInt(red));
    assert_eq!(pixel(&mut vm, btd, 1, 0), Outcome::ReturnInt(green));

    // Truncated BMP (pixel data short) decodes to null.
    let ptrunc = byte_array(&mut vm, &BMP24[..BMP24.len() - 4]);
    assert_eq!(
        decode(&mut vm, 0, ptrunc, (BMP24.len() - 4) as u32),
        Outcome::ReturnObject(0)
    );

    // decodeStream over the BMP bytes.
    let bais = vm.alloc_object("Ljava/io/ByteArrayInputStream;").unwrap();
    vm.call_instance(bais, "<init>", "([B)V", &[bais, parr])
        .unwrap();
    let bs = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/BitmapFactory;",
            "decodeStream",
            "(Ljava/io/InputStream;)Landroid/graphics/Bitmap;",
            &[bais],
        )
        .unwrap(),
    );
    assert_eq!(pixel(&mut vm, bs, 1, 1), Outcome::ReturnInt(white));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn bitmap_factory_jpeg() {
    use asteroid_dex::FieldRef;
    let (_dex, mut vm) = load();
    let cfg_argb = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "ARGB_8888");
    let cfg_565 = paint_enum_const(&mut vm, "Landroid/graphics/Bitmap$Config;", "RGB_565");
    let byte_array = |vm: &mut Vm, bytes: &[u8]| {
        let a = vm.alloc_array("[B", bytes.len()).unwrap();
        for (i, b) in bytes.iter().enumerate() {
            vm.array_set_at(a, i, *b as u64).unwrap();
        }
        a
    };
    let decode = |vm: &mut Vm, opts: u32, data: u32, len: u32| {
        vm.call_static_sig(
            "Landroid/graphics/BitmapFactory;",
            "decodeByteArray",
            "([BIILandroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;",
            &[data, 0, len, opts],
        )
        .unwrap()
    };
    let pixel = |vm: &mut Vm, bm: u32, x: u32, y: u32| {
        vm.call_instance(bm, "getPixel", "(II)I", &[bm, x, y])
            .unwrap()
    };
    let rgb = |vm: &mut Vm, bm: u32, x: u32, y: u32| -> (i32, i32, i32) {
        match pixel(vm, bm, x, y) {
            Outcome::ReturnInt(v) => ((v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff),
            other => panic!("getPixel({x},{y}) -> {other:?}"),
        }
    };
    let assert_px =
        |vm: &mut Vm, bm: u32, x: u32, y: u32, want: (i32, i32, i32), tol: i32, label: &str| {
            let got = rgb(vm, bm, x, y);
            assert!(
                (got.0 - want.0).abs() <= tol
                    && (got.1 - want.1).abs() <= tol
                    && (got.2 - want.2).abs() <= tol,
                "{label} pixel ({x},{y}): got {got:?}, want {want:?} +- {tol}"
            );
        };
    let set_opt = |vm: &mut Vm, opts: u32, name: &str, ty: &str, value: u32| {
        vm.set_field(
            opts,
            &FieldRef {
                class_type: "Landroid/graphics/BitmapFactory$Options;".into(),
                field_type: ty.into(),
                name: name.into(),
            },
            value,
        )
        .unwrap();
    };
    let new_opts = |vm: &mut Vm| {
        let o = vm
            .alloc_object("Landroid/graphics/BitmapFactory$Options;")
            .unwrap();
        vm.call_instance(o, "<init>", "()V", &[o]).unwrap();
        o
    };

    // J444 (quality 92, 4:4:4 gradient). Reference pixels come from
    // Pillow/libjpeg; tolerance covers JDCT_IFAST vs ISLOW rounding.
    const J444: &[u8] = &[
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x02, 0x02,
        0x02, 0x03, 0x02, 0x02, 0x02, 0x03, 0x03, 0x03, 0x03, 0x04, 0x06, 0x04, 0x04, 0x04, 0x04,
        0x04, 0x08, 0x06, 0x06, 0x05, 0x06, 0x09, 0x08, 0x0a, 0x0a, 0x09, 0x08, 0x09, 0x09, 0x0a,
        0x0c, 0x0f, 0x0c, 0x0a, 0x0b, 0x0e, 0x0b, 0x09, 0x09, 0x0d, 0x11, 0x0d, 0x0e, 0x0f, 0x10,
        0x10, 0x11, 0x10, 0x0a, 0x0c, 0x12, 0x13, 0x12, 0x10, 0x13, 0x0f, 0x10, 0x10, 0x10, 0xff,
        0xdb, 0x00, 0x43, 0x01, 0x03, 0x03, 0x03, 0x04, 0x03, 0x04, 0x08, 0x04, 0x04, 0x08, 0x10,
        0x0b, 0x09, 0x0b, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
        0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
        0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
        0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0x10,
        0x00, 0x10, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xff, 0xc4, 0x00,
        0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
        0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05,
        0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
        0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
        0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a,
        0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93,
        0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
        0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6,
        0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
        0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7,
        0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05,
        0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00, 0x02, 0x01, 0x02,
        0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00, 0x01, 0x02,
        0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22,
        0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15,
        0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
        0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47,
        0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66,
        0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84,
        0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a,
        0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
        0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4,
        0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea,
        0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01,
        0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0xf8, 0xff, 0x00, 0xc1, 0x7f, 0x08, 0x7f,
        0xd5, 0xff, 0x00, 0xa2, 0xfa, 0x76, 0xa3, 0x0f, 0x88, 0x0e, 0x12, 0xe2, 0xdf, 0x87, 0xde,
        0x3d, 0xe7, 0xc1, 0x7f, 0x08, 0x7f, 0xd5, 0xff, 0x00, 0xa2, 0xff, 0x00, 0xe3, 0xb5, 0xee,
        0x61, 0xf1, 0x07, 0xf4, 0xef, 0x09, 0x71, 0x6f, 0xc3, 0xef, 0x1e, 0xc7, 0xe0, 0xbf, 0x84,
        0x3f, 0xea, 0xff, 0x00, 0xd1, 0x7f, 0xf1, 0xda, 0xf8, 0x7c, 0x3e, 0x20, 0xff, 0x00, 0x31,
        0x78, 0x4b, 0x8b, 0x7e, 0x1f, 0x78, 0xf7, 0x9f, 0x05, 0xfc, 0x21, 0xff, 0x00, 0x57, 0xfe,
        0x8b, 0xe9, 0xda, 0xbd, 0xcc, 0x3e, 0x20, 0xfe, 0x9d, 0xe1, 0x2e, 0x2d, 0xf8, 0x7d, 0xe3,
        0xff, 0xd9,
    ];
    let a444 = byte_array(&mut vm, J444);
    let bm = expect_handle(decode(&mut vm, 0, a444, J444.len() as u32));
    assert_eq!(
        vm.call_instance(bm, "getConfig", "()Landroid/graphics/Bitmap$Config;", &[bm])
            .unwrap(),
        Outcome::ReturnObject(cfg_argb)
    );
    for (x, y, want) in [
        (0, 0, (0, 0, 0)),
        (5, 3, (79, 48, 64)),
        (15, 15, (240, 240, 240)),
        (8, 8, (128, 128, 128)),
        (3, 9, (51, 144, 97)),
        (12, 2, (190, 33, 114)),
        (7, 14, (111, 225, 166)),
        (9, 6, (140, 97, 117)),
    ] {
        assert_px(&mut vm, bm, x, y, want, 4, "jpeg444");
    }

    // Bounds-only decode reports dims and the JPEG mime.
    let opts = new_opts(&mut vm);
    set_opt(&mut vm, opts, "inJustDecodeBounds", "Z", 1);
    assert_eq!(
        decode(&mut vm, opts, a444, J444.len() as u32),
        Outcome::ReturnObject(0)
    );
    assert_eq!(named_field(&vm, opts, "outWidth"), 16);
    assert_eq!(named_field(&vm, opts, "outHeight"), 16);
    assert_eq!(
        vm.string_value(named_field(&vm, opts, "outMimeType")),
        Some("image/jpeg")
    );

    // inSampleSize=2 quarters the image through finish().
    let opts = new_opts(&mut vm);
    set_opt(&mut vm, opts, "inSampleSize", "I", 2);
    let bms = expect_handle(decode(&mut vm, opts, a444, J444.len() as u32));
    assert_eq!(
        vm.call_instance(bms, "getWidth", "()I", &[bms]).unwrap(),
        Outcome::ReturnInt(8)
    );
    assert_eq!(
        vm.call_instance(bms, "getHeight", "()I", &[bms]).unwrap(),
        Outcome::ReturnInt(8)
    );
    assert_px(&mut vm, bms, 0, 0, (0, 0, 0), 4, "jpeg444 sampled");

    // RGB_565 preference also goes through finish().
    let opts = new_opts(&mut vm);
    set_opt(
        &mut vm,
        opts,
        "inPreferredConfig",
        "Landroid/graphics/Bitmap$Config;",
        cfg_565,
    );
    let bm565 = expect_handle(decode(&mut vm, opts, a444, J444.len() as u32));
    assert_eq!(
        vm.call_instance(
            bm565,
            "getConfig",
            "()Landroid/graphics/Bitmap$Config;",
            &[bm565]
        )
        .unwrap(),
        Outcome::ReturnObject(cfg_565)
    );
    assert_px(&mut vm, bm565, 8, 8, (128, 128, 126), 10, "jpeg444 565");

    // Truncated scan data decodes to null.
    let trunc = byte_array(&mut vm, &J444[..J444.len() - 100]);
    assert_eq!(
        decode(&mut vm, 0, trunc, (J444.len() - 100) as u32),
        Outcome::ReturnObject(0)
    );

    // Grayscale JPEG: channels stay equal. Expected values are
    // JDCT_IFAST references (djpeg -dct fast); they differ from
    // the Pillow/ISLOW values by up to ~10 at block corners.
    const JGRAY: &[u8] = &[
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x02, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x02, 0x01, 0x01, 0x01, 0x02, 0x02, 0x02, 0x02, 0x02, 0x04, 0x03, 0x02, 0x02, 0x02,
        0x02, 0x05, 0x04, 0x04, 0x03, 0x04, 0x06, 0x05, 0x06, 0x06, 0x06, 0x05, 0x06, 0x06, 0x06,
        0x07, 0x09, 0x08, 0x06, 0x07, 0x09, 0x07, 0x06, 0x06, 0x08, 0x0b, 0x08, 0x09, 0x0a, 0x0a,
        0x0a, 0x0a, 0x0a, 0x06, 0x08, 0x0b, 0x0c, 0x0b, 0x0a, 0x0c, 0x09, 0x0a, 0x0a, 0x0a, 0xff,
        0xc0, 0x00, 0x0b, 0x08, 0x00, 0x10, 0x00, 0x10, 0x01, 0x01, 0x11, 0x00, 0xff, 0xc4, 0x00,
        0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
        0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05,
        0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
        0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
        0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a,
        0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93,
        0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
        0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6,
        0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
        0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7,
        0xf8, 0xf9, 0xfa, 0xff, 0xda, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3f, 0x00, 0xf9, 0x3f,
        0xfe, 0x09, 0xb7, 0xfb, 0x36, 0xff, 0x00, 0xc7, 0x87, 0xfa, 0x07, 0xf7, 0x7f, 0x86, 0xbf,
        0x50, 0x3f, 0x6b, 0x0f, 0xda, 0x1b, 0xfe, 0x1d, 0x89, 0xff, 0x00, 0x04, 0xe1, 0xf1, 0x27,
        0xc7, 0xef, 0x0d, 0xb7, 0x91, 0xe3, 0x7d, 0x67, 0xca, 0xf0, 0xc7, 0xc3, 0x3f, 0xf4, 0x7d,
        0xdb, 0x75, 0xeb, 0xc8, 0xe4, 0xf2, 0xae, 0x3e, 0x6b, 0x79, 0xe1, 0x3f, 0x65, 0x86, 0x2b,
        0x9b, 0xdd, 0x93, 0xa0, 0x8a, 0x6f, 0xb1, 0xf9, 0x25, 0x83, 0x4a, 0xb9, 0xf3, 0xff, 0x00,
        0xf8, 0x26, 0xdf, 0xec, 0xdb, 0xff, 0x00, 0x1e, 0x1f, 0xe8, 0x1f, 0xdd, 0xfe, 0x1a, 0xf8,
        0xff, 0x00, 0xfe, 0x0b, 0x31, 0xfb, 0x43, 0x7f, 0xc3, 0x69, 0x7f, 0xc1, 0x47, 0xa2, 0xf8,
        0x03, 0xe0, 0xa6, 0xf3, 0x7c, 0x11, 0xf0, 0x0f, 0xed, 0x3e, 0x18, 0xb0, 0xff, 0x00, 0x47,
        0xdb, 0xf6, 0x9d, 0x79, 0xa4, 0x4f, 0xed, 0x9b, 0x8f, 0xde, 0x5b, 0xc5, 0x32, 0x6d, 0x9a,
        0x08, 0x6c, 0xb6, 0x17, 0x96, 0x23, 0xfd, 0x9b, 0xe7, 0x44, 0xdb, 0x6e, 0x0e, 0x7f, 0xff,
        0xd9,
    ];
    let agray = byte_array(&mut vm, JGRAY);
    let bmg = expect_handle(decode(&mut vm, 0, agray, JGRAY.len() as u32));
    for (x, y, want) in [
        (0, 0, (0, 0, 0)),
        (3, 5, (87, 87, 87)),
        (15, 15, (93, 93, 93)),
        (15, 0, (244, 244, 244)),
    ] {
        assert_px(&mut vm, bmg, x, y, want, 2, "jpeggray");
    }
    let (r, g, b) = rgb(&mut vm, bmg, 3, 5);
    assert_eq!(r, g);
    assert_eq!(g, b);

    // 4:2:0: flat areas match; the red/blue seam at x=8 stays sharp
    // under nearest (non-fancy) upsampling.
    const J420: &[u8] = &[
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x03, 0x02,
        0x02, 0x03, 0x03, 0x03, 0x03, 0x04, 0x03, 0x03, 0x04, 0x05, 0x08, 0x05, 0x05, 0x04, 0x04,
        0x05, 0x0a, 0x07, 0x07, 0x06, 0x08, 0x0c, 0x0a, 0x0c, 0x0c, 0x0b, 0x0a, 0x0b, 0x0b, 0x0d,
        0x0e, 0x12, 0x10, 0x0d, 0x0e, 0x11, 0x0e, 0x0b, 0x0b, 0x10, 0x16, 0x10, 0x11, 0x13, 0x14,
        0x15, 0x15, 0x15, 0x0c, 0x0f, 0x17, 0x18, 0x16, 0x14, 0x18, 0x12, 0x14, 0x15, 0x14, 0xff,
        0xdb, 0x00, 0x43, 0x01, 0x03, 0x04, 0x04, 0x05, 0x04, 0x05, 0x09, 0x05, 0x05, 0x09, 0x14,
        0x0d, 0x0b, 0x0d, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0x10,
        0x00, 0x10, 0x03, 0x01, 0x22, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xff, 0xc4, 0x00,
        0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
        0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05,
        0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
        0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
        0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a,
        0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93,
        0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
        0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6,
        0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
        0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7,
        0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05,
        0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00, 0x02, 0x01, 0x02,
        0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00, 0x01, 0x02,
        0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22,
        0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15,
        0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
        0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47,
        0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66,
        0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84,
        0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a,
        0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
        0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4,
        0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea,
        0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01,
        0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0xf9, 0xd2, 0xbc, 0x0a, 0xbd, 0xf6, 0xbc,
        0x0a, 0xbf, 0x70, 0xfa, 0x32, 0xff, 0x00, 0xcc, 0xe3, 0xfe, 0xe0, 0x7f, 0xee, 0x63, 0xfa,
        0x37, 0xe9, 0x0d, 0xff, 0x00, 0x32, 0xaf, 0xfb, 0x8d, 0xff, 0x00, 0xb8, 0x8f, 0xff, 0xd9,
    ];
    let a420 = byte_array(&mut vm, J420);
    let bm420 = expect_handle(decode(&mut vm, 0, a420, J420.len() as u32));
    for (x, y, want) in [
        (0, 0, (253, 1, 0)),
        (15, 0, (0, 0, 254)),
        (0, 15, (253, 1, 0)),
        (15, 15, (0, 0, 254)),
        (3, 3, (254, 0, 0)),
        (12, 12, (0, 0, 254)),
    ] {
        assert_px(&mut vm, bm420, x, y, want, 5, "jpeg420");
    }
    let (r, g, b) = rgb(&mut vm, bm420, 7, 0);
    assert!(
        r > g && r > b,
        "420 left of seam should be red-dominant: {:?}",
        (r, g, b)
    );
    let (r, g, b) = rgb(&mut vm, bm420, 8, 0);
    assert!(
        b > r && b > g,
        "420 right of seam should be blue-dominant: {:?}",
        (r, g, b)
    );

    // 4:2:2: green/magenta seam at y=8.
    const J422: &[u8] = &[
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x03, 0x02,
        0x02, 0x03, 0x03, 0x03, 0x03, 0x04, 0x03, 0x03, 0x04, 0x05, 0x08, 0x05, 0x05, 0x04, 0x04,
        0x05, 0x0a, 0x07, 0x07, 0x06, 0x08, 0x0c, 0x0a, 0x0c, 0x0c, 0x0b, 0x0a, 0x0b, 0x0b, 0x0d,
        0x0e, 0x12, 0x10, 0x0d, 0x0e, 0x11, 0x0e, 0x0b, 0x0b, 0x10, 0x16, 0x10, 0x11, 0x13, 0x14,
        0x15, 0x15, 0x15, 0x0c, 0x0f, 0x17, 0x18, 0x16, 0x14, 0x18, 0x12, 0x14, 0x15, 0x14, 0xff,
        0xdb, 0x00, 0x43, 0x01, 0x03, 0x04, 0x04, 0x05, 0x04, 0x05, 0x09, 0x05, 0x05, 0x09, 0x14,
        0x0d, 0x0b, 0x0d, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0x10,
        0x00, 0x10, 0x03, 0x01, 0x21, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xff, 0xc4, 0x00,
        0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
        0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05,
        0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
        0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
        0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a,
        0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93,
        0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
        0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6,
        0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
        0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7,
        0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05,
        0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00, 0x02, 0x01, 0x02,
        0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00, 0x01, 0x02,
        0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22,
        0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15,
        0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
        0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47,
        0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66,
        0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84,
        0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a,
        0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
        0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4,
        0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea,
        0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01,
        0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0xee, 0xe8, 0xaf, 0xe1, 0xf3, 0xfc, 0xe2,
        0x3c, 0x1e, 0x8a, 0xff, 0x00, 0x70, 0x0f, 0xfa, 0x3a, 0x3f, 0xff, 0xd9,
    ];
    let a422 = byte_array(&mut vm, J422);
    let bm422 = expect_handle(decode(&mut vm, 0, a422, J422.len() as u32));
    for (x, y, want) in [
        (0, 0, (0, 255, 1)),
        (15, 0, (0, 255, 1)),
        (0, 15, (255, 0, 254)),
        (15, 15, (255, 0, 254)),
        (5, 3, (0, 255, 1)),
        (10, 12, (255, 0, 254)),
    ] {
        assert_px(&mut vm, bm422, x, y, want, 5, "jpeg422");
    }
    let (r, g, b) = rgb(&mut vm, bm422, 0, 7);
    assert!(
        g > r && g > b,
        "422 above seam should be green-dominant: {:?}",
        (r, g, b)
    );
    let (r, g, b) = rgb(&mut vm, bm422, 0, 8);
    assert!(
        r > g && b > g,
        "422 below seam should be magenta: {:?}",
        (r, g, b)
    );

    // Restart markers every 2 rows (DRI segment present): DC
    // prediction resets and RSTn markers are consumed. Wider
    // tolerance: Pillow uses fancy upsampling here.
    const JRST: &[u8] = &[
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x03, 0x02,
        0x02, 0x03, 0x03, 0x03, 0x03, 0x04, 0x03, 0x03, 0x04, 0x05, 0x08, 0x05, 0x05, 0x04, 0x04,
        0x05, 0x0a, 0x07, 0x07, 0x06, 0x08, 0x0c, 0x0a, 0x0c, 0x0c, 0x0b, 0x0a, 0x0b, 0x0b, 0x0d,
        0x0e, 0x12, 0x10, 0x0d, 0x0e, 0x11, 0x0e, 0x0b, 0x0b, 0x10, 0x16, 0x10, 0x11, 0x13, 0x14,
        0x15, 0x15, 0x15, 0x0c, 0x0f, 0x17, 0x18, 0x16, 0x14, 0x18, 0x12, 0x14, 0x15, 0x14, 0xff,
        0xdb, 0x00, 0x43, 0x01, 0x03, 0x04, 0x04, 0x05, 0x04, 0x05, 0x09, 0x05, 0x05, 0x09, 0x14,
        0x0d, 0x0b, 0x0d, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0x10,
        0x00, 0x10, 0x03, 0x01, 0x21, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xff, 0xc4, 0x00,
        0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
        0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05,
        0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
        0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
        0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a,
        0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93,
        0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
        0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6,
        0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
        0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7,
        0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05,
        0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00, 0x02, 0x01, 0x02,
        0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00, 0x01, 0x02,
        0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22,
        0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15,
        0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
        0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47,
        0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66,
        0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84,
        0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a,
        0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
        0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4,
        0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea,
        0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xdd, 0x00, 0x04, 0x00, 0x02,
        0xff, 0xda, 0x00, 0x0c, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0xf8,
        0xff, 0x00, 0xc1, 0x7f, 0x08, 0x7f, 0xd5, 0xfe, 0xe3, 0xf4, 0xaf, 0x79, 0xf0, 0x5f, 0xc2,
        0x1f, 0xf5, 0x7f, 0xb8, 0xfd, 0x2b, 0xbb, 0x07, 0x5b, 0x63, 0xf4, 0xef, 0x0f, 0x38, 0x8b,
        0xe0, 0xf7, 0x8f, 0x63, 0xf0, 0x5f, 0xc2, 0x1f, 0xf5, 0x7f, 0xb8, 0xfd, 0x2b, 0xde, 0x7c,
        0x17, 0xf0, 0x87, 0xfd, 0x5f, 0xee, 0x3f, 0x4a, 0xf0, 0xf0, 0x75, 0xb6, 0x3f, 0x98, 0xfc,
        0x3c, 0xe2, 0x2f, 0x83, 0xde, 0x3f, 0xff, 0xd9,
    ];
    let arst = byte_array(&mut vm, JRST);
    let bmrst = expect_handle(decode(&mut vm, 0, arst, JRST.len() as u32));
    for (x, y, want) in [
        (0, 0, (7, 0, 0)),
        (5, 3, (80, 47, 66)),
        (15, 15, (233, 244, 240)),
        (8, 8, (128, 128, 126)),
        (3, 9, (48, 144, 98)),
        (12, 2, (193, 32, 112)),
    ] {
        assert_px(&mut vm, bmrst, x, y, want, 8, "jpegrst");
    }

    // Odd dimensions (13x11) exercise partial edge MCUs.
    const JODD: &[u8] = &[
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x02, 0x02,
        0x02, 0x03, 0x02, 0x02, 0x02, 0x03, 0x03, 0x03, 0x03, 0x04, 0x06, 0x04, 0x04, 0x04, 0x04,
        0x04, 0x08, 0x06, 0x06, 0x05, 0x06, 0x09, 0x08, 0x0a, 0x0a, 0x09, 0x08, 0x09, 0x09, 0x0a,
        0x0c, 0x0f, 0x0c, 0x0a, 0x0b, 0x0e, 0x0b, 0x09, 0x09, 0x0d, 0x11, 0x0d, 0x0e, 0x0f, 0x10,
        0x10, 0x11, 0x10, 0x0a, 0x0c, 0x12, 0x13, 0x12, 0x10, 0x13, 0x0f, 0x10, 0x10, 0x10, 0xff,
        0xdb, 0x00, 0x43, 0x01, 0x03, 0x03, 0x03, 0x04, 0x03, 0x04, 0x08, 0x04, 0x04, 0x08, 0x10,
        0x0b, 0x09, 0x0b, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
        0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
        0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
        0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0x0b,
        0x00, 0x0d, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xff, 0xc4, 0x00,
        0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
        0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05,
        0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
        0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
        0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a,
        0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93,
        0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
        0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6,
        0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
        0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7,
        0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05,
        0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00, 0x02, 0x01, 0x02,
        0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00, 0x01, 0x02,
        0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22,
        0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15,
        0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
        0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47,
        0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66,
        0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84,
        0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a,
        0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
        0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4,
        0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea,
        0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01,
        0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0xf0, 0x6f, 0x01, 0x7e, 0xcd, 0xd0, 0x5b,
        0xac, 0x4f, 0x71, 0x6d, 0x1c, 0x4a, 0x48, 0x00, 0xbe, 0x14, 0x67, 0xd3, 0x9a, 0xfd, 0x12,
        0x59, 0x76, 0x5f, 0x93, 0x52, 0x8d, 0x7c, 0xca, 0xb4, 0x28, 0xc1, 0xbb, 0x29, 0x4e, 0x51,
        0x82, 0x6e, 0xcd, 0xda, 0xf2, 0x69, 0x5e, 0xc9, 0xbb, 0x6f, 0x64, 0xfb, 0x1e, 0x3f, 0x02,
        0xf8, 0x89, 0x3a, 0x8e, 0x2a, 0x12, 0xbf, 0xa1, 0xee, 0x5a, 0x17, 0xc1, 0x7b, 0x38, 0x6c,
        0x82, 0x5a, 0x68, 0xed, 0x70, 0x38, 0xcb, 0x11, 0xb0, 0x74, 0xed, 0x91, 0x9f, 0xd0, 0x74,
        0xaf, 0xcd, 0xf3, 0x7f, 0x19, 0xb2, 0x6c, 0xbe, 0xa2, 0xa3, 0x93, 0x61, 0x65, 0x89, 0x8a,
        0xde, 0x6d, 0xfb, 0x28, 0xec, 0x9a, 0xe5, 0x4e, 0x12, 0x93, 0xdd, 0xa7, 0xcd, 0x18, 0x59,
        0xad, 0x39, 0x93, 0xb9, 0xfd, 0x85, 0xc3, 0x3c, 0x63, 0x52, 0x78, 0x4b, 0xd4, 0xa9, 0x6f,
        0xc4, 0xf5, 0xaf, 0x02, 0xe9, 0x1a, 0x6d, 0xdc, 0xb1, 0xcd, 0x73, 0x68, 0x92, 0x39, 0xee,
        0xd9, 0xe3, 0xbe, 0x07, 0xa0, 0xe7, 0xa5, 0x7f, 0x3f, 0xe2, 0x73, 0x4c, 0x6f, 0x11, 0x62,
        0x9e, 0x37, 0x35, 0xab, 0x2a, 0xb5, 0x1f, 0x59, 0x3b, 0xd9, 0x5d, 0xbb, 0x45, 0x6d, 0x18,
        0xa6, 0xdd, 0xa3, 0x14, 0xa2, 0xaf, 0xa2, 0x47, 0xf9, 0x59, 0xc0, 0x98, 0xba, 0xf4, 0x63,
        0x18, 0xc2, 0x56, 0x47, 0xd1, 0x3e, 0x17, 0xf0, 0xf6, 0x8b, 0xfd, 0x9e, 0x3f, 0xe2, 0x5d,
        0x0f, 0x6e, 0xc6, 0xbd, 0xdc, 0x36, 0x1e, 0x97, 0x27, 0xc2, 0x7f, 0x59, 0x70, 0xf6, 0x61,
        0x89, 0xfa, 0xaf, 0xc6, 0xcf, 0xff, 0xd9,
    ];
    let aodd = byte_array(&mut vm, JODD);
    let bmo = expect_handle(decode(&mut vm, 0, aodd, JODD.len() as u32));
    assert_eq!(
        vm.call_instance(bmo, "getWidth", "()I", &[bmo]).unwrap(),
        Outcome::ReturnInt(13)
    );
    assert_eq!(
        vm.call_instance(bmo, "getHeight", "()I", &[bmo]).unwrap(),
        Outcome::ReturnInt(11)
    );
    for (x, y, want) in [
        (0, 0, (0, 1, 0)),
        (12, 10, (238, 230, 165)),
        (6, 5, (121, 119, 203)),
        (12, 0, (234, 0, 151)),
        (0, 10, (8, 238, 28)),
    ] {
        assert_px(&mut vm, bmo, x, y, want, 4, "jpegodd");
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn bitmap_factory_fd() {
    use asteroid_dex::FieldRef;
    use std::io::{Seek, SeekFrom};
    use std::os::fd::AsRawFd;
    let (_dex, mut vm) = load();
    // BMP24 2x2 bottom-up: file rows [blue,white] then [red,green].
    const BMP24: &[u8] = &[
        0x42, 0x4d, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x36, 0x00, 0x00, 0x00, 0x28,
        0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x18, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x13, 0x0b, 0x00, 0x00, 0x13, 0x0b, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0xff, 0xff, 0xff,
        0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0xff, 0x00, 0x00, 0x00,
    ];
    let path = std::env::temp_dir().join(format!("android2-fd-{}.bmp", std::process::id()));
    std::fs::write(&path, BMP24).unwrap();
    let mut file = std::fs::File::open(&path).unwrap();
    // Preset a nonzero position: decoding must read from offset 0
    // and leave the position unchanged.
    file.seek(SeekFrom::Start(5)).unwrap();
    let make_fd = |vm: &mut Vm, word: u32| {
        let h = vm.alloc_object("Ljava/io/FileDescriptor;").unwrap();
        vm.set_field(
            h,
            &FieldRef {
                class_type: "Ljava/io/FileDescriptor;".into(),
                field_type: "I".into(),
                name: "descriptor".into(),
            },
            word,
        )
        .unwrap();
        h
    };
    let decode_fd = |vm: &mut Vm, fd: u32, rect: u32, opts: u32| {
        vm.call_static_sig(
            "Landroid/graphics/BitmapFactory;",
            "decodeFileDescriptor",
            "(Ljava/io/FileDescriptor;Landroid/graphics/Rect;Landroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;",
            &[fd, rect, opts],
        )
        .unwrap()
    };
    let pixel = |vm: &mut Vm, bm: u32, x: u32, y: u32| {
        vm.call_instance(bm, "getPixel", "(II)I", &[bm, x, y])
            .unwrap()
    };
    let red = 0xFFFF0000u32 as i32;
    let white = 0xFFFFFFFFu32 as i32;

    let fdh = make_fd(&mut vm, file.as_raw_fd() as u32);
    let bm = expect_handle(decode_fd(&mut vm, fdh, 0, 0));
    assert_eq!(pixel(&mut vm, bm, 0, 0), Outcome::ReturnInt(red));
    assert_eq!(pixel(&mut vm, bm, 1, 1), Outcome::ReturnInt(white));
    assert_eq!(file.stream_position().unwrap(), 5);

    // Bounds decode fills the outPadding rect and the options.
    let rect = vm.alloc_object("Landroid/graphics/Rect;").unwrap();
    vm.call_instance(rect, "<init>", "()V", &[rect]).unwrap();
    let opts = vm
        .alloc_object("Landroid/graphics/BitmapFactory$Options;")
        .unwrap();
    vm.call_instance(opts, "<init>", "()V", &[opts]).unwrap();
    vm.set_field(
        opts,
        &FieldRef {
            class_type: "Landroid/graphics/BitmapFactory$Options;".into(),
            field_type: "Z".into(),
            name: "inJustDecodeBounds".into(),
        },
        1,
    )
    .unwrap();
    assert_eq!(
        decode_fd(&mut vm, fdh, rect, opts),
        Outcome::ReturnObject(0)
    );
    assert_eq!(named_field(&vm, rect, "right"), 2);
    assert_eq!(named_field(&vm, rect, "bottom"), 2);
    assert_eq!(named_field(&vm, opts, "outWidth"), 2);
    assert_eq!(
        vm.string_value(named_field(&vm, opts, "outMimeType")),
        Some("image/bmp")
    );
    assert_eq!(file.stream_position().unwrap(), 5);

    // Invalid descriptor word (0xFFFF_FFFF, as Parcel produces for
    // unopened FDs) decodes to null.
    let bad = make_fd(&mut vm, 0xFFFF_FFFF);
    assert_eq!(decode_fd(&mut vm, bad, 0, 0), Outcome::ReturnObject(0));

    // decodeFile(path) goes through FileInputStream + decodeStream.
    let spath = vm.alloc_string(path.to_str().unwrap());
    let bf = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/BitmapFactory;",
            "decodeFile",
            "(Ljava/lang/String;)Landroid/graphics/Bitmap;",
            &[spath],
        )
        .unwrap(),
    );
    assert_eq!(
        pixel(&mut vm, bf, 1, 0),
        Outcome::ReturnInt(0xFF00FF00u32 as i32)
    );
    assert_eq!(
        pixel(&mut vm, bf, 0, 1),
        Outcome::ReturnInt(0xFF0000FFu32 as i32)
    );

    let _ = std::fs::remove_file(&path);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn bitmap_factory_ninepatch_chunk() {
    let (_dex, mut vm) = load();
    // 4x4 all-red RGB PNG carrying an npTc chunk in file
    // (big-endian) form: one x-div and one y-div at 2, paddings
    // all 1, one color 0.
    const PNG9: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x08, 0x02, 0x00, 0x00, 0x00, 0x26,
        0x93, 0x09, 0x29, 0x00, 0x00, 0x00, 0x2c, 0x6e, 0x70, 0x54, 0x63, 0x00, 0x01, 0x01, 0x01,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0xab, 0x25, 0x08, 0xe4, 0x00,
        0x00, 0x00, 0x10, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0x00, 0x47,
        0x0c, 0xc4, 0x71, 0x00, 0xae, 0x93, 0x0f, 0xf1, 0xd0, 0x5f, 0x23, 0x9e, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let byte_array = |vm: &mut Vm, bytes: &[u8]| {
        let a = vm.alloc_array("[B", bytes.len()).unwrap();
        for (i, b) in bytes.iter().enumerate() {
            vm.array_set_at(a, i, *b as u64).unwrap();
        }
        a
    };
    let decode = |vm: &mut Vm, opts: u32, data: u32, len: u32| {
        vm.call_static_sig(
            "Landroid/graphics/BitmapFactory;",
            "decodeByteArray",
            "([BIILandroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;",
            &[data, 0, len, opts],
        )
        .unwrap()
    };
    let chunk_of = |vm: &mut Vm, bm: u32| -> Vec<u8> {
        let h = match vm
            .call_instance(bm, "getNinePatchChunk", "()[B", &[bm])
            .unwrap()
        {
            Outcome::ReturnObject(h) => h,
            other => panic!("getNinePatchChunk -> {other:?}"),
        };
        assert_ne!(h, 0);
        (0..vm.array_len(h).unwrap())
            .map(|i| vm.array_get_at(h, i).unwrap() as u8)
            .collect()
    };
    let le_i32 = |c: &[u8], at: usize| i32::from_le_bytes([c[at], c[at + 1], c[at + 2], c[at + 3]]);

    let arr = byte_array(&mut vm, PNG9);
    let bm = expect_handle(decode(&mut vm, 0, arr, PNG9.len() as u32));
    assert_eq!(
        vm.call_instance(bm, "getWidth", "()I", &[bm]).unwrap(),
        Outcome::ReturnInt(4)
    );
    let c = chunk_of(&mut vm, bm);
    assert_eq!(c.len(), 44);
    assert_eq!(c[0], 1); // wasDeserialized (device form)
    assert_eq!(&c[1..4], &[1, 1, 1]);
    assert_eq!(
        (0..4).map(|i| le_i32(&c, 12 + 4 * i)).collect::<Vec<_>>(),
        vec![1, 1, 1, 1]
    );
    assert_eq!(le_i32(&c, 32), 2);
    assert_eq!(le_i32(&c, 36), 2);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn pixel_format_and_options_cancel() {
    let (_dex, mut vm) = load();
    // Allocating PixelFormat runs its <clinit>, which calls the
    // nativeClassInit native.
    let info = vm.alloc_object("Landroid/graphics/PixelFormat;").unwrap();
    let get_info = |vm: &mut Vm, format: i32| {
        vm.call_static_sig(
            "Landroid/graphics/PixelFormat;",
            "getPixelFormatInfo",
            "(ILandroid/graphics/PixelFormat;)V",
            &[format as u32, info],
        )
    };
    for (format, bytes, bits) in [
        (1i32, 4u32, 32u32), // RGBA_8888
        (2, 4, 24),          // RGBX_8888
        (3, 3, 24),          // RGB_888
        (4, 2, 16),          // RGB_565
        (5, 4, 32),          // BGRA_8888
        (6, 2, 16),          // RGBA_5551
        (7, 2, 16),          // RGBA_4444
        (8, 1, 8),           // A_8
        (9, 1, 8),           // L_8
        (10, 2, 16),         // LA_88
        (11, 1, 8),          // RGB_332
        (16, 1, 16),         // YCbCr_422_SP
        (17, 1, 12),         // YCbCr_420_SP
        (20, 1, 16),         // YCbCr_422_I
        (21, 1, 12),         // YCbCr_420_I
    ] {
        assert_eq!(
            get_info(&mut vm, format).unwrap(),
            Outcome::ReturnVoid,
            "format {format}"
        );
        assert_eq!(
            named_field(&vm, info, "bytesPerPixel"),
            bytes,
            "format {format}"
        );
        assert_eq!(
            named_field(&vm, info, "bitsPerPixel"),
            bits,
            "format {format}"
        );
    }
    // Negative formats (TRANSLUCENT=-3, OPAQUE=-1), UNKNOWN/holes,
    // depth/stencil entries and out-of-table indices all raise
    // IllegalArgumentException in the JNI layer.
    for format in [-3i32, -1, 0, 12, 24, 28, 999] {
        assert!(
            matches!(get_info(&mut vm, format), Err(VmError::IllegalArgument(_))),
            "format {format} should throw IllegalArgumentException"
        );
    }
    // The pure-Java formatHasAlpha helper runs on top.
    assert_eq!(
        vm.call_static_sig(
            "Landroid/graphics/PixelFormat;",
            "formatHasAlpha",
            "(I)Z",
            &[1]
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_static_sig(
            "Landroid/graphics/PixelFormat;",
            "formatHasAlpha",
            "(I)Z",
            &[4]
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    // Options.requestCancel() is a native no-op in this VM.
    let opts = vm
        .alloc_object("Landroid/graphics/BitmapFactory$Options;")
        .unwrap();
    vm.call_instance(opts, "<init>", "()V", &[opts]).unwrap();
    assert_eq!(
        vm.call_instance(opts, "requestCancel", "()V", &[opts])
            .unwrap(),
        Outcome::ReturnVoid
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn base64_utils_decode() {
    let (_dex, mut vm) = load();
    let decode = |vm: &mut Vm, s: &str| -> Vec<u8> {
        let h = vm.alloc_string(s);
        match vm
            .call_static_sig(
                "Landroid/os/Base64Utils;",
                "decodeBase64",
                "(Ljava/lang/String;)[B",
                &[h],
            )
            .unwrap()
        {
            Outcome::ReturnObject(a) => (0..vm.array_len(a).unwrap())
                .map(|i| vm.array_get_at(a, i).unwrap() as u8)
                .collect(),
            other => panic!("decodeBase64({s:?}) -> {other:?}"),
        }
    };
    assert_eq!(decode(&mut vm, "TWFu"), b"Man");
    assert_eq!(decode(&mut vm, "TWE="), b"Ma");
    assert_eq!(decode(&mut vm, "TQ=="), b"M");
    // Out-of-alphabet bytes are skipped (whitespace included).
    assert_eq!(decode(&mut vm, "TWFu TWFu"), b"ManMan");
    assert_eq!(decode(&mut vm, "TWFu\n"), b"Man");
    // Trailing newline after padding: the length trim only looks
    // at the last two raw bytes, so the array keeps a zero pad.
    assert_eq!(decode(&mut vm, "TWE=\n"), vec![b'M', b'a', 0]);
    // Truncated group: error -5, but the array length is 0.
    assert_eq!(decode(&mut vm, "QQ"), Vec::<u8>::new());
    assert_eq!(decode(&mut vm, ""), Vec::<u8>::new());
    // '=' mid-stream: error -4 memsets the array with 4.
    assert_eq!(decode(&mut vm, "T=Fu"), vec![4, 4, 4]);
    // Excess padding: error -3 memsets with 3.
    assert_eq!(decode(&mut vm, "====="), vec![3]);
    // Null input raises NullPointerException through the VM error.
    match vm.call_static_sig(
        "Landroid/os/Base64Utils;",
        "decodeBase64",
        "(Ljava/lang/String;)[B",
        &[0],
    ) {
        Err(VmError::UncaughtException(h)) => {
            assert_eq!(vm.object_class(h), Some("Ljava/lang/NullPointerException;"));
        }
        other => panic!("null decode -> {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn statfs_real_values() {
    #[cfg(unix)]
    {
        extern "C" {
            fn statvfs(path: *const u8, buf: *mut u8) -> i32;
        }
        fn host_words(path: &str) -> [u32; 4] {
            let cpath = std::ffi::CString::new(path).unwrap();
            let mut buf = [0u8; 1024];
            let rc = unsafe { statvfs(cpath.as_ptr().cast(), buf.as_mut_ptr()) };
            assert_eq!(rc, 0, "host statvfs({path})");
            let word = |i: usize| -> u32 {
                let off = i * std::mem::size_of::<usize>();
                let ptr = unsafe { buf.as_ptr().add(off).cast::<usize>() };
                (unsafe { std::ptr::read_unaligned(ptr) }) as u32
            };
            [word(0), word(2), word(3), word(4)]
        }

        let (_dex, mut vm) = load();
        let tmp = std::env::temp_dir().to_string_lossy().into_owned();
        let fs = vm.alloc_object("Landroid/os/StatFs;").unwrap();
        let get = |vm: &mut Vm, name: &str| match vm.call_instance(fs, name, "()I", &[fs]).unwrap()
        {
            Outcome::ReturnInt(v) => v,
            other => panic!("{name} -> {other:?}"),
        };
        // Before native_setup the context is null; getters yield 0.
        assert_eq!(get(&mut vm, "getBlockSize"), 0);
        let path_h = vm.alloc_string(&tmp);
        vm.call_instance(fs, "<init>", "(Ljava/lang/String;)V", &[fs, path_h])
            .unwrap();
        assert_ne!(named_field(&vm, fs, "mNativeContext"), 0);
        let [h_bsize, h_blocks, h_bfree, h_bavail] = host_words(&tmp);
        // f_bsize/f_blocks are stable; free counts may drift a little.
        assert_eq!(get(&mut vm, "getBlockSize") as u32, h_bsize);
        assert_eq!(get(&mut vm, "getBlockCount") as u32, h_blocks);
        let free = get(&mut vm, "getFreeBlocks") as u32;
        let avail = get(&mut vm, "getAvailableBlocks") as u32;
        assert!(
            (free as i64 - h_bfree as i64).abs() <= 2048,
            "free {free} vs host {h_bfree}"
        );
        assert!(
            (avail as i64 - h_bavail as i64).abs() <= 2048,
            "avail {avail} vs host {h_bavail}"
        );

        // restat() on another path re-reads that filesystem.
        let root_h = vm.alloc_string("/");
        assert_eq!(
            vm.call_instance(fs, "restat", "(Ljava/lang/String;)V", &[fs, root_h])
                .unwrap(),
            Outcome::ReturnVoid
        );
        let [r_bsize, _, _, _] = host_words("/");
        assert_eq!(get(&mut vm, "getBlockSize") as u32, r_bsize);

        // A path statfs() rejects fails construction with
        // IllegalArgumentException and leaves the context null,
        // exactly like the AOSP JNI layer (delete + SetIntField 0).
        let bad = vm.alloc_object("Landroid/os/StatFs;").unwrap();
        let bad_h = vm.alloc_string("/nonexistent-statfs-probe-xyz");
        match vm.call_instance(bad, "<init>", "(Ljava/lang/String;)V", &[bad, bad_h]) {
            Err(VmError::UncaughtException(h)) => {
                assert_eq!(
                    vm.object_class(h),
                    Some("Ljava/lang/IllegalArgumentException;")
                );
            }
            other => panic!("bad path construct -> {other:?}"),
        }
        assert_eq!(named_field(&vm, bad, "mNativeContext"), 0);

        // Null path is IllegalArgumentException too, even before setup.
        let null_fs = vm.alloc_object("Landroid/os/StatFs;").unwrap();
        match vm.call_instance(null_fs, "<init>", "(Ljava/lang/String;)V", &[null_fs, 0]) {
            Err(VmError::UncaughtException(h)) => {
                assert_eq!(
                    vm.object_class(h),
                    Some("Ljava/lang/IllegalArgumentException;")
                );
            }
            other => panic!("null path construct -> {other:?}"),
        }

        // native_finalize drops the context; a later restat() then
        // raises NoSuchFieldException (the AOSP null-stat branch).
        assert_eq!(
            vm.call_instance(fs, "native_finalize", "()V", &[fs])
                .unwrap(),
            Outcome::ReturnVoid
        );
        assert_eq!(get(&mut vm, "getBlockCount"), 0);
        assert!(matches!(
            vm.call_instance(fs, "native_restat", "(Ljava/lang/String;)V", &[fs, path_h]),
            Err(VmError::NoSuchField(_))
        ));
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn event_log_write_and_read() {
    let (_dex, mut vm) = load();
    let write = |vm: &mut Vm, sig: &str, args: &[u32]| {
        vm.call_static_sig("Landroid/util/EventLog;", "writeEvent", sig, args)
            .unwrap()
    };
    // Return values are the writev byte counts (tag + type + value),
    // as in __android_log_btwrite/__android_log_bwrite.
    assert_eq!(write(&mut vm, "(II)I", &[1001, 42]), Outcome::ReturnInt(9));
    let neg5 = -5i64;
    assert_eq!(
        write(&mut vm, "(IJ)I", &[1002, neg5 as u32, (neg5 >> 32) as u32]),
        Outcome::ReturnInt(13)
    );
    let hello = vm.alloc_string("hello");
    assert_eq!(
        write(&mut vm, "(ILjava/lang/String;)I", &[1003, hello]),
        Outcome::ReturnInt(15)
    );
    // Null string/list values are IllegalArgumentException in the JNI.
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/util/EventLog;",
            "writeEvent",
            "(ILjava/lang/String;)I",
            &[1003, 0]
        ),
        Err(VmError::IllegalArgument(_))
    ));
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/util/EventLog;",
            "writeEvent",
            "(ILandroid/util/EventLog$List;)I",
            &[1004, 0]
        ),
        Err(VmError::IllegalArgument(_))
    ));

    // A nested List: [Integer(7), Long(-9), "x", List[Integer(1)]].
    let boxed_int = |vm: &mut Vm, v: i32| {
        let h = vm.alloc_object("Ljava/lang/Integer;").unwrap();
        vm.call_instance(h, "<init>", "(I)V", &[h, v as u32])
            .unwrap();
        h
    };
    let boxed_long = |vm: &mut Vm, v: i64| {
        let h = vm.alloc_object("Ljava/lang/Long;").unwrap();
        vm.call_instance(h, "<init>", "(J)V", &[h, v as u32, (v >> 32) as u32])
            .unwrap();
        h
    };
    let make_list = |vm: &mut Vm, items: &[u32]| {
        let arr = vm.alloc_array("[Ljava/lang/Object;", items.len()).unwrap();
        for (i, it) in items.iter().enumerate() {
            vm.array_set_at(arr, i, *it as u64).unwrap();
        }
        let h = vm.alloc_object("Landroid/util/EventLog$List;").unwrap();
        vm.call_instance(h, "<init>", "([Ljava/lang/Object;)V", &[h, arr])
            .unwrap();
        h
    };
    let one = boxed_int(&mut vm, 1);
    let inner = make_list(&mut vm, &[one]);
    let x_str = vm.alloc_string("x");
    let outer_items = [boxed_int(&mut vm, 7), boxed_long(&mut vm, -9), x_str, inner];
    let outer = make_list(&mut vm, &outer_items);
    // tag(4) + list(2 + int5 + long9 + string6 + nested7) + '\n' = 34.
    assert_eq!(
        write(&mut vm, "(ILandroid/util/EventLog$List;)I", &[1004, outer]),
        Outcome::ReturnInt(34)
    );

    // readEvents filters by tag and materializes dex Event objects.
    let tags = vm.alloc_array("[I", 3).unwrap();
    for (i, t) in [1001i32, 1003, 1004].iter().enumerate() {
        vm.array_set_at(tags, i, *t as u32 as u64).unwrap();
    }
    let out = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
    vm.call_instance(out, "<init>", "()V", &[out]).unwrap();
    assert_eq!(
        vm.call_static_sig(
            "Landroid/util/EventLog;",
            "readEvents",
            "([ILjava/util/Collection;)V",
            &[tags, out]
        )
        .unwrap(),
        Outcome::ReturnVoid
    );
    let get_i = |vm: &mut Vm, h: u32, name: &str, sig: &str, args: &[u32]| match vm
        .call_instance(h, name, sig, args)
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        other => panic!("{name} -> {other:?}"),
    };
    let event_at = |vm: &mut Vm, i: i32| match vm
        .call_instance(out, "get", "(I)Ljava/lang/Object;", &[out, i as u32])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("get({i}) -> {other:?}"),
    };
    assert_eq!(get_i(&mut vm, out, "size", "()I", &[out]), 3);

    let ev_int = event_at(&mut vm, 0);
    assert_eq!(get_i(&mut vm, ev_int, "getTag", "()I", &[ev_int]), 1001);
    assert!(get_i(&mut vm, ev_int, "getProcessId", "()I", &[ev_int]) > 0);
    let data = match vm
        .call_instance(ev_int, "getData", "()Ljava/lang/Object;", &[ev_int])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getData -> {other:?}"),
    };
    assert_eq!(get_i(&mut vm, data, "intValue", "()I", &[data]), 42);

    let ev_str = event_at(&mut vm, 1);
    assert_eq!(get_i(&mut vm, ev_str, "getTag", "()I", &[ev_str]), 1003);
    let data = match vm
        .call_instance(ev_str, "getData", "()Ljava/lang/Object;", &[ev_str])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getData -> {other:?}"),
    };
    assert_eq!(vm.string_value(data), Some("hello"));

    let ev_list = event_at(&mut vm, 2);
    assert_eq!(get_i(&mut vm, ev_list, "getTag", "()I", &[ev_list]), 1004);
    let data = match vm
        .call_instance(ev_list, "getData", "()Ljava/lang/Object;", &[ev_list])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getData -> {other:?}"),
    };
    assert_eq!(vm.object_class(data), Some("Landroid/util/EventLog$List;"));
    let item_at = |vm: &mut Vm, i: u32| match vm
        .call_instance(data, "getItem", "(I)Ljava/lang/Object;", &[data, i])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getItem({i}) -> {other:?}"),
    };
    let i0 = item_at(&mut vm, 0);
    assert_eq!(get_i(&mut vm, i0, "intValue", "()I", &[i0]), 7);
    let i1 = item_at(&mut vm, 1);
    assert_eq!(
        vm.call_instance(i1, "longValue", "()J", &[i1]).unwrap(),
        Outcome::ReturnWide(-9)
    );
    let i2 = item_at(&mut vm, 2);
    assert_eq!(vm.string_value(i2), Some("x"));
    let i3 = item_at(&mut vm, 3);
    assert_eq!(vm.object_class(i3), Some("Landroid/util/EventLog$List;"));
    let nested = match vm
        .call_instance(i3, "getItem", "(I)Ljava/lang/Object;", &[i3, 0])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("nested getItem -> {other:?}"),
    };
    assert_eq!(get_i(&mut vm, nested, "intValue", "()I", &[nested]), 1);

    // The long event (tag 1002) was filtered out above; read it now.
    let tags2 = vm.alloc_array("[I", 1).unwrap();
    vm.array_set_at(tags2, 0, 1002u64).unwrap();
    vm.call_static_sig(
        "Landroid/util/EventLog;",
        "readEvents",
        "([ILjava/util/Collection;)V",
        &[tags2, out],
    )
    .unwrap();
    assert_eq!(get_i(&mut vm, out, "size", "()I", &[out]), 4);
    let ev_long = event_at(&mut vm, 3);
    let data = match vm
        .call_instance(ev_long, "getData", "()Ljava/lang/Object;", &[ev_long])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getData -> {other:?}"),
    };
    assert_eq!(
        vm.call_instance(data, "longValue", "()J", &[data]).unwrap(),
        Outcome::ReturnWide(-5)
    );

    // Empty tag filter matches nothing; null tags/output is NPE.
    let none = vm.alloc_array("[I", 0).unwrap();
    vm.call_static_sig(
        "Landroid/util/EventLog;",
        "readEvents",
        "([ILjava/util/Collection;)V",
        &[none, out],
    )
    .unwrap();
    assert_eq!(get_i(&mut vm, out, "size", "()I", &[out]), 4);
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/util/EventLog;",
            "readEvents",
            "([ILjava/util/Collection;)V",
            &[0, out]
        ),
        Err(VmError::NullPointer { .. })
    ));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn file_utils_status_and_permissions() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let (_dex, mut vm) = load();
        let path = std::env::temp_dir().join(format!("a2rust_fileutils_{}", std::process::id()));
        std::fs::write(&path, b"hello fileutils").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        let md = std::fs::metadata(&path).unwrap();
        let path_s = path.to_string_lossy().into_owned();
        let path_h = vm.alloc_string(&path_s);

        // getFileStatus fills the stat fields (rdev is never set by
        // the JNI layer) and returns true; longs split lo/#hi.
        let status = vm
            .alloc_object("Landroid/os/FileUtils$FileStatus;")
            .unwrap();
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "getFileStatus",
                "(Ljava/lang/String;Landroid/os/FileUtils$FileStatus;)Z",
                &[path_h, status]
            )
            .unwrap(),
            Outcome::ReturnInt(1)
        );
        assert_eq!(named_field(&vm, status, "mode"), md.mode());
        assert_eq!(named_field(&vm, status, "uid"), md.uid());
        assert_eq!(named_field(&vm, status, "gid"), md.gid());
        assert_eq!(named_field(&vm, status, "nlink"), md.nlink() as u32);
        assert_eq!(named_field(&vm, status, "blksize"), md.blksize() as u32);
        assert_eq!(named_field(&vm, status, "ino"), md.ino() as u32);
        assert_eq!(named_field(&vm, status, "dev"), md.dev() as u32);
        assert_eq!(named_field(&vm, status, "size"), md.size() as u32);
        assert_eq!(named_field(&vm, status, "size#hi"), 0);
        assert_eq!(named_field(&vm, status, "mtime"), md.mtime() as u32);
        assert_eq!(named_field(&vm, status, "rdev"), 0);

        // Missing path -> false, status untouched; null status with
        // an existing file still returns true.
        let missing_h = vm.alloc_string("/nonexistent-fileutils-probe");
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "getFileStatus",
                "(Ljava/lang/String;Landroid/os/FileUtils$FileStatus;)Z",
                &[missing_h, status]
            )
            .unwrap(),
            Outcome::ReturnInt(0)
        );
        assert_eq!(named_field(&vm, status, "mode"), md.mode());
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "getFileStatus",
                "(Ljava/lang/String;Landroid/os/FileUtils$FileStatus;)Z",
                &[path_h, 0]
            )
            .unwrap(),
            Outcome::ReturnInt(1)
        );

        // getPermissions writes [mode, uid, gid] and returns 0;
        // failures return errno (ENOENT=2).
        let out = vm.alloc_array("[I", 3).unwrap();
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "getPermissions",
                "(Ljava/lang/String;[I)I",
                &[path_h, out]
            )
            .unwrap(),
            Outcome::ReturnInt(0)
        );
        assert_eq!(vm.array_get_at(out, 0).unwrap() as u32, md.mode());
        assert_eq!(vm.array_get_at(out, 1).unwrap() as u32, md.uid());
        assert_eq!(vm.array_get_at(out, 2).unwrap() as u32, md.gid());
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "getPermissions",
                "(Ljava/lang/String;[I)I",
                &[missing_h, out]
            )
            .unwrap(),
            Outcome::ReturnInt(2)
        );
        let empty_h = vm.alloc_string("");
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "getPermissions",
                "(Ljava/lang/String;[I)I",
                &[empty_h, out]
            )
            .unwrap(),
            Outcome::ReturnInt(2)
        );
        let short = vm.alloc_array("[I", 1).unwrap();
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "getPermissions",
                "(Ljava/lang/String;[I)I",
                &[path_h, short]
            )
            .unwrap(),
            Outcome::ReturnInt(0)
        );
        assert_eq!(vm.array_get_at(short, 0).unwrap() as u32, md.mode());

        // setPermissions: uid=gid=-1 skips chown and just chmods;
        // chown to self also succeeds; empty/missing paths -> errno.
        let neg1 = (-1i32) as u32;
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "setPermissions",
                "(Ljava/lang/String;III)I",
                &[path_h, 0o600, neg1, neg1]
            )
            .unwrap(),
            Outcome::ReturnInt(0)
        );
        assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o7777, 0o600);
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "setPermissions",
                "(Ljava/lang/String;III)I",
                &[path_h, 0o644, md.uid(), neg1]
            )
            .unwrap(),
            Outcome::ReturnInt(0)
        );
        assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o7777, 0o644);
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "setPermissions",
                "(Ljava/lang/String;III)I",
                &[empty_h, 0o644, neg1, neg1]
            )
            .unwrap(),
            Outcome::ReturnInt(2)
        );
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "setPermissions",
                "(Ljava/lang/String;III)I",
                &[missing_h, 0o644, neg1, neg1]
            )
            .unwrap(),
            Outcome::ReturnInt(2)
        );

        // getFatVolumeId: -1 (no VFAT ioctl on this host/file), and
        // IllegalArgumentException for a null path.
        assert_eq!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "getFatVolumeId",
                "(Ljava/lang/String;)I",
                &[path_h]
            )
            .unwrap(),
            Outcome::ReturnInt(-1)
        );
        assert!(matches!(
            vm.call_static_sig(
                "Landroid/os/FileUtils;",
                "getFatVolumeId",
                "(Ljava/lang/String;)I",
                &[0]
            ),
            Err(VmError::IllegalArgument(_))
        ));

        let _ = std::fs::remove_file(&path);
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn message_digests_md5_sha1() {
    let (_dex, mut vm) = load();
    let bytes_of = |vm: &mut Vm, data: &[u8]| {
        let a = vm.alloc_array("[B", data.len()).unwrap();
        for (i, b) in data.iter().enumerate() {
            vm.array_set_at(a, i, *b as u64).unwrap();
        }
        a
    };
    let hex_of = |vm: &Vm, h: u32, len: usize| -> String {
        (0..len)
            .map(|i| format!("{:02x}", vm.array_get_at(h, i).unwrap() as u8))
            .collect()
    };
    let digest_hex = |vm: &mut Vm, h: u32, len: usize| -> String {
        match vm.call_instance(h, "digest", "()[B", &[h]).unwrap() {
            Outcome::ReturnObject(a) => hex_of(vm, a, len),
            other => panic!("digest -> {other:?}"),
        }
    };
    let update = |vm: &mut Vm, h: u32, data: &[u8]| {
        let a = bytes_of(vm, data);
        assert_eq!(
            vm.call_instance(h, "update", "([B)V", &[h, a]).unwrap(),
            Outcome::ReturnVoid
        );
    };

    // MD5: ctor runs native init(); chunked updates; digest()
    // frees the context (second digest hashes the empty input).
    let md5 = vm
        .alloc_object("Landroid/security/Md5MessageDigest;")
        .unwrap();
    vm.call_instance(md5, "<init>", "()V", &[md5]).unwrap();
    assert_ne!(named_field(&vm, md5, "mNativeMd5Context"), 0);
    update(&mut vm, md5, b"ab");
    update(&mut vm, md5, b"c");
    assert_eq!(
        digest_hex(&mut vm, md5, 16),
        "900150983cd24fb0d6963f7d28e17f72"
    );
    assert_eq!(named_field(&vm, md5, "mNativeMd5Context"), 0);
    assert_eq!(
        digest_hex(&mut vm, md5, 16),
        "d41d8cd98f00b204e9800998ecf8427e"
    );
    // update() after digest auto-inits a fresh context (JNI null check).
    update(&mut vm, md5, b"a");
    assert_eq!(
        digest_hex(&mut vm, md5, 16),
        "0cc175b9c0f1b6a831c399e269772661"
    );
    // reset() discards pending input.
    update(&mut vm, md5, b"abc");
    vm.call_instance(md5, "reset", "()V", &[md5]).unwrap();
    assert_eq!(
        digest_hex(&mut vm, md5, 16),
        "d41d8cd98f00b204e9800998ecf8427e"
    );
    // The Java digest(byte[]) wrapper over the remaining RFC 1321 suite.
    let long80 = "1234567890".repeat(8);
    for (input, expected) in [
        (
            "message digest".to_string(),
            "f96b697d7cb7938d525a2f31aaf161d0",
        ),
        (
            "abcdefghijklmnopqrstuvwxyz".to_string(),
            "c3fcd3d76192e4007dfb496cca67e13b",
        ),
        (
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789".to_string(),
            "d174ab98d277d9f5a5611c2c9f419d9f",
        ),
        (long80, "57edf4a22be3c955ac49da2e2107b67a"),
    ] {
        let a = bytes_of(&mut vm, input.as_bytes());
        match vm
            .call_instance(md5, "digest", "([B)[B", &[md5, a])
            .unwrap()
        {
            Outcome::ReturnObject(d) => assert_eq!(hex_of(&vm, d, 16), expected, "MD5({input})"),
            other => panic!("digest(byte[]) -> {other:?}"),
        }
    }
    // Null update array -> IllegalArgumentException from the JNI layer.
    assert!(matches!(
        vm.call_instance(md5, "update", "([B)V", &[md5, 0]),
        Err(VmError::IllegalArgument(_))
    ));

    // SHA-1 through the dex MessageDigest.getInstance factory.
    let sha1_name = vm.alloc_string("SHA-1");
    let sha = match vm
        .call_static_sig(
            "Landroid/security/MessageDigest;",
            "getInstance",
            "(Ljava/lang/String;)Landroid/security/MessageDigest;",
            &[sha1_name],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getInstance(SHA-1) -> {other:?}"),
    };
    assert_eq!(
        vm.object_class(sha),
        Some("Landroid/security/Sha1MessageDigest;")
    );
    assert_eq!(
        digest_hex(&mut vm, sha, 20),
        "da39a3ee5e6b4b0d3255bfef95601890afd80709"
    );
    update(&mut vm, sha, b"abc");
    assert_eq!(
        digest_hex(&mut vm, sha, 20),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    // FIPS 180-1 56-byte vector (padding boundary), via digest(byte[]).
    let a = bytes_of(
        &mut vm,
        b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
    );
    match vm
        .call_instance(sha, "digest", "([B)[B", &[sha, a])
        .unwrap()
    {
        Outcome::ReturnObject(d) => {
            assert_eq!(
                hex_of(&vm, d, 20),
                "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
            )
        }
        other => panic!("sha1 digest(byte[]) -> {other:?}"),
    }
    // One million 'a' (FIPS example), single update.
    let big = vec![b'a'; 1_000_000];
    let a = bytes_of(&mut vm, &big);
    vm.call_instance(sha, "update", "([B)V", &[sha, a]).unwrap();
    assert_eq!(
        digest_hex(&mut vm, sha, 20),
        "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
    );

    // getInstance("MD5") works too; null yields null; unknown
    // algorithms raise NoSuchAlgorithmException from the dex code.
    let md5_name = vm.alloc_string("MD5");
    let m2 = match vm
        .call_static_sig(
            "Landroid/security/MessageDigest;",
            "getInstance",
            "(Ljava/lang/String;)Landroid/security/MessageDigest;",
            &[md5_name],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getInstance(MD5) -> {other:?}"),
    };
    update(&mut vm, m2, b"abc");
    assert_eq!(
        digest_hex(&mut vm, m2, 16),
        "900150983cd24fb0d6963f7d28e17f72"
    );
    assert_eq!(
        vm.call_static_sig(
            "Landroid/security/MessageDigest;",
            "getInstance",
            "(Ljava/lang/String;)Landroid/security/MessageDigest;",
            &[0]
        )
        .unwrap(),
        Outcome::ReturnObject(0)
    );
    let bogus_name = vm.alloc_string("SHA-999");
    match vm.call_static_sig(
        "Landroid/security/MessageDigest;",
        "getInstance",
        "(Ljava/lang/String;)Landroid/security/MessageDigest;",
        &[bogus_name],
    ) {
        Err(VmError::UncaughtException(h)) => {
            assert_eq!(
                vm.object_class(h),
                Some("Ljava/security/NoSuchAlgorithmException;")
            );
        }
        other => panic!("getInstance(bogus) -> {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn process_host_natives() {
    let (_dex, mut vm) = load();
    let call = |vm: &mut Vm, name: &str, sig: &str, args: &[u32]| {
        vm.call_static_sig("Landroid/os/Process;", name, sig, args)
            .unwrap()
    };
    let my_pid = std::process::id() as i32;
    assert_eq!(
        call(&mut vm, "myPid", "()I", &[]),
        Outcome::ReturnInt(my_pid)
    );
    match call(&mut vm, "myTid", "()I", &[]) {
        Outcome::ReturnInt(t) => {
            assert!(t > 0);
            #[cfg(not(target_os = "linux"))]
            assert_eq!(t, my_pid);
        }
        other => panic!("myTid -> {other:?}"),
    }
    // Elapsed CPU time is monotonic host clock time.
    match call(&mut vm, "getElapsedCpuTime", "()J", &[]) {
        Outcome::ReturnWide(v) => assert!(v >= 0),
        other => panic!("getElapsedCpuTime -> {other:?}"),
    }
    // No binder driver in the VM: supportsProcesses() is false,
    // and setOomAdj short-circuits on it (JNI guard) untouched.
    assert_eq!(
        call(&mut vm, "supportsProcesses", "()Z", &[]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        call(&mut vm, "setOomAdj", "(II)Z", &[999_999_999, 0]),
        Outcome::ReturnInt(0)
    );

    // Name lookups go through getpwnam/getgrnam; all-digit names
    // take the atoi() path; empty/unknown yield -1; null throws.
    let root = vm.alloc_string("root");
    assert_eq!(
        call(&mut vm, "getUidForName", "(Ljava/lang/String;)I", &[root]),
        Outcome::ReturnInt(0)
    );
    // Gid 0's group is "root" on Linux, "wheel" on macOS.
    let root_group = vm.alloc_string(if cfg!(target_os = "linux") {
        "root"
    } else {
        "wheel"
    });
    assert_eq!(
        call(
            &mut vm,
            "getGidForName",
            "(Ljava/lang/String;)I",
            &[root_group]
        ),
        Outcome::ReturnInt(0)
    );
    let digits = vm.alloc_string("12345");
    assert_eq!(
        call(&mut vm, "getUidForName", "(Ljava/lang/String;)I", &[digits]),
        Outcome::ReturnInt(12345)
    );
    let empty = vm.alloc_string("");
    assert_eq!(
        call(&mut vm, "getUidForName", "(Ljava/lang/String;)I", &[empty]),
        Outcome::ReturnInt(-1)
    );
    let bogus = vm.alloc_string("no_such_user_xyz_123");
    assert_eq!(
        call(&mut vm, "getUidForName", "(Ljava/lang/String;)I", &[bogus]),
        Outcome::ReturnInt(-1)
    );
    assert_eq!(
        call(&mut vm, "getGidForName", "(Ljava/lang/String;)I", &[bogus]),
        Outcome::ReturnInt(-1)
    );
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/os/Process;",
            "getUidForName",
            "(Ljava/lang/String;)I",
            &[0]
        ),
        Err(VmError::NullPointer { .. })
    ));

    // Priorities: read ours, set it back to itself (both
    // overloads), bogus tid maps ESRCH -> IllegalArgumentException.
    let my_tid = match call(&mut vm, "myTid", "()I", &[]) {
        Outcome::ReturnInt(t) => t,
        other => panic!("myTid -> {other:?}"),
    };
    let pri = match call(&mut vm, "getThreadPriority", "(I)I", &[my_tid as u32]) {
        Outcome::ReturnInt(p) => p,
        other => panic!("getThreadPriority -> {other:?}"),
    };
    assert!((-20..=19).contains(&pri), "nice out of range: {pri}");
    assert_eq!(
        call(&mut vm, "setThreadPriority", "(I)V", &[pri as u32]),
        Outcome::ReturnVoid
    );
    assert_eq!(
        call(
            &mut vm,
            "setThreadPriority",
            "(II)V",
            &[my_tid as u32, pri as u32]
        ),
        Outcome::ReturnVoid
    );
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/os/Process;",
            "getThreadPriority",
            "(I)I",
            &[i32::MAX as u32]
        ),
        Err(VmError::IllegalArgument(_))
    ));

    // Signal 0 is an existence probe; pid <= 0 is ignored entirely.
    assert_eq!(
        call(&mut vm, "sendSignal", "(II)V", &[my_pid as u32, 0]),
        Outcome::ReturnVoid
    );
    assert_eq!(
        call(&mut vm, "sendSignal", "(II)V", &[0, 0]),
        Outcome::ReturnVoid
    );
    assert_eq!(
        call(&mut vm, "sendSignal", "(II)V", &[(-5i32) as u32, 9]),
        Outcome::ReturnVoid
    );

    // setUid/setGid to the current ids are harmless no-ops.
    #[cfg(unix)]
    {
        extern "C" {
            fn getuid() -> u32;
            fn getgid() -> u32;
        }
        let (uid, gid) = (unsafe { getuid() }, unsafe { getgid() });
        assert_eq!(
            call(&mut vm, "setUid", "(I)I", &[uid]),
            Outcome::ReturnInt(0)
        );
        assert_eq!(
            call(&mut vm, "setGid", "(I)I", &[gid]),
            Outcome::ReturnInt(0)
        );
    }

    // setArgV0: null throws, anything else is a void no-op.
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/os/Process;",
            "setArgV0",
            "(Ljava/lang/String;)V",
            &[0]
        ),
        Err(VmError::NullPointer { .. })
    ));
    let arg0 = vm.alloc_string("com.example.test");
    assert_eq!(
        call(&mut vm, "setArgV0", "(Ljava/lang/String;)V", &[arg0]),
        Outcome::ReturnVoid
    );

    // /proc-backed getters report the JNI failure values where
    // /proc is absent, and real values on Linux.
    #[cfg(not(target_os = "linux"))]
    {
        assert_eq!(
            call(&mut vm, "getFreeMemory", "()I", &[]),
            Outcome::ReturnInt(-1)
        );
        assert_eq!(
            call(&mut vm, "getPss", "(I)J", &[my_pid as u32]),
            Outcome::ReturnWide(-1)
        );
    }
    #[cfg(target_os = "linux")]
    {
        match call(&mut vm, "getFreeMemory", "()I", &[]) {
            Outcome::ReturnInt(v) => assert!(v >= 0),
            other => panic!("getFreeMemory -> {other:?}"),
        }
        match call(&mut vm, "getPss", "(I)J", &[my_pid as u32]) {
            Outcome::ReturnWide(v) => assert!(v >= 0),
            other => panic!("getPss -> {other:?}"),
        }
    }

    // readProcLines against a synthetic meminfo-shaped file.
    let dir = std::env::temp_dir().join(format!("a2rust_process_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lines_path = dir.join("lines.txt");
    std::fs::write(
        &lines_path,
        "MemTotal: 16384 kB\nMemFree: 4096 kB\nCached: 2048 kB\nVmRSS: 123 kB\n",
    )
    .unwrap();
    let lines_h = vm.alloc_string(&lines_path.to_string_lossy());
    let req = vm.alloc_array("[Ljava/lang/String;", 4).unwrap();
    for (i, f) in ["MemFree:", "Cached:", "VmRSS:", "NoSuch:"]
        .iter()
        .enumerate()
    {
        let fh = vm.alloc_string(f);
        vm.array_set_at(req, i, fh as u64).unwrap();
    }
    let out = vm.alloc_array("[J", 6).unwrap();
    for i in 0..6 {
        vm.array_set_at(out, i, 777).unwrap();
    }
    assert_eq!(
        call(
            &mut vm,
            "readProcLines",
            "(Ljava/lang/String;[Ljava/lang/String;[J)V",
            &[lines_h, req, out]
        ),
        Outcome::ReturnVoid
    );
    let vals: Vec<i64> = (0..6)
        .map(|i| vm.array_get_at(out, i).unwrap() as i64)
        .collect();
    assert_eq!(vals, vec![4096, 2048, 123, 0, 777, 777]);
    // count > out length and a null element are the JNI errors;
    // a missing file just zero-fills the requested slots.
    let short = vm.alloc_array("[J", 2).unwrap();
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/os/Process;",
            "readProcLines",
            "(Ljava/lang/String;[Ljava/lang/String;[J)V",
            &[lines_h, req, short]
        ),
        Err(VmError::IllegalArgument(_))
    ));
    let req_null = vm.alloc_array("[Ljava/lang/String;", 2).unwrap();
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/os/Process;",
            "readProcLines",
            "(Ljava/lang/String;[Ljava/lang/String;[J)V",
            &[lines_h, req_null, out]
        ),
        Err(VmError::NullPointer { .. })
    ));
    let missing_h = vm.alloc_string(&dir.join("absent.txt").to_string_lossy());
    vm.array_set_at(out, 0, 555).unwrap();
    assert_eq!(
        call(
            &mut vm,
            "readProcLines",
            "(Ljava/lang/String;[Ljava/lang/String;[J)V",
            &[missing_h, req, out]
        ),
        Outcome::ReturnVoid
    );
    assert_eq!(vm.array_get_at(out, 0).unwrap(), 0);

    // getPids: numeric entries only, sorted, capacity growth
    // 0 -> 10 with -1 padding, and live-array reuse when it fits.
    for name in ["30", "5", "7", "abc", "12x"] {
        let p = dir.join(name);
        if name == "7" {
            std::fs::create_dir_all(&p).unwrap();
        } else {
            std::fs::write(&p, b"").unwrap();
        }
    }
    let dir_h = vm.alloc_string(&dir.to_string_lossy());
    let pids = match call(&mut vm, "getPids", "(Ljava/lang/String;[I)[I", &[dir_h, 0]) {
        Outcome::ReturnObject(h) => h,
        other => panic!("getPids -> {other:?}"),
    };
    assert_eq!(vm.array_len(pids), Some(10));
    let got: Vec<i32> = (0..10)
        .map(|i| vm.array_get_at(pids, i).unwrap() as u32 as i32)
        .collect();
    assert_eq!(got, vec![5, 7, 30, -1, -1, -1, -1, -1, -1, -1]);
    let reused = match call(
        &mut vm,
        "getPids",
        "(Ljava/lang/String;[I)[I",
        &[dir_h, pids],
    ) {
        Outcome::ReturnObject(h) => h,
        other => panic!("getPids reuse -> {other:?}"),
    };
    assert_eq!(reused, pids);
    let absent_h = vm.alloc_string(&dir.join("no-such-dir").to_string_lossy());
    assert_eq!(
        call(
            &mut vm,
            "getPids",
            "(Ljava/lang/String;[I)[I",
            &[absent_h, 0]
        ),
        Outcome::ReturnObject(0)
    );
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/os/Process;",
            "getPids",
            "(Ljava/lang/String;[I)[I",
            &[0, 0]
        ),
        Err(VmError::NullPointer { .. })
    ));

    // readProcFile: the parseProcLineArray mode language over a
    // stat-shaped line: long, PARENS string, float, COMBINE long.
    let stat_path = dir.join("stat.txt");
    std::fs::write(&stat_path, "42 (my app) 2.5   77\n").unwrap();
    let stat_h = vm.alloc_string(&stat_path.to_string_lossy());
    // modes: LONG/' ', STRING|PARENS/' ', FLOAT/' ', LONG|COMBINE/'\n'
    let format = vm.alloc_array("[I", 4).unwrap();
    for (i, m) in [
        0x2000u32 | 0x20,
        0x1000 | 0x200 | 0x20,
        0x4000 | 0x20,
        0x2000 | 0x100 | 0x0a,
    ]
    .iter()
    .enumerate()
    {
        vm.array_set_at(format, i, *m as u64).unwrap();
    }
    let out_s = vm.alloc_array("[Ljava/lang/String;", 4).unwrap();
    let out_l = vm.alloc_array("[J", 4).unwrap();
    let out_f = vm.alloc_array("[F", 4).unwrap();
    assert_eq!(
        call(
            &mut vm,
            "readProcFile",
            "(Ljava/lang/String;[I[Ljava/lang/String;[J[F)Z",
            &[stat_h, format, out_s, out_l, out_f]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(vm.array_get_at(out_l, 0).unwrap() as i32, 42);
    let s1 = vm.array_get_at(out_s, 1).unwrap() as u32;
    assert_eq!(vm.string_value(s1), Some("my app"));
    assert_eq!(
        f32::from_bits(vm.array_get_at(out_f, 2).unwrap() as u32),
        2.5
    );
    assert_eq!(vm.array_get_at(out_l, 3).unwrap() as i32, 77);
    // Missing file -> false; null format -> NPE.
    assert_eq!(
        call(
            &mut vm,
            "readProcFile",
            "(Ljava/lang/String;[I[Ljava/lang/String;[J[F)Z",
            &[missing_h, format, out_s, out_l, out_f]
        ),
        Outcome::ReturnInt(0)
    );
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/os/Process;",
            "readProcFile",
            "(Ljava/lang/String;[I[Ljava/lang/String;[J[F)Z",
            &[stat_h, 0, out_s, out_l, out_f]
        ),
        Err(VmError::NullPointer { .. })
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn android_character_bidi_and_mirror() {
    let (_dex, mut vm) = load();
    let chars_of = |vm: &mut Vm, data: &[u16]| {
        let a = vm.alloc_array("[C", data.len()).unwrap();
        for (i, c) in data.iter().enumerate() {
            vm.array_set_at(a, i, *c as u64).unwrap();
        }
        a
    };
    let call = |vm: &mut Vm, name: &str, sig: &str, args: &[u32]| {
        vm.call_static_sig("Landroid/text/AndroidCharacter;", name, sig, args)
            .unwrap()
    };
    // Directionality enum: LTR=0, R=1, AL=2, EN=3, ES=4, ET=5,
    // AN=6, CS=7, NSM=8, B=10, WS=12, LRE=14, PDF=18, undefined=-1.
    let src_chars: [u16; 14] = [
        0x61, 0x5D0, 0x627, 0x35, 0x2B, 0x25, 0x660, 0x2C, 0x301, 0x20, 0x2029, 0x202A, 0x202C,
        0x0378,
    ];
    let src = chars_of(&mut vm, &src_chars);
    let dest = vm.alloc_array("[B", src_chars.len()).unwrap();
    assert_eq!(
        call(
            &mut vm,
            "getDirectionalities",
            "([C[BI)V",
            &[src, dest, src_chars.len() as u32]
        ),
        Outcome::ReturnVoid
    );
    let dirs: Vec<i8> = (0..src_chars.len())
        .map(|i| vm.array_get_at(dest, i).unwrap() as u8 as i8)
        .collect();
    assert_eq!(dirs, vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 10, 14, 18, -1]);

    // A surrogate pair (U+10400 DESERET CAPITAL) stamps both slots.
    let src2 = chars_of(&mut vm, &[0xD801, 0xDC00, 0x61]);
    let dest2 = vm.alloc_array("[B", 3).unwrap();
    call(
        &mut vm,
        "getDirectionalities",
        "([C[BI)V",
        &[src2, dest2, 3],
    );
    let dirs2: Vec<i8> = (0..3)
        .map(|i| vm.array_get_at(dest2, i).unwrap() as u8 as i8)
        .collect();
    assert_eq!(dirs2, vec![0, 0, 0]);

    // Bounds/null handling mirrors the JNI guards.
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/text/AndroidCharacter;",
            "getDirectionalities",
            "([C[BI)V",
            &[src, dest, 99]
        ),
        Err(VmError::ArrayIndexOutOfBounds { .. })
    ));
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/text/AndroidCharacter;",
            "getDirectionalities",
            "([C[BI)V",
            &[0, dest, 1]
        ),
        Err(VmError::NullPointer { .. })
    ));

    // getMirror swaps mirrored pairs and leaves the rest alone.
    for (input, expected) in [(0x28u16, 0x29u16), (0x29, 0x28), (0x3C, 0x3E), (0x61, 0x61)] {
        assert_eq!(
            call(&mut vm, "getMirror", "(C)C", &[input as u32]),
            Outcome::ReturnInt(expected as i32),
            "getMirror({input:#x})"
        );
    }

    // mirror() rewrites a slice in place and reports any change.
    let text = chars_of(&mut vm, &[0x61, 0x28, 0x62, 0x29]);
    assert_eq!(
        call(&mut vm, "mirror", "([CII)Z", &[text, 0, 4]),
        Outcome::ReturnInt(1)
    );
    let after: Vec<u16> = (0..4)
        .map(|i| vm.array_get_at(text, i).unwrap() as u16)
        .collect();
    assert_eq!(after, vec![0x61, 0x29, 0x62, 0x28]);
    assert_eq!(
        call(&mut vm, "mirror", "([CII)Z", &[text, 0, 1]),
        Outcome::ReturnInt(0)
    );
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/text/AndroidCharacter;",
            "mirror",
            "([CII)Z",
            &[text, 0, 99]
        ),
        Err(VmError::ArrayIndexOutOfBounds { .. })
    ));
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/text/AndroidCharacter;",
            "mirror",
            "([CII)Z",
            &[0, 0, 1]
        ),
        Err(VmError::NullPointer { .. })
    ));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn debug_memory_and_heap() {
    let (_dex, mut vm) = load();
    let call = |vm: &mut Vm, name: &str, sig: &str, args: &[u32]| {
        vm.call_static_sig("Landroid/os/Debug;", name, sig, args)
            .unwrap()
    };

    // Heap sizes come from mallinfo() on Linux; the JNI returns
    // -1 where HAVE_MALLOC_H is absent (this host).
    for name in [
        "getNativeHeapSize",
        "getNativeHeapAllocatedSize",
        "getNativeHeapFreeSize",
    ] {
        match call(&mut vm, name, "()J", &[]) {
            Outcome::ReturnWide(v) => {
                #[cfg(target_os = "linux")]
                assert!(v >= 0, "{name} = {v}");
                #[cfg(not(target_os = "linux"))]
                assert_eq!(v, -1, "{name}");
            }
            other => panic!("{name} -> {other:?}"),
        }
    }
    // No binder driver/stats on the host: -1 from read_binder_stat.
    assert_eq!(
        call(&mut vm, "getBinderSentTransactions", "()I", &[]),
        Outcome::ReturnInt(-1)
    );
    assert_eq!(
        call(&mut vm, "getBinderReceivedTransactions", "()I", &[]),
        Outcome::ReturnInt(-1)
    );

    // getMemoryInfo writes all nine fields through; on this host
    // without /proc/self/smaps they are the JNI's zeroed stats.
    let info = vm.alloc_object("Landroid/os/Debug$MemoryInfo;").unwrap();
    assert_eq!(
        call(
            &mut vm,
            "getMemoryInfo",
            "(Landroid/os/Debug$MemoryInfo;)V",
            &[info]
        ),
        Outcome::ReturnVoid
    );
    let field = |vm: &Vm, f: &str| named_field(vm, info, f) as i32;
    #[cfg(target_os = "linux")]
    {
        // The host process has no dalvik/native-plugin heaps in
        // its smaps, so only "other" (or nothing at all in a
        // locked-down container) can be nonzero.
        assert_eq!(field(&vm, "dalvikPss"), 0);
        assert_eq!(field(&vm, "dalvikPrivateDirty"), 0);
        assert_eq!(field(&vm, "dalvikSharedDirty"), 0);
        assert!(field(&vm, "otherPss") >= 0);
        assert!(field(&vm, "nativePss") >= 0);
    }
    #[cfg(not(target_os = "linux"))]
    {
        for f in [
            "dalvikPss",
            "dalvikPrivateDirty",
            "dalvikSharedDirty",
            "nativePss",
            "nativePrivateDirty",
            "nativeSharedDirty",
            "otherPss",
            "otherPrivateDirty",
            "otherSharedDirty",
        ] {
            assert_eq!(field(&vm, f), 0, "{f}");
        }
    }
    assert!(matches!(
        vm.call_static_sig(
            "Landroid/os/Debug;",
            "getMemoryInfo",
            "(Landroid/os/Debug$MemoryInfo;)V",
            &[0]
        ),
        Err(VmError::NullPointer { .. })
    ));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn visibility_natives() {
    fn farr(vm: &mut Vm, vals: &[f32]) -> u32 {
        let h = vm.alloc_array("[F", vals.len()).unwrap();
        for (i, f) in vals.iter().enumerate() {
            vm.array_set_at(h, i, f.to_bits() as u64).unwrap();
        }
        h
    }
    fn carr(vm: &mut Vm, vals: &[u16]) -> u32 {
        let h = vm.alloc_array("[C", vals.len()).unwrap();
        for (i, v) in vals.iter().enumerate() {
            vm.array_set_at(h, i, *v as u64).unwrap();
        }
        h
    }
    fn fget(vm: &Vm, h: u32, i: usize) -> f32 {
        f32::from_bits(vm.array_get_at(h, i).unwrap() as u32)
    }
    fn iae_msg(e: VmError) -> String {
        match e {
            VmError::IllegalArgument(m) => m,
            other => panic!("expected IllegalArgument, got {other:?}"),
        }
    }

    let (_dex, mut vm) = load();
    let vis = "Landroid/opengl/Visibility;";

    // computeBoundingSphere: box diagonal sphere over
    // (0,0,0),(2,0,0),(0,4,0),(2,4,6) -> center (1,2,3), r=sqrt(56)/2.
    let positions = farr(
        &mut vm,
        &[0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 4.0, 0.0, 2.0, 4.0, 6.0],
    );
    let sphere = farr(&mut vm, &[0.0; 4]);
    assert_eq!(
        vm.call_static_sig(
            vis,
            "computeBoundingSphere",
            "([FII[FI)V",
            &[positions, 0, 4, sphere, 0]
        )
        .unwrap(),
        Outcome::ReturnVoid
    );
    let expected_r = 56f32.sqrt() * 0.5f32;
    assert_eq!(
        [
            fget(&vm, sphere, 0),
            fget(&vm, sphere, 1),
            fget(&vm, sphere, 2),
            fget(&vm, sphere, 3)
        ],
        [1.0, 2.0, 3.0, expected_r]
    );

    // Same with nonzero offsets into both arrays.
    let positions_off = farr(
        &mut vm,
        &[
            9.0, 9.0, 9.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 4.0, 0.0, 2.0, 4.0, 6.0,
        ],
    );
    let sphere_off = farr(&mut vm, &[7.0, 7.0, 0.0, 0.0, 0.0, 0.0]);
    vm.call_static_sig(
        vis,
        "computeBoundingSphere",
        "([FII[FI)V",
        &[positions_off, 3, 4, sphere_off, 2],
    )
    .unwrap();
    assert_eq!(
        [
            fget(&vm, sphere_off, 2),
            fget(&vm, sphere_off, 3),
            fget(&vm, sphere_off, 4),
            fget(&vm, sphere_off, 5)
        ],
        [1.0, 2.0, 3.0, expected_r]
    );

    // ArrayHelper::check failures, in C order.
    assert_eq!(
        iae_msg(
            vm.call_static_sig(
                vis,
                "computeBoundingSphere",
                "([FII[FI)V",
                &[positions, 0, 0, sphere, 0]
            )
            .unwrap_err()
        ),
        "positionsCount < 1"
    );
    assert_eq!(
        iae_msg(
            vm.call_static_sig(
                vis,
                "computeBoundingSphere",
                "([FII[FI)V",
                &[0, 0, 4, sphere, 0]
            )
            .unwrap_err()
        ),
        "array == null"
    );
    assert_eq!(
        iae_msg(
            vm.call_static_sig(
                vis,
                "computeBoundingSphere",
                "([FII[FI)V",
                &[positions, (-1i32) as u32, 4, sphere, 0]
            )
            .unwrap_err()
        ),
        "offset < 0"
    );
    let short_sphere = farr(&mut vm, &[0.0; 3]);
    assert_eq!(
        iae_msg(
            vm.call_static_sig(
                vis,
                "computeBoundingSphere",
                "([FII[FI)V",
                &[positions, 0, 4, short_sphere, 0]
            )
            .unwrap_err()
        ),
        "length - offset < n"
    );

    // frustumCullSpheres with a 90-degree perspective matrix
    // (near 1, far 10): inside, right-out, behind, near-straddling.
    let mut mvp = [0.0f32; 16];
    mvp[0] = 1.0;
    mvp[5] = 1.0;
    mvp[10] = -11.0 / 9.0;
    mvp[11] = -1.0;
    mvp[14] = -20.0 / 9.0;
    let mvp_h = farr(&mut vm, &mvp);
    let spheres = farr(
        &mut vm,
        &[
            0.0, 0.0, -5.0, 1.0, 10.0, 0.0, -5.0, 1.0, 0.0, 0.0, 5.0, 1.0, 0.0, 0.0, -1.5, 1.0,
        ],
    );
    let results = vm.alloc_array("[I", 4).unwrap();
    for i in 0..4 {
        vm.array_set_at(results, i, (-7i32) as u32 as u64).unwrap();
    }
    let sig = "([FI[FII[III)I";
    assert_eq!(
        vm.call_static_sig(
            vis,
            "frustumCullSpheres",
            sig,
            &[mvp_h, 0, spheres, 0, 4, results, 0, 4]
        )
        .unwrap(),
        Outcome::ReturnInt(2)
    );
    assert_eq!(vm.array_get_at(results, 0).unwrap() as i32, 0);
    assert_eq!(vm.array_get_at(results, 1).unwrap() as i32, 3);

    // Capacity limits the writes, not the returned hit count.
    let results1 = vm.alloc_array("[I", 1).unwrap();
    vm.array_set_at(results1, 0, (-7i32) as u32 as u64).unwrap();
    assert_eq!(
        vm.call_static_sig(
            vis,
            "frustumCullSpheres",
            sig,
            &[mvp_h, 0, spheres, 0, 4, results1, 0, 1]
        )
        .unwrap(),
        Outcome::ReturnInt(2)
    );
    assert_eq!(vm.array_get_at(results1, 0).unwrap() as i32, 0);
    let short_mvp = farr(&mut vm, &[0.0; 15]);
    assert_eq!(
        iae_msg(
            vm.call_static_sig(
                vis,
                "frustumCullSpheres",
                sig,
                &[short_mvp, 0, spheres, 0, 4, results, 0, 4]
            )
            .unwrap_err()
        ),
        "length - offset < n"
    );
    assert_eq!(
        iae_msg(
            vm.call_static_sig(
                vis,
                "frustumCullSpheres",
                sig,
                &[mvp_h, 0, 0, 0, 4, results, 0, 4]
            )
            .unwrap_err()
        ),
        "array == null"
    );

    // visibilityTest with the identity world-view matrix.
    let mut identity = [0.0f32; 16];
    for i in [0usize, 5, 10, 15] {
        identity[i] = 1.0;
    }
    let ws = farr(&mut vm, &identity);
    let vt_sig = "([FI[FI[CII)I";
    let vt = |vm: &mut Vm, pos: &[f32], idx: &[u16], count: u32| {
        let pos_h = farr(vm, pos);
        let idx_h = carr(vm, idx);
        vm.call_static_sig(
            vis,
            "visibilityTest",
            vt_sig,
            &[ws, 0, pos_h, 0, idx_h, 0, count],
        )
        .unwrap()
    };
    // Fully inside -> IN (2).
    assert_eq!(
        vt(
            &mut vm,
            &[0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.0],
            &[0, 1, 2],
            3
        ),
        Outcome::ReturnInt(2)
    );
    // Entirely right of the frustum -> OUT (0).
    assert_eq!(
        vt(
            &mut vm,
            &[2.0, 0.0, 0.0, 3.0, 0.0, 0.0, 2.0, 1.0, 0.0],
            &[0, 1, 2],
            3
        ),
        Outcome::ReturnInt(0)
    );
    // Straddling the left plane -> PARTIAL (1).
    assert_eq!(
        vt(
            &mut vm,
            &[-2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            &[0, 1, 2],
            3
        ),
        Outcome::ReturnInt(1)
    );
    // First triangle out, second in -> IN.
    assert_eq!(
        vt(
            &mut vm,
            &[
                2.0, 0.0, 0.0, 3.0, 0.0, 0.0, 2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0,
                0.5, 0.0,
            ],
            &[0, 1, 2, 3, 4, 5],
            6
        ),
        Outcome::ReturnInt(2)
    );
    // Fewer than 3 indices -> OUT; index past the positions -> -1.
    assert_eq!(
        vt(
            &mut vm,
            &[0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.0],
            &[0, 1],
            2
        ),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vt(
            &mut vm,
            &[0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.0],
            &[0, 1, 4],
            3
        ),
        Outcome::ReturnInt(-1)
    );
    // Index count beyond the indices array -> IllegalArgument.
    let pos_h = farr(&mut vm, &[0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.0]);
    let idx_short = carr(&mut vm, &[0, 1]);
    assert_eq!(
        iae_msg(
            vm.call_static_sig(
                vis,
                "visibilityTest",
                vt_sig,
                &[ws, 0, pos_h, 0, idx_short, 0, 3]
            )
            .unwrap_err()
        ),
        "length < offset + indexCount"
    );
    let ws_short = farr(&mut vm, &[0.0; 15]);
    let idx_h = carr(&mut vm, &[0, 1, 2]);
    assert_eq!(
        iae_msg(
            vm.call_static_sig(
                vis,
                "visibilityTest",
                vt_sig,
                &[ws_short, 0, pos_h, 0, idx_h, 0, 3]
            )
            .unwrap_err()
        ),
        "length - offset < n"
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_block_pool() {
    fn w16(v: &mut Vec<u8>, x: u16) {
        v.extend_from_slice(&x.to_le_bytes());
    }
    fn w32(v: &mut Vec<u8>, x: u32) {
        v.extend_from_slice(&x.to_le_bytes());
    }
    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    // Build a UTF-16 ResStringPool chunk: 28-byte header, string and
    // style offset tables, length-prefixed NUL-terminated strings and
    // END-terminated style span triples.
    fn build_pool(
        strings: &[Vec<u16>],
        styles: &[(usize, Vec<[u32; 3]>)],
        sorted: bool,
    ) -> Vec<u8> {
        let mut string_data: Vec<u8> = Vec::new();
        let mut string_offsets: Vec<u32> = Vec::new();
        for s in strings {
            string_offsets.push(string_data.len() as u32);
            if s.len() < 0x8000 {
                w16(&mut string_data, s.len() as u16);
            } else {
                w16(&mut string_data, 0x8000 | (s.len() >> 16) as u16);
                w16(&mut string_data, (s.len() & 0xFFFF) as u16);
            }
            for u in s {
                w16(&mut string_data, *u);
            }
            w16(&mut string_data, 0);
        }
        while !string_data.len().is_multiple_of(4) {
            string_data.push(0);
        }
        let mut style_data: Vec<u8> = Vec::new();
        let mut style_offsets: Vec<u32> = Vec::new();
        for (_, spans) in styles {
            style_offsets.push(style_data.len() as u32);
            for span in spans {
                for word in span {
                    w32(&mut style_data, *word);
                }
            }
            for _ in 0..3 {
                w32(&mut style_data, 0xFFFF_FFFF);
            }
        }
        if !styles.is_empty() {
            for _ in 0..3 {
                w32(&mut style_data, 0xFFFF_FFFF);
            }
        }
        let strings_start = 28 + 4 * (strings.len() + styles.len());
        let styles_start = if styles.is_empty() {
            0
        } else {
            strings_start + string_data.len()
        };
        let total = (strings_start + string_data.len() + style_data.len()) as u32;
        let mut out: Vec<u8> = Vec::new();
        w16(&mut out, 1);
        w16(&mut out, 28);
        w32(&mut out, total);
        w32(&mut out, strings.len() as u32);
        w32(&mut out, styles.len() as u32);
        w32(&mut out, if sorted { 1 } else { 0 });
        w32(&mut out, strings_start as u32);
        w32(&mut out, styles_start as u32);
        for off in string_offsets.iter().chain(style_offsets.iter()) {
            w32(&mut out, *off);
        }
        out.extend_from_slice(&string_data);
        out.extend_from_slice(&style_data);
        out
    }
    fn barr(vm: &mut Vm, bytes: &[u8]) -> u32 {
        let h = vm.alloc_array("[B", bytes.len()).unwrap();
        for (i, b) in bytes.iter().enumerate() {
            vm.array_set_at(h, i, *b as u64).unwrap();
        }
        h
    }

    let (_dex, mut vm) = load();
    let sb = "Landroid/content/res/StringBlock;";
    let create = |vm: &mut Vm, arr: u32, off: u32, len: u32| -> i32 {
        match vm
            .call_static_sig(sb, "nativeCreate", "([BII)I", &[arr, off, len])
            .unwrap()
        {
            Outcome::ReturnInt(t) => t,
            other => panic!("nativeCreate -> {other:?}"),
        }
    };

    let pool_bytes = build_pool(
        &[units("hello"), units("b"), units("world")],
        &[(0, vec![[1, 0, 5]])],
        false,
    );
    // Pool embedded at an offset inside a larger byte array.
    let mut wrapped: Vec<u8> = vec![0xAA, 0xBB, 0xCC, 0xDD];
    wrapped.extend_from_slice(&pool_bytes);
    wrapped.extend_from_slice(&[1, 2, 3]);
    let arr = barr(&mut vm, &wrapped);
    let token = create(&mut vm, arr, 4, pool_bytes.len() as u32);
    assert!(token > 0);

    let get_size = |vm: &mut Vm, t: i32| {
        vm.call_static_sig(sb, "nativeGetSize", "(I)I", &[t as u32])
            .unwrap()
    };
    assert_eq!(get_size(&mut vm, token), Outcome::ReturnInt(3));
    for (idx, want) in [(0u32, "hello"), (1, "b"), (2, "world")] {
        let out = vm
            .call_static_sig(
                sb,
                "nativeGetString",
                "(II)Ljava/lang/String;",
                &[token as u32, idx],
            )
            .unwrap();
        assert_eq!(expect_string(&vm, out), want, "string {idx}");
    }
    for idx in [3u32, (-1i32) as u32] {
        assert!(matches!(
            vm.call_static_sig(
                sb,
                "nativeGetString",
                "(II)Ljava/lang/String;",
                &[token as u32, idx]
            ),
            Err(VmError::IndexOutOfBounds(_))
        ));
    }

    // Style spans for string 0: [name index 1, firstChar 0, lastChar 5];
    // string 1 has no style entry -> null.
    let style_out = vm
        .call_static_sig(sb, "nativeGetStyle", "(II)[I", &[token as u32, 0])
        .unwrap();
    let style_h = expect_handle(style_out);
    let style: Vec<i32> = (0..3)
        .map(|i| vm.array_get_at(style_h, i).unwrap() as u32 as i32)
        .collect();
    assert_eq!(style, vec![1, 0, 5]);
    assert_eq!(
        vm.call_static_sig(sb, "nativeGetStyle", "(II)[I", &[token as u32, 1])
            .unwrap(),
        Outcome::ReturnObject(0)
    );

    // Unsorted indexOfString scans from the back.
    let index_of = |vm: &mut Vm, t: i32, s: &str| {
        let sh = vm.alloc_string(s);
        match vm
            .call_static_sig(
                sb,
                "nativeIndexOfString",
                "(ILjava/lang/String;)I",
                &[t as u32, sh],
            )
            .unwrap()
        {
            Outcome::ReturnInt(i) => i,
            other => panic!("nativeIndexOfString -> {other:?}"),
        }
    };
    assert_eq!(index_of(&mut vm, token, "world"), 2);
    assert_eq!(index_of(&mut vm, token, "hello"), 0);
    assert_eq!(index_of(&mut vm, token, "missing"), -2);
    assert!(matches!(
        vm.call_static_sig(
            sb,
            "nativeIndexOfString",
            "(ILjava/lang/String;)I",
            &[token as u32, 0]
        ),
        Err(VmError::NullPointer { .. })
    ));

    // Duplicate strings resolve to the last entry when unsorted.
    let dup_bytes = build_pool(&[units("x"), units("y"), units("x")], &[], false);
    let dup_arr = barr(&mut vm, &dup_bytes);
    let dup_token = create(&mut vm, dup_arr, 0, dup_bytes.len() as u32);
    assert_eq!(index_of(&mut vm, dup_token, "x"), 2);

    // Sorted pools binary-search.
    let sorted_bytes = build_pool(&[units("app"), units("apple"), units("banana")], &[], true);
    let sorted_arr = barr(&mut vm, &sorted_bytes);
    let sorted_token = create(&mut vm, sorted_arr, 0, sorted_bytes.len() as u32);
    assert_eq!(index_of(&mut vm, sorted_token, "apple"), 1);
    assert_eq!(index_of(&mut vm, sorted_token, "app"), 0);
    assert_eq!(index_of(&mut vm, sorted_token, "appl"), -2);
    assert_eq!(index_of(&mut vm, sorted_token, "zebra"), -2);

    // Long strings use the two-word length encoding (0x8000 flag).
    let long_units = vec![b'a' as u16; 70_000];
    let long_bytes = build_pool(&[long_units], &[], false);
    let long_arr = barr(&mut vm, &long_bytes);
    let long_token = create(&mut vm, long_arr, 0, long_bytes.len() as u32);
    let long_out = vm
        .call_static_sig(
            sb,
            "nativeGetString",
            "(II)Ljava/lang/String;",
            &[long_token as u32, 0],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, long_out).len(), 70_000);

    // Non-ASCII text and surrogate pairs round-trip.
    let uni_bytes = build_pool(&[units("héllo𐍈")], &[], false);
    let uni_arr = barr(&mut vm, &uni_bytes);
    let uni_token = create(&mut vm, uni_arr, 0, uni_bytes.len() as u32);
    let uni_out = vm
        .call_static_sig(
            sb,
            "nativeGetString",
            "(II)Ljava/lang/String;",
            &[uni_token as u32, 0],
        )
        .unwrap();
    assert_eq!(expect_string(&vm, uni_out), "héllo𐍈");

    // Empty pool: size 0, lookups miss.
    let empty_bytes = build_pool(&[], &[], false);
    let empty_arr = barr(&mut vm, &empty_bytes);
    let empty_token = create(&mut vm, empty_arr, 0, empty_bytes.len() as u32);
    assert_eq!(get_size(&mut vm, empty_token), Outcome::ReturnInt(0));
    assert_eq!(index_of(&mut vm, empty_token, "x"), -2);

    // nativeCreate guards, in JNI order.
    assert!(matches!(
        vm.call_static_sig(sb, "nativeCreate", "([BII)I", &[0, 0, 1]),
        Err(VmError::NullPointer { .. })
    ));
    let plain_arr = barr(&mut vm, &pool_bytes);
    let plen = pool_bytes.len() as u32;
    for (off, len) in [
        ((-1i32) as u32, 1u32),
        (plen, 0),
        (0, (-1i32) as u32),
        (0, plen + 1),
    ] {
        assert!(
            matches!(
                vm.call_static_sig(sb, "nativeCreate", "([BII)I", &[plain_arr, off, len]),
                Err(VmError::IndexOutOfBounds(_))
            ),
            "off={off} len={len}"
        );
    }
    // Truncated chunk header and corrupted size/terminator: BAD_TYPE.
    assert!(matches!(
        vm.call_static_sig(sb, "nativeCreate", "([BII)I", &[plain_arr, 0, 10]),
        Err(VmError::IllegalArgument(_))
    ));
    let mut bad_size = pool_bytes.clone();
    bad_size[4] = 0xFF;
    bad_size[5] = 0xFF;
    let bad_arr = barr(&mut vm, &bad_size);
    assert!(matches!(
        vm.call_static_sig(
            sb,
            "nativeCreate",
            "([BII)I",
            &[bad_arr, 0, bad_size.len() as u32]
        ),
        Err(VmError::IllegalArgument(_))
    ));
    let mut bad_term = build_pool(&[units("abc")], &[], false);
    let last = bad_term.len() - 1;
    bad_term[last] = 0x41;
    let bad_arr = barr(&mut vm, &bad_term);
    assert!(matches!(
        vm.call_static_sig(
            sb,
            "nativeCreate",
            "([BII)I",
            &[bad_arr, 0, bad_term.len() as u32]
        ),
        Err(VmError::IllegalArgument(_))
    ));

    // Destroy retires the token; zero/destroyed tokens read as NULL.
    assert_eq!(
        vm.call_static_sig(sb, "nativeDestroy", "(I)V", &[token as u32])
            .unwrap(),
        Outcome::ReturnVoid
    );
    for call in [
        vm.call_static_sig(sb, "nativeGetSize", "(I)I", &[token as u32]),
        vm.call_static_sig(sb, "nativeGetSize", "(I)I", &[0]),
        vm.call_static_sig(sb, "nativeDestroy", "(I)V", &[token as u32]),
        vm.call_static_sig(sb, "nativeGetString", "(II)Ljava/lang/String;", &[0, 0]),
    ] {
        assert!(matches!(call, Err(VmError::NullPointer { .. })));
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn glutils_tex_formats() {
    const UB: i32 = 0x1401;
    const US4444: i32 = 0x8033;
    const US5551: i32 = 0x8034;
    const US565: i32 = 0x8363;
    const ALPHA: i32 = 0x1906;
    const RGB: i32 = 0x1907;
    const RGBA: i32 = 0x1908;
    const LUM_ALPHA: i32 = 0x190A;
    const PALETTE8: i32 = 0x8B96;
    const BAD: i32 = 0x1234;

    let (_dex, mut vm) = load();
    let gl = "Landroid/opengl/GLUtils;";
    assert_eq!(
        vm.call_static_sig(gl, "nativeClassInit", "()V", &[])
            .unwrap(),
        Outcome::ReturnVoid
    );

    let make = |vm: &mut Vm, config: &str| -> u32 {
        let cfg = paint_enum_const(vm, "Landroid/graphics/Bitmap$Config;", config);
        expect_handle(
            vm.call_static_sig(
                "Landroid/graphics/Bitmap;",
                "createBitmap",
                "(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
                &[2, 2, cfg],
            )
            .unwrap(),
        )
    };
    let argb = make(&mut vm, "ARGB_8888");
    let rgb565 = make(&mut vm, "RGB_565");
    let argb4444 = make(&mut vm, "ARGB_4444");
    let alpha = make(&mut vm, "ALPHA_8");
    // Index8 has no Java Config constant; reach it through nativeCopy.
    let argb_token = named_field(&vm, argb, "mNativeBitmap");
    let index8 = expect_handle(
        vm.call_static_sig(
            "Landroid/graphics/Bitmap;",
            "nativeCopy",
            "(IIZ)Landroid/graphics/Bitmap;",
            &[argb_token, 3, 1],
        )
        .unwrap(),
    );

    let tex = |vm: &mut Vm, ifmt: i32, bmp: u32, ty: i32| -> i32 {
        match vm
            .call_static_sig(
                gl,
                "native_texImage2D",
                "(IIILandroid/graphics/Bitmap;II)I",
                &[0x0DE1, 0, ifmt as u32, bmp, ty as u32, 0],
            )
            .unwrap()
        {
            Outcome::ReturnInt(i) => i,
            other => panic!("native_texImage2D -> {other:?}"),
        }
    };
    let sub = |vm: &mut Vm, bmp: u32, fmt: i32, ty: i32| -> i32 {
        match vm
            .call_static_sig(
                gl,
                "native_texSubImage2D",
                "(IIIILandroid/graphics/Bitmap;II)I",
                &[0x0DE1, 0, 0, 0, bmp, fmt as u32, ty as u32],
            )
            .unwrap()
        {
            Outcome::ReturnInt(i) => i,
            other => panic!("native_texSubImage2D -> {other:?}"),
        }
    };

    // Negative format/type default from the bitmap config: all pass.
    for bmp in [argb, rgb565, argb4444, alpha, index8] {
        assert_eq!(tex(&mut vm, -1, bmp, -1), 0, "defaults bmp={bmp}");
    }
    // ARGB_8888: unsigned byte passes; the C switch fallthrough also
    // admits the 16-bit types; anything else is rejected.
    assert_eq!(tex(&mut vm, RGBA, argb, UB), 0);
    assert_eq!(tex(&mut vm, RGBA, argb, US4444), 0);
    assert_eq!(tex(&mut vm, RGBA, argb, BAD), -1);
    // RGB_565: packed 16-bit types pass, luminance-alpha byte too,
    // plain byte with an RGB format does not.
    assert_eq!(tex(&mut vm, RGB, rgb565, US565), 0);
    assert_eq!(tex(&mut vm, LUM_ALPHA, rgb565, UB), 0);
    assert_eq!(tex(&mut vm, RGB, rgb565, UB), -1);
    assert_eq!(tex(&mut vm, RGB, argb4444, US5551), 0);
    // ALPHA_8: byte passes, and 16-bit types via the fallthrough.
    assert_eq!(tex(&mut vm, ALPHA, alpha, UB), 0);
    assert_eq!(tex(&mut vm, ALPHA, alpha, US5551), 0);
    assert_eq!(tex(&mut vm, ALPHA, alpha, BAD), -1);
    // Index8: palette format passes with any type; byte uploads pass
    // through the fallthrough; other combinations fail.
    assert_eq!(tex(&mut vm, PALETTE8, index8, BAD), 0);
    assert_eq!(tex(&mut vm, RGBA, index8, UB), 0);
    assert_eq!(tex(&mut vm, RGBA, index8, BAD), -1);

    // texSubImage2D: format -1 resolves per config and palette is
    // rejected only in that resolved case; explicit palette passes
    // checkFormat.
    assert_eq!(sub(&mut vm, argb, -1, UB), 0);
    assert_eq!(sub(&mut vm, argb, -1, BAD), -1);
    assert_eq!(sub(&mut vm, index8, -1, UB), -1);
    assert_eq!(sub(&mut vm, index8, PALETTE8, UB), 0);
    assert_eq!(sub(&mut vm, rgb565, RGB, US565), 0);

    // Null bitmap: the JNI dereferences mNativeBitmap through the
    // null object; here that is a catchable NullPointerException.
    assert!(matches!(
        vm.call_static_sig(
            gl,
            "native_texImage2D",
            "(IIILandroid/graphics/Bitmap;II)I",
            &[0x0DE1, 0, RGBA as u32, 0, UB as u32, 0]
        ),
        Err(VmError::NullPointer { .. })
    ));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn sqlite_debug_natives() {
    let (_dex, mut vm) = load();
    let sd = "Landroid/database/sqlite/SQLiteDebug;";

    // No SQLite database is ever open in the VM: pager stats are
    // zeroed and the sqlite heap reports empty on every branch.
    let stats = vm
        .alloc_object("Landroid/database/sqlite/SQLiteDebug$PagerStats;")
        .unwrap();
    assert_eq!(
        vm.call_static_sig(
            sd,
            "getPagerStats",
            "(Landroid/database/sqlite/SQLiteDebug$PagerStats;)V",
            &[stats]
        )
        .unwrap(),
        Outcome::ReturnVoid
    );
    for field in [
        "totalBytes",
        "referencedBytes",
        "databaseBytes",
        "numPagers",
    ] {
        assert_eq!(named_field(&vm, stats, field), 0, "{field}");
    }
    assert!(matches!(
        vm.call_static_sig(
            sd,
            "getPagerStats",
            "(Landroid/database/sqlite/SQLiteDebug$PagerStats;)V",
            &[0]
        ),
        Err(VmError::NullPointer { .. })
    ));
    for getter in ["getHeapSize", "getHeapAllocatedSize", "getHeapFreeSize"] {
        assert_eq!(
            vm.call_static_sig(sd, getter, "()J", &[]).unwrap(),
            Outcome::ReturnWide(0),
            "{getter}"
        );
    }

    // Dirty pages: on this host there are no /tmp/sqlite-heap
    // mappings (and /proc/self/smaps may not even exist), so the
    // parser reports [0, 0]; null and short arrays are rejected.
    let pages = iarr(&mut vm, &[-1, -1, -1]);
    assert_eq!(
        vm.call_static_sig(sd, "getHeapDirtyPages", "([I)V", &[pages])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        [
            vm.array_get_at(pages, 0).unwrap() as u32 as i32,
            vm.array_get_at(pages, 1).unwrap() as u32 as i32
        ],
        [0, 0]
    );
    assert!(matches!(
        vm.call_static_sig(sd, "getHeapDirtyPages", "([I)V", &[0]),
        Err(VmError::NullPointer { .. })
    ));
    let short = vm.alloc_array("[I", 1).unwrap();
    assert!(matches!(
        vm.call_static_sig(sd, "getHeapDirtyPages", "([I)V", &[short]),
        Err(VmError::ArrayIndexOutOfBounds { .. })
    ));
}

#[cfg(unix)]
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn exec_subprocess_pty() {
    use std::io::Read;
    use std::os::unix::io::FromRawFd;

    let (_dex, mut vm) = load();
    let ex = "Landroid/os/Exec;";
    let sig = "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[I)Ljava/io/FileDescriptor;";
    let run = |vm: &mut Vm, cmd: &str, arg0: Option<&str>, arg1: Option<&str>| -> (u32, i32) {
        let ids = iarr(vm, &[0]);
        let cmd_h = vm.alloc_string(cmd);
        let arg0_h = arg0.map(|s| vm.alloc_string(s)).unwrap_or(0);
        let arg1_h = arg1.map(|s| vm.alloc_string(s)).unwrap_or(0);
        let out = vm
            .call_static_sig(ex, "createSubprocess", sig, &[cmd_h, arg0_h, arg1_h, ids])
            .unwrap();
        let fd_obj = expect_handle(out);
        let pid = vm.array_get_at(ids, 0).unwrap() as u32 as i32;
        (fd_obj, pid)
    };
    let drain = |fd_obj: u32, vm: &Vm| -> String {
        let fd = named_field(vm, fd_obj, "descriptor") as i32;
        assert!(fd >= 0, "pty master fd");
        let mut f = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(fd) });
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 256];
        // The slave side is closed once the child exits: reads then
        // report EOF (0) or EIO depending on the host OS.
        loop {
            match f.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => break,
            }
        }
        drop(std::mem::ManuallyDrop::into_inner(f));
        String::from_utf8_lossy(&buf).into_owned()
    };

    // /bin/echo through a pty: pid reported, window size accepted,
    // output readable on the master, exit status 0.
    let (fd_obj, pid) = run(&mut vm, "/bin/echo", Some("hello"), Some("exec"));
    assert!(pid > 0);
    assert_eq!(
        vm.call_static_sig(
            ex,
            "setPtyWindowSize",
            "(Ljava/io/FileDescriptor;IIII)V",
            &[fd_obj, 24, 80, 640, 480]
        )
        .unwrap(),
        Outcome::ReturnVoid
    );
    // Drain before waitFor: some hosts discard unread pty output
    // once the slave side closes.
    assert!(drain(fd_obj, &vm).contains("hello exec"));
    assert_eq!(
        vm.call_static_sig(ex, "waitFor", "(I)I", &[pid as u32])
            .unwrap(),
        Outcome::ReturnInt(0)
    );

    // Missing binary: the parent still gets a pty (and a pid); the
    // child _exit(-1)s after the failed execl, seen as 255.
    let (fd_obj, pid) = run(&mut vm, "/nonexistent/exec-xyz", None, None);
    assert!(pid > 0);
    let _ = drain(fd_obj, &vm);
    assert_eq!(
        vm.call_static_sig(ex, "waitFor", "(I)I", &[pid as u32])
            .unwrap(),
        Outcome::ReturnInt(255)
    );

    // Plain exit-code propagation.
    let (fd_obj, pid) = run(&mut vm, "/usr/bin/true", None, None);
    assert!(pid > 0, "true pid={pid}");
    assert!(
        named_field(&vm, fd_obj, "descriptor") != (-1i32) as u32,
        "true fd"
    );
    assert_eq!(
        vm.call_static_sig(ex, "waitFor", "(I)I", &[pid as u32])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn file_observer_natives() {
    let (_dex, mut vm) = load();
    let cls = "Landroid/os/FileObserver$ObserverThread;";
    let thread = vm.alloc_object(cls).unwrap();
    let init = vm.call_instance(thread, "init", "()I", &[thread]).unwrap();
    let fd = match init {
        Outcome::ReturnInt(i) => i,
        other => panic!("init -> {other:?}"),
    };
    #[cfg(target_os = "linux")]
    assert!(fd >= 0, "inotify fd");
    #[cfg(not(target_os = "linux"))]
    assert_eq!(fd, -1, "no inotify off Linux");

    // Negative fds take the JNI's error/empty paths on every host:
    // startWatching keeps its -1, observe returns immediately,
    // stopWatching is a silent no-op.
    let path_h = vm.alloc_string("/tmp");
    assert_eq!(
        vm.call_instance(
            thread,
            "startWatching",
            "(ILjava/lang/String;I)I",
            &[thread, (-1i32) as u32, path_h, 0xFFF]
        )
        .unwrap(),
        Outcome::ReturnInt(-1)
    );
    assert_eq!(
        vm.call_instance(thread, "observe", "(I)V", &[thread, (-1i32) as u32])
            .unwrap(),
        Outcome::ReturnVoid
    );
    assert_eq!(
        vm.call_instance(
            thread,
            "stopWatching",
            "(II)V",
            &[thread, (-1i32) as u32, 1]
        )
        .unwrap(),
        Outcome::ReturnVoid
    );

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::io::FromRawFd;
        let wd = vm
            .call_instance(
                thread,
                "startWatching",
                "(ILjava/lang/String;I)I",
                &[thread, fd as u32, path_h, 0xFFF],
            )
            .unwrap();
        let wd = match wd {
            Outcome::ReturnInt(i) => i,
            other => panic!("startWatching -> {other:?}"),
        };
        assert!(wd >= 0, "watch descriptor");
        assert_eq!(
            vm.call_instance(
                thread,
                "stopWatching",
                "(II)V",
                &[thread, fd as u32, wd as u32]
            )
            .unwrap(),
            Outcome::ReturnVoid
        );
        drop(unsafe { std::fs::File::from_raw_fd(fd) });
    }
}

fn type_idx_st(dex: &DexFile, desc: &str) -> u16 {
    dex.types
        .iter()
        .position(|t| t == desc)
        .unwrap_or_else(|| panic!("no type {desc}")) as u16
}

fn ste_string(vm: &mut Vm, elem: u32, getter: &str) -> String {
    let out = vm
        .call_instance(elem, getter, "()Ljava/lang/String;", &[elem])
        .unwrap();
    expect_string(vm, out)
}

fn ste_line(vm: &mut Vm, elem: u32) -> i32 {
    match vm
        .call_instance(elem, "getLineNumber", "()I", &[elem])
        .unwrap()
    {
        Outcome::ReturnInt(n) => n,
        other => panic!("getLineNumber: {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn stack_trace_from_crafted_calls() {
    let (dex, mut vm) = load();
    let rex_type = type_idx_st(&dex, "Ljava/lang/RuntimeException;");
    let rex_init = method_idx(&dex, "Ljava/lang/RuntimeException;", "<init>", "()V");
    let tostring_idx = method_idx(
        &dex,
        "Landroid/graphics/Rect;",
        "toString",
        "()Ljava/lang/String;",
    );

    // Rect.toString: new RuntimeException, <init>, return it.
    let mut inner = vec![0x0022, rex_type];
    inner.extend(invoke35(0x70, rex_init, &[0]));
    inner.push(0x0011);
    let inner_code = CodeItem {
        registers_size: 2,
        ins_size: 1,
        outs_size: 1,
        tries_size: 0,
        debug_info_off: 0,
        insns: inner,
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: vec![(0, 42)],
        debug_file: None,
    };
    assert!(vm.register_code(
        "Landroid/graphics/Rect;",
        "toString",
        "()Ljava/lang/String;",
        inner_code
    ));

    // Rect.equals: invoke-static Rect.toString, return the result.
    let mut outer = invoke35(0x71, tostring_idx, &[0]);
    outer.extend([0x000a, 0x0011]);
    let outer_code = CodeItem {
        registers_size: 2,
        ins_size: 1,
        outs_size: 0,
        tries_size: 0,
        debug_info_off: 0,
        insns: outer,
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: vec![(0, 7)],
        debug_file: None,
    };
    assert!(vm.register_code(
        "Landroid/graphics/Rect;",
        "equals",
        "(Ljava/lang/Object;)Z",
        outer_code
    ));

    let outcome = vm
        .call_static_sig(
            "Landroid/graphics/Rect;",
            "equals",
            "(Ljava/lang/Object;)Z",
            &[0],
        )
        .unwrap();
    let exc = match outcome {
        Outcome::ReturnObject(h) => h,
        other => panic!("expected exception handle, got {other:?}"),
    };
    assert_eq!(vm.object_class(exc), Some("Ljava/lang/RuntimeException;"));

    let trace = vm
        .call_instance(
            exc,
            "getStackTrace",
            "()[Ljava/lang/StackTraceElement;",
            &[exc],
        )
        .unwrap();
    let trace_h = match trace {
        Outcome::ReturnObject(h) => h,
        other => panic!("getStackTrace: {other:?}"),
    };
    assert_eq!(vm.array_len(trace_h), Some(2));
    let e0 = vm.array_get_at(trace_h, 0).unwrap() as u32;
    let e1 = vm.array_get_at(trace_h, 1).unwrap() as u32;
    assert_eq!(
        ste_string(&mut vm, e0, "getClassName"),
        "android.graphics.Rect"
    );
    assert_eq!(ste_string(&mut vm, e0, "getMethodName"), "toString");
    assert_eq!(ste_string(&mut vm, e0, "getFileName"), "Rect.java");
    assert_eq!(ste_line(&mut vm, e0), 42);
    assert_eq!(
        ste_string(&mut vm, e1, "getClassName"),
        "android.graphics.Rect"
    );
    assert_eq!(ste_string(&mut vm, e1, "getMethodName"), "equals");
    assert_eq!(ste_line(&mut vm, e1), 7);

    vm.call_instance(exc, "printStackTrace", "()V", &[exc])
        .unwrap();
    let out = vm.output().to_string();
    assert!(out.contains("java.lang.RuntimeException"), "{out:?}");
    assert!(
        out.contains("\tat android.graphics.Rect.toString(Rect.java:42)"),
        "{out:?}"
    );
    assert!(
        out.contains("\tat android.graphics.Rect.equals(Rect.java:7)"),
        "{out:?}"
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn stack_trace_host_created_and_cause_chain() {
    let (_dex, mut vm) = load();

    // Host-created exception: <init> runs with no dex caller frames.
    let exc = vm.alloc_object("Ljava/lang/RuntimeException;").unwrap();
    vm.call_instance(exc, "<init>", "()V", &[exc]).unwrap();
    let trace = vm
        .call_instance(
            exc,
            "getStackTrace",
            "()[Ljava/lang/StackTraceElement;",
            &[exc],
        )
        .unwrap();
    let trace_h = match trace {
        Outcome::ReturnObject(h) => h,
        other => panic!("getStackTrace: {other:?}"),
    };
    assert_eq!(vm.array_len(trace_h), Some(0));

    // Cause chain: outer (String, Throwable) printed with "Caused by:".
    let inner = vm
        .alloc_object("Ljava/lang/IllegalStateException;")
        .unwrap();
    let boom = vm.alloc_string("boom");
    vm.call_instance(inner, "<init>", "(Ljava/lang/String;)V", &[inner, boom])
        .unwrap();
    let outer = vm.alloc_object("Ljava/lang/RuntimeException;").unwrap();
    let wrap = vm.alloc_string("wrap");
    vm.call_instance(
        outer,
        "<init>",
        "(Ljava/lang/String;Ljava/lang/Throwable;)V",
        &[outer, wrap, inner],
    )
    .unwrap();
    assert_eq!(
        vm.call_instance(outer, "getCause", "()Ljava/lang/Throwable;", &[outer])
            .unwrap(),
        Outcome::ReturnObject(inner)
    );
    let before = vm.output().len();
    vm.call_instance(outer, "printStackTrace", "()V", &[outer])
        .unwrap();
    let out = &vm.output()[before..];
    assert!(out.contains("java.lang.RuntimeException: wrap"), "{out:?}");
    assert!(
        out.contains("Caused by: java.lang.IllegalStateException: boom"),
        "{out:?}"
    );

    // fillInStackTrace recaptures (still no dex frames from host).
    vm.call_instance(exc, "fillInStackTrace", "()Ljava/lang/Throwable;", &[exc])
        .unwrap();
    let trace = vm
        .call_instance(
            exc,
            "getStackTrace",
            "()[Ljava/lang/StackTraceElement;",
            &[exc],
        )
        .unwrap();
    let trace_h = match trace {
        Outcome::ReturnObject(h) => h,
        other => panic!("getStackTrace: {other:?}"),
    };
    assert_eq!(vm.array_len(trace_h), Some(0));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn system_gc_runs_and_vm_still_works() {
    let (_dex, mut vm) = load();

    // Force GC via System.gc() — should not crash.
    vm.call_static_sig("Ljava/lang/System;", "gc", "()V", &[])
        .unwrap();

    // The VM should still work after GC: allocate and use a fresh object.
    let s = vm.alloc_object("Ljava/lang/StringBuilder;").unwrap();
    vm.call_instance(s, "<init>", "()V", &[s]).unwrap();
    let hello_h = vm.alloc_string("hello");
    vm.call_instance(
        s,
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        &[s, hello_h],
    )
    .unwrap();
    let out = vm
        .call_instance(s, "toString", "()Ljava/lang/String;", &[s])
        .unwrap();
    assert_eq!(
        vm.string_value(match out {
            Outcome::ReturnObject(h) => h,
            _ => panic!(),
        }),
        Some("hello")
    );

    // Repeated GC is safe.
    vm.call_static_sig("Ljava/lang/System;", "gc", "()V", &[])
        .unwrap();
    vm.call_static_sig("Ljava/lang/System;", "gc", "()V", &[])
        .unwrap();
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn system_gc_collects_unreachable_objects() {
    let (_dex, mut vm) = load();

    // Allocate many objects without keeping references (they die immediately).
    for _ in 0..500 {
        let o = vm.alloc_object("Ljava/lang/StringBuilder;").unwrap();
        vm.call_instance(o, "<init>", "()V", &[o]).unwrap();
        let _ = o;
    }

    // GC should not crash and the VM should still work.
    vm.call_static_sig("Ljava/lang/System;", "gc", "()V", &[])
        .unwrap();

    // A new object allocated after GC works fine.
    let s = vm.alloc_object("Ljava/lang/StringBuilder;").unwrap();
    vm.call_instance(s, "<init>", "()V", &[s]).unwrap();
    let after_h = vm.alloc_string("after-gc");
    vm.call_instance(
        s,
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        &[s, after_h],
    )
    .unwrap();
    let out = vm
        .call_instance(s, "toString", "()Ljava/lang/String;", &[s])
        .unwrap();
    assert_eq!(
        vm.string_value(match out {
            Outcome::ReturnObject(h) => h,
            _ => panic!(),
        }),
        Some("after-gc")
    );
}
