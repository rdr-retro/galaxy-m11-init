//! Modern Android API surface needed by Android 17 / Compose apps.
//! Registered only when a modern profile is activated; Android 2
//! profile identity and behaviour stay untouched.

use super::*;

fn nm(name: &str, sig: &str) -> MethodInfo {
    MethodInfo {
        name: name.to_string(),
        access_flags: 0x0001,
        signature: sig.to_string(),
        kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
    }
}
fn sm(name: &str, sig: &str) -> MethodInfo {
    let mut m = nm(name, sig);
    m.access_flags = 0x0009;
    m
}
fn cls(desc: &str, sup: Option<&str>, fields: Vec<FieldInfo>, methods: Vec<MethodInfo>) -> ClassInfo {
    ClassInfo {
        descriptor: desc.to_string(),
        superclass: sup.map(|s| s.to_string()),
        static_fields: Vec::new(),
        instance_fields: fields,
        methods,
    }
}
fn field(name: &str, ty: &str) -> FieldInfo {
    FieldInfo { name: name.to_string(), type_desc: ty.to_string(), access_flags: 0x0001 }
}

impl Vm {
    pub(super) fn register_modern_text_graphics(&mut self) {
        // Text direction (API 17+): Compose asks for the default
        // heuristic while building its first text layout.
        self.classes.entry("Landroid/text/TextDirectionHeuristic;".into()).or_insert_with(|| {
            cls("Landroid/text/TextDirectionHeuristic;", Some("Ljava/lang/Object;"), vec![],
                vec![nm("<init>", "()V"), nm("isRtl", "(Ljava/lang/CharSequence;II)Z")])
        });
        if !self.classes.contains_key("Landroid/text/TextDirectionHeuristics;") {
            let mut info = cls("Landroid/text/TextDirectionHeuristics;", Some("Ljava/lang/Object;"), vec![],
                vec![nm("<init>", "()V")]);
            info.static_fields = ["LTR", "RTL", "FIRSTSTRONG_LTR", "FIRSTSTRONG_RTL", "ANYRTL_LTR", "LOCALE"]
                .iter().map(|n| field(n, "Landroid/text/TextDirectionHeuristic;")).collect();
            self.classes.insert("Landroid/text/TextDirectionHeuristics;".into(), info);
            for (i, name) in ["LTR", "RTL", "FIRSTSTRONG_LTR", "FIRSTSTRONG_RTL", "ANYRTL_LTR", "LOCALE"].iter().enumerate() {
                if let Ok(h) = self.alloc_object("Landroid/text/TextDirectionHeuristic;") {
                    self.set_obj_field(h, "Landroid/text/TextDirectionHeuristic;", "a2:mode", "I", i as u32);
                    self.statics.insert(
                        ("Landroid/text/TextDirectionHeuristics;".into(), name.to_string(),
                         "Landroid/text/TextDirectionHeuristic;".into()), h);
                }
            }
        }
        // Layout alignment constants used by Compose text.
        if let Some(info) = self.classes.get_mut("Landroid/text/Layout$Alignment;") {
            for name in ["ALIGN_NORMAL", "ALIGN_OPPOSITE", "ALIGN_CENTER", "ALIGN_LEFT", "ALIGN_RIGHT"] {
                if !info.static_fields.iter().any(|f| f.name == name) {
                    info.static_fields.push(field(name, "Landroid/text/Layout$Alignment;"));
                }
            }
        }
        for (i, name) in ["ALIGN_NORMAL", "ALIGN_OPPOSITE", "ALIGN_CENTER", "ALIGN_LEFT", "ALIGN_RIGHT"].iter().enumerate() {
            let key = ("Landroid/text/Layout$Alignment;".into(), name.to_string(),
                       "Landroid/text/Layout$Alignment;".into());
            if !self.statics.contains_key(&key) {
                if let Ok(h) = self.alloc_object("Landroid/text/Layout$Alignment;") {
                    self.set_obj_field(h, "Landroid/text/Layout$Alignment;", "a2:ordinal", "I", i as u32);
                    self.statics.insert(key, h);
                }
            }
        }
        if let Some(info) = self.classes.get_mut("Landroid/text/Layout$Alignment;") {
            info.superclass = Some("Ljava/lang/Enum;".into());
            for (name, sig) in [("values", "()[Landroid/text/Layout$Alignment;"),
                                ("valueOf", "(Ljava/lang/String;)Landroid/text/Layout$Alignment;"),
                                ("ordinal", "()I"), ("name", "()Ljava/lang/String;")] {
                if !info.methods.iter().any(|m| m.name == name && m.signature == sig) {
                    info.methods.push(if name == "values" || name == "valueOf" { sm(name, sig) } else { nm(name, sig) });
                }
            }
        }
        for (i, name) in ["ALIGN_NORMAL", "ALIGN_OPPOSITE", "ALIGN_CENTER", "ALIGN_LEFT", "ALIGN_RIGHT"].iter().enumerate() {
            if let Some(h) = self.statics.get(&("Landroid/text/Layout$Alignment;".into(), name.to_string(),
                                                "Landroid/text/Layout$Alignment;".into())).copied() {
                let nh = self.alloc_string(name);
                self.set_obj_field(h, "Ljava/lang/Enum;", "name", "Ljava/lang/String;", nh);
                self.set_obj_field(h, "Ljava/lang/Enum;", "ordinal", "I", i as u32);
            }
        }
        // Extra Layout / StaticLayout surface (real line metrics
        // computed in modern_dispatch from text + paint + width).
        self.classes.entry("Landroid/text/Layout;".into()).or_insert_with(||
            cls("Landroid/text/Layout;", Some("Ljava/lang/Object;"), vec![], vec![nm("<init>", "()V")]));
        // BoringLayout hereda de Layout: no se le añaden aquí.
        for desc in ["Landroid/text/Layout;", "Landroid/text/StaticLayout;"] {
            if let Some(info) = self.classes.get_mut(desc) {
                for (name, sig) in [
                    ("getLineAscent", "(I)I"), ("getLineBaseline", "(I)I"),
                    ("getLineDescent", "(I)I"), ("getLineForOffset", "(I)I"),
                    ("getLineForVertical", "(I)I"), ("getOffsetForHorizontal", "(IF)I"),
                    ("getParagraphAlignment", "(I)Landroid/text/Layout$Alignment;"),
                    ("getParagraphDirection", "(I)I"), ("getPrimaryHorizontal", "(I)F"),
                    ("getSecondaryHorizontal", "(I)F"), ("getTopPadding", "()I"),
                    ("getBottomPadding", "()I"), ("getEllipsisCount", "(I)I"),
                    ("getEllipsisStart", "(I)I"), ("isRtlCharAt", "(I)Z"),
                    ("getLineWidth", "(I)F"), ("getLineMax", "(I)F"),
                    ("getLineStart", "(I)I"), ("getLineEnd", "(I)I"),
                    ("getLineTop", "(I)I"), ("getLineBottom", "(I)I"),
                    ("getLineLeft", "(I)F"), ("getLineRight", "(I)F"),
                    ("getLineCount", "()I"), ("getHeight", "()I"), ("getWidth", "()I"),
                    ("getText", "()Ljava/lang/CharSequence;"),
                    ("getPaint", "()Landroid/text/TextPaint;"),
                    ("isFallbackLineSpacingEnabled", "()Z"),
                    ("draw", "(Landroid/graphics/Canvas;)V"),
                    ("draw", "(Landroid/graphics/Canvas;Landroid/graphics/Path;Landroid/graphics/Paint;I)V"),
                ] {
                    if !info.methods.iter().any(|m| m.name == name && m.signature == sig) {
                        info.methods.push(nm(name, sig));
                    }
                }
            }
        }
        if let Some(info) = self.classes.get_mut("Landroid/text/StaticLayout;") {
            info.superclass = Some("Landroid/text/Layout;".into());
        }
        self.classes.entry("Landroid/text/BoringLayout;".into()).or_insert_with(|| {
            cls("Landroid/text/BoringLayout;", Some("Landroid/text/Layout;"), vec![], vec![
                nm("<init>", "(Ljava/lang/CharSequence;Landroid/text/TextPaint;ILandroid/text/Layout$Alignment;FFLandroid/text/BoringLayout$Metrics;Z)V"),
                nm("<init>", "(Ljava/lang/CharSequence;Landroid/text/TextPaint;ILandroid/text/Layout$Alignment;FFLandroid/text/BoringLayout$Metrics;ZLandroid/text/TextUtils$TruncateAt;I)V"),
                nm("<init>", "(Ljava/lang/CharSequence;Landroid/text/TextPaint;ILandroid/text/Layout$Alignment;FFLandroid/text/BoringLayout$Metrics;ZLandroid/text/TextUtils$TruncateAt;IZ)V"),
                sm("isBoring", "(Ljava/lang/CharSequence;Landroid/text/TextPaint;)Landroid/text/BoringLayout$Metrics;"),
                sm("isBoring", "(Ljava/lang/CharSequence;Landroid/text/TextPaint;Landroid/text/BoringLayout$Metrics;)Landroid/text/BoringLayout$Metrics;"),
                sm("isBoring", "(Ljava/lang/CharSequence;Landroid/text/TextPaint;Landroid/text/TextDirectionHeuristic;ZLandroid/text/BoringLayout$Metrics;)Landroid/text/BoringLayout$Metrics;"),
                sm("make", "(Ljava/lang/CharSequence;Landroid/text/TextPaint;ILandroid/text/Layout$Alignment;FFLandroid/text/BoringLayout$Metrics;Z)Landroid/text/BoringLayout;"),
                nm("replaceOrMake", "(Ljava/lang/CharSequence;Landroid/text/TextPaint;ILandroid/text/Layout$Alignment;FFLandroid/text/BoringLayout$Metrics;Z)Landroid/text/BoringLayout;"),
            ])
        });
        self.classes.entry("Landroid/text/BoringLayout$Metrics;".into()).or_insert_with(|| {
            cls("Landroid/text/BoringLayout$Metrics;", Some("Landroid/graphics/Paint$FontMetricsInt;"),
                vec![field("width", "I"), field("top", "I"), field("ascent", "I"),
                     field("descent", "I"), field("bottom", "I"), field("leading", "I")],
                vec![nm("<init>", "()V")])
        });
        self.classes.entry("Landroid/text/StaticLayout$Builder;".into()).or_insert_with(|| {
            cls("Landroid/text/StaticLayout$Builder;", Some("Ljava/lang/Object;"), vec![], vec![
                nm("<init>", "()V"),
                sm("obtain", "(Ljava/lang/CharSequence;IILandroid/text/TextPaint;I)Landroid/text/StaticLayout$Builder;"),
                nm("build", "()Landroid/text/StaticLayout;"),
                nm("setAlignment", "(Landroid/text/Layout$Alignment;)Landroid/text/StaticLayout$Builder;"),
                nm("setBreakStrategy", "(I)Landroid/text/StaticLayout$Builder;"),
                nm("setEllipsize", "(Landroid/text/TextUtils$TruncateAt;)Landroid/text/StaticLayout$Builder;"),
                nm("setEllipsizedWidth", "(I)Landroid/text/StaticLayout$Builder;"),
                nm("setHyphenationFrequency", "(I)Landroid/text/StaticLayout$Builder;"),
                nm("setIncludePad", "(Z)Landroid/text/StaticLayout$Builder;"),
                nm("setIndents", "([I[I)Landroid/text/StaticLayout$Builder;"),
                nm("setJustificationMode", "(I)Landroid/text/StaticLayout$Builder;"),
                nm("setLineBreakConfig", "(Landroid/graphics/text/LineBreakConfig;)Landroid/text/StaticLayout$Builder;"),
                nm("setLineSpacing", "(FF)Landroid/text/StaticLayout$Builder;"),
                nm("setMaxLines", "(I)Landroid/text/StaticLayout$Builder;"),
                nm("setTextDirection", "(Landroid/text/TextDirectionHeuristic;)Landroid/text/StaticLayout$Builder;"),
                nm("setUseBoundsForWidth", "(Z)Landroid/text/StaticLayout$Builder;"),
                nm("setUseLineSpacingFromFallbacks", "(Z)Landroid/text/StaticLayout$Builder;"),
            ])
        });
        self.classes.entry("Landroid/graphics/text/LineBreakConfig;".into()).or_insert_with(|| {
            cls("Landroid/graphics/text/LineBreakConfig;", Some("Ljava/lang/Object;"), vec![],
                vec![nm("<init>", "()V"), nm("getLineBreakStyle", "()I"), nm("getLineBreakWordStyle", "()I")])
        });
        self.classes.entry("Landroid/graphics/text/LineBreakConfig$Builder;".into()).or_insert_with(|| {
            cls("Landroid/graphics/text/LineBreakConfig$Builder;", Some("Ljava/lang/Object;"), vec![], vec![
                nm("<init>", "()V"),
                nm("build", "()Landroid/graphics/text/LineBreakConfig;"),
                nm("setLineBreakStyle", "(I)Landroid/graphics/text/LineBreakConfig$Builder;"),
                nm("setLineBreakWordStyle", "(I)Landroid/graphics/text/LineBreakConfig$Builder;"),
            ])
        });
        self.classes.entry("Landroid/text/GraphemeClusterSegmentFinder;".into()).or_insert_with(|| {
            cls("Landroid/text/GraphemeClusterSegmentFinder;", Some("Ljava/lang/Object;"), vec![], vec![
                nm("<init>", "(Ljava/lang/CharSequence;Landroid/text/TextPaint;)V"),
                nm("previousEndBoundary", "(I)I"), nm("previousStartBoundary", "(I)I"),
                nm("nextEndBoundary", "(I)I"), nm("nextStartBoundary", "(I)I"),
            ])
        });
        self.classes.entry("Landroid/text/SegmentFinder;".into()).or_insert_with(|| {
            cls("Landroid/text/SegmentFinder;", Some("Ljava/lang/Object;"), vec![], vec![
                nm("<init>", "()V"), nm("previousEndBoundary", "(I)I"),
                nm("previousStartBoundary", "(I)I"), nm("nextEndBoundary", "(I)I"),
                nm("nextStartBoundary", "(I)I"),
            ])
        });
        // TextPaint public fields Compose reads/writes directly.
        if let Some(info) = self.classes.get_mut("Landroid/text/TextPaint;") {
            for (name, ty) in [("baselineShift", "I"), ("bgColor", "I"), ("linkColor", "I"), ("density", "F")] {
                if !info.instance_fields.iter().any(|f| f.name == name) {
                    info.instance_fields.push(field(name, ty));
                }
            }
        }
        // Paint / Canvas modern additions.
        if let Some(info) = self.classes.get_mut("Landroid/graphics/Paint;") {
            for (name, sig) in [
                ("clearShadowLayer", "()V"), ("getColorLong", "()J"),
                ("hasGlyph", "(Ljava/lang/String;)Z"),
                ("getTextRunCursor", "(Ljava/lang/CharSequence;IIZII)I"),
                ("setBlendMode", "(Landroid/graphics/BlendMode;)V"),
                ("getBlendMode", "()Landroid/graphics/BlendMode;"),
                ("getFontMetricsInt", "(Landroid/graphics/Paint$FontMetricsInt;)I"),
                ("getFontMetrics", "(Landroid/graphics/Paint$FontMetrics;)F"),
                ("getFontMetricsInt", "()Landroid/graphics/Paint$FontMetricsInt;"),
                ("getFontMetrics", "()Landroid/graphics/Paint$FontMetrics;"),
                ("getTextRunAdvances", "(Ljava/lang/CharSequence;IIIIZ[FI)F"),
                ("getTextRunAdvances", "([CIIIIZ[FI)F"),
                ("measureText", "(Ljava/lang/CharSequence;II)F"),
                ("getTextBounds", "(Ljava/lang/CharSequence;IILandroid/graphics/Rect;)V"),
                ("getTextBounds", "(Ljava/lang/String;IILandroid/graphics/Rect;)V"),
            ] {
                if !info.methods.iter().any(|m| m.name == name && m.signature == sig) {
                    info.methods.push(nm(name, sig));
                }
            }
        }
        if let Some(info) = self.classes.get_mut("Landroid/graphics/Canvas;") {
            for (name, sig) in [
                ("clipOutPath", "(Landroid/graphics/Path;)Z"),
                ("clipOutRect", "(FFFF)Z"), ("clipOutRect", "(IIII)Z"),
                ("clipOutRect", "(Landroid/graphics/Rect;)Z"),
                ("clipOutRect", "(Landroid/graphics/RectF;)Z"),
                ("disableZ", "()V"), ("enableZ", "()V"),
                ("drawDoubleRoundRect", "(Landroid/graphics/RectF;FFLandroid/graphics/RectF;FFLandroid/graphics/Paint;)V"),
                ("drawDoubleRoundRect", "(Landroid/graphics/RectF;[FLandroid/graphics/RectF;[FLandroid/graphics/Paint;)V"),
                ("drawPicture", "(Landroid/graphics/Picture;)V"),
                ("drawPicture", "(Landroid/graphics/Picture;Landroid/graphics/Rect;)V"),
                ("drawPicture", "(Landroid/graphics/Picture;Landroid/graphics/RectF;)V"),
                ("drawPosText", "(Ljava/lang/String;[FLandroid/graphics/Paint;)V"),
                ("drawPosText", "([CII[FLandroid/graphics/Paint;)V"),
                ("drawRenderNode", "(Landroid/graphics/RenderNode;)V"),
                ("drawTextRun", "(Ljava/lang/CharSequence;IIIIFFZLandroid/graphics/Paint;)V"),
                ("drawTextRun", "([CIIIIFFZLandroid/graphics/Paint;)V"),
                ("getDrawFilter", "()Landroid/graphics/DrawFilter;"),
                ("getMaximumBitmapHeight", "()I"), ("getMaximumBitmapWidth", "()I"),
                ("isHardwareAccelerated", "()Z"),
                ("setDrawFilter", "(Landroid/graphics/DrawFilter;)V"),
            ] {
                if !info.methods.iter().any(|m| m.name == name && m.signature == sig) {
                    info.methods.push(nm(name, sig));
                }
            }
        }
        // Recording / render-node / outline / insets: state objects
        // Compose creates before drawing; drawing itself goes
        // through the software Canvas when recorded content plays.
        for (desc, sup, methods) in [
            ("Landroid/graphics/RenderNode;", "Ljava/lang/Object;", vec![
                nm("<init>", "(Ljava/lang/String;)V"), sm("create", "(Ljava/lang/String;Landroid/view/View;)Landroid/graphics/RenderNode;"),
                nm("beginRecording", "()Landroid/graphics/RecordingCanvas;"),
                nm("beginRecording", "(II)Landroid/graphics/RecordingCanvas;"),
                nm("endRecording", "()V"), nm("discardDisplayList", "()V"),
                nm("hasDisplayList", "()Z"), nm("getMatrix", "(Landroid/graphics/Matrix;)V"),
                nm("setAlpha", "(F)Z"), nm("setAmbientShadowColor", "(I)Z"),
                nm("setCameraDistance", "(F)Z"), nm("setClipRect", "(Landroid/graphics/Rect;)Z"),
                nm("setClipToBounds", "(Z)Z"), nm("setClipToOutline", "(Z)Z"),
                nm("setElevation", "(F)Z"), nm("setHasOverlappingRendering", "(Z)Z"),
                nm("setOutline", "(Landroid/graphics/Outline;)Z"), nm("setPivotX", "(F)Z"),
                nm("setPivotY", "(F)Z"), nm("setPosition", "(IIII)Z"),
                nm("setRenderEffect", "(Landroid/graphics/RenderEffect;)Z"),
                nm("setRotationX", "(F)Z"), nm("setRotationY", "(F)Z"), nm("setRotationZ", "(F)Z"),
                nm("setScaleX", "(F)Z"), nm("setScaleY", "(F)Z"),
                nm("setSpotShadowColor", "(I)Z"), nm("setTranslationX", "(F)Z"),
                nm("setTranslationY", "(F)Z"), nm("setUseCompositingLayer", "(ZLandroid/graphics/Paint;)Z"),
                nm("isValid", "()Z"), nm("getWidth", "()I"), nm("getHeight", "()I"),
                nm("setLeftTopRightBottom", "(IIII)Z"), nm("offsetLeftAndRight", "(I)Z"),
                nm("offsetTopAndBottom", "(I)Z"),
            ]),
            ("Landroid/graphics/RecordingCanvas;", "Landroid/graphics/Canvas;", vec![
                nm("<init>", "()V"), nm("drawColor", "(I)V"),
            ]),
            ("Landroid/graphics/Picture;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("beginRecording", "(II)Landroid/graphics/Canvas;"),
                nm("endRecording", "()V"), nm("getWidth", "()I"), nm("getHeight", "()I"),
                nm("draw", "(Landroid/graphics/Canvas;)V"),
            ]),
            ("Landroid/graphics/Outline;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("canClip", "()Z"), nm("offset", "(II)V"),
                nm("setAlpha", "(F)V"), nm("setPath", "(Landroid/graphics/Path;)V"),
                nm("setRect", "(IIII)V"), nm("setRoundRect", "(IIIIF)V"),
                nm("setEmpty", "()V"), nm("isEmpty", "()Z"), nm("getAlpha", "()F"),
                nm("getRadius", "()F"), nm("getRect", "(Landroid/graphics/Rect;)Z"),
            ]),
            ("Landroid/graphics/Insets;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), sm("of", "(IIII)Landroid/graphics/Insets;"),
                sm("of", "(Landroid/graphics/Rect;)Landroid/graphics/Insets;"),
                sm("add", "(Landroid/graphics/Insets;Landroid/graphics/Insets;)Landroid/graphics/Insets;"),
                sm("subtract", "(Landroid/graphics/Insets;Landroid/graphics/Insets;)Landroid/graphics/Insets;"),
                sm("max", "(Landroid/graphics/Insets;Landroid/graphics/Insets;)Landroid/graphics/Insets;"),
                sm("min", "(Landroid/graphics/Insets;Landroid/graphics/Insets;)Landroid/graphics/Insets;"),
            ]),
            ("Landroid/graphics/BlendMode;", "Ljava/lang/Enum;", vec![nm("<init>", "(Ljava/lang/String;I)V")]),
            ("Landroid/graphics/BlendModeColorFilter;", "Landroid/graphics/ColorFilter;", vec![
                nm("<init>", "(ILandroid/graphics/BlendMode;)V"),
                nm("getColor", "()I"), nm("getMode", "()Landroid/graphics/BlendMode;"),
            ]),
            ("Landroid/graphics/RenderEffect;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"),
                sm("createBlendModeEffect", "(Landroid/graphics/RenderEffect;Landroid/graphics/RenderEffect;Landroid/graphics/BlendMode;)Landroid/graphics/RenderEffect;"),
                sm("createBlurEffect", "(FFLandroid/graphics/Shader$TileMode;)Landroid/graphics/RenderEffect;"),
                sm("createBlurEffect", "(FFLandroid/graphics/RenderEffect;Landroid/graphics/Shader$TileMode;)Landroid/graphics/RenderEffect;"),
                sm("createChainEffect", "(Landroid/graphics/RenderEffect;Landroid/graphics/RenderEffect;)Landroid/graphics/RenderEffect;"),
                sm("createColorFilterEffect", "(Landroid/graphics/ColorFilter;Landroid/graphics/RenderEffect;)Landroid/graphics/RenderEffect;"),
                sm("createColorFilterEffect", "(Landroid/graphics/ColorFilter;)Landroid/graphics/RenderEffect;"),
                sm("createOffsetEffect", "(FF)Landroid/graphics/RenderEffect;"),
                sm("createOffsetEffect", "(FFLandroid/graphics/RenderEffect;)Landroid/graphics/RenderEffect;"),
                sm("createRuntimeShaderEffect", "(Landroid/graphics/RuntimeShader;Ljava/lang/String;)Landroid/graphics/RenderEffect;"),
                sm("createShaderEffect", "(Landroid/graphics/Shader;)Landroid/graphics/RenderEffect;"),
            ]),
            ("Landroid/graphics/RuntimeShader;", "Landroid/graphics/Shader;", vec![
                nm("<init>", "(Ljava/lang/String;)V"),
                nm("setColorUniform", "(Ljava/lang/String;I)V"),
                nm("setFloatUniform", "(Ljava/lang/String;F)V"),
                nm("setFloatUniform", "(Ljava/lang/String;FF)V"),
                nm("setFloatUniform", "(Ljava/lang/String;FFF)V"),
                nm("setFloatUniform", "(Ljava/lang/String;FFFF)V"),
                nm("setInputShader", "(Ljava/lang/String;Landroid/graphics/Shader;)V"),
                nm("setInputBuffer", "(Ljava/lang/String;Landroid/graphics/Bitmap;)V"),
            ]),
        ] {
            self.classes.entry(desc.into()).or_insert_with(|| cls(desc, Some(sup), vec![], methods));
        }
        if let Some(info) = self.classes.get_mut("Landroid/graphics/Insets;") {
            for name in ["left", "top", "right", "bottom"] {
                if !info.instance_fields.iter().any(|f| f.name == name) {
                    info.instance_fields.push(field(name, "I"));
                }
            }
            if !info.static_fields.iter().any(|f| f.name == "NONE") {
                info.static_fields.push(field("NONE", "Landroid/graphics/Insets;"));
            }
        }
        if !self.statics.contains_key(&("Landroid/graphics/Insets;".into(), "NONE".into(), "Landroid/graphics/Insets;".into())) {
            if let Ok(h) = self.alloc_object("Landroid/graphics/Insets;") {
                self.statics.insert(("Landroid/graphics/Insets;".into(), "NONE".into(), "Landroid/graphics/Insets;".into()), h);
            }
        }
        // BlendMode enum constants.
        let blend = ["CLEAR", "SRC", "DST", "SRC_OVER", "DST_OVER", "SRC_IN", "DST_IN",
            "SRC_OUT", "DST_OUT", "SRC_ATOP", "DST_ATOP", "XOR", "PLUS", "MODULATE",
            "SCREEN", "OVERLAY", "DARKEN", "LIGHTEN", "COLOR_DODGE", "COLOR_BURN",
            "HARD_LIGHT", "SOFT_LIGHT", "DIFFERENCE", "EXCLUSION", "MULTIPLY",
            "HUE", "SATURATION", "COLOR", "LUMINOSITY"];
        if let Some(info) = self.classes.get_mut("Landroid/graphics/BlendMode;") {
            for name in blend {
                if !info.static_fields.iter().any(|f| f.name == name) {
                    info.static_fields.push(field(name, "Landroid/graphics/BlendMode;"));
                }
            }
        }
        for (i, name) in blend.iter().enumerate() {
            let key = ("Landroid/graphics/BlendMode;".into(), name.to_string(), "Landroid/graphics/BlendMode;".into());
            if !self.statics.contains_key(&key) {
                if let Ok(h) = self.alloc_object("Landroid/graphics/BlendMode;") {
                    let nh = self.alloc_string(name);
                    self.set_obj_field(h, "Ljava/lang/Enum;", "name", "Ljava/lang/String;", nh);
                    self.set_obj_field(h, "Ljava/lang/Enum;", "ordinal", "I", i as u32);
                    self.statics.insert(key, h);
                }
            }
        }
        if let Some(info) = self.classes.get_mut("Landroid/graphics/BlendMode;") {
            for (name, sig) in [("values", "()[Landroid/graphics/BlendMode;"),
                                ("valueOf", "(Ljava/lang/String;)Landroid/graphics/BlendMode;"),
                                ("ordinal", "()I"), ("name", "()Ljava/lang/String;")] {
                if !info.methods.iter().any(|m| m.name == name && m.signature == sig) {
                    info.methods.push(if name == "values" || name == "valueOf" { sm(name, sig) } else { nm(name, sig) });
                }
            }
        }
        // Font / FontFamily / FontStyle (API 29+).
        for (desc, sup, methods) in [
            ("Landroid/graphics/fonts/FontStyle;", "Ljava/lang/Object;", vec![
                nm("<init>", "(II)V"), nm("getSlant", "()I"), nm("getWeight", "()I"),
                nm("equals", "(Ljava/lang/Object;)Z"), nm("hashCode", "()I"),
            ]),
            ("Landroid/graphics/fonts/Font;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("getStyle", "()Landroid/graphics/fonts/FontStyle;"),
                nm("getTtcIndex", "()I"), nm("getFontVariationSettings", "()Ljava/lang/String;"),
                nm("getFile", "()Ljava/io/File;"),
            ]),
            ("Landroid/graphics/fonts/Font$Builder;", "Ljava/lang/Object;", vec![
                nm("<init>", "(Landroid/graphics/fonts/Font;)V"),
                nm("<init>", "(Landroid/os/ParcelFileDescriptor;)V"),
                nm("<init>", "(Ljava/io/File;)V"),
                nm("<init>", "(Landroid/content/res/AssetManager;Ljava/lang/String;)V"),
                nm("build", "()Landroid/graphics/fonts/Font;"),
                nm("setFontVariationSettings", "(Ljava/lang/String;)Landroid/graphics/fonts/Font$Builder;"),
                nm("setSlant", "(I)Landroid/graphics/fonts/Font$Builder;"),
                nm("setTtcIndex", "(I)Landroid/graphics/fonts/Font$Builder;"),
                nm("setWeight", "(I)Landroid/graphics/fonts/Font$Builder;"),
            ]),
            ("Landroid/graphics/fonts/FontFamily;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("getFont", "(I)Landroid/graphics/fonts/Font;"),
                nm("getSize", "()I"),
            ]),
            ("Landroid/graphics/fonts/FontFamily$Builder;", "Ljava/lang/Object;", vec![
                nm("<init>", "(Landroid/graphics/fonts/Font;)V"),
                nm("addFont", "(Landroid/graphics/fonts/Font;)Landroid/graphics/fonts/FontFamily$Builder;"),
                nm("build", "()Landroid/graphics/fonts/FontFamily;"),
            ]),
            ("Landroid/graphics/Typeface$CustomFallbackBuilder;", "Ljava/lang/Object;", vec![
                nm("<init>", "(Landroid/graphics/fonts/FontFamily;)V"),
                nm("build", "()Landroid/graphics/Typeface;"),
                nm("setStyle", "(Landroid/graphics/fonts/FontStyle;)Landroid/graphics/Typeface$CustomFallbackBuilder;"),
            ]),
        ] {
            self.classes.entry(desc.into()).or_insert_with(|| cls(desc, Some(sup), vec![], methods));
        }
        if let Some(info) = self.classes.get_mut("Landroid/graphics/fonts/FontStyle;") {
            for (name, ty) in [("FONT_SLANT_UPRIGHT", "I"), ("FONT_SLANT_ITALIC", "I")] {
                if !info.static_fields.iter().any(|f| f.name == name) {
                    info.static_fields.push(field(name, ty));
                }
            }
        }
        self.statics.insert(("Landroid/graphics/fonts/FontStyle;".into(), "FONT_SLANT_UPRIGHT".into(), "I".into()), 0);
        self.statics.insert(("Landroid/graphics/fonts/FontStyle;".into(), "FONT_SLANT_ITALIC".into(), "I".into()), 1);
    }

    fn modern_text_of(&mut self, handle: u32) -> String {
        if handle == 0 { return String::new(); }
        if let Some(s) = self.string_value(handle) { return s.to_string(); }
        // Spanned / StringBuilder / CharSequence implementations.
        match self.call_instance(handle, "toString", "()Ljava/lang/String;", &[handle]) {
            Ok(Outcome::ReturnObject(h)) => self.string_value(h).unwrap_or("").to_string(),
            _ => String::new(),
        }
    }

    fn modern_paint_size_bold(&self, paint: u32) -> (f32, bool) {
        if paint == 0 { return (12.0, false); }
        let size = f32::from_bits(self.obj_field(paint, "Landroid/graphics/Paint;", "paintTextSize", "F"));
        let flags = self.obj_field(paint, "Landroid/graphics/Paint;", "paintFlags", "I");
        let tf = self.obj_field(paint, "Landroid/graphics/Paint;", "paintTypeface", "Landroid/graphics/Typeface;");
        let tf_bold = tf != 0 && self.obj_field(tf, "Landroid/graphics/Typeface;", "tfStyle", "I") & 1 != 0;
        (if size > 0.0 { size } else { 12.0 }, flags & 32 != 0 || tf_bold)
    }

    /// Wrapped lines as (start_char, end_char_exclusive) over the
    /// layout text, measured with the real Droid Sans advances.
    fn modern_layout_lines(&mut self, recv: u32) -> Vec<(usize, usize)> {
        let text_h = self.obj_field(recv, "Landroid/text/StaticLayout;", "mText", "Ljava/lang/CharSequence;");
        let text = self.modern_text_of(text_h);
        let paint = self.obj_field(recv, "Landroid/text/StaticLayout;", "mPaint", "Landroid/text/TextPaint;");
        let (size, bold) = self.modern_paint_size_bold(paint);
        let width = self.obj_field(recv, "Landroid/text/StaticLayout;", "mWidth", "I") as i32;
        let max_lines = self.obj_field(recv, "Landroid/text/StaticLayout;", "a2:maxLines", "I") as i32;
        let chars: Vec<char> = text.chars().collect();
        let mut lines = Vec::new();
        let mut start = 0usize;
        while start <= chars.len() {
            if max_lines > 0 && lines.len() >= max_lines as usize { break; }
            // Explicit newline ends the line.
            let mut hard_end = start;
            while hard_end < chars.len() && chars[hard_end] != '\n' { hard_end += 1; }
            if width <= 0 {
                lines.push((start, hard_end));
                if hard_end >= chars.len() { break; }
                start = hard_end + 1;
                continue;
            }
            // Greedy wrap on spaces, hard-break long words.
            let mut end = start;
            let mut last_space: Option<usize> = None;
            while end < hard_end {
                let slice: String = chars[start..=end].iter().collect();
                if gui::measure_text_width(&slice, size, bold) > width as f32 && end > start {
                    break;
                }
                if chars[end] == ' ' { last_space = Some(end); }
                end += 1;
            }
            if end >= hard_end {
                lines.push((start, hard_end));
                if hard_end >= chars.len() { break; }
                start = hard_end + 1;
            } else if let Some(sp) = last_space.filter(|sp| *sp > start) {
                lines.push((start, sp));
                start = sp + 1;
            } else {
                lines.push((start, end.max(start + 1)));
                start = end.max(start + 1);
            }
            if lines.len() > 10000 { break; }
        }
        if lines.is_empty() { lines.push((0, 0)); }
        lines
    }

    fn modern_line_height(&self, recv: u32) -> i32 {
        let paint = self.obj_field(recv, "Landroid/text/StaticLayout;", "mPaint", "Landroid/text/TextPaint;");
        let (size, _) = self.modern_paint_size_bold(paint);
        let add = f32::from_bits(self.obj_field(recv, "Landroid/text/StaticLayout;", "a2:lineSpacingAdd", "F"));
        let mult = f32::from_bits(self.obj_field(recv, "Landroid/text/StaticLayout;", "a2:lineSpacingMult", "F"));
        let base = size * 1.25;
        let h = if mult > 0.0 { base * mult + add } else { base + add };
        h.ceil().max(1.0) as i32
    }

    pub(super) fn modern_dispatch(
        &mut self,
        declaring: &str,
        recv: u32,
        args: &[u32],
        sig: &str,
        name: &str,
    ) -> Option<Result<Outcome, VmError>> {
        let own = self.object_class(recv).unwrap_or("").to_string();
        // Static methods: recv slot holds the first argument, so
        // the declaring class is the authority there.
        let class = if declaring.starts_with("Landroid/text/")
            || declaring.starts_with("Landroid/graphics/")
        {
            declaring.to_string()
        } else if own.is_empty() { declaring.to_string() } else { own.clone() };
        let is_layout = matches!(class.as_str(),
            "Landroid/text/Layout;" | "Landroid/text/StaticLayout;" | "Landroid/text/BoringLayout;")
            || self.class_is(&class, "Landroid/text/Layout;");
        // Modern enums: values/valueOf/ordinal/name from statics.
        if matches!(declaring, "Landroid/text/Layout$Alignment;" | "Landroid/graphics/BlendMode;")
            && matches!(name, "values" | "valueOf" | "ordinal" | "name")
        {
            let names: &[&str] = if declaring.contains("Alignment") {
                &["ALIGN_NORMAL", "ALIGN_OPPOSITE", "ALIGN_CENTER", "ALIGN_LEFT", "ALIGN_RIGHT"]
            } else {
                &["CLEAR", "SRC", "DST", "SRC_OVER", "DST_OVER", "SRC_IN", "DST_IN",
                  "SRC_OUT", "DST_OUT", "SRC_ATOP", "DST_ATOP", "XOR", "PLUS", "MODULATE",
                  "SCREEN", "OVERLAY", "DARKEN", "LIGHTEN", "COLOR_DODGE", "COLOR_BURN",
                  "HARD_LIGHT", "SOFT_LIGHT", "DIFFERENCE", "EXCLUSION", "MULTIPLY",
                  "HUE", "SATURATION", "COLOR", "LUMINOSITY"]
            };
            return Some((|| -> Result<Outcome, VmError> {
                Ok(match name {
                    "values" => {
                        let arr = self.alloc_array(&format!("[{declaring}"), names.len())?;
                        for (i, n) in names.iter().enumerate() {
                            let h = self.statics.get(&(declaring.into(), n.to_string(), declaring.into()))
                                .copied().unwrap_or(0);
                            let _ = self.array_set_at(arr, i, h as u64);
                        }
                        Outcome::ReturnObject(arr)
                    }
                    "valueOf" => {
                        let want = args.first().and_then(|h| self.string_value(*h)).unwrap_or("").to_string();
                        let h = self.statics.get(&(declaring.into(), want.clone(), declaring.into()))
                            .copied().unwrap_or(0);
                        if h == 0 {
                            return Err(VmError::IllegalArgument(format!("No enum constant {declaring}.{want}")));
                        }
                        Outcome::ReturnObject(h)
                    }
                    "ordinal" => Outcome::ReturnInt(
                        self.obj_field(recv, "Ljava/lang/Enum;", "ordinal", "I") as i32),
                    _ => Outcome::ReturnObject(
                        self.obj_field(recv, "Ljava/lang/Enum;", "name", "Ljava/lang/String;")),
                })
            })());
        }
        // Text direction heuristics.
        if class == "Landroid/text/TextDirectionHeuristic;" && name == "isRtl" {
            let mode = self.obj_field(recv, "Landroid/text/TextDirectionHeuristic;", "a2:mode", "I");
            let text_h = args.get(1).copied().unwrap_or(0);
            let text = self.modern_text_of(text_h);
            let start = args.get(2).copied().unwrap_or(0) as usize;
            let count = args.get(3).copied().unwrap_or(0) as usize;
            let slice: String = text.chars().skip(start).take(count).collect();
            let rtl_char = |c: char| matches!(c as u32,
                0x0590..=0x05FF | 0x0600..=0x06FF | 0x0750..=0x077F |
                0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF);
            let strong = slice.chars().find(|c| c.is_alphabetic());
            let rtl = match mode {
                0 => false, // LTR
                1 => true,  // RTL
                3 => strong.map(rtl_char).unwrap_or(true),  // FIRSTSTRONG_RTL
                4 => slice.chars().any(rtl_char),           // ANYRTL_LTR
                _ => strong.map(rtl_char).unwrap_or(false), // FIRSTSTRONG_LTR / LOCALE
            };
            return Some(Ok(Outcome::ReturnInt(i32::from(rtl))));
        }
        // StaticLayout.Builder
        if class == "Landroid/text/StaticLayout$Builder;" {
            const B: &str = "Landroid/text/StaticLayout$Builder;";
            return Some((|| -> Result<Outcome, VmError> {
                match name {
                    "obtain" => {
                        let b = self.alloc_object(B)?;
                        self.set_obj_field(b, B, "mText", "Ljava/lang/CharSequence;", args.first().copied().unwrap_or(0));
                        self.set_obj_field(b, B, "a2:start", "I", args.get(1).copied().unwrap_or(0));
                        self.set_obj_field(b, B, "a2:end", "I", args.get(2).copied().unwrap_or(0));
                        self.set_obj_field(b, B, "mPaint", "Landroid/text/TextPaint;", args.get(3).copied().unwrap_or(0));
                        self.set_obj_field(b, B, "mWidth", "I", args.get(4).copied().unwrap_or(0));
                        Ok(Outcome::ReturnObject(b))
                    }
                    "build" => {
                        let layout = self.alloc_object("Landroid/text/StaticLayout;")?;
                        for (f, ty) in [("mText", "Ljava/lang/CharSequence;"), ("mPaint", "Landroid/text/TextPaint;"),
                                        ("mWidth", "I"), ("a2:start", "I"), ("a2:end", "I"),
                                        ("a2:maxLines", "I"), ("a2:alignment", "Landroid/text/Layout$Alignment;"),
                                        ("a2:lineSpacingAdd", "F"), ("a2:lineSpacingMult", "F")] {
                            let v = self.obj_field(recv, B, f, ty);
                            self.set_obj_field(layout, "Landroid/text/StaticLayout;", f, ty, v);
                        }
                        Ok(Outcome::ReturnObject(layout))
                    }
                    "setLineSpacing" => {
                        self.set_obj_field(recv, B, "a2:lineSpacingAdd", "F", args.get(1).copied().unwrap_or(0));
                        self.set_obj_field(recv, B, "a2:lineSpacingMult", "F", args.get(2).copied().unwrap_or(0));
                        Ok(Outcome::ReturnObject(recv))
                    }
                    "setMaxLines" => {
                        self.set_obj_field(recv, B, "a2:maxLines", "I", args.get(1).copied().unwrap_or(0));
                        Ok(Outcome::ReturnObject(recv))
                    }
                    "setAlignment" => {
                        self.set_obj_field(recv, B, "a2:alignment", "Landroid/text/Layout$Alignment;", args.get(1).copied().unwrap_or(0));
                        Ok(Outcome::ReturnObject(recv))
                    }
                    _ => Ok(Outcome::ReturnObject(recv)),
                }
            })());
        }
        // BoringLayout (lo demás, como getPaint, es de Layout: más abajo).
        if class == "Landroid/text/BoringLayout;"
            && matches!(name, "isBoring" | "<init>" | "make" | "replaceOrMake")
        {
            return Some((|| -> Result<Outcome, VmError> {
                match name {
                    "isBoring" => {
                        let text = self.modern_text_of(args.first().copied().unwrap_or(0));
                        if text.contains('\n') {
                            return Ok(Outcome::ReturnObject(0));
                        }
                        let paint = args.get(1).copied().unwrap_or(0);
                        let (size, bold) = self.modern_paint_size_bold(paint);
                        let metrics = match args.iter().rev().find(|h| {
                            self.object_class(**h) == Some("Landroid/text/BoringLayout$Metrics;")
                        }) {
                            Some(h) => *h,
                            None => self.alloc_object("Landroid/text/BoringLayout$Metrics;")?,
                        };
                        let w = gui::measure_text_width(&text, size, bold).ceil() as i32;
                        let ascent = -(size * 0.9).ceil() as i32;
                        let descent = (size * 0.25).ceil() as i32;
                        for (f, v) in [("width", w), ("top", ascent), ("ascent", ascent),
                                       ("descent", descent), ("bottom", descent), ("leading", 0)] {
                            self.set_obj_field(metrics, "Landroid/text/BoringLayout$Metrics;", f, "I", v as u32);
                        }
                        Ok(Outcome::ReturnObject(metrics))
                    }
                    "<init>" | "make" | "replaceOrMake" => {
                        let target = if name == "<init>" { recv } else { self.alloc_object("Landroid/text/BoringLayout;")? };
                        let base = if name == "<init>" { 1 } else { 0 };
                        self.set_obj_field(target, "Landroid/text/StaticLayout;", "mText", "Ljava/lang/CharSequence;", args.get(base).copied().unwrap_or(0));
                        self.set_obj_field(target, "Landroid/text/StaticLayout;", "mPaint", "Landroid/text/TextPaint;", args.get(base + 1).copied().unwrap_or(0));
                        self.set_obj_field(target, "Landroid/text/StaticLayout;", "mWidth", "I", args.get(base + 2).copied().unwrap_or(0));
                        Ok(if name == "<init>" { Outcome::ReturnVoid } else { Outcome::ReturnObject(target) })
                    }
                    _ => Ok(Outcome::ReturnVoid),
                }
            })());
        }
        // Layout metrics (StaticLayout / BoringLayout / Layout).
        if is_layout {
            let line_arg = args.get(1).copied().unwrap_or(0) as i32;
            return Some((|| -> Result<Outcome, VmError> {
                let lines = self.modern_layout_lines(recv);
                let lh = self.modern_line_height(recv);
                let paint = self.obj_field(recv, "Landroid/text/StaticLayout;", "mPaint", "Landroid/text/TextPaint;");
                let (size, bold) = self.modern_paint_size_bold(paint);
                let text_h = self.obj_field(recv, "Landroid/text/StaticLayout;", "mText", "Ljava/lang/CharSequence;");
                let text = self.modern_text_of(text_h);
                let chars: Vec<char> = text.chars().collect();
                let line = line_arg.clamp(0, lines.len().saturating_sub(1) as i32) as usize;
                let (ls, le) = lines[line];
                let line_text: String = chars[ls..le].iter().collect();
                let line_w = gui::measure_text_width(&line_text, size, bold);
                let width = self.obj_field(recv, "Landroid/text/StaticLayout;", "mWidth", "I") as i32;
                Ok(match name {
                    "getLineCount" => Outcome::ReturnInt(lines.len() as i32),
                    "getHeight" => Outcome::ReturnInt(lh * lines.len() as i32),
                    "getWidth" => Outcome::ReturnInt(width),
                    "getLineStart" => Outcome::ReturnInt(ls as i32),
                    "getLineEnd" => Outcome::ReturnInt(le as i32),
                    "getLineTop" => Outcome::ReturnInt(lh * line as i32),
                    "getLineBottom" => Outcome::ReturnInt(lh * (line as i32 + 1)),
                    "getLineBaseline" => Outcome::ReturnInt(lh * line as i32 + (size * 0.9).ceil() as i32),
                    "getLineAscent" => Outcome::ReturnInt(-(size * 0.9).ceil() as i32),
                    "getLineDescent" => Outcome::ReturnInt((size * 0.25).ceil() as i32),
                    "getLineLeft" => Outcome::ReturnInt(0.0f32.to_bits() as i32),
                    "getLineRight" | "getLineWidth" | "getLineMax" =>
                        Outcome::ReturnInt(line_w.to_bits() as i32),
                    "getPrimaryHorizontal" | "getSecondaryHorizontal" => {
                        let offset = (line_arg.max(0) as usize).min(chars.len());
                        let (s, _) = lines.iter().find(|(a, b)| offset >= *a && offset <= *b).copied().unwrap_or((0, 0));
                        let slice: String = chars[s..offset].iter().collect();
                        Outcome::ReturnInt(gui::measure_text_width(&slice, size, bold).to_bits() as i32)
                    }
                    "getLineForOffset" => {
                        let offset = line_arg.max(0) as usize;
                        let idx = lines.iter().position(|(_, b)| offset <= *b).unwrap_or(lines.len() - 1);
                        Outcome::ReturnInt(idx as i32)
                    }
                    "getLineForVertical" => Outcome::ReturnInt((line_arg.max(0) / lh.max(1)).min(lines.len() as i32 - 1)),
                    "getOffsetForHorizontal" => {
                        let x = f32::from_bits(args.get(2).copied().unwrap_or(0));
                        let mut best = ls;
                        for i in ls..=le {
                            let slice: String = chars[ls..i].iter().collect();
                            if gui::measure_text_width(&slice, size, bold) <= x { best = i; } else { break; }
                        }
                        Outcome::ReturnInt(best as i32)
                    }
                    "getParagraphDirection" => Outcome::ReturnInt(1),
                    "getParagraphAlignment" => {
                        let a = self.obj_field(recv, "Landroid/text/StaticLayout;", "a2:alignment", "Landroid/text/Layout$Alignment;");
                        Outcome::ReturnObject(if a != 0 { a } else {
                            self.statics.get(&("Landroid/text/Layout$Alignment;".into(), "ALIGN_NORMAL".into(),
                                               "Landroid/text/Layout$Alignment;".into())).copied().unwrap_or(0)
                        })
                    }
                    "getText" => Outcome::ReturnObject(text_h),
                    "getPaint" => Outcome::ReturnObject(paint),
                    "draw" => {
                        // Draw each wrapped line on the canvas.
                        let canvas = args.get(1).copied().unwrap_or(0);
                        if canvas != 0 && paint != 0 {
                            for (i, (a, b)) in lines.iter().enumerate() {
                                let slice: String = chars[*a..*b].iter().collect();
                                if slice.is_empty() { continue; }
                                let sh = self.alloc_string(&slice);
                                let y = (lh * i as i32) as f32 + size * 0.9;
                                let _ = self.call_instance(canvas, "drawText",
                                    "(Ljava/lang/String;FFLandroid/graphics/Paint;)V",
                                    &[canvas, sh, 0.0f32.to_bits(), y.to_bits(), paint]);
                            }
                        }
                        Outcome::ReturnVoid
                    }
                    "isFallbackLineSpacingEnabled" | "isRtlCharAt" => Outcome::ReturnInt(0),
                    "getTopPadding" | "getBottomPadding" | "getEllipsisCount" => Outcome::ReturnInt(0),
                    "getEllipsisStart" => Outcome::ReturnInt(-1),
                    "<init>" => Outcome::ReturnVoid,
                    _ if sig.ends_with(")V") => Outcome::ReturnVoid,
                    _ if sig.ends_with(")F") => Outcome::ReturnInt(0.0f32.to_bits() as i32),
                    _ if sig.ends_with(")I") || sig.ends_with(")Z") => Outcome::ReturnInt(0),
                    _ => Outcome::ReturnObject(0),
                })
            })());
        }
        // LineBreakConfig builder
        if class.starts_with("Landroid/graphics/text/LineBreakConfig") {
            return Some(Ok(match name {
                "build" => {
                    let h = self.alloc_object("Landroid/graphics/text/LineBreakConfig;").unwrap_or(0);
                    Outcome::ReturnObject(h)
                }
                "getLineBreakStyle" | "getLineBreakWordStyle" => Outcome::ReturnInt(0),
                "<init>" => Outcome::ReturnVoid,
                _ => Outcome::ReturnObject(recv),
            }));
        }
        // Grapheme boundaries: char boundaries (declared simple;
        // combining sequences still advance one char at a time).
        if class == "Landroid/text/GraphemeClusterSegmentFinder;" || class == "Landroid/text/SegmentFinder;" {
            let pos = args.get(1).copied().unwrap_or(0) as i32;
            return Some(Ok(match name {
                "nextEndBoundary" | "nextStartBoundary" => Outcome::ReturnInt(pos + 1),
                "previousEndBoundary" | "previousStartBoundary" => Outcome::ReturnInt((pos - 1).max(0)),
                _ => Outcome::ReturnVoid,
            }));
        }
        // RenderNode / Picture / Outline / Insets / effects.
        if matches!(class.as_str(),
            "Landroid/graphics/RenderNode;" | "Landroid/graphics/Picture;" |
            "Landroid/graphics/Outline;" | "Landroid/graphics/Insets;" |
            "Landroid/graphics/RenderEffect;" | "Landroid/graphics/RuntimeShader;" |
            "Landroid/graphics/BlendModeColorFilter;")
        {
            return Some((|| -> Result<Outcome, VmError> {
                Ok(match name {
                    "beginRecording" if class == "Landroid/graphics/RenderNode;" => {
                        Outcome::ReturnObject(self.render_node_begin(recv, args)?)
                    }
                    "endRecording" if class == "Landroid/graphics/RenderNode;" => {
                        self.render_node_end(recv);
                        Outcome::ReturnVoid
                    }
                    "discardDisplayList" if class == "Landroid/graphics/RenderNode;" => {
                        self.render_node_discard(recv);
                        Outcome::ReturnVoid
                    }
                    "setAlpha" | "setTranslationX" | "setTranslationY" | "setScaleX" | "setScaleY"
                    | "setPivotX" | "setPivotY" | "setClipToBounds"
                        if class == "Landroid/graphics/RenderNode;" =>
                    {
                        // Stored as f32 bits + a set flag (unset = AOSP default).
                        let v = args.get(1).copied().unwrap_or(0);
                        self.set_obj_field(recv, &class, &format!("a2:{name}"), "I", v);
                        self.set_obj_field(recv, &class, &format!("a2:{name}:set"), "I", 1);
                        Outcome::ReturnInt(1)
                    }
                    "getAlpha" | "getTranslationX" | "getTranslationY" | "getScaleX" | "getScaleY"
                    | "getPivotX" | "getPivotY"
                        if class == "Landroid/graphics/RenderNode;" =>
                    {
                        let key = format!("a2:set{}", &name[3..]);
                        let default = if matches!(name, "getAlpha" | "getScaleX" | "getScaleY") { 1.0f32 } else { 0.0 };
                        Outcome::ReturnInt(self.render_node_f(recv, &key[..], default).to_bits() as i32)
                    }
                    "offsetLeftAndRight" | "offsetTopAndBottom" if class == "Landroid/graphics/RenderNode;" => {
                        let d = args.get(1).copied().unwrap_or(0) as i32;
                        let f = if name == "offsetLeftAndRight" { "a2:left" } else { "a2:top" };
                        let cur = self.obj_field(recv, &class, f, "I") as i32;
                        self.set_obj_field(recv, &class, f, "I", (cur + d) as u32);
                        Outcome::ReturnInt(1)
                    }
                    "getLeft" | "getTop" if class == "Landroid/graphics/RenderNode;" => Outcome::ReturnInt(
                        self.obj_field(recv, &class, if name == "getLeft" { "a2:left" } else { "a2:top" }, "I") as i32),
                    "beginRecording" => {
                        let w = args.get(1).copied().unwrap_or(0);
                        let h = args.get(2).copied().unwrap_or(0);
                        self.set_obj_field(recv, &class, "a2:width", "I", w);
                        self.set_obj_field(recv, &class, "a2:height", "I", h);
                        let canvas_cls = if class == "Landroid/graphics/RenderNode;" {
                            "Landroid/graphics/RecordingCanvas;"
                        } else { "Landroid/graphics/Canvas;" };
                        let canvas = self.alloc_object(canvas_cls)?;
                        self.set_obj_field(recv, &class, "a2:canvas", "Landroid/graphics/Canvas;", canvas);
                        Outcome::ReturnObject(canvas)
                    }
                    "endRecording" | "discardDisplayList" => {
                        self.set_obj_field(recv, &class, "a2:hasDisplayList", "Z", u32::from(name == "endRecording"));
                        Outcome::ReturnVoid
                    }
                    "hasDisplayList" => Outcome::ReturnInt(
                        self.obj_field(recv, &class, "a2:hasDisplayList", "Z") as i32),
                    "isValid" => Outcome::ReturnInt(1),
                    "getWidth" => Outcome::ReturnInt(self.obj_field(recv, &class, "a2:width", "I") as i32),
                    "getHeight" => Outcome::ReturnInt(self.obj_field(recv, &class, "a2:height", "I") as i32),
                    "setPosition" | "setLeftTopRightBottom" => {
                        let l = args.get(1).copied().unwrap_or(0) as i32;
                        let t = args.get(2).copied().unwrap_or(0) as i32;
                        let r = args.get(3).copied().unwrap_or(0) as i32;
                        let b = args.get(4).copied().unwrap_or(0) as i32;
                        self.set_obj_field(recv, &class, "a2:width", "I", (r - l).max(0) as u32);
                        self.set_obj_field(recv, &class, "a2:height", "I", (b - t).max(0) as u32);
                        self.set_obj_field(recv, &class, "a2:left", "I", l as u32);
                        self.set_obj_field(recv, &class, "a2:top", "I", t as u32);
                        Outcome::ReturnInt(1)
                    }
                    "of" if class == "Landroid/graphics/Insets;" && sig == "(IIII)Landroid/graphics/Insets;" => {
                        let h = self.alloc_object("Landroid/graphics/Insets;")?;
                        for (i, f) in ["left", "top", "right", "bottom"].iter().enumerate() {
                            self.set_obj_field(h, "Landroid/graphics/Insets;", f, "I", args.get(i).copied().unwrap_or(0));
                        }
                        Outcome::ReturnObject(h)
                    }
                    "canClip" | "isEmpty" => Outcome::ReturnInt(0),
                    "getAlpha" | "getRadius" => Outcome::ReturnInt(0.0f32.to_bits() as i32),
                    "getColor" => Outcome::ReturnInt(self.obj_field(recv, &class, "a2:color", "I") as i32),
                    "getMode" => Outcome::ReturnObject(self.obj_field(recv, &class, "a2:mode", "Landroid/graphics/BlendMode;")),
                    "<init>" => {
                        if class == "Landroid/graphics/BlendModeColorFilter;" {
                            self.set_obj_field(recv, &class, "a2:color", "I", args.get(1).copied().unwrap_or(0));
                            self.set_obj_field(recv, &class, "a2:mode", "Landroid/graphics/BlendMode;", args.get(2).copied().unwrap_or(0));
                        }
                        Outcome::ReturnVoid
                    }
                    _ if sig.ends_with(")Landroid/graphics/RenderEffect;") => {
                        let h = self.alloc_object("Landroid/graphics/RenderEffect;")?;
                        Outcome::ReturnObject(h)
                    }
                    _ if sig.ends_with(")Z") => Outcome::ReturnInt(1),
                    _ if sig.ends_with(")V") => Outcome::ReturnVoid,
                    _ => Outcome::ReturnObject(0),
                })
            })());
        }
        // Fonts.
        if class.starts_with("Landroid/graphics/fonts/") || class == "Landroid/graphics/Typeface$CustomFallbackBuilder;" {
            return Some((|| -> Result<Outcome, VmError> {
                Ok(match (class.as_str(), name) {
                    ("Landroid/graphics/fonts/FontStyle;", "<init>") => {
                        self.set_obj_field(recv, &class, "a2:weight", "I", args.get(1).copied().unwrap_or(400));
                        self.set_obj_field(recv, &class, "a2:slant", "I", args.get(2).copied().unwrap_or(0));
                        Outcome::ReturnVoid
                    }
                    ("Landroid/graphics/fonts/FontStyle;", "getWeight") =>
                        Outcome::ReturnInt(self.obj_field(recv, &class, "a2:weight", "I") as i32),
                    ("Landroid/graphics/fonts/FontStyle;", "getSlant") =>
                        Outcome::ReturnInt(self.obj_field(recv, &class, "a2:slant", "I") as i32),
                    ("Landroid/graphics/fonts/Font;", "getStyle") => {
                        let existing = self.obj_field(recv, &class, "a2:style", "Landroid/graphics/fonts/FontStyle;");
                        if existing != 0 { Outcome::ReturnObject(existing) } else {
                            let h = self.alloc_object("Landroid/graphics/fonts/FontStyle;")?;
                            self.set_obj_field(h, "Landroid/graphics/fonts/FontStyle;", "a2:weight", "I",
                                self.obj_field(recv, &class, "a2:weight", "I"));
                            self.set_obj_field(recv, &class, "a2:style", "Landroid/graphics/fonts/FontStyle;", h);
                            Outcome::ReturnObject(h)
                        }
                    }
                    ("Landroid/graphics/fonts/Font$Builder;", "build") => {
                        let h = self.alloc_object("Landroid/graphics/fonts/Font;")?;
                        self.set_obj_field(h, "Landroid/graphics/fonts/Font;", "a2:weight", "I",
                            self.obj_field(recv, &class, "a2:weight", "I"));
                        Outcome::ReturnObject(h)
                    }
                    ("Landroid/graphics/fonts/FontFamily$Builder;", "build") => {
                        let h = self.alloc_object("Landroid/graphics/fonts/FontFamily;")?;
                        self.set_obj_field(h, "Landroid/graphics/fonts/FontFamily;", "a2:font0", "Landroid/graphics/fonts/Font;",
                            self.obj_field(recv, &class, "a2:font0", "Landroid/graphics/fonts/Font;"));
                        self.set_obj_field(h, "Landroid/graphics/fonts/FontFamily;", "a2:size", "I",
                            self.obj_field(recv, &class, "a2:size", "I").max(1));
                        Outcome::ReturnObject(h)
                    }
                    ("Landroid/graphics/fonts/FontFamily;", "getSize") =>
                        Outcome::ReturnInt((self.obj_field(recv, &class, "a2:size", "I") as i32).max(1)),
                    ("Landroid/graphics/fonts/FontFamily;", "getFont") =>
                        Outcome::ReturnObject(self.obj_field(recv, &class, "a2:font0", "Landroid/graphics/fonts/Font;")),
                    ("Landroid/graphics/Typeface$CustomFallbackBuilder;", "build") => {
                        let h = self.alloc_object("Landroid/graphics/Typeface;")?;
                        Outcome::ReturnObject(h)
                    }
                    (_, "<init>") => {
                        if class.ends_with("Builder;") {
                            let first = args.get(1).copied().unwrap_or(0);
                            if self.object_class(first) == Some("Landroid/graphics/fonts/Font;") {
                                self.set_obj_field(recv, &class, "a2:font0", "Landroid/graphics/fonts/Font;", first);
                                self.set_obj_field(recv, &class, "a2:size", "I", 1);
                            }
                        }
                        Outcome::ReturnVoid
                    }
                    _ if sig.ends_with(")V") => Outcome::ReturnVoid,
                    _ if sig.ends_with(")I") || sig.ends_with(")Z") => Outcome::ReturnInt(0),
                    _ => Outcome::ReturnObject(recv),
                })
            })());
        }
        // Modern Paint / Canvas additions.
        if (class == "Landroid/graphics/Paint;" || class == "Landroid/text/TextPaint;")
            && matches!(name, "clearShadowLayer" | "getColorLong" | "hasGlyph" | "setBlendMode"
                | "getBlendMode" | "getFontMetricsInt" | "getFontMetrics" | "getTextRunAdvances"
                | "getTextRunCursor")
        {
            return Some((|| -> Result<Outcome, VmError> {
                let (size, bold) = self.modern_paint_size_bold(recv);
                Ok(match name {
                    "clearShadowLayer" => {
                        self.set_obj_field(recv, "Landroid/graphics/Paint;", "paintShadowRadius", "F", 0);
                        Outcome::ReturnVoid
                    }
                    "getColorLong" => Outcome::ReturnWide(
                        self.obj_field(recv, "Landroid/graphics/Paint;", "paintColor", "I") as i64),
                    "hasGlyph" => Outcome::ReturnInt(1),
                    "setBlendMode" => {
                        self.set_obj_field(recv, "Landroid/graphics/Paint;", "a2:blendMode",
                            "Landroid/graphics/BlendMode;", args.get(1).copied().unwrap_or(0));
                        Outcome::ReturnVoid
                    }
                    "getBlendMode" => Outcome::ReturnObject(
                        self.obj_field(recv, "Landroid/graphics/Paint;", "a2:blendMode", "Landroid/graphics/BlendMode;")),
                    "getFontMetricsInt" => {
                        let ascent = -(size * 0.9).ceil() as i32;
                        let descent = (size * 0.25).ceil() as i32;
                        // (FontMetricsInt)I fills the argument if given
                        // (null allowed, AOSP) and returns the line
                        // spacing; ()FontMetricsInt returns a new object.
                        let returns_int = sig.ends_with(")I");
                        let h = if returns_int {
                            args.get(1).copied().unwrap_or(0)
                        } else {
                            self.alloc_object("Landroid/graphics/Paint$FontMetricsInt;")?
                        };
                        if h != 0 {
                            for (f, v) in [("top", ascent), ("ascent", ascent), ("descent", descent),
                                           ("bottom", descent), ("leading", 0)] {
                                self.set_obj_field(h, "Landroid/graphics/Paint$FontMetricsInt;", f, "I", v as u32);
                            }
                        }
                        if returns_int { Outcome::ReturnInt(descent - ascent) } else { Outcome::ReturnObject(h) }
                    }
                    "getFontMetrics" => {
                        let ascent = -size * 0.9;
                        let descent = size * 0.25;
                        let target = if args.len() > 1 { args.get(1).copied().unwrap_or(0) } else { 0 };
                        let h = if target != 0 { target } else {
                            self.alloc_object("Landroid/graphics/Paint$FontMetrics;")?
                        };
                        for (f, v) in [("top", ascent), ("ascent", ascent), ("descent", descent),
                                       ("bottom", descent), ("leading", 0.0f32)] {
                            self.set_obj_field(h, "Landroid/graphics/Paint$FontMetrics;", f, "F", v.to_bits());
                        }
                        if target != 0 { Outcome::ReturnInt((descent - ascent).to_bits() as i32) }
                        else { Outcome::ReturnObject(h) }
                    }
                    "getTextRunAdvances" => {
                        let text = self.modern_text_of(args.get(1).copied().unwrap_or(0));
                        let start = args.get(2).copied().unwrap_or(0) as usize;
                        let end = args.get(3).copied().unwrap_or(0) as usize;
                        let slice: String = text.chars().skip(start).take(end.saturating_sub(start)).collect();
                        Outcome::ReturnInt(gui::measure_text_width(&slice, size, bold).to_bits() as i32)
                    }
                    "getTextRunCursor" => Outcome::ReturnInt(args.get(2).copied().unwrap_or(0) as i32),
                    _ => Outcome::ReturnVoid,
                })
            })());
        }
        if (class == "Landroid/graphics/Canvas;" || class == "Landroid/graphics/RecordingCanvas;")
            && matches!(name, "isHardwareAccelerated" | "getMaximumBitmapWidth" | "getMaximumBitmapHeight"
                | "clipOutPath" | "clipOutRect" | "disableZ" | "enableZ" | "setDrawFilter"
                | "getDrawFilter" | "drawTextRun" | "drawPosText" | "drawRenderNode"
                | "drawPicture" | "drawDoubleRoundRect")
        {
            return Some((|| -> Result<Outcome, VmError> {
                Ok(match name {
                    // Modern apps (Compose GraphicsLayer) draw through
                    // RenderNode + drawRenderNode when accelerated, as on
                    // every API 29+ device; RenderNode is software-backed
                    // here. Older profiles keep the software path.
                    // El motor web, en cambio, dibuja en memoria: ver web17.rs.
                    "isHardwareAccelerated" => Outcome::ReturnInt(
                        (self.api_profile == crate::profile::ApiProfile::Android17 && !self.called_by_web_engine()) as i32),
                    "getMaximumBitmapWidth" | "getMaximumBitmapHeight" => Outcome::ReturnInt(16384),
                    "clipOutPath" | "clipOutRect" => Outcome::ReturnInt(1),
                    "disableZ" | "enableZ" | "setDrawFilter" => Outcome::ReturnVoid,
                    "getDrawFilter" => Outcome::ReturnObject(0),
                    "drawTextRun" => {
                        // (CharSequence, start, end, contextStart, contextEnd, x, y, isRtl, paint)
                        let text = self.modern_text_of(args.get(1).copied().unwrap_or(0));
                        let start = args.get(2).copied().unwrap_or(0) as usize;
                        let end = args.get(3).copied().unwrap_or(0) as usize;
                        let slice: String = text.chars().skip(start).take(end.saturating_sub(start)).collect();
                        let sh = self.alloc_string(&slice);
                        let x = args.get(6).copied().unwrap_or(0);
                        let y = args.get(7).copied().unwrap_or(0);
                        let paint = args.get(9).copied().unwrap_or(0);
                        let _ = self.call_instance(recv, "drawText",
                            "(Ljava/lang/String;FFLandroid/graphics/Paint;)V",
                            &[recv, sh, x, y, paint]);
                        Outcome::ReturnVoid
                    }
                    "drawPosText" => Outcome::ReturnVoid,
                    "drawRenderNode" => {
                        self.draw_render_node(recv, args.get(1).copied().unwrap_or(0));
                        Outcome::ReturnVoid
                    }
                    "drawPicture" | "drawDoubleRoundRect" => {
                        self.log_framework(format!("Canvas.{name}: contenido grabado no reproducido todavía (declarado)"));
                        Outcome::ReturnVoid
                    }
                    _ => Outcome::ReturnVoid,
                })
            })());
        }

        None
    }
}

