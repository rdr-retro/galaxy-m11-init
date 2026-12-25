use asteroid_vm::{Outcome, Vm, VmError};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn join(vm: &mut Vm, delim: &str, elements: &[u32]) -> String {
    let d = vm.alloc_string(delim);
    let arr = vm
        .alloc_array("[Ljava/lang/CharSequence;", elements.len())
        .unwrap();
    for (i, e) in elements.iter().enumerate() {
        vm.array_set_at(arr, i, *e as u64).unwrap();
    }
    match vm
        .call_static_sig(
            "Ljava/lang/String;",
            "join",
            "(Ljava/lang/CharSequence;[Ljava/lang/CharSequence;)Ljava/lang/String;",
            &[d, arr],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("String.join varargs must return String, got {other:?}"),
    }
}

fn join_iterable(vm: &mut Vm, delim: &str, elements: &[u32]) -> String {
    let d = vm.alloc_string(delim);
    let list = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
    vm.call_instance(list, "<init>", "()V", &[list]).unwrap();
    for e in elements {
        vm.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, *e])
            .unwrap();
    }
    match vm
        .call_static_sig(
            "Ljava/lang/String;",
            "join",
            "(Ljava/lang/CharSequence;Ljava/lang/Iterable;)Ljava/lang/String;",
            &[d, list],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("String.join iterable must return String, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_join_varargs() {
    let mut vm = load();
    let a = vm.alloc_string("a");
    let b = vm.alloc_string("b");
    let c = vm.alloc_string("c");

    assert_eq!(join(&mut vm, ",", &[a, b, c]), "a,b,c");
    assert_eq!(join(&mut vm, "", &[a, b]), "ab");
    assert_eq!(join(&mut vm, " - ", &[a, b]), "a - b");
    assert_eq!(join(&mut vm, ",", &[a]), "a");
    assert_eq!(join(&mut vm, ",", &[]), "");
    assert_eq!(join(&mut vm, ",", &[a, 0, c]), "a,null,c");
    assert_eq!(join(&mut vm, "", &[]), "");

    // Non-String CharSequences are appended by content.
    let sb = vm.alloc_object("Ljava/lang/StringBuilder;").unwrap();
    vm.call_instance(sb, "<init>", "()V", &[sb]).unwrap();
    vm.call_instance(
        sb,
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        &[sb, a],
    )
    .unwrap();
    vm.call_instance(
        sb,
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
        &[sb, b],
    )
    .unwrap();
    assert_eq!(join(&mut vm, "-", &[sb, c]), "ab-c");
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_join_iterable() {
    let mut vm = load();
    let a = vm.alloc_string("a");
    let b = vm.alloc_string("b");
    let c = vm.alloc_string("c");

    assert_eq!(join_iterable(&mut vm, ",", &[a, b, c]), "a,b,c");
    assert_eq!(join_iterable(&mut vm, "", &[a, b]), "ab");
    assert_eq!(join_iterable(&mut vm, ",", &[a]), "a");
    assert_eq!(join_iterable(&mut vm, ",", &[]), "");
    assert_eq!(join_iterable(&mut vm, ",", &[a, 0, c]), "a,null,c");

    // Iterable and varargs overloads agree.
    assert_eq!(
        join_iterable(&mut vm, "-", &[a, b, c]),
        join(&mut vm, "-", &[a, b, c])
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_join_nulls() {
    let mut vm = load();
    let a = vm.alloc_string("a");
    let d = vm.alloc_string(",");

    let one = vm.alloc_array("[Ljava/lang/CharSequence;", 1).unwrap();
    assert!(matches!(
        vm.call_static_sig(
            "Ljava/lang/String;",
            "join",
            "(Ljava/lang/CharSequence;[Ljava/lang/CharSequence;)Ljava/lang/String;",
            &[0, one],
        ),
        Err(VmError::NullPointer { .. })
    ));
    assert!(matches!(
        vm.call_static_sig(
            "Ljava/lang/String;",
            "join",
            "(Ljava/lang/CharSequence;Ljava/lang/Iterable;)Ljava/lang/String;",
            &[d, 0],
        ),
        Err(VmError::NullPointer { .. })
    ));
    assert_eq!(join(&mut vm, ",", &[a]), "a");
}
