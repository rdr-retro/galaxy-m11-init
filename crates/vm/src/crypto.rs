//! javax.crypto y java.security con cifrado de verdad: AES en
//! ECB/CBC/CTR/OFB/GCM, KeyGenerator, PBKDF2, azar del sistema y un
//! AndroidKeyStore por software cuyas claves no se pueden exportar.

use super::*;
use crate::android::{cls, hmac_digest, nm};
use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};
use ghash::{universal_hash::UniversalHash, GHash};

const CIPHER: &str = "Ljavax/crypto/Cipher;";
const KEYSPEC: &str = "Ljavax/crypto/spec/SecretKeySpec;";
const IVSPEC: &str = "Ljavax/crypto/spec/IvParameterSpec;";
const GCMSPEC: &str = "Ljavax/crypto/spec/GCMParameterSpec;";
const PBESPEC: &str = "Ljavax/crypto/spec/PBEKeySpec;";
const KEYGEN: &str = "Ljavax/crypto/KeyGenerator;";
const FACTORY: &str = "Ljavax/crypto/SecretKeyFactory;";
const MAC: &str = "Ljavax/crypto/Mac;";
const STORE: &str = "Ljava/security/KeyStore;";
const STORE_KEY: &str = "Landroid/security/keystore2/AndroidKeyStoreSecretKey;";
const STORE_ENTRY: &str = "Ljava/security/KeyStore$SecretKeyEntry;";
const GENSPEC: &str = "Landroid/security/keystore/KeyGenParameterSpec;";
const GENBUILDER: &str = "Landroid/security/keystore/KeyGenParameterSpec$Builder;";
const STR: &str = "Ljava/lang/String;";
const OBJ: &str = "Ljava/lang/Object;";

/// Bytes del generador del núcleo.
pub(crate) fn os_random(n: usize) -> Vec<u8> {
    use std::io::Read;
    let mut out = vec![0u8; n];
    // La llamada al núcleo no depende de que exista el nodo de /dev.
    #[cfg(target_os = "linux")]
    {
        let mut done = 0;
        while done < n {
            let got = unsafe { libc::getrandom(out[done..].as_mut_ptr().cast(), n - done, 0) };
            if got > 0 {
                done += got as usize;
            } else if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                break;
            }
        }
        if done == n {
            return out;
        }
    }
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut out))
        .expect("sin fuente de azar del sistema");
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode { Ecb, Cbc, Ctr, Ofb, Gcm }

#[derive(Clone)]
enum Aes { K128(aes::Aes128), K192(aes::Aes192), K256(aes::Aes256) }

impl Aes {
    fn new(key: &[u8]) -> Option<Self> {
        Some(match key.len() {
            16 => Aes::K128(aes::Aes128::new_from_slice(key).ok()?),
            24 => Aes::K192(aes::Aes192::new_from_slice(key).ok()?),
            32 => Aes::K256(aes::Aes256::new_from_slice(key).ok()?),
            _ => return None,
        })
    }
    fn enc(&self, b: &mut [u8; 16]) {
        let g = GenericArray::from_mut_slice(b);
        match self { Aes::K128(c) => c.encrypt_block(g), Aes::K192(c) => c.encrypt_block(g), Aes::K256(c) => c.encrypt_block(g) }
    }
    fn dec(&self, b: &mut [u8; 16]) {
        let g = GenericArray::from_mut_slice(b);
        match self { Aes::K128(c) => c.decrypt_block(g), Aes::K192(c) => c.decrypt_block(g), Aes::K256(c) => c.decrypt_block(g) }
    }
}

#[derive(Clone)]
pub(crate) struct CipherState {
    aes: Aes,
    mode: Mode,
    padding: bool,
    encrypt: bool,
    iv: Vec<u8>,
    tag_len: usize,
    /// Registro de encadenado (CBC), contador (CTR) o salida (OFB).
    reg: [u8; 16],
    /// Bytes de keystream sin gastar.
    stream: Vec<u8>,
    pending: Vec<u8>,
    aad: Vec<u8>,
}

fn block(s: &[u8]) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..s.len()].copy_from_slice(s);
    b
}

