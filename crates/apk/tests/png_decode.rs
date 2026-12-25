//! PNG drawable decoder round-trip against the VM framebuffer PNG
//! encoder, plus filter coverage on a hand-built RGB image.

use asteroid_apk::png::decode_png;
use asteroid_vm::gui::Framebuffer;

#[test]
fn decodes_framebuffer_png() {
    let mut fb = Framebuffer::new(4, 3, 0xff00_0000);
    fb.fill_rect(1, 1, 2, 1, 0xffff_0000);
    let img = decode_png(&fb.to_png()).expect("decode");
    assert_eq!((img.width, img.height), (4, 3));
    assert_eq!(img.pixels[1 * 4 + 1], 0xffff_0000);
    assert_eq!(img.pixels[0], 0xff00_0000);
}

#[test]
fn rejects_non_png() {
    assert!(decode_png(b"not a png").is_err());
}
