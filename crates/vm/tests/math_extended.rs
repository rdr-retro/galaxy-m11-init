use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn d_arg(x: f64) -> [u32; 2] {
    let bits = x.to_bits();
    [bits as u32, (bits >> 32) as u32]
}

fn call_d(vm: &mut Vm, cls: &str, name: &str, x: f64) -> f64 {
    match vm.call_static_sig(cls, name, "(D)D", &d_arg(x)).unwrap() {
        Outcome::ReturnWide(bits) => f64::from_bits(bits as u64),
        _ => panic!("{cls}.{name} must return D"),
    }
}

fn assert_close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() <= 1e-15, "{actual} != {expected}");
}

fn call_f(vm: &mut Vm, cls: &str, name: &str, x: f32) -> f32 {
    match vm
        .call_static_sig(cls, name, "(F)F", &[x.to_bits()])
        .unwrap()
    {
        Outcome::ReturnInt(bits) => f32::from_bits(bits as u32),
        _ => panic!("{cls}.{name} must return F"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn math_inverse_hyperbolic_and_adjacent_values() {
    let mut vm = load();
    assert_eq!(call_d(&mut vm, "Ljava/lang/Math;", "asinh", 0.0), 0.0);
    assert_close(
        call_d(&mut vm, "Ljava/lang/Math;", "asinh", 1.0),
        (1.0 + 2.0f64.sqrt()).ln(),
    );
    assert_eq!(call_d(&mut vm, "Ljava/lang/Math;", "acosh", 1.0), 0.0);
    assert_close(
        call_d(&mut vm, "Ljava/lang/Math;", "acosh", 2.0),
        (2.0 + 3.0f64.sqrt()).ln(),
    );
    assert_eq!(call_d(&mut vm, "Ljava/lang/Math;", "atanh", 0.0), 0.0);
    assert_close(
        call_d(&mut vm, "Ljava/lang/Math;", "atanh", 0.5),
        0.5_f64 * (1.5_f64 / 0.5_f64).ln(),
    );

    assert_eq!(
        call_d(&mut vm, "Ljava/lang/Math;", "nextUp", 0.0),
        f64::from_bits(1)
    );
    assert_eq!(
        call_d(&mut vm, "Ljava/lang/Math;", "nextDown", 0.0),
        -f64::from_bits(1)
    );
    assert_eq!(
        call_d(&mut vm, "Ljava/lang/Math;", "nextUp", 1.0),
        f64::from_bits(1.0f64.to_bits() + 1)
    );
    assert_eq!(
        call_d(&mut vm, "Ljava/lang/Math;", "nextDown", 1.0),
        f64::from_bits(1.0f64.to_bits() - 1)
    );
    assert_eq!(
        call_d(&mut vm, "Ljava/lang/Math;", "nextUp", -1.0),
        f64::from_bits((-1.0f64).to_bits() - 1)
    );
    assert_eq!(
        call_d(&mut vm, "Ljava/lang/Math;", "nextDown", -1.0),
        f64::from_bits((-1.0f64).to_bits() + 1)
    );

    assert_eq!(
        call_f(&mut vm, "Ljava/lang/Math;", "nextUp", 0.0),
        f32::from_bits(1)
    );
    assert_eq!(
        call_f(&mut vm, "Ljava/lang/Math;", "nextDown", -0.0),
        -f32::from_bits(1)
    );
    assert_eq!(
        call_f(&mut vm, "Ljava/lang/Math;", "nextUp", 1.0),
        f32::from_bits(1.0f32.to_bits() + 1)
    );

    // StrictMath mirrors Math for these methods.
    assert_close(
        call_d(&mut vm, "Ljava/lang/StrictMath;", "asinh", 1.0),
        (1.0 + 2.0f64.sqrt()).ln(),
    );
    assert_eq!(
        call_d(&mut vm, "Ljava/lang/StrictMath;", "nextUp", 1.0),
        f64::from_bits(1.0f64.to_bits() + 1)
    );
    assert_eq!(
        call_f(&mut vm, "Ljava/lang/StrictMath;", "nextDown", -0.0),
        -f32::from_bits(1)
    );
}
