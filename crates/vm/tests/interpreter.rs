use asteroid_dex::CodeItem;
use asteroid_vm::{execute, execute_with_limit, Outcome, VmError};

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

#[test]
fn computes_add_then_multiply_by_literal() {
    // v0 = v2 + v3 ; v0 *= 3 ; return v0      (regs=4, ins=2 -> params in v2,v3)
    // add-int v0, v2, v3                      23x: AA=0, BB=2, CC=3
    // mul-int/lit8 v0, v0, #3                 22b: AA=0, BB=0, CC=3
    // return v0                               11x: AA=0
    let c = code(4, 2, vec![0x0090, 0x0302, 0x00da, 0x0300, 0x000f]);
    assert_eq!(execute(&c, &[7, 6]), Ok(Outcome::ReturnInt(39)));
}

#[test]
fn loop_sums_down_to_one() {
    // v0 = 0 (sum) ; v1 = v2 (i = n)          regs=3, ins=1 -> param in v2
    // loop: if-lez v1, exit                   21t at pc2, target pc9 (+7)
    //       add-int v0, v0, v1                23x at pc4
    //       add-int/lit8 v1, v1, #-1          22b at pc6
    //       goto loop                         10t at pc8, offset -6
    // exit: return v0                         11x at pc9
    let c = code(
        3,
        1,
        vec![
            0x0012, // const/4 v0, #0
            0x2101, // move v1, v2
            0x013d, 0x0007, // if-lez v1, +7
            0x0090, 0x0100, // add-int v0, v0, v1
            0x01d8, 0xff01, // add-int/lit8 v1, v1, #-1
            0xfa28, // goto -6
            0x000f, // return v0
        ],
    );
    assert_eq!(execute(&c, &[5]), Ok(Outcome::ReturnInt(15)));
    assert_eq!(execute(&c, &[0]), Ok(Outcome::ReturnInt(0)));
}

#[test]
fn wide_constant_and_long_arithmetic() {
    // const-wide v0, #0x0123456789abcdef   51l (5 units)
    // const-wide/16 v2, #-1                21s (2 units)
    // add-long v0, v0, v2                  23x (2 units)
    // return-wide v0                       11x
    let c = code(
        4,
        0,
        vec![
            0x0018, 0xcdef, 0x89ab, 0x4567, 0x0123, //
            0x0216, 0xffff, //
            0x009b, 0x0200, //
            0x0010,
        ],
    );
    assert_eq!(
        execute(&c, &[]),
        Ok(Outcome::ReturnWide(0x0123_4567_89ab_cdee))
    );
}

#[test]
fn division_by_zero_is_arithmetic_error() {
    // const/4 v0, #10 ; const/4 v1, #0 ; div-int v0, v0, v1 ; return v0
    let c = code(2, 0, vec![0xa012, 0x0012, 0x0093, 0x0100, 0x000f]);
    // Uncaught: surfaces as a Java ArithmeticException object, not the
    // internal VmError::Arithmetic.
    assert!(matches!(
        execute(&c, &[]),
        Err(VmError::UncaughtException(_))
    ));
}

#[test]
fn step_limit_stops_infinite_loop() {
    // goto +0 forever
    let c = code(1, 0, vec![0x0028]);
    assert_eq!(
        execute_with_limit(&c, &[], 100),
        Err(VmError::StepLimitExceeded { limit: 100 })
    );
}

#[test]
fn unsupported_opcode_is_reported() {
    // const-string is not executed yet (needs the heap/object model)
    let c = code(2, 0, vec![0x011a, 0x0000, 0x000e]);
    assert_eq!(
        execute(&c, &[]),
        Err(VmError::UnsupportedOpcode {
            opcode: 0x1a,
            pc: 0
        })
    );
}

fn push_i32(v: &mut Vec<u16>, x: i32) {
    v.push(x as u32 as u16);
    v.push((x as u32 >> 16) as u16);
}

