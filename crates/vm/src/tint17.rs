//! `Drawable.setTint` y `setTintList` en los dibujos del sistema: el color del
//! tinte con la forma del dibujo (SRC_IN), sin perder el original.
use super::*;

const D: &str = "Landroid/graphics/drawable/Drawable;";
const LAYERS: &str = "Landroid/graphics/drawable/LayerDrawable;";
const BITMAP: &str = "Landroid/graphics/Bitmap;";

pub(crate) fn tinted(pixels: &mut [u32], color: u32) {
    for p in pixels { *p = ((*p >> 24) * (color >> 24) / 255) << 24 | (color & 0x00ff_ffff); }
}

impl Vm {
    pub(crate) fn tint17_call(&mut self, args: &[u32], name: &str) -> Option<Result<Outcome, VmError>> {
        if !matches!(name, "setTint" | "setTintList") { return None; }
        let (d, v) = (*args.first()?, *args.get(1)?);
        let class = self.object_class(d)?.to_string();
        if !self.class_is(&class, D) { return None; }
        let color = if name == "setTint" { Some(v) } else if v == 0 { None } else {
            match self.call_instance(v, "getDefaultColor", "()I", &[v]) { Ok(Outcome::ReturnInt(c)) => Some(c as u32), Ok(_) => None, Err(e) => return Some(Err(e)) }
        };
        Some(self.tint_drawable(d, color, 0).map(|_| Outcome::ReturnVoid))
    }

    fn tint_drawable(&mut self, d: u32, color: Option<u32>, depth: usize) -> Result<(), VmError> {
        if d == 0 || depth > 8 { return Ok(()); }
        let layers = self.obj_field(d, LAYERS, "a2:layers", "[Landroid/graphics/drawable/Drawable;");
        for i in 0..self.array_len(layers).unwrap_or(0) {
            let child = self.array_get_at(layers, i).unwrap_or(0) as u32;
            self.tint_drawable(child, color, depth + 1)?;
        }
        let own = self.object_class(d).unwrap_or(D).to_string();
        let first = self.obj_field(d, D, "a2:untinted", BITMAP);
        let source = if first != 0 { first } else { [own.as_str(), D].iter().map(|c| self.obj_field(d, c, "mBitmap", BITMAP)).find(|h| *h != 0).unwrap_or(0) };
        let Some(mut img) = self.bitmaps.get(&source).cloned() else { return Ok(()) };
        self.set_obj_field(d, D, "a2:untinted", BITMAP, source);
        let bitmap = match color {
            // Las formas vectoriales con capas no guardan sus píxeles aquí.
            Some(c) => { tinted(&mut img.pixels, c); img.shape = None; self.make_bitmap(img)? }
            None => source,
        };
        for c in [own.as_str(), D] { self.set_obj_field(d, c, "mBitmap", BITMAP, bitmap); }
        self.force_render = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_tinte_conserva_la_forma_y_se_puede_quitar() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let mut img = gui::GuiImage::new(2, 1, 0);
        img.pixels = vec![0xffff_ffff, 0x0000_0000];
        let d = vm.make_bitmap_drawable(img).unwrap();
        vm.tint17_call(&[d, 0xff11_2233], "setTint").unwrap().unwrap();
        assert_eq!(vm.drawable_image_of(d).unwrap().pixels, [0xff11_2233, 0x0011_2233]);
        vm.tint17_call(&[d, 0], "setTintList").unwrap().unwrap();
        assert_eq!(vm.drawable_image_of(d).unwrap().pixels[0], 0xffff_ffff);
    }
}
