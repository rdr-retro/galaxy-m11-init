//! GUI milestone tests: measure/layout/draw/hit-test on a synthetic
//! Android 2 style tree (search row + warning + list), no APK needed.

use asteroid_vm::gui::{hit_test, layout, render, ViewNode, MATCH_PARENT, WRAP_CONTENT};

fn node(class: &str) -> ViewNode {
    ViewNode::new(class)
}

fn search_screen() -> ViewNode {
    let mut root = node("Landroid/widget/LinearLayout;");
    root.orientation_vertical = true;
    root.layout_width = MATCH_PARENT;
    root.layout_height = MATCH_PARENT;

    let mut row = node("Landroid/widget/LinearLayout;");
    row.orientation_vertical = false;
    row.layout_width = MATCH_PARENT;
    row.layout_height = WRAP_CONTENT;
    let mut edit = node("Landroid/widget/AutoCompleteTextView;");
    edit.id = 0x7f0b_000f;
    edit.handle = 10;
    edit.layout_width = 0;
    edit.layout_height = WRAP_CONTENT;
    edit.weight = 1.0;
    let mut button = node("Landroid/widget/ImageButton;");
    button.id = 0x7f0b_0010;
    button.handle = 11;
    button.layout_width = WRAP_CONTENT;
    button.layout_height = MATCH_PARENT;
    button.clickable = true;
    button.on_click_listener = 99;
    row.children = vec![edit, button];

    let mut warning = node("Landroid/widget/LinearLayout;");
    warning.orientation_vertical = true;
    warning.layout_width = MATCH_PARENT;
    warning.layout_height = WRAP_CONTENT;
    warning.margin = [16, 16, 16, 16];
    warning.padding = [16; 4];
    warning.background = Some(0xff33_3333);
    let mut text = node("Landroid/widget/TextView;");
    text.text = "Try searching to get started".into();
    text.bold = true;
    text.gravity = 0x11;
    text.layout_width = MATCH_PARENT;
    text.layout_height = WRAP_CONTENT;
    warning.children = vec![text];

    let mut list = node("Landroid/widget/ListView;");
    list.layout_width = MATCH_PARENT;
    list.layout_height = MATCH_PARENT;

    root.children = vec![row, warning, list];
    root
}

#[test]
fn linear_layout_weights_margins_and_match_parent() {
    let mut root = search_screen();
    layout(&mut root, 0, 25, 320, 455);
    let row = &root.children[0];
    // Row height is the tallest wrap child, not the whole window,
    // even though the button asks match_parent height.
    assert!(row.bounds.3 <= 60, "row height {}", row.bounds.3);
    let edit = &row.children[0];
    let button = &row.children[1];
    // Weight gives the edit field everything except the button.
    assert_eq!(edit.bounds.2 + button.bounds.2, 320);
    assert_eq!(button.bounds.0, edit.bounds.2);
    // Warning box respects its margins.
    let warning = &root.children[1];
    assert_eq!(warning.bounds.0, 16);
    assert_eq!(warning.bounds.2, 288);
    // List fills the remaining height.
    let list = &root.children[2];
    assert_eq!(list.bounds.1 + list.bounds.3, 25 + 455);
}

#[test]
fn render_draws_title_text_and_toast() {
    let mut root = search_screen();
    let fb = render(&mut root, 320, 480, "notPipe", Some("hola"));
    assert_eq!(fb.pixels.len(), 320 * 480);
    // Title bar is not window background.
    assert_ne!(fb.pixels[5 * 320 + 5], 0xff00_0000);
    // Warning box background present.
    let warning = &root.children[1];
    let (x, y, _, _) = warning.bounds;
    assert_eq!(fb.pixels[(y as usize + 2) * 320 + x as usize + 2], 0xff33_3333);
    // Some white text pixels exist in the warning area.
    let white = fb
        .pixels
        .iter()
        .filter(|p| **p == 0xffff_ffff)
        .count();
    assert!(white > 100, "white pixels {white}");
    // PNG encoding has a valid signature and IHDR.
    let png = fb.to_png();
    assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    assert_eq!(&png[12..16], b"IHDR");
}

#[test]
fn hit_test_finds_button_listener() {
    let mut root = search_screen();
    layout(&mut root, 0, 25, 320, 455);
    let button = &root.children[0].children[1];
    let (x, y, w, h) = button.bounds;
    let hit = hit_test(&root, x + w / 2, y + h / 2);
    assert_eq!(hit, Some((11, 99)));
    // Empty list area hits nothing clickable.
    assert_eq!(hit_test(&root, 160, 470), None);
}

#[test]
fn gone_views_take_no_space() {
    let mut root = search_screen();
    root.children[1].visibility = 8;
    layout(&mut root, 0, 25, 320, 455);
    assert_eq!(root.children[1].bounds.3, 0);
    // List starts right after the search row.
    assert_eq!(root.children[2].bounds.1, 25 + root.children[0].bounds.3);
}

#[test]
fn list_rows_layout_and_item_hit() {
    use asteroid_vm::gui::hit_test_full;
    let mut list = node("Landroid/widget/ListView;");
    list.handle = 20;
    list.layout_width = MATCH_PARENT;
    list.layout_height = MATCH_PARENT;
    list.on_item_click_listener = 77;
    for (i, label) in ["Uno", "Dos", "Tres"].iter().enumerate() {
        let mut row = node("Landroid/widget/TextView;");
        row.handle = 30 + i as u32;
        row.item_position = i as i32;
        row.text = label.to_string();
        row.layout_width = MATCH_PARENT;
        row.layout_height = WRAP_CONTENT;
        row.padding = [8, 12, 8, 12];
        list.children.push(row);
    }
    layout(&mut list, 0, 25, 320, 455);
    assert_eq!(list.children[0].bounds.1, 25);
    assert!(list.children[1].bounds.1 > list.children[0].bounds.1);
    let (x, y, w, h) = list.children[1].bounds;
    let hit = hit_test_full(&list, x + w / 2, y + h / 2).expect("fila");
    assert_eq!(hit.list, 20);
    assert_eq!(hit.item_position, 1);
    assert_eq!(hit.on_item_click_listener, 77);
    assert_eq!(hit.view, 31);
}

#[test]
fn grid_rows_layout_in_columns() {
    let mut grid = node("Landroid/widget/GridView;");
    grid.layout_width = MATCH_PARENT;
    grid.layout_height = MATCH_PARENT;
    grid.num_columns = 2;
    for i in 0..4 {
        let mut cell = node("Landroid/widget/TextView;");
        cell.item_position = i;
        cell.text = format!("Celda {i}");
        cell.layout_width = WRAP_CONTENT;
        cell.layout_height = WRAP_CONTENT;
        cell.padding = [8; 4];
        grid.children.push(cell);
    }
    layout(&mut grid, 0, 25, 320, 455);
    assert_eq!(grid.children[0].bounds.0, 0);
    assert_eq!(grid.children[1].bounds.0, 160);
    assert!(grid.children[2].bounds.1 > grid.children[0].bounds.1);
    assert_eq!(grid.children[2].bounds.0, 0);
}

#[test]
fn framework_strings_resolve() {
    use asteroid_vm::gui::framework_string;
    assert_eq!(framework_string(0x0104_000c), Some("Search"));
    assert_eq!(framework_string(0x0104_000a), Some("OK"));
    assert_eq!(framework_string(0x0104_0000), Some("Cancel"));
    assert_eq!(framework_string(0x7f04_0000), None);
}

#[test]
fn home_shows_froyo_default_wallpaper() {
    use asteroid_vm::gui::render_system;
    let mut root = node("Landroid/widget/FrameLayout;");
    root.layout_width = MATCH_PARENT;
    root.layout_height = MATCH_PARENT;
    // HOME: no title, status bar on -> original Froyo wallpaper
    // (blue lake) behind the workspace, not black.
    let fb = render_system(&mut root, 320, 480, "", None, true, &[], false);
    let px = fb.pixels[400 * 320 + 160];
    let (r, _g, b) = ((px >> 16) & 0xff, (px >> 8) & 0xff, px & 0xff);
    assert!(b > 0x60 && b > r + 0x30, "fondo no es el wallpaper Froyo: {px:08x}");
    // A titled app keeps the dark window background.
    let fb = render_system(&mut root, 320, 480, "Music", None, true, &[], false);
    assert_eq!(fb.pixels[400 * 320 + 160], 0xff00_0000);
}

#[test]
fn classic_white_status_bar_and_shade() {
    use asteroid_vm::gui::{render_system, shade_hit, NotificationItem, ShadeHit};
    let mut root = search_screen();
    let notifs = vec![NotificationItem {
        app_label: "NotifyDemo".into(),
        title: "NotifyDemo".into(),
        text: "Pulsa para abrir".into(),
        ticker: "NotifyDemo: hola".into(),
        when_label: "21:01".into(),
        ongoing: false,
    }];
    let fb = render_system(&mut root, 320, 480, "", None, true, &notifs, false);
    // Android 17 SystemUI: edge-to-edge bar takes the colour of the
    // content right under it (status_bar_h = 28dp).
    let bar = asteroid_vm::gui::status_bar_h() as usize;
    assert_eq!(fb.pixels[2 * 320 + 160], fb.pixels[bar * 320 + 160], "barra = color del contenido");
    // Android 17 shade open: dark Material panel with QS tiles,
    // brightness slider and notification cards.
    let fb = render_system(&mut root, 320, 480, "", None, true, &notifs, true);
    let l = asteroid_vm::gui::shade_layout(320, 1);
    let px = |x: i32, y: i32| fb.pixels[(y * 320 + x) as usize];
    assert_eq!(px(2, l.tiles[0].1 - 4), 0xff0f_1013, "panel oscuro de SystemUI 17");
    let (r0, t1) = (l.rows[0], l.tiles[1]);
    assert_ne!(px(r0.0 + r0.2 / 2, r0.1 + 2), 0xff0f_1013, "tarjeta de notificación");
    assert_ne!(px(t1.0 + t1.2 / 2, t1.1 + 2), px(2, t1.1 + 2), "baldosa QS");
    // Hit geometry: bar is not shade; tiles, slider, row, Clear, close.
    assert_eq!(shade_hit(160, 12, 320, 1), None);
    let c = |r: (i32, i32, i32, i32)| (r.0 + r.2 / 2, r.1 + r.3 / 2);
    let (x, y) = c(l.tiles[3]);
    assert_eq!(shade_hit(x, y, 320, 1), Some(ShadeHit::Tile(3)));
    let (x, y) = c(l.rows[0]);
    assert_eq!(shade_hit(x, y, 320, 1), Some(ShadeHit::Row(0)));
    let (x, y) = c(l.clear.unwrap());
    assert_eq!(shade_hit(x, y, 320, 1), Some(ShadeHit::Clear));
    let b = l.brightness;
    assert!(matches!(shade_hit(b.0 + b.2 - 1, b.1 + 4, 320, 1), Some(ShadeHit::Brightness(l)) if l > 250));
    assert!(matches!(shade_hit(b.0, b.1 + 4, 320, 1), Some(ShadeHit::Brightness(0))));
    let (x, y) = c(l.power);
    assert_eq!(shade_hit(x, y, 320, 1), Some(ShadeHit::Power));
    assert_eq!(shade_hit(160, l.bottom + 5, 320, 1), Some(ShadeHit::Close));
}

