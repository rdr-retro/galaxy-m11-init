use asteroid_binder::{
    BINDER_TYPE_BINDER, BINDER_TYPE_HANDLE, BC_TRANSACTION, BR_OKAY, BR_TRANSACTION, BR_REPLY,
    FLAT_BINDER_OBJECT_SIZE, SVC_MGR_ADD_SERVICE, SVC_MGR_CHECK_SERVICE,
};

#[test]
fn protocol_constants() {
    assert_eq!(BC_TRANSACTION, 0);
    assert_eq!(BR_OKAY, 0x784f);
    assert_eq!(BR_TRANSACTION, 0x7258);
    assert_eq!(BR_REPLY, 0x7259);
    assert_eq!(BINDER_TYPE_BINDER, 1);
    assert_eq!(BINDER_TYPE_HANDLE, 2);
    assert_eq!(SVC_MGR_ADD_SERVICE, 1);
    assert_eq!(SVC_MGR_CHECK_SERVICE, 2);
    assert_eq!(FLAT_BINDER_OBJECT_SIZE, 20);
}
