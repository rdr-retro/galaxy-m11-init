//! java.math.BigDecimal / MathContext / RoundingMode on the VM:
//! value objects carrying an encoded `bigdec::Dec` ("unscaled:scale"
//! string field); arithmetic in `bigdec`.

use super::*;
use crate::bigdec::{Dec, Rounding};

const BD: &str = "Ljava/math/BigDecimal;";
const MC: &str = "Ljava/math/MathContext;";
const RM: &str = "Ljava/math/RoundingMode;";

fn info(desc: &str, sup: &str, statics: Vec<(&str, &str)>, methods: Vec<(&str, &str, bool)>) -> ClassInfo {
    ClassInfo {
        descriptor: desc.into(),
        superclass: Some(sup.into()),
        static_fields: statics
            .into_iter()
            .map(|(n, t)| FieldInfo { name: n.into(), type_desc: t.into(), access_flags: 0x19 })
            .collect(),
        instance_fields: Vec::new(),
        methods: methods
            .into_iter()
            .map(|(n, s, is_static)| MethodInfo {
                name: n.into(),
                access_flags: if is_static { 0x0009 } else { 0x0001 },
                signature: s.into(),
                kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
            })
            .collect(),
    }
}

impl Vm {
    pub(crate) fn register_java_math(&mut self) {
        if self.classes.contains_key(BD) {
            return;
        }
        let b = "Ljava/math/BigDecimal;";
        let mut m: Vec<(&str, &str, bool)> = Vec::new();
        for s in ["(Ljava/lang/String;)V", "(D)V", "(I)V", "(J)V", "([C)V", "(Ljava/math/BigInteger;)V",
                  "(Ljava/math/BigInteger;I)V", "(Ljava/lang/String;Ljava/math/MathContext;)V",
                  "(DLjava/math/MathContext;)V", "(ILjava/math/MathContext;)V", "(JLjava/math/MathContext;)V",
                  "([CII)V", "(Ljava/math/BigInteger;ILjava/math/MathContext;)V"] {
            m.push(("<init>", s, false));
        }
        for (n, s) in [("valueOf", "(J)Ljava/math/BigDecimal;"), ("valueOf", "(D)Ljava/math/BigDecimal;"),
                       ("valueOf", "(JI)Ljava/math/BigDecimal;")] {
            m.push((n, s, true));
        }
        let two = "(Ljava/math/BigDecimal;)Ljava/math/BigDecimal;";
        let two_mc = "(Ljava/math/BigDecimal;Ljava/math/MathContext;)Ljava/math/BigDecimal;";
        for n in ["add", "subtract", "multiply", "divide", "remainder", "divideToIntegralValue", "max", "min"] {
            m.push((n, two, false));
            m.push((n, two_mc, false));
        }
        for s in ["(Ljava/math/BigDecimal;II)Ljava/math/BigDecimal;", "(Ljava/math/BigDecimal;ILjava/math/RoundingMode;)Ljava/math/BigDecimal;",
                  "(Ljava/math/BigDecimal;I)Ljava/math/BigDecimal;", "(Ljava/math/BigDecimal;Ljava/math/RoundingMode;)Ljava/math/BigDecimal;"] {
            m.push(("divide", s, false));
        }
        m.push(("divideAndRemainder", "(Ljava/math/BigDecimal;)[Ljava/math/BigDecimal;", false));
        for n in ["negate", "abs", "plus", "stripTrailingZeros", "ulp"] {
            m.push((n, "()Ljava/math/BigDecimal;", false));
        }
        for n in ["negate", "abs", "plus", "round"] {
            m.push((n, "(Ljava/math/MathContext;)Ljava/math/BigDecimal;", false));
        }
        for (n, s) in [("pow", "(I)Ljava/math/BigDecimal;"), ("pow", "(ILjava/math/MathContext;)Ljava/math/BigDecimal;"),
                       ("setScale", "(I)Ljava/math/BigDecimal;"), ("setScale", "(II)Ljava/math/BigDecimal;"),
                       ("setScale", "(ILjava/math/RoundingMode;)Ljava/math/BigDecimal;"),
                       ("movePointLeft", "(I)Ljava/math/BigDecimal;"), ("movePointRight", "(I)Ljava/math/BigDecimal;"),
                       ("scaleByPowerOfTen", "(I)Ljava/math/BigDecimal;"),
                       ("signum", "()I"), ("scale", "()I"), ("precision", "()I"),
                       ("unscaledValue", "()Ljava/math/BigInteger;"), ("toBigInteger", "()Ljava/math/BigInteger;"),
                       ("toBigIntegerExact", "()Ljava/math/BigInteger;"),
                       ("compareTo", "(Ljava/math/BigDecimal;)I"), ("compareTo", "(Ljava/lang/Object;)I"),
                       ("equals", "(Ljava/lang/Object;)Z"), ("hashCode", "()I"),
                       ("toString", "()Ljava/lang/String;"), ("toPlainString", "()Ljava/lang/String;"),
                       ("toEngineeringString", "()Ljava/lang/String;"),
                       ("doubleValue", "()D"), ("floatValue", "()F"), ("intValue", "()I"), ("longValue", "()J"),
                       ("intValueExact", "()I"), ("longValueExact", "()J"), ("shortValue", "()S"), ("byteValue", "()B")] {
            m.push((n, s, false));
        }
        let mut statics = vec![("ZERO", b), ("ONE", b), ("TEN", b)];
        for n in ["ROUND_UP", "ROUND_DOWN", "ROUND_CEILING", "ROUND_FLOOR", "ROUND_HALF_UP", "ROUND_HALF_DOWN",
                  "ROUND_HALF_EVEN", "ROUND_UNNECESSARY"] {
            statics.push((n, "I"));
        }
        let number = if self.classes.contains_key("Ljava/lang/Number;") { "Ljava/lang/Number;" } else { "Ljava/lang/Object;" };
        self.classes.insert(BD.into(), info(BD, number, statics, m));
        for (i, n) in ["ROUND_UP", "ROUND_DOWN", "ROUND_CEILING", "ROUND_FLOOR", "ROUND_HALF_UP", "ROUND_HALF_DOWN",
                       "ROUND_HALF_EVEN", "ROUND_UNNECESSARY"].iter().enumerate() {
            self.statics.insert((BD.into(), n.to_string(), "I".into()), i as u32);
        }
        for (n, v) in [("ZERO", 0), ("ONE", 1), ("TEN", 10)] {
            if let Ok(h) = self.alloc_decimal(&Dec::from_i64(v)) {
                self.statics.insert((BD.into(), n.into(), BD.into()), h);
            }
        }

        // RoundingMode enum constants.
        let mut rm_methods = vec![
            ("valueOf", "(Ljava/lang/String;)Ljava/math/RoundingMode;", true),
            ("valueOf", "(I)Ljava/math/RoundingMode;", true),
            ("values", "()[Ljava/math/RoundingMode;", true),
        ];
        rm_methods.push(("ordinal", "()I", false));
        rm_methods.push(("name", "()Ljava/lang/String;", false));
        rm_methods.push(("toString", "()Ljava/lang/String;", false));
        let rm_statics = Rounding::NAMES.iter().map(|n| (*n, RM)).collect();
        self.classes.insert(RM.into(), info(RM, "Ljava/lang/Enum;", rm_statics, rm_methods));
        for (i, n) in Rounding::NAMES.iter().enumerate() {
            if let Ok(h) = self.alloc_object(RM) {
                let nh = self.alloc_string(n);
                self.set_obj_field(h, "Ljava/lang/Enum;", "name", "Ljava/lang/String;", nh);
                self.set_obj_field(h, "Ljava/lang/Enum;", "ordinal", "I", i as u32);
                self.statics.insert((RM.into(), n.to_string(), RM.into()), h);
            }
        }

        // MathContext with the standard instances.
        let mc_methods = vec![
            ("<init>", "(I)V", false), ("<init>", "(ILjava/math/RoundingMode;)V", false),
            ("<init>", "(Ljava/lang/String;)V", false),
            ("getPrecision", "()I", false), ("getRoundingMode", "()Ljava/math/RoundingMode;", false),
            ("equals", "(Ljava/lang/Object;)Z", false), ("hashCode", "()I", false),
            ("toString", "()Ljava/lang/String;", false),
        ];
        let mc_statics = vec![("DECIMAL32", MC), ("DECIMAL64", MC), ("DECIMAL128", MC), ("UNLIMITED", MC)];
        self.classes.insert(MC.into(), info(MC, "Ljava/lang/Object;", mc_statics, mc_methods));
        for (n, prec, rm) in [("DECIMAL32", 7, Rounding::HalfEven), ("DECIMAL64", 16, Rounding::HalfEven),
                              ("DECIMAL128", 34, Rounding::HalfEven), ("UNLIMITED", 0, Rounding::HalfUp)] {
            if let Ok(h) = self.alloc_object(MC) {
                self.set_obj_field(h, MC, "a2:prec", "I", prec);
                self.set_obj_field(h, MC, "a2:rm", "I", rm as u32);
                self.statics.insert((MC.into(), n.into(), MC.into()), h);
            }
        }
    }

