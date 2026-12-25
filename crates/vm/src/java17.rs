//! Métodos de `java.*` que usan las apps modernas y que las clases comunes
//! no declaraban. Solo en el perfil Android 17, antes que el registro automático.
use super::*;

type Reply = Option<Result<Outcome, VmError>>;
const FILE: &str = "Ljava/io/File;";
const OBJ: &str = "Ljava/lang/Object;";
const SYMBOLS: &str = "Ljava/text/DecimalFormatSymbols;";
const RAF: &str = "Ljava/io/RandomAccessFile;";
const SCANNER: &str = "Ljava/util/Scanner;";
const PBQ: &str = "Ljava/util/concurrent/PriorityBlockingQueue;";
const ZONE: &str = "Ljava/util/TimeZone;";
const LIST: &str = "Ljava/util/ArrayList;";

fn int(v: i32) -> Reply { Some(Ok(Outcome::ReturnInt(v))) }
fn obj(h: u32) -> Reply { Some(Ok(Outcome::ReturnObject(h))) }
fn throw(class: &str, msg: impl Into<String>) -> Reply { Some(Err(VmError::Throw(class.into(), msg.into()))) }

/// `Integer.decode`/`Long.decode`: decimal, 0x, # u octal.
fn decode(s: &str) -> Option<i64> {
    let (neg, s) = match s.strip_prefix('-') { Some(r) => (true, r), None => (false, s.strip_prefix('+').unwrap_or(s)) };
    let (radix, digits) = if let Some(r) = s.strip_prefix("0x").or(s.strip_prefix("0X")).or(s.strip_prefix('#')) { (16, r) }
        else if s.len() > 1 && s.starts_with('0') { (8, &s[1..]) } else { (10, s) };
    if digits.starts_with(['+', '-']) { return None; }
    let v = i128::from_str_radix(digits, radix).ok()?;
    i64::try_from(if neg { -v } else { v }).ok()
}

/// Métodos de `Character` que recorren un texto por puntos de código.
/// None = índice fuera de rango.
fn code_points(u: &[u16], name: &str, i: i32, j: i32) -> Option<i32> {
    let (hi, lo) = (|c: u16| c & 0xfc00 == 0xd800, |c: u16| c & 0xfc00 == 0xdc00);
    let pair = |a: u16, b: u16| (((a as i32 & 0x3ff) << 10) | (b as i32 & 0x3ff)) + 0x1_0000;
    let n = u.len() as i32;
    let at = |k: i32| u[k as usize];
    match name {
        "codePointAt" => (0..n).contains(&i).then(|| if hi(at(i)) && i + 1 < n && lo(at(i + 1)) { pair(at(i), at(i + 1)) } else { at(i) as i32 }),
        "codePointBefore" => (1..=n).contains(&i).then(|| if lo(at(i - 1)) && i >= 2 && hi(at(i - 2)) { pair(at(i - 2), at(i - 1)) } else { at(i - 1) as i32 }),
        "codePointCount" => (0 <= i && i <= j && j <= n).then(|| (j - i) - (i + 1..j).filter(|k| lo(at(*k)) && hi(at(*k - 1))).count() as i32),
        _ => {
            if !(0..=n).contains(&i) { return None; }
            let mut k = i;
            for _ in 0..j.unsigned_abs() {
                if j > 0 {
                    if k >= n { return None; }
                    k += if hi(at(k)) && k + 1 < n && lo(at(k + 1)) { 2 } else { 1 };
                } else {
                    if k <= 0 { return None; }
                    k -= if lo(at(k - 1)) && k >= 2 && hi(at(k - 2)) { 2 } else { 1 };
                }
            }
            Some(k)
        }
    }
}

/// `Character.getDirectionality`, por bloques (no la tabla Unicode completa).
fn directionality(c: u32) -> i32 {
    match c {
        0x30..=0x39 | 0x6f0..=0x6f9 => 3,
        0x2b | 0x2d => 4,
        0x23..=0x25 | 0xa2..=0xa5 | 0xb0 | 0xb1 | 0x20a0..=0x20cf => 5,
        0x660..=0x669 => 6,
        0x2c | 0x2e | 0x2f | 0x3a | 0xa0 => 7,
        0xa | 0xd | 0x1c..=0x1e | 0x85 | 0x2029 => 10,
        9 | 0xb | 0x1f => 11,
        0xc | 0x20 | 0x2000..=0x200a | 0x2028 | 0x3000 => 12,
        0..=8 | 0xe..=0x1b | 0x7f..=0x9f | 0xad | 0x200b..=0x200d => 9,
        0x300..=0x36f => 8,
        0x202a => 14, 0x202d => 15, 0x202b => 16, 0x202e => 17, 0x202c => 18,
        0x590..=0x5ff | 0x7c0..=0x85f | 0x200f | 0xfb1d..=0xfb4f => 1,
        0x600..=0x7bf | 0x860..=0x8ff | 0xfb50..=0xfdff | 0xfe70..=0xfeff => 2,
        _ => match char::from_u32(c) { Some(ch) if ch.is_alphanumeric() => 0, Some(_) => 13, None => -1 },
    }
}

/// Fecha HTTP (`Wed, 21 Oct 2015 07:28:00 GMT`) en milisegundos.
fn http_date(s: &str) -> Option<i64> {
    let p: Vec<&str> = s.split_once(',')?.1.split([' ', '-', ':']).filter(|x| !x.is_empty()).collect();
    let [d, mon, y, h, m, sec, ..] = p[..] else { return None };
    let month = "janfebmaraprmayjunjulaugsepoctnovdec".find(&mon.get(..3)?.to_ascii_lowercase())? as i64 / 3 + 1;
    let n = |v: &str| v.parse::<i64>().ok();
    let year = match n(y)? { y @ 0..=69 => y + 2000, y @ 70..=99 => y + 1900, y => y };
    Some((((days_from_civil(year, month, n(d)?) * 24 + n(h)?) * 60 + n(m)?) * 60 + n(sec)?) * 1000)
}

impl Vm {
    /// Lo que `URLConnection` deduce de las cabeceras de la respuesta.
    /// Conexión que trae la propia app (hereda de HttpURLConnection): lo que
    /// no redefine es el estado de java.net, que ella lee en sus campos.
    fn own_connection_call(&mut self, me: u32, args: &[u32], sig: &str, name: &str) -> Reply {
        const BASE: &str = "Ljava/net/URLConnection;";
        const HTTP: &str = "Ljava/net/HttpURLConnection;";
        const URL: &str = "Ljava/net/URL;";
        const TEXT: &str = "Ljava/lang/String;";
        if self.object_class(me).is_none_or(crate::spaces::system_class) { return None; }
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let set = |vm: &mut Vm, class: &str, f: &str, ty: &str, v: u32| { vm.set_obj_field(me, class, f, ty, v); Some(Ok(Outcome::ReturnVoid)) };
        let flag = |vm: &Vm, f: &str| Some(Ok(Outcome::ReturnInt((vm.obj_field_loose(me, BASE, f, "Z") != 0) as i32)));
        let throw = |class: &str, why: &str| Some(Err(VmError::Throw(class.into(), why.into())));
        let started = self.obj_field_loose(me, BASE, "connected", "Z") != 0;
        match name {
            "<init>" => {
                let get = self.alloc_string("GET");
                for (class, f, ty, v) in [(BASE, "url", URL, a(1)), (BASE, "doInput", "Z", 1), (BASE, "doOutput", "Z", 0), (BASE, "useCaches", "Z", 1),
                    (BASE, "connected", "Z", 0), (HTTP, "method", TEXT, get), (HTTP, "instanceFollowRedirects", "Z", 1), (HTTP, "responseCode", "I", u32::MAX),
                    (HTTP, "chunkLength", "I", u32::MAX), (HTTP, "fixedContentLength", "I", u32::MAX),
                    (HTTP, "fixedContentLengthLong", "J", u32::MAX), (HTTP, "fixedContentLengthLong#hi", "J", u32::MAX)] {
                    self.set_obj_field(me, class, f, ty, v);
                }
                Some(Ok(Outcome::ReturnVoid))
            }
            "getURL" => Some(Ok(Outcome::ReturnObject(self.obj_field_loose(me, BASE, "url", URL)))),
            "getRequestMethod" => Some(Ok(Outcome::ReturnObject(self.obj_field_loose(me, HTTP, "method", TEXT)))),
            "getDoInput" => flag(self, "doInput"),
            "getDoOutput" => flag(self, "doOutput"),
            "getUseCaches" => flag(self, "useCaches"),
            "getInstanceFollowRedirects" => flag(self, "instanceFollowRedirects"),
            "getConnectTimeout" | "getReadTimeout" => Some(Ok(Outcome::ReturnInt(self.obj_field(me, BASE, &format!("a2:{}", &name[3..]), "I") as i32))),
            "setConnectTimeout" | "setReadTimeout" if (a(1) as i32) < 0 => throw("Ljava/lang/IllegalArgumentException;", "timeouts can't be negative"),
            "setConnectTimeout" | "setReadTimeout" => set(self, BASE, &format!("a2:{}", &name[3..]), "I", a(1)),
            "setInstanceFollowRedirects" => set(self, HTTP, "instanceFollowRedirects", "Z", a(1)),
            "setRequestMethod" | "setDoInput" | "setDoOutput" | "setUseCaches" | "setFixedLengthStreamingMode" | "setChunkedStreamingMode" if started => throw(
                if name == "setRequestMethod" { "Ljava/net/ProtocolException;" } else { "Ljava/lang/IllegalStateException;" }, "Already connected"),
            "setDoInput" => set(self, BASE, "doInput", "Z", a(1)),
            "setDoOutput" => set(self, BASE, "doOutput", "Z", a(1)),
            "setUseCaches" => set(self, BASE, "useCaches", "Z", a(1)),
            "setRequestMethod" => {
                let m = self.string_value(a(1)).unwrap_or("").to_string();
                if !["GET", "POST", "HEAD", "OPTIONS", "PUT", "DELETE", "TRACE", "PATCH"].contains(&m.as_str()) {
                    return throw("Ljava/net/ProtocolException;", &format!("Invalid HTTP method: {m}"));
                }
                set(self, HTTP, "method", TEXT, a(1))
            }
            "setChunkedStreamingMode" => set(self, HTTP, "chunkLength", "I", if a(1) as i32 <= 0 { 4096 } else { a(1) }),
            "setFixedLengthStreamingMode" => {
                let n = if sig == "(J)V" { wide_arg(args, 1) } else { a(1) as i32 as i64 };
                if n < 0 { return throw("Ljava/lang/IllegalArgumentException;", "invalid content length"); }
                if let Ok(n) = i32::try_from(n) { self.set_obj_field(me, HTTP, "fixedContentLength", "I", n as u32); }
                self.set_obj_field(me, HTTP, "fixedContentLengthLong", "J", n as u32);
                set(self, HTTP, "fixedContentLengthLong#hi", "J", (n >> 32) as u32)
            }
            "getContentLength" | "getContentType" => {
                let k = self.alloc_string(if name == "getContentType" { "content-type" } else { "content-length" });
                let r = self.call_instance(me, "getHeaderField", "(Ljava/lang/String;)Ljava/lang/String;", &[me, k]).unwrap_or(Outcome::ReturnObject(0));
                if name == "getContentType" { return Some(Ok(r)); }
                let n = match r { Outcome::ReturnObject(h) => self.string_value(h).and_then(|v| v.trim().parse().ok()), _ => None };
                Some(Ok(Outcome::ReturnInt(n.unwrap_or(-1))))
            }
            _ => None,
        }
    }

