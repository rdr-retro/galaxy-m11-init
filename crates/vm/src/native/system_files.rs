//! Ficheros de `/system` que el código nativo lee por su cuenta: la lista de
//! tipos de letra y los propios tipos. Son los que ya lleva ASTEROID.
use std::path::Path;

const FONTS: [(&str, &[u8]); 7] = [
    ("Roboto-Regular.ttf", include_bytes!("../../assets/fonts/Roboto-Regular.ttf")),
    ("Roboto-Medium.ttf", include_bytes!("../../assets/fonts/Roboto-Medium.ttf")),
    ("Roboto-Bold.ttf", include_bytes!("../../assets/fonts/Roboto-Bold.ttf")),
    ("NotoSerif-Regular.ttf", include_bytes!("../../assets/fonts/NotoSerif-Regular-Subset.ttf")),
    ("NotoSerif-Italic.ttf", include_bytes!("../../assets/fonts/NotoSerif-Italic-Subset.ttf")),
    ("DroidSansMono.ttf", include_bytes!("../../assets/fonts/DroidSansMono.ttf")),
    ("NotoSansSymbols.ttf", include_bytes!("../../assets/fonts/NotoSansSymbols-Subset.ttf")),
];

/// Escrituras que no caben en ASTEROID: se usan las del equipo, si las tiene.
const HOST: [(&str, &str, &str); 3] = [
    ("NotoSansCJK-Regular.ttc", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "ja"),
    ("NotoSansArabic-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf", "und-Arab"),
    ("NotoColorEmoji.ttf", "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf", "und-Zsye"),
];

fn families(host: &[(&str, &str)]) -> String {
    let mut x = String::from(r#"<?xml version="1.0" encoding="utf-8"?>
<familyset version="23">
  <family name="sans-serif">
    <font weight="400" style="normal">Roboto-Regular.ttf</font>
    <font weight="500" style="normal">Roboto-Medium.ttf</font>
    <font weight="700" style="normal">Roboto-Bold.ttf</font>
  </family>
  <alias name="sans-serif-medium" to="sans-serif" weight="500" />
  <alias name="arial" to="sans-serif" />
  <alias name="helvetica" to="sans-serif" />
  <alias name="tahoma" to="sans-serif" />
  <alias name="verdana" to="sans-serif" />
  <family name="serif">
    <font weight="400" style="normal">NotoSerif-Regular.ttf</font>
    <font weight="400" style="italic">NotoSerif-Italic.ttf</font>
  </family>
  <alias name="times" to="serif" />
  <alias name="times new roman" to="serif" />
  <alias name="georgia" to="serif" />
  <family name="monospace">
    <font weight="400" style="normal">DroidSansMono.ttf</font>
  </family>
  <alias name="sans-serif-monospace" to="monospace" />
  <alias name="monaco" to="monospace" />
  <family>
    <font weight="400" style="normal">NotoSansSymbols.ttf</font>
  </family>
"#);
    for (file, lang) in host {
        x += &format!("  <family lang=\"{lang}\">\n    <font weight=\"400\" style=\"normal\">{file}</font>\n  </family>\n");
    }
    x + "</familyset>\n"
}

/// Deja en `root` (el `/system` de las apps) los tipos de letra y su lista.
pub fn install(root: &Path) -> std::io::Result<()> {
    let (fonts, etc) = (root.join("fonts"), root.join("etc"));
    std::fs::create_dir_all(&fonts)?;
    std::fs::create_dir_all(&etc)?;
    let write = |p: &Path, data: &[u8]| -> std::io::Result<()> {
        if std::fs::metadata(p).is_ok_and(|m| m.len() == data.len() as u64) { return Ok(()); }
        // De una vez, por si otra app los está leyendo.
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, p)
    };
    for (name, data) in FONTS { write(&fonts.join(name), data)?; }
    let mut host = Vec::new();
    for (name, from, lang) in HOST {
        if !Path::new(from).exists() { continue; }
        let link = fonts.join(name);
        if std::fs::read_link(&link).ok().as_deref() != Some(Path::new(from)) {
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(from, &link)?;
        }
        host.push((name, lang));
    }
    write(&etc.join("fonts.xml"), families(&host).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_font_exists() {
        let root = std::env::temp_dir().join(format!("asteroid-system-{}", std::process::id()));
        install(&root).unwrap();
        install(&root).unwrap();
        let xml = std::fs::read_to_string(root.join("etc/fonts.xml")).unwrap();
        let mut n = 0;
        for l in xml.lines().filter(|l| l.contains("<font ")) {
            let name = l.split('>').nth(1).unwrap().split('<').next().unwrap();
            assert!(root.join("fonts").join(name).exists(), "{name}");
            n += 1;
        }
        assert!(n >= 7);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
