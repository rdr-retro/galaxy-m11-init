//! Compositor Liquid Glass de Asteroid (hito 2, 2026-12-28).
//!
//! La app solo marca el elemento; el sistema lo rellena. Marca:
//! `view.setTag("asteroid:liquid-glass")` o `android:tag` en XML, con
//! parámetros opcionales separados por `;`:
//! `asteroid:liquid-glass;shape=capsule;radius=24;tint=0x3366ccff;interactive=1`
//! (`radius` en dp; `shape=rounded` usa el radio, por defecto cápsula).
//! `blur=<dp>` añade un desenfoque gaussiano ligero POR ENCIMA del
//! cristal sin perderlo (`frost=light` = `blur=3`); sin él, el aspecto
//! aprobado nítido. En nivel Fake el blur se ignora.
//! `hole=<cx>,<cy>,<r>` (dp relativos a la esquina del elemento,
//! repetible, máx. 4) deja un círculo sin cristal para el contenido
//! que va SOBRE el material. El dock ya no lo usa: el disco bajo
//! cada icono se limpiaba por difusión y se veía una sombra
//! difuminada debajo de cada app (Raúl, 2026-12-29); usa `fg=`.
//! `alpha=<0..1>` funde el cristal al retirar el elemento.
//! `fg=<cx>,<cy>,<r>` redibuja el icono POR ENCIMA del cristal ya
//! compuesto, nitido y sin que el material le afecte (iconos de las
//! pildoras de bloqueo y de cada app del dock, ordenes de Raul
//! 2026-12-28/29). El fondo muestreado es el fondo real puro, sin
//! disco limpiado por difusion bajo el icono, que se veia como una
//! sombra difuminada (correccion de Raul: «debajo de los iconos hay
//! una sombra con desenfoque quitala»). Si el icono es el src de la
//! vista no se dibuja en la primera pasada (`take_fg_src` lo retira
//! antes de pintar el arbol y lo restaura despues); si va pintado en
//! el lienzo de la vista (dock) el compositor guarda su disco,
//! rellena con el fondo de pantalla real antes de componer y lo
//! restaura encima tras el cristal.
//! `ox=<dp>`/`ow=<dp>`/`oy=<dp>`/`oh=<dp>` desplazan/ensanchan la
//! geometría del cristal respecto a la vista (tiradores pegados al
//! borde de pantalla: el cristal se extiende fuera para que el lado
//! del borde sea recto).
//! `strip=1` marca una franja completa de lado a lado (slider de
//! bloqueo entero, forma completa sin pildora, orden de Raul
//! 2026-12-28): lente cilindrica, lupa solo en vertical, sin
//! desplazar el fondo ni el icono en horizontal.
//! Marca de máscara para texto: `asteroid:liquid-glass-mask` con
//! `tint=0xAARRGGBB` opcional; el cristal vive dentro de la forma
//! real de los glifos renderizados (reloj de bloqueo), no en un
//! rectángulo detrás. La app pone el texto transparente y el
//! sistema compone el cristal con su máscara.
//! Con `canvas=<alfa>` la máscara sale del alfa del lienzo propio
//! de una vista que se dibuja a sí misma (la forma que morfea en
//! la pantalla de llamada, orden de Raúl 2026-12-28): la vista
//! pinta su forma con ese alfa bajo para que el fondo se vea tras
//! el cristal, y el sistema escala ese alfa a cobertura completa.
//! Así el cristal acompaña el cambio de forma frame a frame.
//!
//! Todos los elementos marcados del árbol forman UN `GlassContainer`
//! con backdrop compartido, como `GlassEffectContainer` de Apple.
//! Se compone tras dibujar la app y antes de los overlays del sistema
//! (diálogos, cortina, navegación quedan encima del cristal).
//! El frame quieto no llega aquí: `render_gui_if_needed` devuelve
//! `Unchanged` y no se redibuja nada. En Android normal la feature
//! `es.raul.asteroid.liquid_glass` no existe y la app usa Material
//! Design; ver `docs/liquid-glass.md`.
//! Marca `asteroid:liquid-glass-fg` en una vista de texto: va POR
//! ENCIMA del cristal (texto de las píldoras de bloqueo con
//! gaussiano, orden de Raúl 2026-12-29): se retira de la primera
//! pasada y el compositor la redibuja tras componer, nítida y sin
//! que el desenfoque le afecte.

use crate::gui::{Framebuffer, ViewNode};
use crate::Vm;
use asteroid_liquid_glass::{GlassContainer, GlassElement, Quality};
use std::cell::RefCell;

pub(crate) const TAG_PREFIX: &str = "asteroid:liquid-glass";
pub(crate) const FG_TAG: &str = "asteroid:liquid-glass-fg";

/// Marca de una vista: XML (node.tag) o setTag en runtime (mTag).
fn node_tag(vm: &Vm, node: &ViewNode) -> String {
    let mut tag = node.tag.clone();
    if !tag.starts_with(TAG_PREFIX) && node.handle != 0 {
        let h = vm.obj_field(node.handle, "Landroid/view/View;", "mTag", "Ljava/lang/Object;");
        if h != 0 {
            if let Some(s) = vm.string_value(h) {
                tag = s.to_string();
            }
        }
    }
    tag
}

struct Compositor {
    container: GlassContainer,
    quality: Quality,
    logged: bool,
}

thread_local! {
    static COMPOSITOR: RefCell<Option<Compositor>> = const { RefCell::new(None) };
    /// Formas quietas de cristal, por vista.
    static STILL: RefCell<std::collections::HashMap<u32, crate::shade_glass::Still>> = Default::default();
    /// Elementos y máscaras de la última línea del registro.
    static LOGGED: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// RAM total en MB desde /proc/meminfo (0 si no se puede leer: el
/// nivel cae a Reduced, nunca a Full a ciegas).
fn ram_mb() -> u32 {
    let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            if let Some(kb) = rest.split_whitespace().next() {
                return (kb.parse::<u64>().unwrap_or(0) / 1024) as u32;
            }
        }
    }
    0
}

/// Nivel automático e invisible; `ASTEROID_LIQUID_GLASS` lo fuerza
/// para pruebas (`full|reduced|fake|off`).
fn pick_quality(pixels: usize) -> Option<Quality> {
    match std::env::var("ASTEROID_LIQUID_GLASS").ok().as_deref() {
        Some("off") => None,
        Some("full") => Some(Quality::Full),
        Some("reduced") => Some(Quality::Reduced),
        Some("fake") => Some(Quality::Fake),
        _ => {
            let ram = ram_mb();
            Some(if ram == 0 {
                Quality::Reduced
            } else {
                Quality::auto(ram, pixels)
            })
        }
    }
}

