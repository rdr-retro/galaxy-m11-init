use asteroid_vm::{Outcome, Vm, VmError};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn call1(vm: &mut Vm, recv: u32, arg: i32, name: &str, sig: &str) -> Result<Outcome, VmError> {
    vm.call_instance(recv, name, sig, &[recv, arg as u32])
}

fn call2(
    vm: &mut Vm,
    recv: u32,
    a1: i32,
    a2: i32,
    name: &str,
    sig: &str,
) -> Result<Outcome, VmError> {
    vm.call_instance(recv, name, sig, &[recv, a1 as u32, a2 as u32])
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_code_point_methods() {
    let mut vm = load();
    let s = vm.alloc_string("a\u{1F600}b");

    assert_eq!(
        call1(&mut vm, s, 0, "codePointAt", "(I)I").unwrap(),
        Outcome::ReturnInt('a' as i32)
    );
    assert_eq!(
        call1(&mut vm, s, 1, "codePointAt", "(I)I").unwrap(),
        Outcome::ReturnInt(0x1F600)
    );
    assert_eq!(
        call1(&mut vm, s, 2, "codePointAt", "(I)I").unwrap(),
        Outcome::ReturnInt('b' as i32)
    );

    assert_eq!(
        call1(&mut vm, s, 1, "codePointBefore", "(I)I").unwrap(),
        Outcome::ReturnInt('a' as i32)
    );
    assert_eq!(
        call1(&mut vm, s, 2, "codePointBefore", "(I)I").unwrap(),
        Outcome::ReturnInt(0x1F600)
    );
    assert_eq!(
        call1(&mut vm, s, 3, "codePointBefore", "(I)I").unwrap(),
        Outcome::ReturnInt('b' as i32)
    );

    assert_eq!(
        call2(&mut vm, s, 0, 3, "codePointCount", "(II)I").unwrap(),
        Outcome::ReturnInt(3)
    );
    assert_eq!(
        call2(&mut vm, s, 1, 2, "codePointCount", "(II)I").unwrap(),
        Outcome::ReturnInt(1)
    );

    assert_eq!(
        call2(&mut vm, s, 0, 2, "offsetByCodePoints", "(II)I").unwrap(),
        Outcome::ReturnInt(2)
    );
    assert_eq!(
        call2(&mut vm, s, 2, 1, "offsetByCodePoints", "(II)I").unwrap(),
        Outcome::ReturnInt(3)
    );
    assert_eq!(
        call2(&mut vm, s, 3, 0, "offsetByCodePoints", "(II)I").unwrap(),
        Outcome::ReturnInt(3)
    );

    let a = vm.alloc_string("abc");
    assert_eq!(
        call1(&mut vm, a, 1, "codePointAt", "(I)I").unwrap(),
        Outcome::ReturnInt('b' as i32)
    );
    assert_eq!(
        call2(&mut vm, a, 0, 3, "codePointCount", "(II)I").unwrap(),
        Outcome::ReturnInt(3)
    );
    assert_eq!(
        call2(&mut vm, a, 1, 2, "offsetByCodePoints", "(II)I").unwrap(),
        Outcome::ReturnInt(3)
    );

    assert!(call1(&mut vm, s, 3, "codePointAt", "(I)I").is_err());
    assert!(call1(&mut vm, s, 4, "codePointAt", "(I)I").is_err());
    assert!(call1(&mut vm, s, 0, "codePointBefore", "(I)I").is_err());
    assert!(call2(&mut vm, s, 2, 1, "codePointCount", "(II)I").is_err());
    assert!(call2(&mut vm, s, 0, 4, "codePointCount", "(II)I").is_err());
    assert!(call2(&mut vm, s, 0, 4, "offsetByCodePoints", "(II)I").is_err());
}
