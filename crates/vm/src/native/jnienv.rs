//! JNI in Rust: the `JNIEnv` / `JavaVM` function tables (slot order of
//! jni.h, behaviour after ART's jni_internal, AOSP Apache-2.0) backed by
//! this VM. App native code calls these exactly as it calls ART.
//!
//! References: a `jobject` is the VM heap handle (0 = NULL). Local
//! references are kept alive in `Vm::local_roots` for the duration of
//! the native call; global references in `registry::GLOBALS`.
#![allow(non_snake_case, clippy::missing_safety_doc)]

use super::call::{Regs, RegsReader, VaReader};
use super::registry;
use crate::{ObjectKind, Outcome, Vm, VmError};
use std::ffi::{c_char, CStr};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};

#[repr(C)]
pub struct JniEnv {
    pub functions: *const usize,
}

#[repr(C)]
pub struct JavaVm {
    pub functions: *const usize,
}

struct Shared<T>(T);
unsafe impl<T> Sync for Shared<T> {}
unsafe impl<T> Send for Shared<T> {}

static TABLE: OnceLock<Shared<Box<[usize; 233]>>> = OnceLock::new();
static INVOKE: OnceLock<Shared<Box<[usize; 8]>>> = OnceLock::new();
static ENV: OnceLock<Shared<Box<JniEnv>>> = OnceLock::new();
static JVM: OnceLock<Shared<Box<JavaVm>>> = OnceLock::new();

/// The process-wide JNIEnv (one table; the VM is reached through
/// `registry::CURRENT`).
pub fn env_ptr() -> *mut JniEnv {
    let t = TABLE.get_or_init(|| Shared(Box::new(table()))).0.as_ptr();
    &*ENV.get_or_init(|| Shared(Box::new(JniEnv { functions: t }))).0 as *const JniEnv as *mut JniEnv
}

pub fn java_vm_ptr() -> *mut JavaVm {
    let t = INVOKE
        .get_or_init(|| {
            Shared(Box::new([
                0,
                0,
                0,
                jvm_destroy as usize,
                jvm_attach as usize,
                jvm_detach as usize,
                jvm_get_env as usize,
                jvm_attach as usize,
            ]))
        })
        .0
        .as_ptr();
    &*JVM.get_or_init(|| Shared(Box::new(JavaVm { functions: t }))).0 as *const JavaVm as *mut JavaVm
}

unsafe extern "C" fn jvm_destroy(_vm: *mut JavaVm) -> i32 {
    0
}
unsafe extern "C" fn jvm_attach(_vm: *mut JavaVm, env: *mut *mut JniEnv, _args: *mut u8) -> i32 {
    if !env.is_null() {
        unsafe { *env = env_ptr() };
    }
    0
}
unsafe extern "C" fn jvm_detach(_vm: *mut JavaVm) -> i32 {
    let me = crate::native::thread_id();
    registry::THREAD_LOCALS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(t, _)| *t != me);
    0
}
unsafe extern "C" fn jvm_get_env(_vm: *mut JavaVm, env: *mut *mut JniEnv, _version: i32) -> i32 {
    if !env.is_null() {
        unsafe { *env = env_ptr() };
    }
    0
}

/// The VM currently running native code.
fn vm() -> &'static mut Vm {
    let p = registry::CURRENT.load(Ordering::Acquire);
    assert!(!p.is_null(), "JNI llamado sin VM activa");
    // SAFETY: set by Vm::native_invoke / native_load for the duration of
    // native code; the VM thread is blocked inside that call.
    unsafe { &mut *p }
}

/// Register a handle as a local reference and return it as a jobject.
fn local(h: u32) -> usize {
    if h != 0 {
        if crate::native::gil::is_vm_thread() {
            vm().local_roots.push(h);
        } else {
            // Native threads: kept until DetachCurrentThread.
            registry::THREAD_LOCALS.lock().unwrap_or_else(|e| e.into_inner()).push((crate::native::thread_id(), h));
        }
    }
    h as usize
}

fn throw(err: VmError) {
    let vm = vm();
    match vm.error_to_throwable(&err, 0) {
        Ok(h) => registry::PENDING.store(h, Ordering::Release),
        Err(e) => eprintln!("JNI: error sin excepción Java: {e:?}"),
    }
}

fn throw_class(class: &str, msg: &str) {
    throw(VmError::Throw(class.to_string(), msg.to_string()));
}

fn class_desc(clazz: usize) -> Option<String> {
    match vm().object(clazz as u32).map(|o| &o.kind) {
        Some(ObjectKind::ClassObject(d)) => Some(d.clone()),
        _ => None,
    }
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// Modified UTF-8 (JNI) → Rust string.
pub fn mutf8_decode(b: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c < 0x80 {
            units.push(c as u16);
            i += 1;
        } else if c & 0xe0 == 0xc0 && i + 1 < b.len() {
            units.push((((c & 0x1f) as u16) << 6) | (b[i + 1] & 0x3f) as u16);
            i += 2;
        } else if c & 0xf0 == 0xe0 && i + 2 < b.len() {
            units.push((((c & 0x0f) as u16) << 12) | (((b[i + 1] & 0x3f) as u16) << 6) | (b[i + 2] & 0x3f) as u16);
            i += 3;
        } else if c & 0xf8 == 0xf0 && i + 3 < b.len() {
            // Standard 4-byte UTF-8 (not valid MUTF-8, tolerated like ART's CheckJNI off).
            let cp = (((c & 0x07) as u32) << 18)
                | (((b[i + 1] & 0x3f) as u32) << 12)
                | (((b[i + 2] & 0x3f) as u32) << 6)
                | (b[i + 3] & 0x3f) as u32;
            let mut buf = [0u16; 2];
            units.extend_from_slice(char::from_u32(cp).unwrap_or('\u{fffd}').encode_utf16(&mut buf));
            i += 4;
        } else {
            units.push(0xfffd);
            i += 1;
        }
    }
    String::from_utf16_lossy(&units)
}

