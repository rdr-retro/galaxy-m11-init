//! Minimal X.509 certificate parsing and signature verification
//! (RSA PKCS#1 v1.5 and ECDSA P-256/P-384) for
//! `java.security.cert.CertificateFactory` / `X509Certificate`.

use crate::bigint::BigInt;

#[derive(Debug, Clone, PartialEq)]
pub struct PublicKeyData {
    pub algorithm: String,
    pub spki_der: Vec<u8>,
    pub rsa: Option<(BigInt, BigInt)>, // modulus, exponent
    pub ec_curve_oid: Option<String>,
    pub ec_point: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct X509Cert {
    pub der: Vec<u8>,
    pub tbs_der: Vec<u8>,
    pub version: i32,
    pub serial: BigInt,
    pub sig_alg_oid: String,
    pub signature: Vec<u8>,
    pub issuer_der: Vec<u8>,
    pub issuer_name: String,
    pub subject_der: Vec<u8>,
    pub subject_name: String,
    pub not_before_ms: i64,
    pub not_after_ms: i64,
    pub public_key: PublicKeyData,
    pub san_dns: Vec<String>,
    pub san_other: Vec<(i32, String)>,
    pub basic_constraints_ca: Option<i32>,
    pub key_usage: Option<Vec<bool>>,
    pub extensions: Vec<(String, bool, Vec<u8>)>,
}

struct Tlv<'a> {
    tag: u8,
    constructed: bool,
    class: u8,
    header_len: usize,
    content: &'a [u8],
    full: &'a [u8],
}

fn read_tlv(data: &[u8]) -> Option<(Tlv<'_>, usize)> {
    if data.len() < 2 {
        return None;
    }
    let b0 = data[0];
    let class = b0 >> 6;
    let constructed = b0 & 0x20 != 0;
    let tag = b0 & 0x1F;
    if tag == 0x1F {
        return None; // multi-byte tags do not occur in certificates
    }
    let mut pos = 1;
    let first_len = data[pos];
    pos += 1;
    let len = if first_len & 0x80 == 0 {
        first_len as usize
    } else {
        let n = (first_len & 0x7F) as usize;
        if n == 0 || n > 4 || data.len() < pos + n {
            return None;
        }
        let mut v = 0usize;
        for i in 0..n {
            v = (v << 8) | data[pos + i] as usize;
        }
        pos += n;
        v
    };
    if data.len() < pos + len {
        return None;
    }
    Some((
        Tlv {
            tag,
            constructed,
            class,
            header_len: pos,
            content: &data[pos..pos + len],
            full: &data[..pos + len],
        },
        pos + len,
    ))
}

fn children(content: &[u8]) -> Option<Vec<Tlv<'_>>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < content.len() {
        let (tlv, used) = read_tlv(&content[pos..])?;
        out.push(tlv);
        pos += used;
    }
    Some(out)
}

fn oid_string(content: &[u8]) -> String {
    if content.is_empty() {
        return String::new();
    }
    let mut parts = vec![(content[0] / 40) as u64, (content[0] % 40) as u64];
    let mut v = 0u64;
    for &b in &content[1..] {
        v = (v << 7) | (b & 0x7F) as u64;
        if b & 0x80 == 0 {
            parts.push(v);
            v = 0;
        }
    }
    parts.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(".")
}

