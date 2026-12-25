//! Bridge server: a thread owns the transport (USB serial on the
//! phone, a local socket on the desktop) and hands each request to
//! the UI loop through a channel. The UI loop answers when it can;
//! if it does not within the request's budget, the thread answers
//! itself that the main loop is not responding, with memory/CPU
//! figures — a hang is reported, not suffered.

use crate::proto::{self, Request};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Answer to one request.
pub enum Response {
    Ok(Vec<u8>),
    Err(String),
    /// Payload computed on the bridge thread (PNG encoding of a
    /// screenshot): the UI loop only hands over the pixels.
    Lazy(Box<dyn FnOnce() -> Result<Vec<u8>, String> + Send>),
}

impl Response {
    pub fn text(s: impl Into<String>) -> Response {
        Response::Ok(s.into().into_bytes())
    }

    /// Screenshot response: compact PNG encoded off the UI thread.
    pub fn png(width: usize, height: usize, argb: Vec<u32>) -> Response {
        Response::Lazy(Box::new(move || {
            if argb.len() != width * height || width == 0 {
                return Err("captura sin píxeles".into());
            }
            Ok(crate::png::encode_rgb(width, height, &argb))
        }))
    }
}

type LocalHandler = Box<dyn Fn(&Request) -> Option<Response> + Send + Sync>;
static LOCAL: std::sync::OnceLock<LocalHandler> = std::sync::OnceLock::new();

/// Requests the host answers on the bridge thread itself, without
/// the UI loop: hang sampling, reboot. Set once at startup.
pub fn set_local_handler(handler: LocalHandler) {
    let _ = LOCAL.set(handler);
}

fn local(request: &Request) -> Option<Response> {
    LOCAL.get().and_then(|h| h(request))
}

/// A request waiting for the UI loop.
pub struct Incoming {
    pub request: Request,
    reply: mpsc::Sender<Response>,
    pub received: Instant,
}

impl Incoming {
    pub fn reply(self, response: Response) {
        let _ = self.reply.send(response);
    }
}

#[derive(Default)]
pub struct BridgeState {
    pub connected: AtomicBool,
    pub served: AtomicU64,
}

pub struct Bridge {
    rx: mpsc::Receiver<Incoming>,
    pub state: Arc<BridgeState>,
}

impl Bridge {
    /// Next request for the UI loop, without blocking.
    pub fn try_recv(&self) -> Option<Incoming> {
        self.rx.try_recv().ok()
    }

    /// Desktop: listen on a Unix socket, one client at a time.
    pub fn listen_unix(path: &Path) -> io::Result<Bridge> {
        use std::os::unix::net::UnixListener;
        if path.exists() {
            // A stale socket from a previous run: only replace it
            // if nobody answers on it.
            if std::os::unix::net::UnixStream::connect(path).is_ok() {
                return Err(io::Error::new(io::ErrorKind::AddrInUse, format!("{} ya tiene servidor", path.display())));
            }
            let _ = std::fs::remove_file(path);
        }
        let listener = UnixListener::bind(path)?;
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(BridgeState::default());
        let st = state.clone();
        std::thread::Builder::new()
            .name("asteroid-bridge".into())
            .spawn(move || {
                for conn in listener.incoming() {
                    let Ok(stream) = conn else { continue };
                    let Ok(mut reader) = stream.try_clone() else { continue };
                    let mut writer = stream;
                    st.connected.store(true, Ordering::Relaxed);
                    let _ = serve(&mut reader, &mut writer, &tx, &st);
                    st.connected.store(false, Ordering::Relaxed);
                }
            })?;
        Ok(Bridge { rx, state })
    }

    /// Serve an existing serial port (a USB gadget tty set up
    /// elsewhere, a real serial line, or a pty in tests).
    pub fn serve_tty(tty: PathBuf, log: Arc<dyn Fn(&str) + Send + Sync>) -> Bridge {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(BridgeState::default());
        let st = state.clone();
        let _ = std::thread::Builder::new()
            .name("asteroid-bridge".into())
            .spawn(move || serve_tty_forever(&tty, &tx, &st, &*log));
        Bridge { rx, state }
    }

