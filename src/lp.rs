//! Lectura de la ranura 0 de super en el M11, sin A/B ni snapshots.
//! Formato y posiciones de AOSP fs_mgr/liblp (metadata_format.h y utility.cpp).

use android2_vm::sha256_digest;
use std::fs::File;
use std::os::unix::fs::FileExt;

const SECTOR: u64 = 512;
const METADATA: u64 = 3 * 4096; // Reserva inicial y dos copias de la geometría.

pub(super) struct Partition {
    pub name: String,
    /// Posición en super y longitud en bytes, en orden lógico.
    pub extents: Vec<(u64, u64)>,
}

// Solo se usan posiciones constantes en registros de tamaño ya validado.
fn word(record: &[u8], at: usize) -> u32 {
    let mut bytes = [0; 4];
    bytes.copy_from_slice(&record[at..at + 4]);
    u32::from_le_bytes(bytes)
}

fn wide(record: &[u8], at: usize) -> u64 {
    u64::from(word(record, at)) | (u64::from(word(record, at + 4)) << 32)
}

fn checksum(record: &mut [u8], at: usize) -> bool {
    let mut expected = [0; 32];
    expected.copy_from_slice(&record[at..at + 32]);
    record[at..at + 32].fill(0);
    sha256_digest(record) == expected
}

struct Geometry {
    slot_size: usize,
    stride: u64,
    block_size: u64,
}

fn geometry(file: &File, offset: u64, size: u64) -> Result<Geometry, String> {
    let mut g = [0; 52];
    file.read_exact_at(&mut g, offset)
        .map_err(|e| e.to_string())?;
    if word(&g, 0) != 0x616c4467 || word(&g, 4) != 52 || !checksum(&mut g, 8) {
        return Err("geometría LP inválida".into());
    }
    let slot_size = word(&g, 40) as usize;
    let slots = u64::from(word(&g, 44));
    let block_size = u64::from(word(&g, 48));
    // Cota local del init. No reservar memoria arbitraria a petición del disco.
    if !(512..=1024 * 1024).contains(&slot_size)
        || slot_size % 512 != 0
        || slots == 0
        || block_size < SECTOR
        || block_size % SECTOR != 0
    {
        return Err("dimensiones LP inválidas".into());
    }
    let stride = slots * slot_size as u64;
    if METADATA + 2 * stride > size {
        return Err("las dos copias LP no caben en super".into());
    }
    Ok(Geometry {
        slot_size,
        stride,
        block_size,
    })
}

fn metadata(file: &File, offset: u64, slot_size: usize) -> Result<Vec<u8>, String> {
    let mut slot = vec![0; slot_size];
    file.read_exact_at(&mut slot, offset)
        .map_err(|e| e.to_string())?;
    let version = word(&slot, 4);
    let header = word(&slot, 8) as usize;
    let minor = version >> 16;
    if word(&slot, 0) != 0x414c5030
        || version & 0xffff != 10
        || minor > 2
        || header != if minor == 2 { 256 } else { 128 }
    {
        return Err("firma, versión o cabecera LP incompatible".into());
    }
    let length = word(&slot, 44) as usize;
    if !checksum(&mut slot[..header], 12) || length > slot_size - header {
        return Err("cabecera LP dañada".into());
    }
    slot.truncate(header + length);
    if sha256_digest(&slot[header..]) != slot[48..80] {
        return Err("SHA-256 de tablas LP incorrecto".into());
    }
    Ok(slot)
}