impl Vm {
    pub(super) fn register_modern_platform(&mut self) {
        self.register_reflect_types();
        self.register_executor17();
        self.register_signatures17();
        self.register_broadcasts17();
        self.register_streams17();
        self.register_providers17();
        self.register_lrucache();
        self.register_values17();
        self.register_loopers17();
        self.register_forms();
        self.register_sync17();
        self.register_textio17();
        self.register_users17();
        self.register_toolbar17();
        self.register_java17();
        self.register_motion17();
        self.register_gestures17();
        self.register_keys17();
        self.register_display17();
        self.register_dom();
        self.register_message_format();
        self.register_nio17();
        #[cfg(feature = "tls")]
        self.register_tls17();
        for (desc, sup, methods) in [
            ("Landroid/util/Size;", "Ljava/lang/Object;", vec![
                nm("<init>", "(II)V"), nm("getWidth", "()I"), nm("getHeight", "()I"),
                nm("equals", "(Ljava/lang/Object;)Z"), nm("hashCode", "()I"),
                nm("toString", "()Ljava/lang/String;"),
                sm("parseSize", "(Ljava/lang/String;)Landroid/util/Size;"),
            ]),
            ("Landroid/util/SizeF;", "Ljava/lang/Object;", vec![
                nm("<init>", "(FF)V"), nm("getWidth", "()F"), nm("getHeight", "()F"),
                nm("equals", "(Ljava/lang/Object;)Z"), nm("hashCode", "()I"),
                nm("toString", "()Ljava/lang/String;"),
                sm("parseSizeF", "(Ljava/lang/String;)Landroid/util/SizeF;"),
            ]),
            ("Landroid/os/Trace;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"),
                sm("beginSection", "(Ljava/lang/String;)V"),
                sm("endSection", "()V"),
                sm("beginAsyncSection", "(Ljava/lang/String;I)V"),
                sm("endAsyncSection", "(Ljava/lang/String;I)V"),
                sm("setCounter", "(Ljava/lang/String;J)V"),
                sm("isEnabled", "()Z"),
                sm("isTagEnabled", "(J)Z"),
            ]),
            ("Landroid/os/ext/SdkExtensions;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), sm("getExtensionVersion", "(I)I"),
                sm("getAllExtensionVersions", "()Ljava/util/Map;"),
            ]),
            ("Landroid/os/CancellationSignal;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("cancel", "()V"), nm("isCanceled", "()Z"),
                nm("setOnCancelListener", "(Landroid/os/CancellationSignal$OnCancelListener;)V"),
                nm("throwIfCanceled", "()V"),
            ]),
            ("Landroid/os/CancellationSignal$OnCancelListener;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("onCancel", "()V"),
            ]),
            ("Landroid/os/BaseBundle;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("containsKey", "(Ljava/lang/String;)Z"),
                nm("get", "(Ljava/lang/String;)Ljava/lang/Object;"),
                nm("getBoolean", "(Ljava/lang/String;)Z"), nm("getBoolean", "(Ljava/lang/String;Z)Z"),
                nm("getInt", "(Ljava/lang/String;)I"), nm("getInt", "(Ljava/lang/String;I)I"),
                nm("getLong", "(Ljava/lang/String;)J"), nm("getLong", "(Ljava/lang/String;J)J"),
                nm("getString", "(Ljava/lang/String;)Ljava/lang/String;"),
                nm("getString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
                nm("isEmpty", "()Z"), nm("keySet", "()Ljava/util/Set;"), nm("size", "()I"),
                nm("putBoolean", "(Ljava/lang/String;Z)V"), nm("putInt", "(Ljava/lang/String;I)V"),
                nm("putLong", "(Ljava/lang/String;J)V"), nm("putString", "(Ljava/lang/String;Ljava/lang/String;)V"),
                nm("remove", "(Ljava/lang/String;)V"), nm("clear", "()V"),
            ]),
            ("Landroid/os/PersistableBundle;", "Landroid/os/BaseBundle;", vec![
                nm("<init>", "()V"), nm("<init>", "(I)V"),
                nm("getPersistableBundle", "(Ljava/lang/String;)Landroid/os/PersistableBundle;"),
                nm("putPersistableBundle", "(Ljava/lang/String;Landroid/os/PersistableBundle;)V"),
                nm("deepCopy", "()Landroid/os/PersistableBundle;"),
            ]),
            ("Landroid/os/StrictMode;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"),
                sm("getVmPolicy", "()Landroid/os/StrictMode$VmPolicy;"),
                sm("setVmPolicy", "(Landroid/os/StrictMode$VmPolicy;)V"),
                sm("getThreadPolicy", "()Landroid/os/StrictMode$ThreadPolicy;"),
                sm("setThreadPolicy", "(Landroid/os/StrictMode$ThreadPolicy;)V"),
                sm("noteSlowCall", "(Ljava/lang/String;)V"),
                sm("allowThreadDiskReads", "()Landroid/os/StrictMode$ThreadPolicy;"),
                sm("allowThreadDiskWrites", "()Landroid/os/StrictMode$ThreadPolicy;"),
            ]),
            ("Landroid/os/StrictMode$VmPolicy;", "Ljava/lang/Object;", vec![nm("<init>", "()V")]),
            ("Landroid/os/StrictMode$ThreadPolicy;", "Ljava/lang/Object;", vec![nm("<init>", "()V")]),
            ("Landroid/os/StrictMode$VmPolicy$Builder;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("<init>", "(Landroid/os/StrictMode$VmPolicy;)V"),
                nm("build", "()Landroid/os/StrictMode$VmPolicy;"),
                nm("permitUnsafeIntentLaunch", "()Landroid/os/StrictMode$VmPolicy$Builder;"),
                nm("detectAll", "()Landroid/os/StrictMode$VmPolicy$Builder;"),
                nm("penaltyLog", "()Landroid/os/StrictMode$VmPolicy$Builder;"),
                nm("penaltyDeath", "()Landroid/os/StrictMode$VmPolicy$Builder;"),
            ]),
            ("Landroid/view/Choreographer;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"),
                sm("getInstance", "()Landroid/view/Choreographer;"),
                nm("postFrameCallback", "(Landroid/view/Choreographer$FrameCallback;)V"),
                nm("postFrameCallbackDelayed", "(Landroid/view/Choreographer$FrameCallback;J)V"),
                nm("removeFrameCallback", "(Landroid/view/Choreographer$FrameCallback;)V"),
                nm("getFrameTimeNanos", "()J"), nm("getFrameTime", "()J"),
            ]),
            ("Landroid/view/Choreographer$FrameCallback;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("doFrame", "(J)V"),
            ]),
            ("Landroid/view/Display;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("getRealSize", "(Landroid/graphics/Point;)V"),
                nm("getSize", "(Landroid/graphics/Point;)V"),
                nm("getWidth", "()I"), nm("getHeight", "()I"),
                nm("getDisplayId", "()I"), nm("getRotation", "()I"),
                nm("getRefreshRate", "()F"), nm("getState", "()I"),
                nm("getRoundedCorner", "(I)Landroid/view/RoundedCorner;"),
                nm("getCutout", "()Landroid/view/DisplayCutout;"),
                nm("isHdr", "()Z"),
            ]),
            ("Landroid/view/RoundedCorner;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("getCenter", "()Landroid/graphics/Point;"),
                nm("getPosition", "()I"), nm("getRadius", "()I"),
            ]),
            ("Landroid/view/DisplayCutout;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("getBoundingRects", "()Ljava/util/List;"),
                nm("getCutoutPath", "()Landroid/graphics/Path;"),
                nm("getSafeInsetBottom", "()I"), nm("getSafeInsetLeft", "()I"),
                nm("getSafeInsetRight", "()I"), nm("getSafeInsetTop", "()I"),
                nm("getWaterfallInsets", "()Landroid/graphics/Insets;"),
                nm("hashCode", "()I"), nm("equals", "(Ljava/lang/Object;)Z"),
            ]),
            ("Landroid/view/WindowInsets;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("<init>", "(Landroid/view/WindowInsets;)V"),
                nm("consumeDisplayCutout", "()Landroid/view/WindowInsets;"),
                nm("consumeStableInsets", "()Landroid/view/WindowInsets;"),
                nm("consumeSystemWindowInsets", "()Landroid/view/WindowInsets;"),
                nm("getBoundingRects", "(I)Ljava/util/List;"),
                nm("getBoundingRectsIgnoringVisibility", "(I)Ljava/util/List;"),
                nm("getDisplayCutout", "()Landroid/view/DisplayCutout;"),
                nm("getInsets", "(I)Landroid/graphics/Insets;"),
                nm("getInsetsIgnoringVisibility", "(I)Landroid/graphics/Insets;"),
                nm("getMandatorySystemGestureInsets", "()Landroid/graphics/Insets;"),
                nm("getRoundedCorner", "(I)Landroid/view/RoundedCorner;"),
                nm("getStableInsetBottom", "()I"), nm("getStableInsetLeft", "()I"),
                nm("getStableInsetRight", "()I"), nm("getStableInsetTop", "()I"),
                nm("getSystemGestureInsets", "()Landroid/graphics/Insets;"),
                nm("getSystemWindowInsetBottom", "()I"), nm("getSystemWindowInsetLeft", "()I"),
                nm("getSystemWindowInsetRight", "()I"), nm("getSystemWindowInsetTop", "()I"),
                nm("getTappableElementInsets", "()Landroid/graphics/Insets;"),
                nm("hashCode", "()I"), nm("inset", "(IIII)Landroid/view/WindowInsets;"),
                nm("isConsumed", "()Z"), nm("isRound", "()Z"), nm("isVisible", "(I)Z"),
                nm("equals", "(Ljava/lang/Object;)Z"),
            ]),
            ("Landroid/view/WindowInsets$Builder;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("<init>", "(Landroid/view/WindowInsets;)V"),
                nm("build", "()Landroid/view/WindowInsets;"),
                nm("setInsets", "(ILandroid/graphics/Insets;)Landroid/view/WindowInsets$Builder;"),
                nm("setVisible", "(IZ)Landroid/view/WindowInsets$Builder;"),
                nm("setDisplayCutout", "(Landroid/view/DisplayCutout;)Landroid/view/WindowInsets$Builder;"),
            ]),
            ("Landroid/view/WindowInsets$Type;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"),
                sm("statusBars", "()I"), sm("navigationBars", "()I"),
                sm("captionBar", "()I"), sm("ime", "()I"),
                sm("systemGestures", "()I"), sm("mandatorySystemGestures", "()I"),
                sm("tappableElement", "()I"), sm("displayCutout", "()I"),
                sm("systemBars", "()I"),
            ]),
            ("Landroid/view/WindowInsetsController;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("hide", "(I)V"), nm("show", "(I)V"),
                nm("setSystemBarsAppearance", "(II)V"), nm("getSystemBarsAppearance", "()I"),
                nm("setSystemBarsBehavior", "(I)V"), nm("getSystemBarsBehavior", "()I"),
                nm("addOnControllableInsetsChangedListener", "(Landroid/view/WindowInsetsController$OnControllableInsetsChangedListener;)V"),
                nm("removeOnControllableInsetsChangedListener", "(Landroid/view/WindowInsetsController$OnControllableInsetsChangedListener;)V"),
            ]),
            ("Landroid/app/ActivityThread;", "Ljava/lang/Object;", vec![
                sm("currentProcessName", "()Ljava/lang/String;"), sm("currentPackageName", "()Ljava/lang/String;"),
            ]),
            // Interna: las apps solo preguntan por estos métodos para saber que
            // el aparato es de 64 bits; las direcciones no salen de los búferes.
            ("Llibcore/io/Memory;", "Ljava/lang/Object;", vec![
                sm("peekByte", "(J)B"), sm("pokeByte", "(JB)V"),
                sm("peekInt", "(JZ)I"), sm("pokeInt", "(JIZ)V"),
                sm("peekLong", "(JZ)J"), sm("pokeLong", "(JJZ)V"),
                sm("peekByteArray", "(J[BII)V"), sm("pokeByteArray", "(J[BII)V"),
            ]),
            ("Landroid/window/OnBackInvokedDispatcher;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"),
                nm("registerOnBackInvokedCallback", "(ILandroid/window/OnBackInvokedCallback;)V"),
                nm("unregisterOnBackInvokedCallback", "(Landroid/window/OnBackInvokedCallback;)V"),
            ]),
            ("Landroid/window/OnBackInvokedCallback;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("onBackInvoked", "()V"),
            ]),
            ("Landroid/app/AppComponentFactory;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"),
                nm("instantiateActivity", "(Ljava/lang/ClassLoader;Ljava/lang/String;Landroid/content/Intent;)Landroid/app/Activity;"),
                nm("instantiateApplication", "(Ljava/lang/ClassLoader;Ljava/lang/String;)Landroid/app/Application;"),
                nm("instantiateService", "(Ljava/lang/ClassLoader;Ljava/lang/String;Landroid/content/Intent;)Landroid/app/Service;"),
                nm("instantiateReceiver", "(Ljava/lang/ClassLoader;Ljava/lang/String;Landroid/content/Intent;)Landroid/content/BroadcastReceiver;"),
                nm("instantiateProvider", "(Ljava/lang/ClassLoader;Ljava/lang/String;)Landroid/content/ContentProvider;"),
                nm("instantiateClassLoader", "(Ljava/lang/ClassLoader;Landroid/content/pm/ApplicationInfo;)Ljava/lang/ClassLoader;"),
            ]),
            ("Landroid/app/DragAndDropPermissions;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("release", "()V"),
            ]),
            ("Landroid/app/PictureInPictureUiState;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("isStashed", "()Z"), nm("isTransitioningToPip", "()Z"),
            ]),
            ("Landroid/app/ActivityOptions;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), sm("makeBasic", "()Landroid/app/ActivityOptions;"),
                nm("toBundle", "()Landroid/os/Bundle;"),
                nm("setAllowPassThroughOnTouchOutside", "(Z)V"),
                nm("setPendingIntentBackgroundActivityStartMode", "(I)Landroid/app/ActivityOptions;"),
                nm("setShareIdentityEnabled", "(Z)Landroid/app/ActivityOptions;"),
                nm("setOverrideTaskTransition", "(Z)Landroid/app/ActivityOptions;"),
                sm("makeCustomAnimation", "(Landroid/content/Context;II)Landroid/app/ActivityOptions;"),
            ]),
            ("Landroid/app/BroadcastOptions;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), sm("makeBasic", "()Landroid/app/BroadcastOptions;"),
                nm("toBundle", "()Landroid/os/Bundle;"),
                nm("setShareIdentityEnabled", "(Z)Landroid/app/BroadcastOptions;"),
            ]),
            ("Landroid/view/FocusFinder;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), sm("getInstance", "()Landroid/view/FocusFinder;"),
                nm("findNextFocus", "(Landroid/view/ViewGroup;Landroid/view/View;I)Landroid/view/View;"),
                nm("findNextFocusFromRect", "(Landroid/view/ViewGroup;Landroid/graphics/Rect;I)Landroid/view/View;"),
            ]),
            ("Landroid/view/PointerIcon;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"),
                sm("getSystemIcon", "(Landroid/content/Context;I)Landroid/view/PointerIcon;"),
                nm("getType", "()I"),
            ]),
            ("Landroid/view/ViewOutlineProvider;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"),
                nm("getOutline", "(Landroid/view/View;Landroid/graphics/Outline;)V"),
            ]),
            ("Landroid/view/WindowId;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("isFocused", "()Z"),
            ]),
            ("Lcom/android/internal/policy/DecorView;", "Landroid/widget/FrameLayout;", vec![
                nm("<init>", "(Landroid/content/Context;)V"),
            ]),
            ("Landroid/view/autofill/AutofillId;", "Ljava/lang/Object;", vec![nm("<init>", "()V")]),
            ("Landroid/view/accessibility/AccessibilityNodeInfo;", "Ljava/lang/Object;", vec![nm("<init>", "()V")]),
            ("Landroid/view/accessibility/AccessibilityNodeProvider;", "Ljava/lang/Object;", vec![nm("<init>", "()V")]),
            ("Landroid/view/KeyEvent$DispatcherState;", "Ljava/lang/Object;", vec![
                nm("<init>", "()V"), nm("isTracking", "(Landroid/view/KeyEvent;)Z"),
                nm("startTracking", "(Landroid/view/KeyEvent;Ljava/lang/Object;)V"),
                nm("handleUpEvent", "(Landroid/view/KeyEvent;)V"), nm("reset", "(Landroid/view/KeyEvent;)V"),
            ]),
        ] {
            self.classes.entry(desc.into()).or_insert_with(|| cls(desc, Some(sup), vec![], methods));
        }
        if let Some(info) = self.classes.get_mut("Landroid/view/WindowInsets;") {
            if !info.static_fields.iter().any(|f| f.name == "CONSUMED") {
                info.static_fields.push(field("CONSUMED", "Landroid/view/WindowInsets;"));
            }
        }
        if !self.statics.contains_key(&("Landroid/view/WindowInsets;".into(), "CONSUMED".into(), "Landroid/view/WindowInsets;".into())) {
            if let Ok(h) = self.alloc_object("Landroid/view/WindowInsets;") {
                self.set_obj_field(h, "Landroid/view/WindowInsets;", "a2:consumed", "Z", 1);
                self.statics.insert(("Landroid/view/WindowInsets;".into(), "CONSUMED".into(), "Landroid/view/WindowInsets;".into()), h);
            }
        }
        // Extend existing classes with modern methods.
        let extensions: &[(&str, &[(&str, &str)])] = &[
            ("Landroid/app/Activity;", &[
                ("finishAndRemoveTask", "()V"), ("setShowWhenLocked", "(Z)V"), ("setTurnScreenOn", "(Z)V"), ("getOnBackInvokedDispatcher", "()Landroid/window/OnBackInvokedDispatcher;"),
                ("isChangingConfigurations", "()Z"), ("isInMultiWindowMode", "()Z"), ("isTaskRoot", "()Z"),
                ("onMultiWindowModeChanged", "(ZLandroid/content/res/Configuration;)V"),
                ("onPictureInPictureModeChanged", "(ZLandroid/content/res/Configuration;)V"),
                ("onPictureInPictureUiStateChanged", "(Landroid/app/PictureInPictureUiState;)V"),
                ("onProvideKeyboardShortcuts", "(Ljava/util/List;Landroid/view/Menu;I)V"),
                ("onRequestPermissionsResult", "(I[Ljava/lang/String;[I)V"),
                ("onTopResumedActivityChanged", "(Z)V"), ("onTrimMemory", "(I)V"),
                ("registerActivityLifecycleCallbacks", "(Landroid/app/Application$ActivityLifecycleCallbacks;)V"),
                ("unregisterActivityLifecycleCallbacks", "(Landroid/app/Application$ActivityLifecycleCallbacks;)V"),
                ("reportFullyDrawn", "()V"),
                ("requestDragAndDropPermissions", "(Landroid/view/DragEvent;)Landroid/view/DragAndDropPermissions;"),
                ("requestPermissions", "([Ljava/lang/String;I)V"),
                ("shouldShowRequestPermissionRationale", "(Ljava/lang/String;)Z"),
                ("startIntentSenderForResult", "(Landroid/content/IntentSender;ILandroid/content/Intent;III)V"),
                ("startIntentSenderForResult", "(Landroid/content/IntentSender;ILandroid/content/Intent;IIILandroid/os/Bundle;)V"),
                ("onAttachedToWindow", "()V"), ("onDetachedFromWindow", "()V"),
                ("onPostCreate", "(Landroid/os/Bundle;)V"),
                ("getWindowManager", "()Landroid/view/WindowManager;"),
            ]),
            ("Landroid/hardware/display/DisplayManager;", &[("getStableDisplaySize", "()Landroid/graphics/Point;")]),
            ("Landroid/os/ParcelFileDescriptor;", &[
                ("open", "(Ljava/io/File;I)Landroid/os/ParcelFileDescriptor;"), ("parseMode", "(Ljava/lang/String;)I"),
                ("adoptFd", "(I)Landroid/os/ParcelFileDescriptor;"), ("fromFd", "(I)Landroid/os/ParcelFileDescriptor;"),
                ("dup", "()Landroid/os/ParcelFileDescriptor;"), ("dup", "(Ljava/io/FileDescriptor;)Landroid/os/ParcelFileDescriptor;"),
                ("createPipe", "()[Landroid/os/ParcelFileDescriptor;"), ("createReliablePipe", "()[Landroid/os/ParcelFileDescriptor;"),
                ("getFd", "()I"), ("detachFd", "()I"), ("getStatSize", "()J"),
                ("getFileDescriptor", "()Ljava/io/FileDescriptor;"), ("closeWithError", "(Ljava/lang/String;)V"),
            ]),
            ("Landroid/net/Uri;", &[
                ("getEncodedAuthority", "()Ljava/lang/String;"), ("getEncodedPath", "()Ljava/lang/String;"),
                ("getEncodedUserInfo", "()Ljava/lang/String;"),
                ("getQueryParameters", "(Ljava/lang/String;)Ljava/util/List;"),
                ("getBooleanQueryParameter", "(Ljava/lang/String;Z)Z"),
                ("equals", "(Ljava/lang/Object;)Z"), ("hashCode", "()I"),
                ("compareTo", "(Landroid/net/Uri;)I"), ("compareTo", "(Ljava/lang/Object;)I"),
            ]),
            ("Landroid/content/ContentUris;", &[
                ("appendId", "(Landroid/net/Uri$Builder;J)Landroid/net/Uri$Builder;"),
                ("parseId", "(Landroid/net/Uri;)J"), ("removeId", "(Landroid/net/Uri;)Landroid/net/Uri;"),
            ]),
            ("Landroid/app/Application;", &[
                ("getProcessName", "()Ljava/lang/String;"),
                ("registerActivityLifecycleCallbacks", "(Landroid/app/Application$ActivityLifecycleCallbacks;)V"),
                ("unregisterActivityLifecycleCallbacks", "(Landroid/app/Application$ActivityLifecycleCallbacks;)V"),
                ("registerComponentCallbacks", "(Landroid/content/ComponentCallbacks;)V"),
                ("unregisterComponentCallbacks", "(Landroid/content/ComponentCallbacks;)V"),
                ("onTrimMemory", "(I)V"),
            ]),
            ("Landroid/content/Context;", &[
                ("checkSelfPermission", "(Ljava/lang/String;)I"),
                ("createConfigurationContext", "(Landroid/content/res/Configuration;)Landroid/content/Context;"),
                ("createDeviceProtectedStorageContext", "()Landroid/content/Context;"),
                ("createCredentialProtectedStorageContext", "()Landroid/content/Context;"),
                ("createDisplayContext", "(Landroid/view/Display;)Landroid/content/Context;"),
                ("createWindowContext", "(ILandroid/os/Bundle;)Landroid/content/Context;"),
                ("getCodeCacheDir", "()Ljava/io/File;"),
                ("getExternalCacheDirs", "()[Ljava/io/File;"),
                ("getExternalFilesDirs", "(Ljava/lang/String;)[Ljava/io/File;"),
                ("getExternalMediaDirs", "()[Ljava/io/File;"),
                ("getMainExecutor", "()Ljava/util/concurrent/Executor;"),
                ("getNoBackupFilesDir", "()Ljava/io/File;"),
                ("getOpPackageName", "()Ljava/lang/String;"),
                ("isDeviceProtectedStorage", "()Z"), ("isUiContext", "()Z"),
                ("registerComponentCallbacks", "(Landroid/content/ComponentCallbacks;)V"),
                ("unregisterComponentCallbacks", "(Landroid/content/ComponentCallbacks;)V"),
                ("startForegroundService", "(Landroid/content/Intent;)Landroid/content/ComponentName;"),
                ("getDisplay", "()Landroid/view/Display;"),
                ("getDisplayId", "()I"),
                ("registerReceiver", "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;I)Landroid/content/Intent;"),
            ]),
            ("Landroid/content/res/Configuration;", &[
                ("isNightModeActive", "()Z"), ("needNewResources", "(II)Z"),
                ("getLayoutDirection", "()I"), ("setLayoutDirection", "(Ljava/util/Locale;)V"),
                ("isLayoutSizeAtLeast", "(I)Z"),
            ]),
            ("Landroid/view/Window;", &[
                ("getInsetsController", "()Landroid/view/WindowInsetsController;"),
                ("setDecorFitsSystemWindows", "(Z)V"),
                ("setNavigationBarColor", "(I)V"), ("setNavigationBarContrastEnforced", "(Z)V"),
                ("setStatusBarColor", "(I)V"), ("setStatusBarContrastEnforced", "(Z)V"),
                ("getStatusBarColor", "()I"), ("getNavigationBarColor", "()I"),
                ("setContentView", "(Landroid/view/View;)V"),
                ("setContentView", "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V"),
                ("setContentView", "(I)V"),
                ("addContentView", "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V"),
                ("findViewById", "(I)Landroid/view/View;"),
                ("getOnBackInvokedDispatcher", "()Landroid/window/OnBackInvokedDispatcher;"),
            ]),
            ("Landroid/view/View;", &[
                ("onAttachedToWindow", "()V"), ("onDetachedFromWindow", "()V"),
                ("addOnLayoutChangeListener", "(Landroid/view/View$OnLayoutChangeListener;)V"),
                ("removeOnLayoutChangeListener", "(Landroid/view/View$OnLayoutChangeListener;)V"),
                ("addOnUnhandledKeyEventListener", "(Landroid/view/View$OnUnhandledKeyEventListener;)V"),
                ("removeOnUnhandledKeyEventListener", "(Landroid/view/View$OnUnhandledKeyEventListener;)V"),
                ("canScrollVertically", "(I)Z"), ("canScrollHorizontally", "(I)Z"),
                ("cancelPendingInputEvents", "()V"), ("clearViewTranslationCallback", "()V"),
                ("computeSystemWindowInsets", "(Landroid/view/WindowInsets;Landroid/graphics/Rect;)Landroid/view/WindowInsets;"),
                ("createAccessibilityNodeInfo", "()Landroid/view/accessibility/AccessibilityNodeInfo;"),
                ("dispatchApplyWindowInsets", "(Landroid/view/WindowInsets;)Landroid/view/WindowInsets;"),
                ("onApplyWindowInsets", "(Landroid/view/WindowInsets;)Landroid/view/WindowInsets;"),
                ("findOnBackInvokedDispatcher", "()Landroid/window/OnBackInvokedDispatcher;"),
                ("getAccessibilityNodeProvider", "()Landroid/view/accessibility/AccessibilityNodeProvider;"),
                ("getAccessibilityPaneTitle", "()Ljava/lang/CharSequence;"),
                ("getApplicationWindowToken", "()Landroid/os/IBinder;"),
                ("getAutofillId", "()Landroid/view/autofill/AutofillId;"),
                ("getDisplay", "()Landroid/view/Display;"),
                ("getDrawingTime", "()J"), ("getFocusedRect", "(Landroid/graphics/Rect;)V"),
                ("getHandler", "()Landroid/os/Handler;"),
                ("getImportantForAccessibility", "()I"),
                ("getKeyDispatcherState", "()Landroid/view/KeyEvent$DispatcherState;"),
                ("getParentForAccessibility", "()Landroid/view/ViewParent;"),
                ("getPointerIcon", "()Landroid/view/PointerIcon;"),
                ("getRootWindowInsets", "()Landroid/view/WindowInsets;"),
                ("getStateDescription", "()Ljava/lang/CharSequence;"),
                ("getSystemGestureExclusionRects", "()Ljava/util/List;"),
                ("getUniqueDrawingId", "()J"), ("getWindowId", "()Landroid/view/WindowId;"),
                ("getWindowInsetsController", "()Landroid/view/WindowInsetsController;"),
                ("getWindowSystemUiVisibility", "()I"),
                ("getWindowVisibleDisplayFrame", "(Landroid/graphics/Rect;)V"),
                ("hasFocusable", "()Z"), ("isAccessibilityHeading", "()Z"),
                ("isInEditMode", "()Z"), ("isLayoutRequested", "()Z"),
                ("isNestedScrollingEnabled", "()Z"), ("isScreenReaderFocusable", "()Z"),
                ("isShowingLayoutBounds", "()Z"), ("onCheckIsTextEditor", "()Z"),
                ("onWindowVisibilityChanged", "(I)V"), ("requestApplyInsets", "()V"),
                ("requestFocusFromTouch", "()Z"),
                ("requestRectangleOnScreen", "(Landroid/graphics/Rect;)Z"),
                ("requestRectangleOnScreen", "(Landroid/graphics/Rect;Z)Z"),
                ("restoreHierarchyState", "(Landroid/util/SparseArray;)V"),
                ("saveHierarchyState", "(Landroid/util/SparseArray;)V"),
                ("setAccessibilityDelegate", "(Landroid/view/View$AccessibilityDelegate;)V"),
                ("setBottom", "(I)V"), ("setTop", "(I)V"), ("setLeft", "(I)V"), ("setRight", "(I)V"),
                ("setContentSensitivity", "(I)V"), ("setDefaultFocusHighlightEnabled", "(Z)V"),
                ("setForceDarkAllowed", "(Z)V"), ("setImportantForAutofill", "(I)V"),
                ("setImportantForContentCapture", "(I)V"), ("setNestedScrollingEnabled", "(Z)V"),
                ("setOnApplyWindowInsetsListener", "(Landroid/view/View$OnApplyWindowInsetsListener;)V"),
                ("setOnDragListener", "(Landroid/view/View$OnDragListener;)V"),
                ("setOutlineProvider", "(Landroid/view/ViewOutlineProvider;)V"),
                ("setPointerIcon", "(Landroid/view/PointerIcon;)V"),
                ("setRequestedFrameRate", "(F)V"),
                ("setSystemGestureExclusionRects", "(Ljava/util/List;)V"),
                ("startActionMode", "(Landroid/view/ActionMode$Callback;I)Landroid/view/ActionMode;"),
                ("stopNestedScroll", "()V"), ("transformMatrixToGlobal", "(Landroid/graphics/Matrix;)V"),
                ("dispatchDraw", "(Landroid/graphics/Canvas;)V"),
                ("dispatchKeyEventPreIme", "(Landroid/view/KeyEvent;)Z"),
                ("getWindowToken", "()Landroid/os/IBinder;"),
                ("postOnAnimation", "(Ljava/lang/Runnable;)V"),
                ("postOnAnimationDelayed", "(Ljava/lang/Runnable;J)V"),
            ]),
            ("Landroid/view/ViewGroup;", &[
                ("addViewInLayout", "(Landroid/view/View;ILandroid/view/ViewGroup$LayoutParams;)Z"),
                ("addViewInLayout", "(Landroid/view/View;ILandroid/view/ViewGroup$LayoutParams;Z)Z"),
                ("cleanupLayoutState", "(Landroid/view/View;)V"),
                ("dispatchKeyEventPreIme", "(Landroid/view/KeyEvent;)Z"),
                ("drawChild", "(Landroid/graphics/Canvas;Landroid/view/View;J)Z"),
                ("generateDefaultLayoutParams", "()Landroid/view/ViewGroup$LayoutParams;"),
                ("invalidateChildInParent", "([ILandroid/graphics/Rect;)Landroid/view/ViewParent;"),
                ("isTransitionGroup", "()Z"),
                ("onDescendantInvalidated", "(Landroid/view/View;Landroid/view/View;)V"),
                ("setOnHierarchyChangeListener", "(Landroid/view/ViewGroup$OnHierarchyChangeListener;)V"),
                ("setTransitionGroup", "(Z)V"), ("shouldDelayChildPressedState", "()Z"),
                ("dispatchDraw", "(Landroid/graphics/Canvas;)V"),
                ("onAttachedToWindow", "()V"), ("onDetachedFromWindow", "()V"),
            ]),
            ("Landroid/view/ViewTreeObserver;", &[
                ("addOnTouchModeChangeListener", "(Landroid/view/ViewTreeObserver$OnTouchModeChangeListener;)V"),
                ("removeOnTouchModeChangeListener", "(Landroid/view/ViewTreeObserver$OnTouchModeChangeListener;)V"),
                ("dispatchOnScrollChanged", "()V"),
                ("addOnWindowAttachListener", "(Landroid/view/ViewTreeObserver$OnWindowAttachListener;)V"),
                ("removeOnWindowAttachListener", "(Landroid/view/ViewTreeObserver$OnWindowAttachListener;)V"),
                ("dispatchOnWindowAttachedChange", "(Z)V"),
                ("isAlive", "()Z"),
            ]),
            ("Landroid/os/PowerManager;", &[
                ("isDeviceIdleMode", "()Z"), ("isDeviceLightIdleMode", "()Z"),
                ("isLowPowerStandbyEnabled", "()Z"), ("isPowerSaveMode", "()Z"),
                ("isInteractive", "()Z"),
            ]),
        ];
        for (desc, methods) in extensions {
            if let Some(info) = self.classes.get_mut(*desc) {
                for (name, sig) in *methods {
                    if !info.methods.iter().any(|m| m.name == *name && m.signature == *sig) {
                        info.methods.push(nm(name, sig));
                    }
                }
            }
        }
        // Context subclasses inherit the modern Context surface.
        let context_methods: Vec<MethodInfo> = self.classes.get("Landroid/content/Context;")
            .map(|i| i.methods.clone()).unwrap_or_default();
        for desc in ["Landroid/content/ContextWrapper;", "Landroid/app/Activity;",
                     "Landroid/app/Application;", "Landroid/app/Service;"] {
            if let Some(info) = self.classes.get_mut(desc) {
                for m in &context_methods {
                    if !info.methods.iter().any(|x| x.name == m.name && x.signature == m.signature) {
                        info.methods.push(m.clone());
                    }
                }
            }
        }
    }

    pub(super) fn ensure_decor_view(&mut self, context: u32) -> Result<u32, VmError> {
        if self.decor_view != 0 {
            return Ok(self.decor_view);
        }
        let decor = self.alloc_object("Lcom/android/internal/policy/DecorView;")?;
        if context != 0 {
            self.set_obj_field(decor, "Landroid/view/View;", "mContext", "Landroid/content/Context;", context);
        }
        // A la vista del recolector antes de crear nada más.
        self.decor_view = decor;
        let frame = self.alloc_object("Landroid/widget/FrameLayout;")?;
        if context != 0 {
            self.set_obj_field(frame, "Landroid/view/View;", "mContext", "Landroid/content/Context;", context);
        }
        self.set_obj_field(frame, "Landroid/view/View;", "mID", "I", 16908290);
        self.content_frame = frame;
        Ok(decor)
    }

    /// Modern profile: wrap the app content in DecorView >
    /// android.R.id.content, then dispatch attach parent-first.
    pub(super) fn modern_after_set_content_view(&mut self, activity: u32) -> Result<(), VmError> {
        if self.api_profile != crate::profile::ApiProfile::Android17 {
            return Ok(());
        }
        let decor = self.ensure_decor_view(activity)?;
        if let Some(root) = self.content_view.take() {
            if root.handle == decor {
                self.content_view = Some(root);
            } else {
                let mut frame_node = crate::gui::ViewNode::new("Landroid/widget/FrameLayout;");
                frame_node.handle = self.content_frame;
                frame_node.id = 16908290;
                frame_node.layout_width = crate::gui::MATCH_PARENT;
                frame_node.layout_height = crate::gui::MATCH_PARENT;
                frame_node.children.push(root);
                let mut decor_node = crate::gui::ViewNode::new("Lcom/android/internal/policy/DecorView;");
                decor_node.handle = decor;
                decor_node.layout_width = crate::gui::MATCH_PARENT;
                decor_node.layout_height = crate::gui::MATCH_PARENT;
                decor_node.children.push(frame_node);
                self.content_view = Some(decor_node);
            }
        }
        self.dispatch_attach();
        Ok(())
    }

    pub(super) fn dispatch_attach(&mut self) {
        // Attach callbacks add children (ComposeView adds
        // AndroidComposeView); repeat until the tree is stable.
        for _ in 0..8 {
            let before = self.attached_views.len();
            self.dispatch_attach_once();
            if self.attached_views.len() == before { break; }
        }
    }

    fn has_attached_parent(&self, view: u32) -> bool {
        fn find(n: &crate::gui::ViewNode, view: u32, up: bool, seen: &std::collections::HashSet<u32>) -> Option<bool> {
            if n.handle == view { return Some(up); }
            let up = up || seen.contains(&n.handle);
            n.children.iter().find_map(|c| find(c, view, up, seen))
        }
        view != 0 && self.content_view.as_ref().and_then(|r| find(r, view, false, &self.attached_views)).unwrap_or(false)
    }

    fn dispatch_attach_once(&mut self) {
        let Some(root) = self.content_view.clone() else { return };
        fn collect(node: &crate::gui::ViewNode, out: &mut Vec<u32>) {
            if node.handle != 0 { out.push(node.handle); }
            for child in &node.children { collect(child, out); }
        }
        let mut handles = Vec::new();
        collect(&root, &mut handles);
        for handle in handles {
            if self.attached_views.contains(&handle) { continue; }
            self.attached_views.insert(handle);
            let class = self.object_class(handle).unwrap_or("").to_string();
            // Only call DEX overrides; framework View.onAttachedToWindow
            // is a no-op in modern_dispatch.
            let overridden = self.find_method_declaring(&class, "onAttachedToWindow", "()V")
                .map(|(declaring, _)| !crate::spaces::system_class(&declaring))
                .unwrap_or(false);
            if overridden {
                if let Err(e) = self.call_instance(handle, "onAttachedToWindow", "()V", &[handle]) {
                    let detail = match &e {
                        VmError::UncaughtException(h) => self.describe_exception(*h),
                        other => format!("{other:?}"),
                    };
                    self.log_framework(format!("onAttachedToWindow de {class} falló: {detail}"));
                }
            }
            // La ventana ya se ve, y con ella la vista.
            let visibility = self.find_view_node_mut(handle).map_or(0, |n| n.visibility) as u32;
            for (name, sig, args) in [("onWindowVisibilityChanged", "(I)V", vec![handle, 0]), ("onVisibilityChanged", "(Landroid/view/View;I)V", vec![handle, handle, visibility])] {
                let own = self.api_profile == crate::profile::ApiProfile::Android17
                    && self.find_method_declaring(&class, name, sig).is_some_and(|(d, _)| !crate::spaces::system_class(&d));
                if !own { continue; }
                if let Err(e) = self.call_instance(handle, name, sig, &args) {
                    let detail = match &e {
                        VmError::UncaughtException(h) => self.describe_exception(*h),
                        other => format!("{other:?}"),
                    };
                    self.log_framework(format!("{name} de {class} falló: {detail}"));
                }
            }
            let listeners = self.obj_field(handle, "Landroid/view/View;",
                "a2:attachListeners", "Ljava/util/ArrayList;");
            if listeners != 0 {
                if let Ok(Outcome::ReturnInt(n)) = self.call_instance(listeners, "size", "()I", &[listeners]) {
                    for i in 0..n {
                        if let Ok(Outcome::ReturnObject(l)) = self.call_instance(
                            listeners, "get", "(I)Ljava/lang/Object;", &[listeners, i as u32]) {
                            if l != 0 {
                                let _ = self.call_instance(l, "onViewAttachedToWindow",
                                    "(Landroid/view/View;)V", &[l, handle]);
                            }
                        }
                    }
                }
            }
        }
        self.force_render = true;
    }

    pub(super) fn pump_frame_callbacks(&mut self) -> bool {
        let now = std::time::Instant::now();
        let mut due = Vec::new();
        self.frame_callbacks.retain(|(when, cb)| {
            if *when <= now { due.push(*cb); false } else { true }
        });
        if due.is_empty() { return false; }
        let nanos = self.boot_instant.elapsed().as_nanos() as u64;
        for cb in due {
            if cb != 0 {
                if let Err(e) = self.call_instance(cb, "doFrame", "(J)V",
                    &[cb, nanos as u32, (nanos >> 32) as u32]) {
                    let detail = match &e {
                        VmError::UncaughtException(h) => self.describe_exception(*h),
                        other => format!("{other:?}"),
                    };
                    self.log_framework(format!("Choreographer doFrame falló: {detail}"));
                }
            }
        }
        self.force_render = true;
        true
    }

    pub(super) fn modern_platform_dispatch(
        &mut self,
        declaring: &str,
        recv: u32,
        args: &[u32],
        sig: &str,
        name: &str,
    ) -> Option<Result<Outcome, VmError>> {
        let own = self.object_class(recv).unwrap_or("").to_string();
        let class = if crate::spaces::system_class(&declaring) || declaring.starts_with("Lcom/android/") {
            declaring.to_string()
        } else { own.clone() };
        // android.util.Size / SizeF: immutable (width, height).
        if class == "Landroid/util/Size;" || class == "Landroid/util/SizeF;" {
            let float = class.ends_with("SizeF;");
            return Some((|| -> Result<Outcome, VmError> {
                let fmt = |vm: &Vm, h: u32, k: &str| -> String {
                    let v = vm.obj_field(h, &class, k, "I");
                    if float { format!("{}", f32::from_bits(v)) } else { (v as i32).to_string() }
                };
                Ok(match name {
                    "<init>" => {
                        self.set_obj_field(recv, &class, "mWidth", "I", args.get(1).copied().unwrap_or(0));
                        self.set_obj_field(recv, &class, "mHeight", "I", args.get(2).copied().unwrap_or(0));
                        Outcome::ReturnVoid
                    }
                    "getWidth" => Outcome::ReturnInt(self.obj_field(recv, &class, "mWidth", "I") as i32),
                    "getHeight" => Outcome::ReturnInt(self.obj_field(recv, &class, "mHeight", "I") as i32),
                    "equals" => {
                        let o = args.get(1).copied().unwrap_or(0);
                        let same = o != 0 && self.object_class(o) == Some(class.as_str())
                            && self.obj_field(o, &class, "mWidth", "I") == self.obj_field(recv, &class, "mWidth", "I")
                            && self.obj_field(o, &class, "mHeight", "I") == self.obj_field(recv, &class, "mHeight", "I");
                        Outcome::ReturnInt(same as i32)
                    }
                    "hashCode" => {
                        let w = self.obj_field(recv, &class, "mWidth", "I");
                        let h = self.obj_field(recv, &class, "mHeight", "I");
                        Outcome::ReturnInt((h ^ w.rotate_left(16)) as i32)
                    }
                    "toString" => {
                        let t = format!("{}x{}", fmt(self, recv, "mWidth"), fmt(self, recv, "mHeight"));
                        Outcome::ReturnObject(self.alloc_string(&t))
                    }
                    "parseSize" | "parseSizeF" => {
                        let text = args.first().and_then(|h| self.string_value(*h)).unwrap_or("").to_string();
                        let parts: Vec<&str> = text.split(|c| c == 'x' || c == '*').collect();
                        let bad = || VmError::Throw("Ljava/lang/NumberFormatException;".into(), format!("Invalid Size: \"{text}\""));
                        if parts.len() != 2 { return Err(bad()); }
                        let (w, h) = if float {
                            (parts[0].trim().parse::<f32>().map_err(|_| bad())?.to_bits(), parts[1].trim().parse::<f32>().map_err(|_| bad())?.to_bits())
                        } else {
                            (parts[0].trim().parse::<i32>().map_err(|_| bad())? as u32, parts[1].trim().parse::<i32>().map_err(|_| bad())? as u32)
                        };
                        let o = self.alloc_object(&class)?;
                        self.set_obj_field(o, &class, "mWidth", "I", w);
                        self.set_obj_field(o, &class, "mHeight", "I", h);
                        Outcome::ReturnObject(o)
                    }
                    _ => return Err(VmError::NoSuchMethod(format!("{class}->{name}{sig}"))),
                })
            })());
        }
        // Trace / SdkExtensions / StrictMode: declared no-op surface.
        if matches!(class.as_str(), "Landroid/os/Trace;" | "Landroid/os/ext/SdkExtensions;"
            | "Landroid/os/StrictMode;" | "Landroid/os/StrictMode$VmPolicy$Builder;")
        {
            return Some(Ok(match name {
                "isEnabled" | "isTagEnabled" => Outcome::ReturnInt(0),
                "getExtensionVersion" => Outcome::ReturnInt(0),
                "getVmPolicy" => Outcome::ReturnObject(
                    self.alloc_object("Landroid/os/StrictMode$VmPolicy;").unwrap_or(0)),
                "getThreadPolicy" | "allowThreadDiskReads" | "allowThreadDiskWrites" =>
                    Outcome::ReturnObject(self.alloc_object("Landroid/os/StrictMode$ThreadPolicy;").unwrap_or(0)),
                "build" => Outcome::ReturnObject(
                    self.alloc_object("Landroid/os/StrictMode$VmPolicy;").unwrap_or(0)),
                _ if sig.ends_with(")V") => Outcome::ReturnVoid,
                _ => Outcome::ReturnObject(recv),
            }));
        }
        if class == "Landroid/os/CancellationSignal;" {
            return Some((|| -> Result<Outcome, VmError> {
                Ok(match name {
                    "cancel" => {
                        self.set_obj_field(recv, &class, "a2:canceled", "Z", 1);
                        let l = self.obj_field(recv, &class, "a2:listener",
                            "Landroid/os/CancellationSignal$OnCancelListener;");
                        if l != 0 { let _ = self.call_instance(l, "onCancel", "()V", &[l]); }
                        Outcome::ReturnVoid
                    }
                    "isCanceled" => Outcome::ReturnInt(
                        self.obj_field(recv, &class, "a2:canceled", "Z") as i32),
                    "setOnCancelListener" => {
                        self.set_obj_field(recv, &class, "a2:listener",
                            "Landroid/os/CancellationSignal$OnCancelListener;",
                            args.get(1).copied().unwrap_or(0));
                        Outcome::ReturnVoid
                    }
                    "throwIfCanceled" => {
                        if self.obj_field(recv, &class, "a2:canceled", "Z") != 0 {
                            return Err(VmError::Runtime("OperationCanceledException".into()));
                        }
                        Outcome::ReturnVoid
                    }
                    _ => Outcome::ReturnVoid,
                })
            })());
        }
        if class == "Landroid/view/Choreographer;" {
            return Some((|| -> Result<Outcome, VmError> {
                Ok(match name {
                    "getInstance" => {
                        let key = ("Landroid/view/Choreographer;".into(), "a2:instance".into(),
                                   "Landroid/view/Choreographer;".into());
                        let existing = self.statics.get(&key).copied().unwrap_or(0);
                        if existing != 0 { Outcome::ReturnObject(existing) } else {
                            let h = self.alloc_object("Landroid/view/Choreographer;")?;
                            self.statics.insert(key, h);
                            Outcome::ReturnObject(h)
                        }
                    }
                    "postFrameCallback" => {
                        let cb = args.get(1).copied().unwrap_or(0);
                        if cb != 0 {
                            self.frame_callbacks.push((
                                std::time::Instant::now() + std::time::Duration::from_millis(16), cb));
                        }
                        Outcome::ReturnVoid
                    }
                    "postFrameCallbackDelayed" => {
                        let cb = args.get(1).copied().unwrap_or(0);
                        let delay = args.get(2).copied().unwrap_or(0) as u64;
                        if cb != 0 {
                            self.frame_callbacks.push((
                                std::time::Instant::now()
                                    + std::time::Duration::from_millis(16 + delay.min(3_600_000)), cb));
                        }
                        Outcome::ReturnVoid
                    }
                    "removeFrameCallback" => {
                        let cb = args.get(1).copied().unwrap_or(0);
                        self.frame_callbacks.retain(|(_, c)| *c != cb);
                        Outcome::ReturnVoid
                    }
                    "getFrameTimeNanos" | "getFrameTime" =>
                        Outcome::ReturnWide(self.boot_instant.elapsed().as_nanos() as i64),
                    _ => Outcome::ReturnVoid,
                })
            })());
        }
        if class == "Landroid/view/Display;" {
            return Some(Ok(match name {
                "getRealSize" | "getSize" => {
                    let point = args.get(1).copied().unwrap_or(0);
                    if point != 0 {
                        self.set_obj_field(point, "Landroid/graphics/Point;", "x", "I", self.display_width as u32);
                        self.set_obj_field(point, "Landroid/graphics/Point;", "y", "I", self.display_height as u32);
                    }
                    Outcome::ReturnVoid
                }
                "getWidth" => Outcome::ReturnInt(self.display_width),
                "getHeight" => Outcome::ReturnInt(self.display_height),
                "getRefreshRate" => Outcome::ReturnInt(60.0f32.to_bits() as i32),
                "getState" => Outcome::ReturnInt(2), // STATE_ON
                "getDisplayId" | "getRotation" => Outcome::ReturnInt(0),
                "isHdr" => Outcome::ReturnInt(0),
                _ => Outcome::ReturnObject(0),
            }));
        }
        if class == "Landroid/view/WindowInsets;" || class == "Landroid/view/WindowInsets$Builder;" {
            return Some((|| -> Result<Outcome, VmError> {
                Ok(match name {
                    "build" => Outcome::ReturnObject(self.alloc_object("Landroid/view/WindowInsets;")?),
                    "getInsets" | "getInsetsIgnoringVisibility" | "getMandatorySystemGestureInsets"
                    | "getSystemGestureInsets" | "getTappableElementInsets" | "getWaterfallInsets" => {
                        let h = self.alloc_object("Landroid/graphics/Insets;")?;
                        Outcome::ReturnObject(h)
                    }
                    "getBoundingRects" | "getBoundingRectsIgnoringVisibility" => {
                        let h = self.alloc_object("Ljava/util/ArrayList;")?;
                        Outcome::ReturnObject(h)
                    }
                    "isConsumed" => Outcome::ReturnInt(
                        self.obj_field(recv, "Landroid/view/WindowInsets;", "a2:consumed", "Z") as i32),
                    "isRound" => Outcome::ReturnInt(0),
                    "isVisible" => Outcome::ReturnInt(1),
                    "consumeDisplayCutout" | "consumeStableInsets" | "consumeSystemWindowInsets"
                    | "inset" => Outcome::ReturnObject(recv),
                    _ if sig.ends_with(")I") || sig.ends_with(")Z") => Outcome::ReturnInt(0),
                    _ if sig.ends_with(")V") => Outcome::ReturnVoid,
                    _ => Outcome::ReturnObject(recv),
                })
            })());
        }
        if class == "Landroid/view/WindowInsets$Type;" {
            let v = match name {
                "statusBars" => 1, "navigationBars" => 2, "captionBar" => 4,
                "ime" => 8, "systemGestures" => 16, "mandatorySystemGestures" => 32,
                "tappableElement" => 64, "displayCutout" => 128,
                "systemBars" => 1 | 2 | 4, _ => 0,
            };
            return Some(Ok(Outcome::ReturnInt(v)));
        }
        if matches!(class.as_str(), "Landroid/view/WindowInsetsController;"
            | "Landroid/window/OnBackInvokedDispatcher;" | "Landroid/app/ActivityOptions;"
            | "Landroid/app/BroadcastOptions;" | "Landroid/view/FocusFinder;"
            | "Landroid/view/PointerIcon;" | "Landroid/view/ViewOutlineProvider;"
            | "Landroid/view/WindowId;" | "Landroid/view/RoundedCorner;"
            | "Landroid/view/DisplayCutout;" | "Landroid/app/DragAndDropPermissions;"
            | "Landroid/app/PictureInPictureUiState;")
        {
            if class == "Landroid/view/WindowInsetsController;" && matches!(name, "hide" | "show") {
                self.insets_bars(args.get(1).copied().unwrap_or(0), name == "hide");
                return Some(Ok(Outcome::ReturnVoid));
            }
            return Some((|| -> Result<Outcome, VmError> {
                Ok(match name {
                    "makeBasic" | "getInstance" | "makeCustomAnimation" => Outcome::ReturnObject(self.alloc_object(&class)?),
                    "setOverrideTaskTransition" => Outcome::ReturnObject(recv),
                    "toBundle" => Outcome::ReturnObject(self.alloc_object("Landroid/os/Bundle;")?),
                    "getSystemIcon" => Outcome::ReturnObject(self.alloc_object("Landroid/view/PointerIcon;")?),
                    "findNextFocus" | "findNextFocusFromRect" =>
                        Outcome::ReturnObject(args.get(2).copied().unwrap_or(0)),
                    "getBoundingRects" => Outcome::ReturnObject(self.alloc_object("Ljava/util/ArrayList;")?),
                    "getWaterfallInsets" => Outcome::ReturnObject(self.alloc_object("Landroid/graphics/Insets;")?),
                    "getCenter" => Outcome::ReturnObject(self.alloc_object("Landroid/graphics/Point;")?),
                    "isFocused" => Outcome::ReturnInt(1),
                    "isStashed" | "isTransitioningToPip" => Outcome::ReturnInt(0),
                    _ if sig.ends_with(")V") => Outcome::ReturnVoid,
                    _ if sig.ends_with(")I") || sig.ends_with(")Z") => Outcome::ReturnInt(0),
                    _ if sig.ends_with(")F") => Outcome::ReturnInt(0.0f32.to_bits() as i32),
                    _ => Outcome::ReturnObject(recv),
                })
            })());
        }
        // Modern Activity / Application / Context / Window / View.
        let is_activity = self.class_is(&own, "Landroid/app/Activity;");
        let is_context = self.class_is(&own, "Landroid/content/Context;")
            || matches!(own.as_str(), "Landroid/content/ContextWrapper;" | "Landroid/app/Application;");
        let is_view = self.class_is(&own, "Landroid/view/View;");
        if is_activity || is_context || class == "Landroid/view/Window;" || is_view
            || class == "Landroid/content/res/Configuration;"
            || class == "Landroid/view/ViewTreeObserver;"
        {
            if let Some(out) = self.modern_platform_method(&class, &own, recv, args, sig, name) {
                return Some(out);
            }
        }
        None
    }

    fn modern_platform_method(
        &mut self,
        class: &str,
        own: &str,
        recv: u32,
        args: &[u32],
        sig: &str,
        name: &str,
    ) -> Option<Result<Outcome, VmError>> {
        let result = (|| -> Result<Option<Outcome>, VmError> {
            Ok(Some(match name {
                "registerActivityLifecycleCallbacks" | "unregisterActivityLifecycleCallbacks" => {
                    // Owner 0 = the Application (every activity); else the
                    // Activity itself (API 29, AndroidX ReportFragment).
                    let cb = args.get(1).copied().unwrap_or(0);
                    let owner = if self.is_instance(recv, "Landroid/app/Activity;") { recv } else { 0 };
                    if name.starts_with("register") {
                        if cb != 0 && !self.activity_callbacks.contains(&(owner, cb)) {
                            self.activity_callbacks.push((owner, cb));
                            self.stamp_owner(cb);
                        }
                    } else {
                        self.activity_callbacks.retain(|e| *e != (owner, cb));
                    }
                    Outcome::ReturnVoid
                }
                "getOnBackInvokedDispatcher" | "findOnBackInvokedDispatcher" => {
                    let existing = self.obj_field(recv, "Landroid/app/Activity;",
                        "a2:backDispatcher", "Landroid/window/OnBackInvokedDispatcher;");
                    if existing != 0 { Outcome::ReturnObject(existing) } else {
                        let h = self.alloc_object("Landroid/window/OnBackInvokedDispatcher;")?;
                        self.set_obj_field(recv, "Landroid/app/Activity;", "a2:backDispatcher",
                            "Landroid/window/OnBackInvokedDispatcher;", h);
                        Outcome::ReturnObject(h)
                    }
                }
                "reportFullyDrawn" | "onTrimMemory" | "onTopResumedActivityChanged"
                | "onMultiWindowModeChanged" | "onPictureInPictureModeChanged"
                | "onPictureInPictureUiStateChanged" | "onProvideKeyboardShortcuts"
                | "onRequestPermissionsResult" | "requestPermissions"
                | "registerComponentCallbacks" | "unregisterComponentCallbacks"
                | "finishAndRemoveTask" => Outcome::ReturnVoid,
                "isChangingConfigurations" | "isInMultiWindowMode" => Outcome::ReturnInt(0),
                "setShowWhenLocked" | "setTurnScreenOn" if self.class_is(&class, "Landroid/app/Activity;") => Outcome::ReturnVoid,
                "isTaskRoot" => Outcome::ReturnInt(1),
                "shouldShowRequestPermissionRationale" => Outcome::ReturnInt(0),
                "requestDragAndDropPermissions" =>
                    Outcome::ReturnObject(self.alloc_object("Landroid/app/DragAndDropPermissions;")?),
                "getProcessName" => {
                    let pkg = self.package_name.clone().unwrap_or_default();
                    Outcome::ReturnObject(self.alloc_string(&pkg))
                }
                "checkSelfPermission" => Outcome::ReturnInt(0), // PERMISSION_GRANTED (declared model)
                // As in ContextImpl: a new base Context (not the wrapper
                // itself: apps re-wrap the result, which would recurse).
                "createConfigurationContext" | "createDeviceProtectedStorageContext" | "createCredentialProtectedStorageContext"
                | "createDisplayContext" | "createWindowContext" => {
                    let h = self.alloc_object("Landroid/app/ContextImpl;")?;
                    // Las dos zonas de datos son la misma carpeta (la sesión está
                    // siempre abierta), pero el contexto sabe cuál le han pedido.
                    if name == "createDeviceProtectedStorageContext" { self.set_obj_field(h, "Landroid/app/ContextImpl;", "a2:deviceStorage", "Z", 1); }
                    Outcome::ReturnObject(h)
                }
                "getMainExecutor" => {
                    let h = self.alloc_object("Ljava/util/concurrent/Executors;")
                        .unwrap_or(0);
                    Outcome::ReturnObject(h)
                }
                "getOpPackageName" => {
                    let pkg = self.package_name.clone().unwrap_or_default();
                    Outcome::ReturnObject(self.alloc_string(&pkg))
                }
                "isDeviceProtectedStorage" => {
                    let mut c = recv;
                    for _ in 0..32 {
                        let base = self.obj_field(c, "Landroid/content/ContextWrapper;", "mBase", "Landroid/content/Context;");
                        if base == 0 { break; }
                        c = base;
                    }
                    Outcome::ReturnInt(self.obj_field(c, "Landroid/app/ContextImpl;", "a2:deviceStorage", "Z") as i32)
                }
                "isUiContext" => Outcome::ReturnInt(1),
                "getDisplay" => Outcome::ReturnObject(self.alloc_object("Landroid/view/Display;")?),
                "getDisplayId" => Outcome::ReturnInt(0),
                "isNightModeActive" => Outcome::ReturnInt(0),
                "needNewResources" => Outcome::ReturnInt(0),
                "getLayoutDirection" if class == "Landroid/content/res/Configuration;" =>
                    Outcome::ReturnInt(0),
                "setLayoutDirection" if class == "Landroid/content/res/Configuration;" =>
                    Outcome::ReturnVoid,
                "isLayoutSizeAtLeast" => Outcome::ReturnInt(1),
                // Window modern
                "getInsetsController" | "getWindowInsetsController" =>
                    Outcome::ReturnObject(self.alloc_object("Landroid/view/WindowInsetsController;")?),
                "setDecorFitsSystemWindows" | "setNavigationBarContrastEnforced"
                | "setStatusBarContrastEnforced" => Outcome::ReturnVoid,
                "setStatusBarColor" => {
                    self.set_obj_field(recv, "Landroid/view/Window;", "a2:statusBarColor", "I",
                        args.get(1).copied().unwrap_or(0));
                    Outcome::ReturnVoid
                }
                "setNavigationBarColor" => {
                    self.set_obj_field(recv, "Landroid/view/Window;", "a2:navBarColor", "I",
                        args.get(1).copied().unwrap_or(0));
                    Outcome::ReturnVoid
                }
                "getStatusBarColor" => Outcome::ReturnInt(
                    self.obj_field(recv, "Landroid/view/Window;", "a2:statusBarColor", "I") as i32),
                "getNavigationBarColor" => Outcome::ReturnInt(
                    self.obj_field(recv, "Landroid/view/Window;", "a2:navBarColor", "I") as i32),
                // View modern
                "onAttachedToWindow" | "onDetachedFromWindow" => Outcome::ReturnVoid,
                "addOnAttachStateChangeListener" => {
                    let listener = args.get(1).copied().unwrap_or(0);
                    let mut list = self.obj_field(recv, "Landroid/view/View;",
                        "a2:attachListeners", "Ljava/util/ArrayList;");
                    if list == 0 {
                        list = self.alloc_object("Ljava/util/ArrayList;")?;
                        let _ = self.call_instance(list, "<init>", "()V", &[list]);
                        self.set_obj_field(recv, "Landroid/view/View;", "a2:attachListeners",
                            "Ljava/util/ArrayList;", list);
                    }
                    if listener != 0 {
                        let _ = self.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, listener]);
                    }
                    Outcome::ReturnVoid
                }
                "removeOnAttachStateChangeListener" => Outcome::ReturnVoid,
                "getHandler" => {
                    let h = self.alloc_object("Landroid/os/Handler;")?;
                    Outcome::ReturnObject(h)
                }
                "getRootWindowInsets" | "dispatchApplyWindowInsets" | "onApplyWindowInsets"
                | "computeSystemWindowInsets" => {
                    let h = self.alloc_object("Landroid/view/WindowInsets;")?;
                    Outcome::ReturnObject(h)
                }
                "setOnApplyWindowInsetsListener" => {
                    self.set_obj_field(recv, "Landroid/view/View;", "a2:insetsListener",
                        "Landroid/view/View$OnApplyWindowInsetsListener;",
                        args.get(1).copied().unwrap_or(0));
                    Outcome::ReturnVoid
                }
                "requestApplyInsets" => Outcome::ReturnVoid,
                // Puesta en un padre que ya está en la ventana, también lo está.
                "isAttachedToWindow" => Outcome::ReturnInt(
                    i32::from(self.attached_views.contains(&recv) || self.has_attached_parent(recv))),
                "isLaidOut" => Outcome::ReturnInt(1),
                "hasOverlappingRendering" => Outcome::ReturnInt(0),
                "getWindowToken" | "getApplicationWindowToken" => {
                    let decor = if self.decor_view != 0 { self.decor_view } else { recv };
                    Outcome::ReturnObject(decor)
                }
                "getWindowId" => Outcome::ReturnObject(self.alloc_object("Landroid/view/WindowId;")?),
                "getAutofillId" => Outcome::ReturnObject(self.alloc_object("Landroid/view/autofill/AutofillId;")?),
                "getAccessibilityNodeProvider" => Outcome::ReturnObject(0),
                "createAccessibilityNodeInfo" => Outcome::ReturnObject(self.alloc_object("Landroid/view/accessibility/AccessibilityNodeInfo;")?),
                "getAccessibilityPaneTitle" | "getStateDescription" => Outcome::ReturnObject(0),
                "getPointerIcon" => Outcome::ReturnObject(0),
                "getKeyDispatcherState" => Outcome::ReturnObject(self.alloc_object("Landroid/view/KeyEvent$DispatcherState;")?),
                "getParentForAccessibility" => Outcome::ReturnObject(0),
                "getSystemGestureExclusionRects" => {
                    let h = self.alloc_object("Ljava/util/ArrayList;")?;
                    let _ = self.call_instance(h, "<init>", "()V", &[h]);
                    Outcome::ReturnObject(h)
                }
                "getFocusedRect" => Outcome::ReturnVoid,
                "getDrawingTime" | "getUniqueDrawingId" =>
                    Outcome::ReturnWide(self.boot_instant.elapsed().as_millis() as i64),
                "getWindowVisibleDisplayFrame" => {
                    let rect = args.get(1).copied().unwrap_or(0);
                    if rect != 0 {
                        for (f, v) in [("left", 0), ("top", 0),
                                       ("right", self.display_width), ("bottom", self.display_height)] {
                            self.set_obj_field(rect, "Landroid/graphics/Rect;", f, "I", v as u32);
                        }
                    }
                    Outcome::ReturnVoid
                }
                "canScrollVertically" | "canScrollHorizontally" => Outcome::ReturnInt(0),
                "isInEditMode" | "isAccessibilityHeading" | "isScreenReaderFocusable"
                | "isShowingLayoutBounds" | "onCheckIsTextEditor" => Outcome::ReturnInt(0),
                "isLayoutRequested" => Outcome::ReturnInt(0),
                "isNestedScrollingEnabled" => Outcome::ReturnInt(1),
                "hasFocusable" => Outcome::ReturnInt(0),
                "requestFocusFromTouch" => Outcome::ReturnInt(1),
                "requestRectangleOnScreen" => Outcome::ReturnInt(1),
                "getImportantForAccessibility" => Outcome::ReturnInt(0),
                "getWindowSystemUiVisibility" => Outcome::ReturnInt(0),
                "addOnLayoutChangeListener" | "removeOnLayoutChangeListener" => {
                    self.watch_layout(args[0], args.get(1).copied().unwrap_or(0), name.starts_with("add"));
                    Outcome::ReturnVoid
                }
                "addOnUnhandledKeyEventListener" | "removeOnUnhandledKeyEventListener"
                | "cancelPendingInputEvents" | "clearViewTranslationCallback"
                | "onWindowVisibilityChanged" | "restoreHierarchyState" | "saveHierarchyState"
                | "setAccessibilityDelegate" | "setContentSensitivity"
                | "setDefaultFocusHighlightEnabled" | "setForceDarkAllowed"
                | "setImportantForAutofill" | "setImportantForContentCapture"
                | "setNestedScrollingEnabled" | "setOnDragListener" | "setOutlineProvider"
                | "setPointerIcon" | "setRequestedFrameRate"
                | "setSystemGestureExclusionRects" | "stopNestedScroll"
                | "transformMatrixToGlobal" | "setBottom" | "setTop" | "setLeft" | "setRight"
                | "addOnTouchModeChangeListener" | "removeOnTouchModeChangeListener"
                | "dispatchOnScrollChanged" | "addOnWindowAttachListener"
                | "removeOnWindowAttachListener" | "dispatchOnWindowAttachedChange"
                | "cleanupLayoutState" | "setOnHierarchyChangeListener" | "setTransitionGroup"
                | "onDescendantInvalidated" => Outcome::ReturnVoid,
                "addViewInLayout" => {
                    // Framework addView (not the app override, which
                    // called us): child, index, params.
                    let child = args.get(1).copied().unwrap_or(0);
                    let index = args.get(2).copied().unwrap_or(0);
                    let params = args.get(3).copied().unwrap_or(0);
                    let _ = self.native_android_framework_fn(
                        "Landroid/view/ViewGroup;", &[recv, child, index, params],
                        "(Landroid/view/View;ILandroid/view/ViewGroup$LayoutParams;)V", "addView", 0);
                    Outcome::ReturnInt(1)
                }
                "isAlive" => Outcome::ReturnInt(1),
                "isTransitionGroup" | "shouldDelayChildPressedState" => Outcome::ReturnInt(0),
                "generateDefaultLayoutParams" =>
                    Outcome::ReturnObject(self.alloc_object("Landroid/view/ViewGroup$LayoutParams;")?),
                "invalidateChildInParent" => Outcome::ReturnObject(recv),
                "dispatchKeyEventPreIme" => Outcome::ReturnInt(0),
                "isDeviceIdleMode" | "isDeviceLightIdleMode" | "isLowPowerStandbyEnabled"
                | "isPowerSaveMode" => Outcome::ReturnInt(0),
                "isInteractive" => Outcome::ReturnInt(1),
                _ => return Ok(None),
            }))
        })();
        match result {
            Ok(out) => out.map(Ok),
            Err(e) => Some(Err(e)),
        }
    }
}

