use asteroid_vm::{Outcome, Vm, VmError};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn char_array(vm: &mut Vm, units: &[u32]) -> u32 {
    let a = vm.alloc_array("[C", units.len()).unwrap();
    for (i, u) in units.iter().enumerate() {
        vm.array_set_at(a, i, *u as u64).unwrap();
    }
    a
}

fn cp(vm: &mut Vm, name: &str, sig: &str, args: &[u32]) -> i32 {
    match vm
        .call_static_sig("Ljava/lang/Character;", name, sig, args)
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        other => panic!("Character.{name}{sig} must return I, got {other:?}"),
    }
}

fn oob(vm: &mut Vm, name: &str, sig: &str, args: &[u32]) -> (i32, usize) {
    match vm.call_static_sig("Ljava/lang/Character;", name, sig, args) {
        Err(VmError::ArrayIndexOutOfBounds { index, len, .. }) => (index, len),
        other => panic!("Character.{name}{sig} should throw AIOOBE, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn character_code_point_at_array() {
    let mut vm = load();
    let units = [0x0061, 0xD83D, 0xDE00, 0x0062]; // "a\u{1F600}b"
    let a = char_array(&mut vm, &units);

    assert_eq!(cp(&mut vm, "codePointAt", "([CI)I", &[a, 0]), 0x0061);
    assert_eq!(cp(&mut vm, "codePointAt", "([CI)I", &[a, 1]), 0x1F600);
    assert_eq!(cp(&mut vm, "codePointAt", "([CI)I", &[a, 3]), 0x0062);
    // Lone low surrogate is returned as a single code unit.
    assert_eq!(cp(&mut vm, "codePointAt", "([CI)I", &[a, 2]), 0xDE00);
    // end bounds the scan: [1, 2) cannot pair.
    assert_eq!(cp(&mut vm, "codePointAt", "([CII)I", &[a, 1, 2]), 0xD83D);
    assert_eq!(cp(&mut vm, "codePointAt", "([CII)I", &[a, 1, 4]), 0x1F600);
    assert_eq!(cp(&mut vm, "codePointAt", "([CII)I", &[a, 2, 4]), 0xDE00);

    assert_eq!(oob(&mut vm, "codePointAt", "([CI)I", &[a, 4]), (4, 4));
    assert_eq!(oob(&mut vm, "codePointAt", "([CII)I", &[a, 0, 5]), (0, 4));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn character_code_point_before_array() {
    let mut vm = load();
    let units = [0x0061, 0xD83D, 0xDE00, 0x0062];
    let a = char_array(&mut vm, &units);

    assert_eq!(cp(&mut vm, "codePointBefore", "([CI)I", &[a, 1]), 0x0061);
    // Index 2 points at the low surrogate, so Java returns the high unit.
    assert_eq!(cp(&mut vm, "codePointBefore", "([CI)I", &[a, 2]), 0xD83D);
    assert_eq!(cp(&mut vm, "codePointBefore", "([CI)I", &[a, 3]), 0x1F600);
    assert_eq!(cp(&mut vm, "codePointBefore", "([CI)I", &[a, 4]), 0x0062);

    // start excludes the surrogate: [3, start=2) cannot pair across it.
    assert_eq!(
        cp(&mut vm, "codePointBefore", "([CII)I", &[a, 3, 2]),
        0xDE00
    );
    assert_eq!(
        cp(&mut vm, "codePointBefore", "([CII)I", &[a, 3, 0]),
        0x1F600
    );
    assert_eq!(
        cp(&mut vm, "codePointBefore", "([CII)I", &[a, 4, 1]),
        0x0062
    );

    assert_eq!(oob(&mut vm, "codePointBefore", "([CI)I", &[a, 0]), (0, 4));
    assert_eq!(oob(&mut vm, "codePointBefore", "([CI)I", &[a, 5]), (5, 4));
    assert_eq!(
        oob(&mut vm, "codePointBefore", "([CII)I", &[a, 3, 4]),
        (3, 4)
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn character_code_point_count_array() {
    let mut vm = load();
    let units = [0x0061, 0xD83D, 0xDE00, 0x0062];
    let a = char_array(&mut vm, &units);

    assert_eq!(cp(&mut vm, "codePointCount", "([CII)I", &[a, 0, 4]), 3);
    assert_eq!(cp(&mut vm, "codePointCount", "([CII)I", &[a, 1, 2]), 1);
    assert_eq!(cp(&mut vm, "codePointCount", "([CII)I", &[a, 2, 2]), 2);
    assert_eq!(cp(&mut vm, "codePointCount", "([CII)I", &[a, 4, 0]), 0);

    assert_eq!(
        oob(&mut vm, "codePointCount", "([CII)I", &[a, 2, 3]),
        (2, 4)
    );
    assert_eq!(
        oob(&mut vm, "codePointCount", "([CII)I", &[a, 5, 0]),
        (5, 4)
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn character_offset_by_code_points_array() {
    let mut vm = load();
    let units = [0x0061, 0xD83D, 0xDE00, 0x0062];
    let a = char_array(&mut vm, &units);

    assert_eq!(cp(&mut vm, "offsetByCodePoints", "([CII)I", &[a, 0, 2]), 3);
    assert_eq!(
        cp(
            &mut vm,
            "offsetByCodePoints",
            "([CII)I",
            &[a, 3, (-1i32) as u32]
        ),
        1
    );
    assert_eq!(
        cp(
            &mut vm,
            "offsetByCodePoints",
            "([CII)I",
            &[a, 4, (-1i32) as u32]
        ),
        3
    );
    assert_eq!(
        cp(
            &mut vm,
            "offsetByCodePoints",
            "([CII)I",
            &[a, 4, (-2i32) as u32]
        ),
        1
    );
    assert_eq!(
        cp(
            &mut vm,
            "offsetByCodePoints",
            "([CII)I",
            &[a, 4, (-3i32) as u32]
        ),
        0
    );

    assert_eq!(
        oob(&mut vm, "offsetByCodePoints", "([CII)I", &[a, 0, 5]),
        (4, 4)
    );
    assert_eq!(
        oob(
            &mut vm,
            "offsetByCodePoints",
            "([CII)I",
            &[a, 4, (-5i32) as u32]
        ),
        (0, 4)
    );
    assert_eq!(
        oob(&mut vm, "offsetByCodePoints", "([CII)I", &[a, 5, 0]),
        (5, 4)
    );
}