    /// Phone: build the USB gadget and serve its serial port,
    /// reopening it whenever the cable comes and goes. `log`
    /// receives setup results and failures.
    pub fn usb_device(serial: String, log: Arc<dyn Fn(&str) + Send + Sync>) -> Bridge {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(BridgeState::default());
        let st = state.clone();
        let spawned = std::thread::Builder::new()
            .name("asteroid-bridge".into())
            .spawn(move || {
                let tty = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    crate::gadget::setup_acm(&serial, &*log)
                })) {
                    Ok(Ok(tty)) => tty,
                    Ok(Err(e)) => {
                        log(&format!("puente usb no disponible: {e}"));
                        return;
                    }
                    Err(_) => {
                        log("puente usb: pánico al configurar el gadget; sistema sigue sin puente");
                        return;
                    }
                };
                serve_tty_forever(&tty, &tx, &st, &*log);
            });
        if let Err(e) = spawned {
            eprintln!("puente usb: no se pudo crear el hilo: {e}");
        }
        Bridge { rx, state }
    }
}

fn serve_tty_forever(tty: &PathBuf, tx: &mpsc::Sender<Incoming>, st: &BridgeState, log: &dyn Fn(&str)) {
    use std::os::fd::AsRawFd;
    let mut last_error = String::new();
    loop {
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags_noctty()
            .open(tty);
        match opened {
            Ok(file) => {
                if let Err(e) = crate::sys::tty_raw(file.as_raw_fd(), 0) {
                    log(&format!("puente usb: modo raw de {}: {e}", tty.display()));
                }
                last_error.clear();
                let Ok(mut reader) = file.try_clone() else { return };
                let mut writer = file;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    serve(&mut reader, &mut writer, tx, st)
                }));
                st.connected.store(false, Ordering::Relaxed);
                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => {
                        let msg = format!("puente usb: puerto cerrado ({e}); reabriendo");
                        if msg != last_error {
                            log(&msg);
                            last_error = msg;
                        }
                    }
                    Err(_) => log("puente usb: pánico sirviendo una petición; reabriendo"),
                }
            }
            Err(e) => {
                let msg = format!("puente usb: abrir {}: {e}", tty.display());
                if msg != last_error {
                    log(&msg);
                    last_error = msg;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

trait NoCtty {
    fn custom_flags_noctty(&mut self) -> &mut Self;
}

impl NoCtty for std::fs::OpenOptions {
    fn custom_flags_noctty(&mut self) -> &mut Self {
        use std::os::unix::fs::OpenOptionsExt;
        self.custom_flags(libc::O_NOCTTY)
    }
}

/// Serve requests on one connection until it ends.
pub fn serve(
    reader: &mut dyn Read,
    writer: &mut dyn Write,
    tx: &mpsc::Sender<Incoming>,
    st: &BridgeState,
) -> io::Result<()> {
    let mut buf = Vec::new();
    loop {
        let Some(line) = proto::read_line(reader, &mut buf)? else {
            return Ok(());
        };
        st.connected.store(true, Ordering::Relaxed);
        let (id, body) = proto::split_id(&line);
        let request = match Request::parse(body) {
            Ok(r) => r,
            Err(e) => {
                proto::write_frame(writer, id, false, e.as_bytes())?;
                continue;
            }
        };
        let response = if request == Request::Ping {
            Response::text("pong")
        } else if let Some(r) = local(&request) {
            r
        } else if let Some(r) = crate::sys::local_diag(&request) {
            r
        } else if matches!(request, Request::Sample(_) | Request::Profile(_) | Request::Reboot(_) | Request::MountSuper | Request::Put(..) | Request::Run(..)) {
            Response::Err("este sistema no lo admite".into())
        } else {
            let budget = request.budget();
            let (rtx, rrx) = mpsc::channel();
            let sent = tx.send(Incoming { request: request.clone(), reply: rtx, received: Instant::now() });
            if sent.is_err() {
                Response::Err("el sistema ya no atiende el puente".into())
            } else {
                match rrx.recv_timeout(budget) {
                    Ok(r) => r,
                    Err(_) => {
                        let probe = match local(&Request::Sample(1500)) {
                            Some(Response::Ok(p)) => String::from_utf8_lossy(&p).into_owned(),
                            _ => String::new(),
                        };
                        Response::Err(format!(
                            "hilo principal sin responder en {} s a «{}»\n{}{probe}",
                            budget.as_secs(),
                            request.to_line(),
                            crate::sys::proc_report()
                        ))
                    }
                }
            }
        };
        let (ok, payload) = match response {
            Response::Ok(p) => (true, p),
            Response::Err(e) => (false, e.into_bytes()),
            Response::Lazy(f) => match f() {
                Ok(p) => (true, p),
                Err(e) => (false, e.into_bytes()),
            },
        };
        proto::write_frame(writer, id, ok, &payload)?;
        st.served.fetch_add(1, Ordering::Relaxed);
    }
}