/// UTF-16 units → modified UTF-8 (U+0000 as C0 80, surrogates as 3 bytes each).
pub fn mutf8_encode(units: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(units.len());
    for &u in units {
        match u {
            1..=0x7f => out.push(u as u8),
            0 | 0x80..=0x7ff => {
                out.push(0xc0 | (u >> 6) as u8);
                out.push(0x80 | (u & 0x3f) as u8);
            }
            _ => {
                out.push(0xe0 | (u >> 12) as u8);
                out.push(0x80 | ((u >> 6) & 0x3f) as u8);
                out.push(0x80 | (u & 0x3f) as u8);
            }
        }
    }
    out
}

fn malloc_copy(bytes: &[u8], extra_nul: bool) -> *mut u8 {
    let n = bytes.len() + extra_nul as usize;
    let p = unsafe { libc::malloc(n.max(1)) } as *mut u8;
    if !p.is_null() {
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            if extra_nul {
                *p.add(bytes.len()) = 0;
            }
        }
    }
    p
}

fn string_units(h: usize) -> Vec<u16> {
    vm().string_value(h as u32).unwrap_or("").encode_utf16().collect()
}

// ---- method / field IDs ----

pub struct JMethod {
    pub class: String,
    pub name: String,
    pub sig: String,
    pub params: Vec<char>,
    pub ret: char,
}

pub struct JField {
    pub class: String,
    pub name: String,
    pub ty: String,
}

static METHOD_IDS: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());
static FIELD_IDS: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());

/// Parameter type codes ('L' for references) and return code of a
/// method descriptor.
pub fn sig_types(sig: &str) -> (Vec<char>, char) {
    let mut params = Vec::new();
    let b = sig.as_bytes();
    let mut i = 1;
    while i < b.len() && b[i] != b')' {
        match b[i] {
            b'L' => {
                while i < b.len() && b[i] != b';' {
                    i += 1;
                }
                params.push('L');
            }
            b'[' => {
                while i < b.len() && b[i] == b'[' {
                    i += 1;
                }
                if b.get(i) == Some(&b'L') {
                    while i < b.len() && b[i] != b';' {
                        i += 1;
                    }
                }
                params.push('L');
            }
            c => params.push(c as char),
        }
        i += 1;
    }
    let ret = match b.get(i + 1) {
        Some(b'L') | Some(b'[') => 'L',
        Some(c) => *c as char,
        None => 'V',
    };
    (params, ret)
}

fn intern_method(class: &str, name: &str, sig: &str) -> usize {
    let key = format!("{class}->{name}{sig}");
    let mut ids = METHOD_IDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, p)) = ids.iter().find(|(k, _)| *k == key) {
        return *p;
    }
    let (params, ret) = sig_types(sig);
    let m = Box::leak(Box::new(JMethod { class: class.into(), name: name.into(), sig: sig.into(), params, ret }));
    let p = m as *const JMethod as usize;
    ids.push((key, p));
    p
}

fn intern_field(class: &str, name: &str, ty: &str) -> usize {
    let key = format!("{class}.{name}:{ty}");
    let mut ids = FIELD_IDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, p)) = ids.iter().find(|(k, _)| *k == key) {
        return *p;
    }
    let f = Box::leak(Box::new(JField { class: class.into(), name: name.into(), ty: ty.into() }));
    let p = f as *const JField as usize;
    ids.push((key, p));
    p
}

// ---- arguments ----

/// A JNI argument value (already widened).
#[derive(Clone, Copy)]
pub enum Arg {
    I(i32),
    J(i64),
    F(f32),
    D(f64),
    L(u32),
}

/// Arguments as VM words (wide values take two words, low first).
pub fn to_words(args: &[Arg]) -> Vec<u32> {
    let mut w = Vec::with_capacity(args.len() + 2);
    for a in args {
        match *a {
            Arg::I(v) => w.push(v as u32),
            Arg::F(v) => w.push(v.to_bits()),
            Arg::L(h) => w.push(h),
            Arg::J(v) => {
                w.push(v as u64 as u32);
                w.push((v as u64 >> 32) as u32);
            }
            Arg::D(v) => {
                let b = v.to_bits();
                w.push(b as u32);
                w.push((b >> 32) as u32);
            }
        }
    }
    w
}

pub(crate) unsafe fn args_from_jvalues(types: &[char], p: *const u64) -> Vec<Arg> {
    types
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let v = if p.is_null() { 0 } else { unsafe { *p.add(i) } };
            match t {
                'Z' => Arg::I((v & 0xff) as i32),
                'B' => Arg::I(v as u8 as i8 as i32),
                'C' => Arg::I(v as u16 as i32),
                'S' => Arg::I(v as u16 as i16 as i32),
                'I' => Arg::I(v as u32 as i32),
                'J' => Arg::J(v as i64),
                'F' => Arg::F(f32::from_bits(v as u32)),
                'D' => Arg::D(f64::from_bits(v)),
                _ => Arg::L(v as u32),
            }
        })
        .collect()
}

