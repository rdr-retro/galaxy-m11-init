//! Conexiones HTTP/1.1 de `URLConnection`: apertura (con proxy y TLS), lectura
//! de una respuesta por sus propios límites y reutilización, como en Android.
use super::android::{base64_decode, proxy_auth_for_url, proxy_for_url, tcp_connect};
use std::io::{BufRead, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::Mutex;
use std::time::{Duration, Instant};

trait Channel: Read + Write + Send {}
impl<T: Read + Write + Send> Channel for T {}

struct Conn {
    stream: Box<dyn Channel>,
    tcp: TcpStream,
}

/// Conexiones libres: (https, equipo, puerto), desde cuándo.
type Idle = Vec<((bool, String, u16), Instant, Conn)>;
static IDLE: Mutex<Idle> = Mutex::new(Vec::new());
const MAX_IDLE: usize = 32;
const IDLE_TIME: Duration = Duration::from_secs(30);

#[cfg(feature = "tls")]
fn tls_config() -> std::sync::Arc<rustls::ClientConfig> {
    static CONFIG: std::sync::OnceLock<std::sync::Arc<rustls::ClientConfig>> = std::sync::OnceLock::new();
    CONFIG.get_or_init(|| {
        std::sync::Arc::new(rustls::ClientConfig::builder().with_root_certificates(crate::trust::system_roots()).with_no_client_auth())
    }).clone()
}

fn open(https: bool, host: &str, port: u16, proxy: &Option<(String, u16)>, proxy_auth: &Option<String>, connect_ms: i32, read: Duration) -> Result<Conn, String> {
    let mut tcp = match proxy {
        Some((ph, pp)) => tcp_connect(ph, *pp, connect_ms)?,
        None => tcp_connect(host, port, connect_ms)?,
    };
    tcp.set_read_timeout(Some(read)).ok();
    tcp.set_nodelay(true).ok();
    if https && proxy.is_some() {
        // CONNECT tunnel, then TLS end-to-end inside it.
        let auth = proxy_auth.as_ref().map(|a| format!("Proxy-Authorization: Basic {a}\r\n")).unwrap_or_default();
        let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n{auth}Proxy-Connection: Keep-Alive\r\n\r\n");
        tcp.write_all(req.as_bytes()).map_err(|e| format!("proxy write: {e}"))?;
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if tcp.read(&mut byte).map_err(|e| format!("proxy read: {e}"))? == 0 { return Err("proxy cerró el túnel CONNECT".into()); }
            head.push(byte[0]);
            if head.len() > 16384 { return Err("respuesta CONNECT demasiado larga".into()); }
        }
        let code: i32 = String::from_utf8_lossy(&head).split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        if code != 200 { return Err(format!("proxy CONNECT {host}:{port} -> {code}")); }
    }
    let copy = tcp.try_clone().map_err(|e| e.to_string())?;
    if !https { return Ok(Conn { stream: Box::new(tcp), tcp: copy }); }
    #[cfg(feature = "tls")]
    {
        let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| format!("nombre TLS inválido: {host}"))?;
        let conn = rustls::ClientConnection::new(tls_config(), name).map_err(|e| format!("TLS {host}: {e}"))?;
        Ok(Conn { stream: Box::new(rustls::StreamOwned::new(conn, tcp)), tcp: copy })
    }
    #[cfg(not(feature = "tls"))]
    Err("HTTPS no implementado en esta build (sin feature tls)".into())
}

pub(crate) struct Response {
    pub head: String,
    pub body: Vec<u8>,
}

/// Dónde termina una respuesta.
enum End { Length(usize), Chunked, Close }

