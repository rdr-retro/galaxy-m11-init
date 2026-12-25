//! `ParcelFileDescriptor` del perfil Android 17 con descriptores reales del
//! núcleo: las bibliotecas nativas de la app reciben un fd que funciona.
use super::*;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};

const PFD: &str = "Landroid/os/ParcelFileDescriptor;";
const AFD: &str = "Landroid/content/res/AssetFileDescriptor;";
const ASSETS: &str = "Landroid/content/res/AssetManager;";
const FD: &str = "Ljava/io/FileDescriptor;";

const WRITE_ONLY: u32 = 0x2000_0000;
const READ_WRITE: u32 = 0x3000_0000;
const CREATE: u32 = 0x0800_0000;
const TRUNCATE: u32 = 0x0400_0000;
const APPEND: u32 = 0x0200_0000;

fn io(e: std::io::Error) -> VmError { VmError::Io(e.to_string()) }

/// `ParcelFileDescriptor.parseMode`.
fn parse_mode(mode: &str) -> Option<u32> {
    Some(match mode {
        "r" => 0x1000_0000,
        "w" | "wt" => WRITE_ONLY | CREATE | TRUNCATE,
        "wa" => WRITE_ONLY | CREATE | APPEND,
        "rw" => READ_WRITE | CREATE,
        "rwt" => READ_WRITE | CREATE | TRUNCATE,
        _ => return None,
    })
}

impl Vm {
    fn fd17_object(&mut self, file: std::fs::File) -> Result<u32, VmError> {
        let h = self.alloc_object(PFD)?;
        self.raf_files.insert(h, file);
        Ok(h)
    }

    fn fd17_file(&self, h: u32) -> Result<&std::fs::File, VmError> {
        self.raf_files.get(&h).ok_or_else(|| VmError::Throw("Ljava/lang/IllegalStateException;".into(), "Already closed".into()))
    }

    pub(super) fn fd17_dispatch(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        match declaring {
            PFD => self.fd17_call(args, sig, name).transpose(),
            "Landroid/os/ParcelFileDescriptor$AutoCloseInputStream;" | "Landroid/os/ParcelFileDescriptor$AutoCloseOutputStream;"
                if name == "<init>" => Some(self.fd17_stream(args, declaring.contains("Output"))),
            ASSETS if matches!(name, "openFd" | "openNonAssetFd") => Some(self.asset17_open(args, sig, name == "openFd")),
            AFD => self.asset17_call(args, name).transpose(),
            _ => None,
        }
    }

    /// Un fichero de dentro del APK, sin copiarlo: el APK abierto y dónde
    /// está. Solo vale para los que van sin comprimir, como en Android.
    fn asset17_open(&mut self, args: &[u32], sig: &str, asset: bool) -> Result<Outcome, VmError> {
        let k = if sig.starts_with("(I") { 2 } else { 1 };
        let name = self.string_value(args.get(k).copied().unwrap_or(0)).ok_or(VmError::NullPointer { pc: 0 })?.to_string();
        let entry = if asset { format!("assets/{name}") } else { name.clone() };
        for apk in self.asset_apks() {
            let host = self.host_path_for(&apk);
            let Ok(zip) = self.zip_archive(&host) else { continue };
            let Some(e) = zip.by_name.get(&entry).and_then(|i| zip.entries.get(*i)) else { continue };
            if e.method != 0 { return Err(VmError::FileNotFound(format!("This file can not be opened as a file descriptor; it is probably compressed: {name}"))); }
            let pfd = self.fd17_object(std::fs::File::open(&host).map_err(io)?)?;
            self.local_roots.push(pfd);
            let h = self.alloc_object(AFD);
            self.local_roots.pop();
            let h = h?;
            self.asset17_set(h, pfd, e.data_start as u64, e.size as u64);
            return Ok(Outcome::ReturnObject(h));
        }
        Err(VmError::FileNotFound(name))
    }

    fn asset17_set(&mut self, h: u32, pfd: u32, start: u64, len: u64) {
        self.set_obj_field(h, AFD, "a2:pfd", PFD, pfd);
        for (n, v) in [("start", start), ("len", len)] {
            self.set_obj_field(h, AFD, &format!("a2:{n}"), "I", v as u32);
            self.set_obj_field(h, AFD, &format!("a2:{n}:hi"), "I", (v >> 32) as u32);
        }
    }

