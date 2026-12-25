use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn obj(out: Outcome) -> u32 {
    match out {
        Outcome::ReturnObject(h) => h,
        other => panic!("expected object, got {other:?}"),
    }
}

#[test]
fn unsafe_and_atomic_reference_hit_real_fields() {
    let mut vm = load();
    // theUnsafe exists (Kotlin/AndroidX fetch it reflectively).
    let unsafe_h = vm.get_static("Lsun/misc/Unsafe;", "theUnsafe", "Lsun/misc/Unsafe;");
    assert_ne!(unsafe_h, 0);

    // AtomicReference round-trip + CAS.
    let a = vm.alloc_string("a");
    let b = vm.alloc_string("b");
    let ar = vm
        .alloc_object("Ljava/util/concurrent/atomic/AtomicReference;")
        .unwrap();
    vm.call_instance(ar, "<init>", "(Ljava/lang/Object;)V", &[ar, a])
        .unwrap();
    assert_eq!(
        obj(vm.call_instance(ar, "get", "()Ljava/lang/Object;", &[ar]).unwrap()),
        a
    );
    assert_eq!(
        vm.call_instance(
            ar,
            "compareAndSet",
            "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            &[ar, b, b],
        )
        .unwrap(),
        Outcome::ReturnInt(0)
    );
    assert_eq!(
        vm.call_instance(
            ar,
            "compareAndSet",
            "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            &[ar, a, b],
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );

    // Unsafe CAS on the same field slot iget/iput would use.
    let class_name = vm.alloc_string("java.util.concurrent.atomic.AtomicReference");
    let cls = obj(
        vm.call_static_sig(
            "Ljava/lang/Class;",
            "forName",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[class_name],
        )
        .unwrap(),
    );
    let field_name = vm.alloc_string("value");
    let field = obj(
        vm.call_instance(
            cls,
            "getDeclaredField",
            "(Ljava/lang/String;)Ljava/lang/reflect/Field;",
            &[cls, field_name],
        )
        .unwrap(),
    );
    let offset = match vm
        .call_instance(
            unsafe_h,
            "objectFieldOffset",
            "(Ljava/lang/reflect/Field;)J",
            &[unsafe_h, field],
        )
        .unwrap()
    {
        Outcome::ReturnWide(v) => v,
        other => panic!("expected wide offset, got {other:?}"),
    };
    assert!(offset > 0);
    let (lo, hi) = (offset as u32, (offset >> 32) as u32);
    assert_eq!(
        obj(vm
            .call_instance(
                unsafe_h,
                "getObjectVolatile",
                "(Ljava/lang/Object;J)Ljava/lang/Object;",
                &[unsafe_h, ar, lo, hi],
            )
            .unwrap()),
        b
    );
    assert_eq!(
        vm.call_instance(
            unsafe_h,
            "compareAndSwapObject",
            "(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z",
            &[unsafe_h, ar, lo, hi, b, a],
        )
        .unwrap(),
        Outcome::ReturnInt(1)
    );
    assert_eq!(
        obj(vm.call_instance(ar, "get", "()Ljava/lang/Object;", &[ar]).unwrap()),
        a
    );
}
