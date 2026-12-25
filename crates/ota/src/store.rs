//! Las versiones descargadas, en `/data/android2rust/ota`: cada una en su
//! carpeta, sin tocar nunca el sistema de base.
use crate::release::{open_manifest, Item, Manifest};
use crate::{hash_file, hex};
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Arranques sin terminar que se le consienten a una versión.
const CHANCES: u32 = 2;
/// Espacio que siempre queda para las apps.
const SPARE: u64 = 200 << 20;

/// Trae una dirección desde el byte `from`. Entrega cada trozo con su sitio:
/// si el servidor no sabe continuar, empieza otra vez en 0.
pub trait Fetch {
    fn fetch(&self, url: &str, from: u64, sink: &mut dyn FnMut(u64, &[u8]) -> io::Result<()>) -> Result<(), String>;

    /// Un texto pequeño entero.
    fn small(&self, url: &str, limit: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        self.fetch(url, 0, &mut |at, b| {
            if at as usize != out.len() || out.len() + b.len() > limit { return Err(io::Error::other("respuesta demasiado grande")); }
            out.extend_from_slice(b);
            Ok(())
        })?;
        Ok(out)
    }
}

pub struct Store { base: PathBuf, ota: PathBuf }

/// Con qué versión hay que seguir arrancando.
#[derive(Debug, PartialEq, Eq)]
pub enum Boot {
    /// Con la del propio arranque.
    Own,
    Go { version: u32, init: PathBuf },
}

fn sync_dir(dir: &Path) -> io::Result<()> { File::open(dir)?.sync_all() }

/// Cambia un archivo de golpe: o está el de antes o el nuevo entero.
fn put(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    fs::rename(&tmp, path)?;
    path.parent().map_or(Ok(()), sync_dir)
}

impl Store {
    /// `base` es la carpeta del sistema (`…/android2rust`).
    pub fn new(base: &Path) -> Store { Store { base: base.into(), ota: base.join("ota") } }

    fn number(&self, name: &str) -> u32 {
        fs::read_to_string(self.ota.join(name)).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
    }

    fn set(&self, name: &str, v: u32) -> io::Result<()> {
        if v == 0 { return self.drop(name); }
        put(&self.ota.join(name), v.to_string().as_bytes())
    }

    fn drop(&self, name: &str) -> io::Result<()> {
        match fs::remove_file(self.ota.join(name)) {
            Ok(()) => sync_dir(&self.ota),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }

    pub fn dir(&self, version: u32) -> PathBuf { self.ota.join(format!("v{version}")) }

    /// La que arrancará la próxima vez; 0 si ninguna descargada.
    pub fn current(&self) -> u32 { self.number("current") }

    /// La que se tuvo que retirar porque no arrancaba.
    pub fn failed(&self) -> u32 { self.number("failed") }

    // ---- Arranque ----

    fn check(&self, version: u32, key: &[u8]) -> Result<PathBuf, String> {
        let dir = self.dir(version);
        let read = |n: &str| fs::read(dir.join(n)).map_err(|e| format!("{n}: {e}"));
        let m = open_manifest(&read("manifest.json")?, &read("manifest.sig")?, key)?;
        if m.version != version { return Err(format!("la carpeta v{version} contiene la v{}", m.version)); }
        for f in &m.files {
            let path = dir.join(&f.path);
            if fs::metadata(&path).map(|d| d.len()).ok() != Some(f.size) { return Err(format!("{} no está entero", f.path)); }
            if f.path == "init" && hash_file(&path).map_err(|e| e.to_string())?.0 != f.sha256 { return Err("el programa no es el firmado".into()); }
        }
        Ok(dir.join("init"))
    }

    /// Decide con qué versión seguir, siendo `own` la del arranque. Cuenta el
    /// intento: hace falta `healthy` para que la siguiente vez no cuente.
    pub fn choose(&self, own: u32, key: &[u8], say: &mut dyn FnMut(&str)) -> Boot {
        for _ in 0..3 {
            let version = self.current();
            if version == 0 { return Boot::Own; }
            if version <= own {
                say(&format!("la v{version} descargada ya no hace falta: el arranque es la v{own}"));
                let _ = self.set("current", 0);
                return Boot::Own;
            }
            let (tried, times) = self.attempts();
            let times = if tried == version { times } else { 0 };
            let bad = match self.check(version, key) {
                Err(e) => e,
                Ok(_) if times >= CHANCES => format!("{times} arranques sin terminar"),
                Ok(init) => {
                    // Sin poder contar el intento no habría vuelta atrás.
                    match put(&self.ota.join("attempts"), format!("{version} {}", times + 1).as_bytes()) {
                        Ok(()) => return Boot::Go { version, init },
                        Err(e) => { say(&format!("v{version} sin arrancar: {e}")); return Boot::Own; }
                    }
                }
            };
            let before = self.number("previous");
            let next = if before != version && before > own { before } else { 0 };
            say(&format!("v{version} retirada ({bad}); sigue la {}", if next == 0 { format!("v{own} del arranque") } else { format!("v{next}") }));
            // Primero la que vale: un corte aquí vuelve a pasar por lo mismo.
            if self.set("current", next).is_err() { return Boot::Own; }
            let _ = self.set("failed", version);
            let _ = self.drop("attempts");
            let _ = self.drop("previous");
        }
        Boot::Own
    }

    fn attempts(&self) -> (u32, u32) {
        let t = fs::read_to_string(self.ota.join("attempts")).unwrap_or_default();
        let mut w = t.split_whitespace().map(|n| n.parse().unwrap_or(0));
        (w.next().unwrap_or(0), w.next().unwrap_or(0))
    }

    /// Este arranque ha ido bien, o se apaga por las buenas.
    pub fn healthy(&self) { let _ = self.drop("attempts"); }

    // ---- Instalación ----

    /// Quita lo que ya no usa nadie, con `running` en marcha. Lo que está a medio
    /// bajar se queda: solo lo de `keep_partial`, o lo que sea más nuevo.
    pub fn clean(&self, running: u32, keep_partial: Option<u32>) {
        let keep = [running, self.current(), self.number("previous")];
        for e in fs::read_dir(&self.ota).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(v) = name.strip_prefix('v') else { continue };
            let (v, partial) = v.strip_suffix(".new").map_or((v, false), |v| (v, true));
            let Ok(v) = v.parse::<u32>() else { continue };
            let old = if partial { keep_partial.map_or(v <= running, |k| k != v) } else { !keep.contains(&v) };
            if old { let _ = fs::remove_dir_all(e.path()); }
        }
    }

