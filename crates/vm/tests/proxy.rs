use asteroid_vm::{Outcome, Vm, VmError};

#[test]
fn proxy_new_proxy_instance() {
    let mut vm = Vm::empty();
    let loader = 0u32;
    let interfaces = vm.alloc_array("[Ljava/lang/Class;", 0).unwrap();
    let handler = vm.alloc_object("Ljava/lang/Object;").unwrap();
    let result = vm.call_static_sig(
        "Ljava/lang/reflect/Proxy;",
        "newProxyInstance",
        "(Ljava/lang/ClassLoader;[Ljava/lang/Class;Ljava/lang/reflect/InvocationHandler;)Ljava/lang/Object;",
        &[loader, interfaces, handler],
    );
    assert!(
        result.is_ok(),
        "newProxyInstance should not fail: {:?}",
        result
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(h) => assert_ne!(h, 0),
        other => panic!("expected object handle, got {:?}", other),
    }
}

#[test]
fn proxy_get_invocation_handler() {
    let mut vm = Vm::empty();
    let handler = vm.alloc_object("Ljava/lang/Object;").unwrap();
    let loader = 0u32;
    let interfaces = vm.alloc_array("[Ljava/lang/Class;", 0).unwrap();
    let result = vm.call_static_sig(
        "Ljava/lang/reflect/Proxy;",
        "newProxyInstance",
        "(Ljava/lang/ClassLoader;[Ljava/lang/Class;Ljava/lang/reflect/InvocationHandler;)Ljava/lang/Object;",
        &[loader, interfaces, handler],
    );
    let proxy = match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(h) => h,
        other => panic!("expected object handle, got {:?}", other),
    };
    let result = vm.call_static_sig(
        "Ljava/lang/reflect/Proxy;",
        "getInvocationHandler",
        "(Ljava/lang/Object;)Ljava/lang/reflect/InvocationHandler;",
        &[proxy],
    );
    assert!(
        result.is_ok(),
        "getInvocationHandler should not fail: {:?}",
        result
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(h) => assert_eq!(h, handler),
        other => panic!("expected handler handle, got {:?}", other),
    }
}

#[test]
fn invocation_handler_invoke_returns_null() {
    let mut vm = Vm::empty();
    let proxy = vm.alloc_object("Ljava/lang/Object;").unwrap();
    let method = vm.alloc_object("Ljava/lang/reflect/Method;").unwrap();
    let args = vm.alloc_array("[Ljava/lang/Object;", 0).unwrap();
    let result = vm.call_static_sig(
        "Ljava/lang/reflect/InvocationHandler;",
        "invoke",
        "(Ljava/lang/Object;Ljava/lang/reflect/Method;[Ljava/lang/Object;)Ljava/lang/Object;",
        &[proxy, method, args],
    );
    assert!(result.is_ok(), "invoke should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(0) => {}
        other => panic!("expected null, got {:?}", other),
    }
}

#[test]
fn package_get_name() {
    let mut vm = Vm::empty();
    let package = vm.alloc_object("Ljava/lang/Package;").unwrap();
    let result = vm.call_instance(package, "getName", "()Ljava/lang/String;", &[package]);
    assert!(
        result.is_ok(),
        "Package.getName should not fail: {:?}",
        result
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(_) => {}
        other => panic!("expected object handle, got {:?}", other),
    }
}

#[test]
fn package_get_specification_version() {
    let mut vm = Vm::empty();
    let package = vm.alloc_object("Ljava/lang/Package;").unwrap();
    let result = vm.call_instance(
        package,
        "getSpecificationVersion",
        "()Ljava/lang/String;",
        &[package],
    );
    assert!(
        result.is_ok(),
        "Package.getSpecificationVersion should not fail: {:?}",
        result
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(_) => {}
        other => panic!("expected object handle, got {:?}", other),
    }
}

#[test]
fn package_get_implementation_version() {
    let mut vm = Vm::empty();
    let package = vm.alloc_object("Ljava/lang/Package;").unwrap();
    let result = vm.call_instance(
        package,
        "getImplementationVersion",
        "()Ljava/lang/String;",
        &[package],
    );
    assert!(
        result.is_ok(),
        "Package.getImplementationVersion should not fail: {:?}",
        result
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(_) => {}
        other => panic!("expected object handle, got {:?}", other),
    }
}

#[test]
fn security_manager_check_permission() {
    let mut vm = Vm::empty();
    let sm = vm.alloc_object("Ljava/lang/SecurityManager;").unwrap();
    let perm = vm.alloc_object("Ljava/security/Permission;").unwrap();
    let result = vm.call_instance(
        sm,
        "checkPermission",
        "(Ljava/security/Permission;)V",
        &[sm, perm],
    );
    assert!(
        result.is_ok(),
        "SecurityManager.checkPermission should not fail: {:?}",
        result
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnVoid => {}
        other => panic!("expected void, got {:?}", other),
    }
}

#[test]
fn class_loader_load_class() {
    let mut vm = Vm::empty();
    let cl = vm.alloc_object("Ljava/lang/ClassLoader;").unwrap();
    let name = vm.alloc_string("java/lang/String");
    let result = vm.call_instance(
        cl,
        "loadClass",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        &[cl, name],
    );
    assert!(
        result.is_ok(),
        "ClassLoader.loadClass should not fail: {:?}",
        result
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(_) => {}
        other => panic!("expected object handle, got {:?}", other),
    }
}

#[test]
fn class_loader_get_parent() {
    let mut vm = Vm::empty();
    let cl = vm.alloc_object("Ljava/lang/ClassLoader;").unwrap();
    let result = vm.call_instance(cl, "getParent", "()Ljava/lang/ClassLoader;", &[cl]);
    assert!(
        result.is_ok(),
        "ClassLoader.getParent should not fail: {:?}",
        result
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(_) => {}
        other => panic!("expected object handle, got {:?}", other),
    }
}

