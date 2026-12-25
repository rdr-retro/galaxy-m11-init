//! Qué es una actualización nuestra y qué no.
use crate::json::Json;
use crate::{DEVICE, PREFIX};
use ring::signature::{UnparsedPublicKey, ED25519};

/// Número de versión de una etiqueta con el nombre exacto.
pub fn tag_version(tag: &str) -> Option<u32> {
    let n = tag.strip_prefix(PREFIX)?;
    (!n.is_empty() && n.len() <= 6 && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())).then(|| n.parse().ok())?
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// `init` o `apps/…`.
    pub path: String,
    pub sha256: String,
    pub size: u64,
    /// Lo que ocupa comprimido.
    pub download: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub version: u32,
    pub min_boot: u32,
    pub notes: String,
    pub files: Vec<Item>,
}

const MAX_FILE: u64 = 400 << 20;
const MAX_FILES: usize = 200;

/// Solo `init`, `apps/x.apk` y `apps/x/y.apk`, con nombres sencillos.
pub fn good_path(path: &str) -> bool {
    if path == "init" { return true; }
    let plain = |s: &str| !s.is_empty() && s.len() <= 80 && !s.starts_with('.')
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b));
    let Some(rest) = path.strip_prefix("apps/") else { return false };
    let parts: Vec<&str> = rest.split('/').collect();
    parts.len() <= 2 && parts.iter().all(|p| plain(p)) && parts.last().is_some_and(|p| p.len() > 4 && p.ends_with(".apk"))
}

/// El manifiesto, si la firma es nuestra y todo lo que dice cuadra.
pub fn open_manifest(bytes: &[u8], signature: &[u8], key: &[u8]) -> Result<Manifest, String> {
    UnparsedPublicKey::new(&ED25519, key).verify(bytes, signature).map_err(|_| "la firma no es válida")?;
    let j = std::str::from_utf8(bytes).ok().and_then(Json::parse).ok_or("el manifiesto no se entiende")?;
    let int = |j: &Json, k: &str| j.get(k).and_then(Json::int);
    let small = |k: &str| int(&j, k).and_then(|v| u32::try_from(v).ok()).ok_or(format!("falta {k}"));
    if int(&j, "format") != Some(1) { return Err("formato desconocido".into()); }
    if j.get("device").and_then(Json::text) != Some(DEVICE) { return Err("es para otro aparato".into()); }
    let mut files: Vec<Item> = Vec::new();
    for f in j.get("files").map(Json::list).unwrap_or_default() {
        let text = |k: &str| f.get(k).and_then(Json::text).map(str::to_string);
        let (Some(path), Some(sha256), Some(size), Some(download)) = (text("path"), text("sha256"), int(f, "size"), int(f, "download"))
            else { return Err("archivo incompleto en la lista".into()) };
        if !good_path(&path) { return Err(format!("ruta no permitida: {path:?}")); }
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) { return Err(format!("{path}: huella no válida")); }
        if size == 0 || size > MAX_FILE || download == 0 || download > MAX_FILE { return Err(format!("{path}: tamaño no válido")); }
        if files.iter().any(|g| g.path == path) { return Err(format!("{path} está repetido")); }
        files.push(Item { path, sha256, size, download });
    }
    if files.len() > MAX_FILES || !files.iter().any(|f| f.path == "init") { return Err("lista de archivos no válida".into()); }
    Ok(Manifest { version: small("version")?, min_boot: small("min_boot")?, notes: j.get("notes").and_then(Json::text).unwrap_or("").into(), files })
}

/// Una release de GitHub con el nombre y los archivos que esperamos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub version: u32,
    pub tag: String,
    /// Nombre y dirección de cada archivo.
    pub assets: Vec<(String, String)>,
}

impl Candidate {
    pub fn url(&self, name: &str) -> Option<&str> { self.assets.iter().find(|(n, _)| n == name).map(|(_, u)| u.as_str()) }
}

/// Las que merece la pena mirar en una página de releases, de mayor a menor.
/// Borradores, preliminares y las de cualquier otro nombre no cuentan.
pub fn candidates(page: &str, newer_than: u32) -> Option<Vec<Candidate>> {
    let j = Json::parse(page)?;
    if !matches!(j, Json::List(_)) { return None; }
    let mut out: Vec<Candidate> = j.list().iter().filter_map(|r| {
        let no = |k: &str| r.get(k) == Some(&Json::Bool(false));
        if !no("draft") || !no("prerelease") { return None; }
        let tag = r.get("tag_name")?.text()?;
        let version = tag_version(tag).filter(|v| *v > newer_than)?;
        let assets = r.get("assets")?.list().iter()
            .filter_map(|a| Some((a.get("name")?.text()?.to_string(), a.get("browser_download_url")?.text()?.to_string())))
            .filter(|(_, u)| u.starts_with("https://"))
            .collect();
        let c = Candidate { version, tag: tag.into(), assets };
        (c.url(&format!("{tag}.json")).is_some() && c.url(&format!("{tag}.json.sig")).is_some()).then_some(c)
    }).collect();
    out.sort_by_key(|c| std::cmp::Reverse(c.version));
    Some(out)
}

