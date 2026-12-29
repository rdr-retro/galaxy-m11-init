//! Liquid Glass interno de Asteroid.
//!
//! El material vive en el sistema (compositor), no en cada app: la app solo
//! pide el elemento (`GlassElement` dentro de un `GlassContainer`) y Asteroid
//! lo renderiza sobre la superficie ya compuesta. Misma arquitectura que
//! Apple: el contenedor agrupa los elementos y todos comparten UNA región
//! muestreada del fondo, reducida y difuminada una sola vez.
//!
//! Bajo consumo, por diseño:
//! - Ningún buffer de fondo compartido: la lente muestrea la superficie
//!   ya compuesta y el tinte adaptativo sale de ahí. La refracción del
//!   borde muestrea el fondo a resolución completa con desplazamiento:
//!   distorsión real y nítida, sin difuminado (corrección de Raúl).
//! - Si la generación del fondo y los elementos no cambian, no se redibuja
//!   nada (`Stats::skipped`).
//! - Degradación automática: hardware débil o poca RAM -> `Quality::Fake`,
//!   cristal falso (tinte + borde luminoso + sombra) sin buffers de fondo.
//!
//! En Android normal la app detecta la ausencia de la feature
//! [`SYSTEM_FEATURE`] y cae a Material Design; ver
//! `asteroid-apps/liquid-glass-demo` y `docs/liquid-glass.md`.

/// Feature que Asteroid anuncia por `PackageManager.hasSystemFeature`.
/// Si no está (Xperia con Android normal), la app usa Material Design.
pub const SYSTEM_FEATURE: &str = "es.raul.asteroid.liquid_glass";

/// Nivel de calidad elegido según hardware. Automático e invisible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// Refracción en bordes completa, lupa 1,30.
    Full,
    /// Refracción más corta y lupa 1,18. Para pantallas grandes o
    /// RAM justa.
    Reduced,
    /// Sin backdrop: tinte translúcido, borde luminoso y sombra. Cero
    /// buffers grandes; para hardware débil (p. ej. S3 mini sin GPU).
    Fake,
}

impl Quality {
    /// Elige nivel por RAM total y píxeles de pantalla. Conservador:
    /// la estabilidad manda sobre el efecto.
    pub fn auto(ram_mb: u32, screen_pixels: usize) -> Quality {
        if ram_mb < 1024 {
            Quality::Fake
        } else if ram_mb < 2048 || screen_pixels > 2_500_000 {
            Quality::Reduced
        } else {
            Quality::Full
        }
    }

}

/// Un elemento de cristal que pide la app: geometría y tinte, nada más.
/// El render lo hace el sistema.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassElement {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Radio de esquina; `h / 2` = cápsula/gota.
    pub radius: f32,
    /// Tinte ARGB opcional (0 = cristal neutro adaptativo).
    pub tint: u32,
    /// Reacciona al toque (brillo más fuerte), como `interactive` de Apple.
    pub interactive: bool,
    /// Desenfoque gaussiano ligero POR ENCIMA del cristal, en px de
    /// superficie (0 = sin blur, el aspecto aprobado: refracción limpia,
    /// lupa y RGB puro nítidos). Opt-in por elemento: el gaussiano se
    /// aplica tras pintar el cristal, enmascarado a su forma, sin perder
    /// la lente de debajo. En `Quality::Fake` se ignora (cero buffers).
    pub blur: f32,
    /// Huecos circulares (cx, cy, r) en px de superficie donde NO se
    /// pinta cristal: el contenido de la app que va SOBRE el material
    /// (iconos del dock) queda nítido, sin lupa ni refracción, como en
    /// Apple el contenido va sobre el cristal. Máximo 4; el resto de
    /// `holes` se ignora según `holes_n`.
    pub holes: [(f32, f32, f32); 4],
    pub holes_n: u8,
    /// Discos de contenido que va POR ENCIMA del cristal y se
    /// redibuja tras componer (iconos de bloqueo, orden de Raul
    /// 2026-12-28). NO se limpian del fondo muestreado: el icono
    /// no se dibuja en la primera pasada, el fondo es el real
    /// puro. Limpiarlos por difusion dejaba un disco suave bajo
    /// el icono, una sombra difuminada (correccion de Raul
    /// 2026-12-28). Quedan en la huella del elemento.
    pub fg_holes: [(f32, f32, f32); 4],
    pub fg_holes_n: u8,
    /// Opacidad del cristal 0..1 (1 = aspecto aprobado). Para fundir
    /// el elemento cuando la app lo retira (dock al abrir el cajón).
    pub alpha: f32,
    /// Cristal limpio para superficies del sistema sobre fondo de
    /// color (dock): sin rectángulo interior, sin banda oscura del
    /// rim, sin dispersión ni purificación RGB. Solo fondo refractado
    /// y filo. También se activa solo si hay huecos de iconos.
    pub clean: bool,
    /// Panel grande del sistema (cortina de notificaciones): lupa
    /// fuerte con desplazamiento saturado (amplía ~1,22 en el centro
    /// y dobla el fondo decenas de px en los bordes, sin el
    /// desplazamiento absurdo de la gota a pantalla completa),
    /// refracción en el borde inferior redondeado, tinte oscuro
    /// uniforme para legibilidad (`tint` ARGB: el alfa es la fuerza
    /// de la mezcla) y gaussiano reducido a 1/4 para no costar como
    /// la gota a pantalla completa. Sin `panel`, la salida aprobada
    /// de demo y dock es idéntica píxel a píxel.
    pub panel: bool,
    /// Franja completa de lado a lado (slider de bloqueo entero,
    /// orden de Raul 2026-12-28: forma completa sin pildora):
    /// lente cilindrica, lupa solo en vertical. Sin esto la lupa
    /// esferica desplazaba el fondo decenas de px en horizontal y
    /// el icono del tirador salia duplicado/fantasma o hacian falta
    /// huecos que dejaban discos visibles sobre el fondo.
    pub strip: bool,
    /// Sin sombra interior (pildoras de bloqueo, orden de Raul
    /// 2026-12-28: «que no tenga sombra con gusiano nada»): ni la
    /// sombra inferior del rim ni definicion oscura. El dock y
    /// la demo conservan la suya.
    pub no_shade: bool,
}

impl GlassElement {
    pub fn capsule(x: f32, y: f32, w: f32, h: f32) -> Self {
        GlassElement { x, y, w, h, radius: h / 2.0, tint: 0, interactive: false, blur: 0.0, holes: [(0.0, 0.0, 0.0); 4], holes_n: 0, fg_holes: [(0.0, 0.0, 0.0); 4], fg_holes_n: 0, alpha: 1.0, clean: false, panel: false, strip: false, no_shade: false }
    }
}

/// Medición de un render: qué costó y qué memoria retiene el contenedor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Nada cambió: no se tocó ni un píxel.
    pub skipped: bool,
    /// Antes: backdrop reconstruido. Ya no hay backdrop; siempre false.
    pub backdrop_rebuilt: bool,
    /// Bytes de buffers de fondo compartidos: 0 en todos los niveles.
    pub buffer_bytes: usize,
    /// Píxeles escritos en la superficie.
    pub pixels_touched: usize,
    /// Bytes del snapshot reutilizado de la caja de elementos
    /// (`render_in_place`); 0 en `render` con fondo separado.
    pub scratch_bytes: usize,
}

/// Contenedor de cristal: agrupa elementos en un solo pase, como
/// `GlassEffectContainer` de Apple. Es del sistema, no de la app.
pub struct GlassContainer {
    pub quality: Quality,
    elements: Vec<GlassElement>,
    last_key: Option<u64>,
    /// Snapshot reutilizado de la caja unión de elementos para
    /// `render_in_place`: la lente muestrea el fondo de antes de
    /// pintar el cristal, nunca píxeles ya cristalizados.
    scratch: Vec<u32>,
    /// Buffer reutilizado del pase gaussiano opt-in (`blur > 0`): solo
    /// la caja del elemento con blur, nunca la pantalla entera.
    blur_scratch: Vec<u32>,
    /// Copia reutilizada del fondo con los huecos de icono rellenos
    /// por difusión desde el borde del disco (solo `render` con huecos):
    /// la lente muestrea fondo continuo bajo el icono, sin apagarla
    /// ni recortarla junto al hueco, que dibujaba arcos concéntricos
    /// rodeando el icono (corrección de Raúl).
    hole_scratch: Vec<u32>,
}

impl GlassContainer {
    pub fn new(quality: Quality) -> Self {
        GlassContainer { quality, elements: Vec::new(), last_key: None, scratch: Vec::new(), blur_scratch: Vec::new(), hole_scratch: Vec::new() }
    }

    pub fn set_elements(&mut self, elements: Vec<GlassElement>) {
        self.elements = elements;
    }

    pub fn elements(&self) -> &[GlassElement] {
        &self.elements
    }

    /// Bytes retenidos por buffers de fondo compartidos: 0. Antes se
    /// construía un backdrop reducido (230.400 bytes a 720×1280) que
    /// ningún píxel leía —la lente muestrea la superficie y el tinte
    /// sale de ahí—; se eliminó sin cambiar ni un píxel de salida.
    pub fn buffer_bytes(&self) -> usize {
        0
    }

    fn key(&self, generation: u64, w: usize, h: usize) -> u64 {
        // FNV-1a sobre generación, tamaño y geometría de los elementos.
        let mut k = 0xcbf2_9ce4_8422_2325u64;
        let mut eat = |v: u64| {
            k ^= v;
            k = k.wrapping_mul(0x0000_0100_0000_01b3);
        };
        eat(generation);
        eat(w as u64);
        eat(h as u64);
        eat(self.quality as u64);
        for e in &self.elements {
            for v in [e.x, e.y, e.w, e.h, e.radius] {
                eat(v.to_bits() as u64);
            }
            eat(e.tint as u64);
            eat(e.interactive as u64);
            eat(e.blur.to_bits() as u64);
            eat(e.alpha.to_bits() as u64);
            eat(e.clean as u64);
            eat(e.panel as u64);
            eat(e.strip as u64);
            eat(e.no_shade as u64);
            eat(e.holes_n as u64);
            for (hx, hy, hr) in e.holes {
                eat(hx.to_bits() as u64);
                eat(hy.to_bits() as u64);
                eat(hr.to_bits() as u64);
            }
            eat(e.fg_holes_n as u64);
            for (hx, hy, hr) in e.fg_holes {
                eat(hx.to_bits() as u64);
                eat(hy.to_bits() as u64);
                eat(hr.to_bits() as u64);
            }
        }
        k
    }

    /// Renderiza los elementos sobre `surface` (ARGB, `w`×`h`), muestreando
    /// el fondo desde `backdrop_src` (lo que hay debajo, ya compuesto por
    /// el sistema). `generation` sube cuando el fondo cambia; si ni el
    /// fondo ni los elementos cambiaron, no se redibuja nada.
    pub fn render(
        &mut self,
        surface: &mut [u32],
        backdrop_src: &[u32],
        w: usize,
        h: usize,
        generation: u64,
    ) -> Stats {
        let key = self.key(generation, w, h);
        if self.last_key == Some(key) {
            return Stats { skipped: true, buffer_bytes: self.buffer_bytes(), ..Stats::default() };
        }
        self.last_key = Some(key);

        let mut stats = Stats::default();

        // Sin sombra exterior (orden de Raúl 2026-12-28: fuera el
        // borde gris): el halo oscuro desplazado se leía como un
        // contorno grisáceo dibujado alrededor de cada elemento.
        // El cristal se define solo con su filo luminoso fino.
        let has_holes = self.elements.iter().any(|e| e.holes_n > 0);
        let mut hole_scratch = std::mem::take(&mut self.hole_scratch);
        if has_holes {
            hole_scratch.clear();
            hole_scratch.extend_from_slice(backdrop_src);
            clean_hole_backdrop(&mut hole_scratch, w, h, 0, 0, &self.elements);
        }
        let src = Src {
            pixels: if has_holes { &hole_scratch } else { backdrop_src },
            w, h, ox: 0, oy: 0,
        };
        for i in 0..self.elements.len() {
            let e = &self.elements[i];
            stats.pixels_touched += if e.panel {
                draw_panel(surface, &src, w, h, e, self.quality, false)
            } else {
                draw_element(surface, &src, w, h, e, self.quality, self.quality != Quality::Fake)
            };
            stats.pixels_touched += blur_over_glass(surface, w, h, e, self.quality, &mut self.blur_scratch);
        }
        stats.scratch_bytes = self.blur_scratch.len() * 4;
        self.hole_scratch = hole_scratch;
        stats
    }

    /// Compone el cristal sobre una superficie que ya contiene el fondo
    /// (el caso del compositor de la VM: la app ya dibujó y el sistema
    /// rellena los elementos marcados encima). Solo se copia la caja
    /// unión de los elementos (+ margen de sombra) a un snapshot
    /// reutilizado; nunca la pantalla entera ni una captura por elemento.
    ///
    /// No salta frames: la superficie llega fresca en cada frame dibujado
    /// y el cristal debe pintarse siempre que el frame se dibuje. El
    /// frame quieto lo salta el compositor antes de llegar aquí
    /// (`render_gui_if_needed` -> `Unchanged`).
    pub fn render_in_place(
        &mut self,
        surface: &mut [u32],
        w: usize,
        h: usize,
        // Ya no hay backdrop que invalidar; se mantiene por API.
        _generation: u64,
    ) -> Stats {
        let mut stats = Stats::default();
        if self.elements.is_empty() || w == 0 || h == 0 {
            return stats;
        }

        // Caja unión exacta de los elementos: snapshot único. La lente
        // solo muestrea hacia dentro (lupa hacia el centro, refracción
        // contra la normal), así que el margen de 40 px que se copiaba
        // antes nunca se leía; fuera van sombra y gaussiano, que leen
        // la superficie, no el snapshot.
        // Panel único (cortina): el interior es identidad + tinte y
        // solo el borde inferior refracta, así que el snapshot es
        // solo la franja inferior (rim + desplazamiento + margen),
        // no la pantalla entera: 720x96 en vez de 720x1464.
        let panel_strip = self.elements.len() == 1 && self.elements[0].panel;
        let m = 0.0f32;
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for e in &self.elements {
            x0 = x0.min(e.x - m); y0 = y0.min(e.y - m);
            x1 = x1.max(e.x + e.w + m); y1 = y1.max(e.y + e.h + m);
            if panel_strip {
                y0 = y0.max(e.y + e.h - 96.0);
            }
        }
        let (x0, y0) = ((x0.floor() as i32).max(0), (y0.floor() as i32).max(0));
        let (x1, y1) = ((x1.ceil() as i32).min(w as i32), (y1.ceil() as i32).min(h as i32));
        if x1 <= x0 || y1 <= y0 {
            return stats;
        }
        // Panel Fake no muestrea fondo: snapshot cero.
        let fake_panel = panel_strip && self.quality == Quality::Fake;
        let (sw, sh) = if fake_panel {
            (1, 1)
        } else {
            ((x1 - x0) as usize, (y1 - y0) as usize)
        };
        self.scratch.clear();
        if fake_panel {
            self.scratch.push(0);
            stats.scratch_bytes = 0;
        } else {
            self.scratch.reserve(sw * sh);
            for y in y0..y1 {
                let row = y as usize * w + x0 as usize;
                self.scratch.extend_from_slice(&surface[row..row + sw]);
            }
            stats.scratch_bytes = self.scratch.len() * 4;
            clean_hole_backdrop(&mut self.scratch, sw, sh, x0, y0, &self.elements);
        }

        let elements_len = self.elements.len();
        let scratch = std::mem::take(&mut self.scratch);
        let src = Src { pixels: &scratch, w: sw, h: sh, ox: x0, oy: y0 };
        for i in 0..elements_len {
            let e = &self.elements[i];
            stats.pixels_touched += if e.panel {
                draw_panel(surface, &src, w, h, e, self.quality, true)
            } else {
                draw_element(surface, &src, w, h, e, self.quality, self.quality != Quality::Fake)
            };
            stats.pixels_touched += blur_over_glass(surface, w, h, e, self.quality, &mut self.blur_scratch);
        }
        self.scratch = scratch;
        stats.scratch_bytes += self.blur_scratch.len() * 4;
        stats
    }
}

/// Fondo del que muestrea la lente: píxeles con su tamaño y el origen
/// (ox, oy) en coordenadas de superficie. En `render` es la pantalla
/// entera; en `render_in_place`, solo la caja de los elementos.
struct Src<'a> {
    pixels: &'a [u32],
    w: usize,
    h: usize,
    ox: i32,
    oy: i32,
}

