use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn obj_array(vm: &mut Vm, vals: &[u32]) -> u32 {
    let h = vm.alloc_array("[Ljava/lang/Object;", vals.len()).unwrap();
    for (i, v) in vals.iter().enumerate() {
        vm.array_set_at(h, i, *v as u64).unwrap();
    }
    h
}

fn formatted(vm: &mut Vm, fmt: &str, args: &[u32]) -> String {
    let s = vm.alloc_string(fmt);
    let arr = obj_array(vm, args);
    match vm
        .call_instance(
            s,
            "formatted",
            "(Ljava/lang/Object;)Ljava/lang/String;",
            &[s, arr],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("formatted returned {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_formatted_matches_static_format() {
    let mut vm = load();
    let a = vm.alloc_string("a");
    let b = vm.alloc_string("b");

    assert_eq!(formatted(&mut vm, "%s/%s", &[a, b]), "a/b");
    assert_eq!(formatted(&mut vm, "%1$s-%2$s", &[a, b]), "a-b");

    let i = match vm
        .call_static("Ljava/lang/Integer;", "valueOf", &[42u32])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        _ => panic!("Integer.valueOf"),
    };
    let x = vm.alloc_string("x");
    assert_eq!(formatted(&mut vm, "%d:%s", &[i, x]), "42:x");

    assert_eq!(formatted(&mut vm, "%s!", &[0]), "null!");
    assert_eq!(formatted(&mut vm, "plain", &[]), "plain");
}
