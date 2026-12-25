//! ASTEROID: framework classes that Android 2.0 (Éclair) APKs use
//! and the VM did not provide, chosen by measured impact with
//! `apk-audit` over the SDK 2.0 system apps (Browser, Contacts,
//! Email, Mms, Music, Settings and the providers).
//!
//! Each class follows the Éclair Java source semantics. Cursor
//! adapters (MergeCursor, ArrayListCursor) materialise their rows
//! once into the VM's native cursor table, so every existing Cursor
//! method works on them unchanged; they do not requery.

use super::*;

/// Éclair framework collection factories (`com.<vendor>.android.collect`).
/// They are recognised by suffix in the descriptors an app references,
/// so no vendor package name is hard-coded here.
const MAPS: &str = "/android/collect/Maps;";
const LISTS: &str = "/android/collect/Lists;";
const SETS: &str = "/android/collect/Sets;";

pub(crate) fn is_collect_helper(desc: &str) -> bool { collect_kind(desc).is_some() }

fn collect_kind(desc: &str) -> Option<&'static str> {
    if !desc.starts_with("Lcom/") {
        return None;
    }
    [MAPS, LISTS, SETS].into_iter().find(|k| desc.ends_with(k) && desc.matches('/').count() == 4)
}
const DB_UTILS: &str = "Landroid/database/DatabaseUtils;";
const CHAR_BUF: &str = "Landroid/database/CharArrayBuffer;";
const MERGE_CURSOR: &str = "Landroid/database/MergeCursor;";
const LIST_CURSOR: &str = "Lcom/android/internal/database/ArrayListCursor;";
const URI: &str = "Ljava/net/URI;";
const CALLBACKS: &str = "Landroid/os/RemoteCallbackList;";

fn m(name: &str, sig: &str) -> MethodInfo {
    MethodInfo {
        name: name.to_string(),
        access_flags: 0x0001,
        signature: sig.to_string(),
        kind: MethodKind::Native(NativeFn::EclairFn),
    }
}

fn sm(name: &str, sig: &str) -> MethodInfo {
    MethodInfo { access_flags: 0x0009, ..m(name, sig) }
}

fn f(name: &str, ty: &str) -> FieldInfo {
    FieldInfo { name: name.to_string(), type_desc: ty.to_string(), access_flags: 0x0001 }
}

fn class(descriptor: &str, superclass: &str, fields: Vec<FieldInfo>, methods: Vec<MethodInfo>) -> ClassInfo {
    ClassInfo {
        descriptor: descriptor.to_string(),
        superclass: Some(superclass.to_string()),
        static_fields: Vec::new(),
        instance_fields: fields,
        methods,
    }
}

/// RFC 3986 appendix B split, with the authority broken into
/// user-info, host and port as java.net.URI does.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct UriParts {
    pub scheme: Option<String>,
    pub ssp: String,
    pub authority: Option<String>,
    pub user_info: Option<String>,
    pub host: Option<String>,
    pub port: i32,
    pub path: Option<String>,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

impl UriParts {
    pub(crate) fn parse(input: &str) -> Result<UriParts, String> {
        if let Some((i, c)) = input
            .char_indices()
            .find(|(_, c)| c.is_control() || matches!(c, ' ' | '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}'))
        {
            return Err(format!("Illegal character {c:?} at index {i}: {input}"));
        }
        let bytes = input.as_bytes();
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'%' {
                let ok = bytes.get(i + 1).is_some_and(|c| c.is_ascii_hexdigit())
                    && bytes.get(i + 2).is_some_and(|c| c.is_ascii_hexdigit());
                if !ok {
                    return Err(format!("Malformed escape pair at index {i}: {input}"));
                }
            }
        }
        let mut out = UriParts { port: -1, ..Default::default() };
        let (rest, fragment) = match input.find('#') {
            Some(i) => (&input[..i], Some(input[i + 1..].to_string())),
            None => (input, None),
        };
        out.fragment = fragment;
        let scheme_end = rest.find(':').filter(|&i| {
            i > 0
                && rest[..i].starts_with(|c: char| c.is_ascii_alphabetic())
                && rest[..i].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        });
        let after_scheme = match scheme_end {
            Some(i) => {
                out.scheme = Some(rest[..i].to_string());
                &rest[i + 1..]
            }
            None => rest,
        };
        if out.scheme.is_some() && after_scheme.is_empty() {
            return Err(format!("Expected scheme-specific part at index {}: {input}", rest.len()));
        }
        out.ssp = after_scheme.to_string();
        // Opaque URI (mailto:x, tel:1): no path/query components.
        if out.scheme.is_some() && !after_scheme.starts_with('/') {
            return Ok(out);
        }
        let (hier, query) = match after_scheme.find('?') {
            Some(i) => (&after_scheme[..i], Some(after_scheme[i + 1..].to_string())),
            None => (after_scheme, None),
        };
        out.query = query;
        let path = if let Some(auth_and_path) = hier.strip_prefix("//") {
            let end = auth_and_path.find('/').unwrap_or(auth_and_path.len());
            let authority = &auth_and_path[..end];
            if !authority.is_empty() {
                out.authority = Some(authority.to_string());
                let (user, hostport) = match authority.rfind('@') {
                    Some(i) => (Some(authority[..i].to_string()), &authority[i + 1..]),
                    None => (None, authority),
                };
                // [v6]:port or host:port; a non-numeric port leaves a
                // registry-based authority with no host, as in Java.
                let (host, port) = if hostport.starts_with('[') {
                    match hostport.find(']') {
                        Some(i) => (&hostport[..=i], hostport[i + 1..].strip_prefix(':')),
                        None => return Err(format!("Expected closing bracket for IPv6 address: {input}")),
                    }
                } else {
                    match hostport.rfind(':') {
                        Some(i) => (&hostport[..i], Some(&hostport[i + 1..])),
                        None => (hostport, None),
                    }
                };
                let port_ok = match port {
                    None | Some("") => true,
                    Some(p) => p.parse::<u16>().map(|v| out.port = v as i32).is_ok(),
                };
                if port_ok && !host.is_empty() {
                    out.user_info = user;
                    out.host = Some(host.to_string());
                } else {
                    out.port = -1;
                }
            }
            &auth_and_path[end..]
        } else {
            hier
        };
        out.path = Some(path.to_string());
        Ok(out)
    }

    pub(crate) fn is_opaque(&self) -> bool {
        self.scheme.is_some() && self.path.is_none()
    }

    pub(crate) fn to_uri_string(&self) -> String {
        let mut s = String::new();
        if let Some(sc) = &self.scheme {
            s.push_str(sc);
            s.push(':');
        }
        if self.is_opaque() {
            s.push_str(&self.ssp);
        } else {
            if let Some(a) = &self.authority {
                s.push_str("//");
                s.push_str(a);
            }
            if let Some(p) = &self.path {
                s.push_str(p);
            }
            if let Some(q) = &self.query {
                s.push('?');
                s.push_str(q);
            }
        }
        if let Some(fr) = &self.fragment {
            s.push('#');
            s.push_str(fr);
        }
        s
    }

    /// RFC 2396 §5.2 resolution as java.net.URI.resolve implements
    /// it (including the empty-reference special case).
    pub(crate) fn resolve(&self, r: &UriParts) -> UriParts {
        if r.scheme.is_some() || self.is_opaque() || r.is_opaque() {
            return r.clone();
        }
        // "#frag" alone: base with the new fragment.
        if r.authority.is_none() && r.path.as_deref() == Some("") && r.query.is_none() {
            if r.fragment.is_some() {
                let mut out = self.clone();
                out.fragment = r.fragment.clone();
                out.ssp = out.to_uri_string();
                return out;
            }
            return self.clone();
        }
        let mut out = UriParts { scheme: self.scheme.clone(), port: -1, ..Default::default() };
        out.fragment = r.fragment.clone();
        out.query = r.query.clone();
        if r.authority.is_some() {
            out.authority = r.authority.clone();
            out.user_info = r.user_info.clone();
            out.host = r.host.clone();
            out.port = r.port;
            out.path = r.path.clone();
        } else {
            out.authority = self.authority.clone();
            out.user_info = self.user_info.clone();
            out.host = self.host.clone();
            out.port = self.port;
            let rp = r.path.clone().unwrap_or_default();
            let path = if rp.starts_with('/') {
                rp
            } else {
                let base = self.path.clone().unwrap_or_default();
                let dir = match base.rfind('/') {
                    Some(i) => &base[..=i],
                    None => "",
                };
                format!("{dir}{rp}")
            };
            out.path = Some(remove_dot_segments(&path));
        }
        let mut ssp = out.to_uri_string();
        if let Some(sc) = &out.scheme {
            ssp = ssp[sc.len() + 1..].to_string();
        }
        if let Some(fr) = &out.fragment {
            ssp.truncate(ssp.len() - fr.len() - 1);
        }
        out.ssp = ssp;
        out
    }
}