fn parse_time(tag: u8, content: &[u8]) -> i64 {
    // UTCTime YYMMDDHHMMSSZ or GeneralizedTime YYYYMMDDHHMMSSZ
    let s = String::from_utf8_lossy(content);
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    let (year, rest) = if tag == 23 {
        if digits.len() < 10 {
            return 0;
        }
        let yy: i64 = digits[0..2].parse().unwrap_or(0);
        (if yy < 50 { 2000 + yy } else { 1900 + yy }, &digits[2..])
    } else {
        if digits.len() < 12 {
            return 0;
        }
        (digits[0..4].parse().unwrap_or(0), &digits[4..])
    };
    if rest.len() < 10 {
        return 0;
    }
    let month: i64 = rest[0..2].parse().unwrap_or(1);
    let day: i64 = rest[2..4].parse().unwrap_or(1);
    let hour: i64 = rest[4..6].parse().unwrap_or(0);
    let min: i64 = rest[6..8].parse().unwrap_or(0);
    let sec: i64 = if rest.len() >= 12 { rest[8..10].parse().unwrap_or(0) } else { 0 };
    // Days since epoch (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    ((days * 24 + hour) * 3600 + min * 60 + sec) * 1000
}

fn rdn_name(name_der: &[u8]) -> String {
    // Name ::= SEQUENCE OF RDN (SET OF AttributeTypeAndValue)
    let Some((seq, _)) = read_tlv(name_der) else { return String::new() };
    let Some(rdns) = children(seq.content) else { return String::new() };
    let mut parts = Vec::new();
    for rdn in rdns {
        let Some(atvs) = children(rdn.content) else { continue };
        for atv in atvs {
            let Some(pair) = children(atv.content) else { continue };
            if pair.len() != 2 {
                continue;
            }
            let oid = oid_string(pair[0].content);
            let label = match oid.as_str() {
                "2.5.4.3" => "CN",
                "2.5.4.6" => "C",
                "2.5.4.7" => "L",
                "2.5.4.8" => "ST",
                "2.5.4.10" => "O",
                "2.5.4.11" => "OU",
                "2.5.4.5" => "SERIALNUMBER",
                "0.9.2342.19200300.100.1.25" => "DC",
                "0.9.2342.19200300.100.1.1" => "UID",
                _ => "OID",
            };
            let value = decode_string_value(pair[1].tag, pair[1].content);
            let escaped = value.replace(',', "\\,").replace('+', "\\+");
            parts.push(format!("{label}={escaped}"));
        }
    }
    parts.join(",")
}