/// Geometría precalculada del elemento: el SDF por píxel no recalcula
/// centro, radio ni núcleo en cada llamada (optimización sin cambio
/// visual: misma aritmética, constantes fuera del bucle).
#[derive(Clone, Copy)]
struct Geom {
    cx: f32, cy: f32, hw: f32, hh: f32, r: f32,
    core_x0: f32, core_x1: f32, core_y0: f32, core_y1: f32,
}

fn geom(e: &GlassElement) -> Geom {
    let r = e.radius.min(e.w / 2.0).min(e.h / 2.0).max(0.0);
    Geom {
        cx: e.x + e.w / 2.0, cy: e.y + e.h / 2.0,
        hw: e.w / 2.0 - r, hh: e.h / 2.0 - r, r,
        core_x0: e.x + r, core_x1: e.x + e.w - r,
        core_y0: e.y + r, core_y1: e.y + e.h - r,
    }
}

/// Solo la distancia con signo (negativa dentro). Dentro del núcleo no
/// hay raíz cuadrada: `outside` es 0 y manda `inside`, igual que antes.
#[inline]
fn sdf_d(g: &Geom, px: f32, py: f32) -> f32 {
    let qx = (px - g.cx).abs() - g.hw;
    let qy = (py - g.cy).abs() - g.hh;
    if qx < 0.0 && qy < 0.0 {
        qx.max(qy) - g.r
    } else {
        let (ax, ay) = (qx.max(0.0), qy.max(0.0));
        (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - g.r
    }
}

/// Normal aproximada del borde; solo la necesita la banda del rim, no
/// el interior ni la sombra ni la máscara del gaussiano.
#[inline]
fn sdf_n(g: &Geom, px: f32, py: f32) -> (f32, f32) {
    let (mut nx, mut ny) = (px - px.clamp(g.core_x0, g.core_x1),
                            py - py.clamp(g.core_y0, g.core_y1));
    let len = (nx * nx + ny * ny).sqrt();
    if len > 0.001 {
        nx /= len;
        ny /= len;
        (nx, ny)
    } else {
        (0.0, -1.0)
    }
}

/// Intervalo de píxeles x de una fila que pueden cumplir `d <= t`
/// (superconjunto con 1 px de margen): fuera de él no se pinta nada,
/// así que ni se evalúa el SDF. Mismos píxeles, menos trabajo en las
/// esquinas de la caja envolvente.
#[inline]
fn row_span(g: &Geom, py: f32, t: f32) -> Option<(i32, i32)> {
    let dyc = ((py - g.cy).abs() - g.hh).max(0.0);
    let rr = g.r + t;
    if dyc > rr {
        return None;
    }
    let half = g.hw + (rr * rr - dyc * dyc).sqrt();
    Some(((g.cx - half - 1.5).floor() as i32, (g.cx + half + 0.5).ceil() as i32))
}

/// Distancia con signo a un rectángulo redondeado (negativa dentro) y
/// normal aproximada del borde. Solo la usan los tests: el render usa
/// `sdf_d`/`sdf_n` por separado para no calcular la normal donde no
/// hace falta.
#[allow(dead_code)]
fn sdf(e: &GlassElement, px: f32, py: f32) -> (f32, f32, f32) {
    let g = geom(e);
    let (nx, ny) = sdf_n(&g, px, py);
    (sdf_d(&g, px, py), nx, ny)
}

/// Ejecuta `f(fila_inicial, filas)` sobre las filas `y0..y1` de un
/// buffer de ancho `w`, en paralelo si el área lo merece y hay más de
/// un núcleo. Cada hilo escribe filas disjuntas con la misma
/// aritmética: el resultado es idéntico píxel a píxel al secuencial.
/// En hardware de un núcleo (S3 mini) no se crea ningún hilo.
fn par_rows<F>(buf: &mut [u32], w: usize, y0: usize, y1: usize, area: usize, f: F) -> usize
where
    F: Fn(usize, &mut [u32]) -> usize + Sync,
{
    let rows = y1 - y0;
    if rows == 0 || w == 0 {
        return 0;
    }
    let threads = if area >= 12_000 {
        std::thread::available_parallelism().map_or(1, |n| n.get()).min(4).min(rows)
    } else {
        1
    };
    let slice = &mut buf[y0 * w..y1 * w];
    if threads <= 1 {
        return f(y0, slice);
    }
    let per = rows.div_ceil(threads);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (i, chunk) in slice.chunks_mut(per * w).enumerate() {
            let f = &f;
            handles.push(scope.spawn(move || f(y0 + i * per, chunk)));
        }
        handles.into_iter().map(|h| h.join().unwrap_or(0)).sum()
    })
}

/// Muestra bilineal nítida de un canal del fondo a resolución completa:
/// la lente desplaza píxeles reales, no una copia difuminada. Por canal
/// para que la dispersión RGB cueste lo mismo que una muestra completa.
fn sample_chan(src: &Src, x: f32, y: f32, sh: u32) -> f32 {
    let (w, h) = (src.w, src.h);
    let fx = (x - src.ox as f32 - 0.5).clamp(0.0, (w - 1) as f32);
    let fy = (y - src.oy as f32 - 0.5).clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let chan = |p: u32| (p >> sh & 255) as f32;
    let top = chan(src.pixels[y0 * w + x0]) * (1.0 - tx) + chan(src.pixels[y0 * w + x1]) * tx;
    let bot = chan(src.pixels[y1 * w + x0]) * (1.0 - tx) + chan(src.pixels[y1 * w + x1]) * tx;
    top * (1.0 - ty) + bot * ty
}

/// Muestra bilineal nítida RGB del fondo a resolución completa (un solo
/// punto de muestreo: interior con lupa, sin dispersión).
fn sample_rgb(src: &Src, x: f32, y: f32) -> (f32, f32, f32) {
    let (w, h) = (src.w, src.h);
    // Pesos bilineales una sola vez para los tres canales: la lupa toca
    // todo el interior y no puede costar tres muestreos.
    let fx = (x - src.ox as f32 - 0.5).clamp(0.0, (w - 1) as f32);
    let fy = (y - src.oy as f32 - 0.5).clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let (p00, p10) = (src.pixels[y0 * w + x0], src.pixels[y0 * w + x1]);
    let (p01, p11) = (src.pixels[y1 * w + x0], src.pixels[y1 * w + x1]);
    let (w00, w10) = ((1.0 - tx) * (1.0 - ty), tx * (1.0 - ty));
    let (w01, w11) = ((1.0 - tx) * ty, tx * ty);
    let chan = |sh: u32| {
        (p00 >> sh & 255) as f32 * w00 + (p10 >> sh & 255) as f32 * w10
            + (p01 >> sh & 255) as f32 * w01 + (p11 >> sh & 255) as f32 * w11
    };
    (chan(16), chan(8), chan(0))
}

/// Smoothstep 0..1: acabado del borde sin escalones (corrección de
/// Raúl: el contorno se veía bugueado, con motas RGB sueltas y filo
/// blanco duro). Se usa en cobertura, especular y en el apagado de la
/// dispersión junto al contorno; no difumina la refracción.
fn smooth01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Cobertura antialias suave del contorno, contenida DENTRO de la
/// forma: cero en el contorno (d=0) y fuera, 1 a 1,25 px dentro.
/// Corrección de Raúl: se salía algo blanco por fuera — la cobertura
/// anterior llegaba a d=+0,75 y pintaba especular blanco sobre el
/// fondo, y la purificación RGB posterior lo blanqueaba más. Nada del
/// cristal, el gaussiano ni el RGB puede salir de la forma; fuera
/// solo va la sombra oscura.
fn cover_of(d: f32) -> f32 {
    smooth01(-d / 1.25)
}

/// La dispersión RGB se apaga en los últimos ~4 px antes del contorno:
/// las franjas viven dentro del filo, no como motas sueltas sobre la
/// línea del borde. Dentro sigue pura, sin mezclas ni marrones.
/// Factor de cristal según los huecos de contenido: 0 dentro del
/// círculo (icono nítido sobre el cristal), 1 fuera, con 1,5 px de
/// transición en el borde del círculo para que no haya costura dura.
fn hole_factor(e: &GlassElement, px: f32, py: f32) -> f32 {
    let mut f = 1.0f32;
    for &(hx, hy, hr) in &e.holes[..(e.holes_n as usize).min(4)] {
        if hr <= 0.0 { continue; }
        let hd = ((px - hx) * (px - hx) + (py - hy) * (py - hy)).sqrt() - hr;
        f = f.min(smooth01((hd + 0.75) / 1.5));
        if f <= 0.0 { return 0.0; }
    }
    f
}

/// Rellena el disco de cada hueco en el fondo muestreado por
/// difusión suave desde el borde del disco (Laplace en rejilla
/// gruesa, continuo en el borde). Así la lente del dock muestrea
/// fondo continuo bajo el icono y no hay que apagarla ni recortarla
/// junto al hueco: eso dibujaba arcos concéntricos rodeando el
/// icono sobre fondos con detalle (corrección de Raúl, fondo
/// nuevo). Reflejar el fondo tampoco valía: junto al borde del
/// dock la lente muestreaba el reflejo y salían remolinos. El icono
/// en sí no se toca: `hole_factor` deja su píxel intacto encima.
fn clean_hole_backdrop(pixels: &mut [u32], w: usize, h: usize,
                       ox: i32, oy: i32, elements: &[GlassElement]) {
    if w == 0 || h == 0 || pixels.len() < w * h { return; }
    for e in elements {
        // Solo huecos del dock: los fg NO se limpian (el icono no
        // va en el fondo; limpiarlos era la sombra difuminada).
        for &(hx, hy, hr) in e.holes[..(e.holes_n as usize).min(4)].iter() {
            if hr <= 0.0 { continue; }
            let rr = hr + 1.0;
            // Rejilla gruesa (paso 4) sobre el disco + margen: fuera
            // del disco manda el fondo real, dentro difunde.
            let step = 4.0f32;
            let (gx0, gy0) = (hx - rr - step, hy - rr - step);
            let gn = ((2.0 * (rr + step)) / step).ceil() as usize + 1;
            let mut grid = vec![[0.0f32; 3]; gn * gn];
            let mut fixed = vec![false; gn * gn];
            let mut avg = [0.0f32; 3];
            let mut navg = 0u32;
            for gy in 0..gn { for gx in 0..gn {
                let (px, py) = (gx0 + gx as f32 * step, gy0 + gy as f32 * step);
                let dist = ((px - hx).powi(2) + (py - hy).powi(2)).sqrt();
                if dist > rr {
                    let src = Src { pixels, w, h, ox, oy };
                    let (r, g, b) = sample_rgb(&src, px, py);
                    grid[gy * gn + gx] = [r, g, b];
                    fixed[gy * gn + gx] = true;
                    if dist < rr + step * 1.5 {
                        avg[0] += r; avg[1] += g; avg[2] += b; navg += 1;
                    }
                }
            } }
            if navg > 0 { for c in &mut avg { *c /= navg as f32; } }
            for i in 0..gn * gn { if !fixed[i] { grid[i] = avg; } }
            // Difusión Jacobi: interior = media de vecinos.
            let mut next = grid.clone();
            for _ in 0..400 {
                for gy in 1..gn - 1 { for gx in 1..gn - 1 {
                    let i = gy * gn + gx;
                    if fixed[i] { continue; }
                    for c in 0..3 {
                        next[i][c] = (grid[i - 1][c] + grid[i + 1][c]
                            + grid[i - gn][c] + grid[i + gn][c]) / 4.0;
                    }
                } }
                std::mem::swap(&mut grid, &mut next);
            }
            // Volcar al disco con bilineal de la rejilla.
            let (x0, x1) = (((hx - rr).floor() as i32 - ox).max(0),
                            ((hx + rr).ceil() as i32 - ox).min(w as i32));
            let (y0, y1) = (((hy - rr).floor() as i32 - oy).max(0),
                            ((hy + rr).ceil() as i32 - oy).min(h as i32));
            for y in y0..y1 { for x in x0..x1 {
                let (px, py) = (x as f32 + ox as f32 + 0.5,
                                y as f32 + oy as f32 + 0.5);
                if ((px - hx).powi(2) + (py - hy).powi(2)).sqrt() > rr { continue; }
                let fx = ((px - gx0) / step).clamp(0.0, (gn - 1) as f32);
                let fy = ((py - gy0) / step).clamp(0.0, (gn - 1) as f32);
                let (ix, iy) = (fx as usize, fy as usize);
                let (jx, jy) = ((ix + 1).min(gn - 1), (iy + 1).min(gn - 1));
                let (tx, ty) = (fx - ix as f32, fy - iy as f32);
                let mut rgb = [0.0f32; 3];
                for c in 0..3 {
                    rgb[c] = (grid[iy * gn + ix][c] * (1.0 - tx)
                        + grid[iy * gn + jx][c] * tx) * (1.0 - ty)
                        + (grid[jy * gn + ix][c] * (1.0 - tx)
                        + grid[jy * gn + jx][c] * tx) * ty;
                }
                pixels[y as usize * w + x as usize] = 0xff00_0000
                    | (rgb[0].clamp(0.0, 255.0) + 0.5) as u32 * 65536
                    | (rgb[1].clamp(0.0, 255.0) + 0.5) as u32 * 256
                    | (rgb[2].clamp(0.0, 255.0) + 0.5) as u32;
            } }
        }
    }
}

fn fringe_fade(d: f32) -> f32 {
    // Solo el último ~1,5 px: con 6 px el apagado de color
    // desaturaba toda la banda del filo y se veía un borde gris
    // en todo el cristal (corrección de Raúl). Las motas sueltas
    // sobre la línea del contorno siguen sin salir.
    smooth01((-d - 0.25) / 1.5)
}

/// Apaga el color junto al contorno (mezcla hacia su luminancia):
/// dentro del filo el RGB sigue puro; sobre la línea del borde no
/// quedan motas saturadas sueltas.
fn fade_chroma(p: u32, keep: f32) -> u32 {
    if keep >= 1.0 { return p; }
    let (r, g, b) = ((p >> 16 & 255) as f32, (p >> 8 & 255) as f32, (p & 255) as f32);
    let lum = 0.299 * r + 0.587 * g + 0.114 * b;
    let m = |c: f32| (lum + (c - lum) * keep + 0.5) as u32;
    0xff00_0000 | m(r) << 16 | m(g) << 8 | m(b)
}

fn blend(dst: u32, r: f32, g: f32, b: f32, a: f32) -> u32 {
    let a = a.clamp(0.0, 1.0);
    let mix = |d: u32, s: f32| (d as f32 * (1.0 - a) + s.clamp(0.0, 255.0) * a + 0.5) as u32;
    0xff00_0000
        | mix(dst >> 16 & 255, r) << 16
        | mix(dst >> 8 & 255, g) << 8
        | mix(dst & 255, b)
}

