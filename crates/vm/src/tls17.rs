//! `SSLSocket` de Android 17: TLS de verdad (rustls) sobre un socket que
//! abre la app. Un hilo cifra y descifra entre la red y un par de sockets
//! locales; la app usa el extremo sin cifrar como cualquier otro `Socket`,
//! con sus mismos plazos, cierres y lecturas desde varios hilos.
use super::*;
use crate::object::TcpSocketHandle;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, Mutex};

const SOCK: &str = "Ljava/net/Socket;";
const SSL: &str = "Ljavax/net/ssl/SSLSocket;";
const FACTORY: &str = "Ljavax/net/ssl/SSLSocketFactory;";
const SESSION: &str = "Ljavax/net/ssl/SSLSession;";
const PARAMS: &str = "Ljavax/net/ssl/SSLParameters;";
const SOCKETS: &str = "Landroid/net/ssl/SSLSockets;";
const STR: &str = "Ljava/lang/String;";
const STRS: &str = "[Ljava/lang/String;";
/// Datos descifrados que esperan a que la app los lea.
const PENDING: usize = 256 << 10;

/// Lo que sabe la app de una conexión ya cifrada.
#[derive(Clone, Debug, Default)]
pub(crate) struct TlsInfo { protocol: String, cipher: String, alpn: String, chain: Vec<Vec<u8>> }

fn ssl_error(class: &str, msg: impl Into<String>) -> VmError { VmError::Throw(format!("Ljavax/net/ssl/{class};"), msg.into()) }

/// Nombre de Java de una suite de rustls.
fn cipher_name(s: rustls::CipherSuite) -> String { format!("{s:?}").replacen("TLS13_", "TLS_", 1) }

fn ciphers() -> Vec<String> {
    rustls::crypto::ring::default_provider().cipher_suites.iter().map(|s| cipher_name(s.suite())).collect()
}

fn config(alpn: &[String], protocols: &[String]) -> Result<rustls::ClientConfig, VmError> {
    static ROOTS: std::sync::OnceLock<Arc<rustls::RootCertStore>> = std::sync::OnceLock::new();
    let roots = ROOTS.get_or_init(|| {
        let mut r = rustls::RootCertStore::empty();
        r.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        Arc::new(r)
    });
    let versions: Vec<&'static rustls::SupportedProtocolVersion> = rustls::ALL_VERSIONS.iter().copied().filter(|v| {
        let name = if v.version == rustls::ProtocolVersion::TLSv1_3 { "TLSv1.3" } else { "TLSv1.2" };
        protocols.is_empty() || protocols.iter().any(|p| p == name)
    }).collect();
    if versions.is_empty() { return Err(ssl_error("SSLHandshakeException", "No enabled protocols are supported")); }
    let mut c = rustls::ClientConfig::builder_with_protocol_versions(&versions).with_root_certificates(roots.clone()).with_no_client_auth();
    c.alpn_protocols = alpn.iter().map(|p| p.as_bytes().to_vec()).collect();
    Ok(c)
}

/// Par de sockets locales, tratados como `TcpStream`.
fn pair() -> std::io::Result<(TcpStream, TcpStream)> {
    let mut fds = [0; 2];
    if unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0, fds.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let own = |fd| TcpStream::from(unsafe { OwnedFd::from_raw_fd(fd) });
    Ok((own(fds[0]), own(fds[1])))
}

fn later(e: &std::io::Error) -> bool { matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) }

