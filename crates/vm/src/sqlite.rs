//! android.database.sqlite sobre SQLite de verdad: transacciones
//! anidadas con dueño por hilo, sentencias compiladas, cursores con
//! fábrica y los errores con la clase que espera la app.

use super::*;
use crate::android::{cell_to_sql, sql_to_cell};

const DB: &str = "Landroid/database/sqlite/SQLiteDatabase;";
const HELPER: &str = "Landroid/database/sqlite/SQLiteOpenHelper;";
const PROGRAM: &str = "Landroid/database/sqlite/SQLiteProgram;";
const STATEMENT: &str = "Landroid/database/sqlite/SQLiteStatement;";
const QUERY: &str = "Landroid/database/sqlite/SQLiteQuery;";
const CURSOR: &str = "Landroid/database/sqlite/SQLiteCursor;";
const RAW: &str = "Landroid/database/sqlite/SQLiteRawStatement;";
const DRIVER: &str = "Landroid/database/sqlite/SQLiteDirectCursorDriver;";
const WRAPPER: &str = "Landroid/database/CursorWrapper;";
const ABSTRACT: &str = "Landroid/database/AbstractCursor;";
const SQL_EXC: &str = "Landroid/database/SQLException;";
const STR: &str = "Ljava/lang/String;";

/// Una transacción abierta (las anidadas se apilan).
#[derive(Debug, Default, Clone)]
pub(crate) struct TxFrame {
    successful: bool,
    child_failed: bool,
    listener: u32,
}

impl TxFrame {
    pub(crate) fn root(&self) -> Option<u32> { (self.listener != 0).then_some(self.listener) }
}

/// Sentencia compilada o consulta con sus parámetros.
#[derive(Debug, Clone)]
pub(crate) struct Program {
    db: u32,
    sql: String,
    binds: Vec<CursorCell>,
    /// SQLiteRawStatement en marcha: sus filas y las ya recorridas.
    ran: Option<(Ran, usize)>,
}

impl Program {
    pub(crate) fn root(&self) -> u32 { self.db }
}

#[derive(Debug, Clone)]
struct Ran {
    columns: Vec<String>,
    rows: Vec<Vec<CursorCell>>,
    changes: i64,
    rowid: i64,
}

fn sm(name: &str, sig: &str) -> MethodInfo {
    MethodInfo { access_flags: 0x0009, ..crate::android::nm(name, sig) }
}

fn throw(class: &str, msg: impl Into<String>) -> VmError {
    VmError::Throw(class.into(), msg.into())
}

fn illegal_state(msg: impl Into<String>) -> VmError {
    throw("Ljava/lang/IllegalStateException;", msg)
}

/// throw_sqlite3_exception: clase según el código primario.
fn sqlite_error(e: &rusqlite::Error, sql: &str) -> VmError {
    let (code, msg) = match e {
        rusqlite::Error::SqliteFailure(f, m) => (f.extended_code, m.clone().unwrap_or_else(|| f.to_string())),
        rusqlite::Error::SqlInputError { error, msg, .. } => (error.extended_code, msg.clone()),
        other => (1, other.to_string()),
    };
    let class = match code & 0xff {
        10 => "SQLiteDiskIOException",
        11 | 26 => "SQLiteDatabaseCorruptException",
        19 => "SQLiteConstraintException",
        4 => "SQLiteAbortException",
        101 => "SQLiteDoneException",
        13 => "SQLiteFullException",
        21 => "SQLiteMisuseException",
        3 => "SQLiteAccessPermException",
        5 => "SQLiteDatabaseLockedException",
        6 => "SQLiteTableLockedException",
        8 => "SQLiteReadOnlyDatabaseException",
        14 => "SQLiteCantOpenDatabaseException",
        18 => "SQLiteBlobTooBigException",
        25 => "SQLiteBindOrColumnIndexOutOfRangeException",
        7 => "SQLiteOutOfMemoryException",
        20 => "SQLiteDatatypeMismatchException",
        _ => "SQLiteException",
    };
    let tail = if sql.is_empty() { String::new() } else { format!(", while compiling: {sql}") };
    throw(&format!("Landroid/database/sqlite/{class};"), format!("{msg} (code {code}){tail}"))
}

const CONFLICT: [&str; 6] = ["", " OR ROLLBACK ", " OR ABORT ", " OR FAIL ", " OR IGNORE ", " OR REPLACE "];