    fn connection_call(&mut self, args: &[u32], name: &str) -> Reply {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = a(0);
        let field = |vm: &mut Vm, key: &str| -> Result<Option<String>, VmError> {
            let k = vm.alloc_string(key);
            Ok(match vm.call_instance(me, "getHeaderField", "(Ljava/lang/String;)Ljava/lang/String;", &[me, k])? {
                Outcome::ReturnObject(h) => vm.string_value(h).map(str::to_string),
                _ => None,
            })
        };
        let key = match name {
            "getContentEncoding" => "content-encoding".to_string(),
            "getLastModified" => "last-modified".into(),
            "getDate" => "date".into(),
            "getExpiration" => "expires".into(),
            "getContentLengthLong" => "content-length".into(),
            "getHeaderFieldInt" | "getHeaderFieldLong" | "getHeaderFieldDate" => self.string_value(a(1)).unwrap_or("").to_string(),
            "getHeaderFields" => return Some(self.connection_headers(me).map(Outcome::ReturnObject)),
            _ => return None,
        };
        // getContentEncoding y compañía tragan los errores de red (null/0).
        let value = field(self, &key).ok().flatten();
        Some(Ok(match name {
            "getContentEncoding" => Outcome::ReturnObject(value.map_or(0, |v| self.alloc_string(&v))),
            "getHeaderFieldInt" => Outcome::ReturnInt(value.and_then(|v| v.trim().parse().ok()).unwrap_or(a(2) as i32)),
            "getHeaderFieldLong" => Outcome::ReturnWide(value.and_then(|v| v.trim().parse().ok()).unwrap_or(wide_arg(args, 2))),
            "getContentLengthLong" => Outcome::ReturnWide(value.and_then(|v| v.trim().parse().ok()).unwrap_or(-1)),
            "getHeaderFieldDate" => Outcome::ReturnWide(value.and_then(|v| http_date(&v)).unwrap_or(wide_arg(args, 2))),
            _ => Outcome::ReturnWide(value.and_then(|v| http_date(&v)).unwrap_or(0)),
        }))
    }

