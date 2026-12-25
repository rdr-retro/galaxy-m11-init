//! DEFLATE (RFC 1951) para APK, ZIP y PNG, sobre `miniz_oxide`.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InflateError {
    Truncated,
    BadCode,
}

impl std::fmt::Display for InflateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InflateError::Truncated => write!(f, "deflate stream truncated"),
            InflateError::BadCode => write!(f, "invalid huffman code in deflate stream"),
        }
    }
}
impl std::error::Error for InflateError {}

/// Inflate a raw DEFLATE stream (ZIP method 8). `expected` is only a size hint.
pub fn inflate(data: &[u8], expected: usize) -> Result<Vec<u8>, InflateError> {
    use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};
    use miniz_oxide::inflate::TINFLStatus;
    let mut state = Box::<DecompressorOxide>::default();
    // Se escribe directamente en el destino, sin ventana intermedia.
    let mut out = vec![0u8; expected.max(64)];
    let (mut from, mut to) = (0, 0);
    loop {
        let flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
        let (status, read, written) = decompress(&mut state, &data[from..], &mut out, to, flags);
        from += read;
        to += written;
        match status {
            TINFLStatus::Done => {
                out.truncate(to);
                return Ok(out);
            }
            TINFLStatus::HasMoreOutput => {
                let grown = out.len() + out.len() / 2 + 1024;
                out.resize(grown, 0);
            }
            TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => return Err(InflateError::Truncated),
            _ => return Err(InflateError::BadCode),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_errors() {
        let text: Vec<u8> = (0..70_000u32).flat_map(|i| (i % 251 * (i / 97)).to_le_bytes()).collect();
        let packed = miniz_oxide::deflate::compress_to_vec(&text, 6);
        assert_eq!(inflate(&packed, text.len()).unwrap(), text);
        // La pista de tamaño puede quedarse corta.
        assert_eq!(inflate(&packed, 0).unwrap(), text);
        assert_eq!(inflate(&packed[..packed.len() / 2], text.len()), Err(InflateError::Truncated));
        // Bloque de tipo 3, que no existe.
        assert_eq!(inflate(&[0x07, 0, 0], 8), Err(InflateError::BadCode));
    }
}
