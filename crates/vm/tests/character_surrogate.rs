use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn call_i(vm: &mut Vm, name: &str, args: &[u32]) -> i32 {
    match vm.call_static("Ljava/lang/Character;", name, args).unwrap() {
        Outcome::ReturnInt(v) => v,
        _ => panic!("Character.{name} must return I"),
    }
}

fn call_z(vm: &mut Vm, name: &str, args: &[u32]) -> bool {
    match vm.call_static("Ljava/lang/Character;", name, args).unwrap() {
        Outcome::ReturnInt(v) => v != 0,
        _ => panic!("Character.{name} must return Z"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn character_surrogate_helpers() {
    let mut vm = load();
    assert_eq!(call_i(&mut vm, "highSurrogate", &[0x1F600]), 0xD83D);
    assert_eq!(call_i(&mut vm, "lowSurrogate", &[0x1F600]), 0xDE00);
    assert_eq!(call_i(&mut vm, "highSurrogate", &[0x10000]), 0xD800);
    assert_eq!(call_i(&mut vm, "lowSurrogate", &[0x10000]), 0xDC00);
    assert_eq!(call_i(&mut vm, "highSurrogate", &[0x10FFFF]), 0xDBFF);
    assert_eq!(call_i(&mut vm, "lowSurrogate", &[0x10FFFF]), 0xDFFF);

    assert!(call_z(&mut vm, "isSurrogate", &[0xD800]));
    assert!(call_z(&mut vm, "isSurrogate", &[0xDBFF]));
    assert!(call_z(&mut vm, "isSurrogate", &[0xDC00]));
    assert!(call_z(&mut vm, "isSurrogate", &[0xDFFF]));
    assert!(!call_z(&mut vm, "isSurrogate", &[0xD7FF]));
    assert!(!call_z(&mut vm, "isSurrogate", &[0xE000]));

    assert!(call_z(&mut vm, "isSurrogatePair", &[0xD83D, 0xDE00]));
    assert!(call_z(&mut vm, "isSurrogatePair", &[0xD800, 0xDC00]));
    assert!(!call_z(&mut vm, "isSurrogatePair", &[0xD83D, 0x0041]));
    assert!(!call_z(&mut vm, "isSurrogatePair", &[0x0041, 0xDE00]));

    assert!(call_z(&mut vm, "isHighSurrogate", &[0xD800]));
    assert!(call_z(&mut vm, "isHighSurrogate", &[0xDBFF]));
    assert!(!call_z(&mut vm, "isHighSurrogate", &[0xDC00]));
    assert!(call_z(&mut vm, "isLowSurrogate", &[0xDC00]));
    assert!(call_z(&mut vm, "isLowSurrogate", &[0xDFFF]));
    assert!(!call_z(&mut vm, "isLowSurrogate", &[0xD800]));
    assert!(call_z(&mut vm, "isSupplementaryCodePoint", &[0x10000]));
    assert!(call_z(&mut vm, "isSupplementaryCodePoint", &[0x1F600]));
    assert!(!call_z(&mut vm, "isSupplementaryCodePoint", &[0xD800]));
    assert!(!call_z(&mut vm, "isSupplementaryCodePoint", &[0x110000]));

    assert!(vm
        .call_static("Ljava/lang/Character;", "highSurrogate", &[0x110000])
        .is_err());
    assert!(vm
        .call_static("Ljava/lang/Character;", "lowSurrogate", &[0xFFFF])
        .is_err());
}