impl Vm {
    /// Da de alta una clase de la API pública que este VM aún no tenía
    /// (la app solo la nombra), con su superclase real.
    pub(crate) fn adopt_platform_class(&mut self, desc: &str) -> bool {
        if self.api_profile != crate::profile::ApiProfile::Android17 || !desc.starts_with('L') || crate::api37::api_type(desc).is_none() { return false; }
        // Primero sus superclases, para no saltarse ninguna.
        if let Some(sup) = crate::api37::api_type(desc).map(|t| format!("L{};", t.superclass)) {
            if !self.classes.contains_key(&sup) && sup != desc { self.adopt_platform_class(&sup); }
        }
        let sup = self.modern_guess_superclass(desc);
        self.classes.insert(desc.into(), cls(desc, Some(sup.as_str()), vec![], vec![]));
        true
    }

    fn modern_guess_superclass(&self, desc: &str) -> String {
        // The public API says it; only follow it to classes this VM has.
        let mut cur = desc.to_string();
        let mut known = false;
        while let Some(t) = crate::api37::api_type(&cur) {
            known = true;
            cur = format!("L{};", t.superclass);
            if self.classes.contains_key(&cur) { return cur; }
        }
        if known { return "Ljava/lang/Object;".into(); }
        Self::guess_superclass_by_name(desc).into()
    }

