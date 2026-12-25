//! java.nio subset used by modern apps (WhatsApp's FastXmlSerializer,
//! OkHttp/Okio, SQLite helpers): CharBuffer construction and access,
//! Charset encoders/decoders with CoderResult, CodingErrorAction, and
//! FileChannel over FileInputStream / FileOutputStream / RandomAccessFile.
//!
//! Buffers reuse the VM's `RustByteBuffer` (a CharBuffer is the scale-2
//! view the ByteBuffer code already understands), so flip/clear/position
//! keep working through the existing ByteBuffer natives.

use super::*;
use std::io::{Read, Seek, SeekFrom, Write};

const CHARSET: &str = "Ljava/nio/charset/Charset;";
const ENCODER: &str = "Ljava/nio/charset/CharsetEncoder;";
const DECODER: &str = "Ljava/nio/charset/CharsetDecoder;";
const CODER_RESULT: &str = "Ljava/nio/charset/CoderResult;";
const ERROR_ACTION: &str = "Ljava/nio/charset/CodingErrorAction;";
const CHAR_BUFFER: &str = "Ljava/nio/CharBuffer;";
const BYTE_BUFFER: &str = "Ljava/nio/ByteBuffer;";
const FILE_CHANNEL: &str = "Ljava/nio/channels/FileChannel;";
const CHANNELS: &str = "Ljava/nio/channels/Channels;";
/// Canal hecho con `Channels.newChannel` y flujos hechos con un canal.
const STREAM_CHANNEL: &str = "Ljava/nio/channels/Channels$StreamChannel;";
const CHANNEL_INPUT: &str = "Ljava/nio/channels/Channels$ChannelInput;";
const CHANNEL_OUTPUT: &str = "Ljava/nio/channels/Channels$ChannelOutput;";
const TRANSFER: usize = 64 * 1024;
const STR: &str = "Ljava/lang/String;";
const MAP_MODE: &str = "Ljava/nio/channels/FileChannel$MapMode;";
const MAPPED: &str = "Ljava/nio/MappedByteBuffer;";

fn nm(name: &str, sig: &str) -> MethodInfo {
    MethodInfo {
        name: name.to_string(),
        access_flags: 0x0001,
        signature: sig.to_string(),
        kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
    }
}

fn sm(name: &str, sig: &str) -> MethodInfo {
    MethodInfo { access_flags: 0x0009, ..nm(name, sig) }
}

/// Supported charsets by canonical name.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Cs {
    #[default]
    Utf8,
    Latin1,
    Ascii,
    Utf16Be,
    Utf16Le,
}

impl Cs {
    pub(crate) fn of(name: &str) -> Cs {
        match name.to_ascii_uppercase().replace('_', "-").as_str() {
            "ISO-8859-1" | "LATIN1" | "ISO8859-1" => Cs::Latin1,
            "US-ASCII" | "ASCII" => Cs::Ascii,
            "UTF-16BE" | "UTF-16" => Cs::Utf16Be,
            "UTF-16LE" => Cs::Utf16Le,
            _ => Cs::Utf8,
        }
    }

    fn max_bytes(self) -> f32 {
        match self {
            Cs::Utf8 => 3.0,
            Cs::Latin1 | Cs::Ascii => 1.0,
            Cs::Utf16Be | Cs::Utf16Le => 2.0,
        }
    }

    /// Encode one code point (UTF-16 units already joined).
    fn encode(self, cp: u32, out: &mut Vec<u8>) {
        match self {
            Cs::Utf8 => {
                let c = char::from_u32(cp).unwrap_or('\u{fffd}');
                let mut b = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            }
            Cs::Latin1 => out.push(if cp <= 0xff { cp as u8 } else { b'?' }),
            Cs::Ascii => out.push(if cp <= 0x7f { cp as u8 } else { b'?' }),
            Cs::Utf16Be | Cs::Utf16Le => {
                let c = char::from_u32(cp).unwrap_or('\u{fffd}');
                let mut u = [0u16; 2];
                for unit in c.encode_utf16(&mut u) {
                    let b = if self == Cs::Utf16Be { unit.to_be_bytes() } else { unit.to_le_bytes() };
                    out.extend_from_slice(&b);
                }
            }
        }
    }
}

