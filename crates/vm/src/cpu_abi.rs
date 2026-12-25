//! Qué procesador ve una app en un PC. La mayoría ve el del propio equipo
//! (x86-64). Una app que solo trae código ARM64 funciona traducida
//! (`asteroid-arm`), así que ve un dispositivo ARM64 en todas partes: ABIs de
//! `Build`, `os.arch` y `/proc/cpuinfo`. Mezclarlos la hace buscar
//! instrucciones de Intel desde código ARM.

use crate::Vm;

const ARM: &str = "arm64-v8a";

/// `/proc/cpuinfo` de un ARM64 con `cores` núcleos. El fabricante 0x00 (sin
/// asignar) deja claro que no es un chip real; las capacidades son las que
/// anuncia el traductor (`HWCAP` en native/arm.rs).
pub(crate) fn arm_cpuinfo(cores: usize) -> String {
    let mut out = String::new();
    for i in 0..cores.max(1) {
        out += &format!(
            "processor\t: {i}\nBogoMIPS\t: 38.40\nFeatures\t: fp asimd crc32 atomics asimddp\nCPU implementer\t: 0x00\nCPU architecture: 8\nCPU variant\t: 0x0\nCPU part\t: 0x001\nCPU revision\t: 0\n\n"
        );
    }
    out + "Hardware\t: ASTEROID\n"
}

/// ¿Solo trae código ARM64 la lista de ficheros de sus APK?
fn arm_only<'a>(names: impl Iterator<Item = &'a str>) -> bool {
    let (mut arm, mut pc) = (false, false);
    for n in names.filter(|n| n.ends_with(".so")) {
        arm |= n.starts_with("lib/arm64-v8a/");
        pc |= n.starts_with("lib/x86_64/");
    }
    arm && !pc
}

impl Vm {
    /// ABI con la que corre el código nativo de `package`.
    pub(crate) fn package_abi(&mut self, package: &str) -> &'static str {
        if !cfg!(target_arch = "x86_64") {
            return ARM;
        }
        if let Some(&abi) = self.package_abis.get(package) {
            return abi;
        }
        let Some(base) = self.package_apks.get(package).cloned() else { return "x86_64" };
        let mut names = Vec::new();
        for apk in std::iter::once(base).chain(self.package_splits(package)) {
            if let Ok(zip) = self.zip_archive(&apk) {
                names.extend(zip.by_name.keys().filter(|n| n.starts_with("lib/")).cloned());
            }
        }
        let abi = if arm_only(names.iter().map(|s| s.as_str())) { ARM } else { "x86_64" };
        self.package_abis.insert(package.to_string(), abi);
        abi
    }

    /// Pone el procesador que ve la app `package`, que pasa a primer plano.
    pub(crate) fn apply_package_abi(&mut self, package: &str) {
        let abi = self.package_abi(package);
        if self.app_abi == abi {
            return;
        }
        self.app_abi = abi;
        if !cfg!(target_arch = "x86_64") {
            return;
        }
        self.publish_abis();
        self.log_framework(format!("ABI de {package}: {abi}"));
    }

    fn publish_abis(&mut self) {
        const BUILD: &str = "Landroid/os/Build;";
        let arm = self.app_abi == ARM;
        let (all, bits64, bits32): (&[&str], &[&str], &[&str]) =
            if arm { (&[ARM], &[ARM], &[]) } else { (&["x86_64", ARM, "x86"], &["x86_64", ARM], &["x86"]) };
        for (name, abis) in [("SUPPORTED_ABIS", all), ("SUPPORTED_64_BIT_ABIS", bits64), ("SUPPORTED_32_BIT_ABIS", bits32)] {
            let Ok(arr) = self.alloc_array("[Ljava/lang/String;", abis.len()) else { continue };
            self.statics.insert((BUILD.into(), name.into(), "[Ljava/lang/String;".into()), arr);
            for (i, a) in abis.iter().enumerate() {
                let h = self.alloc_string(a);
                let _ = self.array_set_at(arr, i, h as u64);
            }
        }
        for (name, v) in [("CPU_ABI", all[0]), ("CPU_ABI2", if arm { "" } else { "x86" })] {
            let h = self.alloc_string(v);
            self.statics.insert((BUILD.into(), name.into(), "Ljava/lang/String;".into()), h);
        }
        self.system_props.insert("os.arch".into(), if arm { "aarch64" } else { std::env::consts::ARCH }.into());
    }

    /// Fichero que hace de `/proc/cpuinfo` para una app ARM traducida.
    pub(crate) fn arm_cpuinfo_file(&self) -> Option<std::path::PathBuf> {
        if !cfg!(target_arch = "x86_64") || self.app_abi != ARM {
            return None;
        }
        let file = self.data_root().join("cpuinfo-arm64");
        let text = arm_cpuinfo(std::thread::available_parallelism().map_or(1, |n| n.get()));
        if std::fs::read_to_string(&file).ok().as_deref() != Some(&text) {
            std::fs::write(&file, text).ok()?;
        }
        Some(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arm_only_needs_arm_code_and_no_pc_code() {
        assert!(arm_only(["lib/arm64-v8a/a.so", "lib/armeabi-v7a/a.so"].into_iter()));
        assert!(!arm_only(["lib/arm64-v8a/a.so", "lib/x86_64/a.so"].into_iter()));
        assert!(!arm_only(["classes.dex", "assets/lib/arm64-v8a/a.so"].into_iter()));
    }

    #[test]
    fn cpuinfo_lists_every_core() {
        let t = arm_cpuinfo(4);
        assert_eq!(t.matches("processor\t: ").count(), 4);
        assert!(t.contains("CPU architecture: 8\n"));
    }
}
