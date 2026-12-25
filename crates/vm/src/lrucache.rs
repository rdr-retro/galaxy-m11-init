//! `android.util.LruCache`: una tabla que se queda con lo más reciente.
//! Las claves viven en un LinkedHashMap de Java, de la más vieja a la última.
use crate::*;

const CACHE: &str = "Landroid/util/LruCache;";
const MAP: &str = "Ljava/util/LinkedHashMap;";
const KEY_TO_VALUE: &str = "(Ljava/lang/Object;)Ljava/lang/Object;";
const PUT: &str = "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;";
const REMOVED: &str = "(ZLjava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)V";
const COUNTS: [&str; 7] = ["size", "maxSize", "hitCount", "missCount", "createCount", "putCount", "evictionCount"];

impl Vm {
    pub(crate) fn register_lrucache(&mut self) {
        let methods = [("<init>", "(I)V"), ("resize", "(I)V"), ("get", KEY_TO_VALUE), ("put", PUT), ("trimToSize", "(I)V"), ("remove", KEY_TO_VALUE),
            ("entryRemoved", REMOVED), ("create", KEY_TO_VALUE), ("sizeOf", "(Ljava/lang/Object;Ljava/lang/Object;)I"), ("evictAll", "()V"),
            ("snapshot", "()Ljava/util/Map;"), ("toString", "()Ljava/lang/String;")];
        self.classes.insert(CACHE.into(), ClassInfo {
            descriptor: CACHE.into(), superclass: Some("Ljava/lang/Object;".into()), static_fields: vec![], instance_fields: vec![],
            methods: methods.into_iter().chain(COUNTS.map(|c| (c, "()I"))).map(|(n, s)| MethodInfo {
                name: n.into(), access_flags: 1, signature: s.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
            }).collect(),
        });
    }

    fn lru_count(&mut self, c: u32, name: &str, add: i32) -> i32 {
        let v = self.obj_field(c, CACHE, name, "I") as i32 + add;
        self.set_obj_field(c, CACHE, name, "I", v as u32);
        v
    }

    fn lru_object(&mut self, h: u32, name: &str, sig: &str, args: &[u32]) -> Result<u32, VmError> {
        let full: Vec<u32> = std::iter::once(h).chain(args.iter().copied()).collect();
        let v = match self.call_instance(h, name, sig, &full)? { Outcome::ReturnObject(v) => v, _ => 0 };
        self.local_roots.push(v);
        Ok(v)
    }

    fn lru_size_of(&mut self, c: u32, k: u32, v: u32) -> Result<i32, VmError> {
        match self.call_instance(c, "sizeOf", "(Ljava/lang/Object;Ljava/lang/Object;)I", &[c, k, v])? {
            Outcome::ReturnInt(n) if n >= 0 => Ok(n),
            _ => Err(VmError::Throw("Ljava/lang/IllegalStateException;".into(), "Negative size".into())),
        }
    }

    /// Quita lo más viejo hasta que quepa en `max`.
    fn lru_trim(&mut self, c: u32, map: u32, max: i32) -> Result<(), VmError> {
        if self.lru_count(c, "size", 0) <= max { return Ok(()); }
        for (k, v) in self.any_map_entries(map)? {
            if self.lru_count(c, "size", 0) <= max { break; }
            self.local_roots.extend([k, v]);
            self.lru_object(map, "remove", KEY_TO_VALUE, &[k])?;
            let n = self.lru_size_of(c, k, v)?;
            self.lru_count(c, "size", -n);
            self.lru_count(c, "evictionCount", 1);
            self.call_instance(c, "entryRemoved", REMOVED, &[c, 1, k, v, 0])?;
        }
        Ok(())
    }

    pub(crate) fn lrucache_call(&mut self, recv: u32, args: &[u32], name: &str) -> Option<Result<Outcome, VmError>> {
        let mark = self.local_roots.len();
        let r = self.lrucache_inner(recv, args, name);
        self.local_roots.truncate(mark);
        r.transpose()
    }

