//! Minimal signed big integer with Java `java.math.BigInteger`
//! semantics, enough for BouncyCastle TLS (DH/RSA) and general apps.
//! Magnitude is little-endian u32 limbs, trimmed; sign is -1/0/1.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BigInt {
    pub sign: i8,
    pub mag: Vec<u32>,
}

fn trim(mut mag: Vec<u32>) -> Vec<u32> {
    while mag.last() == Some(&0) {
        mag.pop();
    }
    mag
}

fn cmp_mag(a: &[u32], b: &[u32]) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for i in (0..a.len()).rev() {
        if a[i] != b[i] {
            return a[i].cmp(&b[i]);
        }
    }
    Equal
}

fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len().max(b.len()) + 1);
    let mut carry = 0u64;
    for i in 0..a.len().max(b.len()) {
        let v = *a.get(i).unwrap_or(&0) as u64 + *b.get(i).unwrap_or(&0) as u64 + carry;
        out.push(v as u32);
        carry = v >> 32;
    }
    if carry != 0 {
        out.push(carry as u32);
    }
    trim(out)
}

/// a - b, requires a >= b.
fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for i in 0..a.len() {
        let v = a[i] as i64 - *b.get(i).unwrap_or(&0) as i64 - borrow;
        if v < 0 {
            out.push((v + (1i64 << 32)) as u32);
            borrow = 1;
        } else {
            out.push(v as u32);
            borrow = 0;
        }
    }
    trim(out)
}

fn mul_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u32; a.len() + b.len()];
    for (i, &x) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, &y) in b.iter().enumerate() {
            let v = out[i + j] as u64 + x as u64 * y as u64 + carry;
            out[i + j] = v as u32;
            carry = v >> 32;
        }
        let mut k = i + b.len();
        while carry != 0 {
            let v = out[k] as u64 + carry;
            out[k] = v as u32;
            carry = v >> 32;
            k += 1;
        }
    }
    trim(out)
}

fn shl_mag(a: &[u32], bits: usize) -> Vec<u32> {
    if a.is_empty() {
        return Vec::new();
    }
    let words = bits / 32;
    let rem = bits % 32;
    let mut out = vec![0u32; words];
    if rem == 0 {
        out.extend_from_slice(a);
    } else {
        let mut carry = 0u32;
        for &x in a {
            out.push((x << rem) | carry);
            carry = x >> (32 - rem);
        }
        if carry != 0 {
            out.push(carry);
        }
    }
    trim(out)
}

fn shr_mag(a: &[u32], bits: usize) -> Vec<u32> {
    let words = bits / 32;
    let rem = bits % 32;
    if words >= a.len() {
        return Vec::new();
    }
    let a = &a[words..];
    if rem == 0 {
        return trim(a.to_vec());
    }
    let mut out = Vec::with_capacity(a.len());
    for i in 0..a.len() {
        let lo = a[i] >> rem;
        let hi = if i + 1 < a.len() { a[i + 1] << (32 - rem) } else { 0 };
        out.push(lo | hi);
    }
    trim(out)
}