impl Vm {
    /// Classes and statics of the NIO subset (called after the
    /// bootstrap/framework registration; replaces the declared stubs).
    pub(crate) fn register_nio(&mut self) {
        let put = |vm: &mut Vm, desc: &str, sup: &str, methods: Vec<MethodInfo>| {
            let entry = vm.classes.entry(desc.to_string()).or_insert_with(|| ClassInfo {
                descriptor: desc.to_string(),
                superclass: Some(sup.to_string()),
                static_fields: Vec::new(),
                instance_fields: Vec::new(),
                methods: Vec::new(),
            });
            for m in methods {
                entry.methods.retain(|e| !(e.name == m.name && e.signature == m.signature));
                entry.methods.push(m);
            }
        };
        put(self, CHARSET, "Ljava/lang/Object;", vec![
            nm("newEncoder", "()Ljava/nio/charset/CharsetEncoder;"),
            nm("newDecoder", "()Ljava/nio/charset/CharsetDecoder;"),
            nm("encode", "(Ljava/lang/String;)Ljava/nio/ByteBuffer;"),
            nm("encode", "(Ljava/nio/CharBuffer;)Ljava/nio/ByteBuffer;"),
            nm("decode", "(Ljava/nio/ByteBuffer;)Ljava/nio/CharBuffer;"),
            nm("canEncode", "()Z"),
            sm("isSupported", "(Ljava/lang/String;)Z"),
        ]);
        let coder_common = |prefix: &str| vec![
            nm("charset", "()Ljava/nio/charset/Charset;"),
            nm("onMalformedInput", &format!("(Ljava/nio/charset/CodingErrorAction;){prefix}")),
            nm("onUnmappableCharacter", &format!("(Ljava/nio/charset/CodingErrorAction;){prefix}")),
            nm("reset", &format!("(){prefix}")),
            nm("malformedInputAction", "()Ljava/nio/charset/CodingErrorAction;"),
            nm("unmappableCharacterAction", "()Ljava/nio/charset/CodingErrorAction;"),
        ];
        let mut enc = coder_common(ENCODER);
        enc.extend([
            nm("encode", "(Ljava/nio/CharBuffer;Ljava/nio/ByteBuffer;Z)Ljava/nio/charset/CoderResult;"),
            nm("encode", "(Ljava/nio/CharBuffer;)Ljava/nio/ByteBuffer;"),
            nm("flush", "(Ljava/nio/ByteBuffer;)Ljava/nio/charset/CoderResult;"),
            nm("maxBytesPerChar", "()F"),
            nm("averageBytesPerChar", "()F"),
            nm("canEncode", "(C)Z"),
            nm("canEncode", "(Ljava/lang/CharSequence;)Z"),
        ]);
        put(self, ENCODER, "Ljava/lang/Object;", enc);
        let mut dec = coder_common(DECODER);
        dec.extend([
            nm("decode", "(Ljava/nio/ByteBuffer;Ljava/nio/CharBuffer;Z)Ljava/nio/charset/CoderResult;"),
            nm("decode", "(Ljava/nio/ByteBuffer;)Ljava/nio/CharBuffer;"),
            nm("flush", "(Ljava/nio/CharBuffer;)Ljava/nio/charset/CoderResult;"),
            nm("maxCharsPerByte", "()F"),
            nm("averageCharsPerByte", "()F"),
        ]);
        put(self, DECODER, "Ljava/lang/Object;", dec);
        put(self, CODER_RESULT, "Ljava/lang/Object;", vec![
            sm("<clinit>", "()V"),
            nm("isUnderflow", "()Z"),
            nm("isOverflow", "()Z"),
            nm("isError", "()Z"),
            nm("isMalformed", "()Z"),
            nm("isUnmappable", "()Z"),
            nm("length", "()I"),
            nm("throwException", "()V"),
            nm("toString", "()Ljava/lang/String;"),
            sm("malformedForLength", "(I)Ljava/nio/charset/CoderResult;"),
            sm("unmappableForLength", "(I)Ljava/nio/charset/CoderResult;"),
        ]);
        put(self, ERROR_ACTION, "Ljava/lang/Object;", vec![
            sm("<clinit>", "()V"),
            nm("toString", "()Ljava/lang/String;"),
        ]);
        put(self, CHAR_BUFFER, BYTE_BUFFER, vec![
            sm("wrap", "([C)Ljava/nio/CharBuffer;"),
            sm("wrap", "([CII)Ljava/nio/CharBuffer;"),
            sm("wrap", "(Ljava/lang/CharSequence;)Ljava/nio/CharBuffer;"),
            sm("wrap", "(Ljava/lang/CharSequence;II)Ljava/nio/CharBuffer;"),
            sm("allocate", "(I)Ljava/nio/CharBuffer;"),
            nm("get", "()C"),
            nm("get", "(I)C"),
            nm("get", "([C)Ljava/nio/CharBuffer;"),
            nm("get", "([CII)Ljava/nio/CharBuffer;"),
            nm("put", "(C)Ljava/nio/CharBuffer;"),
            nm("put", "(IC)Ljava/nio/CharBuffer;"),
            nm("put", "(Ljava/lang/String;)Ljava/nio/CharBuffer;"),
            nm("put", "([C)Ljava/nio/CharBuffer;"),
            nm("put", "([CII)Ljava/nio/CharBuffer;"),
            nm("toString", "()Ljava/lang/String;"),
            nm("length", "()I"),
            nm("charAt", "(I)C"),
            nm("array", "()[C"),
            nm("hasArray", "()Z"),
            nm("subSequence", "(II)Ljava/lang/CharSequence;"),
        ]);
        put(self, FILE_CHANNEL, "Ljava/lang/Object;", vec![
            nm("write", "(Ljava/nio/ByteBuffer;)I"),
            nm("write", "(Ljava/nio/ByteBuffer;J)I"),
            nm("read", "(Ljava/nio/ByteBuffer;)I"),
            nm("read", "(Ljava/nio/ByteBuffer;J)I"),
            nm("size", "()J"),
            nm("position", "()J"),
            nm("position", "(J)Ljava/nio/channels/FileChannel;"),
            nm("truncate", "(J)Ljava/nio/channels/FileChannel;"),
            nm("force", "(Z)V"),
            nm("close", "()V"),
            nm("isOpen", "()Z"),
            nm("transferTo", "(JJLjava/nio/channels/WritableByteChannel;)J"),
            nm("transferFrom", "(Ljava/nio/channels/ReadableByteChannel;JJ)J"),
            nm("map", "(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;"),
            nm("tryLock", "()Ljava/nio/channels/FileLock;"),
            nm("lock", "()Ljava/nio/channels/FileLock;"),
        ]);
        put(self, CHANNELS, "Ljava/lang/Object;", vec![
            sm("newChannel", "(Ljava/io/InputStream;)Ljava/nio/channels/ReadableByteChannel;"),
            sm("newChannel", "(Ljava/io/OutputStream;)Ljava/nio/channels/WritableByteChannel;"),
            sm("newInputStream", "(Ljava/nio/channels/ReadableByteChannel;)Ljava/io/InputStream;"),
            sm("newOutputStream", "(Ljava/nio/channels/WritableByteChannel;)Ljava/io/OutputStream;"),
        ]);
        put(self, STREAM_CHANNEL, "Ljava/lang/Object;", vec![
            nm("read", "(Ljava/nio/ByteBuffer;)I"),
            nm("write", "(Ljava/nio/ByteBuffer;)I"),
            nm("close", "()V"),
            nm("isOpen", "()Z"),
        ]);
        put(self, CHANNEL_INPUT, "Ljava/io/InputStream;", vec![
            nm("read", "()I"), nm("read", "([B)I"), nm("read", "([BII)I"), nm("close", "()V"),
        ]);
        put(self, CHANNEL_OUTPUT, "Ljava/io/OutputStream;", vec![
            nm("write", "(I)V"), nm("write", "([B)V"), nm("write", "([BII)V"), nm("flush", "()V"), nm("close", "()V"),
        ]);
        put(self, MAP_MODE, "Ljava/lang/Object;", vec![
            sm("<clinit>", "()V"),
            nm("toString", "()Ljava/lang/String;"),
        ]);
        put(self, MAPPED, BYTE_BUFFER, vec![
            nm("force", "()Ljava/nio/MappedByteBuffer;"),
            nm("load", "()Ljava/nio/MappedByteBuffer;"),
            nm("isLoaded", "()Z"),
        ]);
        put(self, "Ljava/nio/channels/FileLock;", "Ljava/lang/Object;", vec![
            nm("release", "()V"),
            nm("close", "()V"),
            nm("isValid", "()Z"),
        ]);
        // InputStream.skip(long): native streams advance their cursor;
        // DEX subclasses fall back to read(), like the JDK default.
        if let Some(c) = self.classes.get_mut("Ljava/io/InputStream;") {
            if !c.methods.iter().any(|m| m.name == "skip") {
                c.methods.push(nm("skip", "(J)J"));
            }
        }
        for owner in ["Ljava/io/FileInputStream;", "Ljava/io/FileOutputStream;", "Ljava/io/RandomAccessFile;"] {
            put(self, owner, "Ljava/lang/Object;", vec![nm("getChannel", "()Ljava/nio/channels/FileChannel;")]);
        }
    }

