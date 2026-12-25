use asteroid_vm::Vm;

#[test]
fn gc_retains_array_rooted_by_static() {
    let mut vm = Vm::empty();

    // Allocate a 200k-element int array and mark two elements.
    let arr = vm.alloc_array("[I", 200_000).expect("alloc 200k int array");
    vm.array_set_at(arr, 0, 42).expect("set array element");
    vm.array_set_at(arr, 199_999, 7).expect("set last element");

    // Root the array through a static field so GC must keep it alive.
    vm.set_static("Ljava/lang/System;", "testRoot", "[I", arr);

    // Force a full mark-and-sweep collection.
    vm.gc();

    // The rooted array must survive intact.
    assert_eq!(vm.array_len(arr), Some(200_000));
    assert_eq!(vm.array_get_at(arr, 0).unwrap(), 42);
    assert_eq!(vm.array_get_at(arr, 199_999).unwrap(), 7);
}
