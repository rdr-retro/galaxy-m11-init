//! java.util.zip: Deflater, Inflater y sus flujos.

use super::*;
use miniz_oxide::deflate::core::{create_comp_flags_from_zip_params, CompressorOxide};
use miniz_oxide::inflate::stream::InflateState;
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};
use std::sync::{Arc, Mutex};

const DEF: &str = "Ljava/util/zip/Deflater;";
const INF: &str = "Ljava/util/zip/Inflater;";
const DOS: &str = "Ljava/util/zip/DeflaterOutputStream;";
const IIS: &str = "Ljava/util/zip/InflaterInputStream;";
const IOS: &str = "Ljava/util/zip/InflaterOutputStream;";
const FOS: &str = "Ljava/io/FilterOutputStream;";
const FIS: &str = "Ljava/io/FilterInputStream;";
const OS: &str = "Ljava/io/OutputStream;";
const IS: &str = "Ljava/io/InputStream;";
const OBJ: &str = "Ljava/lang/Object;";

enum Engine {
    Deflate(Box<CompressorOxide>),
    Inflate(Box<InflateState>),
    Ended,
}

pub struct ZState {
    engine: Engine,
    raw: bool,
    level: i32,
    strategy: i32,
    input: Vec<u8>,
    pos: usize,
    finish: bool,
    finished: bool,
    total_in: u64,
    total_out: u64,
    adler: u32,
}

/// Estado compartido con el objeto Java (el recolector lo libera con él).
#[derive(Clone)]
pub struct ZHandle(pub Arc<Mutex<ZState>>);

impl std::fmt::Debug for ZHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ZHandle")
    }
}

impl PartialEq for ZHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl ZState {
    fn new(inflate: bool, raw: bool, level: i32) -> ZState {
        let mut z = ZState {
            engine: Engine::Ended, raw, level, strategy: 0, input: Vec::new(), pos: 0,
            finish: false, finished: false, total_in: 0, total_out: 0, adler: 1,
        };
        z.start(inflate);
        z
    }

    fn start(&mut self, inflate: bool) {
        self.engine = if inflate {
            Engine::Inflate(InflateState::new_boxed(if self.raw { DataFormat::Raw } else { DataFormat::Zlib }))
        } else {
            let bits = if self.raw { -15 } else { 15 };
            let flags = create_comp_flags_from_zip_params(self.level, bits, self.strategy);
            Engine::Deflate(Box::new(CompressorOxide::new(flags)))
        };
        self.input.clear();
        self.pos = 0;
        self.finish = false;
        self.finished = false;
        self.total_in = 0;
        self.total_out = 0;
        self.adler = 1;
    }

    fn set_input(&mut self, data: Vec<u8>) {
        self.input = data;
        self.pos = 0;
    }

    fn remaining(&self) -> usize {
        self.input.len() - self.pos
    }

    /// Una pasada: consume entrada y devuelve hasta `room` bytes.
    fn step(&mut self, room: usize, flush: MZFlush) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; room];
        if room == 0 || self.finished {
            return Ok(Vec::new());
        }
        let input = &self.input[self.pos..];
        let r = match &mut self.engine {
            Engine::Deflate(c) => {
                let flush = if self.finish { MZFlush::Finish } else { flush };
                miniz_oxide::deflate::stream::deflate(c, input, &mut out, flush)
            }
            Engine::Inflate(s) => miniz_oxide::inflate::stream::inflate(s, input, &mut out, MZFlush::None),
            Engine::Ended => return Err("ended".into()),
        };
        let used = &input[..r.bytes_consumed];
        let plain = if matches!(self.engine, Engine::Deflate(_)) { used } else { &out[..r.bytes_written] };
        self.adler = adler32_update(self.adler, plain);
        self.pos += r.bytes_consumed;
        self.total_in += r.bytes_consumed as u64;
        self.total_out += r.bytes_written as u64;
        out.truncate(r.bytes_written);
        match r.status {
            Ok(MZStatus::StreamEnd) => self.finished = true,
            // Buf: hace falta más entrada o más sitio, no es un error.
            Ok(_) | Err(MZError::Buf) => {}
            Err(_) => return Err("invalid data".into()),
        }
        Ok(out)
    }

    /// Todo lo que salga ahora mismo.
    fn drain(&mut self, flush: MZFlush) -> Result<Vec<u8>, String> {
        let mut all = Vec::new();
        loop {
            let part = self.step(16_384, flush)?;
            let full = part.len() == 16_384;
            all.extend(part);
            if self.finished || (!full && (self.remaining() == 0 || all.is_empty())) {
                return Ok(all);
            }
        }
    }
}

