//! Firma de un APK (esquema v2 de Android): de quién es y si su contenido es
//! el que firmó. Sirve para saber si dos apps son del mismo autor.
#[cfg(feature = "tls")]
use std::os::unix::fs::FileExt;
use std::path::Path;

/// Certificados cuya firma del APK es válida (vacío si no hay ninguna).
#[cfg(feature = "tls")]
pub(crate) fn signers(apk: &Path) -> Vec<Vec<u8>> { read(apk).unwrap_or_default() }
/// Sin criptografía en esta compilación no se puede comprobar nada.
#[cfg(not(feature = "tls"))]
pub(crate) fn signers(_: &Path) -> Vec<Vec<u8>> { Vec::new() }

#[cfg(feature = "tls")]
const V2: u32 = 0x7109_871a;
#[cfg(feature = "tls")]
const CHUNK: u64 = 1 << 20;

#[cfg(feature = "tls")]
fn u32_at(b: &[u8], i: usize) -> Option<usize> { Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize) }

/// Saca de `b` un trozo precedido por su longitud.
#[cfg(feature = "tls")]
fn piece<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u32_at(b, 0)?;
    let out = b.get(4..4usize.checked_add(n)?)?;
    *b = &b[4 + n..];
    Some(out)
}

#[cfg(feature = "tls")]
fn sha256(data: &[u8]) -> Vec<u8> {
    match rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256 {
        rustls::SupportedCipherSuite::Tls13(s) => s.common.hash_provider.hash(data).as_ref().to_vec(),
        _ => crate::sha256_digest(data).to_vec(),
    }
}

#[cfg(feature = "tls")]
fn read(apk: &Path) -> Option<Vec<Vec<u8>>> {
    let file = std::fs::File::open(apk).ok()?;
    let len = file.metadata().ok()?.len();
    let take = |at: u64, n: u64| -> Option<Vec<u8>> {
        if at.checked_add(n)? > len { return None; }
        let mut b = vec![0; n as usize];
        file.read_exact_at(&mut b, at).ok()?;
        Some(b)
    };
    // Final del ZIP, directorio central y, justo antes, el bloque de firmas.
    let tail = take(len - len.min(65_557), len.min(65_557))?;
    let e = (0..=tail.len().checked_sub(22)?).rev().find(|i| tail[*i..].starts_with(b"PK\x05\x06")
        && usize::from(u16::from_le_bytes([tail[i + 20], tail[i + 21]])) == tail.len() - i - 22)?;
    let end = len - (tail.len() - e) as u64;
    let central = u32_at(&tail, e + 16)? as u64;
    if central < 32 || central > end { return None; }
    let foot = take(central - 24, 24)?;
    if &foot[8..] != b"APK Sig Block 42" { return None; }
    let size = u64::from_le_bytes(foot[..8].try_into().ok()?);
    if !(24..=16 << 20).contains(&size) { return None; }
    let start = central.checked_sub(size + 8)?;
    let block = take(start + 8, size - 24)?;
    let (mut i, mut found) = (0usize, None);
    while i + 12 <= block.len() {
        let n = u64::from_le_bytes(block[i..i + 8].try_into().ok()?);
        let next = (i + 8).checked_add(usize::try_from(n).ok()?)?;
        if n < 4 || next > block.len() { return None; }
        if u32_at(&block, i + 8)? as u32 == V2 { found = Some(&block[i + 12..next]); }
        i = next;
    }
    let mut value = found?;
    let mut all = piece(&mut value)?;
    let mut out = Vec::new();
    let mut content: Option<Vec<u8>> = None;
    while !all.is_empty() {
        let mut signer = piece(&mut all)?;
        let (data, mut sigs, key) = (piece(&mut signer)?, piece(&mut signer)?, piece(&mut signer)?);
        let mut inner = data;
        let (mut digests, mut certs) = (piece(&mut inner)?, piece(&mut inner)?);
        let cert = piece(&mut certs)?;
        let (spki, bits) = crate::x509::spki(cert)?;
        if spki != key { return None; }
        // RSA con PKCS#1 o PSS y ECDSA, siempre con SHA-256.
        let mut algo = None;
        while !sigs.is_empty() {
            let mut s = piece(&mut sigs)?;
            let id = u32_at(s, 0)?;
            s = &s[4..];
            let sig = piece(&mut s)?;
            if algo.is_none() && matches!(id, 0x101 | 0x103 | 0x201) && signed(&bits, data, sig) { algo = Some(id); }
        }
        let algo = algo?;
        let mut wanted = None;
        while !digests.is_empty() {
            let mut d = piece(&mut digests)?;
            let id = u32_at(d, 0)?;
            d = &d[4..];
            if id == algo { wanted = piece(&mut d); }
        }
        if content.is_none() {
            let mut eocd = tail[e..].to_vec();
            eocd[16..20].copy_from_slice(&u32::try_from(start).ok()?.to_le_bytes());
            content = Some(digest(&file, start, central, end, &eocd)?);
        }
        if wanted? != content.as_deref()? { return None; }
        out.push(cert.to_vec());
    }
    Some(out)
}

#[cfg(feature = "tls")]
fn signed(key: &[u8], data: &[u8], sig: &[u8]) -> bool {
    rustls::crypto::ring::default_provider().signature_verification_algorithms.all.iter()
        .any(|a| a.verify_signature(key, data, sig).is_ok())
}

/// Resumen del contenido: trozos de 1 MB de las tres partes del ZIP.
#[cfg(feature = "tls")]
fn digest(file: &std::fs::File, start: u64, central: u64, end: u64, eocd: &[u8]) -> Option<Vec<u8>> {
    let mut chunks: Vec<(u64, u64)> = Vec::new();
    for (from, to) in [(0, start), (central, end)] {
        let mut at = from;
        while at < to { let n = CHUNK.min(to - at); chunks.push((at, n)); at += n; }
    }
    let one = |body: &[u8]| {
        let mut b = Vec::with_capacity(body.len() + 5);
        b.push(0xa5);
        b.extend_from_slice(&(body.len() as u32).to_le_bytes());
        b.extend_from_slice(body);
        sha256(&b)
    };
    let part = chunks.len().div_ceil(4).max(1);
    let hashes: Option<Vec<Vec<u8>>> = std::thread::scope(|s| {
        let jobs: Vec<_> = chunks.chunks(part).map(|c| s.spawn(move || {
            let mut buf = Vec::new();
            let mut out = Vec::with_capacity(c.len() * 32);
            for (at, n) in c {
                buf.resize(*n as usize, 0);
                file.read_exact_at(&mut buf, *at).ok()?;
                out.extend(one(&buf));
            }
            Some(out)
        })).collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    let mut top = vec![0x5a];
    top.extend_from_slice(&(chunks.len() as u32 + 1).to_le_bytes());
    for h in hashes? { top.extend(h); }
    top.extend(one(eocd));
    Some(sha256(&top))
}

#[cfg(all(test, feature = "tls"))]
mod tests {
    #[test]
    fn la_firma_vale_y_un_cambio_la_rompe() {
        let apk = include_bytes!("../../apk/assets/navegador.apk");
        let dir = std::env::temp_dir().join(format!("apksig-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("a.apk");
        std::fs::write(&good, apk).unwrap();
        assert_eq!(super::signers(&good).len(), 1);
        let mut bad = apk.to_vec();
        bad[100] ^= 1;
        let other = dir.join("b.apk");
        std::fs::write(&other, &bad).unwrap();
        assert!(super::signers(&other).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
