//! bootpatch: diagnóstico y parcheo de boot.img v0/v1/v2 para el
//! Galaxy M11 (SM-M115F), sin dependencias (std solo). Se compila
//! aarch64 musl estático y corre en TWRP; también x86_64 para
//! probarlo en seco aquí.
//!
//! Por qué existe (v8): con v4-v7 el teléfono se quedaba en el logo
//! sin log ni stage.txt: el init nunca corrió o no pudo escribir.
//! Causa probable principal: el M11 salió con Android 10
//! (system-as-root legacy): el bootloader/kernel pasa
//! `skip_initramfs` y el kernel ignora el ramdisk del boot,
//! montando system como raíz. Nuestro /init en el ramdisk nunca
//! se ejecuta y el Android stock (con vbmeta desactivado y data
//! formateada) se cuelga en el logo. Magisk lo resuelve con
//! hexpatch del kernel: skip_initramfs -> want_initramfs (misma
//! longitud), más parches Samsung defex/PROCA/RKP que pueden
//! bloquear un init no firmado. Este helper hace esos parches en
//! kernel (crudo), dtb y cmdline de cabecera, sustituye el
//! ramdisk, desplaza secciones, actualiza tamaños/offsets y el
//! id SHA-1 de la cabecera (que repack-boot.sh no tocaba).
//!
//! Uso:
//!   bootpatch diag <boot.img>
//!   bootpatch extract <boot.img> <kernel|ramdisk|second|recovery_dtbo|dtb> <salida>
//!   bootpatch hexpatch-file <archivo>   (parchea en el sitio)
//!   bootpatch patch <boot.img> <ramdisk-nuevo> <salida> <tamaño-partición> [kernel-nuevo]

use std::convert::TryInto;
use std::process::exit;

// ---------- SHA-1 (para el id de la cabecera boot) ----------
struct Sha1 {
    h: [u32; 5],
    buf: [u8; 64],
    buf_len: usize,
    total: u64,
}
impl Sha1 {
    fn new() -> Self {
        Sha1 { h: [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0], buf: [0; 64], buf_len: 0, total: 0 }
    }
    fn block(&mut self, b: &[u8]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut bb, mut c, mut d, mut e) = (self.h[0], self.h[1], self.h[2], self.h[3], self.h[4]);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((bb & c) | ((!bb) & d), 0x5A827999u32),
                20..=39 => (bb ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((bb & c) | (bb & d) | (c & d), 0x8F1BBCDC),
                _ => (bb ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d; d = c; c = bb.rotate_left(30); bb = a; a = tmp;
        }
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(bb);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
    }
    fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let b = self.buf;
                self.block(&b);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            self.block(&data[..64]);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }
    fn finish(mut self) -> [u8; 20] {
        let bits = self.total.wrapping_mul(8);
        self.update(&[0x80]);
        while self.buf_len != 56 {
            self.update(&[0]);
        }
        // Ojo: update() suma a total, pero bits ya está calculado.
        let len_bytes = bits.to_be_bytes();
        // Meter la longitud sin pasar por update para no liar buf_len.
        self.buf[56..64].copy_from_slice(&len_bytes);
        let b = self.buf;
        self.block(&b);
        let mut out = [0u8; 20];
        for i in 0..5 {
            out[i * 4..i * 4 + 4].copy_from_slice(&self.h[i].to_be_bytes());
        }
        out
    }
}

// ---------- Parcheos binarios (los mismos que Magisk) ----------
fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}
fn patches() -> Vec<(&'static str, Vec<u8>, Vec<u8>)> {
    vec![
        // Legacy SAR: forzar a usar el ramdisk como rootfs.
        ("skip_initramfs->want_initramfs", b"skip_initramfs\0".to_vec(), b"want_initramfs\0".to_vec()),
        // Samsung PROCA (process authenticator).
        ("proca_config->proca_magisk", b"proca_config\0".to_vec(), b"proca_magisk\0".to_vec()),
        // Samsung defex: mov w2,#-221 -> mov w2,#-32768.
        ("defex", hex("821B8012"), hex("E2FF8F12")),
        // Samsung RKP.
        ("rkp", hex("49010054011440B93FA00F71E9000054010840B93FA00F7189000054001840B91FA00F7188010054"),
                hex("A1020054011440B93FA00F7140020054010840B93FA00F71E0010054001840B91FA00F7181010054")),
    ]
}
fn count_occurrences(data: &[u8], pat: &[u8]) -> usize {
    if pat.is_empty() || data.len() < pat.len() { return 0; }
    data.windows(pat.len()).filter(|w| *w == pat).count()
}
fn hexpatch(data: &mut [u8], label: &str) -> usize {
    let mut total = 0;
    for (name, from, to) in patches() {
        assert_eq!(from.len(), to.len());
        let mut n = 0;
        if data.len() >= from.len() {
            let mut i = 0;
            while i + from.len() <= data.len() {
                if &data[i..i + from.len()] == from.as_slice() {
                    data[i..i + to.len()].copy_from_slice(&to);
                    n += 1;
                    i += from.len();
                } else {
                    i += 1;
                }
            }
        }
        if n > 0 {
            println!("hexpatch {label}: {name} x{n}");
            total += n;
        }
    }
    total
}

