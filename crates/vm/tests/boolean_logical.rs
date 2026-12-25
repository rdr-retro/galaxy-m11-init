use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn call(vm: &mut Vm, name: &str, a: bool, b: bool) -> bool {
    match vm
        .call_static("Ljava/lang/Boolean;", name, &[a as u32, b as u32])
        .unwrap()
    {
        Outcome::ReturnInt(v) => v != 0,
        _ => panic!("Boolean.{name} must return Z"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn boolean_logical_ops() {
    let mut vm = load();
    assert!(call(&mut vm, "logicalAnd", true, true));
    assert!(!call(&mut vm, "logicalAnd", true, false));
    assert!(!call(&mut vm, "logicalAnd", false, true));
    assert!(!call(&mut vm, "logicalAnd", false, false));

    assert!(call(&mut vm, "logicalOr", true, true));
    assert!(call(&mut vm, "logicalOr", true, false));
    assert!(call(&mut vm, "logicalOr", false, true));
    assert!(!call(&mut vm, "logicalOr", false, false));

    assert!(!call(&mut vm, "logicalXor", true, true));
    assert!(call(&mut vm, "logicalXor", true, false));
    assert!(call(&mut vm, "logicalXor", false, true));
    assert!(!call(&mut vm, "logicalXor", false, false));
}