pub(crate) unsafe fn args_from_va(types: &[char], ap: *mut u8) -> Vec<Arg> {
    let mut r = unsafe { VaReader::new(ap) };
    types
        .iter()
        .map(|t| match t {
            'Z' => Arg::I((r.int() & 0xff) as i32),
            'B' => Arg::I(r.int() as u8 as i8 as i32),
            'C' => Arg::I(r.int() as u16 as i32),
            'S' => Arg::I(r.int() as u16 as i16 as i32),
            'I' => Arg::I(r.int() as u32 as i32),
            'J' => Arg::J(r.int() as i64),
            'F' => Arg::F(r.fp() as f32),
            'D' => Arg::D(r.fp()),
            _ => Arg::L(r.int() as u32),
        })
        .collect()
}

pub(crate) fn args_from_regs(types: &[char], regs: &Regs, fixed: usize) -> Vec<Arg> {
    let mut r = RegsReader::new(regs, fixed);
    types
        .iter()
        .map(|t| match t {
            'Z' => Arg::I((r.int() & 0xff) as i32),
            'B' => Arg::I(r.int() as u8 as i8 as i32),
            'C' => Arg::I(r.int() as u16 as i32),
            'S' => Arg::I(r.int() as u16 as i16 as i32),
            'I' => Arg::I(r.int() as u32 as i32),
            'J' => Arg::J(r.int() as i64),
            'F' => Arg::F(r.fp() as f32),
            'D' => Arg::D(r.fp()),
            _ => Arg::L(r.int() as u32),
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Virtual,
    Nonvirtual,
    Static,
}

fn outcome_raw(o: Outcome) -> u64 {
    match o {
        Outcome::ReturnVoid => 0,
        Outcome::ReturnInt(i) => i as u32 as u64,
        Outcome::ReturnWide(w) => w as u64,
        Outcome::ReturnObject(h) => local(h) as u64,
    }
}

pub(crate) fn call_method(kind: Kind, obj: usize, clazz: usize, mid: usize, build: impl FnOnce(&[char]) -> Vec<Arg>) -> u64 {
    if mid == 0 {
        throw_class("Ljava/lang/NullPointerException;", "jmethodID null");
        return 0;
    }
    // SAFETY: method IDs are leaked JMethod boxes handed out by GetMethodID.
    let m = unsafe { &*(mid as *const JMethod) };
    let words = to_words(&build(&m.params));
    #[cfg(target_arch = "x86_64")]
    super::arm::trace_java_call(&m.name, &words);
    let vm = vm();
    // A native thread (not a Java one) runs on its own stack: its
    // Java depth starts at zero, not at whatever depth the Java
    // thread whose state is loaded had reached.

    let result = match kind {
        Kind::Virtual => {
            if obj == 0 {
                Err(VmError::NullPointer { pc: 0 })
            } else {
                let mut a = vec![obj as u32];
                a.extend(words);
                vm.call_instance(obj as u32, &m.name, &m.sig, &a)
            }
        }
        Kind::Nonvirtual => {
            let desc = class_desc(clazz).unwrap_or_else(|| m.class.clone());
            match vm.find_method_declaring(&desc, &m.name, &m.sig) {
                Some((decl, method)) => {
                    let mut a = vec![obj as u32];
                    a.extend(words);
                    vm.exec_method(&decl, &method, &m.sig, &a, 0)
                }
                None => Err(VmError::NoSuchMethod(format!("{desc}->{}{}", m.name, m.sig))),
            }
        }
        Kind::Static => {
            let desc = class_desc(obj).unwrap_or_else(|| m.class.clone());
            match vm.find_method_declaring(&desc, &m.name, &m.sig) {
                Some((decl, method)) => match vm.ensure_initialized(&decl) {
                    Ok(()) => vm.exec_method(&decl, &method, &m.sig, &words, 0),
                    Err(e) => Err(e),
                },
                None => Err(VmError::NoSuchMethod(format!("{desc}->{}{}", m.name, m.sig))),
            }
        }
    };
    match result {
        Ok(o) => outcome_raw(o),
        Err(e) => {
            throw(e);
            0
        }
    }
}

pub(crate) fn new_object(clazz: usize, mid: usize, build: impl FnOnce(&[char]) -> Vec<Arg>) -> usize {
    let Some(desc) = class_desc(clazz) else {
        throw_class("Ljava/lang/NullPointerException;", "jclass null");
        return 0;
    };
    let vm = vm();
    let h = match vm.alloc_object(&desc) {
        Ok(h) => h,
        Err(e) => {
            throw(e);
            return 0;
        }
    };
    let obj = local(h);
    call_method(Kind::Nonvirtual, obj, clazz, mid, build);
    if registry::PENDING.load(Ordering::Acquire) != 0 {
        return 0;
    }
    obj
}

// ---- fields ----

fn static_owner(vm: &mut Vm, class: &str, name: &str, ty: &str) -> String {
    let mut c = Some(class.to_string());
    while let Some(cur) = c {
        vm.ensure_statics(&cur);
        let key = (cur.clone(), name.to_string(), ty.to_string());
        if vm.statics.contains_key(&key) || vm.statics_wide.contains_key(&key) {
            return cur;
        }
        c = vm.classes.get(&cur).and_then(|i| i.superclass.clone());
    }
    class.to_string()
}

pub(crate) fn get_field(obj: usize, fid: usize, is_static: bool) -> u64 {
    let f = unsafe { &*(fid as *const JField) };
    let vm = vm();
    let wide = f.ty == "J" || f.ty == "D";
    let is_ref = f.ty.starts_with('L') || f.ty.starts_with('[');
    let raw = if is_static {
        let owner = static_owner(vm, &f.class, &f.name, &f.ty);
        let _ = vm.ensure_initialized(&owner);
        if wide {
            vm.get_static_wide(&owner, &f.name, &f.ty)
        } else {
            vm.get_static(&owner, &f.name, &f.ty) as u64
        }
    } else {
        if obj == 0 {
            throw(VmError::NullPointer { pc: 0 });
            return 0;
        }
        let fr = asteroid_dex::FieldRef { class_type: f.class.clone(), name: f.name.clone(), field_type: f.ty.clone() };
        let r = if wide { vm.get_instance_field_wide(obj as u32, &fr, 0).map(|v| v as u64) } else { vm.get_instance_field(obj as u32, &fr, 0).map(|v| v as u64) };
        match r {
            Ok(v) => v,
            Err(e) => {
                throw(e);
                return 0;
            }
        }
    };
    if is_ref {
        local(raw as u32) as u64
    } else {
        raw
    }
}

pub(crate) fn set_field(obj: usize, fid: usize, is_static: bool, v: u64) {
    let f = unsafe { &*(fid as *const JField) };
    let vm = vm();
    let wide = f.ty == "J" || f.ty == "D";
    if is_static {
        let owner = static_owner(vm, &f.class, &f.name, &f.ty);
        let _ = vm.ensure_initialized(&owner);
        let key = (owner, f.name.clone(), f.ty.clone());
        if wide {
            vm.statics_wide.insert(key, v);
        } else {
            vm.statics.insert(key, v as u32);
        }
        return;
    }
    if obj == 0 {
        throw(VmError::NullPointer { pc: 0 });
        return;
    }
    let fr = asteroid_dex::FieldRef { class_type: f.class.clone(), name: f.name.clone(), field_type: f.ty.clone() };
    let r = if wide { vm.set_instance_field_wide(obj as u32, &fr, v as i64, 0) } else { vm.set_instance_field(obj as u32, &fr, v as u32, 0) };
    if let Err(e) = r {
        throw(e);
    }
}

// ---- arrays ----

fn elem_size(code: char) -> usize {
    match code {
        'Z' | 'B' => 1,
        'C' | 'S' => 2,
        'I' | 'F' => 4,
        _ => 8,
    }
}

fn elem_to_bytes(code: char, v: u64, out: &mut Vec<u8>) {
    match code {
        'Z' => out.push((v != 0) as u8),
        'B' => out.push(v as u8),
        'C' | 'S' => out.extend_from_slice(&(v as u16).to_le_bytes()),
        'I' | 'F' => out.extend_from_slice(&(v as u32).to_le_bytes()),
        _ => out.extend_from_slice(&v.to_le_bytes()),
    }
}

fn elem_from_bytes(code: char, b: &[u8]) -> u64 {
    match code {
        'Z' => (b[0] != 0) as u64,
        'B' => b[0] as i8 as i32 as u32 as u64,
        'C' => u16::from_le_bytes([b[0], b[1]]) as u64,
        'S' => i16::from_le_bytes([b[0], b[1]]) as i32 as u32 as u64,
        'I' | 'F' => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64,
        _ => u64::from_le_bytes(b[..8].try_into().unwrap_or([0; 8])),
    }
}

fn array_code(arr: usize) -> Option<char> {
    match vm().object(arr as u32).map(|o| &o.kind) {
        Some(ObjectKind::Array { elem_type, .. }) => elem_type.chars().next(),
        _ => None,
    }
}

pub(crate) fn new_prim_array(desc: &str, len: i32) -> usize {
    if len < 0 {
        throw(VmError::NegativeArraySize(len));
        return 0;
    }
    match vm().alloc_array(desc, len as usize) {
        Ok(h) => local(h),
        Err(e) => {
            throw(e);
            0
        }
    }
}

/// Pinned element copies: native pointer → (array, element code).
static PINNED: Mutex<Vec<(usize, u32, char)>> = Mutex::new(Vec::new());

pub(crate) unsafe fn array_elements(arr: usize, code: char, is_copy: *mut u8) -> *mut u8 {
    let vm = vm();
    let n = vm.array_len(arr as u32).unwrap_or(0);
    let mut bytes = Vec::with_capacity(n * elem_size(code));
    for i in 0..n {
        elem_to_bytes(code, vm.array_get_at(arr as u32, i).unwrap_or(0), &mut bytes);
    }
    let p = malloc_copy(&bytes, false);
    if !is_copy.is_null() {
        unsafe { *is_copy = 1 };
    }
    PINNED.lock().unwrap_or_else(|e| e.into_inner()).push((p as usize, arr as u32, code));
    p
}

pub(crate) unsafe fn release_elements(arr: usize, elems: *mut u8, mode: i32) {
    let code = {
        let pinned = PINNED.lock().unwrap_or_else(|e| e.into_inner());
        pinned.iter().find(|(p, _, _)| *p == elems as usize).map(|(_, _, c)| *c)
    };
    let Some(code) = code else { return };
    if mode == 0 || mode == 1 {
        let vm = vm();
        let n = vm.array_len(arr as u32).unwrap_or(0);
        let sz = elem_size(code);
        for i in 0..n {
            let b = unsafe { std::slice::from_raw_parts(elems.add(i * sz), sz) };
            let _ = vm.array_set_at(arr as u32, i, elem_from_bytes(code, b));
        }
    }
    if mode == 0 || mode == 2 {
        PINNED.lock().unwrap_or_else(|e| e.into_inner()).retain(|(p, _, _)| *p != elems as usize);
        unsafe { libc::free(elems as *mut _) };
    }
}

pub(crate) unsafe fn array_region(arr: usize, code: char, start: i32, len: i32, buf: *mut u8, write: bool) {
    let vm = vm();
    let n = vm.array_len(arr as u32).unwrap_or(0);
    if start < 0 || len < 0 || start as usize + len as usize > n {
        throw(VmError::ArrayIndexOutOfBounds { index: start + len, len: n, pc: 0 });
        return;
    }
    let sz = elem_size(code);
    for i in 0..len as usize {
        let idx = start as usize + i;
        if write {
            let b = unsafe { std::slice::from_raw_parts(buf.add(i * sz), sz) };
            let _ = vm.array_set_at(arr as u32, idx, elem_from_bytes(code, b));
        } else {
            let mut tmp = Vec::with_capacity(8);
            elem_to_bytes(code, vm.array_get_at(arr as u32, idx).unwrap_or(0), &mut tmp);
            unsafe { std::ptr::copy_nonoverlapping(tmp.as_ptr(), buf.add(i * sz), sz) };
        }
    }
}

// ---- the hand-written entries ----

unsafe extern "C" fn j_GetVersion(_env: *mut JniEnv) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    0x0001_0006
}

unsafe extern "C" fn j_DefineClass(_env: *mut JniEnv, name: *const c_char, _loader: usize, _buf: *const u8, _len: i32) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    throw_class("Ljava/lang/UnsupportedOperationException;", &format!("DefineClass {}", cstr(name)));
    0
}