// ---------- Cabecera boot v0/v1/v2 ----------
struct Boot {
    data: Vec<u8>,
    kernel_size: usize,
    ramdisk_size: usize,
    second_size: usize,
    page: usize,
    header_ver: u32,
    recovery_dtbo_size: usize,
    recovery_dtbo_off: usize,
    dtb_size: usize,
}
impl Boot {
    fn u32(&self, off: usize) -> u32 {
        u32::from_le_bytes(self.data[off..off + 4].try_into().unwrap())
    }
    fn parse(data: Vec<u8>) -> Result<Boot, String> {
        if data.len() < 1660 || &data[0..8] != b"ANDROID!" {
            return Err("sin cabecera ANDROID!".into());
        }
        let mut b = Boot { data, kernel_size: 0, ramdisk_size: 0, second_size: 0, page: 0, header_ver: 0, recovery_dtbo_size: 0, recovery_dtbo_off: 0, dtb_size: 0 };
        b.kernel_size = b.u32(8) as usize;
        b.ramdisk_size = b.u32(16) as usize;
        b.second_size = b.u32(24) as usize;
        b.page = b.u32(36) as usize;
        b.header_ver = b.u32(40);
        if b.header_ver > 2 {
            return Err(format!("cabecera boot v{} no soportada", b.header_ver));
        }
        if ![512, 1024, 2048, 4096, 8192, 16384].contains(&b.page) {
            return Err(format!("page_size raro: {}", b.page));
        }
        if b.header_ver >= 1 {
            b.recovery_dtbo_size = b.u32(1632) as usize;
            b.recovery_dtbo_off = b.u32(1636) as usize + (b.u32(1640) as usize) * 4294967296;
        }
        if b.header_ver >= 2 {
            b.dtb_size = b.u32(1648) as usize;
        }
        Ok(b)
    }
    fn align(&self, n: usize) -> usize { (n + self.page - 1) / self.page * self.page }
    fn kernel_off(&self) -> usize { self.page }
    fn ramdisk_off(&self) -> usize { self.kernel_off() + self.align(self.kernel_size) }
    fn second_off(&self) -> usize { self.ramdisk_off() + self.align(self.ramdisk_size) }
    fn dtbo_off(&self) -> usize { self.second_off() + self.align(self.second_size) }
    fn dtb_off(&self) -> usize { self.dtbo_off() + self.align(self.recovery_dtbo_size) }
    fn image_end(&self) -> usize { self.dtb_off() + self.align(self.dtb_size) }
    fn section(&self, name: &str) -> Result<&[u8], String> {
        let (off, size) = match name {
            "kernel" => (self.kernel_off(), self.kernel_size),
            "ramdisk" => (self.ramdisk_off(), self.ramdisk_size),
            "second" => (self.second_off(), self.second_size),
            "recovery_dtbo" => (self.dtbo_off(), self.recovery_dtbo_size),
            "dtb" => (self.dtb_off(), self.dtb_size),
            _ => return Err(format!("sección desconocida {name}")),
        };
        if off + size > self.data.len() {
            return Err(format!("sección {name} fuera de la imagen"));
        }
        Ok(&self.data[off..off + size])
    }
    fn cmdline(&self) -> String {
        let c = &self.data[64..64 + 512];
        let end = c.iter().position(|&x| x == 0).unwrap_or(512);
        String::from_utf8_lossy(&c[..end]).to_string()
    }
    fn extra_cmdline(&self) -> String {
        let c = &self.data[608..608 + 1024];
        let end = c.iter().position(|&x| x == 0).unwrap_or(1024);
        String::from_utf8_lossy(&c[..end]).to_string()
    }
    fn trailer(&self) -> bool {
        let end = self.image_end();
        end + 16 <= self.data.len() && &self.data[end..end + 16] == b"SEANDROIDENFORCE"
    }
}