    pub(crate) fn alloc_decimal(&mut self, d: &Dec) -> Result<u32, VmError> {
        let h = self.alloc_object(BD)?;
        let s = self.alloc_string(&d.encode());
        self.set_obj_field(h, BD, "a2:dec", "Ljava/lang/String;", s);
        Ok(h)
    }

    pub(crate) fn decimal_of(&self, h: u32) -> Option<Dec> {
        if h == 0 {
            return None;
        }
        let s = self.obj_field(h, BD, "a2:dec", "Ljava/lang/String;");
        self.string_value(s).and_then(Dec::decode)
    }

    /// BigDecimal.toString of an object, for string conversion.
    pub(crate) fn decimal_repr(&self, h: u32) -> Option<String> {
        if self.object_class(h) != Some(BD) {
            return None;
        }
        self.decimal_of(h).map(|d| d.to_sci_string())
    }

    fn math_context(&self, h: u32) -> (i32, Rounding) {
        if h == 0 {
            return (0, Rounding::HalfUp);
        }
        (
            self.obj_field(h, MC, "a2:prec", "I") as i32,
            Rounding::from_ordinal(self.obj_field(h, MC, "a2:rm", "I") as i32),
        )
    }

    fn rounding_arg(&self, h: u32, sig_is_object: bool) -> Rounding {
        if sig_is_object {
            Rounding::from_ordinal(self.obj_field(h, "Ljava/lang/Enum;", "ordinal", "I") as i32)
        } else {
            Rounding::from_ordinal(h as i32)
        }
    }