    fn guess_superclass_by_name(desc: &str) -> &'static str {
        let name = desc.trim_start_matches('L').trim_end_matches(';')
            .rsplit('/').next().unwrap_or("");
        let base = name.split('$').next().unwrap_or(name);
        if base.ends_with("Activity") && desc.starts_with("Landroid/") { "Landroid/app/Activity;" }
        else if base.ends_with("Service") && desc.starts_with("Landroid/") { "Landroid/app/Service;" }
        else if base.ends_with("Application") && desc.starts_with("Landroid/") { "Landroid/app/Application;" }
        else if base.ends_with("Dialog") && desc.starts_with("Landroid/") { "Landroid/app/Dialog;" }
        else if base.ends_with("Fragment") && desc.starts_with("Landroid/") { "Landroid/app/Fragment;" }
        else if base.ends_with("ContentProvider") || base.ends_with("Provider") && desc.starts_with("Landroid/content/") { "Landroid/content/ContentProvider;" }
        else if base.ends_with("BroadcastReceiver") || base.ends_with("Receiver") && desc.starts_with("Landroid/content/") { "Landroid/content/BroadcastReceiver;" }
        else if base.ends_with("Drawable") && desc.starts_with("Landroid/graphics/") { "Landroid/graphics/drawable/Drawable;" }
        else if base.ends_with("Exception") { "Ljava/lang/RuntimeException;" }
        else if base.ends_with("Error") { "Ljava/lang/Error;" }
        else if (base.ends_with("View") || base.ends_with("Layout") || base.ends_with("Button")
            || base.ends_with("TextView") || base.ends_with("ImageView"))
            && desc.starts_with("Landroid/") { "Landroid/view/ViewGroup;" }
        else if base.ends_with("Context") && desc.starts_with("Landroid/") { "Landroid/content/ContextWrapper;" }
        else if base.ends_with("Paint") && desc.starts_with("Landroid/") { "Landroid/graphics/Paint;" }
        else if base.ends_with("Canvas") && desc.starts_with("Landroid/") { "Landroid/graphics/Canvas;" }
        else if base.ends_with("Random") { "Ljava/util/Random;" }
        else if base.ends_with("ArrayList") || base.ends_with("LinkedList") { "Ljava/util/ArrayList;" }
        else if base.ends_with("HashSet") || base.ends_with("TreeSet") || base.ends_with("LinkedHashSet") { "Ljava/util/HashSet;" }
        else if base.ends_with("HashMap") || base.ends_with("TreeMap") || base.ends_with("LinkedHashMap") { "Ljava/util/HashMap;" }
        else if base.ends_with("InputStream") { "Ljava/io/InputStream;" }
        else if base.ends_with("OutputStream") { "Ljava/io/OutputStream;" }
        else if base.ends_with("Reader") { "Ljava/io/Reader;" }
        else if base.ends_with("Writer") { "Ljava/io/Writer;" }
        else { "Ljava/lang/Object;" }
    }

    /// Android 17: register framework classes/methods/fields the
    /// app's DEX actually references but this VM does not implement
    /// yet. Real implementations always win (existing methods are
    /// never replaced); auto methods get type-correct stateful
    /// defaults in modern_auto_dispatch and are logged as declared
    /// surface, not as a complete port. This is what lets a real
    /// Compose app reach its first frame while specific APIs are
    /// ported properly behind it.
    pub(super) fn register_modern_auto_refs(&mut self) {
        // La clase del sistema manda sobre la copia que traiga la app: suele
        // ser un relleno del compilador que solo lanza NoClassDefFoundError.
        self.classes.drop_app(|d| (d.starts_with("Landroid/") || d.starts_with("Ljava/")) && crate::api37::api_type(d).is_some());
        // Lo que nombra cada DEX no cambia: se mira una vez, en paralelo.
        let from = self.auto_refs_seen;
        let apps = AppClasses { classes: &self.classes, shadowed: &self.shadowed, dexes: &self.dexes };
        let mut all = crate::each_dex(&self.dexes[from..], |_, dex| framework_refs(&apps, dex));
        self.auto_refs_seen = self.dexes.len();
        // Lo de las apps anteriores ya está dado de alta; de ellas solo queda
        // lo que entonces no era del framework.
        all.push(std::mem::take(&mut self.auto_refs_left));
        let mut left = FrameworkRefs::default();
        let framework = |vm: &Vm, desc: &str| {
            AppClasses { classes: &vm.classes, shadowed: &vm.shadowed, dexes: &vm.dexes }.is_framework(desc)
        };
        let gather = |pick: fn(&FrameworkRefs) -> &Vec<Ref>| {
            let mut v: Vec<&Ref> = all.iter().flat_map(|r| pick(r)).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let refs = gather(|r| &r.methods).into_iter().cloned();
        let field_refs = gather(|r| &r.fields).into_iter().cloned();
        let mut added = 0usize;
        for (class, name, sig) in refs {
            if !framework(self, &class) { left.methods.push((class, name, sig)); continue; }
            if self.find_method_declaring(&class, &name, &sig).is_some() { continue; }
            if !self.classes.contains_key(&class) {
                let sup = self.modern_guess_superclass(&class);
                let sup = if sup == class { "Ljava/lang/Object;".to_string() } else { sup };
                self.classes.insert(class.clone(), cls(&class, Some(sup.as_str()), vec![], vec![]));
                // Recién declarada ya hereda: lo que hace su superclase vale.
                self.method_cache.borrow_mut().clear();
                if self.find_method_declaring(&class, &name, &sig).is_some() { continue; }
            }
            if let Some(info) = self.classes.get_mut(&class) {
                if !info.methods.iter().any(|m| m.name == name && m.signature == sig) {
                    info.methods.push(nm(&name, &sig));
                    self.modern_auto_methods.insert((class, name, sig));
                    added += 1;
                }
            }
        }
        for (class, name, ty) in field_refs {
            if !framework(self, &class) { left.fields.push((class, name, ty)); continue; }
            if !self.classes.contains_key(&class) {
                let sup = self.modern_guess_superclass(&class);
                let sup = if sup == class { "Ljava/lang/Object;".to_string() } else { sup };
                self.classes.insert(class.clone(), cls(&class, Some(sup.as_str()), vec![], vec![]));
            }
            let exists = self.classes.get(&class).map(|i| {
                i.instance_fields.iter().chain(i.static_fields.iter())
                    .any(|f| f.name == name && f.type_desc == ty)
            }).unwrap_or(false);
            if !exists {
                if let Some(info) = self.classes.get_mut(&class) {
                    info.instance_fields.push(field(&name, &ty));
                    info.static_fields.push(field(&name, &ty));
                }
            }
            // Static object constants (enums, singletons) must not
            // read null; int constants get their well-known values.
            let key = (class.clone(), name.clone(), ty.clone());
            if !self.statics.contains_key(&key) {
                let value = match ty.as_str() {
                    "I" | "Z" | "B" | "S" | "C" => match name.as_str() {
                        "MATCH_PARENT" | "FILL_PARENT" => -1i32 as u32,
                        "WRAP_CONTENT" => -2i32 as u32,
                        "VISIBLE" => 0, "INVISIBLE" => 4, "GONE" => 8,
                        "TRUE" => 1, "FALSE" => 0,
                        _ => 0,
                    },
                    "J" => 0,
                    "F" | "D" => 0,
                    "Ljava/lang/String;" => self.alloc_string(""),
                    "Ljava/util/Map;" | "Ljava/util/List;" | "Ljava/util/Set;" if name.starts_with("EMPTY_") => {
                        let real = match name.as_str() { "EMPTY_MAP" => "Ljava/util/HashMap;", "EMPTY_LIST" => "Ljava/util/ArrayList;", _ => "Ljava/util/HashSet;" };
                        let h = self.alloc_object(real).unwrap_or(0);
                        self.statics.insert(key.clone(), h);
                        let _ = self.call_instance(h, "<init>", "()V", &[h]);
                        h
                    }
                    _ if ty.starts_with('L') => {
                        if !self.classes.contains_key(&ty) && framework(self, &ty) {
                            let sup = self.modern_guess_superclass(&ty);
                            self.classes.insert(ty.clone(), cls(&ty, Some(sup.as_str()), vec![], vec![]));
                        }
                        {
                            let h = self.alloc_object(if name == "CASE_INSENSITIVE_ORDER" { "Ljava/lang/String$CaseInsensitiveComparator;" } else if name == "NULL" && class == "Lorg/json/JSONObject;" { "Lorg/json/JSONObject$1;" } else { &ty }).unwrap_or(0);
                            if h != 0 {
                                let kind = match ty.as_str() {
                                    "Ljava/lang/Boolean;" => Some(ObjectKind::BoxedBool(name == "TRUE")),
                                    "Ljava/lang/Integer;" => Some(ObjectKind::BoxedInt(0)),
                                    "Ljava/lang/Long;" => Some(ObjectKind::BoxedLong(0)),
                                    "Ljava/lang/Float;" => Some(ObjectKind::BoxedFloat(0)),
                                    "Ljava/lang/Double;" => Some(ObjectKind::BoxedDouble(0)),
                                    "Ljava/lang/Byte;" => Some(ObjectKind::BoxedByte(0)),
                                    "Ljava/lang/Short;" => Some(ObjectKind::BoxedShort(0)),
                                    "Ljava/lang/Character;" => Some(ObjectKind::BoxedChar(0)),
                                    _ => None,
                                };
                                if let (Some(kind), Some(obj)) = (kind, self.heap.get_mut((h - 1) as usize)) {
                                    obj.kind = kind;
                                }
                                if ty == class {
                                    // Framework enum constant: real name,
                                    // ordinal from known declaration order
                                    // when known, else encounter order.
                                    let known: &[&str] = match class.as_str() {
                                        "Landroid/graphics/PorterDuff$Mode;" => &["CLEAR","SRC","DST","SRC_OVER","DST_OVER","SRC_IN","DST_IN","SRC_OUT","DST_OUT","SRC_ATOP","DST_ATOP","XOR","DARKEN","LIGHTEN","MULTIPLY","SCREEN","OVERLAY"],
                                        "Landroid/graphics/Shader$TileMode;" => &["CLAMP","REPEAT","MIRROR","DECAL"],
                                        "Landroid/graphics/Paint$Style;" => &["FILL","STROKE","FILL_AND_STROKE"],
                                        "Landroid/graphics/Paint$Cap;" => &["BUTT","ROUND","SQUARE"],
                                        "Landroid/graphics/Paint$Join;" => &["MITER","ROUND","BEVEL"],
                                        "Landroid/graphics/Paint$Align;" => &["LEFT","CENTER","RIGHT"],
                                        "Landroid/text/TextUtils$TruncateAt;" => &["START","MIDDLE","END","MARQUEE","END_SMALL"],
                                        "Ljava/util/concurrent/TimeUnit;" => &["NANOSECONDS","MICROSECONDS","MILLISECONDS","SECONDS","MINUTES","HOURS","DAYS"],
                                        _ => crate::api37::api_type(&class).map(|t| t.enums.as_slice()).unwrap_or(&[]),
                                    };
                                    let ordinal = known.iter().position(|n| *n == name)
                                        .unwrap_or_else(|| self.statics.keys()
                                            .filter(|(c, _, t)| c == &class && t == &ty).count());
                                    let nh = self.alloc_string(&name);
                                    self.set_obj_field(h, "Ljava/lang/Enum;", "name", "Ljava/lang/String;", nh);
                                    self.set_obj_field(h, "Ljava/lang/Enum;", "ordinal", "I", ordinal as u32);
                                }
                            }
                            h
                        }
                    }
                    _ => 0,
                };
                if value != 0 || ty == "I" || ty == "Z" {
                    self.statics.insert(key, value);
                }
            }
        }
        self.auto_refs_left = left;
        let dpi = self.density_dpi() as u32;
        for name in ["DENSITY_DEVICE", "DENSITY_DEVICE_STABLE"] {
            self.statics.insert(("Landroid/util/DisplayMetrics;".into(), name.into(), "I".into()), dpi);
        }
        if added > 0 {
            self.log_framework(format!(
                "Android 17: {added} métodos framework referenciados por el DEX registrados con superficie declarada (implementaciones reales tienen prioridad)"));
            self.method_cache.borrow_mut().clear();
        }
    }

    pub(super) fn modern_auto_dispatch(
        &mut self,
        declaring: &str,
        recv: u32,
        args: &[u32],
        sig: &str,
        name: &str,
    ) -> Option<Result<Outcome, VmError>> {
        let own = self.object_class(recv).unwrap_or("").to_string();
        let key = (declaring.to_string(), name.to_string(), sig.to_string());
        let key_own = (own.clone(), name.to_string(), sig.to_string());
        if !self.modern_auto_methods.contains(&key) && !self.modern_auto_methods.contains(&key_own) {
            // Declared-but-unported View methods: same stateful
            // property semantics for simple getters/setters.
            let simple = (name.starts_with("set") && sig.ends_with(")V"))
                || ((name.starts_with("get") || name.starts_with("is") || name.starts_with("has")) && sig.starts_with("()"));
            let is_view = recv != 0 && crate::spaces::system_class(&declaring)
                && self.class_is(&own, "Landroid/view/View;");
            // Un aviso o registro que falta no debe cerrar la app: no hace nada
            // y A2_TRACE_AUTO lo apunta.
            let notice = recv != 0 && sig.ends_with(")V") && !name.starts_with('<') && crate::spaces::system_class(&declaring);
            if !(simple && is_view) && !notice {
                return None;
            }
        }
        // A2_TRACE_AUTO: métodos solo declarados que la app llega a usar.
        static TRACE: std::sync::OnceLock<Option<std::sync::Mutex<HashSet<String>>>> = std::sync::OnceLock::new();
        if let Some(seen) = TRACE.get_or_init(|| std::env::var_os("A2_TRACE_AUTO").map(|_| Default::default())) {
            let line = format!("{declaring}->{name}{sig}");
            if seen.lock().is_ok_and(|mut s| s.insert(line.clone())) { eprintln!("auto:{line}"); if declaring.starts_with("Ljava/util/Map$") { eprintln!("  receptor {own}"); } }
        }
        Some((|| -> Result<Outcome, VmError> {
            let ret = sig.rsplit(')').next().unwrap_or("V");
            // Stateful setter/getter pairs.
            if let Some(prop) = name.strip_prefix("set") {
                if !prop.is_empty() && args.len() > 1 {
                    self.set_obj_field(recv, declaring, &format!("a2:auto:{prop}"),
                        "Ljava/lang/Object;", args[1]);
                    if args.len() > 2 {
                        self.set_obj_field(recv, declaring, &format!("a2:auto:{prop}:2"),
                            "Ljava/lang/Object;", args[2]);
                    }
                }
            }
            if name == "execute" || name == "post" || name == "postDelayed"
                || name == "postOnAnimation" || name == "postOnAnimationDelayed" {
                let runnable = args.get(1).copied().unwrap_or(0);
                if runnable != 0 && self.object_class(runnable).is_some() {
                    let delay = if name.contains("Delayed") {
                        args.get(2).copied().unwrap_or(0) as u64
                    } else if name.contains("Animation") { 16 } else { 0 };
                    if delay == 0 && name == "execute" {
                        let _ = self.call_instance(runnable, "run", "()V", &[runnable]);
                    } else {
                        self.post_message((
                            std::time::Instant::now() + std::time::Duration::from_millis(delay.min(3_600_000)),
                            recv, 0, runnable));
                    }
                }
                return Ok(if ret == "Z" { Outcome::ReturnInt(1) } else { Outcome::ReturnVoid });
            }
            if name == "run" || name == "close" || name == "flush" || name == "<init>" {
                return Ok(Outcome::ReturnVoid);
            }
            if matches!((declaring, name), ("Ljava/lang/Long;", "getLong")
                | ("Ljava/lang/Integer;", "getInteger") | ("Ljava/lang/Boolean;", "getBoolean")) {
                // System property lookup with default, boxed result.
                let key = args.first().and_then(|h| self.string_value(*h)).unwrap_or("").to_string();
                let prop = self.system_props.get(&key).cloned();
                let h = match declaring {
                    "Ljava/lang/Long;" => {
                        let def = (args.get(1).copied().unwrap_or(0) as u64
                            | ((args.get(2).copied().unwrap_or(0) as u64) << 32)) as i64;
                        let v = prop.and_then(|v| v.parse::<i64>().ok()).unwrap_or(def);
                        let h = self.alloc_object("Ljava/lang/Long;")?;
                        if let Some(o) = self.heap.get_mut((h - 1) as usize) { o.kind = ObjectKind::BoxedLong(v); }
                        h
                    }
                    "Ljava/lang/Integer;" => {
                        let def = args.get(1).copied().unwrap_or(0) as i32;
                        let v = prop.and_then(|v| v.parse::<i32>().ok()).unwrap_or(def);
                        let h = self.alloc_object("Ljava/lang/Integer;")?;
                        if let Some(o) = self.heap.get_mut((h - 1) as usize) { o.kind = ObjectKind::BoxedInt(v); }
                        h
                    }
                    _ => {
                        let v = prop.map(|v| v.eq_ignore_ascii_case("true")).unwrap_or(false);
                        let h = self.alloc_object("Ljava/lang/Boolean;")?;
                        if let Some(o) = self.heap.get_mut((h - 1) as usize) { o.kind = ObjectKind::BoxedBool(v); }
                        h
                    }
                };
                return Ok(Outcome::ReturnObject(h));
            }
            if name == "equals" {
                return Ok(Outcome::ReturnInt(i32::from(recv == args.get(1).copied().unwrap_or(0))));
            }
            if name == "hashCode" { return Ok(Outcome::ReturnInt(recv as i32)); }
            if name == "compareTo" && declaring == "Ljava/lang/Enum;" {
                let a = self.obj_field(recv, "Ljava/lang/Enum;", "ordinal", "I") as i32;
                let b = self.obj_field(args.get(1).copied().unwrap_or(0), "Ljava/lang/Enum;", "ordinal", "I") as i32;
                return Ok(Outcome::ReturnInt(a - b));
            }
            if name == "compareTo" || name == "compare" { return Ok(Outcome::ReturnInt(0)); }
            if name == "ordinal" {
                return Ok(Outcome::ReturnInt(self.obj_field(recv, "Ljava/lang/Enum;", "ordinal", "I") as i32));
            }
            if name == "name" && ret == "Ljava/lang/String;" {
                let h = self.obj_field(recv, "Ljava/lang/Enum;", "name", "Ljava/lang/String;");
                return Ok(Outcome::ReturnObject(if h != 0 { h } else { self.alloc_string("") }));
            }
            // La configuración de No molestar siempre trae su regla manual.
            if name == "getZenModeConfig" {
                const CONFIG: &str = "Landroid/service/notification/ZenModeConfig;";
                const RULE: &str = "Landroid/service/notification/ZenModeConfig$ZenRule;";
                let config = self.alloc_object(CONFIG)?;
                let mark = self.local_roots.len();
                self.local_roots.push(config);
                let rule = self.alloc_object(RULE);
                self.local_roots.truncate(mark);
                self.set_obj_field(config, CONFIG, "manualRule", RULE, rule?);
                return Ok(Outcome::ReturnObject(config));
            }
            // Estados que nadie ha encendido: «sí» sería mentira.
            if ret == "Z" && (name.ends_with("Activated") || matches!(name, "isSafetyCenterEnabled" | "getRestrictBackground")) {
                return Ok(Outcome::ReturnInt(0));
            }
            if name == "isValidSubscriptionId" { return Ok(Outcome::ReturnInt((args.last().copied().unwrap_or(0) as i32 >= 0) as i32)); }
            // Sin respuesta, un Optional va vacío.
            if ret == "Ljava/util/Optional;" && !name.starts_with("get") {
                return self.call_static_sig("Ljava/util/Optional;", "empty", "()Ljava/util/Optional;", &[]);
            }
            // Sin SIM: INVALID_SUBSCRIPTION_ID.
            if declaring == "Landroid/telephony/SubscriptionManager;" && name.ends_with("SubscriptionId") && ret == "I" {
                return Ok(Outcome::ReturnInt(-1));
            }
            // Getter returning what the matching setter stored.
            for prefix in ["get", "is", "has"] {
                if let Some(prop) = name.strip_prefix(prefix) {
                    if !prop.is_empty() && sig.starts_with("()") {
                        let stored = self.obj_field(recv, declaring,
                            &format!("a2:auto:{prop}"), "Ljava/lang/Object;");
                        if stored != 0 {
                            return Ok(match ret {
                                "I" | "Z" | "B" | "S" | "C" | "F" => Outcome::ReturnInt(stored as i32),
                                "J" | "D" => Outcome::ReturnWide(stored as i64),
                                "V" => Outcome::ReturnVoid,
                                _ => Outcome::ReturnObject(stored),
                            });
                        }
                    }
                }
            }
            Ok(match ret {
                "V" => Outcome::ReturnVoid,
                "Z" => Outcome::ReturnInt(i32::from(
                    (name.starts_with("is") || name.starts_with("has") || name.starts_with("can")
                        || name.starts_with("should") || name.starts_with("supports")
                        || matches!(name, "add" | "remove" | "offer" | "post" | "send" | "requestFocus"))
                    && !matches!(name, "isEmpty" | "isNull" | "isDestroyed" | "isFinishing"
                        | "isCancelled" | "isCanceled" | "isClosed" | "isShutdown" | "isTerminated"
                        | "isAnonymousClass" | "isLocalClass" | "isSynthetic" | "isPrimitive"
                        | "isArray" | "isInterface" | "isEnum" | "isAnnotation" | "isHidden"
                        | "isRecord" | "isSealed" | "isMemberClass" | "isManualActive"
                        // View state that is off unless set.
                        | "isAllCaps" | "isSelected" | "isPressed" | "isActivated" | "isHovered"
                        | "isTextSelectable" | "isAccessibilityFocused" | "isInEditMode"
                        | "isHorizontallyScrollable" | "isSingleLine" | "isElegantTextHeight"
                        | "isFallbackLineSpacing" | "hasOnClickListeners" | "isScrollContainer"
                        | "isTemporarilyDetached" | "isInLayout" | "isLayoutRequested"))),
                "I" | "B" | "S" | "C" => Outcome::ReturnInt(match name {
                    "getMaxWidth" | "getMaxHeight" | "getMaxLines" | "getMaxEms" => i32::MAX,
                    "getWidth" | "getMeasuredWidth" => self.display_width,
                    "getHeight" | "getMeasuredHeight" => self.display_height,
                    "getDensityDpi" => 320,
                    "getColor" | "getBackgroundColor" => 0xff000000u32 as i32,
                    _ => 0,
                }),
                "F" => Outcome::ReturnInt(match name {
                    "getDensity" | "getScaledDensity" | "getAlpha" | "getScaleX" | "getScaleY"
                    | "getLineSpacingMultiplier" | "getTextScaleX" =>
                        1.0f32.to_bits() as i32,
                    "getRefreshRate" => 60.0f32.to_bits() as i32,
                    _ => 0.0f32.to_bits() as i32,
                }),
                "J" => Outcome::ReturnWide(match name {
                    "currentTimeMillis" | "elapsedRealtime" | "uptimeMillis" =>
                        self.boot_instant.elapsed().as_millis() as i64,
                    "nanoTime" => self.boot_instant.elapsed().as_nanos() as i64,
                    _ => 0,
                }),
                "D" => Outcome::ReturnWide(0.0f64.to_bits() as i64),
                "Ljava/lang/String;" | "Ljava/lang/CharSequence;" => {
                    let text = match name {
                        "getPackageName" | "getOpPackageName" | "getProcessName" =>
                            self.package_name.clone().unwrap_or_default(),
                        "getLanguage" => "es".to_string(),
                        "getCountry" => "ES".to_string(),
                        "toLanguageTag" => "es-ES".to_string(),
                        _ => String::new(),
                    };
                    Outcome::ReturnObject(self.alloc_string(&text))
                }
                _ if ret.starts_with('[') => {
                    Outcome::ReturnObject(self.alloc_array(ret, 0).unwrap_or(0))
                }
                _ => {
                    // Object return: builder/self, collections, or a
                    // fresh instance of the declared return type.
                    if recv != 0 && (ret == declaring || ret.contains("Builder;"))
                        && self.object_class(recv).map(|c| c == ret || self.class_is(c, ret)).unwrap_or(false) {
                        return Ok(Outcome::ReturnObject(recv));
                    }
                    if matches!(ret, "Ljava/util/List;" | "Ljava/util/Collection;"
                        | "Ljava/util/ArrayList;") {
                        let h = self.alloc_object("Ljava/util/ArrayList;")?;
                        let _ = self.call_instance(h, "<init>", "()V", &[h]);
                        return Ok(Outcome::ReturnObject(h));
                    }
                    if matches!(ret, "Ljava/util/Iterator;" | "Ljava/util/ListIterator;") {
                        // Unmodelled method: an empty (working) iterator.
                        self.log_framework(format!("{declaring}.{name}: iterador vacío (sin modelar)"));
                        let l = self.alloc_object("Ljava/util/ArrayList;")?;
                        let _ = self.call_instance(l, "<init>", "()V", &[l]);
                        let m = if ret.contains("List") { "listIterator" } else { "iterator" };
                        return self.call_instance(l, m, &format!("(){ret}"), &[l]);
                    }
                    if matches!(ret, "Ljava/util/Set;" | "Ljava/util/HashSet;") {
                        let h = self.alloc_object("Ljava/util/HashSet;")?;
                        let _ = self.call_instance(h, "<init>", "()V", &[h]);
                        return Ok(Outcome::ReturnObject(h));
                    }
                    if matches!(ret, "Ljava/util/Map;" | "Ljava/util/HashMap;") {
                        let h = self.alloc_object("Ljava/util/HashMap;")?;
                        let _ = self.call_instance(h, "<init>", "()V", &[h]);
                        return Ok(Outcome::ReturnObject(h));
                    }
                    if ret == "Landroid/graphics/Typeface;" {
                        let h = self.statics.get(&("Landroid/graphics/Typeface;".into(),
                            "DEFAULT".into(), "Landroid/graphics/Typeface;".into()))
                            .copied().unwrap_or(0);
                        return Ok(Outcome::ReturnObject(h));
                    }
                    if ret == "Ljava/lang/Class;" || ret == "Ljava/lang/Void;" {
                        return Ok(Outcome::ReturnObject(0));
                    }
                    if !self.classes.contains_key(ret) {
                        let sup = self.modern_guess_superclass(ret);
                        self.classes.insert(ret.to_string(), cls(ret, Some(sup.as_str()), vec![], vec![]));
                    }
                    // Enum-like: first static constant of that type.
                    // Recorrerlos todos es caro: se apunta mientras no haya más.
                    let count = self.statics.len();
                    let known = self.first_constants.get(ret).filter(|(n, key)| *n == count || key.is_some());
                    let key = match known {
                        Some((_, key)) => key.clone(),
                        None => {
                            let key = self.statics.iter().find(|((c, _, t), v)| c == ret && t == ret && **v != 0).map(|(k, _)| k.clone());
                            self.first_constants.insert(ret.to_string(), (count, key.clone()));
                            key
                        }
                    };
                    let constant = key.and_then(|k| self.statics.get(&k).copied()).unwrap_or(0);
                    if constant != 0 {
                        return Ok(Outcome::ReturnObject(constant));
                    }
                    match self.alloc_object(ret) {
                        Ok(h) => {
                            match ret {
                                "Ljava/lang/Boolean;" => if let Some(o) = self.heap.get_mut((h - 1) as usize) { o.kind = ObjectKind::BoxedBool(false); },
                                "Ljava/lang/Integer;" => if let Some(o) = self.heap.get_mut((h - 1) as usize) { o.kind = ObjectKind::BoxedInt(0); },
                                "Ljava/lang/Long;" => if let Some(o) = self.heap.get_mut((h - 1) as usize) { o.kind = ObjectKind::BoxedLong(0); },
                                "Ljava/lang/Float;" => if let Some(o) = self.heap.get_mut((h - 1) as usize) { o.kind = ObjectKind::BoxedFloat(0); },
                                "Ljava/lang/Double;" => if let Some(o) = self.heap.get_mut((h - 1) as usize) { o.kind = ObjectKind::BoxedDouble(0); },
                                _ => {}
                            }
                            if ret == "Landroid/graphics/Bitmap;" {
                                self.set_obj_field(h, ret, "mWidth", "I", 1);
                                self.set_obj_field(h, ret, "mHeight", "I", 1);
                            }
                            Outcome::ReturnObject(h)
                        }
                        Err(_) => Outcome::ReturnObject(0),
                    }
                }
            })
        })())
    }
}