/// Parsea la marca de una vista. `None` si no es Liquid Glass.
fn parse_tag(tag: &str, bounds: (i32, i32, i32, i32), density: f32, pressed: bool)
    -> Option<GlassElement>
{
    let rest = tag.trim().strip_prefix(TAG_PREFIX)?;
    if !rest.is_empty() && !rest.starts_with(';') {
        return None;
    }
    let (x, y, w, h) = bounds;
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut el = GlassElement::capsule(x as f32, y as f32, w as f32, h as f32);
    for part in rest.split(';').skip(1) {
        let Some((k, v)) = part.split_once('=') else { continue };
        match (k.trim(), v.trim()) {
            ("shape", "rounded") => el.radius = 16.0 * density,
            ("shape", "capsule") => el.radius = h as f32 / 2.0,
            ("radius", v) => {
                if let Ok(dp) = v.parse::<f32>() {
                    el.radius = dp * density;
                }
            }
            ("tint", v) => {
                let hex = v.strip_prefix("0x").unwrap_or(v);
                if let Ok(t) = u32::from_str_radix(hex, 16) {
                    el.tint = t;
                }
            }
            ("interactive", v) => el.interactive = v == "1" || v == "true",
            // Cristal limpio del dock: nada dentro ni líneas en esquinas.
            ("clean", v) => el.clean = v == "1" || v == "true",
            // Panel grande (cortina): sin lupa gigante, borde
            // inferior redondeado, blur reducido.
            ("panel", v) => el.panel = v == "1" || v == "true",
            // Franja completa lado a lado: lente cilindrica.
            ("strip", v) => el.strip = v == "1" || v == "true",
            // Sin sombra interior ni gaussiano (pildoras de
            // bloqueo): cristal limpio, nada de halo oscuro.
            ("noshade", v) => el.no_shade = v == "1" || v == "true",
            // Gaussiano ligero opt-in sobre el cristal (dp -> px).
            ("blur", v) => {
                if let Ok(dp) = v.parse::<f32>() {
                    el.blur = dp.clamp(0.0, 12.0) * density;
                }
            }
            ("frost", "light") => el.blur = 3.0 * density,
            ("frost", "none") => el.blur = 0.0,
            // Geometría extendida fuera de la vista (tiradores en
            // el borde: lado recto pegado a pantalla).
            ("ox", v) => {
                if let Ok(dp) = v.parse::<f32>() {
                    el.x += dp * density;
                }
            }
            ("ow", v) => {
                if let Ok(dp) = v.parse::<f32>() {
                    el.w += dp * density;
                }
            }
            ("oy", v) => {
                if let Ok(dp) = v.parse::<f32>() {
                    el.y += dp * density;
                }
            }
            ("oh", v) => {
                if let Ok(dp) = v.parse::<f32>() {
                    el.h += dp * density;
                }
            }
            ("alpha", v) => {
                if let Ok(a) = v.parse::<f32>() {
                    el.alpha = a.clamp(0.0, 1.0);
                }
            }
            ("hole", v) => {
                let n: Vec<f32> = v.split(',').filter_map(|t| t.trim().parse().ok()).collect();
                if n.len() == 3 && (el.holes_n as usize) < 4 {
                    let i = el.holes_n as usize;
                    el.holes[i] = (x as f32 + n[0] * density,
                                   y as f32 + n[1] * density,
                                   n[2] * density);
                    el.holes_n += 1;
                }
            }
            // Icono por encima del cristal: disco limpio en el
            // fondo muestreado, cristal encima y redibujo despues.
            ("fg", v) => {
                let n: Vec<f32> = v.split(',').filter_map(|t| t.trim().parse().ok()).collect();
                if n.len() == 3 && (el.fg_holes_n as usize) < 4 {
                    let i = el.fg_holes_n as usize;
                    el.fg_holes[i] = (x as f32 + n[0] * density,
                                      y as f32 + n[1] * density,
                                      n[2] * density);
                    el.fg_holes_n += 1;
                }
            }
            _ => {}
        }
    }
    // Pulsado + interactivo: el especular se refuerza, como Apple.
    if pressed && el.interactive {
        el.interactive = true;
    }
    Some(el)
}

pub(crate) const MASK_PREFIX: &str = "asteroid:liquid-glass-mask";

/// Parsea la marca de máscara; devuelve el tinte (0 sin él) y, si
/// va `canvas=<alfa>`, el alfa con que la vista pintó su forma en
/// su lienzo propio.
fn parse_mask_tag(tag: &str) -> Option<(u32, Option<u8>)> {
    let rest = tag.trim().strip_prefix(MASK_PREFIX)?;
    if !rest.is_empty() && !rest.starts_with(';') {
        return None;
    }
    let mut tint = 0u32;
    let mut canvas = None;
    for part in rest.split(';').skip(1) {
        match part.split_once('=') {
            Some(("tint", v)) => {
                let hex = v.trim().strip_prefix("0x").unwrap_or(v.trim());
                if let Ok(t) = u32::from_str_radix(hex, 16) {
                    tint = t;
                }
            }
            Some(("canvas", v)) => {
                if let Ok(a) = v.trim().parse::<u8>() {
                    if a > 0 {
                        canvas = Some(a);
                    }
                }
            }
            _ => {}
        }
    }
    Some((tint, canvas))
}

fn collect(vm: &Vm, node: &ViewNode, density: f32, out: &mut Vec<GlassElement>,
           masks: &mut Vec<(ViewNode, u32, Option<u8>)>,
           foreground: &mut Vec<(ViewNode, f32, Vec<(f32, f32, f32)>)>,
           foreground_text: &mut Vec<ViewNode>) {
    if node.visibility != 0 {
        return;
    }
    // Marca XML (node.tag) o setTag en runtime (campo mTag de la vista).
    let mut tag = node.tag.clone();
    if !tag.starts_with(TAG_PREFIX) && node.handle != 0 {
        let h = vm.obj_field(node.handle, "Landroid/view/View;", "mTag", "Ljava/lang/Object;");
        if h != 0 {
            if let Some(s) = vm.string_value(h) {
                tag = s.to_string();
            }
        }
    }
    if tag == FG_TAG {
        foreground_text.push(node.clone());
    } else if let Some((tint, canvas)) = parse_mask_tag(&tag) {
        masks.push((node.clone(), tint, canvas));
    } else if let Some(el) = parse_tag(&tag, node.bounds, density, node.pressed) {
        if el.fg_holes_n > 0 {
            let discs = el.fg_holes[..(el.fg_holes_n as usize).min(4)].to_vec();
            foreground.push((node.clone(), el.alpha, discs));
        }
        out.push(el);
    }
    for child in &node.children {
        collect(vm, child, density, out, masks, foreground, foreground_text);
    }
}

/// ¿Hay cristal visible en el árbol? Marca de elemento o de máscara
/// en una vista visible, sin exigir bounds: antes de colocar, el
/// dock puede medir cero y aun así este fotograma va en CPU.
pub(crate) fn tree_has_glass(vm: &Vm) -> bool {
    fn walk(vm: &Vm, node: &ViewNode) -> bool {
        if node.visibility != 0 {
            return false;
        }
        let mut tag = node.tag.clone();
        if !tag.starts_with(TAG_PREFIX) && node.handle != 0 {
            let h = vm.obj_field(node.handle, "Landroid/view/View;", "mTag", "Ljava/lang/Object;");
            if h != 0 {
                if let Some(s) = vm.string_value(h) {
                    tag = s.to_string();
                }
            }
        }
        tag.starts_with(TAG_PREFIX) || node.children.iter().any(|c| walk(vm, c))
    }
    vm.content_view.as_ref().is_some_and(|root| walk(vm, root))
}

/// Retira el src (icono) de las vistas marcadas `fg=` antes de
/// pintar el árbol: así el fondo que muestrea el cristal es el
/// fondo real, sin el icono refractado debajo ni disco limpiado
/// por difusión que se veía como sombra difuminada bajo el icono.
/// Devuelve (handle, imagen) para restaurarlo tras pintar; el
/// compositor lo redibuja por encima del cristal.
pub(crate) struct FgTaken {
    src: Vec<(u32, crate::gui::GuiImage)>,
    hidden: Vec<(u32, i32)>,
}

