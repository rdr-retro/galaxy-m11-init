//! Builds a synthetic Android 2.x APK in code (ZIP stored entries,
//! binary AXML manifest, resources.arsc, minimal DEX v035) and opens it.
//! No binary fixtures in the repo (PORTING.md rule).

use asteroid_apk::res::{identifier_in, resource_name_in};
use asteroid_apk::{zip_entries, zip_extract, Apk};

fn u16b(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn u32b(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// UTF-16 string pool chunk.
fn string_pool(strings: &[&str]) -> Vec<u8> {
    let mut offsets = Vec::new();
    let mut body = Vec::new();
    for s in strings {
        offsets.push(body.len() as u32);
        let units: Vec<u16> = s.encode_utf16().collect();
        u16b(&mut body, units.len() as u16);
        for u in units {
            u16b(&mut body, u);
        }
        u16b(&mut body, 0);
    }
    pad4(&mut body);
    let header_size = 28usize;
    let strings_start = header_size + strings.len() * 4;
    let size = strings_start + body.len();
    let mut out = Vec::new();
    u16b(&mut out, 0x0001);
    u16b(&mut out, header_size as u16);
    u32b(&mut out, size as u32);
    u32b(&mut out, strings.len() as u32);
    u32b(&mut out, 0); // style count
    u32b(&mut out, 0); // flags: UTF-16
    u32b(&mut out, strings_start as u32);
    u32b(&mut out, 0); // styles start
    for o in offsets {
        u32b(&mut out, o);
    }
    out.extend_from_slice(&body);
    out
}

struct Attr {
    name: u32,
    raw: u32,
    data_type: u8,
    data: u32,
}
fn attr_str(name: u32, value: u32) -> Attr {
    Attr {
        name,
        raw: value,
        data_type: 0x03,
        data: value,
    }
}
fn attr_int(name: u32, value: i32) -> Attr {
    Attr {
        name,
        raw: 0xFFFF_FFFF,
        data_type: 0x10,
        data: value as u32,
    }
}
fn attr_ref(name: u32, res: u32) -> Attr {
    Attr {
        name,
        raw: 0xFFFF_FFFF,
        data_type: 0x01,
        data: res,
    }
}

fn start_element(name: u32, attrs: &[Attr]) -> Vec<u8> {
    let mut out = Vec::new();
    let size = 36 + attrs.len() * 20;
    u16b(&mut out, 0x0102);
    u16b(&mut out, 16);
    u32b(&mut out, size as u32);
    u32b(&mut out, 0); // line number
    u32b(&mut out, 0xFFFF_FFFF); // comment
    u32b(&mut out, 0xFFFF_FFFF); // ns
    u32b(&mut out, name);
    u16b(&mut out, 20); // attributeStart
    u16b(&mut out, 20); // attributeSize
    u16b(&mut out, attrs.len() as u16);
    u16b(&mut out, 0); // id index
    u16b(&mut out, 0); // class index
    u16b(&mut out, 0); // style index
    for a in attrs {
        u32b(&mut out, 0xFFFF_FFFF); // ns
        u32b(&mut out, a.name);
        u32b(&mut out, a.raw);
        u16b(&mut out, 8); // Res_value size
        out.push(0);
        out.push(a.data_type);
        u32b(&mut out, a.data);
    }
    out
}
fn end_element(name: u32) -> Vec<u8> {
    let mut out = Vec::new();
    u16b(&mut out, 0x0103);
    u16b(&mut out, 16);
    u32b(&mut out, 24);
    u32b(&mut out, 0);
    u32b(&mut out, 0xFFFF_FFFF);
    u32b(&mut out, 0xFFFF_FFFF);
    u32b(&mut out, name);
    out
}

// String pool indexes for the synthetic manifest.
const S: &[&str] = &[
    "manifest",                         // 0
    "package",                          // 1
    "es.raul.hola",                     // 2
    "versionCode",                      // 3
    "versionName",                      // 4
    "1.0",                              // 5
    "uses-sdk",                         // 6
    "minSdkVersion",                    // 7
    "targetSdkVersion",                 // 8
    "uses-permission",                  // 9
    "name",                             // 10
    "android.permission.INTERNET",      // 11
    "application",                      // 12
    "label",                            // 13
    "activity",                         // 14
    ".MainActivity",                    // 15
    "intent-filter",                    // 16
    "action",                           // 17
    "android.intent.action.MAIN",       // 18
    "category",                         // 19
    "android.intent.category.LAUNCHER", // 20
];

fn manifest_axml() -> Vec<u8> {
    let mut chunks = string_pool(S);
    chunks.extend(start_element(
        0,
        &[attr_str(1, 2), attr_int(3, 1), attr_str(4, 5)],
    ));
    chunks.extend(start_element(6, &[attr_int(7, 7), attr_int(8, 7)]));
    chunks.extend(end_element(6));
    chunks.extend(start_element(9, &[attr_str(10, 11)]));
    chunks.extend(end_element(9));
    chunks.extend(start_element(12, &[attr_ref(13, 0x7f04_0000)]));
    chunks.extend(start_element(14, &[attr_str(10, 15)]));
    chunks.extend(start_element(16, &[]));
    chunks.extend(start_element(17, &[attr_str(10, 18)]));
    chunks.extend(end_element(17));
    chunks.extend(start_element(19, &[attr_str(10, 20)]));
    chunks.extend(end_element(19));
    chunks.extend(end_element(16));
    chunks.extend(end_element(14));
    chunks.extend(end_element(12));
    chunks.extend(end_element(0));
    let mut out = Vec::new();
    u16b(&mut out, 0x0003);
    u16b(&mut out, 8);
    u32b(&mut out, (8 + chunks.len()) as u32);
    out.extend(chunks);
    out
}

fn resources_arsc() -> Vec<u8> {
    resource_variants(&["Hola"], &[0])
}

fn resource_variants(strings: &[&str], densities: &[u16]) -> Vec<u8> {
    let global = string_pool(strings);
    // Package chunk: header 284 bytes (8 + id + name[128] u16 + 4 u32)
    let mut pkg_body = Vec::new();
    // typeSpec chunk for type id 4
    let mut spec = Vec::new();
    u16b(&mut spec, 0x0202);
    u16b(&mut spec, 16);
    u32b(&mut spec, 20);
    spec.push(4);
    spec.push(0);
    u16b(&mut spec, 0);
    u32b(&mut spec, 1); // entry count
    u32b(&mut spec, 0); // config flags
    pkg_body.extend(spec);
    // Type chunk id 4, one entry with a TYPE_STRING value per density.
    let mut ty = Vec::new();
    let type_header = 52usize; // 8 + id/flags/reserved + count + start + config(32)
    let entries_start = type_header + 4; // one u32 offset
    let entry_size = 16usize; // entry(8) + Res_value(8)
    u16b(&mut ty, 0x0201);
    u16b(&mut ty, type_header as u16);
    u32b(&mut ty, (entries_start + entry_size) as u32);
    ty.push(4);
    ty.push(0);
    u16b(&mut ty, 0);
    u32b(&mut ty, 1); // entry count
    u32b(&mut ty, entries_start as u32);
    u32b(&mut ty, 32); // ResTable_config.size
    ty.extend(std::iter::repeat_n(0u8, 28));
    u32b(&mut ty, 0); // offset of entry 0
    u16b(&mut ty, 8); // entry size
    u16b(&mut ty, 0); // flags: not complex
    u32b(&mut ty, 0); // key index
    u16b(&mut ty, 8); // Res_value size
    ty.push(0);
    ty.push(0x03); // TYPE_STRING
    for (index, density) in densities.iter().enumerate() {
        ty[34..36].copy_from_slice(&density.to_le_bytes()); // config.density
        pkg_body.extend_from_slice(&ty);
        u32b(&mut pkg_body, index as u32);
    }

    // Type/key string pools after the type chunks, as aapt writes
    // them: type id 4 = "string", entry 0 key = "app_name".
    let pkg_header = 284usize;
    let type_strings = string_pool(&["attr", "drawable", "layout", "string"]);
    let key_strings = string_pool(&["app_name"]);
    let type_strings_off = pkg_header + pkg_body.len();
    let key_strings_off = type_strings_off + type_strings.len();
    pkg_body.extend(type_strings);
    pkg_body.extend(key_strings);

    let mut pkg = Vec::new();
    u16b(&mut pkg, 0x0200);
    u16b(&mut pkg, pkg_header as u16);
    u32b(&mut pkg, (pkg_header + pkg_body.len()) as u32);
    u32b(&mut pkg, 0x7f);
    let name: Vec<u16> = "es.raul.hola".encode_utf16().collect();
    for i in 0..128 {
        u16b(&mut pkg, *name.get(i).unwrap_or(&0));
    }
    u32b(&mut pkg, type_strings_off as u32);
    u32b(&mut pkg, 0);
    u32b(&mut pkg, key_strings_off as u32);
    u32b(&mut pkg, 0);
    pkg.extend(pkg_body);

    let mut out = Vec::new();
    u16b(&mut out, 0x0002);
    u16b(&mut out, 12);
    u32b(&mut out, (12 + global.len() + pkg.len()) as u32);
    u32b(&mut out, 1); // package count
    out.extend(global);
    out.extend(pkg);
    out
}

fn minimal_dex() -> Vec<u8> {
    let strings = [
        "Landroid/app/Activity;",
        "Les/raul/hola/MainActivity;",
        "MainActivity.java",
    ];
    // Layout: header 112, string_ids, type_ids, class_defs, string data.
    let string_ids_off = 112usize;
    let type_ids_off = string_ids_off + strings.len() * 4;
    let class_defs_off = type_ids_off + 2 * 4;
    let data_off = class_defs_off + 32;
    let mut string_data = Vec::new();
    let mut string_offsets = Vec::new();
    for s in strings {
        string_offsets.push((data_off + string_data.len()) as u32);
        string_data.push(s.len() as u8); // uleb128 length (<128)
        string_data.extend_from_slice(s.as_bytes());
        string_data.push(0);
    }
    let file_size = data_off + string_data.len();
    let mut out = vec![0u8; file_size];
    out[0..8].copy_from_slice(b"dex\n035\0");
    let put32 = |out: &mut Vec<u8>, off: usize, v: u32| {
        out[off..off + 4].copy_from_slice(&v.to_le_bytes());
    };
    put32(&mut out, 32, file_size as u32);
    put32(&mut out, 36, 112);
    put32(&mut out, 40, 0x1234_5678);
    put32(&mut out, 56, strings.len() as u32);
    put32(&mut out, 60, string_ids_off as u32);
    put32(&mut out, 64, 2);
    put32(&mut out, 68, type_ids_off as u32);
    // proto/field/method ids: zero (offsets left 0)
    put32(&mut out, 96, 1);
    put32(&mut out, 100, class_defs_off as u32);
    put32(&mut out, 104, string_data.len() as u32);
    put32(&mut out, 108, data_off as u32);
    for (i, off) in string_offsets.iter().enumerate() {
        put32(&mut out, string_ids_off + i * 4, *off);
    }
    put32(&mut out, type_ids_off, 0); // type 0 -> Activity descriptor
    put32(&mut out, type_ids_off + 4, 1); // type 1 -> MainActivity descriptor
                                          // class_def: class_idx=1, access=public, superclass_idx=0, rest 0 except source
    put32(&mut out, class_defs_off, 1);
    put32(&mut out, class_defs_off + 4, 0x1);
    put32(&mut out, class_defs_off + 8, 0);
    put32(&mut out, class_defs_off + 16, 2);
    out[data_off..].copy_from_slice(&string_data);
    out
}

fn zip_stored(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, body) in entries {
        let local_off = out.len();
        u32b(&mut out, 0x0403_4b50);
        u16b(&mut out, 20);
        u16b(&mut out, 0);
        u16b(&mut out, 0); // stored
        u16b(&mut out, 0);
        u16b(&mut out, 0);
        u32b(&mut out, 0); // crc (not verified by opener)
        u32b(&mut out, body.len() as u32);
        u32b(&mut out, body.len() as u32);
        u16b(&mut out, name.len() as u16);
        u16b(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(body);

        u32b(&mut central, 0x0201_4b50);
        u16b(&mut central, 20);
        u16b(&mut central, 20);
        u16b(&mut central, 0);
        u16b(&mut central, 0);
        u16b(&mut central, 0);
        u16b(&mut central, 0);
        u32b(&mut central, 0);
        u32b(&mut central, body.len() as u32);
        u32b(&mut central, body.len() as u32);
        u16b(&mut central, name.len() as u16);
        u16b(&mut central, 0);
        u16b(&mut central, 0);
        u16b(&mut central, 0);
        u16b(&mut central, 0);
        u32b(&mut central, 0);
        u32b(&mut central, local_off as u32);
        central.extend_from_slice(name.as_bytes());
    }
    let central_off = out.len();
    out.extend_from_slice(&central);
    u32b(&mut out, 0x0605_4b50);
    u16b(&mut out, 0);
    u16b(&mut out, 0);
    u16b(&mut out, entries.len() as u16);
    u16b(&mut out, entries.len() as u16);
    u32b(&mut out, central.len() as u32);
    u32b(&mut out, central_off as u32);
    u16b(&mut out, 0);
    out
}

fn synthetic_apk() -> Vec<u8> {
    zip_stored(&[
        ("AndroidManifest.xml", manifest_axml()),
        ("resources.arsc", resources_arsc()),
        ("classes.dex", minimal_dex()),
    ])
}

#[test]
fn launcher_uses_native_icon_pixels_at_display_density() {
    use asteroid_vm::gui::Framebuffer;

    let paths = ["res/mipmap-mdpi/icon.png", "res/mipmap-xhdpi/icon.png"];
    let data = zip_stored(&[
        ("AndroidManifest.xml", manifest_axml()),
        ("resources.arsc", resource_variants(&paths, &[160, 320])),
        (paths[0], Framebuffer::new(48, 48, 0xffff0000).to_png()),
        (paths[1], Framebuffer::new(96, 96, 0xff00ff00).to_png()),
        ("classes.dex", minimal_dex()),
    ]);
    let mut apk = Apk::open_metadata(&data).unwrap();
    apk.manifest.application_icon = Some(0x7f04_0000);
    let icon = apk.icon_image_for_density(2.0).unwrap();
    assert_eq!((icon.width, icon.height), (96, 96));
    assert_eq!(icon.pixels[0], 0xff00ff00);
    let default = apk.icon_image().unwrap();
    assert_eq!((default.width, default.height), (48, 48));
    assert_eq!(default.pixels[0], 0xffff0000);
    assert_eq!(apk.resolve_string(0x7f04_0000).as_deref(), Some(paths[0]));
}

#[test]
fn opens_synthetic_android2_apk() {
    let apk = Apk::open(&synthetic_apk()).expect("synthetic APK must open");
    assert_eq!(apk.manifest.package, "es.raul.hola");
    assert_eq!(apk.manifest.version_code, Some(1));
    assert_eq!(apk.manifest.version_name.as_deref(), Some("1.0"));
    assert_eq!(apk.manifest.min_sdk, Some(7));
    assert_eq!(apk.manifest.target_sdk, Some(7));
    assert_eq!(apk.manifest.permissions, ["android.permission.INTERNET"]);
    let launcher = apk.manifest.launcher_activity().expect("launcher activity");
    assert_eq!(
        apk.manifest.qualified(launcher),
        "es.raul.hola.MainActivity"
    );
    assert_eq!(apk.launcher_class_in_dex(), Some(true));
    assert_eq!(apk.dex.classes.len(), 1);
    assert_eq!(
        apk.dex.classes[0].superclass.as_deref(),
        Some("Landroid/app/Activity;")
    );
    let res = apk.resource_table().expect("resources.arsc parsed");
    assert_eq!(res.packages[0].name, "es.raul.hola");
    assert_eq!(res.packages[0].id, 0x7f);
    assert_eq!(apk.resolve_string(0x7f04_0000).as_deref(), Some("Hola"));
}

#[test]
fn resource_name_round_trips_through_identifier() {
    // Theme/skin resolvers (ES File Explorer) do
    // id -> getResourceEntryName -> getIdentifier(name, type, pkg).
    // An empty entry name resolves to id 0 there.
    let arsc = resources_arsc();
    assert_eq!(
        resource_name_in(&arsc, 0x7f04_0000),
        Some((
            "es.raul.hola".to_string(),
            "string".to_string(),
            "app_name".to_string()
        ))
    );
    assert_eq!(
        identifier_in(&arsc, "app_name", "string", "es.raul.hola"),
        Some(0x7f04_0000)
    );
    assert_eq!(resource_name_in(&arsc, 0x7f04_0001), None);
    assert_eq!(resource_name_in(&arsc, 0), None);
}

#[test]
fn rejects_non_apk_and_missing_pieces() {
    assert!(Apk::open(b"not a zip at all, just text padding........").is_err());
    let no_dex = zip_stored(&[("AndroidManifest.xml", manifest_axml())]);
    let err = Apk::open(&no_dex).unwrap_err();
    assert!(err.to_string().contains("classes.dex"), "got: {err}");
}

#[test]
fn zip_extract_deflated_entry() {
    // Raw DEFLATE (zlib, wbits=-15) of "hola hola hola android" (22 bytes).
    let deflated: [u8; 16] = [
        203, 200, 207, 73, 84, 200, 128, 19, 137, 121, 41, 69, 249, 153, 41, 0,
    ];
    let mut zip = Vec::new();
    u32b(&mut zip, 0x0403_4b50);
    u16b(&mut zip, 20);
    u16b(&mut zip, 0);
    u16b(&mut zip, 8); // deflate
    u16b(&mut zip, 0);
    u16b(&mut zip, 0);
    u32b(&mut zip, 0);
    u32b(&mut zip, deflated.len() as u32);
    u32b(&mut zip, 22);
    u16b(&mut zip, 5);
    u16b(&mut zip, 0);
    zip.extend_from_slice(b"a.txt");
    zip.extend_from_slice(&deflated);
    let central_off = zip.len();
    let mut central = Vec::new();
    u32b(&mut central, 0x0201_4b50);
    for _ in 0..3 {
        u16b(&mut central, 20);
    }
    u16b(&mut central, 8);
    u16b(&mut central, 0);
    u16b(&mut central, 0);
    u32b(&mut central, 0);
    u32b(&mut central, deflated.len() as u32);
    u32b(&mut central, 22);
    u16b(&mut central, 5);
    for _ in 0..4 {
        u16b(&mut central, 0);
    }
    u32b(&mut central, 0);
    u32b(&mut central, 0);
    central.extend_from_slice(b"a.txt");
    zip.extend_from_slice(&central);
    u32b(&mut zip, 0x0605_4b50);
    u16b(&mut zip, 0);
    u16b(&mut zip, 0);
    u16b(&mut zip, 1);
    u16b(&mut zip, 1);
    u32b(&mut zip, central.len() as u32);
    u32b(&mut zip, central_off as u32);
    u16b(&mut zip, 0);

    let entries = zip_entries(&zip).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        zip_extract(&zip, &entries[0]).unwrap(),
        b"hola hola hola android"
    );
}

#[test]
fn inflate_dynamic_huffman_block() {
    // Raw DEFLATE of "Android 2 en Rust: abrir un APK de verdad. " * 40.
    let deflated: [u8; 61] = [
        115, 204, 75, 41, 202, 207, 76, 81, 48, 82, 72, 205, 83, 8, 42, 45, 46, 177, 82, 72, 76,
        42, 202, 44, 82, 40, 205, 83, 112, 12, 240, 86, 72, 73, 85, 40, 75, 45, 74, 73, 76, 209,
        83, 112, 28, 85, 58, 170, 116, 84, 233, 168, 210, 81, 165, 163, 74, 7, 90, 41, 0,
    ];
    // Exercise inflate through a deflated zip entry via the public API.
    let mut entries_zip = zip_stored(&[("x", vec![0u8; 4])]);
    // Patch: simpler to just verify via Apk error path is overkill; use
    // zip_extract on a hand-built entry by rebuilding with method 8.
    entries_zip.clear();
    let body_len = 1720u32;
    u32b(&mut entries_zip, 0x0403_4b50);
    u16b(&mut entries_zip, 20);
    u16b(&mut entries_zip, 0);
    u16b(&mut entries_zip, 8);
    u16b(&mut entries_zip, 0);
    u16b(&mut entries_zip, 0);
    u32b(&mut entries_zip, 0);
    u32b(&mut entries_zip, deflated.len() as u32);
    u32b(&mut entries_zip, body_len);
    u16b(&mut entries_zip, 1);
    u16b(&mut entries_zip, 0);
    entries_zip.push(b'x');
    entries_zip.extend_from_slice(&deflated);
    let central_off = entries_zip.len();
    let mut central = Vec::new();
    u32b(&mut central, 0x0201_4b50);
    u16b(&mut central, 20);
    u16b(&mut central, 20);
    u16b(&mut central, 0);
    u16b(&mut central, 8);
    u16b(&mut central, 0);
    u16b(&mut central, 0);
    u32b(&mut central, 0);
    u32b(&mut central, deflated.len() as u32);
    u32b(&mut central, body_len);
    u16b(&mut central, 1);
    u16b(&mut central, 0);
    u16b(&mut central, 0);
    u16b(&mut central, 0);
    u16b(&mut central, 0);
    u32b(&mut central, 0);
    u32b(&mut central, 0);
    central.push(b'x');
    entries_zip.extend_from_slice(&central);
    u32b(&mut entries_zip, 0x0605_4b50);
    u16b(&mut entries_zip, 0);
    u16b(&mut entries_zip, 0);
    u16b(&mut entries_zip, 1);
    u16b(&mut entries_zip, 1);
    u32b(&mut entries_zip, central.len() as u32);
    u32b(&mut entries_zip, central_off as u32);
    u16b(&mut entries_zip, 0);

    let entries = zip_entries(&entries_zip).unwrap();
    let out = zip_extract(&entries_zip, &entries[0]).unwrap();
    assert_eq!(
        out,
        "Android 2 en Rust: abrir un APK de verdad. "
            .repeat(40)
            .as_bytes()
    );
}
