use asteroid_vm::Vm;

#[test]
fn service_manager_add_get_check() {
    let mut vm = Vm::empty();

    // Register a service
    let name = vm.alloc_string("echo");
    let result = vm.call_static_sig(
        "Landroid/os/ServiceManager;",
        "addService",
        "(Ljava/lang/String;Landroid/os/IBinder;)V",
        &[name, 0],
    );
    assert!(result.is_ok(), "addService should not fail: {:?}", result);

    // getService should return the handle
    let name = vm.alloc_string("echo");
    let result = vm.call_static_sig(
        "Landroid/os/ServiceManager;",
        "getService",
        "(Ljava/lang/String;)Landroid/os/IBinder;",
        &[name],
    );
    assert!(result.is_ok(), "getService should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(handle) => assert_ne!(handle, 0),
        other => panic!("expected int handle, got {:?}", other),
    }

    // checkService should return the same handle
    let name = vm.alloc_string("echo");
    let result = vm.call_static_sig(
        "Landroid/os/ServiceManager;",
        "checkService",
        "(Ljava/lang/String;)Landroid/os/IBinder;",
        &[name],
    );
    assert!(result.is_ok(), "checkService should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(handle) => assert_ne!(handle, 0),
        other => panic!("expected int handle, got {:?}", other),
    }

    // checkService for unknown service should return 0
    let name = vm.alloc_string("unknown");
    let result = vm.call_static_sig(
        "Landroid/os/ServiceManager;",
        "checkService",
        "(Ljava/lang/String;)Landroid/os/IBinder;",
        &[name],
    );
    assert!(result.is_ok(), "checkService should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(0) => {}
        other => panic!("expected 0 for unknown service, got {:?}", other),
    }
}

#[test]
fn service_manager_list_service() {
    let mut vm = Vm::empty();

    // Register two services
    let name1 = vm.alloc_string("service_a");
    let _ = vm.call_static_sig(
        "Landroid/os/ServiceManager;",
        "addService",
        "(Ljava/lang/String;Landroid/os/IBinder;)V",
        &[name1, 0],
    );
    let name2 = vm.alloc_string("service_b");
    let _ = vm.call_static_sig(
        "Landroid/os/ServiceManager;",
        "addService",
        "(Ljava/lang/String;Landroid/os/IBinder;)V",
        &[name2, 0],
    );

    // listService should return an array with both names
    let result = vm.call_static_sig(
        "Landroid/os/ServiceManager;",
        "listService",
        "()[Ljava/lang/String;",
        &[],
    );
    assert!(result.is_ok(), "listService should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(arr) => {
            assert!(arr != 0);
            let len = vm.array_len(arr).unwrap();
            assert_eq!(len, 2);
        }
        other => panic!("expected array, got {:?}", other),
    }
}

#[test]
fn service_manager_transact_through_vm() {
    let mut vm = Vm::empty();

    // Register a service
    let name = vm.alloc_string("echo");
    let _ = vm.call_static_sig(
        "Landroid/os/ServiceManager;",
        "addService",
        "(Ljava/lang/String;Landroid/os/IBinder;)V",
        &[name, 0],
    );

    // Get the handle
    let name = vm.alloc_string("echo");
    let result = vm.call_static_sig(
        "Landroid/os/ServiceManager;",
        "getService",
        "(Ljava/lang/String;)Landroid/os/IBinder;",
        &[name],
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(handle) => {
            // Transact through the VM's binder driver
            let mut reply = Vec::new();
            let result = vm
                .binder_driver_mut()
                .transact(handle as u32, 42, b"hello", &mut reply);
            assert!(result.is_ok(), "transact should not fail: {:?}", result);
            assert_eq!(reply, b"hello");
        }
        other => panic!("expected int handle, got {:?}", other),
    }
}