fn ghash(h: &[u8; 16], aad: &[u8], data: &[u8]) -> [u8; 16] {
    let mut g = GHash::new(GenericArray::from_slice(h));
    g.update_padded(aad);
    g.update_padded(data);
    let mut len = [0u8; 16];
    len[..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    len[8..].copy_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    g.update(&[GenericArray::clone_from_slice(&len)]);
    let mut out = [0u8; 16];
    out.copy_from_slice(&g.finalize());
    out
}

impl CipherState {
    fn reset(&mut self) {
        self.reg = if self.iv.len() == 16 { block(&self.iv) } else { [0; 16] };
        self.stream.clear();
        self.pending.clear();
        self.aad.clear();
    }

    fn update(&mut self, data: &[u8]) -> Vec<u8> {
        match self.mode {
            Mode::Gcm => { self.pending.extend_from_slice(data); vec![] }
            Mode::Ctr | Mode::Ofb => {
                let mut out = Vec::with_capacity(data.len());
                for &b in data {
                    if self.stream.is_empty() {
                        let mut k = self.reg;
                        self.aes.enc(&mut k);
                        if self.mode == Mode::Ofb { self.reg = k; } else { self.reg = u128::from_be_bytes(self.reg).wrapping_add(1).to_be_bytes(); }
                        self.stream.extend(k.iter().rev());
                    }
                    out.push(b ^ self.stream.pop().unwrap());
                }
                out
            }
            Mode::Ecb | Mode::Cbc => {
                self.pending.extend_from_slice(data);
                // Al descifrar con relleno se guarda el último bloque.
                let hold = self.padding && !self.encrypt;
                let mut n = self.pending.len() / 16 * 16;
                if hold && n == self.pending.len() && n > 0 { n -= 16; }
                let head: Vec<u8> = self.pending.drain(..n).collect();
                self.blocks(&head)
            }
        }
    }

    fn blocks(&mut self, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len());
        let cbc = self.mode == Mode::Cbc;
        for c in data.chunks_exact(16) {
            let mut b = block(c);
            if self.encrypt {
                if cbc { b.iter_mut().zip(self.reg).for_each(|(x, r)| *x ^= r); }
                self.aes.enc(&mut b);
                self.reg = b;
            } else {
                self.aes.dec(&mut b);
                if cbc { b.iter_mut().zip(self.reg).for_each(|(x, r)| *x ^= r); }
                self.reg = block(c);
            }
            out.extend_from_slice(&b);
        }
        out
    }

    fn finish(&mut self, data: &[u8]) -> Result<Vec<u8>, (&'static str, String)> {
        const BLOCK: &str = "Ljavax/crypto/IllegalBlockSizeException;";
        let mut out = self.update(data);
        match self.mode {
            Mode::Ctr | Mode::Ofb => {}
            Mode::Gcm => out = self.gcm()?,
            Mode::Ecb | Mode::Cbc if self.encrypt => {
                let mut last = std::mem::take(&mut self.pending);
                if self.padding {
                    let n = 16 - last.len() % 16;
                    last.resize(last.len() + n, n as u8);
                } else if !last.is_empty() {
                    return Err((BLOCK, "error:1e00006a:Cipher functions:OPENSSL_internal:DATA_NOT_MULTIPLE_OF_BLOCK_LENGTH".into()));
                }
                out.extend(self.blocks(&last));
            }
            _ => {
                let last = std::mem::take(&mut self.pending);
                if last.len() % 16 != 0 || (self.padding && last.is_empty() && !out.is_empty()) {
                    return Err((BLOCK, "error:1e00007b:Cipher functions:OPENSSL_internal:WRONG_FINAL_BLOCK_LENGTH".into()));
                }
                let mut tail = self.blocks(&last);
                if self.padding && !tail.is_empty() {
                    let n = *tail.last().unwrap() as usize;
                    if n == 0 || n > 16 || !tail[tail.len() - n..].iter().all(|b| *b as usize == n) {
                        return Err(("Ljavax/crypto/BadPaddingException;", "error:1e000065:Cipher functions:OPENSSL_internal:BAD_DECRYPT".into()));
                    }
                    tail.truncate(tail.len() - n);
                }
                out.extend(tail);
            }
        }
        self.reset();
        Ok(out)
    }

    fn gcm(&mut self) -> Result<Vec<u8>, (&'static str, String)> {
        let mut data = std::mem::take(&mut self.pending);
        let mut h = [0u8; 16];
        self.aes.enc(&mut h);
        let j0 = if self.iv.len() == 12 {
            let mut j = block(&self.iv);
            j[15] = 1;
            j
        } else {
            ghash(&h, &[], &self.iv)
        };
        let bad = || ("Ljavax/crypto/AEADBadTagException;", "error:1e000065:Cipher functions:OPENSSL_internal:BAD_DECRYPT".to_string());
        let given = if self.encrypt { vec![] } else {
            if data.len() < self.tag_len { return Err(bad()); }
            data.split_off(data.len() - self.tag_len)
        };
        let tag_of = |c: &[u8]| {
            let mut t = ghash(&h, &self.aad, c);
            let mut k = j0;
            self.aes.enc(&mut k);
            t.iter_mut().zip(k).for_each(|(x, y)| *x ^= y);
            t
        };
        if !self.encrypt {
            let t = tag_of(&data);
            if t.iter().zip(&given).fold(0u8, |a, (x, y)| a | (x ^ y)) != 0 { return Err(bad()); }
        }
        let mut ctr = j0;
        for c in data.chunks_mut(16) {
            let n = u32::from_be_bytes([ctr[12], ctr[13], ctr[14], ctr[15]]).wrapping_add(1);
            ctr[12..].copy_from_slice(&n.to_be_bytes());
            let mut k = ctr;
            self.aes.enc(&mut k);
            c.iter_mut().zip(k).for_each(|(x, y)| *x ^= y);
        }
        if self.encrypt {
            let t = tag_of(&data);
            data.extend_from_slice(&t[..self.tag_len]);
        }
        Ok(data)
    }
}

fn thr(class: &str, msg: impl Into<String>) -> VmError {
    VmError::Throw(class.into(), msg.into())
}