unsafe extern "C" fn j_FindClass(_env: *mut JniEnv, name: *const c_char) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    let n = cstr(name).replace('.', "/");
    let vm = vm();
    let desc = vm.class_here(&if n.starts_with('[') { n.clone() } else { format!("L{n};") });
    if !n.starts_with('[') && !vm.classes.contains_key(&desc) {
        // Core library types the port has no model for (interfaces
        // like java.util.concurrent.ScheduledFuture): native code only
        // needs the class to exist; a NoClassDefFoundError here aborts
        // the whole process (fbjni). Methods resolve on the instances.
        if n.starts_with("java/") || n.starts_with("javax/") {
            vm.classes.insert(desc.clone(), crate::object::ClassInfo {
                descriptor: desc.clone(),
                superclass: Some("Ljava/lang/Object;".into()),
                static_fields: Vec::new(),
                instance_fields: Vec::new(),
                methods: Vec::new(),
            });
            vm.log_framework(format!("JNI FindClass({n}): clase del núcleo sin modelo, registrada vacía"));
        } else {
            throw_class("Ljava/lang/NoClassDefFoundError;", &n);
            return 0;
        }
    }
    match vm.class_object_for(&desc) {
        Ok(h) => local(h),
        Err(e) => {
            throw(e);
            0
        }
    }
}

