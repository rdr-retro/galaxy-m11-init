//! Actualizaciones de ASTEROID para el Galaxy M11. El diseño está en
//! `project-documentation/05-ota-updates.md`.
pub mod json;
pub mod release;
pub mod store;

use ring::digest;
use std::io::{self, Read};
use std::path::Path;

pub const DEVICE: &str = "galaxy-m11";
/// Clave pública de las actualizaciones. La privada no está en el repositorio.
pub static KEY: [u8; 32] = [
    0xa8, 0x28, 0xb3, 0xc5, 0x65, 0x57, 0x2d, 0x08, 0x79, 0x49, 0x9c, 0x9d, 0xb3, 0xfc, 0x92, 0xc5,
    0xd7, 0xdf, 0x37, 0x0b, 0xcf, 0xf5, 0x14, 0x15, 0x8b, 0x1d, 0xa9, 0x33, 0x0e, 0x12, 0xf4, 0x92
];
pub const PREFIX: &str = "asteroid-ota-galaxy-m11-v";

pub(crate) fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }

/// SHA-256 de un archivo, y lo que ocupa.
pub fn hash_file(path: &Path) -> io::Result<(String, u64)> {
    let mut f = std::fs::File::open(path)?;
    let (mut ctx, mut buf, mut size) = (digest::Context::new(&digest::SHA256), vec![0u8; 256 << 10], 0u64);
    loop {
        match f.read(&mut buf)? {
            0 => return Ok((hex(ctx.finish().as_ref()), size)),
            n => { ctx.update(&buf[..n]); size += n as u64; }
        }
    }
}