/// Lee una respuesta. Err((mensaje, true)) si no llegó ni un byte.
/// El segundo valor dice si la conexión sirve para otra petición.
fn read_response(stream: &mut dyn Channel, head_only: bool) -> Result<(Response, bool), (String, bool)> {
    let mut raw: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    // Ok(false) = el otro lado cerró.
    let mut more = |raw: &mut Vec<u8>| -> Result<bool, (String, bool)> {
        loop {
            match stream.read(&mut buf) {
                Ok(0) => return Ok(false),
                Ok(n) => { raw.extend_from_slice(&buf[..n]); return Ok(true); }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                // Some servers drop TLS without close_notify.
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(false),
                Err(e) => return Err((format!("read: {e}"), raw.is_empty())),
            }
        }
    };
    let (head, start) = loop {
        let mut from = 0;
        let end = loop {
            if let Some(p) = raw[from..].windows(4).position(|w| w == b"\r\n\r\n") { break from + p; }
            from = raw.len().saturating_sub(3);
            if !more(&mut raw)? { return Err(("respuesta HTTP sin cabeceras".into(), raw.is_empty())); }
        };
        let head = String::from_utf8_lossy(&raw[..end]).into_owned();
        // 100 Continue y similares: la respuesta de verdad va detrás.
        if status(&head) / 100 == 1 && status(&head) != 101 { raw.drain(..end + 4); continue; }
        break (head, end + 4);
    };
    let header = |name: &str| head.lines().skip(1).filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_ascii_lowercase());
    let end = if head_only || matches!(status(&head), 204 | 304) { End::Length(0) }
        else if header("transfer-encoding").is_some_and(|v| v.contains("chunked")) { End::Chunked }
        else if let Some(n) = header("content-length").and_then(|v| v.parse().ok()) { End::Length(n) }
        else { End::Close };
    let keep = head.starts_with("HTTP/1.1") && !header("connection").is_some_and(|v| v.contains("close"));
    let short = || ("unexpected end of stream".to_string(), false);
    let (body, rest) = match end {
        End::Close => {
            while more(&mut raw)? {}
            return Ok((Response { body: raw.split_off(start), head }, false));
        }
        End::Length(n) => {
            while raw.len() < start + n { if !more(&mut raw)? { return Err(short()); } }
            let mut body = raw.split_off(start);
            let rest = body.len() - n;
            body.truncate(n);
            (body, rest)
        }
        End::Chunked => {
            let mut body = Vec::new();
            let mut pos = start;
            loop {
                let line = loop {
                    if let Some(p) = raw[pos..].iter().position(|b| *b == b'\n') { break pos + p; }
                    if !more(&mut raw)? { return Err(short()); }
                };
                let text = String::from_utf8_lossy(&raw[pos..line]).into_owned();
                let size = usize::from_str_radix(text.split(';').next().unwrap_or("").trim(), 16).map_err(|_| (format!("tamaño de trozo no válido: {text:?}"), false))?;
                pos = line + 1;
                if size == 0 { break; }
                while raw.len() < pos + size + 2 { if !more(&mut raw)? { return Err(short()); } }
                body.extend_from_slice(&raw[pos..pos + size]);
                pos += size + 2;
                // No acumular lo ya copiado.
                raw.drain(..pos);
                pos = 0;
            }
            // Cabeceras finales hasta la línea vacía.
            let mut clean = true;
            loop {
                match raw[pos..].iter().position(|b| *b == b'\n') {
                    Some(p) => { let blank = raw[pos..pos + p].iter().all(|b| *b == b'\r'); pos += p + 1; if blank { break; } }
                    None => if !more(&mut raw)? { clean = false; break; }
                }
            }
            let rest = if clean { raw.len() - pos } else { 1 };
            (body, rest)
        }
    };
    Ok((Response { head, body }, keep && rest == 0))
}