unsafe extern "C" fn j_FromReflectedMethod(_env: *mut JniEnv, _m: usize) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    throw_class("Ljava/lang/UnsupportedOperationException;", "FromReflectedMethod");
    0
}
unsafe extern "C" fn j_FromReflectedField(_env: *mut JniEnv, _f: usize) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    throw_class("Ljava/lang/UnsupportedOperationException;", "FromReflectedField");
    0
}
unsafe extern "C" fn j_ToReflectedMethod(_env: *mut JniEnv, _c: usize, _m: usize, _s: u8) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    throw_class("Ljava/lang/UnsupportedOperationException;", "ToReflectedMethod");
    0
}
unsafe extern "C" fn j_ToReflectedField(_env: *mut JniEnv, _c: usize, _f: usize, _s: u8) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    throw_class("Ljava/lang/UnsupportedOperationException;", "ToReflectedField");
    0
}

unsafe extern "C" fn j_GetSuperclass(_env: *mut JniEnv, clazz: usize) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    let vm = vm();
    let Some(desc) = class_desc(clazz) else { return 0 };
    let sup = vm.classes.get(&desc).and_then(|c| c.superclass.clone());
    match sup {
        Some(s) => vm.class_object_for(&s).map(local).unwrap_or(0),
        None => 0,
    }
}

unsafe extern "C" fn j_IsAssignableFrom(_env: *mut JniEnv, c1: usize, c2: usize) -> u8 {
    let _gil = crate::native::gil::Guard::enter();
    match (class_desc(c1), class_desc(c2)) {
        (Some(a), Some(b)) => vm().class_assignable(&a, &b) as u8,
        _ => 0,
    }
}

unsafe extern "C" fn j_Throw(_env: *mut JniEnv, obj: usize) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    registry::PENDING.store(obj as u32, Ordering::Release);
    0
}

unsafe extern "C" fn j_ThrowNew(_env: *mut JniEnv, clazz: usize, msg: *const c_char) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    let Some(desc) = class_desc(clazz) else { return -1 };
    throw(VmError::Throw(desc, cstr(msg)));
    0
}

unsafe extern "C" fn j_ExceptionOccurred(_env: *mut JniEnv) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    local(registry::PENDING.load(Ordering::Acquire))
}

unsafe extern "C" fn j_ExceptionDescribe(_env: *mut JniEnv) {
    let _gil = crate::native::gil::Guard::enter();
    let h = registry::PENDING.load(Ordering::Acquire);
    if h != 0 {
        eprintln!("JNI ExceptionDescribe: {}", vm().describe_exception(h));
    }
}

