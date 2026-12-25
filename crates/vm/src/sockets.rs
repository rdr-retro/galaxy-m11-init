//! java.net para apps modernas: InetAddress con IP de verdad, Socket sin
//! topes artificiales, lectura y escritura a la vez desde hilos distintos
//! y las excepciones que documenta Android.

use super::*;
use crate::object::TcpSocketHandle;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const INET: &str = "Ljava/net/InetAddress;";
const INET4: &str = "Ljava/net/Inet4Address;";
const INET6: &str = "Ljava/net/Inet6Address;";
const SA: &str = "Ljava/net/SocketAddress;";
const ISA: &str = "Ljava/net/InetSocketAddress;";
const SOCK: &str = "Ljava/net/Socket;";
const FACTORY: &str = "Ljavax/net/SocketFactory;";
const STR: &str = "Ljava/lang/String;";

fn throw(class: &str, msg: impl Into<String>) -> VmError {
    VmError::Throw(format!("Ljava/net/{class};"), msg.into())
}

fn parse_ip(host: &str) -> Option<IpAddr> {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    h.split('%').next().unwrap_or(h).parse().ok()
}

fn ip_bytes(ip: IpAddr) -> Vec<u8> {
    match ip {
        IpAddr::V4(a) => a.octets().to_vec(),
        IpAddr::V6(a) => a.octets().to_vec(),
    }
}

/// Texto de Inet6Address: los ocho grupos en hexadecimal, sin "::".
fn ip_text(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(a) => a.to_string(),
        IpAddr::V6(a) => a.segments().map(|s| format!("{s:x}")).join(":"),
    }
}

fn lookup(host: &str) -> Vec<IpAddr> {
    if let Some(ip) = parse_ip(host) {
        return vec![ip];
    }
    let mut out: Vec<IpAddr> = Vec::new();
    if let Ok(found) = std::net::ToSocketAddrs::to_socket_addrs(&(host, 0u16)) {
        for a in found {
            if !out.contains(&a.ip()) {
                out.push(a.ip());
            }
        }
    }
    out
}