fn draw_element(
    surface: &mut [u32],
    src: &Src,
    w: usize,
    h: usize,
    e: &GlassElement,
    quality: Quality,
    has_backdrop: bool,
) -> usize {
    // Luminancia media bajo el elemento -> tinte adaptativo (legibilidad):
    // sobre fondo claro el cristal oscurece un poco; sobre oscuro, aclara.
    let mut lum = 0.0f32;
    let mut samples = 0u32;
    let step = 16usize;
    let mut sy = e.y.max(0.0) as usize;
    while sy < ((e.y + e.h) as usize).min(h) {
        let mut sx = e.x.max(0.0) as usize;
        while sx < ((e.x + e.w) as usize).min(w) {
            let p = src.pixels[(sy as i32 - src.oy).clamp(0, src.h as i32 - 1) as usize * src.w
                + (sx as i32 - src.ox).clamp(0, src.w as i32 - 1) as usize];
            lum += 0.299 * (p >> 16 & 255) as f32
                + 0.587 * (p >> 8 & 255) as f32
                + 0.114 * (p & 255) as f32;
            samples += 1;
            sx += step;
        }
        sy += step;
    }
    let lum = if samples > 0 { lum / samples as f32 / 255.0 } else { 1.0 };

    // Grosor óptico del borde: donde la refracción dobla el fondo.
    let rim = (e.h * 0.16).clamp(10.0, 42.0);
    // Dock limpio (clean/huecos): la misma lupa 1,30 de la demo, pero
    // el doblez del rim a plena fuerza (0,62 x rim, como la gota
    // aprobada). Con 0,34 y la lente apagándose 60 px junto al icono,
    // sobre el degradado del fondo de pantalla el dock se veía plano,
    // sin lupa (corrección de Raúl). Solo cambia el camino clean:
    // la demo aprobada queda idéntica píxel a píxel.
    let refract = match quality {
        Quality::Full if e.clean || e.holes_n > 0 => rim * 0.42,
        Quality::Reduced if e.clean || e.holes_n > 0 => rim * 0.36,
        Quality::Full => rim * 0.34,
        Quality::Reduced => rim * 0.28,
        Quality::Fake => 0.0,
    };
    // Efecto lupa (v4, aumentado en v5 por orden de Raúl): el interior amplía el fondo como
    // una lente de cristal Apple. Muestrear hacia el centro (punto de
    // muestra = centro + (p-centro)/M) hace el texto bajo la gota más
    // grande y enlaza con la refracción del borde, que también muestrea
    // hacia dentro. Por eso `refract` baja: lupa y borde suman.
    // Dock limpio: lupa algo más fuerte que la gota (1,45) porque el
    // dock es ancho y bajo y sobre el degradado del fondo la de 1,30
    // no se notaba; es la misma lente, solo más aumento en clean.
    let magnify = match quality {
        Quality::Full if e.clean || e.holes_n > 0 => 1.30,
        Quality::Reduced if e.clean || e.holes_n > 0 => 1.22,
        Quality::Full => 1.30,
        Quality::Reduced => 1.18,
        Quality::Fake => 1.0,
    };
    let (cx, cy) = (e.x + e.w / 2.0, e.y + e.h / 2.0);
    let mag_k = 1.0 - 1.0 / magnify;
    // Franja completa: sin lupa horizontal (lente cilindrica).
    let mag_kx = if e.strip { 0.0 } else { mag_k };

    let (x0, y0) = (e.x.floor() as i32 - 2, e.y.floor() as i32 - 2);
    let (x1, y1) = ((e.x + e.w).ceil() as i32 + 2, (e.y + e.h).ceil() as i32 + 2);
    let (xa, xb) = (x0.max(0), x1.min(w as i32));
    let (ya, yb) = (y0.max(0), y1.min(h as i32));
    if xb <= xa || yb <= ya {
        return 0;
    }
    // Optimización sin cambio visual: geometría una vez, distancia sin
    // normal en el interior (la normal solo se calcula en el rim) y
    // filas en paralelo con la misma aritmética por píxel.
    let g = geom(e);
    let area = ((xb - xa) * (yb - ya)) as usize;
    par_rows(surface, w, ya as usize, yb as usize, area, |row0, rows| {
    let mut touched = 0;
    for (ri, row) in rows.chunks_mut(w).enumerate() {
        let y = (row0 + ri) as i32;
        let Some((sx0, sx1)) = row_span(&g, y as f32 + 0.5, 0.0) else { continue };
        for x in sx0.max(xa)..sx1.min(xb) {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = sdf_d(&g, px, py);
            if d > 1.5 {
                continue;
            }
            // Cobertura antialias suave del borde, por alpha del
            // elemento y huecos de contenido (iconos sobre el cristal).
            let cover = cover_of(d) * e.alpha.clamp(0.0, 1.0) * hole_factor(e, px, py);
            if cover <= 0.0 {
                continue;
            }
            if d < -rim && quality != Quality::Fake {
                // Interior de la gota: lupa nítida. Se muestrea el fondo
                // hacia el centro, así el texto de debajo se ve ampliado
                // (M=1,30) sin difuminar ni dispersar color.
                // Lente continua también junto al icono: el fondo
                // muestreado ya viene relleno bajo el hueco
                // (clean_hole_backdrop), así que apagarla o recortarla
                // aquí solo dibujaba arcos rodeando el icono.
                let lf = 1.0;
                let (sx, sy) = (px - (px - cx) * mag_kx * lf,
                                py - (py - cy) * mag_k * lf);
                let (r, g, b) = sample_rgb(src, sx, sy);
                // Dock (elemento con huecos de iconos): cristal limpio,
                // sin nada dentro. El adaptativo interior (+22) contra
                // el rim sin adaptativo y con sombra dibujaba un
                // rectángulo claro interior con borde duro y una banda
                // oscura alrededor (corrección de Raúl). Con huecos el
                // adaptativo es el mismo en interior y rim, y la sombra
                // del rim casi desaparece: solo queda el fondo
                // refractado y el filo.
                let adapt = if lum > 0.6 { -6.0 }
                    else if (e.clean || e.holes_n > 0) { 10.0 } else { 22.0 };
                let (mut r, mut g, mut b) = (r + adapt, g + adapt, b + adapt);
                // Tinte de la app también en el interior (botón
                // prominente, pista de interruptor): sin él solo se
                // veía en el filo. Aquí no hay dispersión que ensuciar.
                if e.tint != 0 {
                    let ta = (e.tint >> 24 & 255) as f32 / 255.0 * 0.30;
                    r = r * (1.0 - ta) + (e.tint >> 16 & 255) as f32 * ta;
                    g = g * (1.0 - ta) + (e.tint >> 8 & 255) as f32 * ta;
                    b = b * (1.0 - ta) + (e.tint & 255) as f32 * ta;
                }
                // cover vale 1 exacto aquí sin alpha ni huecos
                // (d < -rim <= -10): empaquetar directo da el mismo
                // píxel que blend(..., 1.0). Con alpha/hueco se mezcla.
                if cover >= 1.0 {
                    row[x as usize] = 0xff00_0000
                        | (r.clamp(0.0, 255.0) + 0.5) as u32 * 65536
                        | (g.clamp(0.0, 255.0) + 0.5) as u32 * 256
                        | (b.clamp(0.0, 255.0) + 0.5) as u32;
                } else {
                    row[x as usize] = blend(row[x as usize], r, g, b, cover);
                }
                touched += 1;
                continue;
            }
            // 0 en el centro, 1 en el borde: curva de lente.
            let edge = (1.0 + d / rim).clamp(0.0, 1.0);
            // Perfil de lente: casi nada en el interior del borde y
            // desplazamiento fuerte pegado al contorno, como cristal
            // grueso. El texto se comprime/dobla con nitidez, sin velo.
            let lens = if e.clean || e.holes_n > 0 {
                edge * edge * (3.0 - 2.0 * edge)
            } else {
                edge * edge
            };
            let (nx, ny) = sdf_n(&g, px, py);

            let mut natural_chroma = 0.0f32;
            let (mut r, mut g, mut b) = match (quality, has_backdrop) {
                (Quality::Fake, _) | (_, false) => {
                    // Cristal falso: tinte translúcido sobre lo que haya,
                    // sin muestrear fondo ni buffers.
                    let base = row[x as usize];
                    let lift = if lum > 0.6 { 235.0 } else { 90.0 };
                    let mix = |c: u32| c as f32 * 0.55 + lift * 0.45;
                    (mix(base >> 16 & 255), mix(base >> 8 & 255), mix(base & 255))
                }
                (_, true) => {
                    // Refracción real: se muestrea el fondo a resolución
                    // completa, desplazado hacia dentro según el perfil
                    // de lente. Sin blur: las letras bajo el borde se
                    // doblan y comprimen nítidas, como en Apple.
                    // Lupa + refracción: el desplazamiento total es el de
                    // la lupa interior (hacia el centro) más el doblez
                    // extra del borde a lo largo de la normal.
                    // Dispersión cromática (v3/v4, pedido de Raúl): cada
                    // canal se desplaza distinto —rojo algo más, azul
                    // algo menos— con separación suficiente para franjas
                    // RGB limpias en el filo y cero en el centro. La
                    // purificación de canales de abajo evita los marrones
                    // que salían al mezclar canales a media tinta.
                    let lf = 1.0; // lente continua junto al icono, ver interior
                    let shift = refract * lens * lf;
                    // Con blur opt-in la dispersión nace más suave: el
                    // gaussiano de encima la integra en el cristal
                    // desenfocado en vez de dejar franjas duras
                    // sobresaliendo (corrección de Raúl). Sin blur,
                    // separación completa, RGB puro nítido.
                    // Con huecos (dock) sin dispersión: cada canal
                    // evitaba el hueco del icono por su lado y junto a
                    // la placa blanca salían líneas cian en las
                    // esquinas. El dock va sobre fondo de color, no
                    // sobre texto: cristal limpio sin franjas.
                    let disp = (lens * 1.6).min(1.6)
                        * if (e.clean || e.holes_n > 0) { 0.0 }
                          else if e.blur > 0.0 { 0.55 } else { 1.0 };
                    let (mx, my) = ((px - cx) * mag_kx * lf, (py - cy) * mag_k * lf);
                    let at = |s: f32, sh: u32| {
                        sample_chan(src, px - mx - nx * s, py - my - ny * s, sh)
                    };
                    // Croma natural del fondo en el punto central: si
                    // el fondo ya es de color (fondo de pantalla azul
                    // del dock), purificar lo vuelve azul eléctrico o
                    // negro; la purificación es para franjas sobre
                    // fondo neutro (texto), como pidió Raúl.
                    let (nsx, nsy) = (px - mx - nx * shift, py - my - ny * shift);
                    let (nr, ng, nb) = sample_rgb(src, nsx, nsy);
                    natural_chroma = nr.max(ng).max(nb) - nr.min(ng).min(nb);
                    (at(shift + disp, 16), at(shift, 8), at(shift - disp, 0))
                }
            };

            // Tinte adaptativo + tinte de la app, apagados en la banda de
            // dispersión: mezclar color ahí ensucia las franjas RGB y
            // crea marrones (corrección v4 de Raúl: solo RGB, sin mezclas).
            let clean = if quality == Quality::Fake { 0.0 } else { lens };
            // Con huecos (dock) el adaptativo no se apaga en el rim:
            // mismo valor que el interior, sin salto en d=-rim que
            // dibuje el rectángulo interior. Sumar una constante a los
            // tres canales no crea marrones.
            // Adaptativo UNIFORME en interior y rim en todo el
            // cristal: apagarlo en la banda del filo dejaba el
            // contorno ~22 más oscuro que el interior, el borde
            // gris que señaló Raúl. Sumar una constante a los tres
            // canales no crea marrones ni ensucia el RGB.
            let adapt = if (e.clean || e.holes_n > 0) && quality != Quality::Fake {
                if lum > 0.6 { -6.0 } else { 10.0 }
            } else if quality == Quality::Fake {
                0.0
            } else {
                if lum > 0.6 { -6.0 } else { 22.0 }
            };
            r += adapt;
            g += adapt;
            b += adapt;
            if e.tint != 0 {
                let ta = (e.tint >> 24 & 255) as f32 / 255.0 * 0.45 * (1.0 - clean);
                r = r * (1.0 - ta) + (e.tint >> 16 & 255) as f32 * ta;
                g = g * (1.0 - ta) + (e.tint >> 8 & 255) as f32 * ta;
                b = b * (1.0 - ta) + (e.tint & 255) as f32 * ta;
            }

            // Especular: brillo en el borde superior (luz desde arriba) y
            // filo luminoso en todo el contorno; sombra interior abajo.
            let top_light = (-ny).max(0.0).powi(2);
            // Filo estrecho y suave: brillo que nace y muere con
            // smoothstep en ~6 px, sin banda blanca dura en el contorno.
            let filo = smooth01((d + 6.0) / 6.0);
            let spec = filo * (0.01 + 0.20 * top_light) * if e.interactive { 1.10 } else { 1.0 };
            r += (255.0 - r) * spec;
            g += (255.0 - g) * spec;
            b += (255.0 - b) * spec;
            // Sombra interior inferior más marcada y definición suave
            // del filo: la banda inferior del rim muestrea fondo blanco
            // desplazado y se leía como blanco saliéndose bajo el arco
            // oscuro (corrección de Raúl). Con el filo definido, todo
            // el blanco queda visiblemente dentro de la forma.
            let bottom_shade = ny.max(0.0).powi(2) * lens * 0.04;
            let edge_define = 0.0; // sin definición oscura: era línea gris
            // Grosor del cristal en toda la banda del rim sobre fondo
            // claro: sin este gris la banda muestrea blanco puro y se
            // lee como blanco saliéndose de la forma.
            let rim_thickness = 0.0; // sin grosor gris sobre fondo claro
            // Con huecos (dock) la sombra del rim casi desaparece:
            // era la banda azul oscuro gruesa que rodeaba el
            // rectángulo interior sobre el fondo oscuro.
            let shade_scale = if (e.clean || e.holes_n > 0) { 0.45 } else { 1.0 };
            let shade = if e.no_shade { 0.0 } else { ((bottom_shade + edge_define) * shade_scale
                + rim_thickness).min(0.30) };
            r *= 1.0 - shade;
            g *= 1.0 - shade;
            b *= 1.0 - shade;

            let i = x as usize;
            row[i] = blend(row[i], r, g, b, cover);
            if clean > 0.0 && d < 0.0 && d > -2.0 {
                // Color apagado junto al contorno ANTES de purificar:
                // lo que quede de color sale puro, sin motas sueltas.
                // Con d <= -6,5 el keep vale 1 exacto y no cambia nada.
                row[i] = fade_chroma(row[i], fringe_fade(d));
            }
            // Purificación RGB (v4): en la banda de dispersión cada canal
            // se empuja lejos del gris medio, así las franjas salen rojo,
            // verde y azul puros (o blanco/negro), nunca marrones ni
            // secundarios sucios de canales a media tinta solapados. Va
            // después del blend de cobertura: ni el antialias del filo
            // puede mezclar color. El especular blanco sobrevive. Solo
            // dentro de la forma (d<0): fuera no se toca ni un píxel.
            if clean > 0.0 && d < 0.0 {
                // Solo donde hay color de verdad: el blanco/gris del
                // fondo y el especular no se posterizan (si no, la banda
                // se blanquea y el interior parece un disco gris).
                let p = row[i];
                let (pr, pg, pb) = (p >> 16 & 255, p >> 8 & 255, p & 255);
                let chroma = pr.max(pg).max(pb) - pr.min(pg).min(pb);
                if chroma > 8 {
                // Con blur, purificación suave desde el nacimiento: el
                // RGB queda bajo el gaussiano, integrado y sin marrones
                // (el pase de blur tira del canal intermedio), sin
                // posterizar. Sin blur, purificación completa.
                // Con huecos (dock sobre fondo de pantalla de color)
                // purificación cero: incluso al 3 % de fuerza 14 el
                // factor k≈1,6 empujaba el azul del rim a azul oscuro
                // saturado, la banda que rodeaba el dock. La
                // purificación es para franjas sobre texto neutro.
                let strength = (if e.blur > 0.0 { 2.0 } else { 14.0 }) * cover
                    * if (e.clean || e.holes_n > 0) { 0.0 }
                      else if natural_chroma > 40.0 { 0.03 } else { 1.0 };
                let k = 1.0 + strength * ((chroma as f32 - 8.0) / 30.0).clamp(0.0, 1.0);
                let purify = |c: u32| {
                    (128.0 + (c as f32 - 128.0) * k).clamp(0.0, 255.0) as u32
                };
                row[i] = 0xff00_0000
                    | purify(p >> 16 & 255) << 16
                    | purify(p >> 8 & 255) << 8
                    | purify(p & 255);
                } // chroma <= 8: k vale 1 exacto, purificar no cambia el píxel
            }
            touched += 1;
        }
    }
    touched
    })
}