#[test]
fn dialog_menu_keyboard_overlays_hit_test() {
    use asteroid_vm::gui::{
        dialog_hit, keyboard_hit, menu_hit, DialogButton, DialogHit, DialogItem, KeyHit,
        MenuPanel,
    };
    let dialog = DialogItem {
        title: "Titulo".into(),
        message: "Mensaje de prueba".into(),
        items: vec![],
        buttons: vec![
            DialogButton { label: "Aceptar".into(), which: -1 },
            DialogButton { label: "Cancelar".into(), which: -2 },
        ],
        progress: -1,
        progress_max: 100,
        indeterminate: false,
    };
    // Bottom-left button area vs outside.
    assert_eq!(dialog_hit(80, 430, 320, 480, &dialog), DialogHit::Outside);
    let (dx, dy, dw, dh) = asteroid_vm::gui::dialog_rect(320, 480, &dialog);
    assert_eq!(
        dialog_hit(dx + dw / 4, dy + dh - 20, 320, 480, &dialog),
        DialogHit::Button(0)
    );
    assert_eq!(
        dialog_hit(dx + dw * 3 / 4, dy + dh - 20, 320, 480, &dialog),
        DialogHit::Button(1)
    );
    let menu = MenuPanel {
        title: String::new(),
        items: vec!["Party shuffle".into(), "Shuffle all".into()],
    };
    assert_eq!(menu_hit(80, 455, 320, 480, &menu), Some(0));
    assert_eq!(menu_hit(240, 455, 320, 480, &menu), Some(1));
    assert_eq!(menu_hit(160, 100, 320, 480, &menu), None);
    assert_eq!(keyboard_hit(16, 330, 320, 480), Some(KeyHit::Char('1')));
    assert_eq!(keyboard_hit(304, 430, 320, 480), Some(KeyHit::Backspace));
    assert_eq!(keyboard_hit(160, 465, 320, 480), Some(KeyHit::Space));
    // Lo que hace falta para un correo.
    assert_eq!(keyboard_hit(92, 465, 320, 480), Some(KeyHit::Char('@')));
    assert_eq!(keyboard_hit(240, 465, 320, 480), Some(KeyHit::Char('.')));
    assert_eq!(keyboard_hit(50, 465, 320, 480), Some(KeyHit::Symbols));
    assert_eq!(keyboard_hit(5, 430, 320, 480), Some(KeyHit::Shift));
}

#[test]
fn table_layout_stretch_span_and_shrink() {
    // 2 columns, stretch all: cells share the full width even
    // though their intrinsic widths are small; a span=2 cell
    // covers both columns.
    let mut table = node("Landroid/widget/TableLayout;");
    table.layout_width = MATCH_PARENT;
    table.layout_height = WRAP_CONTENT;
    table.stretch_columns = vec![-1];
    let mut row1 = node("Landroid/widget/TableRow;");
    for text in ["7", "8"] {
        let mut b = node("Landroid/widget/Button;");
        b.text = text.into();
        b.layout_width = WRAP_CONTENT;
        b.layout_height = WRAP_CONTENT;
        row1.children.push(b);
    }
    let mut row2 = node("Landroid/widget/TableRow;");
    let mut wide = node("Landroid/widget/Button;");
    wide.text = "DEL".into();
    wide.layout_span = 2;
    wide.layout_width = WRAP_CONTENT;
    wide.layout_height = WRAP_CONTENT;
    row2.children.push(wide);
    table.children = vec![row1, row2];
    layout(&mut table, 0, 0, 320, 200);
    let c0 = table.children[0].children[0].bounds;
    let c1 = table.children[0].children[1].bounds;
    assert_eq!(c0.0, 0);
    assert_eq!(c0.2 + c1.2, 320, "stretch reparte todo el ancho");
    assert_eq!(c1.0, c0.2);
    let wide_b = table.children[1].children[0].bounds;
    assert_eq!(wide_b.2, 320, "span=2 cubre las dos columnas");

    // Shrink: intrinsic widths overflow, shrinkable columns give back.
    let mut table2 = node("Landroid/widget/TableLayout;");
    table2.shrink_columns = vec![-1];
    let mut row = node("Landroid/widget/TableRow;");
    for _ in 0..2 {
        let mut t = node("Landroid/widget/TextView;");
        t.text = "una celda muy larga que no cabe".into();
        t.layout_width = WRAP_CONTENT;
        t.layout_height = WRAP_CONTENT;
        row.children.push(t);
    }
    table2.children = vec![row];
    layout(&mut table2, 0, 0, 200, 100);
    let total: i32 = table2.children[0]
        .children
        .iter()
        .map(|c| c.bounds.2)
        .sum();
    assert!(total <= 200, "shrink ajusta al ancho: {total}");
}

#[test]
fn view_animator_shows_only_displayed_child() {
    let mut anim = node("Landroid/widget/ViewFlipper;");
    anim.view_animator = true;
    anim.displayed_child = 1;
    for text in ["uno", "dos"] {
        let mut t = node("Landroid/widget/TextView;");
        t.text = text.into();
        t.layout_width = MATCH_PARENT;
        t.layout_height = MATCH_PARENT;
        anim.children.push(t);
    }
    layout(&mut anim, 0, 0, 320, 200);
    assert_eq!(anim.children[0].bounds.2, 0);
    assert_eq!(anim.children[1].bounds.2, 320);
}

#[test]
fn custom_pager_view_animator_keeps_manually_placed_pages() {
    // ES RealViewSwitcher: ViewAnimator subclass whose
    // onLayout places pages side by side with View.layout()
    // and leaves them VISIBLE; displayed_child stays 0 while
    // the home page is child 1 on screen.
    let mut anim = node("Lcom/estrongs/android/pop/view/ar;");
    anim.view_animator = true;
    anim.displayed_child = 0;
    for (text, x) in [("vacia", 320), ("home", 0)] {
        let mut t = node("Landroid/widget/TextView;");
        t.text = text.into();
        t.manual_bounds = true;
        t.bounds = (x, 0, 320, 200);
        anim.children.push(t);
    }
    layout(&mut anim, 0, 0, 320, 200);
    assert_eq!(anim.children[1].bounds.2, 320, "la pagina manual no se colapsa");
}

#[test]
fn froyo_status_icons_follow_declared_state() {
    use asteroid_vm::gui::{render_system_with_state, StatusBarState};
    let mut root = search_screen();
    let full = render_system_with_state(
        &mut root, 320, 480, "", None, true, &[], false,
        &StatusBarState::default(),
    );
    let low = render_system_with_state(
        &mut root, 320, 480, "", None, true, &[], false,
        &StatusBarState { battery_percent: 20, charging: false, battery_unknown: false, signal_level: 1, wifi_level: Some(1) },
    );
    // Icon cluster (wifi+signal+battery, right side, AOSP 17 vectors)
    // changes with the declared levels.
    let strip = |fb: &asteroid_vm::gui::Framebuffer| {
        (0..28).flat_map(|y| (200..320).map(move |x| fb.pixels[y * 320 + x])).collect::<Vec<_>>()
    };
    assert_ne!(strip(&full), strip(&low));
    // Low battery (<=15%, not charging): AOSP unified battery fills red.
    let crit = render_system_with_state(
        &mut root, 320, 480, "", None, true, &[], false,
        &StatusBarState { battery_percent: 10, ..StatusBarState::default() },
    );
    let red = strip(&crit).iter().filter(|px| {
        let (r, g, b) = ((**px >> 16) & 0xff, (**px >> 8) & 0xff, **px & 0xff);
        r > 0xb0 && g < 0x60 && b < 0x60
    }).count();
    assert!(red > 2, "sin rojo de bateria baja: {red}");
}

#[test]
fn bitmap_scaling_is_filtered_not_nearest() {
    use asteroid_vm::gui::GuiImage;
    // 2x1 black|white scaled to 4x1: bilinear gives a grey ramp,
    // nearest would give black,black,white,white.
    let img = GuiImage { width: 2, height: 1, pixels: vec![0xff00_0000, 0xffff_ffff], nine_patch: false, shape: None };
    let up = img.resized(4, 1);
    let grey: Vec<u32> = up.pixels.iter().map(|p| p & 0xff).collect();
    assert!(grey[1] > 20 && grey[1] < 120, "sin rampa bilineal: {grey:?}");
    assert!(grey[2] > 130 && grey[2] < 235, "sin rampa bilineal: {grey:?}");
    // Downscale 4x1 alternating to 1x1 area-averages to mid grey.
    let img = GuiImage { width: 4, height: 1, pixels: vec![0xff00_0000, 0xffff_ffff, 0xff00_0000, 0xffff_ffff], nine_patch: false, shape: None };
    let down = img.resized(1, 1);
    let v = down.pixels[0] & 0xff;
    assert!(v > 90 && v < 165, "sin promedio de area: {v}");
    // Semi-transparent white over nothing stays semi-transparent.
    let img = GuiImage { width: 1, height: 1, pixels: vec![0x80ff_ffff], nine_patch: false, shape: None };
    let same = img.resized(2, 2);
    assert_eq!(same.pixels[0] >> 24, 0x80);
}