fn tables(slot: &[u8]) -> Result<[&[u8]; 4], String> {
    let header = word(slot, 8) as usize;
    if header == 256 && word(slot, 128) != 0 {
        return Err("LP con A/B virtual u otros flags no soportados".into());
    }
    let data = &slot[header..];
    let mut tables = [&[][..]; 4];
    let mut ranges = [(0, 0); 4];
    for (i, width) in [52, 24, 48, 64].into_iter().enumerate() {
        let desc = 80 + 12 * i;
        let start = word(slot, desc) as usize;
        let count = word(slot, desc + 4) as usize;
        if word(slot, desc + 8) as usize != width
            || start > data.len()
            || count > (data.len() - start) / width
        {
            return Err(format!("descriptor LP {i} inválido"));
        }
        let end = start + count * width;
        ranges[i] = (start, end);
        tables[i] = &data[start..end];
    }
    // Los descriptores no imponen orden físico. Las tablas sí deben ser contiguas.
    ranges.sort_unstable();
    let mut cursor = 0;
    for (start, end) in ranges {
        if start != cursor {
            return Err("tablas LP solapadas o con huecos".into());
        }
        cursor = end;
    }
    if cursor != data.len() {
        return Err("longitud de tablas LP incorrecta".into());
    }
    Ok(tables)
}

fn name(record: &[u8]) -> Result<&str, String> {
    let text = std::str::from_utf8(&record[..36]).map_err(|_| "nombre LP ilegible")?;
    Ok(text.trim_end_matches('\0'))
}

