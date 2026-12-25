//! Hora local. La VM cuenta en UTC; los relojes que se ven, `Calendar` y
//! `TimeZone` por defecto le suman la diferencia de la zona del sistema.
//! Apagado (UTC) hasta que el programa llama a [`use_local_time`].

use std::sync::OnceLock;

static ZONE: OnceLock<String> = OnceLock::new();

/// Zonas con su regla POSIX, para sistemas sin base de datos de zonas.
const RULES: &[(&str, &str)] = &[
    ("Europe/Madrid", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Africa/Ceuta", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Atlantic/Canary", "WET0WEST,M3.5.0/1,M10.5.0"),
    ("Europe/Lisbon", "WET0WEST,M3.5.0/1,M10.5.0"),
    ("Europe/London", "GMT0BST,M3.5.0/1,M10.5.0"),
    ("Europe/Paris", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Europe/Berlin", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Europe/Rome", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("America/New_York", "EST5EDT,M3.2.0,M11.1.0"),
    ("America/Mexico_City", "CST6"),
    ("America/Bogota", "<-05>5"),
    ("America/Lima", "<-05>5"),
    ("America/Caracas", "<-04>4"),
    ("America/Argentina/Buenos_Aires", "<-03>3"),
    ("America/Sao_Paulo", "<-03>3"),
];

/// Activa la hora local. Con `zone`, usa la regla de esa zona (`false` si
/// no se conoce); sin ella, la zona del sistema anfitrión. Hay que llamarla
/// al arrancar, antes de crear hilos (cambia la variable `TZ`).
pub fn use_local_time(zone: Option<&str>) -> bool {
    unsafe extern "C" {
        fn tzset();
    }
    let name = match zone {
        Some(z) => {
            let Some((_, rule)) = RULES.iter().find(|(n, _)| *n == z) else { return false };
            unsafe { std::env::set_var("TZ", rule) };
            z.to_string()
        }
        None => std::fs::read_link("/etc/localtime")
            .ok()
            .and_then(|p| Some(p.to_str()?.split_once("zoneinfo/")?.1.to_string()))
            .unwrap_or_else(|| "GMT".into()),
    };
    unsafe { tzset() };
    ZONE.set(name).is_ok()
}

/// Identificador de la zona por defecto (`TimeZone.getDefault().getID()`).
pub(crate) fn zone_id() -> &'static str {
    ZONE.get().map_or("GMT", |z| z.as_str())
}

/// Minutos que hay que sumar a UTC en ese instante (segundos Unix).
pub(crate) fn offset_min(utc: i64) -> i32 {
    if ZONE.get().is_none() {
        return 0;
    }
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = utc as libc::time_t;
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() { 0 } else { (tm.tm_gmtoff / 60) as i32 }
}

/// La diferencia de ahora mismo como valor de `TZ` (POSIX, signo al revés),
/// para programas que no pueden leer las reglas de las zonas.
pub fn tz_value() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    posix(offset_min(now))
}

fn posix(min: i32) -> String {
    let (sign, turn) = if min < 0 { ('-', '+') } else { ('+', '-') };
    let (h, m) = (min.abs() / 60, min.abs() % 60);
    format!("<{sign}{h:02}{m:02}>{turn}{h:02}:{m:02}")
}

/// Segundos Unix desplazados a la hora local, para sacar hora y fecha.
pub(crate) fn local_secs(utc: u64) -> u64 {
    utc.saturating_add_signed(offset_min(utc as i64) as i64 * 60)
}

const ZONES: &str = "/usr/share/zoneinfo";

/// Reglas de una zona: cambios conocidos y, tras el último, la regla POSIX.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Zone {
    /// (instante, diferencia con UTC, parte de verano), en segundos.
    changes: Vec<(i64, i32, i32)>,
    first: i32,
    rule: Option<Rule>,
}

/// `CET-1CEST,M3.5.0,M10.5.0/3`.
#[derive(Debug, Clone, PartialEq)]
struct Rule {
    std: i32,
    /// Diferencia de verano, inicio y fin (mes, semana, día, segundos).
    dst: Option<(i32, [i32; 4], [i32; 4])>,
}