impl Vm {
    /// Declara las clases y los métodos que faltan.
    pub(crate) fn register_sqlite(&mut self) {
        let sub = "Landroid/database/sqlite/SQLiteException;";
        for (name, sup) in [
            ("SQLiteException", SQL_EXC),
            ("SQLiteDiskIOException", sub), ("SQLiteDatabaseCorruptException", sub),
            ("SQLiteConstraintException", sub), ("SQLiteAbortException", sub),
            ("SQLiteDoneException", sub), ("SQLiteFullException", sub),
            ("SQLiteMisuseException", sub), ("SQLiteAccessPermException", sub),
            ("SQLiteDatabaseLockedException", sub), ("SQLiteTableLockedException", sub),
            ("SQLiteReadOnlyDatabaseException", sub), ("SQLiteCantOpenDatabaseException", sub),
            ("SQLiteBlobTooBigException", sub), ("SQLiteBindOrColumnIndexOutOfRangeException", sub),
            ("SQLiteOutOfMemoryException", sub), ("SQLiteDatatypeMismatchException", sub),
        ] {
            let desc = format!("Landroid/database/sqlite/{name};");
            self.classes.entry(desc.clone()).or_insert_with(|| crate::android::cls(&desc, Some(sup), vec![], vec![]));
        }
        let closable = "Landroid/database/sqlite/SQLiteClosable;";
        let f = "Landroid/database/sqlite/SQLiteDatabase$CursorFactory;";
        let cur = "Landroid/database/Cursor;";
        let cancel = "Landroid/os/CancellationSignal;";
        let listener = "Landroid/database/sqlite/SQLiteTransactionListener;";
        let cv = "Landroid/content/ContentValues;";
        let q7 = format!("{STR}[{STR}{STR}[{STR}{STR}{STR}{STR}");
        let sets: Vec<(&str, &str, Vec<(&str, String)>)> = vec![
            (closable, "Ljava/lang/Object;", vec![
                ("close", "()V".into()), ("acquireReference", "()V".into()), ("releaseReference", "()V".into()),
            ]),
            (PROGRAM, closable, vec![
                ("bindString", format!("(I{STR})V")), ("bindLong", "(IJ)V".into()), ("bindDouble", "(ID)V".into()),
                ("bindNull", "(I)V".into()), ("bindBlob", "(I[B)V".into()), ("clearBindings", "()V".into()),
                ("bindAllArgsAsStrings", format!("([{STR})V")),
            ]),
            (STATEMENT, PROGRAM, vec![
                ("execute", "()V".into()), ("executeUpdateDelete", "()I".into()), ("executeInsert", "()J".into()),
                ("simpleQueryForLong", "()J".into()), ("simpleQueryForString", format!("(){STR}")),
            ]),
            (QUERY, PROGRAM, vec![]),
            (RAW, "Ljava/lang/Object;", vec![
                ("step", "()Z".into()), ("reset", "()V".into()), ("clearBindings", "()V".into()), ("close", "()V".into()), ("isOpen", "()Z".into()),
                ("bindNull", "(I)V".into()), ("bindLong", "(IJ)V".into()), ("bindInt", "(II)V".into()), ("bindDouble", "(ID)V".into()),
                ("bindText", format!("(I{STR})V")), ("bindBlob", "(I[B)V".into()), ("bindBlob", "(I[BII)V".into()),
                ("getParameterCount", "()I".into()), ("getParameterIndex", format!("({STR})I")), ("getParameterName", format!("(I){STR}")),
                ("getResultColumnCount", "()I".into()), ("getColumnType", "(I)I".into()), ("getColumnName", format!("(I){STR}")),
                ("getColumnLength", "(I)I".into()), ("getColumnBlob", "(I)[B".into()), ("getColumnText", format!("(I){STR}")),
                ("getColumnDouble", "(I)D".into()), ("getColumnInt", "(I)I".into()), ("getColumnLong", "(I)J".into()),
            ]),
            (DRIVER, "Ljava/lang/Object;", vec![]),
            (CURSOR, ABSTRACT, vec![
                ("<init>", format!("(Landroid/database/sqlite/SQLiteCursorDriver;{STR}{QUERY})V")),
                ("<init>", format!("({DB}Landroid/database/sqlite/SQLiteCursorDriver;{STR}{QUERY})V")),
                ("getDatabase", format!("(){DB}")),
            ]),
            (DB, closable, vec![
                ("beginTransactionNonExclusive", "()V".into()), ("beginTransactionReadOnly", "()V".into()),
                ("beginTransactionWithListener", format!("({listener})V")),
                ("beginTransactionWithListenerNonExclusive", format!("({listener})V")),
                ("isDbLockedByCurrentThread", "()Z".into()), ("isDbLockedByOtherThreads", "()Z".into()),
                ("yieldIfContendedSafely", "()Z".into()), ("yieldIfContendedSafely", "(J)Z".into()),
                ("yieldIfContended", "()Z".into()),
                ("insertWithOnConflict", format!("({STR}{STR}{cv}I)J")),
                ("replaceOrThrow", format!("({STR}{STR}{cv})J")),
                ("updateWithOnConflict", format!("({STR}{cv}{STR}[{STR}I)I")),
                ("execPerConnectionSQL", format!("({STR}[Ljava/lang/Object;)V")),
                ("rawQuery", format!("({STR}[{STR}{cancel}){cur}")),
                ("rawQueryWithFactory", format!("({f}{STR}[{STR}{STR}){cur}")),
                ("rawQueryWithFactory", format!("({f}{STR}[{STR}{STR}{cancel}){cur}")),
                ("query", format!("(Z{q7}{STR}{cancel}){cur}")),
                ("queryWithFactory", format!("({f}Z{q7}{STR}){cur}")),
                ("queryWithFactory", format!("({f}Z{q7}{STR}{cancel}){cur}")),
                ("isReadOnly", "()Z".into()), ("needUpgrade", "(I)Z".into()),
                ("isWriteAheadLoggingEnabled", "()Z".into()), ("enableWriteAheadLogging", "()Z".into()),
                ("disableWriteAheadLogging", "()V".into()),
                ("setForeignKeyConstraintsEnabled", "(Z)V".into()), ("getAttachedDbs", "()Ljava/util/List;".into()),
                ("isDatabaseIntegrityOk", "()Z".into()), ("setLocale", "(Ljava/util/Locale;)V".into()),
                ("setMaxSqlCacheSize", "(I)V".into()), ("setLockingEnabled", "(Z)V".into()),
                ("createRawStatement", format!("({STR}){RAW}")), ("getLastInsertRowId", "()J".into()),
                ("getLastChangedRowCount", "()J".into()), ("getTotalChangedRowCount", "()J".into()),
                ("getPageSize", "()J".into()), ("setPageSize", "(J)V".into()),
                ("getMaximumSize", "()J".into()), ("setMaximumSize", "(J)J".into()),
            ]),
            (HELPER, "Ljava/lang/Object;", vec![
                ("close", "()V".into()), ("setIdleConnectionTimeout", "(J)V".into()),
                ("setLookasideConfig", "(II)V".into()), ("onBeforeDelete", format!("({DB})V")),
            ]),
            (ABSTRACT, "Ljava/lang/Object;", vec![
                ("onMove", "(II)Z".into()), ("move", "(I)Z".into()), ("getType", "(I)I".into()),
                ("checkPosition", "()V".into()), ("getExtras", "()Landroid/os/Bundle;".into()),
            ]),
            (cur, "Ljava/lang/Object;", vec![("move", "(I)Z".into()), ("getType", "(I)I".into())]),
            (WRAPPER, "Ljava/lang/Object;", vec![("move", "(I)Z".into()), ("getType", "(I)I".into())]),
        ];
        for (desc, sup, methods) in sets {
            let info = self.classes.entry(desc.to_string()).or_insert_with(|| crate::android::cls(desc, Some(sup), vec![], vec![]));
            info.superclass = Some(sup.to_string());
            for (n, s) in methods {
                if !info.methods.iter().any(|m| m.name == n && m.signature == s) {
                    info.methods.push(crate::android::nm(n, &s));
                }
            }
        }
        let db = self.classes.get_mut(DB).unwrap();
        for (n, s) in [("deleteDatabase", "(Ljava/io/File;)Z"), ("releaseMemory", "()I")] {
            if !db.methods.iter().any(|m| m.name == n && m.signature == s) {
                db.methods.push(sm(n, s));
            }
        }
        if let Some(info) = self.classes.get_mut(ABSTRACT) {
            if !info.instance_fields.iter().any(|x| x.name == "mPos") {
                info.instance_fields.push(crate::android::field("mPos", "I"));
            }
        }
        let mc = "Landroid/database/MatrixCursor;";
        if let Some(info) = self.classes.get_mut(mc) {
            info.superclass = Some(ABSTRACT.to_string());
            info.methods.push(crate::android::nm("<init>", &format!("([{STR}I)V")));
        }
    }

    fn db_lock(&mut self, db: u32) -> Result<u32, VmError> {
        let Some(h) = self.databases.get(&db) else {
            return Err(illegal_state("attempt to re-open an already-closed object: SQLiteDatabase"));
        };
        let lock = h.lock;
        let tid = self.monitor_tid;
        self.monitor_enter_blocking(lock, tid, 1);
        if !self.databases.contains_key(&db) {
            let _ = self.monitors.get_or_create(lock).exit(tid);
            return Err(illegal_state("attempt to re-open an already-closed object: SQLiteDatabase"));
        }
        Ok(lock)
    }

