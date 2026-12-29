//! JNI in Rust (HLE): app `native` methods are answered by Rust code,
//! never by running the ARM .so the APK ships. A library "loads" when
//! the port has a Rust implementation for it; its native methods then
//! resolve through `jni_hle`.
//!
//! Android semantics are kept for everything else: loading an unknown
//! library throws UnsatisfiedLinkError, and so does calling a native
//! method without implementation ("No implementation found for ...").
//! Apps that fall back to Java code on that error keep working.
//!
//! `A2_JNI_LENIENT=1` (exploration only) accepts every library and
//! answers unimplemented natives with the type's default value, logging
//! each one once, to map what an app needs.

use super::*;
use std::collections::HashSet;
use std::sync::Mutex;

static LOGGED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn log_once(key: &str) -> bool {
    let mut g = LOGGED.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(HashSet::new).insert(key.to_string())
}

pub(crate) fn lenient() -> bool {
    std::env::var("A2_JNI_LENIENT").map(|v| v != "0").unwrap_or(false)
}

/// Libraries with a Rust implementation of their JNI surface.
/// "Loading" one of them succeeds; the natives it registers resolve in
/// `jni_hle`.
const HLE_LIBRARIES: &[&str] = &["superpack", "toby"];

/// Android's public system libraries (NDK stable API). In ASTEROID the
/// system they expose is the Rust VM itself, so loading them always
/// succeeds and /system/lib{,64}/lib<name>.so exists as a minimal ELF
/// (loaders such as SoLoader inspect the file before System.load).
pub(crate) const SYSTEM_LIBRARIES: &[&str] = &[
    "c", "m", "dl", "log", "z", "android", "jnigraphics", "EGL", "GLESv1_CM", "GLESv2", "GLESv3",
    "OpenSLES", "OpenMAXAL", "mediandk", "camera2ndk", "vulkan", "aaudio", "amidi", "nativewindow",
    "stdc++", "sync", "neuralnetworks", "binder_ndk", "icu", "c++", "atomic",
    "webviewchromium_plat_support",
];

/// A valid, empty ELF64 shared object (AArch64): a PT_LOAD covering
/// the file and a PT_DYNAMIC with an empty string table, so loaders
/// that parse DT_NEEDED find no dependencies and no symbols.
pub(crate) fn stub_elf64() -> Vec<u8> {
    const PH: usize = 64;
    const DYN: usize = PH + 2 * 56; // 176
    const STR: usize = DYN + 3 * 16; // 224
    const LEN: usize = STR + 8;
    let mut e = vec![0u8; LEN];
    let put16 = |e: &mut Vec<u8>, o: usize, v: u16| e[o..o + 2].copy_from_slice(&v.to_le_bytes());
    let put32 = |e: &mut Vec<u8>, o: usize, v: u32| e[o..o + 4].copy_from_slice(&v.to_le_bytes());
    let put64 = |e: &mut Vec<u8>, o: usize, v: u64| e[o..o + 8].copy_from_slice(&v.to_le_bytes());
    e[..4].copy_from_slice(b"\x7fELF");
    e[4] = 2; // ELFCLASS64
    e[5] = 1; // little endian
    e[6] = 1; // EV_CURRENT
    put16(&mut e, 16, 3); // ET_DYN
    put16(&mut e, 18, 183); // EM_AARCH64
    put32(&mut e, 20, 1);
    put64(&mut e, 32, PH as u64); // e_phoff
    put16(&mut e, 52, 64); // e_ehsize
    put16(&mut e, 54, 56); // e_phentsize
    put16(&mut e, 56, 2); // e_phnum
    put16(&mut e, 58, 64); // e_shentsize
    // PT_LOAD: whole file at vaddr 0 (vaddr == file offset).
    put32(&mut e, PH, 1);
    put32(&mut e, PH + 4, 6);
    put64(&mut e, PH + 32, LEN as u64);
    put64(&mut e, PH + 40, LEN as u64);
    put64(&mut e, PH + 48, 0x1000);
    // PT_DYNAMIC
    let d = PH + 56;
    put32(&mut e, d, 2);
    put32(&mut e, d + 4, 6);
    for f in [8usize, 16, 24] {
        put64(&mut e, d + f, DYN as u64);
    }
    put64(&mut e, d + 32, 48);
    put64(&mut e, d + 40, 48);
    put64(&mut e, d + 48, 8);
    // DT_STRTAB, DT_STRSZ, DT_NULL
    put64(&mut e, DYN, 5);
    put64(&mut e, DYN + 8, STR as u64);
    put64(&mut e, DYN + 16, 10);
    put64(&mut e, DYN + 24, 1);
    e
}