    /// El mismo archivo, si ya está en el sistema o en otra versión.
    fn local(&self, f: &Item) -> Option<PathBuf> {
        let mut places = vec![self.base.join(if f.path == "init" { "android2rust-init" } else { &f.path })];
        for e in fs::read_dir(&self.ota).into_iter().flatten().flatten() { places.push(e.path().join(&f.path)); }
        places.into_iter().find(|p| {
            fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() == f.size) && hash_file(p).is_ok_and(|(h, _)| h == f.sha256)
        })
    }

    /// Lo que hay que descargar de verdad.
    pub fn missing<'a>(&self, m: &'a Manifest) -> Vec<&'a Item> { m.files.iter().filter(|f| self.local(f).is_none()).collect() }

    /// Descarga y deja lista `m`. Se puede repetir: sigue donde estaba.
    /// `free`: bytes libres. `progress`: bytes que van y que son.
    pub fn install(&self, m: &Manifest, raw: (&[u8], &[u8]), url: &dyn Fn(&str) -> Option<String>, net: &dyn Fetch, running: u32,
        free: u64, progress: &mut dyn FnMut(u64, u64) -> io::Result<()>) -> Result<(), String> {
        let say = |what: &str, e: io::Error| format!("{what}: {e}");
        fs::create_dir_all(&self.ota).map_err(|e| say("sin sitio para descargar", e))?;
        self.clean(running, Some(m.version));
        let new = self.ota.join(format!("v{}.new", m.version));
        let missing = self.missing(m);
        let total: u64 = missing.iter().map(|f| f.download).sum();
        let need = missing.iter().map(|f| f.download + f.size).sum::<u64>() + SPARE;
        if free < need { return Err(format!("faltan {} MB libres", (need - free).div_ceil(1 << 20))); }
        let mut before = 0;
        for f in &m.files {
            let to = new.join(&f.path);
            let dir = to.parent().expect("dentro de la carpeta");
            fs::create_dir_all(dir).map_err(|e| say(&f.path, e))?;
            if missing.contains(&f) {
                let address = url(&format!("{}.z", f.sha256)).ok_or(format!("la release no lleva {}", f.path))?;
                self.bring(f, &to, &address, net, &mut |n| progress(before + n, total))?;
                before += f.download;
            } else if !to.exists() {
                let from = self.local(f).ok_or(format!("{} ha cambiado mientras tanto", f.path))?;
                fs::hard_link(&from, &to).or_else(|_| fs::copy(&from, &to).and_then(|_| File::open(&to)?.sync_all())).map_err(|e| say(&f.path, e))?;
            }
            sync_dir(dir).map_err(|e| say(&f.path, e))?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(new.join("init"), fs::Permissions::from_mode(0o755)).map_err(|e| say("init", e))?;
        }
        put(&new.join("manifest.json"), raw.0).and_then(|_| put(&new.join("manifest.sig"), raw.1)).map_err(|e| say("manifiesto", e))?;
        let done = self.dir(m.version);
        let _ = fs::remove_dir_all(&done);
        fs::rename(&new, &done).and_then(|_| sync_dir(&self.ota)).map_err(|e| say("guardar", e))?;
        self.activate(m.version, running).map_err(|e| say("activar", e))
    }

    fn activate(&self, version: u32, running: u32) -> io::Result<()> {
        self.drop("attempts")?;
        if self.failed() == version { self.drop("failed")?; }
        // Solo se vuelve a una versión descargada; la del arranque ya está.
        self.set("previous", if self.dir(running).is_dir() { running } else { 0 })?;
        self.set("current", version)
    }

    fn bring(&self, f: &Item, to: &Path, url: &str, net: &dyn Fetch, progress: &mut dyn FnMut(u64) -> io::Result<()>) -> Result<(), String> {
        let err = |e: io::Error| format!("{}: {e}", f.path);
        let part = to.with_extension("part");
        let mut have = fs::metadata(&part).map_or(0, |m| m.len());
        if have > f.download { let _ = fs::remove_file(&part); have = 0; }
        if have < f.download {
            let mut out = OpenOptions::new().append(true).create(true).open(&part).map_err(err)?;
            let mut at = have;
            let got = net.fetch(url, have, &mut |place, data| {
                if place != at {
                    if place != 0 { return Err(io::Error::other("trozo fuera de sitio")); }
                    out.set_len(0)?;
                    at = 0;
                }
                if at + data.len() as u64 > f.download { return Err(io::Error::other("llega más de lo anunciado")); }
                out.write_all(data)?;
                at += data.len() as u64;
                progress(at)
            });
            // Lo que ha llegado sirve para continuar.
            let _ = out.sync_all();
            got.map_err(|e| format!("{}: {e}", f.path))?;
            if at != f.download { return Err(format!("{}: la descarga se ha cortado", f.path)); }
        }
        let tmp = to.with_extension("tmp");
        let done = unpack(&part, &tmp, f.size).map_err(err).and_then(|h| if h == f.sha256 { Ok(()) } else { Err(format!("{} ha llegado dañado", f.path)) });
        let _ = fs::remove_file(&part);
        if let Err(e) = done { let _ = fs::remove_file(&tmp); return Err(e); }
        fs::rename(&tmp, to).map_err(err)
    }
}

