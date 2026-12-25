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

fn call_dd(vm: &mut Vm, cls: &str, x: f64, dir: f64) -> f64 {
    let mut args: Vec<u32> = d_arg(x).to_vec();
    args.extend_from_slice(&d_arg(dir));
    match vm.call_static(cls, "nextAfter", &args).unwrap() {
        Outcome::ReturnWide(bits) => f64::from_bits(bits as u64),
        _ => panic!("{cls}.nextAfter must return D"),
    }
}

fn call_ff(vm: &mut Vm, cls: &str, x: f32, dir: f32) -> f32 {
    match vm
        .call_static_sig(cls, "nextAfter", "(F)F", &[x.to_bits(), dir.to_bits()])
        .unwrap()
    {
        Outcome::ReturnInt(bits) => f32::from_bits(bits as u32),
        _ => panic!("{cls}.nextAfter must return F"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn math_next_after_moves_toward_direction() {
    let mut vm = load();
    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", 1.0, 2.0),
        f64::from_bits(1.0f64.to_bits() + 1)
    );
    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", 1.0, 0.5),
        f64::from_bits(1.0f64.to_bits() - 1)
    );
    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", -1.0, 2.0),
        f64::from_bits((-1.0f64).to_bits() - 1)
    );
    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", -1.0, -2.0),
        f64::from_bits((-1.0f64).to_bits() + 1)
    );

    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", 0.0, 1.0),
        f64::from_bits(1)
    );
    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", -0.0, -1.0),
        -f64::from_bits(1)
    );
    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", 0.0, f64::INFINITY),
        f64::from_bits(1)
    );
    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", 0.0, f64::NEG_INFINITY),
        -f64::from_bits(1)
    );

    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", f64::MAX, f64::INFINITY),
        f64::INFINITY
    );
    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", f64::INFINITY, 0.0),
        f64::MAX
    );
    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", f64::NEG_INFINITY, 0.0),
        -f64::MAX
    );
    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/Math;", -1.0, f64::INFINITY),
        f64::from_bits((-1.0f64).to_bits() - 1)
    );

    assert!(call_dd(&mut vm, "Ljava/lang/Math;", f64::NAN, 1.0).is_nan());
    assert!(call_dd(&mut vm, "Ljava/lang/Math;", 1.0, f64::NAN).is_nan());
    assert_eq!(call_dd(&mut vm, "Ljava/lang/Math;", 1.0, 1.0), 1.0);

    assert_eq!(
        call_ff(&mut vm, "Ljava/lang/Math;", 1.0, 2.0),
        f32::from_bits(1.0f32.to_bits() + 1)
    );
    assert_eq!(
        call_ff(&mut vm, "Ljava/lang/Math;", 1.0, 0.5),
        f32::from_bits(1.0f32.to_bits() - 1)
    );
    assert_eq!(
        call_ff(&mut vm, "Ljava/lang/Math;", 0.0, -1.0),
        -f32::from_bits(1)
    );
    assert_eq!(
        call_ff(&mut vm, "Ljava/lang/Math;", f32::INFINITY, 0.0),
        f32::MAX
    );
    assert_eq!(
        call_ff(&mut vm, "Ljava/lang/Math;", f32::MAX, f32::INFINITY),
        f32::INFINITY
    );

    assert_eq!(
        call_dd(&mut vm, "Ljava/lang/StrictMath;", 1.0, 2.0),
        f64::from_bits(1.0f64.to_bits() + 1)
    );
    assert_eq!(
        call_ff(&mut vm, "Ljava/lang/StrictMath;", 0.0, -1.0),
        -f32::from_bits(1)
    );
}
