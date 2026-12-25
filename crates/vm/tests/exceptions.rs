use asteroid_dex::{
    CatchEntry, CatchHandler, ClassData, ClassDef, CodeItem, DexFile, EncodedMethod, Header,
    MethodRef, Proto, TryItem,
};
use asteroid_vm::{Outcome, Vm, VmError};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load_big() -> (DexFile, Vm) {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = DexFile::parse(&data).expect("parse classes.dex");
    let vm = Vm::new(dex.clone());
    (dex, vm)
}

fn type_idx(dex: &DexFile, desc: &str) -> u32 {
    dex.types
        .iter()
        .position(|t| t == desc)
        .unwrap_or_else(|| panic!("no type {desc} in classes.dex")) as u32
}

fn detail_message(vm: &Vm, handle: u32) -> Option<String> {
    let key = (
        "Ljava/lang/Throwable;".to_string(),
        "detailMessage".to_string(),
        "Ljava/lang/String;".to_string(),
    );
    vm.object(handle)
        .and_then(|o| o.fields.get(&key))
        .and_then(|h| vm.string_value(*h))
        .map(|s| s.to_string())
}

/// const/4 v0,#10 ; const/4 v1,#0 ; div-int v2,v0,v1 ; return v2 ;
/// handler: move-exception v0 ; return-object v0
fn div_zero_code(catch_type: Option<u32>, catch_all: bool) -> CodeItem {
    CodeItem {
        registers_size: 3,
        ins_size: 0,
        outs_size: 0,
        tries_size: 1,
        debug_info_off: 0,
        insns: vec![0xa012, 0x0012, 0x0293, 0x0100, 0x020f, 0x000d, 0x0011],
        tries: vec![TryItem {
            start_addr: 2,
            insn_count: 3,
            handler_off: 0,
        }],
        handlers: vec![CatchHandler {
            offset: 0,
            entries: match catch_type {
                Some(type_idx) => vec![CatchEntry {
                    type_idx,
                    address: 5,
                }],
                None => Vec::new(),
            },
            catch_all: catch_all.then_some(5),
        }],
        line_table: Vec::new(),
        debug_file: None,
    }
}

