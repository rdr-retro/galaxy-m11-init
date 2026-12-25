//! Batería y cargador del equipo donde corre ASTEROID: Linux, Windows y macOS.
//!
//! Solo cuenta la batería que alimenta al propio equipo. Un sobremesa no
//! tiene, aunque lleve un ratón inalámbrico o un SAI conectados.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Power {
    /// Carga, de 0 a 100; con varias baterías, la del conjunto.
    pub level: u8,
    /// Cargador conectado, aunque ya no cargue por estar llena o limitada.
    pub plugged: bool,
    /// La carga está subiendo.
    pub charging: bool,
}

/// Estado actual, o `None` si el equipo no tiene batería.
pub fn read() -> Option<Power> { host::read() }

#[cfg(any(target_os = "linux", target_os = "android"))]
mod host {
    pub fn read() -> Option<super::Power> { super::read_sysfs(std::path::Path::new("/sys/class/power_supply")) }
}

/// La clase `power_supply` del núcleo de Linux, igual en toda distribución.
pub fn read_sysfs(root: &std::path::Path) -> Option<Power> {
    struct Cell { percent: f64, stored: Option<(bool, f64, f64)> }
    let mut cells: Vec<Cell> = Vec::new();
    let mut supply: Option<bool> = None;
    let (mut charging, mut fed) = (false, false);
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let read = |name: &str| std::fs::read_to_string(entry.path().join(name)).map(|s| s.trim().to_ascii_lowercase()).unwrap_or_default();
        let number = |name: &str| read(name).parse::<f64>().ok();
        // Ratones, teclados, mandos y auriculares.
        if read("scope") == "device" { continue; }
        if read("type") != "battery" {
            // Cargadores: red, USB, inalámbrico. Un SAI no lo es.
            if read("type") != "ups" {
                if let Some(on) = number("online") { supply = Some(supply.unwrap_or(false) || on > 0.0); }
            }
            continue;
        }
        if read("present") == "0" { continue; }
        let pair = |energy: bool, now: &str, full: &str| Some((energy, number(now)?, number(full).filter(|f| *f > 0.0)?));
        let stored = pair(true, "energy_now", "energy_full").or_else(|| pair(false, "charge_now", "charge_full"));
        let percent = number("capacity")
            .or_else(|| stored.map(|(_, now, full)| now * 100.0 / full))
            .or(match read("capacity_level").as_str() {
                "full" => Some(100.0),
                "high" => Some(80.0),
                "normal" => Some(60.0),
                "low" => Some(15.0),
                "critical" => Some(5.0),
                _ => None,
            });
        let Some(percent) = percent else { continue };
        let status = read("status");
        charging |= status == "charging";
        fed |= matches!(status.as_str(), "charging" | "full" | "not charging");
        cells.push(Cell { percent: percent.clamp(0.0, 100.0), stored });
    }
    if cells.is_empty() { return None; }
    // Varias baterías pesan según su tamaño, si todas miden en lo mismo.
    let sizes: Vec<_> = cells.iter().filter_map(|c| c.stored).collect();
    let level = if cells.len() > 1 && sizes.len() == cells.len() && sizes.iter().all(|s| s.0 == sizes[0].0) {
        sizes.iter().map(|s| s.1).sum::<f64>() * 100.0 / sizes.iter().map(|s| s.2).sum::<f64>()
    } else {
        cells.iter().map(|c| c.percent).sum::<f64>() / cells.len() as f64
    };
    // Hay portátiles que no declaran el cargador USB-C: vale el estado.
    let plugged = supply.map_or(fed, |on| on || charging);
    Some(Power { level: level.round().clamp(0.0, 100.0) as u8, plugged, charging })
}

/// Campos de `SYSTEM_POWER_STATUS`; `ups`: la batería es de un SAI.
#[cfg_attr(not(windows), allow(dead_code))]
fn from_windows(ac_line: u8, flag: u8, percent: u8, ups: bool) -> Option<Power> {
    const CHARGING: u8 = 8;
    const NO_BATTERY: u8 = 128;
    // 255 es «desconocido» en los tres campos.
    if ups || flag & NO_BATTERY != 0 || percent > 100 { return None; }
    let charging = flag & CHARGING != 0;
    Some(Power { level: percent, plugged: ac_line == 1 || charging, charging })
}

#[cfg(windows)]
mod host {
    #[repr(C)]
    #[derive(Default)]
    struct SystemPowerStatus { ac_line: u8, flag: u8, percent: u8, saver: u8, life: u32, full_life: u32 }

