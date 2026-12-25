use asteroid_vm::Vm;

#[test]
fn array_deque_add_first_get_first() {
    let mut vm = Vm::empty();
    let ad = vm.alloc_object("Ljava/util/ArrayDeque;").unwrap();
    let v1 = vm.alloc_string("one");
    // addFirst("one")
    let result = vm.call_instance(ad, "addFirst", "(Ljava/lang/Object;)V", &[ad, v1]);
    assert!(result.is_ok(), "addFirst should not fail: {:?}", result);
    // getFirst() should return "one"
    let result = vm.call_instance(ad, "getFirst", "()Ljava/lang/Object;", &[ad]);
    assert!(result.is_ok(), "getFirst should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(h) => assert_eq!(h, v1),
        other => panic!("expected string handle, got {:?}", other),
    }
}

#[test]
fn array_deque_add_last_get_last() {
    let mut vm = Vm::empty();
    let ad = vm.alloc_object("Ljava/util/ArrayDeque;").unwrap();
    let v1 = vm.alloc_string("one");
    let v2 = vm.alloc_string("two");
    let _ = vm.call_instance(ad, "addLast", "(Ljava/lang/Object;)V", &[ad, v1]);
    let _ = vm.call_instance(ad, "addLast", "(Ljava/lang/Object;)V", &[ad, v2]);
    let result = vm.call_instance(ad, "getLast", "()Ljava/lang/Object;", &[ad]);
    assert!(result.is_ok(), "getLast should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(h) => assert_eq!(h, v2),
        other => panic!("expected string handle, got {:?}", other),
    }
}

#[test]
fn array_deque_push_pop() {
    let mut vm = Vm::empty();
    let ad = vm.alloc_object("Ljava/util/ArrayDeque;").unwrap();
    let v1 = vm.alloc_string("a");
    let v2 = vm.alloc_string("b");
    let _ = vm.call_instance(ad, "push", "(Ljava/lang/Object;)V", &[ad, v1]);
    let _ = vm.call_instance(ad, "push", "(Ljava/lang/Object;)V", &[ad, v2]);
    // pop() should return "b" (LIFO)
    let result = vm.call_instance(ad, "pop", "()Ljava/lang/Object;", &[ad]);
    assert!(result.is_ok(), "pop should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(h) => assert_eq!(h, v2),
        other => panic!("expected string handle, got {:?}", other),
    }
    // pop() again should return "a"
    let result = vm.call_instance(ad, "pop", "()Ljava/lang/Object;", &[ad]);
    assert!(result.is_ok(), "pop should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(h) => assert_eq!(h, v1),
        other => panic!("expected string handle, got {:?}", other),
    }
}

#[test]
fn array_deque_size_and_is_empty() {
    let mut vm = Vm::empty();
    let ad = vm.alloc_object("Ljava/util/ArrayDeque;").unwrap();
    let result = vm.call_instance(ad, "isEmpty", "()Z", &[ad]);
    assert!(result.is_ok(), "isEmpty should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(1) => {}
        other => panic!("expected 1 (true), got {:?}", other),
    }
    let v1 = vm.alloc_string("x");
    let _ = vm.call_instance(ad, "addLast", "(Ljava/lang/Object;)V", &[ad, v1]);
    let result = vm.call_instance(ad, "size", "()I", &[ad]);
    assert!(result.is_ok(), "size should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(1) => {}
        other => panic!("expected 1, got {:?}", other),
    }
    let result = vm.call_instance(ad, "isEmpty", "()Z", &[ad]);
    assert!(result.is_ok(), "isEmpty should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(0) => {}
        other => panic!("expected 0 (false), got {:?}", other),
    }
}

#[test]
fn array_deque_clear() {
    let mut vm = Vm::empty();
    let ad = vm.alloc_object("Ljava/util/ArrayDeque;").unwrap();
    let v1 = vm.alloc_string("x");
    let _ = vm.call_instance(ad, "addLast", "(Ljava/lang/Object;)V", &[ad, v1]);
    let _ = vm.call_instance(ad, "clear", "()V", &[ad]);
    let result = vm.call_instance(ad, "size", "()I", &[ad]);
    assert!(result.is_ok(), "size should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(0) => {}
        other => panic!("expected 0 after clear, got {:?}", other),
    }
}