    fn db_unlock(&mut self, lock: u32) {
        let tid = self.monitor_tid;
        let _ = self.monitors.get_or_create(lock).exit(tid);
    }

    /// El hilo actual tiene una transacción abierta en `db`.
    fn db_in_tx(&mut self, db: u32) -> bool {
        let tid = self.monitor_tid;
        match self.databases.get(&db) {
            Some(h) if !h.tx.is_empty() => {
                let lock = h.lock;
                self.monitors.get_or_create(lock).is_owned_by(tid)
            }
            _ => false,
        }
    }

    /// Prepara, enlaza y ejecuta la primera sentencia de `sql`.
    fn db_run(&mut self, db: u32, sql: &str, binds: &[CursorCell]) -> Result<Ran, VmError> {
        let path = self.databases.get(&db).map(|d| d.path.clone());
        let Some(d) = self.databases.get(&db) else {
            return Err(illegal_state("attempt to re-open an already-closed object: SQLiteDatabase"));
        };
        let run = || -> Result<Ran, VmError> {
            let mut stmt = d.conn.prepare(sql).map_err(|e| sqlite_error(&e, sql))?;
            let n = stmt.parameter_count();
            if binds.len() > n {
                return Err(throw("Ljava/lang/IllegalArgumentException;", format!(
                    "Cannot bind argument at index {} because the index is out of range.  The statement has {n} parameters.", binds.len())));
            }
            for (i, b) in binds.iter().enumerate() {
                stmt.raw_bind_parameter(i + 1, cell_to_sql(b)).map_err(|e| sqlite_error(&e, sql))?;
            }
            let columns: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
            let mut rows = Vec::new();
            let mut q = stmt.raw_query();
            while let Some(row) = q.next().map_err(|e| sqlite_error(&e, ""))? {
                let mut cells = Vec::with_capacity(columns.len());
                for i in 0..columns.len() {
                    // Texto con bytes inválidos: se conserva como puede.
                    cells.push(match row.get_ref(i).map_err(|e| sqlite_error(&e, ""))? {
                        rusqlite::types::ValueRef::Text(t) => CursorCell::Text(String::from_utf8_lossy(t).into_owned()),
                        v => sql_to_cell(v.into()),
                    });
                }
                rows.push(cells);
            }
            drop(q);
            Ok(Ran { columns, rows, changes: d.conn.changes() as i64, rowid: d.conn.last_insert_rowid() })
        };
        let r = run();
        if let Err(e) = &r {
            let line = format!("SQLite {}: {e:?}", path.unwrap_or_default());
            self.log_framework(line);
        }
        r
    }

    /// Lectura: no espera a la transacción de otro hilo.
    pub(crate) fn sql_query(&mut self, db: u32, sql: &str, binds: &[CursorCell]) -> Result<u32, VmError> {
        let r = self.db_run(db, sql, binds)?;
        self.make_cursor(r.columns, r.rows)
    }

    /// Escritura en exclusiva; devuelve las filas cambiadas.
    pub(crate) fn sql_exec(&mut self, db: u32, sql: &str, binds: &[CursorCell]) -> Result<i64, VmError> {
        Ok(self.db_write(db, sql, binds)?.changes)
    }

    fn db_write(&mut self, db: u32, sql: &str, binds: &[CursorCell]) -> Result<Ran, VmError> {
        // BEGIN/COMMIT/ROLLBACK escritos a mano usan la misma pila.
        let head: String = sql.trim_start().chars().take(3).collect::<String>().to_ascii_uppercase();
        let empty = Ran { columns: vec![], rows: vec![], changes: 0, rowid: 0 };
        match head.as_str() {
            "BEG" => { self.db_begin(db, "BEGIN EXCLUSIVE", 0)?; return Ok(empty); }
            "COM" | "END" => {
                self.db_mark_successful(db)?;
                self.db_end(db)?;
                return Ok(empty);
            }
            "ROL" if !sql.to_ascii_uppercase().contains(" TO ") => { self.db_end(db)?; return Ok(empty); }
            _ => {}
        }
        let lock = self.db_lock(db)?;
        let r = self.db_run(db, sql, binds);
        self.db_unlock(lock);
        r
    }

    pub(crate) fn db_begin(&mut self, db: u32, begin: &str, listener: u32) -> Result<(), VmError> {
        let lock = self.db_lock(db)?;
        let first = self.databases.get(&db).is_some_and(|d| d.tx.is_empty());
        if first {
            if let Some(Err(e)) = self.databases.get(&db).map(|d| d.conn.execute_batch(begin)) {
                self.db_unlock(lock);
                return Err(sqlite_error(&e, begin));
            }
        }
        if let Some(d) = self.databases.get_mut(&db) {
            d.tx.push(TxFrame { listener, ..Default::default() });
        }
        if listener != 0 {
            if let Err(e) = self.call_instance(listener, "onBegin", "()V", &[listener]) {
                let _ = self.db_end(db);
                return Err(e);
            }
        }
        Ok(())
    }

    fn no_tx() -> VmError {
        illegal_state("Cannot perform this operation because there is no current transaction.")
    }

    pub(crate) fn db_mark_successful(&mut self, db: u32) -> Result<(), VmError> {
        if !self.db_in_tx(db) {
            return Err(Self::no_tx());
        }
        let top = self.databases.get_mut(&db).and_then(|d| d.tx.last_mut()).unwrap();
        if top.successful {
            return Err(illegal_state("Cannot perform this operation because the transaction has already been marked successful.  The only thing you can do now is call endTransaction()."));
        }
        top.successful = true;
        Ok(())
    }

    pub(crate) fn db_end(&mut self, db: u32) -> Result<(), VmError> {
        if !self.db_in_tx(db) {
            return Err(Self::no_tx());
        }
        let top = self.databases.get(&db).and_then(|d| d.tx.last().cloned()).unwrap();
        let mut ok = top.successful && !top.child_failed;
        let mut error = None;
        if top.listener != 0 {
            let hook = if ok { "onCommit" } else { "onRollback" };
            if let Err(e) = self.call_instance(top.listener, hook, "()V", &[top.listener]) {
                error = Some(e);
                ok = false;
            }
        }
        let d = self.databases.get_mut(&db).ok_or_else(Self::no_tx)?;
        d.tx.pop();
        let lock = d.lock;
        if let Some(parent) = d.tx.last_mut() {
            parent.child_failed |= !ok;
        } else if ok {
            if let Err(e) = d.conn.execute_batch("COMMIT") {
                let _ = d.conn.execute_batch("ROLLBACK");
                error = Some(sqlite_error(&e, "COMMIT"));
            }
        } else if !d.conn.is_autocommit() {
            // Un ON CONFLICT ROLLBACK puede haberla cerrado ya.
            let _ = d.conn.execute_batch("ROLLBACK");
        }
        self.db_unlock(lock);
        error.map_or(Ok(()), Err)
    }