    /// Dispatch for the NIO subset; None when the call is not ours.
    pub(crate) fn nio_dispatch(
        &mut self,
        declaring: &str,
        name: &str,
        sig: &str,
        args: &[u32],
    ) -> Option<Result<Outcome, VmError>> {
        let recv = args.first().copied().unwrap_or(0);
        let r = match declaring {
            CHARSET if matches!(name, "newEncoder" | "newDecoder" | "encode" | "decode" | "canEncode" | "isSupported") => {
                self.nio_charset(name, sig, args)
            }
            ENCODER | DECODER => self.nio_coder(declaring, name, sig, args),
            CODER_RESULT => self.nio_coder_result(name, args),
            ERROR_ACTION | MAP_MODE => {
                let names: &[&str] = if declaring == MAP_MODE { &["READ_ONLY", "READ_WRITE", "PRIVATE"] } else { &["IGNORE", "REPLACE", "REPORT"] };
                if name == "<clinit>" {
                    for f in names {
                        let h = match self.alloc_object(declaring) {
                            Ok(h) => h,
                            Err(e) => return Some(Err(e)),
                        };
                        let s = self.alloc_string(f);
                        self.set_obj_field(h, declaring, "a2:name", STR, s);
                        self.set_static(declaring, f, declaring, h);
                    }
                    Ok(Outcome::ReturnVoid)
                } else {
                    Ok(Outcome::ReturnObject(self.obj_field(recv, declaring, "a2:name", STR)))
                }
            }
            MAPPED => Ok(match name {
                "isLoaded" => Outcome::ReturnInt(1),
                "force" => {
                    // READ_WRITE mappings are copies: write them back.
                    let p = self.obj_field(recv, MAPPED, "a2:path", STR);
                    if p != 0 {
                        let path = self.string_value(p).unwrap_or("").to_string();
                        let off = self.obj_field(recv, MAPPED, "a2:offset", "I") as u64;
                        if let Some(ObjectKind::RustByteBuffer { data, .. }) = self.object(recv).map(|o| &o.kind) {
                            let data = data.clone();
                            if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&path) {
                                let _ = f.seek(SeekFrom::Start(off)).and_then(|_| f.write_all(&data));
                            }
                        }
                    }
                    Outcome::ReturnObject(recv)
                }
                _ => Outcome::ReturnObject(recv),
            }),
            "Ljava/io/InputStream;" if name == "skip" => self.input_stream_skip(args),
            CHAR_BUFFER => self.nio_char_buffer(name, sig, args),
            CHANNELS | STREAM_CHANNEL | CHANNEL_INPUT | CHANNEL_OUTPUT => self.nio_channels(declaring, name, sig, args),
            FILE_CHANNEL if name.starts_with("transfer") => self.nio_transfer(name, args),
            FILE_CHANNEL => self.nio_file_channel(name, sig, args),
            "Ljava/nio/channels/FileLock;" => Ok(match name {
                "isValid" => Outcome::ReturnInt(1),
                _ => Outcome::ReturnVoid,
            }),
            _ if name == "getChannel" && sig == "()Ljava/nio/channels/FileChannel;" => {
                let ch = match self.alloc_object(FILE_CHANNEL) {
                    Ok(h) => h,
                    Err(e) => return Some(Err(e)),
                };
                self.set_obj_field(ch, FILE_CHANNEL, "a2:owner", "Ljava/lang/Object;", recv);
                Ok(Outcome::ReturnObject(ch))
            }
            _ => return None,
        };
        Some(r)
    }

    fn input_stream_skip(&mut self, args: &[u32]) -> Result<Outcome, VmError> {
        let recv = args.first().copied().unwrap_or(0);
        let n = (args.get(1).copied().unwrap_or(0) as u64 | ((args.get(2).copied().unwrap_or(0) as u64) << 32)) as i64;
        if n <= 0 {
            return Ok(Outcome::ReturnWide(0));
        }
        if let Some(obj) = self.heap.get_mut(recv.wrapping_sub(1) as usize) {
            if let ObjectKind::InputStream { data, pos } = &mut obj.kind {
                let k = (n as usize).min(data.len().saturating_sub(*pos));
                *pos += k;
                return Ok(Outcome::ReturnWide(k as i64));
            }
        }
        let chunk = (n as usize).min(8192);
        let buf = self.alloc_array("[B", chunk)?;
        let mut left = n;
        while left > 0 {
            let want = (left as usize).min(chunk) as u32;
            match self.call_instance(recv, "read", "([BII)I", &[recv, buf, 0, want])? {
                Outcome::ReturnInt(r) if r > 0 => left -= r as i64,
                _ => break,
            }
        }
        Ok(Outcome::ReturnWide(n - left))
    }

    pub(crate) fn charset_of(&mut self, cs: u32) -> Cs {
        let h = self.obj_field(cs, CHARSET, "mName", STR);
        let name = if h != 0 {
            self.string_value(h).unwrap_or("UTF-8").to_string()
        } else {
            match self.call_instance(cs, "name", "()Ljava/lang/String;", &[cs]) {
                Ok(Outcome::ReturnObject(s)) => self.string_value(s).unwrap_or("UTF-8").to_string(),
                _ => "UTF-8".into(),
            }
        };
        Cs::of(&name)
    }

    fn nio_charset(&mut self, name: &str, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let recv = args.first().copied().unwrap_or(0);
        match name {
            "isSupported" => {
                let n = args.first().and_then(|h| self.string_value(*h)).unwrap_or("").to_ascii_uppercase();
                let ok = matches!(n.replace('_', "-").as_str(),
                    "UTF-8" | "UTF8" | "ISO-8859-1" | "LATIN1" | "US-ASCII" | "ASCII" | "UTF-16" | "UTF-16BE" | "UTF-16LE");
                Ok(Outcome::ReturnInt(ok as i32))
            }
            "canEncode" => Ok(Outcome::ReturnInt(1)),
            "newEncoder" | "newDecoder" => {
                let class = if name == "newEncoder" { ENCODER } else { DECODER };
                let h = self.alloc_object(class)?;
                self.set_obj_field(h, class, "a2:charset", "Ljava/lang/Object;", recv);
                Ok(Outcome::ReturnObject(h))
            }
            "encode" => {
                let cs = self.charset_of(recv);
                let units: Vec<u16> = if sig.starts_with("(Ljava/lang/String;") {
                    self.string_value(args.get(1).copied().unwrap_or(0)).unwrap_or("").encode_utf16().collect()
                } else {
                    self.char_buffer_take(args.get(1).copied().unwrap_or(0))?
                };
                let out = encode_units(cs, &units, true).0;
                let n = out.len();
                Ok(Outcome::ReturnObject(self.new_byte_buffer(BYTE_BUFFER, out, 0, n, false, 1)))
            }
            _ => {
                // decode(ByteBuffer) -> CharBuffer
                let cs = self.charset_of(recv);
                let bb = args.get(1).copied().unwrap_or(0);
                let (data, pos, limit, le, scale) = self.bb_take(bb, 0)?;
                let bytes = data[pos * scale..(limit * scale).min(data.len())].to_vec();
                self.bb_store(bb, data, limit, limit, le, scale, 0)?;
                let units = decode_bytes(cs, &bytes);
                Ok(Outcome::ReturnObject(self.new_char_buffer(&units)))
            }
        }
    }

    fn coder_result(&mut self, kind: &str, len: i32) -> Result<u32, VmError> {
        if matches!(kind, "UNDERFLOW" | "OVERFLOW") {
            let cur = self.get_static(CODER_RESULT, kind, CODER_RESULT);
            if cur != 0 {
                return Ok(cur);
            }
        }
        let h = self.alloc_object(CODER_RESULT)?;
        let s = self.alloc_string(kind);
        self.set_obj_field(h, CODER_RESULT, "a2:kind", STR, s);
        self.set_obj_field(h, CODER_RESULT, "a2:length", "I", len as u32);
        if matches!(kind, "UNDERFLOW" | "OVERFLOW") {
            self.set_static(CODER_RESULT, kind, CODER_RESULT, h);
        }
        Ok(h)
    }

    fn nio_coder_result(&mut self, name: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let recv = args.first().copied().unwrap_or(0);
        if name == "<clinit>" {
            self.coder_result("UNDERFLOW", 0)?;
            self.coder_result("OVERFLOW", 0)?;
            return Ok(Outcome::ReturnVoid);
        }
        if name == "malformedForLength" || name == "unmappableForLength" {
            let kind = if name.starts_with("malformed") { "MALFORMED" } else { "UNMAPPABLE" };
            return Ok(Outcome::ReturnObject(self.coder_result(kind, args.first().copied().unwrap_or(1) as i32)?));
        }
        let h = self.obj_field(recv, CODER_RESULT, "a2:kind", STR);
        let kind = self.string_value(h).unwrap_or("UNDERFLOW").to_string();
        Ok(match name {
            "isUnderflow" => Outcome::ReturnInt((kind == "UNDERFLOW") as i32),
            "isOverflow" => Outcome::ReturnInt((kind == "OVERFLOW") as i32),
            "isError" => Outcome::ReturnInt(matches!(kind.as_str(), "MALFORMED" | "UNMAPPABLE") as i32),
            "isMalformed" => Outcome::ReturnInt((kind == "MALFORMED") as i32),
            "isUnmappable" => Outcome::ReturnInt((kind == "UNMAPPABLE") as i32),
            "length" => Outcome::ReturnInt(self.obj_field(recv, CODER_RESULT, "a2:length", "I") as i32),
            "throwException" => match kind.as_str() {
                "MALFORMED" | "UNMAPPABLE" => {
                    return Err(VmError::Runtime(format!("CharacterCodingException: {kind}")));
                }
                "OVERFLOW" => return Err(VmError::BufferOverflow),
                _ => return Err(VmError::BufferUnderflow),
            },
            _ => Outcome::ReturnObject(self.alloc_string(&kind)),
        })
    }

    fn nio_coder(&mut self, class: &str, name: &str, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let recv = args.first().copied().unwrap_or(0);
        let charset = self.obj_field(recv, class, "a2:charset", "Ljava/lang/Object;");
        match name {
            "charset" => Ok(Outcome::ReturnObject(charset)),
            "onMalformedInput" | "onUnmappableCharacter" | "reset" => Ok(Outcome::ReturnObject(recv)),
            "malformedInputAction" | "unmappableCharacterAction" => {
                self.ensure_initialized(ERROR_ACTION)?;
                Ok(Outcome::ReturnObject(self.get_static(ERROR_ACTION, "REPORT", ERROR_ACTION)))
            }
            "maxBytesPerChar" => {
                let cs = self.charset_of(charset);
                Ok(Outcome::ReturnInt(cs.max_bytes().to_bits() as i32))
            }
            "averageBytesPerChar" => {
                let cs = self.charset_of(charset);
                let avg = if cs == Cs::Utf8 { 1.1f32 } else { cs.max_bytes() };
                Ok(Outcome::ReturnInt(avg.to_bits() as i32))
            }
            "maxCharsPerByte" | "averageCharsPerByte" => Ok(Outcome::ReturnInt(1.0f32.to_bits() as i32)),
            "canEncode" => Ok(Outcome::ReturnInt(1)),
            "flush" => Ok(Outcome::ReturnObject(self.coder_result("UNDERFLOW", 0)?)),
            "encode" if sig.starts_with("(Ljava/nio/CharBuffer;)") => {
                let cs = self.charset_of(charset);
                let units = self.char_buffer_take(args.get(1).copied().unwrap_or(0))?;
                let out = encode_units(cs, &units, true).0;
                let n = out.len();
                Ok(Outcome::ReturnObject(self.new_byte_buffer(BYTE_BUFFER, out, 0, n, false, 1)))
            }
            "encode" => {
                // encode(CharBuffer in, ByteBuffer out, boolean endOfInput)
                let cs = self.charset_of(charset);
                let (inb, outb, eoi) = (args.get(1).copied().unwrap_or(0), args.get(2).copied().unwrap_or(0), args.get(3).copied().unwrap_or(0) != 0);
                let (cdata, cpos, climit, cle, cscale) = self.bb_take(inb, 0)?;
                let units = units_of(&cdata, cpos, climit, cle, cscale);
                let (mut bdata, bpos, blimit, ble, bscale) = self.bb_take(outb, 0)?;
                let room = blimit.saturating_sub(bpos);
                // Encode as many whole code points as fit.
                let mut consumed = 0usize;
                let mut out = Vec::new();
                let mut overflow = false;
                while consumed < units.len() {
                    let u = units[consumed];
                    let (cp, n) = if (0xd800..0xdc00).contains(&u) {
                        match units.get(consumed + 1) {
                            Some(l) if (0xdc00..0xe000).contains(l) => {
                                (0x10000 + (((u as u32) - 0xd800) << 10) + ((*l as u32) - 0xdc00), 2)
                            }
                            None if !eoi => break, // wait for the low surrogate
                            _ => (0xfffd, 1),
                        }
                    } else {
                        (u as u32, 1)
                    };
                    let mut piece = Vec::new();
                    cs.encode(cp, &mut piece);
                    if out.len() + piece.len() > room {
                        overflow = true;
                        break;
                    }
                    out.extend_from_slice(&piece);
                    consumed += n;
                }
                let start = bpos * bscale;
                bdata[start..start + out.len()].copy_from_slice(&out);
                self.bb_store(outb, bdata, bpos + out.len() / bscale.max(1), blimit, ble, bscale, 0)?;
                self.bb_store(inb, cdata, cpos + consumed, climit, cle, cscale, 0)?;
                let kind = if overflow { "OVERFLOW" } else { "UNDERFLOW" };
                Ok(Outcome::ReturnObject(self.coder_result(kind, 0)?))
            }
            "decode" if sig.starts_with("(Ljava/nio/ByteBuffer;)") => {
                let cs = self.charset_of(charset);
                let bb = args.get(1).copied().unwrap_or(0);
                let (data, pos, limit, le, scale) = self.bb_take(bb, 0)?;
                let bytes = data[pos * scale..(limit * scale).min(data.len())].to_vec();
                self.bb_store(bb, data, limit, limit, le, scale, 0)?;
                let units = decode_bytes(cs, &bytes);
                Ok(Outcome::ReturnObject(self.new_char_buffer(&units)))
            }
            "decode" => {
                // decode(ByteBuffer in, CharBuffer out, boolean endOfInput)
                let cs = self.charset_of(charset);
                let (inb, outb, eoi) = (args.get(1).copied().unwrap_or(0), args.get(2).copied().unwrap_or(0), args.get(3).copied().unwrap_or(0) != 0);
                let (bdata, bpos, blimit, ble, bscale) = self.bb_take(inb, 0)?;
                let avail = &bdata[bpos * bscale..(blimit * bscale).min(bdata.len())];
                // Leave an incomplete trailing UTF-8 sequence for later.
                let mut take = avail.len();
                if cs == Cs::Utf8 && !eoi {
                    take = complete_utf8_prefix(avail);
                }
                let (mut cdata, cpos, climit, cle, cscale) = self.bb_take(outb, 0)?;
                let room = climit.saturating_sub(cpos);
                let mut used = take;
                let mut units = decode_bytes(cs, &avail[..take]);
                let mut overflow = false;
                if units.len() > room {
                    // Re-decode a shorter prefix that fits.
                    overflow = true;
                    let mut lo = 0usize;
                    let mut hi = take;
                    while lo < hi {
                        let mid = (lo + hi).div_ceil(2);
                        let cut = if cs == Cs::Utf8 { complete_utf8_prefix(&avail[..mid]) } else { mid };
                        if decode_bytes(cs, &avail[..cut]).len() <= room { lo = mid; } else { hi = mid - 1; }
                    }
                    used = if cs == Cs::Utf8 { complete_utf8_prefix(&avail[..lo]) } else { lo };
                    units = decode_bytes(cs, &avail[..used]);
                }
                for (i, u) in units.iter().enumerate() {
                    let at = (cpos + i) * 2;
                    let b = if cle { u.to_le_bytes() } else { u.to_be_bytes() };
                    cdata[at..at + 2].copy_from_slice(&b);
                }
                let _ = cscale;
                self.bb_store(outb, cdata, cpos + units.len(), climit, cle, 2, 0)?;
                self.bb_store(inb, bdata, bpos + used / bscale.max(1), blimit, ble, bscale, 0)?;
                let kind = if overflow { "OVERFLOW" } else { "UNDERFLOW" };
                Ok(Outcome::ReturnObject(self.coder_result(kind, 0)?))
            }
            _ => Err(VmError::NoSuchMethod(format!("{class}.{name}{sig}"))),
        }
    }

    pub(crate) fn new_char_buffer(&mut self, units: &[u16]) -> u32 {
        let mut data = Vec::with_capacity(units.len() * 2);
        for u in units {
            data.extend_from_slice(&u.to_be_bytes());
        }
        self.new_byte_buffer(CHAR_BUFFER, data, 0, units.len(), false, 2)
    }

    /// Remaining chars of a CharBuffer (position..limit); advances it.
    fn char_buffer_take(&mut self, cb: u32) -> Result<Vec<u16>, VmError> {
        let (data, pos, limit, le, scale) = self.bb_take(cb, 0)?;
        let units = units_of(&data, pos, limit, le, scale);
        self.bb_store(cb, data, limit, limit, le, scale, 0)?;
        Ok(units)
    }

    fn char_array_units(&self, arr: u32) -> Vec<u16> {
        let len = self.array_len(arr).unwrap_or(0);
        (0..len).map(|i| self.array_get_at(arr, i).unwrap_or(0) as u16).collect()
    }

    pub(crate) fn charseq_units(&mut self, h: u32) -> Vec<u16> {
        if let Some(s) = self.string_value(h) {
            return s.encode_utf16().collect();
        }
        match self.call_instance(h, "toString", "()Ljava/lang/String;", &[h]) {
            Ok(Outcome::ReturnObject(s)) => self.string_value(s).unwrap_or("").encode_utf16().collect(),
            _ => Vec::new(),
        }
    }

    fn nio_char_buffer(&mut self, name: &str, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        match (name, sig) {
            ("allocate", _) => {
                let n = a(0) as i32;
                if n < 0 {
                    return Err(VmError::NegativeArraySize(n));
                }
                let h = self.new_char_buffer(&vec![0u16; n as usize]);
                Ok(Outcome::ReturnObject(h))
            }
            ("wrap", _) => {
                let units = if sig.starts_with("([C") { self.char_array_units(a(0)) } else { self.charseq_units(a(0)) };
                let h = self.new_char_buffer(&units);
                if sig.ends_with("II)Ljava/nio/CharBuffer;") {
                    let (off, cnt) = (a(1) as usize, a(2) as usize);
                    // wrap(char[], offset, length): position=offset,
                    // limit=offset+length; wrap(CharSequence, start, end).
                    let (pos, limit) = if sig.starts_with("([C") { (off, off + cnt) } else { (off, cnt) };
                    let (data, _, _, le, scale) = self.bb_take(h, 0)?;
                    self.bb_store(h, data, pos.min(units.len()), limit.min(units.len()), le, scale, 0)?;
                }
                Ok(Outcome::ReturnObject(h))
            }
            _ => {
                let recv = a(0);
                let (mut data, pos, limit, le, scale) = self.bb_take(recv, 0)?;
                let unit_at = |data: &[u8], i: usize| -> u16 {
                    let b = [data.get(i * 2).copied().unwrap_or(0), data.get(i * 2 + 1).copied().unwrap_or(0)];
                    if le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) }
                };
                let set_at = |data: &mut [u8], i: usize, u: u16| {
                    let b = if le { u.to_le_bytes() } else { u.to_be_bytes() };
                    if let Some(d) = data.get_mut(i * 2..i * 2 + 2) { d.copy_from_slice(&b); }
                };
                match (name, sig) {
                    ("get", "()C") => {
                        if pos >= limit {
                            return Err(VmError::BufferUnderflow);
                        }
                        let u = unit_at(&data, pos);
                        self.bb_store(recv, data, pos + 1, limit, le, scale, 0)?;
                        Ok(Outcome::ReturnInt(u as i32))
                    }
                    ("get", "(I)C") | ("charAt", _) => {
                        let i = a(1) as usize + if name == "charAt" { pos } else { 0 };
                        Ok(Outcome::ReturnInt(unit_at(&data, i) as i32))
                    }
                    ("get", _) => {
                        let arr = a(1);
                        let (off, cnt) = if sig == "([CII)Ljava/nio/CharBuffer;" { (a(2) as usize, a(3) as usize) } else { (0, self.array_len(arr).unwrap_or(0)) };
                        if limit.saturating_sub(pos) < cnt {
                            return Err(VmError::BufferUnderflow);
                        }
                        for k in 0..cnt {
                            self.array_set_at(arr, off + k, unit_at(&data, pos + k) as u64)?;
                        }
                        self.bb_store(recv, data, pos + cnt, limit, le, scale, 0)?;
                        Ok(Outcome::ReturnObject(recv))
                    }
                    ("put", "(C)Ljava/nio/CharBuffer;") => {
                        if pos >= limit {
                            return Err(VmError::BufferOverflow);
                        }
                        set_at(&mut data, pos, a(1) as u16);
                        self.bb_store(recv, data, pos + 1, limit, le, scale, 0)?;
                        Ok(Outcome::ReturnObject(recv))
                    }
                    ("put", "(IC)Ljava/nio/CharBuffer;") => {
                        set_at(&mut data, a(1) as usize, a(2) as u16);
                        self.bb_store(recv, data, pos, limit, le, scale, 0)?;
                        Ok(Outcome::ReturnObject(recv))
                    }
                    ("put", _) => {
                        let units: Vec<u16> = if sig.starts_with("(Ljava/lang/String;") {
                            self.string_value(a(1)).unwrap_or("").encode_utf16().collect()
                        } else {
                            let all = self.char_array_units(a(1));
                            if sig == "([CII)Ljava/nio/CharBuffer;" {
                                let (off, cnt) = (a(2) as usize, a(3) as usize);
                                all.get(off..off + cnt).map(|s| s.to_vec()).unwrap_or_default()
                            } else {
                                all
                            }
                        };
                        if limit.saturating_sub(pos) < units.len() {
                            return Err(VmError::BufferOverflow);
                        }
                        for (k, u) in units.iter().enumerate() {
                            set_at(&mut data, pos + k, *u);
                        }
                        self.bb_store(recv, data, pos + units.len(), limit, le, scale, 0)?;
                        Ok(Outcome::ReturnObject(recv))
                    }
                    ("toString", _) | ("subSequence", _) => {
                        let (s0, s1) = if name == "subSequence" { (pos + a(1) as usize, pos + a(2) as usize) } else { (pos, limit) };
                        let units: Vec<u16> = (s0..s1).map(|i| unit_at(&data, i)).collect();
                        let s = String::from_utf16_lossy(&units);
                        Ok(Outcome::ReturnObject(self.alloc_string(&s)))
                    }
                    ("length", _) => Ok(Outcome::ReturnInt(limit.saturating_sub(pos) as i32)),
                    ("hasArray", _) => Ok(Outcome::ReturnInt(1)),
                    ("array", _) => {
                        let cap = data.len() / 2;
                        let arr = self.alloc_array("[C", cap)?;
                        for i in 0..cap {
                            self.array_set_at(arr, i, unit_at(&data, i) as u64)?;
                        }
                        Ok(Outcome::ReturnObject(arr))
                    }
                    _ => Err(VmError::NoSuchMethod(format!("CharBuffer.{name}{sig}"))),
                }
            }
        }
    }

    fn buffer_of(&mut self, data: Vec<u8>) -> u32 {
        let n = data.len();
        self.new_byte_buffer(BYTE_BUFFER, data, 0, n, false, 1)
    }

    fn int_of(r: Result<Outcome, VmError>) -> Result<i32, VmError> {
        r.map(|o| if let Outcome::ReturnInt(n) = o { n } else { 0 })
    }

    /// `transferTo(pos, n, destino)` y `transferFrom(origen, pos, n)`: no
    /// mueven la posición de este canal, sí la del otro.
    fn nio_transfer(&mut self, name: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let wide = |i: usize| (a(i) as u64 | ((a(i + 1) as u64) << 32)) as i64;
        let to = name == "transferTo";
        let ch = a(0);
        let (other, start, count) = if to { (a(5), wide(1), wide(3)) } else { (a(1), wide(2), wide(4)) };
        if other == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        if start < 0 || count < 0 { return Err(VmError::IllegalArgument(String::new())); }
        if self.obj_field(other, FILE_CHANNEL, "a2:closed", "Z") != 0 {
            return Err(VmError::Throw("Ljava/nio/channels/ClosedChannelException;".into(), String::new()));
        }
        let size = match self.nio_file_channel("size", "()J", &[ch])? { Outcome::ReturnWide(n) => n, _ => 0 };
        if start > size { return Ok(Outcome::ReturnWide(0)); }
        const RW: &str = "(Ljava/nio/ByteBuffer;)I";
        const AT: &str = "(Ljava/nio/ByteBuffer;J)I";
        let mut done = 0i64;
        while done < count {
            let want = (count - done).min(TRANSFER as i64) as usize;
            let at = start + done;
            let (lo, hi) = (at as u32, (at >> 32) as u32);
            let bb = self.buffer_of(vec![0; want]);
            let mark = self.local_roots.len();
            self.local_roots.push(bb);
            let r = if to { self.nio_file_channel("read", AT, &[ch, bb, lo, hi]) } else { self.call_instance(other, "read", RW, &[other, bb]) };
            self.local_roots.truncate(mark);
            let got = Self::int_of(r)?;
            if got <= 0 { break; }
            let data = self.bb_take(bb, 0)?.0[..got as usize].to_vec();
            let out = self.buffer_of(data);
            let mark = self.local_roots.len();
            self.local_roots.push(out);
            let r = if to { self.call_instance(other, "write", RW, &[other, out]) } else { self.nio_file_channel("write", AT, &[ch, out, lo, hi]) };
            self.local_roots.truncate(mark);
            let put = Self::int_of(r)?;
            done += put as i64;
            if put < got { break; }
        }
        Ok(Outcome::ReturnWide(done))
    }

    /// `Channels`: un canal sobre un flujo, o un flujo sobre un canal.
    fn nio_channels(&mut self, declaring: &str, name: &str, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        const INNER: &str = "a2:inner";
        const OBJ: &str = "Ljava/lang/Object;";
        const RW: &str = "(Ljava/nio/ByteBuffer;)I";
        if declaring == CHANNELS {
            if a(0) == 0 { return Err(VmError::NullPointer { pc: 0 }); }
            // Un FileInputStream da su propio canal de fichero.
            if name == "newChannel" && matches!(self.object_class(a(0)), Some("Ljava/io/FileInputStream;" | "Ljava/io/FileOutputStream;")) {
                return self.call_instance(a(0), "getChannel", "()Ljava/nio/channels/FileChannel;", &[a(0)]);
            }
            let class = match name { "newChannel" => STREAM_CHANNEL, "newInputStream" => CHANNEL_INPUT, _ => CHANNEL_OUTPUT };
            let h = self.alloc_object(class)?;
            self.set_obj_field(h, class, INNER, OBJ, a(0));
            return Ok(Outcome::ReturnObject(h));
        }
        let me = a(0);
        let inner = self.obj_field(me, declaring, INNER, OBJ);
        let closed = self.obj_field(me, declaring, "a2:closed", "Z") != 0;
        match name {
            "isOpen" => return Ok(Outcome::ReturnInt(!closed as i32)),
            "close" => {
                if closed { return Ok(Outcome::ReturnVoid); }
                self.set_obj_field(me, declaring, "a2:closed", "Z", 1);
                return self.call_instance(inner, "close", "()V", &[inner]);
            }
            "flush" => return Ok(Outcome::ReturnVoid),
            _ if closed => return Err(VmError::Throw("Ljava/nio/channels/ClosedChannelException;".into(), String::new())),
            _ => {}
        }
        if declaring == STREAM_CHANNEL {
            let bb = a(1);
            let (mut data, pos, limit, le, scale) = self.bb_take(bb, 0)?;
            let n = limit.saturating_sub(pos);
            if n == 0 { return Ok(Outcome::ReturnInt(0)); }
            if name == "write" {
                let arr = self.alloc_byte_array(&data[pos..limit]);
                self.call_instance(inner, "write", "([BII)V", &[inner, arr, 0, n as u32])?;
                self.bb_store(bb, data, limit, limit, le, scale, 0)?;
                return Ok(Outcome::ReturnInt(n as i32));
            }
            let arr = self.alloc_byte_array(&vec![0; n]);
            let mark = self.local_roots.len();
            self.local_roots.push(arr);
            let r = self.call_instance(inner, "read", "([BII)I", &[inner, arr, 0, n as u32]);
            self.local_roots.truncate(mark);
            let got = Self::int_of(r)?;
            if got > 0 {
                let got = got as usize;
                data[pos..pos + got].copy_from_slice(&self.read_byte_array(arr)[..got]);
                self.bb_store(bb, data, pos + got, limit, le, scale, 0)?;
            }
            return Ok(Outcome::ReturnInt(got));
        }
        let (off, len) = match sig { "([BII)I" | "([BII)V" => (a(2) as usize, a(3) as usize), "()I" | "(I)V" => (0, 1), _ => (0, self.read_byte_array(a(1)).len()) };
        if declaring == CHANNEL_INPUT {
            if len == 0 { return Ok(Outcome::ReturnInt(0)); }
            let bb = self.buffer_of(vec![0; len]);
            let mark = self.local_roots.len();
            self.local_roots.push(bb);
            let r = self.call_instance(inner, "read", RW, &[inner, bb]);
            self.local_roots.truncate(mark);
            let got = Self::int_of(r)?;
            if got <= 0 { return Ok(Outcome::ReturnInt(-1)); }
            let data = self.bb_take(bb, 0)?.0;
            if sig == "()I" { return Ok(Outcome::ReturnInt(data[0] as i32)); }
            for (i, b) in data[..got as usize].iter().enumerate() { self.array_set_at(a(1), off + i, *b as i8 as i64 as u64)?; }
            return Ok(Outcome::ReturnInt(got));
        }
        let data = if sig == "(I)V" { vec![a(1) as u8] } else {
            let all = self.read_byte_array(a(1));
            all.get(off..off + len).ok_or_else(|| VmError::Throw("Ljava/lang/IndexOutOfBoundsException;".into(), String::new()))?.to_vec()
        };
        let mut left = data;
        while !left.is_empty() {
            let bb = self.buffer_of(left.clone());
            let n = Self::int_of(self.call_instance(inner, "write", RW, &[inner, bb]))?;
            if n <= 0 { return Err(VmError::Io("el canal no acepta datos".into())); }
            left.drain(..(n as usize).min(left.len()));
        }
        Ok(Outcome::ReturnVoid)
    }

    fn nio_file_channel(&mut self, name: &str, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let ch = args.first().copied().unwrap_or(0);
        let owner = self.obj_field(ch, FILE_CHANNEL, "a2:owner", "Ljava/lang/Object;");
        let closed = self.obj_field(ch, FILE_CHANNEL, "a2:closed", "Z") != 0;
        if matches!(name, "close") {
            self.set_obj_field(ch, FILE_CHANNEL, "a2:closed", "Z", 1);
            if owner != 0 {
                let _ = self.call_instance(owner, "close", "()V", &[owner]);
            }
            return Ok(Outcome::ReturnVoid);
        }
        if name == "isOpen" {
            return Ok(Outcome::ReturnInt((!closed) as i32));
        }
        if closed {
            return Err(VmError::Io("ClosedChannelException".into()));
        }
        if matches!(name, "tryLock" | "lock") {
            return Ok(Outcome::ReturnObject(self.alloc_object("Ljava/nio/channels/FileLock;")?));
        }
        enum Backing {
            Host(std::path::PathBuf),
            Mem,
            Raf,
        }
        let backing = match self.object(owner).map(|o| &o.kind) {
            Some(ObjectKind::HostFileOutput(p)) => Backing::Host(p.clone()),
            Some(ObjectKind::InputStream { .. }) => Backing::Mem,
            Some(ObjectKind::RustRandomAccessFile { path, .. }) if self.raf_files.contains_key(&owner) => Backing::Host(path.into()),
            Some(ObjectKind::RustRandomAccessFile { .. }) => Backing::Raf,
            _ => return Err(VmError::Io("FileChannel sin archivo".into())),
        };
        // El canal de un RandomAccessFile empieza donde está el fichero.
        if self.obj_field(ch, FILE_CHANNEL, "a2:posSet", "Z") == 0 {
            if let Some(at) = self.raf_files.get(&owner).and_then(|mut f| f.stream_position().ok()) {
                self.set_obj_field(ch, FILE_CHANNEL, "a2:posSet", "Z", 1);
                self.set_obj_field(ch, FILE_CHANNEL, "a2:posLo", "I", at as u32);
                self.set_obj_field(ch, FILE_CHANNEL, "a2:posHi", "I", (at >> 32) as u32);
            }
        }
        // Channel position for host-file outputs (append streams start
        // at the end of the file, as on Android).
        let host_pos = |vm: &Vm, p: &std::path::Path| -> u64 {
            let set = vm.obj_field(ch, FILE_CHANNEL, "a2:posSet", "Z") != 0;
            if set {
                let lo = vm.obj_field(ch, FILE_CHANNEL, "a2:posLo", "I") as u64;
                let hi = vm.obj_field(ch, FILE_CHANNEL, "a2:posHi", "I") as u64;
                (hi << 32) | lo
            } else {
                std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
            }
        };
        let set_host_pos = |vm: &mut Vm, v: u64| {
            vm.set_obj_field(ch, FILE_CHANNEL, "a2:posSet", "Z", 1);
            vm.set_obj_field(ch, FILE_CHANNEL, "a2:posLo", "I", v as u32);
            vm.set_obj_field(ch, FILE_CHANNEL, "a2:posHi", "I", (v >> 32) as u32);
        };
        let wide = |i: usize| -> u64 { (args.get(i).copied().unwrap_or(0) as u64) | ((args.get(i + 1).copied().unwrap_or(0) as u64) << 32) };
        let io = |e: std::io::Error| VmError::Io(e.to_string());
        match (name, sig) {
            ("write", _) => {
                let bb = args.get(1).copied().unwrap_or(0);
                let (data, pos, limit, le, scale) = self.bb_take(bb, 0)?;
                let bytes = data[pos * scale..(limit * scale).min(data.len())].to_vec();
                let at = if sig == "(Ljava/nio/ByteBuffer;J)I" { Some(wide(2)) } else { None };
                match backing {
                    Backing::Host(p) => {
                        let cur = at.unwrap_or_else(|| host_pos(self, &p));
                        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(&p).map_err(io)?;
                        f.seek(SeekFrom::Start(cur)).map_err(io)?;
                        f.write_all(&bytes).map_err(io)?;
                        if at.is_none() {
                            set_host_pos(self, cur + bytes.len() as u64);
                        }
                    }
                    Backing::Raf => {
                        if let Some(o) = self.heap.get_mut(owner.wrapping_sub(1) as usize) {
                            if let ObjectKind::RustRandomAccessFile { data: fdata, pos: fpos, .. } = &mut o.kind {
                                let start = at.map(|v| v as usize).unwrap_or(*fpos);
                                if fdata.len() < start + bytes.len() {
                                    fdata.resize(start + bytes.len(), 0);
                                }
                                fdata[start..start + bytes.len()].copy_from_slice(&bytes);
                                if at.is_none() {
                                    *fpos = start + bytes.len();
                                }
                            }
                        }
                    }
                    Backing::Mem => return Err(VmError::Runtime("NonWritableChannelException".into())),
                }
                self.bb_store(bb, data, limit, limit, le, scale, 0)?;
                Ok(Outcome::ReturnInt(bytes.len() as i32))
            }
            ("read", _) => {
                let bb = args.get(1).copied().unwrap_or(0);
                let (mut data, pos, limit, le, scale) = self.bb_take(bb, 0)?;
                let room = limit.saturating_sub(pos) * scale;
                let at = if sig == "(Ljava/nio/ByteBuffer;J)I" { Some(wide(2)) } else { None };
                let chunk: Vec<u8> = match backing {
                    Backing::Host(p) => {
                        let cur = at.unwrap_or_else(|| host_pos(self, &p));
                        let mut f = std::fs::File::open(&p).map_err(io)?;
                        f.seek(SeekFrom::Start(cur)).map_err(io)?;
                        let mut buf = vec![0u8; room];
                        let n = f.read(&mut buf).map_err(io)?;
                        buf.truncate(n);
                        if at.is_none() {
                            set_host_pos(self, cur + n as u64);
                        }
                        buf
                    }
                    Backing::Mem | Backing::Raf => {
                        let mut out = Vec::new();
                        if let Some(o) = self.heap.get_mut(owner.wrapping_sub(1) as usize) {
                            let (fdata, fpos): (&Vec<u8>, &mut usize) = match &mut o.kind {
                                ObjectKind::InputStream { data, pos } => (data, pos),
                                ObjectKind::RustRandomAccessFile { data, pos, .. } => (data, pos),
                                _ => unreachable!(),
                            };
                            let start = at.map(|v| v as usize).unwrap_or(*fpos).min(fdata.len());
                            let end = (start + room).min(fdata.len());
                            out = fdata[start..end].to_vec();
                            if at.is_none() {
                                *fpos = end;
                            }
                        }
                        out
                    }
                };
                if chunk.is_empty() && room > 0 {
                    return Ok(Outcome::ReturnInt(-1));
                }
                let start = pos * scale;
                data[start..start + chunk.len()].copy_from_slice(&chunk);
                self.bb_store(bb, data, pos + chunk.len() / scale.max(1), limit, le, scale, 0)?;
                Ok(Outcome::ReturnInt(chunk.len() as i32))
            }
            ("size", _) => Ok(Outcome::ReturnWide(match backing {
                Backing::Host(p) => std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0) as i64,
                _ => match self.object(owner).map(|o| &o.kind) {
                    Some(ObjectKind::InputStream { data, .. }) | Some(ObjectKind::RustRandomAccessFile { data, .. }) => data.len() as i64,
                    _ => 0,
                },
            })),
            ("position", "()J") => Ok(Outcome::ReturnWide(match backing {
                Backing::Host(p) => host_pos(self, &p) as i64,
                _ => match self.object(owner).map(|o| &o.kind) {
                    Some(ObjectKind::InputStream { pos, .. }) | Some(ObjectKind::RustRandomAccessFile { pos, .. }) => *pos as i64,
                    _ => 0,
                },
            })),
            ("position", _) => {
                let v = wide(1);
                match backing {
                    Backing::Host(_) => set_host_pos(self, v),
                    _ => {
                        if let Some(o) = self.heap.get_mut(owner.wrapping_sub(1) as usize) {
                            match &mut o.kind {
                                ObjectKind::InputStream { pos, .. } | ObjectKind::RustRandomAccessFile { pos, .. } => *pos = v as usize,
                                _ => {}
                            }
                        }
                    }
                }
                Ok(Outcome::ReturnObject(ch))
            }
            ("truncate", _) => {
                let v = wide(1);
                match backing {
                    Backing::Host(p) => {
                        let f = std::fs::OpenOptions::new().write(true).open(&p).map_err(io)?;
                        if f.metadata().map(|m| m.len()).unwrap_or(0) > v {
                            f.set_len(v).map_err(io)?;
                        }
                        if host_pos(self, &p) > v {
                            set_host_pos(self, v);
                        }
                    }
                    Backing::Raf => {
                        if let Some(o) = self.heap.get_mut(owner.wrapping_sub(1) as usize) {
                            if let ObjectKind::RustRandomAccessFile { data, pos, .. } = &mut o.kind {
                                data.truncate(v as usize);
                                *pos = (*pos).min(v as usize);
                            }
                        }
                    }
                    Backing::Mem => return Err(VmError::Runtime("NonWritableChannelException".into())),
                }
                Ok(Outcome::ReturnObject(ch))
            }
            ("force", _) => {
                // RandomAccessFile keeps its bytes in memory: write through.
                if let Backing::Raf = backing {
                    if let Some(ObjectKind::RustRandomAccessFile { path, data, .. }) = self.object(owner).map(|o| &o.kind) {
                        let _ = std::fs::write(path, data);
                    }
                }
                Ok(Outcome::ReturnVoid)
            }
            ("map", _) => {
                let mode_h = args.get(1).copied().unwrap_or(0);
                let mh = self.obj_field(mode_h, MAP_MODE, "a2:name", STR);
                let mode = self.string_value(mh).unwrap_or("READ_ONLY").to_string();
                let (off, len) = (wide(2) as usize, wide(4) as usize);
                let (bytes, path) = match backing {
                    Backing::Host(p) => {
                        let mut all = std::fs::read(&p).unwrap_or_default();
                        if mode == "READ_WRITE" && all.len() < off + len {
                            // Mapping past EOF grows the file, as mmap does.
                            all.resize(off + len, 0);
                            let _ = std::fs::write(&p, &all);
                        }
                        (all, Some(p.to_string_lossy().into_owned()))
                    }
                    _ => match self.object(owner).map(|o| &o.kind) {
                        Some(ObjectKind::InputStream { data, .. }) => (data.clone(), None),
                        Some(ObjectKind::RustRandomAccessFile { data, path, .. }) => (data.clone(), Some(path.clone())),
                        _ => (Vec::new(), None),
                    },
                };
                let mut region = bytes.get(off.min(bytes.len())..(off + len).min(bytes.len())).unwrap_or(&[]).to_vec();
                region.resize(len, 0);
                let h = self.new_byte_buffer(MAPPED, region, 0, len, false, 1);
                if let (Some(p), "READ_WRITE") = (path, mode.as_str()) {
                    let ps = self.alloc_string(&p);
                    self.set_obj_field(h, MAPPED, "a2:path", STR, ps);
                    self.set_obj_field(h, MAPPED, "a2:offset", "I", off as u32);
                }
                Ok(Outcome::ReturnObject(h))
            }
            _ => Err(VmError::NoSuchMethod(format!("FileChannel.{name}{sig}"))),
        }
    }
}