/// Cristal dentro de una máscara arbitraria (la fuente del reloj de
/// la pantalla de bloqueo, orden de Raúl 2026-12-28: glass también
/// en la fuente del reloj). La máscara es la cobertura real de los
/// glifos renderizados (0 fuera, 255 dentro, antialias en el borde):
/// el cristal vive DENTRO de la forma de los dígitos, no en un
/// rectángulo detrás. La distancia al borde de cada glifo sale de
/// una transformada chamfer sobre la máscara, y con ella el mismo
/// material aprobado: lupa 1,30 hacia el centro de la máscara,
/// refracción limpia en el filo del glifo a lo largo de su normal,
/// dispersión RGB pura sin marrones (purificación como en la gota,
/// apagada sobre fondo de color), especular superior y tinte
/// opcional para legibilidad. Fuera de la máscara no se toca ni un
/// píxel. En `Fake`, tinte translúcido enmascarado sin muestrear.
pub fn render_glass_mask(
    surface: &mut [u32],
    w: usize,
    h: usize,
    mask: &[u8],
    quality: Quality,
    alpha: f32,
    tint: u32,
) -> Stats {
    let mut stats = Stats::default();
    if w == 0 || h == 0 || surface.len() < w * h || mask.len() < w * h || alpha <= 0.0 {
        return stats;
    }
    // Caja de la máscara: solo ahí se trabaja y se copia snapshot.
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return stats;
    }
    // Margen de 2 px: sin borde exterior en la caja, la distancia
    // chamfer del filo del glifo quedaba infinita y no había lente.
    x0 = x0.saturating_sub(2);
    y0 = y0.saturating_sub(2);
    x1 = (x1 + 2).min(w);
    y1 = (y1 + 2).min(h);
    let (bw, bh) = (x1 - x0, y1 - y0);
    // Snapshot de la caja: la lente muestrea el fondo de antes de
    // pintar el cristal, nunca píxeles ya cristalizados.
    let mut snap = Vec::with_capacity(bw * bh);
    for y in y0..y1 {
        snap.extend_from_slice(&surface[y * w + x0..y * w + x1]);
    }
    stats.scratch_bytes = snap.len() * 4;
    let src = Src { pixels: &snap, w: bw, h: bh, ox: x0 as i32, oy: y0 as i32 };
    // Luminancia media bajo la máscara -> tinte adaptativo.
    let (mut lum, mut samples) = (0.0f32, 0u32);
    for y in (y0..y1).step_by(8) {
        for x in (x0..x1).step_by(8) {
            if mask[y * w + x] > 0 {
                let p = snap[(y - y0) * bw + (x - x0)];
                lum += 0.299 * (p >> 16 & 255) as f32
                    + 0.587 * (p >> 8 & 255) as f32
                    + 0.114 * (p & 255) as f32;
                samples += 1;
            }
        }
    }
    let lum = if samples > 0 { lum / samples as f32 / 255.0 } else { 1.0 };
    // Distancia chamfer al borde del glifo (dentro positivo): dos
    // pasadas sobre la caja, 1 y raíz de 2 por paso diagonal.
    let inf = 1e6f32;
    let mut dist = vec![0.0f32; bw * bh];
    for y in 0..bh {
        for x in 0..bw {
            if mask[(y0 + y) * w + (x0 + x)] >= 128 {
                dist[y * bw + x] = inf;
            }
        }
    }
    let diag = std::f32::consts::SQRT_2;
    for y in 0..bh {
        for x in 0..bw {
            let i = y * bw + x;
            if dist[i] == 0.0 { continue; }
            let mut d = dist[i];
            if x > 0 { d = d.min(dist[i - 1] + 1.0); }
            if y > 0 {
                d = d.min(dist[i - bw] + 1.0);
                if x > 0 { d = d.min(dist[i - bw - 1] + diag); }
                if x + 1 < bw { d = d.min(dist[i - bw + 1] + diag); }
            }
            dist[i] = d;
        }
    }
    for y in (0..bh).rev() {
        for x in (0..bw).rev() {
            let i = y * bw + x;
            if dist[i] == 0.0 { continue; }
            let mut d = dist[i];
            if x + 1 < bw { d = d.min(dist[i + 1] + 1.0); }
            if y + 1 < bh {
                d = d.min(dist[i + bw] + 1.0);
                if x + 1 < bw { d = d.min(dist[i + bw + 1] + diag); }
                if x > 0 { d = d.min(dist[i + bw - 1] + diag); }
            }
            dist[i] = d;
        }
    }
    let (cx, cy) = ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0);
    let rim = ((bh as f32) * 0.08).clamp(10.0, 30.0);
    let (magnify, refract) = match quality {
        Quality::Full => (1.30, rim * 0.34),
        Quality::Reduced => (1.18, rim * 0.28),
        Quality::Fake => (1.0, 0.0),
    };
    let mag_k = 1.0 - 1.0 / magnify;
    let alpha = alpha.clamp(0.0, 1.0);
    for y in y0..y1 {
        for x in x0..x1 {
            let cover = mask[y * w + x] as f32 / 255.0 * alpha;
            if cover <= 0.0 {
                continue;
            }
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let (bx, by) = (x - x0, y - y0);
            let d = dist[by * bw + bx];
            // Normal exterior del glifo: menos el gradiente de la
            // distancia (que crece hacia dentro).
            let gx = dist[by * bw + (bx + 1).min(bw - 1)] - dist[by * bw + bx.saturating_sub(1)];
            let gy = dist[(by + 1).min(bh - 1) * bw + bx] - dist[by.saturating_sub(1) * bw + bx];
            let gl = (gx * gx + gy * gy).sqrt();
            let (nx, ny) = if gl > 0.001 { (-gx / gl, -gy / gl) } else { (0.0, -1.0) };
            let edge = (1.0 - d / rim).clamp(0.0, 1.0);
            let lens = edge * edge;
            let mut natural_chroma = 0.0f32;
            let (mut r, mut g, mut b) = if quality == Quality::Fake {
                let base = surface[y * w + x];
                let lift = if lum > 0.6 { 235.0 } else { 90.0 };
                let mix = |c: u32| c as f32 * 0.55 + lift * 0.45;
                (mix(base >> 16 & 255), mix(base >> 8 & 255), mix(base & 255))
            } else {
                let shift = refract * lens;
                let (mx, my) = ((px - cx) * mag_k, (py - cy) * mag_k);
                let at = |s: f32, sh: u32| sample_chan(&src, px - mx - nx * s, py - my - ny * s, sh);
                let (nr, ng, nb) = sample_rgb(&src, px - mx - nx * shift, py - my - ny * shift);
                natural_chroma = nr.max(ng).max(nb) - nr.min(ng).min(nb);
                // Sobre fondo de color (figura morph sobre el mate
                // de llamada) la dispersión ancha muestreaba el
                // interior tintado por canal y dibujaba un contorno
                // oscuro/grisáceo de ~10 px: dispersión mínima ahí.
                // Sobre fondo neutro (dígitos) franjas completas.
                let disp_max = if natural_chroma > 25.0 { 0.7 } else { 2.0 };
                let disp = (edge * disp_max).min(disp_max);
                (at(shift + disp, 16), at(shift, 8), at(shift - disp, 0))
            };
            // Adaptativo y tinte apagados en la banda de dispersión,
            // como en la gota: mezclar ahí crea marrones.
            // Uniforme, como en el elemento: apagarlo en el filo
            // dibujaba la banda oscura/gris del contorno.
            let adapt = if lum > 0.6 { -6.0 } else { 22.0 };
            r += adapt;
            g += adapt;
            b += adapt;
            if tint != 0 {
                let ta = (tint >> 24 & 255) as f32 / 255.0 * (0.20 + 0.08 * (1.0 - lens));
                r = r * (1.0 - ta) + (tint >> 16 & 255) as f32 * ta;
                g = g * (1.0 - ta) + (tint >> 8 & 255) as f32 * ta;
                b = b * (1.0 - ta) + (tint & 255) as f32 * ta;
            }
            // Especular superior y filo del glifo; sombra interior
            // abajo, como en el elemento aprobado.
            let top_light = (-ny).max(0.0).powi(2);
            let filo = smooth01((6.0 - d) / 6.0);
            let spec = filo * (0.01 + 0.20 * top_light) * 1.10;
            r += (255.0 - r) * spec;
            g += (255.0 - g) * spec;
            b += (255.0 - b) * spec;
            // Sin sombra interior ni definición oscura del filo:
            // oscurecían el contorno del glifo/figura a gris
            // (corrección de Raúl). Solo un resto mínimo abajo.
            let shade = ny.max(0.0).powi(2) * lens * 0.04;
            r *= 1.0 - shade;
            g *= 1.0 - shade;
            b *= 1.0 - shade;
            let i = y * w + x;
            surface[i] = blend(surface[i], r, g, b, cover);
            if quality != Quality::Fake && d > 0.0 && d < 9.0 {
                if d < 3.0 {
                    // Apagado corto junto al contorno del glifo: con
                    // el de la gota (6,5 px) la franja RGB del filo
                    // del dígito se apagaba entera antes de purificar.
                    surface[i] = fade_chroma(surface[i], smooth01((d - 0.25) / 1.25));
                }
                // Purificación RGB pura sin marrones, solo donde hay
                // color de verdad y el fondo es neutro, y solo en la
                // banda del filo: en el interior posterizaba el
                // tinte saturado de la forma que morfea de la
                // llamada (verde -> negro, rosa -> rojo puro).
                let p = surface[i];
                let (pr, pg, pb) = (p >> 16 & 255, p >> 8 & 255, p & 255);
                let chroma = pr.max(pg).max(pb) - pr.min(pg).min(pb);
                if chroma > 8 {
                    // Con tinte (figura que morfea, dígitos) la
                    // purificación dibujaba el contorno oscuro/gris
                    // que señaló Raúl: empujaba los canales del filo
                    // lejos del gris medio y oscurecía la banda.
                    // Apagada con tinte; la dispersión por canal
                    // sigue dando el RGB ligero sin oscurecer.
                    let strength = 14.0 * cover
                        * if natural_chroma > 40.0 { 0.03 }
                          else if tint != 0 { 0.0 } else { 1.0 };
                    let k = 1.0 + strength * ((chroma as f32 - 8.0) / 30.0).clamp(0.0, 1.0);
                    let purify = |c: u32| (128.0 + (c as f32 - 128.0) * k).clamp(0.0, 255.0) as u32;
                    surface[i] = 0xff00_0000
                        | purify(pr) << 16
                        | purify(pg) << 8
                        | purify(pb);
                }
            }
            stats.pixels_touched += 1;
        }
    }
    stats
}

/// Panel grande del sistema (cortina de notificaciones, orden de
/// Raúl 2026-12-28: variante con desenfoque y borde redondeado;
/// después pidió más distorsión/lupa con el desenfoque igual).
/// Interior con tinte oscuro uniforme para que el contenido claro
/// de la cortina se lea, refracción fuerte con RGB suave en el
/// borde inferior redondeado, y la lupa del panel se aplica al
/// ampliar el gaussiano reducido en `blur_panel` (desplazamiento
/// saturado: amplía el centro sin mover el fondo 170 px en los
/// extremos como haría la gota). Los lados van a ras de pantalla:
/// sin filo vertical ni líneas en las esquinas.
/// `in_place`: el interior lee el propio píxel y `src` solo lleva
/// la franja inferior snapshot para refractar el borde.
fn draw_panel(
    surface: &mut [u32],
    src: &Src,
    w: usize,
    h: usize,
    e: &GlassElement,
    quality: Quality,
    in_place: bool,
) -> usize {
    let rim = (e.h * 0.16).clamp(10.0, 42.0);
    // Doblez del borde inferior como el del dock limpio (0,85×rim):
    // con 0,34×rim la distorsión apenas se notaba tras el gaussiano.
    let refract = match quality {
        Quality::Full => rim * 0.85,
        Quality::Reduced => rim * 0.65,
        Quality::Fake => 0.0,
    };
    let (tr, tg, tb) = if e.tint != 0 {
        ((e.tint >> 16 & 255) as f32, (e.tint >> 8 & 255) as f32, (e.tint & 255) as f32)
    } else {
        (15.0, 16.0, 19.0)
    };
    let mix_k = if e.tint != 0 {
        ((e.tint >> 24 & 255) as f32 / 255.0).clamp(0.0, 0.75)
    } else {
        0.55
    };
    let (x0, y0) = (e.x.floor() as i32 - 2, e.y.floor() as i32 - 2);
    let (x1, y1) = ((e.x + e.w).ceil() as i32 + 2, (e.y + e.h).ceil() as i32 + 2);
    let (xa, xb) = (x0.max(0), x1.min(w as i32));
    let (ya, yb) = (y0.max(0), y1.min(h as i32));
    if xb <= xa || yb <= ya {
        return 0;
    }
    let g = geom(e);
    let area = ((xb - xa) * (yb - ya)) as usize;
    par_rows(surface, w, ya as usize, yb as usize, area, |row0, rows| {
        let mut touched = 0;
        for (ri, row) in rows.chunks_mut(w).enumerate() {
            let y = (row0 + ri) as i32;
            let Some((sx0, sx1)) = row_span(&g, y as f32 + 0.5, 0.0) else { continue };
            // Fila interior lejos del borde inferior: mezcla entera
            // directa, sin SDF ni flotantes por píxel (la cortina
            // son ~1M de píxeles; el camino general costaba 23 ms
            // incluso en Fake). Solo el primer/último píxel lleva
            // cobertura parcial de los lados a ras de pantalla.
            let py_row = y as f32 + 0.5;
            {
                if py_row > e.y + 2.0 && py_row < e.y + e.h - rim - 2.0
                    && e.alpha >= 1.0
                {
                    let k256 = (mix_k * 256.0 + 0.5) as u32;
                    let inv = 256 - k256;
                    let (kr, kg, kb) = (tr as u32 * k256, tg as u32 * k256, tb as u32 * k256);
                    for x in sx0.max(xa)..sx1.min(xb) {
                        let px = x as f32 + 0.5;
                        if px - e.x <= 2.0 || e.x + e.w - px <= 2.0 {
                            let d = sdf_d(&g, px, py_row);
                            let cover = cover_of(d);
                            if cover <= 0.0 { continue; }
                            let (r, gch, b) = panel_interior(
                                row[x as usize], src, px, py_row, in_place,
                                (tr, tg, tb), mix_k);
                            row[x as usize] = blend(row[x as usize], r, gch, b, cover);
                        } else if in_place {
                            let base = row[x as usize];
                            row[x as usize] = 0xff00_0000
                                | (((base >> 16 & 255) * inv + kr) >> 8) << 16
                                | (((base >> 8 & 255) * inv + kg) >> 8) << 8
                                | (((base & 255) * inv + kb) >> 8);
                        } else {
                            let (r, gch, b) = panel_interior(
                                row[x as usize], src, px, py_row, in_place,
                                (tr, tg, tb), mix_k);
                            row[x as usize] = blend(row[x as usize], r, gch, b, 1.0);
                        }
                        touched += 1;
                    }
                    continue;
                }
            }
            for x in sx0.max(xa)..sx1.min(xb) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let d = sdf_d(&g, px, py);
                if d > 1.5 {
                    continue;
                }
                let cover = cover_of(d) * e.alpha.clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let i = x as usize;
                // ¿Banda del borde inferior? Solo ahí refracta el
                // panel; el resto es interior identidad + tinte.
                let near_bottom = py > e.y + e.h - rim - 2.0;
                let (mut r, mut gch, mut b) = if quality != Quality::Fake && near_bottom && d > -rim {
                    let (nx, ny) = sdf_n(&g, px, py);
                    if ny > 0.20 {
                        let edge = (1.0 + d / rim).clamp(0.0, 1.0);
                        let lens = edge * edge;
                        let shift = refract * lens;
                        // RGB bajo el gaussiano: nace suave (0,55) como
                        // en el botón con blur, sin sobresalir ni
                        // marrones; sin blur, separación completa.
                        let disp = (lens * 1.6).min(1.6)
                            * if e.blur > 0.0 { 0.55 } else { 1.0 };
                        let at = |s: f32, sh: u32| {
                            sample_chan(src, px - nx * s, py - ny * s, sh)
                        };
                        let (mut r, mut gch, mut b) = (
                            at(shift + disp, 16),
                            at(shift, 8),
                            at(shift - disp, 0),
                        );
                        // Tinte casi uniforme interior/rim: sin salto
                        // que dibuje un rectángulo interior.
                        let k = mix_k * (1.0 - 0.30 * lens);
                        r = r * (1.0 - k) + tr * k;
                        gch = gch * (1.0 - k) + tg * k;
                        b = b * (1.0 - k) + tb * k;
                        // Filo inferior definido y sombra interior
                        // suave: el borde redondeado se lee como
                        // cristal, sin blanco saliéndose.
                        let filo = smooth01((d + 6.0) / 6.0) * ny;
                        let spec = filo * 0.05;
                        r += (255.0 - r) * spec;
                        gch += (255.0 - gch) * spec;
                        b += (255.0 - b) * spec;
                        let shade = ny * ny * lens * 0.02;
                        r *= 1.0 - shade;
                        gch *= 1.0 - shade;
                        b *= 1.0 - shade;
                        (r, gch, b)
                    } else {
                        panel_interior(row[i], src, px, py, in_place, (tr, tg, tb), mix_k)
                    }
                } else {
                    panel_interior(row[i], src, px, py, in_place, (tr, tg, tb), mix_k)
                };
                if quality == Quality::Fake && d > -9.0 && py > e.y + e.h - rim - 2.0 {
                    // Cristal falso: filo inferior luminoso, sin buffers.
                    let (_, ny) = sdf_n(&g, px, py);
                    let filo = smooth01((d + 6.0) / 6.0) * ny.max(0.0);
                    let spec = filo * 0.06;
                    r += (255.0 - r) * spec;
                    gch += (255.0 - gch) * spec;
                    b += (255.0 - b) * spec;
                }
                row[i] = blend(row[i], r, gch, b, cover);
                touched += 1;
            }
        }
        touched
    })
}

