//! PNG decoding lives in asteroid-vm (BitmapFactory needs it too);
//! re-exported here for drawable loading.
pub use asteroid_vm::png::{decode_png, PngImage};