/// android.graphics.RenderNode in software: each node records into its
/// own ARGB bitmap (beginRecording -> a RecordingCanvas bound to it) and
/// Canvas.drawRenderNode composites that bitmap with the node's
/// position, translation, scale (around the pivot) and alpha, in the
/// drawing canvas's current matrix/clip. This is how Compose
/// (GraphicsLayer) and RecyclerView draw on API 29+.
impl Vm {
    const RN: &'static str = "Landroid/graphics/RenderNode;";

    fn render_node_f(&self, node: u32, key: &str, default: f32) -> f32 {
        // key is "a2:setX" -> fields "a2:setX" / "a2:setX:set"
        if self.obj_field(node, Self::RN, &format!("{key}:set"), "I") != 0 {
            f32::from_bits(self.obj_field(node, Self::RN, key, "I"))
        } else {
            default
        }
    }

    fn render_node_begin(&mut self, node: u32, args: &[u32]) -> Result<u32, VmError> {
        let (mut w, mut h) = (args.get(1).copied().unwrap_or(0) as i32, args.get(2).copied().unwrap_or(0) as i32);
        if args.len() < 3 {
            w = self.obj_field(node, Self::RN, "a2:width", "I") as i32;
            h = self.obj_field(node, Self::RN, "a2:height", "I") as i32;
        }
        let (w, h) = (w.clamp(0, 8192) as usize, h.clamp(0, 8192) as usize);
        self.render_node_discard(node);
        let canvas = self.alloc_object("Landroid/graphics/RecordingCanvas;")?;
        let bitmap = self.alloc_object("Landroid/graphics/Bitmap;")?;
        self.set_obj_field(bitmap, "Landroid/graphics/Bitmap;", "mWidth", "I", w as u32);
        self.set_obj_field(bitmap, "Landroid/graphics/Bitmap;", "mHeight", "I", h as u32);
        self.bitmaps.insert(bitmap, gui::GuiImage::new(w, h, 0));
        self.canvas_targets.insert(canvas, bitmap);
        self.set_obj_field(node, Self::RN, "a2:canvas", "Landroid/graphics/Canvas;", canvas);
        self.set_obj_field(node, Self::RN, "a2:bitmap", "Landroid/graphics/Bitmap;", bitmap);
        self.set_obj_field(node, Self::RN, "a2:hasDisplayList", "Z", 0);
        Ok(canvas)
    }

