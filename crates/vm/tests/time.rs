use asteroid_dex::DexFile;
use asteroid_vm::{Outcome, Vm, VmError};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn vm() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn static_obj(vm: &mut Vm, class: &str, name: &str, sig: &str, args: &[u32]) -> u32 {
    match vm.call_static_sig(class, name, sig, args).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("{class}.{name}{sig}: expected object, got {other:?}"),
    }
}

fn call(vm: &mut Vm, recv: u32, name: &str, sig: &str, args: &[u32]) -> Outcome {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push(recv);
    full.extend_from_slice(args);
    vm.call_instance(recv, name, sig, &full).unwrap()
}

fn int_sig(vm: &mut Vm, recv: u32, name: &str, sig: &str, args: &[u32]) -> i32 {
    match call(vm, recv, name, sig, args) {
        Outcome::ReturnInt(i) => i,
        other => panic!("{name}{sig}: expected int, got {other:?}"),
    }
}

fn int(vm: &mut Vm, recv: u32, name: &str, args: &[u32]) -> i32 {
    int_sig(vm, recv, name, "()I", args)
}

fn boolean(vm: &mut Vm, recv: u32, name: &str, args: &[u32]) -> bool {
    int_sig(vm, recv, name, "()Z", args) != 0
}

fn bool_obj(vm: &mut Vm, recv: u32, name: &str, args: &[u32]) -> bool {
    int_sig(vm, recv, name, "(Ljava/lang/Object;)Z", args) != 0
}

fn wide(vm: &mut Vm, recv: u32, name: &str, args: &[u32]) -> i64 {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push(recv);
    full.extend_from_slice(args);
    match call(vm, recv, name, "()J", &full) {
        Outcome::ReturnWide(w) => w,
        other => panic!("{name}: expected long, got {other:?}"),
    }
}

fn text_out(vm: &mut Vm, out: Outcome) -> String {
    match out {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("expected String, got {other:?}"),
    }
}

fn text(vm: &mut Vm, recv: u32) -> String {
    let out = call(vm, recv, "toString", "()Ljava/lang/String;", &[]);
    text_out(vm, out)
}

fn date(vm: &mut Vm, y: i32, m: u32, d: u32) -> u32 {
    static_obj(
        vm,
        "Ljava/time/LocalDate;",
        "of",
        "(III)Ljava/time/LocalDate;",
        &[y as u32, m, d],
    )
}

fn time(vm: &mut Vm, h: u32, mi: u32, s: u32, nano: u32) -> u32 {
    static_obj(
        vm,
        "Ljava/time/LocalTime;",
        "of",
        "(IIII)Ljava/time/LocalTime;",
        &[h, mi, s, nano],
    )
}

fn date_time(vm: &mut Vm, d: u32, t: u32) -> u32 {
    static_obj(
        vm,
        "Ljava/time/LocalDateTime;",
        "of",
        "(Ljava/time/LocalDate;Ljava/time/LocalTime;)Ljava/time/LocalDateTime;",
        &[d, t],
    )
}

fn instant(vm: &mut Vm, secs: i64, nano: i32) -> u32 {
    let args = if nano == 0 {
        vec![secs as u32, (secs >> 32) as u32]
    } else {
        vec![secs as u32, (secs >> 32) as u32, nano as u32]
    };
    let sig = if nano == 0 {
        "(J)Ljava/time/Instant;"
    } else {
        "(JI)Ljava/time/Instant;"
    };
    static_obj(vm, "Ljava/time/Instant;", "ofEpochSecond", sig, &args)
}

fn duration(vm: &mut Vm, secs: i64, nano: i32) -> u32 {
    let args = if nano == 0 {
        vec![secs as u32, (secs >> 32) as u32]
    } else {
        vec![secs as u32, (secs >> 32) as u32, nano as u32]
    };
    let sig = if nano == 0 {
        "(J)Ljava/time/Duration;"
    } else {
        "(JI)Ljava/time/Duration;"
    };
    static_obj(vm, "Ljava/time/Duration;", "ofSeconds", sig, &args)
}