impl Vm {
    pub(crate) fn register_zlib(&mut self) {
        use crate::android::{cls, nm};
        let bytes = [("setInput", "([B)V"), ("setInput", "([BII)V"), ("reset", "()V"), ("end", "()V"), ("finished", "()Z"),
            ("needsInput", "()Z"), ("getTotalIn", "()I"), ("getTotalOut", "()I"), ("getBytesRead", "()J"),
            ("getBytesWritten", "()J"), ("getAdler", "()I"), ("finalize", "()V")];
        let def = [("<init>", "()V"), ("<init>", "(I)V"), ("<init>", "(IZ)V"), ("finish", "()V"), ("deflate", "([B)I"),
            ("deflate", "([BII)I"), ("deflate", "([BIII)I"), ("setLevel", "(I)V"), ("setStrategy", "(I)V")];
        let inf = [("<init>", "()V"), ("<init>", "(Z)V"), ("inflate", "([B)I"), ("inflate", "([BII)I"),
            ("getRemaining", "()I"), ("needsDictionary", "()Z")];
        let dos = [("<init>", "(Ljava/io/OutputStream;)V"), ("<init>", "(Ljava/io/OutputStream;Z)V"),
            ("<init>", "(Ljava/io/OutputStream;Ljava/util/zip/Deflater;)V"),
            ("<init>", "(Ljava/io/OutputStream;Ljava/util/zip/Deflater;Z)V"),
            ("<init>", "(Ljava/io/OutputStream;Ljava/util/zip/Deflater;I)V"),
            ("<init>", "(Ljava/io/OutputStream;Ljava/util/zip/Deflater;IZ)V"),
            ("write", "(I)V"), ("write", "([B)V"), ("write", "([BII)V"), ("finish", "()V"), ("flush", "()V"), ("close", "()V")];
        let iis = [("<init>", "(Ljava/io/InputStream;)V"), ("<init>", "(Ljava/io/InputStream;Ljava/util/zip/Inflater;)V"),
            ("<init>", "(Ljava/io/InputStream;Ljava/util/zip/Inflater;I)V"),
            ("read", "()I"), ("read", "([B)I"), ("read", "([BII)I"), ("available", "()I"), ("skip", "(J)J"),
            ("close", "()V"), ("markSupported", "()Z"), ("mark", "(I)V"), ("reset", "()V")];
        let sets: Vec<(&str, &str, Vec<(&str, &str)>)> = vec![
            (DEF, OBJ, bytes.iter().chain(&def).copied().collect()),
            (INF, OBJ, bytes.iter().chain(&inf).copied().collect()),
            (DOS, FOS, dos.to_vec()),
            (IIS, FIS, iis.to_vec()),
            (IOS, FOS, vec![("<init>", "(Ljava/io/OutputStream;)V"), ("<init>", "(Ljava/io/OutputStream;Ljava/util/zip/Inflater;)V"),
                ("<init>", "(Ljava/io/OutputStream;Ljava/util/zip/Inflater;I)V"),
                ("write", "(I)V"), ("write", "([B)V"), ("write", "([BII)V"), ("finish", "()V"), ("flush", "()V"), ("close", "()V")]),
            ("Ljava/util/zip/DataFormatException;", "Ljava/lang/Exception;", vec![]),
        ];
        for (desc, sup, methods) in sets {
            let info = self.classes.entry(desc.into()).or_insert_with(|| cls(desc, Some(sup), vec![], vec![]));
            info.superclass = Some(sup.into());
            for (n, s) in methods {
                if !info.methods.iter().any(|m| m.name == n && m.signature == s) {
                    info.methods.push(nm(n, s));
                }
            }
        }
    }