/// Host file for /system/lib{,64}/lib<name>.so when <name> is a system
/// library: the stub ELF, written once into the data root.
pub(crate) fn system_library_file(root: &std::path::Path, android_path: &str) -> Option<std::path::PathBuf> {
    let rest = android_path.strip_prefix("/system/lib64/").or_else(|| android_path.strip_prefix("/system/lib/"))?;
    if rest.contains('/') {
        return None;
    }
    let name = rest.strip_prefix("lib")?.strip_suffix(".so")?;
    if !SYSTEM_LIBRARIES.contains(&name) {
        return None;
    }
    let dir = root.join(android_path.trim_start_matches('/')).parent()?.to_path_buf();
    let file = dir.join(rest);
    if !file.exists() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&file, stub_elf64());
    }
    Some(file)
}

/// Library name from `System.loadLibrary` ("foo") or a path given to
/// `System.load` ("/data/app/x/lib/arm64/libfoo.so").
pub(crate) fn library_name(arg: &str) -> String {
    let file = arg.rsplit('/').next().unwrap_or(arg);
    let file = file.strip_suffix(".so").unwrap_or(file);
    file.strip_prefix("lib").filter(|_| arg.contains('/') || arg.ends_with(".so")).unwrap_or(file).to_string()
}

fn nm(name: &str, sig: &str) -> MethodInfo {
    MethodInfo {
        name: name.to_string(),
        access_flags: 0x0009,
        signature: sig.to_string(),
        kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
    }
}

impl Vm {
    pub(crate) fn register_jni(&mut self) {
        if let Some(c) = self.classes.get_mut("Ljava/lang/System;") {
            for m in [nm("load", "(Ljava/lang/String;)V"), nm("mapLibraryName", "(Ljava/lang/String;)Ljava/lang/String;")] {
                c.methods.retain(|e| !(e.name == m.name && e.signature == m.signature));
                c.methods.push(m);
            }
        }
        if let Some(c) = self.classes.get_mut("Ljava/lang/Runtime;") {
            for m in [nm("load", "(Ljava/lang/String;)V"), nm("loadLibrary", "(Ljava/lang/String;)V")] {
                let m = MethodInfo { access_flags: 0x0001, ..m };
                c.methods.retain(|e| !(e.name == m.name && e.signature == m.signature));
                c.methods.push(m);
            }
        }
    }

    pub(crate) fn jni_dispatch(&mut self, declaring: &str, name: &str, args: &[u32]) -> Option<Result<Outcome, VmError>> {
        let arg_at = match declaring {
            "Ljava/lang/System;" => 0,
            "Ljava/lang/Runtime;" => 1,
            _ => return None,
        };
        if !matches!(name, "load" | "loadLibrary" | "mapLibraryName") {
            return None;
        }
        let h = args.get(arg_at).copied().unwrap_or(0);
        let Some(s) = self.string_value(h).map(str::to_string) else {
            return Some(Err(VmError::NullPointer { pc: 0 }));
        };
        Some(if name == "mapLibraryName" {
            Ok(Outcome::ReturnObject(self.alloc_string(&format!("lib{s}.so"))))
        } else {
            self.jni_load_library(&s)
        })
    }