fn decode_string_value(tag: u8, content: &[u8]) -> String {
    match tag {
        30 => {
            // BMPString UTF-16BE
            let units: Vec<u16> = content
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        28 => {
            let units: Vec<u32> = content
                .chunks_exact(4)
                .map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            units.iter().filter_map(|&u| char::from_u32(u)).collect()
        }
        _ => String::from_utf8_lossy(content).into_owned(),
    }
}

/// Clave pública de un certificado: la estructura entera y solo sus bits.
#[cfg_attr(not(feature = "tls"), allow(dead_code))]
pub(crate) fn spki(der: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let cert = children(read_tlv(der)?.0.content)?;
    let tbs = children(cert.first()?.content)?;
    let skip = tbs.first().is_some_and(|t| t.class == 2 && t.tag == 0) as usize;
    let key = tbs.get(skip + 5)?;
    let bits = children(key.content)?.get(1)?.content.get(1..)?.to_vec();
    Some((key.full.to_vec(), bits))
}

pub fn parse_certificate(der: &[u8]) -> Option<X509Cert> {
    let (cert, used) = read_tlv(der)?;
    if cert.tag != 16 || used == 0 {
        return None;
    }
    let der = der[..used].to_vec();
    let parts = children(cert.content)?;
    if parts.len() != 3 {
        return None;
    }
    let tbs = &parts[0];
    let sig_alg_seq = children(parts[1].content)?;
    let sig_alg_oid = oid_string(sig_alg_seq.first()?.content);
    let sig_bits = parts[2].content;
    if sig_bits.is_empty() {
        return None;
    }
    let signature = sig_bits[1..].to_vec(); // skip unused-bits byte

    let tbs_parts = children(tbs.content)?;
    let mut idx = 0;
    let mut version = 1;
    if tbs_parts.first().map(|t| t.class == 2 && t.tag == 0).unwrap_or(false) {
        let inner = children(tbs_parts[0].content)?;
        if let Some(v) = inner.first() {
            version = v.content.iter().fold(0i32, |a, &b| (a << 8) | b as i32) + 1;
        }
        idx = 1;
    }
    if tbs_parts.len() < idx + 6 {
        return None;
    }
    let serial = BigInt::from_bytes_be(tbs_parts[idx].content);
    let issuer = &tbs_parts[idx + 2];
    let validity = children(tbs_parts[idx + 3].content)?;
    if validity.len() != 2 {
        return None;
    }
    let not_before_ms = parse_time(validity[0].tag, validity[0].content);
    let not_after_ms = parse_time(validity[1].tag, validity[1].content);
    let subject = &tbs_parts[idx + 4];
    let spki = &tbs_parts[idx + 5];
    let public_key = parse_spki(spki.full)?;

    let mut san_dns = Vec::new();
    let mut san_other = Vec::new();
    let mut basic_constraints_ca = None;
    let mut key_usage = None;
    let mut extensions = Vec::new();
    for extra in &tbs_parts[idx + 6..] {
        if extra.class == 2 && extra.tag == 3 {
            let inner = children(extra.content)?;
            if let Some(seq) = inner.first() {
                if let Some(exts) = children(seq.content) {
                    for ext in exts {
                        let Some(fields) = children(ext.content) else { continue };
                        if fields.len() < 2 {
                            continue;
                        }
                        let oid = oid_string(fields[0].content);
                        let (critical, value) = if fields.len() >= 3 {
                            (fields[1].content.first().copied().unwrap_or(0) != 0, fields[2].content.to_vec())
                        } else {
                            (false, fields[1].content.to_vec())
                        };
                        match oid.as_str() {
                            "2.5.29.17" => {
                                if let Some((seq, _)) = read_tlv(&value) {
                                    if let Some(names) = children(seq.content) {
                                        for name in names {
                                            if name.class == 2 && name.tag == 2 {
                                                san_dns.push(String::from_utf8_lossy(name.content).into_owned());
                                            } else if name.class == 2 && name.tag == 7 {
                                                let ip = if name.content.len() == 4 {
                                                    name.content.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(".")
                                                } else {
                                                    name.content.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":")
                                                };
                                                san_other.push((7, ip));
                                            } else if name.class == 2 {
                                                san_other.push((name.tag as i32, String::from_utf8_lossy(name.content).into_owned()));
                                            }
                                        }
                                    }
                                }
                            }
                            "2.5.29.19" => {
                                basic_constraints_ca = Some(-1);
                                if let Some((seq, _)) = read_tlv(&value) {
                                    if let Some(fields2) = children(seq.content) {
                                        let mut is_ca = false;
                                        let mut path_len = -1;
                                        for f in fields2 {
                                            if f.tag == 1 {
                                                is_ca = f.content.first().copied().unwrap_or(0) != 0;
                                            } else if f.tag == 2 {
                                                path_len = f.content.iter().fold(0i32, |a, &b| (a << 8) | b as i32);
                                            }
                                        }
                                        if is_ca {
                                            basic_constraints_ca = Some(if path_len < 0 { i32::MAX } else { path_len });
                                        }
                                    }
                                }
                            }
                            "2.5.29.15" => {
                                if let Some((bits, _)) = read_tlv(&value) {
                                    if !bits.content.is_empty() {
                                        let unused = bits.content[0] as usize;
                                        let total = (bits.content.len() - 1) * 8 - unused;
                                        let mut usage = vec![false; 9];
                                        for i in 0..total.min(9) {
                                            usage[i] = (bits.content[1 + i / 8] >> (7 - i % 8)) & 1 == 1;
                                        }
                                        key_usage = Some(usage);
                                    }
                                }
                            }
                            _ => {}
                        }
                        extensions.push((oid, critical, value));
                    }
                }
            }
        }
    }

    Some(X509Cert {
        der,
        tbs_der: tbs.full.to_vec(),
        version,
        serial,
        sig_alg_oid,
        signature,
        issuer_der: issuer.full.to_vec(),
        issuer_name: rdn_name(issuer.full),
        subject_der: subject.full.to_vec(),
        subject_name: rdn_name(subject.full),
        not_before_ms,
        not_after_ms,
        public_key,
        san_dns,
        san_other,
        basic_constraints_ca,
        key_usage,
        extensions,
    })
}

