//! Leer y grabar imágenes comprimidas para `BitmapFactory` y
//! `Bitmap.compress`: PNG y JPEG.
use super::*;
use crate::gui::GuiImage;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// Lo leído: la imagen, su tamaño en el archivo y su tipo.
pub(crate) struct Picture {
    pub image: GuiImage,
    pub size: (usize, usize),
    pub mime: &'static str,
}

/// `sample`: una de cada tantas filas y columnas, como `inSampleSize`.
/// Con `bounds`, solo el tamaño: la imagen viene vacía.
pub(crate) fn decode(bytes: &[u8], sample: usize, bounds: bool) -> Option<Picture> {
    let plain = |width, height, pixels| GuiImage { width, height, pixels, nine_patch: false, shape: None };
    if !bytes.starts_with(&[0xff, 0xd8]) {
        let img = crate::png::decode_png(bytes).ok()?;
        let size = (img.width, img.height);
        let image = plain(img.width, img.height, img.pixels);
        let image = if sample > 1 && !bounds { image.resized(size.0.div_ceil(sample), size.1.div_ceil(sample)) } else { image };
        return Some(Picture { image, size, mime: "image/png" });
    }
    let options = DecoderOptions::default().set_strict_mode(false).jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    d.decode_headers().ok()?;
    let size = d.dimensions()?;
    let mime = "image/jpeg";
    if bounds { return Some(Picture { image: plain(size.0, size.1, Vec::new()), size, mime }); }
    let rgb = d.decode().ok()?;
    if rgb.len() < size.0 * size.1 * 3 { return None; }
    Some(Picture { image: shrink(&rgb, size, sample.max(1)), size, mime })
}

/// De RGB a los píxeles de la pantalla; cada píxel es la media de su cuadro.
fn shrink(rgb: &[u8], (w, h): (usize, usize), n: usize) -> GuiImage {
    let (ow, oh) = (w.div_ceil(n), h.div_ceil(n));
    let mut pixels = Vec::with_capacity(ow * oh);
    if n == 1 {
        pixels.extend(rgb.chunks_exact(3).take(w * h).map(|p| 0xff00_0000 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32));
    } else {
        let mut sums = vec![[0u32; 4]; ow];
        for rows in rgb[..w * h * 3].chunks(w * 3 * n) {
            sums.fill([0; 4]);
            for row in rows.chunks_exact(w * 3) {
                for (cell, s) in row.chunks(n * 3).zip(&mut sums) {
                    for p in cell.chunks_exact(3) { for i in 0..3 { s[i] += p[i] as u32; } s[3] += 1; }
                }
            }
            pixels.extend(sums.iter().map(|s| 0xff00_0000 | (s[0] / s[3]) << 16 | (s[1] / s[3]) << 8 | s[2] / s[3]));
        }
    }
    GuiImage { width: ow, height: oh, pixels, nine_patch: false, shape: None }
}

pub(crate) fn encode_jpeg(img: &GuiImage, quality: i32) -> Option<Vec<u8>> {
    let (w, h) = (u16::try_from(img.width).ok()?, u16::try_from(img.height).ok()?);
    // Lo transparente sale negro, como en Android.
    let rgb: Vec<u8> = img.pixels.iter().flat_map(|p| {
        let a = p >> 24;
        [16, 8, 0].map(|s| ((p >> s & 0xff) * a / 255) as u8)
    }).collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality.clamp(1, 100) as u8).encode(&rgb, w, h, jpeg_encoder::ColorType::Rgb).ok()?;
    Some(out)
}

impl Vm {
    /// `Bitmap.compress` (0 JPEG, 1 PNG): escribe en cualquier flujo de salida.
    pub(crate) fn compress_bitmap(&mut self, bitmap: u32, format: i32, quality: i32, stream: u32) -> Result<bool, VmError> {
        let Some(img) = self.bitmaps.get(&bitmap).cloned() else { return Ok(false) };
        if stream == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        // Grabar una foto son segundos en un móvil: el resto sigue mientras.
        let bytes = self.blocking(move || match format {
            0 => encode_jpeg(&img, quality),
            1 => Some(gui::Framebuffer { width: img.width, height: img.height, pixels: img.pixels, rec: None }.to_png()),
            _ => None,
        });
        let Some(bytes) = bytes else {
            self.log_framework(format!("Bitmap.compress: formato {format} sin codificador, false"));
            return Ok(false);
        };
        let array = self.alloc_byte_array(&bytes);
        self.call_instance(stream, "write", "([BII)V", &[stream, array, 0, bytes.len() as u32])?;
        Ok(true)
    }

