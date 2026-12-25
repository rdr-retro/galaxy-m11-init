use asteroid_vm::{Outcome, Vm, VmError};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn objects_require_non_null_else_and_check_index() {
    let mut vm = load();
    let a = vm.alloc_string("a");
    let b = vm.alloc_string("b");

    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "requireNonNullElse", &[a, 0])
            .unwrap(),
        Outcome::ReturnObject(a)
    );
    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "requireNonNullElse", &[0, b])
            .unwrap(),
        Outcome::ReturnObject(b)
    );
    assert!(matches!(
        vm.call_static("Ljava/util/Objects;", "requireNonNullElse", &[0, 0]),
        Err(VmError::NullPointer { .. })
    ));

    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "checkIndex", &[2, 5])
            .unwrap(),
        Outcome::ReturnInt(2)
    );
    assert!(matches!(
        vm.call_static("Ljava/util/Objects;", "checkIndex", &[5, 5]),
        Err(VmError::IndexOutOfBounds(_))
    ));
    assert!(matches!(
        vm.call_static("Ljava/util/Objects;", "checkIndex", &[u32::MAX, 5]),
        Err(VmError::IndexOutOfBounds(_))
    ));

    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "checkFromIndexSize", &[0, 5, 10])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert!(matches!(
        vm.call_static("Ljava/util/Objects;", "checkFromIndexSize", &[6, 5, 10]),
        Err(VmError::IndexOutOfBounds(_))
    ));
    assert!(matches!(
        vm.call_static("Ljava/util/Objects;", "checkFromIndexSize", &[0, 11, 10]),
        Err(VmError::IndexOutOfBounds(_))
    ));

    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "checkFromToIndex", &[2, 5, 10])
            .unwrap(),
        Outcome::ReturnInt(2)
    );
    assert!(matches!(
        vm.call_static("Ljava/util/Objects;", "checkFromToIndex", &[5, 2, 10]),
        Err(VmError::IndexOutOfBounds(_))
    ));
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn objects_hash_hashes_varargs_array() {
    let mut vm = load();
    let a = vm.alloc_string("a");
    let b = vm.alloc_string("b");
    let arr = vm.alloc_array("[Ljava/lang/Object;", 2).unwrap();
    vm.array_set_at(arr, 0, a as u64).unwrap();
    vm.array_set_at(arr, 1, b as u64).unwrap();

    let expected = vm
        .call_static("Ljava/util/Arrays;", "hashCode", &[arr])
        .unwrap();

    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "hash", &[arr])
            .unwrap(),
        expected
    );
    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "hash", &[0]).unwrap(),
        Outcome::ReturnInt(0)
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn objects_hash_code_matches_array_element_hash() {
    let mut vm = load();
    let a = vm.alloc_string("a");
    let arr = vm.alloc_array("[Ljava/lang/Object;", 1).unwrap();
    vm.array_set_at(arr, 0, a as u64).unwrap();
    let Outcome::ReturnInt(ah) = vm
        .call_static("Ljava/util/Arrays;", "hashCode", &[arr])
        .unwrap()
    else {
        panic!()
    };
    let Outcome::ReturnInt(oh) = vm
        .call_static("Ljava/util/Objects;", "hashCode", &[a])
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(
        ah,
        31i32.wrapping_add(oh),
        "Arrays.hashCode([x]) = 31 + Objects.hashCode(x)"
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn objects_equals_dispatches_to_equals() {
    let mut vm = load();
    let a = vm.alloc_string("a");
    let b = vm.alloc_string("a");
    let c = vm.alloc_string("b");
    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "equals", &[a, b])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "equals", &[a, c])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "equals", &[0, a])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_static("Ljava/util/Objects;", "equals", &[0, 0])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
}
