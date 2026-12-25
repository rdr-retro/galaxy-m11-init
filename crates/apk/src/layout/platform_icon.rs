//! Iconos de android.R.drawable en el perfil moderno: geometría propia en un
//! lienzo de 24 unidades (32 dp), sin copiar los mapas de bits de la plataforma.
use super::modern_icon::parse_path_data;
use asteroid_vm::gui::{dp, GuiImage};

const GREY: u32 = 0xff8b_8b8b;
const DARK: u32 = 0xff33_4455;

fn shape(id: u32) -> Option<(&'static str, u32)> {
    const STAR: &str = "M12 2.5 L14.9 8.9 L21.8 9.7 L16.7 14.4 L18.1 21.3 L12 17.9 L5.9 21.3 L7.3 14.4 L2.2 9.7 L9.1 8.9 Z";
    Some(match id & 0xffff {
        0x000b | 0x0075 => (STAR, 0xffb0_b0b0),
        0x000c | 0x0072 | 0x0074 => (STAR, 0xfff5_b400),
        0x000f => ("M4 4 H20 V20 H4 Z M6 6 V18 H18 V6 Z", GREY),
        0x0010 => ("M4 4 H20 V20 H4 Z M6 6 V18 H18 V6 Z M7.5 12 L9 10.5 L11 12.5 L15.5 8 L17 9.5 L11 15.5 Z", 0xff4c_af50),
        0x001d | 0x0038 => ("M6 4.5 L12 10.5 L18 4.5 L19.5 6 L13.5 12 L19.5 18 L18 19.5 L12 13.5 L6 19.5 L4.5 18 L10.5 12 L4.5 6 Z", GREY),
        0x0022 => ("M6 5 L14 12 L6 19 Z M15 5 H18 V19 H15 Z", DARK),
        0x0023 => ("M6 5 H10 V19 H6 Z M14 5 H18 V19 H14 Z", DARK),
        0x0024 => ("M7 4.5 L19 12 L7 19.5 Z", DARK),
        0x0025 => ("M18 5 L10 12 L18 19 Z M6 5 H9 V19 H6 Z", DARK),
        0x0027 => ("M12 3 L22 21 H2 Z M11 9.5 V15 H13 V9.5 Z M11 16.5 V18.5 H13 V16.5 Z", 0xfff0_a000),
        0x0029 => ("M3 5.5 H21 L12 13 Z M3 7.5 L12 15 L21 7.5 V19 H3 Z", GREY),
        0x002b | 0x0033 => ("M10.5 4 H13.5 V10.5 H20 V13.5 H13.5 V20 H10.5 V13.5 H4 V10.5 H10.5 Z", 0xff66_a83a),
        0x0037 => ("M3 7 H8 L9.5 5 H14.5 L16 7 H21 V19 H3 Z M12 9 A4 4 0 1 0 12 17 A4 4 0 1 0 12 9 Z M12 11 A2 2 0 1 1 12 15 A2 2 0 1 1 12 11 Z", GREY),
        0x0039 => ("M12 1.5 L14 4.3 A8 8 0 0 1 19.7 10 L22.5 12 L19.7 14 A8 8 0 0 1 14 19.7 L12 22.5 L10 19.7 A8 8 0 0 1 4.3 14 L1.5 12 L4.3 10 A8 8 0 0 1 10 4.3 Z M12 6.5 L10 10 L6.5 12 L10 14 L12 17.5 L14 14 L17.5 12 L14 10 Z", GREY),
        0x003c => ("M9 3 H15 V5 H20 V7 H4 V5 H9 Z M5.5 8.5 H18.5 L17.5 21 H6.5 Z", GREY),
        0x003e => ("M4 16.5 L15.5 5 L19 8.5 L7.5 20 H4 Z M16.5 4 L18 2.5 L21.5 6 L20 7.5 Z", GREY),
        0x003f => ("M3 4 H21 V20 H3 Z M5 6 V17 L9.5 11 L13 15 L15 13 L19 17 V6 Z", GREY),
        0x0041 | 0x009b => ("M12 2.5 A9.5 9.5 0 1 0 12 21.5 A9.5 9.5 0 1 0 12 2.5 Z M11 6.5 V8.5 H13 V6.5 Z M11 10.5 V17.5 H13 V10.5 Z", GREY),
        0x0048 => ("M12 3 A4 4 0 1 0 12 11 A4 4 0 1 0 12 3 Z M4 21 V17 A5 5 0 0 1 9 12 H15 A5 5 0 0 1 20 17 V21 Z", GREY),
        0x0049 => ("M20.5 6 L17 9.5 L14.5 7 L18 3.5 A5.5 5.5 0 0 0 11.2 10.3 L3 18.5 L5.5 21 L13.7 12.8 A5.5 5.5 0 0 0 20.5 6 Z", GREY),
        0x004c => ("M9 4 V7.5 H15 A5.75 5.75 0 0 1 15 19 H7 V16 H15 A2.75 2.75 0 0 0 15 10.5 H9 V14 L3 9 Z", GREY),
        0x004e => ("M4 4 H17 L20 7 V20 H4 Z M7 6 V10 H15 V6 Z M12 12.5 A2.75 2.75 0 1 0 12 18 A2.75 2.75 0 1 0 12 12.5 Z", GREY),
        0x004f => ("M10 3 A7 7 0 1 0 14.2 15.6 L19.5 21 L21.3 19.2 L15.8 13.9 A7 7 0 0 0 10 3 Z M10 5.3 A4.7 4.7 0 1 1 10 14.7 A4.7 4.7 0 1 1 10 5.3 Z", GREY),
        0x0050 => ("M3 4 L22 12 L3 20 V14 L14 12 L3 10 Z", GREY),
        0x0052 => ("M17.5 2.5 A3.5 3.5 0 1 0 17.5 9.5 A3.5 3.5 0 1 0 17.5 2.5 Z M6 8.5 A3.5 3.5 0 1 0 6 15.5 A3.5 3.5 0 1 0 6 8.5 Z M17.5 14.5 A3.5 3.5 0 1 0 17.5 21.5 A3.5 3.5 0 1 0 17.5 14.5 Z M6.5 10.9 L17 5 L18 6.9 L8.6 12 L18 17.1 L17 19 L6.5 13.1 Z", GREY),
        0x0057 => ("M1.5 12 A12 12 0 0 1 22.5 12 A12 12 0 0 1 1.5 12 Z M12 7.5 A4.5 4.5 0 1 0 12 16.5 A4.5 4.5 0 1 0 12 7.5 Z M12 9.8 A2.2 2.2 0 1 1 12 14.2 A2.2 2.2 0 1 1 12 9.8 Z", GREY),
        // No molestar.
        0x0661 => ("M12 2 A10 10 0 1 0 12 22 A10 10 0 1 0 12 2 Z M7 11 V13 H17 V11 Z", 0xff44_4650),
        _ => return None,
    })
}

pub(super) fn platform_icon(id: u32) -> Option<GuiImage> {
    if id >> 16 != 0x0108 || !asteroid_vm::gui::modern() {
        return None;
    }
    let (data, color) = shape(id)?;
    let size = dp(32.0).max(1) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8((color >> 16) as u8, (color >> 8) as u8, color as u8, (color >> 24) as u8);
    paint.anti_alias = true;
    // Compartir une tres círculos y un trazo: solo ese se rellena sin huecos.
    let rule = if id == 0x0108_0052 { tiny_skia::FillRule::Winding } else { tiny_skia::FillRule::EvenOdd };
    let s = size as f32 / 32.0;
    let place = tiny_skia::Transform::from_row(1.2 * s, 0.0, 0.0, 1.2 * s, 1.6 * s, 1.6 * s);
    pixmap.fill_path(&parse_path_data(data)?, &paint, rule, place, None);
    let pixels = pixmap.pixels().iter().map(|p| {
        let c = p.demultiply();
        u32::from_be_bytes([c.alpha(), c.red(), c.green(), c.blue()])
    }).collect();
    Some(GuiImage { width: size as usize, height: size as usize, pixels, nine_patch: false, shape: None })
}
