use asteroid_vm::{Outcome, Vm};

#[test]
fn weak_reference_get_and_clear() {
    let mut vm = Vm::empty();

    // Create a target String object.
    let target = vm.alloc_string("hello weakref");

    // Allocate a WeakReference object and init it with the target.
    let wr = vm
        .alloc_object("Ljava/lang/ref/WeakReference;")
        .expect("alloc WeakReference");
    let _ = vm
        .call_instance(wr, "<init>", "(Ljava/lang/Object;)V", &[wr, target])
        .expect("WeakReference.<init>");

    // get() should return the target while it is alive.
    let result = vm
        .call_instance(wr, "get", "()Ljava/lang/Object;", &[wr])
        .expect("WeakReference.get");
    match result {
        Outcome::ReturnObject(h) => assert_eq!(h, target),
        other => panic!("unexpected outcome: {:?}", other),
    }

    // clear() should drop the referent.
    let _ = vm
        .call_instance(wr, "clear", "()V", &[wr])
        .expect("WeakReference.clear");
    let result = vm
        .call_instance(wr, "get", "()Ljava/lang/Object;", &[wr])
        .expect("WeakReference.get after clear");
    match result {
        Outcome::ReturnObject(0) => {}
        other => panic!("expected null after clear, got {:?}", other),
    }
}

#[test]
fn weak_reference_null_target() {
    let mut vm = Vm::empty();

    // WeakReference with null target.
    let wr = vm
        .alloc_object("Ljava/lang/ref/WeakReference;")
        .expect("alloc WeakReference");
    let _ = vm
        .call_instance(wr, "<init>", "(Ljava/lang/Object;)V", &[wr, 0])
        .expect("WeakReference.<init> with null");

    // get() should return null.
    let result = vm
        .call_instance(wr, "get", "()Ljava/lang/Object;", &[wr])
        .expect("WeakReference.get");
    match result {
        Outcome::ReturnObject(0) => {}
        other => panic!("expected null, got {:?}", other),
    }
}
