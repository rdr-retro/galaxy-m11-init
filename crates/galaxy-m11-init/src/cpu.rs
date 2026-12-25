//! Velocidad del procesador: con la pantalla encendida, al máximo; apagada, la
//! decide el gobernador del núcleo según el trabajo.
//!
//! Medido en el M11: el cargador lo deja en `performance` a 1,8 GHz. Dibujar
//! es a ráfagas y uno que sube poco a poco llega tarde a cada imagen. El límite
//! por temperatura (`scaling_max_freq`) es del núcleo y no se toca.
use std::path::{Path, PathBuf};

pub struct Cpu { policies: Vec<PathBuf>, awake: Option<bool> }

fn read(path: PathBuf) -> String { std::fs::read_to_string(path).map(|s| s.trim().to_string()).unwrap_or_default() }

/// El mejor gobernador que haya para la pantalla encendida o apagada.
fn pick_governor(available: &str, awake: bool) -> Option<&'static str> {
    let rising = ["schedutil", "interactive", "ondemand", "conservative"];
    let order = if awake { ["performance"].into_iter().chain(rising).collect::<Vec<_>>() } else { rising.to_vec() };
    order.into_iter().find(|g| available.split_whitespace().any(|a| a == *g))
}

impl Cpu {
    /// Enciende los núcleos, lo pone para la pantalla encendida y lo cuenta.
    pub fn start(root: &Path, log: &dyn Fn(&str)) -> Cpu {
        for i in 1..16 {
            let online = root.join(format!("cpu{i}/online"));
            if online.exists() && read(online.clone()) == "0" {
                let done = std::fs::write(&online, "1");
                log(&format!("cpu{i} estaba apagado: {}", if done.is_ok() { "encendido" } else { "no se deja encender" }));
            }
        }
        // `policyN` en núcleos nuevos; si no, la carpeta de cada procesador.
        let mut policies: Vec<PathBuf> = std::fs::read_dir(root.join("cpufreq")).into_iter().flatten().flatten()
            .map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("policy"))).collect();
        if policies.is_empty() { policies = (0..16).map(|i| root.join(format!("cpu{i}/cpufreq"))).filter(|p| p.exists()).collect(); }
        policies.sort();
        for dir in &policies {
            let get = |name: &str| read(dir.join(name));
            log(&format!(
                "{}: gobernador {} (hay: {}), {}-{} kHz de {}-{}, ahora {}",
                dir.display(), get("scaling_governor"), get("scaling_available_governors"), get("scaling_min_freq"),
                get("scaling_max_freq"), get("cpuinfo_min_freq"), get("cpuinfo_max_freq"), get("scaling_cur_freq"),
            ));
        }
        if policies.is_empty() { log("procesador: el núcleo no deja ver ni cambiar su velocidad"); }
        let mut cpu = Cpu { policies, awake: None };
        cpu.screen(true);
        cpu
    }

    /// La pantalla se enciende o se apaga.
    pub fn screen(&mut self, on: bool) {
        if self.awake.replace(on) == Some(on) { return; }
        for dir in &self.policies {
            if let Some(best) = pick_governor(&read(dir.join("scaling_available_governors")), on) {
                let _ = std::fs::write(dir.join("scaling_governor"), best);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tope_encendida_y_tranquilo_apagada() {
        let root = std::env::temp_dir().join(format!("a2r-cpu-{}", std::process::id()));
        let policy = root.join("cpufreq/policy0");
        std::fs::create_dir_all(&policy).unwrap();
        std::fs::create_dir_all(root.join("cpu1")).unwrap();
        std::fs::write(root.join("cpu1/online"), "0\n").unwrap();
        for (name, value) in [("scaling_governor", "powersave"), ("scaling_available_governors", "powersave schedutil performance"), ("scaling_max_freq", "1804800")] {
            std::fs::write(policy.join(name), format!("{value}\n")).unwrap();
        }
        let mut cpu = Cpu::start(&root, &|_| {});
        assert_eq!(read(root.join("cpu1/online")), "1");
        assert_eq!(read(policy.join("scaling_governor")), "performance");
        cpu.screen(false);
        assert_eq!(read(policy.join("scaling_governor")), "schedutil");
        cpu.screen(true);
        assert_eq!(read(policy.join("scaling_governor")), "performance");
        assert_eq!(read(policy.join("scaling_max_freq")), "1804800", "el tope no se toca");
        std::fs::remove_dir_all(&root).unwrap();
        assert!(Cpu::start(&root, &|_| {}).policies.is_empty());
    }
}