pub(super) fn read(file: &File, size: u64) -> Result<Vec<Partition>, String> {
    let g = geometry(file, 4096, size).or_else(|_| geometry(file, 8192, size))?;
    // La copia de reserva de la ranura 0 sigue a TODAS las ranuras principales.
    let slot = metadata(file, METADATA, g.slot_size)
        .or_else(|_| metadata(file, METADATA + g.stride, g.slot_size))?;
    let [partitions, extents, groups, device] = tables(&slot)?;
    if device.len() != 64 || name(&device[24..])? != "super" || word(device, 60) != 0 {
        return Err("se requiere un único dispositivo LP super sin sufijo".into());
    }
    let first = wide(device, 0);
    let bytes = wide(device, 16);
    let sectors = bytes / SECTOR;
    if bytes > size
        || bytes % SECTOR != 0
        || first >= sectors
        || first < (METADATA + 2 * g.stride) / SECTOR
    {
        return Err("límites de super inválidos".into());
    }

    let mut result = Vec::<Partition>::new();
    let mut ranges = Vec::new();
    for p in partitions.chunks_exact(52) {
        let label = name(p)?;
        if !matches!(label, "vendor" | "system" | "odm" | "product") {
            continue;
        }
        let group = word(p, 48) as usize;
        if group >= groups.len() / 48
            || word(groups, 48 * group + 36) != 0
            || word(p, 36) & !1 != 0
            || result.iter().any(|part| part.name == label)
        {
            return Err(format!(
                "{label}: grupo, atributos o nombre LP incompatibles"
            ));
        }
        let start = word(p, 40) as usize;
        let count = word(p, 44) as usize;
        if count == 0 || start > extents.len() / 24 || count > extents.len() / 24 - start {
            return Err(format!("{label}: índices LP inválidos"));
        }
        let mut part = Partition {
            name: label.into(),
            extents: Vec::new(),
        };
        for e in extents[24 * start..24 * (start + count)].chunks_exact(24) {
            if word(e, 8) != 0 || word(e, 20) != 0 {
                return Err(format!("{label}: se requiere tramo lineal de super"));
            }
            let at = wide(e, 12);
            let n = wide(e, 0);
            if at < first
                || at >= sectors
                || n == 0
                || n > sectors - at
                || n * SECTOR % g.block_size != 0
            {
                return Err(format!("{label}: tramo LP fuera de límites o mal alineado"));
            }
            part.extents.push((at * SECTOR, n * SECTOR));
            ranges.push((at, at + n));
        }
        result.push(part);
    }
    if result.is_empty() {
        return Err("super sin vendor/system/odm/product de ranura única".into());
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err("tramos LP solapados".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: u64 = 128 * SECTOR;

    fn put(data: &mut [u8], at: usize, n: u32) {
        data[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }

    // Dos ranuras. Solo escribimos la geometría y los metadatos de reserva.
    // vendor tiene dos tramos, en orden físico inverso al lógico.
    fn image(modify: impl FnOnce(&mut [u8], &mut [u8])) -> File {
        let path = std::env::temp_dir().join(format!(
            "lp-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let file = File::create_new(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        file.set_len(SIZE).unwrap();
        let mut g = [0; 52];
        put(&mut g, 0, 0x616c4467);
        put(&mut g, 4, 52);
        put(&mut g, 40, 4096);
        put(&mut g, 44, 2);
        put(&mut g, 48, 4096);
        let sum = sha256_digest(&g);
        g[8..40].copy_from_slice(&sum);
        file.write_all_at(&g, 8192).unwrap();

        let mut h = [0; 128];
        let mut t = [0; 212];
        put(&mut h, 0, 0x414c5030);
        put(&mut h, 4, 10);
        put(&mut h, 8, 128);
        put(&mut h, 44, 212);
        for (i, n) in [0, 1, 52, 52, 2, 24, 100, 1, 48, 148, 1, 64]
            .into_iter()
            .enumerate()
        {
            put(&mut h, 80 + 4 * i, n);
        }
        t[..6].copy_from_slice(b"vendor");
        put(&mut t, 44, 2);
        put(&mut t, 52, 8);
        put(&mut t, 64, 96);
        put(&mut t, 76, 16);
        put(&mut t, 88, 64);
        put(&mut t, 148, 64);
        put(&mut t, 164, SIZE as u32);
        t[172..177].copy_from_slice(b"super");
        modify(&mut h, &mut t);
        h[48..80].copy_from_slice(&sha256_digest(&t));
        let sum = sha256_digest(&h);
        h[12..44].copy_from_slice(&sum);
        file.write_all_at(&h, 20480).unwrap();
        file.write_all_at(&t, 20480 + 128).unwrap();
        file
    }

    #[test]
    fn backup_and_logical_order() {
        let f = image(|_, _| {});
        let parts = read(&f, SIZE).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].name, "vendor");
        assert_eq!(parts[0].extents, [(49152, 4096), (32768, 8192)]);
        assert!(read(&f, SIZE - SECTOR).is_err());
    }

    #[test]
    fn primary_v10_2_rejects_virtual_ab_even_with_older_backup() {
        let f = image(|_, _| {});
        let mut h = [0; 256];
        let mut tables = [0; 212];
        f.read_exact_at(&mut h[..128], 20480).unwrap();
        f.read_exact_at(&mut tables, 20480 + 128).unwrap();
        f.write_all_at(&tables, METADATA + 256).unwrap();
        put(&mut h, 4, (2 << 16) | 10);
        put(&mut h, 8, 256);
        for flags in [0, 1] {
            put(&mut h, 128, flags);
            h[12..44].fill(0);
            let sum = sha256_digest(&h);
            h[12..44].copy_from_slice(&sum);
            f.write_all_at(&h, METADATA).unwrap();
            assert_eq!(read(&f, SIZE).is_ok(), flags == 0);
        }
    }

    #[test]
    fn verifies_each_digest() {
        for at in [8192 + 8, 20480 + 12, 20480 + 128 + 36] {
            let f = image(|_, _| {});
            let mut byte = [0];
            f.read_exact_at(&mut byte, at).unwrap();
            f.write_all_at(&[byte[0] ^ 1], at).unwrap();
            assert!(read(&f, SIZE).is_err());
        }
    }

    #[test]
    fn rejects_invalid_layout_even_with_valid_digests() {
        for (at, n) in [(4, 11), (8, 256), (92, 0), (96, u32::MAX), (100, 20)] {
            assert!(read(&image(|h, _| put(h, at, n)), SIZE).is_err());
        }
        for (at, n) in [
            (36, 8),
            (40, u32::MAX),
            (44, 3),
            (48, 1),
            (52, 0),
            (60, 1),
            (64, 48),
            (64, 64),
            (64, 128),
            (72, 1),
            (148, 0),
        ] {
            assert!(read(&image(|_, t| put(t, at, n)), SIZE).is_err());
        }
    }
}