    /// `getHeaderFields()`: Map<String, List<String>>.
    fn connection_headers(&mut self, me: u32) -> Result<u32, VmError> {
        let get = |vm: &mut Vm, m: &str, i: u32| -> Result<Option<String>, VmError> {
            Ok(match vm.call_instance(me, m, "(I)Ljava/lang/String;", &[me, i])? { Outcome::ReturnObject(h) => vm.string_value(h).map(str::to_string), _ => None })
        };
        let mut all: Vec<(String, Vec<String>)> = Vec::new();
        let mut i = 0;
        while let Some(k) = get(self, "getHeaderFieldKey", i)? {
            let v = get(self, "getHeaderField", i)?.unwrap_or_default();
            match all.iter_mut().find(|e| e.0.eq_ignore_ascii_case(&k)) { Some(e) => e.1.push(v), None => all.push((k, vec![v])) }
            i += 1;
        }
        let map = self.new_with("Ljava/util/TreeMap;", "(Ljava/util/Comparator;)V", &[0])?;
        for (k, vs) in all {
            let list = self.new_with(LIST, "()V", &[])?;
            for v in vs {
                let v = self.alloc_string(&v);
                self.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, v])?;
            }
            let k = self.alloc_string(&k);
            self.call_instance(map, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[map, k, list])?;
        }
        Ok(map)
    }

    fn new_with(&mut self, class: &str, sig: &str, args: &[u32]) -> Result<u32, VmError> {
        let h = self.alloc_object(class)?;
        let mut all = vec![h];
        all.extend(args);
        self.call_instance(h, "<init>", sig, &all)?;
        Ok(h)
    }

    /// Propiedad del sistema como la ve la app.
    fn java_property(&mut self, name: u32) -> Option<String> {
        if name == 0 { return None; }
        match self.call_static_sig("Ljava/lang/System;", "getProperty", "(Ljava/lang/String;)Ljava/lang/String;", &[name]) {
            Ok(Outcome::ReturnObject(h)) => self.string_value(h).map(str::to_string),
            _ => None,
        }
    }

    fn new_file(&mut self, path: &str) -> Reply {
        let p = self.alloc_string(path);
        Some(self.new_with(FILE, "(Ljava/lang/String;)V", &[p]).map(Outcome::ReturnObject))
    }

    fn text_of(&mut self, h: u32, name: &str) -> String {
        match self.call_instance(h, name, "()Ljava/lang/String;", &[h]) {
            Ok(Outcome::ReturnObject(s)) => self.string_value(s).unwrap_or("").to_string(),
            _ => String::new(),
        }
    }

    /// Métodos con cuerpo de las interfaces de java.util.
    fn defaults17_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Reply {
        const CALL: &str = "Ljava/util/concurrent/Callable;";
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        Some((|| {
            Ok(match (name, sig) {
                ("forEach", "(Ljava/util/function/Consumer;)V") => {
                    for x in self.iterable_elements(recv)? { self.call_instance(a(1), "accept", "(Ljava/lang/Object;)V", &[a(1), x])?; }
                    Outcome::ReturnVoid
                }
                ("forEach", "(Ljava/util/function/BiConsumer;)V") => {
                    for (k, v) in self.any_map_entries(recv)? { self.call_instance(a(1), "accept", "(Ljava/lang/Object;Ljava/lang/Object;)V", &[a(1), k, v])?; }
                    Outcome::ReturnVoid
                }
                ("removeAll" | "retainAll", "(Ljava/util/Collection;)Z") => {
                    let all = self.iterable_elements(recv)?;
                    let mut kept = Vec::new();
                    for &x in &all {
                        let hit = !matches!(self.call_instance(a(1), "contains", "(Ljava/lang/Object;)Z", &[a(1), x])?, Outcome::ReturnInt(0));
                        if hit == (name == "retainAll") { kept.push(x); }
                    }
                    if kept.len() != all.len() {
                        self.call_instance(recv, "clear", "()V", &[recv])?;
                        for &x in &kept { self.call_instance(recv, "add", "(Ljava/lang/Object;)Z", &[recv, x])?; }
                    }
                    Outcome::ReturnInt((kept.len() != all.len()) as i32)
                }
                ("removeIf", "(Ljava/util/function/Predicate;)Z") => {
                    let all = self.iterable_elements(recv)?;
                    let mut kept = Vec::new();
                    for &x in &all {
                        if matches!(self.call_instance(a(1), "test", "(Ljava/lang/Object;)Z", &[a(1), x])?, Outcome::ReturnInt(0)) { kept.push(x); }
                    }
                    if kept.len() != all.len() {
                        self.call_instance(recv, "clear", "()V", &[recv])?;
                        for &x in &kept { self.call_instance(recv, "add", "(Ljava/lang/Object;)Z", &[recv, x])?; }
                    }
                    Outcome::ReturnInt((kept.len() != all.len()) as i32)
                }
                ("replaceAll", "(Ljava/util/function/UnaryOperator;)V") => {
                    for (i, x) in self.iterable_elements(recv)?.into_iter().enumerate() {
                        let Outcome::ReturnObject(y) = self.call_instance(a(1), "apply", "(Ljava/lang/Object;)Ljava/lang/Object;", &[a(1), x])? else { continue };
                        self.call_instance(recv, "set", "(ILjava/lang/Object;)Ljava/lang/Object;", &[recv, i as u32, y])?;
                    }
                    Outcome::ReturnVoid
                }
                ("of" | "copyOf", _) if declaring == "Ljava/util/List;" => {
                    let items: Vec<u32> = if name == "copyOf" { self.iterable_elements(recv)? } else if sig.starts_with("([") {
                        (0..self.array_len(recv).unwrap_or(0)).map(|i| self.array_get_at(recv, i).unwrap_or(0) as u32).collect()
                    } else { args.to_vec() };
                    Outcome::ReturnObject(self.new_list(&items)?)
                }
                ("copyOf", "(Ljava/util/Collection;)Ljava/util/Set;") => {
                    let set = self.alloc_object("Ljava/util/HashSet;")?;
                    self.call_instance(set, "<init>", "(Ljava/util/Collection;)V", &[set, recv])?;
                    Outcome::ReturnObject(set)
                }
                ("of", _) if declaring == "Ljava/util/Set;" => {
                    let items: Vec<u32> = if sig.starts_with("([") { (0..self.array_len(recv).unwrap_or(0)).map(|i| self.array_get_at(recv, i).unwrap_or(0) as u32).collect() } else { args.to_vec() };
                    let set = self.alloc_object("Ljava/util/HashSet;")?;
                    self.call_instance(set, "<init>", "()V", &[set])?;
                    for x in items { self.call_instance(set, "add", "(Ljava/lang/Object;)Z", &[set, x])?; }
                    Outcome::ReturnObject(set)
                }
                ("callable", _) if declaring == "Ljava/util/concurrent/Executors;" => {
                    let c = self.alloc_object(CALL)?;
                    self.set_obj_field(c, CALL, "a2:run", OBJ, recv);
                    self.set_obj_field(c, CALL, "a2:result", OBJ, a(1));
                    Outcome::ReturnObject(c)
                }
                ("call", "()Ljava/lang/Object;") if self.object_class(recv) == Some(CALL) => {
                    let task = self.obj_field(recv, CALL, "a2:run", OBJ);
                    self.call_instance(task, "run", "()V", &[task])?;
                    Outcome::ReturnObject(self.obj_field(recv, CALL, "a2:result", OBJ))
                }
                _ => return Ok(None),
            }).map(Some)
        })().transpose()?)
    }

    pub(crate) fn java17_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Reply {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        if let Some(r) = self.streams17_call(declaring, args, sig, name) { return Some(r); }
        if let Some(r) = self.defaults17_call(declaring, args, sig, name) { return Some(r); }
        if declaring.starts_with("Ljava/util/concurrent/") {
            if let Some(r) = self.executor17_call(args, sig, name) { return Some(r); }
        }
        // Format.format(Object) de un número: el mismo camino que con long y double.
        if name == "format" && sig == "(Ljava/lang/Object;)Ljava/lang/String;" && self.object_class(recv).is_some_and(|c| c.ends_with("DecimalFormat;") || c.ends_with("NumberFormat;")) {
            let split = |v: u64| [recv, v as u32, (v >> 32) as u32];
            return Some(match self.cell_of(a(1)) {
                CursorCell::Int(v) => self.call_instance(recv, "format", "(J)Ljava/lang/String;", &split(v as u64)),
                CursorCell::Real(v) => self.call_instance(recv, "format", "(D)Ljava/lang/String;", &split(v.to_bits())),
                _ => Err(VmError::IllegalArgument("Cannot format given Object as a Number".into())),
            });
        }
        if declaring == "Ljava/io/Writer;" { return self.writer_base(recv, args, sig, name); }
        if declaring.starts_with("Ljava/nio/file/") {
            if let Some(r) = self.nio17_call(declaring, args, sig, name) { return Some(r); }
        }
        if name == "containsAll" && declaring.starts_with("Ljava/util/") {
            return Some((|| {
                for e in self.iterable_elements(a(1))? {
                    if matches!(self.call_instance(recv, "contains", "(Ljava/lang/Object;)Z", &[recv, e])?, Outcome::ReturnInt(0)) { return Ok(Outcome::ReturnInt(0)); }
                }
                Ok(Outcome::ReturnInt(1))
            })());
        }
        match declaring {
            "Landroid/content/pm/PackageInfo;" if name == "getLongVersionCode" => {
                let code = self.obj_field(recv, declaring, "versionCode", "I") as i32;
                Some(Ok(Outcome::ReturnWide(code as i64 as _)))
            }
            "Ljava/lang/reflect/Modifier;" => {
                let bit = match name {
                    "isPublic" => 1, "isPrivate" => 2, "isProtected" => 4, "isStatic" => 8, "isFinal" => 0x10,
                    "isSynchronized" => 0x20, "isVolatile" => 0x40, "isTransient" => 0x80, "isNative" => 0x100,
                    "isInterface" => 0x200, "isAbstract" => 0x400, "isStrict" => 0x800,
                    _ => return None,
                };
                int((recv & bit != 0) as i32)
            }
            "Ljava/lang/Integer;" | "Ljava/lang/Long;" if matches!(name, "getInteger" | "getLong" | "decode") => {
                let wide = declaring == "Ljava/lang/Long;";
                let text = if name == "decode" { self.string_value(recv).map(str::to_string) } else { self.java_property(recv) };
                let value = text.as_deref().and_then(|t| decode(t.trim())).filter(|v| wide || i32::try_from(*v).is_ok());
                let v = match value {
                    Some(v) => v,
                    None if name == "decode" => return throw("Ljava/lang/NumberFormatException;", format!("For input string: \"{}\"", text.unwrap_or_default())),
                    None if sig.starts_with("(Ljava/lang/String;)") => return obj(0),
                    None if sig.contains(";J)") => wide_arg(args, 1),
                    None if sig.contains(";I)") => a(1) as i32 as i64,
                    None => return obj(a(1)),
                };
                Some(Ok(if wide { self.box_outcome(Outcome::ReturnWide(v), "J") } else { self.box_outcome(Outcome::ReturnInt(v as i32), "I") }))
            }
            "Ljava/lang/Boolean;" if name == "getBoolean" => {
                int(self.java_property(recv).is_some_and(|v| v.eq_ignore_ascii_case("true")) as i32)
            }
            "Ljava/lang/Class;" if name == "asSubclass" => {
                let (Some(ObjectKind::ClassObject(me)), Some(ObjectKind::ClassObject(want))) =
                    (self.object(recv).map(|o| &o.kind), self.object(a(1)).map(|o| &o.kind)) else { return throw("Ljava/lang/NullPointerException;", "class") };
                if self.class_assignable(me, want) { obj(recv) } else { throw("Ljava/lang/ClassCastException;", dotted_class_name(me)) }
            }
            "Ljava/lang/reflect/InvocationTargetException;" if name == "getTargetException" =>
                Some(self.call_instance(recv, "getCause", "()Ljava/lang/Throwable;", args)),
            "Ljava/lang/Character;" => {
                let c = char::from_u32(recv).unwrap_or('\0');
                match name {
                    // Variantes sobre CharSequence: índices en unidades UTF-16.
                    "codePointAt" | "codePointBefore" | "codePointCount" | "offsetByCodePoints" if sig.starts_with("(Ljava/lang/CharSequence;") => {
                        if recv == 0 { return throw("Ljava/lang/NullPointerException;", "seq"); }
                        let u = self.charseq_units(recv);
                        match code_points(&u, name, a(1) as i32, a(2) as i32) {
                            Some(v) => int(v),
                            None => throw("Ljava/lang/IndexOutOfBoundsException;", format!("index {}, length {}", a(1) as i32, u.len())),
                        }
                    }
                    "isSurrogatePair" => int((recv & 0xfc00 == 0xd800 && a(1) & 0xfc00 == 0xdc00) as i32),
                    "isSurrogate" => int((recv & 0xf800 == 0xd800) as i32),
                    "highSurrogate" => int(((recv >> 10).wrapping_add(0xd800 - (0x1_0000 >> 10)) & 0xffff) as i32),
                    "lowSurrogate" => int(((recv & 0x3ff) + 0xdc00) as i32),
                    "toChars" if sig == "(I[CI)I" => {
                        let mut buf = [0u16; 2];
                        let Some(c) = char::from_u32(recv).filter(|_| recv <= 0x10_ffff).or((recv < 0x1_0000).then_some('\0')) else { return throw("Ljava/lang/IllegalArgumentException;", "codePoint") };
                        let units: Vec<u16> = if recv < 0x1_0000 { vec![recv as u16] } else { c.encode_utf16(&mut buf).to_vec() };
                        let (at, len) = (a(2) as i32, self.array_len(a(1)).unwrap_or(0));
                        if at < 0 || at as usize + units.len() > len { return throw("Ljava/lang/ArrayIndexOutOfBoundsException;", at.to_string()); }
                        for (i, u) in units.iter().enumerate() {
                            if let Err(e) = self.array_set_at(a(1), at as usize + i, *u as u64) { return Some(Err(e)); }
                        }
                        int(units.len() as i32)
                    }
                    "getDirectionality" => int(directionality(recv)),
                    "toCodePoint" => int((((recv & 0x3ff) << 10) + (a(1) & 0x3ff) + 0x1_0000) as i32),
                    "isISOControl" => int((recv <= 0x1f || (0x7f..=0x9f).contains(&recv)) as i32),
                    "isIdentifierIgnorable" => int((recv <= 8 || (0xe..=0x1b).contains(&recv) || (0x7f..=0x9f).contains(&recv)) as i32),
                    "isJavaIdentifierStart" | "isUnicodeIdentifierStart" => int((c.is_alphabetic() || name.contains("Java") && matches!(c, '_' | '$' | '€' | '£' | '¥')) as i32),
                    "isJavaIdentifierPart" | "isUnicodeIdentifierPart" => int((c.is_alphanumeric() || c == '_' || name.contains("Java") && matches!(c, '$' | '€' | '£' | '¥')) as i32),
                    _ => None,
                }
            }
            "Ljava/lang/StringBuilder;" | "Ljava/lang/StringBuffer;" if name == "appendCodePoint" => {
                let Some(c) = char::from_u32(a(1)) else { return throw("Ljava/lang/IllegalArgumentException;", "codePoint") };
                let s = self.alloc_string(&c.to_string());
                Some(self.call_instance(recv, "append", &format!("(Ljava/lang/String;){declaring}"), &[recv, s]))
            }
            "Ljava/lang/StringBuilder;" if name == "append" && sig.starts_with("(Ljava/lang/StringBuffer;)") => {
                let t = if a(1) == 0 { "null".to_string() } else { self.text_of(a(1), "toString") };
                let s = self.alloc_string(&t);
                Some(self.call_instance(recv, "append", "(Ljava/lang/String;)Ljava/lang/StringBuilder;", &[recv, s]))
            }
            "Ljava/lang/Double;" | "Ljava/lang/Float;" if name == "valueOf" && sig.starts_with("(Ljava/lang/String;)") => {
                // El análisis (y sus excepciones) es el de parseDouble/parseFloat.
                let (parse, ps, ty) = if declaring == "Ljava/lang/Double;" { ("parseDouble", "(Ljava/lang/String;)D", "D") } else { ("parseFloat", "(Ljava/lang/String;)F", "F") };
                Some(self.call_static_sig(declaring, parse, ps, &[recv]).map(|v| self.box_outcome(v, ty)))
            }
            "Ljava/lang/Double;" | "Ljava/lang/Float;" if matches!(name, "isNaN" | "isInfinite") && sig == "()Z" => {
                let v = match self.object(recv).map(|o| &o.kind) {
                    Some(ObjectKind::BoxedDouble(b)) => f64::from_bits(*b as u64),
                    Some(ObjectKind::BoxedFloat(b)) => f32::from_bits(*b as u32) as f64,
                    _ => return None,
                };
                int(if name == "isNaN" { v.is_nan() } else { v.is_infinite() } as i32)
            }
            "Ljava/lang/Math;" | "Ljava/lang/StrictMath;" if name == "nextAfter" => Some(Ok(if sig.starts_with("(D") {
                let (x, to) = (f64::from_bits(wide_arg(args, 0) as u64), f64::from_bits(wide_arg(args, 2) as u64));
                let r = if x.is_nan() || to.is_nan() { f64::NAN } else if to > x { x.next_up() } else if to < x { x.next_down() } else { to };
                Outcome::ReturnWide(r.to_bits() as i64)
            } else {
                let (x, to) = (f32::from_bits(a(0)), f64::from_bits(wide_arg(args, 1) as u64));
                let r = if x.is_nan() || to.is_nan() { f32::NAN } else if to > x as f64 { x.next_up() } else if to < x as f64 { x.next_down() } else { to as f32 };
                Outcome::ReturnInt(r.to_bits() as i32)
            })),
            "Ljava/lang/Math;" if name == "copySign" => Some(Ok(if sig.starts_with("(D") {
                Outcome::ReturnWide(f64::from_bits(wide_arg(args, 0) as u64).copysign(f64::from_bits(wide_arg(args, 2) as u64)).to_bits() as i64)
            } else { Outcome::ReturnInt(f32::from_bits(a(0)).copysign(f32::from_bits(a(1))).to_bits() as i32) })),
            FILE if !matches!(name, "listFiles" | "list" | "toPath") => match name {
                "getAbsoluteFile" | "getCanonicalFile" => {
                    let p = self.text_of(recv, if name == "getAbsoluteFile" { "getAbsolutePath" } else { "getCanonicalPath" });
                    self.new_file(&p)
                }
                "createTempFile" => {
                    let prefix = self.string_value(a(0)).unwrap_or("").to_string();
                    if prefix.chars().count() < 3 { return throw("Ljava/lang/IllegalArgumentException;", "prefix must be at least 3 characters"); }
                    let suffix = self.string_value(a(1)).unwrap_or(".tmp").to_string();
                    let dir = if a(2) != 0 { self.text_of(a(2), "getPath") } else {
                        let k = self.alloc_string("java.io.tmpdir");
                        self.java_property(k).unwrap_or_else(|| "/tmp".into())
                    };
                    for _ in 0..100 {
                        let n = Self::random_word();
                        let r = match self.new_file(&format!("{}/{prefix}{n}{suffix}", dir.trim_end_matches('/')))? { Ok(r) => r, Err(e) => return Some(Err(e)) };
                        let Outcome::ReturnObject(f) = r else { return None };
                        match self.call_instance(f, "createNewFile", "()Z", &[f]) {
                            Ok(Outcome::ReturnInt(0)) => continue,
                            Ok(_) => return obj(f),
                            Err(e) => return Some(Err(e)),
                        }
                    }
                    throw("Ljava/io/IOException;", "Unable to create temporary file")
                }
                "toURI" => {
                    let p = self.text_of(recv, "getAbsolutePath");
                    let mut s = String::from("file:");
                    for b in p.bytes() {
                        if b.is_ascii_alphanumeric() || b"/-_.!~*'():@&=+$,;".contains(&b) { s.push(b as char) } else { s.push_str(&format!("%{b:02X}")) }
                    }
                    let s = self.alloc_string(&s);
                    Some(self.new_with("Ljava/net/URI;", "(Ljava/lang/String;)V", &[s]).map(Outcome::ReturnObject))
                }
                _ => None,
            },
            "Ljava/net/URLConnection;" | "Ljava/net/HttpURLConnection;" | "Ljavax/net/ssl/HttpsURLConnection;" => match self.own_connection_call(recv, args, sig, name) {
                Some(r) => Some(r),
                None => self.connection_call(args, name),
            },
            "Ljava/net/URL;" if name == "toURI" => {
                let s = self.text_of(recv, "toString");
                let s = self.alloc_string(&s);
                Some(self.new_with("Ljava/net/URI;", "(Ljava/lang/String;)V", &[s]).map(Outcome::ReturnObject))
            }
            "Ljava/text/ParsePosition;" => match name {
                "<init>" => {
                    self.set_obj_field(recv, declaring, "index", "I", a(1));
                    self.set_obj_field(recv, declaring, "errorIndex", "I", u32::MAX);
                    Some(Ok(Outcome::ReturnVoid))
                }
                "getIndex" | "getErrorIndex" => int(self.obj_field(recv, declaring, if name == "getIndex" { "index" } else { "errorIndex" }, "I") as i32),
                "setIndex" | "setErrorIndex" => {
                    self.set_obj_field(recv, declaring, if name == "setIndex" { "index" } else { "errorIndex" }, "I", a(1));
                    Some(Ok(Outcome::ReturnVoid))
                }
                _ => None,
            },
            "Ljava/util/Collections;" => match name {
                // Copias: ni la enumeración ni el iterador vacío cambian el original.
                "enumeration" => {
                    let v = match self.new_with("Ljava/util/Vector;", "(Ljava/util/Collection;)V", &[recv]) { Ok(v) => v, Err(e) => return Some(Err(e)) };
                    Some(self.call_instance(v, "elements", "()Ljava/util/Enumeration;", &[v]))
                }
                "emptyIterator" => {
                    let v = match self.new_with(LIST, "()V", &[]) { Ok(v) => v, Err(e) => return Some(Err(e)) };
                    Some(self.call_instance(v, "iterator", "()Ljava/util/Iterator;", &[v]))
                }
                "newSetFromMap" => {
                    let class = self.object_class(recv).unwrap_or("").to_string();
                    let set = match class.as_str() { "Ljava/util/LinkedHashMap;" => "Ljava/util/LinkedHashSet;", "Ljava/util/TreeMap;" => "Ljava/util/TreeSet;", _ => "Ljava/util/HashSet;" };
                    Some(self.new_with(set, "()V", &[]).map(Outcome::ReturnObject))
                }
                "unmodifiableSortedMap" | "unmodifiableSortedSet" => obj(recv),
                _ => None,
            },
            "Ljava/util/Arrays;" if name == "copyOfRange" || name == "copyOf" => {
                // Variante con la clase del array resultante.
                let Some(ObjectKind::ClassObject(want)) = self.object(*args.last()?).map(|o| &o.kind) else { return None };
                let want = want.clone();
                let (from, to) = if name == "copyOf" { (0, a(1) as i32) } else { (a(1) as i32, a(2) as i32) };
                let len = self.array_len(recv).unwrap_or(0) as i32;
                if to < from { return throw("Ljava/lang/IllegalArgumentException;", format!("{from} > {to}")); }
                if from < 0 || from > len { return throw("Ljava/lang/ArrayIndexOutOfBoundsException;", from.to_string()); }
                Some((|| {
                    let out = self.alloc_array(&want, (to - from) as usize)?;
                    for i in from..to.min(len) {
                        let v = self.array_get_at(recv, i as usize)?;
                        self.array_set_at(out, (i - from) as usize, v)?;
                    }
                    Ok(Outcome::ReturnObject(out))
                })())
            }
            // Copias ordenadas al revés (en Java son vistas del original).
            "Ljava/util/TreeSet;" | "Ljava/util/NavigableSet;" | "Ljava/util/TreeMap;" | "Ljava/util/NavigableMap;"
                if matches!(name, "descendingSet" | "descendingIterator" | "descendingMap" | "descendingKeySet" | "navigableKeySet") => Some((|| {
                let Outcome::ReturnObject(cmp) = self.call_instance(recv, "comparator", "()Ljava/util/Comparator;", &[recv])? else { return Err(VmError::NullPointer { pc: 0 }) };
                let cmp = if name == "navigableKeySet" { cmp } else {
                    match self.call_static_sig("Ljava/util/Collections;", "reverseOrder", "(Ljava/util/Comparator;)Ljava/util/Comparator;", &[cmp])? { Outcome::ReturnObject(c) => c, _ => 0 }
                };
                if name == "descendingMap" {
                    let m = self.new_with("Ljava/util/TreeMap;", "(Ljava/util/Comparator;)V", &[cmp])?;
                    self.call_instance(m, "putAll", "(Ljava/util/Map;)V", &[m, recv])?;
                    return Ok(Outcome::ReturnObject(m));
                }
                let from = if name.ends_with("KeySet") {
                    match self.call_instance(recv, "keySet", "()Ljava/util/Set;", &[recv])? { Outcome::ReturnObject(k) => k, _ => 0 }
                } else { recv };
                let s = self.new_with("Ljava/util/TreeSet;", "(Ljava/util/Comparator;)V", &[cmp])?;
                self.call_instance(s, "addAll", "(Ljava/util/Collection;)Z", &[s, from])?;
                if name == "descendingIterator" { return self.call_instance(s, "iterator", "()Ljava/util/Iterator;", &[s]); }
                Ok(Outcome::ReturnObject(s))
            })()),
            "Ljava/io/File;" if name == "listFiles" || name == "list" => Some((|| {
                // Con filtro: se pregunta por cada fichero.
                let filter = a(1);
                let Outcome::ReturnObject(all) = self.call_instance(recv, "listFiles", "()[Ljava/io/File;", &[recv])? else { return Ok(Outcome::ReturnObject(0)) };
                let Some(n) = self.array_len(all) else { return Ok(Outcome::ReturnObject(0)) };
                let mut kept = Vec::new();
                for i in 0..n {
                    let f = self.array_get_at(all, i)? as u32;
                    let base = self.text_of(f, "getName");
                    let base = self.alloc_string(&base);
                    let ok = filter == 0 || matches!(if sig.contains("FileFilter;") {
                        self.call_instance(filter, "accept", "(Ljava/io/File;)Z", &[filter, f])?
                    } else {
                        self.call_instance(filter, "accept", "(Ljava/io/File;Ljava/lang/String;)Z", &[filter, recv, base])?
                    }, Outcome::ReturnInt(v) if v != 0);
                    if ok { kept.push(if name == "list" { base } else { f }); }
                }
                let out = self.alloc_array(if name == "list" { "[Ljava/lang/String;" } else { "[Ljava/io/File;" }, kept.len())?;
                for (i, h) in kept.iter().enumerate() { self.array_set_at(out, i, *h as u64)?; }
                Ok(Outcome::ReturnObject(out))
            })()),
            _ if name == "lazySet" && declaring.starts_with("Ljava/util/concurrent/atomic/") => Some(self.call_instance(recv, "set", sig, args)),
            "Ljava/util/AbstractCollection;" | "Ljava/util/AbstractSet;" | "Ljava/util/AbstractList;"
                if matches!(name, "retainAll" | "removeAll") => Some((|| {
                let Outcome::ReturnObject(it) = self.call_instance(recv, "iterator", "()Ljava/util/Iterator;", &[recv])? else { return Err(VmError::NullPointer { pc: 0 }) };
                let mut changed = 0;
                while matches!(self.call_instance(it, "hasNext", "()Z", &[it])?, Outcome::ReturnInt(v) if v != 0) {
                    let Outcome::ReturnObject(e) = self.call_instance(it, "next", "()Ljava/lang/Object;", &[it])? else { break };
                    let inside = matches!(self.call_instance(a(1), "contains", "(Ljava/lang/Object;)Z", &[a(1), e])?, Outcome::ReturnInt(v) if v != 0);
                    if inside == (name == "removeAll") {
                        self.call_instance(it, "remove", "()V", &[it])?;
                        changed = 1;
                    }
                }
                Ok(Outcome::ReturnInt(changed))
            })()),
            "Ljava/io/File;" if name == "toPath" => {
                let p = self.text_of(recv, "getPath");
                let s = self.alloc_string(&p);
                self.nio17_call("Ljava/nio/file/Paths;", &[s, 0], "(Ljava/lang/String;", "get")
            }
            "Ljava/net/ProxySelector;" => match name {
                "getDefault" => Some(self.alloc_object(declaring).map(Outcome::ReturnObject)),
                "select" => {
                    let none = self.statics.get(&("Ljava/net/Proxy;".into(), "NO_PROXY".into(), "Ljava/net/Proxy;".into())).copied().unwrap_or(0);
                    Some(self.new_list(&[none]).map(Outcome::ReturnObject))
                }
                _ => None,
            },
            SYMBOLS if name == "getInstance" => Some(self.alloc_object(SYMBOLS).map(Outcome::ReturnObject)),
            SYMBOLS if name.starts_with("set") && sig.starts_with("(C)") => {
                self.set_obj_field(recv, SYMBOLS, &name[3..], "C", a(1));
                Some(Ok(Outcome::ReturnVoid))
            }
            SYMBOLS if name.starts_with("get") && sig == "()C" => match self.obj_field(recv, SYMBOLS, &name[3..], "C") { 0 => None, c => int(c as i32) },
            "Ljava/text/DecimalFormat;" if name == "<init>" && sig.ends_with("Ljava/text/DecimalFormatSymbols;)V") => Some((|| {
                self.call_instance(recv, "<init>", "(Ljava/lang/String;)V", &args[..2])?;
                self.call_instance(recv, "setDecimalFormatSymbols", "(Ljava/text/DecimalFormatSymbols;)V", &[recv, a(2)])
            })()),
            "Ljava/util/logging/Logger;" => match name {
                "getLogger" | "getAnonymousLogger" => {
                    let h = match self.alloc_object(declaring) { Ok(h) => h, Err(e) => return Some(Err(e)) };
                    self.set_obj_field(h, declaring, "name", "Ljava/lang/String;", if name == "getLogger" { recv } else { 0 });
                    obj(h)
                }
                "getName" => obj(self.obj_field(recv, declaring, "name", "Ljava/lang/String;")),
                "isLoggable" | "log" | "logp" | "info" | "warning" | "severe" => {
                    let level = self.obj_field(a(1), "Ljava/lang/Enum;", "name", "Ljava/lang/String;");
                    let level = self.string_value(level).unwrap_or("").to_string();
                    let on = !name.starts_with("lo") && name != "isLoggable" || matches!(level.as_str(), "INFO" | "WARNING" | "SEVERE");
                    if name == "isLoggable" { return int(on as i32); }
                    if on {
                        let msg = args[1..].iter().rev().find_map(|h| self.string_value(*h)).unwrap_or("").to_string();
                        self.log_framework(format!("Logger.{name}: {msg}"));
                    }
                    Some(Ok(Outcome::ReturnVoid))
                }
                _ => None,
            },
            "Ljava/io/Writer;" => {
                // Las subclases solo están obligadas a escribir [CII.
                let text = match (name, sig) {
                    ("write", "(Ljava/lang/String;)V") => self.string_value(a(1)).map(str::to_string),
                    ("write", "(I)V") => return Some((|| {
                        let arr = self.alloc_array("[C", 1)?;
                        self.array_set_at(arr, 0, (a(1) & 0xffff) as u64)?;
                        self.call_instance(recv, "write", "([CII)V", &[recv, arr, 0, 1])
                    })()),
                    ("append", s) if s.starts_with("(Ljava/lang/CharSequence;)") => Some(if a(1) == 0 { "null".into() } else { self.text_of(a(1), "toString") }),
                    _ => return None,
                };
                let Some(text) = text else { return throw("Ljava/lang/NullPointerException;", "str") };
                Some((|| {
                    let units: Vec<u16> = text.encode_utf16().collect();
                    let arr = self.alloc_array("[C", units.len())?;
                    for (i, u) in units.iter().enumerate() { self.array_set_at(arr, i, *u as u64)?; }
                    self.call_instance(recv, "write", "([CII)V", &[recv, arr, 0, units.len() as u32])?;
                    Ok(if name == "append" { Outcome::ReturnObject(recv) } else { Outcome::ReturnVoid })
                })())
            }
            "Ljava/util/concurrent/BlockingQueue;" | "Ljava/util/concurrent/BlockingDeque;" | "Ljava/util/concurrent/LinkedBlockingQueue;"
            | "Ljava/util/concurrent/ArrayBlockingQueue;" | "Ljava/util/concurrent/LinkedBlockingDeque;" | "Ljava/util/concurrent/PriorityBlockingQueue;" if name == "drainTo" => {
                let max = if sig.contains(";I)") { a(2) as i32 } else { i32::MAX };
                let mut n = 0;
                while n < max {
                    match self.call_instance(recv, "poll", "()Ljava/lang/Object;", &[recv]) {
                        Ok(Outcome::ReturnObject(0)) => break,
                        Ok(Outcome::ReturnObject(h)) => if let Err(e) = self.call_instance(a(1), "add", "(Ljava/lang/Object;)Z", &[a(1), h]) { return Some(Err(e)); },
                        Ok(_) => return None,
                        Err(e) => return Some(Err(e)),
                    }
                    n += 1;
                }
                int(n)
            }
            PBQ => match name {
                "put" => Some(self.native_pq_fn(args, "add", 0).map(|_| Outcome::ReturnVoid)),
                "offer" => Some(self.native_pq_fn(args.get(..2)?, "offer", 0)),
                "remainingCapacity" => int(i32::MAX),
                "take" | "poll" => {
                    let until = if name == "poll" { self.timeout_deadline(a(1), a(2), a(3)) } else { None };
                    if let Err(e) = self.interruptible_wait_on(recv, until, |vm| matches!(
                        vm.object(recv).map(|o| &o.kind), Some(ObjectKind::RustPriorityQueue(v)) if !v.is_empty())) { return Some(Err(e)); }
                    Some(self.native_pq_fn(args.get(..1)?, "poll", 0))
                }
                _ => None,
            },
            ZONE => {
                if name == "getAvailableIDs" {
                    let only = (!sig.starts_with("()")).then(|| a(0) as i32);
                    let ids = crate::localtime::zone_names(only);
                    return Some((|| {
                        let arr = self.alloc_array("[Ljava/lang/String;", ids.len())?;
                        for (i, id) in ids.iter().enumerate() { let h = self.alloc_string(id); self.array_set_at(arr, i, h as u64)?; }
                        Ok(Outcome::ReturnObject(arr))
                    })());
                }
                let Some(ObjectKind::RustTimeZone { id, offset_min }) = self.object(recv).map(|o| &o.kind) else { return None };
                let (fixed, zone) = (*offset_min * 60, crate::localtime::zone(id));
                // Segundos: diferencia total y parte de verano en ese instante.
                let at = |ms: i64| zone.as_ref().map_or((fixed, 0), |z| z.at(ms.div_euclid(1000)));
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                match name {
                    "getOffset" if sig == "(J)I" => int(at((a(1) as u64 | (a(2) as u64) << 32) as i64).0 * 1000),
                    "getRawOffset" => { let (o, d) = at(now); int((o - d) * 1000) }
                    "inDaylightTime" => match self.object(a(1)).map(|o| &o.kind) {
                        Some(ObjectKind::RustDate(ms)) => int((at(*ms).1 != 0) as i32),
                        _ => throw("Ljava/lang/NullPointerException;", "date"),
                    },
                    "useDaylightTime" | "observesDaylightTime" => int(zone.as_ref().is_some_and(|z| z.saves(now / 1000) != 0) as i32),
                    "getDSTSavings" => int(zone.as_ref().map_or(0, |z| z.saves(now / 1000)) * 1000),
                    "hasSameRules" => {
                        let other = match self.object(a(1)).map(|o| &o.kind) { Some(ObjectKind::RustTimeZone { id, offset_min }) => Some((crate::localtime::zone(id), *offset_min * 60)), _ => None };
                        int(other.is_some_and(|(z, f)| z == zone && (zone.is_some() || f == fixed)) as i32)
                    }
                    _ => self.erased_call(declaring, args, sig, name),
                }
            }
            _ => self.erased_call(declaring, args, sig, name),
        }
    }

    /// Cambia los separadores por los que haya puesto la app.
    pub(crate) fn with_decimal_symbols(&self, format: u32, text: String) -> String {
        let class = self.object_class(format).unwrap_or("Ljava/text/DecimalFormat;");
        let symbols = self.obj_field(format, class, "getDecimalFormatSymbols", OBJ);
        let own = |name: &str, usual: char| match self.obj_field(symbols, SYMBOLS, name, "C") { 0 => usual, c => char::from_u32(c).unwrap_or(usual) };
        if symbols == 0 { return text; }
        let (group, point) = (own("GroupingSeparator", ','), own("DecimalSeparator", '.'));
        if (group, point) == (',', '.') { return text; }
        text.chars().map(|c| match c { ',' => group, '.' => point, c => c }).collect()
    }

    /// Un método genérico que la app ve con sus tipos concretos
    /// (`EnumMap.put(Enum, Object)`) y aquí está declarado con `Object`.
    fn erased_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Reply {
        if name == "values" && sig.starts_with("()[") {
            let mut all: Vec<(u32, u32)> = self.statics.iter().filter(|((c, _, t), h)| c == declaring && t == declaring && **h != 0)
                .map(|(_, h)| (self.obj_field(*h, "Ljava/lang/Enum;", "ordinal", "I"), *h)).collect();
            if all.is_empty() { return None; }
            all.sort_unstable();
            return Some((|| {
                let arr = self.alloc_array(&format!("[{declaring}"), all.len())?;
                for (i, (_, h)) in all.iter().enumerate() { self.array_set_at(arr, i, *h as u64)?; }
                Ok(Outcome::ReturnObject(arr))
            })());
        }
        let params = sig_param_descs(sig);
        if params.is_empty() || name == "<init>" { return None; }
        let recv = *args.first()?;
        let class = self.object_class(recv).filter(|c| self.class_assignable(c, declaring)).unwrap_or(declaring).to_string();
        let mut at = Some(class);
        while let Some(c) = at {
            let info = self.classes.get(&c)?;
            let found = info.methods.iter().find(|m| {
                let own = sig_param_descs(&m.signature);
                m.name == name && m.signature != sig && !matches!(m.kind, MethodKind::Native(NativeFn::AndroidFrameworkFn) | MethodKind::Abstract)
                    && own.len() == params.len() && own.iter().zip(&params).all(|(o, p)| o == p || (o == OBJ && p.starts_with(['L', '['])))
            }).map(|m| (m.signature.clone(), m.access_flags & 8 != 0));
            at = info.superclass.clone();
            if let Some((sig, is_static)) = found {
                return Some(if is_static { self.call_static_sig(&c, name, &sig, args) } else { self.call_instance(recv, name, &sig, args) });
            }
        }
        None
    }

    /// Propiedades del sistema propias de Android 17.
    pub(crate) fn property17(&self, key: &str) -> Option<String> {
        Some(match key {
            "java.vm.name" => "Dalvik", "java.vm.version" => "2.1.0", "java.vm.vendor" | "java.vendor" => "The Android Project",
            "java.version" => "0", "java.specification.version" | "java.vm.specification.version" => "0.9",
            "java.specification.name" => "Dalvik Core Library", "java.specification.vendor" => "The Android Project",
            "java.vendor.url" => "http://www.android.com/", "java.class.version" => "50.0", "java.class.path" => ".",
            "java.home" => "/apex/com.android.art", "java.library.path" => "/system/lib64:/vendor/lib64",
            "java.io.tmpdir" => "/data/cache", "user.home" => "", "user.dir" => "/", "user.language" => "es",
            "file.encoding" => "UTF-8", "os.arch" => if self.app_abi == "arm64-v8a" { "aarch64" } else { "x86_64" }, "os.version" => "6.12",
            "http.agent" => return Some(format!("Dalvik/2.1.0 (Linux; U; Android 17; {})", self.statics.get(&("Landroid/os/Build;".into(), "MODEL".into(), "Ljava/lang/String;".into())).and_then(|h| self.string_value(*h)).unwrap_or("ASTEROID"))),
            _ => return None,
        }.to_string())
    }

    /// Clases que en el catálogo moderno se declaran enteras aquí.
    pub(super) fn register_java17(&mut self) {
        let nm = |name: &str, sig: &str| MethodInfo { name: name.into(), access_flags: 1, signature: sig.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) };
        let stat = |name: &str, sig: &str| MethodInfo { access_flags: 9, ..nm(name, sig) };
        // La cola con prioridad que espera guarda y ordena como la normal.
        if let Some(queue) = self.classes.get("Ljava/util/PriorityQueue;").map(|q| q.methods.clone()) {
            self.classes.insert(PBQ.into(), ClassInfo { descriptor: PBQ.into(), superclass: Some(OBJ.into()), static_fields: vec![], instance_fields: vec![], methods: queue });
        }
        const S: &str = "()Ljava/lang/String;";
        for (desc, methods) in [
            (RAF, vec![
                nm("<init>", "(Ljava/lang/String;Ljava/lang/String;)V"), nm("<init>", "(Ljava/io/File;Ljava/lang/String;)V"),
                nm("read", "()I"), nm("read", "([B)I"), nm("read", "([BII)I"), nm("readFully", "([B)V"), nm("readFully", "([BII)V"),
                nm("readByte", "()B"), nm("readUnsignedByte", "()I"), nm("readBoolean", "()Z"), nm("readShort", "()S"), nm("readUnsignedShort", "()I"),
                nm("readChar", "()C"), nm("readInt", "()I"), nm("readLong", "()J"), nm("readFloat", "()F"), nm("readDouble", "()D"),
                nm("readLine", S), nm("readUTF", S), nm("skipBytes", "(I)I"),
                nm("write", "(I)V"), nm("write", "([B)V"), nm("write", "([BII)V"), nm("writeByte", "(I)V"), nm("writeBoolean", "(Z)V"),
                nm("writeShort", "(I)V"), nm("writeChar", "(I)V"), nm("writeInt", "(I)V"), nm("writeLong", "(J)V"), nm("writeFloat", "(F)V"), nm("writeDouble", "(D)V"),
                nm("writeBytes", "(Ljava/lang/String;)V"), nm("writeUTF", "(Ljava/lang/String;)V"),
                nm("getFilePointer", "()J"), nm("seek", "(J)V"), nm("length", "()J"), nm("setLength", "(J)V"), nm("close", "()V"),
            ]),
            (SCANNER, vec![
                nm("<init>", "(Ljava/io/InputStream;)V"), nm("<init>", "(Ljava/io/InputStream;Ljava/lang/String;)V"), nm("<init>", "(Ljava/lang/Readable;)V"),
                nm("<init>", "(Ljava/io/Readable;)V"), nm("<init>", "(Ljava/lang/String;)V"), nm("<init>", "(Ljava/io/File;)V"),
                nm("hasNext", "()Z"), nm("next", S), nm("hasNextLine", "()Z"), nm("nextLine", S), nm("hasNextInt", "()Z"), nm("nextInt", "()I"),
                nm("hasNextLong", "()Z"), nm("nextLong", "()J"), nm("hasNextDouble", "()Z"), nm("nextDouble", "()D"),
                nm("findInLine", "(Ljava/lang/String;)Ljava/lang/String;"), nm("useDelimiter", "(Ljava/lang/String;)Ljava/util/Scanner;"), nm("close", "()V"),
            ]),
            (PBQ, vec![
                nm("put", "(Ljava/lang/Object;)V"), nm("offer", "(Ljava/lang/Object;JLjava/util/concurrent/TimeUnit;)Z"), nm("take", "()Ljava/lang/Object;"),
                nm("poll", "(JLjava/util/concurrent/TimeUnit;)Ljava/lang/Object;"), nm("remainingCapacity", "()I"),
                nm("drainTo", "(Ljava/util/Collection;)I"), nm("drainTo", "(Ljava/util/Collection;I)I"),
            ]),
            (ZONE, vec![
                stat("getAvailableIDs", "()[Ljava/lang/String;"), stat("getAvailableIDs", "(I)[Ljava/lang/String;"),
                nm("getOffset", "(J)I"), nm("getRawOffset", "()I"), nm("inDaylightTime", "(Ljava/util/Date;)Z"), nm("useDaylightTime", "()Z"),
                nm("observesDaylightTime", "()Z"), nm("getDSTSavings", "()I"), nm("hasSameRules", "(Ljava/util/TimeZone;)Z"),
            ]),
        ] {
            // Los métodos ya declarados que no se rehacen aquí (getChannel) se quedan.
            let old = self.classes.get(desc).map(|i| i.methods.clone()).unwrap_or_default();
            let mut methods = methods;
            for m in old { if !methods.iter().any(|x| x.name == m.name && x.signature == m.signature) && (m.name != "<init>" || desc == PBQ) { methods.push(m); } }
            self.classes.insert(desc.into(), ClassInfo { descriptor: desc.into(), superclass: Some(OBJ.into()), static_fields: vec![], instance_fields: vec![], methods });
        }
    }

    /// `RandomAccessFile` y `Scanner` se declaran aquí enteros, así que se
    /// atienden en cualquier perfil.
    pub(crate) fn java_common_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Reply {
        match declaring {
            RAF => self.raf_call(args, sig, name).transpose(),
            SCANNER => self.scanner_call(args, sig, name).transpose(),
            "Landroid/view/VelocityTracker;" => self.velocity_call(args, sig, name),
            _ => None,
        }
    }

    fn raf_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        use std::io::{Read, Seek, SeekFrom, Write};
        let me = args[0];
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let io = |e: std::io::Error| VmError::Io(e.to_string());
        if name == "<init>" {
            let path = if sig.starts_with("(Ljava/lang/String;") { self.string_value(a(1)).unwrap_or("").to_string() } else { self.text_of(a(1), "getPath") };
            let mode = self.string_value(a(2)).unwrap_or("r").to_string();
            if !matches!(mode.as_str(), "r" | "rw" | "rws" | "rwd") { return Err(VmError::IllegalArgument(format!("Invalid mode: {mode}"))); }
            let host = self.host_path_for(&path);
            let write = mode != "r";
            let f = std::fs::OpenOptions::new().read(true).write(write).create(write).truncate(false).open(&host)
                .map_err(|e| VmError::FileNotFound(format!("{path}: open failed: {e}")))?;
            self.raf_files.insert(me, f);
            if let Some(o) = self.heap.get_mut(me.wrapping_sub(1) as usize) {
                // `data` vacío y la ruta del equipo: el FileChannel usa el fichero.
                o.kind = ObjectKind::RustRandomAccessFile { path: host.to_string_lossy().into_owned(), data: vec![], pos: usize::MAX };
            }
            return Ok(Some(Outcome::ReturnVoid));
        }
        if name == "close" { self.raf_files.remove(&me); return Ok(Some(Outcome::ReturnVoid)); }
        if name == "getChannel" || name == "getFD" { return Ok(None); }
        let Some(mut f) = self.raf_files.get(&me).and_then(|f| f.try_clone().ok()) else { return Err(VmError::Io("Stream Closed".into())) };
        let eof = || VmError::Throw("Ljava/io/EOFException;".into(), String::new());
        let range = |vm: &Vm| -> Result<(usize, usize), VmError> {
            let len = vm.array_len(a(1)).ok_or(VmError::NullPointer { pc: 0 })?;
            let (off, n) = if sig.starts_with("([BII)") { (a(2) as i32, a(3) as i32) } else { (0, len as i32) };
            if off < 0 || n < 0 || off as usize + n as usize > len { return Err(VmError::IndexOutOfBounds(format!("off={off} len={n} array={len}"))); }
            Ok((off as usize, n as usize))
        };
        // Los tipos de tamaño fijo van en orden de red.
        let size = match name.trim_start_matches("read").trim_start_matches("write") {
            "Byte" | "UnsignedByte" | "Boolean" => 1, "Short" | "UnsignedShort" | "Char" => 2, "Int" | "Float" => 4, "Long" | "Double" => 8, _ => 0,
        };
        Ok(Some(match name {
            "getFilePointer" => Outcome::ReturnWide(f.stream_position().map_err(io)? as i64),
            "length" => Outcome::ReturnWide(f.metadata().map_err(io)?.len() as i64),
            "seek" => {
                let to = wide_arg(args, 1);
                if to < 0 { return Err(VmError::Io("offset < 0".into())); }
                f.seek(SeekFrom::Start(to as u64)).map_err(io)?;
                Outcome::ReturnVoid
            }
            "setLength" => {
                let len = wide_arg(args, 1).max(0) as u64;
                f.set_len(len).map_err(io)?;
                if f.stream_position().map_err(io)? > len { f.seek(SeekFrom::Start(len)).map_err(io)?; }
                Outcome::ReturnVoid
            }
            "skipBytes" => {
                let at = f.stream_position().map_err(io)?;
                let to = (at + (a(1) as i32).max(0) as u64).min(f.metadata().map_err(io)?.len().max(at));
                f.seek(SeekFrom::Start(to)).map_err(io)?;
                Outcome::ReturnInt((to - at) as i32)
            }
            "read" if sig == "()I" => {
                let mut b = [0u8];
                Outcome::ReturnInt(if f.read(&mut b).map_err(io)? == 1 { b[0] as i32 } else { -1 })
            }
            "read" | "readFully" => {
                let (off, n) = range(self)?;
                let mut b = vec![0u8; n];
                let got = if name == "read" { f.read(&mut b).map_err(io)? } else { f.read_exact(&mut b).map_err(|_| eof())?; n };
                for (i, v) in b[..got].iter().enumerate() { self.array_set_at(a(1), off + i, *v as i8 as i32 as u32 as u64)?; }
                match name { "readFully" => Outcome::ReturnVoid, _ if got == 0 && n > 0 => Outcome::ReturnInt(-1), _ => Outcome::ReturnInt(got as i32) }
            }
            "write" if sig == "(I)V" => { f.write_all(&[a(1) as u8]).map_err(io)?; Outcome::ReturnVoid }
            "write" => {
                let (off, n) = range(self)?;
                let mut b = Vec::with_capacity(n);
                for i in 0..n { b.push(self.array_get_at(a(1), off + i)? as u8); }
                f.write_all(&b).map_err(io)?;
                Outcome::ReturnVoid
            }
            "readLine" => {
                let start = f.stream_position().map_err(io)?;
                let (mut line, mut buf) = (Vec::new(), [0u8; 512]);
                let end = loop {
                    let n = f.read(&mut buf).map_err(io)?;
                    if n == 0 { break None; }
                    if let Some(i) = buf[..n].iter().position(|b| matches!(b, b'\n' | b'\r')) {
                        line.extend_from_slice(&buf[..i]);
                        break Some(buf[i]);
                    }
                    line.extend_from_slice(&buf[..n]);
                };
                let mut next = start + line.len() as u64;
                if let Some(c) = end {
                    next += 1;
                    f.seek(SeekFrom::Start(next)).map_err(io)?;
                    let mut b = [0u8];
                    if c == b'\r' && f.read(&mut b).map_err(io)? == 1 && b[0] == b'\n' { next += 1; }
                }
                f.seek(SeekFrom::Start(next)).map_err(io)?;
                if end.is_none() && line.is_empty() { return Ok(Some(Outcome::ReturnObject(0))); }
                let s: String = line.iter().map(|b| *b as char).collect();
                Outcome::ReturnObject(self.alloc_string(&s))
            }
            "writeBytes" => {
                let b: Vec<u8> = self.string_value(a(1)).unwrap_or("").encode_utf16().map(|u| u as u8).collect();
                f.write_all(&b).map_err(io)?;
                Outcome::ReturnVoid
            }
            "writeUTF" => {
                let units: Vec<u16> = self.string_value(a(1)).unwrap_or("").encode_utf16().collect();
                let b = crate::native::mutf8(&units);
                let n = u16::try_from(b.len()).map_err(|_| VmError::Throw("Ljava/io/UTFDataFormatException;".into(), "encoded string too long".into()))?;
                f.write_all(&n.to_be_bytes()).and_then(|_| f.write_all(&b)).map_err(io)?;
                Outcome::ReturnVoid
            }
            _ if size > 0 && name.starts_with("read") => {
                let mut b = [0u8; 8];
                f.read_exact(&mut b[8 - size..]).map_err(|_| eof())?;
                let v = u64::from_be_bytes(b);
                match name {
                    "readLong" | "readDouble" => Outcome::ReturnWide(v as i64),
                    "readByte" => Outcome::ReturnInt(v as i8 as i32),
                    "readShort" => Outcome::ReturnInt(v as i16 as i32),
                    _ => Outcome::ReturnInt(v as i32),
                }
            }
            _ if size > 0 => {
                let v = if size == 8 { wide_arg(args, 1) as u64 } else { a(1) as u64 };
                f.write_all(&v.to_be_bytes()[8 - size..]).map_err(io)?;
                Outcome::ReturnVoid
            }
            _ => return Ok(None),
        }))
    }

    fn scanner_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        const STR: &str = "Ljava/lang/String;";
        let me = args[0];
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if name == "<init>" {
            let text = match sig_param_descs(sig)[0].as_str() {
                STR => self.string_value(a(1)).unwrap_or("").to_string(),
                "Ljava/io/File;" => {
                    let p = self.text_of(a(1), "getPath");
                    let host = self.host_path_for(&p);
                    let b = std::fs::read(&host).map_err(|e| VmError::FileNotFound(format!("{p}: open failed: {e}")))?;
                    String::from_utf8_lossy(&b).into_owned()
                }
                "Ljava/io/InputStream;" => { let b = self.read_stream_bytes(a(1), 0)?; String::from_utf8_lossy(&b).into_owned() }
                _ => self.read_all_text(a(1))?,
            };
            let s = self.alloc_string(&text);
            self.set_obj_field(me, SCANNER, "text", STR, s);
            return Ok(Some(Outcome::ReturnVoid));
        }
        let text = self.string_value(self.obj_field(me, SCANNER, "text", STR)).unwrap_or("").to_string();
        let at = self.obj_field(me, SCANNER, "at", "I") as usize;
        let rest = &text[at.min(text.len())..];
        let line_len = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let go = |vm: &mut Vm, n: usize| vm.set_obj_field(me, SCANNER, "at", "I", n as u32);
        let none = || VmError::NoSuchElement;
        Ok(Some(match name {
            "close" => Outcome::ReturnVoid,
            "useDelimiter" => { self.set_obj_field(me, SCANNER, "delimiter", STR, a(1)); Outcome::ReturnObject(me) }
            "hasNextLine" => Outcome::ReturnInt(!rest.is_empty() as i32),
            "nextLine" => {
                if rest.is_empty() { return Err(none()); }
                let end = line_len + if rest[line_len..].starts_with("\r\n") { 2 } else { (line_len < rest.len()) as usize };
                go(self, at + end);
                Outcome::ReturnObject(self.alloc_string(&rest[..line_len]))
            }
            "findInLine" => {
                let line = self.alloc_string(&rest[..line_len]);
                match self.java_find(a(1), line)? {
                    Some((from, to)) => { go(self, at + to); Outcome::ReturnObject(self.alloc_string(&rest[from..to])) }
                    None => Outcome::ReturnObject(0),
                }
            }
            _ => {
                let kind = name.trim_start_matches("has").trim_start_matches(['n', 'N']).trim_start_matches("ext");
                let delimiter = self.obj_field(me, SCANNER, "delimiter", STR);
                // Siguiente trozo: (principio, final) dentro de `rest`.
                let token = if delimiter == 0 {
                    let from = rest.find(|c: char| !c.is_whitespace());
                    from.map(|f| (f, rest[f..].find(char::is_whitespace).map_or(rest.len(), |n| f + n)))
                } else {
                    let mut from = 0;
                    let end = loop {
                        let tail = self.alloc_string(&rest[from..]);
                        match self.java_find(delimiter, tail)? {
                            // Separador al principio: se salta.
                            Some((0, n)) if n > 0 => from += n,
                            Some((0, 0)) | None => break rest.len(),
                            Some((n, _)) => break from + n,
                        }
                    };
                    (from < end).then_some((from, end))
                };
                let found = token.map(|(f, t)| &rest[f..t]);
                let number = found.and_then(|t| t.parse::<i64>().ok()).filter(|v| kind != "Int" || i32::try_from(*v).is_ok());
                let real = found.and_then(|t| t.parse::<f64>().ok());
                let fits = match kind { "" => found.is_some(), "Int" | "Long" => number.is_some(), "Double" => real.is_some(), _ => return Ok(None) };
                if name.starts_with("has") { return Ok(Some(Outcome::ReturnInt(fits as i32))); }
                let Some((f, t)) = token else { return Err(none()) };
                if !fits { return Err(VmError::Throw("Ljava/util/InputMismatchException;".into(), format!("For input string: \"{}\"", &rest[f..t]))); }
                go(self, at + t);
                match kind {
                    "" => Outcome::ReturnObject(self.alloc_string(&rest[f..t])),
                    "Int" => Outcome::ReturnInt(number.unwrap_or(0) as i32),
                    "Long" => Outcome::ReturnWide(number.unwrap_or(0)),
                    _ => Outcome::ReturnWide(real.unwrap_or(0.0).to_bits() as i64),
                }
            }
        }))
    }

    /// Primera coincidencia de una expresión regular, en bytes de `text`.
    fn java_find(&mut self, pattern: u32, text: u32) -> Result<Option<(usize, usize)>, VmError> {
        let Outcome::ReturnObject(p) = self.call_static_sig("Ljava/util/regex/Pattern;", "compile", "(Ljava/lang/String;)Ljava/util/regex/Pattern;", &[pattern])? else { return Ok(None) };
        let Outcome::ReturnObject(m) = self.call_instance(p, "matcher", "(Ljava/lang/CharSequence;)Ljava/util/regex/Matcher;", &[p, text])? else { return Ok(None) };
        if !matches!(self.call_instance(m, "find", "()Z", &[m])?, Outcome::ReturnInt(1)) { return Ok(None); }
        let (Outcome::ReturnInt(from), Outcome::ReturnInt(to)) = (self.call_instance(m, "start", "()I", &[m])?, self.call_instance(m, "end", "()I", &[m])?) else { return Ok(None) };
        let s = self.string_value(text).unwrap_or("");
        // De unidades UTF-16 a bytes.
        let byte = |units: i32| { let mut n = 0; s.char_indices().find(|(_, c)| { let hit = n >= units; n += c.len_utf16() as i32; hit }).map_or(s.len(), |(i, _)| i) };
        Ok(Some((byte(from), byte(to))))
    }

    fn random_word() -> u64 {
        use std::hash::{BuildHasher, Hasher};
        std::collections::hash_map::RandomState::new().build_hasher().finish()
    }
}

