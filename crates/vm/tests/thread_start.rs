use asteroid_dex::{
    ClassData, ClassDef, CodeItem, EncodedField, EncodedMethod, FieldRef, MethodRef, Proto,
};
use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let mut dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    // ASTEROID test class added to the in-memory fixture only. Record
    // both observations from run(), before a fast thread can terminate.
    let probe = "LTestThread;";
    let thread = "Ljava/lang/Thread;";
    let method = dex.methods.len();
    let field = dex.fields.len();
    for (class, name, ret) in [
        (probe, "run", "V"),
        (thread, "currentThread", thread),
        (thread, "isAlive", "Z"),
    ] {
        dex.methods.push(MethodRef {
            class_type: class.into(),
            name: name.into(),
            proto_index: dex.protos.len(),
        });
        dex.protos.push(Proto {
            shorty: ret[..1].into(),
            return_type: ret.into(),
            parameters: vec![],
        });
    }
    for (name, ty) in [("observed", thread), ("alive", "Z")] {
        dex.fields.push(FieldRef {
            class_type: probe.into(),
            name: name.into(),
            field_type: ty.into(),
        });
    }
    let code = CodeItem {
        registers_size: 2,
        ins_size: 1,
        outs_size: 1,
        tries_size: 0,
        debug_info_off: 0,
        insns: vec![
            0x0071,
            (method + 1).try_into().unwrap(),
            0,
            0x000c, // v0 = currentThread()
            0x0069,
            field.try_into().unwrap(), // sput-object
            0x106e,
            (method + 2).try_into().unwrap(),
            1,
            0x000a, // v0 = this.isAlive()
            0x006a,
            (field + 1).try_into().unwrap(),
            0x000e,
        ],
        tries: vec![],
        handlers: vec![],
        line_table: vec![],
        debug_file: None,
    };
    dex.classes.push(ClassDef {
        class_descriptor: probe.into(),
        access_flags: 1,
        superclass: Some(thread.into()),
        interfaces: vec![],
        source_file: None,
        annotations_off: 0,
        static_values_off: 0,
        static_values: vec![],
        class_data: Some(ClassData {
            static_fields: (field..field + 2)
                .map(|field_index| EncodedField {
                    field_index,
                    access_flags: 9,
                })
                .collect(),
            virtual_methods: vec![EncodedMethod {
                method_index: method,
                access_flags: 1,
                code: Some(code),
            }],
            ..Default::default()
        }),
    });
    Vm::new(dex)
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn thread_start_and_join() {
    let mut vm = load();

    // Create a ThreadGroup: new ThreadGroup(null, "system")
    let group = vm
        .alloc_object("Ljava/lang/ThreadGroup;")
        .expect("alloc ThreadGroup");
    let group_name = vm.alloc_string("system");
    vm.call_instance(
        group,
        "<init>",
        "(Ljava/lang/ThreadGroup;Ljava/lang/String;)V",
        &[group, 0, group_name],
    )
    .expect("ThreadGroup.<init>");

    // Create a Thread: new Thread(group, "test-thread")
    let parent = vm
        .call_static("Ljava/lang/Thread;", "currentThread", &[])
        .unwrap();
    let thread = vm.alloc_object("LTestThread;").expect("alloc Thread");
    let thread_name = vm.alloc_string("test-thread");
    vm.call_instance(
        thread,
        "<init>",
        "(Ljava/lang/ThreadGroup;Ljava/lang/String;)V",
        &[thread, group, thread_name],
    )
    .expect("Thread.<init>");

    assert_eq!(
        vm.call_instance(thread, "isAlive", "()Z", &[thread])
            .unwrap(),
        Outcome::ReturnInt(0)
    );
    vm.call_instance(thread, "start", "()V", &[thread])
        .expect("Thread.start");
    assert_eq!(
        vm.get_static("LTestThread;", "alive", "Z"),
        1,
        "isAlive during run"
    );
    assert_eq!(
        vm.get_static("LTestThread;", "observed", "Ljava/lang/Thread;"),
        thread,
        "worker identity"
    );
    assert_eq!(
        vm.call_static("Ljava/lang/Thread;", "currentThread", &[])
            .unwrap(),
        parent
    );

    // Thread.join() should wait for the thread to complete
    let join_result = vm
        .call_instance(thread, "join", "()V", &[thread])
        .expect("Thread.join");
    match join_result {
        Outcome::ReturnVoid => {}
        other => panic!("join must return V, got {other:?}"),
    }

    // Thread should not be alive after join
    let alive = vm
        .call_instance(thread, "isAlive", "()Z", &[thread])
        .expect("Thread.isAlive after join");
    match alive {
        Outcome::ReturnInt(v) => assert_eq!(v, 0, "thread should not be alive after join"),
        other => panic!("isAlive must return Z, got {other:?}"),
    }
}
