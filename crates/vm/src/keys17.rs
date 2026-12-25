//! `KeyEvent` de Android 17: tiempos, repeticiones, teclas de control y el
//! carácter que escribe cada tecla en un teclado inglés, el de serie.
use super::*;

const EV: &str = "Landroid/view/KeyEvent;";
const SHIFT: i32 = 0x1;
const ALT: i32 = 0x2;
const SYM: i32 = 0x4;
const CTRL: i32 = 0x1000;
const META: i32 = 0x10000;
const CAPS: i32 = 0x10_0000;
const NUM: i32 = 0x20_0000;

/// Carácter de una tecla, sin y con mayúsculas.
fn typed(code: i32) -> Option<(char, char)> {
    Some(match code {
        7..=16 => {
            let k = (code - 7) as usize;
            (b"0123456789"[k] as char, b")!@#$%^&*("[k] as char)
        }
        29..=54 => { let c = b'a' + (code - 29) as u8; (c as char, c.to_ascii_uppercase() as char) }
        17 => ('*', '*'), 18 => ('#', '#'), 77 => ('@', '@'), 81 => ('+', '+'),
        55 => (',', '<'), 56 => ('.', '>'), 62 => (' ', ' '), 61 => ('\t', '\t'), 66 | 160 => ('\n', '\n'),
        68 => ('`', '~'), 69 => ('-', '_'), 70 => ('=', '+'), 71 => ('[', '{'), 72 => (']', '}'),
        73 => ('\\', '|'), 74 => (';', ':'), 75 => ('\'', '"'), 76 => ('/', '?'),
        144..=153 => { let c = (b'0' + (code - 144) as u8) as char; (c, c) }
        154 => ('/', '/'), 155 => ('*', '*'), 156 => ('-', '-'), 157 => ('+', '+'), 158 => ('.', '.'),
        _ => return None,
    })
}

/// Lo que da `getUnicodeChar`: 0 si la tecla no escribe nada.
pub(crate) fn unicode(code: i32, meta: i32) -> i32 {
    if meta & (CTRL | META | ALT) != 0 { return 0; }
    typed(code).map_or(0, |(plain, shifted)| {
        let up = (meta & SHIFT != 0) ^ (meta & CAPS != 0 && plain.is_ascii_lowercase());
        (if up { shifted } else { plain }) as i32
    })
}

/// Tecla y mayúsculas que escriben `c`.
pub(crate) fn key_for(c: char) -> Option<(i32, i32)> {
    (7..=76).filter(|k| !matches!(k, 17 | 18)).chain([77, 81]).find_map(|k| match typed(k)? {
        (p, _) if p == c => Some((k, 0)),
        (_, s) if s == c => Some((k, SHIFT)),
        _ => None,
    })
}

/// SHIFT, ALT y CTRL valen también con la tecla izquierda o derecha.
fn normal(meta: i32) -> i32 {
    let mut m = meta;
    if m & 0xc0 != 0 { m |= SHIFT; }
    if m & 0x30 != 0 { m |= ALT; }
    if m & 0x6000 != 0 { m |= CTRL; }
    if m & 0x6_0000 != 0 { m |= META; }
    m & (SHIFT | ALT | SYM | CTRL | META | 0x8)
}