fn format_of(data: &[u8]) -> &'static str {
    if data.len() >= 2 && data[0] == 0x1f && data[1] == 0x8b { return "gzip"; }
    if data.len() >= 4 && data[0..4] == [0x04, 0x22, 0x4d, 0x18] { return "lz4-frame"; }
    if data.len() >= 4 && data[0..4] == [0x02, 0x21, 0x4c, 0x18] { return "lz4-legacy"; }
    if data.len() >= 6 && data[0..6] == [0xfd, b'7', b'z', b'X', b'Z', 0] { return "xz"; }
    if data.len() >= 60 && &data[56..60] == b"ARM\x64" { return "arm64-image"; }
    if data.len() >= 6 && &data[0..6] == b"070701" { return "cpio-newc"; }
    "desconocido"
}

fn diag(path: &str) -> Result<(), String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let b = Boot::parse(data)?;
    println!("boot_header_version={}", b.header_ver);
    println!("page={} kernel={} ramdisk={} second={} recovery_dtbo={} dtb={}", b.page, b.kernel_size, b.ramdisk_size, b.second_size, b.recovery_dtbo_size, b.dtb_size);
    println!("cmdline={}", b.cmdline());
    println!("extra_cmdline={}", b.extra_cmdline());
    println!("trailer_seandroidenforce={}", b.trailer());
    for name in ["kernel", "ramdisk", "second", "recovery_dtbo", "dtb"] {
        if let Ok(sec) = b.section(name) {
            if sec.is_empty() { continue; }
            println!("{name}_format={}", format_of(sec));
            println!("{name}_skip_initramfs={}", count_occurrences(sec, b"skip_initramfs"));
            println!("{name}_want_initramfs={}", count_occurrences(sec, b"want_initramfs"));
            if name == "kernel" {
                for (pname, from, _) in patches() {
                    println!("kernel_patch_{}={}", pname.split('-').next().unwrap(), count_occurrences(sec, &from));
                }
            }
        }
    }
    println!("cmdline_skip_initramfs={}", b.cmdline().contains("skip_initramfs") || b.extra_cmdline().contains("skip_initramfs"));
    Ok(())
}