#[test]
fn packed_switch_dispatches_by_range() {
    // addr0: packed-switch v1, +6 (payload at 6); fallthrough returns 0,
    // cases 10/11/12 return 1/2/3. (regs=2, ins=1 -> param in v1)
    let mut insns = vec![0x012b, 6, 0, 0x0012, 0x000f, 0x0000];
    // payload at 6: ident, size=3, first_key=10, targets 16/18/20 (rel. to pc0)
    insns.push(0x0100);
    insns.push(3);
    push_i32(&mut insns, 10);
    push_i32(&mut insns, 16);
    push_i32(&mut insns, 18);
    push_i32(&mut insns, 20);
    // bodies at 16, 18, 20
    insns.extend([0x1012, 0x000f, 0x2012, 0x000f, 0x3012, 0x000f]);
    let c = code(2, 1, insns);
    assert_eq!(execute(&c, &[10]), Ok(Outcome::ReturnInt(1)));
    assert_eq!(execute(&c, &[11]), Ok(Outcome::ReturnInt(2)));
    assert_eq!(execute(&c, &[12]), Ok(Outcome::ReturnInt(3)));
    assert_eq!(execute(&c, &[99]), Ok(Outcome::ReturnInt(0)));
    assert_eq!(execute(&c, &[9]), Ok(Outcome::ReturnInt(0)));
}

#[test]
fn sparse_switch_dispatches_by_key_lookup() {
    // addr0: sparse-switch v1, +6; fallthrough returns 0,
    // keys -5/42/1000 return 1/2/3.
    let mut insns = vec![0x012c, 6, 0, 0x0012, 0x000f, 0x0000];
    // payload at 6: ident, size=3, keys..., targets 20/22/24 (rel. to pc0)
    insns.push(0x0200);
    insns.push(3);
    push_i32(&mut insns, -5);
    push_i32(&mut insns, 42);
    push_i32(&mut insns, 1000);
    push_i32(&mut insns, 20);
    push_i32(&mut insns, 22);
    push_i32(&mut insns, 24);
    // bodies at 20, 22, 24
    insns.extend([0x1012, 0x000f, 0x2012, 0x000f, 0x3012, 0x000f]);
    let c = code(2, 1, insns);
    assert_eq!(execute(&c, &[(-5i32) as u32]), Ok(Outcome::ReturnInt(1)));
    assert_eq!(execute(&c, &[42]), Ok(Outcome::ReturnInt(2)));
    assert_eq!(execute(&c, &[1000]), Ok(Outcome::ReturnInt(3)));
    assert_eq!(execute(&c, &[7]), Ok(Outcome::ReturnInt(0)));
}

#[test]
fn float_arithmetic_and_neg() {
    // add-float v0, v1, v2 ; return v0   (regs=3, ins=2 -> v1,v2 = inputs)
    let c = code(3, 2, vec![0x00a6, 0x0201, 0x000f]);
    let r = execute(&c, &[1.5f32.to_bits(), 2.25f32.to_bits()]).unwrap();
    assert_eq!(r, Outcome::ReturnInt(3.75f32.to_bits() as i32));

    // div-float v0, v1, v2 by zero -> +Inf (Java semantics, no exception)
    let c = code(3, 2, vec![0x00a9, 0x0201, 0x000f]);
    let r = execute(&c, &[1.0f32.to_bits(), 0.0f32.to_bits()]).unwrap();
    assert_eq!(r, Outcome::ReturnInt(f32::INFINITY.to_bits() as i32));

    // neg-float v0, v1
    let c = code(2, 1, vec![0x107f, 0x000f]);
    let r = execute(&c, &[1.5f32.to_bits()]).unwrap();
    assert_eq!(r, Outcome::ReturnInt((-1.5f32).to_bits() as i32));

    // mul-float/2addr v1, v2 ; move v0, v1 ; return v0
    let c = code(3, 2, vec![0x21c8, 0x1001, 0x000f]);
    let r = execute(&c, &[3.0f32.to_bits(), 2.0f32.to_bits()]).unwrap();
    assert_eq!(r, Outcome::ReturnInt(6.0f32.to_bits() as i32));
}