impl Vm {
    pub(crate) fn register_keys17(&mut self) {
        let Some(class) = self.classes.get_mut(EV) else { return };
        let mut add = |name: &str, sig: &str, flags: u32| {
            if class.methods.iter().any(|m| m.name == name && m.signature == sig) { return; }
            class.methods.push(MethodInfo { name: name.into(), access_flags: flags, signature: sig.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) });
        };
        for n in 2..=7 { add("<init>", &format!("(JJII{})V", "I".repeat(n - 2)), 1); }
        add("<init>", &format!("({EV})V"), 1);
        add("<init>", "(JLjava/lang/String;II)V", 1);
        for n in ["getAction", "getKeyCode", "getRepeatCount", "getMetaState", "getModifiers", "getUnicodeChar", "getFlags", "getScanCode", "getDeviceId", "getSource"] { add(n, "()I", 1); }
        for n in ["getEventTime", "getDownTime"] { add(n, "()J", 1); }
        for n in ["isShiftPressed", "isAltPressed", "isSymPressed", "isCtrlPressed", "isMetaPressed", "isCapsLockOn", "isNumLockOn", "isFunctionPressed", "isPrintingKey", "isSystem", "hasNoModifiers", "isCanceled", "isLongPress"] { add(n, "()Z", 1); }
        add("hasModifiers", "(I)Z", 1);
        add("getUnicodeChar", "(I)I", 1);
        add("getCharacters", "()Ljava/lang/String;", 1);
        add("getDeadChar", "(II)I", 9);
        for n in ["isModifierKey", "isGamepadButton"] { add(n, "(I)Z", 9); }
        add("changeAction", &format!("({EV}I){EV}"), 9);
    }

    pub(crate) fn keys17_dispatch(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = a(0);
        let int = |v: i32| Some(Ok(Outcome::ReturnInt(v)));
        let get = |vm: &Vm, h: u32, f: &str| vm.obj_field(h, EV, f, "I") as i32;
        match name {
            "isModifierKey" => return int(matches!(a(0), 59 | 60 | 57 | 58 | 113 | 114 | 117 | 118 | 63 | 78 | 119) as i32),
            "isGamepadButton" => return int((matches!(a(0), 96..=110) || matches!(a(0), 188..=203)) as i32),
            "getDeadChar" => return int(0),
            "<init>" if sig.starts_with("(Landroid/view/KeyEvent;") => { self.copy_key(a(1), me); return Some(Ok(Outcome::ReturnVoid)); }
            "changeAction" => {
                let to = match self.alloc_object(EV) { Ok(h) => h, Err(e) => return Some(Err(e)) };
                self.copy_key(me, to);
                self.set_obj_field(to, EV, "mAction", "I", a(1));
                return Some(Ok(Outcome::ReturnObject(to)));
            }
            "<init>" => {
                let wide = |i: usize| (a(i) as u64 | (a(i + 1) as u64) << 32) as i64;
                let now = self.uptime_ns();
                let (down, time) = if sig.starts_with("(JJ") { (wide(1) * 1_000_000, wide(3) * 1_000_000) } else { (now, now) };
                self.put_wide(me, EV, "mDown", down);
                self.put_wide(me, EV, "mTime", time);
                if sig == "(JLjava/lang/String;II)V" {
                    self.set_obj_field(me, EV, "mChars", "Ljava/lang/String;", a(3));
                    self.set_obj_field(me, EV, "mAction", "I", 2);
                } else {
                    let from = if sig.starts_with("(JJ") { 5 } else { 1 };
                    for (k, f) in ["mAction", "mKeyCode", "mRepeat", "mMeta", "mDevice", "mScan", "mFlags"].iter().enumerate() {
                        if k < sig.matches('I').count() { self.set_obj_field(me, EV, f, "I", a(from + k)); }
                    }
                }
                return Some(Ok(Outcome::ReturnVoid));
            }
            _ => {}
        }
        let (code, meta) = (get(self, me, "mKeyCode"), get(self, me, "mMeta"));
        match name {
            "getAction" => int(get(self, me, "mAction")),
            "getRepeatCount" => int(get(self, me, "mRepeat")),
            "getMetaState" => int(meta),
            "getModifiers" => int(normal(meta)),
            "getFlags" => int(get(self, me, "mFlags")),
            "getScanCode" => int(get(self, me, "mScan")),
            "getDeviceId" => int(get(self, me, "mDevice")),
            "getSource" => int(0x101),
            "getUnicodeChar" => int(unicode(code, if sig == "(I)I" { a(1) as i32 } else { meta })),
            "getNumber" | "getDisplayLabel" => int(typed(code).map_or(0, |(_, _)| unicode(code, 0)).to_ascii_label()),
            "getCharacters" => Some(Ok(Outcome::ReturnObject(self.obj_field(me, EV, "mChars", "Ljava/lang/String;")))),
            "getEventTime" => Some(Ok(Outcome::ReturnWide(self.take_wide(me, EV, "mTime") / 1_000_000))),
            "getDownTime" => Some(Ok(Outcome::ReturnWide(self.take_wide(me, EV, "mDown") / 1_000_000))),
            "isShiftPressed" => int((normal(meta) & SHIFT != 0) as i32),
            "isAltPressed" => int((normal(meta) & ALT != 0) as i32),
            "isSymPressed" => int((meta & SYM != 0) as i32),
            "isCtrlPressed" => int((normal(meta) & CTRL != 0) as i32),
            "isMetaPressed" => int((normal(meta) & META != 0) as i32),
            "isCapsLockOn" => int((meta & CAPS != 0) as i32),
            "isNumLockOn" => int((meta & NUM != 0) as i32),
            "isFunctionPressed" => int((meta & 0x8 != 0) as i32),
            "isPrintingKey" => int(typed(code).is_some_and(|(c, _)| !c.is_whitespace()) as i32),
            "isSystem" => int(matches!(code, 3 | 4 | 5 | 6 | 24 | 25 | 26 | 27 | 80 | 82 | 84 | 164) as i32),
            "hasNoModifiers" => int((normal(meta) == 0) as i32),
            "hasModifiers" => int((normal(meta) == normal(a(1) as i32)) as i32),
            "isCanceled" => int((get(self, me, "mFlags") & 0x20 != 0) as i32),
            "isLongPress" => int((get(self, me, "mFlags") & 0x80 != 0) as i32),
            _ => None,
        }
    }

    fn copy_key(&mut self, from: u32, to: u32) {
        for f in ["mAction", "mKeyCode", "mRepeat", "mMeta", "mDevice", "mScan", "mFlags"] {
            let v = self.obj_field(from, EV, f, "I");
            self.set_obj_field(to, EV, f, "I", v);
        }
        for f in ["mDown", "mTime"] { let v = self.take_wide(from, EV, f); self.put_wide(to, EV, f, v); }
        let s = self.obj_field(from, EV, "mChars", "Ljava/lang/String;");
        self.set_obj_field(to, EV, "mChars", "Ljava/lang/String;", s);
    }
}

/// La etiqueta impresa en una tecla va en mayúsculas.
trait Label { fn to_ascii_label(self) -> i32; }
impl Label for i32 {
    fn to_ascii_label(self) -> i32 { u8::try_from(self).map_or(self, |c| c.to_ascii_uppercase() as i32) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_tecla_escribe_lo_suyo() {
        assert_eq!(unicode(29, 0), 'a' as i32);
        assert_eq!(unicode(29, SHIFT), 'A' as i32);
        assert_eq!(unicode(29, CAPS), 'A' as i32);
        assert_eq!(unicode(29, CAPS | SHIFT), 'a' as i32);
        assert_eq!(unicode(8, CAPS), '1' as i32);
        assert_eq!(unicode(8, SHIFT), '!' as i32);
        assert_eq!(unicode(66, 0), '\n' as i32);
        assert_eq!(unicode(4, 0), 0);
        assert_eq!(unicode(29, CTRL), 0);
        for c in "aZ09 .,;:/?-_@".chars() {
            let (k, m) = key_for(c).unwrap();
            assert_eq!(unicode(k, m), c as i32, "{c}");
        }
        assert_eq!(normal(0x40), SHIFT);
    }
}
