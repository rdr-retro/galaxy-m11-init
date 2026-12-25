//! El recorte redondo de los iconos: borde suave en las apps modernas.
use asteroid_vm::gui::{set_modern, Canvas2D, GuiImage, Matrix2D, PaintData, PathData, RegionOp};

/// Un cuadro opaco recortado en círculo con un pincel sin suavizado, como
/// dibuja un BitmapDrawable. Devuelve cuántos tonos intermedios quedan.
fn soft_edge(draw: impl Fn(&Canvas2D, &mut GuiImage)) -> usize {
    let mut out = GuiImage::new(112, 112, 0);
    let mut canvas = Canvas2D::new();
    let mut circle = PathData::new();
    circle.add_circle(56.0, 56.0, 56.0, false);
    canvas.clip_path(&circle, RegionOp::Intersect);
    draw(&canvas, &mut out);
    assert_eq!(out.pixels[56 * 112 + 56], 0xff33_66cc, "el centro queda entero");
    assert_eq!(out.pixels[0], 0, "la esquina queda fuera");
    out.pixels.iter().filter(|p| (1..255).contains(&(*p >> 24))).count()
}

#[test]
fn a_round_clip_is_smooth_only_in_modern_apps() {
    let hard = PaintData { anti_alias: false, color: 0xff33_66cc, ..PaintData::default() };
    let icon = GuiImage::new(112, 112, 0xff33_66cc);
    let turned = Matrix2D::translate(56.0, 56.0).multiply(Matrix2D::rotate_deg(90.0)).multiply(Matrix2D::translate(-56.0, -56.0));
    for modern in [true, false] {
        set_modern(modern);
        for (name, soft) in [
            ("imagen", soft_edge(|c, out| c.draw_bitmap_matrix(out, &icon, Matrix2D::translate(0.0, 0.0), &hard))),
            ("imagen girada", soft_edge(|c, out| c.draw_bitmap_matrix(out, &icon, turned, &hard))),
            ("color", soft_edge(|c, out| c.draw_rect(out, 0.0, 0.0, 112.0, 112.0, &hard))),
        ] {
            assert_eq!(soft > 200, modern, "{name}, moderna {modern}: {soft} píxeles suaves");
        }
    }
}