pub fn parse_spki(spki_der: &[u8]) -> Option<PublicKeyData> {
    let (seq, _) = read_tlv(spki_der)?;
    let parts = children(seq.content)?;
    if parts.len() != 2 {
        return None;
    }
    let alg_parts = children(parts[0].content)?;
    let alg_oid = oid_string(alg_parts.first()?.content);
    let bits = parts[1].content;
    if bits.is_empty() {
        return None;
    }
    let key_bytes = &bits[1..];
    match alg_oid.as_str() {
        "1.2.840.113549.1.1.1" => {
            let (rsa_seq, _) = read_tlv(key_bytes)?;
            let rsa_parts = children(rsa_seq.content)?;
            if rsa_parts.len() != 2 {
                return None;
            }
            Some(PublicKeyData {
                algorithm: "RSA".into(),
                spki_der: spki_der.to_vec(),
                rsa: Some((
                    BigInt::from_bytes_be(rsa_parts[0].content),
                    BigInt::from_bytes_be(rsa_parts[1].content),
                )),
                ec_curve_oid: None,
                ec_point: None,
            })
        }
        "1.2.840.10045.2.1" => {
            let curve_oid = alg_parts.get(1).map(|p| oid_string(p.content));
            Some(PublicKeyData {
                algorithm: "EC".into(),
                spki_der: spki_der.to_vec(),
                rsa: None,
                ec_curve_oid: curve_oid,
                ec_point: Some(key_bytes.to_vec()),
            })
        }
        "1.3.101.112" => Some(PublicKeyData {
            algorithm: "Ed25519".into(),
            spki_der: spki_der.to_vec(),
            rsa: None,
            ec_curve_oid: None,
            ec_point: Some(key_bytes.to_vec()),
        }),
        _ => Some(PublicKeyData {
            algorithm: alg_oid,
            spki_der: spki_der.to_vec(),
            rsa: None,
            ec_curve_oid: None,
            ec_point: Some(key_bytes.to_vec()),
        }),
    }
}

pub fn sig_alg_name(oid: &str) -> &'static str {
    match oid {
        "1.2.840.113549.1.1.4" => "MD5withRSA",
        "1.2.840.113549.1.1.5" => "SHA1withRSA",
        "1.2.840.113549.1.1.11" => "SHA256withRSA",
        "1.2.840.113549.1.1.12" => "SHA384withRSA",
        "1.2.840.113549.1.1.13" => "SHA512withRSA",
        "1.2.840.113549.1.1.14" => "SHA224withRSA",
        "1.2.840.10045.4.1" => "SHA1withECDSA",
        "1.2.840.10045.4.3.1" => "SHA224withECDSA",
        "1.2.840.10045.4.3.2" => "SHA256withECDSA",
        "1.2.840.10045.4.3.3" => "SHA384withECDSA",
        "1.2.840.10045.4.3.4" => "SHA512withECDSA",
        "1.3.101.112" => "Ed25519",
        _ => "UNKNOWN",
    }
}