fn remove_dot_segments(path: &str) -> String {
    let absolute = path.starts_with('/');
    let trailing = path.ends_with("/.") || path.ends_with("/..") || path.ends_with('/');
    let mut stack: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if stack.last().is_some_and(|s| *s != "..") {
                    stack.pop();
                } else if !absolute {
                    stack.push("..");
                }
            }
            s => stack.push(s),
        }
    }
    let mut out = String::new();
    if absolute {
        out.push('/');
    }
    out.push_str(&stack.join("/"));
    if trailing && !stack.is_empty() {
        out.push('/');
    }
    out
}

/// Characters java.net.URI's multi-argument constructors quote.
fn quote_component(s: &str, extra_allowed: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let ok = c.is_ascii_alphanumeric()
            || "_-!.~'()*".contains(c)
            || ",;:$&+=".contains(c)
            || extra_allowed.contains(c)
            || (!c.is_ascii() && !c.is_control() && !c.is_whitespace());
        if ok {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

impl Vm {
    /// Register the Éclair collection factories under every
    /// `Lcom/<vendor>/android/collect/{Maps,Lists,Sets};` that `types`
    /// (an app's dex type_ids) references. Existing classes win.
    pub fn register_collect_helpers(&mut self, types: &[String]) {
        for desc in types { self.register_collect_helper(desc); }
    }

    pub(super) fn register_collect_helper(&mut self, desc: &str) {
            let Some(kind) = collect_kind(desc) else { return };
            let methods = match kind {
                MAPS => vec![sm("newHashMap", "()Ljava/util/HashMap;")],
                LISTS => vec![
                    sm("newArrayList", "()Ljava/util/ArrayList;"),
                    sm("newArrayList", "([Ljava/lang/Object;)Ljava/util/ArrayList;"),
                ],
                _ => vec![
                    sm("newHashSet", "()Ljava/util/HashSet;"),
                    sm("newHashSet", "([Ljava/lang/Object;)Ljava/util/HashSet;"),
                    sm("newSortedSet", "()Ljava/util/SortedSet;"),
                    sm("newSortedSet", "([Ljava/lang/Object;)Ljava/util/SortedSet;"),
                ],
            };
            self.classes.entry(desc.to_string()).or_insert_with(|| class(desc, "Ljava/lang/Object;", vec![], methods));
    }

    pub(super) fn register_eclair_compat(&mut self) {
        let mut add = |vm: &mut Vm, info: ClassInfo| {
            vm.classes.entry(info.descriptor.clone()).or_insert(info);
        };
        let dex = self.dex.clone();
        for n in 0..dex.types.len() {
            if let Some(t) = dex.peek_type(n) { self.register_collect_helper(&t); }
        }
        // Gravity.apply existe desde API 1; las bibliotecas de soporte
        // preguntan además por la gravedad absoluta.
        self.classes.entry("Landroid/view/Gravity;".into()).or_insert_with(|| class("Landroid/view/Gravity;", "Ljava/lang/Object;", vec![], vec![
            sm("apply", "(IIILandroid/graphics/Rect;Landroid/graphics/Rect;)V"),
            sm("apply", "(IIILandroid/graphics/Rect;IILandroid/graphics/Rect;)V"),
            sm("getAbsoluteGravity", "(II)I"),
            sm("isVertical", "(I)Z"),
            sm("isHorizontal", "(I)Z"),
        ].into_iter().map(|m| MethodInfo { kind: MethodKind::Native(NativeFn::AndroidFrameworkFn), ..m }).collect()));
        // Exceptions whose constructors are inherited.
        for (desc, sup) in [
            ("Landroid/util/AndroidException;", "Ljava/lang/Exception;"),
            ("Landroid/util/AndroidRuntimeException;", "Ljava/lang/RuntimeException;"),
            ("Ljava/net/URISyntaxException;", "Ljava/lang/Exception;"),
            ("Landroid/database/sqlite/SQLiteException;", "Landroid/database/SQLException;"),
            ("Landroid/database/sqlite/SQLiteDoneException;", "Landroid/database/sqlite/SQLiteException;"),
            ("Landroid/database/sqlite/SQLiteConstraintException;", "Landroid/database/sqlite/SQLiteException;"),
            ("Landroid/os/RemoteException;", "Landroid/util/AndroidException;"),
            ("Landroid/os/DeadObjectException;", "Landroid/os/RemoteException;"),
        ] {
            add(self, class(desc, sup, vec![], vec![]));
        }
        add(self, class(CHAR_BUF, "Ljava/lang/Object;", vec![f("data", "[C"), f("sizeCopied", "I")], vec![
            m("<init>", "(I)V"),
            m("<init>", "([C)V"),
        ]));
        add(self, class(MERGE_CURSOR, "Landroid/database/AbstractCursor;", vec![], vec![
            m("<init>", "([Landroid/database/Cursor;)V"),
        ]));
        add(self, class(LIST_CURSOR, "Landroid/database/AbstractCursor;", vec![], vec![
            m("<init>", "([Ljava/lang/String;Ljava/util/ArrayList;)V"),
        ]));
        add(self, class(DB_UTILS, "Ljava/lang/Object;", vec![], vec![
            sm("sqlEscapeString", "(Ljava/lang/String;)Ljava/lang/String;"),
            sm("appendEscapedSQLString", "(Ljava/lang/StringBuilder;Ljava/lang/String;)V"),
            sm("appendValueToSql", "(Ljava/lang/StringBuilder;Ljava/lang/Object;)V"),
            sm("concatenateWhere", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            sm("longForQuery", "(Landroid/database/sqlite/SQLiteDatabase;Ljava/lang/String;[Ljava/lang/String;)J"),
            sm("stringForQuery", "(Landroid/database/sqlite/SQLiteDatabase;Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/String;"),
            sm("queryNumEntries", "(Landroid/database/sqlite/SQLiteDatabase;Ljava/lang/String;)J"),
            sm("cursorStringToContentValues", "(Landroid/database/Cursor;Ljava/lang/String;Landroid/content/ContentValues;)V"),
            sm("cursorStringToContentValues", "(Landroid/database/Cursor;Ljava/lang/String;Landroid/content/ContentValues;Ljava/lang/String;)V"),
            sm("cursorIntToContentValues", "(Landroid/database/Cursor;Ljava/lang/String;Landroid/content/ContentValues;)V"),
            sm("cursorIntToContentValues", "(Landroid/database/Cursor;Ljava/lang/String;Landroid/content/ContentValues;Ljava/lang/String;)V"),
            sm("cursorLongToContentValues", "(Landroid/database/Cursor;Ljava/lang/String;Landroid/content/ContentValues;)V"),
            sm("cursorLongToContentValues", "(Landroid/database/Cursor;Ljava/lang/String;Landroid/content/ContentValues;Ljava/lang/String;)V"),
            sm("cursorRowToContentValues", "(Landroid/database/Cursor;Landroid/content/ContentValues;)V"),
            sm("dumpCursor", "(Landroid/database/Cursor;)V"),
            sm("dumpCurrentRow", "(Landroid/database/Cursor;)V"),
            sm("dumpCursorToString", "(Landroid/database/Cursor;)Ljava/lang/String;"),
            sm("dumpCurrentRowToString", "(Landroid/database/Cursor;)Ljava/lang/String;"),
        ]));
        add(self, class(URI, "Ljava/lang/Object;", vec![], vec![
            m("<init>", "(Ljava/lang/String;)V"),
            m("<init>", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
            m("<init>", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
            m("<init>", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
            m("<init>", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
            sm("create", "(Ljava/lang/String;)Ljava/net/URI;"),
            m("getScheme", "()Ljava/lang/String;"),
            m("getSchemeSpecificPart", "()Ljava/lang/String;"),
            m("getRawSchemeSpecificPart", "()Ljava/lang/String;"),
            m("getAuthority", "()Ljava/lang/String;"),
            m("getRawAuthority", "()Ljava/lang/String;"),
            m("getUserInfo", "()Ljava/lang/String;"),
            m("getRawUserInfo", "()Ljava/lang/String;"),
            m("getHost", "()Ljava/lang/String;"),
            m("getPort", "()I"),
            m("getPath", "()Ljava/lang/String;"),
            m("getRawPath", "()Ljava/lang/String;"),
            m("getQuery", "()Ljava/lang/String;"),
            m("getRawQuery", "()Ljava/lang/String;"),
            m("getFragment", "()Ljava/lang/String;"),
            m("getRawFragment", "()Ljava/lang/String;"),
            m("isAbsolute", "()Z"),
            m("isOpaque", "()Z"),
            m("resolve", "(Ljava/net/URI;)Ljava/net/URI;"),
            m("resolve", "(Ljava/lang/String;)Ljava/net/URI;"),
            m("normalize", "()Ljava/net/URI;"),
            m("toString", "()Ljava/lang/String;"),
            m("toASCIIString", "()Ljava/lang/String;"),
            m("toURL", "()Ljava/net/URL;"),
            m("equals", "(Ljava/lang/Object;)Z"),
            m("hashCode", "()I"),
            m("compareTo", "(Ljava/net/URI;)I"),
            m("compareTo", "(Ljava/lang/Object;)I"),
        ]));
        add(self, class(CALLBACKS, "Ljava/lang/Object;", vec![], vec![
            m("<init>", "()V"),
            m("register", "(Landroid/os/IInterface;)Z"),
            m("register", "(Landroid/os/IInterface;Ljava/lang/Object;)Z"),
            m("unregister", "(Landroid/os/IInterface;)Z"),
            m("beginBroadcast", "()I"),
            m("getBroadcastItem", "(I)Landroid/os/IInterface;"),
            m("getBroadcastCookie", "(I)Ljava/lang/Object;"),
            m("finishBroadcast", "()V"),
            m("kill", "()V"),
            m("onCallbackDied", "(Landroid/os/IInterface;)V"),
            m("onCallbackDied", "(Landroid/os/IInterface;Ljava/lang/Object;)V"),
        ]));
        // Intent extras of API 1 that apps of 2.0 read (audit):
        // dispatched by the generic Bundle/Intent extras code.
        if let Some(c) = self.classes.get_mut("Landroid/content/Intent;") {
            for (n, sig) in [
                ("getByteArrayExtra", "(Ljava/lang/String;)[B"),
                ("getIntArrayExtra", "(Ljava/lang/String;)[I"),
                ("getLongArrayExtra", "(Ljava/lang/String;)[J"),
                ("getExtra", "(Ljava/lang/String;)Ljava/lang/Object;"),
                ("getBundleExtra", "(Ljava/lang/String;)Landroid/os/Bundle;"),
                ("getCharSequenceExtra", "(Ljava/lang/String;)Ljava/lang/CharSequence;"),
                ("getParcelableArrayListExtra", "(Ljava/lang/String;)Ljava/util/ArrayList;"),
                ("getStringArrayListExtra", "(Ljava/lang/String;)Ljava/util/ArrayList;"),
                ("putExtra", "(Ljava/lang/String;[B)Landroid/content/Intent;"),
                ("putExtra", "(Ljava/lang/String;[I)Landroid/content/Intent;"),
                ("putExtra", "(Ljava/lang/String;[J)Landroid/content/Intent;"),
                ("putExtra", "(Ljava/lang/String;Landroid/os/Bundle;)Landroid/content/Intent;"),
            ] {
                if !c.methods.iter().any(|x| x.name == n && x.signature == sig) {
                    c.methods.push(MethodInfo {
                        name: n.into(),
                        access_flags: 0x0001,
                        signature: sig.into(),
                        kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
                    });
                }
            }
        }
        // Dialog.setCancelMessage/setDismissMessage (API 1).
        if let Some(c) = self.classes.get_mut("Landroid/app/Dialog;") {
            for n in ["setCancelMessage", "setDismissMessage"] {
                if !c.methods.iter().any(|x| x.name == n) {
                    c.methods.push(m(n, "(Landroid/os/Message;)V"));
                }
            }
        }
        // Cursor.copyStringToBuffer on every native cursor class.
        for desc in [
            "Landroid/database/Cursor;",
            "Landroid/database/MatrixCursor;",
            "Landroid/database/sqlite/SQLiteCursor;",
            "Landroid/database/CursorWrapper;",
            "Landroid/database/AbstractCursor;",
        ] {
            if let Some(c) = self.classes.get_mut(desc) {
                if !c.methods.iter().any(|x| x.name == "copyStringToBuffer") {
                    c.methods.push(m("copyStringToBuffer", "(ILandroid/database/CharArrayBuffer;)V"));
                }
            }
        }
    }

    /// Sends a copy of the Message set with Dialog.setCancelMessage or
    /// setDismissMessage, as Dialog.cancel()/dismiss() do on Éclair.
    pub(crate) fn eclair_dialog_message(&mut self, dialog: u32, which: &str) {
        let key = if which == "cancel" { "dialog:cancel_message" } else { "dialog:dismiss_message" };
        let msg = self.obj_field(dialog, "Landroid/app/Dialog;", key, "Landroid/os/Message;");
        if msg == 0 {
            return;
        }
        let copy = match self.call_static_sig("Landroid/os/Message;", "obtain", "(Landroid/os/Message;)Landroid/os/Message;", &[msg]) {
            Ok(Outcome::ReturnObject(h)) if h != 0 => h,
            _ => msg,
        };
        if let Err(e) = self.call_instance(copy, "sendToTarget", "()V", &[copy]) {
            self.log_framework(format!("Dialog.{which}: Message no entregado: {e}"));
        }
    }

    fn eclair_str(&self, h: u32) -> Option<String> {
        if h == 0 { None } else { self.string_value(h).map(str::to_string) }
    }

    fn eclair_opt_string(&mut self, s: Option<&str>) -> u32 {
        match s {
            Some(v) => self.alloc_string(v),
            None => 0,
        }
    }

    fn eclair_new(&mut self, class: &str) -> Result<u32, VmError> {
        let h = self.alloc_object(class)?;
        self.call_instance(h, "<init>", "()V", &[h])?;
        Ok(h)
    }

    fn eclair_fill(&mut self, collection: u32, array: u32) -> Result<(), VmError> {
        if array == 0 {
            return Ok(());
        }
        let len = self.array_len(array).unwrap_or(0);
        for i in 0..len {
            let e = self.array_get_at(array, i)? as u32;
            self.call_instance(collection, "add", "(Ljava/lang/Object;)Z", &[collection, e])?;
        }
        Ok(())
    }

    fn eclair_uri_parts(&self, h: u32) -> UriParts {
        match self.uri_parts.get(&h) {
            Some(p) => p.clone(),
            None => UriParts { port: -1, ..Default::default() },
        }
    }

    fn eclair_uri_object(&mut self, parts: UriParts) -> Result<u32, VmError> {
        let h = self.alloc_object(URI)?;
        self.uri_parts.insert(h, parts);
        Ok(h)
    }

    fn eclair_cursor_string(&mut self, cursor: u32, column: u32) -> Result<u32, VmError> {
        match self.call_instance(cursor, "getString", "(I)Ljava/lang/String;", &[cursor, column])? {
            Outcome::ReturnObject(h) => Ok(h),
            _ => Ok(0),
        }
    }

    fn eclair_column(&mut self, cursor: u32, name: u32) -> Result<u32, VmError> {
        match self.call_instance(cursor, "getColumnIndexOrThrow", "(Ljava/lang/String;)I", &[cursor, name])? {
            Outcome::ReturnInt(i) => Ok(i as u32),
            _ => Err(VmError::IllegalArgument("column".into())),
        }
    }

    /// Reads every row of any Cursor (native or app-defined) through
    /// its public API, as MergeCursor would while iterating.
    fn eclair_drain_cursor(&mut self, cursor: u32) -> Result<(Vec<String>, Vec<Vec<CursorCell>>), VmError> {
        if let Some(c) = self.cursors.get(&cursor) {
            return Ok((c.columns.clone(), c.rows.clone()));
        }
        let names = match self.call_instance(cursor, "getColumnNames", "()[Ljava/lang/String;", &[cursor])? {
            Outcome::ReturnObject(h) => h,
            _ => 0,
        };
        let mut columns = Vec::new();
        for i in 0..self.array_len(names).unwrap_or(0) {
            let h = self.array_get_at(names, i)? as u32;
            columns.push(self.eclair_str(h).unwrap_or_default());
        }
        let mut rows = Vec::new();
        self.call_instance(cursor, "moveToPosition", "(I)Z", &[cursor, u32::MAX])?;
        while matches!(self.call_instance(cursor, "moveToNext", "()Z", &[cursor])?, Outcome::ReturnInt(1)) {
            let mut row = Vec::with_capacity(columns.len());
            for c in 0..columns.len() {
                let null = matches!(self.call_instance(cursor, "isNull", "(I)Z", &[cursor, c as u32]), Ok(Outcome::ReturnInt(1)));
                if null {
                    row.push(CursorCell::Null);
                    continue;
                }
                let s = self.eclair_cursor_string(cursor, c as u32)?;
                row.push(match self.eclair_str(s) {
                    Some(t) => match t.parse::<i64>() {
                        Ok(v) => CursorCell::Int(v),
                        Err(_) => CursorCell::Text(t),
                    },
                    None => CursorCell::Null,
                });
            }
            rows.push(row);
            if rows.len() > 1_000_000 {
                break;
            }
        }
        Ok((columns, rows))
    }

    fn eclair_cell_text(cell: &CursorCell) -> Option<String> {
        match cell {
            CursorCell::Null => None,
            CursorCell::Int(v) => Some(v.to_string()),
            CursorCell::Real(v) => Some(v.to_string()),
            CursorCell::Text(t) => Some(t.clone()),
            CursorCell::Blob(_) => Some("<blob>".into()),
        }
    }

    fn eclair_dump_row(&mut self, cursor: u32, out: &mut String) -> Result<(), VmError> {
        let (columns, row) = match self.cursors.get(&cursor) {
            Some(c) if c.pos >= 0 && (c.pos as usize) < c.rows.len() => (c.columns.clone(), c.rows[c.pos as usize].clone()),
            _ => return Ok(()),
        };
        let pos = self.cursors.get(&cursor).map(|c| c.pos).unwrap_or(-1);
        out.push_str(&format!("{pos} {{\n"));
        for (name, cell) in columns.iter().zip(row.iter()) {
            let value = Self::eclair_cell_text(cell).unwrap_or_else(|| "null".into());
            out.push_str(&format!("   {name}={value}\n"));
        }
        out.push_str("}\n");
        Ok(())
    }

    fn eclair_query_first(&mut self, db: u32, sql: u32, binds: u32) -> Result<Option<CursorCell>, VmError> {
        if db == 0 {
            return Err(VmError::NullPointer { pc: 0 });
        }
        let cursor = match self.call_instance(db, "rawQuery", "(Ljava/lang/String;[Ljava/lang/String;)Landroid/database/Cursor;", &[db, sql, binds])? {
            Outcome::ReturnObject(h) => h,
            _ => 0,
        };
        let first = self.cursors.get(&cursor).and_then(|c| c.rows.first()).and_then(|r| r.first()).cloned();
        self.cursors.remove(&cursor);
        Ok(first)
    }

    fn eclair_put_value(&mut self, values: u32, key: u32, value: u32) -> Result<(), VmError> {
        let sig = match self.object_class(value) {
            Some("Ljava/lang/Integer;") => "(Ljava/lang/String;Ljava/lang/Integer;)V",
            Some("Ljava/lang/Long;") => "(Ljava/lang/String;Ljava/lang/Long;)V",
            _ => "(Ljava/lang/String;Ljava/lang/String;)V",
        };
        self.call_instance(values, "put", sig, &[values, key, value])?;
        Ok(())
    }

    pub(crate) fn native_eclair_fn(
        &mut self,
        declaring: &str,
        args: &[u32],
        sig: &str,
        name: &str,
        pc: usize,
    ) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        let declaring = collect_kind(declaring).unwrap_or(declaring);
        match (declaring, name) {
            (MAPS, "newHashMap") => Ok(Outcome::ReturnObject(self.eclair_new("Ljava/util/HashMap;")?)),
            (LISTS, "newArrayList") => {
                let list = self.eclair_new("Ljava/util/ArrayList;")?;
                self.eclair_fill(list, a(0))?;
                Ok(Outcome::ReturnObject(list))
            }
            (SETS, "newHashSet") | (SETS, "newSortedSet") => {
                let set = self.eclair_new(if name == "newHashSet" { "Ljava/util/HashSet;" } else { "Ljava/util/TreeSet;" })?;
                self.eclair_fill(set, a(0))?;
                Ok(Outcome::ReturnObject(set))
            }
            (CHAR_BUF, "<init>") => {
                let data = if sig == "(I)V" {
                    let len = a(1) as i32;
                    if len < 0 {
                        return Err(VmError::NegativeArraySize(len));
                    }
                    self.alloc_array("[C", len as usize)?
                } else {
                    a(1)
                };
                self.set_obj_field(recv, CHAR_BUF, "data", "[C", data);
                self.set_obj_field(recv, CHAR_BUF, "sizeCopied", "I", 0);
                Ok(Outcome::ReturnVoid)
            }
            (_, "setCancelMessage") | (_, "setDismissMessage") => {
                let key = if name == "setCancelMessage" { "dialog:cancel_message" } else { "dialog:dismiss_message" };
                self.set_obj_field(recv, "Landroid/app/Dialog;", key, "Landroid/os/Message;", a(1));
                Ok(Outcome::ReturnVoid)
            }
            (_, "copyStringToBuffer") => {
                // Cursor.copyStringToBuffer: grows data when short and
                // records the copied length (AbstractCursor, Éclair).
                let buffer = a(2);
                if buffer == 0 {
                    return Err(VmError::NullPointer { pc });
                }
                let s = self.eclair_cursor_string(recv, a(1))?;
                let text: Vec<u16> = self.eclair_str(s).unwrap_or_default().encode_utf16().collect();
                let mut data = self.obj_field(buffer, CHAR_BUF, "data", "[C");
                if data == 0 || self.array_len(data).unwrap_or(0) < text.len() {
                    data = self.alloc_array("[C", text.len())?;
                    self.set_obj_field(buffer, CHAR_BUF, "data", "[C", data);
                }
                for (i, c) in text.iter().enumerate() {
                    self.array_set_at(data, i, *c as u64)?;
                }
                self.set_obj_field(buffer, CHAR_BUF, "sizeCopied", "I", text.len() as u32);
                Ok(Outcome::ReturnVoid)
            }
            (MERGE_CURSOR, "<init>") => {
                let arr = a(1);
                let mut columns: Vec<String> = Vec::new();
                let mut rows = Vec::new();
                for i in 0..self.array_len(arr).unwrap_or(0) {
                    let c = self.array_get_at(arr, i)? as u32;
                    if c == 0 {
                        continue;
                    }
                    let (cols, mut r) = self.eclair_drain_cursor(c)?;
                    if columns.is_empty() {
                        columns = cols;
                    }
                    rows.append(&mut r);
                }
                self.set_obj_field(recv, "Landroid/database/MatrixCursor;", "mPosition", "I", u32::MAX);
                self.cursors.insert(recv, CursorData { columns, rows, pos: -1 });
                Ok(Outcome::ReturnVoid)
            }
            (LIST_CURSOR, "<init>") => {
                let names = a(1);
                let list = a(2);
                let mut columns = Vec::new();
                for i in 0..self.array_len(names).unwrap_or(0) {
                    let h = self.array_get_at(names, i)? as u32;
                    columns.push(self.eclair_str(h).unwrap_or_default());
                }
                let count = match self.call_instance(list, "size", "()I", &[list])? {
                    Outcome::ReturnInt(n) => n.max(0) as u32,
                    _ => 0,
                };
                let mut rows = Vec::with_capacity(count as usize);
                for r in 0..count {
                    let row = match self.call_instance(list, "get", "(I)Ljava/lang/Object;", &[list, r])? {
                        Outcome::ReturnObject(h) => h,
                        _ => 0,
                    };
                    let mut cells = Vec::with_capacity(columns.len());
                    for c in 0..columns.len() as u32 {
                        let v = match self.call_instance(row, "get", "(I)Ljava/lang/Object;", &[row, c])? {
                            Outcome::ReturnObject(h) => h,
                            _ => 0,
                        };
                        cells.push(self.cell_of(v));
                    }
                    rows.push(cells);
                }
                self.set_obj_field(recv, "Landroid/database/MatrixCursor;", "mPosition", "I", u32::MAX);
                self.cursors.insert(recv, CursorData { columns, rows, pos: -1 });
                Ok(Outcome::ReturnVoid)
            }
            (DB_UTILS, "sqlEscapeString") => {
                let s = self.eclair_str(a(0)).unwrap_or_default();
                let h = self.alloc_string(&format!("'{}'", s.replace('\'', "''")));
                Ok(Outcome::ReturnObject(h))
            }
            (DB_UTILS, "appendEscapedSQLString") | (DB_UTILS, "appendValueToSql") => {
                let sb = a(0);
                let value = a(1);
                let text = if name == "appendValueToSql" {
                    match value {
                        0 => "NULL".to_string(),
                        v if self.string_value(v).is_some() => format!("'{}'", self.eclair_str(v).unwrap_or_default().replace('\'', "''")),
                        v => {
                            let s = match self.call_instance(v, "toString", "()Ljava/lang/String;", &[v])? {
                                Outcome::ReturnObject(h) => self.eclair_str(h).unwrap_or_default(),
                                _ => String::new(),
                            };
                            match s.as_str() {
                                "true" => "1".into(),
                                "false" => "0".into(),
                                _ => format!("'{}'", s.replace('\'', "''")),
                            }
                        }
                    }
                } else {
                    format!("'{}'", self.eclair_str(value).unwrap_or_default().replace('\'', "''"))
                };
                let h = self.alloc_string(&text);
                self.call_instance(sb, "append", "(Ljava/lang/String;)Ljava/lang/StringBuilder;", &[sb, h])?;
                Ok(Outcome::ReturnVoid)
            }
            (DB_UTILS, "concatenateWhere") => {
                let x = self.eclair_str(a(0)).unwrap_or_default();
                let y = self.eclair_str(a(1)).unwrap_or_default();
                if x.is_empty() {
                    return Ok(Outcome::ReturnObject(a(1)));
                }
                if y.is_empty() {
                    return Ok(Outcome::ReturnObject(a(0)));
                }
                let h = self.alloc_string(&format!("({x}) AND ({y})"));
                Ok(Outcome::ReturnObject(h))
            }
            (DB_UTILS, "longForQuery") | (DB_UTILS, "stringForQuery") | (DB_UTILS, "queryNumEntries") => {
                let (sql, binds) = if name == "queryNumEntries" {
                    let table = self.eclair_str(a(1)).unwrap_or_default();
                    (self.alloc_string(&format!("select count(*) from {table}")), 0)
                } else {
                    (a(1), a(2))
                };
                let cell = self.eclair_query_first(a(0), sql, binds)?;
                let Some(cell) = cell else {
                    return Err(VmError::Throw(
                        "Landroid/database/sqlite/SQLiteDoneException;".into(),
                        "not an error".into(),
                    ));
                };
                if name == "stringForQuery" {
                    let text = Self::eclair_cell_text(&cell);
                    Ok(Outcome::ReturnObject(self.eclair_opt_string(text.as_deref())))
                } else {
                    let v = match cell {
                        CursorCell::Int(v) => v,
                        CursorCell::Real(r) => r as i64,
                        CursorCell::Text(t) => t.trim().parse::<i64>().unwrap_or(0),
                        _ => 0,
                    };
                    Ok(Outcome::ReturnWide(v))
                }
            }
            (DB_UTILS, "cursorStringToContentValues")
            | (DB_UTILS, "cursorIntToContentValues")
            | (DB_UTILS, "cursorLongToContentValues") => {
                let (cursor, field, values) = (a(0), a(1), a(2));
                let key = if args.len() > 3 && a(3) != 0 { a(3) } else { field };
                let column = self.eclair_column(cursor, field)?;
                let value = match name {
                    "cursorStringToContentValues" => self.eclair_cursor_string(cursor, column)?,
                    "cursorIntToContentValues" => {
                        let null = matches!(self.call_instance(cursor, "isNull", "(I)Z", &[cursor, column])?, Outcome::ReturnInt(1));
                        if null {
                            0
                        } else {
                            let v = match self.call_instance(cursor, "getInt", "(I)I", &[cursor, column])? {
                                Outcome::ReturnInt(v) => v,
                                _ => 0,
                            };
                            match self.call_static_sig("Ljava/lang/Integer;", "valueOf", "(I)Ljava/lang/Integer;", &[v as u32])? {
                                Outcome::ReturnObject(h) => h,
                                _ => 0,
                            }
                        }
                    }
                    _ => {
                        let null = matches!(self.call_instance(cursor, "isNull", "(I)Z", &[cursor, column])?, Outcome::ReturnInt(1));
                        if null {
                            0
                        } else {
                            let v = match self.call_instance(cursor, "getLong", "(I)J", &[cursor, column])? {
                                Outcome::ReturnWide(v) => v,
                                _ => 0,
                            };
                            match self.call_static_sig("Ljava/lang/Long;", "valueOf", "(J)Ljava/lang/Long;", &[v as u32, (v >> 32) as u32])? {
                                Outcome::ReturnObject(h) => h,
                                _ => 0,
                            }
                        }
                    }
                };
                if value == 0 {
                    if name == "cursorStringToContentValues" {
                        self.call_instance(values, "put", "(Ljava/lang/String;Ljava/lang/String;)V", &[values, key, 0])?;
                    } else {
                        self.call_instance(values, "putNull", "(Ljava/lang/String;)V", &[values, key])?;
                    }
                } else {
                    self.eclair_put_value(values, key, value)?;
                }
                Ok(Outcome::ReturnVoid)
            }
            (DB_UTILS, "cursorRowToContentValues") => {
                let (cursor, values) = (a(0), a(1));
                let (columns, row) = match self.cursors.get(&cursor) {
                    Some(c) if c.pos >= 0 && (c.pos as usize) < c.rows.len() => (c.columns.clone(), c.rows[c.pos as usize].clone()),
                    _ => return Ok(Outcome::ReturnVoid),
                };
                for (col, cell) in columns.iter().zip(row.iter()) {
                    let key = self.alloc_string(col);
                    // Éclair stores blobs as byte[] and the rest as String.
                    match cell {
                        CursorCell::Blob(bytes) => {
                            let arr = self.alloc_array("[B", bytes.len())?;
                            for (i, b) in bytes.iter().enumerate() {
                                self.array_set_at(arr, i, *b as i8 as i64 as u64)?;
                            }
                            self.call_instance(values, "put", "(Ljava/lang/String;[B)V", &[values, key, arr])?;
                        }
                        other => {
                            let text = Self::eclair_cell_text(other);
                            let v = self.eclair_opt_string(text.as_deref());
                            self.call_instance(values, "put", "(Ljava/lang/String;Ljava/lang/String;)V", &[values, key, v])?;
                        }
                    }
                }
                Ok(Outcome::ReturnVoid)
            }
            (DB_UTILS, "dumpCursor") | (DB_UTILS, "dumpCursorToString")
            | (DB_UTILS, "dumpCurrentRow") | (DB_UTILS, "dumpCurrentRowToString") => {
                let cursor = a(0);
                let mut out = String::new();
                if name.starts_with("dumpCursor") {
                    out.push_str(&format!(">>>>> Dumping cursor {cursor}\n"));
                    if let Some(c) = self.cursors.get(&cursor).cloned() {
                        for pos in 0..c.rows.len() {
                            if let Some(cd) = self.cursors.get_mut(&cursor) {
                                cd.pos = pos as i32;
                            }
                            self.eclair_dump_row(cursor, &mut out)?;
                        }
                        if let Some(cd) = self.cursors.get_mut(&cursor) {
                            cd.pos = c.pos;
                        }
                    }
                    out.push_str("<<<<<\n");
                } else {
                    self.eclair_dump_row(cursor, &mut out)?;
                }
                if name.ends_with("ToString") {
                    Ok(Outcome::ReturnObject(self.alloc_string(&out)))
                } else {
                    self.log_framework(format!("DatabaseUtils.{name}:\n{out}"));
                    Ok(Outcome::ReturnVoid)
                }
            }
            (URI, "<init>") | (URI, "create") => {
                let (target, text) = if name == "create" {
                    (self.alloc_object(URI)?, self.eclair_str(a(0)))
                } else if sig == "(Ljava/lang/String;)V" {
                    (recv, self.eclair_str(a(1)))
                } else {
                    // Multi-argument forms quote illegal characters.
                    let s = |vm: &Self, i: usize| vm.eclair_str(a(i));
                    let mut out = String::new();
                    let (scheme, rest): (Option<String>, String) = match sig {
                        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V" => {
                            // (scheme, ssp, fragment)
                            (s(self, 1), quote_component(&s(self, 2).unwrap_or_default(), "/?@[]"))
                        }
                        _ => {
                            let (user, host, port, path, query, fragment) = match sig {
                                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V" => {
                                    (s(self, 2), s(self, 3), a(4) as i32, s(self, 5), s(self, 6), s(self, 7))
                                }
                                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V" => {
                                    (None, s(self, 2), -1, s(self, 3), None, s(self, 4))
                                }
                                _ => {
                                    // (scheme, authority, path, query, fragment)
                                    let auth = s(self, 2);
                                    let mut r = String::new();
                                    if let Some(au) = auth {
                                        r.push_str("//");
                                        r.push_str(&quote_component(&au, "@[]"));
                                    }
                                    r.push_str(&quote_component(&s(self, 3).unwrap_or_default(), "/@"));
                                    if let Some(q) = s(self, 4) {
                                        r.push('?');
                                        r.push_str(&quote_component(&q, "/?@[]"));
                                    }
                                    let mut fr = String::new();
                                    if let Some(x) = s(self, 5) {
                                        fr = format!("#{}", quote_component(&x, "/?@[]"));
                                    }
                                    let scheme = s(self, 1);
                                    if let Some(sc) = &scheme { out.push_str(sc); out.push(':'); }
                                    out.push_str(&r);
                                    out.push_str(&fr);
                                    let parts = UriParts::parse(&out)
                                        .map_err(|e| VmError::Throw("Ljava/net/URISyntaxException;".into(), e))?;
                                    self.uri_parts.insert(recv, parts);
                                    return Ok(Outcome::ReturnVoid);
                                }
                            };
                            let mut r = String::new();
                            if host.is_some() || user.is_some() || port >= 0 {
                                r.push_str("//");
                                if let Some(u) = user { r.push_str(&quote_component(&u, "")); r.push('@'); }
                                if let Some(h) = host { r.push_str(&h); }
                                if port >= 0 { r.push_str(&format!(":{port}")); }
                            }
                            r.push_str(&quote_component(&path.unwrap_or_default(), "/@"));
                            if let Some(q) = query { r.push('?'); r.push_str(&quote_component(&q, "/?@[]")); }
                            if let Some(fr) = fragment { r.push('#'); r.push_str(&quote_component(&fr, "/?@[]")); }
                            (s(self, 1), r)
                        }
                    };
                    if let Some(sc) = scheme { out.push_str(&sc); out.push(':'); }
                    out.push_str(&rest);
                    (recv, Some(out))
                };
                let Some(text) = text else { return Err(VmError::NullPointer { pc }) };
                match UriParts::parse(&text) {
                    Ok(parts) => {
                        self.uri_parts.insert(target, parts);
                        if name == "create" { Ok(Outcome::ReturnObject(target)) } else { Ok(Outcome::ReturnVoid) }
                    }
                    Err(e) if name == "create" => Err(VmError::IllegalArgument(e)),
                    Err(e) => Err(VmError::Throw("Ljava/net/URISyntaxException;".into(), e)),
                }
            }
            (URI, _) => {
                let p = self.eclair_uri_parts(recv);
                let decode = |s: &Option<String>| s.as_ref().map(|v| percent_decode(v));
                let text = |vm: &mut Self, s: Option<String>| Ok(Outcome::ReturnObject(vm.eclair_opt_string(s.as_deref())));
                match name {
                    "getScheme" => text(self, p.scheme.clone()),
                    "getSchemeSpecificPart" => text(self, Some(percent_decode(&p.ssp))),
                    "getRawSchemeSpecificPart" => text(self, Some(p.ssp.clone())),
                    "getAuthority" => text(self, decode(&p.authority)),
                    "getRawAuthority" => text(self, p.authority.clone()),
                    "getUserInfo" => text(self, decode(&p.user_info)),
                    "getRawUserInfo" => text(self, p.user_info.clone()),
                    "getHost" => text(self, p.host.clone()),
                    "getPort" => Ok(Outcome::ReturnInt(p.port)),
                    "getPath" => text(self, decode(&p.path)),
                    "getRawPath" => text(self, p.path.clone()),
                    "getQuery" => text(self, decode(&p.query)),
                    "getRawQuery" => text(self, p.query.clone()),
                    "getFragment" => text(self, decode(&p.fragment)),
                    "getRawFragment" => text(self, p.fragment.clone()),
                    "isAbsolute" => Ok(Outcome::ReturnInt(p.scheme.is_some() as i32)),
                    "isOpaque" => Ok(Outcome::ReturnInt(p.is_opaque() as i32)),
                    "toString" | "toASCIIString" => text(self, Some(p.to_uri_string())),
                    "hashCode" => {
                        let mut h: i32 = 0;
                        for c in p.to_uri_string().encode_utf16() {
                            h = h.wrapping_mul(31).wrapping_add(c as i32);
                        }
                        Ok(Outcome::ReturnInt(h))
                    }
                    "equals" | "compareTo" => {
                        let other = a(1);
                        let same_class = self.object_class(other) == Some(URI);
                        let o = self.eclair_uri_parts(other).to_uri_string();
                        let me = p.to_uri_string();
                        if name == "equals" {
                            Ok(Outcome::ReturnInt((same_class && o == me) as i32))
                        } else {
                            Ok(Outcome::ReturnInt(match me.cmp(&o) {
                                std::cmp::Ordering::Less => -1,
                                std::cmp::Ordering::Equal => 0,
                                std::cmp::Ordering::Greater => 1,
                            }))
                        }
                    }
                    "normalize" => {
                        let mut n = p.clone();
                        if let Some(path) = &p.path {
                            n.path = Some(remove_dot_segments(path));
                        }
                        Ok(Outcome::ReturnObject(self.eclair_uri_object(n)?))
                    }
                    "resolve" => {
                        let r = if sig.starts_with("(Ljava/lang/String;") {
                            let s = self.eclair_str(a(1)).ok_or(VmError::NullPointer { pc })?;
                            UriParts::parse(&s).map_err(VmError::IllegalArgument)?
                        } else {
                            if a(1) == 0 {
                                return Err(VmError::NullPointer { pc });
                            }
                            self.eclair_uri_parts(a(1))
                        };
                        let out = p.resolve(&r);
                        Ok(Outcome::ReturnObject(self.eclair_uri_object(out)?))
                    }
                    "toURL" => {
                        if p.scheme.is_none() {
                            return Err(VmError::IllegalArgument("URI is not absolute".into()));
                        }
                        let url = self.alloc_object("Ljava/net/URL;")?;
                        let s = self.alloc_string(&p.to_uri_string());
                        self.call_instance(url, "<init>", "(Ljava/lang/String;)V", &[url, s])?;
                        Ok(Outcome::ReturnObject(url))
                    }
                    _ => Err(VmError::NoSuchMethod(format!("{declaring}->{name}{sig}"))),
                }
            }
            (CALLBACKS, _) => {
                let list = {
                    let l = self.obj_field(recv, CALLBACKS, "mCallbacks", "Ljava/util/ArrayList;");
                    if l == 0 {
                        let l = self.eclair_new("Ljava/util/ArrayList;")?;
                        self.set_obj_field(recv, CALLBACKS, "mCallbacks", "Ljava/util/ArrayList;", l);
                        l
                    } else {
                        l
                    }
                };
                let killed = self.obj_field(recv, CALLBACKS, "mKilled", "Z") != 0;
                match name {
                    "<init>" | "finishBroadcast" | "onCallbackDied" => Ok(Outcome::ReturnVoid),
                    "register" => {
                        if killed || a(1) == 0 {
                            return Ok(Outcome::ReturnInt(0));
                        }
                        let present = matches!(self.call_instance(list, "contains", "(Ljava/lang/Object;)Z", &[list, a(1)])?, Outcome::ReturnInt(1));
                        if !present {
                            self.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, a(1)])?;
                        }
                        Ok(Outcome::ReturnInt(1))
                    }
                    "unregister" => {
                        let r = self.call_instance(list, "remove", "(Ljava/lang/Object;)Z", &[list, a(1)])?;
                        Ok(r)
                    }
                    "beginBroadcast" => {
                        // Snapshot, so callbacks may (un)register while
                        // the broadcast runs, like the Éclair class.
                        let snap = self.alloc_object("Ljava/util/ArrayList;")?;
                        self.call_instance(snap, "<init>", "(Ljava/util/Collection;)V", &[snap, list])?;
                        self.set_obj_field(recv, CALLBACKS, "mActive", "Ljava/util/ArrayList;", snap);
                        self.call_instance(snap, "size", "()I", &[snap])
                    }
                    "getBroadcastItem" => {
                        let snap = self.obj_field(recv, CALLBACKS, "mActive", "Ljava/util/ArrayList;");
                        self.call_instance(snap, "get", "(I)Ljava/lang/Object;", &[snap, a(1)])
                    }
                    "getBroadcastCookie" => Ok(Outcome::ReturnObject(0)),
                    "kill" => {
                        self.call_instance(list, "clear", "()V", &[list])?;
                        self.set_obj_field(recv, CALLBACKS, "mKilled", "Z", 1);
                        Ok(Outcome::ReturnVoid)
                    }
                    _ => Err(VmError::NoSuchMethod(format!("{declaring}->{name}{sig}"))),
                }
            }
            _ => Err(VmError::NoSuchMethod(format!("{declaring}->{name}{sig}"))),
        }
    }
}

pub(crate) fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(v) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hierarchical_and_opaque_uris() {
        let p = UriParts::parse("http://user@www.example.com:8080/a/b%20c?q=1#top").unwrap();
        assert_eq!(p.scheme.as_deref(), Some("http"));
        assert_eq!(p.user_info.as_deref(), Some("user"));
        assert_eq!(p.host.as_deref(), Some("www.example.com"));
        assert_eq!(p.port, 8080);
        assert_eq!(p.path.as_deref(), Some("/a/b%20c"));
        assert_eq!(percent_decode(p.path.as_deref().unwrap()), "/a/b c");
        assert_eq!(p.query.as_deref(), Some("q=1"));
        assert_eq!(p.fragment.as_deref(), Some("top"));
        assert_eq!(p.to_uri_string(), "http://user@www.example.com:8080/a/b%20c?q=1#top");

        let m = UriParts::parse("mailto:a@b.com").unwrap();
        assert!(m.is_opaque());
        assert_eq!(m.path, None);
        assert_eq!(m.ssp, "a@b.com");

        assert!(UriParts::parse("http://a b").is_err());
        assert!(UriParts::parse("http://a/%zz").is_err());
    }

    #[test]
    fn resolves_like_rfc_2396() {
        let base = UriParts::parse("http://a/b/c/d;p?q").unwrap();
        let r = |s: &str| base.resolve(&UriParts::parse(s).unwrap()).to_uri_string();
        assert_eq!(r("g"), "http://a/b/c/g");
        assert_eq!(r("./g"), "http://a/b/c/g");
        assert_eq!(r("g/"), "http://a/b/c/g/");
        assert_eq!(r("/g"), "http://a/g");
        assert_eq!(r("//g"), "http://g");
        assert_eq!(r("../g"), "http://a/b/g");
        assert_eq!(r("../../g"), "http://a/g");
        assert_eq!(r("g?y"), "http://a/b/c/g?y");
        assert_eq!(r("#s"), "http://a/b/c/d;p?q#s");
        assert_eq!(r("https://x/y"), "https://x/y");
    }
}
