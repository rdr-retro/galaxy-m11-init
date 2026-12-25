//! `LongSparseArray`, `SparseLongArray` y `LongSparseLongArray`: claves
//! ordenadas en un array y valores en otro, como en Android.
use super::*;

const LONG_OBJ: &str = "Landroid/util/LongSparseArray;";
const INT_LONG: &str = "Landroid/util/SparseLongArray;";
const LONG_LONG: &str = "Landroid/util/LongSparseLongArray;";
const OBJ: &str = "Ljava/lang/Object;";
const START: usize = 10;

/// Tipo de clave y de valor.
fn shape(class: &str) -> Option<(char, &'static str)> {
    Some(match class { LONG_OBJ => ('J', OBJ), INT_LONG => ('I', "J"), LONG_LONG => ('J', "J"), _ => return None })
}

/// Métodos de cada clase, para registrarlas.
pub(crate) fn methods(class: &str) -> Vec<(&'static str, String)> {
    let Some((k, v)) = shape(class) else { return Vec::new() };
    let mut m = vec![
        ("<init>", "()V".to_string()), ("<init>", "(I)V".into()), ("get", format!("({k}){v}")), ("get", format!("({k}{v}){v}")),
        ("put", format!("({k}{v})V")), ("append", format!("({k}{v})V")), ("delete", format!("({k})V")), ("removeAt", "(I)V".into()),
        ("size", "()I".into()), ("keyAt", format!("(I){k}")), ("valueAt", format!("(I){v}")), ("setValueAt", format!("(I{v})V")),
        ("indexOfKey", format!("({k})I")), ("indexOfValue", format!("({v})I")), ("clear", "()V".into()), ("clone", format!("(){class}")),
        ("toString", "()Ljava/lang/String;".into()),
    ];
    if v == OBJ { m.push(("remove", format!("({k})V"))); m.push(("firstIndexOnOrAfter", "(J)I".into())); }
    m
}

impl Vm {
    fn sparse_field(&self, h: u32, class: &str, n: &str, ty: &str) -> u32 { self.obj_field(h, class, n, ty) }