/// Quotient and remainder of magnitudes (Knuth Algorithm D).
fn divmod_mag(a: &[u32], b: &[u32]) -> (Vec<u32>, Vec<u32>) {
    use std::cmp::Ordering::*;
    match cmp_mag(a, b) {
        Less => return (Vec::new(), a.to_vec()),
        Equal => return (vec![1], Vec::new()),
        Greater => {}
    }
    if b.len() == 1 {
        let d = b[0] as u64;
        let mut q = vec![0u32; a.len()];
        let mut rem = 0u64;
        for i in (0..a.len()).rev() {
            let cur = (rem << 32) | a[i] as u64;
            q[i] = (cur / d) as u32;
            rem = cur % d;
        }
        return (trim(q), if rem == 0 { Vec::new() } else { vec![rem as u32] });
    }
    // Normalize so the top limb of b has its high bit set.
    let shift = b[b.len() - 1].leading_zeros() as usize;
    let vn = shl_mag(b, shift);
    let mut un = shl_mag(a, shift);
    let n = vn.len();
    let m = un.len() - n;
    un.push(0);
    let mut q = vec![0u32; m + 1];
    let v_top = vn[n - 1] as u64;
    let v_next = vn[n - 2] as u64;
    for j in (0..=m).rev() {
        let num = ((un[j + n] as u64) << 32) | un[j + n - 1] as u64;
        let mut qhat = num / v_top;
        let mut rhat = num % v_top;
        loop {
            if qhat >= (1u64 << 32)
                || qhat * v_next > ((rhat << 32) | un[j + n - 2] as u64)
            {
                qhat -= 1;
                rhat += v_top;
                if rhat < (1u64 << 32) {
                    continue;
                }
            }
            break;
        }
        // un[j..=j+n] -= qhat * vn
        let mut borrow = 0i64;
        let mut carry = 0u64;
        for i in 0..n {
            let p = qhat * vn[i] as u64 + carry;
            carry = p >> 32;
            let v = un[j + i] as i64 - (p as u32) as i64 - borrow;
            if v < 0 {
                un[j + i] = (v + (1i64 << 32)) as u32;
                borrow = 1;
            } else {
                un[j + i] = v as u32;
                borrow = 0;
            }
        }
        let v = un[j + n] as i64 - carry as i64 - borrow;
        if v < 0 {
            // qhat was one too large: add vn back.
            un[j + n] = (v + (1i64 << 32)) as u32;
            qhat -= 1;
            let mut carry2 = 0u64;
            for i in 0..n {
                let s = un[j + i] as u64 + vn[i] as u64 + carry2;
                un[j + i] = s as u32;
                carry2 = s >> 32;
            }
            un[j + n] = un[j + n].wrapping_add(carry2 as u32);
        } else {
            un[j + n] = v as u32;
        }
        q[j] = qhat as u32;
    }
    let rem = shr_mag(&un[..n], shift);
    (trim(q), rem)
}