/// AES/modo/relleno; None si no está soportado.
fn parse_transform(t: &str) -> Option<(Mode, bool)> {
    let u = t.to_ascii_uppercase();
    let mut p = u.split('/');
    let alg = p.next()?;
    let (alg, mode) = match alg { "AES" | "AES_128" | "AES_256" => ("AES", p.next().unwrap_or("ECB")), _ => return None };
    let _ = alg;
    let pad = p.next().unwrap_or("PKCS5PADDING");
    let mode = match mode { "ECB" => Mode::Ecb, "CBC" => Mode::Cbc, "CTR" => Mode::Ctr, "OFB" => Mode::Ofb, "GCM" => Mode::Gcm, _ => return None };
    let padding = match pad { "NOPADDING" => false, "PKCS5PADDING" | "PKCS7PADDING" => matches!(mode, Mode::Ecb | Mode::Cbc), _ => return None };
    Some((mode, padding))
}

pub(crate) fn pbkdf2(alg: &str, pass: &[u8], salt: &[u8], iters: u32, len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 1u32;
    while out.len() < len {
        let mut u = hmac_digest(alg, pass, &[salt, &i.to_be_bytes()].concat());
        let mut t = u.clone();
        for _ in 1..iters {
            u = hmac_digest(alg, pass, &u);
            t.iter_mut().zip(&u).for_each(|(a, b)| *a ^= b);
        }
        out.extend(t);
        i += 1;
    }
    out.truncate(len);
    out
}

impl Vm {
    pub(crate) fn register_crypto(&mut self) {
        let key = "Ljava/security/Key;";
        let secret = "Ljavax/crypto/SecretKey;";
        let spec = "Ljava/security/spec/AlgorithmParameterSpec;";
        let rnd = "Ljava/security/SecureRandom;";
        let prov = "Ljava/security/Provider;";
        let inst = |c: &str| vec![
            ("getInstance", format!("({STR}){c}")), ("getInstance", format!("({STR}{STR}){c}")), ("getInstance", format!("({STR}{prov}){c}")),
        ];
        let key_methods = || vec![("getAlgorithm", format!("(){STR}")), ("getEncoded", "()[B".to_string()), ("getFormat", format!("(){STR}"))];
        let mut sets: Vec<(&str, Vec<(&str, String)>)> = vec![
            (CIPHER, inst(CIPHER)), (KEYGEN, inst(KEYGEN)), (FACTORY, inst(FACTORY)), (MAC, inst(MAC)), (STORE, inst(STORE)),
            (KEYSPEC, key_methods()), (STORE_KEY, key_methods()),
        ];
        sets.extend([
            (CIPHER, vec![
                ("init", format!("(I{key})V")), ("init", format!("(I{key}{spec})V")),
                ("init", format!("(I{key}{rnd})V")), ("init", format!("(I{key}{spec}{rnd})V")),
                ("update", "([B)[B".into()), ("update", "([BII)[B".into()), ("update", "([BII[B)I".into()), ("update", "([BII[BI)I".into()),
                ("doFinal", "()[B".into()), ("doFinal", "([B)[B".into()), ("doFinal", "([BII)[B".into()),
                ("doFinal", "([BI)I".into()), ("doFinal", "([BII[B)I".into()), ("doFinal", "([BII[BI)I".into()),
                ("updateAAD", "([B)V".into()), ("updateAAD", "([BII)V".into()),
                ("getIV", "()[B".into()), ("getBlockSize", "()I".into()), ("getOutputSize", "(I)I".into()),
                ("getAlgorithm", format!("(){STR}")),
            ]),
            (KEYSPEC, vec![("<init>", format!("([B{STR})V")), ("<init>", format!("([BII{STR})V"))]),
            (IVSPEC, vec![("<init>", "([B)V".into()), ("<init>", "([BII)V".into()), ("getIV", "()[B".into())]),
            (GCMSPEC, vec![("<init>", "(I[B)V".into()), ("<init>", "(I[BII)V".into()), ("getIV", "()[B".into()), ("getTLen", "()I".into())]),
            (PBESPEC, vec![
                ("<init>", "([C)V".into()), ("<init>", "([C[BI)V".into()), ("<init>", "([C[BII)V".into()), ("getPassword", "()[C".into()),
                ("getSalt", "()[B".into()), ("getIterationCount", "()I".into()), ("getKeyLength", "()I".into()), ("clearPassword", "()V".into()),
            ]),
            (KEYGEN, vec![
                ("init", "(I)V".into()), ("init", format!("(I{rnd})V")), ("init", format!("({rnd})V")), ("init", format!("({spec})V")),
                ("init", format!("({spec}{rnd})V")), ("generateKey", format!("(){secret}")),
            ]),
            (FACTORY, vec![("generateSecret", format!("(Ljava/security/spec/KeySpec;){secret}")), ("getAlgorithm", format!("(){STR}"))]),
            (MAC, vec![("init", format!("({key}{spec})V")), ("doFinal", "([BI)V".into())]),
            (STORE, vec![
                ("load", "(Ljava/security/KeyStore$LoadStoreParameter;)V".into()), ("load", "(Ljava/io/InputStream;[C)V".into()),
                ("containsAlias", format!("({STR})Z")), ("isKeyEntry", format!("({STR})Z")),
                ("getKey", format!("({STR}[C){key}")), ("deleteEntry", format!("({STR})V")),
                ("getEntry", format!("({STR}Ljava/security/KeyStore$ProtectionParameter;)Ljava/security/KeyStore$Entry;")),
                ("setCertificateEntry", format!("({STR}Ljava/security/cert/Certificate;)V")), ("getCertificate", format!("({STR})Ljava/security/cert/Certificate;")),
                ("aliases", "()Ljava/util/Enumeration;".into()), ("size", "()I".into()),
            ]),
            (STORE_ENTRY, vec![("getSecretKey", format!("(){secret}"))]),
            (GENBUILDER, vec![("<init>", format!("({STR}I)V")), ("setKeySize", format!("(I){GENBUILDER}")), ("build", format!("(){GENSPEC}"))]),
            (GENSPEC, vec![("getKeystoreAlias", format!("(){STR}")), ("getKeySize", "()I".into())]),
        ]);
        for (desc, methods) in sets {
            let info = self.classes.entry(desc.to_string()).or_insert_with(|| cls(desc, Some(OBJ), vec![], vec![]));
            for (n, s) in methods {
                info.methods.retain(|m| !(m.name == n && m.signature == s));
                let mut m = nm(n, &s);
                if n == "getInstance" { m.access_flags |= 0x0008; }
                info.methods.push(m);
            }
        }
        for (d, sup) in [
            ("Ljavax/crypto/AEADBadTagException;", "Ljavax/crypto/BadPaddingException;"),
            ("Ljava/security/UnrecoverableKeyException;", "Ljava/security/GeneralSecurityException;"),
            ("Ljava/security/spec/InvalidKeySpecException;", "Ljava/security/GeneralSecurityException;"),
        ] {
            self.classes.entry(d.into()).or_insert_with(|| cls(d, Some(sup), vec![], vec![]));
        }
    }

