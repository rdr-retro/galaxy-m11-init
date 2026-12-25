//! java.util.zip.ZipFile over host archives (APKs, split APKs, jars):
//! random access by entry name. SoLoader and resource loaders open the
//! app's own APK this way. Archives are read once and cached per host
//! path; entries are inflated on demand.

use super::*;
use std::sync::Arc;

const ZIP_FILE: &str = "Ljava/util/zip/ZipFile;";
const ZIP_ENTRY: &str = "Ljava/util/zip/ZipEntry;";
const STR: &str = "Ljava/lang/String;";

/// One central-directory record (no bytes copied).
#[derive(Clone, Debug)]
pub(crate) struct ZipIndexEntry {
    pub name: String,
    pub method: u16,
    pub crc: u32,
    pub comp_size: usize,
    pub size: usize,
    pub data_start: usize,
    pub time: u32,
}

/// Parsed archive: the bytes plus the central directory.
pub(crate) struct ZipArchive {
    data: asteroid_dex::DexBytes,
    pub entries: Vec<ZipIndexEntry>,
    pub by_name: HashMap<String, usize>,
}

fn le16(d: &[u8], o: usize) -> Option<usize> {
    d.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize)
}

fn le32(d: &[u8], o: usize) -> Option<usize> {
    d.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

impl ZipArchive {
    pub(crate) fn parse(bytes: asteroid_dex::DexBytes) -> Option<ZipArchive> {
        let data: &[u8] = (*bytes).as_ref();
        let n = data.len();
        if n < 22 {
            return None;
        }
        let floor = n.saturating_sub(22 + 65535);
        let mut eocd = None;
        let mut i = n - 22;
        loop {
            if le32(data, i) == Some(0x0605_4b50) {
                eocd = Some(i);
                break;
            }
            if i == floor {
                break;
            }
            i -= 1;
        }
        let eocd = eocd?;
        let total = le16(data, eocd + 10)?;
        let mut off = le32(data, eocd + 16)?;
        let mut entries = Vec::with_capacity(total);
        let mut by_name = HashMap::with_capacity(total);
        for _ in 0..total {
            if le32(data, off)? != 0x0201_4b50 {
                return None;
            }
            let method = le16(data, off + 10)? as u16;
            let time = le32(data, off + 12)? as u32;
            let crc = le32(data, off + 16)? as u32;
            let comp_size = le32(data, off + 20)?;
            let size = le32(data, off + 24)?;
            let name_len = le16(data, off + 28)?;
            let extra_len = le16(data, off + 30)?;
            let comment_len = le16(data, off + 32)?;
            let local = le32(data, off + 42)?;
            let name = String::from_utf8_lossy(data.get(off + 46..off + 46 + name_len)?).into_owned();
            let data_start = if le32(data, local)? == 0x0403_4b50 {
                local + 30 + le16(data, local + 26)? + le16(data, local + 28)?
            } else {
                return None;
            };
            by_name.entry(name.clone()).or_insert(entries.len());
            entries.push(ZipIndexEntry { name, method, crc, comp_size, size, data_start, time });
            off += 46 + name_len + extra_len + comment_len;
        }
        Some(ZipArchive { data: bytes, entries, by_name })
    }

    /// Los bytes de una entrada sin comprimir, sin copiarlos.
    pub(crate) fn stored(&self, name: &str) -> Option<&[u8]> {
        let e = self.entries.get(*self.by_name.get(name)?)?;
        if e.method != 0 { return None; }
        (*self.data).as_ref().get(e.data_start..e.data_start.checked_add(e.size)?)
    }

    pub(crate) fn bytes(&self, e: &ZipIndexEntry) -> Result<Vec<u8>, VmError> {
        let comp = (*self.data)
            .as_ref()
            .get(e.data_start..e.data_start + e.comp_size)
            .ok_or_else(|| VmError::Io(format!("zip: entrada truncada {}", e.name)))?;
        match e.method {
            0 => Ok(comp.to_vec()),
            8 => crate::inflate::inflate(comp, e.size).map_err(|err| VmError::Io(format!("zip inflate {}: {err:?}", e.name))),
            m => Err(VmError::Io(format!("zip: método {m} no soportado ({})", e.name))),
        }
    }
}

fn nm(name: &str, sig: &str) -> MethodInfo {
    MethodInfo {
        name: name.to_string(),
        access_flags: 0x0001,
        signature: sig.to_string(),
        kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
    }
}

impl Vm {
    pub(crate) fn register_zipfile(&mut self) {
        let methods = vec![
            nm("<init>", "(Ljava/lang/String;)V"),
            nm("<init>", "(Ljava/io/File;)V"),
            nm("<init>", "(Ljava/io/File;I)V"),
            nm("entries", "()Ljava/util/Enumeration;"),
            nm("getEntry", "(Ljava/lang/String;)Ljava/util/zip/ZipEntry;"),
            nm("getInputStream", "(Ljava/util/zip/ZipEntry;)Ljava/io/InputStream;"),
            nm("size", "()I"),
            nm("getName", "()Ljava/lang/String;"),
            nm("close", "()V"),
        ];
        self.classes.insert(ZIP_FILE.into(), ClassInfo {
            descriptor: ZIP_FILE.into(),
            superclass: Some("Ljava/lang/Object;".into()),
            static_fields: Vec::new(),
            instance_fields: Vec::new(),
            methods,
        });
        self.classes.insert("Ljava/util/jar/JarFile;".into(), ClassInfo {
            descriptor: "Ljava/util/jar/JarFile;".into(),
            superclass: Some(ZIP_FILE.into()),
            static_fields: Vec::new(),
            instance_fields: Vec::new(),
            methods: vec![
                nm("<init>", "(Ljava/lang/String;)V"),
                nm("<init>", "(Ljava/io/File;)V"),
                nm("<init>", "(Ljava/lang/String;Z)V"),
                nm("<init>", "(Ljava/io/File;Z)V"),
            ],
        });
        if let Some(ze) = self.classes.get_mut(ZIP_ENTRY) {
            for m in [nm("getTime", "()J"), nm("toString", "()Ljava/lang/String;"), nm("hashCode", "()I")] {
                if !ze.methods.iter().any(|e| e.name == m.name && e.signature == m.signature) {
                    ze.methods.push(m);
                }
            }
        }
    }

    /// Cached archive for a host path.
    pub(crate) fn zip_archive(&mut self, host: &std::path::Path) -> Result<Arc<ZipArchive>, VmError> {
        if let Some(a) = self.zip_archives.get(host) {
            return Ok(a.clone());
        }
        let data = crate::mapped::file_bytes(host).map_err(|_| VmError::FileNotFound(host.display().to_string()))?;
        let a = Arc::new(ZipArchive::parse(data).ok_or_else(|| VmError::Io(format!("zip inválido: {}", host.display())))?);
        self.zip_archives.insert(host.to_path_buf(), a.clone());
        Ok(a)
    }

    fn zip_of(&mut self, zf: u32) -> Result<(Arc<ZipArchive>, String), VmError> {
        let ph = self.obj_field(zf, ZIP_FILE, "a2:path", STR);
        let path = self.string_value(ph).ok_or_else(|| VmError::IllegalState("ZipFile cerrado".into()))?.to_string();
        let host = self.host_path_for(&path);
        Ok((self.zip_archive(&host)?, path))
    }

    fn zip_entry_object(&mut self, e: &ZipIndexEntry) -> u32 {
        let h = self.push_object(Object {
            class: ZIP_ENTRY.into(),
            fields: Default::default(),
            kind: ObjectKind::RustZipEntry {
                name: e.name.clone(),
                size: e.size,
                comp_size: e.comp_size,
                crc: e.crc,
                method: e.method,
            },
            marked: false,
        });
        self.set_obj_field(h, ZIP_ENTRY, "a2:time", "I", e.time);
        h
    }

    pub(crate) fn zipfile_dispatch(&mut self, declaring: &str, name: &str, sig: &str, args: &[u32]) -> Option<Result<Outcome, VmError>> {
        if declaring == ZIP_ENTRY && matches!(name, "getTime" | "toString" | "hashCode") {
            let recv = args.first().copied().unwrap_or(0);
            let ename = match self.object(recv).map(|o| &o.kind) {
                Some(ObjectKind::RustZipEntry { name, .. }) => name.clone(),
                _ => String::new(),
            };
            return Some(Ok(match name {
                "getTime" => {
                    // MS-DOS date/time → epoch millis (UTC).
                    let t = self.obj_field(recv, ZIP_ENTRY, "a2:time", "I");
                    Outcome::ReturnWide(dos_time_millis(t))
                }
                "hashCode" => Outcome::ReturnInt(ename.bytes().fold(0i32, |h, b| h.wrapping_mul(31).wrapping_add(b as i32))),
                _ => Outcome::ReturnObject(self.alloc_string(&ename)),
            }));
        }
        if declaring != ZIP_FILE && declaring != "Ljava/util/jar/JarFile;" {
            return None;
        }
        Some(self.zipfile_call(name, sig, args))
    }

    fn zipfile_call(&mut self, name: &str, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let recv = args.first().copied().unwrap_or(0);
        match name {
            "<init>" => {
                let a1 = args.get(1).copied().unwrap_or(0);
                if a1 == 0 {
                    return Err(VmError::NullPointer { pc: 0 });
                }
                let path = if sig.starts_with("(Ljava/lang/String;") {
                    self.string_value(a1).unwrap_or("").to_string()
                } else {
                    self.file_path_of(a1, 0)?
                };
                let host = self.host_path_for(&path);
                // Opening validates the archive, like ZipFile does.
                self.zip_archive(&host).map_err(|e| match e {
                    VmError::FileNotFound(_) => VmError::FileNotFound(path.clone()),
                    other => other,
                })?;
                let ps = self.alloc_string(&path);
                self.set_obj_field(recv, ZIP_FILE, "a2:path", STR, ps);
                Ok(Outcome::ReturnVoid)
            }
            "getName" => Ok(Outcome::ReturnObject(self.obj_field(recv, ZIP_FILE, "a2:path", STR))),
            "close" => {
                self.set_obj_field(recv, ZIP_FILE, "a2:path", STR, 0);
                Ok(Outcome::ReturnVoid)
            }
            "size" => Ok(Outcome::ReturnInt(self.zip_of(recv)?.0.entries.len() as i32)),
            "entries" => {
                let (zip, _) = self.zip_of(recv)?;
                let items: Vec<u32> = zip.entries.iter().map(|e| self.zip_entry_object(e)).collect();
                Ok(Outcome::ReturnObject(self.new_iterator_for(None, items)))
            }
            "getEntry" => {
                let (zip, _) = self.zip_of(recv)?;
                let n = args.get(1).and_then(|h| self.string_value(*h)).unwrap_or("").to_string();
                let found = zip.by_name.get(&n).or_else(|| zip.by_name.get(&format!("{n}/"))).copied();
                Ok(Outcome::ReturnObject(match found {
                    Some(i) => self.zip_entry_object(&zip.entries[i]),
                    None => 0,
                }))
            }
            "getInputStream" => {
                let (zip, _) = self.zip_of(recv)?;
                let eh = args.get(1).copied().unwrap_or(0);
                let n = match self.object(eh).map(|o| &o.kind) {
                    Some(ObjectKind::RustZipEntry { name, .. }) => name.clone(),
                    _ => return Err(VmError::NullPointer { pc: 0 }),
                };
                let Some(&i) = zip.by_name.get(&n) else { return Ok(Outcome::ReturnObject(0)) };
                let data = zip.bytes(&zip.entries[i])?;
                let h = self.push_object(Object {
                    class: "Ljava/io/ByteArrayInputStream;".into(),
                    fields: Default::default(),
                    kind: ObjectKind::InputStream { data, pos: 0 },
                    marked: false,
                });
                Ok(Outcome::ReturnObject(h))
            }
            _ => Err(VmError::NoSuchMethod(format!("ZipFile.{name}{sig}"))),
        }
    }
}

fn dos_time_millis(t: u32) -> i64 {
    let (time, date) = (t & 0xffff, t >> 16);
    let (y, m, d) = (1980 + (date >> 9) as i64, ((date >> 5) & 0xf).max(1) as i64, (date & 0x1f).max(1) as i64);
    let (hh, mm, ss) = ((time >> 11) as i64, ((time >> 5) & 0x3f) as i64, ((time & 0x1f) * 2) as i64);
    // Days from civil (Howard Hinnant).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    ((days * 86400) + hh * 3600 + mm * 60 + ss) * 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dos_epoch() {
        // 1980-01-01 00:00:00
        assert_eq!(dos_time_millis((0x21) << 16), 315_532_800_000);
    }
}