    fn render_node_end(&mut self, node: u32) {
        let canvas = self.obj_field(node, Self::RN, "a2:canvas", "Landroid/graphics/Canvas;");
        if crate::env_set!("A2_RN_STATS") {
            let bmp = self.obj_field(node, Self::RN, "a2:bitmap", "Landroid/graphics/Bitmap;");
            if let Some(img) = self.bitmaps.get(&bmp) {
                let opaque = img.pixels.iter().filter(|p| *p >> 24 != 0).count();
                eprintln!("[rn] node={node} {}x{} opaque={opaque}", img.width, img.height);
            }
        }
        self.canvas_targets.remove(&canvas);
        self.canvas_states.remove(&canvas);
        self.set_obj_field(node, Self::RN, "a2:canvas", "Landroid/graphics/Canvas;", 0);
        self.set_obj_field(node, Self::RN, "a2:hasDisplayList", "Z", 1);
    }

    fn render_node_discard(&mut self, node: u32) {
        let canvas = self.obj_field(node, Self::RN, "a2:canvas", "Landroid/graphics/Canvas;");
        if canvas != 0 {
            self.canvas_targets.remove(&canvas);
            self.canvas_states.remove(&canvas);
        }
        let bitmap = self.obj_field(node, Self::RN, "a2:bitmap", "Landroid/graphics/Bitmap;");
        if bitmap != 0 {
            self.bitmaps.remove(&bitmap);
        }
        self.set_obj_field(node, Self::RN, "a2:bitmap", "Landroid/graphics/Bitmap;", 0);
        self.set_obj_field(node, Self::RN, "a2:hasDisplayList", "Z", 0);
    }