#[test]
fn vm_raised_arithmetic_exception_is_catchable_by_exact_type() {
    // The big framework dex never references ArithmeticException as a type;
    // the synthetic dex declares it at type index 3.
    let mut vm = Vm::new(synthetic_dex());
    let c = div_zero_code(Some(3), false);
    match vm.execute_code(&c, &[]).unwrap() {
        Outcome::ReturnObject(h) => {
            assert_eq!(vm.object_class(h), Some("Ljava/lang/ArithmeticException;"));
            assert_eq!(detail_message(&vm, h).as_deref(), Some("/ by zero"));
        }
        other => panic!("expected exception object, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn vm_raised_exception_matches_supertype_and_catch_all() {
    let (dex, mut vm) = load_big();
    // catch (RuntimeException) catches ArithmeticException (subclass).
    let c = div_zero_code(Some(type_idx(&dex, "Ljava/lang/RuntimeException;")), false);
    match vm.execute_code(&c, &[]).unwrap() {
        Outcome::ReturnObject(h) => {
            assert_eq!(vm.object_class(h), Some("Ljava/lang/ArithmeticException;"))
        }
        other => panic!("expected exception object, got {other:?}"),
    }
    // catch-all handler (no typed entries).
    let c = div_zero_code(None, true);
    match vm.execute_code(&c, &[]).unwrap() {
        Outcome::ReturnObject(h) => {
            assert_eq!(vm.object_class(h), Some("Ljava/lang/ArithmeticException;"))
        }
        other => panic!("expected exception object, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn vm_raised_exception_uncaught_when_type_does_not_match() {
    let (dex, mut vm) = load_big();
    let c = div_zero_code(Some(type_idx(&dex, "Ljava/lang/String;")), false);
    match vm.execute_code(&c, &[]) {
        Err(VmError::UncaughtException(h)) => {
            assert_eq!(vm.object_class(h), Some("Ljava/lang/ArithmeticException;"));
        }
        other => panic!("expected UncaughtException, got {other:?}"),
    }
}

fn invoke35(opcode: u16, method: u16, regs: &[u16]) -> Vec<u16> {
    let count = regs.len() as u16;
    let mut unit0 = opcode | (count << 12);
    if count == 5 {
        unit0 |= regs[4] << 8;
    }
    let mut list = 0u16;
    for (i, r) in regs.iter().take(4).enumerate() {
        list |= r << (4 * i);
    }
    vec![unit0, method, list]
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn native_raised_exception_is_catchable() {
    let (dex, mut vm) = load_big();
    let write_idx = dex
        .methods
        .iter()
        .position(|m| {
            m.class_type == "Ljava/io/ByteArrayOutputStream;" && m.name == "write" && {
                let p = &dex.protos[m.proto_index];
                format!("({}){}", p.parameters.join(""), p.return_type) == "([BII)V"
            }
        })
        .expect("BAOS.write ref") as u16;

    let baos = vm.alloc_object("Ljava/io/ByteArrayOutputStream;").unwrap();
    let buf = vm.alloc_array("[B", 1).unwrap();
    vm.array_set_at(buf, 0, b'x' as u64).unwrap();

    // v0=0 (offset), v1=5 (len > buf len) ; try { baos.write(buf,0,5) }
    // catch (ArrayIndexOutOfBoundsException) -> return exception object.
    // regs=5, ins=2 -> incoming [buf, baos] in v3, v4. Handler at pc6.
    let mut insns = vec![0x0012, 0x5012];
    insns.extend(invoke35(0x6e, write_idx, &[4, 3, 0, 1]));
    insns.push(0x000e); // return-void
    insns.push(0x000d); // move-exception v0
    insns.push(0x0011); // return-object v0
    let arr_type = type_idx(&dex, "Ljava/lang/ArrayIndexOutOfBoundsException;");
    let c = CodeItem {
        registers_size: 5,
        ins_size: 2,
        outs_size: 0,
        tries_size: 1,
        debug_info_off: 0,
        insns,
        tries: vec![TryItem {
            start_addr: 2,
            insn_count: 4,
            handler_off: 0,
        }],
        handlers: vec![CatchHandler {
            offset: 0,
            entries: vec![CatchEntry {
                type_idx: arr_type,
                address: 6,
            }],
            catch_all: None,
        }],
        line_table: Vec::new(),
        debug_file: None,
    };
    match vm.execute_code(&c, &[buf, baos]).unwrap() {
        Outcome::ReturnObject(h) => {
            assert_eq!(
                vm.object_class(h),
                Some("Ljava/lang/ArrayIndexOutOfBoundsException;")
            );
        }
        other => panic!("expected exception object, got {other:?}"),
    }
}

/// Build a minimal in-memory DEX: Callee.boom()I divides by zero with no
/// handler; Caller.run()I calls it inside try/catch(ArithmeticException)
/// and returns 99 from the handler.
fn synthetic_dex() -> DexFile {
    let boom_code = CodeItem {
        registers_size: 2,
        ins_size: 0,
        outs_size: 0,
        tries_size: 0,
        debug_info_off: 0,
        // const/4 v0,#10 ; const/4 v1,#0 ; div-int v0,v0,v1 ; return v0
        insns: vec![0xa012, 0x0012, 0x0093, 0x0100, 0x000f],
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: Vec::new(),
        debug_file: None,
    };
    let caller_code = CodeItem {
        registers_size: 1,
        ins_size: 0,
        outs_size: 0,
        tries_size: 1,
        debug_info_off: 0,
        // 0: invoke-static {} boom ; 3: move-result v0 ; 4: return v0 ;
        // 5: move-exception v0 ; 6: const/16 v0,#99 ; 8: return v0
        insns: vec![0x0071, 0, 0, 0x000a, 0x000f, 0x000d, 0x0013, 99, 0x000f],
        tries: vec![TryItem {
            start_addr: 0,
            insn_count: 5,
            handler_off: 0,
        }],
        handlers: vec![CatchHandler {
            offset: 0,
            entries: vec![CatchEntry {
                type_idx: 3,
                address: 5,
            }],
            catch_all: None,
        }],
        line_table: Vec::new(),
        debug_file: None,
    };
    let mk_class = |desc: &str, method_index: usize, code: CodeItem| ClassDef {
        class_descriptor: desc.to_string(),
        access_flags: 0x0001,
        superclass: Some("Ljava/lang/Object;".to_string()),
        interfaces: Vec::new(),
        source_file: None,
        annotations_off: 0,
        class_data: Some(ClassData {
            static_fields: Vec::new(),
            instance_fields: Vec::new(),
            direct_methods: vec![EncodedMethod {
                method_index,
                access_flags: 0x0009,
                code: Some(code),
            }],
            virtual_methods: Vec::new(),
        }),
        static_values_off: 0,
                static_values: Vec::new(),
    };
    DexFile {
        header: Header {
            file_size: 0,
            header_size: 0,
            endian_tag: 0,
            string_ids_size: 0,
            string_ids_off: 0,
            type_ids_size: 0,
            type_ids_off: 0,
            proto_ids_size: 0,
            proto_ids_off: 0,
            field_ids_size: 0,
            field_ids_off: 0,
            method_ids_size: 0,
            method_ids_off: 0,
            class_defs_size: 0,
            class_defs_off: 0,
            data_size: 0,
            data_off: 0,
        },
        strings: Default::default(),
        types: vec![
            "LCaller;".into(),
            "LCallee;".into(),
            "Ljava/lang/Object;".into(),
            "Ljava/lang/ArithmeticException;".into(),
        ].into(),
        protos: vec![Proto {
            shorty: "I".into(),
            return_type: "I".into(),
            parameters: Vec::new(),
        }].into(),
        fields: Default::default(),
        methods: vec![
            MethodRef {
                class_type: "LCallee;".into(),
                name: "boom".into(),
                proto_index: 0,
            },
            MethodRef {
                class_type: "LCaller;".into(),
                name: "run".into(),
                proto_index: 0,
            },
        ].into(),
        classes: vec![
            mk_class("LCaller;", 1, caller_code),
            mk_class("LCallee;", 0, boom_code),
        ].into(),
        raw: None,
    }
}

#[test]
fn exception_propagates_across_frames_to_caller_handler() {
    let mut vm = Vm::new(synthetic_dex());
    assert_eq!(
        vm.call_static("LCaller;", "run", &[]).unwrap(),
        Outcome::ReturnInt(99)
    );
}

#[test]
fn uncaught_vm_exception_escapes_to_host_as_object() {
    let mut vm = Vm::new(synthetic_dex());
    match vm.call_static("LCallee;", "boom", &[]) {
        Err(VmError::UncaughtException(h)) => {
            assert_eq!(vm.object_class(h), Some("Ljava/lang/ArithmeticException;"));
            assert_eq!(detail_message(&vm, h).as_deref(), Some("/ by zero"));
        }
        other => panic!("expected UncaughtException, got {other:?}"),
    }
}

fn caught_instruction(insns: Vec<u16>, ty: u32) -> CodeItem {
    let mut code = div_zero_code(Some(ty), false);
    code.registers_size = 1;
    code.ins_size = 1;
    code.outs_size = 1;
    code.tries[0].start_addr = 0;
    code.handlers[0].entries[0].address = 4;
    code.insns = insns;
    code
}

#[test]
fn asteroid_fill_prefix_preserves_tail_and_checks_bounds_before_writing() {
    let mut dex = synthetic_dex();
    dex.types
        .push("Ljava/lang/ArrayIndexOutOfBoundsException;".into());
    let mut vm = Vm::new(dex);
    // fill-array-data v0, +6; return-void; move-exception v0; return-object v0
    let mut code = caught_instruction(
        vec![0x26, 6, 0, 0x0e, 0x0d, 0x11, 0x300, 1, 3, 0, 0x0201, 0x0003],
        4,
    );
    let array = vm.alloc_array("[B", 4).unwrap();
    vm.array_set_at(array, 3, 42).unwrap();
    assert_eq!(vm.execute_code(&code, &[array]), Ok(Outcome::ReturnVoid));
    assert_eq!(
        (0..4)
            .map(|i| vm.array_get_at(array, i).unwrap())
            .collect::<Vec<_>>(),
        [1, 2, 3, 42]
    );
    let small = vm.alloc_array("[B", 2).unwrap();
    let Outcome::ReturnObject(error) = vm.execute_code(&code, &[small]).unwrap() else {
        panic!("missing exception")
    };
    assert_eq!(
        vm.object_class(error),
        Some("Ljava/lang/ArrayIndexOutOfBoundsException;")
    );
    assert_eq!(vm.array_get_at(small, 0).unwrap(), 0);
    code.insns[8] = 0;
    assert_eq!(vm.execute_code(&code, &[array]), Ok(Outcome::ReturnVoid));
    assert_eq!(vm.array_get_at(array, 0).unwrap(), 1);
}

#[test]
fn asteroid_fill_wide_and_truncated_payload() {
    let mut vm = Vm::new(synthetic_dex());
    let array = vm.alloc_array("[J", 1).unwrap();
    let mut code = caught_instruction(
        vec![
            0x26, 6, 0, 0x0e, 0x0d, 0x11, 0x300, 8, 1, 0, 0x1234, 0xabcd, 0, 0x8000,
        ],
        0,
    );
    assert_eq!(vm.execute_code(&code, &[array]), Ok(Outcome::ReturnVoid));
    assert_eq!(vm.array_get_at(array, 0).unwrap(), 0x8000_0000_abcd_1234);
    code.insns.pop();
    assert!(vm.execute_code(&code, &[array]).is_err());
    code.insns[7] = 2;
    assert!(vm.execute_code(&code, &[array]).is_err());
    assert_eq!(vm.array_get_at(array, 0).unwrap(), 0x8000_0000_abcd_1234);
}

#[test]
fn asteroid_missing_library_is_catchable_as_link_error() {
    let mut dex = synthetic_dex();
    dex.types.push("Ljava/lang/UnsatisfiedLinkError;".into());
    dex.protos.push(Proto {
        shorty: "VL".into(),
        return_type: "V".into(),
        parameters: vec!["Ljava/lang/String;".into()],
    });
    dex.methods.push(MethodRef {
        class_type: "Ljava/lang/System;".into(),
        name: "loadLibrary".into(),
        proto_index: 1,
    });
    let mut vm = Vm::new(dex);
    let name = vm.alloc_string("asteroid_missing");
    let mut insns = invoke35(0x71, 2, &[0]);
    insns.extend([0x0e, 0x0d, 0x11]);
    let code = caught_instruction(insns, 4);
    let Outcome::ReturnObject(error) = vm.execute_code(&code, &[name]).unwrap() else {
        panic!("missing library reported success")
    };
    assert_eq!(
        vm.object_class(error),
        Some("Ljava/lang/UnsatisfiedLinkError;")
    );
    assert!(detail_message(&vm, error)
        .unwrap()
        .contains("asteroid_missing"));
}

#[test]
#[cfg(target_os = "linux")]
fn asteroid_debug_reports_thread_cpu_nanos() {
    let mut vm = Vm::empty();
    let mut read = || match vm
        .call_static_sig("Landroid/os/Debug;", "threadCpuTimeNanos", "()J", &[])
        .unwrap()
    {
        Outcome::ReturnWide(n) => n,
        other => panic!("{other:?}"),
    };
    let before = read();
    // schedstat updates on scheduler ticks. A short arithmetic loop
    // can finish within a single tick on a fast release build.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    assert!(before >= 0);
    while read() == before {
        assert!(std::time::Instant::now() < deadline, "CPU counter stalled");
        for i in 0..10_000 {
            std::hint::black_box(i);
        }
    }
    assert!(read() > before);
}
