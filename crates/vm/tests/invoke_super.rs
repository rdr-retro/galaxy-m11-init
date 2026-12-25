use asteroid_dex::{
    ClassData, ClassDef, CodeItem, DexFile, EncodedMethod, Header, MethodRef, Proto,
};
use asteroid_vm::{Outcome, Vm};

fn const4(dest: u16, lit: u16) -> u16 {
    0x0012 | (dest << 8) | ((lit & 0xf) << 12)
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

fn code(registers: u16, ins: u16, insns: Vec<u16>) -> CodeItem {
    CodeItem {
        registers_size: registers,
        ins_size: ins,
        outs_size: 0,
        tries_size: 0,
        debug_info_off: 0,
        insns,
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: Vec::new(),
        debug_file: None,
    }
}

fn synthetic_super_dex() -> DexFile {
    let la_foo = code(1, 1, vec![const4(0, 3), 0x000f]); // const/4 v0,#3 ; return v0
    let lb_foo = code(1, 1, vec![const4(0, 7), 0x000f]); // const/4 v0,#7 ; return v0
    let mk_class = |desc: &str,
                    superclass: &str,
                    direct: Vec<EncodedMethod>,
                    virtual_methods: Vec<EncodedMethod>| ClassDef {
        class_descriptor: desc.to_string(),
        access_flags: 0x0001,
        superclass: Some(superclass.to_string()),
        interfaces: Vec::new(),
        source_file: None,
        annotations_off: 0,
        class_data: Some(ClassData {
            static_fields: Vec::new(),
            instance_fields: Vec::new(),
            direct_methods: direct,
            virtual_methods,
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
        types: vec!["Ljava/lang/Object;".into(), "LA;".into(), "LB;".into()].into(),
        protos: vec![Proto {
            shorty: "I".into(),
            return_type: "I".into(),
            parameters: Vec::new(),
        }].into(),
        fields: Default::default(),
        methods: vec![
            MethodRef {
                class_type: "LA;".into(),
                name: "foo".into(),
                proto_index: 0,
            },
            MethodRef {
                class_type: "LB;".into(),
                name: "foo".into(),
                proto_index: 0,
            },
        ].into(),
        classes: vec![
            mk_class(
                "LA;",
                "Ljava/lang/Object;",
                vec![EncodedMethod {
                    method_index: 0,
                    access_flags: 0x0009,
                    code: Some(la_foo),
                }],
                Vec::new(),
            ),
            mk_class(
                "LB;",
                "LA;",
                Vec::new(),
                vec![EncodedMethod {
                    method_index: 1,
                    access_flags: 0x0001,
                    code: Some(lb_foo),
                }],
            ),
        ].into(),
        raw: None,
    }
}

#[test]
fn invoke_super_calls_superclass_method_not_override() {
    let dex = synthetic_super_dex();
    let mut vm = Vm::new(dex.clone());
    let la_foo = dex
        .methods
        .iter()
        .position(|m| m.class_type == "LA;" && m.name == "foo")
        .unwrap() as u16;

    let b = vm.alloc_object("LB;").unwrap();
    // invoke-super {v0}, LA.foo ; move-result v0 ; return v0
    let mut insns = invoke35(0x6f, la_foo, &[0]);
    insns.extend_from_slice(&[0x000a, 0x000f]);
    let c = code(1, 1, insns);
    assert_eq!(vm.execute_code(&c, &[b]).unwrap(), Outcome::ReturnInt(3));
}

#[test]
fn invoke_virtual_calls_override() {
    let dex = synthetic_super_dex();
    let mut vm = Vm::new(dex.clone());
    let lb_foo = dex
        .methods
        .iter()
        .position(|m| m.class_type == "LB;" && m.name == "foo")
        .unwrap() as u16;

    let b = vm.alloc_object("LB;").unwrap();
    // invoke-virtual {v0}, LB.foo ; move-result v0 ; return v0
    let mut insns = invoke35(0x6e, lb_foo, &[0]);
    insns.extend_from_slice(&[0x000a, 0x000f]);
    let c = code(1, 1, insns);
    assert_eq!(vm.execute_code(&c, &[b]).unwrap(), Outcome::ReturnInt(7));
}