unsafe extern "C" fn j_ExceptionClear(_env: *mut JniEnv) {
    let _gil = crate::native::gil::Guard::enter();
    registry::PENDING.store(0, Ordering::Release);
}

unsafe extern "C" fn j_ExceptionCheck(_env: *mut JniEnv) -> u8 {
    let _gil = crate::native::gil::Guard::enter();
    (registry::PENDING.load(Ordering::Acquire) != 0) as u8
}

unsafe extern "C" fn j_FatalError(_env: *mut JniEnv, msg: *const c_char) {
    let _gil = crate::native::gil::Guard::enter();
    eprintln!("JNI FatalError: {}", cstr(msg));
    std::process::abort();
}

unsafe extern "C" fn j_PushLocalFrame(_env: *mut JniEnv, _cap: i32) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    0
}
unsafe extern "C" fn j_PopLocalFrame(_env: *mut JniEnv, result: usize) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    result
}
unsafe extern "C" fn j_EnsureLocalCapacity(_env: *mut JniEnv, _cap: i32) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    0
}

unsafe extern "C" fn j_NewGlobalRef(_env: *mut JniEnv, obj: usize) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    if obj != 0 {
        registry::GLOBALS.lock().unwrap_or_else(|e| e.into_inner()).push(obj as u32);
    }
    obj
}
unsafe extern "C" fn j_DeleteGlobalRef(_env: *mut JniEnv, obj: usize) {
    let _gil = crate::native::gil::Guard::enter();
    let mut g = registry::GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = g.iter().position(|h| *h == obj as u32) {
        g.swap_remove(i);
    }
}
unsafe extern "C" fn j_NewWeakGlobalRef(env: *mut JniEnv, obj: usize) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    unsafe { j_NewGlobalRef(env, obj) }
}
unsafe extern "C" fn j_DeleteWeakGlobalRef(env: *mut JniEnv, obj: usize) {
    let _gil = crate::native::gil::Guard::enter();
    unsafe { j_DeleteGlobalRef(env, obj) }
}
unsafe extern "C" fn j_DeleteLocalRef(_env: *mut JniEnv, _obj: usize) {}
unsafe extern "C" fn j_NewLocalRef(_env: *mut JniEnv, obj: usize) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    local(obj as u32)
}
unsafe extern "C" fn j_IsSameObject(_env: *mut JniEnv, a: usize, b: usize) -> u8 {
    let _gil = crate::native::gil::Guard::enter();
    (a == b) as u8
}
unsafe extern "C" fn j_GetObjectRefType(_env: *mut JniEnv, obj: usize) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    if obj == 0 {
        0
    } else if registry::GLOBALS.lock().unwrap_or_else(|e| e.into_inner()).contains(&(obj as u32)) {
        2
    } else {
        1
    }
}

unsafe extern "C" fn j_AllocObject(_env: *mut JniEnv, clazz: usize) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    let Some(desc) = class_desc(clazz) else { return 0 };
    match vm().alloc_object(&desc) {
        Ok(h) => local(h),
        Err(e) => {
            throw(e);
            0
        }
    }
}

unsafe extern "C" fn j_GetObjectClass(_env: *mut JniEnv, obj: usize) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    let vm = vm();
    let Some(c) = vm.object_class(obj as u32).map(str::to_string) else { return 0 };
    vm.class_object_for(&c).map(local).unwrap_or(0)
}

unsafe extern "C" fn j_IsInstanceOf(_env: *mut JniEnv, obj: usize, clazz: usize) -> u8 {
    let _gil = crate::native::gil::Guard::enter();
    if obj == 0 {
        return 1;
    }
    let vm = vm();
    match (vm.object_class(obj as u32).map(str::to_string), class_desc(clazz)) {
        (Some(c), Some(d)) => vm.class_assignable(&c, &d) as u8,
        _ => 0,
    }
}

fn method_id(clazz: usize, name: *const c_char, sig: *const c_char, is_static: bool) -> usize {
    let Some(desc) = class_desc(clazz) else {
        throw_class("Ljava/lang/NullPointerException;", "jclass null");
        return 0;
    };
    let vm = vm();
    let (n, s) = (cstr(name), vm.signature_in(&desc, &cstr(sig)));
    if is_static {
        if let Err(e) = vm.ensure_initialized(&desc) {
            throw(e);
            return 0;
        }
    }
    // Una interfaz o clase del framework hereda los métodos de sus
    // superinterfaces (ScheduledFuture.cancel viene de Future). La llamada
    // es virtual sobre la clase real del objeto, que decide si existe.
    let framework = !is_static && crate::api37::api_type(&desc).is_some();
    if framework && vm.find_method_declaring(&desc, &n, &s).is_none() {
        vm.log_framework(format!("JNI GetMethodID {desc}->{n}{s}: se resuelve en la clase del objeto"));
        return intern_method(&desc, &n, &s);
    }
    if vm.find_method_declaring(&desc, &n, &s).is_none() {
        throw_class("Ljava/lang/NoSuchMethodError;", &format!("no {} method \"{}{}\" in class {}", if is_static { "static" } else { "non-static" }, n, s, desc));
        return 0;
    }
    intern_method(&desc, &n, &s)
}

unsafe extern "C" fn j_GetMethodID(_env: *mut JniEnv, clazz: usize, name: *const c_char, sig: *const c_char) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    method_id(clazz, name, sig, false)
}
unsafe extern "C" fn j_GetStaticMethodID(_env: *mut JniEnv, clazz: usize, name: *const c_char, sig: *const c_char) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    method_id(clazz, name, sig, true)
}

