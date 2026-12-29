//! Demo de escritorio de Liquid Glass (hecha por Muse): mucho texto
//! Lorem ipsum llenando la pantalla y una gota de cristal encima.
//! Uso: cargo run --release -p asteroid-liquid-glass --example demo -- [salida.png]

use ab_glyph::{point, Font, FontRef, GlyphId, PxScale, ScaleFont};
use asteroid_liquid_glass::{GlassContainer, GlassElement, Quality};
use std::time::Instant;

const W: usize = 720;
const H: usize = 1280;

fn draw_text(surface: &mut [u32], font: &FontRef, text: &str, x: f32, baseline: f32, size: f32, color: u32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    let mut cx = x;
    let mut prev: Option<GlyphId> = None;
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(p) = prev {
            cx += scaled.kern(p, id);
        }
        let advance = scaled.h_advance(id);
        let positioned = id.with_scale_and_position(PxScale::from(size), point(cx, baseline));
        if let Some(outlined) = font.outline_glyph(positioned) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                let (px, py) = (bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32);
                if px < 0 || py < 0 || px >= W as i32 || py >= H as i32 {
                    return;
                }
                let i = py as usize * W + px as usize;
                let a = coverage.clamp(0.0, 1.0);
                let mix = |d: u32, s: u32| (d as f32 * (1.0 - a) + s as f32 * a + 0.5) as u32;
                let dst = surface[i];
                surface[i] = 0xff00_0000
                    | mix(dst >> 16 & 255, color >> 16 & 255) << 16
                    | mix(dst >> 8 & 255, color >> 8 & 255) << 8
                    | mix(dst & 255, color & 255);
            });
        }
        prev = Some(id);
        cx += advance;
    }
    cx - x
}

fn text_width(font: &FontRef, text: &str, size: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    let mut width = 0.0;
    let mut prev: Option<GlyphId> = None;
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(p) = prev {
            width += scaled.kern(p, id);
        }
        width += scaled.h_advance(id);
        prev = Some(id);
    }
    width
}

fn background(font: &FontRef, bold: &FontRef) -> Vec<u32> {
    let mut surface = vec![0xfff7_f7f5; W * H];
    draw_text(&mut surface, bold, "Lorem ipsum", 44.0, 84.0, 54.0, 0xff11_1111);
    draw_text(&mut surface, font, "Liquid Glass sobre texto", 46.0, 122.0, 27.0, 0xff55_5555);

    let paragraph = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, \
        sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. \
        Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris \
        nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in \
        reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla \
        pariatur. Excepteur sint occaecat cupidatat non proident, sunt in \
        culpa qui officia deserunt mollit anim id est laborum. Sed ut \
        perspiciatis unde omnis iste natus error sit voluptatem accusantium \
        doloremque laudantium, totam rem aperiam, eaque ipsa quae ab illo \
        inventore veritatis et quasi architecto beatae vitae dicta sunt \
        explicabo. Nemo enim ipsam voluptatem quia voluptas sit aspernatur \
        aut odit aut fugit, sed quia consequuntur magni dolores eos qui \
        ratione voluptatem sequi nesciunt.";
    let words: Vec<&str> = paragraph.split_whitespace().collect();
    let (size, line_h, margin) = (29.0f32, 40.0f32, 44.0f32);
    let max_w = W as f32 - margin * 2.0;
    let space = text_width(font, " ", size);
    let mut y = 176.0f32;
    let mut i = 0usize;
    // Texto hasta llenar la pantalla entera, también bajo la gota.
    while y < H as f32 - 70.0 {
        let mut line = String::new();
        let mut line_w = 0.0f32;
        while i < words.len() {
            let word_w = text_width(font, words[i], size);
            let extra = if line.is_empty() { word_w } else { space + word_w };
            if line_w + extra > max_w {
                break;
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(words[i]);
            line_w += extra;
            i = (i + 1) % words.len();
        }
        draw_text(&mut surface, font, &line, margin, y, size, 0xff1a_1a1a);
        y += line_h;
    }
    surface
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&(data.len() as u32).to_be_bytes());
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    let mut crc_data = kind.to_vec();
    crc_data.extend_from_slice(data);
    png.extend_from_slice(&crc32(&crc_data).to_be_bytes());
}