    /// Cierra una referencia; la última cierra la base.
    pub(crate) fn db_close(&mut self, db: u32) {
        let last = match self.databases.get_mut(&db) {
            Some(d) => { d.opens = d.opens.saturating_sub(1); d.opens == 0 }
            None => return,
        };
        if last {
            self.databases.remove(&db);
        }
    }

    fn opt_str(&self, h: u32) -> Option<String> {
        self.string_value(h).map(str::to_string)
    }

    fn str_binds(&self, arr: u32) -> Vec<CursorCell> {
        let len = self.array_len(arr).unwrap_or(0);
        (0..len).map(|i| self.cell_of(self.array_get_at(arr, i).unwrap_or(0) as u32)).collect()
    }

    fn obj_or_null(&mut self, cell: Option<CursorCell>) -> u32 {
        match cell {
            Some(CursorCell::Text(t)) => self.alloc_string(&t),
            Some(CursorCell::Int(n)) => self.alloc_string(&n.to_string()),
            Some(CursorCell::Real(f)) => self.alloc_string(&f.to_string()),
            _ => 0,
        }
    }

    /// rawQueryWithFactory: la fábrica de la app crea el cursor.
    fn db_query_factory(&mut self, db: u32, factory: u32, sql: &str, binds: Vec<CursorCell>, table: u32) -> Result<Outcome, VmError> {
        if factory == 0 {
            let r = self.db_run(db, sql, &binds)?;
            let h = self.alloc_object(CURSOR)?;
            self.cursors.insert(h, CursorData { columns: r.columns, rows: r.rows, pos: -1 });
            return Ok(Outcome::ReturnObject(h));
        }
        let driver = self.alloc_object(DRIVER)?;
        let query = self.alloc_object(QUERY)?;
        self.sql_programs.insert(query, Program { db, sql: sql.to_string(), binds, ran: None });
        self.call_instance(factory, "newCursor",
            &format!("({DB}Landroid/database/sqlite/SQLiteCursorDriver;{STR}{QUERY})Landroid/database/Cursor;"),
            &[factory, db, driver, table, query])
    }

    fn db_insert(&mut self, db: u32, table: u32, hack: u32, values: u32, conflict: usize) -> Result<Outcome, VmError> {
        let table = self.opt_str(table).unwrap_or_default();
        let entries = self.content_values.get(&values).cloned().unwrap_or_default();
        let verb = CONFLICT.get(conflict).copied().unwrap_or("");
        let sql = if entries.is_empty() {
            let hack = self.opt_str(hack).unwrap_or_else(|| "null".into());
            format!("INSERT{verb} INTO {table}({hack}) VALUES (NULL)")
        } else {
            let cols: Vec<&str> = entries.iter().map(|(k, _)| k.as_str()).collect();
            format!("INSERT{verb} INTO {table}({}) VALUES ({})", cols.join(","), vec!["?"; cols.len()].join(","))
        };
        let binds: Vec<CursorCell> = entries.into_iter().map(|(_, c)| c).collect();
        let r = self.db_write(db, &sql, &binds)?;
        Ok(Outcome::ReturnWide(if r.changes > 0 { r.rowid } else { -1 }))
    }

    fn sqlite_path_of(&mut self, h: u32) -> Result<String, VmError> {
        if let Some(s) = self.opt_str(h) {
            return Ok(s);
        }
        match self.call_instance(h, "getPath", "()Ljava/lang/String;", &[h])? {
            Outcome::ReturnObject(p) => Ok(self.opt_str(p).unwrap_or_default()),
            _ => Ok(String::new()),
        }
    }

    pub(crate) fn sqlite_call(&mut self, recv: u32, args: &[u32], sig: &str, name: &str, declaring: &str) -> Option<Result<Outcome, VmError>> {
        if declaring == DB && name == "deleteDatabase" {
            return Some(self.sqlite_path_of(recv).map(|p| {
                let host = self.host_path_for(&p);
                let mut any = false;
                for suffix in ["", "-journal", "-shm", "-wal"] {
                    let mut f = host.clone().into_os_string();
                    f.push(suffix);
                    any |= std::fs::remove_file(f).is_ok();
                }
                Outcome::ReturnInt(any as i32)
            }));
        }
        if declaring == DB && name == "releaseMemory" {
            return Some(Ok(Outcome::ReturnInt(0)));
        }
        if recv == 0 {
            return None;
        }
        if self.databases.contains_key(&recv) {
            return self.sqlite_db_call(recv, args, sig, name);
        }
        let class = self.object_class(recv).unwrap_or("").to_string();
        match class.as_str() {
            DB => return Some(match name {
                "isOpen" | "inTransaction" | "isDbLockedByCurrentThread" => Ok(Outcome::ReturnInt(0)),
                "close" | "releaseReference" => Ok(Outcome::ReturnVoid),
                "<init>" | "toString" | "hashCode" | "equals" => return None,
                _ => Err(illegal_state("attempt to re-open an already-closed object: SQLiteDatabase")),
            }),
            STATEMENT | QUERY => return self.sqlite_program_call(recv, args, name),
            RAW => return Some(self.raw_statement_call(recv, args, sig, name)),
            _ => {}
        }
        if name == "close" && self.class_is(&class, HELPER) {
            let db = self.obj_field(recv, HELPER, "mDatabase", DB);
            if db != 0 {
                self.db_close(db);
                self.set_obj_field(recv, HELPER, "mDatabase", DB, 0);
            }
            return Some(Ok(Outcome::ReturnVoid));
        }
        if name == "<init>" && sig.ends_with(&format!("{QUERY})V")) && self.class_is(&class, CURSOR) {
            let query = args.last().copied().unwrap_or(0);
            let Some(p) = self.sql_programs.get(&query).cloned() else {
                return Some(Err(throw("Ljava/lang/IllegalArgumentException;", "query object cannot be null")));
            };
            return Some(self.db_run(p.db, &p.sql, &p.binds).map(|r| {
                self.cursors.insert(recv, CursorData { columns: r.columns, rows: r.rows, pos: -1 });
                Outcome::ReturnVoid
            }));
        }
        self.sqlite_cursor_call(recv, &class, args, sig, name)
    }

