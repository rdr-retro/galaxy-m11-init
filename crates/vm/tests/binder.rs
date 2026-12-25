use asteroid_binder::Binder;
use asteroid_vm::Vm;

struct EchoService;
impl Binder for EchoService {
    fn on_transact(
        &mut self,
        _code: u32,
        data: &[u8],
        reply: &mut Vec<u8>,
    ) -> Result<(), asteroid_binder::BinderError> {
        reply.extend_from_slice(data);
        Ok(())
    }
}

fn empty_dex() -> asteroid_dex::DexFile {
    use asteroid_dex::Header;
    asteroid_dex::DexFile {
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
        types: Default::default(),
        protos: Default::default(),
        fields: Default::default(),
        methods: Default::default(),
        classes: Default::default(), raw: None,
    }
}

#[test]
fn binder_transact_routes_to_local_object() {
    let dex = empty_dex();
    let mut vm = Vm::new(dex);
    let handle = vm.binder_driver_mut().register_local(Box::new(EchoService));

    let mut reply = Vec::new();
    vm.binder_driver_mut()
        .transact(handle, 42, b"hello binder", &mut reply)
        .unwrap();
    assert_eq!(reply, b"hello binder");
}

#[test]
fn binder_bad_handle_errors() {
    let dex = empty_dex();
    let mut vm = Vm::new(dex);
    let mut reply = Vec::new();
    let err = vm
        .binder_driver_mut()
        .transact(9999, 0, b"", &mut reply)
        .unwrap_err();
    assert!(matches!(err, asteroid_binder::BinderError::BadHandle));
}