fn hash_for_oid(oid: &str, data: &[u8]) -> Option<(Vec<u8>, &'static [u8])> {
    // DigestInfo prefixes for RSA PKCS#1 v1.5.
    match oid {
        "1.2.840.113549.1.1.5" | "1.2.840.10045.4.1" => Some((
            crate::sha1_digest(data).to_vec(),
            &[0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x10],
        )),
        "1.2.840.113549.1.1.11" | "1.2.840.10045.4.3.2" => Some((
            crate::sha256_digest(data).to_vec(),
            &[0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05, 0x00, 0x04, 0x20],
        )),
        "1.2.840.113549.1.1.12" | "1.2.840.10045.4.3.3" => Some((
            crate::sha384_digest(data).to_vec(),
            &[0x30, 0x41, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02, 0x05, 0x00, 0x04, 0x30],
        )),
        "1.2.840.113549.1.1.13" | "1.2.840.10045.4.3.4" => Some((
            crate::sha512_digest(data).to_vec(),
            &[0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03, 0x05, 0x00, 0x04, 0x40],
        )),
        "1.2.840.113549.1.1.4" => Some((
            crate::md5_digest(data).to_vec(),
            &[0x30, 0x20, 0x30, 0x0c, 0x06, 0x08, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x02, 0x05, 0x05, 0x00, 0x04, 0x10],
        )),
        _ => None,
    }
}

impl X509Cert {
    /// Para qué sirve el certificado (OID de extKeyUsage), si lo dice.
    pub fn extended_key_usage(&self) -> Option<Vec<String>> {
        let (_, _, value) = self.extensions.iter().find(|(oid, ..)| oid == "2.5.29.37")?;
        let (seq, _) = read_tlv(value)?;
        Some(children(seq.content)?.iter().map(|o| oid_string(o.content)).collect())
    }
}

/// Verify this certificate's signature with the issuer's public key.
pub fn verify_signature(cert: &X509Cert, key: &PublicKeyData) -> bool {
    let Some((hash, prefix)) = hash_for_oid(&cert.sig_alg_oid, &cert.tbs_der) else {
        return false;
    };
    if let Some((n, e)) = &key.rsa {
        let sig = BigInt::from_sign_mag_bytes(1, &cert.signature);
        let Some(m) = sig.mod_pow(e, n) else { return false };
        let em = m.to_bytes_be();
        let k = (n.bit_length() + 7) / 8;
        // EM = 0x00 0x01 PS 0x00 DigestInfo; to_bytes_be strips the
        // leading zero, so compare the tail.
        let mut expected = vec![0x01u8];
        let ps_len = k.saturating_sub(prefix.len() + hash.len() + 3);
        expected.extend(std::iter::repeat(0xFF).take(ps_len));
        expected.push(0);
        expected.extend_from_slice(prefix);
        expected.extend_from_slice(&hash);
        let em_tail: Vec<u8> = em.iter().skip_while(|&&b| b == 0).copied().collect();
        return em_tail == expected;
    }
    if key.algorithm == "EC" {
        return verify_ecdsa(cert, key, &hash);
    }
    false
}

struct Curve {
    p: BigInt,
    a: BigInt,
    gx: BigInt,
    gy: BigInt,
    n: BigInt,
}

fn curve_for_oid(oid: &str) -> Option<Curve> {
    let h = |s: &str| BigInt::parse(s, 16).unwrap();
    match oid {
        // NIST P-256
        "1.2.840.10045.3.1.7" => Some(Curve {
            p: h("FFFFFFFF00000001000000000000000000000000FFFFFFFFFFFFFFFFFFFFFFFF"),
            a: h("FFFFFFFF00000001000000000000000000000000FFFFFFFFFFFFFFFFFFFFFFFC"),
            gx: h("6B17D1F2E12C4247F8BCE6E563A440F277037D812DEB33A0F4A13945D898C296"),
            gy: h("4FE342E2FE1A7F9B8EE7EB4A7C0F9E162BCE33576B315ECECBB6406837BF51F5"),
            n: h("FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551"),
        }),
        // NIST P-384
        "1.3.132.0.34" => Some(Curve {
            p: h("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEFFFFFFFF0000000000000000FFFFFFFF"),
            a: h("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEFFFFFFFF0000000000000000FFFFFFFC"),
            gx: h("AA87CA22BE8B05378EB1C71EF320AD746E1D3B628BA79B9859F741E082542A385502F25DBF55296C3A545E3872760AB7"),
            gy: h("3617DE4A96262C6F5D9E98BF9292DC29F8F41DBD289A147CE9DA3113B5F0B8C00A60B1CE1D7E819D7A431D7C90EA0E5F"),
            n: h("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFC7634D81F4372DDF581A0DB248B0A77AECEC196ACCC52973"),
        }),
        _ => None,
    }
}