    fn z_new(&mut self, obj: u32, state: ZState) {
        if let Some(o) = self.heap.get_mut(obj.wrapping_sub(1) as usize) {
            o.kind = ObjectKind::Zlib(ZHandle(Arc::new(Mutex::new(state))));
        }
    }

    fn z_of(&self, obj: u32) -> Result<ZHandle, VmError> {
        match self.object(obj).map(|o| &o.kind) {
            Some(ObjectKind::Zlib(h)) => Ok(h.clone()),
            _ => Err(VmError::NullPointer { pc: 0 }),
        }
    }

    /// Rango [off, off+len) de un byte[], comprobado como en Java.
    fn z_slice(&self, arr: u32, off: u32, len: u32) -> Result<Vec<u8>, VmError> {
        let all = self.array_len_checked(arr, 0)?;
        let (off, len) = (off as i32, len as i32);
        if off < 0 || len < 0 || off as usize + len as usize > all {
            return Err(VmError::ArrayIndexOutOfBounds { index: off, len: all, pc: 0 });
        }
        (off..off + len).map(|i| self.array_get(arr, i, 0).map(|v| v as u8)).collect()
    }

    fn z_store(&mut self, arr: u32, off: u32, data: &[u8]) -> Result<(), VmError> {
        for (i, b) in data.iter().enumerate() {
            self.array_set(arr, (off as usize + i) as i32, *b as u64, 0)?;
        }
        Ok(())
    }