fn status(head: &str) -> i32 {
    head.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// Envía una petición ya montada y lee su respuesta.
/// `request` recibe true si debe pedir que se cierre la conexión.
pub(crate) fn exchange(url: &str, https: bool, host: &str, port: u16, method: &str, connect_ms: i32, read_ms: i32, request: impl Fn(bool, bool) -> Vec<u8>) -> Result<Response, String> {
    let proxy = proxy_for_url(url);
    let read = if read_ms > 0 { Duration::from_millis(read_ms as u64) } else { Duration::from_secs(10) };
    let key = (https, host.to_string(), port);
    // Keep-alive también con proxy: un túnel CONNECT+TLS nuevo por
    // recurso hace que proxy y servidor cierren peticiones sin
    // responder (página sin CSS). La clave de reutilización incluye
    // equipo y puerto, así un túnel nunca sirve para otro destino.
    let req = request(proxy.is_some(), false);
    let mut attempts = 0;
    loop {
        attempts += 1;
        let old = {
            let mut idle = IDLE.lock().unwrap_or_else(|e| e.into_inner());
            idle.retain(|(_, since, _)| since.elapsed() < IDLE_TIME);
            idle.iter().rposition(|(k, _, _)| *k == key).map(|i| idle.remove(i).2)
        };
        let reused = old.is_some();
        let mut conn = match old { Some(c) => { c.tcp.set_read_timeout(Some(read)).ok(); c } None => open(https, host, port, &proxy, &proxy_auth_for_url(url), connect_ms, read)? };
        let sent = conn.stream.write_all(&req).and_then(|_| conn.stream.flush());
        let got = match sent { Ok(()) => read_response(&mut *conn.stream, method == "HEAD"), Err(e) => Err((format!("write: {e}"), true)) };
        match got {
            Ok((r, again)) => {
                if again {
                    let mut idle = IDLE.lock().unwrap_or_else(|e| e.into_inner());
                    if idle.len() >= MAX_IDLE { idle.remove(0); }
                    idle.push((key, Instant::now(), conn));
                }
                return Ok(r);
            }
            // El servidor había cerrado la conexión guardada: con otra nueva.
            Err((_, true)) if reused => continue,
            // Un proxy puede cerrar el túnel sin mandar ni un byte
            // (respuesta vacía): un GET es idempotente, se reintenta
            // con conexión nueva en vez de perder la página o su CSS.
            Err((_, true)) if attempts < 4 && matches!(method, "GET" | "HEAD") => continue,
            Err((e, _)) => return Err(e),
        }
    }
}

/// Descarga por trozos, sin guardar el cuerpo en memoria: sigue redirecciones y
/// entrega cada trozo con su posición. Con `from` pide continuar; si el servidor
/// no sabe, empieza en 0.
pub fn download(url: &str, from: u64, sink: &mut dyn FnMut(u64, &[u8]) -> std::io::Result<()>) -> Result<(), String> {
    let mut url = url.to_string();
    for _ in 0..6 {
        let (https, rest) = match url.split_once("://") { Some(("https", r)) => (true, r), Some(("http", r)) => (false, r), _ => return Err("dirección no válida".into()) };
        let (host, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        let (name, port) = match host.rsplit_once(':') { Some((h, p)) => (h, p.parse().map_err(|_| "puerto no válido")?), None => (host, if https { 443 } else { 80 }) };
        let proxy = proxy_for_url(&url);
        let mut conn = open(https, name, port, &proxy, &proxy_auth_for_url(&url), 0, Duration::from_secs(20))?;
        let slash = if path.starts_with('/') { "" } else { "/" };
        let target = if proxy.is_some() && !https { url.clone() } else { format!("{slash}{path}") };
        let range = if from > 0 { format!("Range: bytes={from}-\r\n") } else { String::new() };
        let request = format!("GET {target} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: asteroid\r\nAccept: */*\r\n{range}Connection: close\r\n\r\n");
        conn.stream.write_all(request.as_bytes())
            .and_then(|_| conn.stream.flush()).map_err(|e| format!("write: {e}"))?;
        let mut r = std::io::BufReader::with_capacity(64 << 10, conn.stream);
        let mut head = String::new();
        loop {
            let mut line = Vec::new();
            (&mut r).take(16 << 10).read_until(b'\n', &mut line).map_err(|e| format!("read: {e}"))?;
            if line.is_empty() || head.len() > 64 << 10 { return Err("respuesta HTTP sin cabeceras".into()); }
            let line = String::from_utf8_lossy(&line);
            if line.trim_end().is_empty() { break; }
            head.push_str(&line);
        }
        let header = |n: &str| head.lines().skip(1).filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case(n)).map(|(_, v)| v.trim().to_string());
        let at = match status(&head) {
            200 => 0,
            // Tiene que ser justo el trozo pedido.
            206 if header("content-range").is_some_and(|v| v.starts_with(&format!("bytes {from}-"))) => from,
            301 | 302 | 303 | 307 | 308 => {
                let to = header("location").ok_or("redirección sin destino")?;
                let next = if to.starts_with('/') { format!("{}://{host}{to}", if https { "https" } else { "http" }) } else { to };
                if https && !next.starts_with("https://") { return Err("redirección insegura".into()); }
                url = next;
                continue;
            }
            403 | 429 => return Err("el servidor pide esperar un rato".into()),
            code => return Err(format!("el servidor responde {code}")),
        };
        let mut at = at;
        let mut copy = |r: &mut dyn Read, left: Option<u64>| -> Result<(), String> {
            let mut buf = vec![0u8; 64 << 10];
            let mut left = left;
            while left != Some(0) {
                let want = left.map_or(buf.len(), |l| l.min(buf.len() as u64) as usize);
                match r.read(&mut buf[..want]) {
                    Ok(0) if left.is_none() => break,
                    Ok(0) => return Err("la conexión se ha cortado".into()),
                    Ok(n) => {
                        sink(at, &buf[..n]).map_err(|e| e.to_string())?;
                        at += n as u64;
                        left = left.map(|l| l - n as u64);
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    // Without a declared length, a missing TLS close is the end.
                    Err(e) if e.kind() == ErrorKind::UnexpectedEof && left.is_none() => break,
                    Err(e) => return Err(format!("read: {e}")),
                }
            }
            Ok(())
        };
        if !header("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked")) {
            return copy(&mut r, header("content-length").and_then(|v| v.parse().ok()));
        }
        loop {
            let mut line = String::new();
            (&mut r).take(1024).read_line(&mut line).map_err(|e| format!("read: {e}"))?;
            let size = u64::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).map_err(|_| "trozo no válido")?;
            if size == 0 { return Ok(()); }
            copy(&mut r, Some(size))?;
            (&mut r).take(2).read_until(b'\n', &mut Vec::new()).map_err(|e| format!("read: {e}"))?;
        }
    }
    Err("demasiadas redirecciones".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Cada elemento: respuestas que da una conexión antes de cerrarse.
    fn server(conns: Vec<Vec<&'static [u8]>>) -> (u16, std::thread::JoinHandle<usize>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        (port, std::thread::spawn(move || {
            let mut used = 0;
            for answers in conns {
                let (mut s, _) = l.accept().unwrap();
                used += 1;
                for a in answers {
                    let mut b = [0u8; 2048];
                    assert!(s.read(&mut b).unwrap() > 0);
                    // A trozos: los límites no coinciden con las lecturas.
                    for part in a.chunks(7) { s.write_all(part).unwrap(); s.flush().unwrap(); std::thread::sleep(Duration::from_micros(200)); }
                }
            }
            used
        }))
    }

    fn get(port: u16, method: &str) -> Result<Response, String> {
        exchange(&format!("http://127.0.0.1:{port}/"), false, "127.0.0.1", port, method, 0, 2000, |_, _| format!("{method} / HTTP/1.1\r\n\r\n").into_bytes())
    }

    #[test]
    fn one_connection_serves_several_requests() {
        let (port, t) = server(vec![vec![
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello",
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5;x=1\r\nhello\r\n6\r\n world\r\n0\r\nX: y\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\n",
            b"HTTP/1.1 204 No Content\r\n\r\n",
        ]]);
        assert_eq!(get(port, "GET").unwrap().body, b"hello");
        assert_eq!(get(port, "GET").unwrap().body, b"hello world");
        assert_eq!(get(port, "HEAD").unwrap().body, b"");
        assert!(get(port, "GET").unwrap().head.contains("204"));
        assert_eq!(t.join().unwrap(), 1);
    }

    #[test]
    fn a_closed_idle_connection_is_replaced() {
        let ok: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
        let (port, t) = server(vec![vec![ok], vec![ok]]);
        assert_eq!(get(port, "GET").unwrap().body, b"ok");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(get(port, "GET").unwrap().body, b"ok");
        assert_eq!(t.join().unwrap(), 2);
    }

    #[test]
    fn bodies_without_length_end_at_close_and_short_ones_fail() {
        let (port, t) = server(vec![vec![b"HTTP/1.0 200 OK\r\n\r\nhasta el final"], vec![b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\ncorto"]]);
        assert_eq!(get(port, "GET").unwrap().body, b"hasta el final");
        assert!(get(port, "GET").is_err());
        t.join().unwrap();
    }

    #[test]
    fn a_download_resumes_and_follows_redirects() {
        let (port, t) = server(vec![
            vec![b"HTTP/1.1 302 Found\r\nLocation: /otro\r\nContent-Length: 0\r\n\r\n"],
            vec![b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-9/10\r\nContent-Length: 7\r\n\r\ndefghij"],
            vec![b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n4;x\r\ndefg\r\n0\r\n\r\n"],
            vec![b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\ncorto"],
            vec![b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-4/5\r\nContent-Length: 5\r\n\r\nabcde"],
            vec![b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"],
        ]);
        let get = |from| {
            let (mut out, mut first) = (Vec::new(), None);
            download(&format!("http://127.0.0.1:{port}/a?b=c"), from, &mut |at, b| { first.get_or_insert(at); out.extend_from_slice(b); Ok(()) })
                .map(|_| (first.unwrap(), out))
        };
        assert_eq!(get(3), Ok((3, b"defghij".to_vec())));
        assert_eq!(get(3), Ok((0, b"abcdefg".to_vec())), "sin continuar, desde el principio");
        assert!(get(0).is_err(), "cortada");
        assert!(get(3).is_err(), "otro trozo del pedido");
        assert!(get(0).unwrap_err().contains("404"));
        t.join().unwrap();
    }
}