fn readable(stream: &TcpStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut p = libc::pollfd { fd: stream.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    unsafe { libc::poll(&mut p, 1, 0) != 0 }
}

impl Vm {
    fn modern_net(&self) -> bool {
        self.api_profile == crate::profile::ApiProfile::Android17
    }

    pub(crate) fn register_sockets(&mut self) {
        use crate::android::{cls, nm};
        let sets: Vec<(&str, &str, Vec<(&str, String)>, Vec<(&str, String)>)> = vec![
            (INET, "Ljava/lang/Object;", vec![
                ("getHostName", format!("(){STR}")), ("getHostAddress", format!("(){STR}")),
                ("getCanonicalHostName", format!("(){STR}")), ("getAddress", "()[B".into()),
                ("toString", format!("(){STR}")), ("hashCode", "()I".into()), ("equals", "(Ljava/lang/Object;)Z".into()),
                ("isLoopbackAddress", "()Z".into()), ("isAnyLocalAddress", "()Z".into()),
                ("isLinkLocalAddress", "()Z".into()), ("isSiteLocalAddress", "()Z".into()),
                ("isMulticastAddress", "()Z".into()),
            ], vec![
                ("getByName", format!("({STR}){INET}")), ("getAllByName", format!("({STR})[{INET}")),
                ("getLocalHost", format!("(){INET}")), ("getLoopbackAddress", format!("(){INET}")),
                ("getByAddress", format!("([B){INET}")), ("getByAddress", format!("({STR}[B){INET}")),
            ]),
            (INET4, INET, vec![], vec![]),
            (INET6, INET, vec![], vec![]),
            (SA, "Ljava/lang/Object;", vec![("<init>", "()V".into())], vec![]),
            (ISA, SA, vec![
                ("<init>", format!("({STR}I)V")), ("<init>", format!("({INET}I)V")), ("<init>", "(I)V".into()),
                ("getHostName", format!("(){STR}")), ("getHostString", format!("(){STR}")),
                ("getPort", "()I".into()), ("getAddress", format!("(){INET}")), ("isUnresolved", "()Z".into()),
                ("toString", format!("(){STR}")), ("hashCode", "()I".into()), ("equals", "(Ljava/lang/Object;)Z".into()),
            ], vec![("createUnresolved", format!("({STR}I){ISA}"))]),
            (SOCK, "Ljava/lang/Object;", vec![
                ("connect", format!("({SA})V")), ("connect", format!("({SA}I)V")), ("bind", format!("({SA})V")),
                ("isConnected", "()Z".into()), ("isClosed", "()Z".into()), ("isBound", "()Z".into()),
                ("isInputShutdown", "()Z".into()), ("isOutputShutdown", "()Z".into()),
                ("setSoTimeout", "(I)V".into()), ("getSoTimeout", "()I".into()),
                ("setSoLinger", "(ZI)V".into()), ("getSoLinger", "()I".into()),
                ("setTcpNoDelay", "(Z)V".into()), ("getTcpNoDelay", "()Z".into()),
                ("setKeepAlive", "(Z)V".into()), ("getKeepAlive", "()Z".into()),
                ("setReceiveBufferSize", "(I)V".into()), ("getReceiveBufferSize", "()I".into()),
                ("setSendBufferSize", "(I)V".into()), ("getSendBufferSize", "()I".into()),
                ("setTrafficClass", "(I)V".into()), ("getTrafficClass", "()I".into()),
                ("setOOBInline", "(Z)V".into()), ("getOOBInline", "()Z".into()),
                ("getInetAddress", format!("(){INET}")), ("getLocalAddress", format!("(){INET}")),
                ("getPort", "()I".into()), ("getLocalPort", "()I".into()),
                ("getRemoteSocketAddress", format!("(){SA}")), ("getLocalSocketAddress", format!("(){SA}")),
                ("getChannel", "()Ljava/nio/channels/SocketChannel;".into()), ("toString", format!("(){STR}")),
            ], vec![]),
            (FACTORY, "Ljava/lang/Object;", vec![
                ("<init>", "()V".into()), ("createSocket", format!("(){SOCK}")),
                ("createSocket", format!("({STR}I){SOCK}")), ("createSocket", format!("({INET}I){SOCK}")),
            ], vec![("getDefault", format!("(){FACTORY}"))]),
        ];
        for (desc, sup, methods, statics) in sets {
            let info = self.classes.entry(desc.into()).or_insert_with(|| cls(desc, Some(sup), vec![], vec![]));
            info.superclass = Some(sup.into());
            let all = methods.into_iter().map(|m| (m, 0x0001)).chain(statics.into_iter().map(|m| (m, 0x0009)));
            for ((n, s), flags) in all {
                info.methods.retain(|m| !(m.name == n && m.signature == s));
                let mut m = nm(n, &s);
                m.access_flags = flags;
                info.methods.push(m);
            }
        }
    }

    // ---- lectura y escritura (todos los perfiles) ----

    /// Lee del socket sin retener su cerrojo: otro hilo puede escribir o
    /// cerrarlo mientras tanto. `None` es fin de datos.
    pub(crate) fn socket_read(&mut self, sock: &TcpSocketHandle, want: usize) -> Result<Option<Vec<u8>>, VmError> {
        use std::io::Read;
        let modern = self.modern_net();
        let dup = |s: &TcpSocketHandle| s.0.lock().unwrap().as_ref().and_then(|t| t.try_clone().ok());
        let Some(mut stream) = dup(sock) else {
            return if modern { Err(throw("SocketException", "Socket closed")) } else { Ok(None) };
        };
        // El hilo de la interfaz no puede dormirse en el sistema: mientras
        // espera, el resto de hilos de la app tiene que seguir.
        if modern && !self.on_worker() {
            let until = stream.read_timeout().ok().flatten().map(|t| Instant::now() + t);
            if !self.blocking_wait(until, |_| readable(&stream)) {
                return Err(throw("SocketTimeoutException", "Read timed out"));
            }
        }
        let (data, result) = self.blocking(move || {
            let mut buf = vec![0u8; want];
            let r = stream.read(&mut buf);
            (buf, r)
        });
        let closed = sock.0.lock().unwrap().is_none();
        match result {
            Ok(0) if closed && modern => Err(throw("SocketException", "Socket closed")),
            Ok(0) => Ok(None),
            Ok(n) => {
                let mut data = data;
                data.truncate(n);
                Ok(Some(data))
            }
            Err(e) if !modern => Err(VmError::Io(format!("socket read: {e}"))),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                Err(throw("SocketTimeoutException", "Read timed out"))
            }
            Err(e) => Err(throw("SocketException", e.to_string())),
        }
    }

    pub(crate) fn socket_write(&mut self, sock: &TcpSocketHandle, bytes: &[u8]) -> Result<(), VmError> {
        use std::io::Write;
        let modern = self.modern_net();
        let stream = sock.0.lock().unwrap().as_ref().and_then(|t| t.try_clone().ok());
        let Some(mut stream) = stream else {
            return Err(if modern { throw("SocketException", "Socket closed") } else { VmError::Io("socket cerrado".into()) });
        };
        self.blocking(|| stream.write_all(bytes)).map_err(|e| match modern {
            true => throw("SocketException", e.to_string()),
            false => VmError::Io(format!("socket write: {e}")),
        })
    }

    // ---- direcciones ----

    fn inet_new(&mut self, host: Option<&str>, ip: IpAddr) -> Result<u32, VmError> {
        let h = self.alloc_object(if ip.is_ipv4() { INET4 } else { INET6 })?;
        // mHost es lo que leen las rutas antiguas para conectar.
        let text = self.alloc_string(host.unwrap_or(&ip.to_string()));
        self.set_obj_field(h, INET, "mHost", STR, text);
        let literal = self.alloc_string(&ip.to_string());
        self.set_obj_field(h, INET, "a2:ip", STR, literal);
        self.set_obj_field(h, INET, "a2:named", "Z", host.is_some_and(|n| parse_ip(n).is_none()) as u32);
        Ok(h)
    }

    fn inet_ip(&self, h: u32) -> Option<IpAddr> {
        let get = |f: &str| self.string_value(self.obj_field(h, INET, f, STR)).and_then(parse_ip);
        get("a2:ip").or_else(|| get("mHost"))
    }

    fn inet_name(&self, h: u32) -> Option<String> {
        (self.obj_field(h, INET, "a2:named", "Z") != 0)
            .then(|| self.string_value(self.obj_field(h, INET, "mHost", STR)).map(str::to_string))
            .flatten()
    }

    fn inet_resolve(&mut self, host: &str) -> Result<Vec<u32>, VmError> {
        let name = host.to_string();
        let ips = self.blocking(move || lookup(&name));
        if ips.is_empty() {
            return Err(throw("UnknownHostException", format!("Unable to resolve host \"{host}\": No address associated with hostname")));
        }
        let saved = self.extra_gc_roots.len();
        let mut out = Vec::new();
        for ip in ips {
            let h = self.inet_new(Some(host), ip)?;
            self.extra_gc_roots.push(h);
            out.push(h);
        }
        self.extra_gc_roots.truncate(saved);
        Ok(out)
    }

    fn inet_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        let obj = |h: u32| Ok(Outcome::ReturnObject(h));
        let int = |v: bool| Ok(Outcome::ReturnInt(v as i32));
        let localhost = IpAddr::from([127, 0, 0, 1]);
        match name {
            "getByName" | "getAllByName" => {
                let host = self.string_value(recv).unwrap_or("").to_string();
                let all = if host.is_empty() { vec![self.inet_new(Some("localhost"), localhost)?] } else { self.inet_resolve(&host)? };
                if name == "getByName" {
                    return obj(all[0]);
                }
                let saved = self.extra_gc_roots.len();
                self.extra_gc_roots.extend(&all);
                let arr = self.alloc_array(&format!("[{INET}"), all.len());
                self.extra_gc_roots.truncate(saved);
                let arr = arr?;
                for (i, h) in all.iter().enumerate() {
                    self.array_set_at(arr, i, *h as u64)?;
                }
                obj(arr)
            }
            "getLocalHost" | "getLoopbackAddress" => { let h = self.inet_new(Some("localhost"), localhost)?; obj(h) }
            "getByAddress" => {
                let named = sig.starts_with("(Ljava");
                let bytes = self.read_byte_array(a(named as usize));
                let ip = match bytes.len() {
                    4 => IpAddr::from(<[u8; 4]>::try_from(&bytes[..]).unwrap()),
                    16 => IpAddr::from(<[u8; 16]>::try_from(&bytes[..]).unwrap()).to_canonical(),
                    n => return Err(throw("UnknownHostException", format!("addr is of illegal length: {n}"))),
                };
                let host = if named { self.string_value(recv).map(str::to_string) } else { None };
                let h = self.inet_new(host.as_deref(), ip)?;
                obj(h)
            }
            "equals" => {
                let other = self.object_class(a(1)).is_some_and(|c| self.class_is(c, INET));
                int(other && self.inet_ip(recv).is_some() && self.inet_ip(recv) == self.inet_ip(a(1)))
            }
            _ => {
                let Some(ip) = self.inet_ip(recv) else {
                    return Err(throw("UnknownHostException", "address without IP"));
                };
                match name {
                    "getAddress" => obj(self.alloc_byte_array(&ip_bytes(ip))),
                    "getHostAddress" => obj(self.alloc_string(&ip_text(ip))),
                    // Sin búsqueda inversa: quien no tiene nombre da su IP.
                    "getHostName" | "getCanonicalHostName" => {
                        let n = self.inet_name(recv).unwrap_or_else(|| ip_text(ip));
                        obj(self.alloc_string(&n))
                    }
                    "toString" => {
                        let t = format!("{}/{}", self.inet_name(recv).unwrap_or_default(), ip_text(ip));
                        obj(self.alloc_string(&t))
                    }
                    "hashCode" => {
                        let h = ip_bytes(ip).chunks(4).fold(0u32, |s, c| s.wrapping_add(u32::from_be_bytes(c.try_into().unwrap())));
                        Ok(Outcome::ReturnInt(h as i32))
                    }
                    "isLoopbackAddress" => int(ip.is_loopback()),
                    "isAnyLocalAddress" => int(ip.is_unspecified()),
                    "isMulticastAddress" => int(ip.is_multicast()),
                    "isLinkLocalAddress" => int(match ip {
                        IpAddr::V4(v) => v.is_link_local(),
                        IpAddr::V6(v) => v.segments()[0] & 0xffc0 == 0xfe80,
                    }),
                    "isSiteLocalAddress" => int(match ip {
                        IpAddr::V4(v) => v.is_private(),
                        IpAddr::V6(v) => v.segments()[0] & 0xffc0 == 0xfec0,
                    }),
                    _ => Err(VmError::NoSuchMethod(format!("InetAddress.{name}{sig}"))),
                }
            }
        }
    }

    fn isa_new(&mut self, inet: u32, host: &str, port: u32) -> Result<u32, VmError> {
        self.extra_gc_roots.push(inet);
        let h = self.alloc_object(ISA);
        self.extra_gc_roots.pop();
        let h = h?;
        self.isa_fill(h, inet, host, port);
        Ok(h)
    }

    fn isa_fill(&mut self, h: u32, inet: u32, host: &str, port: u32) {
        self.set_obj_field(h, ISA, "a2:addr", INET, inet);
        self.set_obj_field(h, ISA, "mPort", "I", port);
        let s = self.alloc_string(host);
        self.set_obj_field(h, ISA, "mHostName", STR, s);
    }

    fn isa_text(&self, h: u32) -> String {
        let inet = self.obj_field(h, ISA, "a2:addr", INET);
        let port = self.obj_field(h, ISA, "mPort", "I");
        let host = self.string_value(self.obj_field(h, ISA, "mHostName", STR)).unwrap_or("");
        match self.inet_ip(inet) {
            Some(ip) => format!("{}/{}:{port}", self.inet_name(inet).unwrap_or_default(), ip_text(ip)),
            None => format!("{host}/<unresolved>:{port}"),
        }
    }

    fn isa_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        let obj = |h: u32| Ok(Outcome::ReturnObject(h));
        let any = IpAddr::from([0, 0, 0, 0]);
        match name {
            "<init>" => {
                let (inet, host, port) = if sig == "(I)V" {
                    (self.inet_new(None, any)?, String::new(), a(1))
                } else if sig.starts_with("(Ljava/net/") {
                    let inet = if a(1) == 0 { self.inet_new(None, any)? } else { a(1) };
                    (inet, String::new(), a(2))
                } else {
                    let host = self.string_value(a(1)).ok_or_else(|| VmError::IllegalArgument("hostname can't be null".into()))?.to_string();
                    let inet = self.inet_resolve(&host).map(|v| v[0]).unwrap_or(0);
                    (inet, host, a(2))
                };
                if port > 0xffff {
                    return Err(VmError::IllegalArgument(format!("port out of range:{}", port as i32)));
                }
                let host = if host.is_empty() { self.inet_name(inet).or_else(|| self.inet_ip(inet).map(ip_text)).unwrap_or_default() } else { host };
                self.isa_fill(recv, inet, &host, port);
                Ok(Outcome::ReturnVoid)
            }
            "createUnresolved" => {
                let host = self.string_value(recv).unwrap_or("").to_string();
                let h = self.isa_new(0, &host, a(1))?;
                obj(h)
            }
            "getHostName" | "getHostString" => obj(self.obj_field(recv, ISA, "mHostName", STR)),
            "getPort" => Ok(Outcome::ReturnInt(self.obj_field(recv, ISA, "mPort", "I") as i32)),
            "getAddress" => obj(self.obj_field(recv, ISA, "a2:addr", INET)),
            "isUnresolved" => Ok(Outcome::ReturnInt((self.obj_field(recv, ISA, "a2:addr", INET) == 0) as i32)),
            "toString" => { let t = self.isa_text(recv); obj(self.alloc_string(&t)) }
            "equals" => {
                let same = self.object_class(a(1)).is_some_and(|c| self.class_is(c, ISA)) && {
                    let key = |h: u32| {
                        let ip = self.inet_ip(self.obj_field(h, ISA, "a2:addr", INET));
                        let host = if ip.is_some() { None } else { self.string_value(self.obj_field(h, ISA, "mHostName", STR)).map(str::to_ascii_lowercase) };
                        (ip, host, self.obj_field(h, ISA, "mPort", "I"))
                    };
                    key(recv) == key(a(1))
                };
                Ok(Outcome::ReturnInt(same as i32))
            }
            "hashCode" => {
                let port = self.obj_field(recv, ISA, "mPort", "I");
                let ip = self.inet_ip(self.obj_field(recv, ISA, "a2:addr", INET));
                let base = ip.map(ip_bytes).unwrap_or_default().chunks(4)
                    .fold(0u32, |s, c| s.wrapping_add(u32::from_be_bytes(c.try_into().unwrap())));
                Ok(Outcome::ReturnInt(base.wrapping_add(port) as i32))
            }
            _ => Err(VmError::NoSuchMethod(format!("InetSocketAddress.{name}{sig}"))),
        }
    }

    // ---- Socket ----

    fn tcp_of(&self, recv: u32) -> Option<TcpStream> {
        match self.object(recv).map(|o| &o.kind) {
            Some(ObjectKind::TcpSocket(s)) => s.0.lock().unwrap().as_ref().and_then(|t| t.try_clone().ok()),
            _ => None,
        }
    }

    fn sock_connect(&mut self, recv: u32, address: u32, timeout_ms: u32) -> Result<(), VmError> {
        if self.obj_field(recv, SOCK, "a2:closed", "Z") != 0 {
            return Err(throw("SocketException", "Socket is closed"));
        }
        if self.obj_field(recv, SOCK, "a2:connected", "Z") != 0 {
            return Err(throw("SocketException", "already connected"));
        }
        if address == 0 {
            return Err(VmError::IllegalArgument("connect: The address can't be null".into()));
        }
        let port = self.obj_field(address, ISA, "mPort", "I") as u16;
        let host = self.string_value(self.obj_field(address, ISA, "mHostName", STR)).unwrap_or("").to_string();
        let mut inet = self.obj_field(address, ISA, "a2:addr", INET);
        if crate::android::proxy_for_host_port(&host, port).is_some() {
            self.socket_connect(recv, &host, port as i32, timeout_ms as i32)?;
        } else {
            if inet == 0 {
                inet = self.inet_resolve(&host)?[0];
            }
            let Some(ip) = self.inet_ip(inet) else { return Err(throw("UnknownHostException", host)) };
            let addr = SocketAddr::new(ip, port);
            // Sin plazo, el del sistema (unos dos minutos). En el hilo de
            // la interfaz se acota para no congelar la pantalla.
            let mut limit = if timeout_ms == 0 { 120_000 } else { timeout_ms as u64 };
            if !self.on_worker() {
                limit = limit.min(5_000);
            }
            let tcp = self.blocking(move || TcpStream::connect_timeout(&addr, Duration::from_millis(limit)));
            let tcp = tcp.map_err(|e| match e.kind() {
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
                    throw("SocketTimeoutException", format!("failed to connect to {} after {limit}ms", self.isa_text(address)))
                }
                _ => throw("ConnectException", format!("failed to connect to {}: {e}", self.isa_text(address))),
            })?;
            if let Some(o) = self.heap.get_mut((recv - 1) as usize) {
                o.kind = ObjectKind::TcpSocket(TcpSocketHandle(std::sync::Arc::new(std::sync::Mutex::new(Some(tcp)))));
            }
            self.set_obj_field(recv, SOCK, "mPort", "I", port as u32);
        }
        self.set_obj_field(recv, SOCK, "a2:inet", INET, inet);
        self.set_obj_field(recv, SOCK, "a2:remote", SA, address);
        self.set_obj_field(recv, SOCK, "a2:connected", "Z", 1);
        self.sock_apply(recv);
        Ok(())
    }

    /// Pasa al socket real las opciones puestas antes o después de conectar.
    pub(crate) fn sock_apply(&mut self, recv: u32) {
        let Some(tcp) = self.tcp_of(recv) else { return };
        let ms = self.obj_field(recv, SOCK, "mSoTimeout", "I") as u64;
        let _ = tcp.set_read_timeout((ms > 0).then(|| Duration::from_millis(ms)));
        let _ = tcp.set_write_timeout(None);
        let _ = tcp.set_nodelay(self.obj_field(recv, SOCK, "a2:TcpNoDelay", "I") != 0);
        use std::os::fd::AsRawFd;
        let on: libc::c_int = (self.obj_field(recv, SOCK, "a2:KeepAlive", "I") != 0) as libc::c_int;
        unsafe {
            libc::setsockopt(tcp.as_raw_fd(), libc::SOL_SOCKET, libc::SO_KEEPALIVE,
                &on as *const _ as *const libc::c_void, std::mem::size_of_val(&on) as libc::socklen_t);
        }
    }

    pub(crate) fn sock_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        let int = |v: i32| Ok(Some(Outcome::ReturnInt(v)));
        let obj = |h: u32| Ok(Some(Outcome::ReturnObject(h)));
        let flag = |vm: &Vm, f: &str| vm.obj_field(recv, SOCK, f, "Z") as i32;
        let done = Ok(Some(Outcome::ReturnVoid));
        match name {
            "<init>" => {
                if sig.ends_with("I)V") {
                    let inet = if sig.starts_with("(Ljava/net/") { a(1) } else {
                        let host = self.string_value(a(1)).unwrap_or("localhost").to_string();
                        self.inet_resolve(&host)?[0]
                    };
                    let host = self.inet_name(inet).or_else(|| self.inet_ip(inet).map(ip_text)).unwrap_or_default();
                    let to = self.isa_new(inet, &host, a(2))?;
                    self.sock_connect(recv, to, 0)?;
                }
                done
            }
            "connect" => { self.sock_connect(recv, a(1), a(2))?; done }
            "bind" => { self.set_obj_field(recv, SOCK, "a2:bound", "Z", 1); done }
            // El cierre de verdad lo hace la ruta común, después de anotarlo.
            "close" => { self.set_obj_field(recv, SOCK, "a2:closed", "Z", 1); Ok(None) }
            "shutdownInput" => { self.set_obj_field(recv, SOCK, "a2:inShut", "Z", 1); Ok(None) }
            "shutdownOutput" => { self.set_obj_field(recv, SOCK, "a2:outShut", "Z", 1); Ok(None) }
            "getInputStream" | "getOutputStream" => {
                if flag(self, "a2:closed") != 0 {
                    return Err(throw("SocketException", "Socket is closed"));
                }
                if flag(self, "a2:connected") == 0 {
                    return Err(throw("SocketException", "Socket is not connected"));
                }
                Ok(None)
            }
            "isClosed" => int(flag(self, "a2:closed")),
            "isConnected" => int(flag(self, "a2:connected")),
            "isBound" => int((flag(self, "a2:connected") | flag(self, "a2:bound") != 0) as i32),
            "isInputShutdown" => int(flag(self, "a2:inShut")),
            "isOutputShutdown" => int(flag(self, "a2:outShut")),
            "setSoTimeout" => {
                if (a(1) as i32) < 0 {
                    return Err(VmError::IllegalArgument("timeout can't be negative".into()));
                }
                self.set_obj_field(recv, SOCK, "mSoTimeout", "I", a(1));
                self.sock_apply(recv);
                done
            }
            "getSoTimeout" => int(self.obj_field(recv, SOCK, "mSoTimeout", "I") as i32),
            "setSoLinger" => { self.set_obj_field(recv, SOCK, "a2:SoLinger", "I", if a(1) != 0 { a(2) + 1 } else { 0 }); done }
            "getSoLinger" => int(self.obj_field(recv, SOCK, "a2:SoLinger", "I") as i32 - 1),
            "getReceiveBufferSize" | "getSendBufferSize" => {
                let v = self.obj_field(recv, SOCK, &format!("a2:{}", &name[3..]), "I") as i32;
                int(if v > 0 { v } else { 65_536 })
            }
            "getInetAddress" => obj(self.obj_field(recv, SOCK, "a2:inet", INET)),
            "getPort" => int(self.obj_field(recv, SOCK, "mPort", "I") as i32),
            "getRemoteSocketAddress" => obj(self.obj_field(recv, SOCK, "a2:remote", SA)),
            "getLocalPort" => int(self.tcp_of(recv).and_then(|t| t.local_addr().ok()).map_or(-1, |l| l.port() as i32)),
            "getLocalAddress" | "getLocalSocketAddress" => {
                let local = self.tcp_of(recv).and_then(|t| t.local_addr().ok());
                if name == "getLocalSocketAddress" && local.is_none() {
                    return obj(0);
                }
                let ip = local.map_or(IpAddr::from([0, 0, 0, 0]), |l| l.ip());
                let inet = self.inet_new(None, ip)?;
                if name == "getLocalAddress" {
                    return obj(inet);
                }
                let h = self.isa_new(inet, &ip_text(ip), local.map_or(0, |l| l.port() as u32))?;
                obj(h)
            }
            "getChannel" => obj(0),
            "toString" => {
                let remote = self.obj_field(recv, SOCK, "a2:remote", SA);
                let t = if remote == 0 { "Socket[unconnected]".to_string() } else { format!("Socket[address={}]", self.isa_text(remote)) };
                obj(self.alloc_string(&t))
            }
            n if n.starts_with("set") => {
                self.set_obj_field(recv, SOCK, &format!("a2:{}", &n[3..]), "I", a(1));
                self.sock_apply(recv);
                done
            }
            n if n.starts_with("get") => int(self.obj_field(recv, SOCK, &format!("a2:{}", &n[3..]), "I") as i32),
            _ => Ok(None),
        }
    }

    fn factory_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        match name {
            "getDefault" => self.alloc_object(FACTORY).map(|h| Some(Outcome::ReturnObject(h))),
            "createSocket" => {
                let h = self.alloc_object(SOCK)?;
                let mut full = vec![h];
                full.extend_from_slice(args.get(1..).unwrap_or(&[]));
                self.extra_gc_roots.push(h);
                let ctor = format!("{}V", &sig[..=sig.find(')').unwrap_or(0)]);
                let r = self.sock_call(&full, &ctor, "<init>");
                self.extra_gc_roots.pop();
                r?;
                Ok(Some(Outcome::ReturnObject(h)))
            }
            _ => Ok(Some(Outcome::ReturnVoid)),
        }
    }

    pub(crate) fn sockets_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        #[cfg(feature = "tls")]
        if let Some(r) = self.tls17_call(declaring, args, sig, name) { return Some(r); }
        match declaring {
            INET => Some(self.inet_call(args, sig, name)),
            ISA => Some(self.isa_call(args, sig, name)),
            SA => Some(Ok(Outcome::ReturnVoid)),
            SOCK => self.sock_call(args, sig, name).transpose(),
            FACTORY => self.factory_call(args, sig, name).transpose(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(parse_ip("[::1]"), Some("::1".parse().unwrap()));
        assert_eq!(parse_ip("fe80::1%wlan0"), Some("fe80::1".parse().unwrap()));
        assert_eq!(parse_ip("example.com"), None);
        assert_eq!(ip_text("2a03:2880::1".parse().unwrap()), "2a03:2880:0:0:0:0:0:1");
        assert_eq!(ip_bytes("1.2.3.4".parse().unwrap()), [1, 2, 3, 4]);
    }
}