    /// SQLiteRawStatement (Android 15): la sentencia sin cursor, fila a fila.
    fn raw_statement_call(&mut self, recv: u32, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let range = |i: usize| throw("Landroid/database/sqlite/SQLiteBindOrColumnIndexOutOfRangeException;", format!("column index out of range: {i} (code 25)"));
        match name {
            "isOpen" => return Ok(Outcome::ReturnInt(self.sql_programs.contains_key(&recv) as i32)),
            "close" => { self.sql_programs.remove(&recv); return Ok(Outcome::ReturnVoid); }
            _ => {}
        }
        let Some(p) = self.sql_programs.get_mut(&recv) else { return Err(illegal_state("statement is closed")) };
        match name {
            "reset" => { p.ran = None; Ok(Outcome::ReturnVoid) }
            "bindInt" => { let n = a(2) as i32 as i64; self.sqlite_program_call(recv, &[recv, a(1), n as u32, (n >> 32) as u32], "bindLong").unwrap_or(Ok(Outcome::ReturnVoid)) }
            "bindText" | "bindBlob" if a(2) == 0 => self.sqlite_program_call(recv, args, "bindNull").unwrap_or(Ok(Outcome::ReturnVoid)),
            "bindBlob" if sig == "(I[BII)V" => {
                let all = self.read_byte_array(a(2));
                let Some(part) = all.get(a(3) as usize..(a(3) as usize).saturating_add(a(4) as usize)) else {
                    return Err(throw("Ljava/lang/ArrayIndexOutOfBoundsException;", format!("offset={} length={}", a(3), a(4))));
                };
                let part = self.alloc_byte_array(part);
                self.sqlite_program_call(recv, &[recv, a(1), part], name).unwrap_or(Ok(Outcome::ReturnVoid))
            }
            _ if name.starts_with("bind") || name == "clearBindings" => self.sqlite_program_call(recv, args, name).unwrap_or(Ok(Outcome::ReturnVoid)),
            "step" => {
                if p.ran.is_none() {
                    let q = p.clone();
                    let reads = q.sql.trim_start().get(..6).is_some_and(|h| h.eq_ignore_ascii_case("select"));
                    let r = if reads { self.db_run(q.db, &q.sql, &q.binds)? } else { self.db_write(q.db, &q.sql, &q.binds)? };
                    if let Some(p) = self.sql_programs.get_mut(&recv) { p.ran = Some((r, 0)); }
                }
                let Some((r, at)) = self.sql_programs.get_mut(&recv).and_then(|p| p.ran.as_mut()) else { return Ok(Outcome::ReturnInt(0)) };
                *at += 1;
                let row = *at <= r.rows.len();
                // Tras la última fila, otro paso la empieza de nuevo.
                if !row { if let Some(p) = self.sql_programs.get_mut(&recv) { p.ran = None; } }
                Ok(Outcome::ReturnInt(row as i32))
            }
            "getParameterCount" | "getParameterIndex" | "getParameterName" | "getResultColumnCount" | "getColumnName" => {
                let (db, sql) = (p.db, p.sql.clone());
                let text = self.opt_str(a(1)).unwrap_or_default();
                let Some(d) = self.databases.get(&db) else { return Err(illegal_state("database is closed")) };
                let st = d.conn.prepare(&sql).map_err(|e| sqlite_error(&e, &sql))?;
                let i = a(1) as usize;
                let s = match name {
                    "getParameterCount" => return Ok(Outcome::ReturnInt(st.parameter_count() as i32)),
                    "getResultColumnCount" => return Ok(Outcome::ReturnInt(st.column_count() as i32)),
                    "getParameterIndex" => return Ok(Outcome::ReturnInt(st.parameter_index(&text).ok().flatten().unwrap_or(0) as i32)),
                    "getParameterName" => st.parameter_name(i).map(str::to_string),
                    _ => Some(st.column_name(i).map_err(|_| range(i))?.to_string()),
                };
                drop(st);
                Ok(Outcome::ReturnObject(s.map_or(0, |s| self.alloc_string(&s))))
            }
            _ if name.starts_with("getColumn") => {
                let row = p.ran.as_ref().and_then(|(r, at)| r.rows.get(at.checked_sub(1)?));
                let Some(row) = row else { return Err(throw("Landroid/database/sqlite/SQLiteMisuseException;", "no row (code 21)")) };
                let cell = row.get(a(1) as usize).cloned().ok_or_else(|| range(a(1) as usize))?;
                let text = match &cell {
                    CursorCell::Null => None,
                    CursorCell::Int(n) => Some(n.to_string()),
                    CursorCell::Real(f) => Some(f.to_string()),
                    CursorCell::Text(t) => Some(t.clone()),
                    CursorCell::Blob(b) => Some(String::from_utf8_lossy(b).into_owned()),
                };
                let bytes = match &cell { CursorCell::Blob(b) => Some(b.clone()), _ => text.clone().map(String::into_bytes) };
                Ok(match name {
                    "getColumnType" => Outcome::ReturnInt(match cell { CursorCell::Int(_) => 1, CursorCell::Real(_) => 2, CursorCell::Text(_) => 3, CursorCell::Blob(_) => 4, CursorCell::Null => 5 }),
                    "getColumnLong" => Outcome::ReturnWide(cell_long(&cell)),
                    "getColumnInt" => Outcome::ReturnInt(cell_long(&cell) as i32),
                    "getColumnDouble" => Outcome::ReturnWide(match cell {
                        CursorCell::Real(f) => f,
                        CursorCell::Text(t) => t.trim().parse().unwrap_or(0.0),
                        c => cell_long(&c) as f64,
                    }.to_bits() as i64),
                    "getColumnLength" => Outcome::ReturnInt(bytes.map_or(0, |b| b.len()) as i32),
                    "getColumnBlob" => Outcome::ReturnObject(match bytes { Some(b) => self.alloc_byte_array(&b), None => 0 }),
                    _ => Outcome::ReturnObject(match text { Some(t) => self.alloc_string(&t), None => 0 }),
                })
            }
            _ => Ok(Outcome::ReturnVoid),
        }
    }