#[test]
fn process_builder_start() {
    let mut vm = Vm::empty();
    let pb = vm.alloc_object("Ljava/lang/ProcessBuilder;").unwrap();
    let result = vm.call_instance(pb, "start", "()Ljava/lang/Process;", &[pb]);
    assert!(
        result.is_ok(),
        "ProcessBuilder.start should not fail: {:?}",
        result
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnObject(_) => {}
        other => panic!("expected object handle, got {:?}", other),
    }
}

#[test]
fn runtime_permission_implies() {
    let mut vm = Vm::empty();
    let perm = vm.alloc_object("Ljava/lang/RuntimePermission;").unwrap();
    let other = vm.alloc_object("Ljava/security/Permission;").unwrap();
    let result = vm.call_instance(
        perm,
        "implies",
        "(Ljava/security/Permission;)Z",
        &[perm, other],
    );
    assert!(
        result.is_ok(),
        "RuntimePermission.implies should not fail: {:?}",
        result
    );
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnInt(1) => {}
        other => panic!("expected 1 (true), got {:?}", other),
    }
}

#[test]
fn shutdown_run() {
    let mut vm = Vm::empty();
    let hook = vm.alloc_object("Ljava/lang/Shutdown;").unwrap();
    let result = vm.call_instance(hook, "run", "()V", &[hook]);
    assert!(result.is_ok(), "Shutdown.run should not fail: {:?}", result);
    match result.unwrap() {
        asteroid_vm::Outcome::ReturnVoid => {}
        other => panic!("expected void, got {:?}", other),
    }
}

#[test]
fn objects_require_non_null_returns_arg() {
    let mut vm = Vm::empty();
    let obj = vm.alloc_object("Ljava/lang/Object;").unwrap();
    let out = vm.call_static_sig(
        "Ljava/util/Objects;",
        "requireNonNull",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[obj],
    );
    assert!(
        out.is_ok(),
        "requireNonNull(non-null) should succeed: {:?}",
        out
    );
    assert_eq!(out.unwrap(), Outcome::ReturnObject(obj));
}

#[test]
fn objects_require_non_null_throws_on_null() {
    let mut vm = Vm::empty();
    let out = vm.call_static_sig(
        "Ljava/util/Objects;",
        "requireNonNull",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        &[0],
    );
    assert!(matches!(out, Err(VmError::NullPointer { .. })));
}

#[test]
fn objects_require_non_null_msg_throws_on_null() {
    let mut vm = Vm::empty();
    let out = vm.call_static_sig(
        "Ljava/util/Objects;",
        "requireNonNull",
        "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/Object;",
        &[0, 0],
    );
    assert!(matches!(out, Err(VmError::NullPointer { .. })));
}

#[test]
fn objects_is_null_non_null() {
    let mut vm = Vm::empty();
    let obj = vm.alloc_object("Ljava/lang/Object;").unwrap();
    let is_null_nonnull = vm
        .call_static_sig(
            "Ljava/util/Objects;",
            "isNull",
            "(Ljava/lang/Object;)Z",
            &[obj],
        )
        .unwrap();
    assert_eq!(is_null_nonnull, Outcome::ReturnInt(0));
    let is_null_null = vm
        .call_static_sig(
            "Ljava/util/Objects;",
            "isNull",
            "(Ljava/lang/Object;)Z",
            &[0],
        )
        .unwrap();
    assert_eq!(is_null_null, Outcome::ReturnInt(1));
    let non_null_res = vm
        .call_static_sig(
            "Ljava/util/Objects;",
            "nonNull",
            "(Ljava/lang/Object;)Z",
            &[obj],
        )
        .unwrap();
    assert_eq!(non_null_res, Outcome::ReturnInt(1));
    let non_null_null = vm
        .call_static_sig(
            "Ljava/util/Objects;",
            "nonNull",
            "(Ljava/lang/Object;)Z",
            &[0],
        )
        .unwrap();
    assert_eq!(non_null_null, Outcome::ReturnInt(0));
}

#[test]
fn objects_equals_null_safe() {
    let mut vm = Vm::empty();
    let a = vm.alloc_object("Ljava/lang/Object;").unwrap();
    let b = vm.alloc_object("Ljava/lang/Object;").unwrap();
    let eq = |vm: &mut Vm, x: u32, y: u32| {
        vm.call_static_sig(
            "Ljava/util/Objects;",
            "equals",
            "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            &[x, y],
        )
        .unwrap()
    };
    assert_eq!(eq(&mut vm, 0, 0), Outcome::ReturnInt(1));
    assert_eq!(eq(&mut vm, 0, a), Outcome::ReturnInt(0));
    assert_eq!(eq(&mut vm, a, a), Outcome::ReturnInt(1));
    assert_eq!(eq(&mut vm, a, b), Outcome::ReturnInt(0));
}

