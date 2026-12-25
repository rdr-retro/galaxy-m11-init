use asteroid_vm::Vm;

#[test]
fn thread_group_get_parent_returns_null() {
    let mut vm = Vm::empty();
    let tg = vm.alloc_object("Ljava/lang/ThreadGroup;").unwrap();
    // Instance methods pass receiver as args[0] per invoke convention.
    let result = vm.call_instance(tg, "getParent", "()Ljava/lang/ThreadGroup;", &[tg]);
    assert!(result.is_ok(), "getParent should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(0) => {}
        other => panic!("expected null parent, got {:?}", other),
    }
}

#[test]
fn thread_group_get_name_returns_default() {
    let mut vm = Vm::empty();
    let tg = vm.alloc_object("Ljava/lang/ThreadGroup;").unwrap();
    let result = vm.call_instance(tg, "getName", "()Ljava/lang/String;", &[tg]);
    assert!(result.is_ok(), "getName should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(h) => assert_ne!(h, 0),
        other => panic!("expected string handle, got {:?}", other),
    }
}

#[test]
fn thread_group_active_count_returns_zero() {
    let mut vm = Vm::empty();
    let tg = vm.alloc_object("Ljava/lang/ThreadGroup;").unwrap();
    let result = vm.call_instance(tg, "activeCount", "()I", &[tg]);
    assert!(result.is_ok(), "activeCount should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(0) => {}
        other => panic!("expected 0, got {:?}", other),
    }
}

#[test]
fn thread_group_is_destroyed_returns_false() {
    let mut vm = Vm::empty();
    let tg = vm.alloc_object("Ljava/lang/ThreadGroup;").unwrap();
    let result = vm.call_instance(tg, "isDestroyed", "()Z", &[tg]);
    assert!(result.is_ok(), "isDestroyed should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(0) => {}
        other => panic!("expected 0 (false), got {:?}", other),
    }
}

#[test]
fn thread_group_destroy_does_not_fail() {
    let mut vm = Vm::empty();
    let tg = vm.alloc_object("Ljava/lang/ThreadGroup;").unwrap();
    let result = vm.call_instance(tg, "destroy", "()V", &[tg]);
    assert!(result.is_ok(), "destroy should not fail: {:?}", result);
}
