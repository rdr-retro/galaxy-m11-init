//! `android.net.Uri`, `Uri.Builder` y `ContentUris` del perfil Android 17.
//! El texto codificado es la única verdad: cada getter lo parte y descodifica
//! como documenta la API. El perfil 2.0 usa su propia versión (`eclair.rs`).
use super::*;

const URI: &str = "Landroid/net/Uri;";
const BUILDER: &str = "Landroid/net/Uri$Builder;";
const STR: &str = "Ljava/lang/String;";

/// Una Uri partida; todo sigue codificado. `opaque` excluye autoridad y ruta.
#[derive(Default, Clone, Debug, PartialEq)]
struct Parts {
    scheme: Option<String>,
    opaque: Option<String>,
    authority: Option<String>,
    path: Option<String>,
    query: Option<String>,
    fragment: Option<String>,
}

fn encode(s: &str, allow: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || "_-!.~'()*".contains(c) || allow.contains(c) {
            out.push(c);
        } else {
            let mut buf = [0; 4];
            for b in c.encode_utf8(&mut buf).bytes() { out.push_str(&format!("%{b:02X}")); }
        }
    }
    out
}

fn decode(s: &str, plus: bool) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        match b[i] {
            b'%' => match s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(v) => { out.push(v); i += 2; }
                None => out.extend("\u{fffd}".bytes()),
            },
            b'+' if plus => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Parts {
    fn parse(s: &str) -> Parts {
        let (body, fragment) = match s.split_once('#') { Some((b, f)) => (b, Some(f.to_string())), None => (s, None) };
        let (scheme, rest) = match body.split_once(':') { Some((s, r)) => (Some(s.to_string()), r), None => (None, body) };
        if scheme.is_some() && !rest.starts_with('/') {
            return Parts { scheme, opaque: Some(rest.to_string()), fragment, ..Default::default() };
        }
        let (main, query) = match rest.split_once('?') { Some((m, q)) => (m, Some(q.to_string())), None => (rest, None) };
        let (authority, path) = match main.strip_prefix("//") {
            Some(r) => { let i = r.find(['/', '\\']).unwrap_or(r.len()); (Some(r[..i].to_string()), &r[i..]) }
            None => (None, main),
        };
        Parts { scheme, opaque: None, authority, path: Some(path.to_string()), query, fragment }
    }

    /// Lo que va entre el esquema y el fragmento.
    fn ssp(&self) -> String {
        if let Some(o) = &self.opaque { return o.clone(); }
        let mut s = String::new();
        if let Some(a) = &self.authority { s.push_str("//"); s.push_str(a); }
        s.push_str(self.path.as_deref().unwrap_or(""));
        if let Some(q) = &self.query { s.push('?'); s.push_str(q); }
        s
    }

    fn text(&self) -> String {
        let mut s = self.scheme.as_ref().map(|v| format!("{v}:")).unwrap_or_default() + &self.ssp();
        if let Some(f) = &self.fragment { s.push('#'); s.push_str(f); }
        s
    }

    fn append_path(&mut self, seg: &str) {
        let old = self.path.take().unwrap_or_default();
        self.path = Some(if old.ends_with('/') { old + seg } else { old + "/" + seg });
    }

    fn host_port(&self) -> (Option<&str>, i32) {
        let Some(a) = self.authority.as_deref() else { return (None, -1) };
        let a = &a[a.rfind('@').map_or(0, |i| i + 1)..];
        match a.rsplit_once(':') {
            Some((h, p)) if p.bytes().all(|c| c.is_ascii_digit()) => (Some(h), p.parse().unwrap_or(-1)),
            _ => (Some(a), -1),
        }
    }

    fn segments(&self) -> Vec<String> {
        self.path.as_deref().unwrap_or("").split('/').filter(|s| !s.is_empty()).map(|s| decode(s, false)).collect()
    }

    /// Parámetros en orden: nombre codificado y valor codificado.
    fn params(&self) -> Vec<(&str, &str)> {
        let Some(q) = self.query.as_deref() else { return Vec::new() };
        q.split('&').filter(|p| !p.is_empty()).map(|p| p.split_once('=').unwrap_or((p, ""))).collect()
    }
}