#[test]
fn text_shadow_is_blurred_not_hard_offset() {
    use asteroid_vm::gui::{draw_text_on_image_shadowed, GuiImage, TextShadow};
    // White text with black shadow radius 2 over mid-blue: the
    // shadow must spread as soft dark pixels around the glyphs,
    // with no fully-black hard fringe (the old +1,+1 copy).
    let bg = 0xff40_80c0u32;
    let mut img = GuiImage::new(120, 40, bg);
    draw_text_on_image_shadowed(
        &mut img, 10, 26, "Music", 16.0, false, 0xffff_ffff,
        Some(TextShadow { radius: 2.0, dx: 0.0, dy: 1.0, color: 0xff00_0000 }),
    );
    let lum = |p: u32| ((p >> 16) & 0xff) + ((p >> 8) & 0xff) + (p & 0xff);
    let bg_lum = lum(bg);
    let darkened = img.pixels.iter().filter(|&&p| lum(p) < bg_lum - 30 && lum(p) > 60).count();
    let hard_black = img.pixels.iter().filter(|&&p| lum(p) < 30).count();
    assert!(darkened > 20, "sombra suave apenas visible: {darkened} px");
    assert_eq!(hard_black, 0, "franja negra dura de sombra: {hard_black} px");
}

// ---- Canvas/Paint/Path rasterizer (Android 2.2 graphics) ----

use asteroid_vm::gui::{
    break_text_width, measure_text_width, porter_duff_composite, Canvas2D,
    ColorFilterKind, FillType, GuiImage, MaskFilterKind, Matrix2D, PaintData,
    PaintStyle, PathData, PathEffectKind, PorterDuffMode, RegionOp, Shader,
    ShaderKind, StrokeCap, TileMode,
};

fn paint(color: u32) -> PaintData {
    PaintData { color, anti_alias: true, ..PaintData::default() }
}
fn px(img: &GuiImage, x: usize, y: usize) -> u32 {
    img.pixels[y * img.width + x]
}

#[test]
fn raster_fill_circle_oval_roundrect_arc_antialiased() {
    let canvas = Canvas2D::new();
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.draw_circle(&mut img, 20.0, 20.0, 10.0, &paint(0xffff_0000));
    assert_eq!(px(&img, 20, 20), 0xffff_0000, "centro del circulo");
    assert_eq!(px(&img, 2, 2), 0xffff_ffff, "esquina intacta");
    // Edge pixels are blended, not hard aliased.
    let edge = (0..40).flat_map(|y| (0..40).map(move |x| (x, y)))
        .map(|(x, y)| px(&img, x, y))
        .filter(|p| *p != 0xffff_ffff && *p != 0xffff_0000)
        .count();
    assert!(edge > 10, "sin antialias en el borde: {edge}");

    // Round rect: corner stays background, centre fills.
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.draw_round_rect(&mut img, (5.0, 5.0, 35.0, 35.0), 10.0, 10.0, &paint(0xff00_00ff));
    assert_eq!(px(&img, 6, 6), 0xffff_ffff);
    assert_eq!(px(&img, 20, 20), 0xff00_00ff);

    // Arc with centre: pie slice in the first quadrant only
    // (0..90 degrees clockwise from 3 o'clock, y down).
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.draw_arc(&mut img, (5.0, 5.0, 35.0, 35.0), 0.0, 90.0, true, &paint(0xff00_ff00));
    assert_eq!(px(&img, 28, 28), 0xff00_ff00, "sector con centro");
    assert_eq!(px(&img, 12, 12), 0xffff_ffff, "fuera del sector");
    assert_eq!(px(&img, 28, 12), 0xffff_ffff, "fuera del sector");

    // Oval wider than tall.
    let mut img = GuiImage::new(60, 30, 0xffff_ffff);
    canvas.draw_oval(&mut img, (5.0, 5.0, 55.0, 25.0), &paint(0xff00_0000));
    assert_eq!(px(&img, 30, 15), 0xff00_0000);
    assert_eq!(px(&img, 6, 6), 0xffff_ffff);
}

#[test]
fn raster_stroke_width_cap_join_and_line() {
    let canvas = Canvas2D::new();
    let mut stroke = paint(0xffff_0000);
    stroke.style = PaintStyle::Stroke;
    stroke.stroke_width = 4.0;
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.draw_rect(&mut img, 10.0, 10.0, 30.0, 30.0, &stroke);
    assert_eq!(px(&img, 10, 20), 0xffff_0000, "borde del trazo");
    assert_eq!(px(&img, 20, 20), 0xffff_ffff, "interior sin relleno");
    assert_eq!(px(&img, 5, 20), 0xffff_ffff, "fuera del trazo");

    // Round cap extends past the endpoint; butt cap does not.
    let mut round = stroke.clone();
    round.stroke_cap = StrokeCap::Round;
    round.stroke_width = 6.0;
    let mut img = GuiImage::new(40, 20, 0xffff_ffff);
    canvas.draw_line(&mut img, 10.0, 10.0, 30.0, 10.0, &round);
    assert_ne!(px(&img, 7, 10), 0xffff_ffff, "cap redondo no extiende");
    let mut butt = stroke.clone();
    butt.stroke_width = 6.0;
    let mut img = GuiImage::new(40, 20, 0xffff_ffff);
    canvas.draw_line(&mut img, 10.0, 10.0, 30.0, 10.0, &butt);
    assert_eq!(px(&img, 7, 10), 0xffff_ffff, "cap butt extiende de mas");
    assert_eq!(px(&img, 20, 10), 0xffff_0000);
}

#[test]
fn raster_path_curves_evenodd_and_winding() {
    let canvas = Canvas2D::new();
    // Donut: outer + inner rect. Even-odd leaves a hole; winding
    // with same-direction subpaths fills it.
    let mut donut = PathData::new();
    donut.add_rect(5.0, 5.0, 35.0, 35.0, false);
    donut.add_rect(15.0, 15.0, 25.0, 25.0, false);
    donut.fill_type = FillType::EvenOdd;
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.draw_path(&mut img, &donut, &paint(0xff00_0000));
    assert_eq!(px(&img, 10, 10), 0xff00_0000);
    assert_eq!(px(&img, 20, 20), 0xffff_ffff, "even-odd sin hueco");
    donut.fill_type = FillType::Winding;
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.draw_path(&mut img, &donut, &paint(0xff00_0000));
    assert_eq!(px(&img, 20, 20), 0xff00_0000, "winding mismo sentido rellena");

    // Quad/cubic blob fills its interior.
    let mut blob = PathData::new();
    blob.move_to(5.0, 20.0);
    blob.quad_to(20.0, 0.0, 35.0, 20.0);
    blob.cubic_to(30.0, 35.0, 10.0, 35.0, 5.0, 20.0);
    blob.close();
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.draw_path(&mut img, &blob, &paint(0xff12_3456));
    assert_eq!(px(&img, 20, 20), 0xff12_3456);
    assert_eq!(px(&img, 2, 2), 0xffff_ffff);
}

#[test]
fn raster_clip_and_matrix_save_restore() {
    let mut canvas = Canvas2D::new();
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.save();
    canvas.translate(10.0, 0.0);
    canvas.clip_rect(0.0, 0.0, 15.0, 40.0, RegionOp::Intersect);
    canvas.draw_rect(&mut img, 0.0, 0.0, 40.0, 40.0, &paint(0xffff_0000));
    assert_eq!(px(&img, 5, 20), 0xffff_ffff, "clip+translate: izquierda libre");
    assert_eq!(px(&img, 20, 20), 0xffff_0000, "dentro del clip trasladado");
    assert_eq!(px(&img, 30, 20), 0xffff_ffff, "fuera del clip");
    canvas.restore();
    canvas.draw_rect(&mut img, 30.0, 30.0, 38.0, 38.0, &paint(0xff00_00ff));
    assert_eq!(px(&img, 34, 34), 0xff00_00ff, "restore no quito el clip");

    // Scale + rotate through the matrix.
    let mut canvas = Canvas2D::new();
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.scale(2.0, 1.0);
    canvas.draw_rect(&mut img, 5.0, 10.0, 10.0, 20.0, &paint(0xff00_0000));
    assert_eq!(px(&img, 15, 15), 0xff00_0000, "escala x2");
    assert_eq!(px(&img, 25, 15), 0xffff_ffff);
    let mut canvas = Canvas2D::new();
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.rotate_pivot(90.0, 20.0, 20.0);
    canvas.draw_rect(&mut img, 20.0, 5.0, 30.0, 15.0, &paint(0xff00_0000));
    // (25,10) rotated 90deg about (20,20) lands near (30,25).
    assert_eq!(px(&img, 30, 25), 0xff00_0000, "rotacion 90");
    assert_eq!(px(&img, 25, 10), 0xffff_ffff);

    // Clip path (circle) restricts a full rect.
    let mut canvas = Canvas2D::new();
    let mut circle = PathData::new();
    circle.add_circle(20.0, 20.0, 8.0, false);
    canvas.clip_path(&circle, RegionOp::Intersect);
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.draw_rect(&mut img, 0.0, 0.0, 40.0, 40.0, &paint(0xffff_0000));
    assert_eq!(px(&img, 20, 20), 0xffff_0000);
    assert_eq!(px(&img, 5, 5), 0xffff_ffff, "clipPath no recorta");
}