    fn lrucache_inner(&mut self, recv: u32, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let map = self.obj_field(recv, CACHE, "map", MAP);
        let needs_key = matches!(name, "get" | "put" | "remove");
        if needs_key && (a(1) == 0 || name == "put" && a(2) == 0) { return Err(VmError::NullPointer { pc: 0 }); }
        Ok(Some(match name {
            "<init>" | "resize" => {
                if a(1) as i32 <= 0 { return Err(VmError::IllegalArgument("maxSize <= 0".into())); }
                self.set_obj_field(recv, CACHE, "maxSize", "I", a(1));
                if name == "resize" { self.lru_trim(recv, map, a(1) as i32)?; return Ok(Some(Outcome::ReturnVoid)); }
                let m = self.alloc_object(MAP)?;
                self.set_obj_field(recv, CACHE, "map", MAP, m);
                self.call_instance(m, "<init>", "()V", &[m])?;
                Outcome::ReturnVoid
            }
            "get" => {
                // Sacarla y volverla a meter la deja como la última usada.
                let old = self.lru_object(map, "remove", KEY_TO_VALUE, &[a(1)])?;
                if old != 0 {
                    self.lru_object(map, "put", PUT, &[a(1), old])?;
                    self.lru_count(recv, "hitCount", 1);
                    return Ok(Some(Outcome::ReturnObject(old)));
                }
                self.lru_count(recv, "missCount", 1);
                let made = self.lru_object(recv, "create", KEY_TO_VALUE, &[a(1)])?;
                if made == 0 { return Ok(Some(Outcome::ReturnObject(0))); }
                self.lru_count(recv, "createCount", 1);
                // Si otro la puso mientras se creaba, vale la suya.
                let other = self.lru_object(map, "get", KEY_TO_VALUE, &[a(1)])?;
                if other != 0 {
                    self.call_instance(recv, "entryRemoved", REMOVED, &[recv, 0, a(1), made, other])?;
                    return Ok(Some(Outcome::ReturnObject(other)));
                }
                self.lru_object(map, "put", PUT, &[a(1), made])?;
                let n = self.lru_size_of(recv, a(1), made)?;
                self.lru_count(recv, "size", n);
                let max = self.lru_count(recv, "maxSize", 0);
                self.lru_trim(recv, map, max)?;
                Outcome::ReturnObject(made)
            }
            "put" => {
                self.lru_count(recv, "putCount", 1);
                let n = self.lru_size_of(recv, a(1), a(2))?;
                self.lru_count(recv, "size", n);
                let old = self.lru_object(map, "remove", KEY_TO_VALUE, &[a(1)])?;
                self.lru_object(map, "put", PUT, &[a(1), a(2)])?;
                if old != 0 {
                    let n = self.lru_size_of(recv, a(1), old)?;
                    self.lru_count(recv, "size", -n);
                    self.call_instance(recv, "entryRemoved", REMOVED, &[recv, 0, a(1), old, a(2)])?;
                }
                let max = self.lru_count(recv, "maxSize", 0);
                self.lru_trim(recv, map, max)?;
                Outcome::ReturnObject(old)
            }
            "remove" => {
                let old = self.lru_object(map, "remove", KEY_TO_VALUE, &[a(1)])?;
                if old != 0 {
                    let n = self.lru_size_of(recv, a(1), old)?;
                    self.lru_count(recv, "size", -n);
                    self.call_instance(recv, "entryRemoved", REMOVED, &[recv, 0, a(1), old, 0])?;
                }
                Outcome::ReturnObject(old)
            }
            "trimToSize" => { self.lru_trim(recv, map, a(1) as i32)?; Outcome::ReturnVoid }
            "evictAll" => { self.lru_trim(recv, map, -1)?; Outcome::ReturnVoid }
            "entryRemoved" => Outcome::ReturnVoid,
            "create" => Outcome::ReturnObject(0),
            "sizeOf" => Outcome::ReturnInt(1),
            "snapshot" => {
                let m = self.alloc_object(MAP)?;
                self.local_roots.push(m);
                self.call_instance(m, "<init>", "(Ljava/util/Map;)V", &[m, map])?;
                Outcome::ReturnObject(m)
            }
            "toString" => {
                let (hits, misses, max) = (self.lru_count(recv, "hitCount", 0), self.lru_count(recv, "missCount", 0), self.lru_count(recv, "maxSize", 0));
                let rate = if hits + misses == 0 { 0 } else { 100 * hits / (hits + misses) };
                Outcome::ReturnObject(self.alloc_string(&format!("LruCache[maxSize={max},hits={hits},misses={misses},hitRate={rate}%]")))
            }
            n if COUNTS.contains(&n) => Outcome::ReturnInt(self.lru_count(recv, n, 0)),
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_queda_con_lo_mas_reciente() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let c = vm.alloc_object(CACHE).unwrap();
        vm.call_instance(c, "<init>", "(I)V", &[c, 2]).unwrap();
        let k: Vec<u32> = ["a", "b", "c"].iter().map(|s| vm.alloc_string(s)).collect();
        for key in &k[..2] { vm.call_instance(c, "put", PUT, &[c, *key, *key]).unwrap(); }
        let get = |vm: &mut Vm, key: u32| match vm.call_instance(c, "get", KEY_TO_VALUE, &[c, key]).unwrap() { Outcome::ReturnObject(h) => h, _ => 0 };
        // "a" se acaba de usar: al llegar "c" sale "b".
        assert_eq!(get(&mut vm, k[0]), k[0]);
        vm.call_instance(c, "put", PUT, &[c, k[2], k[2]]).unwrap();
        assert_eq!((get(&mut vm, k[0]), get(&mut vm, k[1]), get(&mut vm, k[2])), (k[0], 0, k[2]));
        assert_eq!((vm.lru_count(c, "size", 0), vm.lru_count(c, "evictionCount", 0)), (2, 1));
    }
}
