//! ASTEROID: Android 2.0 (Éclair) compatibility regressions found by
//! `apk-audit` over the SDK 2.0 APKs and by running them.

use asteroid_vm::{Outcome, Vm};

fn new_instance(vm: &mut Vm, class: &str) -> u32 {
    let h = vm.alloc_object(class).unwrap();
    vm.call_instance(h, "<init>", "()V", &[h]).unwrap();
    h
}

fn obj(o: Outcome) -> u32 {
    match o {
        Outcome::ReturnObject(h) => h,
        other => panic!("se esperaba objeto: {other:?}"),
    }
}

fn int(o: Outcome) -> i32 {
    match o {
        Outcome::ReturnInt(v) => v,
        other => panic!("se esperaba int: {other:?}"),
    }
}

fn wide(o: Outcome) -> i64 {
    match o {
        Outcome::ReturnWide(v) => v,
        other => panic!("se esperaba long: {other:?}"),
    }
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("asteroid-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn context_files_live_in_the_session_data_dir_and_append() {
    let dir = temp_dir("ctxfiles");
    let mut vm = Vm::empty();
    vm.set_data_dir(dir.clone());
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    let name = vm.alloc_string("calculator.data");
    let write = |vm: &mut Vm, mode: u32, byte: u32| {
        let out = obj(vm
            .call_instance(act, "openFileOutput", "(Ljava/lang/String;I)Ljava/io/FileOutputStream;", &[act, name, mode])
            .unwrap());
        vm.call_instance(out, "write", "(I)V", &[out, byte]).unwrap();
        vm.call_instance(out, "close", "()V", &[out]).unwrap();
    };
    write(&mut vm, 0, b'4' as u32);
    // MODE_APPEND keeps the previous content.
    write(&mut vm, 0x8000, b'2' as u32);
    let host = dir.join("files").join("calculator.data");
    assert_eq!(std::fs::read(&host).unwrap(), b"42");

    let input = obj(vm
        .call_instance(act, "openFileInput", "(Ljava/lang/String;)Ljava/io/FileInputStream;", &[act, name])
        .unwrap());
    assert_eq!(int(vm.call_instance(input, "read", "()I", &[input]).unwrap()), b'4' as i32);

    let list = obj(vm.call_instance(act, "fileList", "()[Ljava/lang/String;", &[act]).unwrap());
    assert_eq!(vm.array_len(list), Some(1));

    assert_eq!(int(vm.call_instance(act, "deleteFile", "(Ljava/lang/String;)Z", &[act, name]).unwrap()), 1);
    assert!(!host.exists());
    assert_eq!(int(vm.call_instance(act, "deleteFile", "(Ljava/lang/String;)Z", &[act, name]).unwrap()), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

fn s(vm: &mut Vm, v: &str) -> u32 {
    vm.alloc_string(v)
}

fn text(vm: &Vm, h: u32) -> Option<String> {
    vm.string_value(h).map(str::to_string)
}

#[test]
fn vendor_collect_factories_build_java_collections() {
    let mut vm = Vm::empty();
    // Registered from the descriptors the app's dex references.
    vm.register_collect_helpers(&[
        "Lcom/vendor/android/collect/Maps;".to_string(),
        "Lcom/vendor/android/collect/Lists;".to_string(),
        "Lcom/vendor/android/collect/Sets;".to_string(),
    ]);
    let map = obj(vm.call_static_sig("Lcom/vendor/android/collect/Maps;", "newHashMap", "()Ljava/util/HashMap;", &[]).unwrap());
    assert_eq!(vm.object_class(map), Some("Ljava/util/HashMap;"));

    let arr = vm.alloc_array("[Ljava/lang/Object;", 2).unwrap();
    let (a, b) = (s(&mut vm, "a"), s(&mut vm, "b"));
    vm.array_set_at(arr, 0, a as u64).unwrap();
    vm.array_set_at(arr, 1, b as u64).unwrap();
    let list = obj(vm
        .call_static_sig("Lcom/vendor/android/collect/Lists;", "newArrayList", "([Ljava/lang/Object;)Ljava/util/ArrayList;", &[arr])
        .unwrap());
    assert_eq!(int(vm.call_instance(list, "size", "()I", &[list]).unwrap()), 2);
    let set = obj(vm
        .call_static_sig("Lcom/vendor/android/collect/Sets;", "newHashSet", "([Ljava/lang/Object;)Ljava/util/HashSet;", &[arr])
        .unwrap());
    assert_eq!(int(vm.call_instance(set, "contains", "(Ljava/lang/Object;)Z", &[set, b]).unwrap()), 1);
}

#[test]
fn java_net_uri_parses_resolves_and_rejects() {
    let mut vm = Vm::empty();
    let base = s(&mut vm, "http://user@example.com:8080/dir/page.html?x=1#frag");
    let uri = obj(vm.call_static_sig("Ljava/net/URI;", "create", "(Ljava/lang/String;)Ljava/net/URI;", &[base]).unwrap());
    let get = |vm: &mut Vm, name: &str| {
        let h = obj(vm.call_instance(uri, name, "()Ljava/lang/String;", &[uri]).unwrap());
        text(vm, h)
    };
    assert_eq!(get(&mut vm, "getScheme").as_deref(), Some("http"));
    assert_eq!(get(&mut vm, "getHost").as_deref(), Some("example.com"));
    assert_eq!(get(&mut vm, "getUserInfo").as_deref(), Some("user"));
    assert_eq!(get(&mut vm, "getPath").as_deref(), Some("/dir/page.html"));
    assert_eq!(int(vm.call_instance(uri, "getPort", "()I", &[uri]).unwrap()), 8080);

    let rel = s(&mut vm, "../img/a.png");
    let resolved = obj(vm.call_instance(uri, "resolve", "(Ljava/lang/String;)Ljava/net/URI;", &[uri, rel]).unwrap());
    let out = obj(vm.call_instance(resolved, "toString", "()Ljava/lang/String;", &[resolved]).unwrap());
    assert_eq!(text(&vm, out).as_deref(), Some("http://user@example.com:8080/img/a.png"));

    let bad = s(&mut vm, "http://bad host/");
    let h = vm.alloc_object("Ljava/net/URI;").unwrap();
    let err = vm.call_instance(h, "<init>", "(Ljava/lang/String;)V", &[h, bad]).unwrap_err();
    assert!(err.to_string().starts_with("java.net.URISyntaxException"), "{err}");

    // Seven-argument constructor quotes illegal characters.
    let (scheme, host, path) = (s(&mut vm, "http"), s(&mut vm, "h"), s(&mut vm, "/a b"));
    let built = vm.alloc_object("Ljava/net/URI;").unwrap();
    vm.call_instance(
        built,
        "<init>",
        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
        &[built, scheme, 0, host, u32::MAX, path, 0, 0],
    )
    .unwrap();
    let out = obj(vm.call_instance(built, "toString", "()Ljava/lang/String;", &[built]).unwrap());
    assert_eq!(text(&vm, out).as_deref(), Some("http://h/a%20b"));
}

#[test]
fn database_utils_and_merge_cursor_on_sqlite() {
    let dir = temp_dir("dbutils");
    let mut vm = Vm::empty();
    vm.set_data_dir(dir.clone());
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    let name = s(&mut vm, "t.db");
    let db = obj(vm
        .call_instance(
            act,
            "openOrCreateDatabase",
            "(Ljava/lang/String;ILandroid/database/sqlite/SQLiteDatabase$CursorFactory;)Landroid/database/sqlite/SQLiteDatabase;",
            &[act, name, 0, 0],
        )
        .unwrap());
    for sql in ["create table t (_id integer primary key, name text)", "insert into t (name) values ('o''hara')", "insert into t (name) values ('b')"] {
        let q = s(&mut vm, sql);
        vm.call_instance(db, "execSQL", "(Ljava/lang/String;)V", &[db, q]).unwrap();
    }
    // La sentencia sin cursor de Android 15.
    let q = s(&mut vm, "select _id, name from t where name = ?");
    let raw = obj(vm.call_instance(db, "createRawStatement", "(Ljava/lang/String;)Landroid/database/sqlite/SQLiteRawStatement;", &[db, q]).unwrap());
    let who = s(&mut vm, "b");
    vm.call_instance(raw, "bindText", "(ILjava/lang/String;)V", &[raw, 1, who]).unwrap();
    assert_eq!(vm.call_instance(raw, "step", "()Z", &[raw]).unwrap(), asteroid_vm::Outcome::ReturnInt(1));
    assert_eq!(wide(vm.call_instance(raw, "getColumnLong", "(I)J", &[raw, 0]).unwrap()), 2);
    let n = obj(vm.call_instance(raw, "getColumnText", "(I)Ljava/lang/String;", &[raw, 1]).unwrap());
    assert_eq!(text(&vm, n).as_deref(), Some("b"));
    assert_eq!(vm.call_instance(raw, "step", "()Z", &[raw]).unwrap(), asteroid_vm::Outcome::ReturnInt(0));
    let du = "Landroid/database/DatabaseUtils;";
    let q = s(&mut vm, "select count(*) from t");
    assert_eq!(wide(vm.call_static_sig(du, "longForQuery", "(Landroid/database/sqlite/SQLiteDatabase;Ljava/lang/String;[Ljava/lang/String;)J", &[db, q, 0]).unwrap()), 2);
    let q = s(&mut vm, "select name from t where _id = 1");
    let n = obj(vm.call_static_sig(du, "stringForQuery", "(Landroid/database/sqlite/SQLiteDatabase;Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/String;", &[db, q, 0]).unwrap());
    assert_eq!(text(&vm, n).as_deref(), Some("o'hara"));
    let q = s(&mut vm, "select name from t where _id = 99");
    let err = vm
        .call_static_sig(du, "stringForQuery", "(Landroid/database/sqlite/SQLiteDatabase;Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/String;", &[db, q, 0])
        .unwrap_err();
    assert!(err.to_string().contains("SQLiteDoneException"), "{err}");

    let raw = s(&mut vm, "o'hara");
    let esc = obj(vm.call_static_sig(du, "sqlEscapeString", "(Ljava/lang/String;)Ljava/lang/String;", &[raw]).unwrap());
    assert_eq!(text(&vm, esc).as_deref(), Some("'o''hara'"));
    let (w1, w2) = (s(&mut vm, "a=1"), s(&mut vm, "b=2"));
    let w = obj(vm.call_static_sig(du, "concatenateWhere", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", &[w1, w2]).unwrap());
    assert_eq!(text(&vm, w).as_deref(), Some("(a=1) AND (b=2)"));

    // MergeCursor over two queries: four rows, columns of the first.
    let q = s(&mut vm, "select _id, name from t");
    let c1 = obj(vm.call_instance(db, "rawQuery", "(Ljava/lang/String;[Ljava/lang/String;)Landroid/database/Cursor;", &[db, q, 0]).unwrap());
    let c2 = obj(vm.call_instance(db, "rawQuery", "(Ljava/lang/String;[Ljava/lang/String;)Landroid/database/Cursor;", &[db, q, 0]).unwrap());
    let arr = vm.alloc_array("[Landroid/database/Cursor;", 2).unwrap();
    vm.array_set_at(arr, 0, c1 as u64).unwrap();
    vm.array_set_at(arr, 1, c2 as u64).unwrap();
    let merged = vm.alloc_object("Landroid/database/MergeCursor;").unwrap();
    vm.call_instance(merged, "<init>", "([Landroid/database/Cursor;)V", &[merged, arr]).unwrap();
    assert_eq!(int(vm.call_instance(merged, "getCount", "()I", &[merged]).unwrap()), 4);
    assert_eq!(int(vm.call_instance(merged, "moveToPosition", "(I)Z", &[merged, 3]).unwrap()), 1);
    let v = obj(vm.call_instance(merged, "getString", "(I)Ljava/lang/String;", &[merged, 1]).unwrap());
    assert_eq!(text(&vm, v).as_deref(), Some("b"));

    // copyStringToBuffer grows the CharArrayBuffer and records length.
    let buf = vm.alloc_object("Landroid/database/CharArrayBuffer;").unwrap();
    vm.call_instance(buf, "<init>", "(I)V", &[buf, 0]).unwrap();
    vm.call_instance(merged, "moveToFirst", "()Z", &[merged]).unwrap();
    vm.call_instance(merged, "copyStringToBuffer", "(ILandroid/database/CharArrayBuffer;)V", &[merged, 1, buf]).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remote_callback_list_broadcasts_a_snapshot() {
    let mut vm = Vm::empty();
    let list = new_instance(&mut vm, "Landroid/os/RemoteCallbackList;");
    let (a, b) = (new_instance(&mut vm, "Ljava/lang/Object;"), new_instance(&mut vm, "Ljava/lang/Object;"));
    for cb in [a, b, a] {
        assert_eq!(int(vm.call_instance(list, "register", "(Landroid/os/IInterface;)Z", &[list, cb]).unwrap()), 1);
    }
    assert_eq!(int(vm.call_instance(list, "beginBroadcast", "()I", &[list]).unwrap()), 2);
    vm.call_instance(list, "unregister", "(Landroid/os/IInterface;)Z", &[list, a]).unwrap();
    assert_eq!(obj(vm.call_instance(list, "getBroadcastItem", "(I)Landroid/os/IInterface;", &[list, 0]).unwrap()), a);
    vm.call_instance(list, "finishBroadcast", "()V", &[list]).unwrap();
    assert_eq!(int(vm.call_instance(list, "beginBroadcast", "()I", &[list]).unwrap()), 1);
    vm.call_instance(list, "kill", "()V", &[list]).unwrap();
    assert_eq!(int(vm.call_instance(list, "register", "(Landroid/os/IInterface;)Z", &[list, a]).unwrap()), 0);
}

#[test]
fn file_uri_path_keeps_the_whole_path() {
    let mut vm = Vm::empty();
    let u = s(&mut vm, "file:///mnt/sdcard/Sound%20Recorder.apk");
    let uri = obj(vm.call_static_sig("Landroid/net/Uri;", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[u]).unwrap());
    let p = obj(vm.call_instance(uri, "getPath", "()Ljava/lang/String;", &[uri]).unwrap());
    assert_eq!(text(&vm, p).as_deref(), Some("/mnt/sdcard/Sound Recorder.apk"));
    let sc = obj(vm.call_instance(uri, "getScheme", "()Ljava/lang/String;", &[uri]).unwrap());
    assert_eq!(text(&vm, sc).as_deref(), Some("file"));
}