#[cfg(test)]
mod tests {
    /// Una conexión de la app: lo heredado vive en los campos de java.net.
    #[test]
    fn el_tamano_de_un_mapa_no_es_un_objeto() {
        let mut vm = crate::Vm::empty();
        for class in ["Ljava/util/WeakHashMap;", "Ljava/util/Hashtable;", "Ljava/util/HashMap;", "Ljava/util/concurrent/ConcurrentHashMap;"] {
            for n in 1..12 {
                let map = vm.alloc_object(class).unwrap();
                vm.call_instance(map, "<init>", "(I)V", &[map, n]).unwrap_or_else(|e| panic!("{class}({n}): {e:?}"));
                vm.call_instance(map, "<init>", "(IF)V", &[map, n, 0.75f32.to_bits()]).unwrap_or_else(|e| panic!("{class}({n}, 0.75): {e:?}"));
                assert!(vm.any_map_entries(map).unwrap().is_empty(), "{class}({n})");
            }
        }
    }

    #[test]
    fn app_connections_inherit_the_state_of_java_net() {
        use crate::object::ClassInfo;
        use crate::{Outcome, Vm};
        let mut vm = Vm::empty();
        vm.switch_api_profile(crate::ApiProfile::Android17);
        vm.classes.insert("Lapp/Conn;".into(), ClassInfo { descriptor: "Lapp/Conn;".into(), superclass: Some("Ljava/net/HttpURLConnection;".into()),
            static_fields: vec![], instance_fields: vec![], methods: vec![] });
        let (c, url) = (vm.alloc_object("Lapp/Conn;").unwrap(), vm.alloc_object("Ljava/net/URL;").unwrap());
        vm.call_instance(c, "<init>", "(Ljava/net/URL;)V", &[c, url]).unwrap();
        assert_eq!(vm.call_instance(c, "getURL", "()Ljava/net/URL;", &[c]).unwrap(), Outcome::ReturnObject(url));
        assert_eq!(vm.own_connection_call(c, &[c], "()Z", "getUseCaches").unwrap().unwrap(), Outcome::ReturnInt(1));
        vm.own_connection_call(c, &[c, 1], "(Z)V", "setDoOutput").unwrap().unwrap();
        assert_eq!(vm.obj_field_loose(c, "Lapp/Conn;", "doOutput", "Z"), 1);
        let bad = vm.alloc_string("get");
        assert!(vm.own_connection_call(c, &[c, bad], "(Ljava/lang/String;)V", "setRequestMethod").unwrap().is_err());
    }

