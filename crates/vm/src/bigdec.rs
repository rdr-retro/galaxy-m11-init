//! `java.math.BigDecimal` arithmetic: unscaled `BigInt` + scale,
//! value = unscaled × 10^-scale, with Java's `RoundingMode`s,
//! `MathContext` precision and `toString` formats.

use crate::bigint::BigInt;
use std::cmp::Ordering;

/// java.math.RoundingMode ordinals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    Up = 0,
    Down = 1,
    Ceiling = 2,
    Floor = 3,
    HalfUp = 4,
    HalfDown = 5,
    HalfEven = 6,
    Unnecessary = 7,
}

impl Rounding {
    pub fn from_ordinal(o: i32) -> Self {
        match o {
            0 => Rounding::Up,
            1 => Rounding::Down,
            2 => Rounding::Ceiling,
            3 => Rounding::Floor,
            4 => Rounding::HalfUp,
            5 => Rounding::HalfDown,
            6 => Rounding::HalfEven,
            _ => Rounding::Unnecessary,
        }
    }
    pub const NAMES: [&'static str; 8] =
        ["UP", "DOWN", "CEILING", "FLOOR", "HALF_UP", "HALF_DOWN", "HALF_EVEN", "UNNECESSARY"];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dec {
    pub unscaled: BigInt,
    pub scale: i32,
}

fn ten_pow(n: u32) -> BigInt {
    BigInt::from_i64(10).pow(n)
}

/// n / d rounded with `rm`; Err when UNNECESSARY and inexact.
fn div_round(n: &BigInt, d: &BigInt, rm: Rounding) -> Result<BigInt, String> {
    let (q, r) = n.divmod(d).ok_or("Division by zero")?;
    if r.sign == 0 {
        return Ok(q);
    }
    let negative = (n.sign < 0) != (d.sign < 0);
    let twice = r.abs().add(&r.abs());
    let half = twice.cmp(&d.abs());
    let away = match rm {
        Rounding::Up => true,
        Rounding::Down => false,
        Rounding::Ceiling => !negative,
        Rounding::Floor => negative,
        Rounding::HalfUp => half != Ordering::Less,
        Rounding::HalfDown => half == Ordering::Greater,
        Rounding::HalfEven => {
            half == Ordering::Greater
                || (half == Ordering::Equal && {
                    let two = BigInt::from_i64(2);
                    q.modulo(&two).map(|m| m.sign != 0).unwrap_or(false)
                })
        }
        Rounding::Unnecessary => return Err("Rounding necessary".into()),
    };
    if !away {
        return Ok(q);
    }
    // divmod truncates toward zero: step away from zero.
    Ok(if negative { q.sub(&BigInt::one()) } else { q.add(&BigInt::one()) })
}

impl Dec {
    pub fn new(unscaled: BigInt, scale: i32) -> Self {
        Dec { unscaled, scale }
    }

    pub fn from_i64(v: i64) -> Self {
        Dec::new(BigInt::from_i64(v), 0)
    }

    pub fn zero() -> Self {
        Dec::from_i64(0)
    }

    /// BigDecimal(String): [sign] digits [. digits] [e [sign] digits].
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let (mantissa, exp) = match s.find(['e', 'E']) {
            Some(i) => (&s[..i], s[i + 1..].trim_start_matches('+').parse::<i64>().ok()?),
            None => (s, 0),
        };
        let (neg, body) = match mantissa.as_bytes().first()? {
            b'-' => (true, &mantissa[1..]),
            b'+' => (false, &mantissa[1..]),
            _ => (false, mantissa),
        };
        let (int_part, frac_part) = match body.split_once('.') {
            Some((i, f)) => (i, f),
            None => (body, ""),
        };
        if int_part.is_empty() && frac_part.is_empty() {
            return None;
        }
        if !int_part.chars().chain(frac_part.chars()).all(|c| c.is_ascii_digit()) {
            return None;
        }
        let digits = format!("{int_part}{frac_part}");
        let mut unscaled = BigInt::parse(if digits.is_empty() { "0" } else { &digits }, 10)?;
        if neg {
            unscaled = unscaled.neg();
        }
        let scale = frac_part.len() as i64 - exp;
        if scale.abs() > i32::MAX as i64 {
            return None;
        }
        Some(Dec::new(unscaled, scale as i32))
    }

    /// BigDecimal.valueOf(double): through Double.toString.
    pub fn from_f64(v: f64) -> Option<Self> {
        if !v.is_finite() {
            return None;
        }
        Dec::parse(&format!("{v:?}"))
    }

    pub fn signum(&self) -> i32 {
        self.unscaled.sign as i32
    }

    fn digits(&self) -> String {
        self.unscaled.abs().to_string_radix(10)
    }

    /// Number of significant digits of the unscaled value.
    pub fn precision(&self) -> i32 {
        if self.unscaled.sign == 0 {
            1
        } else {
            self.digits().len() as i32
        }
    }

    /// Same value at a larger scale (exact).
    fn upscale(&self, scale: i32) -> BigInt {
        if scale <= self.scale {
            return self.unscaled.clone();
        }
        self.unscaled.mul(&ten_pow((scale - self.scale) as u32))
    }

    pub fn set_scale(&self, scale: i32, rm: Rounding) -> Result<Self, String> {
        if scale >= self.scale {
            return Ok(Dec::new(self.upscale(scale), scale));
        }
        let d = ten_pow((self.scale - scale) as u32);
        Ok(Dec::new(div_round(&self.unscaled, &d, rm)?, scale))
    }

    /// round(MathContext): to `prec` significant digits (0 = none).
    pub fn round(&self, prec: i32, rm: Rounding) -> Result<Self, String> {
        let p = self.precision();
        if prec <= 0 || p <= prec {
            return Ok(self.clone());
        }
        let drop = p - prec;
        let r = self.set_scale(self.scale - drop, rm)?;
        // Rounding up may add a digit (999 -> 1000).
        if r.precision() > prec {
            return r.set_scale(r.scale - 1, rm);
        }
        Ok(r)
    }

    pub fn add(&self, o: &Self) -> Self {
        let s = self.scale.max(o.scale);
        Dec::new(self.upscale(s).add(&o.upscale(s)), s)
    }

    pub fn sub(&self, o: &Self) -> Self {
        self.add(&o.neg())
    }

    pub fn mul(&self, o: &Self) -> Self {
        Dec::new(self.unscaled.mul(&o.unscaled), self.scale.saturating_add(o.scale))
    }

    pub fn neg(&self) -> Self {
        Dec::new(self.unscaled.neg(), self.scale)
    }

    pub fn abs(&self) -> Self {
        Dec::new(self.unscaled.abs(), self.scale)
    }

    pub fn pow(&self, n: u32) -> Self {
        Dec::new(self.unscaled.pow(n), self.scale.saturating_mul(n as i32))
    }

    /// divide(divisor, scale, roundingMode).
    pub fn div_scale(&self, o: &Self, scale: i32, rm: Rounding) -> Result<Self, String> {
        if o.unscaled.sign == 0 {
            return Err(if self.unscaled.sign == 0 { "Division undefined" } else { "Division by zero" }.into());
        }
        // self/o at `scale`: (u1 * 10^(scale - s1 + s2)) / u2.
        let shift = scale as i64 - self.scale as i64 + o.scale as i64;
        let (n, d) = if shift >= 0 {
            (self.unscaled.mul(&ten_pow(shift as u32)), o.unscaled.clone())
        } else {
            (self.unscaled.clone(), o.unscaled.mul(&ten_pow((-shift) as u32)))
        };
        Ok(Dec::new(div_round(&n, &d, rm)?, scale))
    }

    /// divide(divisor, MathContext): `prec` significant digits,
    /// trailing zeros stripped down to the preferred scale.
    pub fn div_mc(&self, o: &Self, prec: i32, rm: Rounding) -> Result<Self, String> {
        if prec <= 0 {
            return self.div_exact(o);
        }
        if o.unscaled.sign == 0 {
            return Err(if self.unscaled.sign == 0 { "Division undefined" } else { "Division by zero" }.into());
        }
        let preferred = self.scale as i64 - o.scale as i64;
        if self.unscaled.sign == 0 {
            return Ok(Dec::new(BigInt::zero(), preferred.clamp(i32::MIN as i64, i32::MAX as i64) as i32));
        }
        // Adjusted exponents give the result's magnitude.
        let adj = |d: &Dec| d.precision() as i64 - 1 - d.scale as i64;
        let est = adj(self) - adj(o);
        let scale = (prec as i64 - 1 - est + 1).clamp(i32::MIN as i64 / 2, i32::MAX as i64 / 2) as i32;
        let q = self.div_scale(o, scale, rm)?.round(prec, rm)?;
        Ok(q.strip_to(preferred))
    }

    /// divide(divisor): exact quotient or ArithmeticException.
    pub fn div_exact(&self, o: &Self) -> Result<Self, String> {
        if o.unscaled.sign == 0 {
            return Err(if self.unscaled.sign == 0 { "Division undefined" } else { "Division by zero" }.into());
        }
        let preferred = self.scale as i64 - o.scale as i64;
        // A terminating quotient needs at most this many digits.
        let max_digits = self.precision() + (o.precision() as f64 * 3.33).ceil() as i32 + 3;
        let adj = |d: &Dec| d.precision() as i64 - 1 - d.scale as i64;
        let est = adj(self) - adj(o);
        let scale = (max_digits as i64 - est).clamp(i32::MIN as i64 / 2, i32::MAX as i64 / 2) as i32;
        let q = self
            .div_scale(o, scale, Rounding::Unnecessary)
            .map_err(|_| "Non-terminating decimal expansion; no exact representable decimal result.".to_string())?;
        Ok(q.strip_to(preferred))
    }

    /// Remove trailing zeros while scale > `preferred`.
    fn strip_to(&self, preferred: i64) -> Self {
        let mut cur = self.clone();
        let ten = BigInt::from_i64(10);
        while (cur.scale as i64) > preferred && cur.unscaled.sign != 0 {
            match cur.unscaled.divmod(&ten) {
                Some((q, r)) if r.sign == 0 => cur = Dec::new(q, cur.scale - 1),
                _ => break,
            }
        }
        if cur.unscaled.sign == 0 && (cur.scale as i64) > preferred {
            cur.scale = preferred.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        }
        cur
    }

    pub fn strip_trailing_zeros(&self) -> Self {
        if self.unscaled.sign == 0 {
            return Dec::zero();
        }
        self.strip_to(i32::MIN as i64)
    }

    /// divideToIntegralValue / remainder (truncating).
    pub fn rem(&self, o: &Self) -> Result<Self, String> {
        let q = self.div_scale(o, 0, Rounding::Down)?;
        Ok(self.sub(&q.mul(o)))
    }

    pub fn cmp(&self, o: &Self) -> Ordering {
        let s = self.scale.max(o.scale);
        self.upscale(s).cmp(&o.upscale(s))
    }

    pub fn move_point(&self, n: i32) -> Self {
        // movePointRight(n): scale - n, never negative scale.
        let d = Dec::new(self.unscaled.clone(), self.scale - n);
        if d.scale < 0 {
            Dec::new(d.upscale(0), 0)
        } else {
            d
        }
    }

    pub fn to_f64(&self) -> f64 {
        self.to_sci_string().parse().unwrap_or(f64::NAN)
    }

    /// Integer part (truncated), for intValue/longValue.
    pub fn to_i64_trunc(&self) -> i64 {
        let t = self.set_scale(0, Rounding::Down).unwrap_or_else(|_| Dec::zero());
        let s = t.unscaled.to_string_radix(10);
        s.parse::<i128>().map(|v| v as i64).unwrap_or(0)
    }

    pub fn to_plain_string(&self) -> String {
        let neg = self.unscaled.sign < 0;
        let digits = self.digits();
        let body = if self.scale <= 0 {
            if self.unscaled.sign == 0 {
                "0".to_string()
            } else {
                format!("{digits}{}", "0".repeat((-self.scale) as usize))
            }
        } else {
            let s = self.scale as usize;
            if digits.len() > s {
                format!("{}.{}", &digits[..digits.len() - s], &digits[digits.len() - s..])
            } else {
                format!("0.{}{}", "0".repeat(s - digits.len()), digits)
            }
        };
        if neg { format!("-{body}") } else { body }
    }

    /// BigDecimal.toString: plain unless scale < 0 or the adjusted
    /// exponent is below -6, then scientific notation.
    pub fn to_sci_string(&self) -> String {
        let digits = self.digits();
        let adjusted = digits.len() as i64 - 1 - self.scale as i64;
        if self.scale >= 0 && adjusted >= -6 {
            return self.to_plain_string();
        }
        let neg = if self.unscaled.sign < 0 { "-" } else { "" };
        let mantissa = if digits.len() > 1 {
            format!("{}.{}", &digits[..1], &digits[1..])
        } else {
            digits.clone()
        };
        let exp = if adjusted >= 0 { format!("+{adjusted}") } else { adjusted.to_string() };
        format!("{neg}{mantissa}E{exp}")
    }

    /// toEngineeringString: exponent a multiple of three.
    pub fn to_eng_string(&self) -> String {
        let digits = self.digits();
        let adjusted = digits.len() as i64 - 1 - self.scale as i64;
        if self.scale >= 0 && adjusted >= -6 {
            return self.to_plain_string();
        }
        let e3 = adjusted.div_euclid(3) * 3;
        let int_digits = (adjusted - e3 + 1) as usize;
        let neg = if self.unscaled.sign < 0 { "-" } else { "" };
        let padded = if digits.len() < int_digits {
            format!("{digits}{}", "0".repeat(int_digits - digits.len()))
        } else {
            digits.clone()
        };
        let mantissa = if padded.len() > int_digits {
            format!("{}.{}", &padded[..int_digits], &padded[int_digits..])
        } else {
            padded
        };
        if e3 == 0 {
            return format!("{neg}{mantissa}");
        }
        let exp = if e3 > 0 { format!("+{e3}") } else { e3.to_string() };
        format!("{neg}{mantissa}E{exp}")
    }

    /// Encoded form stored on the Java object: "unscaled:scale".
    pub fn encode(&self) -> String {
        format!("{}:{}", self.unscaled.to_string_radix(10), self.scale)
    }

    pub fn decode(s: &str) -> Option<Self> {
        let (u, sc) = s.split_once(':')?;
        Some(Dec::new(BigInt::parse(u, 10)?, sc.parse().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Dec {
        Dec::parse(s).unwrap()
    }

    #[test]
    fn parse_and_print() {
        assert_eq!(d("12.340").to_sci_string(), "12.340");
        assert_eq!(d("-0.001").to_sci_string(), "-0.001");
        assert_eq!(d("1E+3").to_sci_string(), "1E+3");
        assert_eq!(d("1E+3").to_plain_string(), "1000");
        assert_eq!(d("0.00000001").to_sci_string(), "1E-8");
        assert_eq!(d("123.45e-2").to_sci_string(), "1.2345");
        assert_eq!(Dec::from_f64(0.1).unwrap().to_sci_string(), "0.1");
    }

    #[test]
    fn arithmetic() {
        assert_eq!(d("1.10").add(&d("2.205")).to_sci_string(), "3.305");
        assert_eq!(d("1.5").mul(&d("2.0")).to_sci_string(), "3.00");
        assert_eq!(d("10").sub(&d("0.01")).to_sci_string(), "9.99");
        assert_eq!(d("2").pow(10).to_sci_string(), "1024");
        assert_eq!(d("7").rem(&d("3")).unwrap().to_sci_string(), "1");
        assert_eq!(d("2.50").cmp(&d("2.5")), Ordering::Equal);
    }

    #[test]
    fn division() {
        // Rule of three: 10 * 3 / 2 = 15.
        assert_eq!(d("30").div_exact(&d("2")).unwrap().to_sci_string(), "15");
        assert_eq!(d("1").div_exact(&d("8")).unwrap().to_sci_string(), "0.125");
        assert!(d("1").div_exact(&d("3")).is_err());
        assert_eq!(d("1").div_mc(&d("3"), 34, Rounding::HalfEven).unwrap().to_sci_string(),
                   "0.3333333333333333333333333333333333");
        assert_eq!(d("2").div_mc(&d("3"), 5, Rounding::HalfUp).unwrap().to_sci_string(), "0.66667");
        assert_eq!(d("10").div_mc(&d("4"), 34, Rounding::HalfEven).unwrap().to_sci_string(), "2.5");
        assert_eq!(d("1").div_scale(&d("3"), 2, Rounding::HalfUp).unwrap().to_sci_string(), "0.33");
        assert_eq!(d("-1").div_scale(&d("3"), 2, Rounding::Floor).unwrap().to_sci_string(), "-0.34");
        assert!(d("1").div_exact(&d("0")).is_err());
    }

    #[test]
    fn rounding() {
        assert_eq!(d("2.345").set_scale(2, Rounding::HalfEven).unwrap().to_sci_string(), "2.34");
        assert_eq!(d("2.355").set_scale(2, Rounding::HalfEven).unwrap().to_sci_string(), "2.36");
        assert_eq!(d("-2.5").set_scale(0, Rounding::HalfUp).unwrap().to_sci_string(), "-3");
        assert_eq!(d("9.99").round(2, Rounding::HalfUp).unwrap().to_sci_string(), "10");
        assert_eq!(d("123.4500").strip_trailing_zeros().to_sci_string(), "123.45");
        assert_eq!(d("1200").strip_trailing_zeros().to_sci_string(), "1.2E+3");
        assert_eq!(d("12345").round(3, Rounding::HalfUp).unwrap().to_eng_string(), "12.3E+3");
    }
}
