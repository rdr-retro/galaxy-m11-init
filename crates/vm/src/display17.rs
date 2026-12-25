//! La pantalla vista desde una app de Android 17: `Display`, su modo y las
//! medidas de la ventana (`WindowMetrics`).
use super::*;

const DISPLAY: &str = "Landroid/view/Display;";
const MODE: &str = "Landroid/view/Display$Mode;";
const METRICS: &str = "Landroid/view/WindowMetrics;";
const RECT: &str = "Landroid/graphics/Rect;";
const INSETS: &str = "Landroid/view/WindowInsets;";
const MANAGER: &str = "Landroid/hardware/display/DisplayManager;";
const BRIGHTNESS: &str = "Landroid/hardware/display/BrightnessInfo;";
const HZ: f32 = 60.0;

impl Vm {
    pub(crate) fn register_display17(&mut self) {
        let native = |name: &str, sig: &str| MethodInfo {
            name: name.into(), access_flags: 1, signature: sig.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
        };
        let all: [(&str, &[(&str, &str)]); 5] = [
            (DISPLAY, &[
                ("getRealMetrics", "(Landroid/util/DisplayMetrics;)V"), ("getMetrics", "(Landroid/util/DisplayMetrics;)V"),
                ("getMode", "()Landroid/view/Display$Mode;"), ("getSupportedModes", "()[Landroid/view/Display$Mode;"),
                ("getSupportedRefreshRates", "()[F"), ("getName", "()Ljava/lang/String;"), ("getHdrSdrRatio", "()F"),
                ("isHdrSdrRatioAvailable", "()Z"), ("isWideColorGamut", "()Z"), ("isValid", "()Z"), ("hasArrSupport", "()Z"),
                ("getSuggestedFrameRate", "(I)F"), ("getFlags", "()I"), ("getRectSize", "(Landroid/graphics/Rect;)V"),
                ("getAppVsyncOffsetNanos", "()J"), ("getPresentationDeadlineNanos", "()J"),
                ("isInternal", "()Z"), ("getBrightnessInfo", "()Landroid/hardware/display/BrightnessInfo;"),
            ]),
            (MANAGER, &[("registerDisplayListener", "(Landroid/hardware/display/DisplayManager$DisplayListener;Landroid/os/Handler;J)V")]),
            (BRIGHTNESS, &[]),
            (MODE, &[
                ("getModeId", "()I"), ("getPhysicalWidth", "()I"), ("getPhysicalHeight", "()I"), ("getRefreshRate", "()F"),
                ("getAlternativeRefreshRates", "()[F"), ("getSupportedHdrTypes", "()[I"),
            ]),
            (METRICS, &[
                ("<init>", "(Landroid/graphics/Rect;Landroid/view/WindowInsets;)V"), ("<init>", "(Landroid/graphics/Rect;Landroid/view/WindowInsets;F)V"),
                ("getBounds", "()Landroid/graphics/Rect;"), ("getWindowInsets", "()Landroid/view/WindowInsets;"), ("getDensity", "()F"),
            ]),
        ];
        for (desc, methods) in all {
            let class = self.classes.entry(desc.into()).or_insert_with(|| ClassInfo {
                descriptor: desc.into(), superclass: Some("Ljava/lang/Object;".into()), static_fields: vec![], instance_fields: vec![], methods: vec![],
            });
            for (name, sig) in methods {
                if !class.methods.iter().any(|m| m.name == *name && m.signature == *sig) { class.methods.push(native(name, sig)); }
            }
        }
        if let Some(info) = self.classes.get_mut(BRIGHTNESS).filter(|c| c.instance_fields.is_empty()) {
            info.instance_fields.extend(["brightness", "adjustedBrightness", "brightnessMinimum", "brightnessMaximum"].map(|f| crate::FieldInfo {
                name: f.into(), type_desc: "F".into(), access_flags: 1,
            }));
        }
    }

    fn window_metrics(&mut self) -> Result<Outcome, VmError> {
        let (rect, metrics) = (self.alloc_object(RECT)?, self.alloc_object(METRICS)?);
        self.set_rect_i(rect, (0, 0, self.display_width, self.display_height));
        let insets = self.alloc_object(INSETS)?;
        self.set_obj_field(metrics, METRICS, "mBounds", RECT, rect);
        self.set_obj_field(metrics, METRICS, "mInsets", INSETS, insets);
        self.set_obj_field(metrics, METRICS, "mDensity", "F", self.density.to_bits());
        Ok(Outcome::ReturnObject(metrics))
    }