    pub(crate) fn java_math_dispatch(&mut self, declaring: &str, name: &str, sig: &str, args: &[u32]) -> Option<Result<Outcome, VmError>> {
        if !matches!(declaring, BD | MC | RM) {
            return None;
        }
        Some(self.java_math_call(declaring, name, sig, args))
    }

    fn java_math_call(&mut self, declaring: &str, name: &str, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let arith = |m: String| VmError::Throw("Ljava/lang/ArithmeticException;".into(), m);
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let long_at = |i: usize| ((a(i + 1) as u64) << 32 | a(i) as u64) as i64;
        let double_at = |i: usize| f64::from_bits(((a(i + 1) as u64) << 32) | a(i) as u64);
        match declaring {
            RM => {
                return Ok(match name {
                    "valueOf" if sig.starts_with("(I)") => {
                        let k = a(0) as i32;
                        if !(0..8).contains(&k) {
                            return Err(VmError::Throw("Ljava/lang/IllegalArgumentException;".into(), "argument out of range".into()));
                        }
                        let n = Rounding::NAMES[k as usize];
                        Outcome::ReturnObject(self.statics.get(&(RM.to_string(), n.to_string(), RM.to_string())).copied().unwrap_or(0))
                    }
                    "valueOf" => {
                        let want = self.string_value(a(0)).unwrap_or("").to_string();
                        match self.statics.get(&(RM.to_string(), want.clone(), RM.to_string())).copied() {
                            Some(h) => Outcome::ReturnObject(h),
                            None => return Err(VmError::Throw("Ljava/lang/IllegalArgumentException;".into(), format!("No enum constant java.math.RoundingMode.{want}"))),
                        }
                    }
                    "values" => {
                        let arr = self.alloc_array("[Ljava/math/RoundingMode;", 8)?;
                        for (i, n) in Rounding::NAMES.iter().enumerate() {
                            let h = self.statics.get(&(RM.to_string(), n.to_string(), RM.to_string())).copied().unwrap_or(0);
                            self.array_set_at(arr, i, h as u64)?;
                        }
                        Outcome::ReturnObject(arr)
                    }
                    "ordinal" => Outcome::ReturnInt(self.obj_field(a(0), "Ljava/lang/Enum;", "ordinal", "I") as i32),
                    _ => Outcome::ReturnObject(self.obj_field(a(0), "Ljava/lang/Enum;", "name", "Ljava/lang/String;")),
                });
            }
            MC => {
                let this = a(0);
                return Ok(match name {
                    "<init>" => {
                        let (prec, rm) = if sig == "(Ljava/lang/String;)V" {
                            // "precision=34 roundingMode=HALF_EVEN"
                            let text = self.string_value(a(1)).unwrap_or("").to_string();
                            let mut prec = None;
                            let mut rm = None;
                            for part in text.split_whitespace() {
                                if let Some(v) = part.strip_prefix("precision=") { prec = v.parse::<i32>().ok(); }
                                if let Some(v) = part.strip_prefix("roundingMode=") {
                                    rm = Rounding::NAMES.iter().position(|n| *n == v).map(|i| Rounding::from_ordinal(i as i32));
                                }
                            }
                            match (prec, rm) {
                                (Some(p), Some(r)) => (p, r),
                                _ => return Err(VmError::Throw("Ljava/lang/IllegalArgumentException;".into(), format!("bad string format {text}"))),
                            }
                        } else if sig == "(I)V" {
                            (a(1) as i32, Rounding::HalfUp)
                        } else {
                            (a(1) as i32, self.rounding_arg(a(2), true))
                        };
                        if prec < 0 {
                            return Err(VmError::Throw("Ljava/lang/IllegalArgumentException;".into(), "Digits < 0".into()));
                        }
                        self.set_obj_field(this, MC, "a2:prec", "I", prec as u32);
                        self.set_obj_field(this, MC, "a2:rm", "I", rm as u32);
                        Outcome::ReturnVoid
                    }
                    "getPrecision" => Outcome::ReturnInt(self.math_context(this).0),
                    "getRoundingMode" => {
                        let n = Rounding::NAMES[self.math_context(this).1 as usize];
                        Outcome::ReturnObject(self.statics.get(&(RM.to_string(), n.to_string(), RM.to_string())).copied().unwrap_or(0))
                    }
                    "equals" => {
                        let other = a(1);
                        Outcome::ReturnInt(i32::from(self.object_class(other) == Some(MC) && self.math_context(this) == self.math_context(other)))
                    }
                    "hashCode" => {
                        let (p, r) = self.math_context(this);
                        Outcome::ReturnInt((r as i32).wrapping_shl(24).wrapping_add(p))
                    }
                    _ => {
                        let (p, r) = self.math_context(this);
                        let s = self.alloc_string(&format!("precision={p} roundingMode={}", Rounding::NAMES[r as usize]));
                        Outcome::ReturnObject(s)
                    }
                });
            }
            _ => {}
        }
        // ---- BigDecimal ----
        if name == "valueOf" {
            let d = match sig {
                "(J)Ljava/math/BigDecimal;" => Dec::from_i64(long_at(0)),
                "(JI)Ljava/math/BigDecimal;" => Dec::new(crate::bigint::BigInt::from_i64(long_at(0)), a(2) as i32),
                _ => Dec::from_f64(double_at(0))
                    .ok_or_else(|| VmError::Throw("Ljava/lang/NumberFormatException;".into(), "Infinite or NaN".into()))?,
            };
            return Ok(Outcome::ReturnObject(self.alloc_decimal(&d)?));
        }
        let this = a(0);
        if name == "<init>" {
            let (d, mc) = match sig {
                "(Ljava/lang/String;)V" | "(Ljava/lang/String;Ljava/math/MathContext;)V" => {
                    let text = self.string_value(a(1)).unwrap_or("").to_string();
                    let d = Dec::parse(&text).ok_or_else(|| VmError::Throw("Ljava/lang/NumberFormatException;".into(), format!("Invalid BigDecimal: {text}")))?;
                    (d, if sig.contains("MathContext") { a(2) } else { 0 })
                }
                "([C)V" | "([CII)V" => {
                    let chars: Vec<u64> = match self.object(a(1)).map(|o| &o.kind) {
                        Some(ObjectKind::Array { elems, .. }) => elems.iter().collect(),
                        _ => Vec::new(),
                    };
                    let (off, len) = if sig == "([CII)V" { (a(2) as usize, a(3) as usize) } else { (0, chars.len()) };
                    let text: String = chars.iter().skip(off).take(len).filter_map(|c| char::from_u32(*c as u32)).collect();
                    let d = Dec::parse(&text).ok_or_else(|| VmError::Throw("Ljava/lang/NumberFormatException;".into(), format!("Invalid BigDecimal: {text}")))?;
                    (d, 0)
                }
                "(D)V" | "(DLjava/math/MathContext;)V" => {
                    let d = Dec::from_f64(double_at(1))
                        .ok_or_else(|| VmError::Throw("Ljava/lang/NumberFormatException;".into(), "Infinite or NaN".into()))?;
                    (d, if sig.contains("MathContext") { a(3) } else { 0 })
                }
                "(I)V" | "(ILjava/math/MathContext;)V" => (Dec::from_i64(a(1) as i32 as i64), if sig.contains("MathContext") { a(2) } else { 0 }),
                "(J)V" | "(JLjava/math/MathContext;)V" => (Dec::from_i64(long_at(1)), if sig.contains("MathContext") { a(3) } else { 0 }),
                "(Ljava/math/BigInteger;)V" => (Dec::new(self.bigint_of(a(1)), 0), 0),
                _ => (Dec::new(self.bigint_of(a(1)), a(2) as i32), if sig.contains("MathContext") { a(3) } else { 0 }),
            };
            let d = if mc != 0 {
                let (p, r) = self.math_context(mc);
                d.round(p, r).map_err(arith)?
            } else {
                d
            };
            let s = self.alloc_string(&d.encode());
            self.set_obj_field(this, BD, "a2:dec", "Ljava/lang/String;", s);
            return Ok(Outcome::ReturnVoid);
        }
        let me = self.decimal_of(this).ok_or(VmError::NullPointer { pc: 0 })?;
        let other = |vm: &Vm| -> Result<Dec, VmError> { vm.decimal_of(a(1)).ok_or(VmError::NullPointer { pc: 0 }) };
        let mc_arg = sig.contains("Ljava/math/MathContext;)");
        let mc = if mc_arg { self.math_context(args.last().copied().unwrap_or(0)) } else { (0, Rounding::HalfUp) };
        let finish = |vm: &mut Vm, d: Dec| -> Result<Outcome, VmError> {
            let d = if mc_arg { d.round(mc.0, mc.1).map_err(|m| VmError::Throw("Ljava/lang/ArithmeticException;".into(), m))? } else { d };
            Ok(Outcome::ReturnObject(vm.alloc_decimal(&d)?))
        };
        match name {
            "add" => { let o = other(self)?; finish(self, me.add(&o)) }
            "subtract" => { let o = other(self)?; finish(self, me.sub(&o)) }
            "multiply" => { let o = other(self)?; finish(self, me.mul(&o)) }
            "divide" => {
                let o = other(self)?;
                let d = match sig {
                    "(Ljava/math/BigDecimal;)Ljava/math/BigDecimal;" => me.div_exact(&o),
                    "(Ljava/math/BigDecimal;Ljava/math/MathContext;)Ljava/math/BigDecimal;" => me.div_mc(&o, mc.0, mc.1),
                    "(Ljava/math/BigDecimal;II)Ljava/math/BigDecimal;" => me.div_scale(&o, a(2) as i32, Rounding::from_ordinal(a(3) as i32)),
                    "(Ljava/math/BigDecimal;ILjava/math/RoundingMode;)Ljava/math/BigDecimal;" => me.div_scale(&o, a(2) as i32, self.rounding_arg(a(3), true)),
                    "(Ljava/math/BigDecimal;I)Ljava/math/BigDecimal;" => me.div_scale(&o, me.scale, Rounding::from_ordinal(a(2) as i32)),
                    _ => me.div_scale(&o, me.scale, self.rounding_arg(a(2), true)),
                }
                .map_err(arith)?;
                Ok(Outcome::ReturnObject(self.alloc_decimal(&d)?))
            }
            "remainder" => { let o = other(self)?; let r = me.rem(&o).map_err(arith)?; finish(self, r) }
            "divideToIntegralValue" => {
                let o = other(self)?;
                let q = me.div_scale(&o, 0, Rounding::Down).map_err(arith)?;
                let pref = me.scale - o.scale;
                let q = if pref > 0 { q.set_scale(pref, Rounding::Down).map_err(arith)? } else { q };
                finish(self, q)
            }
            "divideAndRemainder" => {
                let o = other(self)?;
                let q = me.div_scale(&o, 0, Rounding::Down).map_err(arith)?;
                let r = me.sub(&q.mul(&o));
                let arr = self.alloc_array("[Ljava/math/BigDecimal;", 2)?;
                let qh = self.alloc_decimal(&q)?;
                self.array_set_at(arr, 0, qh as u64)?;
                let rh = self.alloc_decimal(&r)?;
                self.array_set_at(arr, 1, rh as u64)?;
                Ok(Outcome::ReturnObject(arr))
            }
            "max" | "min" => {
                let o = other(self)?;
                let pick_me = (me.cmp(&o) != std::cmp::Ordering::Less) == (name == "max");
                Ok(Outcome::ReturnObject(if pick_me { this } else { a(1) }))
            }
            "negate" => finish(self, me.neg()),
            "abs" => finish(self, me.abs()),
            "plus" | "round" => finish(self, me),
            "stripTrailingZeros" => finish(self, me.strip_trailing_zeros()),
            "ulp" => finish(self, Dec::new(crate::bigint::BigInt::one(), me.scale)),
            "pow" => {
                let n = a(1) as i32;
                if !(0..=999_999_999).contains(&n) {
                    return Err(arith("Invalid operation".into()));
                }
                finish(self, me.pow(n as u32))
            }
            "setScale" => {
                let rm = match sig {
                    "(I)Ljava/math/BigDecimal;" => Rounding::Unnecessary,
                    "(II)Ljava/math/BigDecimal;" => Rounding::from_ordinal(a(2) as i32),
                    _ => self.rounding_arg(a(2), true),
                };
                let d = me.set_scale(a(1) as i32, rm).map_err(arith)?;
                Ok(Outcome::ReturnObject(self.alloc_decimal(&d)?))
            }
            "movePointLeft" => finish(self, me.move_point(-(a(1) as i32))),
            "movePointRight" => finish(self, me.move_point(a(1) as i32)),
            "scaleByPowerOfTen" => finish(self, Dec::new(me.unscaled.clone(), me.scale - a(1) as i32)),
            "signum" => Ok(Outcome::ReturnInt(me.signum())),
            "scale" => Ok(Outcome::ReturnInt(me.scale)),
            "precision" => Ok(Outcome::ReturnInt(me.precision())),
            "unscaledValue" => Ok(Outcome::ReturnObject(self.alloc_bigint(me.unscaled.clone())?)),
            "toBigInteger" | "toBigIntegerExact" => {
                let rm = if name == "toBigInteger" { Rounding::Down } else { Rounding::Unnecessary };
                let t = me.set_scale(0, rm).map_err(arith)?;
                Ok(Outcome::ReturnObject(self.alloc_bigint(t.unscaled)?))
            }
            "compareTo" => {
                let o = other(self)?;
                Ok(Outcome::ReturnInt(match me.cmp(&o) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                }))
            }
            "equals" => {
                let same = self.object_class(a(1)) == Some(BD) && self.decimal_of(a(1)).as_ref() == Some(&me);
                Ok(Outcome::ReturnInt(same as i32))
            }
            "hashCode" => {
                let h = me.unscaled.to_string_radix(10).bytes().fold(0i32, |h, b| h.wrapping_mul(31).wrapping_add(b as i32));
                Ok(Outcome::ReturnInt(h.wrapping_mul(31).wrapping_add(me.scale)))
            }
            "toString" | "toPlainString" | "toEngineeringString" => {
                let text = match name {
                    "toString" => me.to_sci_string(),
                    "toPlainString" => me.to_plain_string(),
                    _ => me.to_eng_string(),
                };
                Ok(Outcome::ReturnObject(self.alloc_string(&text)))
            }
            "doubleValue" => Ok(Outcome::ReturnWide(me.to_f64().to_bits() as i64)),
            "floatValue" => Ok(Outcome::ReturnInt((me.to_f64() as f32).to_bits() as i32)),
            "intValue" | "shortValue" | "byteValue" => Ok(Outcome::ReturnInt(me.to_i64_trunc() as i32)),
            "longValue" => Ok(Outcome::ReturnWide(me.to_i64_trunc())),
            "intValueExact" | "longValueExact" => {
                let t = me.set_scale(0, Rounding::Unnecessary).map_err(|_| arith("Rounding necessary".into()))?;
                let v = t.to_i64_trunc();
                if name == "intValueExact" {
                    if v < i32::MIN as i64 || v > i32::MAX as i64 {
                        return Err(arith("Overflow".into()));
                    }
                    Ok(Outcome::ReturnInt(v as i32))
                } else {
                    Ok(Outcome::ReturnWide(v))
                }
            }
            _ => Err(VmError::NoSuchMethod(format!("java.math.BigDecimal.{name}{sig}"))),
        }
    }
}