    #[test]
    fn decode_numbers() {
        use super::decode;
        assert_eq!([decode("12"), decode("-0x10"), decode("#ff"), decode("010"), decode("0")], [Some(12), Some(-16), Some(255), Some(8), Some(0)]);
        assert_eq!([decode(""), decode("0x-1"), decode("a"), decode("99999999999999999999")], [None; 4]);
    }
}

#[cfg(test)]
mod content_tests {
    use super::*;

    const OBJ_BOOL: &str = "(Ljava/lang/Object;)Z";

    fn vm17() -> Vm {
        let mut vm = Vm::empty();
        vm.register_android_framework();
        vm.switch_api_profile(crate::profile::ApiProfile::Android17);
        vm
    }

    fn new(vm: &mut Vm, class: &str) -> u32 {
        let h = vm.alloc_object(class).unwrap();
        vm.call_instance(h, "<init>", "()V", &[h]).unwrap();
        h
    }

    fn int(r: Result<Outcome, VmError>) -> i32 {
        match r { Ok(Outcome::ReturnInt(v)) => v, other => panic!("{other:?}") }
    }

    #[test]
    fn collections_compare_by_content() {
        let _turn = crate::profile_turn();
        let mut vm = vm17();
        let (a, b) = (new(&mut vm, LIST), new(&mut vm, LIST));
        let arr = vm.alloc_array("[Ljava/lang/String;", 2).unwrap();
        for (i, s) in ["uno", "dos"].iter().enumerate() {
            for l in [a, b] { let h = vm.alloc_string(s); vm.call_instance(l, "add", OBJ_BOOL, &[l, h]).unwrap(); }
            let h = vm.alloc_string(s);
            vm.array_set_at(arr, i, h as u64).unwrap();
        }
        let Ok(Outcome::ReturnObject(fixed)) = vm.call_static_sig("Ljava/util/Arrays;", "asList", "([Ljava/lang/Object;)Ljava/util/List;", &[arr]) else { panic!() };
        for (x, y) in [(a, b), (a, fixed), (fixed, a)] {
            assert_eq!(int(vm.call_instance(x, "equals", OBJ_BOOL, &[x, y])), 1);
            assert_eq!(int(vm.call_instance(x, "hashCode", "()I", &[x])), int(vm.call_instance(y, "hashCode", "()I", &[y])));
        }
        // Una lista sirve de clave, y un mapa se compara por sus parejas.
        let (m, n) = (new(&mut vm, "Ljava/util/HashMap;"), new(&mut vm, "Ljava/util/HashMap;"));
        for (map, key) in [(m, a), (n, b)] {
            vm.call_instance(map, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[map, key, key]).unwrap();
        }
        assert_eq!(int(vm.call_instance(m, "containsKey", OBJ_BOOL, &[m, fixed])), 1);
        assert_eq!(int(vm.call_instance(m, "equals", OBJ_BOOL, &[m, n])), 1);
        let extra = vm.alloc_string("tres");
        vm.call_instance(b, "add", OBJ_BOOL, &[b, extra]).unwrap();
        assert_eq!(int(vm.call_instance(a, "equals", OBJ_BOOL, &[a, b])), 0);
        assert_eq!(int(vm.call_instance(a, "equals", OBJ_BOOL, &[a, m])), 0);
        // Dos objetos corrientes siguen siendo distintos.
        let (o, p) = (new(&mut vm, OBJ), new(&mut vm, OBJ));
        assert_eq!(int(vm.call_instance(o, "equals", OBJ_BOOL, &[o, p])), 0);
    }