pub(crate) fn take_fg_src(vm: &mut Vm) -> FgTaken {
    fn handles(vm: &Vm, node: &ViewNode, out: &mut Vec<u32>) {
        if node.visibility != 0 {
            return;
        }
        let mut tag = node.tag.clone();
        if !tag.starts_with(TAG_PREFIX) && node.handle != 0 {
            let h = vm.obj_field(node.handle, "Landroid/view/View;", "mTag", "Ljava/lang/Object;");
            if h != 0 {
                if let Some(s) = vm.string_value(h) {
                    tag = s.to_string();
                }
            }
        }
        if tag.starts_with(TAG_PREFIX) && tag.contains(";fg=") && node.src_image.is_some() {
            out.push(node.handle);
        }
        if tag == FG_TAG {
            out.push(node.handle);
        }
        for child in &node.children {
            handles(vm, child, out);
        }
    }
    fn take(node: &mut ViewNode, want: &[u32], out: &mut Vec<(u32, crate::gui::GuiImage)>,
            hidden: &mut Vec<(u32, i32)>) {
        if want.contains(&node.handle) {
            if node.tag == FG_TAG || (node.src_image.is_none() && !node.text.is_empty()) {
                // Texto fg: fuera de la primera pasada; el
                // compositor lo redibuja sobre el cristal.
                hidden.push((node.handle, node.visibility));
                node.visibility = 4;
            } else if let Some(img) = node.src_image.take() {
                out.push((node.handle, img));
            }
        }
        for child in &mut node.children {
            take(child, want, out, hidden);
        }
    }
    let mut want = Vec::new();
    if let Some(root) = vm.content_view.as_ref() {
        handles(vm, root, &mut want);
    }
    let mut taken = Vec::new();
    let mut hidden = Vec::new();
    if !want.is_empty() {
        if let Some(root) = vm.content_view.as_mut() {
            take(root, &want, &mut taken, &mut hidden);
        }
    }
    FgTaken { src: taken, hidden }
}

/// Restaura los src retirados por `take_fg_src` (tras pintar el
/// árbol, antes de componer: el compositor los necesita para
/// redibujar el icono por encima del cristal).
pub(crate) fn restore_fg_src(vm: &mut Vm, taken: FgTaken) {
    fn put(node: &mut ViewNode, taken: &mut Vec<(u32, crate::gui::GuiImage)>,
           hidden: &mut Vec<(u32, i32)>) {
        if let Some(i) = taken.iter().position(|(h, _)| *h == node.handle) {
            let (_, img) = taken.swap_remove(i);
            node.src_image = Some(img);
        }
        if let Some(i) = hidden.iter().position(|(h, _)| *h == node.handle) {
            let (_, vis) = hidden.swap_remove(i);
            node.visibility = vis;
        }
        for child in &mut node.children {
            put(child, taken, hidden);
        }
    }
    let FgTaken { src: mut taken, hidden: mut hidden } = taken;
    if taken.is_empty() && hidden.is_empty() {
        return;
    }
    if let Some(root) = vm.content_view.as_mut() {
        put(root, &mut taken, &mut hidden);
    }
}

/// Marca de los textos que van directamente sobre el fondo de pantalla: el
/// sistema les pone tinta clara u oscura según el trozo que tienen detrás
/// (orden de Raúl 2026-12-29: en el bloqueo no se leían).
const INK_TAG: &str = "asteroid:auto-ink";
const INKS: [u32; 2] = [0xffff_ffff, 0xff19_1c1e];

type Ink = (u32, Option<u32>, Vec<(Vec<(String,bool)>, u32)>, [Option<crate::gui::GuiImage>; 4]);
pub(crate) struct Inked(Vec<Ink>);

/// Cambia la tinta de los textos marcados antes de pintar el árbol.
pub(crate) fn auto_ink(vm: &mut Vm, w: usize, h: usize) -> Inked {
    fn walk(node: &mut ViewNode, wall: &[u32], w: usize, out: &mut Inked) {
        if node.visibility != 0 { return; }
        if node.tag == INK_TAG && !node.text.is_empty() {
            let h = wall.len() / w;
            let b = node.bounds;
            let (mut sum, mut n) = (0, 0);
            for iy in 0..4 { for ix in 0..16 {
                let (x, y) = (b.0 + b.2 * (2 * ix + 1) / 32, b.1 + b.3 * (2 * iy + 1) / 8);
                if x < 0 || y < 0 || x as usize >= w || y as usize >= h { continue; }
                sum += crate::shade_glass::light_of(wall[y as usize * w + x as usize]);
                n += 1;
            } }
            let old = node.text_color.unwrap_or(INKS[1]);
            if n > 0 {
                let back = sum / n;
                // Con contraste de sobra se respeta el color que traiga.
                if crate::shade_glass::light_of(old).abs_diff(back) < 110 {
                    let new = INKS[(back > 125) as usize];
                    let saved = node.compound_drawables.clone();
                    for img in node.compound_drawables.iter_mut().flatten() {
                        for p in &mut img.pixels {
                            if *p & 0x00ff_ffff == old & 0x00ff_ffff { *p = *p & 0xff00_0000 | new & 0x00ff_ffff; }
                        }
                    }
                    let states = std::mem::take(&mut node.text_color_states);
                    out.0.push((node.handle, node.text_color, states, saved));
                    node.text_color = Some(new);
                }
            }
        }
        for child in &mut node.children { walk(child, wall, w, out); }
    }
    fn wanted(node: &ViewNode) -> bool { node.visibility == 0 && (node.tag == INK_TAG || node.children.iter().any(wanted)) }
    let mut out = Inked(Vec::new());
    let Some(root) = vm.content_view.as_mut().filter(|r| wanted(r)) else { return out };
    if let Some(wall) = crate::gui::wallpaper(w, h) { walk(root, &wall.pixels, w, &mut out); }
    out
}

/// Devuelve a cada texto su color: el de la app no ha cambiado.
pub(crate) fn restore_ink(vm: &mut Vm, Inked(mut saved): Inked) {
    fn walk(node: &mut ViewNode, saved: &mut Vec<Ink>) {
        if let Some(i) = saved.iter().position(|(h, ..)| *h == node.handle) {
            let (_, color, states, images) = saved.swap_remove(i);
            (node.text_color, node.text_color_states, node.compound_drawables) = (color, states, images);
        }
        for child in &mut node.children { walk(child, saved); }
    }
    if saved.is_empty() { return; }
    if let Some(root) = vm.content_view.as_mut() { walk(root, &mut saved); }
}

/// Disco de icono fg guardado del frame (dock): centro, radio,
/// alpha del elemento y píxeles originales de su caja.
struct SavedDisc {
    cx: f32,
    cy: f32,
    r: f32,
    alpha: f32,
    x0: i32,
    y0: i32,
    w: usize,
    pixels: Vec<u32>,
}

