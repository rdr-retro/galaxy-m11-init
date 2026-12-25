//! Almacenamiento interno y zonas horarias de ICU que enseña Ajustes.
use super::*;

const VOLUME: &str = "Landroid/os/storage/VolumeInfo;";
const FORMAT: &str = "Landroid/icu/text/TimeZoneFormat;";
const NAMES: &str = "Landroid/icu/text/TimeZoneNames;";
const TZ: &str = "Ljava/util/TimeZone;";
const STR: &str = "Ljava/lang/String;";
/// VolumeInfo.TYPE_PRIVATE y TYPE_EMULATED.
const KINDS: [(u32, &str, &str); 2] = [(1, "private", "/data"), (2, "emulated;0", "/storage/emulated")];

impl Vm {
    pub(crate) fn storage17_call(&mut self, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        match name {
            "getInstance" if sig.ends_with(FORMAT) => return Some(self.alloc_object(FORMAT).map(Outcome::ReturnObject)),
            "getInstance" if sig.ends_with(NAMES) => return Some(self.alloc_object(NAMES).map(Outcome::ReturnObject)),
            // El identificador que da la zona ya es el canónico.
            "getCanonicalID" if sig == "(Ljava/lang/String;)Ljava/lang/String;" => return Some(Ok(Outcome::ReturnObject(recv))),
            "getVolumes" | "getTotalBytes" | "getFreeBytes" | "findEmulatedForPrivate" | "getGMTPattern" | "getGMTOffsetPattern" | "getGMTOffsetDigits" | "getDisplayName"
            | "getType" | "getState" | "isMountedReadable" | "isMountedWritable" | "isPrimary" | "getFsUuid" | "getId" | "getPath" | "getDescription" => {}
            _ => return None,
        }
        let class = self.object_class(recv)?.to_string();
        let mut text = |vm: &mut Vm, s: &str| Some(Ok(Outcome::ReturnObject(vm.alloc_string(s))));
        match (class.as_str(), name) {
            ("Landroid/os/storage/StorageManager;", "getVolumes") => Some(self.volumes()),
            ("Landroid/os/storage/StorageManager;", "findEmulatedForPrivate") => Some(self.volume(1).map(Outcome::ReturnObject)),
            // El disco real donde vive /data. Solo hay un volumen, así que el UUID da igual.
            ("Landroid/app/usage/StorageStatsManager;", "getTotalBytes" | "getFreeBytes") => Some(self.data_bytes(name == "getFreeBytes")),
            (FORMAT, "getGMTPattern") => text(self, "GMT{0}"),
            (FORMAT, "getGMTOffsetDigits") => text(self, "0123456789"),
            (FORMAT, "getGMTOffsetPattern") => {
                let kind = self.string_value(self.obj_field(a(1), "Ljava/lang/Enum;", "name", STR)).unwrap_or("").to_string();
                let sign = if kind.starts_with("NEGATIVE") { '-' } else { '+' };
                text(self, &format!("{sign}{}", if kind.ends_with("_HMS") { "HH:mm:ss" } else if kind.ends_with("_HM") { "HH:mm" } else { "HH" }))
            }
            (NAMES, "getDisplayName") => Some((|| {
                let Outcome::ReturnObject(zone) = self.call_static_sig(TZ, "getTimeZone", "(Ljava/lang/String;)Ljava/util/TimeZone;", &[a(1)])? else { return Ok(Outcome::ReturnObject(0)) };
                self.call_instance(zone, "getDisplayName", "()Ljava/lang/String;", &[zone])
            })()),
            (VOLUME, _) => {
                let (kind, id, path) = KINDS[(self.obj_field(recv, VOLUME, "a2:which", "I") as usize).min(1)];
                match name {
                    "getType" => Some(Ok(Outcome::ReturnInt(kind as i32))),
                    // STATE_MOUNTED
                    "getState" => Some(Ok(Outcome::ReturnInt(2))),
                    "isMountedReadable" | "isMountedWritable" => Some(Ok(Outcome::ReturnInt(1))),
                    "isPrimary" => Some(Ok(Outcome::ReturnInt((kind == 2) as i32))),
                    "getId" => text(self, id),
                    "getPath" => Some((|| {
                        let p = self.alloc_string(path);
                        let f = self.alloc_object("Ljava/io/File;")?;
                        self.call_instance(f, "<init>", "(Ljava/lang/String;)V", &[f, p])?;
                        Ok(Outcome::ReturnObject(f))
                    })()),
                    // El volumen interno no tiene UUID ni nombre propio.
                    _ => Some(Ok(Outcome::ReturnObject(0))),
                }
            }
            _ => None,
        }
    }

    fn volume(&mut self, which: u32) -> Result<u32, VmError> {
        let v = self.alloc_object(VOLUME)?;
        let (kind, id, _) = KINDS[which as usize];
        for (f, x) in [("a2:which", which), ("type", kind), ("state", 2)] { self.set_obj_field(v, VOLUME, f, "I", x); }
        self.local_roots.push(v);
        let id = self.alloc_string(id);
        self.set_obj_field(v, VOLUME, "id", STR, id);
        self.local_roots.pop();
        Ok(v)
    }

    fn volumes(&mut self) -> Result<Outcome, VmError> {
        let mark = self.local_roots.len();
        let r = (|| {
            for i in 0..2 { let v = self.volume(i)?; self.local_roots.push(v); }
            let all = self.local_roots[mark..].to_vec();
            self.new_list(&all).map(Outcome::ReturnObject)
        })();
        self.local_roots.truncate(mark);
        r
    }

    fn data_bytes(&mut self, free: bool) -> Result<Outcome, VmError> {
        const FS: &str = "Landroid/os/StatFs;";
        let path = self.alloc_string("/data");
        let fs = self.alloc_object(FS)?;
        self.call_instance(fs, "<init>", "(Ljava/lang/String;)V", &[fs, path])?;
        let mut get = |n: &str| Ok::<i64, VmError>(match self.call_instance(fs, n, "()J", &[fs])? { Outcome::ReturnWide(v) => v, _ => 0 });
        Ok(Outcome::ReturnWide(get(if free { "getAvailableBlocksLong" } else { "getBlockCountLong" })? * get("getBlockSizeLong")?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_volumen_interno_dice_su_tipo() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(crate::profile::ApiProfile::Android17);
        // Clase interna de Android: en marcha la registra el dex que la nombra.
        vm.classes.insert(VOLUME.into(), crate::object::ClassInfo { descriptor: VOLUME.into(), superclass: Some("Ljava/lang/Object;".into()),
            static_fields: vec![], instance_fields: vec![], methods: vec![] });
        let v = vm.volume(0).unwrap();
        assert!(matches!(vm.storage17_call(&[v], "()I", "getType"), Some(Ok(Outcome::ReturnInt(1)))));
        assert!(matches!(vm.storage17_call(&[v], "()Z", "isMountedReadable"), Some(Ok(Outcome::ReturnInt(1)))));
    }
}