    /// `System.loadLibrary` / `System.load` / `Runtime.load*`.
    pub(crate) fn jni_load_library(&mut self, arg: &str) -> Result<Outcome, VmError> {
        let name = library_name(arg);
        if SYSTEM_LIBRARIES.contains(&name.as_str()) {
            return Ok(Outcome::ReturnVoid);
        }
        // The app's real native code, for this device's ABI.
        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            self.native_properties();
            match self.native_load(arg) {
                Ok(true) => return Ok(Outcome::ReturnVoid),
                Ok(false) => {}
                Err(e) => {
                    self.log_framework(format!("JNI: {e}"));
                    return Err(VmError::UnsatisfiedLink(e));
                }
            }
        }
        if HLE_LIBRARIES.contains(&name.as_str()) {
            self.log_framework(format!("JNI: lib{name}.so cargada (implementación Rust)"));
            return Ok(Outcome::ReturnVoid);
        }
        if lenient() {
            if log_once(&format!("lib:{name}")) {
                self.log_framework(format!("JNI (A2_JNI_LENIENT): lib{name}.so aceptada sin implementación"));
            }
            return Ok(Outcome::ReturnVoid);
        }
        let message = format!("dlopen failed: library \"lib{name}.so\" not found (JNI de Rust no disponible)");
        self.log_framework(format!("JNI no disponible para la biblioteca {name}"));
        Err(VmError::UnsatisfiedLink(message))
    }

    /// A `native` method declared in the app's DEX.
    pub(crate) fn jni_call(&mut self, class: &str, name: &str, sig: &str, flags: u32, args: &[u32]) -> Result<Outcome, VmError> {
        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
        if let Some(r) = self.native_invoke(class, name, sig, flags & 0x0008 != 0, args) {
            return r;
        }
        let _ = flags;
        if let Some(r) = self.web_native(class, name, args) { return r; }
        if let Some(r) = self.camera_native(class, name, args) { return r; }
        if let Some(r) = self.accounts_native(class, name, args) { return r; }
        if let Some(r) = self.jni_hle(class, name, sig, args) {
            return r;
        }
        let key = format!("{class}->{name}{sig}");
        if lenient() {
            if log_once(&key) {
                self.log_framework(format!("JNI (A2_JNI_LENIENT): sin implementar {key}, valor por defecto"));
            }
            return Ok(default_return(sig));
        }
        Err(VmError::UnsatisfiedLink(format!("No implementation found for {key}")))
    }

    /// Rust implementations of app natives, by class/name/signature.
    fn jni_hle(&mut self, class: &str, name: &str, sig: &str, args: &[u32]) -> Option<Result<Outcome, VmError>> {
        match class {
            "Lcom/facebook/superpack/AssetDecompressor;" => Some(self.superpack_native(name, sig, args)),
            // Toby nav, el navegador por defecto: su Engine.render nativo
            // lo sirve el motor web integrado de la VM (el mismo de
            // Toby-webkit), sin libtoby.so en el APK del sistema.
            "Les/raul/asteroid/navegador/Engine;" if name == "render" => {
                Some(self.toby_render(args))
            }
            _ => None,
        }
    }


    /// Toby nav `Engine.render(url, width, height)`: carga la página con
    /// el motor integrado y devuelve el mismo JSON que el libtoby.so
    /// standalone de Toby-webkit (árbol visual, formularios, densidad),
    /// para que PageView pinte igual dentro de Asteroid.
    fn toby_render(&mut self, args: &[u32]) -> Result<Outcome, VmError> {
        let url = args.first().and_then(|h| self.string_value(*h)).unwrap_or("").to_string();
        let width = args.get(1).copied().unwrap_or(360) as i32;
        let height = args.get(2).copied().unwrap_or(780) as i32;
        let result = toby_navigate(url, (width.max(1) as f32, height.max(1) as f32));
        let json = match result {
            Ok(json) => json,
            Err(message) => format!("{{\"error\":{}}}", json_string(&message)),
        };
        Ok(Outcome::ReturnObject(self.alloc_string(&json)))
    }

    /// libsuperpack (Meta's archive of native libraries). Natives run as
    /// Rust here, so "decompressing" installs every library the archive
    /// lists as an ELF of the port (see `stub_elf64`) and returns the
    /// names, as the real decompressor does.
    fn superpack_native(&mut self, name: &str, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let s = |vm: &Vm, i: usize| args.get(i).and_then(|h| vm.string_value(*h)).unwrap_or("").to_string();
        match name {
            "testDecompressorLibraryUsable" => {
                // The library's self-test writes "GwS" into the array.
                let arr = args.first().copied().unwrap_or(0);
                for (i, b) in b"GwS".iter().enumerate() {
                    if i < self.array_len(arr).unwrap_or(0) {
                        self.array_set_at(arr, i, *b as u64)?;
                    }
                }
                Ok(Outcome::ReturnVoid)
            }
            "get_architecture" => Ok(Outcome::ReturnInt(0)),
            "sync_directory_to_disk" | "sync_file_to_disk" => Ok(Outcome::ReturnInt(0)),
            "decompress_from_so" | "decompress_range_from_so" | "decompress" | "decompress_with_ref" => {
                let (archive, out_dir) = match name {
                    "decompress" => {
                        let asset = s(self, 1);
                        (self.asset_bytes(&asset), s(self, 3))
                    }
                    "decompress_with_ref" => (self.android_file_bytes(&s(self, 0)), s(self, 3)),
                    _ => (self.android_file_bytes(&s(self, 0)), s(self, 2)),
                };
                let Some(archive) = archive else {
                    return Err(VmError::Io("superpack: archivo no encontrado".into()));
                };
                let mut names = superpack_toc(&archive);
                if name == "decompress_range_from_so" {
                    let (a, b) = (args.get(3).copied().unwrap_or(0) as usize, args.get(4).copied().unwrap_or(0) as usize);
                    names = names.into_iter().skip(a).take(b.saturating_sub(a)).collect();
                }
                let dir = self.host_path_for(&out_dir);
                let _ = std::fs::create_dir_all(&dir);
                let elf = stub_elf64();
                for n in &names {
                    let f = dir.join(n);
                    if !f.exists() {
                        std::fs::write(&f, &elf).map_err(|e| VmError::Io(e.to_string()))?;
                    }
                }
                self.log_framework(format!("superpack: {} bibliotecas instaladas en {out_dir} (JNI en Rust)", names.len()));
                let arr = self.alloc_array("[Ljava/lang/String;", names.len())?;
                for (i, n) in names.iter().enumerate() {
                    let h = self.alloc_string(n);
                    self.array_set_at(arr, i, h as u64)?;
                }
                Ok(Outcome::ReturnObject(arr))
            }
            _ => Err(VmError::UnsatisfiedLink(format!("No implementation found for AssetDecompressor.{name}{sig}"))),
        }
    }

    /// Bytes of an Android path, including "x.apk!/entry" inside APKs.
    /// A bare "libfoo.so" is looked up like the dynamic linker does:
    /// the app's native library dir, then lib/<abi>/ in its APKs.
    pub(crate) fn android_file_bytes(&mut self, path: &str) -> Option<Vec<u8>> {
        if !path.contains('/') && path.ends_with(".so") {
            let pkg = self.package_name.clone()?;
            let mut apks = vec![self.package_code_path(&pkg)];
            for split in self.package_splits(&pkg) {
                if let Some(f) = split.file_name().and_then(|n| n.to_str()) {
                    apks.push(format!("/data/app/{pkg}/{f}"));
                }
            }
            let local = format!("/data/app/{pkg}/lib/arm64/{path}");
            if let Ok(b) = std::fs::read(self.host_path_for(&local)) {
                return Some(b);
            }
            for apk in apks {
                // This device's ABI first (code that can run here).
                #[cfg(target_arch = "x86_64")]
                let abis = ["x86_64", "x86", "arm64-v8a", "armeabi-v7a", "armeabi"];
                #[cfg(not(target_arch = "x86_64"))]
                let abis = ["arm64-v8a", "armeabi-v7a", "armeabi", "x86_64", "x86"];
                for abi in abis {
                    if let Some(b) = self.android_file_bytes(&format!("{apk}!/lib/{abi}/{path}")) {
                        return Some(b);
                    }
                }
            }
            return None;
        }
        if let Some((apk, entry)) = path.split_once("!/") {
            let host = self.host_path_for(apk);
            let zip = self.zip_archive(&host).ok()?;
            let e = zip.entries.get(*zip.by_name.get(entry)?)?.clone();
            return zip.bytes(&e).ok();
        }
        std::fs::read(self.host_path_for(path)).ok()
    }

    /// La biblioteca del motor web, tal como está en su APK: es demasiado
    /// grande para tenerla dos veces en memoria.
    pub(crate) fn engine_library(&mut self, file: &str) -> Option<std::sync::Arc<crate::zipfile::ZipArchive>> {
        let host = self.host_path_for(&self.package_code_path(self.web_engine()?));
        let zip = self.zip_archive(&host).ok()?;
        zip.stored(&format!("lib/arm64-v8a/{file}")).is_some().then_some(zip)
    }

    /// Los assets de un paquete son los de su APK base y los de sus splits.
    pub(crate) fn asset_apks(&self) -> Vec<String> {
        let Some(pkg) = self.package_name.clone() else { return Vec::new() };
        let mut out = vec![self.package_code_path(&pkg)];
        for s in self.package_splits(&pkg) {
            if let Some(f) = s.file_name().and_then(|n| n.to_str()) { out.push(format!("/data/app/{pkg}/{f}")); }
        }
        if let Some(p) = self.web_engine() { out.push(self.package_code_path(p)); }
        out
    }

    pub(crate) fn asset_bytes(&mut self, asset: &str) -> Option<Vec<u8>> {
        self.asset_apks().into_iter().find_map(|apk| self.android_file_bytes(&format!("{apk}!/assets/{asset}")))
    }

    /// Nombres de los ficheros que hay directamente en una carpeta de assets.
    pub(crate) fn asset_files(&mut self, dir: &str) -> Vec<String> {
        let prefix = if dir.is_empty() { "assets/".to_string() } else { format!("assets/{dir}/") };
        let mut out = std::collections::BTreeSet::new();
        for apk in self.asset_apks() {
            let host = self.host_path_for(&apk);
            let Ok(zip) = self.zip_archive(&host) else { continue };
            for n in zip.by_name.keys() {
                if let Some(r) = n.strip_prefix(prefix.as_str()) {
                    if !r.is_empty() && !r.contains('/') { out.insert(r.to_string()); }
                }
            }
        }
        out.into_iter().collect()
    }
}