type EcPoint = Option<(BigInt, BigInt)>;

fn ec_add(curve: &Curve, p1: &EcPoint, p2: &EcPoint) -> EcPoint {
    let (x1, y1) = p1.as_ref()?;
    let (x2, y2) = p2.as_ref()?;
    let p = &curve.p;
    let lambda = if x1 == x2 {
        if y1 != y2 || y1.sign == 0 {
            return None;
        }
        // (3x^2 + a) / 2y
        let num = x1.mul(x1).mul(&BigInt::from_i64(3)).add(&curve.a);
        let den = y1.mul(&BigInt::from_i64(2)).mod_inverse(p)?;
        num.mul(&den).modulo(p)?
    } else {
        let num = y2.sub(y1);
        let den = x2.sub(x1).mod_inverse(p)?;
        num.mul(&den).modulo(p)?
    };
    let x3 = lambda.mul(&lambda).sub(x1).sub(x2).modulo(p)?;
    let y3 = lambda.mul(&x1.sub(&x3)).sub(y1).modulo(p)?;
    Some((x3, y3))
}

fn ec_mul(curve: &Curve, k: &BigInt, point: &EcPoint) -> EcPoint {
    let mut result: EcPoint = None;
    let mut addend = point.clone();
    let bits = k.bit_length();
    for i in 0..bits {
        if k.test_bit(i) {
            result = if result.is_none() {
                addend.clone()
            } else {
                ec_add(curve, &result, &addend)
            };
        }
        if i + 1 < bits {
            addend = ec_add(curve, &addend, &addend);
        }
    }
    result
}

fn verify_ecdsa(cert: &X509Cert, key: &PublicKeyData, hash: &[u8]) -> bool {
    let Some(curve_oid) = &key.ec_curve_oid else { return false };
    let Some(curve) = curve_for_oid(curve_oid) else { return false };
    let Some(point) = &key.ec_point else { return false };
    if point.first() != Some(&0x04) {
        return false;
    }
    let coord_len = (point.len() - 1) / 2;
    if point.len() != 1 + 2 * coord_len {
        return false;
    }
    let qx = BigInt::from_sign_mag_bytes(1, &point[1..1 + coord_len]);
    let qy = BigInt::from_sign_mag_bytes(1, &point[1 + coord_len..]);
    // Signature ::= SEQUENCE { r INTEGER, s INTEGER }
    let Some((seq, _)) = read_tlv(&cert.signature) else { return false };
    let Some(parts) = children(seq.content) else { return false };
    if parts.len() != 2 {
        return false;
    }
    let r = BigInt::from_bytes_be(parts[0].content);
    let s = BigInt::from_bytes_be(parts[1].content);
    if r.sign <= 0 || s.sign <= 0 || r.cmp(&curve.n) != std::cmp::Ordering::Less
        || s.cmp(&curve.n) != std::cmp::Ordering::Less
    {
        return false;
    }
    let mut e = BigInt::from_sign_mag_bytes(1, hash);
    let hash_bits = hash.len() * 8;
    let n_bits = curve.n.bit_length();
    if hash_bits > n_bits {
        e = e.shift_right((hash_bits - n_bits) as i32);
    }
    let Some(w) = s.mod_inverse(&curve.n) else { return false };
    let u1 = e.mul(&w).modulo(&curve.n).unwrap();
    let u2 = r.mul(&w).modulo(&curve.n).unwrap();
    let g = Some((curve.gx.clone(), curve.gy.clone()));
    let q = Some((qx, qy));
    let p1 = ec_mul(&curve, &u1, &g);
    let p2 = ec_mul(&curve, &u2, &q);
    let sum = match (&p1, &p2) {
        (None, _) => p2,
        (_, None) => p1,
        _ => ec_add(&curve, &p1, &p2),
    };
    match sum {
        Some((x, _)) => x.modulo(&curve.n).map(|v| v == r).unwrap_or(false),
        None => false,
    }
}