/// Guarda los discos fg de vistas sin src (iconos del dock
/// pintados en el lienzo) y rellena su zona con el fondo de
/// pantalla real (con margen para lo que la lente desplaza), de
/// modo que el cristal muestrea textura real bajo y alrededor del
/// icono. Sin fondo legible no se toca nada.
fn take_fg_discs(pixels: &mut [u32], w: usize, h: usize,
                 foreground: &[(ViewNode, f32, Vec<(f32, f32, f32)>)])
                 -> Vec<SavedDisc> {
    let mut discs: Vec<(f32, f32, f32, f32)> = Vec::new();
    for (node, alpha, ds) in foreground {
        if node.src_image.is_some() {
            continue; // icono src: ya va por take_fg_src
        }
        for &(cx, cy, r) in ds {
            if r > 0.0 {
                discs.push((cx, cy, r, *alpha));
            }
        }
    }
    if discs.is_empty() {
        return Vec::new();
    }
    let Some(wall) = crate::gui::wallpaper(w, h) else { return Vec::new() };
    let wallpaper = &wall.pixels;
    let mut saved = Vec::new();
    for (cx, cy, r, alpha) in discs {
        let x0 = ((cx - r).floor() as i32).max(0);
        let y0 = ((cy - r).floor() as i32).max(0);
        let x1 = ((cx + r).ceil() as i32).min(w as i32);
        let y1 = ((cy + r).ceil() as i32).min(h as i32);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let bw = (x1 - x0) as usize;
        let mut orig = Vec::with_capacity(bw * (y1 - y0) as usize);
        for y in y0..y1 {
            let row = y as usize * w;
            orig.extend_from_slice(&pixels[row + x0 as usize..row + x1 as usize]);
        }
        saved.push(SavedDisc { cx, cy, r, alpha, x0, y0, w: bw, pixels: orig });
        // Relleno con fondo real hasta donde la lente puede
        // muestrear alrededor del icono.
        let fr = r + 28.0;
        let fx0 = ((cx - fr).floor() as i32).max(0);
        let fy0 = ((cy - fr).floor() as i32).max(0);
        let fx1 = ((cx + fr).ceil() as i32).min(w as i32);
        let fy1 = ((cy + fr).ceil() as i32).min(h as i32);
        for y in fy0..fy1 {
            for x in fx0..fx1 {
                let d = ((x as f32 + 0.5 - cx).powi(2)
                    + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                if d <= fr {
                    pixels[y as usize * w + x as usize] =
                        wallpaper[y as usize * w + x as usize];
                }
            }
        }
    }
    saved
}

/// Restaura los iconos fg guardados por encima del cristal ya
/// compuesto: dentro del círculo el icono original nítido, con
/// 1 px de antialias en el borde; fuera no se toca el cristal.
fn restore_fg_discs(pixels: &mut [u32], w: usize, h: usize, saved: &[SavedDisc]) {
    for disc in saved {
        let rows = disc.pixels.len() / disc.w.max(1);
        for row in 0..rows {
            let y = disc.y0 + row as i32;
            if y < 0 || y >= h as i32 {
                continue;
            }
            for col in 0..disc.w {
                let x = disc.x0 + col as i32;
                if x < 0 || x >= w as i32 {
                    continue;
                }
                let d = ((x as f32 + 0.5 - disc.cx).powi(2)
                    + (y as f32 + 0.5 - disc.cy).powi(2)).sqrt();
                let a = ((disc.r - d) + 0.5).clamp(0.0, 1.0) * disc.alpha;
                if a <= 0.0 {
                    continue;
                }
                let src = disc.pixels[row * disc.w + col];
                let dst = &mut pixels[y as usize * w + x as usize];
                if a >= 0.999 {
                    *dst = src;
                } else {
                    let mix = |s: u32, t: u32| {
                        (s as f32 * a + t as f32 * (1.0 - a) + 0.5) as u32
                    };
                    *dst = 0xff00_0000
                        | mix(src >> 16 & 255, *dst >> 16 & 255) << 16
                        | mix(src >> 8 & 255, *dst >> 8 & 255) << 8
                        | mix(src & 255, *dst & 255);
                }
            }
        }
    }
}

/// Rellena con cristal los elementos marcados de la app en ejecución.
/// `generation` es la huella del frame: si el fondo no cambió, el
/// backdrop compartido se reusa.
pub(crate) fn composite(vm: &mut Vm, fb: &mut Framebuffer, generation: u64, shade_reveal: i32,
                        canvases: &std::collections::HashMap<u32, crate::gui::GuiImage>) {
    if fb.rec.is_some() || fb.pixels.len() != fb.width * fb.height {
        return; // modo grabación de órdenes: no hay píxeles que componer
    }
    let Some(root) = vm.content_view.as_ref() else { return };
    let mut elements = Vec::new();
    let mut masks = Vec::new();
    let mut foreground = Vec::new();
    let mut foreground_text = Vec::new();
    collect(vm, root, vm.density, &mut elements, &mut masks, &mut foreground,
            &mut foreground_text);
    // Con la cortina bajada, el cristal de la app que queda bajo
    // ella (p. ej. el dock) no se compone encima de la cortina;
    // lo que asoma por debajo del borde revelado sí conserva el suyo.
    if shade_reveal > 0 {
        elements.retain(|e| e.y >= shade_reveal as f32);
        masks.retain(|(n, _, _)| n.bounds.1 >= shade_reveal);
        foreground.retain(|(n, _, _)| n.bounds.1 >= shade_reveal);
        foreground_text.retain(|n| n.bounds.1 >= shade_reveal);
    }
    if elements.is_empty() && masks.is_empty() {
        for node in &foreground_text {
            crate::gui::draw_subtree(fb, node);
        }
        return;
    }
    let (w, h) = (fb.width, fb.height);
    let Some(quality) = pick_quality(w * h) else {
        // Cristal apagado: el icono fg no se pintó en la primera
        // pasada, hay que dibujarlo igualmente (sin cristal).
        for (node, alpha, _) in &foreground {
            crate::gui::redraw_node_src(fb, node, *alpha);
        }
        for node in &foreground_text {
            crate::gui::draw_subtree(fb, node);
        }
        return;
    };
    // Iconos fg pintados en el lienzo (dock): guarda su disco y
    // rellena con el fondo de pantalla real, para que la lente
    // muestree textura real y no un disco limpiado por difusión
    // (sombra difuminada bajo cada app, Raúl 2026-12-29). Tras
    // componer se restaura el icono nítido por encima.
    let saved_discs = take_fg_discs(&mut fb.pixels, w, h, &foreground);
    // Cristal en la fuente: máscara real de los glifos del nodo.
    // Con `canvas=<alfa>`, máscara del alfa del lienzo propio de la
    // vista (la forma que morfea de la llamada): el cristal sigue
    // la forma de este frame, sin saltos ni recortes.
    let mut mask_pixels = 0usize;
    let t = std::time::Instant::now();
    for (node, tint, canvas) in &masks {
        if let Some((alpha, img)) = canvas.and_then(|a| canvases.get(&node.handle).map(|img| (a, img))) {
            mask_pixels += crate::shade_glass::shape(fb, (node.bounds.0, node.bounds.1), img, alpha, *tint);
            continue;
        }
        // Las cifras del reloj: casi siempre valen las del fotograma anterior.
        let mut only = node.clone();
        only.children.clear();
        (only.background_image, only.src_image) = (None, None);
        let key = format!("{tint} {quality:?} {} {only:?}", crate::gui::density());
        STILL.with_borrow_mut(|all| {
            if all.len() > 8 { all.clear(); }
            all.entry(node.handle).or_default().draw(fb, key, &|| crate::gui::render_node_mask(node, w, h), &|pixels, mask| {
                asteroid_liquid_glass::render_glass_mask(pixels, w, h, mask, quality, 1.0, *tint);
            });
        });
    }
    vm.profile("glass formas", t);
    let t = std::time::Instant::now();
    let (pills, elements): (Vec<_>, Vec<_>) = elements.into_iter().partition(crate::shade_glass::is_pill);
    let count = pills.len() + elements.len();
    let mut stats = asteroid_liquid_glass::Stats::default();
    if !elements.is_empty() {
        COMPOSITOR.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.as_ref().is_none_or(|c| c.quality != quality) {
                *slot = Some(Compositor { container: GlassContainer::new(quality), quality, logged: false });
            }
            let Some(comp) = slot.as_mut() else { return };
            comp.container.set_elements(elements);
            stats = comp.container.render_in_place(&mut fb.pixels, w, h, generation);
        });
    }
    for e in &pills { crate::shade_glass::pill(fb, e); }
    vm.profile("glass píldoras", t);
    let log_line = (LOGGED.replace((count, masks.len())) != (count, masks.len())).then(|| format!(
        "Liquid Glass: {count} elemento(s) y {} máscara(s) de la app \
         compuestos por el sistema ({quality:?}, backdrop {} bytes, \
         snapshot {} bytes, {mask_pixels} píxeles de máscara)",
        masks.len(), stats.buffer_bytes, stats.scratch_bytes,
    ));
    if let Some(line) = log_line {
        vm.log_framework(line);
    }
    // Iconos por encima del cristal (fg): se redibujan despues de
    // componer, nitidos, sin refraccion, lupa, RGB ni tinte.
    restore_fg_discs(&mut fb.pixels, w, h, &saved_discs);
    for (node, alpha, _) in &foreground {
        crate::gui::redraw_node_src(fb, node, *alpha);
    }
    // Texto fg por encima del cristal con gaussiano, nítido.
    for node in &foreground_text {
        crate::gui::draw_subtree(fb, node);
    }
}