    /// Posición de la clave, o dónde iría.
    fn sparse_find(&self, keys: u32, n: usize, key: i64) -> Result<usize, usize> {
        let (mut lo, mut hi) = (0, n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            match (self.array_get_at(keys, mid).unwrap_or(0) as i64).cmp(&key) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Equal => return Ok(mid),
                std::cmp::Ordering::Greater => hi = mid,
            }
        }
        Err(lo)
    }

    /// Deja sitio para `cap` elementos.
    fn sparse_grow(&mut self, h: u32, class: &str, vt: &str, cap: usize) -> Result<(u32, u32), VmError> {
        let (kf, vf) = ("[J", format!("[{vt}"));
        let (keys, vals) = (self.sparse_field(h, class, "mKeys", kf), self.sparse_field(h, class, "mValues", &vf));
        let old = self.array_len(keys).unwrap_or(0);
        if keys != 0 && cap <= old { return Ok((keys, vals)); }
        let size = cap.max(old * 2).max(START);
        let mark = self.local_roots.len();
        self.local_roots.push(h);
        let nk = self.alloc_array(kf, size)?;
        self.local_roots.push(nk);
        let nv = self.alloc_array(&vf, size)?;
        self.local_roots.truncate(mark);
        for i in 0..old {
            self.array_set_at(nk, i, self.array_get_at(keys, i)?)?;
            self.array_set_at(nv, i, self.array_get_at(vals, i)?)?;
        }
        self.set_obj_field(h, class, "mKeys", kf, nk);
        self.set_obj_field(h, class, "mValues", &vf, nv);
        Ok((nk, nv))
    }

    pub(crate) fn sparse_dispatch(&mut self, class: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let (kt, vt) = shape(class)?;
        self.sparse_call(class, kt, vt, args, sig, name).transpose()
    }

    fn sparse_call(&mut self, class: &str, kt: char, vt: &str, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |k: usize| args.get(k).copied().unwrap_or(0);
        let long = |k: usize| (a(k + 1) as u64) << 32 | a(k) as u64;
        let h = a(0);
        let vf = format!("[{vt}");
        let n = self.sparse_field(h, class, "mSize", "I") as usize;
        let (keys, vals) = (self.sparse_field(h, class, "mKeys", "[J"), self.sparse_field(h, class, "mValues", &vf));
        // La clave va siempre primero; el valor, detrás.
        let by_key = matches!(name, "get" | "put" | "append" | "delete" | "remove" | "indexOfKey" | "firstIndexOnOrAfter");
        let key = if kt == 'J' { long(1) as i64 } else { a(1) as i32 as i64 };
        let at = if by_key && kt == 'J' { 3 } else { 2 };
        let value = |k: usize| if vt == "J" { long(k) } else { a(k) as u64 };
        let out = |v: u64| if vt == "J" { Outcome::ReturnWide(v as i64) } else { Outcome::ReturnObject(v as u32) };
        let index = |i: u32| if (i as usize) < n { Ok(i as usize) } else { Err(VmError::Throw("Ljava/lang/ArrayIndexOutOfBoundsException;".into(), format!("{}", i as i32))) };
        let remove = |vm: &mut Vm, i: usize| -> Result<(), VmError> {
            for j in i + 1..n {
                vm.array_set_at(keys, j - 1, vm.array_get_at(keys, j)?)?;
                vm.array_set_at(vals, j - 1, vm.array_get_at(vals, j)?)?;
            }
            vm.array_set_at(vals, n - 1, 0)?;
            vm.set_obj_field(h, class, "mSize", "I", n as u32 - 1);
            Ok(())
        };
        Ok(Some(match name {
            "<init>" => {
                self.set_obj_field(h, class, "mSize", "I", 0);
                Outcome::ReturnVoid
            }
            "get" => match self.sparse_find(keys, n, key) {
                Ok(i) => out(self.array_get_at(vals, i)?),
                Err(_) => out(if sig.starts_with("(J)") || sig.starts_with("(I)") { 0 } else { value(at) }),
            },
            "put" | "append" => {
                match self.sparse_find(keys, n, key) {
                    Ok(i) => self.array_set_at(vals, i, value(at))?,
                    Err(i) => {
                        let (keys, vals) = self.sparse_grow(h, class, vt, n + 1)?;
                        for j in (i..n).rev() {
                            self.array_set_at(keys, j + 1, self.array_get_at(keys, j)?)?;
                            self.array_set_at(vals, j + 1, self.array_get_at(vals, j)?)?;
                        }
                        self.array_set_at(keys, i, key as u64)?;
                        self.array_set_at(vals, i, value(at))?;
                        self.set_obj_field(h, class, "mSize", "I", n as u32 + 1);
                    }
                }
                Outcome::ReturnVoid
            }
            "delete" | "remove" => {
                if let Ok(i) = self.sparse_find(keys, n, key) { remove(self, i)?; }
                Outcome::ReturnVoid
            }
            "removeAt" => { let i = index(a(1))?; remove(self, i)?; Outcome::ReturnVoid }
            "size" => Outcome::ReturnInt(n as i32),
            "keyAt" => {
                let k = self.array_get_at(keys, index(a(1))?)?;
                if kt == 'J' { Outcome::ReturnWide(k as i64) } else { Outcome::ReturnInt(k as i32) }
            }
            "valueAt" => out(self.array_get_at(vals, index(a(1))?)?),
            "setValueAt" => { self.array_set_at(vals, index(a(1))?, value(2))?; Outcome::ReturnVoid }
            "indexOfKey" => Outcome::ReturnInt(self.sparse_find(keys, n, key).map_or_else(|i| !(i as i32), |i| i as i32)),
            "firstIndexOnOrAfter" => Outcome::ReturnInt(self.sparse_find(keys, n, key).unwrap_or_else(|i| i) as i32),
            "indexOfValue" => {
                let v = value(1);
                Outcome::ReturnInt((0..n).find(|i| self.array_get_at(vals, *i) == Ok(v)).map_or(-1, |i| i as i32))
            }
            "clear" => {
                for i in 0..n { self.array_set_at(vals, i, 0)?; }
                self.set_obj_field(h, class, "mSize", "I", 0);
                Outcome::ReturnVoid
            }
            "clone" => {
                let c = self.alloc_object(class)?;
                self.local_roots.push(c);
                let r = self.sparse_grow(c, class, vt, n);
                self.local_roots.pop();
                let (k2, v2) = r?;
                for i in 0..n {
                    self.array_set_at(k2, i, self.array_get_at(keys, i)?)?;
                    self.array_set_at(v2, i, self.array_get_at(vals, i)?)?;
                }
                self.set_obj_field(c, class, "mSize", "I", n as u32);
                Outcome::ReturnObject(c)
            }
            "toString" => {
                let mut s = String::from("{");
                for i in 0..n {
                    if i > 0 { s.push_str(", "); }
                    let v = self.array_get_at(vals, i)?;
                    let text = if vt == "J" { (v as i64).to_string() } else if v == 0 { "null".into() } else {
                        match self.call_instance(v as u32, "toString", "()Ljava/lang/String;", &[v as u32])? {
                            Outcome::ReturnObject(t) => self.string_value(t).unwrap_or("").to_string(),
                            _ => String::new(),
                        }
                    };
                    s.push_str(&format!("{}={text}", self.array_get_at(keys, i)? as i64));
                }
                Outcome::ReturnObject(self.alloc_string(&(s + "}")))
            }
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_keys_stay_sorted() {
        let mut vm = Vm::empty();
        let h = vm.alloc_object(LONG_OBJ).unwrap();
        vm.local_roots.push(h);
        let mut call = |name: &str, sig: &str, a: &[u32]| vm.call_instance(h, name, sig, &[&[h], a].concat()).unwrap();
        call("<init>", "()V", &[]);
        // Más claves de las que caben al principio, desordenadas y de 64 bits.
        for k in (0..25u32).rev() { call("put", "(JLjava/lang/Object;)V", &[k, 1, h + k]); }
        call("remove", "(J)V", &[3, 1]);
        assert_eq!(call("size", "()I", &[]), Outcome::ReturnInt(24));
        assert_eq!(call("get", "(J)Ljava/lang/Object;", &[4, 1]), Outcome::ReturnObject(h + 4));
        assert_eq!(call("get", "(J)Ljava/lang/Object;", &[4, 0]), Outcome::ReturnObject(0));
        assert_eq!(call("get", "(JLjava/lang/Object;)Ljava/lang/Object;", &[3, 1, h]), Outcome::ReturnObject(h));
        assert_eq!(call("keyAt", "(I)J", &[3]), Outcome::ReturnWide(1 << 32 | 4));
        assert_eq!(call("indexOfKey", "(J)I", &[3, 1]), Outcome::ReturnInt(!3));
    }
}
