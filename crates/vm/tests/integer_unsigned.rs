use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn cmp_int(vm: &mut Vm, a: i32, b: i32) -> i32 {
    match vm
        .call_static(
            "Ljava/lang/Integer;",
            "compareUnsigned",
            &[a as u32, b as u32],
        )
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        _ => panic!("Integer.compareUnsigned must return I"),
    }
}

fn cmp_long(vm: &mut Vm, a: i64, b: i64) -> i32 {
    match vm
        .call_static(
            "Ljava/lang/Long;",
            "compareUnsigned",
            &[a as u32, (a >> 32) as u32, b as u32, (b >> 32) as u32],
        )
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        _ => panic!("Long.compareUnsigned must return I"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn integer_long_compare_unsigned_uses_unsigned_order() {
    let mut vm = load();
    assert_eq!(cmp_int(&mut vm, -1, 0), 1);
    assert_eq!(cmp_int(&mut vm, 0, -1), -1);
    assert_eq!(cmp_int(&mut vm, -1, -1), 0);
    assert_eq!(cmp_int(&mut vm, i32::MIN, i32::MAX), 1);
    assert_eq!(cmp_int(&mut vm, i32::MAX, i32::MIN), -1);

    assert_eq!(cmp_long(&mut vm, -1, 0), 1);
    assert_eq!(cmp_long(&mut vm, 0, -1), -1);
    assert_eq!(cmp_long(&mut vm, -1, -1), 0);
    assert_eq!(cmp_long(&mut vm, i64::MIN, i64::MAX), 1);
    assert_eq!(cmp_long(&mut vm, i64::MAX, i64::MIN), -1);
}