/// Mueve datos hasta que se cierre un lado.
fn pump(mut conn: rustls::ClientConnection, mut net: TcpStream, mut app: TcpStream) {
    let _ = (net.set_nonblocking(true), app.set_nonblocking(true));
    let (mut out, mut sent): (Vec<u8>, usize) = (Vec::new(), 0);
    let (mut app_done, mut net_done, mut told) = (false, false, false);
    let mut buf = vec![0u8; 16 << 10];
    'live: loop {
        // Lo descifrado que ya haya (puede llegar junto al saludo).
        while out.len() - sent < PENDING && !net_done {
            match conn.reader().read(&mut buf) {
                Ok(0) => net_done = true,
                Ok(n) => out.extend_from_slice(&buf[..n]),
                Err(e) if later(&e) => break,
                Err(_) => net_done = true,
            }
        }
        let waiting = out.len() > sent;
        if net_done && !waiting && !told {
            told = true;
            let _ = app.shutdown(Shutdown::Write);
        }
        if net_done && app_done && !waiting && !conn.wants_write() { break; }
        let mut net_ev = 0;
        if !net_done && out.len() - sent < PENDING { net_ev |= libc::POLLIN; }
        if conn.wants_write() { net_ev |= libc::POLLOUT; }
        let mut app_ev = 0;
        if !app_done && !conn.wants_write() { app_ev |= libc::POLLIN; }
        if waiting { app_ev |= libc::POLLOUT; }
        // Un lado sin nada que hacer no se mira: su cierre no debe
        // despertar al bucle una y otra vez.
        let fd = |s: &TcpStream, ev: i16, keep: bool| libc::pollfd { fd: if ev != 0 || keep { s.as_raw_fd() } else { -1 }, events: ev, revents: 0 };
        let mut fds = [fd(&net, net_ev, false), fd(&app, app_ev, app_done)];
        if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted { continue; }
            break;
        }
        let gone = libc::POLLHUP | libc::POLLERR;
        let (net_got, app_got) = (fds[0].revents, fds[1].revents);
        if app_done && app_got & gone != 0 { break; }
        if net_ev & libc::POLLIN != 0 && net_got & (libc::POLLIN | gone) != 0 {
            match conn.read_tls(&mut net) {
                Ok(_) => {}
                Err(e) if later(&e) => {}
                Err(_) => net_done = true,
            }
            if conn.process_new_packets().is_err() { break; }
        }
        if net_ev & libc::POLLOUT != 0 && net_got & (libc::POLLOUT | gone) != 0 {
            match conn.write_tls(&mut net) { Ok(_) => {} Err(e) if later(&e) => {} Err(_) => break }
        }
        if app_ev & libc::POLLIN != 0 && app_got & (libc::POLLIN | gone) != 0 {
            match app.read(&mut buf) {
                Ok(0) => { app_done = true; conn.send_close_notify(); }
                Ok(n) => if conn.writer().write_all(&buf[..n]).is_err() { break },
                Err(e) if later(&e) => {}
                Err(_) => break,
            }
        }
        while out.len() > sent && app_got & (libc::POLLOUT | gone) != 0 {
            match app.write(&out[sent..]) { Ok(n) => sent += n, Err(e) if later(&e) => break, Err(_) => break 'live }
        }
        if sent == out.len() { out.clear(); sent = 0; } else if sent > PENDING { out.drain(..sent); sent = 0; }
    }
    let _ = conn.write_tls(&mut net);
    let _ = (net.shutdown(Shutdown::Both), app.shutdown(Shutdown::Both));
}

/// Saludo TLS completo y extremo sin cifrar para la app.
fn secure(host: &str, mut net: TcpStream, config: rustls::ClientConfig) -> Result<(TcpStream, TlsInfo), VmError> {
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| ssl_error("SSLException", format!("Invalid host name: {host}")))?;
    let mut conn = rustls::ClientConnection::new(Arc::new(config), name).map_err(|e| ssl_error("SSLException", e.to_string()))?;
    while conn.is_handshaking() {
        conn.complete_io(&mut net).map_err(|e| match e.kind() {
            _ if later(&e) || e.kind() == std::io::ErrorKind::TimedOut => VmError::Throw("Ljava/net/SocketTimeoutException;".into(), "Read timed out".into()),
            std::io::ErrorKind::UnexpectedEof => ssl_error("SSLHandshakeException", "connection closed"),
            _ => ssl_error("SSLHandshakeException", e.to_string()),
        })?;
    }
    let info = TlsInfo {
        protocol: if conn.protocol_version() == Some(rustls::ProtocolVersion::TLSv1_3) { "TLSv1.3" } else { "TLSv1.2" }.into(),
        cipher: conn.negotiated_cipher_suite().map(|s| cipher_name(s.suite())).unwrap_or_default(),
        alpn: conn.alpn_protocol().map(|p| String::from_utf8_lossy(p).into_owned()).unwrap_or_default(),
        chain: conn.peer_certificates().unwrap_or(&[]).iter().map(|c| c.to_vec()).collect(),
    };
    let io = |e: std::io::Error| VmError::Io(e.to_string());
    let (inner, outer) = pair().map_err(io)?;
    std::thread::Builder::new().name("tls".into()).spawn(move || pump(conn, net, inner)).map_err(io)?;
    Ok((outer, info))
}

