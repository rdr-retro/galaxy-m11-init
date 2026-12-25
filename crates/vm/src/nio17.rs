//! `java.nio.file` de Android 17: Path, Files, atributos y recorridos
//! sobre los ficheros de la app.
use super::*;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

const PATH: &str = "Ljava/nio/file/Path;";
const FS: &str = "Ljava/nio/file/FileSystem;";
const ATTRS: &str = "Ljava/nio/file/attribute/BasicFileAttributes;";
const VIEW: &str = "Ljava/nio/file/attribute/BasicFileAttributeView;";
const TIME: &str = "Ljava/nio/file/attribute/FileTime;";
const DIR: &str = "Ljava/nio/file/DirectoryStream;";
const RESULT: &str = "Ljava/nio/file/FileVisitResult;";
const STR: &str = "Ljava/lang/String;";
type Reply = Option<Result<Outcome, VmError>>;

fn yes(b: bool) -> Outcome { Outcome::ReturnInt(b as i32) }

/// Sin barras repetidas ni barra final.
fn clean(p: &str) -> String {
    let parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
    format!("{}{}", if p.starts_with('/') { "/" } else { "" }, parts.join("/"))
}

fn names(p: &str) -> Vec<&str> { p.split('/').filter(|s| !s.is_empty()).collect() }

fn join(base: &str, more: &str) -> String {
    if more.starts_with('/') || base.is_empty() { clean(more) } else { clean(&format!("{base}/{more}")) }
}

/// Resuelve `.` y `..` sin mirar el disco.
fn normal(p: &str) -> String {
    let root = p.starts_with('/');
    let mut out: Vec<&str> = Vec::new();
    for n in names(p) {
        match n {
            "." => {}
            ".." if out.last().is_some_and(|l| *l != "..") => { out.pop(); }
            ".." if root => {}
            _ => out.push(n),
        }
    }
    format!("{}{}", if root { "/" } else { "" }, out.join("/"))
}

fn relative(from: &str, to: &str) -> String {
    let (a, b) = (names(from), names(to));
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    std::iter::repeat("..").take(a.len() - same).chain(b[same..].iter().copied()).collect::<Vec<_>>().join("/")
}

/// El error del disco con la excepción que da Android.
fn failure(e: std::io::Error, path: &str) -> VmError {
    use std::io::ErrorKind as K;
    let class = match e.kind() {
        K::NotFound => "NoSuchFileException",
        K::AlreadyExists => "FileAlreadyExistsException",
        K::PermissionDenied => "AccessDeniedException",
        K::DirectoryNotEmpty => "DirectoryNotEmptyException",
        K::NotADirectory => "NotDirectoryException",
        _ => return VmError::Throw("Ljava/nio/file/FileSystemException;".into(), format!("{path}: {e}")),
    };
    VmError::Throw(format!("Ljava/nio/file/{class};"), path.into())
}

impl Vm {
    pub(super) fn register_nio17(&mut self) {
        for name in ["FileSystemException", "NoSuchFileException", "FileAlreadyExistsException", "AccessDeniedException",
            "DirectoryNotEmptyException", "NotDirectoryException"] {
            let desc = format!("Ljava/nio/file/{name};");
            if !self.classes.contains_key(&desc) { self.adopt_platform_class(&desc); }
        }
        for desc in [PATH, FS, ATTRS, VIEW, TIME, DIR, RESULT] {
            if !self.classes.contains_key(desc) { self.adopt_platform_class(desc); }
        }
    }

    fn new_path(&mut self, p: &str) -> Result<u32, VmError> {
        let h = self.alloc_object(PATH)?;
        let s = self.alloc_string(p);
        self.set_obj_field(h, PATH, "path", STR, s);
        Ok(h)
    }

    fn path_text(&self, h: u32) -> Result<String, VmError> {
        if h == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        Ok(self.string_value(self.obj_field(h, PATH, "path", STR)).unwrap_or("").to_string())
    }