    #[test]
    fn priority_blocking_queue_orders() {
        let _turn = crate::profile_turn();
        let mut vm = vm17();
        let q = new(&mut vm, PBQ);
        for s in ["c", "a", "b"] {
            let h = vm.alloc_string(s);
            vm.call_instance(q, "put", "(Ljava/lang/Object;)V", &[q, h]).unwrap();
        }
        for s in ["a", "b", "c"] {
            let Ok(Outcome::ReturnObject(h)) = vm.call_instance(q, "take", "()Ljava/lang/Object;", &[q]) else { panic!() };
            assert_eq!(vm.string_value(h), Some(s));
        }
    }

    #[test]
    fn standard_charsets_encode() {
        let _turn = crate::profile_turn();
        let mut vm = vm17();
        // La constante, como la crea la primera lectura: aún sin nombre.
        const CHARSET: &str = "Ljava/nio/charset/Charset;";
        let cs = vm.alloc_object(CHARSET).unwrap();
        vm.statics.insert(("Ljava/nio/charset/StandardCharsets;".into(), "ISO_8859_1".into(), CHARSET.into()), cs);
        let s = vm.alloc_string("\u{82}é");
        let Ok(Outcome::ReturnObject(b)) = vm.call_instance(s, "getBytes", "(Ljava/nio/charset/Charset;)[B", &[s, cs]) else { panic!() };
        assert_eq!(vm.array_len(b), Some(2));
    }