    fn asset17_call(&mut self, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let me = a(0);
        let wide = |vm: &Self, n: &str| (vm.obj_field(me, AFD, &format!("a2:{n}:hi"), "I") as u64) << 32 | vm.obj_field(me, AFD, &format!("a2:{n}"), "I") as u64;
        let pfd = self.obj_field(me, AFD, "a2:pfd", PFD);
        Ok(Some(match name {
            "<init>" => {
                let pair = |k: usize| (a(k + 1) as u64) << 32 | a(k) as u64;
                self.asset17_set(me, a(1), pair(2), pair(4));
                Outcome::ReturnVoid
            }
            "getParcelFileDescriptor" => Outcome::ReturnObject(pfd),
            "getFileDescriptor" => return self.fd17_call(&[pfd], "()Ljava/io/FileDescriptor;", "getFileDescriptor"),
            "getStartOffset" => Outcome::ReturnWide(wide(self, "start") as i64),
            "getDeclaredLength" => Outcome::ReturnWide(wide(self, "len") as i64),
            "getLength" => match wide(self, "len") as i64 {
                -1 => return self.fd17_call(&[pfd], "()J", "getStatSize"),
                n => Outcome::ReturnWide(n),
            },
            "createInputStream" => {
                let (start, len) = (wide(self, "start"), wide(self, "len"));
                let mut data = Vec::new();
                let mut f = self.fd17_file(pfd)?;
                std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(start)).map_err(io)?;
                std::io::Read::read_to_end(&mut std::io::Read::take(f, len), &mut data).map_err(io)?;
                let h = self.alloc_object("Ljava/io/FileInputStream;")?;
                if let Some(o) = self.heap.get_mut(h.wrapping_sub(1) as usize) { o.kind = ObjectKind::InputStream { data, pos: 0 }; }
                Outcome::ReturnObject(h)
            }
            "close" => { self.raf_files.remove(&pfd); Outcome::ReturnVoid }
            _ => return Ok(None),
        }))
    }

    /// El flujo lee y escribe por `/proc/self/fd`: vale igual para una tubería.
    fn fd17_stream(&mut self, args: &[u32], output: bool) -> Result<Outcome, VmError> {
        let (me, pfd) = (args.first().copied().unwrap_or(0), args.get(1).copied().unwrap_or(0));
        if pfd == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let mut file = self.fd17_file(pfd)?;
        let kind = if output {
            ObjectKind::HostFileOutput(format!("/proc/self/fd/{}", file.as_raw_fd()).into())
        } else {
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut file, &mut data).map_err(io)?;
            ObjectKind::InputStream { data, pos: 0 }
        };
        self.heap.get_mut(me.wrapping_sub(1) as usize).ok_or(VmError::BadHandle { handle: me, pc: 0 })?.kind = kind;
        // El descriptor sigue abierto mientras viva el flujo.
        self.set_obj_field(me, "Ljava/io/FileInputStream;", "a2:pfd", PFD, pfd);
        Ok(Outcome::ReturnVoid)
    }

    fn fd17_call(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        Ok(Some(match name {
            "open" => {
                if a(0) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                let Outcome::ReturnObject(p) = self.call_instance(a(0), "getPath", "()Ljava/lang/String;", &[a(0)])? else { return Ok(None) };
                let path = self.string_value(p).unwrap_or("").to_string();
                let mode = a(1);
                let (read, write) = (mode & READ_WRITE != WRITE_ONLY, mode & WRITE_ONLY != 0);
                let f = std::fs::OpenOptions::new().read(read)
                    .write(write && mode & APPEND == 0).append(write && mode & APPEND != 0)
                    .create(write && mode & CREATE != 0).truncate(write && mode & TRUNCATE != 0 && mode & APPEND == 0)
                    .open(self.host_path_for(&path))
                    .map_err(|e| VmError::FileNotFound(format!("{path}: open failed: {e}")))?;
                Outcome::ReturnObject(self.fd17_object(f)?)
            }
            "parseMode" => {
                let m = self.string_value(a(0)).unwrap_or("").to_string();
                Outcome::ReturnInt(parse_mode(&m).ok_or_else(|| VmError::IllegalArgument(format!("Bad mode: {m}")))? as i32)
            }
            // SAFETY: el que llama entrega (adopt) o presta (from, se duplica) un fd suyo.
            "adoptFd" => Outcome::ReturnObject(self.fd17_object(unsafe { std::fs::File::from_raw_fd(a(0) as i32) })?),
            "fromFd" | "dup" => {
                let fd = if name == "fromFd" { a(0) as i32 }
                    else if sig.starts_with("()") { self.fd17_file(a(0))?.as_raw_fd() }
                    else { self.obj_field(a(0), FD, "descriptor", "I") as i32 };
                let new = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
                if new < 0 { return Err(io(std::io::Error::last_os_error())); }
                Outcome::ReturnObject(self.fd17_object(unsafe { std::fs::File::from_raw_fd(new) })?)
            }
            "createPipe" | "createReliablePipe" => {
                let mut fds = [0i32; 2];
                if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 { return Err(io(std::io::Error::last_os_error())); }
                let arr = self.alloc_array("[Landroid/os/ParcelFileDescriptor;", 2)?;
                let mark = self.local_roots.len();
                self.local_roots.push(arr);
                for (i, fd) in fds.into_iter().enumerate() {
                    let h = self.fd17_object(unsafe { std::fs::File::from_raw_fd(fd) })?;
                    self.array_set_at(arr, i, h as u64)?;
                }
                self.local_roots.truncate(mark);
                Outcome::ReturnObject(arr)
            }
            "getFd" => Outcome::ReturnInt(self.fd17_file(a(0))?.as_raw_fd()),
            "detachFd" => {
                self.fd17_file(a(0))?;
                Outcome::ReturnInt(self.raf_files.remove(&a(0)).map_or(-1, |f| f.into_raw_fd()))
            }
            "getStatSize" => Outcome::ReturnWide(self.fd17_file(a(0))?.metadata().ok().filter(|m| m.is_file()).map_or(-1, |m| m.len() as i64)),
            "getFileDescriptor" => {
                let fd = self.fd17_file(a(0))?.as_raw_fd();
                let h = self.alloc_object(FD)?;
                self.set_obj_field(h, FD, "descriptor", "I", fd as u32);
                self.set_obj_field(h, FD, "a2:pfd", PFD, a(0));
                Outcome::ReturnObject(h)
            }
            "close" | "closeWithError" => { self.raf_files.remove(&a(0)); Outcome::ReturnVoid }
            _ => return Ok(None),
        }))
    }
}