impl Rule {
    fn parse(text: &str) -> Option<Rule> {
        fn name(s: &str) -> Option<&str> {
            if let Some(r) = s.strip_prefix('<') { return Some(r.split_once('>')?.1); }
            let n = s.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(s.len());
            (n >= 3).then(|| &s[n..])
        }
        fn time(s: &str) -> Option<(i32, &str)> {
            let n = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, ':' | '+' | '-'))).unwrap_or(s.len());
            let (t, rest) = s.split_at(n);
            let mut secs = 0;
            for (part, unit) in t.trim_start_matches(['+', '-']).split(':').zip([3600, 60, 1]) { secs += part.parse::<i32>().ok()? * unit; }
            Some((if t.starts_with('-') { -secs } else { secs }, rest))
        }
        fn day(s: &str) -> Option<[i32; 4]> {
            let (d, t) = s.split_once('/').unwrap_or((s, "2"));
            let mut n = d.strip_prefix('M')?.split('.').map(|v| v.parse::<i32>().ok());
            Some([n.next()??, n.next()??, n.next()??, time(t)?.0])
        }
        let mut parts = text.split(',');
        let (std, rest) = time(name(parts.next()?)?)?;
        if rest.is_empty() { return Some(Rule { std: -std, dst: None }); }
        let rest = name(rest)?;
        let dst = if rest.is_empty() { 3600 - std } else { -time(rest)?.0 };
        Some(Rule { std: -std, dst: Some((dst, day(parts.next()?)?, day(parts.next()?)?)) })
    }

    fn at(&self, utc: i64) -> (i32, i32) {
        let Some((dst, from, to)) = self.dst else { return (self.std, 0) };
        // Año civil de la hora local de invierno.
        let days = (utc + self.std as i64).div_euclid(86_400);
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let year = yoe + era * 400 + (doy >= 306) as i64;
        let day_number = |y: i64, m: i32| {
            let y = y - (m <= 2) as i64;
            let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
            let doy = (153 * ((m + 9) % 12) as i64 + 2) / 5;
            era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
        };
        let start = |[m, week, wday, secs]: [i32; 4], offset: i32| {
            let first = day_number(year, m);
            let next = if m == 12 { day_number(year + 1, 1) } else { day_number(year, m + 1) };
            let mut d = first + (wday as i64 - (first + 4).rem_euclid(7)).rem_euclid(7) + (week as i64 - 1) * 7;
            while d >= next { d -= 7; }
            d * 86_400 + (secs - offset) as i64
        };
        let (a, b) = (start(from, self.std), start(to, dst));
        let summer = if a < b { utc >= a && utc < b } else { utc >= a || utc < b };
        if summer { (dst, dst - self.std) } else { (self.std, 0) }
    }
}

impl Zone {
    /// Archivo TZif, versión 2 o posterior.
    fn parse(data: &[u8]) -> Option<Zone> {
        let be = |at: usize| data.get(at..at + 4).map(|b| u32::from_be_bytes(b.try_into().unwrap()) as usize);
        let counts = |at: usize| -> Option<[usize; 6]> {
            if data.get(at..at + 4)? != b"TZif" { return None; }
            let mut n = [0; 6];
            for (i, v) in n.iter_mut().enumerate() { *v = be(at + 20 + i * 4)?; }
            Some(n)
        };
        let [ut, st, leap, times, types, chars] = counts(0)?;
        let second = 44 + times * 5 + types * 6 + chars + leap * 8 + st + ut;
        let [ut, st, leap, times, types, chars] = counts(second)?;
        let (at, kinds) = (second + 44, second + 44 + times * 9);
        let kind = |i: usize| -> Option<(i32, bool)> { Some((be(kinds + i * 6)? as u32 as i32, *data.get(kinds + i * 6 + 4)? != 0)) };
        let mut zone = Zone { first: (0..types).filter_map(kind).find(|k| !k.1).or_else(|| kind(0))?.0, ..Default::default() };
        let mut winter = zone.first;
        for i in 0..times {
            let t = i64::from_be_bytes(data.get(at + i * 8..at + i * 8 + 8)?.try_into().ok()?);
            let (offset, summer) = kind(*data.get(at + times * 8 + i)? as usize)?;
            if !summer { winter = offset; }
            // Con el invierno desconocido (cambio de zona en verano), una hora.
            let extra = if !summer { 0 } else if offset > winter { offset - winter } else { 3600 };
            zone.changes.push((t, offset, extra));
        }
        let foot = data.get(kinds + types * 6 + chars + leap * 12 + st + ut..)?;
        zone.rule = std::str::from_utf8(foot).ok().and_then(|f| Rule::parse(f.trim_matches('\n')));
        Some(zone)
    }