/// System trust anchors (DER), as the device's CA store holds them:
/// /system/etc/security/cacerts on a device, the host bundle on a PC.
/// Loaded once.
pub fn system_ca_certs() -> &'static [X509Cert] {
    static CAS: std::sync::OnceLock<Vec<X509Cert>> = std::sync::OnceLock::new();
    CAS.get_or_init(|| {
        let mut out = Vec::new();
        let mut add_pem_text = |text: &str| {
            let mut rest = text;
            while let Some(start) = rest.find("-----BEGIN CERTIFICATE-----") {
                let Some(end) = rest[start..].find("-----END CERTIFICATE-----") else { break };
                let block = &rest[start..start + end + "-----END CERTIFICATE-----".len()];
                let der = decode_pem_or_der(block.as_bytes());
                if let Some(c) = parse_certificate(&der) {
                    out.push(c);
                }
                rest = &rest[start + end + 1..];
            }
        };
        if let Ok(dir) = std::fs::read_dir("/system/etc/security/cacerts") {
            for e in dir.flatten() {
                if let Ok(t) = std::fs::read_to_string(e.path()) {
                    add_pem_text(&t);
                }
            }
        }
        for f in ["/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt", "/etc/ssl/cert.pem"] {
            if let Ok(t) = std::fs::read_to_string(f) {
                add_pem_text(&t);
                break;
            }
        }
        out
    })
}

/// Accept DER directly or PEM (-----BEGIN CERTIFICATE-----).
pub fn decode_pem_or_der(raw: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(raw);
    if let Some(start) = text.find("-----BEGIN") {
        if let Some(end) = text[start..].find("-----END") {
            let body = &text[start..start + end];
            let b64: String = body
                .lines()
                .filter(|l| !l.starts_with("-----") && !l.contains(':'))
                .collect::<Vec<_>>()
                .join("");
            if let Some(der) = base64_decode(b64.as_bytes()) {
                return der;
            }
        }
    }
    raw.to_vec()
}