impl Vm {
    fn uri17_parts(&self, h: u32) -> Parts {
        Parts::parse(self.string_value(self.obj_field(h, URI, "mUri", STR)).unwrap_or(""))
    }

    fn uri17_object(&mut self, text: &str) -> Result<Outcome, VmError> {
        let uri = self.alloc_object(URI)?;
        let mark = self.local_roots.len();
        self.local_roots.push(uri);
        let h = self.alloc_string(text);
        self.local_roots.truncate(mark);
        self.set_obj_field(uri, URI, "mUri", STR, h);
        Ok(Outcome::ReturnObject(uri))
    }

    /// Las partes del Builder viven en el propio objeto; 0 es «sin poner».
    fn uri17_builder(&self, h: u32) -> Parts {
        let get = |f: &str| {
            let v = self.obj_field(h, BUILDER, f, STR);
            if v == 0 { None } else { self.string_value(v).map(str::to_string) }
        };
        Parts { scheme: get("scheme"), opaque: get("opaquePart"), authority: get("authority"),
                path: get("path"), query: get("query"), fragment: get("fragment") }
    }

    fn uri17_store(&mut self, h: u32, p: &Parts) {
        for (f, v) in [("scheme", &p.scheme), ("opaquePart", &p.opaque), ("authority", &p.authority),
                       ("path", &p.path), ("query", &p.query), ("fragment", &p.fragment)] {
            let s = v.as_ref().map_or(0, |v| self.alloc_string(v));
            self.set_obj_field(h, BUILDER, f, STR, s);
        }
    }