fn units_of(data: &[u8], pos: usize, limit: usize, le: bool, scale: usize) -> Vec<u16> {
    if scale != 2 {
        // A ByteBuffer passed as chars: treat bytes as Latin-1.
        return data[pos.min(data.len())..limit.min(data.len())].iter().map(|b| *b as u16).collect();
    }
    (pos..limit)
        .map(|i| {
            let b = [data.get(i * 2).copied().unwrap_or(0), data.get(i * 2 + 1).copied().unwrap_or(0)];
            if le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) }
        })
        .collect()
}

/// Encode UTF-16 units; returns (bytes, units consumed).
pub(crate) fn encode_units(cs: Cs, units: &[u16], eoi: bool) -> (Vec<u8>, usize) {
    let mut out = Vec::with_capacity(units.len());
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        if (0xd800..0xdc00).contains(&u) {
            match units.get(i + 1) {
                Some(l) if (0xdc00..0xe000).contains(l) => {
                    cs.encode(0x10000 + (((u as u32) - 0xd800) << 10) + ((*l as u32) - 0xdc00), &mut out);
                    i += 2;
                    continue;
                }
                None if !eoi => break,
                _ => {}
            }
            cs.encode(0xfffd, &mut out);
        } else {
            cs.encode(u as u32, &mut out);
        }
        i += 1;
    }
    (out, i)
}

