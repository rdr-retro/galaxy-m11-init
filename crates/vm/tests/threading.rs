use std::sync::{Arc, Mutex};
use std::thread;

use asteroid_dex::CodeItem;
use asteroid_vm::{Outcome, Vm};

fn simple_code() -> CodeItem {
    CodeItem {
        registers_size: 2,
        ins_size: 0,
        outs_size: 0,
        tries_size: 0,
        debug_info_off: 0,
        insns: vec![
            0x0012, // const/4 v0, #0
            0x000f, // return v0
        ],
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: Vec::new(),
        debug_file: None,
    }
}

#[test]
fn two_threads_execute_dex_concurrently() {
    let dex = asteroid_dex::DexFile {
        header: asteroid_dex::Header {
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
        types: Default::default(),
        protos: Default::default(),
        fields: Default::default(),
        methods: Default::default(),
        classes: Default::default(),
        raw: None,
    };
    let vm = Arc::new(Mutex::new(Vm::new(dex)));
    let code = simple_code();

    let vm1 = Arc::clone(&vm);
    let code1 = code.clone();
    let handle1 = thread::spawn(move || {
        let mut vm = vm1.lock().unwrap();
        let result = vm.execute_code(&code1, &[]);
        assert!(result.is_ok(), "thread 1 failed: {:?}", result);
        match result.unwrap() {
            Outcome::ReturnInt(v) => assert_eq!(v, 0),
            other => panic!("unexpected outcome: {:?}", other),
        }
    });

    let vm2 = Arc::clone(&vm);
    let code2 = code;
    let handle2 = thread::spawn(move || {
        let mut vm = vm2.lock().unwrap();
        let result = vm.execute_code(&code2, &[]);
        assert!(result.is_ok(), "thread 2 failed: {:?}", result);
        match result.unwrap() {
            Outcome::ReturnInt(v) => assert_eq!(v, 0),
            other => panic!("unexpected outcome: {:?}", other),
        }
    });

    handle1.join().unwrap();
    handle2.join().unwrap();
}