    fn uri17_strings(&mut self, class: &str, items: &[String]) -> Result<Outcome, VmError> {
        let list = self.alloc_object(class)?;
        let mark = self.local_roots.len();
        self.local_roots.push(list);
        let r = (|| {
            self.call_instance(list, "<init>", "()V", &[list])?;
            for s in items {
                let h = self.alloc_string(s);
                self.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, h])?;
            }
            Ok(Outcome::ReturnObject(list))
        })();
        self.local_roots.truncate(mark);
        r
    }

    pub(super) fn uri17_dispatch(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        match declaring {
            URI => self.uri17_call(args, sig, name).transpose(),
            BUILDER => self.uri17_builder_call(args, name).transpose(),
            "Landroid/content/ContentUris;" => self.uri17_ids(args, name).transpose(),
            _ => None,
        }
    }

    fn uri17_text(&mut self, v: Option<String>) -> Outcome {
        Outcome::ReturnObject(v.map_or(0, |v| self.alloc_string(&v)))
    }

    fn uri17_arg(&self, args: &[u32], i: usize) -> Option<String> {
        args.get(i).filter(|h| **h != 0).and_then(|h| self.string_value(*h)).map(str::to_string)
    }

    fn uri17_need(&self, args: &[u32], i: usize) -> Result<String, VmError> {
        self.uri17_arg(args, i).ok_or(VmError::NullPointer { pc: 0 })
    }

    fn uri17_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        // Estáticos.
        match name {
            "parse" => { let s = self.uri17_need(args, 0)?; return self.uri17_object(&s).map(Some); }
            "encode" => {
                let allow = if sig.starts_with("(Ljava/lang/String;Ljava/lang/String;)") { self.uri17_arg(args, 1) } else { None };
                let v = self.uri17_arg(args, 0).map(|s| encode(&s, allow.as_deref().unwrap_or("")));
                return Ok(Some(self.uri17_text(v)));
            }
            "decode" => { let v = self.uri17_arg(args, 0).map(|s| decode(&s, false)); return Ok(Some(self.uri17_text(v))); }
            "fromParts" => {
                let (scheme, ssp) = (self.uri17_need(args, 0)?, self.uri17_need(args, 1)?);
                let p = Parts { scheme: Some(scheme), opaque: Some(encode(&ssp, "")),
                    fragment: self.uri17_arg(args, 2).map(|f| encode(&f, "")), ..Default::default() };
                return self.uri17_object(&p.text()).map(Some);
            }
            "fromFile" => {
                let file = args.first().copied().unwrap_or(0);
                if file == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                let Outcome::ReturnObject(h) = self.call_instance(file, "getAbsolutePath", "()Ljava/lang/String;", &[file])? else { return Ok(None) };
                let path = self.string_value(h).unwrap_or("").to_string();
                return self.uri17_object(&format!("file://{}", encode(&path, "/"))).map(Some);
            }
            "withAppendedPath" => {
                let base = args.first().copied().unwrap_or(0);
                if base == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                let mut p = self.uri17_parts(base);
                p.append_path(&self.uri17_need(args, 1)?);
                return self.uri17_object(&p.text()).map(Some);
            }
            _ => {}
        }
        let recv = args.first().copied().unwrap_or(0);
        if recv == 0 || self.obj_field(recv, URI, "mUri", STR) == 0 { return Ok(None); }
        let p = self.uri17_parts(recv);
        let plain = |v: &Option<String>| v.as_ref().map(|s| decode(s, false));
        let opaque_check = || match p.opaque {
            Some(_) => Err(VmError::Throw("Ljava/lang/UnsupportedOperationException;".into(), "This isn't a hierarchical URI.".into())),
            None => Ok(()),
        };
        let text = match name {
            "toString" => return Ok(Some(Outcome::ReturnObject(self.obj_field(recv, URI, "mUri", STR)))),
            "getScheme" => p.scheme,
            "getSchemeSpecificPart" => Some(decode(&p.ssp(), false)),
            "getEncodedSchemeSpecificPart" => Some(p.ssp()),
            "getAuthority" => plain(&p.authority),
            "getEncodedAuthority" => p.authority,
            "getUserInfo" => p.authority.as_ref().and_then(|a| a.rsplit_once('@')).map(|(u, _)| decode(u, false)),
            "getEncodedUserInfo" => p.authority.as_ref().and_then(|a| a.rsplit_once('@')).map(|(u, _)| u.to_string()),
            "getHost" => p.host_port().0.map(|h| decode(h, false)),
            "getPath" => plain(&p.path),
            "getEncodedPath" => p.path,
            "getQuery" => plain(&p.query),
            "getEncodedQuery" => p.query,
            "getFragment" => plain(&p.fragment),
            "getEncodedFragment" => p.fragment,
            "getLastPathSegment" => p.segments().pop(),
            "getQueryParameter" => {
                let key = encode(&self.uri17_need(args, 1)?, "");
                opaque_check()?;
                p.params().iter().find(|(k, _)| *k == key).map(|(_, v)| decode(v, true))
            }
            _ => {
                let out = match name {
                    "getPort" => Outcome::ReturnInt(p.host_port().1),
                    // Dos Uri son iguales si se escriben igual.
                    "equals" => {
                        let o = args.get(1).copied().unwrap_or(0);
                        let same = o != 0 && self.object_class(o).is_some_and(|c| self.class_is(c, URI))
                            && self.uri17_parts(o).text() == self.uri17_parts(recv).text();
                        Outcome::ReturnInt(i32::from(same))
                    }
                    "hashCode" => Outcome::ReturnInt(self.uri17_parts(recv).text().encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))),
                    "isHierarchical" => Outcome::ReturnInt(i32::from(p.opaque.is_none())),
                    "isOpaque" => Outcome::ReturnInt(i32::from(p.opaque.is_some())),
                    "isRelative" => Outcome::ReturnInt(i32::from(p.scheme.is_none())),
                    "isAbsolute" => Outcome::ReturnInt(i32::from(p.scheme.is_some())),
                    "getPathSegments" => self.uri17_strings("Ljava/util/ArrayList;", &p.segments())?,
                    "getQueryParameterNames" => {
                        opaque_check()?;
                        let mut names: Vec<String> = Vec::new();
                        for (k, _) in p.params() { let k = decode(k, false); if !names.contains(&k) { names.push(k); } }
                        self.uri17_strings("Ljava/util/LinkedHashSet;", &names)?
                    }
                    "getQueryParameters" => {
                        let key = encode(&self.uri17_need(args, 1)?, "");
                        opaque_check()?;
                        let v: Vec<String> = p.params().iter().filter(|(k, _)| *k == key).map(|(_, v)| decode(v, false)).collect();
                        self.uri17_strings("Ljava/util/ArrayList;", &v)?
                    }
                    "getBooleanQueryParameter" => {
                        let key = encode(&self.uri17_need(args, 1)?, "");
                        opaque_check()?;
                        let v = p.params().iter().find(|(k, _)| *k == key).map(|(_, v)| decode(v, true).to_lowercase());
                        Outcome::ReturnInt(v.map_or(args.get(2).copied().unwrap_or(0) as i32, |v| i32::from(v != "false" && v != "0")))
                    }
                    "normalizeScheme" => match &p.scheme {
                        Some(s) if s.to_lowercase() != *s => {
                            let n = Parts { scheme: Some(s.to_lowercase()), ..p.clone() };
                            self.uri17_object(&n.text())?
                        }
                        _ => Outcome::ReturnObject(recv),
                    },
                    "buildUpon" => {
                        let b = self.alloc_object(BUILDER)?;
                        let mark = self.local_roots.len();
                        self.local_roots.push(b);
                        self.uri17_store(b, &p);
                        self.local_roots.truncate(mark);
                        Outcome::ReturnObject(b)
                    }
                    "equals" => {
                        let other = args.get(1).copied().unwrap_or(0);
                        Outcome::ReturnInt(i32::from(other == recv || self.object_class(other) == Some(URI)
                            && self.string_value(self.obj_field(other, URI, "mUri", STR)).unwrap_or("") == p.text()))
                    }
                    "compareTo" => {
                        let other = args.get(1).copied().unwrap_or(0);
                        if other == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                        let (a, b) = (p.text(), self.uri17_parts(other).text());
                        let (a, b): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
                        let diff = a.iter().zip(&b).find(|(x, y)| x != y).map(|(x, y)| *x as i32 - *y as i32);
                        Outcome::ReturnInt(diff.unwrap_or(a.len() as i32 - b.len() as i32))
                    }
                    "hashCode" => Outcome::ReturnInt(p.text().encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))),
                    _ => return Ok(None),
                };
                return Ok(Some(out));
            }
        };
        Ok(Some(self.uri17_text(text)))
    }

    fn uri17_builder_call(&mut self, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let recv = args.first().copied().unwrap_or(0);
        if recv == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let mut p = self.uri17_builder(recv);
        let a = self.uri17_arg(args, 1);
        let coded = |allow: &str| a.as_ref().map(|s| encode(s, allow));
        match name {
            "<init>" => return Ok(Some(Outcome::ReturnVoid)),
            "scheme" => p.scheme = a,
            "authority" => { p.authority = coded(""); p.opaque = None; }
            "encodedAuthority" => { p.authority = a; p.opaque = None; }
            "opaquePart" => p.opaque = coded(""),
            "encodedOpaquePart" => p.opaque = a,
            "path" => { p.path = coded("/"); p.opaque = None; }
            "encodedPath" => { p.path = a; p.opaque = None; }
            "appendPath" => { p.append_path(&coded("").ok_or(VmError::NullPointer { pc: 0 })?); p.opaque = None; }
            "appendEncodedPath" => { p.append_path(&a.ok_or(VmError::NullPointer { pc: 0 })?); p.opaque = None; }
            "query" => { p.query = coded(""); p.opaque = None; }
            "encodedQuery" => { p.query = a; p.opaque = None; }
            "clearQuery" => { p.query = None; p.opaque = None; }
            "fragment" => p.fragment = coded(""),
            "encodedFragment" => p.fragment = a,
            "appendQueryParameter" => {
                let null = || "null".to_string();
                let v = self.uri17_arg(args, 2).map(|s| encode(&s, ""));
                let pair = format!("{}={}", coded("").unwrap_or_else(null), v.unwrap_or_else(null));
                p.query = Some(match p.query { Some(q) if !q.is_empty() => q + "&" + &pair, _ => pair });
                p.opaque = None;
            }
            "build" | "toString" => {
                if p.opaque.is_some() {
                    if p.scheme.is_none() {
                        return Err(VmError::Throw("Ljava/lang/UnsupportedOperationException;".into(), "An opaque URI must have a scheme.".into()));
                    }
                } else if p.scheme.is_some() || p.authority.is_some() {
                    // Con esquema o autoridad la ruta es absoluta.
                    if let Some(path) = p.path.as_mut().filter(|s| !s.is_empty() && !s.starts_with('/')) { path.insert(0, '/'); }
                }
                let text = p.text();
                return if name == "build" { self.uri17_object(&text).map(Some) } else { Ok(Some(self.uri17_text(Some(text)))) };
            }
            _ => return Ok(None),
        }
        self.uri17_store(recv, &p);
        Ok(Some(Outcome::ReturnObject(recv)))
    }

    fn uri17_ids(&mut self, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let target = args.first().copied().unwrap_or(0);
        if target == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let id = || (args.get(1).copied().unwrap_or(0) as u64 | (args.get(2).copied().unwrap_or(0) as u64) << 32) as i64;
        Ok(Some(match name {
            "parseId" => match self.uri17_parts(target).segments().pop() {
                None => Outcome::ReturnWide(-1),
                Some(s) => Outcome::ReturnWide(s.parse().map_err(|_|
                    VmError::Throw("Ljava/lang/NumberFormatException;".into(), format!("For input string: \"{s}\"")))?),
            },
            "withAppendedId" => {
                let mut p = self.uri17_parts(target);
                p.append_path(&id().to_string());
                self.uri17_object(&p.text())?
            }
            "removeId" => {
                let mut p = self.uri17_parts(target);
                if !p.segments().pop().is_some_and(|s| s.parse::<i64>().is_ok()) {
                    return Err(VmError::Throw("Ljava/lang/IllegalArgumentException;".into(), "No path segments to remove".into()));
                }
                if let Some(path) = p.path.as_mut() { let n = path.trim_end_matches('/').rfind('/').unwrap_or(0); path.truncate(n); }
                self.uri17_object(&p.text())?
            }
            "appendId" => {
                let mut p = self.uri17_builder(target);
                p.append_path(&id().to_string());
                self.uri17_store(target, &p);
                Outcome::ReturnObject(target)
            }
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_android() {
        let p = Parts::parse("https://ana@casa.es:8443/a%20b/c?x=1&y=a+b%26&x=2&z#fin");
        assert_eq!(p.host_port(), (Some("casa.es"), 8443));
        assert_eq!(p.segments(), ["a b", "c"]);
        assert_eq!(p.params(), [("x", "1"), ("y", "a+b%26"), ("x", "2"), ("z", "")]);
        assert_eq!((decode("a+b%26", true), decode("a+b%26", false)), ("a b&".into(), "a+b&".into()));
        assert_eq!(p.fragment.as_deref(), Some("fin"));
        for s in ["https://ana@casa.es:8443/a%20b/c?x=1#fin", "mailto:a@b.c?subject=x", "file:///data/x.pb", "content://m/5", "", "ruta/sola?q", "//h/p", "tel:1#2"] {
            assert_eq!(Parts::parse(s).text(), s);
        }
    }

    #[test]
    fn opaque_and_relative() {
        let p = Parts::parse("mailto:a@b.c");
        assert_eq!((p.opaque.as_deref(), p.path, p.authority), (Some("a@b.c"), None, None));
        let r = Parts::parse("a/b");
        assert!(r.scheme.is_none() && r.opaque.is_none() && r.segments() == ["a", "b"]);
        assert_eq!(Parts::parse("http://[::1]:80/").host_port(), (Some("[::1]"), 80));
        assert_eq!(Parts::parse("http://casa").host_port(), (Some("casa"), -1));
    }

    #[test]
    fn encodes_and_appends() {
        assert_eq!(encode("ñ a/b", "/"), "%C3%B1%20a/b");
        assert_eq!(decode("%zz%C3%B1", false), "\u{fffd}zzñ");
        let mut p = Parts { scheme: Some("android".into()), authority: Some("app".into()), ..Default::default() };
        p.append_path("files");
        p.append_path("x.pb");
        assert_eq!(p.text(), "android://app/files/x.pb");
    }
}
