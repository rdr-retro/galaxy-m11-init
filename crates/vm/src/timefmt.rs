//! `android.text.format.Time` y `DateUtils` (perfil Android 17), escritos a
//! partir de su documentación pública: campos sueltos, normalización de
//! calendario gregoriano, día juliano y textos de fechas.

use crate::{localtime, Outcome, Vm, VmError};

const TIME: &str = "Landroid/text/format/Time;";
const DATE_UTILS: &str = "Landroid/text/format/DateUtils;";
const STR: &str = "Ljava/lang/String;";
/// Día juliano del 1 de enero de 1970.
const EPOCH_JULIAN: i64 = 2_440_588;
const FIELDS: [&str; 9] = ["year", "month", "monthDay", "hour", "minute", "second", "weekDay", "yearDay", "isDst"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// Fecha y hora de pared. `month` va de 0 a 11 y `week_day` 0 es domingo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct Civil { year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64 }

/// `DateFormat.getBestDateTimePattern`: ordena los campos como el idioma.
pub(crate) fn best_pattern(skeleton: &str, spanish: bool) -> String {
    let run = |set: &str| skeleton.chars().filter(|c| set.contains(*c)).collect::<String>();
    let (week, day, month, year) = (run("Ec"), run("d"), run("ML"), run("y"));
    let (hour, minute, second) = (run("HhKkj"), run("m"), run("s"));
    let hour = hour.replace('j', "H");
    let named = month.len() >= 3;
    let mut date = if spanish {
        let sep = if named { " 'de' " } else { "/" };
        [day, month, year].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(sep)
    } else if named {
        let md = [month, day].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ");
        [md, year].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")
    } else {
        [month, day, year].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/")
    };
    if !week.is_empty() {
        date = if date.is_empty() { week } else { format!("{week}, {date}") };
    }
    let mut time = [hour.clone(), minute, second].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(":");
    if hour.contains(['h', 'K']) { time.push_str(" a"); }
    [date, time].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

/// `DateFormat.format`: patrón de fecha en hora local.
pub(crate) fn format_pattern(pattern: &str, ms: i64, spanish: bool) -> String {
    const MESES: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
    const DIAS: [&str; 7] = ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"];
    let secs = ms.div_euclid(1000);
    let c = Civil::from_secs(secs + offset("", secs));
    let (months, days) = if spanish { (&MESES, &DIAS) } else { (&MONTHS, &DAYS) };
    let short = |s: &str| s.chars().take(3).collect::<String>();
    let mut out = String::new();
    let mut it = pattern.chars().peekable();
    while let Some(ch) = it.next() {
        if ch == '\'' {
            // '' es una comilla; si no, texto literal hasta la siguiente.
            if it.next_if_eq(&'\'').is_some() { out.push('\''); continue; }
            while let Some(q) = it.next() {
                if q == '\'' && it.next_if_eq(&'\'').is_none() { break; }
                out.push(q);
            }
            continue;
        }
        let mut n = 1;
        while it.next_if_eq(&ch).is_some() { n += 1; }
        let num = |v: i64| if n >= 2 { format!("{v:02}") } else { v.to_string() };
        let h12 = (c.hour + 11) % 12 + 1;
        out.push_str(&match ch {
            'd' => num(c.day),
            'E' | 'c' => { let d = days[c.week_day() as usize]; if n >= 4 { d.into() } else { short(d) } }
            'M' | 'L' => { let m = months[c.month as usize]; match n { 1 | 2 => num(c.month + 1), 3 => short(m), _ => m.into() } }
            'y' => if n == 2 { format!("{:02}", c.year.rem_euclid(100)) } else { c.year.to_string() },
            'k' | 'H' => num(c.hour), 'h' | 'K' => num(h12), 'm' => num(c.minute), 's' => num(c.second),
            'a' | 'A' => match (spanish, c.hour < 12) { (true, true) => "a. m.", (true, false) => "p. m.", (_, true) => "AM", _ => "PM" }.into(),
            other => other.to_string().repeat(n),
        });
    }
    out
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let (year, month) = (year + month.div_euclid(12), month.rem_euclid(12) + 1);
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468 + day - 1
}

impl Civil {
    fn from_secs(secs: i64) -> Civil {
        let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 2 } else { mp - 10 };
        Civil {
            year: yoe + era * 400 + i64::from(month < 2), month, day: doy - (153 * mp + 2) / 5 + 1,
            hour: rest / 3600, minute: rest / 60 % 60, second: rest % 60,
        }
    }
    fn secs(&self) -> i64 {
        days_from_civil(self.year, self.month, self.day) * 86_400 + self.hour * 3600 + self.minute * 60 + self.second
    }
    fn week_day(&self) -> i64 { (days_from_civil(self.year, self.month, self.day) + 4).rem_euclid(7) }
    fn year_day(&self) -> i64 { days_from_civil(self.year, self.month, self.day) - days_from_civil(self.year, 0, 1) }
    /// Semana ISO: la primera es la que tiene el primer jueves del año.
    fn week_number(&self) -> i64 {
        let days = days_from_civil(self.year, self.month, self.day);
        let thursday = Civil::from_secs((days + 3 - (days + 3).rem_euclid(7)) * 86_400);
        thursday.year_day() / 7 + 1
    }
}

fn is_utc(zone: &str) -> bool {
    matches!(zone, "UTC" | "GMT" | "Etc/UTC" | "Etc/GMT" | "Z")
}

/// Segundos de diferencia con UTC. Solo se conocen UTC y la zona del sistema.
fn offset(zone: &str, utc: i64) -> i64 {
    if is_utc(zone) { 0 } else { i64::from(localtime::offset_min(utc)) * 60 }
}

fn strftime(fmt: &str, c: &Civil, zone: &str) -> String {
    let mut out = String::new();
    let mut it = fmt.chars();
    let h12 = (c.hour + 11) % 12 + 1;
    let (month, day) = (MONTHS[c.month as usize], DAYS[c.week_day() as usize]);
    while let Some(ch) = it.next() {
        if ch != '%' { out.push(ch); continue; }
        let mut k = it.next().unwrap_or('%');
        // Modificadores de relleno y mayúsculas.
        let mut flag = ' ';
        while matches!(k, '-' | '_' | '^' | '0') { flag = k; k = it.next().unwrap_or('%'); }
        let two = |v: i64| match flag { '-' => format!("{v}"), '_' => format!("{v:2}"), _ => format!("{v:02}") };
        let text = match k {
            'Y' => c.year.to_string(), 'y' => two(c.year.rem_euclid(100)), 'C' => two(c.year / 100),
            'm' => two(c.month + 1), 'd' => two(c.day), 'e' => format!("{:2}", c.day),
            'H' => two(c.hour), 'k' => format!("{:2}", c.hour), 'I' => two(h12), 'l' => format!("{h12:2}"),
            'M' => two(c.minute), 'S' => two(c.second), 'j' => format!("{:03}", c.year_day() + 1),
            'B' => month.into(), 'b' | 'h' => month[..3].into(), 'A' => day.into(), 'a' => day[..3].into(),
            'p' => if c.hour < 12 { "AM" } else { "PM" }.into(), 'P' => if c.hour < 12 { "am" } else { "pm" }.into(),
            'w' => c.week_day().to_string(), 'u' => ((c.week_day() + 6) % 7 + 1).to_string(), 'V' => two(c.week_number()),
            'F' => format!("{}-{:02}-{:02}", c.year, c.month + 1, c.day), 'D' => format!("{:02}/{:02}/{:02}", c.month + 1, c.day, c.year % 100),
            'T' => format!("{:02}:{:02}:{:02}", c.hour, c.minute, c.second), 'R' => format!("{:02}:{:02}", c.hour, c.minute),
            'Z' => zone.into(), 'n' => "\n".into(), 't' => "\t".into(), '%' => "%".into(),
            other => format!("%{other}"),
        };
        out.push_str(&if flag == '^' { text.to_uppercase() } else { text });
    }
    out
}

/// `DateUtils.formatDateRange` con las mismas banderas públicas.
fn date_range(a: Civil, b: Civil, flags: i32, this_year: i64) -> String {
    let has = |f: i32| flags & f != 0;
    let (time, weekday, no_day) = (has(0x1), has(0x2), has(0x20));
    let date = has(0x10) || no_day || (!time && !weekday);
    let year = date && !has(0x8) && (has(0x4) || a.year != this_year || b.year != this_year);
    let short_month = has(0x1_0000 | 0x8_0000);
    let short_day = has(0x8000 | 0x8_0000);
    let day_text = |c: &Civil| {
        let mut parts = Vec::new();
        let name = DAYS[c.week_day() as usize];
        if weekday { parts.push(if short_day { &name[..3] } else { name }.to_string()); }
        if date {
            let m = MONTHS[c.month as usize];
            let m = if short_month { &m[..3] } else { m };
            parts.push(if no_day { m.to_string() } else { format!("{m} {}", c.day) });
        }
        if year {
            // "December 2026", pero "December 22, 2026".
            if no_day { let last = parts.pop().unwrap_or_default(); parts.push(format!("{last} {}", c.year)); } else { parts.push(c.year.to_string()); }
        }
        parts.join(", ")
    };
    let time_text = |c: &Civil| if has(0x80) { format!("{:02}:{:02}", c.hour, c.minute) } else {
        format!("{}:{:02} {}", (c.hour + 11) % 12 + 1, c.minute, if c.hour < 12 { "AM" } else { "PM" })
    };
    let full = |c: &Civil| match (day_text(c), time) {
        (d, false) => d,
        (d, true) if d.is_empty() => time_text(c),
        (d, true) => format!("{d}, {}", time_text(c)),
    };
    let same_day = (a.year, a.month, a.day) == (b.year, b.month, b.day);
    if a == b || (!time && (same_day || day_text(&a) == day_text(&b))) { return full(&a); }
    if same_day { return format!("{} – {}", full(&a), time_text(&b)); }
    format!("{} – {}", full(&a), full(&b))
}

impl Vm {
    fn time_zone(&self, h: u32) -> String {
        let z = self.obj_field(h, TIME, "timezone", STR);
        self.string_value(z).filter(|z| !z.is_empty()).unwrap_or(localtime::zone_id()).to_string()
    }

    fn time_read(&self, h: u32) -> Civil {
        let f = |n: &str| i64::from(self.obj_field(h, TIME, n, "I") as i32);
        let all_day = self.obj_field(h, TIME, "allDay", "Z") != 0;
        let t = |n: &str| if all_day { 0 } else { f(n) };
        Civil { year: f("year"), month: f("month"), day: f("monthDay"), hour: t("hour"), minute: t("minute"), second: t("second") }
    }

    fn time_utc(&self, h: u32) -> i64 {
        let local = self.time_read(h).secs();
        let zone = self.time_zone(h);
        // La diferencia se mira en el instante real, no en la hora de pared.
        let guess = local - offset(&zone, local);
        local - offset(&zone, guess)
    }

    fn time_write(&mut self, h: u32, utc: i64) {
        let zone = self.time_zone(h);
        let off = offset(&zone, utc);
        let c = Civil::from_secs(utc + off);
        let winter = offset(&zone, days_from_civil(c.year, 0, 1) * 86_400).min(offset(&zone, days_from_civil(c.year, 6, 1) * 86_400));
        let values = [c.year, c.month, c.day, c.hour, c.minute, c.second, c.week_day(), c.year_day(), i64::from(off > winter)];
        for (name, v) in FIELDS.iter().zip(values) { self.set_obj_field(h, TIME, name, "I", v as i32 as u32); }
        self.set_obj_field(h, TIME, "gmtoff", "J", off as u32);
        self.set_obj_field(h, TIME, "gmtoff#hi", "J", (off >> 32) as u32);
    }

    /// `None`: el método no es de estas clases.
    pub(crate) fn time_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let wide = |i: usize| (u64::from(a(i)) | u64::from(a(i + 1)) << 32) as i64;
        let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let int = |v: i64| Some(Ok(Outcome::ReturnInt(v as i32)));
        let void = Some(Ok(Outcome::ReturnVoid));
        if declaring == DATE_UTILS {
            let text = match name {
                "getDayOfWeekString" | "getMonthString" => {
                    let day = name == "getDayOfWeekString";
                    // Calendar.SUNDAY es 1; los meses empiezan en 0.
                    let full = if day { DAYS.get((a(0) as usize).wrapping_sub(1)) } else { MONTHS.get(a(0) as usize) }.copied().unwrap_or("");
                    match a(1) as i32 {
                        50 => full.get(..1), 40 if day => full.get(..2), 40 => full.get(..1), 20 | 30 => full.get(..3), _ => Some(full),
                    }.unwrap_or(full).to_string()
                }
                "getAMPMString" => if a(0) == 0 { "AM" } else { "PM" }.to_string(),
                "isToday" => {
                    let today = |s: i64| (s + offset("", s)).div_euclid(86_400);
                    return int(i64::from(today(wide(0).div_euclid(1000)) == today(now())));
                }
                "formatElapsedTime" => {
                    let s = wide(args.len().saturating_sub(2)).max(0);
                    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
                }
                "formatDateTime" | "formatDateRange" => {
                    let range = name == "formatDateRange";
                    let base = if sig.contains("Ljava/util/Formatter;J") { 2 } else { 1 };
                    let start = wide(base).div_euclid(1000);
                    let end = if range { wide(base + 2).div_euclid(1000) } else { start };
                    let at = base + if range { 4 } else { 2 };
                    let flags = a(at) as i32;
                    let zone = if flags & 0x2000 != 0 { "UTC".to_string() } else { self.string_value(a(at + 1)).unwrap_or("").to_string() };
                    let civil = |s: i64| Civil::from_secs(s + offset(&zone, s));
                    // Un final a medianoche cierra el día anterior.
                    let end = if flags & 1 == 0 && end > start && civil(end).secs().rem_euclid(86_400) == 0 { end - 1 } else { end };
                    let text = date_range(civil(start), civil(end), flags, civil(now()).year);
                    if base == 2 {
                        let r = (|| {
                            let (fmt, value) = (self.alloc_string("%s"), self.alloc_string(&text));
                            let list = self.alloc_array("[Ljava/lang/Object;", 1)?;
                            self.array_set_at(list, 0, u64::from(value))?;
                            self.call_instance(a(1), "format", "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/util/Formatter;", &[a(1), fmt, list])
                        })();
                        return Some(r);
                    }
                    text
                }
                _ => return None,
            };
            let h = self.alloc_string(&text);
            return Some(Ok(Outcome::ReturnObject(h)));
        }
        if declaring != TIME { return None; }
        match (name, sig) {
            ("<init>", _) => {
                if sig == "(Landroid/text/format/Time;)V" { return self.time_call(TIME, recv, args, sig, "set"); }
                let zone = if sig == "()V" { self.alloc_string(localtime::zone_id()) } else { a(1) };
                self.set_obj_field(recv, TIME, "timezone", STR, zone);
                self.set_obj_field(recv, TIME, "year", "I", 1970);
                self.set_obj_field(recv, TIME, "monthDay", "I", 1);
                self.set_obj_field(recv, TIME, "isDst", "I", -1i32 as u32);
                void
            }
            ("setToNow", _) => { self.time_write(recv, now()); void }
            ("set", "(J)V") => {
                self.set_obj_field(recv, TIME, "allDay", "Z", 0);
                self.time_write(recv, wide(1).div_euclid(1000));
                void
            }
            ("set", "(Landroid/text/format/Time;)V") => {
                for n in FIELDS { let v = self.obj_field(a(1), TIME, n, "I"); self.set_obj_field(recv, TIME, n, "I", v); }
                for (n, t) in [("allDay", "Z"), ("gmtoff", "J"), ("gmtoff#hi", "J"), ("timezone", STR)] {
                    let v = self.obj_field(a(1), TIME, n, t);
                    self.set_obj_field(recv, TIME, n, t, v);
                }
                void
            }
            ("set", _) => {
                // (día, mes, año) o (s, min, h, día, mes, año).
                let names: &[&str] = if args.len() == 4 { &["monthDay", "month", "year"] } else { &["second", "minute", "hour", "monthDay", "month", "year"] };
                self.set_obj_field(recv, TIME, "allDay", "Z", u32::from(args.len() == 4));
                for n in ["second", "minute", "hour", "weekDay", "yearDay"] { self.set_obj_field(recv, TIME, n, "I", 0); }
                for (i, n) in names.iter().enumerate() { self.set_obj_field(recv, TIME, n, "I", a(i + 1)); }
                self.set_obj_field(recv, TIME, "isDst", "I", -1i32 as u32);
                void
            }
            ("toMillis", _) => Some(Ok(Outcome::ReturnWide(self.time_utc(recv) * 1000))),
            ("normalize", _) => {
                let t = self.time_utc(recv);
                self.time_write(recv, t);
                Some(Ok(Outcome::ReturnWide(t * 1000)))
            }
            ("switchTimezone", _) | ("clear", _) => {
                let t = self.time_utc(recv);
                self.set_obj_field(recv, TIME, "timezone", STR, a(1));
                if name == "clear" {
                    for n in FIELDS { self.set_obj_field(recv, TIME, n, "I", 0); }
                    self.set_obj_field(recv, TIME, "allDay", "Z", 0);
                } else {
                    self.time_write(recv, t);
                }
                void
            }
            ("setJulianDay", _) => {
                let c = Civil::from_secs((i64::from(a(1) as i32) - EPOCH_JULIAN) * 86_400);
                for (n, v) in [("year", c.year), ("month", c.month), ("monthDay", c.day), ("hour", 0), ("minute", 0), ("second", 0)] {
                    self.set_obj_field(recv, TIME, n, "I", v as u32);
                }
                self.set_obj_field(recv, TIME, "allDay", "Z", 0);
                let t = self.time_utc(recv);
                self.time_write(recv, t);
                Some(Ok(Outcome::ReturnWide(t * 1000)))
            }
            ("getJulianDay", _) => int((wide(0).div_euclid(1000) + wide(2)).div_euclid(86_400) + EPOCH_JULIAN),
            ("getWeekNumber", _) => int(self.time_read(recv).week_number()),
            ("getActualMaximum", _) => {
                let c = self.time_read(recv);
                int(match a(1) {
                    1 | 2 => 59, 3 => 23, 5 => 11, 6 => 2037, 7 => 6,
                    4 => days_from_civil(c.year, c.month + 1, 1) - days_from_civil(c.year, c.month, 1),
                    8 => days_from_civil(c.year + 1, 0, 1) - days_from_civil(c.year, 0, 1) - 1,
                    _ => 0,
                })
            }
            ("compare", _) => int(self.time_utc(a(0)).cmp(&self.time_utc(a(1))) as i64),
            ("before", _) => int(i64::from(self.time_utc(recv) < self.time_utc(a(1)))),
            ("after", _) => int(i64::from(self.time_utc(recv) > self.time_utc(a(1)))),
            ("format" | "format2445" | "format3339" | "toString" | "getCurrentTimezone", _) => {
                let zone = if recv != 0 && name != "getCurrentTimezone" { self.time_zone(recv) } else { localtime::zone_id().to_string() };
                let civil = |vm: &Self| { let c = vm.time_read(recv); Civil::from_secs(c.secs()) };
                let text = match name {
                    "getCurrentTimezone" => zone,
                    "format" => { let f = self.string_value(a(1)).unwrap_or("").to_string(); strftime(&f, &civil(self), &zone) }
                    "format3339" => strftime(if a(1) != 0 { "%Y-%m-%d" } else { "%Y-%m-%dT%H:%M:%S.000" }, &civil(self), &zone),
                    _ => {
                        let day = self.obj_field(recv, TIME, "allDay", "Z") != 0;
                        let mut s = strftime(if day { "%Y%m%d" } else { "%Y%m%dT%H%M%S" }, &civil(self), &zone);
                        if !day && is_utc(&zone) { s.push('Z'); }
                        s
                    }
                };
                let h = self.alloc_string(&text);
                Some(Ok(Outcome::ReturnObject(h)))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_follow_the_language() {
        let p = super::best_pattern("EEEEdMMMM", true);
        assert_eq!(p, "EEEE, d 'de' MMMM");
        assert_eq!(super::best_pattern("EEEEdMMMM", false), "EEEE, MMMM d");
        assert_eq!(super::best_pattern("EHmm", true), "E HH:mm".replace("HH", "H"));
        assert_eq!(super::best_pattern("yMd", false), "M/d/y");
        // 2026-12-23 12:00 UTC: el mismo día en cualquier zona habitual.
        let ms = 1_798_027_200_000;
        assert_eq!(super::format_pattern(&p, ms, true), "miércoles, 23 de diciembre");
        assert_eq!(super::format_pattern("EEE, MMM d yyyy 'o''clock'", ms, false), "Wed, Dec 23 2026 o'clock");
    }

    #[test]
    fn calendar_arithmetic() {
        let c = Civil { year: 2026, month: 11, day: 22, hour: 23, minute: 30, second: 5 };
        assert_eq!(c.secs(), 1_797_982_205);
        assert_eq!(Civil::from_secs(c.secs()), c);
        assert_eq!((c.week_day(), c.year_day(), c.week_number()), (2, 355, 52));
        // El 1 de enero de 2027 es viernes: sigue en la semana 53 de 2026.
        assert_eq!(Civil { year: 2027, month: 0, day: 1, ..Default::default() }.week_number(), 53);
        // Día 0 de marzo de un bisiesto.
        assert_eq!(Civil::from_secs(Civil { year: 2024, month: 2, day: 0, ..Default::default() }.secs()).day, 29);
        assert_eq!(strftime("%a, %b %-d %Y %I:%M %p", &c, "UTC"), "Tue, Dec 22 2026 11:30 PM");
    }

    #[test]
    fn ranges_read_naturally() {
        let a = Civil { year: 2026, month: 11, day: 22, hour: 9, ..Default::default() };
        let b = Civil { hour: 10, ..a };
        assert_eq!(date_range(a, a, 0x4 | 0x20, 2026), "December 2026");
        assert_eq!(date_range(a, b, 0x1 | 0x80, 2026), "09:00 – 10:00");
        assert_eq!(date_range(a, Civil { day: 24, ..a }, 0x10 | 0x8_0000, 2026), "Dec 22 – Dec 24");
    }

    #[test]
    fn time_object_normalizes_and_uses_julian_days() {
        let mut vm = Vm::empty();
        let utc = vm.alloc_string("UTC");
        let t = vm.alloc_object(TIME).unwrap();
        vm.time_call(TIME, t, &[t, utc], "(Ljava/lang/String;)V", "<init>");
        vm.time_call(TIME, t, &[t, 32, 11, 2026], "(III)V", "set");
        assert!(matches!(vm.time_call(TIME, t, &[t, 1], "(Z)J", "normalize"), Some(Ok(Outcome::ReturnWide(1_798_761_600_000)))));
        assert_eq!((vm.obj_field(t, TIME, "year", "I"), vm.obj_field(t, TIME, "month", "I"), vm.obj_field(t, TIME, "monthDay", "I")), (2027, 0, 1));
        vm.time_call(TIME, t, &[t, EPOCH_JULIAN as u32 + 1], "(I)J", "setJulianDay");
        assert_eq!((vm.obj_field(t, TIME, "year", "I"), vm.obj_field(t, TIME, "monthDay", "I"), vm.obj_field(t, TIME, "weekDay", "I")), (1970, 2, 5));
    }
}