/// Library names listed in a superpack archive (embedded in an ELF
/// wrapper such as libs.so, or bare). Entries are `name\0 ext\0 u64
/// size, u64 hash`; the table follows the archive header.
pub(crate) fn superpack_toc(data: &[u8]) -> Vec<String> {
    let Some(mut i) = find_first_lib_name(data) else { return Vec::new() };
    let mut out = Vec::new();
    while let Some(j) = data[i..].iter().position(|b| *b == 0).map(|p| p + i) {
        let name = &data[i..j];
        if name.len() < 4 || !name.ends_with(b".so") || !name.iter().all(|c| c.is_ascii_graphic()) {
            break;
        }
        let Some(k) = data[j + 1..].iter().position(|b| *b == 0).map(|p| p + j + 1) else { break };
        out.push(String::from_utf8_lossy(name).into_owned());
        i = k + 1 + 16;
        if i >= data.len() {
            break;
        }
    }
    out
}

/// First table entry: a "lib*.so" name preceded by the header's
/// zero padding (skips the ELF wrapper's own soname in .dynstr).
fn find_first_lib_name(data: &[u8]) -> Option<usize> {
    let mut from = 0;
    while let Some(p) = data[from..].windows(3).position(|w| w == b"lib").map(|p| p + from) {
        let end = data[p..].iter().take(256).position(|b| *b == 0).map(|e| e + p);
        if let Some(end) = end {
            let name = &data[p..end];
            let padded = p >= 8 && data[p - 8..p].iter().all(|b| *b == 0);
            // A table entry: name, then a short extension string, then sizes.
            let ext_ok = data[end + 1..].iter().take(8).position(|b| *b == 0).is_some();
            if padded && ext_ok && name.ends_with(b".so") && name.iter().all(|c| c.is_ascii_graphic()) {
                return Some(p);
            }
        }
        from = p + 3;
    }
    None
}