fn field_id(clazz: usize, name: *const c_char, sig: *const c_char, is_static: bool) -> usize {
    let Some(desc) = class_desc(clazz) else {
        throw_class("Ljava/lang/NullPointerException;", "jclass null");
        return 0;
    };
    if is_static {
        if let Err(e) = vm().ensure_initialized(&desc) {
            throw(e);
            return 0;
        }
    }
    intern_field(&desc, &cstr(name), &vm().signature_in(&desc, &cstr(sig)))
}

unsafe extern "C" fn j_GetFieldID(_env: *mut JniEnv, clazz: usize, name: *const c_char, sig: *const c_char) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    field_id(clazz, name, sig, false)
}
unsafe extern "C" fn j_GetStaticFieldID(_env: *mut JniEnv, clazz: usize, name: *const c_char, sig: *const c_char) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    field_id(clazz, name, sig, true)
}

unsafe extern "C" fn j_NewString(_env: *mut JniEnv, chars: *const u16, len: i32) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    let units = if chars.is_null() || len <= 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(chars, len as usize) } };
    local(vm().alloc_string(&String::from_utf16_lossy(units)))
}
unsafe extern "C" fn j_GetStringLength(_env: *mut JniEnv, s: usize) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    string_units(s).len() as i32
}
unsafe extern "C" fn j_GetStringChars(_env: *mut JniEnv, s: usize, is_copy: *mut u8) -> *const u16 {
    let _gil = crate::native::gil::Guard::enter();
    let units = string_units(s);
    let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
    if !is_copy.is_null() {
        unsafe { *is_copy = 1 };
    }
    malloc_copy(&bytes, false) as *const u16
}
unsafe extern "C" fn j_ReleaseStringChars(_env: *mut JniEnv, _s: usize, chars: *const u16) {
    let _gil = crate::native::gil::Guard::enter();
    unsafe { libc::free(chars as *mut _) };
}
unsafe extern "C" fn j_NewStringUTF(_env: *mut JniEnv, utf: *const c_char) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    if utf.is_null() {
        return 0;
    }
    let b = unsafe { CStr::from_ptr(utf) }.to_bytes();
    local(vm().alloc_string(&mutf8_decode(b)))
}
unsafe extern "C" fn j_GetStringUTFLength(_env: *mut JniEnv, s: usize) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    mutf8_encode(&string_units(s)).len() as i32
}
unsafe extern "C" fn j_GetStringUTFChars(_env: *mut JniEnv, s: usize, is_copy: *mut u8) -> *const c_char {
    let _gil = crate::native::gil::Guard::enter();
    if !is_copy.is_null() {
        unsafe { *is_copy = 1 };
    }
    malloc_copy(&mutf8_encode(&string_units(s)), true) as *const c_char
}
unsafe extern "C" fn j_ReleaseStringUTFChars(_env: *mut JniEnv, _s: usize, chars: *const c_char) {
    let _gil = crate::native::gil::Guard::enter();
    unsafe { libc::free(chars as *mut _) };
}
unsafe extern "C" fn j_GetStringRegion(_env: *mut JniEnv, s: usize, start: i32, len: i32, buf: *mut u16) {
    let _gil = crate::native::gil::Guard::enter();
    let u = string_units(s);
    if start < 0 || len < 0 || start as usize + len as usize > u.len() {
        throw_class("Ljava/lang/StringIndexOutOfBoundsException;", "GetStringRegion");
        return;
    }
    unsafe { std::ptr::copy_nonoverlapping(u[start as usize..].as_ptr(), buf, len as usize) };
}
unsafe extern "C" fn j_GetStringUTFRegion(_env: *mut JniEnv, s: usize, start: i32, len: i32, buf: *mut c_char) {
    let _gil = crate::native::gil::Guard::enter();
    let u = string_units(s);
    if start < 0 || len < 0 || start as usize + len as usize > u.len() {
        throw_class("Ljava/lang/StringIndexOutOfBoundsException;", "GetStringUTFRegion");
        return;
    }
    let b = mutf8_encode(&u[start as usize..start as usize + len as usize]);
    unsafe {
        std::ptr::copy_nonoverlapping(b.as_ptr(), buf as *mut u8, b.len());
        *buf.add(b.len()) = 0;
    }
}
unsafe extern "C" fn j_GetStringCritical(env: *mut JniEnv, s: usize, is_copy: *mut u8) -> *const u16 {
    let _gil = crate::native::gil::Guard::enter();
    unsafe { j_GetStringChars(env, s, is_copy) }
}
unsafe extern "C" fn j_ReleaseStringCritical(env: *mut JniEnv, s: usize, chars: *const u16) {
    let _gil = crate::native::gil::Guard::enter();
    unsafe { j_ReleaseStringChars(env, s, chars) }
}

