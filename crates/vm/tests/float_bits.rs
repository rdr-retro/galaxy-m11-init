use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn call_int_f(vm: &mut Vm, name: &str, x: f32) -> i32 {
    match vm
        .call_static("Ljava/lang/Float;", name, &[x.to_bits()])
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        _ => panic!("Float.{name} must return I"),
    }
}

fn call_float_i(vm: &mut Vm, name: &str, bits: u32) -> f32 {
    match vm.call_static("Ljava/lang/Float;", name, &[bits]).unwrap() {
        Outcome::ReturnInt(v) => f32::from_bits(v as u32),
        _ => panic!("Float.{name} must return F"),
    }
}

fn call_long_d(vm: &mut Vm, name: &str, x: f64) -> i64 {
    let bits = x.to_bits();
    let args = [bits as u32, (bits >> 32) as u32];
    match vm.call_static("Ljava/lang/Double;", name, &args).unwrap() {
        Outcome::ReturnWide(v) => v,
        _ => panic!("Double.{name} must return J"),
    }
}

fn call_double_j(vm: &mut Vm, name: &str, bits: u64) -> f64 {
    let args = [bits as u32, (bits >> 32) as u32];
    match vm.call_static("Ljava/lang/Double;", name, &args).unwrap() {
        Outcome::ReturnWide(v) => f64::from_bits(v as u64),
        _ => panic!("Double.{name} must return D"),
    }
}

fn call_bool_d(vm: &mut Vm, name: &str, x: f64) -> bool {
    let bits = x.to_bits();
    let args = [bits as u32, (bits >> 32) as u32];
    match vm.call_static("Ljava/lang/Double;", name, &args).unwrap() {
        Outcome::ReturnInt(v) => v != 0,
        _ => panic!("Double.{name} must return Z"),
    }
}

fn call_bool_f(vm: &mut Vm, name: &str, x: f32) -> bool {
    match vm
        .call_static("Ljava/lang/Float;", name, &[x.to_bits()])
        .unwrap()
    {
        Outcome::ReturnInt(v) => v != 0,
        _ => panic!("Float.{name} must return Z"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn float_double_bit_conversions() {
    let mut vm = load();

    assert_eq!(call_int_f(&mut vm, "floatToIntBits", 0.0), 0);
    assert_eq!(call_int_f(&mut vm, "floatToIntBits", -0.0), i32::MIN);
    assert_eq!(
        call_int_f(&mut vm, "floatToIntBits", f32::NAN),
        0x7FC00000u32 as i32
    );
    let noisy_nan = f32::from_bits(0x7FC00001);
    assert_eq!(
        call_int_f(&mut vm, "floatToIntBits", noisy_nan),
        0x7FC00000u32 as i32
    );
    assert_eq!(
        call_int_f(&mut vm, "floatToRawIntBits", noisy_nan),
        0x7FC00001u32 as i32
    );
    assert_eq!(
        call_int_f(&mut vm, "floatToRawIntBits", f32::INFINITY),
        f32::INFINITY.to_bits() as i32
    );

    assert_eq!(call_float_i(&mut vm, "intBitsToFloat", 0x3F800000), 1.0);
    assert_eq!(call_float_i(&mut vm, "intBitsToFloat", 0x80000000), -0.0);
    assert_eq!(
        call_float_i(&mut vm, "intBitsToFloat", 0x7FC00001).to_bits(),
        0x7FC00001
    );

    assert_eq!(call_long_d(&mut vm, "doubleToLongBits", 0.0), 0);
    assert_eq!(call_long_d(&mut vm, "doubleToLongBits", -0.0), i64::MIN);
    assert_eq!(
        call_long_d(&mut vm, "doubleToLongBits", f64::NAN),
        0x7FF8_0000_0000_0000u64 as i64
    );
    let noisy_nan_d = f64::from_bits(0x7FF8000000000001);
    assert_eq!(
        call_long_d(&mut vm, "doubleToLongBits", noisy_nan_d),
        0x7FF8_0000_0000_0000u64 as i64
    );
    assert_eq!(
        call_long_d(&mut vm, "doubleToRawLongBits", noisy_nan_d),
        0x7FF8000000000001u64 as i64
    );

    assert_eq!(
        call_double_j(&mut vm, "longBitsToDouble", 0x3FF0000000000000),
        1.0
    );
    assert_eq!(
        call_double_j(&mut vm, "longBitsToDouble", 0x8000000000000000),
        -0.0
    );

    assert!(call_bool_f(&mut vm, "isNaN", f32::NAN));
    assert!(!call_bool_f(&mut vm, "isNaN", 1.0));
    assert!(call_bool_f(&mut vm, "isInfinite", f32::INFINITY));
    assert!(!call_bool_f(&mut vm, "isInfinite", f32::MAX));
    assert!(call_bool_d(&mut vm, "isNaN", f64::NAN));
    assert!(!call_bool_d(&mut vm, "isNaN", 1.0));
    assert!(call_bool_d(&mut vm, "isInfinite", f64::NEG_INFINITY));
    assert!(!call_bool_d(&mut vm, "isInfinite", f64::MAX));
}