    /// `SYSTEM_POWER_CAPABILITIES`: 76 bytes alineados a 4.
    #[repr(C)]
    struct Capabilities([u32; 19]);
    /// Desplazamiento de `BatteriesAreShortTerm`.
    const SHORT_TERM: usize = 31;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
    }
    #[link(name = "powrprof")]
    extern "system" {
        fn GetPwrCapabilities(capabilities: *mut Capabilities) -> u8;
    }

    pub fn read() -> Option<super::Power> {
        let mut s = SystemPowerStatus::default();
        // SAFETY: estructura del tamaño y forma que documenta Windows.
        if unsafe { GetSystemPowerStatus(&mut s) } == 0 { return None; }
        let mut c = Capabilities([0; 19]);
        // SAFETY: lo mismo; si falla, queda a cero.
        let known = unsafe { GetPwrCapabilities(&mut c) } != 0;
        let ups = known && c.0[SHORT_TERM / 4].to_ne_bytes()[SHORT_TERM % 4] != 0;
        super::from_windows(s.ac_line, s.flag, s.percent, ups)
    }
}

#[cfg(target_os = "macos")]
mod host {
    use std::ffi::{c_char, c_void, CStr};
    type Ref = *const c_void;

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> Ref;
        fn IOPSCopyPowerSourcesList(info: Ref) -> Ref;
        fn IOPSGetPowerSourceDescription(info: Ref, source: Ref) -> Ref;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFArrayGetCount(array: Ref) -> isize;
        fn CFArrayGetValueAtIndex(array: Ref, index: isize) -> Ref;
        fn CFDictionaryGetValue(dictionary: Ref, key: Ref) -> Ref;
        fn CFStringCreateWithCString(allocator: Ref, text: *const c_char, encoding: u32) -> Ref;
        fn CFNumberGetValue(number: Ref, kind: isize, out: *mut c_void) -> u8;
        fn CFBooleanGetValue(boolean: Ref) -> u8;
        fn CFEqual(a: Ref, b: Ref) -> u8;
        fn CFRelease(object: Ref);
    }
    const UTF8: u32 = 0x0800_0100;
    const SINT32: isize = 3;

    /// Objeto que hay que soltar (regla «Create/Copy» de Core Foundation).
    struct Owned(Ref);
    impl Owned {
        fn new(object: Ref) -> Option<Owned> { (!object.is_null()).then_some(Owned(object)) }
        // SAFETY (toda la implementación): `text` acaba en cero.
        fn text(text: &CStr) -> Option<Owned> { Owned::new(unsafe { CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), UTF8) }) }
    }
    impl Drop for Owned {
        // SAFETY: nunca es nulo y es nuestro.
        fn drop(&mut self) { unsafe { CFRelease(self.0) } }
    }

    pub fn read() -> Option<super::Power> {
        // SAFETY: claves y tipos de IOPSKeys.h; los valores «Get» viven lo que
        // `info`, que se suelta al salir, y ningún nulo llega a una función.
        unsafe {
            let info = Owned::new(IOPSCopyPowerSourcesInfo())?;
            let list = Owned::new(IOPSCopyPowerSourcesList(info.0))?;
            for i in 0..CFArrayGetCount(list.0) {
                let source = IOPSGetPowerSourceDescription(info.0, CFArrayGetValueAtIndex(list.0, i));
                if source.is_null() { continue; }
                let get = |key: &CStr| {
                    let value = CFDictionaryGetValue(source, Owned::text(key)?.0);
                    (!value.is_null()).then_some(value)
                };
                let is = |key: &CStr, text: &CStr| get(key).zip(Owned::text(text)).is_some_and(|(v, t)| CFEqual(v, t.0) != 0);
                let flag = |key: &CStr| get(key).map(|v| CFBooleanGetValue(v) != 0);
                let number = |key: &CStr| {
                    let mut n = 0i32;
                    (CFNumberGetValue(get(key)?, SINT32, (&mut n as *mut i32).cast()) != 0).then_some(n)
                };
                // «UPS» es un SAI; los accesorios Bluetooth no salen aquí.
                if !is(c"Type", c"InternalBattery") || flag(c"Is Present") == Some(false) { continue; }
                let Some(now) = number(c"Current Capacity") else { continue };
                let full = number(c"Max Capacity").filter(|m| *m > 0).unwrap_or(100);
                let charging = flag(c"Is Charging").unwrap_or(false);
                return Some(super::Power {
                    level: (now as f64 * 100.0 / full as f64).round().clamp(0.0, 100.0) as u8,
                    plugged: charging || is(c"Power Source State", c"AC Power"),
                    charging,
                });
            }
            None
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", windows)))]
mod host {
    pub fn read() -> Option<super::Power> { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree(std::path::PathBuf);
    impl Tree {
        fn new(name: &str) -> Tree {
            let root = std::env::temp_dir().join(format!("asteroid-power-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&root).unwrap();
            Tree(root)
        }
        fn put(&self, device: &str, files: &[(&str, &str)]) -> &Tree {
            std::fs::create_dir_all(self.0.join(device)).unwrap();
            for (name, text) in files { std::fs::write(self.0.join(device).join(name), format!("{text}\n")).unwrap(); }
            self
        }
        fn read(&self) -> Option<Power> { read_sysfs(&self.0) }
    }
    impl Drop for Tree { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn power(level: u8, plugged: bool, charging: bool) -> Option<Power> { Some(Power { level, plugged, charging }) }

    #[test]
    fn desktop_has_no_battery() {
        let t = Tree::new("sobremesa");
        assert_eq!(t.read(), None);
        assert_eq!(read_sysfs(&t.0.join("no-existe")), None);
        t.put("AC", &[("type", "Mains"), ("online", "1")])
            .put("raton", &[("type", "Battery"), ("scope", "Device"), ("capacity", "16"), ("status", "Discharging")])
            .put("sai", &[("type", "UPS"), ("capacity", "100"), ("online", "1")])
            .put("BAT1", &[("type", "Battery"), ("present", "0")]);
        assert_eq!(t.read(), None);
    }

    #[test]
    fn laptop_plugged_and_unplugged() {
        let t = Tree::new("portatil");
        t.put("BAT0", &[("type", "Battery"), ("present", "1"), ("capacity", "57"), ("status", "Discharging")]).put("AC", &[("type", "Mains"), ("online", "0")]);
        assert_eq!(t.read(), power(57, false, false));
        t.put("AC", &[("online", "1")]).put("BAT0", &[("status", "Charging")]);
        assert_eq!(t.read(), power(57, true, true));
        // Llena, o con la carga limitada al 80 %: enchufado sin cargar.
        t.put("BAT0", &[("status", "Not charging")]);
        assert_eq!(t.read(), power(57, true, false));
        // Cargador USB-C que el núcleo no declara.
        t.put("AC", &[("online", "0")]).put("BAT0", &[("status", "Charging")]);
        assert_eq!(t.read(), power(57, true, true));
    }

    #[test]
    fn odd_batteries() {
        let t = Tree::new("raras");
        t.put("battery", &[("type", "Battery"), ("status", "Full"), ("capacity", "104")]);
        assert_eq!(t.read(), power(100, true, false), "sin cargador declarado vale el estado");
        t.put("battery", &[("type", "Battery"), ("status", "Discharging"), ("capacity", ""), ("charge_now", "1000"), ("charge_full", "4000")]);
        assert_eq!(t.read(), power(25, false, false));
        t.put("battery", &[("charge_now", ""), ("capacity_level", "Low")]);
        assert_eq!(t.read(), power(15, false, false));
        // Dos baterías: la grande pesa más.
        let t = Tree::new("dos");
        t.put("BAT0", &[("type", "Battery"), ("capacity", "100"), ("energy_now", "20"), ("energy_full", "20")])
            .put("BAT1", &[("type", "Battery"), ("capacity", "50"), ("energy_now", "30"), ("energy_full", "60")]);
        assert_eq!(t.read(), power(63, false, false));
        t.put("BAT1", &[("energy_now", "")]);
        assert_eq!(t.read(), power(75, false, false));
    }

    #[test]
    fn windows_fields() {
        assert_eq!(from_windows(1, 128, 255, false), None, "sobremesa");
        assert_eq!(from_windows(255, 255, 255, false), None, "sin datos");
        assert_eq!(from_windows(1, 1, 100, true), None, "SAI");
        assert_eq!(from_windows(0, 0, 45, false), power(45, false, false));
        assert_eq!(from_windows(1, 8, 45, false), power(45, true, true));
        assert_eq!(from_windows(1, 1, 100, false), power(100, true, false));
    }

    /// En cualquier sistema: la llamada real no falla y da valores válidos.
    #[test]
    fn this_computer_answers() {
        let now = read();
        println!("este equipo: {now:?}");
        if let Some(p) = now { assert!(p.level <= 100 && (p.plugged || !p.charging)); }
    }
}