    /// Nombres de las opciones (enumerados) de un array.
    fn option_names(&self, arr: u32) -> Vec<String> {
        (0..self.array_len(arr).unwrap_or(0)).filter_map(|i| {
            let h = self.array_get_at(arr, i).ok()? as u32;
            self.string_value(self.obj_field(h, "Ljava/lang/Enum;", "name", STR)).map(str::to_string)
        }).collect()
    }

    fn file_time(&mut self, secs: i64, nanos: i64) -> Result<u32, VmError> {
        let h = self.alloc_object(TIME)?;
        let ms = secs * 1000 + nanos / 1_000_000;
        self.set_obj_field(h, TIME, "ms", "J", ms as u32);
        self.set_obj_field(h, TIME, "ms#hi", "J", (ms >> 32) as u32);
        Ok(h)
    }

    fn file_millis(&self, h: u32) -> i64 {
        self.obj_field(h, TIME, "ms", "J") as i64 | (self.obj_field(h, TIME, "ms#hi", "J") as i64) << 32
    }

    fn file_attributes(&mut self, path: &str, follow: bool) -> Result<u32, VmError> {
        let host = self.host_path_for(path);
        let m = if follow { fs::metadata(&host) } else { fs::symlink_metadata(&host) }.map_err(|e| failure(e, path))?;
        let h = self.alloc_object(ATTRS)?;
        for (name, s, n) in [("created", m.ctime(), m.ctime_nsec()), ("modified", m.mtime(), m.mtime_nsec()), ("accessed", m.atime(), m.atime_nsec())] {
            let t = self.file_time(s, n)?;
            self.set_obj_field(h, ATTRS, name, TIME, t);
        }
        let kind = if m.is_file() { 1 } else if m.is_dir() { 2 } else if m.file_type().is_symlink() { 3 } else { 0 };
        self.set_obj_field(h, ATTRS, "kind", "I", kind);
        self.set_obj_field(h, ATTRS, "size", "J", m.len() as u32);
        self.set_obj_field(h, ATTRS, "size#hi", "J", (m.len() >> 32) as u32);
        Ok(h)
    }

    /// Rutas de una carpeta, ordenadas.
    fn children(&mut self, path: &str) -> Result<Vec<String>, VmError> {
        let mut v: Vec<String> = fs::read_dir(self.host_path_for(path)).map_err(|e| failure(e, path))?
            .filter_map(|e| Some(join(path, e.ok()?.file_name().to_str()?))).collect();
        v.sort();
        Ok(v)
    }

    /// Un array de bytes de Java con esos datos.
    fn byte_array(&mut self, data: &[u8]) -> Result<u32, VmError> {
        let arr = self.alloc_array("[B", data.len())?;
        for (i, b) in data.iter().enumerate() { self.array_set_at(arr, i, *b as i8 as i32 as u32 as u64)?; }
        Ok(arr)
    }

    pub(crate) fn nio17_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Reply {
        match declaring {
            PATH | "Ljava/nio/file/Paths;" => self.path_call(args, sig, name),
            "Ljava/nio/file/Files;" => self.files_call(args, sig, name),
            FS | "Ljava/nio/file/FileSystems;" => self.file_system_call(args, name),
            TIME => self.file_time_call(args, sig, name),
            ATTRS | VIEW => self.attributes_call(args, name),
            DIR => match name {
                "iterator" => { let l = self.obj_field(args[0], DIR, "list", "Ljava/util/List;"); self.call_instance(l, "iterator", "()Ljava/util/Iterator;", &[l]).map(Some) }
                "close" => Ok(Some(Outcome::ReturnVoid)),
                _ => Ok(None),
            },
            "Ljava/nio/file/SimpleFileVisitor;" => match name {
                "<init>" => Ok(Some(Outcome::ReturnVoid)),
                "visitFileFailed" => Err(VmError::Io("visitFileFailed".into())),
                _ => Ok(Some(Outcome::ReturnObject(self.enum_static(RESULT, "CONTINUE")))),
            },
            _ => Ok(None),
        }.transpose()
    }