impl Vm {
    pub(crate) fn register_tls17(&mut self) {
        use crate::android::{cls, nm};
        for (desc, sup, methods, statics) in [
            (SSL, SOCK, vec![
                ("<init>", "()V"), ("startHandshake", "()V"), ("getSession", "()Ljavax/net/ssl/SSLSession;"), ("getHandshakeSession", "()Ljavax/net/ssl/SSLSession;"),
                ("getApplicationProtocol", "()Ljava/lang/String;"), ("getHandshakeApplicationProtocol", "()Ljava/lang/String;"),
                ("getEnabledProtocols", "()[Ljava/lang/String;"), ("getSupportedProtocols", "()[Ljava/lang/String;"), ("setEnabledProtocols", "([Ljava/lang/String;)V"),
                ("getEnabledCipherSuites", "()[Ljava/lang/String;"), ("getSupportedCipherSuites", "()[Ljava/lang/String;"), ("setEnabledCipherSuites", "([Ljava/lang/String;)V"),
                ("getSSLParameters", "()Ljavax/net/ssl/SSLParameters;"), ("setSSLParameters", "(Ljavax/net/ssl/SSLParameters;)V"),
                ("getUseClientMode", "()Z"), ("setUseClientMode", "(Z)V"), ("getNeedClientAuth", "()Z"), ("getWantClientAuth", "()Z"),
                ("getInputStream", "()Ljava/io/InputStream;"), ("getOutputStream", "()Ljava/io/OutputStream;"), ("close", "()V"),
                ("addHandshakeCompletedListener", "(Ljavax/net/ssl/HandshakeCompletedListener;)V"),
            ], vec![]),
            (FACTORY, "Ljavax/net/SocketFactory;", vec![
                ("<init>", "()V"), ("createSocket", "()Ljava/net/Socket;"), ("createSocket", "(Ljava/net/Socket;Ljava/lang/String;IZ)Ljava/net/Socket;"),
                ("createSocket", "(Ljava/lang/String;I)Ljava/net/Socket;"), ("createSocket", "(Ljava/net/InetAddress;I)Ljava/net/Socket;"),
                ("getDefaultCipherSuites", "()[Ljava/lang/String;"), ("getSupportedCipherSuites", "()[Ljava/lang/String;"),
            ], vec![("getDefault", "()Ljavax/net/SocketFactory;")]),
            (SESSION, "Ljava/lang/Object;", vec![
                ("getPeerCertificates", "()[Ljava/security/cert/Certificate;"), ("getLocalCertificates", "()[Ljava/security/cert/Certificate;"),
                ("getCipherSuite", "()Ljava/lang/String;"), ("getProtocol", "()Ljava/lang/String;"), ("getPeerHost", "()Ljava/lang/String;"),
                ("getPeerPort", "()I"), ("isValid", "()Z"), ("getId", "()[B"), ("invalidate", "()V"),
            ], vec![]),
            (PARAMS, "Ljava/lang/Object;", vec![
                ("<init>", "()V"), ("getApplicationProtocols", "()[Ljava/lang/String;"), ("setApplicationProtocols", "([Ljava/lang/String;)V"),
                ("getProtocols", "()[Ljava/lang/String;"), ("setProtocols", "([Ljava/lang/String;)V"),
                ("getCipherSuites", "()[Ljava/lang/String;"), ("setCipherSuites", "([Ljava/lang/String;)V"),
            ], vec![]),
            (SOCKETS, "Ljava/lang/Object;", vec![], vec![("isSupportedSocket", "(Ljavax/net/ssl/SSLSocket;)Z"), ("setUseSessionTickets", "(Ljavax/net/ssl/SSLSocket;Z)V")]),
        ] {
            let info = self.classes.entry(desc.into()).or_insert_with(|| cls(desc, Some(sup), vec![], vec![]));
            info.superclass = Some(sup.into());
            for ((n, s), flags) in methods.into_iter().map(|m| (m, 1)).chain(statics.into_iter().map(|m| (m, 9))) {
                info.methods.retain(|m| !(m.name == n && m.signature == s));
                let mut m = nm(n, s);
                m.access_flags = flags;
                info.methods.push(m);
            }
        }
        for e in ["SSLException", "SSLHandshakeException", "SSLPeerUnverifiedException"] {
            let desc = format!("Ljavax/net/ssl/{e};");
            if !self.classes.contains_key(&desc) { self.adopt_platform_class(&desc); }
        }
    }

