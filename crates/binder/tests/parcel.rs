use asteroid_binder::{BINDER_TYPE_HANDLE, FlatBinderObject, Parcel, flat_proxy};

#[test]
fn u32_round_trip() {
    let mut p = Parcel::new();
    p.write_u32(0xdead_beef);
    p.write_u32(0);
    p.set_data_position(0);
    assert_eq!(p.read_u32().unwrap(), 0xdead_beef);
    assert_eq!(p.read_u32().unwrap(), 0);
}

#[test]
fn read_past_end_errors() {
    let mut p = Parcel::new();
    p.write_u32(1);
    p.set_data_position(0);
    assert!(p.read_u32().is_ok());
    assert!(p.read_u32().is_err());
}

#[test]
fn binder_object_round_trip() {
    let mut p = Parcel::new();
    let obj = FlatBinderObject {
        type_: 1,
        flags: 0,
        cookie: 0xcafe,
        binder: 0x1234,
    };
    p.write_strong_binder(&obj);
    p.set_data_position(0);
    let back = p.read_strong_binder().unwrap();
    assert_eq!(back, obj);
}

#[test]
fn parcel_with_binder_object_echo() {
    let mut p = Parcel::new();
    p.write_u32(42);
    let obj = flat_proxy(9);
    p.write_strong_binder(&obj);
    p.write_u32(7);

    let mut r = p.clone();
    r.set_data_position(0);
    assert_eq!(r.read_u32().unwrap(), 42);
    let back = r.read_strong_binder().unwrap();
    assert_eq!(back.type_, BINDER_TYPE_HANDLE);
    assert_eq!(back.binder, 9);
    assert_eq!(r.read_u32().unwrap(), 7);
}