#[test]
fn double_arithmetic_wide() {
    // add-double v0, v2, v4 ; return-wide v0  (regs=6, ins=4 -> pairs v2/v3, v4/v5)
    let in1 = 1.5f64.to_bits();
    let in2 = 2.25f64.to_bits();
    let c = code(6, 4, vec![0x00ab, 0x0402, 0x0010]);
    let r = execute(
        &c,
        &[
            in1 as u32,
            (in1 >> 32) as u32,
            in2 as u32,
            (in2 >> 32) as u32,
        ],
    )
    .unwrap();
    assert_eq!(r, Outcome::ReturnWide(3.75f64.to_bits() as i64));
}

#[test]
fn float_double_conversions() {
    // int-to-float v0, v1 ; float-to-int v0, v0 ; return v0
    let c = code(2, 1, vec![0x1082, 0x0087, 0x000f]);
    assert_eq!(execute(&c, &[3]), Ok(Outcome::ReturnInt(3)));
    assert_eq!(execute(&c, &[(-7i32) as u32]), Ok(Outcome::ReturnInt(-7)));

    // long-to-double v0, v2 ; return-wide v0   (regs=4, ins=2 -> v2/v3)
    let c = code(4, 2, vec![0x2086, 0x0010]);
    assert_eq!(
        execute(&c, &[42, 0]),
        Ok(Outcome::ReturnWide(42.0f64.to_bits() as i64))
    );

    // double-to-int of 1e30 saturates to i32::MAX (Java semantics)
    let bits = 1e30f64.to_bits();
    let c = code(4, 2, vec![0x208a, 0x000f]);
    assert_eq!(
        execute(&c, &[bits as u32, (bits >> 32) as u32]),
        Ok(Outcome::ReturnInt(i32::MAX))
    );

    // float-to-double v2(wide), v1 ; return-wide v2   (regs=4, ins=1 -> v3? no: param in v3)
    // int-to-double v0, v3 ; return-wide v0 instead (regs=2, ins=1 -> v1)
    let c = code(2, 1, vec![0x1083, 0x0010]);
    assert_eq!(
        execute(&c, &[5]),
        Ok(Outcome::ReturnWide(5.0f64.to_bits() as i64))
    );
}

#[test]
fn float_compare_nan_semantics() {
    // cmpl-float v0, v1, v2 ; return v0  (regs=3, ins=2)
    let c = code(3, 2, vec![0x002e, 0x0201, 0x000f]);
    let nan = f32::NAN.to_bits();
    let one = 1.0f32.to_bits();
    assert_eq!(execute(&c, &[nan, one]), Ok(Outcome::ReturnInt(-1)));
    assert_eq!(
        execute(&c, &[one, 2.0f32.to_bits()]),
        Ok(Outcome::ReturnInt(-1))
    );
    assert_eq!(
        execute(&c, &[2.0f32.to_bits(), one]),
        Ok(Outcome::ReturnInt(1))
    );
    assert_eq!(execute(&c, &[one, one]), Ok(Outcome::ReturnInt(0)));

    // cmpg-float: NaN -> +1
    let c = code(3, 2, vec![0x002d, 0x0201, 0x000f]);
    assert_eq!(execute(&c, &[nan, one]), Ok(Outcome::ReturnInt(1)));
}

#[test]
fn monitor_enter_exit_stub() {
    // monitor-enter v1 ; monitor-exit v1 ; const/4 v0, #7 ; return v0
    // (regs=2, ins=1 -> param (any non-null handle) in v1)
    let c = code(2, 1, vec![0x011d, 0x011e, 0x7012, 0x000f]);
    assert_eq!(execute(&c, &[5]), Ok(Outcome::ReturnInt(7)));
    assert!(matches!(
        execute(&c, &[0]),
        Err(VmError::UncaughtException(_))
    ));
}