    pub(crate) fn display17_dispatch(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if matches!(name, "getMaximumWindowMetrics" | "getCurrentWindowMetrics") { return Some(self.window_metrics()); }
        let int = |v: i32| Some(Ok(Outcome::ReturnInt(v)));
        let float = |v: f32| Some(Ok(Outcome::ReturnInt(v.to_bits() as i32)));
        let floats = |vm: &mut Vm, v: &[f32]| Some(vm.alloc_array("[F", v.len()).map(|h| {
            for (i, x) in v.iter().enumerate() { let _ = vm.array_set_at(h, i, x.to_bits() as u64); }
            Outcome::ReturnObject(h)
        }));
        match (declaring, name) {
            (DISPLAY, "getRealMetrics" | "getMetrics") => {
                if a(1) != 0 { self.fill_display_metrics(a(1)); }
                Some(Ok(Outcome::ReturnVoid))
            }
            (DISPLAY, "getRectSize") => {
                self.set_rect_i(a(1), (0, 0, self.display_width, self.display_height));
                Some(Ok(Outcome::ReturnVoid))
            }
            (DISPLAY, "getMode") => Some(self.alloc_object(MODE).map(Outcome::ReturnObject)),
            (DISPLAY, "getSupportedModes") => Some(self.alloc_object(MODE).and_then(|mode| {
                let list = self.alloc_array("[Landroid/view/Display$Mode;", 1)?;
                self.array_set_at(list, 0, mode as u64)?;
                Ok(Outcome::ReturnObject(list))
            })),
            (DISPLAY, "getSupportedRefreshRates") => floats(self, &[HZ]),
            (DISPLAY, "getName") => Some(Ok(Outcome::ReturnObject(self.alloc_string("Built-in Screen")))),
            (DISPLAY, "getHdrSdrRatio") => float(1.0),
            (DISPLAY, "getSuggestedFrameRate") => float(HZ),
            (DISPLAY, "isValid" | "isInternal") => int(1),
            (DISPLAY, "getBrightnessInfo") => Some(self.alloc_object(BRIGHTNESS).map(|info| {
                let now = crate::brightness17::linear(gui::qs_state().bar as f32 / crate::brightness17::BAR);
                for (field, v) in [("brightness", now), ("adjustedBrightness", now), ("brightnessMinimum", 0.0), ("brightnessMaximum", 1.0)] {
                    self.set_obj_field(info, BRIGHTNESS, field, "F", v.to_bits());
                }
                Outcome::ReturnObject(info)
            })),
            (MANAGER, "registerDisplayListener") => {
                if a(1) != 0 && !self.display_listeners.contains(&a(1)) {
                    self.stamp_owner(a(1));
                    self.display_listeners.push(a(1));
                }
                Some(Ok(Outcome::ReturnVoid))
            }
            (MANAGER, "unregisterDisplayListener") => {
                self.display_listeners.retain(|l| *l != a(1));
                Some(Ok(Outcome::ReturnVoid))
            }
            (DISPLAY, "isHdrSdrRatioAvailable" | "isWideColorGamut" | "hasArrSupport" | "getFlags") => int(0),
            (DISPLAY, "getAppVsyncOffsetNanos") => Some(Ok(Outcome::ReturnWide(1_000_000))),
            (DISPLAY, "getPresentationDeadlineNanos") => Some(Ok(Outcome::ReturnWide(16_666_666))),
            (MODE, "getModeId") => int(1),
            (MODE, "getPhysicalWidth") => int(self.display_width),
            (MODE, "getPhysicalHeight") => int(self.display_height),
            (MODE, "getRefreshRate") => float(HZ),
            (MODE, "getAlternativeRefreshRates") => floats(self, &[]),
            (MODE, "getSupportedHdrTypes") => Some(self.alloc_array("[I", 0).map(Outcome::ReturnObject)),
            (METRICS, "<init>") => {
                self.set_obj_field(a(0), METRICS, "mBounds", RECT, a(1));
                self.set_obj_field(a(0), METRICS, "mInsets", INSETS, a(2));
                let density = if sig.ends_with("F)V") { a(3) } else { self.density.to_bits() };
                self.set_obj_field(a(0), METRICS, "mDensity", "F", density);
                Some(Ok(Outcome::ReturnVoid))
            }
            (METRICS, "getBounds") => Some(Ok(Outcome::ReturnObject(self.obj_field(a(0), METRICS, "mBounds", RECT)))),
            (METRICS, "getWindowInsets") => Some(Ok(Outcome::ReturnObject(self.obj_field(a(0), METRICS, "mInsets", INSETS)))),
            (METRICS, "getDensity") => int(self.obj_field(a(0), METRICS, "mDensity", "F") as i32),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_pantalla_tiene_medidas() {
        let mut vm = Vm::empty();
        vm.register_modern_platform();
        vm.display_width = 720;
        vm.display_height = 1280;
        let mut ask = |class: &str, name: &str| match vm.display17_dispatch(class, &[0], "", name) { Some(Ok(o)) => o, o => panic!("{o:?}") };
        assert!(matches!(ask(MODE, "getPhysicalHeight"), Outcome::ReturnInt(1280)));
        assert!(matches!(ask(MODE, "getRefreshRate"), Outcome::ReturnInt(v) if f32::from_bits(v as u32) == 60.0));
        assert!(matches!(ask("Landroid/view/WindowManager;", "getMaximumWindowMetrics"), Outcome::ReturnObject(h) if h != 0));
    }

    /// El motor web pide una imagen por fotograma: pocas, pero enormes.
    #[test]
    fn las_imagenes_sueltas_se_recogen() {
        let mut vm = Vm::empty();
        for _ in 0..2000 {
            let class = "Landroid/graphics/Bitmap;";
            let h = vm.alloc_object(class).unwrap();
            vm.bitmaps.insert(h, gui::GuiImage::new(16, 16, 0));
            vm.bytes_since_gc += 4 << 20;
            // Como al volver del código que la pidió.
            vm.local_roots.clear();
        }
        assert!(vm.bitmaps.len() < 400, "{}", vm.bitmaps.len());
    }
}