    fn text_array(&mut self, items: &[String]) -> Result<Outcome, VmError> {
        let arr = self.alloc_array(STRS, items.len())?;
        for (i, s) in items.iter().enumerate() {
            let h = self.alloc_string(s);
            self.array_set_at(arr, i, h as u64)?;
        }
        Ok(Outcome::ReturnObject(arr))
    }

    fn array_texts(&self, arr: u32) -> Vec<String> {
        (0..self.array_len(arr).unwrap_or(0)).filter_map(|i| self.string_value(self.array_get_at(arr, i).ok()? as u32).map(str::to_string)).collect()
    }

    fn tls_handshake(&mut self, me: u32) -> Result<(), VmError> {
        if self.tls_sessions.contains_key(&me) { return Ok(()); }
        let raw = match self.obj_field(me, SSL, "raw", SOCK) { 0 => me, h => h };
        let tcp = match self.object(raw).map(|o| &o.kind) {
            Some(ObjectKind::TcpSocket(s)) => s.0.lock().unwrap().as_ref().and_then(|t| t.try_clone().ok()),
            _ => None,
        }.ok_or_else(|| VmError::Throw("Ljava/net/SocketException;".into(), "Socket is closed".into()))?;
        let host = self.string_value(self.obj_field(me, SSL, "host", STR)).unwrap_or("").to_string();
        let params = self.obj_field(me, SSL, "params", PARAMS);
        let alpn = self.array_texts(self.obj_field(params, PARAMS, "ApplicationProtocols", STRS));
        let config = config(&alpn, &self.array_texts(self.obj_field(me, SSL, "protocols", STRS)))?;
        let (plain, info) = self.blocking(move || secure(&host, tcp, config))?;
        if let Some(o) = self.heap.get_mut((me - 1) as usize) {
            o.kind = ObjectKind::TcpSocket(TcpSocketHandle(Arc::new(Mutex::new(Some(plain)))));
        }
        self.tls_sessions.insert(me, info);
        self.sock_apply(me);
        Ok(())
    }

