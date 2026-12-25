use asteroid_vm::Vm;

#[test]
fn zygote_init_main_runs() {
    let mut vm = Vm::empty();
    let args = vm.alloc_array("[Ljava/lang/String;", 0).unwrap();
    let result = vm.call_static_sig(
        "com/android/internal/os/ZygoteInit;",
        "main",
        "([Ljava/lang/String;)V",
        &[args],
    );
    assert!(
        result.is_ok(),
        "ZygoteInit.main should not fail: {:?}",
        result
    );
    assert!(
        vm.output().contains("ZygoteInit: main() called"),
        "output should contain zygote main message: {}",
        vm.output()
    );
}

#[test]
fn zygote_init_preload_runs() {
    let mut vm = Vm::empty();
    let result = vm.call_static_sig("com/android/internal/os/ZygoteInit;", "preload", "()V", &[]);
    assert!(
        result.is_ok(),
        "ZygoteInit.preload should not fail: {:?}",
        result
    );
    assert!(
        vm.output().contains("preload()"),
        "output should contain zygote preload message: {}",
        vm.output()
    );
}

#[test]
fn zygote_init_register_socket() {
    let mut vm = Vm::empty();
    let socket_name = vm.alloc_string("zygote");
    let result = vm.call_static_sig(
        "com/android/internal/os/ZygoteInit;",
        "registerZygoteSocket",
        "(Ljava/lang/String;)V",
        &[socket_name],
    );
    assert!(
        result.is_ok(),
        "registerZygoteSocket should not fail: {:?}",
        result
    );
    assert!(
        vm.output().contains("zygote"),
        "output should contain socket name: {}",
        vm.output()
    );
}