fn period(vm: &mut Vm, y: i32, mo: i32, d: i32) -> u32 {
    static_obj(
        vm,
        "Ljava/time/Period;",
        "of",
        "(III)Ljava/time/Period;",
        &[y as u32, mo as u32, d as u32],
    )
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn local_date_basics() {
    let mut vm = vm();
    let d = date(&mut vm, 2024, 2, 29);
    assert_eq!(text(&mut vm, d), "2024-02-29");
    assert_eq!(int(&mut vm, d, "getYear", &[]), 2024);
    assert_eq!(int(&mut vm, d, "getMonthValue", &[]), 2);
    assert_eq!(int(&mut vm, d, "getDayOfMonth", &[]), 29);
    assert_eq!(int(&mut vm, d, "getDayOfWeek", &[]), 4); // Thursday
    assert_eq!(int(&mut vm, d, "getDayOfYear", &[]), 60);
    assert_eq!(int(&mut vm, d, "lengthOfMonth", &[]), 29);
    assert_eq!(wide(&mut vm, d, "toEpochDay", &[]), 19782);
    assert_eq!(wide(&mut vm, d, "toEpochMilli", &[]), 1709164800000);
    let epoch = date(&mut vm, 1970, 1, 1);
    let prev = date(&mut vm, 1969, 12, 31);
    assert_eq!(wide(&mut vm, epoch, "toEpochDay", &[]), 0);
    assert_eq!(wide(&mut vm, prev, "toEpochDay", &[]), -1);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn local_date_invalid() {
    let mut vm = vm();
    assert!(vm
        .call_static_sig(
            "Ljava/time/LocalDate;",
            "of",
            "(III)Ljava/time/LocalDate;",
            &[2023, 2, 29],
        )
        .is_err());
    assert!(matches!(
        vm.call_static_sig(
            "Ljava/time/LocalDate;",
            "of",
            "(III)Ljava/time/LocalDate;",
            &[2024, 13, 1]
        ),
        Err(VmError::IllegalArgument(_))
    ));
    let d = date(&mut vm, 2024, 2, 15);
    assert!(matches!(
        vm.call_instance(d, "withMonth", "(I)Ljava/time/LocalDate;", &[d, 13]),
        Err(VmError::IllegalArgument(_))
    ));
    assert!(matches!(
        vm.call_instance(d, "withDayOfMonth", "(I)Ljava/time/LocalDate;", &[d, 30]),
        Err(VmError::IllegalArgument(_))
    ));
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn local_date_arithmetic() {
    let mut vm = vm();

    let jan31 = date(&mut vm, 2024, 1, 31);
    let plus_day = call(
        &mut vm,
        jan31,
        "plusDays",
        "(J)Ljava/time/LocalDate;",
        &[1, 0],
    );
    assert_eq!(
        text(
            &mut vm,
            match plus_day {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-02-01"
    );
    let minus_day = call(
        &mut vm,
        jan31,
        "minusDays",
        "(J)Ljava/time/LocalDate;",
        &[1],
    );
    assert_eq!(
        text(
            &mut vm,
            match minus_day {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-01-30"
    );

    let mar1 = date(&mut vm, 2024, 3, 1);
    let minus_one = call(&mut vm, mar1, "minusDays", "(J)Ljava/time/LocalDate;", &[1]);
    assert_eq!(
        text(
            &mut vm,
            match minus_one {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-02-29"
    );

    let plus_months = call(
        &mut vm,
        jan31,
        "plusMonths",
        "(J)Ljava/time/LocalDate;",
        &[1],
    );
    assert_eq!(
        text(
            &mut vm,
            match plus_months {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-02-29"
    );
    let minus_months = call(
        &mut vm,
        mar1,
        "minusMonths",
        "(J)Ljava/time/LocalDate;",
        &[1],
    );
    assert_eq!(
        text(
            &mut vm,
            match minus_months {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-02-01"
    );

    let leap = date(&mut vm, 2024, 2, 29);
    let minus_years = call(
        &mut vm,
        leap,
        "plusYears",
        "(J)Ljava/time/LocalDate;",
        &[(-1i64) as u32, ((-1i64) >> 32) as u32],
    );
    assert_eq!(
        text(
            &mut vm,
            match minus_years {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2023-02-28"
    );

    let with_year = call(
        &mut vm,
        leap,
        "withYear",
        "(I)Ljava/time/LocalDate;",
        &[2023],
    );
    assert_eq!(
        text(
            &mut vm,
            match with_year {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2023-02-28"
    );
    let feb15 = date(&mut vm, 2024, 2, 15);
    let with_month = call(
        &mut vm,
        feb15,
        "withMonth",
        "(I)Ljava/time/LocalDate;",
        &[12],
    );
    assert_eq!(
        text(
            &mut vm,
            match with_month {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-12-15"
    );
    let apr15 = date(&mut vm, 2024, 4, 15);
    let with_day = call(
        &mut vm,
        apr15,
        "withDayOfMonth",
        "(I)Ljava/time/LocalDate;",
        &[30],
    );
    assert_eq!(
        text(
            &mut vm,
            match with_day {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-04-30"
    );

    // Period addition clamps the day after months, then applies days.
    let p = period(&mut vm, 0, 1, 1);
    let plus_p = call(
        &mut vm,
        jan31,
        "plus",
        "(Ljava/time/Period;)Ljava/time/LocalDate;",
        &[p],
    );
    assert_eq!(
        text(
            &mut vm,
            match plus_p {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-03-01"
    );
    let minus_p = call(
        &mut vm,
        mar1,
        "minus",
        "(Ljava/time/Period;)Ljava/time/LocalDate;",
        &[p],
    );
    assert_eq!(
        text(
            &mut vm,
            match minus_p {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-01-31"
    );

    let d3 = date(&mut vm, 2024, 3, 1);
    let t1 = time(&mut vm, 10, 0, 0, 0);
    let at = call(
        &mut vm,
        d3,
        "atTime",
        "(Ljava/time/LocalTime;)Ljava/time/LocalDateTime;",
        &[t1],
    );
    assert_eq!(
        text(
            &mut vm,
            match at {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-03-01T10:00:00"
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn local_date_comparisons() {
    let mut vm = vm();
    let a = date(&mut vm, 2024, 1, 1);
    let b = date(&mut vm, 2024, 1, 2);
    let c = date(&mut vm, 2024, 1, 1);

    assert!(int_sig(&mut vm, a, "isBefore", "(Ljava/time/LocalDate;)Z", &[b]) != 0);
    assert!(int_sig(&mut vm, b, "isBefore", "(Ljava/time/LocalDate;)Z", &[a]) == 0);
    assert!(int_sig(&mut vm, a, "isAfter", "(Ljava/time/LocalDate;)Z", &[b]) == 0);
    assert!(int_sig(&mut vm, b, "isAfter", "(Ljava/time/LocalDate;)Z", &[a]) != 0);
    assert!(int_sig(&mut vm, a, "isEqual", "(Ljava/time/LocalDate;)Z", &[c]) != 0);
    assert!(bool_obj(&mut vm, a, "equals", &[c]));
    assert!(!bool_obj(&mut vm, a, "equals", &[b]));

    assert!(int_sig(&mut vm, a, "compareTo", "(Ljava/time/LocalDate;)I", &[b]) < 0);
    assert!(int_sig(&mut vm, b, "compareTo", "(Ljava/time/LocalDate;)I", &[a]) > 0);
    assert_eq!(
        int_sig(&mut vm, a, "compareTo", "(Ljava/time/LocalDate;)I", &[c]),
        0
    );

    // equals across types is false, and equal values share a hash.
    let t = time(&mut vm, 0, 0, 0, 0);
    assert!(!bool_obj(&mut vm, a, "equals", &[t]));
    assert_eq!(
        int(&mut vm, a, "hashCode", &[]),
        int(&mut vm, c, "hashCode", &[])
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn local_time_basics() {
    let mut vm = vm();
    let t = time(&mut vm, 23, 30, 15, 123_000_000);
    assert_eq!(text(&mut vm, t), "23:30:15.123");
    assert_eq!(int(&mut vm, t, "getHour", &[]), 23);
    assert_eq!(int(&mut vm, t, "getMinute", &[]), 30);
    assert_eq!(int(&mut vm, t, "getSecond", &[]), 15);
    assert_eq!(int(&mut vm, t, "getNano", &[]), 123_000_000);

    let midnight = time(&mut vm, 0, 0, 0, 0);
    let one_nano = time(&mut vm, 0, 0, 0, 1);
    let max_nano = time(&mut vm, 0, 0, 0, 999_999_999);
    assert_eq!(text(&mut vm, midnight), "00:00:00");
    assert_eq!(text(&mut vm, one_nano), "00:00:00.000000001");
    assert_eq!(text(&mut vm, max_nano), "00:00:00.999999999");

    // LocalTime arithmetic wraps within the day.
    let plus_hours = call(&mut vm, t, "plusHours", "(J)Ljava/time/LocalTime;", &[1]);
    assert_eq!(
        text(
            &mut vm,
            match plus_hours {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "00:30:15.123"
    );
    let plus_minutes = call(&mut vm, t, "plusMinutes", "(J)Ljava/time/LocalTime;", &[90]);
    assert_eq!(
        text(
            &mut vm,
            match plus_minutes {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "01:00:15.123"
    );
    let minus_minutes = call(
        &mut vm,
        t,
        "minusMinutes",
        "(J)Ljava/time/LocalTime;",
        &[900],
    );
    assert_eq!(
        text(
            &mut vm,
            match minus_minutes {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "08:30:15.123"
    );
    let minus_seconds = call(
        &mut vm,
        midnight,
        "minusSeconds",
        "(J)Ljava/time/LocalTime;",
        &[1],
    );
    assert_eq!(
        text(
            &mut vm,
            match minus_seconds {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "23:59:59"
    );
    let plus_nanos = call(
        &mut vm,
        midnight,
        "plusNanos",
        "(J)Ljava/time/LocalTime;",
        &[1],
    );
    assert_eq!(
        text(
            &mut vm,
            match plus_nanos {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "00:00:00.000000001"
    );

    // atDate combines the date and time.
    let d3 = date(&mut vm, 2024, 3, 1);
    let t10 = time(&mut vm, 10, 0, 0, 0);
    let combined = call(
        &mut vm,
        t10,
        "atDate",
        "(Ljava/time/LocalDate;)Ljava/time/LocalDateTime;",
        &[d3],
    );
    assert_eq!(
        text(
            &mut vm,
            match combined {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-03-01T10:00:00"
    );

    let after = time(&mut vm, 23, 30, 16, 0);
    let before = time(&mut vm, 23, 30, 14, 0);
    let same = time(&mut vm, 23, 30, 15, 123_000_000);
    assert!(int_sig(&mut vm, t, "isBefore", "(Ljava/time/LocalTime;)Z", &[after]) != 0);
    assert!(int_sig(&mut vm, t, "isAfter", "(Ljava/time/LocalTime;)Z", &[before]) != 0);
    assert!(int_sig(&mut vm, t, "isEqual", "(Ljava/time/LocalTime;)Z", &[same]) != 0);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn local_date_time_basics() {
    let mut vm = vm();
    let d = date(&mut vm, 2024, 2, 29);
    let t = time(&mut vm, 23, 30, 15, 500_000_000);
    let dt = date_time(&mut vm, d, t);
    assert_eq!(text(&mut vm, dt), "2024-02-29T23:30:15.500");
    assert_eq!(int(&mut vm, dt, "getYear", &[]), 2024);
    assert_eq!(int(&mut vm, dt, "getMonthValue", &[]), 2);
    assert_eq!(int(&mut vm, dt, "getDayOfMonth", &[]), 29);
    assert_eq!(int(&mut vm, dt, "getDayOfWeek", &[]), 4);
    assert_eq!(int(&mut vm, dt, "getDayOfYear", &[]), 60);
    assert_eq!(int(&mut vm, dt, "getHour", &[]), 23);
    assert_eq!(int(&mut vm, dt, "getMinute", &[]), 30);
    assert_eq!(int(&mut vm, dt, "getSecond", &[]), 15);
    assert_eq!(int(&mut vm, dt, "getNano", &[]), 500_000_000);

    // Day arithmetic crosses month/year boundaries; time arithmetic stays on the date.
    let next = call(
        &mut vm,
        dt,
        "plusDays",
        "(J)Ljava/time/LocalDateTime;",
        &[1, 0],
    );
    assert_eq!(
        text(
            &mut vm,
            match next {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-03-01T23:30:15.500"
    );
    let later = call(
        &mut vm,
        dt,
        "plusHours",
        "(J)Ljava/time/LocalDateTime;",
        &[25, 0],
    );
    assert_eq!(
        text(
            &mut vm,
            match later {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-03-02T00:30:15.500"
    );
    let earlier = call(
        &mut vm,
        dt,
        "minusSeconds",
        "(J)Ljava/time/LocalDateTime;",
        &[1],
    );
    assert_eq!(
        text(
            &mut vm,
            match earlier {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-02-29T23:30:14.500"
    );

    // Period addition touches the date part only.
    let p = period(&mut vm, 1, 0, 0);
    let y = call(
        &mut vm,
        dt,
        "plus",
        "(Ljava/time/Period;)Ljava/time/LocalDateTime;",
        &[p],
    );
    assert_eq!(
        text(
            &mut vm,
            match y {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2025-02-28T23:30:15.500"
    );
    let p_minus_1m = period(&mut vm, 0, 1, 0);
    let m = call(
        &mut vm,
        dt,
        "minus",
        "(Ljava/time/Period;)Ljava/time/LocalDateTime;",
        &[p_minus_1m],
    );
    assert_eq!(
        text(
            &mut vm,
            match m {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-01-29T23:30:15.500"
    );

    let to_date = call(&mut vm, dt, "toLocalDate", "()Ljava/time/LocalDate;", &[]);
    assert_eq!(
        text(
            &mut vm,
            match to_date {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-02-29"
    );
    let to_time = call(&mut vm, dt, "toLocalTime", "()Ljava/time/LocalTime;", &[]);
    assert_eq!(
        text(
            &mut vm,
            match to_time {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "23:30:15.500"
    );

    let t16 = time(&mut vm, 23, 30, 16, 0);
    let later_dt = date_time(&mut vm, d, t16);
    assert!(
        int_sig(
            &mut vm,
            dt,
            "isBefore",
            "(Ljava/time/LocalDateTime;)Z",
            &[later_dt]
        ) != 0
    );

    // nano-of-day overflow carries into the date
    let carry = call(
        &mut vm,
        dt,
        "plusNanos",
        "(J)Ljava/time/LocalDateTime;",
        &[1],
    );
    assert_eq!(
        text(
            &mut vm,
            match carry {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-02-29T23:30:15.500000001"
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn instant_basics() {
    let mut vm = vm();
    let epoch = instant(&mut vm, 0, 0);
    assert_eq!(text(&mut vm, epoch), "1970-01-01T00:00:00Z");
    assert_eq!(wide(&mut vm, epoch, "getEpochSecond", &[]), 0);
    assert_eq!(int(&mut vm, epoch, "getNano", &[]), 0);
    assert_eq!(wide(&mut vm, epoch, "getEpochMilli", &[]), 0);

    let negative = instant(&mut vm, -1, 999_000_000);
    assert_eq!(text(&mut vm, negative), "1969-12-31T23:59:59.999Z");
    assert_eq!(wide(&mut vm, negative, "getEpochSecond", &[]), -1);
    assert_eq!(int(&mut vm, negative, "getNano", &[]), 999_000_000);
    assert_eq!(wide(&mut vm, negative, "getEpochMilli", &[]), -1);

    let precise = instant(&mut vm, 123, 456_789_012);
    assert_eq!(text(&mut vm, precise), "1970-01-01T00:02:03.456789012Z");
    assert_eq!(wide(&mut vm, precise, "getEpochSecond", &[]), 123);
    assert_eq!(int(&mut vm, precise, "getNano", &[]), 456_789_012);

    let plus_90 = call(
        &mut vm,
        epoch,
        "plusSeconds",
        "(J)Ljava/time/Instant;",
        &[90],
    );
    assert_eq!(
        text(
            &mut vm,
            match plus_90 {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "1970-01-01T00:01:30Z"
    );
    let minus_1 = call(
        &mut vm,
        epoch,
        "minusSeconds",
        "(J)Ljava/time/Instant;",
        &[1],
    );
    assert_eq!(
        text(
            &mut vm,
            match minus_1 {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "1969-12-31T23:59:59Z"
    );
    let plus_nanos = call(
        &mut vm,
        epoch,
        "plusNanos",
        "(J)Ljava/time/Instant;",
        &[1_500_000_000],
    );
    assert_eq!(
        text(
            &mut vm,
            match plus_nanos {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "1970-01-01T00:00:01.500Z"
    );
    let minus_nanos = call(&mut vm, epoch, "minusNanos", "(J)Ljava/time/Instant;", &[1]);
    assert_eq!(
        text(
            &mut vm,
            match minus_nanos {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "1969-12-31T23:59:59.999999999Z"
    );

    assert!(
        int_sig(
            &mut vm,
            epoch,
            "isBefore",
            "(Ljava/time/Instant;)Z",
            &[precise]
        ) != 0
    );
    assert!(
        int_sig(
            &mut vm,
            precise,
            "isAfter",
            "(Ljava/time/Instant;)Z",
            &[epoch]
        ) != 0
    );
    let zero_instant = instant(&mut vm, 0, 0);
    assert!(
        int_sig(
            &mut vm,
            epoch,
            "isEqual",
            "(Ljava/time/Instant;)Z",
            &[zero_instant]
        ) != 0
    );
    assert!(
        int_sig(
            &mut vm,
            epoch,
            "compareTo",
            "(Ljava/time/Instant;)I",
            &[precise]
        ) < 0
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn duration_basics() {
    let mut vm = vm();
    let d = duration(&mut vm, 90, 500_000_000);
    assert_eq!(text(&mut vm, d), "PT1M30.5S");
    assert_eq!(wide(&mut vm, d, "getSeconds", &[]), 90);
    assert_eq!(int(&mut vm, d, "getNano", &[]), 500_000_000);

    let negative = duration(&mut vm, -2, 500_000_000);
    assert_eq!(text(&mut vm, negative), "PT-1.5S");
    assert_eq!(wide(&mut vm, negative, "getSeconds", &[]), -2);
    assert_eq!(int(&mut vm, negative, "getNano", &[]), 500_000_000);

    let minus_1500 = static_obj(
        &mut vm,
        "Ljava/time/Duration;",
        "ofMillis",
        "(J)Ljava/time/Duration;",
        &[(-1500i64) as u32, ((-1500i64) >> 32) as u32],
    );
    assert_eq!(text(&mut vm, minus_1500), "PT-1.5S");
    let plus_1_5s = static_obj(
        &mut vm,
        "Ljava/time/Duration;",
        "ofNanos",
        "(J)Ljava/time/Duration;",
        &[1_500_000_000u32, 0],
    );
    assert_eq!(text(&mut vm, plus_1_5s), "PT1.5S");

    let zero = duration(&mut vm, 0, 0);
    assert!(boolean(&mut vm, zero, "isZero", &[]));
    assert!(!boolean(&mut vm, zero, "isPositive", &[]));
    assert!(!boolean(&mut vm, zero, "isNegative", &[]));
    let one_second = duration(&mut vm, 1, 0);
    assert!(boolean(&mut vm, one_second, "isPositive", &[]));
    assert!(boolean(&mut vm, negative, "isNegative", &[]));

    let hundred = duration(&mut vm, 100, 0);
    let just_under = duration(&mut vm, 90, 499_999_999);
    assert!(
        int_sig(
            &mut vm,
            d,
            "compareTo",
            "(Ljava/time/Duration;)I",
            &[hundred]
        ) < 0
    );
    assert!(
        int_sig(
            &mut vm,
            d,
            "compareTo",
            "(Ljava/time/Duration;)I",
            &[just_under]
        ) > 0
    );
    let equivalent = static_obj(
        &mut vm,
        "Ljava/time/Duration;",
        "ofMillis",
        "(J)Ljava/time/Duration;",
        &[90_500u32, 0],
    );
    assert!(bool_obj(&mut vm, d, "equals", &[equivalent]));
    assert_eq!(
        int(&mut vm, d, "hashCode", &[]),
        int(&mut vm, equivalent, "hashCode", &[])
    );

    let plus_seconds = call(
        &mut vm,
        d,
        "plusSeconds",
        "(J)Ljava/time/Duration;",
        &[10, 0],
    );
    assert_eq!(
        text(
            &mut vm,
            match plus_seconds {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "PT1M40.5S"
    );
    let minus_nanos = call(&mut vm, d, "minusNanos", "(J)Ljava/time/Duration;", &[1, 0]);
    assert_eq!(
        text(
            &mut vm,
            match minus_nanos {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "PT1M30.499999999S"
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn period_basics() {
    let mut vm = vm();
    let p = period(&mut vm, 1, 2, 3);
    assert_eq!(text(&mut vm, p), "P1Y2M3D");
    assert_eq!(int(&mut vm, p, "getYears", &[]), 1);
    assert_eq!(int(&mut vm, p, "getMonths", &[]), 2);
    assert_eq!(int(&mut vm, p, "getDays", &[]), 3);

    let zero = period(&mut vm, 0, 0, 0);
    assert_eq!(text(&mut vm, zero), "P0D");
    assert!(boolean(&mut vm, zero, "isZero", &[]));
    assert!(!boolean(&mut vm, zero, "isPositive", &[]));
    assert!(!boolean(&mut vm, zero, "isNegative", &[]));
    let one_day = period(&mut vm, 0, 0, 1);
    let minus_one_day = period(&mut vm, 0, 0, -1);
    assert!(boolean(&mut vm, one_day, "isPositive", &[]));
    assert!(boolean(&mut vm, minus_one_day, "isNegative", &[]));

    let plus_years = call(&mut vm, p, "plusYears", "(I)Ljava/time/Period;", &[2]);
    assert_eq!(
        text(
            &mut vm,
            match plus_years {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "P3Y2M3D"
    );
    let minus_months = call(&mut vm, p, "minusMonths", "(I)Ljava/time/Period;", &[1]);
    assert_eq!(
        text(
            &mut vm,
            match minus_months {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "P1Y1M3D"
    );
    let plus_days = call(
        &mut vm,
        p,
        "plusDays",
        "(I)Ljava/time/Period;",
        &[(-4i32) as u32],
    );
    assert_eq!(
        text(
            &mut vm,
            match plus_days {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "P1Y2M-1D"
    );

    let p4 = period(&mut vm, 1, 2, 4);
    let p2 = period(&mut vm, 1, 2, 2);
    let p_same = period(&mut vm, 1, 2, 3);
    assert!(int_sig(&mut vm, p, "compareTo", "(Ljava/time/Period;)I", &[p4]) < 0);
    assert!(int_sig(&mut vm, p, "compareTo", "(Ljava/time/Period;)I", &[p2]) > 0);
    assert!(bool_obj(&mut vm, p, "equals", &[p_same]));
    assert!(!bool_obj(&mut vm, p, "equals", &[p4]));
    assert_eq!(
        int(&mut vm, p, "hashCode", &[]),
        int(&mut vm, p_same, "hashCode", &[])
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn static_arity_regression() {
    // These catch the off-by-one where static factories used to read the
    // receiver slot as their first argument.
    let mut vm = vm();
    let p = period(&mut vm, 1, 2, 3);
    assert_eq!(int(&mut vm, p, "getYears", &[]), 1);
    assert_eq!(int(&mut vm, p, "getMonths", &[]), 2);
    assert_eq!(int(&mut vm, p, "getDays", &[]), 3);

    let d = duration(&mut vm, 90, 500_000_000);
    assert_eq!(wide(&mut vm, d, "getSeconds", &[]), 90);
    assert_eq!(int(&mut vm, d, "getNano", &[]), 500_000_000);

    let i = instant(&mut vm, 123, 456_789_012);
    assert_eq!(wide(&mut vm, i, "getEpochSecond", &[]), 123);
    assert_eq!(int(&mut vm, i, "getNano", &[]), 456_789_012);

    let leap = date(&mut vm, 2024, 2, 29);
    assert_eq!(int(&mut vm, leap, "getDayOfMonth", &[]), 29);
    let t = time(&mut vm, 1, 2, 3, 4);
    assert_eq!(int(&mut vm, t, "getHour", &[]), 1);
    assert_eq!(int(&mut vm, t, "getMinute", &[]), 2);
    assert_eq!(int(&mut vm, t, "getSecond", &[]), 3);
    assert_eq!(int(&mut vm, t, "getNano", &[]), 4);
    assert_eq!(text(&mut vm, t), "01:02:03.000000004");
}
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn time_parsing() {
    let mut vm = vm();
    let sh = |vm: &mut Vm, text: &str| vm.alloc_string(text);

    let h = sh(&mut vm, "2024-02-29");
    let d = static_obj(
        &mut vm,
        "Ljava/time/LocalDate;",
        "parse",
        "(Ljava/lang/CharSequence;)Ljava/time/LocalDate;",
        &[h],
    );
    assert_eq!(text(&mut vm, d), "2024-02-29");
    assert_eq!(int(&mut vm, d, "getDayOfMonth", &[]), 29);
    assert_eq!(int(&mut vm, d, "lengthOfYear", &[]), 366);

    let h = sh(&mut vm, "23:30:15.500");
    let t = static_obj(
        &mut vm,
        "Ljava/time/LocalTime;",
        "parse",
        "(Ljava/lang/CharSequence;)Ljava/time/LocalTime;",
        &[h],
    );
    assert_eq!(text(&mut vm, t), "23:30:15.500");
    assert_eq!(wide(&mut vm, t, "toNanoOfDay", &[]), 84_615_500_000_000);

    let h = sh(&mut vm, "2024-03-01T23:30:15.500");
    let dt = static_obj(
        &mut vm,
        "Ljava/time/LocalDateTime;",
        "parse",
        "(Ljava/lang/CharSequence;)Ljava/time/LocalDateTime;",
        &[h],
    );
    assert_eq!(text(&mut vm, dt), "2024-03-01T23:30:15.500");

    let h = sh(&mut vm, "2024-03-01T23:30:15.500Z");
    let i = static_obj(
        &mut vm,
        "Ljava/time/Instant;",
        "parse",
        "(Ljava/lang/CharSequence;)Ljava/time/Instant;",
        &[h],
    );
    assert_eq!(text(&mut vm, i), "2024-03-01T23:30:15.500Z");
    assert_eq!(wide(&mut vm, i, "toEpochSecond", &[]), 1_709_335_815);
    assert_eq!(wide(&mut vm, i, "toEpochMilli", &[]), 1_709_335_815_500);

    let h = sh(&mut vm, "PT1H30.5S");
    let dur = static_obj(
        &mut vm,
        "Ljava/time/Duration;",
        "parse",
        "(Ljava/lang/CharSequence;)Ljava/time/Duration;",
        &[h],
    );
    assert_eq!(text(&mut vm, dur), "PT1H30.5S");
    let h = sh(&mut vm, "PT90.5S");
    let dur2 = static_obj(
        &mut vm,
        "Ljava/time/Duration;",
        "parse",
        "(Ljava/lang/CharSequence;)Ljava/time/Duration;",
        &[h],
    );
    assert_eq!(text(&mut vm, dur2), "PT1M30.5S");
    let h = sh(&mut vm, "-PT1H30M");
    let dur3 = static_obj(
        &mut vm,
        "Ljava/time/Duration;",
        "parse",
        "(Ljava/lang/CharSequence;)Ljava/time/Duration;",
        &[h],
    );
    assert_eq!(text(&mut vm, dur3), "PT-1H-30M");
    assert!(boolean(&mut vm, dur3, "isNegative", &[]));

    let h = sh(&mut vm, "P1Y2M3D");
    let per = static_obj(
        &mut vm,
        "Ljava/time/Period;",
        "parse",
        "(Ljava/lang/CharSequence;)Ljava/time/Period;",
        &[h],
    );
    assert_eq!(text(&mut vm, per), "P1Y2M3D");
    let h = sh(&mut vm, "P2M");
    let per2 = static_obj(
        &mut vm,
        "Ljava/time/Period;",
        "parse",
        "(Ljava/lang/CharSequence;)Ljava/time/Period;",
        &[h],
    );
    assert_eq!(text(&mut vm, per2), "P2M");

    let start = call(
        &mut vm,
        d,
        "atStartOfDay",
        "()Ljava/time/LocalDateTime;",
        &[],
    );
    assert_eq!(
        text(
            &mut vm,
            match start {
                Outcome::ReturnObject(h) => h,
                other => panic!("{other:?}"),
            }
        ),
        "2024-02-29T00:00:00"
    );
}