fn panel_interior(
    base: u32,
    src: &Src,
    px: f32,
    py: f32,
    in_place: bool,
    tint: (f32, f32, f32),
    mix_k: f32,
) -> (f32, f32, f32) {
    let (r, g, b) = if in_place {
        ((base >> 16 & 255) as f32, (base >> 8 & 255) as f32, (base & 255) as f32)
    } else {
        sample_rgb(src, px, py)
    };
    (
        r * (1.0 - mix_k) + tint.0 * mix_k,
        g * (1.0 - mix_k) + tint.1 * mix_k,
        b * (1.0 - mix_k) + tint.2 * mix_k,
    )
}

/// Gaussiano del panel a resolución reducida (1/4): el gaussiano a resolución completa sobre 720x1464
/// costaba ~140 ms/frame medidos; reducido es el mismo frost
/// ligero por una fracción. Enmascarado a la forma: nada sale del
/// borde redondeado. El RGB del rim queda bajo el desenfoque, con
/// el empujón suave anti-marrones del botón con blur.
fn blur_panel(
    surface: &mut [u32],
    w: usize,
    h: usize,
    e: &GlassElement,
    quality: Quality,
    scratch: &mut Vec<u32>,
) -> usize {
    // 1/4 en Full y Reduced: a 1/2 el buffer y el coste se
    // disparaban sin verse mejor el frost de la cortina.
    let factor: usize = match quality {
        Quality::Full | Quality::Reduced => 4,
        Quality::Fake => return 0,
    };
    if e.blur <= 0.0 {
        return 0;
    }
    let (x0, y0) = ((e.x.floor() as i32).max(0), (e.y.floor() as i32).max(0));
    let (x1, y1) = (((e.x + e.w).ceil() as i32).min(w as i32),
                    ((e.y + e.h).ceil() as i32).min(h as i32));
    if x1 <= x0 || y1 <= y0 {
        return 0;
    }
    let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let (sw, sh) = (bw.div_ceil(factor), bh.div_ceil(factor));
    // Dos buffers pequeños reutilizados: reducido + temporal vertical.
    scratch.clear();
    scratch.resize(sw * sh * 2, 0);
    let (small, tmp) = scratch.split_at_mut(sw * sh);
    // Reducción por media de bloque factor x factor, filas en
    // paralelo (secuencial costaba decenas de ms a pantalla entera).
    par_rows(small, sw, 0, sh, bw * bh, |row0, rows| {
        for (ri, row) in rows.chunks_mut(sw).enumerate() {
            let sy = row0 + ri;
            for (sx, cell) in row.iter_mut().enumerate() {
                let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
                for dy in 0..factor {
                    let yy = y0 as usize + sy * factor + dy;
                    if yy >= y1 as usize { break; }
                    for dx in 0..factor {
                        let xx = x0 as usize + sx * factor + dx;
                        if xx >= x1 as usize { break; }
                        let p = surface[yy * w + xx];
                        r += p >> 16 & 255;
                        g += p >> 8 & 255;
                        b += p & 255;
                        n += 1;
                    }
                }
                let n = n.max(1);
                *cell = 0xff00_0000
                    | ((r + n / 2) / n) << 16 | ((g + n / 2) / n) << 8 | (b + n / 2) / n;
            }
        }
        0
    });
    // Gaussiano separable sobre el reducido.
    let radius = (e.blur / factor as f32).clamp(0.5, 12.0);
    let kr = radius.ceil() as i32;
    let sigma = ((e.blur / 2.0) / factor as f32).max(0.5);
    let kn = (2 * kr + 1) as usize;
    let mut kernel = [0.0f32; 25];
    let mut sum = 0.0f32;
    for i in -kr..=kr {
        let v = (-(i as f32 * i as f32) / (2.0 * sigma * sigma)).exp();
        kernel[(i + kr) as usize] = v;
        sum += v;
    }
    for v in &mut kernel[..kn] {
        *v /= sum;
    }
    let kernel = &kernel[..kn];
    // Horizontal: small -> tmp, en paralelo.
    {
        let small_ref: &[u32] = small;
        par_rows(tmp, sw, 0, sh, sw * sh, |row0, rows| {
            for (ri, row) in rows.chunks_mut(sw).enumerate() {
                let y = row0 + ri;
                for (x, cell) in row.iter_mut().enumerate() {
                    let (mut r, mut g, mut b) = (0.0f32, 0.0f32, 0.0f32);
                    for (ki, kv) in kernel.iter().enumerate() {
                        let sx = (x as i32 + ki as i32 - kr).clamp(0, sw as i32 - 1) as usize;
                        let p = small_ref[y * sw + sx];
                        r += (p >> 16 & 255) as f32 * kv;
                        g += (p >> 8 & 255) as f32 * kv;
                        b += (p & 255) as f32 * kv;
                    }
                    *cell = 0xff00_0000
                        | ((r + 0.5) as u32) << 16 | ((g + 0.5) as u32) << 8 | (b + 0.5) as u32;
                }
            }
            0
        });
    }
    // Vertical: tmp -> small, en paralelo.
    {
        let tmp_ref: &[u32] = tmp;
        par_rows(small, sw, 0, sh, sw * sh, |row0, rows| {
            for (ri, row) in rows.chunks_mut(sw).enumerate() {
                let y = row0 + ri;
                for (x, cell) in row.iter_mut().enumerate() {
                    let (mut r, mut g, mut b) = (0.0f32, 0.0f32, 0.0f32);
                    for (ki, kv) in kernel.iter().enumerate() {
                        let sy = (y as i32 + ki as i32 - kr).clamp(0, sh as i32 - 1) as usize;
                        let p = tmp_ref[sy * sw + x];
                        r += (p >> 16 & 255) as f32 * kv;
                        g += (p >> 8 & 255) as f32 * kv;
                        b += (p & 255) as f32 * kv;
                    }
                    *cell = 0xff00_0000
                        | ((r + 0.5) as u32) << 16 | ((g + 0.5) as u32) << 8 | (b + 0.5) as u32;
                }
            }
            0
        });
    }
    // Ampliación bilineal enmascarada a la forma del panel, CON la
    // lupa del panel (orden de Raúl: más distorsión, desenfoque
    // igual): el mapa de muestreo se tira hacia el centro con
    // desplazamiento saturado tanh —amplía ~1,22 en el centro y
    // dobla el fondo ~40 px en los lados y ~57 px abajo en Full,
    // sin el desplazamiento lineal de la gota—. Se aplica sobre el
    // gaussiano ya calculado: mismo blur, mismo coste de buffers,
    // solo cambia dónde muestrea cada píxel. Mapa x precalculado
    // una vez y filas reducidas mezcladas por fila.
    let rim = (e.h * 0.16).clamp(10.0, 42.0);
    let g = geom(e);
    let small_ref: &[u32] = small;
    let (cap_x, cap_y) = match quality {
        Quality::Full => ((e.w * 0.06).min(44.0), (e.h * 0.04).min(60.0)),
        Quality::Reduced => ((e.w * 0.042).min(31.0), (e.h * 0.028).min(42.0)),
        Quality::Fake => (0.0, 0.0),
    };
    let (cx, cy) = (e.x + e.w / 2.0, e.y + e.h / 2.0);
    let (scale_x, scale_y) = ((e.w * 0.32).max(1.0), (e.h * 0.22).max(1.0));
    let xmap: Vec<(usize, f32)> = (0..bw).map(|dx| {
        let px = x0 as f32 + dx as f32 + 0.5;
        let warped = px - cap_x * ((px - cx) / scale_x).tanh();
        let fx = ((warped - x0 as f32) / factor as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
        (fx as usize, fx - fx as usize as f32)
    }).collect();
    par_rows(surface, w, y0 as usize, y1 as usize, bw * bh, |row0, rows| {
        let mut touched = 0;
        // Fila reducida mezclada verticalmente (RGB flotante).
        let mut mixed = vec![0.0f32; sw * 3];
        for (ri, row) in rows.chunks_mut(w).enumerate() {
            let y = (row0 + ri) as i32;
            let Some((sx0, sx1)) = row_span(&g, y as f32 + 0.5, 0.0) else { continue };
            let py = y as f32 + 0.5;
            let warped_y = py - cap_y * ((py - cy) / scale_y).tanh();
            let fy = ((warped_y - y0 as f32) / factor as f32 - 0.5)
                .clamp(0.0, (sh - 1) as f32);
            let iy = fy as usize;
            let iy1 = (iy + 1).min(sh - 1);
            let ty = fy - iy as f32;
            for ix in 0..sw {
                let p0 = small_ref[iy * sw + ix];
                let p1 = small_ref[iy1 * sw + ix];
                for (c, sh_) in [16u32, 8, 0].iter().enumerate() {
                    mixed[ix * 3 + c] = (p0 >> sh_ & 255) as f32 * (1.0 - ty)
                        + (p1 >> sh_ & 255) as f32 * ty;
                }
            }
            for x in sx0.max(x0)..sx1.min(x1) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                // Interior lejos de bordes: cobertura 1 sin SDF.
                let interior = px - e.x > 2.0 && e.x + e.w - px > 2.0
                    && py - e.y > 2.0 && e.y + e.h - py > 2.0;
                let d = if interior { -10.0 } else { sdf_d(&g, px, py) };
                let cover = if interior {
                    e.alpha.clamp(0.0, 1.0)
                } else {
                    cover_of(d) * e.alpha.clamp(0.0, 1.0)
                };
                if cover <= 0.0 {
                    continue;
                }
                let (ix, tx) = xmap[(x - x0) as usize];
                let ix1 = (ix + 1).min(sw - 1);
                let chan = |c: usize| {
                    mixed[ix * 3 + c] * (1.0 - tx) + mixed[ix1 * 3 + c] * tx
                };
                let i = x as usize;
                if cover >= 1.0 {
                    row[i] = 0xff00_0000
                        | ((chan(0) + 0.5) as u32) << 16
                        | ((chan(1) + 0.5) as u32) << 8
                        | (chan(2) + 0.5) as u32;
                } else {
                    row[i] = blend(row[i], chan(0), chan(1), chan(2), cover);
                }
                touched += 1;
            }
        }
        touched
    })
}

