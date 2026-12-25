//! Prepara y comprueba una actualización en el PC:
//!   asteroid-ota clave PRIVADA                       crea la clave; imprime la pública
//!   asteroid-ota crear PRIVADA VERSION MIN_ARRANQUE NOTAS.txt CARPETA SALIDA
//!   asteroid-ota comprobar PUBLICA_HEX SALIDA
//! CARPETA tiene `init` y `apps/…`: solo lo que se puede publicar.
use asteroid_ota::json::quote;
use asteroid_ota::release::{good_path, open_manifest, tag_version};
use asteroid_ota::{hash_file, DEVICE, PREFIX};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::{env, fs};

type Any = Result<(), Box<dyn std::error::Error>>;

fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }
fn unhex(s: &str) -> Option<Vec<u8>> { (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect() }

fn key(path: &str) -> Result<Ed25519KeyPair, String> {
    Ed25519KeyPair::from_pkcs8(&fs::read(path).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}"))
}

fn files(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
    for e in fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() { files(&p, root, out)?; } else { out.push((p.strip_prefix(root).expect("dentro").to_string_lossy().into_owned(), p)); }
    }
    out.sort();
    Ok(())
}

fn run() -> Any {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["clave", path] => {
            use std::os::unix::fs::OpenOptionsExt;
            let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| "sin azar")?;
            // Nunca pisa una clave que ya exista.
            let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
            f.write_all(doc.as_ref())?;
            f.sync_all()?;
            println!("{}", hex(key(path)?.public_key().as_ref()));
        }
        ["publica", path] => println!("{}", hex(key(path)?.public_key().as_ref())),
        ["crear", private, version, min_boot, notes, from, to] => {
            let (version, min_boot): (u32, u32) = (version.parse()?, min_boot.parse()?);
            let (from, to, key) = (Path::new(from), Path::new(to), key(private)?);
            fs::create_dir(to)?;
            let mut list = Vec::new();
            files(from, from, &mut list)?;
            let mut lines = Vec::new();
            for (path, file) in &list {
                if !good_path(path) { return Err(format!("{path}: no se puede publicar con ese nombre").into()); }
                let (hash, size) = hash_file(file)?;
                let packed = miniz_oxide::deflate::compress_to_vec_zlib(&fs::read(file)?, 9);
                fs::write(to.join(format!("{hash}.z")), &packed)?;
                println!("{path}: {size} -> {}", packed.len());
                lines.push(format!("{{\"path\":{},\"sha256\":\"{hash}\",\"size\":{size},\"download\":{}}}", quote(path), packed.len()));
            }
            let json = format!("{{\n\"format\":1,\"device\":\"{DEVICE}\",\"version\":{version},\"min_boot\":{min_boot},\n\"notes\":{},\n\"files\":[\n{}\n]}}\n",
                quote(fs::read_to_string(notes)?.trim()), lines.join(",\n"));
            fs::write(to.join(format!("{PREFIX}{version}.json")), &json)?;
            fs::write(to.join(format!("{PREFIX}{version}.json.sig")), key.sign(json.as_bytes()).as_ref())?;
            check(key.public_key().as_ref(), to)?;
        }
        ["comprobar", public, dir] => check(&unhex(public).ok_or("clave pública no válida")?, Path::new(dir))?,
        _ => return Err("uso: asteroid-ota clave|publica|crear|comprobar … (ver src/main.rs)".into()),
    }
    Ok(())
}

/// Lo mismo que hará el móvil: firma, lista y cada archivo.
fn check(public: &[u8], dir: &Path) -> Any {
    let name = fs::read_dir(dir)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| n.ends_with(".json")).ok_or("sin manifiesto")?;
    let tag = name.trim_end_matches(".json");
    let m = open_manifest(&fs::read(dir.join(&name))?, &fs::read(dir.join(format!("{name}.sig")))?, public)?;
    if tag_version(tag) != Some(m.version) { return Err(format!("{tag} contiene la v{}", m.version).into()); }
    for f in &m.files {
        let packed = fs::read(dir.join(format!("{}.z", f.sha256)))?;
        let data = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&packed, f.size as usize).map_err(|e| format!("{}: {e}", f.path))?;
        let hash = hex(ring::digest::digest(&ring::digest::SHA256, &data).as_ref());
        if packed.len() as u64 != f.download || data.len() as u64 != f.size || hash != f.sha256 { return Err(format!("{} no coincide", f.path).into()); }
    }
    println!("BIEN: {tag}, {} archivos, {} bytes de descarga", m.files.len(), m.files.iter().map(|f| f.download).sum::<u64>());
    Ok(())
}

fn main() {
    if let Err(e) = run() { eprintln!("asteroid-ota: {e}"); std::process::exit(1); }
}
