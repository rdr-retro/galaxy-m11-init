use asteroid_dex::{ClassData, ClassDef, DexFile, EncodedField, FieldRef, Header};
use asteroid_vm::Vm;

fn holder_dex() -> DexFile {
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
        types: vec!["Ljava/lang/Object;".into(), "LHolder;".into(), "[I".into()].into(),
        protos: Default::default(),
        fields: vec![FieldRef {
            class_type: "LHolder;".into(),
            field_type: "[I".into(),
            name: "value".into(),
        }].into(),
        methods: Default::default(),
        classes: vec![ClassDef {
            class_descriptor: "LHolder;".into(),
            access_flags: 0x0001,
            superclass: Some("Ljava/lang/Object;".into()),
            interfaces: Vec::new(),
            source_file: None,
            annotations_off: 0,
            class_data: Some(ClassData {
                static_fields: vec![EncodedField {
                    field_index: 0,
                    access_flags: 0x0009,
                }],
                instance_fields: Vec::new(),
                direct_methods: Vec::new(),
                virtual_methods: Vec::new(),
            }),
            static_values_off: 0,
                static_values: Vec::new(),
        }].into(),
        raw: None,
    }
}

#[test]
fn gc_keeps_large_array_alive_through_static_root() {
    let mut vm = Vm::new(holder_dex());
    let arr = vm.alloc_array("[I", 200_000).unwrap();
    for i in 0..200_000u32 {
        vm.array_set_at(arr, i as usize, i as u64).unwrap();
    }

    vm.set_static("LHolder;", "value", "[I", arr);
    vm.gc();

    assert_eq!(vm.get_static("LHolder;", "value", "[I"), arr);
    assert_eq!(vm.array_get_at(arr, 0).unwrap(), 0);
    assert_eq!(vm.array_get_at(arr, 199_999).unwrap(), 199_999);
}
