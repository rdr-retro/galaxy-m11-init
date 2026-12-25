//! ¿Se puede confiar en un certificado de servidor? Lo que hace en Android
//! `TrustManagerImpl`. Las apps que traen su propio TLS (el motor web, entre
//! ellas) lo preguntan aquí, así que tiene que comprobarse de verdad: firmas,
//! fechas, uso y que la cadena acabe en una raíz de confianza.
use super::*;

const STORE: &str = "Ljava/security/KeyStore;";
const FACTORY: &str = "Ljavax/net/ssl/TrustManagerFactory;";
const MANAGER: &str = "Lcom/android/org/conscrypt/TrustManagerImpl;";
const EXTENSIONS: &str = "Landroid/net/http/X509TrustManagerExtensions;";
const LIST: &str = "Ljava/util/ArrayList;";

/// Raíces de confianza de ASTEROID, más las de `SSL_CERT_FILE` si está puesto
/// (equipos detrás de un proxy que abre el TLS), como hace curl.
#[cfg(feature = "tls")]
pub(crate) fn system_roots() -> std::sync::Arc<rustls::RootCertStore> {
    static ROOTS: std::sync::OnceLock<std::sync::Arc<rustls::RootCertStore>> = std::sync::OnceLock::new();
    ROOTS.get_or_init(|| {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        if let Some(pem) = std::env::var("SSL_CERT_FILE").ok().and_then(|p| std::fs::read_to_string(p).ok()) {
            for block in pem.split("-----BEGIN CERTIFICATE-----").skip(1) {
                let b64: String = block.split("-----END CERTIFICATE-----").next().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
                if let Some(der) = crate::android::base64_decode(b64.as_bytes()) {
                    let _ = roots.add(rustls::pki_types::CertificateDer::from(der));
                }
            }
        }
        std::sync::Arc::new(roots)
    }).clone()
}

/// Comprueba `chain` (el del servidor primero). `anchors` vacío: las raíces
/// del sistema. No mira el nombre: de eso se encarga quien pregunta.
#[cfg(feature = "tls")]
pub(crate) fn verify_chain(chain: &[Vec<u8>], anchors: &[Vec<u8>], at: std::time::Duration) -> Result<(), String> {
    use rustls::pki_types::{CertificateDer, UnixTime};
    let certs: Vec<CertificateDer> = chain.iter().map(|c| CertificateDer::from(c.as_slice())).collect();
    let (leaf, rest) = certs.split_first().ok_or("cadena vacía")?;
    let roots = if anchors.is_empty() { system_roots() } else {
        let mut own = rustls::RootCertStore::empty();
        for a in anchors { own.add(CertificateDer::from(a.as_slice())).map_err(|e| e.to_string())?; }
        std::sync::Arc::new(own)
    };
    let leaf = rustls::server::ParsedCertificate::try_from(leaf).map_err(|e| e.to_string())?;
    let algorithms = rustls::crypto::ring::default_provider().signature_verification_algorithms.all;
    rustls::client::verify_server_cert_signed_by_trust_anchor(&leaf, &roots, rest, UnixTime::since_unix_epoch(at), algorithms).map_err(|e| e.to_string())
}

/// Sin TLS en esta compilación no hay con qué comprobar: no se confía.
#[cfg(not(feature = "tls"))]
pub(crate) fn verify_chain(_: &[Vec<u8>], _: &[Vec<u8>], _: std::time::Duration) -> Result<(), String> {
    Err("ASTEROID se compiló sin TLS".into())
}