fn decode_bytes(cs: Cs, bytes: &[u8]) -> Vec<u16> {
    match cs {
        Cs::Utf8 => String::from_utf8_lossy(bytes).encode_utf16().collect(),
        Cs::Latin1 => bytes.iter().map(|b| *b as u16).collect(),
        Cs::Ascii => bytes.iter().map(|b| if *b < 0x80 { *b as u16 } else { 0xfffd }).collect(),
        Cs::Utf16Be | Cs::Utf16Le => bytes
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| if cs == Cs::Utf16Be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
            .collect(),
    }
}

/// Descodifica lo que esté completo: letras y bytes gastados.
pub(crate) fn decode_some(cs: Cs, bytes: &[u8], end: bool) -> (Vec<u16>, usize) {
    let n = match cs {
        _ if end => bytes.len(),
        Cs::Utf8 => complete_utf8_prefix(bytes),
        Cs::Utf16Be | Cs::Utf16Le => bytes.len() & !1,
        _ => bytes.len(),
    };
    (decode_bytes(cs, &bytes[..n]), n)
}

/// Length of the longest prefix that does not end inside a UTF-8 sequence.
fn complete_utf8_prefix(b: &[u8]) -> usize {
    let n = b.len();
    for back in 1..=3.min(n) {
        let c = b[n - back];
        if c & 0xc0 == 0x80 {
            continue; // continuation byte
        }
        let need = if c >= 0xf0 { 4 } else if c >= 0xe0 { 3 } else if c >= 0xc0 { 2 } else { 1 };
        return if back < need { n - back } else { n };
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_prefix_and_codecs() {
        let s = "añ€😀";
        let b = s.as_bytes();
        assert_eq!(complete_utf8_prefix(b), b.len());
        assert_eq!(complete_utf8_prefix(&b[..b.len() - 1]), b.len() - 4);
        let units: Vec<u16> = s.encode_utf16().collect();
        let (bytes, used) = encode_units(Cs::Utf8, &units, true);
        assert_eq!((bytes.as_slice(), used), (b, units.len()));
        // A lone trailing high surrogate waits for more input.
        let (_, used) = encode_units(Cs::Utf8, &units[..units.len() - 1], false);
        assert_eq!(used, units.len() - 2);
        assert_eq!(decode_bytes(Cs::Latin1, &[0xe9]), vec![0xe9]);
    }
}