    fn sqlite_program_call(&mut self, recv: u32, args: &[u32], name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        if name.starts_with("bind") && name != "bindAllArgsAsStrings" {
            let cell = match name {
                "bindNull" => CursorCell::Null,
                "bindLong" => CursorCell::Int(wide_arg(args, 2)),
                "bindDouble" => CursorCell::Real(f64::from_bits(wide_arg(args, 2) as u64)),
                _ if a(2) == 0 => return Some(Err(throw("Ljava/lang/IllegalArgumentException;", format!("the bind value at index {} is null", a(1))))),
                _ => self.cell_of(a(2)),
            };
            let idx = a(1) as usize;
            let p = self.sql_programs.get_mut(&recv)?;
            if idx == 0 || idx > 32766 {
                return Some(Err(throw("Ljava/lang/IllegalArgumentException;", format!("Cannot bind argument at index {idx} because the index is out of range."))));
            }
            if p.binds.len() < idx {
                p.binds.resize(idx, CursorCell::Null);
            }
            p.binds[idx - 1] = cell;
            return Some(Ok(Outcome::ReturnVoid));
        }
        match name {
            "clearBindings" => self.sql_programs.get_mut(&recv)?.binds.clear(),
            "bindAllArgsAsStrings" => {
                let b = self.str_binds(a(1));
                self.sql_programs.get_mut(&recv)?.binds = b;
            }
            "close" | "releaseReference" => { self.sql_programs.remove(&recv); }
            "acquireReference" => {}
            "execute" | "executeUpdateDelete" | "executeInsert" | "simpleQueryForLong" | "simpleQueryForString" => {
                let Some(p) = self.sql_programs.get(&recv).cloned() else {
                    return Some(Err(illegal_state("attempt to re-open an already-closed object: SQLiteProgram")));
                };
                if name.starts_with("simple") {
                    let r = match self.db_run(p.db, &p.sql, &p.binds) { Ok(r) => r, Err(e) => return Some(Err(e)) };
                    let Some(cell) = r.rows.into_iter().next().and_then(|r| r.into_iter().next()) else {
                        return Some(Err(throw("Landroid/database/sqlite/SQLiteDoneException;", "not an error (code 101)")));
                    };
                    return Some(Ok(if name == "simpleQueryForLong" {
                        Outcome::ReturnWide(cell_long(&cell))
                    } else {
                        Outcome::ReturnObject(self.obj_or_null(Some(cell)))
                    }));
                }
                return Some(self.db_write(p.db, &p.sql, &p.binds).map(|r| match name {
                    "execute" => Outcome::ReturnVoid,
                    "executeInsert" => Outcome::ReturnWide(if r.changes > 0 { r.rowid } else { -1 }),
                    _ => Outcome::ReturnInt(r.changes as i32),
                }));
            }
            _ => return None,
        }
        Some(Ok(Outcome::ReturnVoid))
    }