/// Default value of a method's return type (0 / null / false / void).
pub(crate) fn default_return(sig: &str) -> Outcome {
    match sig.rsplit(')').next().unwrap_or("V") {
        "V" => Outcome::ReturnVoid,
        "J" | "D" => Outcome::ReturnWide(0),
        r if r.starts_with('L') || r.starts_with('[') => Outcome::ReturnObject(0),
        _ => Outcome::ReturnInt(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(library_name("superpack"), "superpack");
        assert_eq!(library_name("/data/app/p/lib/arm64/libfoo.so"), "foo");
        assert_eq!(library_name("libbar.so"), "bar");
        assert_eq!(library_name("library"), "library");
    }

    #[test]
    fn system_stub() {
        let e = stub_elf64();
        assert_eq!(&e[..4], b"\x7fELF");
        let dir = std::env::temp_dir().join(format!("a2-jni-{}", std::process::id()));
        let f = system_library_file(&dir, "/system/lib64/libandroid.so").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), e);
        assert!(system_library_file(&dir, "/system/lib64/libwhatsapp.so").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn superpack_table() {
        let mut d = vec![0u8; 16];
        d.extend_from_slice(b"liba.so\0so\0");
        d.extend_from_slice(&[1u8; 16]);
        d.extend_from_slice(b"libb.so\0\0");
        d.extend_from_slice(&[2u8; 16]);
        d.extend_from_slice(&[0x90, 0x91, 0x92]);
        assert_eq!(superpack_toc(&d), vec!["liba.so".to_string(), "libb.so".to_string()]);
    }

    #[test]
    fn defaults() {
        assert!(matches!(default_return("()V"), Outcome::ReturnVoid));
        assert!(matches!(default_return("(I)J"), Outcome::ReturnWide(0)));
        assert!(matches!(default_return("()Ljava/lang/String;"), Outcome::ReturnObject(0)));
        assert!(matches!(default_return("([B)Z"), Outcome::ReturnInt(0)));
    }
}

/// JSON string literal with the escapes org.json requires.
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_f32(v: f32) -> String {
    if v.is_finite() { format!("{v}") } else { "0".into() }
}

fn json_f32s(values: &[f32]) -> String {
    let items: Vec<String> = values.iter().map(|v| json_f32(*v)).collect();
    format!("[{}]", items.join(","))
}

/// Serialise the styled visual tree exactly as Toby nav's PageView
/// consumes it (same fields as the --paint protocol and libtoby.so).
fn toby_visuals_json(page: &crate::web::Page) -> String {
    let mut out: Vec<String> = Vec::new();
    for item in &page.visuals {
        match item {
            crate::web::Visual::Text(depth, text) => {
                out.push(format!("[\"t\",{depth},{}]", json_string(text)));
            }
            crate::web::Visual::Choice(label, value, selected) => {
                out.push(format!(
                    "[\"c\",{},{},{selected}]",
                    json_string(label),
                    json_string(value)
                ));
            }
            crate::web::Visual::Box {
                depth, tag, style: s, url, label, kind, form, name, value,
                view, polygons, media,
            } => {
                let g = &s.layout;
                let dims = [
                    s.width.unwrap_or(-1.), s.height.unwrap_or(-1.),
                    g.width_pct.unwrap_or(-1.), g.height_pct.unwrap_or(-1.),
                    g.min_width, g.max_width.unwrap_or(-1.),
                    g.max_pct.unwrap_or(-1.), g.radius,
                    g.line.unwrap_or(-1.),
                    if s.border_style { s.border_width } else { 0. },
                    g.gap, g.min_height,
                ];
                let flags: String = [
                    s.bold, s.underline, s.strike, g.italic, g.pre,
                    g.border_box, g.column, g.auto_margin[3],
                    g.auto_margin[1], g.nowrap,
                ].iter().map(|b| if *b { '1' } else { '0' }).collect();
                let paths: Vec<String> = polygons.iter().map(|(fill, group)| {
                    let groups: Vec<String> = group.iter().map(|points| {
                        let flat: Vec<f32> = points.iter().flat_map(|(x, y)| [*x, *y]).collect();
                        json_f32s(&flat)
                    }).collect();
                    format!("[{},[{}]]", *fill as i32, groups.join(","))
                }).collect();
                let opt = |v: Option<f32>| v.unwrap_or(-99999.);
                let extra = [
                    g.position as f32, opt(g.inset[0]), opt(g.inset[1]),
                    opt(g.inset[2]), opt(g.inset[3]), opt(g.inset_pct[0]),
                    opt(g.inset_pct[1]), opt(g.inset_pct[2]),
                    opt(g.inset_pct[3]), g.opacity, g.hidden as u8 as f32,
                    g.overflow_hidden as u8 as f32, opt(g.max_height),
                    g.flex_grow, g.flex_shrink, g.align_self as f32,
                    g.order as f32, g.z_index as f32,
                    g.shadow.map_or(0., |sh| sh.0),
                    g.shadow.map_or(0., |sh| sh.1),
                    g.shadow.map_or(0., |sh| sh.2),
                    g.translate.0, g.translate.1, g.translate_pct.0,
                    g.translate_pct.1, g.wrap as u8 as f32, opt(g.min_pct),
                    // Borde por lado [top, right, bottom, left].
                    if s.border_style { s.border_widths[0] } else { 0. },
                    if s.border_style { s.border_widths[1] } else { 0. },
                    if s.border_style { s.border_widths[2] } else { 0. },
                    if s.border_style { s.border_widths[3] } else { 0. },
                ];
                out.push(format!(
                    "[\"b\",{depth},{},{},{},{},{},\"{flags}\",{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},[{}],{},{},{},{}]",
                    json_string(tag),
                    json_string(&format!("{:?}", s.display)),
                    json_string(&format!("{:?}", s.float)),
                    json_string(&format!("{:?}", s.align)),
                    json_f32(s.size),
                    s.color as i32,
                    s.background.unwrap_or(0) as i32,
                    s.border_color as i32,
                    g.fill.unwrap_or(s.color) as i32,
                    json_f32s(&s.margin),
                    json_f32s(&s.padding),
                    json_f32s(&dims),
                    g.justify, g.items, g.valign,
                    json_string(url), json_string(label), json_string(kind),
                    form.map_or(-1, |i| i as i64),
                    json_string(name), json_string(value),
                    json_f32s(view),
                    paths.join(","),
                    json_f32s(&extra),
                    g.shadow.map_or(0, |sh| sh.3) as i32,
                    json_string(&g.bg_image),
                    json_string(media),
                ));
            }
        }
    }
    format!("[{}]", out.join(","))
}

fn toby_display(page: crate::web::Page, url: &str) -> String {
    // Android spans use UTF-16 indices, ASTEROID counts Unicode scalars.
    let mut positions = vec![0usize];
    for c in page.text.chars() {
        positions.push(positions.last().unwrap() + c.len_utf16());
    }
    let at = |i: usize| positions[i.min(positions.len() - 1)];
    let runs: Vec<String> = page.runs.iter().take(20000).map(|r| {
        format!("[{},{},{},{},{},{},{}]", at(r.start), at(r.end),
            r.color.unwrap_or(0xff202530) as i32,
            json_f32(r.size.unwrap_or(16.0).clamp(9., 52.)),
            r.bold, r.underline, r.strike)
    }).collect();
    let links: Vec<String> = page.links.iter().take(5000)
        .filter(|(_, _, u)| u.starts_with("https://") || u.starts_with("http://"))
        .map(|(a, b, u)| format!("[{},{},{}]", at(*a), at(*b), json_string(u)))
        .collect();
    let forms: Vec<String> = page.forms.iter().map(|f| {
        let fields: Vec<String> = f.fields.iter()
            .map(|(k, v)| format!("[{},{}]", json_string(k), json_string(v)))
            .collect();
        format!("[{},{},[{}]]", f.post, json_string(&f.action), fields.join(","))
    }).collect();
    format!(
        "{{\"url\":{},\"title\":{},\"text\":{},\"runs\":[{}],\"links\":[{}],\"visuals\":{},\"forms\":[{}],\"density\":{},\"background\":{},\"scripts\":[{},{}]}}",
        json_string(url), json_string(&page.title), json_string(&page.text),
        runs.join(","), links.join(","), toby_visuals_json(&page),
        forms.join(","), json_f32(page.density),
        page.background.unwrap_or(0xffffffff) as i32,
        page.scripts.0, page.scripts.1,
    )
}

fn toby_navigate(mut url: String, viewport: (f32, f32)) -> Result<String, String> {
    for _ in 0..6 {
        let html = if url == "about:inicio" {
            include_str!("../../../asteroid-apps/navegador/inicio.html").to_owned()
        } else {
            let res = crate::android::http_request("GET", &url, &[], &[], false, 5000, 15000)?;
            let header = |key: &str| {
                res.headers.iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(key))
                    .map(|p| p.1.as_str()).unwrap_or("")
            };
            if matches!(res.status, 301 | 302 | 303 | 307 | 308) && !header("Location").is_empty() {
                url = crate::web::resolve_url(&url, header("Location"));
                continue;
            }
            if !(200..300).contains(&res.status) {
                return Err(format!("HTTP {}", res.status));
            }
            let mime = header("Content-Type").to_string();
            if !(mime.is_empty() || mime.starts_with("text/")
                || mime.starts_with("application/xhtml+xml")) {
                return Err("Este formato no es una página web".into());
            }
            crate::web::decode_html(&res.body, &mime)
        };
        let page = crate::web::render_with_scripts_viewport(&html, &url, 1., true, viewport);
        if let Some(next) = &page.effects.navigation {
            if next != &url && (next.starts_with("https://") || next.starts_with("http://")) {
                url = next.clone();
                continue;
            }
        }
        return Ok(toby_display(page, &url));
    }
    Err("Demasiadas redirecciones".into())
}
