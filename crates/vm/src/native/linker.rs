//! Android dynamic linker in Rust: loads an app's unmodified ELF shared
//! objects (`lib*.so` from the APK) into the process, like bionic's
//! `linker64` does (AOSP bionic/linker, Apache-2.0, used as reference):
//! PT_LOAD mapping, RELA/JMPREL, Android packed relocations (APS2),
//! RELR (standard and DT_ANDROID_RELR), GNU/SysV hash symbol lookup,
//! DT_INIT / DT_INIT_ARRAY.
//!
//! Undefined symbols resolve through a caller-supplied resolver (the
//! bionic layer and the other loaded libraries).

use std::ffi::CStr;

pub const EM_X86_64: u16 = 62;
pub const EM_AARCH64: u16 = 183;

#[cfg(target_arch = "x86_64")]
pub const HOST_MACHINE: u16 = EM_X86_64;
/// ¿Puede ejecutar este sistema el código de esa máquina (traducido o no)?
pub fn runs(machine: u16) -> bool {
    machine == HOST_MACHINE || (cfg!(target_arch = "x86_64") && machine == EM_AARCH64)
}

#[cfg(target_arch = "aarch64")]
pub const HOST_MACHINE: u16 = EM_AARCH64;

const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_TLS: u32 = 7;
const PT_GNU_RELRO: u32 = 0x6474_e552;

const DT_NULL: u64 = 0;
const DT_NEEDED: u64 = 1;
const DT_PLTRELSZ: u64 = 2;
const DT_HASH: u64 = 4;
const DT_STRTAB: u64 = 5;
const DT_SYMTAB: u64 = 6;
const DT_RELA: u64 = 7;
const DT_RELASZ: u64 = 8;
const DT_INIT: u64 = 12;
const DT_FINI: u64 = 13;
const DT_SONAME: u64 = 14;
const DT_JMPREL: u64 = 23;
const DT_INIT_ARRAY: u64 = 25;
const DT_FINI_ARRAY: u64 = 26;
const DT_INIT_ARRAYSZ: u64 = 27;
const DT_FINI_ARRAYSZ: u64 = 28;
const DT_RELRSZ: u64 = 35;
const DT_RELR: u64 = 36;
const DT_ANDROID_REL: u64 = 0x6000_000f;
const DT_ANDROID_RELA: u64 = 0x6000_0011;
const DT_ANDROID_RELASZ: u64 = 0x6000_0012;
const DT_ANDROID_RELR: u64 = 0x6fff_e000;
const DT_ANDROID_RELRSZ: u64 = 0x6fff_e001;
const DT_GNU_HASH: u64 = 0x6fff_fef5;

const STB_WEAK: u8 = 2;
const SHN_UNDEF: u16 = 0;

#[derive(Debug)]
pub enum LinkError {
    NotElf(String),
    WrongMachine { lib: String, machine: u16 },
    Unsupported(String),
    Map(String),
    Symbol { lib: String, name: String },
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LinkError::NotElf(s) => write!(f, "\"{s}\" no es un ELF64 válido"),
            LinkError::WrongMachine { lib, machine } => write!(
                f,
                "\"{lib}\" es para otra arquitectura (e_machine {machine}, este sistema {HOST_MACHINE})"
            ),
            LinkError::Unsupported(s) => write!(f, "no soportado: {s}"),
            LinkError::Map(s) => write!(f, "mmap: {s}"),
            LinkError::Symbol { lib, name } => {
                write!(f, "cannot locate symbol \"{name}\" referenced by \"{lib}\"")
            }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Sym {
    name: u32,
    info: u8,
    other: u8,
    shndx: u16,
    value: u64,
    size: u64,
}

/// A loaded shared object.
pub struct Library {
    pub name: String,
    machine: u16,
    pub soname: Option<String>,
    pub base: usize,
    pub size: usize,
    pub needed: Vec<String>,
    load_bias: usize,
    symtab: usize,
    strtab: usize,
    nsyms: usize,
    gnu_hash: Option<usize>,
    sysv_hash: Option<usize>,
    pub phdr: usize,
    pub phnum: u16,
    init: Vec<usize>,
    pub fini: Vec<usize>,
    #[cfg(target_arch = "x86_64")]
    tls: Option<asteroid_arm::run::TlsPlace>,
}

unsafe impl Send for Library {}
unsafe impl Sync for Library {}

fn rd<T: Copy>(data: &[u8], off: usize) -> Option<T> {
    if off.checked_add(std::mem::size_of::<T>())? > data.len() {
        return None;
    }
    // SAFETY: bounds checked; read_unaligned copies plain bytes.
    Some(unsafe { std::ptr::read_unaligned(data.as_ptr().add(off) as *const T) })
}

impl Library {
    /// ELF machine of a file (None if not ELF64).
    pub fn machine_of(data: &[u8]) -> Option<u16> {
        if data.len() < 64 || &data[..4] != b"\x7fELF" || data[4] != 2 {
            return None;
        }
        rd::<u16>(data, 18)
    }