    fn draw_render_node_via_canvas(&mut self, canvas: u32, node: u32, bitmap: u32) {
        let left = self.obj_field(node, Self::RN, "a2:left", "I") as i32 as f32;
        let top = self.obj_field(node, Self::RN, "a2:top", "I") as i32 as f32;
        let tx = self.render_node_f(node, "a2:setTranslationX", 0.0);
        let ty = self.render_node_f(node, "a2:setTranslationY", 0.0);
        let sx = self.render_node_f(node, "a2:setScaleX", 1.0);
        let sy = self.render_node_f(node, "a2:setScaleY", 1.0);
        let px = self.render_node_f(node, "a2:setPivotX", 0.0);
        let py = self.render_node_f(node, "a2:setPivotY", 0.0);
        let alpha = self.render_node_f(node, "a2:setAlpha", 1.0).clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return;
        }
        let f = |v: f32| v.to_bits();
        let _ = self.call_instance(canvas, "save", "()I", &[canvas]);
        let _ = self.call_instance(canvas, "translate", "(FF)V", &[canvas, f(left + tx), f(top + ty)]);
        if sx != 1.0 || sy != 1.0 {
            let _ = self.call_instance(canvas, "scale", "(FFFF)V", &[canvas, f(sx), f(sy), f(px), f(py)]);
        }
        let mut paint = 0;
        if alpha < 1.0 {
            if let Ok(p) = self.alloc_object("Landroid/graphics/Paint;") {
                let _ = self.call_instance(p, "<init>", "()V", &[p]);
                let _ = self.call_instance(p, "setAlpha", "(I)V", &[p, (alpha * 255.0).round() as u32]);
                paint = p;
            }
        }
        let _ = self.call_instance(canvas, "drawBitmap", "(Landroid/graphics/Bitmap;FFLandroid/graphics/Paint;)V",
            &[canvas, bitmap, 0, 0, paint]);
        let _ = self.call_instance(canvas, "restore", "()V", &[canvas]);
    }

    pub(crate) fn draw_render_node(&mut self, canvas: u32, node: u32) {
        if node == 0 || self.obj_field(node, Self::RN, "a2:hasDisplayList", "Z") == 0 {
            return;
        }
        let bitmap = self.obj_field(node, Self::RN, "a2:bitmap", "Landroid/graphics/Bitmap;");
        let target = self.canvas_draw_target(canvas).0;
        if bitmap == 0 || bitmap == target {
            return;
        }
        if target == 0 {
            // The window's own canvas (view-tree renderer): replay the
            // node's pixels through the ordinary Canvas operations.
            self.draw_render_node_via_canvas(canvas, node, bitmap);
            return;
        }
        let left = self.obj_field(node, Self::RN, "a2:left", "I") as i32 as f32;
        let top = self.obj_field(node, Self::RN, "a2:top", "I") as i32 as f32;
        let tx = self.render_node_f(node, "a2:setTranslationX", 0.0);
        let ty = self.render_node_f(node, "a2:setTranslationY", 0.0);
        let sx = self.render_node_f(node, "a2:setScaleX", 1.0);
        let sy = self.render_node_f(node, "a2:setScaleY", 1.0);
        let px = self.render_node_f(node, "a2:setPivotX", 0.0);
        let py = self.render_node_f(node, "a2:setPivotY", 0.0);
        let alpha = self.render_node_f(node, "a2:setAlpha", 1.0).clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return;
        }
        let Some(src) = self.bitmaps.remove(&bitmap) else { return };
        let mut state = self.canvas_states.get(&canvas).cloned().unwrap_or_default();
        state.translate(left + tx, top + ty);
        if sx != 1.0 || sy != 1.0 {
            state.scale_pivot(sx, sy, px, py);
        }
        let paint = gui::PaintData { color: ((alpha * 255.0).round() as u32) << 24, ..Default::default() };
        if let Some(path) = self.render_node_clip(node) {
            state.clip_path(&path, gui::RegionOp::Intersect);
        }
        if let Some(dst) = self.bitmaps.get_mut(&target) {
            state.draw_bitmap(dst, &src, 0.0, 0.0, &paint);
        }
        self.bitmaps.insert(bitmap, src);
    }
}