#[test]
fn objects_hash_code() {
    let mut vm = Vm::empty();
    let a = vm.alloc_object("Ljava/lang/Object;").unwrap();
    assert_eq!(
        vm.call_static_sig(
            "Ljava/util/Objects;",
            "hashCode",
            "(Ljava/lang/Object;)I",
            &[0]
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_static_sig(
            "Ljava/util/Objects;",
            "hashCode",
            "(Ljava/lang/Object;)I",
            &[a]
        )
        .unwrap(),
        Outcome::ReturnInt(a as i32)
    );
}

#[test]
fn objects_to_string() {
    let mut vm = Vm::empty();
    let a = vm.alloc_object("Ljava/lang/Object;").unwrap();
    let def = vm.alloc_string("default");
    let as_str = |vm: &mut Vm, out: Outcome| -> String {
        match out {
            Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
            other => panic!("expected string, got {other:?}"),
        }
    };
    let o1 = vm
        .call_static_sig(
            "Ljava/util/Objects;",
            "toString",
            "(Ljava/lang/Object;)Ljava/lang/String;",
            &[0],
        )
        .unwrap();
    assert_eq!(as_str(&mut vm, o1), "null");
    let o2 = vm
        .call_static_sig(
            "Ljava/util/Objects;",
            "toString",
            "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;",
            &[0, def],
        )
        .unwrap();
    assert_eq!(as_str(&mut vm, o2), "default");
    let o3 = vm
        .call_static_sig(
            "Ljava/util/Objects;",
            "toString",
            "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;",
            &[a, def],
        )
        .unwrap();
    assert_ne!(as_str(&mut vm, o3), "default");
}

fn ret_str(vm: &mut Vm, out: Outcome) -> String {
    match out {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("expected string, got {other:?}"),
    }
}

#[test]
fn string_repeat() {
    let mut vm = Vm::empty();
    let ab = vm.alloc_string("ab");
    let r3 = vm
        .call_instance(ab, "repeat", "(I)Ljava/lang/String;", &[ab, 3])
        .unwrap();
    assert_eq!(ret_str(&mut vm, r3), "ababab");
    let r0 = vm
        .call_instance(ab, "repeat", "(I)Ljava/lang/String;", &[ab, 0])
        .unwrap();
    assert_eq!(ret_str(&mut vm, r0), "");
    let neg = vm.call_instance(ab, "repeat", "(I)Ljava/lang/String;", &[ab, u32::MAX]);
    assert!(matches!(neg, Err(VmError::IllegalArgument(_))));
}

#[test]
fn string_is_blank() {
    let mut vm = Vm::empty();
    for (s, expected) in [("", 1), ("   ", 1), ("\t\n", 1), (" a ", 0), ("x", 0)] {
        let h = vm.alloc_string(s);
        let out = vm.call_instance(h, "isBlank", "()Z", &[h]).unwrap();
        assert_eq!(out, Outcome::ReturnInt(expected), "isBlank({s:?})");
    }
}

#[test]
fn string_strip() {
    let mut vm = Vm::empty();
    let s = vm.alloc_string("  hi  ");
    let strip = vm
        .call_instance(s, "strip", "()Ljava/lang/String;", &[s])
        .unwrap();
    assert_eq!(ret_str(&mut vm, strip), "hi");
    let lead = vm
        .call_instance(s, "stripLeading", "()Ljava/lang/String;", &[s])
        .unwrap();
    assert_eq!(ret_str(&mut vm, lead), "hi  ");
    let trail = vm
        .call_instance(s, "stripTrailing", "()Ljava/lang/String;", &[s])
        .unwrap();
    assert_eq!(ret_str(&mut vm, trail), "  hi");
    // Non-breaking space is not stripped (Java Character.isWhitespace excludes it).
    let nbsp = vm.alloc_string("\u{00A0}hi\u{00A0}");
    let nb = vm
        .call_instance(nbsp, "strip", "()Ljava/lang/String;", &[nbsp])
        .unwrap();
    assert_eq!(ret_str(&mut vm, nb), "\u{00A0}hi\u{00A0}");
}

fn translate_escapes(vm: &mut Vm, input: &str, expected: &str) {
    let h = vm.alloc_string(input);
    let out = vm
        .call_instance(h, "translateEscapes", "()Ljava/lang/String;", &[h])
        .unwrap();
    assert_eq!(ret_str(vm, out), expected, "translateEscapes({input:?})");
}

#[test]
fn string_translate_escapes() {
    let mut vm = Vm::empty();
    translate_escapes(&mut vm, "a\\nb", "a\nb");
    translate_escapes(&mut vm, "\\t\\r\\b\\f", "\t\r\u{0008}\u{000C}");
    translate_escapes(&mut vm, "a\\\"b", "a\"b");
    translate_escapes(&mut vm, "back\\\\slash", "back\\slash");
    translate_escapes(&mut vm, "\\u0041\\u0042", "AB");
    translate_escapes(&mut vm, "\\101", "A");
    translate_escapes(&mut vm, "plain", "plain");
}

fn lw(v: i64) -> [u32; 2] {
    [v as u32, ((v as u64) >> 32) as u32]
}

fn lw64(a: i64, b: i64) -> Vec<u32> {
    let la = lw(a);
    let lb = lw(b);
    vec![la[0], la[1], lb[0], lb[1]]
}

fn lw1(a: i64) -> Vec<u32> {
    let la = lw(a);
    vec![la[0], la[1]]
}

#[test]
fn math_exact_int() {
    let mut vm = Vm::empty();
    let m = "Ljava/lang/Math;";
    let call = |vm: &mut Vm, name: &str, sig: &str, a: i32, b: i32| -> i32 {
        match vm
            .call_static_sig(m, name, sig, &[a as u32, b as u32])
            .unwrap()
        {
            Outcome::ReturnInt(v) => v,
            other => panic!("{name}: {other:?}"),
        }
    };
    assert_eq!(call(&mut vm, "addExact", "(II)I", 2, 3), 5);
    assert_eq!(call(&mut vm, "subtractExact", "(II)I", 2, 3), -1);
    assert_eq!(call(&mut vm, "multiplyExact", "(II)I", 6, 7), 42);
    assert_eq!(call(&mut vm, "incrementExact", "(I)I", 41, 0), 42);
    assert_eq!(call(&mut vm, "decrementExact", "(I)I", 42, 0), 41);
    assert_eq!(call(&mut vm, "negateExact", "(I)I", 42, 0), -42);
    assert_eq!(call(&mut vm, "absExact", "(I)I", 42, 0), 42);
    assert!(matches!(
        vm.call_static_sig(m, "addExact", "(II)I", &[i32::MAX as u32, 1]),
        Err(VmError::Arithmetic(_))
    ));
    assert!(matches!(
        vm.call_static_sig(m, "multiplyExact", "(II)I", &[i32::MAX as u32, 2]),
        Err(VmError::Arithmetic(_))
    ));
    assert!(matches!(
        vm.call_static_sig(m, "negateExact", "(I)I", &[i32::MIN as u32, 0]),
        Err(VmError::Arithmetic(_))
    ));
    assert!(matches!(
        vm.call_static_sig(m, "absExact", "(I)I", &[i32::MIN as u32, 0]),
        Err(VmError::Arithmetic(_))
    ));
    assert!(matches!(
        vm.call_static_sig(m, "incrementExact", "(I)I", &[i32::MAX as u32, 0]),
        Err(VmError::Arithmetic(_))
    ));
}

#[test]
fn math_floor_div_mod_int() {
    let mut vm = Vm::empty();
    let m = "Ljava/lang/Math;";
    let fd = |vm: &mut Vm, a: i32, b: i32| -> i32 {
        match vm
            .call_static_sig(m, "floorDiv", "(II)I", &[a as u32, b as u32])
            .unwrap()
        {
            Outcome::ReturnInt(v) => v,
            other => panic!("floorDiv: {other:?}"),
        }
    };
    let fm = |vm: &mut Vm, a: i32, b: i32| -> i32 {
        match vm
            .call_static_sig(m, "floorMod", "(II)I", &[a as u32, b as u32])
            .unwrap()
        {
            Outcome::ReturnInt(v) => v,
            other => panic!("floorMod: {other:?}"),
        }
    };
    assert_eq!(fd(&mut vm, 7, 2), 3);
    assert_eq!(fd(&mut vm, -7, 2), -4);
    assert_eq!(fd(&mut vm, 7, -2), -4);
    assert_eq!(fd(&mut vm, -7, -2), 3);
    assert_eq!(fm(&mut vm, 7, 2), 1);
    assert_eq!(fm(&mut vm, -7, 2), 1);
    assert_eq!(fm(&mut vm, 7, -2), -1);
    assert_eq!(fm(&mut vm, -7, -2), -1);
    assert_eq!(fm(&mut vm, i32::MIN, -1), 0);
    assert!(matches!(
        vm.call_static_sig(m, "floorDiv", "(II)I", &[1, 0]),
        Err(VmError::Arithmetic(_))
    ));
    assert!(matches!(
        vm.call_static_sig(m, "floorMod", "(II)I", &[1, 0]),
        Err(VmError::Arithmetic(_))
    ));
    assert!(matches!(
        vm.call_static_sig(m, "floorDiv", "(II)I", &[i32::MIN as u32, (-1i32) as u32]),
        Err(VmError::Arithmetic(_))
    ));
}

#[test]
fn math_exact_long() {
    let mut vm = Vm::empty();
    let m = "Ljava/lang/Math;";
    let wide = |out: Outcome| -> i64 {
        match out {
            Outcome::ReturnWide(v) => v,
            other => panic!("expected wide, got {other:?}"),
        }
    };
    let int = |out: Outcome| -> i32 {
        match out {
            Outcome::ReturnInt(v) => v,
            other => panic!("expected int, got {other:?}"),
        }
    };
    assert_eq!(
        wide(
            vm.call_static_sig(m, "addExact", "(JJ)J", &lw64(2, 3))
                .unwrap()
        ),
        5
    );
    assert_eq!(
        wide(
            vm.call_static_sig(m, "multiplyExact", "(JJ)J", &lw64(1000, 1000))
                .unwrap()
        ),
        1_000_000
    );
    assert_eq!(
        wide(
            vm.call_static_sig(m, "floorDiv", "(JJ)J", &lw64(-7, 2))
                .unwrap()
        ),
        -4
    );
    assert_eq!(
        wide(
            vm.call_static_sig(m, "floorMod", "(JJ)J", &lw64(-7, 2))
                .unwrap()
        ),
        1
    );
    assert_eq!(
        wide(
            vm.call_static_sig(m, "multiplyHigh", "(JJ)J", &lw64(1 << 32, 1 << 32))
                .unwrap()
        ),
        1
    );
    assert_eq!(
        int(vm
            .call_static_sig(m, "toIntExact", "(J)I", &lw1(42))
            .unwrap()),
        42
    );
    assert!(matches!(
        vm.call_static_sig(m, "toIntExact", "(J)I", &lw1(70_000_000_000)),
        Err(VmError::Arithmetic(_))
    ));
    assert!(matches!(
        vm.call_static_sig(m, "addExact", "(JJ)J", &lw64(i64::MAX, 1)),
        Err(VmError::Arithmetic(_))
    ));
    assert!(matches!(
        vm.call_static_sig(m, "floorDiv", "(JJ)J", &lw64(i64::MIN, -1)),
        Err(VmError::Arithmetic(_))
    ));
}

fn arr_to_str(vm: &mut Vm, desc: &str, h: u32) -> String {
    let sig = format!("({desc})Ljava/lang/String;");
    match vm
        .call_static_sig("Ljava/util/Arrays;", "toString", &sig, &[h])
        .unwrap()
    {
        Outcome::ReturnObject(s) => vm.string_value(s).unwrap().to_string(),
        other => panic!("toString: {other:?}"),
    }
}

fn obj_array(vm: &mut Vm, strs: &[&str]) -> u32 {
    let h = vm.alloc_array("[Ljava/lang/Object;", strs.len()).unwrap();
    for (i, s) in strs.iter().enumerate() {
        let sh = vm.alloc_string(s);
        vm.array_set_at(h, i, sh as u64).unwrap();
    }
    h
}

#[test]
fn arrays_copy_of() {
    let mut vm = Vm::empty();
    let a = vm.alloc_array("[I", 3).unwrap();
    for (i, v) in [1i64, 2, 3].iter().enumerate() {
        vm.array_set_at(a, i, *v as u64).unwrap();
    }
    let ext = vm
        .call_static_sig("Ljava/util/Arrays;", "copyOf", "([I)[I", &[a, 5])
        .unwrap();
    let ext = match ext {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(vm.array_len(ext).unwrap(), 5);
    assert_eq!(vm.array_get_at(ext, 0).unwrap(), 1);
    assert_eq!(vm.array_get_at(ext, 4).unwrap(), 0);
    let shr = vm
        .call_static_sig("Ljava/util/Arrays;", "copyOf", "([I)[I", &[a, 2])
        .unwrap();
    let shr = match shr {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(vm.array_len(shr).unwrap(), 2);
    assert_eq!(vm.array_get_at(shr, 1).unwrap(), 2);
    // long copy
    let la = vm.alloc_array("[J", 2).unwrap();
    vm.array_set_at(la, 0, 7u64).unwrap();
    vm.array_set_at(la, 1, 9u64).unwrap();
    let lc = vm
        .call_static_sig("Ljava/util/Arrays;", "copyOf", "([J)[J", &[la, 3])
        .unwrap();
    let lc = match lc {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(arr_to_str(&mut vm, "[J", lc), "[7, 9, 0]");
}

#[test]
fn arrays_copy_of_range() {
    let mut vm = Vm::empty();
    let a = vm.alloc_array("[I", 4).unwrap();
    for (i, v) in [10i64, 20, 30, 40].iter().enumerate() {
        vm.array_set_at(a, i, *v as u64).unwrap();
    }
    let mid = vm
        .call_static_sig("Ljava/util/Arrays;", "copyOfRange", "([III)[I", &[a, 1, 3])
        .unwrap();
    let mid = match mid {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(arr_to_str(&mut vm, "[I", mid), "[20, 30]");
    let empty = vm
        .call_static_sig("Ljava/util/Arrays;", "copyOfRange", "([III)[I", &[a, 2, 2])
        .unwrap();
    let empty = match empty {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(vm.array_len(empty).unwrap(), 0);
    assert!(matches!(
        vm.call_static_sig(
            "Ljava/util/Arrays;",
            "copyOfRange",
            "([III)[I",
            &[a, (-1i32) as u32, 2]
        ),
        Err(VmError::ArrayIndexOutOfBounds { .. })
    ));
    assert!(matches!(
        vm.call_static_sig("Ljava/util/Arrays;", "copyOfRange", "([III)[I", &[a, 3, 1]),
        Err(VmError::ArrayIndexOutOfBounds { .. })
    ));
}

#[test]
fn arrays_deep_equals() {
    let mut vm = Vm::empty();
    let x = obj_array(&mut vm, &["a", "b"]);
    let y = obj_array(&mut vm, &["a", "b"]);
    let z = obj_array(&mut vm, &["a", "c"]);
    let eq = vm
        .call_static_sig(
            "Ljava/util/Arrays;",
            "deepEquals",
            "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
            &[x, y],
        )
        .unwrap();
    assert_eq!(eq, Outcome::ReturnInt(1));
    let ne = vm
        .call_static_sig(
            "Ljava/util/Arrays;",
            "deepEquals",
            "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
            &[x, z],
        )
        .unwrap();
    assert_eq!(ne, Outcome::ReturnInt(0));
    // nested
    let inner1 = vm.alloc_array("[I", 2).unwrap();
    vm.array_set_at(inner1, 0, 5).unwrap();
    vm.array_set_at(inner1, 1, 6).unwrap();
    let inner2 = vm.alloc_array("[I", 2).unwrap();
    vm.array_set_at(inner2, 0, 5).unwrap();
    vm.array_set_at(inner2, 1, 6).unwrap();
    let o1 = obj_array(&mut vm, &["outer"]);
    vm.array_set_at(o1, 0, inner1 as u64).unwrap();
    let o2 = obj_array(&mut vm, &["outer"]);
    vm.array_set_at(o2, 0, inner2 as u64).unwrap();
    let nested = vm
        .call_static_sig(
            "Ljava/util/Arrays;",
            "deepEquals",
            "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
            &[o1, o2],
        )
        .unwrap();
    assert_eq!(nested, Outcome::ReturnInt(1));
    // null elements
    let n1 = obj_array(&mut vm, &["x", ""]);
    vm.array_set_at(n1, 0, 0).unwrap();
    let n2 = obj_array(&mut vm, &["y", ""]);
    vm.array_set_at(n2, 0, 0).unwrap();
    let nulls = vm
        .call_static_sig(
            "Ljava/util/Arrays;",
            "deepEquals",
            "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
            &[n1, n2],
        )
        .unwrap();
    assert_eq!(nulls, Outcome::ReturnInt(1));
    assert_eq!(
        vm.call_static_sig(
            "Ljava/util/Arrays;",
            "deepEquals",
            "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
            &[0, 0]
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
}

#[test]
fn arrays_compare() {
    let mut vm = Vm::empty();
    let mk = |vm: &mut Vm, vals: &[i64]| -> u32 {
        let h = vm.alloc_array("[I", vals.len()).unwrap();
        for (i, v) in vals.iter().enumerate() {
            vm.array_set_at(h, i, *v as u64).unwrap();
        }
        h
    };
    let cmp = |vm: &mut Vm, a: u32, b: u32| -> i32 {
        match vm
            .call_static_sig("Ljava/util/Arrays;", "compare", "([I[I)I", &[a, b])
            .unwrap()
        {
            Outcome::ReturnInt(v) => v,
            other => panic!("compare: {other:?}"),
        }
    };
    let a = mk(&mut vm, &[1, 2, 3]);
    let b = mk(&mut vm, &[1, 2, 3]);
    let c = mk(&mut vm, &[1, 2, 4]);
    let d = mk(&mut vm, &[1, 2]);
    assert_eq!(cmp(&mut vm, a, b), 0);
    assert_eq!(cmp(&mut vm, a, c), -1);
    assert_eq!(cmp(&mut vm, c, a), 1);
    assert_eq!(cmp(&mut vm, a, d), 1);
    assert_eq!(cmp(&mut vm, d, a), -1);
    // long compare
    let la = vm.alloc_array("[J", 2).unwrap();
    vm.array_set_at(la, 0, 5).unwrap();
    vm.array_set_at(la, 1, 7).unwrap();
    let lb = vm.alloc_array("[J", 2).unwrap();
    vm.array_set_at(lb, 0, 5).unwrap();
    vm.array_set_at(lb, 1, 8).unwrap();
    let cl = match vm
        .call_static_sig("Ljava/util/Arrays;", "compare", "([J[J)I", &[la, lb])
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        other => panic!("compare long: {other:?}"),
    };
    assert_eq!(cl, -1);
    // float compare with NaN (NaN greatest)
    let fa = vm.alloc_array("[F", 2).unwrap();
    vm.array_set_at(fa, 0, f32::NAN.to_bits() as u64).unwrap();
    vm.array_set_at(fa, 1, 1).unwrap();
    let fb = vm.alloc_array("[F", 2).unwrap();
    vm.array_set_at(fb, 0, 0).unwrap();
    vm.array_set_at(fb, 1, 1).unwrap();
    let cf = match vm
        .call_static_sig("Ljava/util/Arrays;", "compare", "([F[F)I", &[fa, fb])
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        other => panic!("compare float: {other:?}"),
    };
    assert_eq!(cf, 1);
}

fn make_list(vm: &mut Vm, items: &[&str]) -> u32 {
    let h = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
    vm.call_instance(h, "<init>", "()V", &[h]).unwrap();
    for s in items {
        let sh = vm.alloc_string(s);
        vm.call_instance(h, "add", "(Ljava/lang/Object;)Z", &[h, sh])
            .unwrap();
    }
    h
}

fn list_str(vm: &mut Vm, h: u32) -> String {
    match vm
        .call_instance(h, "toString", "()Ljava/lang/String;", &[h])
        .unwrap()
    {
        Outcome::ReturnObject(s) => vm.string_value(s).unwrap().to_string(),
        other => panic!("list toString: {other:?}"),
    }
}

fn coll_static(vm: &mut Vm, name: &str, sig: &str, args: &[u32]) -> Outcome {
    vm.call_static_sig("Ljava/util/Collections;", name, sig, args)
        .unwrap()
}

#[test]
fn collections_min_max() {
    let mut vm = Vm::empty();
    let l = make_list(&mut vm, &["banana", "apple", "cherry"]);
    let min_h = match coll_static(
        &mut vm,
        "min",
        "(Ljava/util/Collection;)Ljava/lang/Object;",
        &[l],
    ) {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    let max_h = match coll_static(
        &mut vm,
        "max",
        "(Ljava/util/Collection;)Ljava/lang/Object;",
        &[l],
    ) {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(vm.string_value(min_h).unwrap(), "apple");
    assert_eq!(vm.string_value(max_h).unwrap(), "cherry");
}

#[test]
fn collections_frequency_disjoint() {
    let mut vm = Vm::empty();
    let l = make_list(&mut vm, &["a", "b", "a", "c"]);
    let a = vm.alloc_string("a");
    assert_eq!(
        coll_static(
            &mut vm,
            "frequency",
            "(Ljava/util/Collection;Ljava/lang/Object;)I",
            &[l, a]
        ),
        Outcome::ReturnInt(2)
    );
    let l2 = make_list(&mut vm, &["x", "y"]);
    assert_eq!(
        coll_static(
            &mut vm,
            "disjoint",
            "(Ljava/util/Collection;Ljava/util/Collection;)Z",
            &[l, l2]
        ),
        Outcome::ReturnInt(1)
    );
    let l3 = make_list(&mut vm, &["a", "z"]);
    assert_eq!(
        coll_static(
            &mut vm,
            "disjoint",
            "(Ljava/util/Collection;Ljava/util/Collection;)Z",
            &[l, l3]
        ),
        Outcome::ReturnInt(0)
    );
}

#[test]
fn collections_singletons_empty_ncopies() {
    let mut vm = Vm::empty();
    let x = vm.alloc_string("x");
    let sl = coll_static(
        &mut vm,
        "singletonList",
        "(Ljava/lang/Object;)Ljava/util/List;",
        &[x],
    );
    let sl = match sl {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(list_str(&mut vm, sl), "[x]");
    let y = vm.alloc_string("y");
    let s = coll_static(
        &mut vm,
        "singleton",
        "(Ljava/lang/Object;)Ljava/util/Set;",
        &[y],
    );
    let s = match s {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        vm.call_instance(s, "size", "()I", &[s]).unwrap(),
        Outcome::ReturnInt(1)
    );
    let k = vm.alloc_string("k");
    let v = vm.alloc_string("v");
    let sm = coll_static(
        &mut vm,
        "singletonMap",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map;",
        &[k, v],
    );
    let sm = match sm {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        vm.call_instance(sm, "size", "()I", &[sm]).unwrap(),
        Outcome::ReturnInt(1)
    );
    let es = coll_static(&mut vm, "emptySet", "()Ljava/util/Set;", &[]);
    let es = match es {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        vm.call_instance(es, "size", "()I", &[es]).unwrap(),
        Outcome::ReturnInt(0)
    );
    let em = coll_static(&mut vm, "emptyMap", "()Ljava/util/Map;", &[]);
    let em = match em {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        vm.call_instance(em, "size", "()I", &[em]).unwrap(),
        Outcome::ReturnInt(0)
    );
    let nc = coll_static(
        &mut vm,
        "nCopies",
        "(ILjava/lang/Object;)Ljava/util/List;",
        &[3, x],
    );
    let nc = match nc {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    assert_eq!(list_str(&mut vm, nc), "[z, z, z]".replace("z", "x"));
}

#[test]
fn collections_list_ops() {
    let mut vm = Vm::empty();
    let l = make_list(&mut vm, &["a", "b", "c", "d"]);
    // reverse
    coll_static(&mut vm, "reverse", "(Ljava/util/List;)V", &[l]);
    assert_eq!(list_str(&mut vm, l), "[d, c, b, a]");
    // rotate by 2
    coll_static(&mut vm, "rotate", "(Ljava/util/List;I)V", &[l, 2]);
    assert_eq!(list_str(&mut vm, l), "[b, a, d, c]");
    // swap 0 and 3
    coll_static(&mut vm, "swap", "(Ljava/util/List;II)V", &[l, 0, 3]);
    assert_eq!(list_str(&mut vm, l), "[c, a, d, b]");
    // fill all with "z"
    let z = vm.alloc_string("z");
    coll_static(
        &mut vm,
        "fill",
        "(Ljava/util/List;Ljava/lang/Object;)V",
        &[l, z],
    );
    assert_eq!(list_str(&mut vm, l), "[z, z, z, z]");
    // replaceAll "z"->"q"
    let q = vm.alloc_string("q");
    assert_eq!(
        coll_static(
            &mut vm,
            "replaceAll",
            "(Ljava/util/List;Ljava/lang/Object;Ljava/lang/Object;)Z",
            &[l, z, q]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(list_str(&mut vm, l), "[q, q, q, q]");
    // indexOfSubList / lastIndexOfSubList
    let src = make_list(&mut vm, &["1", "2", "3", "2", "3"]);
    let target = make_list(&mut vm, &["2", "3"]);
    assert_eq!(
        coll_static(
            &mut vm,
            "indexOfSubList",
            "(Ljava/util/List;Ljava/util/List;)I",
            &[src, target]
        ),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        coll_static(
            &mut vm,
            "lastIndexOfSubList",
            "(Ljava/util/List;Ljava/util/List;)I",
            &[src, target]
        ),
        Outcome::ReturnInt(3)
    );
    // copy into a bigger list
    let dst = make_list(&mut vm, &["0", "0", "0"]);
    coll_static(
        &mut vm,
        "copy",
        "(Ljava/util/List;Ljava/util/List;)V",
        &[dst, target],
    );
    assert_eq!(list_str(&mut vm, dst), "[2, 3, 0]");
}

#[test]
fn arrays_fill_range() {
    let mut vm = Vm::empty();
    let a = vm.alloc_array("[I", 5).unwrap();
    // fill [1,4) with 7
    vm.call_static_sig("Ljava/util/Arrays;", "fill", "([IIII)V", &[a, 1, 4, 7])
        .unwrap();
    assert_eq!(arr_to_str(&mut vm, "[I", a), "[0, 7, 7, 7, 0]");
    // long range fill with wide value
    let la = vm.alloc_array("[J", 4).unwrap();
    // fill(long[] a, int from, int to, long val): the wide value is last.
    vm.call_static_sig("Ljava/util/Arrays;", "fill", "([JIIJ)V", &[la, 0, 3, 42, 0])
        .unwrap();
    assert_eq!(arr_to_str(&mut vm, "[J", la), "[42, 42, 42, 0]");
    // Object range fill
    let oa = vm.alloc_array("[Ljava/lang/Object;", 3).unwrap();
    let q = vm.alloc_string("q");
    vm.call_static_sig(
        "Ljava/util/Arrays;",
        "fill",
        "([Ljava/lang/Object;IILjava/lang/Object;)V",
        &[oa, 1, 3, q],
    )
    .unwrap();
    assert_eq!(
        arr_to_str(&mut vm, "[Ljava/lang/Object;", oa),
        "[null, q, q]"
    );
}

#[test]
fn arrays_sort_comparator() {
    let mut vm = Vm::empty();
    let arr = obj_array(&mut vm, &["a", "c", "b", "a"]);
    let cmp = match vm
        .call_static_sig(
            "Ljava/util/Collections;",
            "reverseOrder",
            "()Ljava/util/Comparator;",
            &[],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("{other:?}"),
    };
    vm.call_static_sig(
        "Ljava/util/Arrays;",
        "sort",
        "([Ljava/lang/Object;Ljava/util/Comparator;)V",
        &[arr, cmp],
    )
    .unwrap();
    assert_eq!(
        arr_to_str(&mut vm, "[Ljava/lang/Object;", arr),
        "[c, b, a, a]"
    );
}

#[test]
fn arrays_mismatch() {
    let mut vm = Vm::empty();
    let mk = |vm: &mut Vm, vals: &[i64]| -> u32 {
        let h = vm.alloc_array("[I", vals.len()).unwrap();
        for (i, v) in vals.iter().enumerate() {
            vm.array_set_at(h, i, *v as u64).unwrap();
        }
        h
    };
    let mis = |vm: &mut Vm, a: u32, b: u32| -> i32 {
        match vm
            .call_static_sig("Ljava/util/Arrays;", "mismatch", "([I[I)I", &[a, b])
            .unwrap()
        {
            Outcome::ReturnInt(v) => v,
            other => panic!("mismatch: {other:?}"),
        }
    };
    let a3 = mk(&mut vm, &[1, 2, 3]);
    let b3 = mk(&mut vm, &[1, 2, 3]);
    let a1 = mk(&mut vm, &[1, 2, 3]);
    let b9 = mk(&mut vm, &[1, 9, 3]);
    let ap = mk(&mut vm, &[1, 2]);
    let bp = mk(&mut vm, &[1, 2, 3]);
    assert_eq!(mis(&mut vm, a1, b9), 1);
    assert_eq!(mis(&mut vm, a3, b3), -1);
    // prefix: shorter is prefix -> -min-1
    assert_eq!(mis(&mut vm, ap, bp), -3);
    // Object mismatch
    let o1 = obj_array(&mut vm, &["x", "y"]);
    let o2 = obj_array(&mut vm, &["x", "z"]);
    let om = match vm
        .call_static_sig(
            "Ljava/util/Arrays;",
            "mismatch",
            "([Ljava/lang/Object;[Ljava/lang/Object;)I",
            &[o1, o2],
        )
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        other => panic!("omismatch: {other:?}"),
    };
    assert_eq!(om, 1);
}

#[test]
fn arrays_hash_code_primitives() {
    let mut vm = Vm::empty();
    let a = vm.alloc_array("[I", 3).unwrap();
    for (i, v) in [1i64, 2, 3].iter().enumerate() {
        vm.array_set_at(a, i, *v as u64).unwrap();
    }
    let hc = |vm: &mut Vm, h: u32| -> i32 {
        match vm
            .call_static_sig("Ljava/util/Arrays;", "hashCode", "([I)I", &[h])
            .unwrap()
        {
            Outcome::ReturnInt(v) => v,
            other => panic!("hashCode: {other:?}"),
        }
    };
    // 1, 31*1+1=32, 32*31+2=994, 994*31+3=30817
    assert_eq!(hc(&mut vm, a), 30817);
    // double hashCode: high32 ^ low32 folded
    let d = vm.alloc_array("[D", 1).unwrap();
    vm.array_set_at(d, 0, 1.5f64.to_bits()).unwrap();
    let hcd = |vm: &mut Vm, h: u32| -> i32 {
        match vm
            .call_static_sig("Ljava/util/Arrays;", "hashCode", "([D)I", &[h])
            .unwrap()
        {
            Outcome::ReturnInt(v) => v,
            other => panic!("hashCode D: {other:?}"),
        }
    };
    let bits = 1.5f64.to_bits();
    let expected = 1i32
        .wrapping_mul(31)
        .wrapping_add(((bits >> 32) ^ bits) as u32 as i32);
    assert_eq!(hcd(&mut vm, d), expected);
}

#[test]
#[allow(non_snake_case)]
fn integer_long_statics_int() {
    let mut vm = Vm::empty();
    let I = "Ljava/lang/Integer;";
    let call = |vm: &mut Vm, name: &str, sig: &str, a: i32, b: i32| -> i32 {
        match vm
            .call_static_sig(I, name, sig, &[a as u32, b as u32])
            .unwrap()
        {
            Outcome::ReturnInt(v) => v,
            other => panic!("{name}: {other:?}"),
        }
    };
    assert_eq!(call(&mut vm, "compare", "(II)I", 1, 2), -1);
    assert_eq!(call(&mut vm, "compare", "(II)I", 2, 2), 0);
    assert_eq!(call(&mut vm, "max", "(II)I", 3, 5), 5);
    assert_eq!(call(&mut vm, "min", "(II)I", 3, 5), 3);
    assert_eq!(call(&mut vm, "sum", "(II)I", 100, 200), 300);
    // unsigned divide/remainder on bits
    assert_eq!(call(&mut vm, "divideUnsigned", "(II)I", -1, 2), 2147483647);
    assert_eq!(call(&mut vm, "remainderUnsigned", "(II)I", -1, 2), 1);
    // exact overflow throws; sum wraps
    assert!(matches!(
        vm.call_static_sig(I, "addExact", "(II)I", &[i32::MAX as u32, 1]),
        Err(VmError::Arithmetic(_))
    ));
    assert_eq!(call(&mut vm, "sum", "(II)I", i32::MAX, 1), i32::MIN);
    assert!(matches!(
        vm.call_static_sig(I, "absExact", "(I)I", &[i32::MIN as u32, 0]),
        Err(VmError::Arithmetic(_))
    ));
    assert!(matches!(
        vm.call_static_sig(I, "negateExact", "(I)I", &[i32::MIN as u32, 0]),
        Err(VmError::Arithmetic(_))
    ));
    // parseUnsignedInt
    let s = vm.alloc_string("4294967295");
    let pi = match vm
        .call_static_sig(I, "parseUnsignedInt", "(Ljava/lang/String;)I", &[s])
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        other => panic!("parseUnsignedInt: {other:?}"),
    };
    assert_eq!(pi, -1);
    let sp = vm.alloc_string("-1");
    assert!(matches!(
        vm.call_static_sig(I, "parseUnsignedInt", "(Ljava/lang/String;)I", &[sp]),
        Err(VmError::NumberFormat(_))
    ));
    // toUnsignedString
    let us = match vm
        .call_static_sig(
            I,
            "toUnsignedString",
            "(I)Ljava/lang/String;",
            &[(-1i32) as u32],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("toUnsignedString: {other:?}"),
    };
    assert_eq!(us, "4294967295");
    let us16 = match vm
        .call_static_sig(
            I,
            "toUnsignedString",
            "(II)Ljava/lang/String;",
            &[(-1i32) as u32, 16],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("toUnsignedString16: {other:?}"),
    };
    assert_eq!(us16, "ffffffff");
}

#[test]
#[allow(non_snake_case)]
fn integer_long_statics_long() {
    let mut vm = Vm::empty();
    let L = "Ljava/lang/Long;";
    let lw = |v: i64| -> [u32; 2] { [v as u32, ((v as u64) >> 32) as u32] };
    let call = |vm: &mut Vm, name: &str, a: i64, b: i64| -> i64 {
        let args = vec![lw(a)[0], lw(a)[1], lw(b)[0], lw(b)[1]];
        match vm.call_static_sig(L, name, "(JJ)J", &args).unwrap() {
            Outcome::ReturnWide(v) => v,
            other => panic!("{name}: {other:?}"),
        }
    };
    let cmp = match vm
        .call_static_sig(L, "compare", "(JJ)I", &lw64(1, 2))
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        other => panic!("compare: {other:?}"),
    };
    assert_eq!(cmp, -1);
    assert_eq!(call(&mut vm, "max", 3, 5), 5);
    assert_eq!(call(&mut vm, "sum", 100, 200), 300);
    assert_eq!(
        call(&mut vm, "divideUnsigned", -1, 2),
        (u64::MAX / 2) as i64
    );
    assert_eq!(call(&mut vm, "remainderUnsigned", -1, 2), 1);
    assert!(matches!(
        vm.call_static_sig(L, "addExact", "(JJ)J", &lw64(i64::MAX, 1)),
        Err(VmError::Arithmetic(_))
    ));
    // toIntExact overflow
    assert!(matches!(
        vm.call_static_sig(L, "toIntExact", "(J)I", &lw1(70_000_000_000)),
        Err(VmError::Arithmetic(_))
    ));
    // parseUnsignedLong max
    let s = vm.alloc_string("18446744073709551615");
    let p = match vm
        .call_static_sig(L, "parseUnsignedLong", "(Ljava/lang/String;)J", &[s])
        .unwrap()
    {
        Outcome::ReturnWide(v) => v,
        other => panic!("parseUnsignedLong: {other:?}"),
    };
    assert_eq!(p, -1);
    // toUnsignedString
    let us = match vm
        .call_static_sig(L, "toUnsignedString", "(J)Ljava/lang/String;", &lw1(-1))
        .unwrap()
    {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("toUnsignedString L: {other:?}"),
    };
    assert_eq!(us, "18446744073709551615");
}