    /// Map `data` (an ELF64 .so) and parse its dynamic section; does not
    /// relocate yet (see `relocate`).
    pub fn map(name: &str, data: &[u8]) -> Result<Library, LinkError> {
        let not_elf = || LinkError::NotElf(name.to_string());
        if data.len() < 64 || &data[..4] != b"\x7fELF" || data[4] != 2 || data[5] != 1 {
            return Err(not_elf());
        }
        let machine: u16 = rd(data, 18).ok_or_else(not_elf)?;
        if !runs(machine) {
            return Err(LinkError::WrongMachine { lib: name.to_string(), machine });
        }
        let phoff: u64 = rd(data, 32).ok_or_else(not_elf)?;
        let phentsize: u16 = rd(data, 54).ok_or_else(not_elf)?;
        let phnum: u16 = rd(data, 56).ok_or_else(not_elf)?;
        struct Ph {
            ty: u32,
            flags: u32,
            offset: u64,
            vaddr: u64,
            filesz: u64,
            memsz: u64,
            align: u64,
        }
        let mut phs = Vec::new();
        for i in 0..phnum as usize {
            let o = phoff as usize + i * phentsize as usize;
            phs.push(Ph {
                ty: rd(data, o).ok_or_else(not_elf)?,
                flags: rd(data, o + 4).ok_or_else(not_elf)?,
                offset: rd(data, o + 8).ok_or_else(not_elf)?,
                vaddr: rd(data, o + 16).ok_or_else(not_elf)?,
                filesz: rd(data, o + 32).ok_or_else(not_elf)?,
                memsz: rd(data, o + 40).ok_or_else(not_elf)?,
                align: rd(data, o + 48).ok_or_else(not_elf)?,
            });
        }
        let tls = phs.iter().find(|p| p.ty == PT_TLS && p.memsz > 0);
        if tls.is_some() && machine == HOST_MACHINE {
            return Err(LinkError::Unsupported(format!("{name}: ELF TLS (PT_TLS)")));
        }
        let page = 4096usize;
        let loads: Vec<&Ph> = phs.iter().filter(|p| p.ty == PT_LOAD).collect();
        if loads.is_empty() {
            return Err(not_elf());
        }
        let min = loads.iter().map(|p| p.vaddr as usize).min().unwrap_or(0) & !(page - 1);
        let max = loads.iter().map(|p| (p.vaddr + p.memsz) as usize).max().unwrap_or(0);
        let size = (max - min + page - 1) & !(page - 1);
        // SAFETY: fresh anonymous private mapping.
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if base == libc::MAP_FAILED {
            return Err(LinkError::Map(format!("{name}: {size} bytes")));
        }
        let base = base as usize;
        let bias = base - min;
        for p in &loads {
            let off = p.offset as usize;
            let n = p.filesz as usize;
            let src = data.get(off..off + n).ok_or_else(not_elf)?;
            // SAFETY: destination lies inside the mapping (vaddr+filesz <= max).
            unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), (bias + p.vaddr as usize) as *mut u8, n) };
        }
        // SAFETY: la imagen recién copiada, aún escribible.
        unsafe { super::engine_fix::apply(name, bias, base, size) };
        let mut lib = Library {
            name: name.to_string(),
            machine,
            soname: None,
            base,
            size,
            needed: Vec::new(),
            load_bias: bias,
            symtab: 0,
            strtab: 0,
            nsyms: 0,
            gnu_hash: None,
            sysv_hash: None,
            phdr: 0,
            phnum,
            init: Vec::new(),
            fini: Vec::new(),
            #[cfg(target_arch = "x86_64")]
            tls: None,
        };
        #[cfg(target_arch = "x86_64")]
        if let Some(t) = tls {
            let at = asteroid_arm::run::reserve_tls(bias + t.vaddr as usize, t.filesz as usize, t.memsz as usize, t.align as usize);
            lib.tls = Some(at.ok_or_else(|| LinkError::Unsupported(format!("{name}: {} bytes de memoria por hilo", t.memsz)))?);
        }
        // Program headers as mapped (for dl_iterate_phdr / unwinding).
        if let Some(first) = loads.iter().find(|p| p.offset == 0) {
            lib.phdr = bias + first.vaddr as usize + phoff as usize;
        }
        let dynamic = phs.iter().find(|p| p.ty == PT_DYNAMIC).map(|p| bias + p.vaddr as usize);
        lib.parse_dynamic(dynamic)?;
        // Remember protections; applied after relocation.
        let prots: Vec<(usize, usize, i32)> = loads
            .iter()
            .map(|p| {
                let start = (bias + p.vaddr as usize) & !(page - 1);
                let end = (bias + (p.vaddr + p.memsz) as usize + page - 1) & !(page - 1);
                let mut prot = 0;
                if p.flags & 4 != 0 {
                    prot |= libc::PROT_READ;
                }
                if p.flags & 2 != 0 {
                    prot |= libc::PROT_WRITE;
                }
                if p.flags & 1 != 0 && machine == HOST_MACHINE {
                    prot |= libc::PROT_EXEC;
                }
                (start, end - start, prot)
            })
            .collect();
        let relro: Vec<(usize, usize)> = phs
            .iter()
            .filter(|p| p.ty == PT_GNU_RELRO)
            .map(|p| (bias + p.vaddr as usize, p.memsz as usize))
            .collect();
        PENDING_PROT.with(|m| m.borrow_mut().insert(base, (prots, relro)));
        Ok(lib)
    }

    fn dyn_entries(dynamic: usize) -> Vec<(u64, u64)> {
        let mut out = Vec::new();
        let mut p = dynamic as *const u64;
        loop {
            // SAFETY: the dynamic array lives in the mapping and ends with DT_NULL.
            let (tag, val) = unsafe { (*p, *p.add(1)) };
            if tag == DT_NULL {
                break;
            }
            out.push((tag, val));
            p = unsafe { p.add(2) };
            if out.len() > 4096 {
                break;
            }
        }
        out
    }

    fn parse_dynamic(&mut self, dynamic: Option<usize>) -> Result<(), LinkError> {
        let Some(dynamic) = dynamic else { return Ok(()) };
        let entries = Self::dyn_entries(dynamic);
        let get = |tag: u64| entries.iter().find(|(t, _)| *t == tag).map(|(_, v)| *v);
        let b = self.load_bias;
        self.strtab = get(DT_STRTAB).map(|v| b + v as usize).unwrap_or(0);
        self.symtab = get(DT_SYMTAB).map(|v| b + v as usize).unwrap_or(0);
        self.gnu_hash = get(DT_GNU_HASH).map(|v| b + v as usize);
        self.sysv_hash = get(DT_HASH).map(|v| b + v as usize);
        for (t, v) in &entries {
            if *t == DT_NEEDED {
                self.needed.push(self.str_at(*v as usize));
            }
        }
        self.soname = get(DT_SONAME).map(|v| self.str_at(v as usize));
        self.nsyms = self.count_symbols();
        if let Some(init) = get(DT_INIT) {
            self.init.push(b + init as usize);
        }
        if let (Some(arr), Some(sz)) = (get(DT_INIT_ARRAY), get(DT_INIT_ARRAYSZ)) {
            for i in 0..(sz as usize / 8) {
                // Read after relocation (RELATIVE fixes the entries): keep slot addresses.
                self.init.push(usize::MAX - (b + arr as usize + i * 8));
            }
        }
        if let (Some(arr), Some(sz)) = (get(DT_FINI_ARRAY), get(DT_FINI_ARRAYSZ)) {
            for i in 0..(sz as usize / 8) {
                self.fini.push(b + arr as usize + i * 8);
            }
        }
        let _ = get(DT_FINI);
        Ok(())
    }

    fn str_at(&self, off: usize) -> String {
        if self.strtab == 0 {
            return String::new();
        }
        // SAFETY: offsets come from the library's own dynamic section.
        unsafe { CStr::from_ptr((self.strtab + off) as *const libc::c_char) }
            .to_string_lossy()
            .into_owned()
    }

    fn sym(&self, i: usize) -> Sym {
        // SAFETY: i < nsyms, symtab in mapping.
        unsafe { std::ptr::read_unaligned((self.symtab + i * 24) as *const Sym) }
    }

    fn count_symbols(&self) -> usize {
        if let Some(h) = self.sysv_hash {
            // SAFETY: DT_HASH header: nbucket, nchain.
            return unsafe { *((h + 4) as *const u32) } as usize;
        }
        if let Some(h) = self.gnu_hash {
            unsafe {
                let nbuckets = *(h as *const u32) as usize;
                let symoffset = *((h + 4) as *const u32) as usize;
                let bloom_size = *((h + 8) as *const u32) as usize;
                let buckets = h + 16 + bloom_size * 8;
                let chains = buckets + nbuckets * 4;
                let mut last = 0usize;
                for i in 0..nbuckets {
                    last = last.max(*((buckets + i * 4) as *const u32) as usize);
                }
                if last < symoffset {
                    return symoffset;
                }
                loop {
                    let v = *((chains + (last - symoffset) * 4) as *const u32);
                    if v & 1 != 0 {
                        return last + 1;
                    }
                    last += 1;
                }
            }
        }
        0
    }

    /// Address of a symbol this library defines (exported), if any.
    pub fn lookup(&self, name: &str) -> Option<usize> {
        if self.symtab == 0 {
            return None;
        }
        if let Some(h) = self.gnu_hash {
            return self.gnu_lookup(h, name);
        }
        if let Some(h) = self.sysv_hash {
            return self.sysv_lookup(h, name);
        }
        (1..self.nsyms).find_map(|i| self.defines(i, name))
    }

    /// Dirección del símbolo `i` si es `name` y está definido aquí.
    fn defines(&self, i: usize, name: &str) -> Option<usize> {
        let s = self.sym(i);
        if s.shndx == SHN_UNDEF || s.info >> 4 == 0 || self.strtab == 0 { return None; }
        // SAFETY: el nombre está en la tabla de textos de la librería. Se
        // compara sin copiarlo: hay librerías con miles de símbolos.
        let own = unsafe { CStr::from_ptr((self.strtab + s.name as usize) as *const libc::c_char) };
        (own.to_bytes() == name.as_bytes()).then(|| self.load_bias + s.value as usize)
    }

    /// Tabla DT_HASH: nbucket, nchain, cubetas y cadenas.
    fn sysv_lookup(&self, h: usize, name: &str) -> Option<usize> {
        let mut hash: u32 = 0;
        for b in name.bytes() {
            hash = (hash << 4).wrapping_add(b as u32);
            let g = hash & 0xf000_0000;
            hash = (hash ^ g >> 24) & !g;
        }
        // SAFETY: la tabla está dentro de la librería cargada.
        let word = |k: usize| unsafe { *((h + k * 4) as *const u32) as usize };
        let (buckets, chains) = (word(0), word(1));
        if buckets == 0 { return None; }
        let mut i = word(2 + hash as usize % buckets);
        for _ in 0..chains {
            if i == 0 || i >= chains { return None; }
            if let Some(f) = self.defines(i, name) { return Some(f); }
            i = word(2 + buckets + i);
        }
        None
    }

    fn gnu_lookup(&self, h: usize, name: &str) -> Option<usize> {
        let mut hash: u32 = 5381;
        for b in name.bytes() {
            hash = hash.wrapping_mul(33).wrapping_add(b as u32);
        }
        unsafe {
            let nbuckets = *(h as *const u32) as usize;
            let symoffset = *((h + 4) as *const u32) as usize;
            let bloom_size = *((h + 8) as *const u32) as usize;
            let shift = *((h + 12) as *const u32);
            let bloom = h + 16;
            let word = *((bloom + ((hash as usize / 64) % bloom_size) * 8) as *const u64);
            let mask = (1u64 << (hash % 64)) | (1u64 << ((hash >> shift) % 64));
            if word & mask != mask {
                return None;
            }
            let buckets = bloom + bloom_size * 8;
            let chains = buckets + nbuckets * 4;
            let mut i = *((buckets + (hash as usize % nbuckets) * 4) as *const u32) as usize;
            if i < symoffset {
                return None;
            }
            loop {
                let ch = *((chains + (i - symoffset) * 4) as *const u32);
                if (ch | 1) == (hash | 1) {
                    let s = self.sym(i);
                    if s.shndx != SHN_UNDEF && self.str_at(s.name as usize) == name {
                        return Some(self.load_bias + s.value as usize);
                    }
                }
                if ch & 1 != 0 {
                    return None;
                }
                i += 1;
            }
        }
    }

    /// Apply every relocation. `resolve(name)` returns the address of an
    /// undefined symbol (None = unresolved).
    pub fn relocate(&mut self, resolve: &mut dyn FnMut(&str) -> Option<usize>) -> Result<(), LinkError> {
        let Some(dynamic) = self.dynamic_addr() else { return Ok(()) };
        let entries = Self::dyn_entries(dynamic);
        let get = |tag: u64| entries.iter().find(|(t, _)| *t == tag).map(|(_, v)| *v);
        let b = self.load_bias;
        let mut relocs: Vec<(u64, u64, i64)> = Vec::new();
        if let (Some(a), Some(sz)) = (get(DT_RELA), get(DT_RELASZ)) {
            for i in 0..(sz as usize / 24) {
                let p = b + a as usize + i * 24;
                unsafe { relocs.push((*(p as *const u64), *((p + 8) as *const u64), *((p + 16) as *const i64))) };
            }
        }
        if let (Some(a), Some(sz)) = (get(DT_ANDROID_RELA), get(DT_ANDROID_RELASZ)) {
            // SAFETY: packed section inside the mapping.
            let bytes = unsafe { std::slice::from_raw_parts((b + a as usize) as *const u8, sz as usize) };
            relocs.extend(decode_aps2(bytes).map_err(LinkError::Unsupported)?);
        }
        if get(DT_ANDROID_REL).is_some() {
            return Err(LinkError::Unsupported(format!("{}: DT_ANDROID_REL", self.name)));
        }
        if let (Some(a), Some(sz)) = (get(DT_JMPREL), get(DT_PLTRELSZ)) {
            for i in 0..(sz as usize / 24) {
                let p = b + a as usize + i * 24;
                unsafe { relocs.push((*(p as *const u64), *((p + 8) as *const u64), *((p + 16) as *const i64))) };
            }
        }
        let relr = get(DT_RELR).zip(get(DT_RELRSZ)).or(get(DT_ANDROID_RELR).zip(get(DT_ANDROID_RELRSZ)));
        if let Some((a, sz)) = relr {
            self.apply_relr(b + a as usize, sz as usize / 8);
        }
        let mut cache: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
        for (offset, info, addend) in relocs {
            let ty = (info & 0xffff_ffff) as u32;
            let si = (info >> 32) as usize;
            let target = b + offset as usize;
            let mut sym_addr = |this: &Library| -> Result<usize, LinkError> {
                if si == 0 {
                    return Ok(0);
                }
                if let Some(a) = cache.get(&(si as u32)) {
                    return Ok(*a);
                }
                let s = this.sym(si);
                let name = this.str_at(s.name as usize);
                let addr = if s.shndx != SHN_UNDEF {
                    // Defined in this library: bind locally (-Bsymbolic
                    // style; NDK libraries hide their internals anyway).
                    this.load_bias + s.value as usize
                } else {
                    match resolve(&name) {
                        Some(a) => a,
                        None if s.info >> 4 == STB_WEAK => 0,
                        None => return Err(LinkError::Symbol { lib: this.name.clone(), name }),
                    }
                };
                cache.insert(si as u32, addr);
                Ok(addr)
            };
            // SAFETY: target lies in the writable mapping (before mprotect).
            unsafe {
                match (self.machine, ty) {
                    (_, 0) => {}
                    (EM_X86_64, 8) | (EM_AARCH64, 1027) => *(target as *mut u64) = (b as i64 + addend) as u64,
                    (EM_X86_64, 1) | (EM_AARCH64, 257) => {
                        *(target as *mut u64) = (sym_addr(self)? as i64 + addend) as u64
                    }
                    (EM_X86_64, 6) | (EM_X86_64, 7) => *(target as *mut u64) = sym_addr(self)? as u64,
                    (EM_AARCH64, 1025) | (EM_AARCH64, 1026) => {
                        *(target as *mut u64) = (sym_addr(self)? as i64 + addend) as u64
                    }
                    (EM_X86_64, 37) | (EM_AARCH64, 1032) => {
                        #[cfg(target_arch = "x86_64")]
                        if self.guest() {
                            *(target as *mut u64) = super::arm::call((b as i64 + addend) as usize, &[super::arm::hwcap()]);
                            continue;
                        }
                        let resolver: extern "C" fn() -> usize = std::mem::transmute(b as i64 + addend);
                        *(target as *mut u64) = resolver() as u64;
                    }
                    // TPREL64, DTPMOD64 (aquí, la distancia del módulo), DTPREL64 y TLSDESC.
                    #[cfg(target_arch = "x86_64")]
                    (EM_AARCH64, 1028..=1031) => {
                        let module = self.tls.as_ref().map(|t| t.offset()).ok_or_else(|| LinkError::Unsupported(format!("{}: memoria por hilo de otra librería", self.name)))?;
                        let var = (if si == 0 { 0 } else { self.sym(si).value }).wrapping_add(addend as u64);
                        let slot = target as *mut u64;
                        match ty {
                            1028 => *slot = module,
                            1029 => *slot = var,
                            1030 => *slot = module + var,
                            _ => {
                                *slot = asteroid_arm::run::tls_resolver();
                                *slot.add(1) = module + var;
                            }
                        }
                    }
                    (EM_X86_64, 2) => {
                        // R_X86_64_PC32
                        let v = sym_addr(self)? as i64 + addend - target as i64;
                        *(target as *mut i32) = v as i32;
                    }
                    (_, t) => {
                        return Err(LinkError::Unsupported(format!("{}: relocación tipo {t}", self.name)));
                    }
                }
            }
        }
        // SAFETY: los datos están en la librería, que no se descarga.
        #[cfg(target_arch = "x86_64")]
        if let Some(t) = &self.tls { unsafe { t.start() }; }
        // Init array entries are final now.
        self.init = self
            .init
            .iter()
            .filter_map(|v| {
                if *v > usize::MAX / 2 {
                    let slot = usize::MAX - *v;
                    let f = unsafe { *(slot as *const usize) };
                    (f != 0 && f != usize::MAX).then_some(f)
                } else {
                    Some(*v)
                }
            })
            .collect();
        self.protect();
        Ok(())
    }

    fn dynamic_addr(&self) -> Option<usize> {
        // Recover PT_DYNAMIC from the mapped program headers.
        if self.phdr == 0 {
            return None;
        }
        for i in 0..self.phnum as usize {
            let p = self.phdr + i * 56;
            unsafe {
                if *(p as *const u32) == PT_DYNAMIC {
                    return Some(self.load_bias + *((p + 16) as *const u64) as usize);
                }
            }
        }
        None
    }

    fn apply_relr(&self, start: usize, count: usize) {
        let b = self.load_bias;
        let mut base = 0usize;
        for i in 0..count {
            let entry = unsafe { *((start + i * 8) as *const u64) } as usize;
            if entry & 1 == 0 {
                let p = b + entry;
                unsafe { *(p as *mut usize) += b };
                base = p + 8;
            } else {
                let mut bits = entry >> 1;
                let mut p = base;
                while bits != 0 {
                    if bits & 1 != 0 {
                        unsafe { *(p as *mut usize) += b };
                    }
                    bits >>= 1;
                    p += 8;
                }
                base += 63 * 8;
            }
        }
    }

    fn protect(&self) {
        let Some((prots, relro)) = PENDING_PROT.with(|m| m.borrow_mut().remove(&self.base)) else { return };
        for (start, len, prot) in prots {
            unsafe { libc::mprotect(start as *mut _, len, prot) };
        }
        for (start, len) in relro {
            let s = start & !4095;
            let e = (start + len) & !4095;
            if e > s {
                unsafe { libc::mprotect(s as *mut _, e - s, libc::PROT_READ) };
            }
        }
    }

    /// Run DT_INIT and DT_INIT_ARRAY (argc, argv, envp like bionic).
    pub fn run_init(&self) {
        for f in &self.init {
            #[cfg(target_arch = "x86_64")]
            if self.guest() {
                unsafe { super::arm::call(*f, &[0, 0, 0]) };
                continue;
            }
            let func: extern "C" fn(i32, *const *const u8, *const *const u8) = unsafe { std::mem::transmute(*f) };
            func(0, std::ptr::null(), std::ptr::null());
        }
    }

    pub fn contains(&self, addr: usize) -> bool {
        addr >= self.base && addr < self.base + self.size
    }

    /// Código de otra arquitectura, que se ejecuta traducido.
    pub fn guest(&self) -> bool {
        self.machine != HOST_MACHINE
    }

    pub fn load_bias(&self) -> usize {
        self.load_bias
    }
}

