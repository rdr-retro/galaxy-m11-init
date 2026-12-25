//! The phone's side served on a pseudo-terminal (same tty layer
//! as /dev/ttyGS0): raw mode, binary payloads, modem noise.

use asteroid_bridge::client::{Client, Target};
use asteroid_bridge::{Bridge, Request, Response};
use std::io::Write;
use std::os::fd::FromRawFd;
use std::sync::Arc;
use std::time::Duration;

#[test]
fn serial_bridge_roundtrip_over_pty() {
    let (mut master, mut slave) = (0, 0);
    let mut name = [0 as libc::c_char; 128];
    let rc = unsafe {
        libc::openpty(&mut master, &mut slave, name.as_mut_ptr(), std::ptr::null(), std::ptr::null())
    };
    assert_eq!(rc, 0, "openpty");
    let path = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) }.to_string_lossy().into_owned();
    let bridge = Bridge::serve_tty(path.clone().into(), Arc::new(|m: &str| eprintln!("{m}")));
    // The "UI loop": answers requests from the channel.
    std::thread::spawn(move || loop {
        while let Some(inc) = bridge.try_recv() {
            let r = match &inc.request {
                Request::Screenshot => {
                    let px: Vec<u32> = (0..64 * 48).map(|i| 0xff00_0000 | (i as u32).wrapping_mul(2654435761)).collect();
                    Response::png(64, 48, px)
                }
                Request::Tap(x, y) => Response::text(format!("tap {x},{y}")),
                Request::Launch(p) if p == "lento" => {
                    std::thread::sleep(Duration::from_millis(50));
                    Response::Err("no instalado".into())
                }
                _ => Response::text("ok"),
            };
            inc.reply(r);
        }
        std::thread::sleep(Duration::from_millis(5));
    });
    std::thread::sleep(Duration::from_millis(300));
    let file = unsafe { std::fs::File::from_raw_fd(master) };
    let mut noisy = file.try_clone().unwrap();
    let mut client = Client::from_tty(file, Target::Usb(path.into())).unwrap();
    // A modem prober talking first must not break the session.
    noisy.write_all(b"AT\r\nATE0\r\n").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let t = Duration::from_secs(10);
    assert_eq!(client.call(&Request::Ping, t).unwrap().unwrap(), b"pong");
    // Only the M11 init has a handler. Never hand this to a desktop VM.
    assert_eq!(client.call(&Request::MountSuper, t).unwrap(), Err("este sistema no lo admite".into()));
    assert_eq!(client.call(&Request::Tap(3, 4), t).unwrap().unwrap(), b"tap 3,4");
    let png = client.call(&Request::Screenshot, t).unwrap().unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "binario intacto por el tty");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 64);
    assert_eq!(client.call(&Request::Launch("lento".into()), t).unwrap(), Err("no instalado".into()));
    unsafe { libc::close(slave) };
}
