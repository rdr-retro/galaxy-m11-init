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

fn call_i(vm: &mut Vm, cls: &str, name: &str, x: f64) -> i32 {
    match vm.call_static_sig(cls, name, "(D)I", &d_arg(x)).unwrap() {
        Outcome::ReturnInt(v) => v,
        _ => panic!("{cls}.{name} must return I"),
    }
}

fn call_if(vm: &mut Vm, cls: &str, name: &str, x: f32) -> i32 {
    match vm
        .call_static_sig(cls, name, "(F)I", &[x.to_bits()])
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        _ => panic!("{cls}.{name} must return I"),
    }
}

fn call_scalb_d(vm: &mut Vm, cls: &str, x: f64, n: i32) -> f64 {
    let mut args: Vec<u32> = d_arg(x).to_vec();
    args.push(n as u32);
    match vm.call_static_sig(cls, "scalb", "(DI)D", &args).unwrap() {
        Outcome::ReturnWide(bits) => f64::from_bits(bits as u64),
        _ => panic!("{cls}.scalb must return D"),
    }
}

fn call_scalb_f(vm: &mut Vm, cls: &str, x: f32, n: i32) -> f32 {
    match vm
        .call_static_sig(cls, "scalb", "(FI)F", &[x.to_bits(), n as u32])
        .unwrap()
    {
        Outcome::ReturnInt(bits) => f32::from_bits(bits as u32),
        _ => panic!("{cls}.scalb must return F"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn math_get_exponent_and_scalb() {
    let mut vm = load();
    assert_eq!(call_i(&mut vm, "Ljava/lang/Math;", "getExponent", 1.0), 0);
    assert_eq!(call_i(&mut vm, "Ljava/lang/Math;", "getExponent", 2.0), 1);
    assert_eq!(call_i(&mut vm, "Ljava/lang/Math;", "getExponent", 0.5), -1);
    assert_eq!(
        call_i(&mut vm, "Ljava/lang/Math;", "getExponent", 0.0),
        -1023
    );
    assert_eq!(
        call_i(&mut vm, "Ljava/lang/Math;", "getExponent", -1024.0),
        10
    );
    assert_eq!(
        call_i(
            &mut vm,
            "Ljava/lang/Math;",
            "getExponent",
            f64::MIN_POSITIVE
        ),
        -1022
    );
    assert_eq!(
        call_i(
            &mut vm,
            "Ljava/lang/Math;",
            "getExponent",
            f64::from_bits(1)
        ),
        -1022
    );
    assert_eq!(
        call_i(&mut vm, "Ljava/lang/Math;", "getExponent", f64::MAX),
        1023
    );
    assert_eq!(
        call_i(&mut vm, "Ljava/lang/Math;", "getExponent", f64::NAN),
        1023
    );
    assert_eq!(
        call_i(&mut vm, "Ljava/lang/Math;", "getExponent", f64::INFINITY),
        1023
    );

    assert_eq!(call_if(&mut vm, "Ljava/lang/Math;", "getExponent", 1.0), 0);
    assert_eq!(
        call_if(&mut vm, "Ljava/lang/Math;", "getExponent", 0.0),
        -127
    );
    assert_eq!(
        call_if(
            &mut vm,
            "Ljava/lang/Math;",
            "getExponent",
            f32::MIN_POSITIVE
        ),
        -126
    );
    assert_eq!(
        call_if(&mut vm, "Ljava/lang/Math;", "getExponent", f32::MAX),
        127
    );
    assert_eq!(
        call_if(&mut vm, "Ljava/lang/Math;", "getExponent", f32::NAN),
        127
    );
    assert_eq!(
        call_if(&mut vm, "Ljava/lang/Math;", "getExponent", f32::INFINITY),
        127
    );

    assert_eq!(call_scalb_d(&mut vm, "Ljava/lang/Math;", 1.0, 10), 1024.0);
    assert_eq!(call_scalb_d(&mut vm, "Ljava/lang/Math;", 1.0, -1), 0.5);
    assert_eq!(call_scalb_d(&mut vm, "Ljava/lang/Math;", -8.0, 3), -64.0);
    assert_eq!(call_scalb_d(&mut vm, "Ljava/lang/Math;", 0.0, 100), 0.0);
    assert_eq!(
        call_scalb_d(&mut vm, "Ljava/lang/Math;", 1.0, 1024),
        f64::INFINITY
    );
    assert_eq!(call_scalb_d(&mut vm, "Ljava/lang/Math;", 1.0, -1100), 0.0);
    assert_eq!(
        call_scalb_d(&mut vm, "Ljava/lang/Math;", f64::MAX, 1),
        f64::INFINITY
    );
    assert_eq!(
        call_scalb_d(&mut vm, "Ljava/lang/Math;", f64::MIN_POSITIVE, -1),
        f64::MIN_POSITIVE / 2.0
    );

    assert_eq!(call_scalb_f(&mut vm, "Ljava/lang/Math;", 1.0, 5), 32.0);
    assert_eq!(call_scalb_f(&mut vm, "Ljava/lang/Math;", 1.0, -3), 0.125);
    assert_eq!(call_scalb_f(&mut vm, "Ljava/lang/Math;", 0.0, 100), 0.0);
    assert_eq!(
        call_scalb_f(&mut vm, "Ljava/lang/Math;", f32::MAX, 1),
        f32::INFINITY
    );

    assert_eq!(
        call_i(&mut vm, "Ljava/lang/StrictMath;", "getExponent", 2.0),
        1
    );
    assert_eq!(
        call_scalb_d(&mut vm, "Ljava/lang/StrictMath;", 1.0, 10),
        1024.0
    );
    assert_eq!(
        call_if(&mut vm, "Ljava/lang/StrictMath;", "getExponent", 0.0),
        -127
    );
}