#[test]
fn raster_shaders_linear_radial_sweep_bitmap() {
    let canvas = Canvas2D::new();
    let mut gradient = paint(0xffff_ffff);
    gradient.shader = Some(Shader::new(ShaderKind::Linear {
        x0: 0.0, y0: 0.0, x1: 40.0, y1: 0.0,
        colors: vec![0xff00_0000, 0xffff_ffff],
        positions: Vec::new(), tile: TileMode::Clamp,
    }));
    let mut img = GuiImage::new(40, 10, 0);
    canvas.draw_rect(&mut img, 0.0, 0.0, 40.0, 10.0, &gradient);
    assert!((px(&img, 1, 5) & 0xff) < 30, "gradiente inicio oscuro");
    assert!((px(&img, 38, 5) & 0xff) > 225, "gradiente fin claro");
    let mid = px(&img, 20, 5) & 0xff;
    assert!(mid > 90 && mid < 165, "gradiente medio gris: {mid}");

    // Radial: centre colour at centre, edge colour at rim.
    let mut radial = paint(0xffff_ffff);
    radial.shader = Some(Shader::new(ShaderKind::Radial {
        cx: 20.0, cy: 20.0, radius: 15.0,
        colors: vec![0xffff_0000, 0xff00_00ff],
        positions: Vec::new(), tile: TileMode::Clamp,
    }));
    let mut img = GuiImage::new(40, 40, 0);
    canvas.draw_circle(&mut img, 20.0, 20.0, 15.0, &radial);
    assert!(((px(&img, 20, 20) >> 16) & 0xff) > 200, "radial centro rojo");
    assert!((px(&img, 34, 20) & 0xff) > 180, "radial borde azul");

    // Sweep: colour rotates around the centre.
    let mut sweep = paint(0xffff_ffff);
    sweep.shader = Some(Shader::new(ShaderKind::Sweep {
        cx: 20.0, cy: 20.0,
        colors: vec![0xff00_0000, 0xffff_ffff, 0xff00_0000],
        positions: Vec::new(),
    }));
    let mut img = GuiImage::new(40, 40, 0);
    canvas.draw_circle(&mut img, 20.0, 20.0, 15.0, &sweep);
    assert!((px(&img, 33, 20) & 0xff) < 60, "sweep 0 grados oscuro");
    assert!((px(&img, 7, 20) & 0xff) > 180, "sweep 180 grados claro");

    // Bitmap shader with REPEAT tiles a 2px pattern.
    let tile = GuiImage {
        width: 2, height: 1,
        pixels: vec![0xffff_0000, 0xff00_00ff], nine_patch: false, shape: None
    };
    let mut bitmap_paint = paint(0xffff_ffff);
    bitmap_paint.shader = Some(Shader::new(ShaderKind::Bitmap {
        image: tile, tile_x: TileMode::Repeat, tile_y: TileMode::Clamp,
    }));
    let mut img = GuiImage::new(8, 4, 0);
    canvas.draw_rect(&mut img, 0.0, 0.0, 8.0, 4.0, &bitmap_paint);
    assert_eq!(px(&img, 0, 1), 0xffff_0000);
    assert_eq!(px(&img, 1, 1), 0xff00_00ff);
    assert_eq!(px(&img, 4, 1), 0xffff_0000, "bitmap shader no repite");
    assert_eq!(px(&img, 5, 1), 0xff00_00ff);
}

#[test]
fn raster_xfermode_colorfilter_alpha() {
    // PorterDuff algebra spot checks.
    assert_eq!(
        porter_duff_composite(0xffff_0000, 0xff00_00ff, PorterDuffMode::Src),
        0xffff_0000
    );
    assert_eq!(
        porter_duff_composite(0xffff_0000, 0xff00_00ff, PorterDuffMode::Clear),
        0
    );
    assert_eq!(
        porter_duff_composite(0xffff_0000, 0xff00_00ff, PorterDuffMode::Dst),
        0xff00_00ff
    );
    // SRC_IN: source colour kept only where dst alpha is.
    let canvas = Canvas2D::new();
    let mut img = GuiImage::new(20, 20, 0);
    canvas.draw_circle(&mut img, 10.0, 10.0, 8.0, &paint(0xffff_ffff));
    let mut src_in = paint(0xffff_0000);
    src_in.xfermode = Some(PorterDuffMode::SrcIn);
    canvas.draw_rect(&mut img, 0.0, 0.0, 20.0, 20.0, &src_in);
    assert_eq!(px(&img, 10, 10), 0xffff_0000, "SRC_IN dentro");
    assert_eq!(px(&img, 1, 1) >> 24, 0, "SRC_IN fuera transparente");

    // DST_OUT erases.
    let mut img = GuiImage::new(20, 20, 0xff00_00ff);
    let mut dst_out = paint(0xffff_ffff);
    dst_out.xfermode = Some(PorterDuffMode::DstOut);
    canvas.draw_circle(&mut img, 10.0, 10.0, 6.0, &dst_out);
    assert_eq!(px(&img, 10, 10) >> 24, 0, "DST_OUT no borra");
    assert_eq!(px(&img, 1, 1), 0xff00_00ff);

    // Lighting colour filter multiplies channels.
    let mut lit = paint(0xffff_ffff);
    lit.color_filter = Some(ColorFilterKind::Lighting { mul: 0x00ff_0000, add: 0 });
    let mut img = GuiImage::new(10, 10, 0);
    canvas.draw_rect(&mut img, 0.0, 0.0, 10.0, 10.0, &lit);
    assert_eq!(px(&img, 5, 5), 0xffff_0000, "lighting mul rojo");

    // PorterDuff colour filter tints by SRC_IN.
    let mut tinted = paint(0x80ff_ffff);
    tinted.color_filter = Some(ColorFilterKind::PorterDuff {
        color: 0xff00_ff00, mode: PorterDuffMode::SrcIn,
    });
    let mut img = GuiImage::new(10, 10, 0xff00_0000);
    canvas.draw_rect(&mut img, 0.0, 0.0, 10.0, 10.0, &tinted);
    let p = px(&img, 5, 5);
    assert!(((p >> 8) & 0xff) > 100 && (p & 0xff) < 60, "tinte verde: {p:08x}");

    // Paint alpha blends over the destination.
    let mut img = GuiImage::new(10, 10, 0xffff_ffff);
    canvas.draw_rect(&mut img, 0.0, 0.0, 10.0, 10.0, &paint(0x8000_0000));
    let v = px(&img, 5, 5) & 0xff;
    assert!(v > 100 && v < 155, "alpha 50% sobre blanco: {v}");
}

#[test]
fn raster_dash_corner_and_blur_mask() {
    let canvas = Canvas2D::new();
    let mut dashed = paint(0xff00_0000);
    dashed.style = PaintStyle::Stroke;
    dashed.stroke_width = 3.0;
    dashed.path_effect = Some(PathEffectKind::Dash {
        intervals: vec![6.0, 6.0], phase: 0.0,
    });
    let mut img = GuiImage::new(48, 10, 0xffff_ffff);
    canvas.draw_line(&mut img, 0.0, 5.0, 48.0, 5.0, &dashed);
    assert_eq!(px(&img, 3, 5), 0xff00_0000, "dash tramo on");
    assert_eq!(px(&img, 9, 5), 0xffff_ffff, "dash hueco");
    assert_eq!(px(&img, 15, 5), 0xff00_0000, "dash segundo tramo");

    // Corner effect cuts the sharp corner of a stroked path.
    let mut cornered = paint(0xff00_0000);
    cornered.style = PaintStyle::Stroke;
    cornered.stroke_width = 2.0;
    cornered.path_effect = Some(PathEffectKind::Corner { radius: 12.0 });
    let mut path = PathData::new();
    path.move_to(5.0, 35.0);
    path.line_to(5.0, 5.0);
    path.line_to(35.0, 5.0);
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.draw_path(&mut img, &path, &cornered);
    assert_eq!(px(&img, 5, 5), 0xffff_ffff, "esquina no redondeada");
    assert_ne!(px(&img, 8, 8), 0xffff_ffff, "fillet ausente");

    // Blur mask spreads soft alpha outside the shape.
    let mut blurred = paint(0xff00_0000);
    blurred.mask_filter = Some(MaskFilterKind {
        radius: 4.0, style: asteroid_vm::gui::BlurStyle::Normal,
    });
    let mut img = GuiImage::new(40, 40, 0xffff_ffff);
    canvas.draw_circle(&mut img, 20.0, 20.0, 6.0, &blurred);
    let outside = px(&img, 29, 20) & 0xff;
    assert!(outside < 250, "blur no se extiende fuera: {outside}");
    assert!(outside > 60, "blur demasiado duro fuera: {outside}");
    assert!((px(&img, 20, 20) & 0xff) < 80, "centro borroso debe ser oscuro");
}

#[test]
fn raster_bitmap_mesh_and_matrix_bitmap() {
    let canvas = Canvas2D::new();
    let src = GuiImage {
        width: 2, height: 2,
        pixels: vec![0xffff_0000, 0xff00_ff00, 0xff00_00ff, 0xffff_ffff],
        nine_patch: false, shape: None
    };
    // 1x1 mesh stretched over 20x20.
    let verts = [0.0, 0.0, 20.0, 0.0, 0.0, 20.0, 20.0, 20.0];
    let mut img = GuiImage::new(20, 20, 0);
    canvas.draw_bitmap_mesh(&mut img, &src, 1, 1, &verts, None, &paint(0xffff_ffff));
    assert_eq!(px(&img, 2, 2), 0xffff_0000);
    assert_eq!(px(&img, 17, 2), 0xff00_ff00);
    assert_eq!(px(&img, 2, 17), 0xff00_00ff);
    assert_eq!(px(&img, 17, 17), 0xffff_ffff);

    // drawBitmap through a scale matrix.
    let mut img = GuiImage::new(20, 20, 0);
    canvas.draw_bitmap_matrix(
        &mut img, &src, Matrix2D::scale(10.0, 10.0), &paint(0xffff_ffff),
    );
    assert_eq!(px(&img, 5, 5), 0xffff_0000);
    assert_eq!(px(&img, 15, 15), 0xffff_ffff);
}

#[test]
fn text_measure_and_break_are_real_droid() {
    let w_i = measure_text_width("iiii", 20.0, false);
    let w_m = measure_text_width("mmmm", 20.0, false);
    assert!(w_m > w_i * 1.8, "ancho real por glifo: i={w_i} m={w_m}");
    let (count, width) = break_text_width("hello world", 20.0, false, 40.0, true);
    assert!(count >= 3 && count < 11, "breakText cuenta {count}");
    assert!(width <= 40.0, "breakText ancho {width}");
    let full = measure_text_width("hello world", 20.0, false);
    let (count, _) = break_text_width("hello world", 20.0, false, full + 1.0, true);
    assert_eq!(count, 11);
}