/// Desenfoque gaussiano ligero POR ENCIMA del cristal ya pintado
/// (pedido de Raúl: mismo glass, con blur ligero encima, sin perderlo).
/// Separable (horizontal + vertical) sobre la caja del elemento con un
/// buffer reutilizado; enmascarado por la cobertura SDF para no manchar
/// fuera de la forma. La refracción, la lupa y el RGB de debajo se
/// suavizan pero siguen ahí. `blur` es el radio en px (sigma = radio/2);
/// 0 o `Quality::Fake` = sin pase, cero coste.
fn blur_over_glass(
    surface: &mut [u32],
    w: usize,
    h: usize,
    e: &GlassElement,
    quality: Quality,
    scratch: &mut Vec<u32>,
) -> usize {
    if e.blur <= 0.0 || quality == Quality::Fake {
        return 0;
    }
    if e.panel {
        return blur_panel(surface, w, h, e, quality, scratch);
    }
    let radius = e.blur.clamp(0.5, 24.0);
    let kr = radius.ceil() as i32;
    let sigma = (radius / 2.0).max(0.5);
    // Núcleo gaussiano normalizado, en pila (radio <= 24): sin asignar.
    let kn = (2 * kr + 1) as usize;
    let mut kernel = [0.0f32; 49];
    let mut sum = 0.0f32;
    for i in -kr..=kr {
        let v = (-(i as f32 * i as f32) / (2.0 * sigma * sigma)).exp();
        kernel[(i + kr) as usize] = v;
        sum += v;
    }
    for v in &mut kernel[..kn] {
        *v /= sum;
    }
    let kernel = &kernel[..kn];

    // Caja del elemento + margen del núcleo: solo eso se copia.
    let (x0, y0) = ((e.x.floor() as i32 - kr - 2).max(0), (e.y.floor() as i32 - kr - 2).max(0));
    let (x1, y1) = (((e.x + e.w).ceil() as i32 + kr + 2).min(w as i32),
                    ((e.y + e.h).ceil() as i32 + kr + 2).min(h as i32));
    if x1 <= x0 || y1 <= y0 {
        return 0;
    }
    let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    scratch.clear();
    scratch.reserve(bw * bh);
    for y in y0..y1 {
        let row = y as usize * w + x0 as usize;
        scratch.extend_from_slice(&surface[row..row + bw]);
    }
    // Pase horizontal en el propio buffer, fila a fila con una copia
    // temporal de UNA fila: antes se clonaba la caja entera cada frame.
    // Filas en paralelo, misma suma en el mismo orden por píxel.
    par_rows(scratch, bw, 0, bh, bw * bh, |_row0, rows| {
        let mut tmp = vec![0u32; bw];
        for row in rows.chunks_mut(bw) {
            tmp.copy_from_slice(row);
            for x in 0..bw {
                let (mut r, mut g, mut b) = (0.0f32, 0.0f32, 0.0f32);
                for (ki, kv) in kernel.iter().enumerate() {
                    let sx = (x as i32 + ki as i32 - kr).clamp(0, bw as i32 - 1) as usize;
                    let p = tmp[sx];
                    r += (p >> 16 & 255) as f32 * kv;
                    g += (p >> 8 & 255) as f32 * kv;
                    b += (p & 255) as f32 * kv;
                }
                row[x] = 0xff00_0000
                    | ((r + 0.5) as u32) << 16 | ((g + 0.5) as u32) << 8 | (b + 0.5) as u32;
            }
        }
        0
    });
    // Pase vertical y mezcla enmascarada sobre la superficie. Solo
    // distancia (sin normal) y filas en paralelo: mismos píxeles.
    let rim = (e.h * 0.16).clamp(10.0, 42.0);
    let g = geom(e);
    let scratch_ref: &[u32] = scratch;
    par_rows(surface, w, y0 as usize, y1 as usize, bw * bh, |row0, rows| {
    let mut touched = 0;
    for (ri, row) in rows.chunks_mut(w).enumerate() {
        let y = (row0 + ri) as i32 - y0;
        let Some((sx0, sx1)) = row_span(&g, (y0 + y) as f32 + 0.5, 0.0) else { continue };
        for x in (sx0 - x0).max(0) as usize..(sx1 - x0).min(bw as i32).max(0) as usize {
            let (px, py) = ((x0 + x as i32) as f32 + 0.5, (y0 + y) as f32 + 0.5);
            let d = sdf_d(&g, px, py);
            let cover = cover_of(d) * e.alpha.clamp(0.0, 1.0) * hole_factor(e, px, py);
            if cover <= 0.0 {
                continue;
            }
            let (mut r, mut g, mut b) = (0.0f32, 0.0f32, 0.0f32);
            for (ki, kv) in kernel.iter().enumerate() {
                let sy = (y as i32 + ki as i32 - kr).clamp(0, bh as i32 - 1) as usize;
                let p = scratch_ref[sy * bw + x];
                r += (p >> 16 & 255) as f32 * kv;
                g += (p >> 8 & 255) as f32 * kv;
                b += (p & 255) as f32 * kv;
            }
            let i = (x0 + x as i32) as usize;
            row[i] = blend(row[i], r, g, b, cover);
            // El RGB ya venía purificado de draw_element y queda BAJO el
            // gaussiano: el desenfoque lo suaviza integrado en el cristal.
            // Antes se repurificaba aquí con la misma fuerza que sin blur
            // y las franjas sobresalían nítidas sobre el cristal
            // suavizado (corrección de Raúl). Ahora solo un empujón muy
            // suave contra marrones, sin posterizar: el filo con blur se
            // ve desenfocado como el resto. Solo dentro de la forma.
            // En clean (dock/tiradores con gaussiano, orden de
            // Raúl 2026-12-29) no hay RGB que purificar: la
            // purificación empujaba el azul del fondo a azul
            // eléctrico y el verde intermedio a verde puro en
            // todo el filo, posterizado. Cristal limpio: el
            // gaussiano suaviza el color natural y ya.
            if d > -rim && d < 0.0 && !e.clean {
                let p = row[i];
                let (pr, pg, pb) = (p >> 16 & 255, p >> 8 & 255, p & 255);
                let chroma = pr.max(pg).max(pb) - pr.min(pg).min(pb);
                if chroma > 8 {
                    let k = 1.0 + 1.2 * ((chroma as f32 - 8.0) / 30.0).clamp(0.0, 1.0);
                    let purify = |c: u32| (128.0 + (c as f32 - 128.0) * k).clamp(0.0, 255.0) as u32;
                    let (mut r, mut g, mut b) = (purify(pr), purify(pg), purify(pb));
                    // Sin marrones sin endurecer: el gaussiano mezcla
                    // franjas vecinas y el canal intermedio a media
                    // tinta crea marrones/olivas. Se tira del canal
                    // intermedio hacia el mínimo (hue limpio) de forma
                    // proporcional: el degradado sigue suave, sin
                    // posterizar ni sobresalir del desenfoque.
                    let lo = r.min(g).min(b) as f32;
                    let pull = |c: u32| (lo + (c as f32 - lo) * 0.35 + 0.5) as u32;
                    if r >= g && g >= b {
                        g = pull(g);
                    } else if r >= b && b >= g {
                        b = pull(b);
                    } else if g >= r && r >= b {
                        r = pull(r);
                    } else if g >= b && b >= r {
                        b = pull(b);
                    } else if b >= r && r >= g {
                        r = pull(r);
                    } else {
                        g = pull(g);
                    }
                    row[i] = 0xff00_0000 | r << 16 | g << 8 | b;
                }
                if d > -2.0 {
                    row[i] = fade_chroma(row[i], fringe_fade(d));
                }
            } else if e.clean && d > -2.0 && d < 0.0 {
                row[i] = fade_chroma(row[i], fringe_fade(d));
            }
            touched += 1;
        }
    }
    touched
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn striped(w: usize, h: usize) -> Vec<u32> {
        // Franjas verticales blanco/negro: la refracción se mide.
        (0..w * h)
            .map(|i| if (i % w / 8) % 2 == 0 { 0xffff_ffff } else { 0xff00_0000 })
            .collect()
    }

    #[test]
    fn tiers_by_hardware() {
        assert_eq!(Quality::auto(512, 480 * 800), Quality::Fake);
        assert_eq!(Quality::auto(1024, 480 * 800), Quality::Reduced);
        assert_eq!(Quality::auto(4096, 720 * 1560), Quality::Full);
        assert_eq!(Quality::auto(8192, 1440 * 3200), Quality::Reduced);
    }

    #[test]
    fn no_shared_backdrop_buffer() {
        let (w, h) = (720, 1280);
        let bg = striped(w, h);
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![
            GlassElement::capsule(60.0, 200.0, 600.0, 240.0),
            GlassElement::capsule(60.0, 900.0, 180.0, 80.0),
            GlassElement::capsule(480.0, 900.0, 180.0, 80.0),
        ]);
        let s = c.render(&mut surface, &bg, w, h, 1);
        // Sin buffer de fondo compartido: la lente muestrea la
        // superficie; el backdrop reducido de antes no lo leía nadie.
        assert!(!s.backdrop_rebuilt);
        assert_eq!(s.buffer_bytes, 0);
    }

    #[test]
    fn unchanged_frame_is_skipped() {
        let (w, h) = (360, 640);
        let bg = striped(w, h);
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![GlassElement::capsule(40.0, 200.0, 280.0, 160.0)]);
        assert!(!c.render(&mut surface, &bg, w, h, 7).skipped);
        let again = c.render(&mut surface, &bg, w, h, 7);
        assert!(again.skipped && again.pixels_touched == 0 && !again.backdrop_rebuilt);
        // Mover el elemento redibuja el cristal.
        c.set_elements(vec![GlassElement::capsule(40.0, 220.0, 280.0, 160.0)]);
        let moved = c.render(&mut surface, &bg, w, h, 7);
        assert!(!moved.skipped && !moved.backdrop_rebuilt && moved.pixels_touched > 0);
    }

    #[test]
    fn edge_refracts_background() {
        let (w, h) = (400, 400);
        let bg = striped(w, h);
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        c.render(&mut surface, &bg, w, h, 1);
        // En el borde izquierdo el fondo muestreado viene desplazado:
        // el píxel ya no es la franja que había debajo sin cristal.
        let edge_px = surface[200 * w + 54];
        let under = bg[200 * w + 54];
        assert_ne!(edge_px & 0x00ff_ffff, under & 0x00ff_ffff);
        // El centro conserva estructura del fondo (no es un velo plano).
        let centre: Vec<u32> = (150..250).map(|x| surface[200 * w + x] >> 16 & 255).collect();
        let (min, max) = (*centre.iter().min().unwrap(), *centre.iter().max().unwrap());
        assert!(max - min > 60, "centro plano: {min}..{max}");
    }

    #[test]
    fn edge_distortion_is_sharp_not_blurred() {
        // Franjas de 4 px: si el borde difuminara, el contraste caería;
        // con distorsión limpia las franjas refractadas siguen duras.
        let (w, h) = (400, 400);
        let bg: Vec<u32> = (0..w * h)
            .map(|i| if (i % w / 4) % 2 == 0 { 0xffff_ffff } else { 0xff00_0000 })
            .collect();
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        c.render(&mut surface, &bg, w, h, 1);
        // Banda del borde izquierdo (x 52..86), fila central.
        let band: Vec<u32> = (52..86).map(|x| surface[200 * w + x] >> 16 & 255).collect();
        let (min, max) = (*band.iter().min().unwrap(), *band.iter().max().unwrap());
        assert!(max - min > 170, "borde difuminado: contraste {min}..{max}");
    }

    #[test]
    fn edge_has_rgb_dispersion_centre_does_not() {
        // Fondo gris a franjas: cualquier separación R-B viene de la
        // dispersión, no del fondo. En el filo debe verse; en el centro, no.
        let (w, h) = (400, 400);
        let bg = striped(w, h);
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        c.render(&mut surface, &bg, w, h, 1);
        let sep = |x: usize| {
            let p = surface[200 * w + x];
            ((p >> 16 & 255) as i32 - (p & 255) as i32).abs()
        };
        let edge_max = (52..86).map(sep).max().unwrap();
        let centre_max = (150..250).map(sep).max().unwrap();
        // Ligera a propósito (pedido de Raúl): separación pequeña pero real.
        assert!(edge_max > 20, "sin dispersión en el filo: máx {edge_max}");
        assert!(centre_max < 10, "dispersión en el centro: máx {centre_max}");
    }

    #[test]
    fn interior_magnifies_like_a_loupe() {
        // Línea oscura horizontal a 40 px bajo el centro: con lupa
        // M=1,30 debe verse a ~52 px bajo el centro, no a 40.
        let (w, h) = (400, 400);
        let mut bg = vec![0xffff_ffff; w * h];
        for y in 239..241 {
            for x in 0..w {
                bg[y * w + x] = 0xff00_0000;
            }
        }
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        c.render(&mut surface, &bg, w, h, 1);
        // Centro de la gota: (200, 200). Fila más oscura en x=200.
        let darkest = (225..265)
            .min_by_key(|&y| surface[y * w + 200] >> 16 & 255)
            .unwrap();
        assert!((251..=253).contains(&darkest),
            "sin lupa: línea en y={darkest}, esperaba ~252");
        // Y donde estaría sin lupa (y=240) ya no está la línea.
        assert!(surface[240 * w + 200] >> 16 & 255 > 150);
    }

    #[test]
    fn edge_rgb_fringes_are_pure_no_browns() {
        // Pedido v4 de Raúl: solo RGB, sin marrones ni mezclas. En la
        // banda del filo, los píxeles con color deben tener cada canal
        // cerca de un extremo (puro), no valores medios mezclados.
        let (w, h) = (400, 400);
        let bg = striped(w, h);
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        c.render(&mut surface, &bg, w, h, 1);
        let (mut colored, mut pure) = (0u32, 0u32);
        for y in 120..280 {
            for x in 50..92 {
                let p = surface[y * w + x];
                let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
                if r.max(g).max(b) - r.min(g).min(b) > 60 {
                    colored += 1;
                    if [r, g, b].iter().all(|&c| c < 45 || c > 210) {
                        pure += 1;
                    }
                }
            }
        }
        assert!(colored > 50, "apenas hay franjas RGB: {colored}");
        assert!(pure * 100 / colored.max(1) >= 85,
            "franjas sucias/marrones: {pure}/{colored} puras");
    }

    #[test]
    fn fake_quality_allocates_no_backdrop() {
        let (w, h) = (480, 800);
        let bg = striped(w, h);
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Fake);
        c.set_elements(vec![GlassElement::capsule(40.0, 300.0, 400.0, 180.0)]);
        let s = c.render(&mut surface, &bg, w, h, 1);
        assert_eq!(s.buffer_bytes, 0);
        assert!(!s.backdrop_rebuilt);
        assert!(s.pixels_touched > 0);
    }

    #[test]
    fn render_in_place_matches_render() {
        // El compositor de la VM compone sobre la superficie ya dibujada
        // por la app: debe dar el mismo cristal que render con fondo
        // separado y copiar solo la caja exacta del elemento.
        let (w, h) = (720, 1280);
        let bg = striped(w, h);
        let el = GlassElement::capsule(70.0, 470.0, 580.0, 300.0);
        let mut a = bg.clone();
        let mut ca = GlassContainer::new(Quality::Full);
        ca.set_elements(vec![el]);
        ca.render(&mut a, &bg, w, h, 1);
        let mut b = bg.clone();
        let mut cb = GlassContainer::new(Quality::Full);
        cb.set_elements(vec![el]);
        let s1 = cb.render_in_place(&mut b, w, h, 1);
        assert_eq!(a, b, "in_place difiere de render");
        assert!(!s1.backdrop_rebuilt && s1.pixels_touched > 0);
        // Snapshot = caja exacta del elemento, no la pantalla entera.
        assert_eq!(s1.scratch_bytes, 580 * 300 * 4);
        assert!(s1.scratch_bytes < w * h * 4 / 3);
        // Superficie fresca, misma generación: repinta el cristal.
        let mut b2 = bg.clone();
        let s2 = cb.render_in_place(&mut b2, w, h, 1);
        assert!(!s2.skipped && !s2.backdrop_rebuilt);
        assert_eq!(b, b2);
        // Sin elementos no toca nada.
        cb.set_elements(vec![]);
        let s3 = cb.render_in_place(&mut b2, w, h, 2);
        assert_eq!(s3.pixels_touched, 0);
    }

    #[test]
    fn specular_brightens_top_rim() {
        let (w, h) = (400, 400);
        let bg = vec![0xff80_8080; w * h];
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        c.render(&mut surface, &bg, w, h, 1);
        let top = surface[101 * w + 200] >> 16 & 255;
        let bottom = surface[299 * w + 200] >> 16 & 255;
        // Sin borde gris (orden de Raúl): arriba brilla el filo y
        // abajo ya no se oscurece a gris contra el fondo.
        assert!(top > bottom + 15, "arriba {top}, abajo {bottom}");
        assert!(bottom >= 120, "borde inferior gris: {bottom}");
    }

    #[test]
    fn no_grey_border_around_glass() {
        // Corrección de Raúl (2026-12-28): «¿y el borde gris en
        // todo lo demás?». Sobre fondo de color saturado, fuera de
        // la forma no se toca ni un píxel (sin halo de sombra) y el
        // filo conserva el croma del fondo: nada de banda gris
        // desaturada ni contorno oscuro dibujado.
        let (w, h) = (400, 400);
        let bg = vec![0xff6b_3a4a; w * h]; // granate de la llamada
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        c.render(&mut surface, &bg, w, h, 1);
        // Fuera de la forma, intacto en todo el contorno.
        for &(x, y) in &[(45usize, 200usize), (355, 200), (200, 95), (200, 305),
                         (60, 110), (340, 290)] {
            assert_eq!(surface[y * w + x], bg[y * w + x],
                "halo fuera de la forma en ({x},{y})");
        }
        // Filo interior (2-5 px dentro): croma parecido al del
        // fondo, no gris. Fondo: croma 0x6b-0x3a = 49.
        let chroma = |p: u32| {
            let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
            r.max(g).max(b) - r.min(g).min(b)
        };
        for &(x, y) in &[(53usize, 200usize), (347, 200), (200, 103), (200, 297)] {
            let ch = chroma(surface[y * w + x]);
            assert!(ch >= 30, "filo gris en ({x},{y}): croma {ch}");
        }
    }

    #[test]
    fn light_gaussian_blur_over_glass_keeps_the_glass() {
        // Pedido de Raúl: mismo botón glass con desenfoque gaussiano
        // ligero por encima, sin perder el glass. Franjas de 4 px: con
        // blur el contraste interior baja (suaviza) pero la estructura
        // de la lente sigue visible (no es un velo plano).
        let (w, h) = (400, 400);
        let bg: Vec<u32> = (0..w * h)
            .map(|i| if (i % w / 4) % 2 == 0 { 0xffff_ffff } else { 0xff00_0000 })
            .collect();
        let contrast = |surface: &[u32]| {
            let row: Vec<u32> = (150..250).map(|x| surface[200 * w + x] >> 16 & 255).collect();
            row.iter().max().unwrap() - row.iter().min().unwrap()
        };
        let mut plain = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        c.render(&mut plain, &bg, w, h, 1);
        let mut blurred = bg.clone();
        let mut el = GlassElement::capsule(50.0, 100.0, 300.0, 200.0);
        el.blur = 6.0;
        c.set_elements(vec![el]);
        c.render(&mut blurred, &bg, w, h, 2);
        assert!(contrast(&blurred) < contrast(&plain),
            "el blur no suaviza: {} vs {}", contrast(&blurred), contrast(&plain));
        assert!(contrast(&blurred) > 30,
            "el blur se comió el glass: contraste {}", contrast(&blurred));
        // Fuera del elemento no se mancha nada.
        assert_eq!(blurred[50 * w + 200], bg[50 * w + 200]);
        // blur=0 es el aspecto aprobado, píxel a píxel.
        let mut again = bg.clone();
        c.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        c.render(&mut again, &bg, w, h, 3);
        assert_eq!(again, plain);
        // En Fake el blur se ignora: cero buffers, mismo cristal falso.
        let mut fake_blur = bg.clone();
        let mut cf = GlassContainer::new(Quality::Fake);
        cf.set_elements(vec![el]);
        cf.render(&mut fake_blur, &bg, w, h, 1);
        let mut fake_plain = bg.clone();
        cf.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        cf.render(&mut fake_plain, &bg, w, h, 2);
        assert_eq!(fake_blur, fake_plain);
    }

    #[test]
    fn edge_finish_has_no_speckles_on_the_contour() {
        // Corrección de Raúl: borde bugueado, sin buen acabado. Las
        // franjas RGB deben vivir dentro del filo y apagarse junto al
        // contorno, no como motas saturadas sueltas sobre la línea.
        let (w, h) = (400, 400);
        let bg = striped(w, h);
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![GlassElement::capsule(50.0, 100.0, 300.0, 200.0)]);
        c.render(&mut surface, &bg, w, h, 1);
        let chroma = |x: usize, y: usize| {
            let p = surface[y * w + x];
            let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
            r.max(g).max(b) - r.min(g).min(b)
        };
        // Contorno izquierdo (x=50..52) y superior (y=100..102): sin motas.
        let contour = (120..280).map(|y| chroma(50, y)).max().unwrap();
        let top = (80..320).map(|x| chroma(x, 100)).max().unwrap();
        assert!(contour < 90, "motas RGB en el contorno izquierdo: {contour}");
        assert!(top < 90, "motas RGB en el contorno superior: {top}");
        // Y dentro del filo la dispersión sigue existiendo.
        let inside = (120..280).map(|y| (54..86).map(|x| chroma(x, y)).max().unwrap()).max().unwrap();
        assert!(inside > 90, "se perdió el RGB del filo: {inside}");
    }

    #[test]
    fn blurred_rim_rgb_is_soft_not_sticking_out() {
        // Corrección de Raúl: en el botón con desenfoque la separación
        // RGB sobresalía sobre el gaussiano, nítida, y quedaba mal. La
        // repurificación tras el blur la dejaba dura. Ahora el RGB del
        // filo con blur debe medirse más suave que en el botón normal
        // (menos píxeles saturados puros), seguir presente y sin
        // marrones. El botón normal no cambia: RGB puro nítido.
        let (w, h) = (400, 400);
        let bg = striped(w, h);
        let render = |blur: f32| {
            let mut surface = bg.clone();
            let mut el = GlassElement::capsule(50.0, 150.0, 300.0, 92.0);
            el.blur = blur;
            el.interactive = true;
            let mut c = GlassContainer::new(Quality::Full);
            c.set_elements(vec![el]);
            c.render(&mut surface, &bg, w, h, 1);
            (surface, el)
        };
        let metrics = |surface: &[u32], e: &GlassElement| {
            let rim = (e.h * 0.16).clamp(10.0, 42.0);
            let (mut saturated, mut colored, mut brown) = (0usize, 0usize, 0usize);
            for y in 0..h {
                for x in 0..w {
                    let (d, _, _) = sdf(e, x as f32 + 0.5, y as f32 + 0.5);
                    if d <= -rim || d >= -2.0 {
                        continue;
                    }
                    let p = surface[y * w + x];
                    let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
                    let chroma = r.max(g).max(b) - r.min(g).min(b);
                    if chroma > 60 {
                        colored += 1;
                    }
                    if chroma > 180 {
                        saturated += 1;
                    }
                    // Marrón: rojo medio dominante, verde intermedio,
                    // azul bajo (mezcla sucia de canales a media tinta).
                    if (60..210).contains(&r) && r > g + 25 && g > b + 15 {
                        brown += 1;
                    }
                }
            }
            (saturated, colored, brown)
        };
        let (plain, el) = render(0.0);
        let (blurred, _) = render(4.0);
        let (sat_p, col_p, brown_p) = metrics(&plain, &el);
        let (sat_b, col_b, brown_b) = metrics(&blurred, &el);
        assert!(sat_p > 0 && col_p > 0, "sin RGB en el botón normal: {sat_p}/{col_p}");
        assert!(col_b > 0, "el blur se comió el RGB del filo");
        assert!(sat_b * 2 < sat_p,
            "RGB con blur sigue duro: saturados {sat_b} vs normal {sat_p}");
        assert!(brown_b <= brown_p + 20,
            "marrones con blur: {brown_b} vs normal {brown_p}");
    }

    #[test]
    fn clean_blur_rim_is_not_posterized() {
        // Dock y tiradores de bloqueo con gaussiano (orden de
        // Raúl 2026-12-29): clean + blur sobre fondo azul de
        // pantalla. La purificación RGB del pase de blur
        // posterizaba el filo a azul eléctrico con motas de
        // verde puro; en clean no hay RGB que purificar.
        let (w, h) = (720, 480);
        let bg: Vec<u32> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let r = 20 + (x * 40 / w) as u32;
                let g = 80 + (y * 60 / h) as u32;
                let b = 170 + (x * 50 / w) as u32;
                0xff00_0000 | r << 16 | g << 8 | b
            })
            .collect();
        let mut el = GlassElement::capsule(60.0, 160.0, 600.0, 160.0);
        el.radius = 56.0;
        el.clean = true;
        el.interactive = true;
        el.blur = 6.0;
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![el]);
        c.render_in_place(&mut surface, w, h, 1);
        let (mut max_chroma, mut pure_green) = (0u32, 0usize);
        for y in 0..h {
            for x in 0..w {
                let (d, _, _) = sdf(&el, x as f32 + 0.5, y as f32 + 0.5);
                if d >= 0.0 {
                    // Fuera de la forma: intacto, nada se sale.
                    assert_eq!(surface[y * w + x], bg[y * w + x]);
                    continue;
                }
                let p = surface[y * w + x];
                let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
                max_chroma = max_chroma.max(r.max(g).max(b) - r.min(g).min(b));
                if g > 180 && r < 80 && b < 120 {
                    pure_green += 1;
                }
            }
        }
        assert!(max_chroma <= 175, "filo clean+blur posterizado: croma {max_chroma}");
        assert_eq!(pure_green, 0, "motas de verde puro en el filo clean+blur");
    }

    #[test]
    fn nothing_white_leaks_outside_the_shape() {
        // Corrección de Raúl: «no se debe salir nada por fuera, se sale
        // algo blanco». Botón normal y mismo botón con gaussiano sobre
        // fondo oscuro: fuera de la forma ningún píxel puede aclararse
        // (solo la sombra oscura declarada, que oscurece o tiñe apenas).
        let (w, h) = (720, 480);
        let bg = vec![0xff20_2020u32; w * h];
        let mut surface = bg.clone();
        let plain = GlassElement::capsule(44.0, 100.0, 300.0, 92.0);
        let mut blurred = GlassElement::capsule(376.0, 100.0, 300.0, 92.0);
        blurred.blur = 4.0;
        blurred.interactive = true;
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![plain, blurred]);
        c.render(&mut surface, &bg, w, h, 1);
        let lum = |p: u32| {
            0.299 * (p >> 16 & 255) as f32 + 0.587 * (p >> 8 & 255) as f32
                + 0.114 * (p & 255) as f32
        };
        for e in [plain, blurred] {
            for y in 40..260 {
                for x in 0..w {
                    let (d, _, _) = sdf(&e, x as f32 + 0.5, y as f32 + 0.5);
                    let (d2, _, _) = sdf(
                        if e.x == plain.x { &blurred } else { &plain },
                        x as f32 + 0.5, y as f32 + 0.5);
                    if d <= 0.0 || d2 <= 0.0 {
                        continue; // dentro de algún botón: ahí sí hay cristal
                    }
                    let p = surface[y * w + x];
                    // Sin blanco nuevo fuera: como mucho la sombra
                    // oscura (tiñe hacia 20,24,34 con alfa <= 0,11).
                    assert!(lum(p) <= lum(bg[y * w + x]) + 2.0,
                        "blanco fuera de la forma en ({x},{y}) d={d:.1}: {p:08x}");
                    assert!((p >> 16 & 255) < 80 && (p >> 8 & 255) < 80 && (p & 255) < 80,
                        "halo claro fuera en ({x},{y}): {p:08x}");
                }
            }
        }
        // Y el cristal sigue dentro: el interior se aclara de verdad.
        assert!(lum(surface[146 * w + 194]) > lum(bg[146 * w + 194]) + 10.0);
        assert!(lum(surface[146 * w + 526]) > lum(bg[146 * w + 526]) + 10.0);
    }
    #[test]
    fn optimized_output_is_pixel_identical() {
        // Optimización 2026-12-28 («sin cambiar absolutamente nada»):
        // hashes FNV-1a de la superficie completa sobre este mismo fondo.
        // Referencias regeneradas el 2026-12-28 al suavizar los bordes
        // por orden de Raúl («demasiado exagerados, no aumentar el
        // color tanto») y otra vez el mismo día al quitar el borde
        // gris («¿y el borde gris en todo lo demás?»): sin sombra
        // exterior, sin sombra interior del rim y sin desaturar el
        // filo. La identidad anterior dejó de valer por esos
        // cambios pedidos. Si un cambio futuro mueve un píxel sin
        // pedirlo, este test lo caza.
        let (w, h) = (720, 1280);
        let bg: Vec<u32> = (0..w * h).map(|i| {
            let (x, y) = (i % w, i / w);
            let v = ((x / 3 + y / 11) % 7) as u32;
            if (x % 17 < 9) && (y % 23 < 13) && v < 4 { 0xff18_1820 }
            else { 0xfff2_f0e8u32.wrapping_sub(v * 0x0004_0404) }
        }).collect();
        let hash = |s: &[u32]| {
            let mut k = 0xcbf29ce484222325u64;
            for &p in s { k ^= p as u64; k = k.wrapping_mul(0x100000001b3); }
            k
        };
        let pill = GlassElement::capsule(200.0, 596.0, 320.0, 88.0);
        let mut pill_i = pill; pill_i.interactive = true;
        let mut pill_blur = pill_i; pill_blur.blur = 4.0;
        let cases: [(Quality, Vec<GlassElement>, u64); 5] = [
            (Quality::Full, vec![pill_i], 0x937d_9eb9_a0d2_e695),
            (Quality::Full, vec![pill_blur], 0x7584_47e3_c943_a25c),
            (Quality::Full, vec![GlassElement::capsule(70.0, 490.0, 580.0, 300.0)],
                0xad4a_6900_78e1_fe78),
            (Quality::Reduced, vec![pill_i], 0xf825_3216_355f_c01d),
            (Quality::Fake, vec![pill_blur], 0x761f_06f2_18c8_1d99),
        ];
        for (q, els, expected) in cases {
            let mut surface = bg.clone();
            let mut c = GlassContainer::new(q);
            c.set_elements(els);
            c.render(&mut surface, &bg, w, h, 1);
            assert_eq!(hash(&surface), expected, "salida distinta en {q:?}");
        }
    }

    #[test]
    fn holes_keep_content_crisp_and_alpha_fades() {
        // Dock: el icono va SOBRE el cristal. Dentro del hueco el
        // píxel queda intacto (sin lupa); fuera hay cristal. Con
        // alpha=0 no se toca nada, ni la sombra.
        let (w, h) = (720, 400);
        let bg = striped(w, h);
        let mut dock = GlassElement::capsule(16.0, 100.0, 688.0, 160.0);
        dock.radius = 56.0;
        dock.holes[0] = (108.0, 180.0, 56.0);
        dock.holes_n = 1;
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![dock]);
        c.render(&mut surface, &bg, w, h, 1);
        // Centro del hueco y un punto interior: intactos.
        assert_eq!(surface[180 * w + 108], bg[180 * w + 108]);
        assert_eq!(surface[180 * w + 140], bg[180 * w + 140]);
        // Centro del dock, fuera del hueco: cristal (difiere del fondo).
        assert_ne!(surface[180 * w + 360], bg[180 * w + 360]);
        // alpha=0: superficie entera intacta.
        let mut gone = dock;
        gone.alpha = 0.0;
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![gone]);
        c.render(&mut surface, &bg, w, h, 1);
        assert_eq!(surface, bg);
    }

    #[test]
    fn dock_glass_is_clean_inside_and_corners_have_no_lines() {
        // Corrección de Raúl: nada dentro del rectángulo del dock ni
        // líneas en las esquinas. Sobre fondo azul oscuro uniforme con
        // placa blanca de icono en el hueco: sin rectángulo interior
        // claro (salto de luminancia en d=-rim), sin banda oscura del
        // rim y sin píxeles cian saturados en las esquinas.
        let (w, h) = (720, 400);
        let mut bg = vec![0xff0a_4d7a; w * h];
        for y in 124..236 {
            for x in 52..164 {
                let (dx, dy) = (x as f32 - 108.0, y as f32 - 180.0);
                if dx * dx + dy * dy < 56.0 * 56.0 {
                    bg[y * w + x] = 0xffff_ffff;
                }
            }
        }
        let mut dock = GlassElement::capsule(16.0, 100.0, 688.0, 160.0);
        dock.radius = 56.0;
        dock.interactive = true;
        dock.holes[0] = (108.0, 180.0, 56.0);
        dock.holes_n = 1;
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![dock]);
        c.render(&mut surface, &bg, w, h, 1);
        let lum = |p: u32| 0.299 * (p >> 16 & 255) as f32
            + 0.587 * (p >> 8 & 255) as f32 + 0.114 * (p & 255) as f32;
        // Columna central: interior (y=180) contra rim inferior
        // (y=248, d≈-12) y contra justo dentro del borde interior
        // (y=232, d≈-28): sin salto de rectángulo ni banda oscura.
        let inside = lum(surface[180 * w + 360]);
        for y in [232usize, 240, 248] {
            let v = lum(surface[y * w + 360]);
            assert!((v - inside).abs() < 14.0,
                "salto interior/rim en y={y}: {v} contra {inside}");
        }
        // Esquinas: ningún píxel cian/verde saturado (la línea
        // diagonal salía cian sobre el azul).
        for y in 100..260 {
            for x in 16..220 {
                let p = surface[y * w + x];
                let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
                assert!(!(g > 170 && b > 170 && r < 120),
                    "línea cian en esquina ({x},{y}): {p:08x}");
                // Ni líneas blancas diagonales fuera de la placa.
                let hd = ((x as f32 - 108.0).powi(2)
                    + (y as f32 - 180.0).powi(2)).sqrt();
                if hd > 58.0 {
                    assert!(lum(p) < 190.0,
                        "línea blanca en esquina ({x},{y}): {p:08x}");
                }
            }
        }
    }

    #[test]
    fn clean_lens_does_not_fold_over_itself() {
        // Fotos M11 v98: franjas repetidas en el rim del dock y
        // picos oscuros en el tirador. Causa: refract 0,85xrim con
        // perfil edge^2 da derivada de muestreo 1,7+mag_k > 1: la
        // lente se pliega y repite el fondo. Sobre un degradado
        // vertical monotono, la columna central del dock debe
        // seguir monotona (sin repeticiones) de arriba abajo.
        let (w, h) = (720, 400);
        let mut grad = vec![0u32; w * h];
        for y in 0..h { let v = (y * 255 / h) as u32;
            for x in 0..w { grad[y * w + x] = 0xff00_0000 | v << 16 | v << 8 | v; } }
        let mut dock = GlassElement::capsule(16.0, 100.0, 688.0, 160.0);
        dock.radius = 56.0;
        dock.clean = true;
        dock.holes[0] = (108.0, 180.0, 56.0);
        dock.holes_n = 1;
        let mut surface = grad.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![dock]);
        c.render(&mut surface, &grad, w, h, 1);
        let lum = |p: u32| (p >> 16 & 255) as i32;
        // Desde bajo el filo especular superior (que aclara y luego
        // decae): ahi la lente ya manda sola.
        let mut prev = lum(surface[112 * w + 360]);
        for y in 113..256 {
            let v = lum(surface[y * w + 360]);
            assert!(v >= prev - 2,
                "lente plegada en y={y}: {prev} -> {v} (fondo monotono)");
            prev = v;
        }
    }

    #[test]
    fn full_strip_is_cylindrical_no_horizontal_shift() {
        // Slider de bloqueo entero (Raul 2026-12-28): franja de lado
        // a lado con forma completa sin pildora. La lupa es solo
        // vertical: una linea vertical del fondo no se desplaza en
        // horizontal (el icono del tirador no sale fantasma) y una
        // horizontal si se amplia en vertical como en el dock.
        let (w, h) = (720, 400);
        let mut bg = vec![0xfff2_f2f2; w * h];
        for y in 0..h { bg[y * w + 100] = 0xff10_1010; }
        for x in 0..w { bg[220 * w + x] = 0xff10_1010; }
        let mut strip = GlassElement::capsule(-80.0, 100.0, 880.0, 160.0);
        strip.radius = 2.0;
        strip.clean = true;
        strip.interactive = true;
        strip.strip = true;
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![strip]);
        c.render(&mut surface, &bg, w, h, 1);
        let lum = |p: u32| (p >> 16 & 255) + (p >> 8 & 255) + (p & 255);
        let darkest_x = (40..300).min_by_key(|&x| lum(surface[180 * w + x])).unwrap();
        assert!((98..=102).contains(&darkest_x),
            "franja desplaza en horizontal: linea en x={darkest_x}, esperaba 100");
        let darkest_y = (190..255).min_by_key(|&y| lum(surface[y * w + 360])).unwrap();
        assert!((228..=236).contains(&darkest_y),
            "franja sin lupa vertical: linea en y={darkest_y}, esperaba ~232");
        // Forma completa: cristal hasta los bordes de pantalla, sin
        // esquinas de pildora; fuera de la franja no se toca nada.
        assert_ne!(surface[180 * w], bg[180 * w]);
        assert_ne!(surface[180 * w + 719], bg[180 * w + 719]);
        assert_eq!(surface[90 * w + 360], bg[90 * w + 360]);
        assert_eq!(surface[270 * w + 360], bg[270 * w + 360]);
    }

    #[test]
    fn dock_loupe_is_visible_like_the_demo() {
        // Corrección de Raúl: en el dock no se notaba la lupa, no era
        // el mismo efecto de la demo aprobada. Lupa del dock M=1,30
        // (la de la gota; con 1,45 y refract 0,85xrim la lente se
        // plegaba sobre si misma y salian franjas/picos, fotos M11
        // v98): línea oscura a 40 px bajo el centro debe verse a
        // ~52 px, lejos del hueco del icono, con clean=1.
        let (w, h) = (720, 400);
        let mut bg = vec![0xfff2_f2f2; w * h];
        for x in 0..w { bg[220 * w + x] = 0xff10_1010; }
        // Placa blanca del icono dentro del hueco.
        for y in 124..236 { for x in 52..164 {
            let (dx, dy) = (x as f32 - 108.0, y as f32 - 180.0);
            if dx * dx + dy * dy < 56.0 * 56.0 { bg[y * w + x] = 0xffff_ffff; }
        } }
        let mut dock = GlassElement::capsule(16.0, 100.0, 688.0, 160.0);
        dock.radius = 56.0;
        dock.clean = true;
        dock.interactive = true;
        dock.holes[0] = (108.0, 180.0, 56.0);
        dock.holes_n = 1;
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![dock]);
        c.render(&mut surface, &bg, w, h, 1);
        let lum = |p: u32| (p >> 16 & 255) + (p >> 8 & 255) + (p & 255);
        let darkest = (190..255).min_by_key(|&y| lum(surface[y * w + 360])).unwrap();
        assert!((228..=236).contains(&darkest),
            "lupa del dock: línea en y={darkest}, esperaba ~232 (M=1,30)");
        // Y el doblez del rim superior muestrea hacia dentro: sobre
        // degradado vertical el borde superior se oscurece como la
        // gota, no queda plano.
        let mut grad = vec![0u32; w * h];
        for y in 0..h { let v = 240 - (y * 160 / h) as u32;
            for x in 0..w { grad[y * w + x] = 0xff00_0000 | v << 16 | v << 8 | v; } }
        let mut surface = grad.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![dock]);
        c.render(&mut surface, &grad, w, h, 1);
        let top = lum(surface[106 * w + 360]) as i32;
        let flat = lum(grad[106 * w + 360]) as i32;
        assert!(flat - top > 30,
            "rim del dock plano: borde {top} contra fondo {flat}");
    }

    #[test]
    fn dock_icon_has_no_glass_ring_around_it() {
        // Corrección de Raúl: en el dock el efecto rodeaba al icono
        // (arcos concéntricos sobre el fondo nuevo con detalle). Con
        // el fondo continuo bajo el hueco, el cristal fuera del
        // icono debe ser el mismo que sin icono: sin cerco.
        let (w, h) = (720, 400);
        // Fondo suave con detalle, tipo agua.
        let mut bg = vec![0u32; w * h];
        for y in 0..h { for x in 0..w {
            let v = 120.0 + 60.0 * ((x as f32 / 47.0).sin() + (y as f32 / 31.0).cos()) / 2.0;
            bg[y * w + x] = 0xff00_0000 | (v * 0.4) as u32 * 65536
                | (v * 0.8) as u32 * 256 | v as u32;
        } }
        let mut with_plate = bg.clone();
        for y in 124..236 { for x in 52..164 {
            let (dx, dy) = (x as f32 - 108.0, y as f32 - 180.0);
            if dx * dx + dy * dy < 56.0 * 56.0 { with_plate[y * w + x] = 0xffff_ffff; }
        } }
        let mut dock = GlassElement::capsule(16.0, 100.0, 688.0, 160.0);
        dock.radius = 56.0;
        dock.clean = true;
        dock.interactive = true;
        dock.holes[0] = (108.0, 180.0, 56.0);
        dock.holes_n = 1;
        let mut surface = with_plate.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![dock]);
        c.render(&mut surface, &with_plate, w, h, 1);
        // Referencia: mismo dock sin icono ni hueco sobre el fondo.
        let mut plain = dock;
        plain.holes_n = 0;
        let mut reference = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![plain]);
        c.render(&mut reference, &bg, w, h, 1);
        // Icono intacto en su centro.
        assert_eq!(surface[180 * w + 108], 0xffff_ffff);
        // Anillo alrededor del icono: cristal continuo, sin cerco.
        let (mut sum, mut n, mut max) = (0u64, 0u64, 0i32);
        for y in 100..260 { for x in 16..260 {
            let hd = ((x as f32 - 108.0).powi(2) + (y as f32 - 180.0).powi(2)).sqrt();
            if !(59.0..=86.0).contains(&hd) { continue; }
            let (a, b) = (surface[y * w + x], reference[y * w + x]);
            for sh in [16, 8, 0] {
                let d = ((a >> sh & 255) as i32 - (b >> sh & 255) as i32).abs();
                sum += d as u64; n += 1; max = max.max(d);
            }
        } }
        assert!(sum / n.max(1) < 10 && max < 48,
            "cerco alrededor del icono: media {} max {max}", sum / n.max(1));
    }

    #[test]
    fn shade_fully_open_has_no_black_strip() {
        // Raúl, 2026-12-29: sin barra de navegación la cortina llega al
        // borde, y sobre un fondo azul oscuro salía una franja negra.
        let (w, h) = (320usize, 640usize);
        let mut px = vec![0xff06_4a7a_u32; w * h];
        let mut el = GlassElement::capsule(0.0, 0.0, w as f32, h as f32);
        el.radius = 0.0;
        el.blur = 6.0;
        el.tint = 0x8c0f_1013;
        el.panel = true;
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![el]);
        c.render_in_place(&mut px, w, h, 0);
        let blue = |y: usize| px[y * w + w / 2] & 255;
        assert!(blue(h - 20).abs_diff(blue(h / 2)) < 12, "{} {}", blue(h - 20), blue(h / 2));

        // A media bajada tampoco hay línea oscura en el borde redondeado.
        let mut px = vec![0xff06_4a7a_u32; w * h];
        el.y = -56.0;
        el.h = 456.0;
        el.radius = 56.0;
        el.tint = 0x00ff_ffff;
        c.set_elements(vec![el]);
        c.render_in_place(&mut px, w, h, 0);
        for y in 300..400 {
            let b = px[y * w + w / 2] & 255;
            assert!((0x70..0xa0).contains(&b), "fila {y}: azul {b}");
        }
    }

    #[test]
    fn shade_panel_blurred_rounded_bottom_contained() {
        // Cortina (orden de Raúl): variante con desenfoque y borde
        // inferior redondeado. Panel a ras de pantalla, arriba fuera
        // de la superficie: solo se redondea abajo.
        let (w, h) = (720, 800);
        // Fondo a franjas finas: el gaussiano debe suavizarlo y el
        // tinte oscuro dejar el contenido claro legible encima.
        let bg: Vec<u32> = (0..w * h)
            .map(|i| if (i % w / 4) % 2 == 0 { 0xffff_ffff } else { 0xff10_1010 })
            .collect();
        let mut el = GlassElement::capsule(0.0, -56.0, w as f32, 656.0);
        el.radius = 56.0;
        el.blur = 6.0;
        el.tint = 0x8c0f_1013;
        el.panel = true;
        let mut surface = bg.clone();
        let mut c = GlassContainer::new(Quality::Full);
        c.set_elements(vec![el]);
        let stats = c.render_in_place(&mut surface, w, h, 1);
        // Snapshot solo franja inferior + buffers reducidos del blur:
        // muy por debajo de copiar la pantalla entera.
        assert!(stats.scratch_bytes < 1_200_000,
            "snapshot del panel enorme: {}", stats.scratch_bytes);
        // Interior suavizado y oscurecido: contraste de franjas bajo
        // y luminancia media apta para texto claro encima.
        let row: Vec<u32> = (100..620).map(|x| surface[300 * w + x] >> 16 & 255).collect();
        let contrast = row.iter().max().unwrap() - row.iter().min().unwrap();
        assert!(contrast < 90, "sin desenfoque en la cortina: contraste {contrast}");
        let mean = row.iter().sum::<u32>() / row.len() as u32;
        assert!(mean < 120, "panel demasiado claro para texto claro: {mean}");
        // Esquinas inferiores redondeadas: fuera de la forma el fondo
        // queda intacto (nada blanco ni cristal saliéndose) y justo
        // dentro del arco sí hay cristal.
        assert_eq!(surface[599 * w + 2], bg[599 * w + 2]);
        assert_eq!(surface[599 * w + (w - 3)], bg[599 * w + (w - 3)]);
        assert_ne!(surface[590 * w + 360], bg[590 * w + 360]);
        // Debajo del panel no se toca nada.
        assert_eq!(surface[700 * w + 360], bg[700 * w + 360]);
        // Lupa del panel visible pero acotada (orden de Raúl: más
        // distorsión, desenfoque igual): una línea del fondo sobre
        // el centro se ve ampliada —más lejos del centro— pero el
        // desplazamiento satura, no es la lupa lineal de la gota.
        let mut bg2 = vec![0xfff0_f0f0; w * h];
        for x in 0..w { bg2[200 * w + x] = 0xff00_0000; }
        for y in 0..h { bg2[y * w + 200] = 0xff00_0000; }
        let mut surface2 = bg2.clone();
        let mut c2 = GlassContainer::new(Quality::Full);
        c2.set_elements(vec![el]);
        c2.render_in_place(&mut surface2, w, h, 1);
        let darkest = (150..260)
            .min_by_key(|&y| surface2[y * w + 360] >> 16 & 255)
            .unwrap();
        assert!((180..=194).contains(&darkest),
            "lupa del panel no visible o desbocada: línea en y={darkest} (fondo en 200)");
        let darkest_x = (120..280)
            .min_by_key(|&x| surface2[300 * w + x] >> 16 & 255)
            .unwrap();
        assert!((155..=190).contains(&darkest_x),
            "lupa lateral del panel no visible o desbocada: línea en x={darkest_x} (fondo en 200)");
        // Abajo del todo (orden de Raúl: «Cuando llegue la cortina
        // abajo se quite el borde redondo y si lo subes aparece»):
        // con radio 0 las esquinas inferiores son rectas —hay
        // cristal hasta la esquina— y debajo del panel sigue sin
        // tocarse nada.
        let mut square = el;
        square.y = 0.0;
        square.h = 600.0;
        square.radius = 0.0;
        let mut surface3 = bg.clone();
        let mut c3 = GlassContainer::new(Quality::Full);
        c3.set_elements(vec![square]);
        c3.render_in_place(&mut surface3, w, h, 1);
        assert_ne!(surface3[599 * w + 2], bg[599 * w + 2],
            "esquina inferior izquierda sin cristal con radio 0");
        assert_ne!(surface3[599 * w + (w - 3)], bg[599 * w + (w - 3)],
            "esquina inferior derecha sin cristal con radio 0");
        assert_eq!(surface3[700 * w + 360], bg[700 * w + 360]);
    }

    #[test]
    fn glass_mask_lives_inside_the_glyph_shape() {
        // Reloj de bloqueo: cristal dentro de la forma del glifo,
        // no un rectángulo detrás. Máscara en forma de trazo
        // vertical grueso (como el palo de un dígito) sobre franjas.
        let (w, h) = (400, 400);
        let bg = striped(w, h);
        let mut mask = vec![0u8; w * h];
        for y in 60..340 {
            for x in 164..284 {
                mask[y * w + x] = 255;
            }
        }
        let mut surface = bg.clone();
        let stats = render_glass_mask(&mut surface, w, h, &mask, Quality::Full, 1.0, 0x99da_e2ff);
        assert!(stats.pixels_touched > 10_000, "glifo sin cristal: {}", stats.pixels_touched);
        // Fuera de la máscara ni un píxel tocado, tampoco pegado al
        // glifo: nada de rectángulo ni blanco saliéndose.
        for y in 0..h {
            for x in 0..w {
                if mask[y * w + x] == 0 {
                    assert_eq!(surface[y * w + x], bg[y * w + x],
                        "fuera del glifo tocado en {x},{y}");
                }
            }
        }
        // Dentro el fondo se refracta/amplía: la fila central no es
        // el fondo tal cual ni un color plano de fuente sólida.
        let row: Vec<u32> = (170..220).map(|x| surface[200 * w + x]).collect();
        assert!(row.iter().zip(170..220).any(|(p, x)| *p != bg[200 * w + x]),
            "interior del glifo sin lente");
        let distinct: std::collections::HashSet<u32> = row.iter().copied().collect();
        assert!(distinct.len() > 4, "glifo plano, sin cristal: {} colores", distinct.len());
        // RGB puro en el filo del glifo: algún píxel con un canal
        // dominante cerca del borde, sin marrones (canales a media
        // tinta mezclados) en la banda del filo.
        let mut pure = 0;
        let mut browns = 0;
        for y in 100..300 {
            for x in 164..180 {
                let p = surface[y * w + x];
                let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
                let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
                if mx - mn > 60 && (mn < 40 || mx > 215) { pure += 1; }
                if r > 60 && r < 200 && g > 40 && g < 160 && b < 90 && r > g && g > b { browns += 1; }
            }
        }
        assert!(pure > 0, "sin franjas RGB en el filo del glifo");
        assert_eq!(browns, 0, "marrones en el filo del glifo: {browns}");
        // Fake: tinte enmascarado, fuera intacto igualmente.
        let mut fake = bg.clone();
        render_glass_mask(&mut fake, w, h, &mask, Quality::Fake, 1.0, 0x99da_e2ff);
        assert_eq!(fake[200 * w + 100], bg[200 * w + 100]);
        assert_ne!(fake[200 * w + 200], bg[200 * w + 200]);
    }

    #[test]
    fn glass_mask_saturated_tint_is_not_posterized() {
        // Forma que morfea de la llamada: tinte saturado (verde
        // Material) sobre fondo mate. La purificación RGB es del
        // filo; en el interior posterizaba el tinte a negro/rojo
        // puro y la figura se veía horrible.
        let (w, h) = (400, 400);
        let bg = vec![0xff46_594d; w * h];
        let mut mask = vec![0u8; w * h];
        for y in 60..340 {
            for x in 60..340 {
                mask[y * w + x] = 255;
            }
        }
        let mut surface = bg.clone();
        render_glass_mask(&mut surface, w, h, &mask, Quality::Full, 1.0, 0xb31e_8e3e);
        let center = surface[200 * w + 200];
        let (r, g, b) = (center >> 16 & 255, center >> 8 & 255, center & 255);
        assert!(g > r && g > b, "centro sin tinte verde: {center:08x}");
        assert!(r > 20 && g < 220, "centro posterizado: {center:08x}");
        assert_eq!(surface[10 * w + 10], bg[10 * w + 10], "fuera de la forma tocado");
    }

    #[test]
    fn no_shade_pill_has_no_inner_shadow() {
        // Pildoras de bloqueo (orden de Raul 2026-12-28: sin sombra
        // ni gaussiano, nada): el rim inferior no se oscurece.
        let (w, h) = (400, 300);
        let bg = vec![0xff80_8080; w * h];
        let render = |no_shade: bool| {
            let mut surface = bg.clone();
            let mut c = GlassContainer::new(Quality::Full);
            let mut e = GlassElement::capsule(100.0, 100.0, 200.0, 80.0);
            e.clean = true;
            e.no_shade = no_shade;
            assert_eq!(e.blur, 0.0);
            c.set_elements(vec![e]);
            c.render(&mut surface, &bg, w, h, 1);
            surface
        };
        let shaded = render(false);
        let plain = render(true);
        // Fila inferior interior: con sombra sale mas oscura que sin.
        let lum = |s: &Vec<u32>| -> u32 {
            (140..260).map(|x| { let p = s[172 * w + x]; (p >> 16 & 255) + (p >> 8 & 255) + (p & 255) }).sum()
        };
        assert!(lum(&plain) > lum(&shaded),
            "noshade no aclara el rim inferior: {} vs {}", lum(&plain), lum(&shaded));
        // Fuera de la forma intacto en ambos.
        assert_eq!(plain[10 * w + 10], bg[10 * w + 10]);
    }

    #[test]
    fn fg_disc_is_not_cleaned_into_a_blurred_shadow() {
        // Iconos de bloqueo (correccion de Raul 2026-12-28: sombra
        // difuminada bajo el icono): el disco fg no se limpia por
        // difusion; la textura del fondo bajo el icono se conserva
        // (el icono no va en el fondo, se redibuja encima).
        let (w, h) = (400, 300);
        // Fondo con textura fina: tablero de 4 px.
        let mut bg = vec![0u32; w * h];
        for y in 0..h { for x in 0..w {
            bg[y * w + x] = if (x / 4 + y / 4) % 2 == 0 { 0xff20_60c0 } else { 0xffc0_e8ff };
        } }
        let render = |fg: bool| {
            let mut surface = bg.clone();
            let mut c = GlassContainer::new(Quality::Full);
            let mut e = GlassElement::capsule(100.0, 100.0, 200.0, 80.0);
            e.clean = true;
            e.no_shade = true;
            if fg {
                e.fg_holes[0] = (228.0, 140.0, 44.0);
                e.fg_holes_n = 1;
            }
            c.set_elements(vec![e]);
            c.render_in_place(&mut surface, w, h, 1);
            surface
        };
        // Con fg y sin fg, el cristal sobre el disco es identico:
        // nada se difumina bajo el icono.
        assert_eq!(render(true), render(false));
    }
}
