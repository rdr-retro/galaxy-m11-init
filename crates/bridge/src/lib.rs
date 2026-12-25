//! ASTEROID bridge: lets a test tool on Ubuntu (asteroid-ctl, and
//! through it Claude) detect, watch and drive a device running
//! asteroid-rust — the Galaxy M11 over a USB cable, or a desktop
//! apk-run window over a local socket — to chase errors and load
//! times on the real hardware: screenshots, taps, keys, typed text,
//! app launches with their timings, logs, memory and frame times.

pub mod client;
pub mod gadget;
pub mod png;
pub mod proto;
pub mod server;
pub mod sys;
#[cfg(feature = "vm")]
pub mod vmq;

pub use proto::{Key, Request};
pub use server::{Bridge, Incoming, Response};