/// Último control: que el manifiesto sea el de esa release y sirva aquí.
pub fn accept(c: &Candidate, m: &Manifest, running: u32, boot: u32) -> Result<(), String> {
    if m.version != c.version { return Err(format!("dice ser la v{} y la etiqueta es v{}", m.version, c.version)); }
    if m.version <= running { return Err("no es más nueva que la instalada".into()); }
    if m.min_boot > boot { return Err(format!("necesita instalar antes la v{} desde TWRP", m.min_boot)); }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    pub(crate) fn keys(seed: u8) -> (Ed25519KeyPair, Vec<u8>) {
        let k = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
        let public = k.public_key().as_ref().to_vec();
        (k, public)
    }

    fn json(device: &str, version: u32, path: &str) -> String {
        format!(r#"{{"format":1,"device":"{device}","version":{version},"min_boot":65,"notes":"a\nñ","files":[{{"path":"init","sha256":"{0}","size":10,"download":5}},{{"path":"{path}","sha256":"{0}","size":10,"download":5}}]}}"#, "ab".repeat(32))
    }

    #[test]
    fn only_the_exact_name_counts() {
        assert_eq!(tag_version("asteroid-ota-galaxy-m11-v66"), Some(66));
        for bad in ["v66", "asteroid-ota-galaxy-m11-v", "asteroid-ota-galaxy-m11-v066", "asteroid-ota-galaxy-m11-v66-beta", "asteroid-ota-galaxy-m11-v+6",
            "asteroid-ota-galaxy-m12-v66", "Asteroid-ota-galaxy-m11-v66", " asteroid-ota-galaxy-m11-v66", "asteroid-ota-galaxy-m11-v66\n", "asteroid-ota-galaxy-m11-v99999999999"] {
            assert_eq!(tag_version(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn paths_stay_inside() {
        for ok in ["init", "apps/z17-wifi.apk", "apps/3dmark/base.apk"] { assert!(good_path(ok), "{ok}"); }
        for bad in ["", "/init", "init/x", "apps/", "apps/../init.apk", "apps/a/../b.apk", "apps/a/b/c.apk", "apps//a.apk", "apps/.a.apk", "apps/.apk", "apps/A.apk", "data/x.apk", "apps/a.txt", "apps/a b.apk", "apps/a\0.apk"] {
            assert!(!good_path(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_manifest_needs_our_signature_and_sense() {
        let (k, public) = keys(1);
        let open = |text: &str| open_manifest(text.as_bytes(), k.sign(text.as_bytes()).as_ref(), &public);
        let good = json(DEVICE, 66, "apps/a.apk");
        let m = open(&good).unwrap();
        assert_eq!((m.version, m.min_boot, m.notes.as_str(), m.files.len()), (66, 65, "a\nñ", 2));
        // Firma de otro, y contenido cambiado después de firmar.
        assert!(open_manifest(good.as_bytes(), keys(2).0.sign(good.as_bytes()).as_ref(), &public).is_err());
        assert!(open_manifest(good.replace("66", "67").as_bytes(), k.sign(good.as_bytes()).as_ref(), &public).is_err());
        for bad in [json("galaxy-m12", 66, "apps/a.apk"), json(DEVICE, 66, "apps/../../init.apk"), json(DEVICE, 66, "init"), good.replace("\"format\":1", "\"format\":2"),
            good.replace("\"size\":10", "\"size\":999999999999"), good.replace("abab", "ABAB"), good.replace("\"init\"", "\"apps/b.apk\""), format!("{good}x"),
            good.replace("\"version\":66", "\"version\":66,\"version\":70")] {
            assert!(open(&bad).is_err(), "{bad}");
        }
    }

    fn release(tag: &str, extra: &str, assets: &[String]) -> String {
        let list: Vec<String> = assets.iter().map(|a| format!(r#"{{"name":"{a}","browser_download_url":"https://e.org/{a}"}}"#)).collect();
        format!(r#"{{"tag_name":"{tag}",{extra},"assets":[{}]}}"#, list.join(","))
    }

    #[test]
    fn other_releases_are_ignored() {
        let normal = r#""draft":false,"prerelease":false"#;
        let full = |v: u32| vec![format!("{PREFIX}{v}.json"), format!("{PREFIX}{v}.json.sig")];
        let page = format!("[{}]", [
            release("escritorio-1.0", normal, &["apk-run.zip".into()]),
            release(&format!("{PREFIX}66"), normal, &full(66)),
            release(&format!("{PREFIX}70"), r#""draft":true,"prerelease":false"#, &full(70)),
            release(&format!("{PREFIX}71"), r#""draft":false,"prerelease":true"#, &full(71)),
            release(&format!("{PREFIX}72"), normal, &full(72)[..1]),
            release(&format!("{PREFIX}73-rc1"), normal, &full(73)),
            release(&format!("{PREFIX}67"), normal, &full(67)),
            release(&format!("{PREFIX}64"), normal, &full(64)),
        ].join(","));
        let found = |from| candidates(&page, from).unwrap().iter().map(|c| c.version).collect::<Vec<_>>();
        assert_eq!(found(65), [67, 66]);
        assert_eq!(found(67), [0u32; 0]);
        assert_eq!(candidates(r#"{"message":"API rate limit exceeded"}"#, 1), None);
    }

    #[test]
    fn number_age_and_boot_must_match() {
        let c = Candidate { version: 66, tag: format!("{PREFIX}66"), assets: vec![] };
        let m = |version, min_boot| Manifest { version, min_boot, notes: String::new(), files: vec![] };
        assert!(accept(&c, &m(66, 65), 65, 65).is_ok());
        assert!(accept(&c, &m(67, 65), 65, 65).is_err());
        assert!(accept(&c, &m(66, 65), 66, 65).is_err());
        assert!(accept(&c, &m(66, 66), 65, 65).is_err());
    }
}