type Ref = (String, String, String);

/// Métodos y campos del framework que nombra un DEX: (clase, nombre, tipo).
#[derive(Default)]
pub(crate) struct FrameworkRefs { methods: Vec<Ref>, fields: Vec<Ref> }

/// Clases que ponen las apps, vistas desde sus DEX.
struct AppClasses<'a> {
    classes: &'a crate::classmap::ClassMap,
    shadowed: &'a crate::object::FxMap<String, (usize, usize)>,
    dexes: &'a [Arc<asteroid_dex::DexFile>],
}

impl AppClasses<'_> {
    fn origin(&self, desc: &str) -> Option<(&Arc<asteroid_dex::DexFile>, usize)> {
        self.classes.origin(desc).or_else(|| self.shadowed.get(desc).map(|(d, n)| (&self.dexes[*d], *n)))
    }
    fn superclass(&self, desc: &str) -> Option<Option<String>> {
        let (dex, n) = self.origin(desc)?;
        Some(dex.peek_class_head(n).and_then(|h| h.1))
    }
    fn is_framework(&self, desc: &str) -> bool {
        ["Landroid/", "Ljava/", "Ljavax/", "Lorg/json/", "Lorg/apache/", "Lcom/android/"].iter().any(|p| desc.starts_with(p))
            && self.origin(desc).is_none()
    }
    /// Primer ancestro que no es de la app, si es de Android o un ejecutor.
    fn system_ancestor(&self, desc: &str) -> Option<String> {
        let mut cur = desc.to_string();
        for _ in 0..40 {
            match self.superclass(&cur) {
                Some(sup) => cur = sup?,
                // De Java, solo los ejecutores: en `Object` se colaría lo que la
                // app promete por una interfaz.
                None => return (self.is_framework(&cur) && (cur.starts_with("Landroid/") || cur.starts_with("Ljava/util/concurrent/"))).then_some(cur),
            }
        }
        None
    }
}

fn framework_refs(apps: &AppClasses, dex: &asteroid_dex::DexFile) -> FrameworkRefs {
    use std::collections::{HashMap, HashSet};
    enum Owner { Framework(String), App(String, String), Other }
    let mut refs: Vec<Ref> = Vec::new();
    let mut fields: Vec<Ref> = Vec::new();
    // Métodos que define cada clase de app consultada.
    let mut own_methods: HashMap<String, HashSet<(String, String)>> = HashMap::new();
    let mut above: HashMap<String, Vec<String>> = HashMap::new();
    let owners: Vec<Owner> = (0..dex.types.len()).map(|n| match dex.peek_type(n) {
        Some(t) if apps.is_framework(&t) => Owner::Framework(t),
        Some(t) if apps.origin(&t).is_some() => apps.system_ancestor(&t).map_or(Owner::Other, |a| Owner::App(t, a)),
        _ => Owner::Other,
    }).collect();
    let signature = |p: asteroid_dex::Proto| format!("({}){}", p.parameters.join(""), p.return_type);
    // Solo se montan las firmas que hacen falta.
    let sigs: Vec<std::cell::OnceCell<String>> = (0..dex.protos.len()).map(|_| Default::default()).collect();
    let sig_of = |n: usize| sigs.get(n).map(|s| s.get_or_init(|| dex.peek_proto(n).map(signature).unwrap_or_default()));
    for n in 0..dex.methods.len() {
        let (owner, name, proto) = match &dex.raw {
            Some(raw) => {
                let Ok((c, p, name)) = raw.method_ids(n) else { continue };
                let Some(owner) = owners.get(c).filter(|o| !matches!(o, Owner::Other)) else { continue };
                let Ok(name) = raw.string(name) else { continue };
                (owner, name, p)
            }
            None => {
                let m = &dex.methods[n];
                let Some(c) = dex.types.iter().position(|t| *t == m.class_type) else {
                    if apps.is_framework(&m.class_type) {
                        if let Some(sig) = sig_of(m.proto_index) { refs.push((m.class_type.clone(), m.name.clone(), sig.clone())); }
                    }
                    continue;
                };
                (&owners[c], m.name.clone(), m.proto_index)
            }
        };
        let Some(sig) = sig_of(proto).filter(|s| !s.is_empty()) else { continue };
        match owner {
            Owner::Framework(class) => refs.push((class.clone(), name, sig.clone())),
            // App subclasses calling an inherited framework method
            // (WaTextView.isAllCaps → TextView.isAllCaps): the DEX
            // ref names the app class, so declare the method on
            // the first framework ancestor.
            Owner::App(class, ancestor) if name != "<init>" && name != "<clinit>" => {
                let key = (name, sig.clone());
                // Superclases e interfaces de la app: un método por
                // defecto de una interfaz suya tampoco es del sistema.
                let mut pending = vec![class.clone()];
                let mut seen: HashSet<String> = HashSet::new();
                let mut own = false;
                while let Some(c) = pending.pop() {
                    let Some((dex, ci)) = apps.origin(&c) else { continue };
                    if !seen.insert(c.clone()) { continue; }
                    let above = above.entry(c.clone()).or_insert_with(|| {
                        let mut v = dex.peek_class(ci, false).map(|k| k.interfaces).unwrap_or_default();
                        v.extend(dex.peek_class_head(ci).and_then(|h| h.1));
                        v
                    });
                    own = own_methods.entry(c).or_insert_with(|| {
                        dex.class_methods(ci).into_iter().filter_map(|m| {
                            let m = dex.peek_method(m)?;
                            Some((m.name, signature(dex.peek_proto(m.proto_index)?)))
                        }).collect()
                    }).contains(&key);
                    if own { break; }
                    pending.extend(above.iter().cloned());
                }
                if !own { refs.push((ancestor.clone(), key.0, key.1)); }
            }
            _ => {}
        }
    }
    for n in 0..dex.fields.len() {
        if let Some(raw) = &dex.raw {
            if raw.field_class(n).is_some_and(|c| !matches!(owners.get(c), Some(Owner::Framework(_)))) { continue; }
        }
        if let Some(f) = dex.peek_field(n).filter(|f| apps.is_framework(&f.class_type)) {
            fields.push((f.class_type, f.name, f.field_type));
        }
    }
    refs.sort_unstable(); refs.dedup();
    fields.sort_unstable(); fields.dedup();
    FrameworkRefs { methods: refs, fields }
}

#[cfg(test)]
mod tests {
    use crate::{profile::ApiProfile, Vm};
    use std::collections::BTreeMap;

    /// Cada cambio de app puede volver a activar el perfil: repetirlo no
    /// debe cambiar ninguna clase ni ningún objeto estático (BoringLayout
    /// ganaba un getPaint() vacío a la segunda y Peek no abría tras ES).
    #[test]
    fn switching_profile_twice_changes_nothing() {
        let _turn = crate::profile_turn();
        let snapshot = |vm: &Vm| {
            let classes: BTreeMap<String, Vec<String>> = vm.classes.values().map(|c| {
                let mut v: Vec<String> = c.methods.iter().map(|m| format!("{}{}", m.name, m.signature)).collect();
                v.extend(c.static_fields.iter().chain(&c.instance_fields).map(|f| format!("{}:{}", f.name, f.type_desc)));
                v.push(format!("super {:?}", c.superclass));
                (c.descriptor.clone(), v)
            }).collect();
            let statics: BTreeMap<String, u32> = vm.statics.iter().map(|((c, n, t), v)| (format!("{c}{n}:{t}"), *v)).collect();
            (classes, statics)
        };
        let mut vm = Vm::empty();
        vm.register_android_framework();
        vm.switch_api_profile(ApiProfile::Android17);
        let (c1, s1) = snapshot(&vm);
        vm.switch_api_profile(ApiProfile::Android2);
        vm.switch_api_profile(ApiProfile::Android17);
        let (c2, s2) = snapshot(&vm);
        let mut diff = Vec::new();
        for (k, v) in &c2 {
            match c1.get(k) {
                None => diff.push(format!("clase nueva {k}")),
                Some(old) if old != v => diff.push(format!("{k}: {:?}", v.iter().filter(|m| !old.contains(m)).collect::<Vec<_>>())),
                _ => {}
            }
        }
        for (k, v) in &s2 {
            // Los textos de versión dependen del perfil: se crean cada vez.
            if k.starts_with("Landroid/os/Build$VERSION;") { continue; }
            if s1.get(k) != Some(v) { diff.push(format!("estático {k}: {:?} -> {v}", s1.get(k))); }
        }
        assert!(diff.is_empty(), "{} cambios:\n{}", diff.len(), diff.join("\n"));
    }
}