unsafe extern "C" fn j_GetArrayLength(_env: *mut JniEnv, arr: usize) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    vm().array_len(arr as u32).unwrap_or(0) as i32
}
unsafe extern "C" fn j_NewObjectArray(_env: *mut JniEnv, len: i32, elem: usize, init: usize) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    let Some(desc) = class_desc(elem) else { return 0 };
    let a = new_prim_array(&format!("[{desc}"), len);
    if a != 0 && init != 0 {
        for i in 0..len as usize {
            let _ = vm().array_set_at(a as u32, i, init as u64);
        }
    }
    a
}
unsafe extern "C" fn j_GetObjectArrayElement(_env: *mut JniEnv, arr: usize, i: i32) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    match vm().array_get_at(arr as u32, i as usize) {
        Ok(v) => local(v as u32),
        Err(_) => {
            throw(VmError::ArrayIndexOutOfBounds { index: i, len: vm().array_len(arr as u32).unwrap_or(0), pc: 0 });
            0
        }
    }
}
unsafe extern "C" fn j_SetObjectArrayElement(_env: *mut JniEnv, arr: usize, i: i32, v: usize) {
    let _gil = crate::native::gil::Guard::enter();
    if vm().array_set_at(arr as u32, i as usize, v as u64).is_err() {
        throw(VmError::ArrayIndexOutOfBounds { index: i, len: vm().array_len(arr as u32).unwrap_or(0), pc: 0 });
    }
}
unsafe extern "C" fn j_GetPrimitiveArrayCritical(_env: *mut JniEnv, arr: usize, is_copy: *mut u8) -> *mut u8 {
    let _gil = crate::native::gil::Guard::enter();
    let code = array_code(arr).unwrap_or('B');
    unsafe { array_elements(arr, code, is_copy) }
}
unsafe extern "C" fn j_ReleasePrimitiveArrayCritical(_env: *mut JniEnv, arr: usize, elems: *mut u8, mode: i32) {
    let _gil = crate::native::gil::Guard::enter();
    unsafe { release_elements(arr, elems, mode) }
}

#[repr(C)]
struct NativeMethod {
    name: *const c_char,
    signature: *const c_char,
    fn_ptr: usize,
}

unsafe extern "C" fn j_RegisterNatives(_env: *mut JniEnv, clazz: usize, methods: *const NativeMethod, n: i32) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    let Some(desc) = class_desc(clazz) else { return -1 };
    for i in 0..n.max(0) as usize {
        let m = unsafe { &*methods.add(i) };
        registry::bind(&desc, &cstr(m.name), &cstr(m.signature), m.fn_ptr);
    }
    0
}
unsafe extern "C" fn j_UnregisterNatives(_env: *mut JniEnv, clazz: usize) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    if let Some(desc) = class_desc(clazz) {
        registry::unbind_class(&desc);
    }
    0
}
unsafe extern "C" fn j_MonitorEnter(_env: *mut JniEnv, _obj: usize) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    0
}
unsafe extern "C" fn j_MonitorExit(_env: *mut JniEnv, _obj: usize) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    0
}
unsafe extern "C" fn j_GetJavaVM(_env: *mut JniEnv, out: *mut *mut JavaVm) -> i32 {
    let _gil = crate::native::gil::Guard::enter();
    unsafe { *out = java_vm_ptr() };
    0
}

unsafe extern "C" fn j_NewDirectByteBuffer(_env: *mut JniEnv, addr: *mut u8, cap: i64) -> usize {
    let _gil = crate::native::gil::Guard::enter();
    // La misma memoria: lo que escriba Java lo ve el código nativo.
    let data = if addr.is_null() || cap <= 0 { Vec::new().into() } else { unsafe { crate::bytes::SharedBytes::foreign(addr, cap as usize) } };
    let n = data.len();
    local(vm().new_byte_buffer("Ljava/nio/ByteBuffer;", data, 0, n, false, 1))
}
unsafe extern "C" fn j_GetDirectBufferAddress(_env: *mut JniEnv, buf: usize) -> *mut u8 {
    let _gil = crate::native::gil::Guard::enter();
    // The buffer's own bytes never move, so native code reads/writes the Java
    // buffer in place, as with a real direct buffer.
    // Un buffer hecho con wrap(tabla) no es directo.
    if vm().obj_field(buf as u32, "Ljava/nio/ByteBuffer;", "a2:backing", "[B") != 0 && !matches!(vm().object(buf as u32).map(|o| &o.kind), Some(ObjectKind::RustByteBuffer { data, .. }) if data.direct) {
        return std::ptr::null_mut();
    }
    match vm().heap.get_mut((buf as u32).wrapping_sub(1) as usize).map(|o| &mut o.kind) {
        Some(ObjectKind::RustByteBuffer { data, .. }) if !data.is_empty() => data.as_mut_ptr(),
        _ => std::ptr::null_mut(),
    }
}
unsafe extern "C" fn j_GetDirectBufferCapacity(_env: *mut JniEnv, buf: usize) -> i64 {
    let _gil = crate::native::gil::Guard::enter();
    match vm().object(buf as u32).map(|o| &o.kind) {
        Some(ObjectKind::RustByteBuffer { data, scale, .. }) => (data.len() / (*scale).max(1)) as i64,
        _ => -1,
    }
}

include!("jni_table.rs");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures() {
        assert_eq!(sig_types("(IDJFIIIIDF)D"), (vec!['I', 'D', 'J', 'F', 'I', 'I', 'I', 'I', 'D', 'F'], 'D'));
        assert_eq!(sig_types("([I[[Ljava/lang/String;Z)Ljava/lang/Object;"), (vec!['L', 'L', 'Z'], 'L'));
        assert_eq!(sig_types("()V"), (vec![], 'V'));
    }

    #[test]
    fn mutf8() {
        let s = "a\u{0}ñ€😀";
        let u: Vec<u16> = s.encode_utf16().collect();
        let e = mutf8_encode(&u);
        assert_eq!(&e[1..3], &[0xc0, 0x80]);
        assert_eq!(mutf8_decode(&e), s);
    }

    #[test]
    fn table_complete() {
        let t = table();
        for (i, n) in NAMES.iter().enumerate() {
            assert_eq!(t[i] == 0, n.starts_with("reserved"), "{n}");
        }
    }
}