#[test]
fn java_paint_canvas_path_shader_draw_real_pixels() {
    use asteroid_vm::{Outcome, Vm};
    let mut vm = Vm::empty();
    let alloc = |vm: &mut Vm, class: &str| {
        let h = vm.alloc_object(class).unwrap();
        vm.call_instance(h, "<init>", "()V", &[h]).unwrap();
        h
    };
    // Bitmap 40x40 white via createBitmap + eraseColor.
    let config = vm.get_static(
        "Landroid/graphics/Bitmap$Config;", "ARGB_8888",
        "Landroid/graphics/Bitmap$Config;",
    );
    assert_ne!(config, 0, "enum Bitmap.Config sin constantes");
    let dummy = alloc(&mut vm, "Landroid/graphics/Bitmap;");
    let bitmap = match vm.call_instance(
        dummy, "createBitmap",
        "(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
        &[40, 40, config],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("createBitmap: {other:?}"),
    };
    vm.call_instance(bitmap, "eraseColor", "(I)V", &[bitmap, 0xffff_ffff]).unwrap();
    let canvas = alloc(&mut vm, "Landroid/graphics/Canvas;");
    vm.call_instance(
        canvas, "<init>", "(Landroid/graphics/Bitmap;)V", &[canvas, bitmap],
    ).unwrap();
    let paint = alloc(&mut vm, "Landroid/graphics/Paint;");
    // Default paint: black, FILL, textSize 12.
    match vm.call_instance(paint, "getColor", "()I", &[paint]).unwrap() {
        Outcome::ReturnInt(c) => assert_eq!(c as u32, 0xff00_0000),
        other => panic!("getColor: {other:?}"),
    }
    vm.call_instance(paint, "setColor", "(I)V", &[paint, 0xffff_0000]).unwrap();
    vm.call_instance(paint, "setAntiAlias", "(Z)V", &[paint, 1]).unwrap();
    // drawCircle(cx, cy, r, paint)
    vm.call_instance(
        canvas, "drawCircle", "(FFFLandroid/graphics/Paint;)V",
        &[canvas, 20.0f32.to_bits(), 20.0f32.to_bits(), 10.0f32.to_bits(), paint],
    ).unwrap();
    let img = vm.bitmap_image(bitmap).unwrap();
    assert_eq!(px(&img, 20, 20), 0xffff_0000, "Canvas.drawCircle Java");
    assert_eq!(px(&img, 2, 2), 0xffff_ffff);

    // Path triangle + clip + translate.
    let path = alloc(&mut vm, "Landroid/graphics/Path;");
    for (name, x, y) in [("moveTo", 5.0f32, 35.0f32), ("lineTo", 35.0, 35.0), ("lineTo", 20.0, 5.0)] {
        vm.call_instance(path, name, "(FF)V", &[path, x.to_bits(), y.to_bits()]).unwrap();
    }
    vm.call_instance(path, "close", "()V", &[path]).unwrap();
    vm.call_instance(paint, "setColor", "(I)V", &[paint, 0xff00_00ff]).unwrap();
    vm.call_instance(
        canvas, "drawPath", "(Landroid/graphics/Path;Landroid/graphics/Paint;)V",
        &[canvas, path, paint],
    ).unwrap();
    let img = vm.bitmap_image(bitmap).unwrap();
    assert_eq!(px(&img, 20, 30), 0xff00_00ff, "Canvas.drawPath Java");

    // LinearGradient shader through Paint.setShader.
    let tile = vm.get_static(
        "Landroid/graphics/Shader$TileMode;", "CLAMP",
        "Landroid/graphics/Shader$TileMode;",
    );
    let shader = vm.alloc_object("Landroid/graphics/LinearGradient;").unwrap();
    vm.call_instance(
        shader, "<init>", "(FFFFIILandroid/graphics/Shader$TileMode;)V",
        &[shader, 0.0f32.to_bits(), 0.0f32.to_bits(), 40.0f32.to_bits(),
          0.0f32.to_bits(), 0xff00_0000, 0xffff_ffff, tile],
    ).unwrap();
    vm.call_instance(
        paint, "setShader", "(Landroid/graphics/Shader;)Landroid/graphics/Shader;",
        &[paint, shader],
    ).unwrap();
    match vm.call_instance(
        paint, "getShader", "()Landroid/graphics/Shader;", &[paint],
    ).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(h, shader, "getShader"),
        other => panic!("getShader: {other:?}"),
    }
    vm.call_instance(
        canvas, "drawRect", "(FFFFLandroid/graphics/Paint;)V",
        &[canvas, 0.0f32.to_bits(), 0.0f32.to_bits(), 40.0f32.to_bits(),
          8.0f32.to_bits(), paint],
    ).unwrap();
    let img = vm.bitmap_image(bitmap).unwrap();
    assert!((px(&img, 1, 4) & 0xff) < 40, "shader Java inicio: {:08x}", px(&img, 1, 4));
    assert!((px(&img, 38, 4) & 0xff) > 215, "shader Java fin");

    // measureText / breakText real.
    vm.call_instance(
        paint, "setTextSize", "(F)V", &[paint, 20.0f32.to_bits()],
    ).unwrap();
    let text = vm.alloc_string("mmmm");
    let narrow = vm.alloc_string("iiii");
    let wide = match vm.call_instance(
        paint, "measureText", "(Ljava/lang/String;)F", &[paint, text],
    ).unwrap() {
        Outcome::ReturnInt(bits) => f32::from_bits(bits as u32),
        other => panic!("measureText: {other:?}"),
    };
    let slim = match vm.call_instance(
        paint, "measureText", "(Ljava/lang/String;)F", &[paint, narrow],
    ).unwrap() {
        Outcome::ReturnInt(bits) => f32::from_bits(bits as u32),
        other => panic!("measureText: {other:?}"),
    };
    assert!(wide > slim * 1.8, "measureText Java: {wide} vs {slim}");
    let widths = vm.alloc_array("[F", 1).unwrap();
    let hello = vm.alloc_string("hello world");
    match vm.call_instance(
        paint, "breakText", "(Ljava/lang/String;ZF[F)I",
        &[paint, hello, 1, 40.0f32.to_bits(), widths],
    ).unwrap() {
        Outcome::ReturnInt(n) => assert!(n >= 3 && n < 11, "breakText Java {n}"),
        other => panic!("breakText: {other:?}"),
    }
}

#[test]
fn java_bitmap_factory_options_sample_density_bounds() {
    use asteroid_vm::gui::Framebuffer;
    use asteroid_vm::{Outcome, Vm};
    let mut vm = Vm::empty();
    // 40x40 red PNG bytes.
    let fb = Framebuffer::new(40, 40, 0xffff_0000);
    let png = fb.to_png();
    let arr = vm.alloc_array("[B", png.len()).unwrap();
    for (i, b) in png.iter().enumerate() {
        vm.array_set_at(arr, i, *b as u64).unwrap();
    }
    let options = vm.alloc_object("Landroid/graphics/BitmapFactory$Options;").unwrap();
    vm.call_instance(options, "<init>", "()V", &[options]).unwrap();
    let set_field = |vm: &mut Vm, name: &str, ty: &str, value: u32| {
        vm.set_field(options, &asteroid_dex::FieldRef {
            class_type: "Landroid/graphics/BitmapFactory$Options;".into(),
            field_type: ty.into(),
            name: name.into(),
        }, value).unwrap();
    };
    // inSampleSize=2, density 320 -> 160: 40 -> 20 -> 10 px.
    set_field(&mut vm, "inSampleSize", "I", 2);
    set_field(&mut vm, "inDensity", "I", 320);
    set_field(&mut vm, "inTargetDensity", "I", 160);
    let dummy = vm.alloc_object("Landroid/graphics/BitmapFactory;").unwrap();
    let bitmap = match vm.call_instance(
        dummy, "decodeByteArray",
        "([BIILandroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;",
        &[arr, 0, png.len() as u32, options],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("decodeByteArray: {other:?}"),
    };
    assert_ne!(bitmap, 0);
    let img = vm.bitmap_image(bitmap).unwrap();
    assert_eq!((img.width, img.height), (10, 10), "sample+density");
    match vm.call_instance(bitmap, "getDensity", "()I", &[bitmap]).unwrap() {
        Outcome::ReturnInt(d) => assert_eq!(d, 160),
        other => panic!("getDensity: {other:?}"),
    }
    // inJustDecodeBounds: null bitmap, out dims = original.
    set_field(&mut vm, "inJustDecodeBounds", "Z", 1);
    set_field(&mut vm, "inSampleSize", "I", 1);
    set_field(&mut vm, "inDensity", "I", 0);
    set_field(&mut vm, "inTargetDensity", "I", 0);
    match vm.call_instance(
        dummy, "decodeByteArray",
        "([BIILandroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;",
        &[arr, 0, png.len() as u32, options],
    ).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(h, 0, "justDecodeBounds debe dar null"),
        other => panic!("decodeByteArray bounds: {other:?}"),
    }
}

#[test]
fn view_animation_transform_applies_in_render() {
    use asteroid_vm::gui::{layout, render, ViewNode, MATCH_PARENT};
    let mut root = ViewNode::new("Landroid/widget/LinearLayout;");
    root.layout_width = MATCH_PARENT;
    root.layout_height = MATCH_PARENT;
    let mut child = ViewNode::new("Landroid/widget/TextView;");
    child.text = "Hola".into();
    child.background = Some(0xffff_0000);
    child.layout_width = 100;
    child.layout_height = 40;
    // Alpha 50% + translate x+50: red box moves and blends.
    child.anim_alpha = 0.5;
    child.anim_dx = 50.0;
    root.children = vec![child];
    layout(&mut root, 0, 0, 320, 480);
    let fb = render(&mut root, 320, 480, "", None);
    let at = |x: usize, y: usize| fb.pixels[y * 320 + x];
    // Original position (title bar offset aside) no longer solid red.
    let moved = (0..480).flat_map(|y| (55..145).map(move |x| (x, y)))
        .map(|(x, y)| at(x, y))
        .filter(|p| ((p >> 16) & 0xff) > 100 && ((p >> 8) & 0xff) < 80 && (p & 0xff) < 80)
        .count();
    assert!(moved > 500, "animacion alpha+translate no aplicada: {moved} bounds={:?} sample={:08x}", root.children[0].bounds, at(100, 60));
}