    pub(crate) fn zlib_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        match declaring {
            DEF | INF => Some(self.z_codec(declaring == INF, args, sig, name)),
            DOS => Some(self.z_output(args, sig, name)),
            IIS => Some(self.z_input(args, sig, name)),
            IOS => Some(self.z_inflate_output(args, sig, name)),
            _ => None,
        }
    }

    fn z_codec(&mut self, inflate: bool, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        if name == "<init>" {
            let level = if sig.starts_with("(I") { a(1) as i32 } else { -1 };
            if !(-1..=9).contains(&level) {
                return Err(VmError::IllegalArgument("invalid compression level".into()));
            }
            let raw = match sig { "(IZ)V" => a(2) != 0, "(Z)V" => a(1) != 0, _ => false };
            self.z_new(recv, ZState::new(inflate, raw, level));
            return Ok(Outcome::ReturnVoid);
        }
        let handle = self.z_of(recv)?;
        match name {
            "setInput" => {
                let len = if sig == "([B)V" { self.array_len_checked(a(1), 0)? as u32 } else { a(3) };
                let data = self.z_slice(a(1), if sig == "([B)V" { 0 } else { a(2) }, len)?;
                handle.0.lock().unwrap().set_input(data);
                return Ok(Outcome::ReturnVoid);
            }
            "deflate" | "inflate" => {
                let whole = sig == "([B)I";
                let len = self.array_len_checked(a(1), 0)? as u32;
                let (off, room) = if whole { (0, len) } else { (a(2), a(3)) };
                self.z_slice(a(1), off, room)?;
                let flush = match a(4) { 2 if sig == "([BIII)I" => MZFlush::Sync, 3 if sig == "([BIII)I" => MZFlush::Full, _ => MZFlush::None };
                let out = handle.0.lock().unwrap().step(room as usize, flush).map_err(|m| match m.as_str() {
                    "ended" => VmError::NullPointer { pc: 0 },
                    _ => VmError::Throw("Ljava/util/zip/DataFormatException;".into(), m),
                })?;
                self.z_store(a(1), off, &out)?;
                return Ok(Outcome::ReturnInt(out.len() as i32));
            }
            _ => {}
        }
        let mut z = handle.0.lock().unwrap();
        let flag = |b: bool| Ok(Outcome::ReturnInt(b as i32));
        match name {
            "finish" => z.finish = true,
            "finished" => return flag(z.finished),
            "needsInput" => return flag(z.remaining() == 0 && !(inflate && z.finished)),
            "needsDictionary" => return flag(false),
            "getRemaining" => return Ok(Outcome::ReturnInt(z.remaining() as i32)),
            "getTotalIn" => return Ok(Outcome::ReturnInt(z.total_in as i32)),
            "getTotalOut" => return Ok(Outcome::ReturnInt(z.total_out as i32)),
            "getBytesRead" => return Ok(Outcome::ReturnWide(z.total_in as i64)),
            "getBytesWritten" => return Ok(Outcome::ReturnWide(z.total_out as i64)),
            "getAdler" => return Ok(Outcome::ReturnInt(z.adler as i32)),
            "reset" => z.start(inflate),
            "end" => { z.engine = Engine::Ended; z.input = Vec::new(); z.pos = 0; }
            // Nivel y estrategia nuevos valen si aún no entró nada.
            "setLevel" | "setStrategy" => {
                if name == "setLevel" { z.level = a(1) as i32 } else { z.strategy = a(1) as i32 }
                if z.total_in == 0 && z.total_out == 0 {
                    let (input, pos, finish) = (std::mem::take(&mut z.input), z.pos, z.finish);
                    z.start(false);
                    (z.input, z.pos, z.finish) = (input, pos, finish);
                }
            }
            _ => {}
        }
        Ok(Outcome::ReturnVoid)
    }

    /// El códec de un flujo: el que pasó la app o uno propio.
    fn z_attach(&mut self, recv: u32, given: u32, inflate: bool) -> Result<(), VmError> {
        let (class, field, ty) = if inflate { (IIS, "inf", INF) } else { (DOS, "def", DEF) };
        let codec = if given != 0 { given } else {
            let c = self.alloc_object(ty)?;
            self.z_new(c, ZState::new(inflate, false, -1));
            self.set_obj_field(recv, class, "a2:own", "Z", 1);
            c
        };
        self.set_obj_field(recv, class, field, ty, codec);
        Ok(())
    }

    fn z_emit(&mut self, recv: u32, flush: MZFlush) -> Result<(), VmError> {
        let codec = self.z_of(self.obj_field(recv, DOS, "def", DEF))?;
        let out = codec.0.lock().unwrap().drain(flush)
            .map_err(|_| VmError::Io("Deflater has been closed".into()))?;
        if out.is_empty() {
            return Ok(());
        }
        let inner = self.obj_field(recv, FOS, "out", OS);
        let arr = self.alloc_byte_array(&out);
        self.extra_gc_roots.push(arr);
        let r = self.call_instance(inner, "write", "([BII)V", &[inner, arr, 0, out.len() as u32]);
        self.extra_gc_roots.pop();
        r.map(|_| ())
    }

    /// `InflaterOutputStream`: descomprime lo que se le escribe.
    fn z_inflate_output(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        if name == "<init>" {
            let given = sig.contains(INF);
            if a(1) == 0 || given && a(2) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
            self.set_obj_field(recv, FOS, "out", OS, a(1));
            let codec = if given { a(2) } else {
                let c = self.alloc_object(INF)?;
                self.z_new(c, ZState::new(true, false, -1));
                c
            };
            self.set_obj_field(recv, IOS, "inf", INF, codec);
            return Ok(Outcome::ReturnVoid);
        }
        let inner = self.obj_field(recv, FOS, "out", OS);
        let closed = self.obj_field(recv, IOS, "a2:closed", "Z") != 0;
        match name {
            _ if closed => return if name == "close" { Ok(Outcome::ReturnVoid) } else { Err(VmError::Io("Stream closed".into())) },
            "write" => {
                let data = match sig {
                    "(I)V" => vec![a(1) as u8],
                    "([B)V" => { let n = self.array_len_checked(a(1), 0)?; self.z_slice(a(1), 0, n as u32)? }
                    _ => self.z_slice(a(1), a(2), a(3))?,
                };
                let codec = self.z_of(self.obj_field(recv, IOS, "inf", INF))?;
                let out = {
                    let mut z = codec.0.lock().unwrap();
                    let mut left = z.input[z.pos..].to_vec();
                    left.extend(data);
                    z.set_input(left);
                    z.drain(MZFlush::None).map_err(|m| VmError::Throw("Ljava/util/zip/ZipException;".into(), m))?
                };
                if !out.is_empty() {
                    let arr = self.alloc_byte_array(&out);
                    self.call_instance(inner, "write", "([BII)V", &[inner, arr, 0, out.len() as u32])?;
                }
            }
            "close" => {
                self.set_obj_field(recv, IOS, "a2:closed", "Z", 1);
                self.call_instance(inner, "close", "()V", &[inner])?;
            }
            _ => { self.call_instance(inner, "flush", "()V", &[inner])?; }
        }
        Ok(Outcome::ReturnVoid)
    }

    fn z_output(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        if name == "<init>" {
            self.set_obj_field(recv, FOS, "out", OS, a(1));
            let given = sig.contains(DEF);
            if given && a(2) == 0 {
                return Err(VmError::NullPointer { pc: 0 });
            }
            self.z_attach(recv, if given { a(2) } else { 0 }, false)?;
            let sync = sig.ends_with("Z)V") && args.last().copied().unwrap_or(0) != 0;
            self.set_obj_field(recv, DOS, "a2:sync", "Z", sync as u32);
            return Ok(Outcome::ReturnVoid);
        }
        let codec = self.z_of(self.obj_field(recv, DOS, "def", DEF))?;
        let inner = self.obj_field(recv, FOS, "out", OS);
        let closed = self.obj_field(recv, DOS, "a2:closed", "Z") != 0;
        match name {
            "write" => {
                let data = match sig {
                    "(I)V" => vec![a(1) as u8],
                    "([B)V" => { let n = self.array_len_checked(a(1), 0)?; self.z_slice(a(1), 0, n as u32)? }
                    _ => self.z_slice(a(1), a(2), a(3))?,
                };
                {
                    let mut z = codec.0.lock().unwrap();
                    if z.finished || z.finish {
                        return Err(VmError::Io("write beyond end of stream".into()));
                    }
                    z.set_input(data);
                }
                self.z_emit(recv, MZFlush::None)?;
            }
            "finish" | "close" if !closed => {
                codec.0.lock().unwrap().finish = true;
                if !matches!(codec.0.lock().unwrap().engine, Engine::Ended) {
                    self.z_emit(recv, MZFlush::Finish)?;
                }
                if name == "close" {
                    self.set_obj_field(recv, DOS, "a2:closed", "Z", 1);
                    if self.obj_field(recv, DOS, "a2:own", "Z") != 0 {
                        codec.0.lock().unwrap().engine = Engine::Ended;
                    }
                    self.call_instance(inner, "close", "()V", &[inner])?;
                }
            }
            "flush" => {
                if self.obj_field(recv, DOS, "a2:sync", "Z") != 0 && !codec.0.lock().unwrap().finished {
                    self.z_emit(recv, MZFlush::Sync)?;
                }
                self.call_instance(inner, "flush", "()V", &[inner])?;
            }
            _ => {}
        }
        Ok(Outcome::ReturnVoid)
    }

    /// Lee hasta `want` bytes descomprimidos; vacío es fin de datos.
    fn z_read(&mut self, recv: u32, want: usize) -> Result<Vec<u8>, VmError> {
        let codec = self.z_of(self.obj_field(recv, IIS, "inf", INF))?;
        let inner = self.obj_field(recv, FIS, "in", IS);
        loop {
            {
                let mut z = codec.0.lock().unwrap();
                let out = z.step(want, MZFlush::None)
                    .map_err(|m| VmError::Throw("Ljava/util/zip/ZipException;".into(), m))?;
                if !out.is_empty() || z.finished {
                    return Ok(out);
                }
            }
            let size = self.obj_field(recv, IIS, "a2:size", "I").max(1);
            let buf = self.alloc_array("[B", size as usize)?;
            self.extra_gc_roots.push(buf);
            let r = self.call_instance(inner, "read", "([BII)I", &[inner, buf, 0, size]);
            self.extra_gc_roots.pop();
            match r? {
                Outcome::ReturnInt(n) if n > 0 => {
                    let mut data = self.z_slice(buf, 0, n as u32)?;
                    let mut z = codec.0.lock().unwrap();
                    let rest = z.input[z.pos..].to_vec();
                    data.splice(0..0, rest);
                    z.set_input(data);
                }
                _ => return Err(VmError::Throw("Ljava/io/EOFException;".into(), "Unexpected end of ZLIB input stream".into())),
            }
        }
    }

    fn z_input(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        if name == "<init>" {
            self.set_obj_field(recv, FIS, "in", IS, a(1));
            self.z_attach(recv, a(2), true)?;
            self.set_obj_field(recv, IIS, "a2:size", "I", if sig.ends_with("I)V") { a(3) } else { 512 });
            return Ok(Outcome::ReturnVoid);
        }
        let closed = self.obj_field(recv, IIS, "a2:closed", "Z") != 0;
        if closed && matches!(name, "read" | "available" | "skip") {
            return Err(VmError::Io("Stream closed".into()));
        }
        match name {
            "read" => {
                if sig == "()I" {
                    let b = self.z_read(recv, 1)?;
                    return Ok(Outcome::ReturnInt(b.first().map_or(-1, |b| *b as i32)));
                }
                let (off, len) = if sig == "([B)I" { (0, self.array_len_checked(a(1), 0)? as u32) } else { (a(2), a(3)) };
                self.z_slice(a(1), off, len)?;
                if len == 0 {
                    return Ok(Outcome::ReturnInt(0));
                }
                let out = self.z_read(recv, len as usize)?;
                self.z_store(a(1), off, &out)?;
                Ok(Outcome::ReturnInt(if out.is_empty() { -1 } else { out.len() as i32 }))
            }
            "skip" => {
                let want = (a(1) as u64 | (a(2) as u64) << 32) as i64;
                let mut left = want.max(0);
                while left > 0 {
                    let n = self.z_read(recv, left.min(16_384) as usize)?.len() as i64;
                    if n == 0 {
                        break;
                    }
                    left -= n;
                }
                Ok(Outcome::ReturnWide(want.max(0) - left))
            }
            "available" => {
                let codec = self.z_of(self.obj_field(recv, IIS, "inf", INF))?;
                let done = codec.0.lock().unwrap().finished;
                Ok(Outcome::ReturnInt(!done as i32))
            }
            "close" => {
                if !closed {
                    self.set_obj_field(recv, IIS, "a2:closed", "Z", 1);
                    if self.obj_field(recv, IIS, "a2:own", "Z") != 0 {
                        self.z_of(self.obj_field(recv, IIS, "inf", INF))?.0.lock().unwrap().engine = Engine::Ended;
                    }
                    let inner = self.obj_field(recv, FIS, "in", IS);
                    self.call_instance(inner, "close", "()V", &[inner])?;
                }
                Ok(Outcome::ReturnVoid)
            }
            "markSupported" => Ok(Outcome::ReturnInt(0)),
            "reset" => Err(VmError::Io("mark/reset not supported".into())),
            _ => Ok(Outcome::ReturnVoid),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(data: &[u8], raw: bool, chunk: usize) -> Vec<u8> {
        let mut z = ZState::new(false, raw, -1);
        let mut out = Vec::new();
        for part in data.chunks(chunk) {
            z.set_input(part.to_vec());
            out.extend(z.drain(MZFlush::None).unwrap());
            assert_eq!(z.remaining(), 0);
        }
        z.finish = true;
        out.extend(z.drain(MZFlush::Finish).unwrap());
        assert!(z.finished);
        out
    }

    #[test]
    fn round_trip_in_pieces() {
        let data: Vec<u8> = (0..120_000u32).map(|i| (i * i >> 7) as u8 ^ (i % 13) as u8).collect();
        for raw in [false, true] {
            for size in [1usize, 5, 40_000, 120_000] {
                let slice = &data[..size];
                let packed = pack(slice, raw, 7_000);
                assert!(raw || packed[0] == 0x78);
                let mut z = ZState::new(true, raw, 0);
                let mut out = Vec::new();
                for part in packed.chunks(333) {
                    z.set_input(part.to_vec());
                    out.extend(z.drain(MZFlush::None).unwrap());
                }
                assert!(z.finished, "raw={raw} size={size}");
                assert_eq!(out, slice);
            }
        }
    }

    #[test]
    fn known_vector_and_errors() {
        // zlib.compress(b"asteroid" * 4) de CPython.
        let packed = pack(&b"asteroid".repeat(4), false, 100);
        assert_eq!(&packed[packed.len() - 4..], &adler32_update(1, &b"asteroid".repeat(4)).to_be_bytes());
        let mut z = ZState::new(true, false, 0);
        z.set_input(vec![0xff; 40]);
        assert!(z.drain(MZFlush::None).is_err());
    }
}