fn base64_decode(data: &[u8]) -> Option<Vec<u8>> {
    let mut vals = Vec::new();
    for &b in data {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        };
        vals.push(v);
    }
    let mut out = Vec::new();
    for chunk in vals.chunks(4) {
        if chunk.len() < 2 {
            break;
        }
        out.push((chunk[0] << 2) | (chunk[1] >> 4));
        if chunk.len() > 2 {
            out.push(((chunk[1] & 0xF) << 4) | (chunk[2] >> 2));
        }
        if chunk.len() > 3 {
            out.push(((chunk[2] & 0x3) << 6) | chunk[3]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i+2], 16).unwrap()).collect()
    }

    #[test]
    fn parse_and_verify_ec_and_rsa_self_signed() {
        let ec = parse_certificate(&unhex("308201cd30820172a00302010202141238ecba97b5d7ce9e1d1f6016f726c5a6c87343300a06082a8648ce3d04030230263115301306035504030c0c746573742e6578616d706c65310d300b060355040a0c0454657374301e170d3236313231393134323132365a170d3336313231363134323132365a30263115301306035504030c0c746573742e6578616d706c65310d300b060355040a0c04546573743059301306072a8648ce3d020106082a8648ce3d03010703420004220a3851e55d215df3018d7473d0693a14498702c1d362f6c0b940c904bc2adb8dab3902875da10eab5aa9b8063792edc370be713ae91f16d3e18ef24f6b8e1aa37e307c301d0603551d0e0416041430e54ef267a85fdf8deca90842c2221add26972d301f0603551d2304183016801430e54ef267a85fdf8deca90842c2221add26972d300f0603551d130101ff040530030101ff30290603551d1104223020820c746573742e6578616d706c6582107777772e746573742e6578616d706c65300a06082a8648ce3d0403020349003046022100fe7f3c9e6db788f0bdcabb7f9dff6b2d5beb838dc8cecf4e3f9338bb1da0ed01022100948e835d9e36ea27da36f61dce6d3cc767825934d90a7fc04190f941b00d592c")).expect("ec cert");
        assert_eq!(ec.subject_name, "CN=test.example,O=Test");
        assert_eq!(ec.san_dns, vec!["test.example".to_string(), "www.test.example".to_string()]);
        assert_eq!(ec.public_key.algorithm, "EC");
        assert!(verify_signature(&ec, &ec.public_key), "ECDSA verify");
        let rsa = parse_certificate(&unhex("3082032b30820213a003020102021460e7125473dd268c2bf2d230122bc62394b2f6a9300d06092a864886f70d01010b050030253114301206035504030c0b7273612e6578616d706c65310d300b060355040a0c0454657374301e170d3236313231393134323132375a170d3336313231363134323132375a30253114301206035504030c0b7273612e6578616d706c65310d300b060355040a0c045465737430820122300d06092a864886f70d01010105000382010f003082010a0282010100b50bcaa1887d01361a8c4285e8a6b4c43235465a0819552ba116e5e8a1fca8e50a3a7a458ab968b6647ac10635ba02b1a35aa2fc7d9242dc24208cd46d21192f8cc151b701a68a28bcd8c6de65b8dbb7abb8219bdbbe620ac51359c747570f91669945ab9d27178dec52e8dba87d8bd2ff6f06d621679bc2f95330acf5d5c4e25d4ce47d629954947b935b59546868392246219f849720ecd1aa699f8b9e3c5540ef194b07c4569e454abbc7a595163f9178c0f161b7c1fc40ef6eba736258ba66181aa9dba59fd676f07b0126aa00ad6cadf8915ac6477ba33eb9402e10d48ed2eb20d3dbcebae2ee6814cdac6c8da1145ba8dd6f3dc30dcb11e7deaedce9ff0203010001a3533051301d0603551d0e041604145d1237d3f90df71a832540d1cc79efde6f30a213301f0603551d230418301680145d1237d3f90df71a832540d1cc79efde6f30a213300f0603551d130101ff040530030101ff300d06092a864886f70d01010b050003820101001ad1e74afe04d8ae0b2e98ad784fad0fddb609916ba3dde152b3af101aeca5b9257b3eb478a50761f89377efb0296dfcb86caae65e83210b90a8f2561327fe0c07041ac307834dba65cc5590dff84d763f0b7b4c3c15759a31f3dc314b05af07c73d3491fc68fafd3593683e56e68193626276b4a03c95cd54e3e539246bc098cc91d782a95e5be10f1c0924c6e5bbefbfd7e0f3aeacb5ddf34e22776e6e80b04a2d70ed4bd7f8c71d06545538b0f52d5adf093e238785830e6663a424969daf9fef59bc955b108391874486ddb54801d3301fd019f106d0c1454457e31c6740291ea61b6ef5ee62a83a1dc2f12d0d4c21d0840d4869174f51f73aa276160df9")).expect("rsa cert");
        assert_eq!(rsa.public_key.algorithm, "RSA");
        assert!(verify_signature(&rsa, &rsa.public_key), "RSA verify");
        assert!(!verify_signature(&rsa, &ec.public_key));
        assert!(rsa.not_after_ms > rsa.not_before_ms);
    }
}