    #[test]
    fn atomic_updater_counts_down() {
        let _turn = crate::profile_turn();
        let mut vm = vm17();
        let n = new(&mut vm, "Ljava/util/concurrent/atomic/AtomicInteger;");
        assert_eq!(int(vm.call_instance(n, "decrementAndGet", "()I", &[n])), -1);
        assert_eq!(int(vm.call_instance(n, "addAndGet", "(I)I", &[n, 5])), 4);
    }

    #[test]
    fn registered_callbacks_survive_the_collector() {
        let _turn = crate::profile_turn();
        let mut vm = vm17();
        let cb = vm.alloc_object(OBJ).unwrap();
        vm.activity_callbacks.push((0, cb));
        // Fuera de las últimas reservas, que también son raíces.
        for i in 0..4096 { vm.alloc_string(&i.to_string()); }
        vm.local_roots.clear();
        vm.gc();
        assert_eq!(vm.object_class(cb), Some(OBJ));
    }

    #[test]
    fn services_answer_no_by_default() {
        let _turn = crate::profile_turn();
        let mut vm = vm17();
        const AM: &str = "Landroid/app/ActivityManager;";
        // Declarado como cuando el DEX de una app lo nombra.
        vm.classes.get_mut(AM).unwrap().methods.push(MethodInfo {
            name: "isLowRamDevice".into(), access_flags: 1, signature: "()Z".into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) });
        let am = vm.alloc_object(AM).unwrap();
        assert_eq!(int(vm.call_instance(am, "isLowRamDevice", "()Z", &[am])), 0);
    }

    #[test]
    fn descriptors_are_real() {
        let _turn = crate::profile_turn();
        let mut vm = vm17();
        let path = std::env::temp_dir().join(format!("a2-fd17-{}", std::process::id()));
        std::fs::write(&path, b"hola").unwrap();
        let (file, text) = (vm.alloc_object(FILE).unwrap(), vm.alloc_string(path.to_str().unwrap()));
        vm.call_instance(file, "<init>", "(Ljava/lang/String;)V", &[file, text]).unwrap();
        const PFD: &str = "Landroid/os/ParcelFileDescriptor;";
        let r = vm.call_static_sig(PFD, "open", "(Ljava/io/File;I)Landroid/os/ParcelFileDescriptor;", &[file, 0x1000_0000]);
        std::fs::remove_file(&path).unwrap();
        let Ok(Outcome::ReturnObject(fd)) = r else { panic!("{r:?}") };
        assert!(int(vm.call_instance(fd, "getFd", "()I", &[fd])) > 2);
        let Ok(Outcome::ReturnWide(4)) = vm.call_instance(fd, "getStatSize", "()J", &[fd]) else { panic!() };
    }

    #[test]
    fn remove_all_y_replace_all_cambian_la_lista() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let [a, b, c] = ["a", "b", "c"].map(|t| vm.alloc_string(t));
        let (list, other) = (vm.new_list(&[a, b, c, b]).unwrap(), vm.new_list(&[b]).unwrap());
        assert!(matches!(vm.defaults17_call("Ljava/util/ArrayList;", &[list, other], "(Ljava/util/Collection;)Z", "removeAll"), Some(Ok(Outcome::ReturnInt(1)))));
        assert_eq!(vm.iterable_elements(list).unwrap(), [a, c]);
        assert!(matches!(vm.defaults17_call("Ljava/util/ArrayList;", &[list, other], "(Ljava/util/Collection;)Z", "retainAll"), Some(Ok(Outcome::ReturnInt(1)))));
        assert!(vm.iterable_elements(list).unwrap().is_empty());
    }

    #[test]
    fn entry_set_a_lista_guarda_entradas() {
        const COL: &str = "(Ljava/util/Collection;)V";
        let mut vm = Vm::empty();
        let (k, v) = (vm.alloc_string("k"), vm.alloc_string("v"));
        let map = vm.alloc_object("Ljava/util/HashMap;").unwrap();
        vm.call_instance(map, "<init>", "()V", &[map]).unwrap();
        vm.call_instance(map, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[map, k, v]).unwrap();
        let Outcome::ReturnObject(set) = vm.call_instance(map, "entrySet", "()Ljava/util/Set;", &[map]).unwrap() else { panic!() };
        let list = vm.alloc_object("Ljava/util/ArrayList;").unwrap();
        vm.call_instance(list, "<init>", COL, &[list, set]).unwrap();
        let entry = vm.iterable_elements(list).unwrap()[0];
        assert!(matches!(vm.call_instance(entry, "getValue", "()Ljava/lang/Object;", &[entry]).unwrap(), Outcome::ReturnObject(x) if x == v));
    }
}