    pub(crate) fn tls17_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        match declaring {
            SSL => self.ssl_socket(args, name),
            // Lo heredado de Socket que necesita el saludo hecho.
            SOCK if matches!(name, "getInputStream" | "getOutputStream" | "close") && self.object_class(*args.first()?) == Some(SSL) => self.ssl_socket(args, name),
            FACTORY => self.ssl_factory(args, sig, name),
            SESSION => self.ssl_session(args, name),
            PARAMS => self.ssl_params(args, name),
            SOCKETS => Ok(match name {
                "isSupportedSocket" => Some(Outcome::ReturnInt((self.object_class(*args.first()?) == Some(SSL)) as i32)),
                _ => Some(Outcome::ReturnVoid),
            }),
            _ => return None,
        }.transpose()
    }

    fn ssl_params(&mut self, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        Ok(match name.split_at(3.min(name.len())) {
            ("set", what) => { self.set_obj_field(args[0], PARAMS, what, STRS, args[1]); Some(Outcome::ReturnVoid) }
            ("get", what @ ("ApplicationProtocols" | "Protocols" | "CipherSuites")) => match self.obj_field(args[0], PARAMS, what, STRS) {
                0 if what == "ApplicationProtocols" => Some(self.text_array(&[])?),
                h => Some(Outcome::ReturnObject(h)),
            },
            _ if name == "<init>" => Some(Outcome::ReturnVoid),
            _ => None,
        })
    }

    fn ssl_factory(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        Ok(Some(match name {
            "<init>" => Outcome::ReturnVoid,
            "getDefault" => Outcome::ReturnObject(self.alloc_object(FACTORY)?),
            "getDefaultCipherSuites" | "getSupportedCipherSuites" => self.text_array(&ciphers())?,
            "createSocket" => {
                let h = self.alloc_object(SSL)?;
                if sig.starts_with("(Ljava/net/Socket;") {
                    if a(1) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                    // El cifrado ocupa el sitio de un socket ya conectado.
                    self.set_obj_field(h, SSL, "raw", SOCK, a(1));
                    self.set_obj_field(h, SSL, "host", STR, a(2));
                    for (f, ty) in [("a2:connected", "Z"), ("a2:inet", "Ljava/net/InetAddress;"), ("a2:remote", "Ljava/net/SocketAddress;"), ("mPort", "I"), ("mSoTimeout", "I"), ("a2:TcpNoDelay", "I")] {
                        let v = self.obj_field(a(1), SOCK, f, ty);
                        self.set_obj_field(h, SOCK, f, ty, v);
                    }
                } else {
                    let mut full = vec![h];
                    full.extend_from_slice(&args[1..]);
                    let ctor = format!("{}V", &sig[..=sig.find(')').unwrap_or(0)]);
                    self.sock_call(&full, &ctor, "<init>")?;
                    if sig.starts_with("(Ljava/lang/String;") { self.set_obj_field(h, SSL, "host", STR, a(1)); }
                    else if a(1) != 0 {
                        if let Outcome::ReturnObject(n) = self.call_instance(a(1), "getHostName", "()Ljava/lang/String;", &[a(1)])? { self.set_obj_field(h, SSL, "host", STR, n); }
                    }
                }
                Outcome::ReturnObject(h)
            }
            _ => return Ok(None),
        }))
    }

    fn ssl_socket(&mut self, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let me = args[0];
        let list = |vm: &mut Vm, field: &str, all: Vec<String>| match vm.obj_field(me, SSL, field, STRS) { 0 => vm.text_array(&all), h => Ok(Outcome::ReturnObject(h)) };
        let versions = || vec!["TLSv1.2".to_string(), "TLSv1.3".to_string()];
        Ok(Some(match name {
            "<init>" | "setUseClientMode" | "addHandshakeCompletedListener" => Outcome::ReturnVoid,
            "startHandshake" => {
                // Conectado después de crearlo: el nombre sale de la dirección.
                if self.obj_field(me, SSL, "host", STR) == 0 {
                    let remote = self.obj_field(me, SOCK, "a2:remote", "Ljava/net/SocketAddress;");
                    if remote != 0 {
                        if let Outcome::ReturnObject(n) = self.call_instance(remote, "getHostString", "()Ljava/lang/String;", &[remote])? { self.set_obj_field(me, SSL, "host", STR, n); }
                    }
                }
                self.tls_handshake(me)?;
                Outcome::ReturnVoid
            }
            "getInputStream" | "getOutputStream" => {
                if self.obj_field(me, SOCK, "a2:closed", "Z") == 0 { self.ssl_socket(args, "startHandshake")?; }
                return Ok(None);
            }
            "close" => {
                let raw = self.obj_field(me, SSL, "raw", SOCK);
                // Sin saludo no hay hilo que cierre el socket real.
                if raw != 0 && !self.tls_sessions.contains_key(&me) { self.call_instance(raw, "close", "()V", &[raw])?; }
                return Ok(None);
            }
            "getSession" | "getHandshakeSession" => {
                // Como en Android: si el saludo falla, sesión no válida.
                let _ = self.ssl_socket(args, "startHandshake");
                let s = self.alloc_object(SESSION)?;
                self.set_obj_field(s, SESSION, "socket", SSL, me);
                Outcome::ReturnObject(s)
            }
            "getApplicationProtocol" | "getHandshakeApplicationProtocol" => {
                let Some(p) = self.tls_sessions.get(&me).map(|i| i.alpn.clone()) else { return Ok(Some(Outcome::ReturnObject(0))) };
                Outcome::ReturnObject(self.alloc_string(&p))
            }
            "getSupportedProtocols" => self.text_array(&versions())?,
            "getSupportedCipherSuites" => self.text_array(&ciphers())?,
            "getEnabledProtocols" => list(self, "protocols", versions())?,
            "getEnabledCipherSuites" => list(self, "ciphers", ciphers())?,
            "setEnabledProtocols" => { self.set_obj_field(me, SSL, "protocols", STRS, args[1]); Outcome::ReturnVoid }
            "setEnabledCipherSuites" => { self.set_obj_field(me, SSL, "ciphers", STRS, args[1]); Outcome::ReturnVoid }
            "getSSLParameters" => match self.obj_field(me, SSL, "params", PARAMS) { 0 => Outcome::ReturnObject(self.alloc_object(PARAMS)?), h => Outcome::ReturnObject(h) },
            "setSSLParameters" => {
                self.set_obj_field(me, SSL, "params", PARAMS, args[1]);
                let p = self.obj_field(args[1], PARAMS, "Protocols", STRS);
                if p != 0 { self.set_obj_field(me, SSL, "protocols", STRS, p); }
                Outcome::ReturnVoid
            }
            "getUseClientMode" => Outcome::ReturnInt(1),
            "getNeedClientAuth" | "getWantClientAuth" => Outcome::ReturnInt(0),
            _ => return Ok(None),
        }))
    }

    fn ssl_session(&mut self, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let socket = self.obj_field(args[0], SESSION, "socket", SSL);
        let info = self.tls_sessions.get(&socket).cloned();
        let valid = info.is_some();
        let info = info.unwrap_or_default();
        Ok(Some(match name {
            "isValid" => Outcome::ReturnInt(valid as i32),
            "getProtocol" => Outcome::ReturnObject(self.alloc_string(if valid { &info.protocol } else { "NONE" })),
            "getCipherSuite" => Outcome::ReturnObject(self.alloc_string(if valid { &info.cipher } else { "SSL_NULL_WITH_NULL_NULL" })),
            "getPeerHost" => Outcome::ReturnObject(self.obj_field(socket, SSL, "host", STR)),
            "getPeerPort" => Outcome::ReturnInt(self.obj_field(socket, SOCK, "mPort", "I") as i32),
            "getLocalCertificates" => Outcome::ReturnObject(0),
            "getId" => Outcome::ReturnObject(self.alloc_array("[B", 0)?),
            "invalidate" => Outcome::ReturnVoid,
            "getPeerCertificates" => {
                if info.chain.is_empty() { return Err(ssl_error("SSLPeerUnverifiedException", "peer not authenticated")); }
                let arr = self.alloc_array("[Ljava/security/cert/X509Certificate;", info.chain.len())?;
                for (i, der) in info.chain.iter().enumerate() {
                    let cert = crate::x509::parse_certificate(der).ok_or_else(|| ssl_error("SSLPeerUnverifiedException", "bad certificate"))?;
                    let h = self.alloc_certificate(cert)?;
                    self.array_set_at(arr, i, h as u64)?;
                }
                Outcome::ReturnObject(arr)
            }
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sin red: un servidor que no habla TLS da un error de saludo, no un
    /// bloqueo.
    #[test]
    fn handshake_with_plain_server_fails() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut b = [0; 512];
            let _ = s.read(&mut b);
            let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n");
        });
        let r = secure("localhost", TcpStream::connect(to).unwrap(), config(&[], &[]).unwrap());
        assert!(matches!(r, Err(VmError::Throw(c, _)) if c == "Ljavax/net/ssl/SSLHandshakeException;"));
        t.join().unwrap();
        assert!(config(&[], &["SSLv3".into()]).is_err());
    }

    #[test]
    #[ignore = "necesita red"]
    fn real_https() {
        let c = config(&["http/1.1".into()], &[]).unwrap();
        let (mut s, info) = secure("www.rust-lang.org", TcpStream::connect("www.rust-lang.org:443").unwrap(), c).unwrap();
        s.write_all(b"GET / HTTP/1.1\r\nHost: www.rust-lang.org\r\nConnection: close\r\n\r\n").unwrap();
        let mut b = Vec::new();
        s.read_to_end(&mut b).unwrap();
        assert!(b.starts_with(b"HTTP/1.1 200") && b.len() > 5000, "{info:?}");
    }
}