thread_local! {
    static SHADE_COMPOSITOR: RefCell<Option<Compositor>> = const { RefCell::new(None) };
}
static SHADE_LOG: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Log pendiente de la cortina de cristal, para el framework log.
pub(crate) fn take_shade_log() -> Option<String> {
    SHADE_LOG.lock().ok().and_then(|mut g| g.take())
}

/// Radio del borde inferior de la cortina según lo pegada que
/// esté abajo (orden de Raúl 2026-12-28: «Cuando llegue la
/// cortina abajo se quite el borde redondo y si lo subes
/// aparece»). Abajo del todo (`reveal == shade_h`, borde a ras
/// de la navegación) el radio es 0: esquinas rectas. En cuanto
/// se sube, el radio aparece y crece suave (smoothstep) hasta
/// los 28 dp completos cuando el borde se ha separado 28 dp del
/// fondo, siguiendo al dedo sin salto en ningún punto.
pub(crate) fn shade_radius(reveal: i32, shade_h: i32, density: f32) -> f32 {
    let max_radius = 28.0 * density;
    let gap = (shade_h - reveal).max(0) as f32;
    let t = (gap / max_radius).clamp(0.0, 1.0);
    max_radius * t * t * (3.0 - 2.0 * t)
}

/// Cuánto del fondo tras la cortina es ya solo fondo de pantalla
/// (orden de Raúl 2026-12-28: «Cuando esté bajada del todo no se
/// debe ver lo que hay detrás solo el fondo de pantalla»). Hasta
/// el 80 % del recorrido se ve lo de detrás como siempre; en el
/// último tramo la mezcla sube suave (smoothstep) hasta 1 abajo
/// del todo, para que al asentarse no haya salto y al empezar a
/// subir lo de detrás reaparezca progresivo siguiendo al dedo.
pub(crate) fn shade_wallpaper_mix(reveal: i32, shade_h: i32) -> f32 {
    if shade_h <= 0 {
        return 0.0;
    }
    let f = (reveal as f32 / shade_h as f32).clamp(0.0, 1.0);
    let t = ((f - 0.80) / 0.20).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Mezcla `dst` hacia `wallpaper` (misma longitud) con peso `mix`
/// 0..1 por canal. Con `mix == 1` queda el fondo de pantalla
/// exacto, sin rastro de la app de detrás.
pub(crate) fn blend_to_wallpaper(dst: &mut [u32], wallpaper: &[u32], mix: f32) {
    let n = dst.len().min(wallpaper.len());
    if mix >= 1.0 {
        dst[..n].copy_from_slice(&wallpaper[..n]);
        return;
    }
    if mix <= 0.0 {
        return;
    }
    let t = (mix * 256.0).round() as u32;
    for (d, w) in dst[..n].iter_mut().zip(&wallpaper[..n]) {
        let (d0, w0) = (*d, *w);
        let rb = ((d0 & 0xff_00ff) * (256 - t) + (w0 & 0xff_00ff) * t + 0x80_0080) >> 8 & 0xff_00ff;
        let g = ((d0 & 0xff00) * (256 - t) + (w0 & 0xff00) * t + 0x8000) >> 8 & 0xff00;
        *d = 0xff00_0000 | rb | g;
    }
}

/// Esquinas inferiores de la cortina guardadas antes de componer
/// el cristal (orden de Raúl 2026-12-28: «Y las esquinas esas
/// blancas», con aclaración: «la parte de abajo donde todavía se
/// ve el contenido real que no se opaque»). El triángulo fuera
/// del borde redondeado quedaba con la app blanca tal cual contra
/// el velo oscuro de debajo, como dos esquinas blancas. Debajo
/// del borde ya no hay velo: el contenido real se ve nítido, y
/// las esquinas restauran ese mismo contenido original sin
/// oscurecer, continuo con lo de debajo.
pub(crate) struct ShadeCorners {
    radius: i32,
    reveal: i32,
    left: Vec<u32>,
    right: Vec<u32>,
}

pub(crate) fn save_shade_corners(
    pixels: &[u32],
    width: usize,
    reveal: i32,
    shade_h: i32,
    density: f32,
) -> Option<ShadeCorners> {
    let radius = shade_radius(reveal, shade_h, density).ceil() as i32;
    if radius <= 0 || reveal <= 0 || width == 0 || pixels.len() < width * reveal as usize {
        return None;
    }
    let r = radius.min(width as i32 / 2).min(reveal);
    let y0 = reveal - r;
    let mut left = Vec::with_capacity((r * r) as usize);
    let mut right = Vec::with_capacity((r * r) as usize);
    for y in y0..reveal {
        let row = y as usize * width;
        left.extend_from_slice(&pixels[row..row + r as usize]);
        right.extend_from_slice(&pixels[row + width - r as usize..row + width]);
    }
    Some(ShadeCorners { radius: r, reveal, left, right })
}

/// Restaura las esquinas guardadas fuera de la forma redondeada
/// oscurecidas con `scrim_alpha` (el velo de debajo de la
/// cortina), sin tocar el cristal ni el contenido de dentro.
pub(crate) fn restore_shade_corners(
    pixels: &mut [u32],
    width: usize,
    corners: &ShadeCorners,
    scrim_alpha: u32,
) {
    let (r, reveal) = (corners.radius, corners.reveal);
    if r <= 0 || width == 0 || pixels.len() < width * reveal as usize {
        return;
    }
    let keep = 255 - scrim_alpha.min(255);
    let darken = |p: u32| {
        let r = (p >> 16 & 255) * keep / 255;
        let g = (p >> 8 & 255) * keep / 255;
        let b = (p & 255) * keep / 255;
        0xff00_0000 | r << 16 | g << 8 | b
    };
    let rf = r as f32;
    for dy in 0..r {
        let y = reveal - r + dy;
        // Centro de la esquina en (r, reveal-r): fuera de la forma
        // si la distancia al centro supera el radio.
        let cy = dy as f32 + 0.5;
        for dx in 0..r {
            // dx se mide desde el borde lateral hacia dentro.
            let cx = rf - dx as f32 - 0.5;
            if cx * cx + cy * cy <= rf * rf {
                continue;
            }
            let row = y as usize * width;
            pixels[row + dx as usize] =
                darken(corners.left[(dy * r + dx) as usize]);
            pixels[row + width - 1 - dx as usize] =
                darken(corners.right[(dy * r + (r - 1 - dx)) as usize]);
        }
    }
}

/// Cortina de notificaciones Liquid Glass (orden de Raúl
/// 2026-12-28): variante con desenfoque gaussiano ligero y borde
/// inferior redondeado. El panel va a ras de pantalla por arriba
/// y los lados (radio solo visible abajo), sin tinte. `reveal` es cuánto ha bajado la
/// cortina siguiendo al dedo y `shade_h` su recorrido completo
/// (hasta la barra de navegación): abajo del todo el borde
/// redondeado desaparece (ver `shade_radius`). Devuelve false si
/// el cristal está apagado por diagnóstico
/// (`ASTEROID_LIQUID_GLASS=off`).
pub(crate) fn composite_shade(fb: &mut Framebuffer, reveal: i32, shade_h: i32) -> bool {
    if fb.rec.is_some() || fb.pixels.len() != fb.width * fb.height || reveal <= 0 {
        return false;
    }
    let (w, h) = (fb.width, fb.height);
    let Some(quality) = pick_quality(w * h) else { return false };
    let density = crate::gui::density();
    let radius = shade_radius(reveal, shade_h, density);
    let mut el = GlassElement::capsule(
        0.0,
        -radius,
        w as f32,
        reveal as f32 + radius,
    );
    el.radius = radius;
    el.blur = 3.0 * density;
    // Sin tinte (orden de Raúl 2026-12-29): alfa 0 = mezcla cero. El
    // texto se lee porque su tinta se elige según lo que tiene detrás.
    el.tint = 0x00ff_ffff;
    el.panel = true;
    let mut log_line = None;
    SHADE_COMPOSITOR.with(|cell| {
        let mut slot = cell.borrow_mut();
        let comp = slot.get_or_insert_with(|| Compositor {
            container: GlassContainer::new(quality),
            quality,
            logged: false,
        });
        if comp.quality != quality {
            comp.container = GlassContainer::new(quality);
            comp.quality = quality;
        }
        comp.container.set_elements(vec![el]);
        let stats = comp.container.render_in_place(&mut fb.pixels, w, h, 0);
        if !comp.logged {
            comp.logged = true;
            log_line = Some(format!(
                "Liquid Glass: cortina con desenfoque compuesta por el sistema \
                 ({quality:?}, borde redondeado, snapshot+blur {} bytes)",
                stats.scratch_bytes,
            ));
        }
    });
    if let Some(line) = log_line {
        if let Ok(mut g) = SHADE_LOG.lock() {
            *g = Some(line);
        }
    }
    true
}

/// Botones y tarjetas de la cortina: (x, y, ancho, alto) y radio, hasta la
/// fila `bottom`. Falso si no hay cristal: el llamador los pinta sólidos.
pub(crate) fn composite_shade_buttons(fb: &mut Framebuffer, shapes: &[((i32, i32, i32, i32), i32)], bottom: i32) -> bool {
    if fb.rec.is_some() || fb.pixels.len() != fb.width * fb.height || !shade_glass_on() { return false; }
    crate::shade_glass::buttons(fb, shapes, bottom);
    true
}

/// ¿Hay cristal de verdad en la cortina? `ASTEROID_LIQUID_GLASS=off` lo apaga.
pub(crate) fn shade_glass_on() -> bool {
    std::env::var_os("ASTEROID_LIQUID_GLASS").is_none_or(|v| v != "off")
}

thread_local! {
    static LOCK_COMPOSITOR: RefCell<Option<Compositor>> = const { RefCell::new(None) };
}
static LOCK_LOG: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

static CLOCK_LOG: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Logs pendientes del bloqueo de cristal (tirador y reloj).
pub(crate) fn take_lock_log() -> Option<String> {
    let a = LOCK_LOG.lock().ok().and_then(|mut g| g.take());
    let b = CLOCK_LOG.lock().ok().and_then(|mut g| g.take());
    match (a, b) {
        (Some(a), Some(b)) => Some(format!("{a}; {b}")),
        (a, b) => a.or(b),
    }
}

/// Reloj de la pantalla de bloqueo con Liquid Glass en la fuente
/// (orden de Raúl 2026-12-28): `mask` es la cobertura real de los
/// glifos renderizados y el cristal vive dentro de su forma
/// (refracción/lupa/RGB puro del material, ver
/// `render_glass_mask`), no en un rectángulo detrás. `up` es lo que
/// el contenido ha subido con el dedo y `alpha` su fundido, como el
/// resto del bloqueo. Devuelve false si el cristal está apagado o
/// en grabación: el llamador dibuja los dígitos sólidos.
pub(crate) fn composite_lock_clock(
    fb: &mut Framebuffer,
    mask: &[u8],
    up: usize,
    alpha: f32,
    tint: u32,
) -> bool {
    if fb.rec.is_some() || fb.pixels.len() != fb.width * fb.height || alpha <= 0.0 {
        return false;
    }
    let (w, h) = (fb.width, fb.height);
    let Some(quality) = pick_quality(w * h) else { return false };
    // Máscara desplazada con el dedo, como la capa de contenido.
    let shifted: Vec<u8>;
    let mask = if up == 0 {
        mask
    } else {
        let mut m = vec![0u8; w * h];
        for y in 0..h.saturating_sub(up) {
            m[y * w..(y + 1) * w].copy_from_slice(&mask[(y + up) * w..(y + up + 1) * w]);
        }
        shifted = m;
        &shifted
    };
    let stats = asteroid_liquid_glass::render_glass_mask(
        &mut fb.pixels, w, h, mask, quality, alpha, tint,
    );
    if let Ok(mut g) = CLOCK_LOG.lock() {
        if g.is_none() {
            *g = Some(format!(
                "Liquid Glass: reloj de bloqueo compuesto por el sistema \
                 ({quality:?}, {} píxeles de glifo, snapshot {} bytes)",
                stats.pixels_touched, stats.scratch_bytes,
            ));
        }
    }
    true
}

/// Elemento de cristal del tirador de la pantalla de bloqueo: la
/// píldora del gesto de inicio (único tirador del bloqueo vigente),
/// cápsula interactiva sin gaussiano, con la refracción limpia,
/// la lupa y el RGB puro del material aprobado. No es `clean`:
/// sobre el fondo de pantalla la dispersión RGB del filo debe
/// verse como en la demo, sin marrones.
fn lock_handle_element(pill: (i32, i32, i32, i32)) -> GlassElement {
    let (x, y, w, h) = pill;
    let mut el = GlassElement::capsule(x as f32, y as f32, w as f32, h as f32);
    el.interactive = true;
    el
}

/// Compone el tirador de la pantalla de bloqueo con Liquid Glass
/// (orden de Raúl 2026-12-28: «Ahora añade glass a los tiradores
/// de la pantalla de bloqueo»). El cristal muestrea el fondo ya
/// pintado (fondo de pantalla con velo y contenido del bloqueo),
/// así que la píldora refracta lo que hay debajo en vez de ser
/// una barra sólida. Devuelve false si el cristal está apagado
/// por diagnóstico (`ASTEROID_LIQUID_GLASS=off`) o en modo
/// grabación: el llamador pinta la píldora sólida de siempre,
/// sin fingir cristal. El frame quieto no llega aquí: la clave
/// del bloqueo devuelve `Unchanged` y no se redibuja nada.
pub(crate) fn composite_lock_handle(fb: &mut Framebuffer, pill: (i32, i32, i32, i32)) -> bool {
    if fb.rec.is_some() || fb.pixels.len() != fb.width * fb.height {
        return false;
    }
    let (w, h) = (fb.width, fb.height);
    let Some(quality) = pick_quality(w * h) else { return false };
    let el = lock_handle_element(pill);
    let mut log_line = None;
    LOCK_COMPOSITOR.with(|cell| {
        let mut slot = cell.borrow_mut();
        let comp = slot.get_or_insert_with(|| Compositor {
            container: GlassContainer::new(quality),
            quality,
            logged: false,
        });
        if comp.quality != quality {
            comp.container = GlassContainer::new(quality);
            comp.quality = quality;
        }
        comp.container.set_elements(vec![el]);
        let stats = comp.container.render_in_place(&mut fb.pixels, w, h, 0);
        if !comp.logged {
            comp.logged = true;
            log_line = Some(format!(
                "Liquid Glass: tirador de bloqueo compuesto por el sistema \
                 ({quality:?}, snapshot {} bytes)",
                stats.scratch_bytes,
            ));
        }
    });
    if let Some(line) = log_line {
        if let Ok(mut g) = LOCK_LOG.lock() {
            *g = Some(line);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_marks() {
        let b = (70, 470, 580, 300);
        let el = parse_tag("asteroid:liquid-glass", b, 2.0, false).unwrap();
        assert_eq!(el.radius, 150.0);
        assert_eq!(el.tint, 0);
        let el = parse_tag(
            "asteroid:liquid-glass;shape=rounded;radius=24;tint=0x3366ccff;interactive=1",
            b, 2.0, false,
        ).unwrap();
        assert_eq!(el.radius, 48.0);
        assert_eq!(el.tint, 0x3366_ccff);
        assert!(el.interactive);
        assert_eq!(el.blur, 0.0);
        // Blur gaussiano ligero opt-in, en dp; frost=light es el alias.
        let el = parse_tag("asteroid:liquid-glass;blur=3", b, 2.0, false).unwrap();
        assert_eq!(el.blur, 6.0);
        let el = parse_tag("asteroid:liquid-glass;frost=light", b, 2.0, false).unwrap();
        assert_eq!(el.blur, 6.0);
        let el = parse_tag("asteroid:liquid-glass;blur=99", b, 2.0, false).unwrap();
        assert_eq!(el.blur, 24.0);
        // Huecos de contenido (dock) y alpha de fundido.
        let el = parse_tag(
            "asteroid:liquid-glass;shape=rounded;radius=28;alpha=0.5;hole=46,40,28;hole=138,40,28",
            (16, 1370, 688, 160), 2.0, false).unwrap();
        assert_eq!(el.alpha, 0.5);
        assert_eq!(el.holes_n, 2);
        assert_eq!(el.holes[0], (16.0 + 92.0, 1370.0 + 80.0, 56.0));
        assert_eq!(el.holes[1], (16.0 + 276.0, 1370.0 + 80.0, 56.0));
        // Icono por encima del cristal (pildora de bloqueo): disco
        // fg limpio en el fondo, sin hueco sin material.
        let el = parse_tag(
            "asteroid:liquid-glass;shape=rounded;radius=40;clean=1;fg=114,40,22",
            (0, 1240, 320, 160), 2.0, false).unwrap();
        assert_eq!(el.holes_n, 0);
        assert_eq!(el.fg_holes_n, 1);
        assert_eq!(el.fg_holes[0], (228.0, 1320.0, 44.0));
        // Dock y tiradores de bloqueo con gaussiano ligero
        // (orden de Raúl 2026-12-29): blur=3 en la marca clean
        // y texto fg que no es un elemento de cristal.
        let el = parse_tag(
            "asteroid:liquid-glass;shape=rounded;radius=40;clean=1;fg=304,40,22;noshade=1;blur=3",
            (0, 1240, 700, 160), 2.0, false).unwrap();
        assert!(el.clean && el.no_shade && el.blur == 6.0);
        assert!(parse_tag(FG_TAG, b, 2.0, false).is_none());
        // Panel de cortina: blur + panel en la marca.
        let el = parse_tag(
            "asteroid:liquid-glass;shape=rounded;radius=28;blur=3;panel=1",
            (0, -56, 720, 1520), 2.0, false).unwrap();
        assert!(el.panel && el.blur == 6.0 && el.radius == 56.0);
        // Tirador pegado al borde: geometría extendida fuera.
        let el = parse_tag(
            "asteroid:liquid-glass;shape=rounded;radius=40;ox=-40;ow=40",
            (0, 1250, 208, 160), 2.0, false).unwrap();
        assert_eq!((el.x, el.w, el.radius), (-80.0, 288.0, 80.0));
        // Slider de bloqueo entero de cristal: la franja completa
        // del SlidingTab (688x160 px en el M11) extendida fuera de
        // pantalla por ambos lados, radio 1 dp y lente cilindrica:
        // forma completa sin pildora (orden de Raul 2026-12-28).
        let el = parse_tag(
            "asteroid:liquid-glass;shape=rounded;radius=1;interactive=1;clean=1;strip=1;ox=-40;ow=80",
            (16, 1240, 688, 160), 2.0, false).unwrap();
        assert_eq!((el.x, el.y, el.w, el.h, el.radius),
                   (-64.0, 1240.0, 848.0, 160.0, 2.0));
        assert!(el.strip && el.clean && el.interactive);
        // Marca de máscara de texto (reloj de bloqueo).
        assert_eq!(parse_mask_tag("asteroid:liquid-glass-mask;tint=0xff004c6c"),
            Some((0xff00_4c6c, None)));
        assert_eq!(parse_mask_tag("asteroid:liquid-glass-mask"), Some((0, None)));
        // Máscara desde el lienzo propio (forma que morfea, llamada).
        assert_eq!(parse_mask_tag("asteroid:liquid-glass-mask;canvas=24;tint=0xb31e8e3e"),
            Some((0xb31e_8e3e, Some(24))));
        assert_eq!(parse_mask_tag("asteroid:liquid-glass-mask;canvas=0"),
            Some((0, None)));
        assert!(parse_mask_tag("asteroid:liquid-glass").is_none());
        assert!(parse_mask_tag("asteroid:liquid-glass-maskx").is_none());
        // No es marca nuestra: no se toca.
        assert!(parse_tag("otra-cosa", b, 2.0, false).is_none());
        assert!(parse_tag("asteroid:liquid-glassx", b, 2.0, false).is_none());
        assert!(parse_tag("", b, 2.0, false).is_none());
        // Sin tamaño no hay cristal.
        assert!(parse_tag("asteroid:liquid-glass", (0, 0, 0, 10), 1.0, false).is_none());
    }

    #[test]
    fn fg_disc_restore_puts_icon_over_glass_without_touching_outside() {
        // Dock (Raúl 2026-12-29): el icono se restaura nítido sobre
        // el cristal y fuera del círculo no queda disco ni sombra.
        let (w, h) = (200usize, 200usize);
        let glass = 0xff10_4060u32;
        let mut pixels = vec![glass; w * h];
        let icon = 0xffff_ffffu32;
        let saved = vec![SavedDisc {
            cx: 100.0, cy: 100.0, r: 40.0, alpha: 1.0,
            x0: 60, y0: 60, w: 80, pixels: vec![icon; 80 * 80],
        }];
        restore_fg_discs(&mut pixels, w, h, &saved);
        assert_eq!(pixels[100 * w + 100], icon, "centro: icono");
        assert_eq!(pixels[100 * w + 138], icon, "dentro del borde: icono");
        assert_eq!(pixels[100 * w + 145], glass, "fuera: cristal intacto");
        assert_eq!(pixels[145 * w + 100], glass, "debajo: sin sombra");
        assert_eq!(pixels[62 * w + 62], glass, "esquina de la caja: cristal");
    }

    #[test]
    fn shade_radius_vanishes_at_bottom_and_returns_when_lifted() {
        // Densidad 2: radio completo 56 px, recorrido 1464.
        let (shade_h, density) = (1464, 2.0);
        // Abajo del todo: sin borde redondo, esquinas rectas.
        assert_eq!(shade_radius(shade_h, shade_h, density), 0.0);
        // En cuanto se sube un poco, el borde aparece.
        let apenas = shade_radius(shade_h - 4, shade_h, density);
        assert!(apenas > 0.0 && apenas < 4.0, "radio al subir 4 px: {apenas}");
        // A media separación del fondo, radio intermedio.
        let medio = shade_radius(shade_h - 28, shade_h, density);
        assert!((medio - 28.0).abs() < 0.01, "radio a 28 px del fondo: {medio}");
        // Separado 28 dp o más: radio completo, como antes.
        assert_eq!(shade_radius(shade_h - 56, shade_h, density), 56.0);
        assert_eq!(shade_radius(760, shade_h, density), 56.0);
        // Monótono y sin salto siguiendo al dedo.
        let mut prev = 0.0;
        for gap in 0..=80 {
            let r = shade_radius(shade_h - gap, shade_h, density);
            assert!(r >= prev && r - prev < 3.0, "salto en gap {gap}: {prev} -> {r}");
            prev = r;
        }
    }

    #[test]
    fn shade_backdrop_is_only_wallpaper_at_bottom() {
        let shade_h = 1464;
        // Hasta el 80 % se ve lo de detrás, como siempre.
        assert_eq!(shade_wallpaper_mix(760, shade_h), 0.0);
        assert_eq!(shade_wallpaper_mix((shade_h as f32 * 0.80) as i32, shade_h), 0.0);
        // Abajo del todo: solo fondo de pantalla.
        assert_eq!(shade_wallpaper_mix(shade_h, shade_h), 1.0);
        // Último tramo monótono y sin salto siguiendo al dedo.
        let mut prev = 0.0;
        for reveal in 0..=shade_h {
            let m = shade_wallpaper_mix(reveal, shade_h);
            assert!(m >= prev && m - prev < 0.02, "salto en {reveal}: {prev} -> {m}");
            prev = m;
        }
        // Mezcla: a 1 queda el fondo exacto; a 0, intacto; en
        // medio, entre la app y el fondo.
        let app = vec![0xffff_ffff; 4];
        let wp = vec![0xff00_4080; 4];
        let mut dst = app.clone();
        blend_to_wallpaper(&mut dst, &wp, 0.0);
        assert_eq!(dst, app);
        blend_to_wallpaper(&mut dst, &wp, 1.0);
        assert_eq!(dst, wp);
        let mut dst = app.clone();
        blend_to_wallpaper(&mut dst, &wp, 0.5);
        assert!(dst.iter().all(|p| {
            let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
            r > 0 && r < 255 && g > 0x40 && g < 255 && b > 0x80 && b < 255
        }), "mezcla intermedia: {dst:08x?}");
    }

    #[test]
    fn shade_corners_have_no_white_triangles() {
        // App blanca detrás, cortina a media subida (radio
        // completo) y casi abajo (radio parcial): el triángulo
        // fuera del borde redondeado queda con el velo de debajo,
        // sin píxeles blancos, y el interior no se toca.
        let (w, shade_h, density) = (720usize, 1464, 2.0);
        for reveal in [760, 1200, shade_h - 28, shade_h - 4] {
            let mut px = vec![0xffff_ffffu32; w * reveal as usize];
            let corners = save_shade_corners(&px, w, reveal, shade_h, density)
                .expect("con radio hay esquinas que guardar");
            // Cristal + contenido pintan oscuro todo el panel.
            px.iter_mut().for_each(|p| *p = 0xff20_2020);
            let alpha = (0xb3 as f32 * reveal as f32 / shade_h as f32) as u32;
            restore_shade_corners(&mut px, w, &corners, alpha);
            let r = corners.radius;
            for dy in 0..r {
                let y = (reveal - r + dy) as usize;
                for dx in 0..r {
                    let cx = r as f32 - dx as f32 - 0.5;
                    let cy = dy as f32 + 0.5;
                    if cx * cx + cy * cy <= (r as f32) * (r as f32) {
                        continue;
                    }
                    for x in [dx as usize, w - 1 - dx as usize] {
                        let p = px[y * w + x];
                        assert!(p != 0xffff_ffff && (p >> 16 & 255) < 200,
                            "esquina blanca en reveal {reveal} x {x} y {y}: {p:08x}");
                    }
                }
            }
            // El centro del borde sigue siendo cristal/contenido.
            assert_eq!(px[(reveal as usize - 1) * w + w / 2], 0xff20_2020);
        }
        // Abajo del todo no hay radio ni esquinas que restaurar.
        let px = vec![0xffff_ffffu32; w * shade_h as usize];
        assert!(save_shade_corners(&px, w, shade_h, shade_h, density).is_none());
    }

    #[test]
    fn lock_handle_and_clock_are_glass() {
        // Tirador: cápsula interactiva sin blur ni clean (RGB puro).
        let el = lock_handle_element((252, 1532, 216, 8));
        assert_eq!(el.radius, 4.0);
        assert!(el.interactive && !el.clean && !el.panel && el.blur == 0.0);
        // Compuesto sobre fondo con detalle, el tirador refracta:
        // no queda la barra sólida y fuera no se aclara nada.
        let (w, h) = (720usize, 1560usize);
        let mut fb = Framebuffer::new(w, h, 0xff20_4080);
        for y in 1500..1560 {
            for x in 0..w {
                if (x / 8) % 2 == 0 { fb.pixels[y * w + x] = 0xffff_ffff; }
            }
        }
        let before = fb.pixels.clone();
        assert!(composite_lock_handle(&mut fb, (252, 1532, 216, 8)));
        assert_ne!(fb.pixels[1536 * w + 360], before[1536 * w + 360],
            "tirador sin cristal");
        // Reloj: máscara de glifo, cristal solo dentro de la forma.
        let mut mask = vec![0u8; w * h];
        for y in 300..700 {
            for x in 300..380 {
                mask[y * w + x] = 255;
            }
        }
        let before = fb.pixels.clone();
        assert!(composite_lock_clock(&mut fb, &mask, 0, 1.0, 0x99da_e2ff));
        assert_ne!(fb.pixels[500 * w + 340], before[500 * w + 340],
            "reloj sin cristal en el glifo");
        assert_eq!(fb.pixels[500 * w + 200], before[500 * w + 200],
            "cristal fuera del glifo del reloj");
        assert!(take_lock_log().is_some());
    }
}