#[test]
fn java_animation_transformation_and_interpolator() {
    use asteroid_vm::{Outcome, Vm};
    let mut vm = Vm::empty();
    // AlphaAnimation(0, 1), duration 1000, start at t=0:
    // getTransformation(250) must report alpha ~= 0.25.
    let anim = vm.alloc_object("Landroid/view/animation/AlphaAnimation;").unwrap();
    vm.call_instance(
        anim, "<init>", "(FF)V",
        &[anim, 0.0f32.to_bits(), 1.0f32.to_bits()],
    ).unwrap();
    vm.call_instance(anim, "setDuration", "(J)V", &[anim, 1000]).unwrap();
    vm.call_instance(anim, "setStartTime", "(J)V", &[anim, 0]).unwrap();
    let trans = vm.alloc_object("Landroid/view/animation/Transformation;").unwrap();
    vm.call_instance(trans, "<init>", "()V", &[trans]).unwrap();
    match vm.call_instance(
        anim, "getTransformation",
        "(JLandroid/view/animation/Transformation;)Z",
        &[anim, 250, trans],
    ).unwrap() {
        Outcome::ReturnInt(running) => assert_eq!(running, 1),
        other => panic!("getTransformation: {other:?}"),
    }
    match vm.call_instance(trans, "getAlpha", "()F", &[trans]).unwrap() {
        Outcome::ReturnInt(bits) => {
            let alpha = f32::from_bits(bits as u32);
            assert!((alpha - 0.25).abs() < 0.01, "alpha animada {alpha}");
        }
        other => panic!("getAlpha: {other:?}"),
    }
    // AccelerateInterpolator: x^2 easing.
    let interp = vm.alloc_object(
        "Landroid/view/animation/AccelerateInterpolator;",
    ).unwrap();
    vm.call_instance(interp, "<init>", "()V", &[interp]).unwrap();
    match vm.call_instance(
        interp, "getInterpolation", "(F)F", &[interp, 0.5f32.to_bits()],
    ).unwrap() {
        Outcome::ReturnInt(bits) => {
            let y = f32::from_bits(bits as u32);
            assert!((y - 0.25).abs() < 0.01, "accelerate(0.5)={y}");
        }
        other => panic!("getInterpolation: {other:?}"),
    }
    // TranslateAnimation matrix carries the offset.
    let translate = vm.alloc_object(
        "Landroid/view/animation/TranslateAnimation;",
    ).unwrap();
    vm.call_instance(
        translate, "<init>", "(FFFF)V",
        &[translate, 0.0f32.to_bits(), 100.0f32.to_bits(),
          0.0f32.to_bits(), 50.0f32.to_bits()],
    ).unwrap();
    vm.call_instance(translate, "setDuration", "(J)V", &[translate, 1000]).unwrap();
    vm.call_instance(translate, "setStartTime", "(J)V", &[translate, 0]).unwrap();
    vm.call_instance(
        translate, "getTransformation",
        "(JLandroid/view/animation/Transformation;)Z",
        &[translate, 500, trans],
    ).unwrap();
    let matrix = match vm.call_instance(
        trans, "getMatrix", "()Landroid/graphics/Matrix;", &[trans],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("getMatrix: {other:?}"),
    };
    let values = vm.alloc_array("[F", 9).unwrap();
    vm.call_instance(matrix, "getValues", "([F)V", &[matrix, values]).unwrap();
    let tx = f32::from_bits(vm.array_get_at(values, 2).unwrap() as u32);
    let ty = f32::from_bits(vm.array_get_at(values, 5).unwrap() as u32);
    assert!((tx - 50.0).abs() < 0.5 && (ty - 25.0).abs() < 0.5,
            "translate mitad: ({tx},{ty})");
}

#[test]
fn java_surface_holder_lock_unlock_and_glsurfaceview() {
    use asteroid_vm::{Outcome, Vm};
    let mut vm = Vm::empty();
    let view = vm.alloc_object("Landroid/view/SurfaceView;").unwrap();
    let holder = match vm.call_instance(
        view, "getHolder", "()Landroid/view/SurfaceHolder;", &[view],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("getHolder: {other:?}"),
    };
    assert_ne!(holder, 0);
    vm.call_instance(holder, "setFixedSize", "(II)V", &[holder, 64, 48]).unwrap();
    let canvas = match vm.call_instance(
        holder, "lockCanvas", "()Landroid/graphics/Canvas;", &[holder],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("lockCanvas: {other:?}"),
    };
    match vm.call_instance(canvas, "getWidth", "()I", &[canvas]).unwrap() {
        Outcome::ReturnInt(w) => assert_eq!(w, 64, "surface fixed size"),
        other => panic!("getWidth: {other:?}"),
    }
    vm.call_instance(canvas, "drawColor", "(I)V", &[canvas, 0xffff_0000]).unwrap();
    vm.call_instance(
        holder, "unlockCanvasAndPost", "(Landroid/graphics/Canvas;)V",
        &[holder, canvas],
    ).unwrap();
    let surface = match vm.call_instance(
        holder, "getSurface", "()Landroid/view/Surface;", &[holder],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("getSurface: {other:?}"),
    };
    match vm.call_instance(surface, "isValid", "()Z", &[surface]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(v, 1, "surface valida tras lock"),
        other => panic!("isValid: {other:?}"),
    }
    // GLSurfaceView: renderer stored, render mode round-trips,
    // backend selection waits for a surface with measured dimensions.
    let gl_view = vm.alloc_object("Landroid/opengl/GLSurfaceView;").unwrap();
    let renderer = vm.alloc_object(
        "Landroid/opengl/GLSurfaceView$Renderer;",
    ).unwrap();
    vm.call_instance(
        gl_view, "setRenderer",
        "(Landroid/opengl/GLSurfaceView$Renderer;)V",
        &[gl_view, renderer],
    ).unwrap();
    vm.call_instance(gl_view, "setRenderMode", "(I)V", &[gl_view, 0]).unwrap();
    match vm.call_instance(gl_view, "getRenderMode", "()I", &[gl_view]).unwrap() {
        Outcome::ReturnInt(mode) => assert_eq!(mode, 0),
        other => panic!("getRenderMode: {other:?}"),
    }
    vm.call_instance(gl_view, "requestRender", "()V", &[gl_view]).unwrap();
    assert!(
        vm.framework_log().iter().any(|l| l.contains("GLSurfaceView.setRenderer")),
        "GLSurfaceView debe registrar el renderer: {:?}",
        vm.framework_log()
    );
}

#[test]
fn text_view_paint_carries_view_text_size_and_color() {
    // Regression: Calculator ColorButton.onDraw draws through
    // getPaint(); the paint was a bare alloc with Paint defaults
    // (black, 12px) because setTextSize wrote onto the view object
    // and getPaint never seeded from the view, so digits rendered
    // as a dark miniature inside the real glyph.
    use asteroid_vm::{Outcome, Vm};
    let mut vm = Vm::empty();
    let button = vm.alloc_object("Landroid/widget/Button;").unwrap();
    // COMPLEX_UNIT_PX = 0, as adjustFontSize-style callers use.
    vm.call_instance(
        button, "setTextSize", "(IF)V",
        &[button, 0, 32.0f32.to_bits()],
    ).unwrap();
    vm.call_instance(
        button, "setTextColor", "(I)V", &[button, 0xffff_0000],
    ).unwrap();
    match vm.call_instance(button, "getTextSize", "()F", &[button]).unwrap() {
        Outcome::ReturnInt(bits) => {
            assert_eq!(f32::from_bits(bits as u32), 32.0, "getTextSize vista")
        }
        other => panic!("getTextSize: {other:?}"),
    }
    let paint = match vm.call_instance(
        button, "getPaint", "()Landroid/text/TextPaint;", &[button],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("getPaint: {other:?}"),
    };
    assert_ne!(paint, 0);
    // Same paint every call, like TextView.mTextPaint.
    match vm.call_instance(
        button, "getPaint", "()Landroid/text/TextPaint;", &[button],
    ).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(h, paint, "getPaint estable"),
        other => panic!("getPaint 2: {other:?}"),
    }
    match vm.call_instance(paint, "getTextSize", "()F", &[paint]).unwrap() {
        Outcome::ReturnInt(bits) => {
            assert_eq!(f32::from_bits(bits as u32), 32.0, "paint textSize")
        }
        other => panic!("paint getTextSize: {other:?}"),
    }
    match vm.call_instance(paint, "getColor", "()I", &[paint]).unwrap() {
        Outcome::ReturnInt(c) => assert_eq!(c as u32, 0xffff_0000, "paint color"),
        other => panic!("paint getColor: {other:?}"),
    }
    // measureText through the view paint uses the view size.
    let text = vm.alloc_string("8888");
    let wide = match vm.call_instance(
        paint, "measureText", "(Ljava/lang/String;)F", &[paint, text],
    ).unwrap() {
        Outcome::ReturnInt(bits) => f32::from_bits(bits as u32),
        other => panic!("measureText: {other:?}"),
    };
    assert!(wide > 40.0, "measureText a 32px debe ser ancho: {wide}");
}

#[test]
fn blend_onto_transparent_keeps_rgb_and_alpha() {
    // AA text drawn into a transparent Canvas bitmap kept its
    // coverage alpha; mixing with transparent black and forcing
    // opaque alpha produced dark fringes when composited.
    use asteroid_vm::gui::Framebuffer;
    let mut layer = Framebuffer::new(4, 4, 0);
    layer.blend_pixel(1, 1, 0x80ff_ffff);
    assert_eq!(layer.pixels[5], 0x80ff_ffff);
    // Over an opaque dst it stays plain SrcOver.
    let mut fb = Framebuffer::new(4, 4, 0xff00_0000);
    fb.blend_pixel(1, 1, 0x80ff_ffff);
    let p = fb.pixels[5];
    assert_eq!(p >> 24, 0xff);
    assert!((0x7e..=0x82).contains(&((p >> 16) & 0xff)), "gris SrcOver: {p:08x}");
}

