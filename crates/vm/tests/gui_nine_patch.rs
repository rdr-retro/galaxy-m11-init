use asteroid_vm::gui::GuiImage;

#[test]
fn nine_patch_padding_from_border_marks() {
    // 10x8 nine-patch: bottom marks x=3..=7, right marks y=2..=5.
    let mut img = GuiImage::new(10, 8, 0);
    img.nine_patch = true;
    for x in 3..=7 {
        img.pixels[7 * 10 + x] = 0xff00_0000;
    }
    for y in 2..=5 {
        img.pixels[y * 10 + 9] = 0xff00_0000;
    }
    assert_eq!(img.nine_patch_padding(), Some([2, 1, 1, 1]));
}

#[test]
fn plain_image_has_no_nine_patch_padding() {
    let img = GuiImage::new(10, 8, 0xff00_0000);
    assert_eq!(img.nine_patch_padding(), None);
}
