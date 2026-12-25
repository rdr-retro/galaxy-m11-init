use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn cmp(vm: &mut Vm, cls: &str, name: &str, a: i32, b: i32) -> i32 {
    match vm.call_static(cls, name, &[a as u32, b as u32]).unwrap() {
        Outcome::ReturnInt(v) => v,
        _ => panic!("{cls}.{name} must return B/S"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn byte_short_compare_uses_signed_order() {
    let mut vm = load();
    assert_eq!(cmp(&mut vm, "Ljava/lang/Byte;", "compare", -1, 0), -1);
    assert_eq!(cmp(&mut vm, "Ljava/lang/Byte;", "compare", 0, -1), 1);
    assert_eq!(cmp(&mut vm, "Ljava/lang/Byte;", "compare", 5, 5), 0);
    assert_eq!(cmp(&mut vm, "Ljava/lang/Byte;", "compare", 127, -128), 1);
    assert_eq!(cmp(&mut vm, "Ljava/lang/Byte;", "compare", -128, 127), -1);

    assert_eq!(
        cmp(&mut vm, "Ljava/lang/Short;", "compare", -32768, 32767),
        -1
    );
    assert_eq!(
        cmp(&mut vm, "Ljava/lang/Short;", "compare", 32767, -32768),
        1
    );
    assert_eq!(cmp(&mut vm, "Ljava/lang/Short;", "compare", -7, -7), 0);
    assert_eq!(cmp(&mut vm, "Ljava/lang/Short;", "compare", -1, 0), -1);
}