    fn enum_static(&self, class: &str, name: &str) -> u32 {
        self.statics.get(&(class.into(), name.into(), class.into())).copied().unwrap_or(0)
    }

    fn file_system_call(&mut self, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        Ok(Some(match name {
            "getDefault" => Outcome::ReturnObject(self.alloc_object(FS)?),
            "getSeparator" => Outcome::ReturnObject(self.alloc_string("/")),
            "getPath" => return self.path_call(&args[1..], "(Ljava/lang/String;", "get"),
            "isOpen" => yes(true),
            _ => return Ok(None),
        }))
    }

    fn file_time_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let ms = |vm: &Vm, i: usize| vm.file_millis(args[i]);
        Ok(Some(match name {
            "fromMillis" => { let v = wide_arg(args, 0); Outcome::ReturnObject(self.file_time(v.div_euclid(1000), v.rem_euclid(1000) * 1_000_000)?) }
            "toMillis" => Outcome::ReturnWide(ms(self, 0)),
            "compareTo" if !sig.starts_with("()") && args[1] != 0 => Outcome::ReturnInt(ms(self, 0).cmp(&ms(self, 1)) as i32),
            "equals" => yes(args[1] != 0 && self.object_class(args[1]) == Some(TIME) && ms(self, 0) == ms(self, 1)),
            "hashCode" => { let v = ms(self, 0); Outcome::ReturnInt((v ^ (v >> 32)) as i32) }
            _ => return Ok(None),
        }))
    }

    fn attributes_call(&mut self, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let h = args[0];
        let kind = self.obj_field(h, ATTRS, "kind", "I");
        Ok(Some(match name {
            "readAttributes" => {
                let p = self.path_text(self.obj_field(h, VIEW, "path", PATH))?;
                Outcome::ReturnObject(self.file_attributes(&p, self.obj_field(h, VIEW, "follow", "Z") != 0)?)
            }
            "isRegularFile" => yes(kind == 1),
            "isDirectory" => yes(kind == 2),
            "isSymbolicLink" => yes(kind == 3),
            "isOther" => yes(kind == 0),
            "size" => Outcome::ReturnWide(self.obj_field(h, ATTRS, "size", "J") as i64 | (self.obj_field(h, ATTRS, "size#hi", "J") as i64) << 32),
            "creationTime" => Outcome::ReturnObject(self.obj_field(h, ATTRS, "created", TIME)),
            "lastModifiedTime" => Outcome::ReturnObject(self.obj_field(h, ATTRS, "modified", TIME)),
            "lastAccessTime" => Outcome::ReturnObject(self.obj_field(h, ATTRS, "accessed", TIME)),
            _ => return Ok(None),
        }))
    }

    fn path_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if name == "get" || name == "of" {
            let p = if sig.starts_with("(Ljava/net/URI;") {
                match self.call_instance(a(0), "getPath", "()Ljava/lang/String;", &[a(0)])? { Outcome::ReturnObject(s) => self.string_value(s).unwrap_or("").to_string(), _ => return Ok(None) }
            } else {
                let mut p = self.string_value(a(0)).ok_or(VmError::NullPointer { pc: 0 })?.to_string();
                for i in 0..self.array_len(a(1)).unwrap_or(0) {
                    let more = self.array_get_at(a(1), i)? as u32;
                    p = format!("{p}/{}", self.string_value(more).unwrap_or(""));
                }
                p
            };
            return Ok(Some(Outcome::ReturnObject(self.new_path(&clean(&p))?)));
        }
        let me = self.path_text(a(0))?;
        // El otro camino, venga como Path o como texto.
        let other = |vm: &Vm| if sig.starts_with("(Ljava/lang/String;") { vm.string_value(a(1)).map(clean).ok_or(VmError::NullPointer { pc: 0 }) } else { vm.path_text(a(1)) };
        let parts = names(&me);
        let path = match name {
            "toString" => return Ok(Some(Outcome::ReturnObject(self.obj_field(a(0), PATH, "path", STR)))),
            "hashCode" => return Ok(Some(Outcome::ReturnInt(me.encode_utf16().fold(0i32, |h, u| h.wrapping_mul(31).wrapping_add(u as i32))))),
            "equals" => return Ok(Some(yes(a(1) != 0 && self.object_class(a(1)) == Some(PATH) && self.path_text(a(1))? == me))),
            "compareTo" => return Ok(Some(Outcome::ReturnInt(me.cmp(&self.path_text(a(1))?) as i32))),
            "isAbsolute" => return Ok(Some(yes(me.starts_with('/')))),
            "getNameCount" => return Ok(Some(Outcome::ReturnInt(parts.len() as i32))),
            "startsWith" => { let o = other(self)?; return Ok(Some(yes(o.starts_with('/') == me.starts_with('/') && parts.starts_with(&names(&o))))); }
            "endsWith" => { let o = other(self)?; return Ok(Some(yes(if o.starts_with('/') { o == me } else { parts.ends_with(&names(&o)) }))); }
            "getFileSystem" => return Ok(Some(Outcome::ReturnObject(self.alloc_object(FS)?))),
            "toFile" | "toUri" => {
                let s = self.alloc_string(&me);
                let f = self.alloc_object("Ljava/io/File;")?;
                self.call_instance(f, "<init>", "(Ljava/lang/String;)V", &[f, s])?;
                if name == "toFile" { return Ok(Some(Outcome::ReturnObject(f))); }
                return self.call_instance(f, "toURI", "()Ljava/net/URI;", &[f]).map(Some);
            }
            "iterator" => {
                let mut items = Vec::new();
                for p in &parts { items.push(self.new_path(p)?); }
                let l = self.new_list(&items)?;
                return self.call_instance(l, "iterator", "()Ljava/util/Iterator;", &[l]).map(Some);
            }
            "getFileName" => match parts.last() { Some(n) => n.to_string(), None => return Ok(Some(Outcome::ReturnObject(0))) },
            "getName" => match parts.get(a(1) as usize) { Some(n) => n.to_string(), None => return Err(VmError::IllegalArgument(String::new())) },
            "getRoot" => if me.starts_with('/') { "/".into() } else { return Ok(Some(Outcome::ReturnObject(0))) },
            "getParent" => match me.rfind('/') {
                Some(0) if me.len() > 1 => "/".into(),
                Some(i) if i > 0 => me[..i].to_string(),
                _ => return Ok(Some(Outcome::ReturnObject(0))),
            },
            "resolve" => join(&me, &other(self)?),
            "resolveSibling" => join(me.rfind('/').map_or("", |i| &me[..i.max(1)]), &other(self)?),
            "relativize" => relative(&me, &other(self)?),
            "normalize" => normal(&me),
            "toAbsolutePath" => join("/", &me),
            "toRealPath" => {
                let p = normal(&join("/", &me));
                fs::metadata(self.host_path_for(&p)).map_err(|e| failure(e, &p))?;
                p
            }
            _ => return Ok(None),
        };
        Ok(Some(Outcome::ReturnObject(self.new_path(&path)?)))
    }

    fn files_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if name.starts_with("createTemp") {
            let (dir, at) = if sig.starts_with("(Ljava/nio/file/Path;") { (self.path_text(a(0))?, 1) } else { ("/data/cache".to_string(), 0) };
            let prefix = self.string_value(a(at)).unwrap_or("").to_string();
            let suffix = if name == "createTempFile" { self.string_value(a(at + 1)).unwrap_or(".tmp").to_string() } else { String::new() };
            for n in 0u64.. {
                let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(n);
                let p = join(&dir, &format!("{prefix}{id}{suffix}"));
                let host = self.host_path_for(&p);
                let made = if name == "createTempFile" { fs::File::create_new(&host).map(drop) } else { fs::create_dir(&host) };
                match made {
                    Ok(()) => return Ok(Some(Outcome::ReturnObject(self.new_path(&p)?))),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(failure(e, &p)),
                }
            }
        }
        let p = self.path_text(a(0))?;
        let host = self.host_path_for(&p);
        let bad = |e: std::io::Error| failure(e, &p);
        // Las opciones van siempre en el último array.
        let options = args.last().map(|h| self.option_names(*h)).unwrap_or_default();
        let has = |o: &str| options.iter().any(|x| x == o);
        let follow = !has("NOFOLLOW_LINKS");
        let meta = |h: &std::path::Path| if follow { fs::metadata(h) } else { fs::symlink_metadata(h) };
        let same = Outcome::ReturnObject(a(0));
        let mode = |bit: u32| fs::metadata(&host).is_ok_and(|m| m.permissions().mode() & bit != 0);
        Ok(Some(match name {
            "exists" => yes(meta(&host).is_ok()),
            "notExists" => yes(meta(&host).is_err()),
            "isDirectory" => yes(meta(&host).is_ok_and(|m| m.is_dir())),
            "isRegularFile" => yes(meta(&host).is_ok_and(|m| m.is_file())),
            "isSymbolicLink" => yes(fs::symlink_metadata(&host).is_ok_and(|m| m.is_symlink())),
            "isReadable" => yes(mode(0o400)),
            "isWritable" => yes(mode(0o200)),
            "isExecutable" => yes(mode(0o100)),
            "isHidden" => yes(names(&p).last().is_some_and(|n| n.starts_with('.'))),
            "isSameFile" => {
                let o = self.path_text(a(1))?;
                let (x, y) = (fs::metadata(&host).map_err(bad)?, fs::metadata(self.host_path_for(&o)).map_err(|e| failure(e, &o))?);
                yes((x.dev(), x.ino()) == (y.dev(), y.ino()))
            }
            "size" => Outcome::ReturnWide(fs::metadata(&host).map_err(bad)?.len() as i64),
            "readAttributes" if sig.starts_with("(Ljava/nio/file/Path;Ljava/lang/Class;") => Outcome::ReturnObject(self.file_attributes(&p, follow)?),
            "getFileAttributeView" => {
                let h = self.alloc_object(VIEW)?;
                self.set_obj_field(h, VIEW, "path", PATH, a(0));
                self.set_obj_field(h, VIEW, "follow", "Z", follow as u32);
                Outcome::ReturnObject(h)
            }
            "getLastModifiedTime" => {
                let m = meta(&host).map_err(bad)?;
                Outcome::ReturnObject(self.file_time(m.mtime(), m.mtime_nsec())?)
            }
            "setLastModifiedTime" => {
                let t = std::time::UNIX_EPOCH + std::time::Duration::from_millis(self.file_millis(a(1)).max(0) as u64);
                fs::File::open(&host).and_then(|f| f.set_modified(t)).map_err(bad)?;
                same
            }
            "readSymbolicLink" => {
                let to = fs::read_link(&host).map_err(|e| if e.kind() == std::io::ErrorKind::InvalidInput {
                    VmError::Throw("Ljava/nio/file/NotLinkException;".into(), p.clone())
                } else { failure(e, &p) })?;
                Outcome::ReturnObject(self.new_path(&to.to_string_lossy())?)
            }
            "createFile" => { fs::File::create_new(&host).map_err(bad)?; same }
            "createDirectory" => { fs::create_dir(&host).map_err(bad)?; same }
            "createDirectories" => { fs::create_dir_all(&host).map_err(bad)?; same }
            "delete" | "deleteIfExists" => {
                let done = fs::symlink_metadata(&host).and_then(|m| if m.is_dir() { fs::remove_dir(&host) } else { fs::remove_file(&host) });
                match done {
                    Err(e) if name == "deleteIfExists" && e.kind() == std::io::ErrorKind::NotFound => yes(false),
                    Err(e) => return Err(bad(e)),
                    Ok(()) if name == "delete" => Outcome::ReturnVoid,
                    Ok(()) => yes(true),
                }
            }
            "move" | "copy" if sig.starts_with("(Ljava/nio/file/Path;Ljava/nio/file/Path;") => {
                let o = self.path_text(a(1))?;
                let to = self.host_path_for(&o);
                let m = fs::symlink_metadata(&host).map_err(bad)?;
                if host != to {
                    if !has("REPLACE_EXISTING") && !has("ATOMIC_MOVE") && fs::symlink_metadata(&to).is_ok() {
                        return Err(failure(std::io::ErrorKind::AlreadyExists.into(), &o));
                    }
                    if name == "move" { fs::rename(&host, &to).map_err(|e| failure(e, &o))?; }
                    else if m.is_dir() { fs::create_dir(&to).map_err(|e| failure(e, &o))?; }
                    else { fs::copy(&host, &to).map_err(|e| failure(e, &o))?; }
                }
                Outcome::ReturnObject(a(1))
            }
            "newInputStream" | "newBufferedReader" | "readAllLines" => {
                fs::File::open(&host).map_err(bad)?;
                let s = self.alloc_string(&p);
                let f = self.alloc_object("Ljava/io/FileInputStream;")?;
                self.call_instance(f, "<init>", "(Ljava/lang/String;)V", &[f, s])?;
                if name == "newInputStream" { return Ok(Some(Outcome::ReturnObject(f))); }
                let r = self.alloc_object("Ljava/io/InputStreamReader;")?;
                self.call_instance(r, "<init>", "(Ljava/io/InputStream;)V", &[r, f])?;
                let b = self.alloc_object("Ljava/io/BufferedReader;")?;
                self.call_instance(b, "<init>", "(Ljava/io/Reader;)V", &[b, r])?;
                if name == "newBufferedReader" { return Ok(Some(Outcome::ReturnObject(b))); }
                let mut lines = Vec::new();
                while let Outcome::ReturnObject(l) = self.call_instance(b, "readLine", "()Ljava/lang/String;", &[b])? {
                    if l == 0 { break; }
                    lines.push(l);
                }
                self.call_instance(b, "close", "()V", &[b])?;
                Outcome::ReturnObject(self.new_list(&lines)?)
            }
            "readAllBytes" => { let d = fs::read(&host).map_err(bad)?; Outcome::ReturnObject(self.byte_array(&d)?) }
            "newOutputStream" | "newByteChannel" | "write" => {
                let write = name != "newByteChannel" || has("WRITE") || has("APPEND");
                if write {
                    if has("CREATE_NEW") { fs::File::create_new(&host).map_err(bad)?; }
                    // Sin opciones: crear y vaciar.
                    let plain = options.is_empty() && name != "newByteChannel";
                    fs::OpenOptions::new().append(true).create(plain || has("CREATE")).open(&host)
                        .and_then(|f| if plain || has("TRUNCATE_EXISTING") { f.set_len(0) } else { Ok(()) }).map_err(bad)?;
                } else { fs::File::open(&host).map_err(bad)?; }
                let s = self.alloc_string(&p);
                if name == "newByteChannel" {
                    let mode = self.alloc_string(if write { "rw" } else { "r" });
                    let f = self.alloc_object("Ljava/io/RandomAccessFile;")?;
                    self.call_instance(f, "<init>", "(Ljava/lang/String;Ljava/lang/String;)V", &[f, s, mode])?;
                    if has("APPEND") {
                        let end = fs::metadata(&host).map_err(bad)?.len();
                        self.call_instance(f, "seek", "(J)V", &[f, end as u32, (end >> 32) as u32])?;
                    }
                    return self.call_instance(f, "getChannel", "()Ljava/nio/channels/FileChannel;", &[f]).map(Some);
                }
                let f = self.alloc_object("Ljava/io/FileOutputStream;")?;
                self.call_instance(f, "<init>", "(Ljava/lang/String;Z)V", &[f, s, 1])?;
                if name == "newOutputStream" { return Ok(Some(Outcome::ReturnObject(f))); }
                if sig.starts_with("(Ljava/nio/file/Path;[B") { self.call_instance(f, "write", "([B)V", &[f, a(1)])?; }
                else {
                    let mut text = String::new();
                    for l in self.iterable_elements(a(1))? {
                        if let Outcome::ReturnObject(s) = self.call_instance(l, "toString", "()Ljava/lang/String;", &[l])? { text.push_str(self.string_value(s).unwrap_or("")); }
                        text.push('\n');
                    }
                    let b = self.byte_array(text.as_bytes())?;
                    self.call_instance(f, "write", "([B)V", &[f, b])?;
                }
                self.call_instance(f, "close", "()V", &[f])?;
                same
            }
            "newDirectoryStream" => {
                let glob = if sig.contains("Ljava/lang/String;") { self.string_value(a(1)).map(str::to_string) } else { None };
                let mut items = Vec::new();
                for c in self.children(&p)? {
                    // Solo el patrón más usado: `*.ext`.
                    if glob.as_deref().and_then(|g| g.strip_prefix('*')).is_none_or(|end| c.ends_with(end)) { items.push(self.new_path(&c)?); }
                }
                let l = self.new_list(&items)?;
                let h = self.alloc_object(DIR)?;
                self.set_obj_field(h, DIR, "list", "Ljava/util/List;", l);
                Outcome::ReturnObject(h)
            }
            "walkFileTree" => {
                let (visitor, depth) = if args.len() > 2 { (a(3), a(2) as i32) } else { (a(1), i32::MAX) };
                self.walk(&p, visitor, depth)?;
                same
            }
            _ => return Ok(None),
        }))
    }

    /// Recorre un árbol avisando a la app. Devuelve qué pidió hacer.
    fn walk(&mut self, path: &str, visitor: u32, depth: i32) -> Result<String, VmError> {
        let h = self.new_path(path)?;
        let ask = |vm: &mut Vm, method: &str, second: &str, arg: u32| -> Result<String, VmError> {
            let sig = format!("(Ljava/lang/Object;{second})Ljava/nio/file/FileVisitResult;");
            let Outcome::ReturnObject(r) = vm.call_instance(visitor, method, &sig, &[visitor, h, arg])? else { return Ok(String::new()) };
            Ok(vm.string_value(vm.obj_field(r, "Ljava/lang/Enum;", "name", STR)).unwrap_or("").to_string())
        };
        let attrs = match self.file_attributes(path, false) {
            Ok(x) => x,
            Err(_) => {
                let e = self.alloc_object("Ljava/nio/file/NoSuchFileException;")?;
                return ask(self, "visitFileFailed", "Ljava/io/IOException;", e);
            }
        };
        if self.obj_field(attrs, ATTRS, "kind", "I") != 2 || depth <= 0 { return ask(self, "visitFile", ATTRS, attrs); }
        let r = ask(self, "preVisitDirectory", ATTRS, attrs)?;
        if r == "SKIP_SUBTREE" { return Ok("CONTINUE".into()); }
        if r != "CONTINUE" { return Ok(r); }
        for c in self.children(path)? {
            match self.walk(&c, visitor, depth - 1)?.as_str() {
                "TERMINATE" => return Ok("TERMINATE".into()),
                "SKIP_SIBLINGS" => break,
                _ => {}
            }
        }
        ask(self, "postVisitDirectory", "Ljava/io/IOException;", 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_follow_java() {
        assert_eq!(clean("/a//b/"), "/a/b");
        assert_eq!(clean("/"), "/");
        assert_eq!(join("/a", "b/c"), "/a/b/c");
        assert_eq!(join("/a", "/b"), "/b");
        assert_eq!(normal("/a/./b/../../../c"), "/c");
        assert_eq!(normal("../a/.."), "..");
        assert_eq!(relative("/a/b", "/a/c/d"), "../c/d");
        assert_eq!(relative("/a", "/a"), "");
    }
}