    fn sqlite_db_call(&mut self, db: u32, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let void = |r: Result<(), VmError>| Some(r.map(|_| Outcome::ReturnVoid));
        let pragma = |vm: &mut Vm, p: &str| vm.db_run(db, p, &[]).map(|r| r.rows.first().and_then(|r| r.first()).map(cell_long).unwrap_or(0));
        let r = match name {
            "execSQL" | "execPerConnectionSQL" => {
                let sql = self.opt_str(a(1)).unwrap_or_default();
                let binds = self.str_binds(a(2));
                self.db_write(db, &sql, &binds).map(|_| Outcome::ReturnVoid)
            }
            "beginTransaction" => return void(self.db_begin(db, "BEGIN EXCLUSIVE", 0)),
            "beginTransactionNonExclusive" => return void(self.db_begin(db, "BEGIN IMMEDIATE", 0)),
            "beginTransactionReadOnly" => return void(self.db_begin(db, "BEGIN DEFERRED", 0)),
            "beginTransactionWithListener" => return void(self.db_begin(db, "BEGIN EXCLUSIVE", a(1))),
            "beginTransactionWithListenerNonExclusive" => return void(self.db_begin(db, "BEGIN IMMEDIATE", a(1))),
            "setTransactionSuccessful" => return void(self.db_mark_successful(db)),
            "endTransaction" => return void(self.db_end(db)),
            "inTransaction" | "isDbLockedByCurrentThread" => Ok(Outcome::ReturnInt(self.db_in_tx(db) as i32)),
            "yieldIfContendedSafely" | "yieldIfContended" | "isDbLockedByOtherThreads" => Ok(Outcome::ReturnInt(0)),
            "isOpen" => Ok(Outcome::ReturnInt(1)),
            "isReadOnly" => Ok(Outcome::ReturnInt(self.databases[&db].read_only as i32)),
            "close" | "releaseReference" => { self.db_close(db); Ok(Outcome::ReturnVoid) }
            "acquireReference" => {
                if let Some(d) = self.databases.get_mut(&db) { d.opens += 1; }
                Ok(Outcome::ReturnVoid)
            }
            "getPath" => {
                let p = self.databases[&db].path.clone();
                let android = self.data_android_path(&p).unwrap_or(p);
                Ok(Outcome::ReturnObject(self.alloc_string(&android)))
            }
            "getVersion" => pragma(self, "PRAGMA user_version").map(|v| Outcome::ReturnInt(v as i32)),
            "needUpgrade" => pragma(self, "PRAGMA user_version").map(|v| Outcome::ReturnInt((a(1) as i32 > v as i32) as i32)),
            "setVersion" => self.db_write(db, &format!("PRAGMA user_version = {}", a(1) as i32), &[]).map(|_| Outcome::ReturnVoid),
            "getPageSize" => pragma(self, "PRAGMA page_size").map(Outcome::ReturnWide),
            "getMaximumSize" => pragma(self, "PRAGMA max_page_count")
                .and_then(|n| pragma(self, "PRAGMA page_size").map(|s| Outcome::ReturnWide(n * s))),
            "setForeignKeyConstraintsEnabled" => {
                if self.db_in_tx(db) {
                    return Some(Err(illegal_state("Foreign Key Constraints cannot be changed while in a transaction")));
                }
                self.db_write(db, &format!("PRAGMA foreign_keys = {}", a(1)), &[]).map(|_| Outcome::ReturnVoid)
            }
            "enableWriteAheadLogging" => {
                let memory = self.databases[&db].path == ":memory:";
                if memory { return Some(Ok(Outcome::ReturnInt(0))); }
                self.db_write(db, "PRAGMA journal_mode = WAL", &[]).map(|_| {
                    if let Some(d) = self.databases.get_mut(&db) { d.wal = true; }
                    Outcome::ReturnInt(1)
                })
            }
            "disableWriteAheadLogging" => self.db_write(db, "PRAGMA journal_mode = TRUNCATE", &[]).map(|_| {
                if let Some(d) = self.databases.get_mut(&db) { d.wal = false; }
                Outcome::ReturnVoid
            }),
            "getLastInsertRowId" => Ok(Outcome::ReturnWide(self.databases[&db].conn.last_insert_rowid())),
            "getLastChangedRowCount" => Ok(Outcome::ReturnWide(self.databases[&db].conn.changes() as i64)),
            "getTotalChangedRowCount" => pragma(self, "SELECT total_changes()").map(Outcome::ReturnWide),
            "isWriteAheadLoggingEnabled" => Ok(Outcome::ReturnInt(self.databases[&db].wal as i32)),
            "isDatabaseIntegrityOk" => self.db_run(db, "PRAGMA quick_check(1)", &[]).map(|r| {
                let ok = matches!(r.rows.first().and_then(|r| r.first()), Some(CursorCell::Text(t)) if t.eq_ignore_ascii_case("ok"));
                Outcome::ReturnInt(ok as i32)
            }),
            "getAttachedDbs" => (|| {
                let rows = self.db_run(db, "PRAGMA database_list", &[])?.rows;
                let list = self.alloc_object("Ljava/util/ArrayList;")?;
                self.call_instance(list, "<init>", "()V", &[list])?;
                for r in rows {
                    let first = self.obj_or_null(r.get(1).cloned());
                    let second = self.obj_or_null(r.get(2).cloned());
                    if let Outcome::ReturnObject(p) = self.native_pair_fn(&[first, second], "create", 0)? {
                        self.call_instance(list, "add", "(Ljava/lang/Object;)Z", &[list, p])?;
                    }
                }
                Ok(Outcome::ReturnObject(list))
            })(),
            "setLocale" | "setMaxSqlCacheSize" | "setLockingEnabled" | "setPageSize" => Ok(Outcome::ReturnVoid),
            "compileStatement" | "createRawStatement" => {
                let sql = self.opt_str(a(1)).unwrap_or_default();
                // Se prepara ya para que el error salga aquí.
                let checked = self.databases[&db].conn.prepare(&sql).map(|_| ()).map_err(|e| sqlite_error(&e, &sql));
                if let Err(e) = checked { return Some(Err(e)); }
                self.alloc_object(if name == "createRawStatement" { RAW } else { STATEMENT }).map(|h| {
                    self.sql_programs.insert(h, Program { db, sql, binds: vec![], ran: None });
                    Outcome::ReturnObject(h)
                })
            }
            "rawQuery" => {
                let sql = self.opt_str(a(1)).unwrap_or_default();
                let binds = self.str_binds(a(2));
                self.db_query_factory(db, 0, &sql, binds, 0)
            }
            "rawQueryWithFactory" => {
                let sql = self.opt_str(a(2)).unwrap_or_default();
                let binds = self.str_binds(a(3));
                self.db_query_factory(db, a(1), &sql, binds, a(4))
            }
            "query" | "queryWithFactory" => {
                let factory = if name == "query" { 0 } else { a(1) };
                let mut i = if name == "query" { 1 } else { 2 };
                let mut sql = String::from("SELECT ");
                if name == "queryWithFactory" || sig.starts_with("(Z") {
                    if a(i) != 0 { sql.push_str("DISTINCT "); }
                    i += 1;
                }
                let table = a(i);
                let columns: Vec<String> = self.string_array(a(i + 1)).into_iter().filter(|c| !c.is_empty()).collect();
                let part = |vm: &Vm, k: usize| vm.opt_str(a(i + k)).filter(|s| !s.is_empty());
                sql.push_str(&if columns.is_empty() { "*".to_string() } else { columns.join(", ") });
                sql.push_str(&format!(" FROM {}", self.opt_str(table).unwrap_or_default()));
                let (group, having) = (part(self, 4), part(self, 5));
                if group.is_none() && having.is_some() {
                    return Some(Err(throw("Ljava/lang/IllegalArgumentException;", "HAVING clauses are only permitted when using a groupBy clause")));
                }
                let limit = if sig.matches("Ljava/lang/String;").count() >= 8 { part(self, 7) } else { None };
                for (kw, v) in [(" WHERE ", part(self, 2)), (" GROUP BY ", group), (" HAVING ", having), (" ORDER BY ", part(self, 6)), (" LIMIT ", limit)] {
                    if let Some(v) = v { sql.push_str(kw); sql.push_str(&v); }
                }
                let binds = self.str_binds(a(i + 3));
                self.db_query_factory(db, factory, &sql, binds, table)
            }
            "insert" | "replace" => {
                let conflict = if name == "replace" { 5 } else { 0 };
                match self.db_insert(db, a(1), a(2), a(3), conflict) {
                    // insert() y replace() se tragan el error y dan -1.
                    Err(VmError::Throw(c, m)) if c.contains("/sqlite/SQLite") => {
                        self.log_framework(format!("Error inserting: {c} {m}"));
                        Ok(Outcome::ReturnWide(-1))
                    }
                    other => other,
                }
            }
            "insertOrThrow" => self.db_insert(db, a(1), a(2), a(3), 0),
            "replaceOrThrow" => self.db_insert(db, a(1), a(2), a(3), 5),
            "insertWithOnConflict" => self.db_insert(db, a(1), a(2), a(3), a(4) as usize),
            "update" | "updateWithOnConflict" => {
                let entries = self.content_values.get(&a(2)).cloned().unwrap_or_default();
                if entries.is_empty() {
                    return Some(Err(throw("Ljava/lang/IllegalArgumentException;", "Empty values")));
                }
                let verb = CONFLICT.get(if name == "update" { 0 } else { a(5) as usize }).copied().unwrap_or("");
                let sets: Vec<String> = entries.iter().map(|(k, _)| format!("{k}=?")).collect();
                let mut sql = format!("UPDATE {verb}{} SET {}", self.opt_str(a(1)).unwrap_or_default(), sets.join(","));
                if let Some(w) = self.opt_str(a(3)).filter(|s| !s.is_empty()) { sql.push_str(&format!(" WHERE {w}")); }
                let mut binds: Vec<CursorCell> = entries.into_iter().map(|(_, c)| c).collect();
                binds.extend(self.str_binds(a(4)));
                self.db_write(db, &sql, &binds).map(|r| Outcome::ReturnInt(r.changes as i32))
            }
            "delete" => {
                let mut sql = format!("DELETE FROM {}", self.opt_str(a(1)).unwrap_or_default());
                if let Some(w) = self.opt_str(a(2)).filter(|s| !s.is_empty()) { sql.push_str(&format!(" WHERE {w}")); }
                let binds = self.str_binds(a(3));
                self.db_write(db, &sql, &binds).map(|r| Outcome::ReturnInt(r.changes as i32))
            }
            _ => return None,
        };
        Some(r)
    }

