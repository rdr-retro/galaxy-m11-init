use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn static_call(vm: &mut Vm, class: &str, name: &str, sig: &str, args: &[u32]) -> Outcome {
    vm.call_static_sig(class, name, sig, args)
        .unwrap_or_else(|e| panic!("{class}.{name}{sig}: {e:?}"))
}

fn int_result(vm: &mut Vm, class: &str, name: &str, sig: &str, args: &[u32]) -> i32 {
    match static_call(vm, class, name, sig, args) {
        Outcome::ReturnInt(v) => v,
        other => panic!("{class}.{name} must return I, got {other:?}"),
    }
}

fn wide_result(vm: &mut Vm, class: &str, name: &str, sig: &str, args: &[u32]) -> i64 {
    match static_call(vm, class, name, sig, args) {
        Outcome::ReturnWide(v) => v,
        other => panic!("{class}.{name} must return J, got {other:?}"),
    }
}

fn inst_int_result(vm: &mut Vm, obj: u32, name: &str, sig: &str, args: &[u32]) -> i32 {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push(obj);
    full.extend_from_slice(args);
    match vm.call_instance(obj, name, sig, &full).unwrap() {
        Outcome::ReturnInt(v) => v,
        other => panic!("{name} must return I, got {other:?}"),
    }
}

fn obj_result(vm: &mut Vm, class: &str, name: &str, sig: &str, args: &[u32]) -> u32 {
    match static_call(vm, class, name, sig, args) {
        Outcome::ReturnObject(h) => h,
        other => panic!("{class}.{name} must return Object, got {other:?}"),
    }
}

fn new_instance(vm: &mut Vm, class: &str) -> u32 {
    let h = vm.alloc_object(class).unwrap();
    vm.call_instance(h, "<init>", "()V", &[h]).unwrap();
    h
}

fn str_value(vm: &mut Vm, handle: u32) -> String {
    vm.string_value(handle).unwrap().to_string()
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn libcore_math_and_wrappers() {
    let mut vm = load();
    assert_eq!(
        int_result(&mut vm, "Ljava/lang/Math;", "abs", "(I)I", &[0xFFFFFFFB]),
        5
    );
    assert_eq!(
        int_result(&mut vm, "Ljava/lang/Math;", "max", "(II)I", &[3, 7]),
        7
    );
    // Math.abs(-10i64) == 10; wide arg spans two u32 slots (low, high).
    assert_eq!(
        wide_result(
            &mut vm,
            "Ljava/lang/Math;",
            "abs",
            "(J)J",
            &[0xFFFFFFF6, 0xFFFFFFFF]
        ),
        10
    );
    let i = obj_result(
        &mut vm,
        "Ljava/lang/Integer;",
        "valueOf",
        "(I)Ljava/lang/Integer;",
        &[42],
    );
    assert_eq!(inst_int_result(&mut vm, i, "intValue", "()I", &[]), 42);
    let s = obj_result(
        &mut vm,
        "Ljava/lang/Integer;",
        "toString",
        "(I)Ljava/lang/String;",
        &[255],
    );
    assert_eq!(str_value(&mut vm, s), "255");
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn libcore_string_and_arraylist() {
    let mut vm = load();
    let hello = vm.alloc_string("hello");
    let world = vm.alloc_string(" world");
    let cat = obj_result(
        &mut vm,
        "Ljava/lang/String;",
        "concat",
        "(Ljava/lang/String;)Ljava/lang/String;",
        &[hello, world],
    );
    assert_eq!(str_value(&mut vm, cat), "hello world");
    let list = new_instance(&mut vm, "Ljava/util/ArrayList;");
    let _ = inst_int_result(&mut vm, list, "add", "(Ljava/lang/Object;)Z", &[hello]);
    let size = int_result(&mut vm, "Ljava/util/ArrayList;", "size", "()I", &[list]);
    assert_eq!(size, 1);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn libcore_hashmap_and_system() {
    let mut vm = load();
    let map = new_instance(&mut vm, "Ljava/util/HashMap;");
    let key = vm.alloc_string("k");
    let val = vm.alloc_string("v");
    let _ = obj_result(
        &mut vm,
        "Ljava/util/HashMap;",
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        &[map, key, val],
    );
    let got = obj_result(
        &mut vm,
        "Ljava/util/HashMap;",
        "get",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[map, key],
    );
    assert_eq!(str_value(&mut vm, got), "v");
    let _ms = wide_result(
        &mut vm,
        "Ljava/lang/System;",
        "currentTimeMillis",
        "()J",
        &[],
    );
    assert!(_ms > 0);
    let rt = obj_result(
        &mut vm,
        "Ljava/lang/Runtime;",
        "getRuntime",
        "()Ljava/lang/Runtime;",
        &[],
    );
    let mem = wide_result(&mut vm, "Ljava/lang/Runtime;", "freeMemory", "()J", &[rt]);
    assert!(mem >= 0);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn libcore_arrays_and_time() {
    let mut vm = load();
    let d = obj_result(
        &mut vm,
        "Ljava/time/LocalDate;",
        "of",
        "(III)Ljava/time/LocalDate;",
        &[2026, 12, 17],
    );
    let s = obj_result(
        &mut vm,
        "Ljava/time/LocalDate;",
        "toString",
        "()Ljava/lang/String;",
        &[d],
    );
    assert_eq!(str_value(&mut vm, s), "2026-12-17");
}