fn patch(boot_path: &str, ramdisk_path: &str, out_path: &str, part_size: usize, kernel_path: Option<&str>) -> Result<(), String> {
    let data = std::fs::read(boot_path).map_err(|e| e.to_string())?;
    let b = Boot::parse(data)?;
    if b.image_end() > b.data.len() {
        return Err("secciones más allá de la imagen leída".into());
    }
    if b.recovery_dtbo_size > 0 && b.recovery_dtbo_off != b.dtbo_off() {
        return Err(format!("recovery_dtbo_offset cabecera {} != calculado {}", b.recovery_dtbo_off, b.dtbo_off()));
    }
    let mut kernel = match kernel_path {
        Some(p) => std::fs::read(p).map_err(|e| e.to_string())?,
        None => b.section("kernel")?.to_vec(),
    };
    let ramdisk = std::fs::read(ramdisk_path).map_err(|e| e.to_string())?;
    let second = b.section("second")?.to_vec();
    let mut dtbo = b.section("recovery_dtbo")?.to_vec();
    let mut dtb = b.section("dtb")?.to_vec();
    println!("kernel_format={} ramdisk_nuevo_format={}", format_of(&kernel), format_of(&ramdisk));
    let n = hexpatch(&mut kernel, "kernel") + hexpatch(&mut dtb, "dtb") + hexpatch(&mut dtbo, "recovery_dtbo");
    println!("hexpatch_total={n}");
    if count_occurrences(&kernel, b"skip_initramfs") > 0 {
        println!("AVISO: queda skip_initramfs en el kernel (¿comprimido sin descomprimir?)");
    }
    // Cabecera: copiar la primera página y parchear campos.
    let mut header = b.data[..b.page].to_vec();
    // cmdline + extra_cmdline: skip -> want y selinux permisivo.
    for (off, len) in [(64usize, 512usize), (608usize, 1024usize)] {
        let field = &mut header[off..off + len];
        let mut i = 0;
        while i + 14 <= len {
            if &field[i..i + 14] == b"skip_initramfs" {
                field[i..i + 14].copy_from_slice(b"want_initramfs");
                println!("cmdline: skip_initramfs -> want_initramfs");
            }
            i += 1;
        }
    }
    let cmd = b.cmdline();
    println!("cmdline_original={cmd}");
    if cmd.contains("init=") {
        println!("AVISO: cmdline trae init=; el kernel podría no ejecutar /init del ramdisk");
    }
    if !cmd.contains("androidboot.selinux=permissive") {
        let add = b" androidboot.selinux=permissive";
        let field = &mut header[64..64 + 512];
        let end = field.iter().position(|&x| x == 0).unwrap_or(512);
        if end + add.len() < 512 {
            field[end..end + add.len()].copy_from_slice(add);
            println!("cmdline: añadido androidboot.selinux=permissive");
        } else {
            println!("cmdline llena: no cabe androidboot.selinux=permissive");
        }
    }
    let put_u32 = |h: &mut [u8], off: usize, v: u32| h[off..off + 4].copy_from_slice(&v.to_le_bytes());
    put_u32(&mut header, 8, kernel.len() as u32);
    put_u32(&mut header, 16, ramdisk.len() as u32);
    let align = |n: usize| (n + b.page - 1) / b.page * b.page;
    let new_dtbo_off = b.page + align(kernel.len()) + align(ramdisk.len()) + align(second.len());
    if b.recovery_dtbo_size > 0 {
        put_u32(&mut header, 1636, (new_dtbo_off & 0xffff_ffff) as u32);
        put_u32(&mut header, 1640, (new_dtbo_off >> 32) as u32);
    }
    // id SHA-1 como mkbootimg: cada sección seguida de su tamaño u32 LE.
    let mut sha = Sha1::new();
    let feed = |sha: &mut Sha1, sec: &[u8]| {
        sha.update(sec);
        sha.update(&(sec.len() as u32).to_le_bytes());
    };
    feed(&mut sha, &kernel);
    feed(&mut sha, &ramdisk);
    feed(&mut sha, &second);
    if b.header_ver >= 1 { feed(&mut sha, &dtbo); }
    if b.header_ver >= 2 { feed(&mut sha, &dtb); }
    let id = sha.finish();
    header[576..576 + 32].fill(0);
    header[576..576 + 20].copy_from_slice(&id);
    // Montar imagen.
    let mut out = Vec::new();
    out.extend_from_slice(&header);
    for sec in [&kernel, &ramdisk, &second, &dtbo, &dtb] {
        out.extend_from_slice(sec);
        let pad = align(sec.len()) - sec.len();
        out.resize(out.len() + pad, 0);
    }
    if b.trailer() {
        out.extend_from_slice(b"SEANDROIDENFORCE");
    }
    if out.len() > part_size {
        return Err(format!("imagen nueva {} no cabe en la partición {}", out.len(), part_size));
    }
    std::fs::write(out_path, &out).map_err(|e| e.to_string())?;
    println!("boot v{} page={} kernel={} ramdisk={}->{} second={} recovery_dtbo={} dtb={}", b.header_ver, b.page, b.kernel_size, b.ramdisk_size, ramdisk.len(), second.len(), dtbo.len(), dtb.len());
    println!("repack OK: {} bytes (partición {})", out.len(), part_size);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let run = || -> Result<(), String> {
        match args.get(1).map(|s| s.as_str()) {
            Some("diag") => diag(args.get(2).ok_or("uso: diag <boot.img>")?),
            Some("extract") => {
                let data = std::fs::read(args.get(2).ok_or("uso: extract <boot> <sección> <salida>")?).map_err(|e| e.to_string())?;
                let b = Boot::parse(data)?;
                let sec = b.section(args.get(3).ok_or("falta sección")?)?.to_vec();
                std::fs::write(args.get(4).ok_or("falta salida")?, &sec).map_err(|e| e.to_string())?;
                println!("extraído {}: {} bytes formato={}", args[3], sec.len(), format_of(&sec));
                Ok(())
            }
            Some("hexpatch-file") => {
                let p = args.get(2).ok_or("uso: hexpatch-file <archivo>")?;
                let mut data = std::fs::read(p).map_err(|e| e.to_string())?;
                println!("formato={}", format_of(&data));
                let n = hexpatch(&mut data, "archivo");
                std::fs::write(p, &data).map_err(|e| e.to_string())?;
                println!("hexpatch_total={n}");
                Ok(())
            }
            Some("patch") => {
                let part: usize = args.get(5).ok_or("uso: patch <boot> <ramdisk> <salida> <partición> [kernel]")?
                    .parse().map_err(|_| "tamaño de partición inválido".to_string())?;
                patch(&args[2], &args[3], &args[4], part, args.get(6).map(|s| s.as_str()))
            }
            _ => Err("uso: bootpatch diag|extract|hexpatch-file|patch ...".into()),
        }
    };
    if let Err(e) = run() {
        eprintln!("ERROR bootpatch: {e}");
        exit(1);
    }
}