    /// Diferencia con UTC y parte de verano en ese instante.
    pub(crate) fn at(&self, utc: i64) -> (i32, i32) {
        let n = self.changes.partition_point(|c| c.0 <= utc);
        match (&self.rule, n) {
            (Some(rule), n) if n == self.changes.len() => rule.at(utc),
            (_, 0) => (self.first, 0),
            (_, n) => (self.changes[n - 1].1, self.changes[n - 1].2),
        }
    }

    /// Horario de verano (segundos) del año que sigue a ese instante.
    pub(crate) fn saves(&self, utc: i64) -> i32 {
        (0..12).map(|m| self.at(utc + m * 30 * 86_400).1).max().unwrap_or(0)
    }
}

/// Reglas de una zona por su nombre; `None` si no se conoce (GMT+2…).
pub(crate) fn zone(id: &str) -> Option<std::sync::Arc<Zone>> {
    static CACHE: std::sync::Mutex<Vec<(String, Option<std::sync::Arc<Zone>>)>> = std::sync::Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, z)) = cache.iter().find(|(n, _)| n == id) { return z.clone(); }
    let plain = !id.is_empty() && !id.starts_with('/') && !id.contains("..");
    let found = plain.then(|| std::fs::read(format!("{ZONES}/{id}")).ok()).flatten().and_then(|d| Zone::parse(&d))
        .or_else(|| RULES.iter().find(|(n, _)| *n == id).map(|(_, r)| Zone { rule: Rule::parse(r), ..Default::default() }))
        .map(std::sync::Arc::new);
    cache.push((id.to_string(), found.clone()));
    found
}

/// Nombres de zona, todos o los que hoy están a `raw_ms` de UTC en invierno.
pub(crate) fn zone_names(raw_ms: Option<i32>) -> Vec<String> {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        fn walk(dir: &std::path::Path, prefix: &str, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let Ok(name) = e.file_name().into_string() else { continue };
                // «posix» y «right» repiten el resto; con minúscula o punto no son zonas.
                if !name.starts_with(|c: char| c.is_ascii_uppercase()) || name.contains('.') { continue; }
                let full = format!("{prefix}{name}");
                if e.path().is_dir() { walk(&e.path(), &format!("{full}/"), out); } else if name != "Factory" { out.push(full); }
            }
        }
        let mut out = Vec::new();
        walk(std::path::Path::new(ZONES), "", &mut out);
        if out.is_empty() { out.extend(RULES.iter().map(|(n, _)| n.to_string())); }
        for own in ["GMT", "UTC"] { if !out.iter().any(|n| n == own) { out.push(own.into()); } }
        out.sort();
        out
    });
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    names.iter().filter(|n| raw_ms.is_none_or(|raw| zone(n).map_or(0, |z| { let (o, d) = z.at(now); o - d }) * 1000 == raw)).cloned().collect()
}

#[cfg(test)]
mod zone_tests {
    use super::*;

    #[test]
    fn posix_rules() {
        let madrid = Rule::parse("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        // 2026-03-29 01:00 UTC empieza el verano; 2026-10-25 01:00 UTC acaba.
        assert_eq!(madrid.at(1_774_745_999), (3600, 0));
        assert_eq!(madrid.at(1_774_746_000), (7200, 3600));
        assert_eq!(madrid.at(1_792_889_999), (7200, 3600));
        assert_eq!(madrid.at(1_792_890_000), (3600, 0));
        assert_eq!(Rule::parse("<-05>5").unwrap().at(0), (-18_000, 0));
        // Hemisferio sur: enero es verano.
        let sydney = Rule::parse("AEST-10AEDT,M10.1.0,M4.1.0/3").unwrap();
        assert_eq!(sydney.at(1_768_435_200), (39_600, 3600));
        assert_eq!(sydney.at(1_784_073_600), (36_000, 0));
    }

    #[test]
    fn posix_value() {
        assert_eq!((posix(60), posix(-210), posix(0)), ("<+0100>-01:00".into(), "<-0330>+03:30".into(), "<+0000>-00:00".into()));
    }

    #[test]
    fn known_zones() {
        for id in ["Europe/Madrid", "America/New_York"] {
            let z = zone(id).unwrap();
            assert_eq!(z.saves(1_774_746_000), 3600, "{id}");
        }
        assert!(zone("../../etc/passwd").is_none());
        assert!(zone_names(None).iter().any(|n| n == "Europe/Madrid"));
        assert!(zone_names(Some(3_600_000)).iter().any(|n| n == "Europe/Madrid"));
    }
}