    fn key_bytes(&mut self, key: u32) -> Result<Vec<u8>, VmError> {
        if key == 0 {
            return Err(thr("Ljava/security/InvalidKeyException;", "key == null"));
        }
        if self.object_class(key) == Some(STORE_KEY) {
            let h = self.obj_field(key, STORE_KEY, "a2:key", "[B");
            return Ok(self.read_byte_array(h));
        }
        match self.call_instance(key, "getEncoded", "()[B", &[key])? {
            Outcome::ReturnObject(h) if h != 0 => Ok(self.read_byte_array(h)),
            _ => Err(thr("Ljava/security/InvalidKeyException;", "key.getEncoded() == null")),
        }
    }

    fn new_key(&mut self, bytes: &[u8], alg: &str) -> Result<u32, VmError> {
        let h = self.alloc_object(KEYSPEC)?;
        let b = self.alloc_byte_array(bytes);
        self.set_obj_field(h, KEYSPEC, "key", "[B", b);
        let a = self.alloc_string(alg);
        self.set_obj_field(h, KEYSPEC, "algorithm", STR, a);
        Ok(h)
    }

    fn slice_arg(&self, args: &[u32], sig: &str) -> Vec<u8> {
        let d = self.read_byte_array(args.get(1).copied().unwrap_or(0));
        if sig.starts_with("([BII") {
            let off = (args.get(2).copied().unwrap_or(0) as usize).min(d.len());
            let len = args.get(3).copied().unwrap_or(0) as usize;
            return d[off..off.saturating_add(len).min(d.len())].to_vec();
        }
        d
    }

    /// Devuelve un array nuevo o copia en el que da la app.
    fn emit(&mut self, out: Vec<u8>, args: &[u32], sig: &str) -> Result<Outcome, VmError> {
        let (dst, off) = match sig {
            "([BII[B)I" => (args[4], 0),
            "([BII[BI)I" => (args[4], args[5] as usize),
            "([BI)I" => (args[1], args[2] as usize),
            _ => return Ok(Outcome::ReturnObject(self.alloc_byte_array(&out))),
        };
        if self.array_len(dst).unwrap_or(0) < off + out.len() {
            return Err(thr("Ljavax/crypto/ShortBufferException;", format!("output buffer too small: {} needed", out.len())));
        }
        for (i, b) in out.iter().enumerate() {
            let _ = self.array_set_at(dst, off + i, *b as u64);
        }
        Ok(Outcome::ReturnInt(out.len() as i32))
    }

    fn keystore_dir(&self) -> std::path::PathBuf {
        self.data_root().join("misc/keystore")
    }

    fn keystore_file(&self, alias: &str) -> std::path::PathBuf {
        let hex: String = alias.bytes().map(|b| format!("{b:02x}")).collect();
        self.keystore_dir().join(hex)
    }

    /// Fichero: una línea con el algoritmo y después la clave.
    fn keystore_load(&mut self, alias: &str) -> Result<u32, VmError> {
        let Ok(data) = std::fs::read(self.keystore_file(alias)) else { return Ok(0) };
        let Some(nl) = data.iter().position(|b| *b == b'\n') else { return Ok(0) };
        let alg = String::from_utf8_lossy(&data[..nl]).into_owned();
        self.keystore_key(&data[nl + 1..], &alg)
    }

    fn keystore_key(&mut self, bytes: &[u8], alg: &str) -> Result<u32, VmError> {
        let h = self.alloc_object(STORE_KEY)?;
        let b = self.alloc_byte_array(bytes);
        self.set_obj_field(h, STORE_KEY, "a2:key", "[B", b);
        let a = self.alloc_string(alg);
        self.set_obj_field(h, STORE_KEY, "algorithm", STR, a);
        Ok(h)
    }

