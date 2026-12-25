//! Answers that read the VM, shared by every host (phone init and
//! desktop apk-run) so both report the same things the same way.

use crate::proto::Request;
use crate::server::Response;
use asteroid_vm::{gui, Vm};

/// Facts about the host that the VM does not know.
pub struct HostInfo<'a> {
    /// "galaxy-m11" or "escritorio".
    pub device: &'a str,
    pub width: usize,
    pub height: usize,
    pub density: f32,
    /// Seconds since this system started.
    pub uptime_s: u64,
    /// Extra host lines for `hello` (screen state, battery...).
    pub extra: String,
}

const ERROR_MARKS: [&str; 10] = [
    "falló", "bloquead", "Exception", "Error", "excepción", "PANIC", "pánico", "sin resolver", "no responde", "ERROR",
];

pub fn is_error_line(line: &str) -> bool {
    ERROR_MARKS.iter().any(|m| line.contains(m))
}

pub fn hello(vm: &Vm, host: &HostInfo) -> String {
    format!(
        "sistema: ASTEROID asteroid-rust {}\ndispositivo: {}\npantalla: {}x{} densidad {}\nprimer_plano: {}\npila_actividades: {}\nperfil_api: {}\napps_instaladas: {}\nactivo_s: {}\n{}",
        env!("CARGO_PKG_VERSION"),
        host.device,
        host.width,
        host.height,
        host.density,
        vm.foreground_activity().unwrap_or("(ninguna)"),
        vm.activity_stack_depth(),
        vm.api_profile().label(),
        vm.installed_apps().len(),
        host.uptime_s,
        host.extra
    )
}

/// Requests answered from VM state alone, at any moment.
pub fn answer(vm: &Vm, host: &HostInfo, request: &Request) -> Option<Response> {
    Some(match request {
        Request::Hello => Response::text(hello(vm, host)),
        Request::Apps => {
            let mut out = String::new();
            for (package, label, activity) in vm.installed_apps() {
                out += &format!("{package}\t{label}\t{}\n", activity.as_deref().unwrap_or("-"));
            }
            Response::text(out)
        }
        Request::Log(n) => Response::text(vm.framework_log_tail(*n).join("\n")),
        Request::Errors(n) => {
            let lines: Vec<&String> = vm.framework_log().iter().filter(|l| is_error_line(l)).collect();
            let start = lines.len().saturating_sub(*n);
            let out: Vec<&str> = lines[start..].iter().map(|s| s.as_str()).collect();
            Response::text(if out.is_empty() { "sin errores registrados".to_string() } else { out.join("\n") })
        }
        Request::Launches => Response::text(launches(vm)),
        Request::Perf => Response::text(perf(vm)),
        Request::Tree => match vm.content_view() {
            Some(root) => {
                let mut out = String::new();
                dump_tree(root, 0, &mut out);
                Response::text(out)
            }
            None => Response::Err("sin ventana en primer plano".into()),
        },
        Request::Threads => Response::text(vm.threads_report()),
        _ => return None,
    })
}

pub fn launch_line(r: &asteroid_vm::LaunchRecord) -> String {
    format!(
        "{}\t{}\tciclo {:.1} ms\tprimer_fotograma {}\t{}{}",
        r.package,
        r.activity,
        r.lifecycle_ms,
        r.first_frame_ms.map(|v| format!("{v:.1} ms")).unwrap_or_else(|| "-".into()),
        if r.warm { "caliente" } else { "frío" },
        r.error.as_deref().map(|e| format!("\terror: {e}")).unwrap_or_default()
    )
}

pub fn launches(vm: &Vm) -> String {
    let recs = vm.launch_records();
    if recs.is_empty() {
        return "sin aperturas medidas todavía".into();
    }
    recs.iter().map(launch_line).collect::<Vec<_>>().join("\n")
}

/// Answer for `launch`, once the app's first frame was drawn.
pub fn launch_result(vm: &Vm, package: &str, started: &str) -> Response {
    match vm.launch_records().into_iter().rev().find(|r| r.package == package) {
        Some(r) if r.error.is_some() => Response::Err(launch_line(&r)),
        Some(r) => Response::text(format!("{}\nabierta: {started}\nprimer_plano: {}", launch_line(&r), vm.foreground_activity().unwrap_or("-"))),
        None => Response::text(format!("{started} (sin medida: la app no abrió actividad nueva)")),
    }
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f32 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

pub fn perf(vm: &Vm) -> String {
    let mut frames = vm.frame_times();
    let mut out = String::new();
    if frames.is_empty() {
        out += "fotogramas: ninguno dibujado aún\n";
    } else {
        let n = frames.len();
        let avg = frames.iter().sum::<f32>() / n as f32;
        frames.sort_by(|a, b| a.total_cmp(b));
        out += &format!(
            "fotogramas_medidos: {n}\nrender_medio_ms: {avg:.1}\nrender_p50_ms: {:.1}\nrender_p95_ms: {:.1}\nrender_max_ms: {:.1}\nfotogramas_lentos_16ms: {}\n",
            percentile(&frames, 0.5),
            percentile(&frames, 0.95),
            frames[n - 1],
            frames.iter().filter(|&&f| f > 16.7).count()
        );
    }
    let (slots, live, free) = vm.heap_stats();
    out += &format!("objetos_java: {live} vivos de {slots} ranuras ({free} libres)\n");
    let recs = vm.launch_records();
    out += &format!("aperturas_medidas: {}\n", recs.len());
    if let Some(r) = recs.last() {
        out += &format!("ultima_apertura: {}\n", launch_line(r));
    }
    out += &crate::sys::proc_report();
    out
}

fn dump_tree(node: &gui::ViewNode, depth: usize, out: &mut String) {
    let (x, y, w, h) = node.bounds;
    out.push_str(&"  ".repeat(depth));
    out.push_str(node.simple_name());
    if node.id != 0 && node.id != -1 {
        out.push_str(&format!(" id=0x{:08x}", node.id));
    }
    out.push_str(&format!(" [{x},{y} {w}x{h}]"));
    if node.visibility != 0 {
        out.push_str(if node.visibility == 4 { " invisible" } else { " gone" });
    }
    if node.clickable || node.on_click_listener != 0 {
        out.push_str(" clic");
    }
    if let Some(c) = node.background {
        out.push_str(&format!(" fondo={c:08x}"));
    }
    if node.background_image.is_some() {
        out.push_str(" fondo=imagen");
    }
    if let Some(c) = node.text_color {
        out.push_str(&format!(" color={c:08x}"));
    }
    if !node.text.is_empty() {
        let t: String = node.text.chars().take(60).collect();
        out.push_str(&format!(" {t:?}"));
    } else if !node.hint.is_empty() {
        let t: String = node.hint.chars().take(40).collect();
        out.push_str(&format!(" pista={t:?}"));
    }
    out.push('\n');
    for c in &node.children {
        dump_tree(c, depth + 1, out);
    }
}