#[test]
fn custom_on_draw_view_text_not_drawn_by_tree() {
    // A TextView/Button subclass overriding onDraw paints its own
    // text; the tree renderer drawing the node text too doubled
    // the glyph, offset.
    use asteroid_vm::gui::{layout, render, ViewNode, MATCH_PARENT};
    let bright = |custom: bool| {
        let mut root = ViewNode::new("Landroid/widget/LinearLayout;");
        root.layout_width = MATCH_PARENT;
        root.layout_height = MATCH_PARENT;
        let mut child = ViewNode::new("Lcom/example/ColorButton;");
        child.text = "8".into();
        child.text_size_sp = 32.0;
        child.text_color = Some(0xffff_ffff);
        child.background = Some(0xff33_3333);
        child.layout_width = 80;
        child.layout_height = 73;
        child.custom_on_draw = custom;
        root.children = vec![child];
        layout(&mut root, 0, 0, 320, 480);
        let fb = render(&mut root, 320, 480, "", None);
        fb.pixels.iter().copied()
            .filter(|p| ((p >> 16) & 0xff) > 200 && ((p >> 8) & 0xff) > 200)
            .count()
    };
    assert!(bright(false) > 50, "sin onDraw propio el arbol dibuja el texto");
    assert_eq!(bright(true), 0, "con onDraw propio el arbol no duplica el texto");
}

#[test]
fn density_two_scales_status_bar_dialog_and_text() {
    // v13 M11: 720x1560 @ density 2.0 (360x780dp). GUI-hardcoded
    // geometry is dp/sp and must double; host density 1 unchanged.
    use asteroid_vm::gui::{
        dialog_rect, dp, measure_text, render_system, set_density, shade_hit, sp,
        status_bar_h, DialogItem, ShadeHit, ViewNode, MATCH_PARENT,
    };
    set_density(1.0);
    assert_eq!(status_bar_h(), 28);
    assert_eq!(dp(48.0), 48);
    let w1 = measure_text("Music", sp(14.0), false);

    set_density(2.0);
    assert_eq!(status_bar_h(), 56, "SystemUI 17: 28dp = 56px en M11");
    assert_eq!(dp(48.0), 96, "icono 48dp = 96px");
    assert_eq!(sp(14.0), 28.0);
    let w2 = measure_text("Music", sp(14.0), false);
    assert!(w2 > w1 * 3 / 2, "texto sp escala: {w1} -> {w2}");
    let dialog = DialogItem { title: "Hola".into(), ..Default::default() };
    let (_, _, dw, _) = dialog_rect(720, 1560, &dialog);
    assert_eq!(dw, 560, "diálogo 280dp = 560px");
    // Shade hit-testing in native px: header 70+60, first row after.
    assert_eq!(shade_hit(360, 25, 720, 1), None, "dentro de la barra");
    let r0 = asteroid_vm::gui::shade_layout(720, 1).rows[0];
    assert_eq!(shade_hit(360, r0.1 + 10, 720, 1), Some(ShadeHit::Row(0)), "primera notificación bajo las baldosas QS");

    // Full native frame: status bar occupies top 56px, content below.
    let mut root = ViewNode::new("Landroid/widget/LinearLayout;");
    root.layout_width = MATCH_PARENT;
    root.layout_height = MATCH_PARENT;
    root.background = Some(0xff10_2030);
    let fb = render_system(&mut root, 720, 1560, "", None, true, &[], false);
    assert_eq!((fb.width, fb.height), (720, 1560));
    assert_eq!(root.bounds.1, 56, "contenido bajo la barra de 56px");
    assert_eq!(root.bounds.3, 1560 - 56);
    set_density(1.0);
}

#[test]
fn nav_bar_white_black_buttons_content_above_and_clicks() {
    // v15/v26 M11: white navigation bar 64dp = 128px at density 2,
    // black back/home/recents, app content laid out above it.
    use asteroid_vm::gui::{
        nav_bar_h, nav_hit, recents_hit, render_system_full, set_density, NavButton,
        RecentItem, RecentsHit, StatusBarState, ViewNode, MATCH_PARENT,
    };
    set_density(2.0);
    assert_eq!(nav_bar_h(), 96, "AOSP navigation_bar_height 48dp");
    assert_eq!(nav_hit(120, 1512, 720, 1560), Some(NavButton::Back));
    assert_eq!(nav_hit(360, 1512, 720, 1560), Some(NavButton::Home));
    assert_eq!(nav_hit(600, 1512, 720, 1560), Some(NavButton::Menu));
    assert_eq!(nav_hit(360, 1431, 720, 1560), None, "encima de la barra no es barra");

    let mut root = ViewNode::new("Landroid/widget/LinearLayout;");
    root.layout_width = MATCH_PARENT;
    root.layout_height = MATCH_PARENT;
    root.background = Some(0xff10_2030);
    let fb = render_system_full(
        &mut root, 720, 1560, "", None, true, &[], false,
        &StatusBarState::default(), true, None,
    );
    // Content: below status bar (56), above nav bar (1560-96).
    assert_eq!(root.bounds.1, 56);
    assert_eq!(root.bounds.1 + root.bounds.3, 1560 - 96, "la barra no tapa la app");
    // Android 17 bar: content colour behind, light AOSP glyphs on a
    // dark app (back, home, menu) in each third.
    let px = |x: usize, y: usize| fb.pixels[y * fb.width + x];
    assert_eq!(px(10, 1550), 0xff10_2030, "barra del color de la app");
    assert_eq!(px(710, 1550), 0xff10_2030, "barra del color de la app");
    for (name, x0, x1) in [("atrás", 0usize, 240usize), ("inicio", 240, 480), ("menú", 480, 720)] {
        let light = (1464..1560)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|(x, y)| {
                let p = px(*x, *y);
                (p >> 16) & 0xff > 200 && (p >> 8) & 0xff > 200 && p & 0xff > 200
            })
            .count();
        assert!(light > 80, "icono claro de {name}: solo {light} píxeles");
    }

    // Recents panel geometry: rows above the bar, dim area closes.
    let items = vec![
        RecentItem { label: "Calculator".into(), detail: "com.android.calculator2".into(), icon: None, foreground: true },
        RecentItem { label: "Music".into(), detail: "com.android.music".into(), icon: None, foreground: false },
    ];
    let panel_top = 1560 - 96 - asteroid_vm::gui::recents_panel_h(2, 1560);
    assert_eq!(recents_hit(360, panel_top + 88 + 10, 720, 1560, 2), Some(RecentsHit::Row(0)));
    assert_eq!(recents_hit(360, panel_top + 88 + 128 + 10, 720, 1560, 2), Some(RecentsHit::Row(1)));
    assert_eq!(recents_hit(360, 200, 720, 1560, 2), Some(RecentsHit::Close));
    assert_eq!(recents_hit(600, 1512, 720, 1560, 2), None, "la barra manda sobre el panel");
    let mut root2 = ViewNode::new("Landroid/widget/LinearLayout;");
    root2.layout_width = MATCH_PARENT;
    root2.layout_height = MATCH_PARENT;
    let fb2 = render_system_full(
        &mut root2, 720, 1560, "", None, true, &[], false,
        &StatusBarState::default(), true, Some(&items),
    );
    assert_eq!(fb2.pixels[1550 * 720 + 10], fb2.pixels[1463 * 720 + 10], "barra visible con recientes abierto");

    // VM: the right button is the MENU key; recents open with a
    // long press on Home (no home action on release); back closes.
    let mut vm = asteroid_vm::Vm::empty();
    vm.set_display(720, 1560, 2.0);
    vm.set_status_bar(true);
    vm.set_nav_bar(true);
    assert!(vm.recent_items().is_empty());
    let what = vm.click_at(600, 1512).unwrap().unwrap();
    assert!(what.contains("menú"), "{what}");
    assert!(!vm.recents_open());
    assert!(vm.nav_touch_down(360, 1512));
    assert!(vm.nav_touch_poll().is_none(), "aún no es pulsación larga");
    std::thread::sleep(std::time::Duration::from_millis(550));
    let what = vm.nav_touch_poll().expect("inicio mantenido");
    assert!(what.contains("recientes"), "{what}");
    assert!(vm.recents_open());
    let what = vm.nav_touch_up().unwrap().unwrap();
    assert!(what.contains("soltado"), "{what}");
    assert!(vm.recents_open(), "soltar no ejecuta inicio");
    assert!(!vm.nav_touch_down(360, 1400), "fuera de la barra");
    let what = vm.click_at(120, 1512).unwrap().unwrap();
    assert!(what.contains("recientes cerrado"), "{what}");
    assert!(!vm.recents_open());
    let what = vm.click_at(360, 1512).unwrap().unwrap();
    assert!(what.contains("home"), "{what}");
    set_density(1.0);
}

#[test]
fn expandable_subclass_rows_keep_item_click() {
    // ES NaviListView extends ExpandableListView: the VM marks it
    // adapter_view from the superclass chain, so its rows must
    // route onItemClick like a plain ListView row.
    use asteroid_vm::gui::hit_test_full;
    let mut list = node("Lcom/estrongs/android/ui/view/NaviListView;");
    list.handle = 40;
    list.adapter_view = true;
    list.expandable_list = true;
    list.layout_width = MATCH_PARENT;
    list.layout_height = MATCH_PARENT;
    list.on_item_click_listener = 88;
    let mut row = node("Landroid/widget/TextView;");
    row.handle = 41;
    row.item_position = 0;
    row.group_position = 0;
    row.text = "Local".into();
    row.layout_width = MATCH_PARENT;
    row.layout_height = WRAP_CONTENT;
    row.padding = [8, 12, 8, 12];
    list.children.push(row);
    layout(&mut list, 0, 25, 320, 455);
    let (x, y, w, h) = list.children[0].bounds;
    let hit = hit_test_full(&list, x + w / 2, y + h / 2).expect("fila");
    assert_eq!(hit.list, 40);
    assert_eq!(hit.item_position, 0);
    assert_eq!(hit.group_position, 0);
    assert_eq!(hit.on_item_click_listener, 88);
}