impl Vm {
    /// Certificados que la app ha metido en un `KeyStore` suyo.
    fn store_certs(&self, store: u32) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut node = if store == 0 { 0 } else { self.obj_field(store, STORE, "a2:certs", LIST) };
        while node != 0 {
            if let Some(c) = self.certificate_of(self.obj_field(node, STORE, "a2:cert", "Ljava/security/cert/Certificate;")) { out.push(c.der); }
            node = self.obj_field(node, STORE, "a2:certs", LIST);
        }
        out
    }

    pub(crate) fn trust_dispatch(&mut self, declaring: &str, name: &str, sig: &str, args: &[u32]) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        const CERT: &str = "Ljava/security/cert/Certificate;";
        match (declaring, name) {
            // Lista enlazada de entradas: alias y certificado.
            (STORE, "setCertificateEntry") => Some((|| {
                let entry = self.alloc_object(STORE)?;
                let next = self.obj_field(a(0), STORE, "a2:certs", LIST);
                self.set_obj_field(entry, STORE, "a2:certs", LIST, next);
                self.set_obj_field(entry, STORE, "a2:alias", "Ljava/lang/String;", a(1));
                self.set_obj_field(entry, STORE, "a2:cert", CERT, a(2));
                self.set_obj_field(a(0), STORE, "a2:certs", LIST, entry);
                Ok(Outcome::ReturnVoid)
            })()),
            (STORE, "getCertificate") => {
                let want = self.string_value(a(1)).unwrap_or("").to_string();
                let mut node = self.obj_field(a(0), STORE, "a2:certs", LIST);
                while node != 0 {
                    if self.string_value(self.obj_field(node, STORE, "a2:alias", "Ljava/lang/String;")) == Some(&want) {
                        return Some(Ok(Outcome::ReturnObject(self.obj_field(node, STORE, "a2:cert", CERT))));
                    }
                    node = self.obj_field(node, STORE, "a2:certs", LIST);
                }
                Some(Ok(Outcome::ReturnObject(0)))
            }
            (FACTORY, "init") if sig == "(Ljava/security/KeyStore;)V" => {
                self.set_obj_field(a(0), FACTORY, "a2:store", STORE, a(1));
                Some(Ok(Outcome::ReturnVoid))
            }
            (MANAGER | EXTENSIONS, "checkServerTrusted") => self.check_server(declaring, sig, args).err().map(Err),
            _ => None,
        }
    }

    fn check_server(&mut self, declaring: &str, _sig: &str, args: &[u32]) -> Result<(), VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let n = self.array_len(a(1)).unwrap_or(0);
        if n == 0 { return Err(VmError::IllegalArgument("null or zero-length parameter".into())); }
        let mut chain = Vec::new();
        for i in 0..n {
            let h = self.array_get_at(a(1), i)? as u32;
            let der = match self.certificate_of(h) {
                Some(c) => c.der,
                None if h == 0 => return Err(VmError::NullPointer { pc: 0 }),
                // Un certificado hecho por la propia app.
                None => match self.call_instance(h, "getEncoded", "()[B", &[h])? { Outcome::ReturnObject(b) => self.read_byte_array(b), _ => Vec::new() },
            };
            chain.push(der);
        }
        let manager = if declaring == EXTENSIONS { self.obj_field(a(0), EXTENSIONS, "a2:tm", "Ljavax/net/ssl/X509TrustManager;") } else { a(0) };
        let anchors = if manager == 0 { Vec::new() } else { self.store_certs(self.obj_field(manager, MANAGER, "a2:store", STORE)) };
        verify_chain(&chain, &anchors, std::time::Duration::from_millis(crate::now_millis().max(0) as u64)).map_err(|e| {
            self.log_framework(format!("TrustManager: cadena rechazada: {e}"));
            VmError::Throw("Ljava/security/cert/CertificateException;".into(),
                format!("java.security.cert.CertPathValidatorException: Trust anchor for certification path not found. ({e})"))
        })
    }
}

#[cfg(all(test, feature = "tls"))]
mod tests {
    use super::*;

    fn now() -> std::time::Duration { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap() }

    #[test]
    fn unknown_or_broken_chains_are_rejected() {
        assert!(verify_chain(&[], &[], now()).is_err());
        assert!(verify_chain(&[vec![1, 2, 3]], &[], now()).is_err());
        // Una raíz de verdad no vale como certificado de servidor.
        if let Some(ca) = crate::x509::system_ca_certs().first() {
            assert!(verify_chain(&[ca.der.clone()], &[], now()).is_err());
        }
    }
}