fn to_png(surface: &[u32]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((W * 4 + 1) * H);
    for y in 0..H {
        raw.push(0);
        for x in 0..W {
            let p = surface[y * W + x];
            raw.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
        }
    }
    // zlib con bloques almacenados (sin compresión): suficiente para demo.
    let mut zlib = vec![0x78, 0x01];
    for (i, block) in raw.chunks(65_535).enumerate() {
        let last = (i + 1) * 65_535 >= raw.len();
        zlib.push(if last { 1 } else { 0 });
        zlib.extend_from_slice(&(block.len() as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16 | a).to_be_bytes()));

    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(W as u32).to_be_bytes());
    ihdr.extend_from_slice(&(H as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "liquid-glass-demo.png".into());
    let font_data = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../vm/assets/fonts/Roboto-Regular.ttf"))
        .expect("fuente Roboto del repo");
    let bold_data = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../vm/assets/fonts/Roboto-Bold.ttf"))
        .expect("fuente Roboto Bold del repo");
    let font = FontRef::try_from_slice(&font_data).unwrap();
    let bold = FontRef::try_from_slice(&bold_data).unwrap();

    let bg = background(&font, &bold);
    let mut surface = bg.clone();
    let mut container = GlassContainer::new(Quality::Full);
    // La gota: cápsula grande centrada, como el material de Apple.
    let drop = GlassElement::capsule(70.0, 470.0, 580.0, 300.0);
    container.set_elements(vec![drop]);
    let stats = container.render(&mut surface, &bg, W, H, 1);
    draw_text(&mut surface, &font, "Demo hecha por Muse · Liquid Glass de Asteroid",
        44.0, H as f32 - 34.0, 24.0, 0xff33_3333);
    std::fs::write(&out, to_png(&surface)).unwrap();
    println!("captura: {out} {W}x{H}");
    println!("primer frame: backdrop {} bytes, {} píxeles tocados",
        stats.buffer_bytes, stats.pixels_touched);

    // Medición: gota moviéndose sobre fondo quieto (backdrop reutilizado)
    // y frame estático (debe saltarse entero).
    let frames = 120;
    let start = Instant::now();
    // Superficie ya compuesta por el sistema: se mide solo el cristal.
    let mut s = bg.clone();
    for f in 0..frames {
        container.set_elements(vec![GlassElement::capsule(
            70.0, 470.0 + (f as f32 * 0.5), 580.0, 300.0)]);
        container.render(&mut s, &bg, W, H, 1);
    }
    let moving = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    let start = Instant::now();
    for _ in 0..frames {
        container.render(&mut surface, &bg, W, H, 1);
    }
    let still = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!("gota en movimiento: {moving:.2} ms/frame (host, release, solo el cristal)");
    println!("frame sin cambios: {still:.3} ms/frame (saltado)");
    // Elemento típico de control (píldora de navegación) en movimiento.
    let start = Instant::now();
    for f in 0..frames {
        container.set_elements(vec![GlassElement::capsule(
            200.0 + f as f32, 1100.0, 320.0, 88.0)]);
        container.render(&mut s, &bg, W, H, 1);
    }
    let pill = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!("píldora 320x88 en movimiento: {pill:.2} ms/frame");
    println!("buffer compartido: {} bytes para {}x{}", stats.buffer_bytes, W, H);
    // Misma píldora con gaussiano ligero opt-in por encima (blur=2dp a
    // densidad 2 = 4 px), para declarar el coste del blur.
    let start = Instant::now();
    for f in 0..frames {
        let mut el = GlassElement::capsule(200.0 + f as f32, 1100.0, 320.0, 88.0);
        el.blur = 4.0;
        container.set_elements(vec![el]);
        container.render(&mut s, &bg, W, H, 1);
    }
    let pill_blur = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!("píldora 320x88 con blur ligero (4 px): {pill_blur:.2} ms/frame");
    // Camino del compositor de la VM (hito 2): superficie fresca con el
    // fondo ya dibujado por la app, cristal compuesto encima in-place.
    let start = Instant::now();
    let mut last = None;
    for _ in 0..frames {
        let mut fresh = bg.clone();
        container.set_elements(vec![drop]);
        last = Some(container.render_in_place(&mut fresh, W, H, 1));
    }
    let inplace = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    let last = last.unwrap();
    println!("gota in-place (compositor; incluye restaurar la superficie de prueba, que en la VM ya viene dibujada): {inplace:.2} ms/frame");
    println!("snapshot caja elemento: {} bytes; backdrop reusado: {}",
        last.scratch_bytes, !last.backdrop_rebuilt);
    // Dock de la pantalla de inicio (primera app del sistema):
    // 688x160 radio 56 con 4 huecos de icono, in-place como lo
    // compone la VM; cada frame se restaura solo la caja del dock.
    let mut dock = GlassElement::capsule(16.0, 1100.0, 688.0, 160.0);
    dock.radius = 56.0;
    dock.interactive = true;
    for i in 0..4 {
        dock.holes[i] = (108.0 + i as f32 * 168.0, 1180.0, 56.0);
    }
    dock.holes_n = 4;
    let start = Instant::now();
    let mut last = None;
    for _ in 0..frames {
        for y in 1100..1260 {
            s[y * W + 16..y * W + 704].copy_from_slice(&bg[y * W + 16..y * W + 704]);
        }
        container.set_elements(vec![dock]);
        last = Some(container.render_in_place(&mut s, W, H, 1));
    }
    let dock_ms = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!("dock inicio 688x160 con 4 huecos in-place: {dock_ms:.2} ms/frame; snapshot {} bytes",
        last.unwrap().scratch_bytes);
    for q in [Quality::Reduced, Quality::Fake] {
        let mut c = GlassContainer::new(q);
        let start = Instant::now();
        for _ in 0..frames {
            for y in 1100..1260 {
                s[y * W + 16..y * W + 704].copy_from_slice(&bg[y * W + 16..y * W + 704]);
            }
            c.set_elements(vec![dock]);
            c.render_in_place(&mut s, W, H, 1);
        }
        println!("dock inicio {q:?}: {:.2} ms/frame",
            start.elapsed().as_secs_f64() * 1000.0 / frames as f64);
    }
}