#[test]
fn closed_drawer_rows_do_not_intercept_clicks() {
    use asteroid_vm::gui::hit_test_full;
    let mut root = node("Lcom/estrongs/android/pop/esclasses/ESDrawerLayout;");
    root.handle = 50;
    root.layout_width = MATCH_PARENT;
    root.layout_height = MATCH_PARENT;
    // Content first, drawer second (drawn on top when open).
    let mut content = node("Landroid/widget/LinearLayout;");
    content.handle = 51;
    content.layout_width = MATCH_PARENT;
    content.layout_height = MATCH_PARENT;
    let mut category = node("Landroid/widget/LinearLayout;");
    category.handle = 52;
    category.clickable = true;
    category.on_click_listener = 60;
    category.layout_width = 160;
    category.layout_height = 160;
    content.children.push(category);
    let mut drawer = node("Lcom/estrongs/android/pop/esclasses/ESDrawerFrameLayout;");
    drawer.handle = 53;
    drawer.layout_gravity = 0x800003u32 as i32; // start
    drawer.layout_width = MATCH_PARENT;
    drawer.layout_height = MATCH_PARENT;
    let mut list = node("Lcom/estrongs/android/ui/view/NaviListView;");
    list.handle = 54;
    list.adapter_view = true;
    list.expandable_list = true;
    list.layout_width = MATCH_PARENT;
    list.layout_height = MATCH_PARENT;
    let mut row = node("Landroid/widget/TextView;");
    row.handle = 55;
    row.item_position = 0;
    row.group_position = 0;
    row.text = "Local".into();
    row.layout_width = MATCH_PARENT;
    row.layout_height = WRAP_CONTENT;
    row.padding = [8, 12, 8, 12];
    list.children.push(row);
    drawer.children.push(list);
    root.children = vec![content, drawer];
    layout(&mut root, 0, 0, 720, 1200);
    let hit = hit_test_full(&root, 80, 80).expect("categoria");
    assert_eq!(hit.view, 52);
    assert_eq!(hit.on_click_listener, 60);
}

#[test]
fn workspace_scroll_shows_current_screen_widget_and_icons() {
    // Launcher2 pager coordinates: screen i at x=i*width and
    // scrollTo(current*width) brings it on canvas. Applying a
    // centring offset in layout as well pushed the whole current
    // screen (favourites + clock widget) off-canvas.
    let mut workspace = node("Lcom/android/launcher2/Workspace;");
    workspace.layout_width = MATCH_PARENT;
    workspace.layout_height = MATCH_PARENT;
    workspace.scroll_x = 2 * 720;
    for screen in 0..5 {
        let mut cell = node("Lcom/android/launcher2/CellLayout;");
        cell.layout_width = MATCH_PARENT;
        cell.layout_height = MATCH_PARENT;
        if screen == 2 {
            let mut clock = node("Landroid/widget/AnalogClock;");
            clock.cell_x = 0;
            clock.cell_y = 0;
            clock.cell_span_x = 2;
            clock.cell_span_y = 2;
            cell.children.push(clock);
            let mut icon = node("Lcom/android/launcher2/BubbleTextView;");
            icon.text = "Music".into();
            icon.text_color = Some(0xffff_ffff);
            icon.cell_x = 0;
            icon.cell_y = 2;
            cell.children.push(icon);
        }
        workspace.children.push(cell);
    }
    let fb = render(&mut workspace, 720, 1560, "", None);
    // AnalogClock face (white) visible in the top-left cells.
    let white = fb.pixels.iter().filter(|p| **p == 0xffff_ffff).count();
    assert!(white > 1000, "clock face white pixels {white}");
}

#[test]
fn scrollview_content_taller_than_viewport_can_scroll() {
    // Settings (PreferenceActivity) is a ScrollView wrapping a
    // vertical list taller than the screen. The child must be
    // measured at full content height (Android UNSPECIFIED), or
    // content_height == viewport and max scroll is 0: on the
    // M11 Settings could not be scrolled at all (v23).
    let mut root = node("Landroid/widget/ScrollView;");
    root.layout_width = MATCH_PARENT;
    root.layout_height = MATCH_PARENT;
    let mut list = node("Landroid/widget/LinearLayout;");
    list.orientation_vertical = true;
    list.layout_width = MATCH_PARENT;
    list.layout_height = WRAP_CONTENT;
    for i in 0..15 {
        let mut row = node("Landroid/widget/TextView;");
        row.text = format!("Preference {i}");
        row.layout_width = MATCH_PARENT;
        row.layout_height = 128;
        list.children.push(row);
    }
    root.children = vec![list];
    layout(&mut root, 0, 100, 720, 1364);
    assert_eq!(root.content_height, 15 * 128);
    assert!(root.content_height > root.bounds.3, "overflow must exist");
    // Scrolled to the end, the last row sits inside the viewport.
    root.scroll_offset = root.content_height - root.bounds.3;
    layout(&mut root, 0, 100, 720, 1364);
    let last = root.children[0].children.last().unwrap();
    assert!(last.bounds.1 + last.bounds.3 <= 100 + 1364);
    assert!(last.bounds.1 >= 100);
}

#[test]
fn gallery_centers_selection_and_preserves_item_spacing() {
    let mut gallery = node("Landroid/widget/Gallery;");
    gallery.gallery_position = 1;
    gallery.gallery_spacing = 12;
    for (position, width) in [40, 60, 80].into_iter().enumerate() {
        let mut item = node("Landroid/widget/ImageView;");
        item.item_position = position as i32;
        item.layout_width = width;
        item.layout_height = 40;
        gallery.children.push(item);
    }
    layout(&mut gallery, 10, 20, 300, 80);
    assert_eq!(gallery.children[0].bounds, (78, 40, 40, 40));
    assert_eq!(gallery.children[1].bounds, (130, 40, 60, 40));
    assert_eq!(gallery.children[2].bounds, (202, 40, 80, 40));
}

#[test]
fn gallery_drag_uses_child_centers_and_stays_within_bounds() {
    let mut gallery = node("Landroid/widget/Gallery;");
    gallery.handle = 42;
    gallery.gallery_position = 1;
    gallery.gallery_spacing = 12;
    for position in 0..3 {
        let mut item = node("Landroid/widget/ImageView;");
        item.item_position = position;
        item.layout_width = 60;
        item.layout_height = 40;
        gallery.children.push(item);
    }
    layout(&mut gallery, 10, 20, 300, 80);
    assert_eq!(gallery.gallery_target(160, 60, -72), Some((42, 2)));
    assert_eq!(gallery.gallery_target(160, 60, 72), Some((42, 0)));
    assert_eq!(gallery.gallery_target(160, 60, 20), Some((42, 1)));
    assert_eq!(gallery.gallery_target(160, 60, -500), Some((42, 2)));
    assert_eq!(gallery.gallery_target(160, 10, -72), None);
}

#[test]
fn translated_bitmap_matches_general_raster_with_alpha_and_bounds() {
    let mut tile = GuiImage::new(4, 3, 0xffab_cdef);
    tile.pixels[4..8].copy_from_slice(&[0x0011_2233, 0x7fbb_aaaa, 0x01ff_ffff, 0xfe11_1122]);
    let direct = Canvas2D::new();
    // An explicit full-surface clip forces the general raster path.
    let mut reference = Canvas2D::new();
    reference.clip_rect(0.0, 0.0, 5.0, 4.0, RegionOp::Intersect);
    for (x, y) in [(0., 0.), (-2., -1.), (3., 2.), (-7., 0.), (0., 4.)] {
        for paint in [PaintData::default(), paint(0xffff_ffff), paint(0x55ff_ffff)] {
            let mut actual = GuiImage::new(5, 4, 0x7733_5599);
            let mut expected = actual.clone();
            direct.draw_bitmap(&mut actual, &tile, x, y, &paint);
            reference.draw_bitmap(&mut expected, &tile, x, y, &paint);
            assert_eq!(actual.pixels, expected.pixels, "offset {x}, {y}");
        }
    }
}

#[test]
fn nine_patch_clipping_preserves_original_stretch_coordinates() {
    use asteroid_vm::gui::Framebuffer;
    let mut patch = GuiImage::new(5, 5, 0);
    patch.nine_patch = true;
    patch.pixels[2] = 0xff00_0000;
    patch.pixels[10] = 0xff00_0000;
    for y in 1..4 {
        for x in 1..4 {
            patch.pixels[y * 5 + x] = 0xff00_0000 | (5 * y + x) as u32;
        }
    }
    let mut full = Framebuffer::new(8, 7, 0);
    patch.blit(&mut full, (0, 0, 8, 7), 0, 0, 8, 7);
    let mut cropped = Framebuffer::new(7, 6, 0);
    patch.blit(&mut cropped, (1, 2, 5, 4), -2, -1, 8, 7);
    for y in 0..6 {
        for x in 0..7 {
            let expected = if (1..6).contains(&x) && y >= 2 {
                full.pixels[(y + 1) * 8 + x + 2]
            } else {
                0
            };
            assert_eq!(cropped.pixels[y * 7 + x], expected);
        }
    }
}

#[test]
fn scaled_icon_cache_tracks_mutated_pixels_at_same_address() {
    use asteroid_vm::gui::{draw_subtree, Framebuffer};
    let mut image = node("Landroid/widget/ImageView;");
    image.bounds = (0, 0, 48, 48);
    image.src_image = Some(GuiImage::new(32, 32, 0xff00_ff00));
    let mut frame = Framebuffer::new(48, 48, 0);
    for color in [0xff00_ff00, 0xff00_00ff, 0xff00_ff00] {
        image.src_image.as_mut().unwrap().pixels.fill(color);
        draw_subtree(&mut frame, &image);
        assert!(frame.pixels.iter().all(|&p| p == color));
    }
}

#[test]
fn cached_text_shadows_follow_position_radius_and_alpha() {
    use asteroid_vm::gui::{draw_subtree, Framebuffer, TextShadow};
    let mut label = node("Landroid/widget/TextView;");
    label.text = "ASTEROID".into();
    label.text_size_sp = 18.0;
    label.text_color = Some(0xffff_ffff);
    let mut paint_label = |x, radius, color| {
        label.bounds = (x, 0, 160, 50);
        label.text_shadow = Some(TextShadow { radius, dx: 1.0, dy: 2.0, color });
        let mut frame = Framebuffer::new(180, 50, 0xff77_7777);
        draw_subtree(&mut frame, &label);
        frame.pixels.chunks_exact(180).flat_map(|row| row[x as usize..x as usize+160].iter().copied()).collect::<Vec<_>>()
    };
    let initial = paint_label(0, 3.0, 0xff00_0000);
    assert_eq!(initial, paint_label(20, 3.0, 0xff00_0000));
    assert_ne!(initial, paint_label(20, 3.0, 0x6600_0000));
    assert_ne!(initial, paint_label(20, 1.0, 0xff00_0000));
    assert_eq!(initial, paint_label(0, 3.0, 0xff00_0000));
}