    fn keystore_save(&self, alias: &str, alg: &str, key: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::create_dir_all(self.keystore_dir())?;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(self.keystore_file(alias))?;
        f.write_all(alg.as_bytes())?;
        f.write_all(b"\n")?;
        f.write_all(key)
    }

    pub(crate) fn crypto_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let recv = args.first().copied().unwrap_or(0);
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if matches!(name, "toString" | "hashCode" | "equals" | "getClass") {
            return None;
        }
        Some((|| -> Result<Outcome, VmError> {
            let void = Ok(Outcome::ReturnVoid);
            let text = |vm: &Vm, h: u32| vm.string_value(h).unwrap_or("").to_string();
            match (declaring, name) {
                (CIPHER | KEYGEN | FACTORY, "getInstance") => {
                    let alg = text(self, a(0));
                    let up = alg.to_ascii_uppercase();
                    let ok = match declaring {
                        CIPHER => parse_transform(&alg).is_some(),
                        KEYGEN => up == "AES" || up.starts_with("HMACSHA"),
                        _ => up.starts_with("PBKDF2WITHHMACSHA"),
                    };
                    if !ok {
                        self.log_framework(format!("{declaring}: {alg} no disponible"));
                        return Err(thr("Ljava/security/NoSuchAlgorithmException;", format!("{alg} not available")));
                    }
                    let h = self.alloc_object(declaring)?;
                    self.set_obj_field(h, declaring, "algorithm", STR, a(0));
                    if sig.starts_with(&format!("({STR}{STR})")) && text(self, a(1)) == "AndroidKeyStore" {
                        self.set_obj_field(h, declaring, "a2:store", "Z", 1);
                    }
                    Ok(Outcome::ReturnObject(h))
                }
                (_, "getAlgorithm") => {
                    let class = self.object_class(recv).unwrap_or("").to_string();
                    Ok(Outcome::ReturnObject(self.obj_field(recv, &class, "algorithm", STR)))
                }
                (KEYSPEC, "<init>") => {
                    if a(1) == 0 { return Err(thr("Ljava/lang/IllegalArgumentException;", "Missing argument")); }
                    let b = self.slice_arg(args, sig);
                    if b.is_empty() { return Err(thr("Ljava/lang/IllegalArgumentException;", "Empty key")); }
                    let h = self.alloc_byte_array(&b);
                    self.set_obj_field(recv, KEYSPEC, "key", "[B", h);
                    self.set_obj_field(recv, KEYSPEC, "algorithm", STR, *args.last().unwrap());
                    void
                }
                (KEYSPEC, "getEncoded") => {
                    let h = self.obj_field(recv, KEYSPEC, "key", "[B");
                    let b = self.read_byte_array(h);
                    Ok(Outcome::ReturnObject(self.alloc_byte_array(&b)))
                }
                (KEYSPEC, "getFormat") => Ok(Outcome::ReturnObject(self.alloc_string("RAW"))),
                // Una clave del almacén no se puede sacar.
                (STORE_KEY, "getEncoded" | "getFormat") => Ok(Outcome::ReturnObject(0)),
                (IVSPEC | GCMSPEC, "<init>") => {
                    let skip = usize::from(declaring == GCMSPEC);
                    if skip == 1 { self.set_obj_field(recv, GCMSPEC, "tLen", "I", a(1)); }
                    if a(1 + skip) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                    let b = self.slice_arg(&args[skip..], if skip == 1 { sig.strip_prefix("(I").unwrap_or("") } else { sig });
                    let b = if skip == 1 && sig == "(I[BII)V" {
                        let d = self.read_byte_array(a(2));
                        let off = (a(3) as usize).min(d.len());
                        d[off..off.saturating_add(a(4) as usize).min(d.len())].to_vec()
                    } else { b };
                    let h = self.alloc_byte_array(&b);
                    self.set_obj_field(recv, declaring, "iv", "[B", h);
                    void
                }
                (IVSPEC | GCMSPEC, "getIV") => {
                    let h = self.obj_field(recv, declaring, "iv", "[B");
                    let b = self.read_byte_array(h);
                    Ok(Outcome::ReturnObject(self.alloc_byte_array(&b)))
                }
                (GCMSPEC, "getTLen") => Ok(Outcome::ReturnInt(self.obj_field(recv, GCMSPEC, "tLen", "I") as i32)),
                (PBESPEC, "<init>") => {
                    self.set_obj_field(recv, PBESPEC, "password", "[C", a(1));
                    self.set_obj_field(recv, PBESPEC, "salt", "[B", a(2));
                    self.set_obj_field(recv, PBESPEC, "iterations", "I", a(3));
                    self.set_obj_field(recv, PBESPEC, "keyLength", "I", a(4));
                    void
                }
                (PBESPEC, "clearPassword") => void,
                (PBESPEC, _) => Ok(match name {
                    "getPassword" => Outcome::ReturnObject(self.obj_field(recv, PBESPEC, "password", "[C")),
                    "getSalt" => Outcome::ReturnObject(self.obj_field(recv, PBESPEC, "salt", "[B")),
                    "getIterationCount" => Outcome::ReturnInt(self.obj_field(recv, PBESPEC, "iterations", "I") as i32),
                    _ => Outcome::ReturnInt(self.obj_field(recv, PBESPEC, "keyLength", "I") as i32),
                }),
                (FACTORY, "generateSecret") => {
                    let (alg_h, spec) = (self.obj_field(recv, FACTORY, "algorithm", STR), a(1));
                    let alg = text(self, alg_h);
                    let pw = self.obj_field(spec, PBESPEC, "password", "[C");
                    let units: Vec<u16> = (0..self.array_len(pw).unwrap_or(0)).map(|i| self.array_get_at(pw, i).unwrap_or(0) as u16).collect();
                    let up = alg.to_ascii_uppercase();
                    let pass = if up.ends_with("AND8BIT") { units.iter().map(|u| *u as u8).collect() } else { String::from_utf16_lossy(&units).into_bytes() };
                    let salt_h = self.obj_field(spec, PBESPEC, "salt", "[B");
                    let salt = self.read_byte_array(salt_h);
                    let iters = self.obj_field(spec, PBESPEC, "iterations", "I");
                    let bits = self.obj_field(spec, PBESPEC, "keyLength", "I") as usize;
                    if iters == 0 || bits == 0 {
                        return Err(thr("Ljava/security/spec/InvalidKeySpecException;", "Missing salt, iteration count or key length"));
                    }
                    let hash = up.trim_start_matches("PBKDF2WITH").trim_end_matches("AND8BIT").to_string();
                    let key = pbkdf2(&hash, &pass, &salt, iters, bits / 8);
                    Ok(Outcome::ReturnObject(self.new_key(&key, &alg)?))
                }
                (KEYGEN, "init") => {
                    if sig.starts_with("(I") {
                        self.set_obj_field(recv, KEYGEN, "bits", "I", a(1));
                    } else if sig.contains("AlgorithmParameterSpec") {
                        if self.object_class(a(1)) != Some(GENSPEC) {
                            return Err(thr("Ljava/security/InvalidAlgorithmParameterException;", "Unsupported params"));
                        }
                        let alias = self.obj_field(a(1), GENSPEC, "alias", STR);
                        let bits = self.obj_field(a(1), GENSPEC, "bits", "I");
                        self.set_obj_field(recv, KEYGEN, "alias", STR, alias);
                        self.set_obj_field(recv, KEYGEN, "bits", "I", bits);
                    }
                    void
                }
                (KEYGEN, "generateKey") => {
                    let alg_h = self.obj_field(recv, KEYGEN, "algorithm", STR);
                    let alg = text(self, alg_h);
                    let bits = match self.obj_field(recv, KEYGEN, "bits", "I") {
                        0 if alg.to_ascii_uppercase().contains("512") => 512,
                        0 => 256,
                        n => n,
                    };
                    let key = os_random(bits.div_ceil(8) as usize);
                    let h = if self.obj_field(recv, KEYGEN, "a2:store", "Z") != 0 {
                        let alias_h = self.obj_field(recv, KEYGEN, "alias", STR);
                        let alias = text(self, alias_h);
                        self.keystore_save(&alias, &alg, &key).map_err(|e| thr("Ljava/security/ProviderException;", format!("Failed to store key: {e}")))?;
                        self.keystore_key(&key, &alg)?
                    } else {
                        self.new_key(&key, &alg)?
                    };
                    Ok(Outcome::ReturnObject(h))
                }
                (GENBUILDER, "<init>") => { self.set_obj_field(recv, GENBUILDER, "alias", STR, a(1)); void }
                (GENBUILDER, "setKeySize") => { self.set_obj_field(recv, GENBUILDER, "bits", "I", a(1)); Ok(Outcome::ReturnObject(recv)) }
                (GENBUILDER, "build") => {
                    let h = self.alloc_object(GENSPEC)?;
                    for (f, t) in [("alias", STR), ("bits", "I")] {
                        let v = self.obj_field(recv, GENBUILDER, f, t);
                        self.set_obj_field(h, GENSPEC, f, t, v);
                    }
                    Ok(Outcome::ReturnObject(h))
                }
                (GENBUILDER, _) if name.starts_with("set") => Ok(Outcome::ReturnObject(recv)),
                (GENSPEC, "getKeystoreAlias") => Ok(Outcome::ReturnObject(self.obj_field(recv, GENSPEC, "alias", STR))),
                (GENSPEC, "getKeySize") => Ok(Outcome::ReturnInt(self.obj_field(recv, GENSPEC, "bits", "I") as i32)),
                (STORE, "getInstance") => {
                    let h = self.alloc_object(STORE)?;
                    self.set_obj_field(h, STORE, "type", STR, a(0));
                    Ok(Outcome::ReturnObject(h))
                }
                (STORE, "load") => void,
                (STORE, "setCertificateEntry" | "getCertificate") => match self.trust_dispatch(STORE, name, sig, args) { Some(r) => r, None => void },
                (STORE, _) if { let t = self.obj_field(recv, STORE, "type", STR); text(self, t) != "AndroidKeyStore" } => match name {
                    "size" | "containsAlias" | "isKeyEntry" => Ok(Outcome::ReturnInt(0)),
                    "getKey" | "getEntry" => Ok(Outcome::ReturnObject(0)),
                    _ => void,
                },
                (STORE, "containsAlias" | "isKeyEntry") => { let s = text(self, a(1)); Ok(Outcome::ReturnInt(self.keystore_file(&s).exists() as i32)) }
                (STORE, "getKey") => { let s = text(self, a(1)); Ok(Outcome::ReturnObject(self.keystore_load(&s)?)) }
                (STORE, "getEntry") => {
                    let s = text(self, a(1));
                    let k = self.keystore_load(&s)?;
                    if k == 0 { return Ok(Outcome::ReturnObject(0)); }
                    let e = self.alloc_object(STORE_ENTRY)?;
                    self.set_obj_field(e, STORE_ENTRY, "key", OBJ, k);
                    Ok(Outcome::ReturnObject(e))
                }
                (STORE, "deleteEntry") => { let s = text(self, a(1)); let _ = std::fs::remove_file(self.keystore_file(&s)); void }
                (STORE, "size" | "aliases") => {
                    let names: Vec<String> = std::fs::read_dir(self.keystore_dir()).into_iter().flatten().flatten()
                        .filter_map(|e| {
                            let n = e.file_name().into_string().ok()?;
                            let b: Option<Vec<u8>> = (0..n.len() / 2).map(|i| u8::from_str_radix(n.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
                            String::from_utf8(b?).ok()
                        }).collect();
                    if name == "size" { return Ok(Outcome::ReturnInt(names.len() as i32)); }
                    let v = self.alloc_object("Ljava/util/Vector;")?;
                    self.call_instance(v, "<init>", "()V", &[v])?;
                    for n in names {
                        let s = self.alloc_string(&n);
                        self.call_instance(v, "add", "(Ljava/lang/Object;)Z", &[v, s])?;
                    }
                    self.call_instance(v, "elements", "()Ljava/util/Enumeration;", &[v])
                }
                (STORE_ENTRY, "getSecretKey") => Ok(Outcome::ReturnObject(self.obj_field(recv, STORE_ENTRY, "key", OBJ))),
                (MAC, "init") => {
                    let k = self.key_bytes(a(1))?;
                    let h = self.alloc_byte_array(&k);
                    self.set_obj_field(recv, MAC, "key", "[B", h);
                    self.digest_take(recv);
                    void
                }
                (MAC, "doFinal") if sig == "([BI)V" => {
                    let Outcome::ReturnObject(h) = self.call_instance(recv, "doFinal", "()[B", &[recv])? else { return void };
                    let b = self.read_byte_array(h);
                    self.emit(b, args, "([BI)I").map(|_| Outcome::ReturnVoid)
                }
                (CIPHER, "init") => self.cipher_init(recv, args, sig),
                (CIPHER, _) => {
                    let Some(mut st) = self.ciphers.get(&recv).cloned() else {
                        if name == "getIV" { return Ok(Outcome::ReturnObject(0)); }
                        if name == "getBlockSize" { return Ok(Outcome::ReturnInt(16)); }
                        return Err(thr("Ljava/lang/IllegalStateException;", "Cipher not initialized"));
                    };
                    let r = match name {
                        "getIV" => return Ok(Outcome::ReturnObject(if st.iv.is_empty() { 0 } else { self.alloc_byte_array(&st.iv) })),
                        "getBlockSize" => return Ok(Outcome::ReturnInt(16)),
                        "getOutputSize" => {
                            let n = st.pending.len() + a(1) as usize;
                            let n = match st.mode {
                                Mode::Gcm if st.encrypt => n + st.tag_len,
                                Mode::Gcm => n.saturating_sub(st.tag_len),
                                _ if st.padding && st.encrypt => n / 16 * 16 + 16,
                                _ => n,
                            };
                            return Ok(Outcome::ReturnInt(n as i32));
                        }
                        "updateAAD" => { let d = self.slice_arg(args, sig); st.aad.extend(d); None }
                        "update" => { let d = self.slice_arg(args, sig); Some(st.update(&d)) }
                        "doFinal" => {
                            let d = if sig == "()[B" || sig == "([BI)I" { vec![] } else { self.slice_arg(args, sig) };
                            match st.finish(&d) {
                                Ok(o) => Some(o),
                                Err((c, m)) => { st.reset(); self.ciphers.insert(recv, st); return Err(thr(c, m)); }
                            }
                        }
                        _ => return Err(VmError::NoSuchMethod(format!("Cipher.{name}{sig}"))),
                    };
                    self.ciphers.insert(recv, st);
                    match r {
                        None => void,
                        // update() sin nada que dar devuelve null.
                        Some(o) if o.is_empty() && name == "update" && sig.ends_with("[B") => Ok(Outcome::ReturnObject(0)),
                        Some(o) => self.emit(o, args, sig),
                    }
                }
                _ => Err(VmError::NoSuchMethod(format!("android framework: {declaring}->{name}{sig} no implementado"))),
            }
        })())
    }

    fn cipher_init(&mut self, recv: u32, args: &[u32], sig: &str) -> Result<Outcome, VmError> {
        let t_h = self.obj_field(recv, CIPHER, "algorithm", STR);
        let t = self.string_value(t_h).unwrap_or("").to_string();
        let (mode, padding) = parse_transform(&t).ok_or_else(|| thr("Ljava/lang/IllegalStateException;", t.clone()))?;
        let key = self.key_bytes(args[2])?;
        let aes = Aes::new(&key).ok_or_else(|| thr("Ljava/security/InvalidKeyException;", format!("Unsupported key size: {} bytes", key.len())))?;
        let encrypt = matches!(args[1], 1 | 3);
        let mut tag_len = 16;
        let spec = if sig.contains("AlgorithmParameterSpec") { args.get(3).copied().unwrap_or(0) } else { 0 };
        let bad = |m: &str| thr("Ljava/security/InvalidAlgorithmParameterException;", m);
        let iv = if spec != 0 {
            let class = self.object_class(spec).unwrap_or("").to_string();
            if class != IVSPEC && class != GCMSPEC { return Err(bad("Unsupported parameters")); }
            if class == GCMSPEC {
                let bits = self.obj_field(spec, GCMSPEC, "tLen", "I") as usize;
                if !(96..=128).contains(&bits) || bits % 8 != 0 { return Err(bad(&format!("Unsupported TAG length: {bits}"))); }
                tag_len = bits / 8;
            }
            let h = self.obj_field(spec, &class, "iv", "[B");
            self.read_byte_array(h)
        } else if mode == Mode::Ecb {
            vec![]
        } else if encrypt {
            os_random(if mode == Mode::Gcm { 12 } else { 16 })
        } else {
            return Err(thr("Ljava/security/InvalidKeyException;", "IV must be specified in the decrypt mode"));
        };
        if !matches!(mode, Mode::Gcm | Mode::Ecb) && iv.len() != 16 {
            return Err(bad(&format!("expected IV length of 16 but was {}", iv.len())));
        }
        if mode == Mode::Gcm && iv.is_empty() { return Err(bad("Empty IV")); }
        let mut st = CipherState { aes, mode, padding, encrypt, iv, tag_len, reg: [0; 16], stream: vec![], pending: vec![], aad: vec![] };
        st.reset();
        self.ciphers.insert(recv, st);
        Ok(Outcome::ReturnVoid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
    }

    fn st(mode: Mode, padding: bool, encrypt: bool, key: &str, iv: &str) -> CipherState {
        let mut s = CipherState { aes: Aes::new(&hex(key)).unwrap(), mode, padding, encrypt, iv: hex(iv), tag_len: 16, reg: [0; 16], stream: vec![], pending: vec![], aad: vec![] };
        s.reset();
        s
    }

    // NIST SP 800-38A, primeros dos bloques.
    const K: &str = "2b7e151628aed2a6abf7158809cf4f3c";
    const IV: &str = "000102030405060708090a0b0c0d0e0f";
    const P: &str = "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51";

    #[test]
    fn nist_modes() {
        for (m, iv, c) in [
            (Mode::Ecb, "", "3ad77bb40d7a3660a89ecaf32466ef97f5d3d58503b9699de785895a96fdbaaf"),
            (Mode::Cbc, IV, "7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b2"),
            (Mode::Ofb, IV, "3b3fd92eb72dad20333449f8e83cfb4a7789508d16918f03f53c52dac54ed825"),
            (Mode::Ctr, "f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff", "874d6191b620e3261bef6864990db6ce9806f66b7970fdff8617187bb9fffdff"),
        ] {
            assert_eq!(st(m, false, true, K, iv).finish(&hex(P)).unwrap(), hex(c), "{m:?}");
            // En trozos da lo mismo.
            let mut d = st(m, false, false, K, iv);
            let c = hex(c);
            let mut out = d.update(&c[..5]);
            out.extend(d.update(&c[5..21]));
            out.extend(d.finish(&c[21..]).unwrap());
            assert_eq!(out, hex(P), "{m:?}");
        }
    }

    #[test]
    fn gcm_vector_and_tamper() {
        // Caso 4 de la especificación de GCM.
        let (k, iv) = ("feffe9928665731c6d6a8f9467308308", "cafebabefacedbaddecaf888");
        let p = hex("d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39");
        let aad = hex("feedfacedeadbeeffeedfacedeadbeefabaddad2");
        let mut e = st(Mode::Gcm, false, true, k, iv);
        e.aad = aad.clone();
        let mut c = e.finish(&p).unwrap();
        assert_eq!(c[c.len() - 16..], hex("5bc94fbc3221a5db94fae95ae7121a47"));
        let mut d = st(Mode::Gcm, false, false, k, iv);
        d.aad = aad.clone();
        assert_eq!(d.finish(&c).unwrap(), p);
        c[0] ^= 1;
        d.aad = aad;
        assert!(d.finish(&c).is_err());
    }

    #[test]
    fn padding_and_pbkdf2() {
        for n in [0usize, 1, 15, 16, 17, 40] {
            let p = vec![7u8; n];
            let c = st(Mode::Cbc, true, true, K, IV).finish(&p).unwrap();
            assert_eq!(c.len(), n / 16 * 16 + 16);
            assert_eq!(st(Mode::Cbc, true, false, K, IV).finish(&c).unwrap(), p);
        }
        // RFC 6070.
        assert_eq!(pbkdf2("HMACSHA1", b"password", b"salt", 2, 20), hex("ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957"));
        assert_ne!(os_random(32), os_random(32));
    }
}
