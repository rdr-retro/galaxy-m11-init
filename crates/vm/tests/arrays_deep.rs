use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn arrays_deep_hash_code_is_recursive() {
    let mut vm = load();
    let a = vm.alloc_string("a");
    let b = vm.alloc_string("b");
    let ia = vm.alloc_array("[I", 3).unwrap();
    for (i, v) in [1u64, 2, 3].iter().enumerate() {
        vm.array_set_at(ia, i, *v).unwrap();
    }
    let nested = vm.alloc_array("[Ljava/lang/Object;", 2).unwrap();
    vm.array_set_at(nested, 0, a as u64).unwrap();
    vm.array_set_at(nested, 1, ia as u64).unwrap();
    let outer = vm.alloc_array("[Ljava/lang/Object;", 2).unwrap();
    vm.array_set_at(outer, 0, nested as u64).unwrap();
    vm.array_set_at(outer, 1, b as u64).unwrap();

    let Outcome::ReturnInt(oha) = vm
        .call_static("Ljava/util/Objects;", "hashCode", &[a])
        .unwrap()
    else {
        panic!("hashCode a")
    };
    let Outcome::ReturnInt(ih) = vm
        .call_static("Ljava/util/Arrays;", "hashCode", &[ia])
        .unwrap()
    else {
        panic!("hashCode ia")
    };
    let Outcome::ReturnInt(ohb) = vm
        .call_static("Ljava/util/Objects;", "hashCode", &[b])
        .unwrap()
    else {
        panic!("hashCode b")
    };

    let nested_expected = 31i32.wrapping_add(oha).wrapping_mul(31).wrapping_add(ih);
    let expected = 31i32
        .wrapping_add(nested_expected)
        .wrapping_mul(31)
        .wrapping_add(ohb);

    assert_eq!(
        vm.call_static("Ljava/util/Arrays;", "deepHashCode", &[outer])
            .unwrap(),
        Outcome::ReturnInt(expected)
    );
    assert_eq!(
        vm.call_static("Ljava/util/Arrays;", "deepHashCode", &[0])
            .unwrap(),
        Outcome::ReturnInt(0)
    );

    let copy = vm.alloc_array("[Ljava/lang/Object;", 2).unwrap();
    vm.array_set_at(copy, 0, nested as u64).unwrap();
    vm.array_set_at(copy, 1, b as u64).unwrap();
    assert_eq!(
        vm.call_static("Ljava/util/Arrays;", "deepHashCode", &[copy])
            .unwrap(),
        Outcome::ReturnInt(expected)
    );

    let c = vm.alloc_string("c");
    let changed = vm.alloc_array("[Ljava/lang/Object;", 2).unwrap();
    vm.array_set_at(changed, 0, nested as u64).unwrap();
    vm.array_set_at(changed, 1, c as u64).unwrap();
    assert_ne!(
        vm.call_static("Ljava/util/Arrays;", "deepHashCode", &[changed])
            .unwrap(),
        Outcome::ReturnInt(expected)
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn arrays_compare_unsigned_uses_unsigned_order() {
    let mut vm = load();
    let neg = vm.alloc_array("[B", 1).unwrap();
    vm.array_set_at(neg, 0, 0xFF).unwrap();
    let zero = vm.alloc_array("[B", 1).unwrap();
    vm.array_set_at(zero, 0, 0).unwrap();
    assert_eq!(
        vm.call_static("Ljava/util/Arrays;", "compareUnsigned", &[neg, zero])
            .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        vm.call_static("Ljava/util/Arrays;", "compareUnsigned", &[zero, neg])
            .unwrap(),
        Outcome::ReturnInt(-1)
    );
    assert_eq!(
        vm.call_static("Ljava/util/Arrays;", "compareUnsigned", &[zero, zero])
            .unwrap(),
        Outcome::ReturnInt(0)
    );

    let ineg = vm.alloc_array("[I", 1).unwrap();
    vm.array_set_at(ineg, 0, u32::MAX as u64).unwrap();
    let izero = vm.alloc_array("[I", 1).unwrap();
    vm.array_set_at(izero, 0, 0).unwrap();
    assert_eq!(
        vm.call_static("Ljava/util/Arrays;", "compareUnsigned", &[ineg, izero])
            .unwrap(),
        Outcome::ReturnInt(1)
    );

    let short = vm.alloc_array("[I", 1).unwrap();
    vm.array_set_at(short, 0, 1).unwrap();
    let long = vm.alloc_array("[I", 2).unwrap();
    vm.array_set_at(long, 0, 1).unwrap();
    vm.array_set_at(long, 1, 0).unwrap();
    assert_eq!(
        vm.call_static("Ljava/util/Arrays;", "compareUnsigned", &[short, long])
            .unwrap(),
        Outcome::ReturnInt(-1)
    );
}
