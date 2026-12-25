//! Certificados de las apps (`Signature`, `SigningInfo`) para Android 17.
//! Salen siempre del APK instalado y solo si su firma es válida: un paquete
//! sin firma comprobada no enseña ninguna.
use crate::*;

const SIG: &str = "Landroid/content/pm/Signature;";
const INFO: &str = "Landroid/content/pm/SigningInfo;";
const PKG: &str = "Landroid/content/pm/PackageInfo;";
const SIGS: &str = "[Landroid/content/pm/Signature;";
const FLAGS: &str = "Landroid/content/pm/PackageManager$Flags;";
const FIRST_UID: u32 = 10_000;
const GET_SIGNATURES: u32 = 0x40;
const GET_SIGNING_CERTIFICATES: u32 = 0x0800_0000;

impl Vm {
    pub(crate) fn register_signatures17(&mut self) {
        for (class, methods) in [
            (SIG, &[("<init>", "()V"), ("<init>", "([B)V"), ("<init>", "(Ljava/lang/String;)V"), ("toByteArray", "()[B"), ("toCharsString", "()Ljava/lang/String;"),
                ("equals", "(Ljava/lang/Object;)Z"), ("hashCode", "()I")][..]),
            (INFO, &[("<init>", "()V"), ("hasMultipleSigners", "()Z"), ("hasPastSigningCertificates", "()Z"),
                ("getApkContentsSigners", "()[Landroid/content/pm/Signature;"), ("getSigningCertificateHistory", "()[Landroid/content/pm/Signature;")][..]),
        ] {
            self.classes.insert(class.into(), ClassInfo {
                descriptor: class.into(), superclass: Some("Ljava/lang/Object;".into()), static_fields: vec![], instance_fields: vec![],
                methods: methods.iter().map(|(n, s)| MethodInfo {
                    name: (*n).into(), access_flags: 1, signature: (*s).into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
                }).collect(),
            });
        }
    }

    /// Segundo argumento de las consultas al PackageManager: un entero o, desde
    /// Android 13, un objeto PackageInfoFlags, ResolveInfoFlags...
    pub(crate) fn pm_flags(&self, args: &[u32], sig: &str) -> u32 {
        let v = args.get(2).copied().unwrap_or(0);
        if sig.contains("Landroid/content/pm/PackageManager$") { self.obj_field(v, FLAGS, "mValue", "J") } else { v }
    }

    /// Certificados con los que está firmado el APK de un paquete.
    pub(crate) fn package_certs(&mut self, package: &str) -> &[Vec<u8>] {
        if !self.package_signers.contains_key(package) {
            let certs = self.package_apks.get(package).map(|apk| crate::apksig::signers(apk)).unwrap_or_default();
            self.package_signers.insert(package.to_string(), certs);
        }
        &self.package_signers[package]
    }

    /// `uid` de una app: en Android 17 cada una tiene el suyo y no cambia de un
    /// arranque a otro; antes, el que siempre dio ASTEROID.
    pub(crate) fn app_uid(&mut self, package: &str) -> u32 {
        if self.package_profile(package) != ApiProfile::Android17 { return FIRST_UID; }
        if let Some((_, uid)) = self.app_uids.iter().find(|(p, _)| p == package) { return *uid; }
        let hash = package.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
        let mut uid = FIRST_UID + 1 + hash % 9_000;
        while self.app_uids.iter().any(|(_, u)| *u == uid) { uid += 1; }
        self.app_uids.push((package.to_string(), uid));
        uid
    }

    pub(crate) fn my_uid(&mut self) -> u32 {
        let me = self.package_name.clone().unwrap_or_default();
        self.app_uid(&me)
    }

    pub(crate) fn package_for_uid(&mut self, uid: u32) -> Option<String> {
        let all: Vec<String> = self.package_runtimes.keys().cloned().collect();
        all.into_iter().find(|p| self.package_profile(p) == ApiProfile::Android17 && self.app_uid(p) == uid)
    }

    /// `PackageManager.checkSignatures`: iguales, distintas o paquete desconocido.
    pub(crate) fn check_signatures(&mut self, a: &str, b: &str) -> i32 {
        let (a, b) = (self.package_in_space(a), self.package_in_space(b));
        if !self.package_known(&a) || !self.package_known(&b) { return -4; }
        match (self.package_certs(&a).is_empty(), self.package_certs(&b).is_empty()) {
            (true, true) => 1,
            (true, false) => -1,
            (false, true) => -2,
            _ => if self.same_signer(&a, &b) { 0 } else { -3 },
        }
    }

