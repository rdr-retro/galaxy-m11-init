//! `ContentValues` y `SQLiteQueryBuilder` completos (Android 17).
use crate::*;

pub(crate) const VALUES: &str = "Landroid/content/ContentValues;";
pub(crate) const BUILDER: &str = "Landroid/database/sqlite/SQLiteQueryBuilder;";
const DB: &str = "Landroid/database/sqlite/SQLiteDatabase;";
const OBJ: &str = "Ljava/lang/Object;";
const STR: &str = "Ljava/lang/String;";
const MAP: &str = "Ljava/util/LinkedHashMap;";
const FACTORY: &str = "Landroid/database/sqlite/SQLiteDatabase$CursorFactory;";
const RAW_QUERY: &str = "(Landroid/database/sqlite/SQLiteDatabase$CursorFactory;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;";
const UPDATE: &str = "(Ljava/lang/String;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I";
const DELETE: &str = "(Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;)I";

impl Vm {
    pub(crate) fn register_values17(&mut self) {
        let q = "Landroid/database/sqlite/SQLiteDatabase;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;";
        let own: [(&str, Vec<(&str, u32, String)>); 2] = [
            (VALUES, [("isEmpty", "()Z"), ("putAll", "(Landroid/content/ContentValues;)V"), ("put", "(Ljava/lang/String;Ljava/lang/Byte;)V"), ("put", "(Ljava/lang/String;Ljava/lang/Short;)V"),
                ("getAsShort", "(Ljava/lang/String;)Ljava/lang/Short;"), ("getAsByte", "(Ljava/lang/String;)Ljava/lang/Byte;"), ("getAsBoolean", "(Ljava/lang/String;)Ljava/lang/Boolean;"),
                ("getAsDouble", "(Ljava/lang/String;)Ljava/lang/Double;"), ("getAsFloat", "(Ljava/lang/String;)Ljava/lang/Float;"), ("getAsByteArray", "(Ljava/lang/String;)[B"),
                ("equals", "(Ljava/lang/Object;)Z"), ("hashCode", "()I"), ("toString", "()Ljava/lang/String;")].map(|(n, s)| (n, 1, s.to_string())).to_vec()),
            (BUILDER, vec![("<init>", 1, "()V".into()), ("setTables", 1, "(Ljava/lang/String;)V".into()), ("getTables", 1, "()Ljava/lang/String;".into()), ("setDistinct", 1, "(Z)V".into()),
                ("isDistinct", 1, "()Z".into()), ("appendWhere", 1, "(Ljava/lang/CharSequence;)V".into()), ("appendWhereStandalone", 1, "(Ljava/lang/CharSequence;)V".into()),
                ("appendWhereEscapeString", 1, "(Ljava/lang/String;)V".into()), ("setProjectionMap", 1, "(Ljava/util/Map;)V".into()), ("getProjectionMap", 1, "()Ljava/util/Map;".into()),
                ("setCursorFactory", 1, format!("({FACTORY})V")), ("getCursorFactory", 1, format!("(){FACTORY}")), ("setStrict", 1, "(Z)V".into()), ("isStrict", 1, "()Z".into()),
                ("setStrictColumns", 1, "(Z)V".into()), ("isStrictColumns", 1, "()Z".into()), ("setStrictGrammar", 1, "(Z)V".into()), ("isStrictGrammar", 1, "()Z".into()),
                ("buildQueryString", 9, "(ZLjava/lang/String;[Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into()),
                ("query", 1, format!("({q})Landroid/database/Cursor;")), ("query", 1, format!("({q}{STR})Landroid/database/Cursor;")),
                ("query", 1, format!("({q}{STR}Landroid/os/CancellationSignal;)Landroid/database/Cursor;")),
                ("buildQuery", 1, "([Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into()),
                ("insert", 1, format!("({DB}{VALUES})J")), ("update", 1, format!("({DB}{VALUES}{STR}[{STR})I")), ("delete", 1, format!("({DB}{STR}[{STR})I"))]),
        ];
        for (class, methods) in own {
            // El constructor de consultas compartía la tabla de métodos con la
            // base de datos: aquí tiene la suya.
            if class == BUILDER { if let Some(i) = self.classes.get_mut(class) { i.methods.clear(); } }
            let Some(info) = self.classes.get_mut(class) else { continue };
            for (n, flags, s) in methods {
                if info.methods.iter().any(|m| m.name == n && m.signature == s) { continue; }
                info.methods.push(MethodInfo { name: n.into(), access_flags: flags, signature: s, kind: MethodKind::Native(NativeFn::AndroidFrameworkFn) });
            }
        }
    }

    /// El objeto guardado con una clave; si solo se conoce el dato, lo crea.
    fn value_object(&mut self, recv: u32, key: &str) -> Result<u32, VmError> {
        let Some(cell) = self.content_values.get(&recv).and_then(|e| e.iter().find(|(k, _)| k == key)).map(|(_, c)| c.clone()) else { return Ok(0) };
        let kept = self.obj_field(recv, VALUES, &format!("v:{key}"), OBJ);
        if kept != 0 || matches!(cell, CursorCell::Null) { return Ok(kept); }
        Ok(match cell {
            CursorCell::Int(v) => self.box_wide(b'J', v),
            CursorCell::Real(v) => self.box_wide(b'D', v.to_bits() as i64),
            CursorCell::Text(t) => self.alloc_string(&t),
            CursorCell::Blob(b) => {
                let h = self.alloc_array("[B", b.len())?;
                for (i, v) in b.iter().enumerate() { self.array_set_at(h, i, *v as u64)?; }
                h
            }
            CursorCell::Null => 0,
        })
    }

    fn value_put(&mut self, recv: u32, key: String, value: u32) {
        let boolean = self.object_class(value) == Some("Ljava/lang/Boolean;");
        let cell = match self.cell_of(value) {
            // SQLite no tiene booleanos: 1 o 0.
            CursorCell::Null if boolean => CursorCell::Int(i64::from(matches!(self.call_instance(value, "booleanValue", "()Z", &[value]), Ok(Outcome::ReturnInt(1))))),
            c => c,
        };
        self.set_obj_field(recv, VALUES, &format!("v:{key}"), OBJ, value);
        let e = self.content_values.entry(recv).or_default();
        match e.iter_mut().find(|(k, _)| *k == key) { Some(old) => old.1 = cell, None => e.push((key, cell)) }
    }

    pub(crate) fn values17_call(&mut self, declaring: &str, recv: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let mark = self.local_roots.len();
        let r = if declaring == VALUES { self.values_inner(recv, args, sig, name) } else { self.builder_inner(recv, args, name) };
        self.local_roots.truncate(mark);
        r.transpose()
    }

    fn values_inner(&mut self, recv: u32, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let key = || self.string_value(a(1)).unwrap_or("").to_string();
        let keys = |vm: &Vm| -> Vec<String> { vm.content_values.get(&recv).map(|e| e.iter().map(|(k, _)| k.clone()).collect()).unwrap_or_default() };
        Ok(Some(match name {
            "<init>" | "putAll" => {
                if name == "<init>" { self.content_values.insert(recv, vec![]); }
                if sig.starts_with("(Landroid/content/ContentValues;)") {
                    if a(1) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                    for (k, _) in self.content_values.get(&a(1)).cloned().unwrap_or_default() {
                        let v = self.value_object(a(1), &k)?;
                        self.value_put(recv, k, v);
                    }
                }
                Outcome::ReturnVoid
            }
            "put" | "putNull" => { let k = key(); self.value_put(recv, k, if name == "put" { a(2) } else { 0 }); Outcome::ReturnVoid }
            "get" | "getAsString" | "getAsByteArray" => {
                let k = key();
                let v = self.value_object(recv, &k)?;
                Outcome::ReturnObject(match name {
                    "getAsString" if v != 0 && self.string_value(v).is_none() => return self.call_instance(v, "toString", "()Ljava/lang/String;", &[v]).map(Some),
                    "getAsByteArray" if self.object_class(v) != Some("[B") => 0,
                    _ => v,
                })
            }
            _ if name.starts_with("getAs") => {
                let k = key();
                let cell = self.content_values.get(&recv).and_then(|e| e.iter().find(|(x, _)| *x == k)).map(|(_, c)| c.clone());
                let ty = match name { "getAsBoolean" => b'Z', "getAsByte" => b'B', "getAsShort" => b'S', "getAsInteger" => b'I', "getAsFloat" => b'F', "getAsDouble" => b'D', _ => b'J' };
                let text = |t: &str| match ty { b'Z' => Some(f64::from(t.eq_ignore_ascii_case("true") || t == "1")), _ => t.trim().parse().ok() };
                let (int, real) = match cell {
                    Some(CursorCell::Int(v)) => (v, v as f64),
                    Some(CursorCell::Real(v)) => (v as i64, v),
                    Some(CursorCell::Text(t)) => match (t.trim().parse::<i64>(), text(&t)) { (Ok(v), Some(f)) => (v, f), (_, Some(f)) => (f as i64, f), _ => return Ok(Some(Outcome::ReturnObject(0))) },
                    _ => return Ok(Some(Outcome::ReturnObject(0))),
                };
                let raw = match ty { b'Z' => i64::from(int != 0), b'B' => i64::from(int as i8), b'S' => i64::from(int as i16), b'I' => i64::from(int as i32),
                    b'F' => i64::from((real as f32).to_bits()), b'D' => real.to_bits() as i64, _ => int };
                Outcome::ReturnObject(self.box_wide(ty, raw))
            }
            "size" => Outcome::ReturnInt(keys(self).len() as i32),
            "isEmpty" => Outcome::ReturnInt(keys(self).is_empty() as i32),
            "containsKey" => Outcome::ReturnInt(keys(self).contains(&key()) as i32),
            "remove" => {
                let k = key();
                self.set_obj_field(recv, VALUES, &format!("v:{k}"), OBJ, 0);
                self.content_values.entry(recv).or_default().retain(|(x, _)| *x != k);
                Outcome::ReturnVoid
            }
            "clear" => {
                for k in keys(self) { self.set_obj_field(recv, VALUES, &format!("v:{k}"), OBJ, 0); }
                self.content_values.insert(recv, vec![]);
                Outcome::ReturnVoid
            }
            "keySet" | "valueSet" | "toString" | "hashCode" | "equals" => {
                let mine = self.values_map(recv)?;
                match name {
                    "keySet" => return self.call_instance(mine, "keySet", "()Ljava/util/Set;", &[mine]).map(Some),
                    "valueSet" => return self.call_instance(mine, "entrySet", "()Ljava/util/Set;", &[mine]).map(Some),
                    "hashCode" => return self.call_instance(mine, "hashCode", "()I", &[mine]).map(Some),
                    "equals" => {
                        if self.object_class(a(1)) != Some(VALUES) { return Ok(Some(Outcome::ReturnInt(0))); }
                        let other = self.values_map(a(1))?;
                        return self.call_instance(mine, "equals", "(Ljava/lang/Object;)Z", &[mine, other]).map(Some);
                    }
                    _ => {
                        let mut out = Vec::new();
                        for k in keys(self) {
                            let v = self.value_object(recv, &k)?;
                            let t = if v == 0 { "null".into() } else if let Outcome::ReturnObject(s) = self.call_instance(v, "toString", "()Ljava/lang/String;", &[v])? { self.string_value(s).unwrap_or("").to_string() } else { String::new() };
                            out.push(format!("{k}={t}"));
                        }
                        Outcome::ReturnObject(self.alloc_string(&out.join(" ")))
                    }
                }
            }
            _ => return Ok(None),
        }))
    }

    /// Los pares como un mapa de Java.
    fn values_map(&mut self, recv: u32) -> Result<u32, VmError> {
        let m = self.alloc_object(MAP)?;
        self.local_roots.push(m);
        self.call_instance(m, "<init>", "()V", &[m])?;
        for (k, _) in self.content_values.get(&recv).cloned().unwrap_or_default() {
            let v = self.value_object(recv, &k)?;
            self.local_roots.push(v);
            let k = self.alloc_string(&k);
            self.call_instance(m, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[m, k, v])?;
        }
        Ok(m)
    }

    fn opt_text(&self, h: u32) -> Option<String> { self.string_value(h).map(str::to_string) }

    /// Columnas que se piden, pasadas por el mapa de la app.
    fn projection_sql(&mut self, recv: u32, asked: u32) -> Result<Vec<String>, VmError> {
        let map = self.obj_field(recv, BUILDER, "map", "Ljava/util/Map;");
        let want: Vec<String> = if asked == 0 { vec![] } else { self.string_array(asked) };
        if map == 0 { return Ok(want); }
        let known: Vec<(String, String)> = self.any_map_entries(map)?.into_iter().map(|(k, v)| (self.opt_text(k).unwrap_or_default(), self.opt_text(v).unwrap_or_default())).collect();
        // `_count` no se da si no se pide.
        if want.is_empty() { return Ok(known.into_iter().filter(|(k, _)| k != "_count").map(|(_, v)| v).collect()); }
        let strict = self.obj_field(recv, BUILDER, "strict", "Z") != 0;
        want.into_iter().map(|c| match known.iter().find(|(k, _)| *k == c) {
            Some((_, v)) => Ok(v.clone()),
            None if !strict && (c.contains(" AS ") || c.contains(" as ")) => Ok(c),
            None => Err(VmError::IllegalArgument(format!("Invalid column {c}"))),
        }).collect()
    }

    fn builder_inner(&mut self, recv: u32, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if name == "buildQueryString" {
            let cols = if a(2) == 0 { vec![] } else { self.string_array(a(2)) };
            let text: Vec<Option<String>> = (3..8).map(|i| self.opt_text(a(i))).collect();
            let sql = select_sql(a(0) != 0, &self.opt_text(a(1)).unwrap_or_default(), &cols, [&text[0], &text[1], &text[2], &text[3], &text[4]])?;
            return Ok(Some(Outcome::ReturnObject(self.alloc_string(&sql))));
        }
        let flag = |n: &str| match n { "setStrict" | "isStrict" => "strict", "setDistinct" | "isDistinct" => "distinct", "setStrictColumns" | "isStrictColumns" => "columns", _ => "grammar" };
        let filter = |vm: &Vm, own: u32| -> Option<String> {
            let base = vm.opt_text(vm.obj_field(recv, BUILDER, "where", STR)).filter(|s| !s.is_empty());
            let own = vm.opt_text(own).filter(|s| !s.is_empty());
            let parts: Vec<String> = [base, own].into_iter().flatten().map(|p| format!("({p})")).collect();
            (!parts.is_empty()).then(|| parts.join(" AND "))
        };
        Ok(Some(match name {
            "<init>" => Outcome::ReturnVoid,
            "setTables" => { self.set_obj_field(recv, BUILDER, "tables", STR, a(1)); Outcome::ReturnVoid }
            "getTables" => Outcome::ReturnObject(self.obj_field(recv, BUILDER, "tables", STR)),
            "setProjectionMap" => { self.set_obj_field(recv, BUILDER, "map", "Ljava/util/Map;", a(1)); Outcome::ReturnVoid }
            "getProjectionMap" => Outcome::ReturnObject(self.obj_field(recv, BUILDER, "map", "Ljava/util/Map;")),
            "setCursorFactory" => { self.set_obj_field(recv, BUILDER, "factory", FACTORY, a(1)); Outcome::ReturnVoid }
            "getCursorFactory" => Outcome::ReturnObject(self.obj_field(recv, BUILDER, "factory", FACTORY)),
            "setStrict" | "setDistinct" | "setStrictColumns" | "setStrictGrammar" => { self.set_obj_field(recv, BUILDER, flag(name), "Z", a(1)); Outcome::ReturnVoid }
            "isStrict" | "isDistinct" | "isStrictColumns" | "isStrictGrammar" => Outcome::ReturnInt(self.obj_field(recv, BUILDER, flag(name), "Z") as i32),
            "appendWhere" | "appendWhereStandalone" | "appendWhereEscapeString" => {
                let add = match self.call_instance(a(1), "toString", "()Ljava/lang/String;", &[a(1)])? { Outcome::ReturnObject(s) => self.opt_text(s).unwrap_or_default(), _ => String::new() };
                let old = self.opt_text(self.obj_field(recv, BUILDER, "where", STR)).unwrap_or_default();
                let new = match name {
                    "appendWhereEscapeString" => format!("{old}'{}'", add.replace('\'', "''")),
                    "appendWhereStandalone" if !old.is_empty() => format!("{old} AND ({add})"),
                    "appendWhereStandalone" => format!("({add})"),
                    _ => old + &add,
                };
                let h = self.alloc_string(&new);
                self.set_obj_field(recv, BUILDER, "where", STR, h);
                Outcome::ReturnVoid
            }
            "query" | "buildQuery" => {
                let q = name == "query";
                // query lleva delante la base de datos y, tras el filtro, sus valores.
                let (cols, own, rest) = if q { (a(2), a(3), 5) } else { (a(1), a(2), 3) };
                let table = self.opt_text(self.obj_field(recv, BUILDER, "tables", STR));
                let Some(table) = table else { return if q { Ok(Some(Outcome::ReturnObject(0))) } else { Err(VmError::IllegalArgument("tables".into())) } };
                let cols = self.projection_sql(recv, cols)?;
                let filter = filter(self, own);
                let text: Vec<Option<String>> = (rest..rest + 4).map(|i| self.opt_text(a(i))).collect();
                let distinct = self.obj_field(recv, BUILDER, "distinct", "Z") != 0;
                let sql = select_sql(distinct, &table, &cols, [&filter, &text[0], &text[1], &text[2], &text[3]])?;
                let sql = self.alloc_string(&sql);
                if !q { return Ok(Some(Outcome::ReturnObject(sql))); }
                if a(1) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                self.local_roots.push(sql);
                let table = self.alloc_string(&table);
                let factory = self.obj_field(recv, BUILDER, "factory", FACTORY);
                return self.call_instance(a(1), "rawQueryWithFactory", RAW_QUERY, &[a(1), factory, sql, a(4), table]).map(Some);
            }
            "insert" | "update" | "delete" => {
                let table = self.obj_field(recv, BUILDER, "tables", STR);
                if table == 0 || a(1) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                if name == "insert" { return self.call_instance(a(1), "insert", "(Ljava/lang/String;Ljava/lang/String;Landroid/content/ContentValues;)J", &[a(1), table, 0, a(2)]).map(Some); }
                let first = if name == "update" { 3 } else { 2 };
                let w = filter(self, a(first)).map_or(0, |f| self.alloc_string(&f));
                if name == "update" { return self.call_instance(a(1), name, UPDATE, &[a(1), table, a(2), w, a(4)]).map(Some); }
                return self.call_instance(a(1), name, DELETE, &[a(1), table, w, a(3)]).map(Some);
            }
            _ => return Ok(None),
        }))
    }
}

/// `SELECT` con lo que venga: filtro, grupo, condición, orden y límite.
fn select_sql(distinct: bool, tables: &str, columns: &[String], parts: [&Option<String>; 5]) -> Result<String, VmError> {
    let has = |i: usize| parts[i].as_deref().filter(|s| !s.is_empty());
    if has(1).is_none() && has(2).is_some() { return Err(VmError::IllegalArgument("HAVING clauses are only permitted when using a groupBy clause".into())); }
    if let Some(l) = has(4) {
        // Uno o dos números: nada de SQL ajeno por aquí.
        let ok = l.splitn(3, ',').all(|n| n.trim().parse::<u64>().is_ok()) && l.matches(',').count() < 2;
        if !ok { return Err(VmError::IllegalArgument(format!("invalid LIMIT clauses:{l}"))); }
    }
    let cols = if columns.is_empty() { "* ".to_string() } else { columns.join(", ") + " " };
    let mut sql = format!("SELECT {}{cols}FROM {tables}", if distinct { "DISTINCT " } else { "" });
    for (i, word) in [" WHERE ", " GROUP BY ", " HAVING ", " ORDER BY ", " LIMIT "].iter().enumerate() {
        if let Some(p) = has(i) { sql += word; sql += p; }
    }
    Ok(sql)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_consulta_se_monta_como_en_android() {
        let s = |t: &str| Some(t.to_string());
        let sql = select_sql(true, "t", &["a".into(), "b".into()], [&s("(x=?)"), &None, &None, &s("a DESC"), &s("5,10")]).unwrap();
        assert_eq!(sql, "SELECT DISTINCT a, b FROM t WHERE (x=?) ORDER BY a DESC LIMIT 5,10");
        assert!(select_sql(false, "t", &[], [&None, &None, &s("x"), &None, &None]).is_err());
        assert!(select_sql(false, "t", &[], [&None, &None, &None, &None, &s("1; DROP")]).is_err());
    }

    #[test]
    fn los_valores_guardan_su_tipo() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let v = vm.alloc_object(VALUES).unwrap();
        vm.call_instance(v, "<init>", "()V", &[v]).unwrap();
        let k = vm.alloc_string("n");
        let n = vm.box_wide(b'I', 7);
        vm.call_instance(v, "put", "(Ljava/lang/String;Ljava/lang/Integer;)V", &[v, k, n]).unwrap();
        assert_eq!(vm.value_object(v, "n").unwrap(), n);
        let Outcome::ReturnObject(l) = vm.call_instance(v, "getAsLong", "(Ljava/lang/String;)Ljava/lang/Long;", &[v, k]).unwrap() else { panic!() };
        assert!(matches!(vm.cell_of(l), CursorCell::Int(7)));
        let Outcome::ReturnObject(set) = vm.call_instance(v, "valueSet", "()Ljava/util/Set;", &[v]).unwrap() else { panic!() };
        assert!(matches!(vm.call_instance(set, "size", "()I", &[set]), Ok(Outcome::ReturnInt(1))));
    }
}
