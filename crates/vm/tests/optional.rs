use asteroid_vm::{Outcome, Vm, VmError};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn of(vm: &mut Vm, value: u32) -> u32 {
    match vm
        .call_static_sig(
            "Ljava/util/Optional;",
            "of",
            "(Ljava/lang/Object;)Ljava/util/Optional;",
            &[value],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("Optional.of must return Optional, got {other:?}"),
    }
}

fn of_nullable(vm: &mut Vm, value: u32) -> u32 {
    match vm
        .call_static_sig(
            "Ljava/util/Optional;",
            "ofNullable",
            "(Ljava/lang/Object;)Ljava/util/Optional;",
            &[value],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("Optional.ofNullable must return Optional, got {other:?}"),
    }
}

fn empty(vm: &mut Vm) -> u32 {
    match vm
        .call_static_sig(
            "Ljava/util/Optional;",
            "empty",
            "()Ljava/util/Optional;",
            &[],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("Optional.empty must return Optional, got {other:?}"),
    }
}

fn call(vm: &mut Vm, o: u32, name: &str, sig: &str, args: &[u32]) -> Outcome {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push(o);
    full.extend_from_slice(args);
    vm.call_instance(o, name, sig, &full)
        .unwrap_or_else(|e| panic!("Optional.{name}{sig}: {e:?}"))
}

fn get(vm: &mut Vm, o: u32) -> u32 {
    match call(vm, o, "get", "()Ljava/lang/Object;", &[]) {
        Outcome::ReturnObject(h) => h,
        other => panic!("Optional.get must return Object, got {other:?}"),
    }
}

fn bool_call(vm: &mut Vm, o: u32, name: &str) -> bool {
    match call(vm, o, name, "()Z", &[]) {
        Outcome::ReturnInt(v) => v != 0,
        other => panic!("Optional.{name} must return Z, got {other:?}"),
    }
}

fn int_call(vm: &mut Vm, o: u32, name: &str) -> i32 {
    match call(vm, o, name, "()I", &[]) {
        Outcome::ReturnInt(v) => v,
        other => panic!("Optional.{name} must return I, got {other:?}"),
    }
}

fn str_call(vm: &mut Vm, o: u32) -> String {
    match call(vm, o, "toString", "()Ljava/lang/String;", &[]) {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("Optional.toString must return String, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn optional_of_get_and_state() {
    let mut vm = load();
    let a = vm.alloc_string("x");
    let o = of(&mut vm, a);

    assert_eq!(get(&mut vm, o), a);
    assert!(bool_call(&mut vm, o, "isPresent"));
    assert!(!bool_call(&mut vm, o, "isEmpty"));
    assert_eq!(str_call(&mut vm, o), "Optional[x]");
    let expected = match vm.call_instance(a, "hashCode", "()I", &[a]) {
        Ok(Outcome::ReturnInt(v)) => v,
        other => panic!("String.hashCode: {other:?}"),
    };
    assert_eq!(int_call(&mut vm, o, "hashCode"), expected);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn optional_empty_and_of_nullable() {
    let mut vm = load();
    let e = empty(&mut vm);
    assert!(!bool_call(&mut vm, e, "isPresent"));
    assert!(bool_call(&mut vm, e, "isEmpty"));
    assert_eq!(str_call(&mut vm, e), "Optional.empty");
    assert_eq!(int_call(&mut vm, e, "hashCode"), 0);
    let get_args = vec![e];
    assert!(matches!(
        vm.call_instance(e, "get", "()Ljava/lang/Object;", &get_args),
        Err(VmError::NoSuchElement)
    ));

    let none = of_nullable(&mut vm, 0);
    assert!(!bool_call(&mut vm, none, "isPresent"));
    assert!(bool_call(&mut vm, none, "isEmpty"));
    assert_eq!(str_call(&mut vm, none), "Optional.empty");
    assert_eq!(int_call(&mut vm, none, "hashCode"), 0);

    let a = vm.alloc_string("y");
    let some = of_nullable(&mut vm, a);
    assert!(bool_call(&mut vm, some, "isPresent"));
    assert!(!bool_call(&mut vm, some, "isEmpty"));
    assert_eq!(get(&mut vm, some), a);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn optional_or_else() {
    let mut vm = load();
    let a = vm.alloc_string("x");
    let b = vm.alloc_string("y");
    let some = of(&mut vm, a);
    let none = empty(&mut vm);

    match call(
        &mut vm,
        some,
        "orElse",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[b],
    ) {
        Outcome::ReturnObject(h) => assert_eq!(h, a),
        other => panic!("orElse must return the present value, got {other:?}"),
    }
    match call(
        &mut vm,
        none,
        "orElse",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[b],
    ) {
        Outcome::ReturnObject(h) => assert_eq!(h, b),
        other => panic!("orElse must return the fallback, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn optional_equals_hashcode() {
    let mut vm = load();
    let a = vm.alloc_string("x");
    let b = vm.alloc_string("y");
    let ox = of(&mut vm, a);
    let oy = of(&mut vm, b);
    let ex = empty(&mut vm);

    assert_eq!(
        call(&mut vm, ox, "equals", "(Ljava/lang/Object;)Z", &[ox]),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        call(&mut vm, ox, "equals", "(Ljava/lang/Object;)Z", &[oy]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        call(&mut vm, ox, "equals", "(Ljava/lang/Object;)Z", &[a]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        call(&mut vm, ex, "equals", "(Ljava/lang/Object;)Z", &[ex]),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        call(&mut vm, ox, "equals", "(Ljava/lang/Object;)Z", &[0]),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        call(&mut vm, ex, "equals", "(Ljava/lang/Object;)Z", &[0]),
        Outcome::ReturnInt(0)
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn optional_tostring_and_null_rejection() {
    let mut vm = load();
    let a = vm.alloc_string("x");
    let o = of(&mut vm, a);
    assert_eq!(str_call(&mut vm, o), "Optional[x]");

    let sb = vm.alloc_object("Ljava/lang/StringBuilder;").unwrap();
    vm.call_instance(sb, "<init>", "()V", &[sb]).unwrap();
    vm.call_instance(
        sb,
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        &[sb, a],
    )
    .unwrap();
    let osb = of(&mut vm, sb);
    assert_eq!(str_call(&mut vm, osb), "Optional[x]");

    assert!(matches!(
        vm.call_static_sig(
            "Ljava/util/Optional;",
            "of",
            "(Ljava/lang/Object;)Ljava/util/Optional;",
            &[0],
        ),
        Err(VmError::NullPointer { .. })
    ));
}