    /// Lo que faltaba de los cursores: envoltorios que delegan, cursores
    /// escritos por la app sobre AbstractCursor, getType y cierre.
    fn sqlite_cursor_call(&mut self, recv: u32, class: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let modern = self.api_profile == crate::profile::ApiProfile::Android17;
        if modern && name != "<init>" && name != "getWrappedCursor" && self.class_is(class, WRAPPER) {
            let inner = self.obj_field(recv, class, "mCursor", "Landroid/database/Cursor;");
            if inner == 0 || matches!(name, "toString" | "hashCode" | "equals" | "getClass") {
                return None;
            }
            let mut v = args.to_vec();
            v[0] = inner;
            return Some(self.call_instance(inner, name, sig, &v));
        }
        if let Some(c) = self.cursors.get(&recv) {
            let at = |c: &CursorData, i: u32| usize::try_from(c.pos).ok().and_then(|p| c.rows.get(p)).and_then(|r| r.get(i as usize)).cloned();
            let arg = args.get(1).copied().unwrap_or(0);
            return Some(Ok(match (name, sig) {
                ("getType", "(I)I") => Outcome::ReturnInt(match at(c, arg) {
                    Some(CursorCell::Int(_)) => 1,
                    Some(CursorCell::Real(_)) => 2,
                    Some(CursorCell::Text(_)) => 3,
                    Some(CursorCell::Blob(_)) => 4,
                    _ => 0,
                }),
                ("move", "(I)Z") => {
                    let (pos, n) = (c.pos + arg as i32, c.rows.len() as i32);
                    self.cursors.get_mut(&recv).unwrap().pos = pos.clamp(-1, n);
                    Outcome::ReturnInt((pos >= 0 && pos < n) as i32)
                }
                ("moveToFirst" | "moveToNext" | "moveToPosition" | "moveToPrevious" | "moveToLast", _) => {
                    // La posición nunca sale de [-1, count].
                    let n = c.rows.len() as i32;
                    let to = match name {
                        "moveToFirst" => 0,
                        "moveToLast" => n - 1,
                        "moveToNext" => c.pos + 1,
                        "moveToPrevious" => c.pos - 1,
                        _ => arg as i32,
                    };
                    self.cursors.get_mut(&recv).unwrap().pos = to.clamp(-1, n);
                    Outcome::ReturnInt((to >= 0 && to < n) as i32)
                }
                ("getInt" | "getLong" | "getShort", _) => {
                    let v = at(c, arg).map(|c| cell_long(&c)).unwrap_or(0);
                    if name == "getLong" { Outcome::ReturnWide(v) } else if name == "getInt" { Outcome::ReturnInt(v as i32) } else { Outcome::ReturnInt(v as i16 as i32) }
                }
                ("getBlob", "(I)[B") => match at(c, arg) {
                    // El texto se lee como blob con su cero final.
                    Some(CursorCell::Text(t)) => {
                        let mut b = t.into_bytes();
                        b.push(0);
                        match self.alloc_array("[B", b.len()) {
                            Ok(h) => { for (i, x) in b.iter().enumerate() { let _ = self.array_set_at(h, i, *x as u64); } Outcome::ReturnObject(h) }
                            Err(e) => return Some(Err(e)),
                        }
                    }
                    _ => return None,
                },
                ("close", "()V") if self.class_is(class, CURSOR) => {
                    self.set_obj_field(recv, CURSOR, "a2:closed", "Z", 1);
                    Outcome::ReturnVoid
                }
                ("isClosed", "()Z") => Outcome::ReturnInt((self.obj_field(recv, CURSOR, "a2:closed", "Z") != 0) as i32),
                _ => return None,
            }));
        }
        if name == "<init>" && sig == format!("([{STR}I)V") && self.class_is(class, "Landroid/database/MatrixCursor;") {
            let columns = self.string_array(args.get(1).copied().unwrap_or(0));
            self.cursors.insert(recv, CursorData { columns, rows: vec![], pos: -1 });
            return Some(Ok(Outcome::ReturnVoid));
        }
        // Cursor propio de la app: solo define getCount/getColumnNames/getX.
        if !modern || !self.class_is(class, ABSTRACT) || self.class_is(class, "Landroid/database/MatrixCursor;") {
            return None;
        }
        let pos = self.obj_field(recv, ABSTRACT, "mPos", "I") as i32;
        let arg = args.get(1).copied().unwrap_or(0) as i32;
        let mut count = || -> Result<i32, VmError> {
            match self.call_instance(recv, "getCount", "()I", &[recv])? { Outcome::ReturnInt(n) => Ok(n), _ => Ok(0) }
        };
        let flag = |b: bool| Outcome::ReturnInt(b as i32);
        let target = match name {
            "<init>" => { self.set_obj_field(recv, ABSTRACT, "mPos", "I", -1i32 as u32); return Some(Ok(Outcome::ReturnVoid)); }
            "getPosition" => return Some(Ok(Outcome::ReturnInt(pos))),
            "onMove" => return Some(Ok(flag(true))),
            "isBeforeFirst" => return Some(count().map(|n| flag(n == 0 || pos == -1))),
            "isAfterLast" => return Some(count().map(|n| flag(n == 0 || pos == n))),
            "isFirst" => return Some(count().map(|n| flag(pos == 0 && n != 0))),
            "isLast" => return Some(count().map(|n| flag(pos == n - 1 && n != 0))),
            "close" => { self.set_obj_field(recv, CURSOR, "a2:closed", "Z", 1); return Some(Ok(Outcome::ReturnVoid)); }
            "isClosed" => { let c = self.obj_field(recv, CURSOR, "a2:closed", "Z") != 0; return Some(Ok(flag(c))); }
            "getColumnCount" | "getColumnIndex" | "getColumnIndexOrThrow" | "getColumnName" => {
                let names = match self.call_instance(recv, "getColumnNames", &format!("()[{STR}"), &[recv]) {
                    Ok(Outcome::ReturnObject(h)) => self.string_array(h),
                    Ok(_) => vec![],
                    Err(e) => return Some(Err(e)),
                };
                return Some(Ok(match name {
                    "getColumnCount" => Outcome::ReturnInt(names.len() as i32),
                    "getColumnName" => match names.get(arg as usize) {
                        Some(n) => Outcome::ReturnObject(self.alloc_string(n)),
                        None => return Some(Err(VmError::ArrayIndexOutOfBounds { index: arg, len: names.len(), pc: 0 })),
                    },
                    _ => {
                        let want = self.opt_str(arg as u32).unwrap_or_default();
                        match names.iter().position(|n| n.eq_ignore_ascii_case(&want)) {
                            Some(i) => Outcome::ReturnInt(i as i32),
                            None if name == "getColumnIndex" => Outcome::ReturnInt(-1),
                            None => return Some(Err(throw("Ljava/lang/IllegalArgumentException;", format!("column '{want}' does not exist. Available columns: {names:?}")))),
                        }
                    }
                }));
            }
            "moveToFirst" => 0,
            "moveToNext" => pos + 1,
            "moveToPrevious" => pos - 1,
            "move" => pos + arg,
            "moveToPosition" => arg,
            "moveToLast" => match count() { Ok(n) => n - 1, Err(e) => return Some(Err(e)) },
            _ => return None,
        };
        let n = match count() { Ok(n) => n, Err(e) => return Some(Err(e)) };
        let (to, ok) = if target >= n { (n, false) } else if target < 0 { (-1, false) } else { (target, true) };
        let mut moved = ok;
        if ok && to != pos {
            moved = match self.call_instance(recv, "onMove", "(II)Z", &[recv, pos as u32, to as u32]) {
                Ok(Outcome::ReturnInt(v)) => v != 0,
                Ok(_) => true,
                Err(e) => return Some(Err(e)),
            };
        }
        self.set_obj_field(recv, ABSTRACT, "mPos", "I", if ok && !moved { -1i32 as u32 } else { to as u32 });
        Some(Ok(flag(moved)))
    }
}

fn cell_long(c: &CursorCell) -> i64 {
    match c {
        CursorCell::Int(n) => *n,
        CursorCell::Real(f) => *f as i64,
        CursorCell::Text(t) => t.trim().parse::<i64>().ok().or_else(|| t.trim().parse::<f64>().ok().map(|f| f as i64)).unwrap_or(0),
        _ => 0,
    }
}