    /// Lo que queda por leer de un flujo.
    pub(crate) fn drain_stream(&mut self, stream: u32) -> Result<Vec<u8>, VmError> {
        if let Some(ObjectKind::InputStream { data, pos }) = self.object(stream).map(|o| &o.kind) { return Ok(data[(*pos).min(data.len())..].to_vec()); }
        let mut out = Vec::new();
        if stream == 0 { return Ok(out); }
        let buffer = self.alloc_byte_array(&[0; 65536]);
        while out.len() < 64 << 20 {
            let Outcome::ReturnInt(n @ 1..) = self.call_instance(stream, "read", "([BII)I", &[stream, buffer, 0, 65536])? else { break };
            let part = self.read_byte_array(buffer);
            out.extend_from_slice(&part[..(n as usize).min(part.len())]);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_jpeg_va_y_vuelve_y_se_reduce() {
        // Mitad roja, mitad azul.
        let (w, h) = (33, 20);
        let pixels = (0..w * h).map(|i| if i % w < 16 { 0xffff_0000 } else { 0xff00_00ff }).collect();
        let img = GuiImage { width: w, height: h, pixels, nine_patch: false, shape: None };
        let jpeg = encode_jpeg(&img, 95).unwrap();
        let near = |p: u32, want: u32| [16, 8, 0].iter().all(|s| (p >> s & 0xff).abs_diff(want >> s & 0xff) < 24);
        let full = decode(&jpeg, 1, false).unwrap();
        assert_eq!((full.size, full.image.pixels.len(), full.mime), ((w, h), w * h, "image/jpeg"));
        assert!(near(full.image.pixels[2 * w + 3], 0xff0000) && near(full.image.pixels[2 * w + 28], 0x0000ff));
        let small = decode(&jpeg, 4, false).unwrap();
        assert_eq!((small.image.width, small.image.height, small.image.pixels.len()), (9, 5, 45));
        assert!(near(small.image.pixels[0], 0xff0000) && near(small.image.pixels[8], 0x0000ff));
        let only = decode(&jpeg, 8, true).unwrap();
        assert_eq!((only.size, only.image.pixels.len()), ((w, h), 0));
        assert!(decode(&jpeg[..40], 1, false).is_none() && decode(b"nada", 1, false).is_none());
    }

    #[test]
    fn vaciar_la_capa_de_fuera_vacia_la_de_dentro() {
        let mut vm = Vm::empty();
        let mut make = |class: &str, sig: &str, inner: &[u32]| {
            let h = vm.alloc_object(class).unwrap();
            vm.call_instance(h, "<init>", sig, &[&[h], inner].concat()).unwrap();
            h
        };
        let last = make("Ljava/io/ByteArrayOutputStream;", "()V", &[]);
        let middle = make("Ljava/io/BufferedOutputStream;", "(Ljava/io/OutputStream;)V", &[last]);
        let top = make("Ljava/io/FilterOutputStream;", "(Ljava/io/OutputStream;)V", &[middle]);
        let data = vm.alloc_byte_array(b"foto");
        vm.call_instance(top, "write", "([BII)V", &[top, data, 0, 4]).unwrap();
        vm.call_instance(top, "flush", "()V", &[top]).unwrap();
        let Ok(Outcome::ReturnObject(got)) = vm.call_instance(last, "toByteArray", "()[B", &[last]) else { panic!() };
        assert_eq!(vm.read_byte_array(got), b"foto");
    }

    #[test]
    fn copiar_un_mapa_lleva_lo_que_tiene() {
        let mut vm = Vm::empty();
        let class = "Ljava/util/HashMap;";
        let a = vm.alloc_object(class).unwrap();
        vm.call_instance(a, "<init>", "()V", &[a]).unwrap();
        let (k, v) = (vm.alloc_string("k"), vm.alloc_string("v"));
        vm.call_instance(a, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[a, k, v]).unwrap();
        let b = vm.alloc_object(class).unwrap();
        vm.call_instance(b, "<init>", "(Ljava/util/Map;)V", &[b, a]).unwrap();
        let Ok(Outcome::ReturnObject(got)) = vm.call_instance(b, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[b, k]) else { panic!() };
        assert_eq!(vm.string_value(got), Some("v"));
    }

    #[test]
    fn el_orden_de_los_bytes_es_la_constante() {
        let mut vm = Vm::empty();
        let data = vm.alloc_byte_array(&[0; 4]);
        let Ok(Outcome::ReturnObject(b)) = vm.call_static_sig("Ljava/nio/ByteBuffer;", "wrap", "([B)Ljava/nio/ByteBuffer;", &[data]) else { panic!() };
        let class = "Ljava/nio/ByteOrder;".to_string();
        for name in ["BIG_ENDIAN", "LITTLE_ENDIAN"] {
            let want = vm.statics.get(&(class.clone(), name.to_string(), class.clone())).copied().unwrap();
            vm.call_instance(b, "order", "(Ljava/nio/ByteOrder;)Ljava/nio/ByteBuffer;", &[b, want]).unwrap();
            let Ok(Outcome::ReturnObject(got)) = vm.call_instance(b, "order", "()Ljava/nio/ByteOrder;", &[b]) else { panic!() };
            assert_eq!(got, want);
        }
    }

    #[test]
    fn leer_por_la_capa_de_fuera_no_salta_lo_guardado() {
        // Una capa con datos adelantados los da antes que los de dentro.
        let mut vm = Vm::empty();
        let make = |vm: &mut Vm, class: &str, sig: &str, a: &[u32]| {
            let h = vm.alloc_object(class).unwrap();
            vm.call_instance(h, "<init>", sig, &[&[h], a].concat()).unwrap();
            h
        };
        let data = vm.alloc_byte_array(b"abcdef");
        let bytes = make(&mut vm, "Ljava/io/ByteArrayInputStream;", "([B)V", &[data]);
        let filter = make(&mut vm, "Ljava/io/FilterInputStream;", "(Ljava/io/InputStream;)V", &[bytes]);
        let out = vm.alloc_byte_array(&[0; 4]);
        assert!(matches!(vm.call_instance(filter, "read", "([B)I", &[filter, out]), Ok(Outcome::ReturnInt(4))));
        assert_eq!(vm.read_byte_array(out), b"abcd");
        assert!(matches!(vm.call_instance(filter, "read", "([BII)I", &[filter, out, 1, 3]), Ok(Outcome::ReturnInt(2))));
        assert_eq!(vm.read_byte_array(out), b"aefd");
    }

    /// La cuenta con la que la app Cámara coloca la imagen en directo.
    #[test]
    fn la_imagen_en_directo_queda_centrada() {
        const M: &str = "Landroid/graphics/Matrix;";
        const FIT: &str = "Landroid/graphics/Matrix$ScaleToFit;";
        let mut vm = Vm::empty();
        let rect = |vm: &mut Vm, r: [f32; 4]| {
            let h = vm.alloc_object("Landroid/graphics/RectF;").unwrap();
            for (n, v) in ["left", "top", "right", "bottom"].iter().zip(r) { vm.set_obj_field(h, "Landroid/graphics/RectF;", n, "F", v.to_bits()); }
            h
        };
        let m = vm.alloc_object(M).unwrap();
        vm.call_instance(m, "<init>", "()V", &[m]).unwrap();
        let fill = vm.statics.get(&(FIT.to_string(), "FILL".to_string(), FIT.to_string())).copied().unwrap();
        let center = vm.statics.get(&(FIT.to_string(), "CENTER".to_string(), FIT.to_string())).copied().unwrap();
        let sig = format!("(Landroid/graphics/RectF;Landroid/graphics/RectF;{FIT})Z");
        let (view, image) = (rect(&mut vm, [0., 0., 720., 1408.]), rect(&mut vm, [-30., 178., 750., 1230.]));
        assert!(matches!(vm.call_instance(m, "setRectToRect", &sig, &[m, view, image, fill]), Ok(Outcome::ReturnInt(1))));
        let got = rect(&mut vm, [0., 0., 720., 1408.]);
        vm.call_instance(m, "mapRect", "(Landroid/graphics/RectF;)Z", &[m, got]).unwrap();
        let side = |vm: &Vm, n: &str| f32::from_bits(vm.obj_field(got, "Landroid/graphics/RectF;", n, "F"));
        assert!((side(&vm, "left") + 30.).abs() < 0.01 && (side(&vm, "bottom") - 1230.).abs() < 0.01);
        vm.call_instance(m, "setRectToRect", &sig, &[m, got, view, center]).unwrap();
        vm.call_instance(m, "mapRect", "(Landroid/graphics/RectF;)Z", &[m, got]).unwrap();
        assert!(side(&vm, "left").abs() < 0.01 && (side(&vm, "right") - 720.).abs() < 0.01);
        assert!((side(&vm, "top") + side(&vm, "bottom") - 1408.).abs() < 0.01);
    }

    #[test]
    fn cuadros_y_puntos_a_su_sitio() {
        use crate::gui::Matrix2D;
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        let to = |fit| Matrix2D::rect_to_rect((10., 10., 20., 30.), (0., 0., 100., 100.), fit).unwrap();
        assert!(near(to(0).map(20., 30.), (100., 100.)));
        assert!(near(to(1).map(10., 10.), (0., 0.)) && near(to(1).map(20., 30.), (50., 100.)));
        assert!(near(to(2).map(10., 10.), (25., 0.)) && near(to(3).map(20., 30.), (100., 100.)));
        assert!(Matrix2D::rect_to_rect((0., 0., 0., 5.), (0., 0., 1., 1.), 0).is_none());
        let (s, d) = ([(0., 0.), (10., 0.), (10., 10.), (0., 10.)], [(5., 5.), (5., 25.), (-15., 25.), (-15., 5.)]);
        for n in 1..=4 {
            let m = Matrix2D::poly_to_poly(&s[..n], &d[..n]).unwrap();
            for i in 0..n { assert!(near(m.map(s[i].0, s[i].1), d[i])); }
        }
        assert!(Matrix2D::poly_to_poly(&s, &[(0., 0.), (10., 0.), (30., 30.), (0., 10.)]).is_none());
    }
}