thread_local! {
    static PENDING_PROT: std::cell::RefCell<std::collections::HashMap<usize, (Vec<(usize, usize, i32)>, Vec<(usize, usize)>)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn sleb128(data: &[u8], pos: &mut usize) -> Result<i64, String> {
    let mut result: i64 = 0;
    let mut shift = 0u32;
    loop {
        let byte = *data.get(*pos).ok_or("APS2 truncado")?;
        *pos += 1;
        result |= ((byte & 0x7f) as i64) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            if shift < 64 && byte & 0x40 != 0 {
                result |= -1i64 << shift;
            }
            return Ok(result);
        }
        if shift >= 64 {
            return Err("APS2: sleb128 demasiado largo".into());
        }
    }
}

/// Android packed relocations ("APS2", bionic linker_reloc_iterators.h).
pub fn decode_aps2(data: &[u8]) -> Result<Vec<(u64, u64, i64)>, String> {
    if data.len() < 4 || &data[..4] != b"APS2" {
        return Err("DT_ANDROID_RELA sin cabecera APS2".into());
    }
    const BY_INFO: i64 = 1;
    const BY_OFFSET_DELTA: i64 = 2;
    const BY_ADDEND: i64 = 4;
    const HAS_ADDEND: i64 = 8;
    let mut pos = 4;
    let count = sleb128(data, &mut pos)? as usize;
    let mut offset = sleb128(data, &mut pos)? as u64;
    let mut info: u64 = 0;
    let mut addend: i64 = 0;
    let mut out = Vec::with_capacity(count);
    while out.len() < count {
        let group_size = sleb128(data, &mut pos)? as usize;
        let flags = sleb128(data, &mut pos)?;
        let mut delta = 0i64;
        if flags & BY_OFFSET_DELTA != 0 {
            delta = sleb128(data, &mut pos)?;
        }
        if flags & BY_INFO != 0 {
            info = sleb128(data, &mut pos)? as u64;
        }
        if flags & HAS_ADDEND != 0 && flags & BY_ADDEND != 0 {
            addend = addend.wrapping_add(sleb128(data, &mut pos)?);
        } else if flags & HAS_ADDEND == 0 {
            addend = 0;
        }
        for _ in 0..group_size {
            if flags & BY_OFFSET_DELTA != 0 {
                offset = offset.wrapping_add(delta as u64);
            } else {
                offset = offset.wrapping_add(sleb128(data, &mut pos)? as u64);
            }
            if flags & BY_INFO == 0 {
                info = sleb128(data, &mut pos)? as u64;
            }
            if flags & HAS_ADDEND != 0 && flags & BY_ADDEND == 0 {
                addend = addend.wrapping_add(sleb128(data, &mut pos)?);
            }
            out.push((offset, info, addend));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aps2_groups() {
        // 2 relocs, start offset 0x1000; one group of 2, by info + offset delta 8, addend 16.
        let mut d = b"APS2".to_vec();
        // count=2, offset=0x1000 (sleb128: 0x80 0x20)
        d.extend_from_slice(&[2, 0x80, 0x20]);
        // group_size=2, flags=BY_INFO|BY_OFFSET_DELTA|HAS_ADDEND|BY_ADDEND=15, delta=8, info=8, addend=16
        d.extend_from_slice(&[2, 15, 8, 8, 16]);
        let r = decode_aps2(&d).unwrap();
        assert_eq!(r, vec![(0x1008, 8, 16), (0x1010, 8, 16)]);
    }
}
