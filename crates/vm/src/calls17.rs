//! Registro de llamadas: `content://call_log/calls` y el archivo que lo guarda
//! en el teléfono. Nada de esto va al registro del sistema.
use crate::phone::{Call, CallState};
use crate::{CursorCell, Vm, VmError, DIALER_PACKAGE, LOCK_PACKAGE};
use std::io::Write;

/// Las más antiguas se olvidan.
const KEEP: usize = 200;

/// La llamada en marcha, hasta que acaba.
pub(crate) struct Ongoing {
    number: String,
    began_ms: i64,
    outgoing: bool,
    talking_since: Option<std::time::Instant>,
    /// Se rechazó desde aquí: no es una perdida.
    pub refused: bool,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// `CallLog.Calls`: 1 recibida, 2 hecha, 3 perdida, 5 rechazada.
fn kind(c: &Ongoing) -> i64 {
    if c.outgoing { 2 } else if c.talking_since.is_some() { 1 } else if c.refused { 5 } else { 3 }
}

impl Vm {
    fn call_log_file(&self) -> Option<std::path::PathBuf> { Some(self.data_dir.as_ref()?.join("system").join("llamadas")) }

    /// Sigue la llamada; al acabar, la apunta.
    pub(crate) fn note_call(&mut self, call: Option<&Call>) {
        let Some(c) = call else {
            if let Some(done) = self.ongoing_call.take() { self.save_call(&done); }
            return;
        };
        let on = self.ongoing_call.get_or_insert_with(|| Ongoing {
            number: String::new(),
            began_ms: now_ms(),
            outgoing: c.state == CallState::Dialing,
            talking_since: None,
            refused: false,
        });
        if on.number.is_empty() { on.number = c.number.clone().unwrap_or_default(); }
        if c.state == CallState::Talking && on.talking_since.is_none() { on.talking_since = Some(std::time::Instant::now()); }
    }

    fn save_call(&self, c: &Ongoing) {
        let Some(file) = self.call_log_file() else { return };
        let number: String = c.number.chars().filter(|c| !c.is_control()).collect();
        let seconds = c.talking_since.map_or(0, |t| t.elapsed().as_secs());
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let mut lines: Vec<&str> = old.lines().collect();
        let line = format!("{}\t{}\t{seconds}\t{number}", c.began_ms, kind(c));
        lines.push(&line);
        let from = lines.len().saturating_sub(KEEP);
        // Entero o nada: un corte de luz no lo deja a medias.
        let part = file.with_extension("parte");
        let write = || -> std::io::Result<()> {
            if let Some(dir) = file.parent() { std::fs::create_dir_all(dir)?; }
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut out = options.open(&part)?;
            writeln!(out, "{}", lines[from..].join("\n"))?;
            out.sync_all()?;
            std::fs::rename(&part, &file)
        };
        let _ = write();
    }

    /// Solo lo leen las pantallas de teléfono del sistema; a las demás, vacío.
    pub(crate) fn call_log_query(&mut self, uri: &str, projection: &[String], selection: &str, args: &[String], sort: &str) -> Option<Result<u32, VmError>> {
        if !uri.starts_with("content://call_log/calls") { return None; }
        let columns: Vec<String> = ["_id", "date", "type", "duration", "number"].map(String::from).to_vec();
        let trusted = matches!(self.package_name.as_deref(), Some(DIALER_PACKAGE | LOCK_PACKAGE));
        let text = self.call_log_file().filter(|_| trusted).and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let mut rows: Vec<Vec<CursorCell>> = text.lines().enumerate().filter_map(|(i, l)| {
            let mut p = l.splitn(4, '\t');
            let mut int = || p.next()?.parse::<i64>().ok();
            let (date, kind, seconds) = (int()?, int()?, int()?);
            Some(vec![CursorCell::Int(i as i64 + 1), CursorCell::Int(date), CursorCell::Int(kind), CursorCell::Int(seconds), CursorCell::Text(p.next()?.into())])
        }).collect();
        // Sin orden pedido, como en Android: la última primero.
        if sort.is_empty() { rows.reverse(); }
        let rows = Self::filter_sort_rows(&columns, rows, selection, args, sort);
        Some(self.project_cursor(columns, rows, projection))
    }
}