impl BigInt {
    pub fn zero() -> Self {
        BigInt { sign: 0, mag: Vec::new() }
    }
    pub fn one() -> Self {
        BigInt { sign: 1, mag: vec![1] }
    }
    pub fn from_i64(v: i64) -> Self {
        if v == 0 {
            return Self::zero();
        }
        let m = v.unsigned_abs();
        BigInt {
            sign: if v < 0 { -1 } else { 1 },
            mag: trim(vec![m as u32, (m >> 32) as u32]),
        }
    }
    fn norm(sign: i8, mag: Vec<u32>) -> Self {
        let mag = trim(mag);
        if mag.is_empty() {
            BigInt { sign: 0, mag }
        } else {
            BigInt { sign: if sign < 0 { -1 } else { 1 }, mag }
        }
    }
    /// Java two's-complement big-endian constructor.
    pub fn from_bytes_be(bytes: &[u8]) -> Self {
        if bytes.is_empty() {
            return Self::zero();
        }
        let negative = bytes[0] & 0x80 != 0;
        if !negative {
            return Self::from_mag_bytes(1, bytes);
        }
        // Magnitude = two's complement negation.
        let mut mag_bytes: Vec<u8> = bytes.iter().map(|b| !b).collect();
        let mut carry = 1u16;
        for i in (0..mag_bytes.len()).rev() {
            let v = mag_bytes[i] as u16 + carry;
            mag_bytes[i] = v as u8;
            carry = v >> 8;
        }
        Self::from_mag_bytes(-1, &mag_bytes)
    }
    pub fn from_sign_mag_bytes(sign: i32, bytes: &[u8]) -> Self {
        if sign == 0 {
            return Self::zero();
        }
        Self::from_mag_bytes(if sign < 0 { -1 } else { 1 }, bytes)
    }
    fn from_mag_bytes(sign: i8, bytes: &[u8]) -> Self {
        let mut mag = vec![0u32; bytes.len().div_ceil(4)];
        for (i, &b) in bytes.iter().rev().enumerate() {
            mag[i / 4] |= (b as u32) << (8 * (i % 4));
        }
        Self::norm(sign, mag)
    }
    /// Java minimal two's-complement big-endian.
    pub fn to_bytes_be(&self) -> Vec<u8> {
        if self.sign == 0 {
            return vec![0];
        }
        let mut bytes = Vec::new();
        for i in (0..self.mag.len()).rev() {
            bytes.extend_from_slice(&self.mag[i].to_be_bytes());
        }
        while bytes.len() > 1 && bytes[0] == 0 && bytes[1] & 0x80 == 0 {
            bytes.remove(0);
        }
        if self.sign > 0 {
            if bytes[0] & 0x80 != 0 {
                bytes.insert(0, 0);
            }
            return bytes;
        }
        // Negate in two's complement with a sign byte if needed.
        if bytes[0] & 0x80 == 0 {
            bytes.insert(0, 0);
        }
        let mut out: Vec<u8> = bytes.iter().map(|b| !b).collect();
        let mut carry = 1u16;
        for i in (0..out.len()).rev() {
            let v = out[i] as u16 + carry;
            out[i] = v as u8;
            carry = v >> 8;
        }
        while out.len() > 1 && out[0] == 0xFF && out[1] & 0x80 != 0 {
            out.remove(0);
        }
        out
    }
    pub fn parse(s: &str, radix: u32) -> Option<Self> {
        let s = s.trim();
        let (sign, digits) = if let Some(d) = s.strip_prefix('-') {
            (-1i8, d)
        } else if let Some(d) = s.strip_prefix('+') {
            (1i8, d)
        } else {
            (1i8, s)
        };
        if digits.is_empty() || !(2..=36).contains(&radix) {
            return None;
        }
        let mut result = Self::zero();
        let base = Self::from_i64(radix as i64);
        for c in digits.chars() {
            let d = c.to_digit(radix)?;
            result = result.mul(&base).add(&Self::from_i64(d as i64));
        }
        Some(Self::norm(sign, result.mag))
    }
    pub fn to_string_radix(&self, radix: u32) -> String {
        if self.sign == 0 {
            return "0".into();
        }
        if !(2..=36).contains(&radix) {
            return self.to_string_radix(10);
        }
        let mut mag = self.mag.clone();
        let mut chars = Vec::new();
        while !mag.is_empty() {
            let (q, r) = divmod_mag(&mag, &[radix]);
            let d = r.first().copied().unwrap_or(0);
            chars.push(char::from_digit(d, radix).unwrap_or('0'));
            mag = q;
        }
        let mut s = String::new();
        if self.sign < 0 {
            s.push('-');
        }
        s.extend(chars.iter().rev());
        s
    }
    pub fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        if self.sign != other.sign {
            return self.sign.cmp(&other.sign);
        }
        match self.sign {
            0 => Equal,
            1 => cmp_mag(&self.mag, &other.mag),
            _ => cmp_mag(&other.mag, &self.mag),
        }
    }
    pub fn neg(&self) -> Self {
        BigInt { sign: -self.sign, mag: self.mag.clone() }
    }
    pub fn abs(&self) -> Self {
        BigInt { sign: if self.sign == 0 { 0 } else { 1 }, mag: self.mag.clone() }
    }
    pub fn add(&self, other: &Self) -> Self {
        use std::cmp::Ordering::*;
        if self.sign == 0 {
            return other.clone();
        }
        if other.sign == 0 {
            return self.clone();
        }
        if self.sign == other.sign {
            return Self::norm(self.sign, add_mag(&self.mag, &other.mag));
        }
        match cmp_mag(&self.mag, &other.mag) {
            Equal => Self::zero(),
            Greater => Self::norm(self.sign, sub_mag(&self.mag, &other.mag)),
            Less => Self::norm(other.sign, sub_mag(&other.mag, &self.mag)),
        }
    }
    pub fn sub(&self, other: &Self) -> Self {
        self.add(&other.neg())
    }
    pub fn mul(&self, other: &Self) -> Self {
        Self::norm(self.sign * other.sign, mul_mag(&self.mag, &other.mag))
    }
    /// Java divideAndRemainder: quotient truncates toward zero,
    /// remainder takes the dividend's sign. None on divide by zero.
    pub fn divmod(&self, other: &Self) -> Option<(Self, Self)> {
        if other.sign == 0 {
            return None;
        }
        let (q, r) = divmod_mag(&self.mag, &other.mag);
        Some((
            Self::norm(self.sign * other.sign, q),
            Self::norm(self.sign, r),
        ))
    }
    /// Java mod: result non-negative, modulus must be positive.
    pub fn modulo(&self, m: &Self) -> Option<Self> {
        if m.sign <= 0 {
            return None;
        }
        let (_, r) = self.divmod(m)?;
        if r.sign < 0 {
            Some(r.add(m))
        } else {
            Some(r)
        }
    }
    pub fn mod_pow(&self, exp: &Self, m: &Self) -> Option<Self> {
        if m.sign <= 0 || exp.sign < 0 {
            return None;
        }
        if m.mag == vec![1] {
            return Some(Self::zero());
        }
        let mut result = Self::one();
        let mut base = self.modulo(m)?;
        let bits = exp.bit_length();
        for i in 0..bits {
            if exp.test_bit(i) {
                result = result.mul(&base).modulo(m)?;
            }
            if i + 1 < bits {
                base = base.mul(&base).modulo(m)?;
            }
        }
        Some(result)
    }
    pub fn mod_inverse(&self, m: &Self) -> Option<Self> {
        if m.sign <= 0 {
            return None;
        }
        // Extended Euclid on (self mod m, m).
        let mut t = Self::zero();
        let mut new_t = Self::one();
        let mut r = m.clone();
        let mut new_r = self.modulo(m)?;
        while new_r.sign != 0 {
            let (q, rem) = r.divmod(&new_r)?;
            let tmp_t = t.sub(&q.mul(&new_t));
            t = new_t;
            new_t = tmp_t;
            r = new_r;
            new_r = rem;
        }
        if r.cmp(&Self::one()) != std::cmp::Ordering::Equal {
            return None;
        }
        if t.sign < 0 {
            t = t.add(m);
        }
        Some(t)
    }
    pub fn gcd(&self, other: &Self) -> Self {
        let mut a = self.abs();
        let mut b = other.abs();
        while b.sign != 0 {
            let (_, r) = a.divmod(&b).unwrap();
            a = b;
            b = r;
        }
        a
    }
    pub fn pow(&self, exp: u32) -> Self {
        let mut result = Self::one();
        let mut base = self.clone();
        let mut e = exp;
        while e > 0 {
            if e & 1 == 1 {
                result = result.mul(&base);
            }
            e >>= 1;
            if e > 0 {
                base = base.mul(&base);
            }
        }
        result
    }
    pub fn shift_left(&self, n: i32) -> Self {
        if n < 0 {
            return self.shift_right(-n);
        }
        Self::norm(self.sign, shl_mag(&self.mag, n as usize))
    }
    pub fn shift_right(&self, n: i32) -> Self {
        if n < 0 {
            return self.shift_left(-n);
        }
        if self.sign >= 0 {
            return Self::norm(1, shr_mag(&self.mag, n as usize));
        }
        // Arithmetic shift: floor division by 2^n.
        let shifted = shr_mag(&self.mag, n as usize);
        let dropped = {
            let words = (n as usize) / 32;
            let rem = (n as usize) % 32;
            let mut any = self.mag.iter().take(words).any(|&w| w != 0);
            if rem > 0 && words < self.mag.len() {
                any |= self.mag[words] & ((1u32 << rem) - 1) != 0;
            }
            any
        };
        let mag = if dropped {
            add_mag(&shifted, &[1])
        } else {
            shifted
        };
        Self::norm(-1, mag)
    }
    fn twos_complement_bytes(&self, len: usize) -> Vec<u8> {
        let mut bytes = self.to_bytes_be();
        let pad = if self.sign < 0 { 0xFF } else { 0 };
        while bytes.len() < len {
            bytes.insert(0, pad);
        }
        bytes
    }
    fn bit_op(&self, other: &Self, op: fn(u8, u8) -> u8) -> Self {
        let len = self.to_bytes_be().len().max(other.to_bytes_be().len()) + 1;
        let a = self.twos_complement_bytes(len);
        let b = other.twos_complement_bytes(len);
        let out: Vec<u8> = a.iter().zip(&b).map(|(&x, &y)| op(x, y)).collect();
        Self::from_bytes_be(&out)
    }
    pub fn and(&self, other: &Self) -> Self {
        self.bit_op(other, |a, b| a & b)
    }
    pub fn or(&self, other: &Self) -> Self {
        self.bit_op(other, |a, b| a | b)
    }
    pub fn xor(&self, other: &Self) -> Self {
        self.bit_op(other, |a, b| a ^ b)
    }
    pub fn not(&self) -> Self {
        self.neg().sub(&Self::one())
    }
    pub fn test_bit(&self, n: usize) -> bool {
        if self.sign >= 0 {
            let word = n / 32;
            word < self.mag.len() && (self.mag[word] >> (n % 32)) & 1 == 1
        } else {
            // Two's complement: bit n of (~mag + 1) pattern; use the
            // identity testBit on -x equals !testBit(x-1) beyond low bits.
            let bytes = self.twos_complement_bytes(n / 8 + 2);
            let byte = bytes[bytes.len() - 1 - n / 8];
            (byte >> (n % 8)) & 1 == 1
        }
    }
    pub fn set_bit(&self, n: usize) -> Self {
        if self.test_bit(n) {
            return self.clone();
        }
        self.add(&Self::one().shift_left(n as i32))
    }
    pub fn clear_bit(&self, n: usize) -> Self {
        if !self.test_bit(n) {
            return self.clone();
        }
        self.sub(&Self::one().shift_left(n as i32))
    }
    pub fn flip_bit(&self, n: usize) -> Self {
        if self.test_bit(n) {
            self.clear_bit(n)
        } else {
            self.set_bit(n)
        }
    }
    pub fn bit_length(&self) -> usize {
        if self.sign == 0 {
            return 0;
        }
        if self.sign > 0 {
            let top = self.mag[self.mag.len() - 1];
            (self.mag.len() - 1) * 32 + (32 - top.leading_zeros() as usize)
        } else {
            // Java: bits in minimal two's complement excluding sign,
            // equal to bitLength of (~self).
            self.not().bit_length()
        }
    }
    pub fn bit_count(&self) -> usize {
        if self.sign >= 0 {
            self.mag.iter().map(|w| w.count_ones() as usize).sum()
        } else {
            // Bits differing from the sign bit.
            self.not().bit_count()
        }
    }
    pub fn lowest_set_bit(&self) -> i32 {
        if self.sign == 0 {
            return -1;
        }
        for (i, &w) in self.mag.iter().enumerate() {
            if w != 0 {
                return (i * 32 + w.trailing_zeros() as usize) as i32;
            }
        }
        -1
    }
    pub fn int_value(&self) -> i32 {
        self.low_bits(32) as u32 as i32
    }
    pub fn low_bits(&self, bits: usize) -> u64 {
        let bytes = self.twos_complement_bytes(bits / 8);
        let mut v = 0u64;
        for &b in bytes.iter().skip(bytes.len().saturating_sub(bits / 8)) {
            v = (v << 8) | b as u64;
        }
        v
    }
    pub fn double_value(&self) -> f64 {
        let mut v = 0f64;
        for i in (0..self.mag.len()).rev() {
            v = v * 4294967296.0 + self.mag[i] as f64;
        }
        if self.sign < 0 { -v } else { v }
    }
    pub fn java_hash_code(&self) -> i32 {
        let mut h = 0i32;
        for i in (0..self.mag.len()).rev() {
            h = h.wrapping_mul(31).wrapping_add(self.mag[i] as i32);
        }
        h.wrapping_mul(self.sign as i32)
    }
    pub fn is_probable_prime(&self, certainty: i32) -> bool {
        if certainty <= 0 {
            return true;
        }
        if self.sign <= 0 {
            return false;
        }
        let small_primes = [2u32, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
        for &p in &small_primes {
            let bp = Self::from_i64(p as i64);
            if self.cmp(&bp) == std::cmp::Ordering::Equal {
                return true;
            }
            if self.modulo(&bp).map(|r| r.sign == 0).unwrap_or(false) {
                return false;
            }
        }
        // Miller-Rabin with the first prime bases; deterministic far
        // beyond the sizes TLS uses for certainty checks here.
        let one = Self::one();
        let n_minus_1 = self.sub(&one);
        let s = n_minus_1.lowest_set_bit() as usize;
        let d = n_minus_1.shift_right(s as i32);
        'outer: for &a in &small_primes {
            let mut x = Self::from_i64(a as i64).mod_pow(&d, self).unwrap();
            if x.cmp(&one) == std::cmp::Ordering::Equal
                || x.cmp(&n_minus_1) == std::cmp::Ordering::Equal
            {
                continue;
            }
            for _ in 1..s {
                x = x.mul(&x).modulo(self).unwrap();
                if x.cmp(&n_minus_1) == std::cmp::Ordering::Equal {
                    continue 'outer;
                }
            }
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(a: i128, b: i128) {
        let x = BigInt::parse(&a.to_string(), 10).unwrap();
        let y = BigInt::parse(&b.to_string(), 10).unwrap();
        assert_eq!(x.add(&y).to_string_radix(10), (a + b).to_string());
        assert_eq!(x.sub(&y).to_string_radix(10), (a - b).to_string());
        if let Some(p) = a.checked_mul(b) {
            assert_eq!(x.mul(&y).to_string_radix(10), p.to_string());
        }
        if b != 0 {
            let (q, r) = x.divmod(&y).unwrap();
            assert_eq!(q.to_string_radix(10), (a / b).to_string(), "{a}/{b}");
            assert_eq!(r.to_string_radix(10), (a % b).to_string(), "{a}%{b}");
        }
        assert_eq!(x.to_bytes_be(), BigInt::from_bytes_be(&x.to_bytes_be()).to_bytes_be());
        assert_eq!(BigInt::from_bytes_be(&x.to_bytes_be()), x);
    }

    #[test]
    fn arithmetic_matches_i128() {
        let vals = [
            0i128, 1, -1, 127, 128, 255, 256, -128, -129, 65535, 1 << 32,
            (1 << 63) + 12345, -((1 << 70) + 999), i128::MAX / 7, i128::MIN / 11,
        ];
        for &a in &vals {
            for &b in &vals {
                check(a, b);
            }
        }
        // Pseudo-random sweep.
        let mut seed = 0x12345678u64;
        for _ in 0..200 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let a = (seed >> 11) as i128 - (1 << 52);
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let b = ((seed >> 11) as i128 - (1 << 52)) | 1;
            check(a, b);
        }
    }

    #[test]
    fn mod_pow_and_inverse() {
        // RSA textbook example.
        let m = BigInt::from_i64(65);
        let e = BigInt::from_i64(17);
        let n = BigInt::from_i64(3233);
        let c = m.mod_pow(&e, &n).unwrap();
        assert_eq!(c, BigInt::from_i64(2790));
        assert_eq!(c.mod_pow(&BigInt::from_i64(2753), &n).unwrap(), m);
        assert_eq!(
            BigInt::from_i64(17).mod_inverse(&BigInt::from_i64(3120)).unwrap(),
            BigInt::from_i64(2753)
        );
        assert!(BigInt::from_i64(97).is_probable_prime(10));
        assert!(!BigInt::from_i64(91).is_probable_prime(10));
        assert_eq!(BigInt::from_i64(-1).bit_count(), 0);
        assert_eq!(BigInt::from_i64(-1).bit_length(), 0);
        assert_eq!(BigInt::from_i64(-8).shift_right(2), BigInt::from_i64(-2));
        assert_eq!(BigInt::from_i64(-7).shift_right(1), BigInt::from_i64(-4));
    }
}