/// Descomprime (zlib) sin pasar nunca de `size`; devuelve la huella.
fn unpack(from: &Path, to: &Path, size: u64) -> io::Result<String> {
    let (mut src, mut dst) = (File::open(from)?, File::create(to)?);
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut state = InflateState::new_boxed(DataFormat::Zlib);
    let (mut input, mut output) = (vec![0u8; 64 << 10], vec![0u8; 256 << 10]);
    let (mut start, mut end, mut written) = (0, 0, 0u64);
    loop {
        if start == end { start = 0; end = src.read(&mut input)?; }
        let r = inflate(&mut state, &input[start..end], &mut output, MZFlush::None);
        start += r.bytes_consumed;
        written += r.bytes_written as u64;
        if written > size { return Err(io::Error::other("ocupa más de lo anunciado")); }
        ctx.update(&output[..r.bytes_written]);
        dst.write_all(&output[..r.bytes_written])?;
        match r.status {
            Ok(MZStatus::StreamEnd) => break,
            Ok(_) if r.bytes_consumed + r.bytes_written > 0 => {}
            _ => return Err(io::Error::other("no se puede descomprimir")),
        }
    }
    if written != size { return Err(io::Error::other("ocupa menos de lo anunciado")); }
    dst.sync_all()?;
    Ok(hex(ctx.finish().as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::release::tests::keys;
    use miniz_oxide::deflate::compress_to_vec_zlib;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    /// Servidor de mentira que se puede cortar.
    #[derive(Default)]
    struct Net { files: HashMap<String, Vec<u8>>, cut: Cell<Option<usize>>, resumes: Cell<bool>, asked: RefCell<Vec<(String, u64)>> }
    impl Fetch for Net {
        fn fetch(&self, url: &str, from: u64, sink: &mut dyn FnMut(u64, &[u8]) -> io::Result<()>) -> Result<(), String> {
            self.asked.borrow_mut().push((url.into(), from));
            let data = self.files.get(url).ok_or("404")?;
            let from = if self.resumes.get() { from as usize } else { 0 };
            for (i, b) in data[from..].chunks(100).enumerate() {
                if let Some(left) = self.cut.get() {
                    if left == 0 { self.cut.set(None); return Err("se corta".into()); }
                    self.cut.set(Some(left - 1));
                }
                sink((from + i * 100) as u64, b).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
    }

    struct Lab { root: PathBuf, store: Store, net: Net, key: Vec<u8> }
    impl Drop for Lab { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); } }

    fn noise(seed: u32, n: usize) -> Vec<u8> {
        let mut x = seed.wrapping_mul(2_654_435_761) | 1;
        (0..n).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect()
    }

    impl Lab {
        fn new(name: &str) -> Lab {
            let root = std::env::temp_dir().join(format!("a2r-ota-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("apps")).unwrap();
            fs::write(root.join("android2rust-init"), noise(65, 5000)).unwrap();
            fs::write(root.join("apps/a.apk"), noise(1, 3000)).unwrap();
            let net = Net::default();
            net.resumes.set(true);
            Lab { store: Store::new(&root), root, net, key: keys(1).1 }
        }

        /// Publica una versión con ese programa y esa app.
        fn publish(&mut self, version: u32, files: &[(&str, Vec<u8>)]) -> (Manifest, Vec<u8>, Vec<u8>) {
            let list: Vec<String> = files.iter().map(|(p, d)| {
                let z = compress_to_vec_zlib(d, 6);
                let h = hex(ring::digest::digest(&ring::digest::SHA256, d).as_ref());
                let line = format!(r#"{{"path":"{p}","sha256":"{h}","size":{},"download":{}}}"#, d.len(), z.len());
                self.net.files.insert(format!("{h}.z"), z);
                line
            }).collect();
            let raw = format!(r#"{{"format":1,"device":"galaxy-m11","version":{version},"min_boot":65,"notes":"","files":[{}]}}"#, list.join(",")).into_bytes();
            let sig = keys(1).0.sign(&raw).as_ref().to_vec();
            (open_manifest(&raw, &sig, &self.key).unwrap(), raw, sig)
        }

        fn install(&self, p: &(Manifest, Vec<u8>, Vec<u8>), running: u32) -> Result<(), String> {
            self.store.install(&p.0, (&p.1, &p.2), &|n| Some(n.to_string()), &self.net, running, 1 << 40, &mut |a, b| { assert!(a <= b); Ok(()) })
        }

        fn boot(&self) -> u32 {
            match self.store.choose(65, &self.key, &mut |_| {}) { Boot::Own => 65, Boot::Go { version, init } => { assert!(init.is_file()); version } }
        }
    }

    #[test]
    fn downloads_only_what_changed_and_boots_it() {
        let mut lab = Lab::new("cambia");
        assert_eq!(lab.boot(), 65);
        let p = lab.publish(66, &[("init", noise(66, 9000)), ("apps/a.apk", noise(1, 3000)), ("apps/b/base.apk", noise(2, 700))]);
        lab.install(&p, 65).unwrap();
        assert_eq!(lab.net.asked.borrow().len(), 2, "a.apk ya estaba");
        assert_eq!(fs::read(lab.store.dir(66).join("apps/a.apk")).unwrap(), noise(1, 3000));
        assert_eq!(fs::read(lab.root.join("android2rust-init")).unwrap(), noise(65, 5000), "la base no se toca");
        assert_eq!(lab.boot(), 66);
        lab.store.healthy();
        for _ in 0..5 { assert_eq!(lab.boot(), 66); lab.store.healthy(); }
    }

    #[test]
    fn an_interrupted_download_continues() {
        for resumes in [true, false] {
            let mut lab = Lab::new(if resumes { "sigue" } else { "repite" });
            lab.net.resumes.set(resumes);
            let p = lab.publish(66, &[("init", noise(66, 9000))]);
            lab.net.cut.set(Some(40));
            assert!(lab.install(&p, 65).is_err());
            assert_eq!(lab.boot(), 65, "a medias no cuenta");
            lab.install(&p, 65).unwrap();
            assert_eq!(lab.net.asked.borrow()[1].1, 4000);
            assert_eq!(fs::read(lab.store.dir(66).join("init")).unwrap(), noise(66, 9000));
            assert_eq!(lab.boot(), 66);
        }
    }

    #[test]
    fn damaged_or_huge_files_never_get_in() {
        let mut lab = Lab::new("dañado");
        let p = lab.publish(66, &[("init", noise(66, 9000))]);
        let name = format!("{}.z", p.0.files[0].sha256);
        let good = lab.net.files[&name].clone();
        let mut bad = good.clone();
        bad[4000] ^= 1;
        let mut long = good.clone();
        long.extend([0; 500]);
        let mut bomb = compress_to_vec_zlib(&vec![0; 5_000_000], 9);
        bomb.resize(good.len(), 0);
        for data in [bad, long, bomb, good[..5000].to_vec()] {
            lab.net.files.insert(name.clone(), data);
            assert!(lab.install(&p, 65).is_err());
            assert_eq!(lab.boot(), 65);
        }
        lab.net.files.insert(name, good);
        let _ = lab.install(&p, 65).or_else(|_| lab.install(&p, 65)).unwrap();
        assert_eq!(lab.boot(), 66);
    }

    #[test]
    fn two_unfinished_boots_go_back() {
        let mut lab = Lab::new("atras");
        let a = lab.publish(66, &[("init", noise(66, 2000))]);
        lab.install(&a, 65).unwrap();
        assert_eq!(lab.boot(), 66);
        lab.store.healthy();
        let b = lab.publish(67, &[("init", noise(67, 2000))]);
        lab.install(&b, 66).unwrap();
        assert_eq!([lab.boot(), lab.boot(), lab.boot()], [67, 67, 66], "dos intentos y vuelve");
        assert_eq!(lab.store.failed(), 67);
        lab.store.healthy();
        assert_eq!(lab.boot(), 66);
        // Si también falla, queda la del arranque.
        assert_eq!([lab.boot(), lab.boot()], [66, 65]);
        assert_eq!(lab.boot(), 65);
    }

    #[test]
    fn one_cut_boot_is_forgiven_and_tampering_is_not() {
        let mut lab = Lab::new("toca");
        let p = lab.publish(66, &[("init", noise(66, 2000))]);
        lab.install(&p, 65).unwrap();
        assert_eq!([lab.boot(), lab.boot()], [66, 66]);
        lab.store.healthy();
        let init = lab.store.dir(66).join("init");
        fs::write(&init, noise(9, 2000)).unwrap();
        assert_eq!(lab.boot(), 65);
        // Un arranque más nuevo (instalado por TWRP) manda sobre lo descargado.
        lab.install(&p, 65).unwrap();
        assert_eq!(lab.store.choose(66, &lab.key, &mut |_| {}), Boot::Own);
        assert_eq!(lab.boot(), 65);
    }

    /// Un corte de luz en cada escritura: nunca queda una mezcla.
    #[test]
    fn leftovers_of_a_power_cut_do_not_boot() {
        let mut lab = Lab::new("corte");
        let p = lab.publish(66, &[("init", noise(66, 2000)), ("apps/b.apk", noise(3, 400))]);
        lab.install(&p, 65).unwrap();
        let (dir, ota) = (lab.store.dir(66), lab.root.join("ota"));
        // Antes de renombrar la carpeta.
        fs::remove_file(ota.join("current")).unwrap();
        fs::rename(&dir, ota.join("v66.new")).unwrap();
        assert_eq!(lab.boot(), 65);
        lab.install(&p, 65).unwrap();
        // Entre la carpeta y la activación.
        fs::remove_file(ota.join("current")).unwrap();
        assert_eq!(lab.boot(), 65);
        lab.install(&p, 65).unwrap();
        // Archivos vacíos o a medias.
        fs::write(ota.join("attempts"), "").unwrap();
        assert_eq!(lab.boot(), 66);
        lab.store.healthy();
        fs::write(dir.join("apps/b.apk"), "corto").unwrap();
        assert_eq!(lab.boot(), 65);
        fs::write(ota.join("current"), "").unwrap();
        assert_eq!(lab.boot(), 65);
    }

    #[test]
    fn says_how_much_space_is_missing() {
        let mut lab = Lab::new("espacio");
        let p = lab.publish(66, &[("init", noise(66, 2000))]);
        let r = lab.store.install(&p.0, (&p.1, &p.2), &|n| Some(n.into()), &lab.net, 65, 1000, &mut |_, _| Ok(()));
        assert!(r.unwrap_err().contains("faltan 201 MB"));
        assert!(lab.net.asked.borrow().is_empty());
    }
}