    /// Añade a un PackageInfo las firmas que pidan sus `flags`.
    pub(crate) fn add_signatures(&mut self, info: u32, package: &str, flags: u32) -> Result<(), VmError> {
        if self.api_profile != ApiProfile::Android17 || flags & (GET_SIGNATURES | GET_SIGNING_CERTIFICATES) == 0 { return Ok(()); }
        let package = self.package_in_space(package);
        let certs = self.package_certs(&package).to_vec();
        if certs.is_empty() { return Ok(()); }
        let mark = self.local_roots.len();
        self.local_roots.push(info);
        let list = self.alloc_array(SIGS, certs.len())?;
        self.local_roots.push(list);
        for (i, c) in certs.iter().enumerate() {
            let s = self.alloc_object(SIG)?;
            self.array_set_at(list, i, s as u64)?;
            let b = self.alloc_byte_array(c);
            self.set_obj_field(s, SIG, "mSignature", "[B", b);
        }
        if flags & GET_SIGNATURES != 0 { self.set_obj_field(info, PKG, "signatures", SIGS, list); }
        if flags & GET_SIGNING_CERTIFICATES != 0 {
            let s = self.alloc_object(INFO)?;
            self.set_obj_field(s, INFO, "signers", SIGS, list);
            self.set_obj_field(info, PKG, "signingInfo", INFO, s);
        }
        self.local_roots.truncate(mark);
        Ok(())
    }

    fn signature_bytes(&self, h: u32) -> Vec<u8> {
        let arr = self.obj_field(h, SIG, "mSignature", "[B");
        (0..self.array_len(arr).unwrap_or(0)).map(|i| self.array_get_at(arr, i).unwrap_or(0) as u8).collect()
    }

    pub(crate) fn signatures_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = args.get(1).copied().unwrap_or(0);
        Some(Ok(match (declaring, name) {
            (SIG, "<init>") => {
                let bytes = match sig {
                    "([B)V" if a != 0 => (0..self.array_len(a).unwrap_or(0)).map(|i| self.array_get_at(a, i).unwrap_or(0) as u8).collect(),
                    "(Ljava/lang/String;)V" => {
                        let text = self.string_value(a).unwrap_or("").to_string();
                        let hex: Option<Vec<u8>> = (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect();
                        match hex { Some(b) => b, None => return Some(Err(VmError::IllegalArgument("bad signature text".into()))) }
                    }
                    "()V" => Vec::new(),
                    _ => return Some(Err(VmError::NullPointer { pc: 0 })),
                };
                let b = self.alloc_byte_array(&bytes);
                self.set_obj_field(recv, SIG, "mSignature", "[B", b);
                Outcome::ReturnVoid
            }
            (SIG, "toByteArray") => { let b = self.signature_bytes(recv); Outcome::ReturnObject(self.alloc_byte_array(&b)) }
            (SIG, "toCharsString") => {
                let s: String = self.signature_bytes(recv).iter().map(|b| format!("{b:02x}")).collect();
                Outcome::ReturnObject(self.alloc_string(&s))
            }
            (SIG, "equals") => Outcome::ReturnInt((self.object_class(a) == Some(SIG) && self.signature_bytes(a) == self.signature_bytes(recv)) as i32),
            (SIG, "hashCode") => Outcome::ReturnInt(self.signature_bytes(recv).iter().fold(1i32, |h, b| h.wrapping_mul(31).wrapping_add(*b as i8 as i32))),
            (INFO, "getApkContentsSigners" | "getSigningCertificateHistory") => {
                let list = self.obj_field(recv, INFO, "signers", SIGS);
                // Con varios firmantes no hay historial, como en Android.
                let none = name == "getSigningCertificateHistory" && self.array_len(list).unwrap_or(0) > 1;
                Outcome::ReturnObject(if none { 0 } else { list })
            }
            (INFO, "hasMultipleSigners") => { let l = self.obj_field(recv, INFO, "signers", SIGS); Outcome::ReturnInt((self.array_len(l).unwrap_or(0) > 1) as i32) }
            (INFO, "hasPastSigningCertificates") => Outcome::ReturnInt(0),
            (_, "of") => {
                let h = match self.alloc_object(declaring) { Ok(h) => h, Err(e) => return Some(Err(e)) };
                self.set_obj_field(h, FLAGS, "mValue", "J", args.first().copied().unwrap_or(0));
                Outcome::ReturnObject(h)
            }
            (INFO, "<init>") => Outcome::ReturnVoid,
            _ => return None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn un_paquete_sin_firma_comprobada_no_ensena_certificados() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let info = vm.alloc_object(super::PKG).unwrap();
        vm.add_signatures(info, "no.existe", super::GET_SIGNATURES | super::GET_SIGNING_CERTIFICATES).unwrap();
        assert_eq!(vm.obj_field(info, super::PKG, "signatures", super::SIGS), 0);
        vm.package_signers.insert("con.firma".into(), vec![vec![1, 2, 255]]);
        vm.add_signatures(info, "con.firma", super::GET_SIGNATURES).unwrap();
        let list = vm.obj_field(info, super::PKG, "signatures", super::SIGS);
        let s = vm.array_get_at(list, 0).unwrap() as u32;
        assert_eq!(vm.signature_bytes(s), [1, 2, 255]);
    }
}
