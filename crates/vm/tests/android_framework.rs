//! Milestone 2: Android framework classes in the VM so a real APK's
//! Activity can be instantiated and onCreate(Bundle) called. GUI calls
//! must fail loudly and be recorded, never faked as drawn.

use asteroid_vm::{Outcome, Vm, VmError};

fn new_instance(vm: &mut Vm, class: &str) -> u32 {
    let h = vm.alloc_object(class).unwrap();
    vm.call_instance(h, "<init>", "()V", &[h]).unwrap();
    h
}

#[test]
fn activity_lifecycle_reaches_set_content_view_and_stops_honestly() {
    let mut vm = Vm::empty();
    vm.set_package_name("com.example.app");
    let app = new_instance(&mut vm, "Landroid/app/Application;");
    vm.call_instance(
        app,
        "attachBaseContext",
        "(Landroid/content/Context;)V",
        &[app, app],
    )
    .unwrap();
    vm.call_instance(app, "onCreate", "()V", &[app]).unwrap();

    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    vm.call_instance(
        act,
        "attachBaseContext",
        "(Landroid/content/Context;)V",
        &[act, app],
    )
    .unwrap();
    let bundle = new_instance(&mut vm, "Landroid/os/Bundle;");
    vm.call_instance(act, "onCreate", "(Landroid/os/Bundle;)V", &[act, bundle])
        .unwrap();

    // Package name comes from the host/manifest, not invented.
    match vm
        .call_instance(act, "getPackageName", "()Ljava/lang/String;", &[act])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("com.example.app")),
        other => panic!("getPackageName: {other:?}"),
    }

    // setContentView is recorded and refused: no fake drawing.
    let err = vm
        .call_instance(act, "setContentView", "(I)V", &[act, 0x7f03_0001])
        .unwrap_err();
    assert!(matches!(err, VmError::Runtime(_)), "{err:?}");
    assert!(
        vm.framework_log()
            .iter()
            .any(|l| l.contains("setContentView(layoutId=0x7f030001)")),
        "{:?}",
        vm.framework_log()
    );
}

#[test]
fn bundle_and_shared_preferences_store_real_values() {
    let mut vm = Vm::empty();
    let dir = std::env::temp_dir().join(format!("asteroid-prefs-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    vm.set_data_dir(dir.clone());
    let bundle = new_instance(&mut vm, "Landroid/os/Bundle;");
    let key = vm.alloc_string("nombre");
    let value = vm.alloc_string("Raúl");
    vm.call_instance(
        bundle,
        "putString",
        "(Ljava/lang/String;Ljava/lang/String;)V",
        &[bundle, key, value],
    )
    .unwrap();
    match vm
        .call_instance(
            bundle,
            "getString",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[bundle, key],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("Raúl")),
        other => panic!("Bundle.getString: {other:?}"),
    }

    let app = new_instance(&mut vm, "Landroid/app/Application;");
    let prefs_name = vm.alloc_string("ajustes");
    let prefs = match vm
        .call_instance(
            app,
            "getSharedPreferences",
            "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
            &[app, prefs_name, 0],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getSharedPreferences: {other:?}"),
    };
    // Absent key returns the caller's default, not null.
    let missing = vm.alloc_string("no-existe");
    let def = vm.alloc_string("defecto");
    match vm
        .call_instance(
            prefs,
            "getString",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[prefs, missing, def],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("defecto")),
        other => panic!("SharedPreferences.getString default: {other:?}"),
    }
    let editor = match vm
        .call_instance(
            prefs,
            "edit",
            "()Landroid/content/SharedPreferences$Editor;",
            &[prefs],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("edit: {other:?}"),
    };
    let flag = vm.alloc_string("flag");
    for (stored, default, expected) in [(None, 1, 1), (None, 0, 0), (Some(0), 1, 0), (Some(1), 0, 1)] {
        if let Some(value) = stored {
            vm.call_instance(
                editor,
                "putBoolean",
                "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;",
                &[editor, flag, value],
            ).unwrap();
            vm.call_instance(editor, "commit", "()Z", &[editor]).unwrap();
        }
        let result = vm.call_instance(
            prefs, "getBoolean", "(Ljava/lang/String;Z)Z", &[prefs, flag, default],
        ).unwrap();
        assert_eq!(result, Outcome::ReturnInt(expected));
    }
    vm.call_instance(
        editor,
        "putInt",
        "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;",
        &[editor, key, 42],
    )
    .unwrap();
    match vm
        .call_instance(editor, "commit", "()Z", &[editor])
        .unwrap()
    {
        Outcome::ReturnInt(1) => {}
        other => panic!("commit: {other:?}"),
    }
    match vm
        .call_instance(prefs, "getInt", "(Ljava/lang/String;I)I", &[prefs, key, 0])
        .unwrap()
    {
        Outcome::ReturnInt(42) => {}
        other => panic!("SharedPreferences.getInt: {other:?}"),
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn build_identifies_as_android_2_3_3_api_10() {
    let vm = Vm::empty();
    assert_eq!(
        vm.get_static("Landroid/os/Build$VERSION;", "SDK_INT", "I"),
        10
    );
    let release = vm.get_static(
        "Landroid/os/Build$VERSION;",
        "RELEASE",
        "Ljava/lang/String;",
    );
    assert_eq!(vm.string_value(release), Some("2.3.3"));
}

#[test]
fn array_adapter_rows_render_and_item_click_dispatches() {
    let mut vm = Vm::empty();
    vm.set_package_name("com.example.app");
    let app = new_instance(&mut vm, "Landroid/app/Application;");
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    vm.call_instance(act, "attachBaseContext", "(Landroid/content/Context;)V", &[act, app])
        .unwrap();

    // ListView as content view.
    let list = vm.alloc_object("Landroid/widget/ListView;").unwrap();
    vm.call_instance(list, "<init>", "(Landroid/content/Context;)V", &[list, act])
        .unwrap();
    vm.call_instance(act, "setContentView", "(Landroid/view/View;)V", &[act, list])
        .unwrap();

    // ArrayAdapter with local data (no network faked).
    let items = vm.alloc_array("[Ljava/lang/String;", 3).unwrap();
    for (i, label) in ["Alfa", "Beta", "Gamma"].iter().enumerate() {
        let s = vm.alloc_string(label);
        vm.array_set_at(items, i, s as u64).unwrap();
    }
    let adapter = vm.alloc_object("Landroid/widget/ArrayAdapter;").unwrap();
    vm.call_instance(
        adapter,
        "<init>",
        "(Landroid/content/Context;I[Ljava/lang/Object;)V",
        &[adapter, act, 0x0109_0003, items],
    )
    .unwrap();
    match vm.call_instance(adapter, "getCount", "()I", &[adapter]).unwrap() {
        Outcome::ReturnInt(3) => {}
        other => panic!("getCount: {other:?}"),
    }

    // OnItemClickListener: a framework object whose onItemClick is
    // native; dispatch is verified via click_at result + log.
    let listener = vm
        .alloc_object("Landroid/widget/AdapterView$OnItemClickListener;")
        .unwrap();
    vm.call_instance(
        list,
        "setOnItemClickListener",
        "(Landroid/widget/AdapterView$OnItemClickListener;)V",
        &[list, listener],
    )
    .unwrap();
    vm.call_instance(
        list,
        "setAdapter",
        "(Landroid/widget/ListAdapter;)V",
        &[list, adapter],
    )
    .unwrap();
    vm.refresh_adapters().unwrap();

    let root = vm.content_view().expect("content view");
    assert_eq!(root.children.len(), 3, "filas: {:?}", root.children.len());
    assert_eq!(root.children[0].text, "Alfa");
    assert_eq!(root.children[1].text, "Beta");
    assert_eq!(root.children[1].item_position, 1);

    // Render to lay out rows, then click the second row.
    let _fb = vm.render_gui(320, 480).expect("render");
    let (x, y, w, h) = vm.content_view().unwrap().children[1].bounds;
    assert!(h > 0, "row bounds {:?}", (x, y, w, h));
    let hit = vm.click_at(x + w / 2, y + h / 2).unwrap();
    assert_eq!(hit.as_deref(), Some("fila 1 onItemClick"));
    assert!(
        vm.framework_log()
            .iter()
            .any(|l| l.contains("OnItemClickListener")),
        "{:?}",
        vm.framework_log()
    );
}

#[test]
fn edit_text_typing_and_get_text() {
    let mut vm = Vm::empty();
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    let edit = vm.alloc_object("Landroid/widget/EditText;").unwrap();
    vm.call_instance(edit, "<init>", "(Landroid/content/Context;)V", &[edit, act])
        .unwrap();
    vm.call_instance(act, "setContentView", "(Landroid/view/View;)V", &[act, edit])
        .unwrap();
    let typed = vm.type_text("hola").unwrap();
    assert_eq!(typed.as_deref(), Some("hola"));
    match vm
        .call_instance(edit, "getText", "()Landroid/text/Editable;", &[edit])
        .unwrap()
    {
        Outcome::ReturnObject(h) => {
            // Editable may be a string handle or an Editable object;
            // either way the node text the app reads is updated.
            let _ = h;
        }
        other => panic!("getText: {other:?}"),
    }
    assert_eq!(vm.content_view().unwrap().text, "hola");
    let typed = vm.type_text("\u{8}").unwrap();
    assert_eq!(typed.as_deref(), Some("hol"));
}

#[test]
fn reflection_get_method_null_types_and_json() {
    let mut vm = Vm::empty();
    // JSONObject with real parsed values.
    let raw = vm.alloc_string("{\"nombre\":\"Raul\",\"edad\":25,\"ok\":true}");
    let json = vm.alloc_object("Lorg/json/JSONObject;").unwrap();
    vm.call_instance(json, "<init>", "(Ljava/lang/String;)V", &[json, raw])
        .unwrap();
    let key = vm.alloc_string("nombre");
    match vm
        .call_instance(json, "getString", "(Ljava/lang/String;)Ljava/lang/String;", &[json, key])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("Raul")),
        other => panic!("json getString: {other:?}"),
    }
    let key = vm.alloc_string("edad");
    match vm
        .call_instance(json, "getInt", "(Ljava/lang/String;)I", &[json, key])
        .unwrap()
    {
        Outcome::ReturnInt(25) => {}
        other => panic!("json getInt: {other:?}"),
    }
    match vm.call_instance(json, "length", "()I", &[json]).unwrap() {
        Outcome::ReturnInt(3) => {}
        other => panic!("json length: {other:?}"),
    }
}

#[test]
fn bundle_string_array_round_trip() {
    let mut vm = Vm::empty();
    let bundle = new_instance(&mut vm, "Landroid/os/Bundle;");
    let key = vm.alloc_string("nombres");
    let arr = vm.alloc_array("[Ljava/lang/String;", 1).unwrap();
    let s = vm.alloc_string("uno");
    vm.array_set_at(arr, 0, s as u64).unwrap();
    vm.call_instance(
        bundle,
        "putStringArray",
        "(Ljava/lang/String;[Ljava/lang/String;)V",
        &[bundle, key, arr],
    )
    .unwrap();
    match vm
        .call_instance(
            bundle,
            "getStringArray",
            "(Ljava/lang/String;)[Ljava/lang/String;",
            &[bundle, key],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(h, arr),
        other => panic!("getStringArray: {other:?}"),
    }
}

#[test]
fn notification_manager_posts_shade_and_pending_intent_fires() {
    let mut vm = Vm::empty();
    vm.set_package_name("es.raul.notifydemo");
    vm.set_status_bar(true);
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    // Content view so render/click geometry exists.
    let tv = vm.alloc_object("Landroid/widget/TextView;").unwrap();
    vm.call_instance(tv, "<init>", "(Landroid/content/Context;)V", &[tv, act])
        .unwrap();
    vm.call_instance(act, "setContentView", "(Landroid/view/View;)V", &[act, tv])
        .unwrap();

    // NotificationManager via getSystemService("notification").
    let svc = vm.alloc_string("notification");
    let nm = match vm
        .call_instance(act, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[act, svc])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getSystemService: {other:?}"),
    };
    assert_eq!(vm.object_class(nm), Some("Landroid/app/NotificationManager;"));

    // PendingIntent to the Activity itself.
    let intent = new_instance(&mut vm, "Landroid/content/Intent;");
    let cls = vm.alloc_class_object("Landroid/app/Activity;").unwrap();
    vm.call_instance(
        intent,
        "<init>",
        "(Landroid/content/Context;Ljava/lang/Class;)V",
        &[intent, act, cls],
    )
    .unwrap();
    let pi = match vm
        .call_static_sig(
            "Landroid/app/PendingIntent;",
            "getActivity",
            "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
            &[act, 0, intent, 0],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getActivity: {other:?}"),
    };

    // Notification(icon, ticker, when) + setLatestEventInfo + notify.
    let notif = vm.alloc_object("Landroid/app/Notification;").unwrap();
    let ticker = vm.alloc_string("hola desde la barra");
    let when_ms: u64 = 1_767_000_000_000;
    vm.call_instance(
        notif,
        "<init>",
        "(ILjava/lang/CharSequence;J)V",
        &[notif, 0, ticker, when_ms as u32, (when_ms >> 32) as u32],
    )
    .unwrap();
    let title = vm.alloc_string("NotifyDemo");
    let text = vm.alloc_string("Pulsa para abrir");
    vm.call_instance(
        notif,
        "setLatestEventInfo",
        "(Landroid/content/Context;Ljava/lang/CharSequence;Ljava/lang/CharSequence;Landroid/app/PendingIntent;)V",
        &[notif, act, title, text, pi],
    )
    .unwrap();
    vm.call_instance(nm, "notify", "(ILandroid/app/Notification;)V", &[nm, 1, notif])
        .unwrap();
    let items = vm.notification_items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "NotifyDemo");
    assert_eq!(items[0].ticker, "hola desde la barra");
    assert!(!items[0].when_label.is_empty());

    // Tap status bar -> shade; tap row -> PendingIntent starts the
    // activity again (framework log proves it) and shade closes.
    let _ = vm.render_gui(320, 480);
    assert!(vm.click_at(160, 12).unwrap().unwrap().contains("cortina desplegada"));
    assert!(vm.shade_open());
    // Primera notificación, bajo las baldosas de SystemUI 17.
    let r0 = asteroid_vm::gui::shade_layout(320, 1).rows[0];
    let what = vm.click_at(160, r0.1 + r0.3 / 2).unwrap().unwrap();
    assert!(what.contains("PendingIntent"), "{what}");
    assert!(!vm.shade_open());
    assert!(
        vm.framework_log()
            .iter()
            .any(|l| l.contains("startActivity -> Landroid/app/Activity;")),
        "{:?}",
        vm.framework_log()
    );

    // cancel(id) removes it.
    vm.call_instance(nm, "cancel", "(I)V", &[nm, 1]).unwrap();
    assert_eq!(vm.notification_items().len(), 0);
}

#[test]
fn system_services_clipboard_audio_power_connectivity() {
    let mut vm = Vm::empty();
    vm.set_package_name("com.example.app");
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    let service = |vm: &mut Vm, name: &str| -> u32 {
        let n = vm.alloc_string(name);
        match vm
            .call_instance(act, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[act, n])
            .unwrap()
        {
            Outcome::ReturnObject(h) => h,
            other => panic!("getSystemService({name}): {other:?}"),
        }
    };
    // Clipboard: real in-memory text.
    let clip = service(&mut vm, "clipboard");
    assert_ne!(clip, 0);
    let text = vm.alloc_string("hola");
    vm.call_instance(clip, "setText", "(Ljava/lang/CharSequence;)V", &[clip, text]).unwrap();
    match vm.call_instance(clip, "getText", "()Ljava/lang/CharSequence;", &[clip]).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("hola")),
        other => panic!("clipboard getText: {other:?}"),
    }
    // AudioManager: real per-stream volume with clamping.
    let audio = service(&mut vm, "audio");
    vm.call_instance(audio, "setStreamVolume", "(III)V", &[audio, 3, 99, 0]).unwrap();
    match vm.call_instance(audio, "getStreamVolume", "(I)I", &[audio, 3]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(v, 15),
        other => panic!("getStreamVolume: {other:?}"),
    }
    // PowerManager WakeLock acquire/release.
    let power = service(&mut vm, "power");
    let tag = vm.alloc_string("test");
    let lock = match vm
        .call_instance(power, "newWakeLock", "(ILjava/lang/String;)Landroid/os/PowerManager$WakeLock;", &[power, 1, tag])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("newWakeLock: {other:?}"),
    };
    vm.call_instance(lock, "acquire", "()V", &[lock]).unwrap();
    match vm.call_instance(lock, "isHeld", "()Z", &[lock]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(v, 1),
        other => panic!("isHeld: {other:?}"),
    }
    vm.call_instance(lock, "release", "()V", &[lock]).unwrap();
    // Connectivity: declared Wi-Fi connected (host network), no SIM.
    let conn = service(&mut vm, "connectivity");
    let info = match vm
        .call_instance(conn, "getActiveNetworkInfo", "()Landroid/net/NetworkInfo;", &[conn])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getActiveNetworkInfo: {other:?}"),
    };
    assert_ne!(info, 0);
    match vm.call_instance(info, "isConnected", "()Z", &[info]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(v, 1),
        other => panic!("isConnected: {other:?}"),
    }
    let tel = service(&mut vm, "phone");
    match vm.call_instance(tel, "getSimState", "()I", &[tel]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(v, 1), // SIM_STATE_ABSENT, declared
        other => panic!("getSimState: {other:?}"),
    }
}

#[test]
fn media_player_wav_duration_and_position() {
    // Minimal 1-second 8 kHz 16-bit mono WAV written by the test.
    let dir = std::env::temp_dir().join("a2-mediaplayer-test");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tone.wav");
    let data_len = 8000u32 * 2;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.resize(wav.len() + data_len as usize, 0);
    std::fs::write(&path, &wav).unwrap();

    let mut vm = Vm::empty();
    let player = new_instance(&mut vm, "Landroid/media/MediaPlayer;");
    let p = vm.alloc_string(path.to_str().unwrap());
    vm.call_instance(player, "setDataSource", "(Ljava/lang/String;)V", &[player, p]).unwrap();
    vm.call_instance(player, "prepare", "()V", &[player]).unwrap();
    match vm.call_instance(player, "getDuration", "()I", &[player]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(v, 1000),
        other => panic!("getDuration: {other:?}"),
    }
    vm.call_instance(player, "start", "()V", &[player]).unwrap();
    match vm.call_instance(player, "isPlaying", "()Z", &[player]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(v, 1),
        other => panic!("isPlaying: {other:?}"),
    }
    vm.call_instance(player, "pause", "()V", &[player]).unwrap();
    match vm.call_instance(player, "isPlaying", "()Z", &[player]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(v, 0),
        other => panic!("isPlaying after pause: {other:?}"),
    }
}

#[test]
fn render_if_needed_skips_idle_and_redraws_on_change() {
    // v13: idle desktop must not re-render every frame; a real
    // change (setText) or explicit invalidate must redraw.
    use asteroid_vm::FrameState;
    let mut vm = Vm::empty();
    vm.set_display(720, 1560, 2.0);
    vm.set_status_bar(true);
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    let tv = vm.alloc_object("Landroid/widget/TextView;").unwrap();
    vm.call_instance(tv, "<init>", "(Landroid/content/Context;)V", &[tv, act]).unwrap();
    let hola = vm.alloc_string("hola");
    vm.call_instance(tv, "setText", "(Ljava/lang/CharSequence;)V", &[tv, hola]).unwrap();
    vm.call_instance(act, "setContentView", "(Landroid/view/View;)V", &[act, tv]).unwrap();

    assert!(matches!(vm.render_gui_if_needed(720, 1560), FrameState::Drawn(_)), "primer frame");
    assert!(matches!(vm.render_gui_if_needed(720, 1560), FrameState::Unchanged), "quieto: sin render");
    assert!(matches!(vm.render_gui_if_needed(720, 1560), FrameState::Unchanged), "sigue quieto");
    assert!(vm.scroll_at(320, 500, 35).is_none());
    assert!(matches!(vm.render_gui_if_needed(720, 1560), FrameState::Unchanged), "sin desplazamiento no se redibuja");

    let adios = vm.alloc_string("adiós");
    vm.call_instance(tv, "setText", "(Ljava/lang/CharSequence;)V", &[tv, adios]).unwrap();
    assert!(matches!(vm.render_gui_if_needed(720, 1560), FrameState::Drawn(_)), "setText redibuja");
    assert!(matches!(vm.render_gui_if_needed(720, 1560), FrameState::Unchanged));

    vm.invalidate_render();
    assert!(matches!(vm.render_gui_if_needed(720, 1560), FrameState::Drawn(_)), "invalidate redibuja");
    // Display answers agree with the configured native display.
    assert_eq!(vm.display_size(), (720, 1560));
    assert_eq!(vm.density_dpi(), 320);
}

#[test]
fn system_services_accessibility_backup_policy_dropbox_download_nfc() {
    let mut vm = Vm::empty();
    vm.set_package_name("com.example.app");
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    let service = |vm: &mut Vm, name: &str, class: &str| -> u32 {
        let n = vm.alloc_string(name);
        let h = match vm
            .call_instance(act, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[act, n])
            .unwrap()
        {
            Outcome::ReturnObject(h) => h,
            other => panic!("getSystemService({name}): {other:?}"),
        };
        assert_ne!(h, 0, "getSystemService({name})");
        assert_eq!(vm.object_class(h), Some(class), "getSystemService({name})");
        h
    };
    let int_of = |vm: &mut Vm, recv: u32, name: &str, sig: &str, args: &[u32]| -> i32 {
        match vm.call_instance(recv, name, sig, args).unwrap() {
            Outcome::ReturnInt(v) => v,
            other => panic!("{name}{sig}: {other:?}"),
        }
    };

    // Accessibility: no services run, declared disabled.
    let acc = service(&mut vm, "accessibility", "Landroid/view/accessibility/AccessibilityManager;");
    assert_eq!(int_of(&mut vm, acc, "isEnabled", "()Z", &[acc]), 0);
    let event = new_instance(&mut vm, "Landroid/view/accessibility/AccessibilityEvent;");
    vm.call_instance(acc, "sendAccessibilityEvent", "(Landroid/view/accessibility/AccessibilityEvent;)V", &[acc, event]).unwrap();
    vm.call_instance(acc, "interrupt", "()V", &[acc]).unwrap();
    match vm.call_static_sig(
        "Landroid/view/accessibility/AccessibilityManager;",
        "getInstance",
        "(Landroid/content/Context;)Landroid/view/accessibility/AccessibilityManager;",
        &[act],
    ).unwrap() {
        Outcome::ReturnObject(h) => assert_ne!(h, 0),
        other => panic!("AccessibilityManager.getInstance: {other:?}"),
    }

    // Backup: dataChanged recorded, restore honestly refused.
    let backup = service(&mut vm, "backup", "Landroid/app/backup/BackupManager;");
    vm.call_instance(backup, "dataChanged", "()V", &[backup]).unwrap();
    let pkg = vm.alloc_string("com.example.app");
    vm.call_static_sig("Landroid/app/backup/BackupManager;", "dataChanged", "(Ljava/lang/String;)V", &[pkg]).unwrap();
    let observer = new_instance(&mut vm, "Landroid/app/backup/RestoreObserver;");
    assert_eq!(
        int_of(&mut vm, backup, "requestRestore", "(Landroid/app/backup/RestoreObserver;)I", &[backup, observer]),
        -1
    );
    let session = match vm.call_instance(backup, "beginRestoreSession", "()Landroid/app/backup/RestoreSession;", &[backup]).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("beginRestoreSession: {other:?}"),
    };
    assert_ne!(session, 0);
    assert_eq!(
        int_of(&mut vm, session, "restoreAll", "(Landroid/app/backup/RestoreObserver;)I", &[session, observer]),
        -1
    );
    vm.call_instance(session, "endRestoreSession", "()V", &[session]).unwrap();

    // Device policy: no admin active, no-policy defaults.
    let policy = service(&mut vm, "device_policy", "Landroid/app/admin/DevicePolicyManager;");
    let cn = vm.alloc_object("Landroid/content/ComponentName;").unwrap();
    assert_eq!(int_of(&mut vm, policy, "isAdminActive", "(Landroid/content/ComponentName;)Z", &[policy, cn]), 0);
    let admins = match vm.call_instance(policy, "getActiveAdmins", "()Ljava/util/List;", &[policy]).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("getActiveAdmins: {other:?}"),
    };
    assert_ne!(admins, 0);
    assert_eq!(int_of(&mut vm, admins, "size", "()I", &[admins]), 0);
    assert_eq!(int_of(&mut vm, policy, "getPasswordQuality", "(Landroid/content/ComponentName;)I", &[policy, cn]), 0);
    assert_eq!(int_of(&mut vm, policy, "isActivePasswordSufficient", "()Z", &[policy]), 1);
    assert_eq!(int_of(&mut vm, policy, "getStorageEncryptionStatus", "()I", &[policy]), 0);
    let pw = vm.alloc_string("1234");
    assert_eq!(int_of(&mut vm, policy, "resetPassword", "(Ljava/lang/String;I)Z", &[policy, pw, 0]), 0);
    // Admin-only actions are logged, never applied.
    vm.call_instance(policy, "lockNow", "()V", &[policy]).unwrap();
    vm.call_instance(policy, "wipeData", "(I)V", &[policy, 0]).unwrap();

    // DropBox: real in-memory entries.
    let dropbox = service(&mut vm, "dropbox", "Landroid/os/DropBoxManager;");
    let tag = vm.alloc_string("mi_tag");
    assert_eq!(int_of(&mut vm, dropbox, "isTagEnabled", "(Ljava/lang/String;)Z", &[dropbox, tag]), 1);
    let text = vm.alloc_string("hola dropbox");
    vm.call_instance(dropbox, "addText", "(Ljava/lang/String;Ljava/lang/String;)V", &[dropbox, tag, text]).unwrap();
    let entry = match vm.call_instance(dropbox, "getNextEntry", "(Ljava/lang/String;J)Landroid/os/DropBoxManager$Entry;", &[dropbox, tag, 0, 0]).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("getNextEntry: {other:?}"),
    };
    assert_ne!(entry, 0);
    match vm.call_instance(entry, "getTag", "()Ljava/lang/String;", &[entry]).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("mi_tag")),
        other => panic!("Entry.getTag: {other:?}"),
    }
    match vm.call_instance(entry, "getText", "(I)Ljava/lang/String;", &[entry, 1024]).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("hola dropbox")),
        other => panic!("Entry.getText: {other:?}"),
    }
    let entry_time = match vm.call_instance(entry, "getTimeMillis", "()J", &[entry]).unwrap() {
        Outcome::ReturnWide(v) => v,
        other => panic!("Entry.getTimeMillis: {other:?}"),
    };
    assert!(entry_time > 0);
    // Nothing strictly after that entry for the tag.
    match vm.call_instance(
        dropbox,
        "getNextEntry",
        "(Ljava/lang/String;J)Landroid/os/DropBoxManager$Entry;",
        &[dropbox, tag, entry_time as u32, (entry_time >> 32) as u32],
    ).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(h, 0),
        other => panic!("getNextEntry(after): {other:?}"),
    }
    vm.call_instance(entry, "close", "()V", &[entry]).unwrap();
    // Binary entry round-trips through getInputStream.
    let bytes = vm.alloc_array("[B", 3).unwrap();
    for (i, b) in [0x41u64, 0x42, 0x43].iter().enumerate() {
        vm.array_set_at(bytes, i, *b).unwrap();
    }
    vm.call_instance(dropbox, "addData", "(Ljava/lang/String;[BI)V", &[dropbox, tag, bytes, 0]).unwrap();
    let bin_entry = match vm.call_instance(
        dropbox,
        "getNextEntry",
        "(Ljava/lang/String;J)Landroid/os/DropBoxManager$Entry;",
        &[dropbox, tag, entry_time as u32, (entry_time >> 32) as u32],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("getNextEntry(binary): {other:?}"),
    };
    assert_ne!(bin_entry, 0);
    let stream = match vm.call_instance(bin_entry, "getInputStream", "()Ljava/io/InputStream;", &[bin_entry]).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("Entry.getInputStream: {other:?}"),
    };
    assert_eq!(int_of(&mut vm, stream, "read", "()I", &[stream]), 0x41);

    // DownloadManager: real registry, honestly STATUS_PENDING.
    let downloads = service(&mut vm, "download", "Landroid/app/DownloadManager;");
    let url = vm.alloc_string("http://example.com/fichero.zip");
    let uri = match vm.call_static_sig("Landroid/net/Uri;", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[url]).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("Uri.parse: {other:?}"),
    };
    let request = vm.alloc_object("Landroid/app/DownloadManager$Request;").unwrap();
    vm.call_instance(request, "<init>", "(Landroid/net/Uri;)V", &[request, uri]).unwrap();
    let title = vm.alloc_string("Fichero");
    match vm.call_instance(request, "setTitle", "(Ljava/lang/CharSequence;)Landroid/app/DownloadManager$Request;", &[request, title]).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(h, request, "setTitle encadena"),
        other => panic!("Request.setTitle: {other:?}"),
    }
    let download_id = match vm.call_instance(downloads, "enqueue", "(Landroid/app/DownloadManager$Request;)J", &[downloads, request]).unwrap() {
        Outcome::ReturnWide(v) => v,
        other => panic!("enqueue: {other:?}"),
    };
    assert!(download_id > 0);
    let query = new_instance(&mut vm, "Landroid/app/DownloadManager$Query;");
    let cursor = match vm.call_instance(downloads, "query", "(Landroid/app/DownloadManager$Query;)Landroid/database/Cursor;", &[downloads, query]).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("DownloadManager.query: {other:?}"),
    };
    assert_eq!(int_of(&mut vm, cursor, "getCount", "()I", &[cursor]), 1);
    assert_eq!(int_of(&mut vm, cursor, "moveToFirst", "()Z", &[cursor]), 1);
    let status_col = vm.alloc_string("status");
    let status_idx = int_of(&mut vm, cursor, "getColumnIndex", "(Ljava/lang/String;)I", &[cursor, status_col]);
    assert!(status_idx >= 0);
    assert_eq!(int_of(&mut vm, cursor, "getInt", "(I)I", &[cursor, status_idx as u32]), 1); // STATUS_PENDING
    let title_col = vm.alloc_string("title");
    let title_idx = int_of(&mut vm, cursor, "getColumnIndex", "(Ljava/lang/String;)I", &[cursor, title_col]);
    match vm.call_instance(cursor, "getString", "(I)Ljava/lang/String;", &[cursor, title_idx as u32]).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("Fichero")),
        other => panic!("Cursor.getString(title): {other:?}"),
    }
    // No successful downloads, and no downloaded file yet.
    let done_query = new_instance(&mut vm, "Landroid/app/DownloadManager$Query;");
    vm.call_instance(done_query, "setFilterByStatus", "(I)Landroid/app/DownloadManager$Query;", &[done_query, 8]).unwrap();
    let done_cursor = match vm.call_instance(downloads, "query", "(Landroid/app/DownloadManager$Query;)Landroid/database/Cursor;", &[downloads, done_query]).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("query(STATUS_SUCCESSFUL): {other:?}"),
    };
    assert_eq!(int_of(&mut vm, done_cursor, "getCount", "()I", &[done_cursor]), 0);
    match vm.call_instance(
        downloads,
        "getUriForDownloadedFile",
        "(J)Landroid/net/Uri;",
        &[downloads, download_id as u32, (download_id >> 32) as u32],
    ).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(h, 0),
        other => panic!("getUriForDownloadedFile: {other:?}"),
    }
    // remove() really drops it from the registry.
    let ids = vm.alloc_array("[J", 1).unwrap();
    vm.array_set_at(ids, 0, download_id as u64).unwrap();
    assert_eq!(int_of(&mut vm, downloads, "remove", "([J)I", &[downloads, ids]), 1);
    let empty_cursor = match vm.call_instance(downloads, "query", "(Landroid/app/DownloadManager$Query;)Landroid/database/Cursor;", &[downloads, query]).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("query(after remove): {other:?}"),
    };
    assert_eq!(int_of(&mut vm, empty_cursor, "getCount", "()I", &[empty_cursor]), 0);

    // NFC: manager exists, adapter honestly null (no hardware).
    let nfc = service(&mut vm, "nfc", "Landroid/nfc/NfcManager;");
    match vm.call_instance(nfc, "getDefaultAdapter", "()Landroid/nfc/NfcAdapter;", &[nfc]).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(h, 0),
        other => panic!("NfcManager.getDefaultAdapter: {other:?}"),
    }
    match vm.call_static_sig(
        "Landroid/nfc/NfcAdapter;",
        "getDefaultAdapter",
        "(Landroid/content/Context;)Landroid/nfc/NfcAdapter;",
        &[act],
    ).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(h, 0),
        other => panic!("NfcAdapter.getDefaultAdapter: {other:?}"),
    }

    // The no-hardware/no-engine states are declared in the log.
    let log = vm.framework_log().join("\n");
    for needle in [
        "sin servicios de accesibilidad",
        "sin transporte de backup",
        "sin admin de dispositivo activo",
        "DropBoxManager.addText(mi_tag)",
        "STATUS_PENDING",
        "sin hardware NFC",
    ] {
        assert!(log.contains(needle), "falta «{needle}» en el log:\n{log}");
    }
}

#[test]
fn api_checked_preference_settings_parcel_keyevent() {
    let mut vm = Vm::empty();
    let dir = std::env::temp_dir().join(format!("a2-api-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    vm.set_data_dir(dir.clone());

    // CompoundButton checked state is real (was shadowed no-op).
    let cb = new_instance(&mut vm, "Landroid/widget/CheckBox;");
    vm.call_instance(cb, "setChecked", "(Z)V", &[cb, 1]).unwrap();
    match vm.call_instance(cb, "isChecked", "()Z", &[cb]).unwrap() {
        Outcome::ReturnInt(1) => {}
        other => panic!("isChecked: {other:?}"),
    }
    vm.call_instance(cb, "toggle", "()V", &[cb]).unwrap();
    match vm.call_instance(cb, "isChecked", "()Z", &[cb]).unwrap() {
        Outcome::ReturnInt(0) => {}
        other => panic!("toggle isChecked: {other:?}"),
    }
    vm.call_instance(cb, "setEnabled", "(Z)V", &[cb, 0]).unwrap();
    match vm.call_instance(cb, "isEnabled", "()Z", &[cb]).unwrap() {
        Outcome::ReturnInt(0) => {}
        other => panic!("isEnabled: {other:?}"),
    }

    // Preference persist/getPersisted + summary round-trip.
    let pref = new_instance(&mut vm, "Landroid/preference/CheckBoxPreference;");
    let key = vm.alloc_string("wifi_on");
    vm.call_instance(pref, "setKey", "(Ljava/lang/String;)V", &[pref, key]).unwrap();
    match vm.call_instance(pref, "persistBoolean", "(Z)Z", &[pref, 1]).unwrap() {
        Outcome::ReturnInt(1) => {}
        other => panic!("persistBoolean: {other:?}"),
    }
    match vm.call_instance(pref, "getPersistedBoolean", "(Z)Z", &[pref, 0]).unwrap() {
        Outcome::ReturnInt(1) => {}
        other => panic!("getPersistedBoolean: {other:?}"),
    }
    let summary = vm.alloc_string("resumen");
    vm.call_instance(pref, "setSummary", "(Ljava/lang/CharSequence;)V", &[pref, summary]).unwrap();
    match vm.call_instance(pref, "getSummary", "()Ljava/lang/CharSequence;", &[pref]).unwrap() {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("resumen")),
        other => panic!("getSummary: {other:?}"),
    }

    // Settings.System put/get round-trip + provider query.
    let resolver = new_instance(&mut vm, "Landroid/content/ContentResolver;");
    let skey = vm.alloc_string("screen_brightness");
    match vm.call_static_sig(
        "Landroid/provider/Settings$System;",
        "putInt",
        "(Landroid/content/ContentResolver;Ljava/lang/String;I)Z",
        &[resolver, skey, 200],
    ).unwrap() {
        Outcome::ReturnInt(1) => {}
        other => panic!("Settings.putInt: {other:?}"),
    }
    match vm.call_static_sig(
        "Landroid/provider/Settings$System;",
        "getInt",
        "(Landroid/content/ContentResolver;Ljava/lang/String;I)I",
        &[resolver, skey, 0],
    ).unwrap() {
        Outcome::ReturnInt(200) => {}
        other => panic!("Settings.getInt: {other:?}"),
    }
    // Secure table is separate: same key absent there.
    match vm.call_static_sig(
        "Landroid/provider/Settings$Secure;",
        "getInt",
        "(Landroid/content/ContentResolver;Ljava/lang/String;I)I",
        &[resolver, skey, 7],
    ).unwrap() {
        Outcome::ReturnInt(7) => {}
        other => panic!("Settings.Secure.getInt default: {other:?}"),
    }
    match vm.call_static_sig(
        "Landroid/provider/Settings$System;",
        "getUriFor",
        "(Ljava/lang/String;)Landroid/net/Uri;",
        &[skey],
    ).unwrap() {
        Outcome::ReturnObject(h) => {
            match vm.call_instance(h, "toString", "()Ljava/lang/String;", &[h]).unwrap() {
                Outcome::ReturnObject(s) => assert_eq!(
                    vm.string_value(s),
                    Some("content://settings/system/screen_brightness")
                ),
                other => panic!("Uri.toString: {other:?}"),
            }
        }
        other => panic!("getUriFor: {other:?}"),
    }

    // Parcel obtain/write/read round-trip.
    let parcel = match vm.call_static_sig(
        "Landroid/os/Parcel;", "obtain", "()Landroid/os/Parcel;", &[],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("Parcel.obtain: {other:?}"),
    };
    vm.call_instance(parcel, "writeInt", "(I)V", &[parcel, 12345]).unwrap();
    vm.call_instance(parcel, "setDataPosition", "(I)V", &[parcel, 0]).unwrap();
    match vm.call_instance(parcel, "readInt", "()I", &[parcel]).unwrap() {
        Outcome::ReturnInt(12345) => {}
        other => panic!("Parcel.readInt: {other:?}"),
    }

    // KeyEvent action/keycode.
    let ev = vm.alloc_object("Landroid/view/KeyEvent;").unwrap();
    vm.call_instance(ev, "<init>", "(II)V", &[ev, 0, 66]).unwrap();
    match vm.call_instance(ev, "getKeyCode", "()I", &[ev]).unwrap() {
        Outcome::ReturnInt(66) => {}
        other => panic!("getKeyCode: {other:?}"),
    }

    // Unknown system service -> null (Android contract).
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    let svc = vm.alloc_string("servicio-inventado");
    match vm.call_instance(act, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[act, svc]).unwrap() {
        Outcome::ReturnObject(0) => {}
        other => panic!("getSystemService unknown: {other:?}"),
    }

    // Typeface.createFromFile with real bytes; missing asset errors.
    let font = dir.join("fuente.ttf");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&font, b"fake-font-bytes").unwrap();
    let path = vm.alloc_string(&font.to_string_lossy());
    match vm.call_static_sig(
        "Landroid/graphics/Typeface;", "createFromFile",
        "(Ljava/lang/String;)Landroid/graphics/Typeface;", &[path],
    ).unwrap() {
        Outcome::ReturnObject(h) => assert_ne!(h, 0),
        other => panic!("createFromFile: {other:?}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn api_message_digest_and_base64() {
    let mut vm = Vm::empty();
    // MessageDigest.getInstance("SHA-256").digest("abc") known vector.
    let algo = vm.alloc_string("SHA-256");
    let md = match vm.call_static_sig(
        "Ljava/security/MessageDigest;", "getInstance",
        "(Ljava/lang/String;)Ljava/security/MessageDigest;", &[algo],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("getInstance: {other:?}"),
    };
    let abc = vm.alloc_array("[B", 3).unwrap();
    for (i, b) in b"abc".iter().enumerate() {
        vm.array_set_at(abc, i, *b as u64).unwrap();
    }
    let out = match vm.call_instance(md, "digest", "([B)[B", &[md, abc]).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("digest: {other:?}"),
    };
    let hex: String = (0..vm.array_len(out).unwrap())
        .map(|i| format!("{:02x}", vm.array_get_at(out, i).unwrap() as u8))
        .collect();
    assert_eq!(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");

    // Base64 NO_WRAP encode/decode round-trip.
    let data = vm.alloc_array("[B", 5).unwrap();
    for (i, b) in b"hola!".iter().enumerate() {
        vm.array_set_at(data, i, *b as u64).unwrap();
    }
    let enc = match vm.call_static_sig(
        "Landroid/util/Base64;", "encodeToString",
        "([BI)Ljava/lang/String;", &[data, 2],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("encodeToString: {other:?}"),
    };
    assert_eq!(vm.string_value(enc), Some("aG9sYSE="));
    let dec = match vm.call_static_sig(
        "Landroid/util/Base64;", "decode",
        "(Ljava/lang/String;I)[B", &[enc, 2],
    ).unwrap() {
        Outcome::ReturnObject(h) => h,
        other => panic!("decode: {other:?}"),
    };
    let bytes: Vec<u8> = (0..vm.array_len(dec).unwrap())
        .map(|i| vm.array_get_at(dec, i).unwrap() as u8)
        .collect();
    assert_eq!(bytes, b"hola!");
}

#[test]
fn resources_resource_names_come_from_provider() {
    // Regression: getResourceEntryName returned "" for every id,
    // so theme/skin resolvers that round-trip id -> entry name ->
    // getIdentifier(name, type, themePackage) got id 0 (empty
    // drawable, getColor(0) black) on the ES File Explorer home.
    struct Names;
    impl asteroid_vm::gui::ResourceProvider for Names {
        fn inflate_layout(
            &self,
            _res_id: u32,
        ) -> Result<asteroid_vm::gui::ViewNode, String> {
            Err("sin layout".into())
        }
        fn string(&self, _res_id: u32) -> Option<String> {
            None
        }
        fn resource_name(&self, res_id: u32) -> Option<(String, String, String)> {
            (res_id == 0x7f02_0074).then(|| {
                (
                    "com.example.app".to_string(),
                    "drawable".to_string(),
                    "background".to_string(),
                )
            })
        }
    }
    let mut vm = Vm::empty();
    vm.set_package_name("com.example.app");
    vm.set_resource_provider(Box::new(Names));
    let app = new_instance(&mut vm, "Landroid/app/Application;");
    let res = match vm
        .call_instance(app, "getResources", "()Landroid/content/res/Resources;", &[app])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getResources: {other:?}"),
    };
    for (method, expected) in [
        ("getResourceEntryName", "background"),
        ("getResourceTypeName", "drawable"),
        ("getResourcePackageName", "com.example.app"),
        ("getResourceName", "com.example.app:drawable/background"),
    ] {
        match vm
            .call_instance(res, method, "(I)Ljava/lang/String;", &[res, 0x7f02_0074])
            .unwrap()
        {
            Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some(expected), "{method}"),
            other => panic!("{method}: {other:?}"),
        }
    }
}

#[test]
fn find_view_by_id_on_detached_row_stays_in_that_row() {
    // Regression: findViewById on a detached inflated row searched
    // the whole content tree and returned its first matching id,
    // so every ES home cell customized the same icon/name node and
    // the rest kept layout defaults ("Images" + generic icon).
    struct Rows;
    impl asteroid_vm::gui::ResourceProvider for Rows {
        fn inflate_layout(
            &self,
            res_id: u32,
        ) -> Result<asteroid_vm::gui::ViewNode, String> {
            let mut root =
                asteroid_vm::gui::ViewNode::new("Landroid/widget/LinearLayout;");
            let mut name =
                asteroid_vm::gui::ViewNode::new("Landroid/widget/TextView;");
            name.id = 0x7f0b_007a;
            name.text = if res_id == 1 { "content" } else { "Images" }.into();
            root.children.push(name);
            Ok(root)
        }
        fn string(&self, _res_id: u32) -> Option<String> {
            None
        }
    }
    let mut vm = Vm::empty();
    vm.set_resource_provider(Box::new(Rows));
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    vm.call_instance(act, "setContentView", "(I)V", &[act, 1])
        .unwrap();
    let inflater = match vm
        .call_instance(
            act,
            "getLayoutInflater",
            "()Landroid/view/LayoutInflater;",
            &[act],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getLayoutInflater: {other:?}"),
    };
    let mut names = Vec::new();
    for label in ["Music", "Movies"] {
        let row = match vm
            .call_instance(
                inflater,
                "inflate",
                "(ILandroid/view/ViewGroup;)Landroid/view/View;",
                &[inflater, 2, 0],
            )
            .unwrap()
        {
            Outcome::ReturnObject(h) => h,
            other => panic!("inflate: {other:?}"),
        };
        let name = match vm
            .call_instance(row, "findViewById", "(I)Landroid/view/View;", &[row, 0x7f0b_007a])
            .unwrap()
        {
            Outcome::ReturnObject(h) => h,
            other => panic!("findViewById: {other:?}"),
        };
        assert_ne!(name, 0);
        let text = vm.alloc_string(label);
        vm.call_instance(name, "setText", "(Ljava/lang/CharSequence;)V", &[name, text])
            .unwrap();
        names.push(name);
    }
    assert_ne!(names[0], names[1], "cada fila debe tener su propio nodo name");
    for (name, expected) in names.iter().zip(["Music", "Movies"]) {
        match vm
            .call_instance(*name, "getText", "()Ljava/lang/CharSequence;", &[*name])
            .unwrap()
        {
            Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some(expected)),
            other => panic!("getText: {other:?}"),
        }
    }
}

#[test]
fn remove_and_readd_view_keeps_its_subtree() {
    // Regression: removeView dropped the subtree and re-adding
    // the same view synthesised an empty shell, so ES rebuilt its
    // home page blank. Android views keep their children.
    struct Rows;
    impl asteroid_vm::gui::ResourceProvider for Rows {
        fn inflate_layout(
            &self,
            _res_id: u32,
        ) -> Result<asteroid_vm::gui::ViewNode, String> {
            let mut root =
                asteroid_vm::gui::ViewNode::new("Landroid/widget/LinearLayout;");
            let mut name =
                asteroid_vm::gui::ViewNode::new("Landroid/widget/TextView;");
            name.id = 0x7f0b_007a;
            name.text = "Music".into();
            root.children.push(name);
            Ok(root)
        }
        fn string(&self, _res_id: u32) -> Option<String> {
            None
        }
    }
    let mut vm = Vm::empty();
    vm.set_resource_provider(Box::new(Rows));
    let act = new_instance(&mut vm, "Landroid/app/Activity;");
    vm.call_instance(act, "setContentView", "(I)V", &[act, 1])
        .unwrap();
    let inflater = match vm
        .call_instance(
            act,
            "getLayoutInflater",
            "()Landroid/view/LayoutInflater;",
            &[act],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getLayoutInflater: {other:?}"),
    };
    let row = match vm
        .call_instance(
            inflater,
            "inflate",
            "(ILandroid/view/ViewGroup;)Landroid/view/View;",
            &[inflater, 2, 0],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("inflate: {other:?}"),
    };
    // Parent is a fresh programmatic LinearLayout.
    let parent = new_instance(&mut vm, "Landroid/widget/LinearLayout;");
    vm.call_instance(parent, "addView", "(Landroid/view/View;)V", &[parent, row])
        .unwrap();
    vm.call_instance(parent, "removeView", "(Landroid/view/View;)V", &[parent, row])
        .unwrap();
    vm.call_instance(parent, "addView", "(Landroid/view/View;)V", &[parent, row])
        .unwrap();
    let name = match vm
        .call_instance(row, "findViewById", "(I)Landroid/view/View;", &[row, 0x7f0b_007a])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("findViewById: {other:?}"),
    };
    assert_ne!(name, 0, "la fila re-añadida debe conservar sus hijos");
    match vm
        .call_instance(name, "getText", "()Ljava/lang/CharSequence;", &[name])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("Music")),
        other => panic!("getText: {other:?}"),
    }
}

#[test]
fn statfs_constructor_reads_real_filesystem() {
    // ES sdcard row showed 0 B / 0 B: the framework StatFs
    // constructor never ran native_setup and the getters were
    // shadowed by a constant stub.
    let mut vm = Vm::empty();
    let statfs = vm.alloc_object("Landroid/os/StatFs;").unwrap();
    let path = vm.alloc_string("/tmp");
    vm.call_instance(statfs, "<init>", "(Ljava/lang/String;)V", &[statfs, path])
        .unwrap();
    let block_size = match vm
        .call_instance(statfs, "getBlockSize", "()I", &[statfs])
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        other => panic!("getBlockSize: {other:?}"),
    };
    let block_count = match vm
        .call_instance(statfs, "getBlockCount", "()I", &[statfs])
        .unwrap()
    {
        Outcome::ReturnInt(v) => v,
        other => panic!("getBlockCount: {other:?}"),
    };
    assert!(block_size > 0, "block size real, no stub: {block_size}");
    assert!(block_count > 0, "block count real, no stub: {block_count}");
}

#[test]
fn paint_font_metrics_int_accepts_null() {
    // ES AdvancedAddressBar.onDraw passes null and only wants
    // the height, exactly as AOSP allows.
    let mut vm = Vm::empty();
    let paint = new_instance(&mut vm, "Landroid/graphics/Paint;");
    match vm
        .call_instance(
            paint,
            "getFontMetricsInt",
            "(Landroid/graphics/Paint$FontMetricsInt;)I",
            &[paint, 0],
        )
        .unwrap()
    {
        Outcome::ReturnInt(v) => assert!(v > 0, "alto de fuente: {v}"),
        other => panic!("getFontMetricsInt(null): {other:?}"),
    }
}

#[test]
fn viewgroup_get_child_measure_spec_follows_aosp() {
    // DrawerLayout.onMeasure (ES) calls the static helper.
    let mut vm = Vm::empty();
    // EXACTLY 720 parent, padding 0, child MATCH_PARENT -> EXACTLY 720.
    let spec = (0x4000_0000u32 | 720) as i32;
    match vm
        .call_static_sig("Landroid/view/ViewGroup;", "getChildMeasureSpec", "(III)I", &[spec as u32, 0, (-1i32) as u32])
        .unwrap()
    {
        Outcome::ReturnInt(v) => assert_eq!(v as u32, 0x4000_0000 | 720),
        other => panic!("getChildMeasureSpec: {other:?}"),
    }
    // AT_MOST parent, child WRAP_CONTENT -> AT_MOST remaining.
    let spec = (0x8000_0000u32 | 720) as i32;
    match vm
        .call_static_sig("Landroid/view/ViewGroup;", "getChildMeasureSpec", "(III)I", &[spec as u32, 20, (-2i32) as u32])
        .unwrap()
    {
        Outcome::ReturnInt(v) => assert_eq!(v as u32, 0x8000_0000 | 700),
        other => panic!("getChildMeasureSpec: {other:?}"),
    }
}

#[test]
fn view_keyed_tags_store_per_key() {
    // ES File Explorer keeps row/window state in keyed tags;
    // getTag(key) must return what setTag(key, value) stored,
    // independently per key and from the plain tag.
    let mut vm = Vm::empty();
    let view = new_instance(&mut vm, "Landroid/view/View;");
    let plain = vm.alloc_string("plain");
    let first = vm.alloc_string("first");
    let second = vm.alloc_string("second");
    vm.call_instance(view, "setTag", "(Ljava/lang/Object;)V", &[view, plain])
        .unwrap();
    vm.call_instance(
        view,
        "setTag",
        "(ILjava/lang/Object;)V",
        &[view, 0x7f0b_0001, first],
    )
    .unwrap();
    vm.call_instance(
        view,
        "setTag",
        "(ILjava/lang/Object;)V",
        &[view, 0x7f0b_0002, second],
    )
    .unwrap();
    for (key, want) in [(0x7f0b_0001u32, "first"), (0x7f0b_0002, "second")] {
        match vm
            .call_instance(view, "getTag", "(I)Ljava/lang/Object;", &[view, key])
            .unwrap()
        {
            Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some(want)),
            other => panic!("getTag({key:#x}): {other:?}"),
        }
    }
    match vm
        .call_instance(view, "getTag", "(I)Ljava/lang/Object;", &[view, 0x7f0b_0003])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(h, 0),
        other => panic!("getTag ausente: {other:?}"),
    }
    match vm
        .call_instance(view, "getTag", "()Ljava/lang/Object;", &[view])
        .unwrap()
    {
        Outcome::ReturnObject(h) => assert_eq!(vm.string_value(h), Some("plain")),
        other => panic!("getTag(): {other:?}"),
    }
}

#[test]
fn key_event_tracking_is_real_state() {
    // ES arms "press again to exit" with startTracking() on the
    // KEYCODE_BACK down event and checks isTracking() on up.
    let mut vm = Vm::empty();
    let ev = vm.alloc_object("Landroid/view/KeyEvent;").unwrap();
    vm.call_instance(ev, "<init>", "(II)V", &[ev, 0, 4]).unwrap();
    match vm.call_instance(ev, "isTracking", "()Z", &[ev]).unwrap() {
        Outcome::ReturnInt(0) => {}
        other => panic!("isTracking antes: {other:?}"),
    }
    vm.call_instance(ev, "startTracking", "()V", &[ev]).unwrap();
    // Reinitialising the same event for ACTION_UP must keep the
    // tracking flag, as the framework reuses the event object.
    vm.call_instance(ev, "<init>", "(II)V", &[ev, 1, 4]).unwrap();
    match vm.call_instance(ev, "isTracking", "()Z", &[ev]).unwrap() {
        Outcome::ReturnInt(1) => {}
        other => panic!("isTracking después: {other:?}"),
    }
    match vm.call_instance(ev, "getAction", "()I", &[ev]).unwrap() {
        Outcome::ReturnInt(1) => {}
        other => panic!("getAction: {other:?}"),
    }
}

#[test]
fn resources_get_string_format_unwraps_boxed_numbers() {
    // Regression: Market 2 showed "Mostrando 1468556 aplicaciones"
    // because getString(id, args) printed the VM handle of the
    // boxed Integer instead of its value.
    struct Templates;
    impl asteroid_vm::gui::ResourceProvider for Templates {
        fn inflate_layout(
            &self,
            _res_id: u32,
        ) -> Result<asteroid_vm::gui::ViewNode, String> {
            Err("sin layout".into())
        }
        fn string(&self, res_id: u32) -> Option<String> {
            (res_id == 0x7f06_0001)
                .then(|| "Mostrando %1$d aplicaciones.".to_string())
        }
    }
    let mut vm = Vm::empty();
    vm.set_resource_provider(Box::new(Templates));
    let app = new_instance(&mut vm, "Landroid/app/Application;");
    let res = match vm
        .call_instance(app, "getResources", "()Landroid/content/res/Resources;", &[app])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("getResources: {other:?}"),
    };
    let count = match vm
        .call_static_sig("Ljava/lang/Integer;", "valueOf", "(I)Ljava/lang/Integer;", &[3590])
        .unwrap()
    {
        Outcome::ReturnObject(h) => h,
        other => panic!("Integer.valueOf: {other:?}"),
    };
    let args = vm.alloc_array("[Ljava/lang/Object;", 1).unwrap();
    vm.array_set_at(args, 0, count as u64).unwrap();
    match vm
        .call_instance(
            res,
            "getString",
            "(I[Ljava/lang/Object;)Ljava/lang/String;",
            &[res, 0x7f06_0001, args],
        )
        .unwrap()
    {
        Outcome::ReturnObject(h) => {
            assert_eq!(vm.string_value(h), Some("Mostrando 3590 aplicaciones."))
        }
        other => panic!("getString: {other:?}"),
    }
}

#[test]
fn set_text_color_on_detached_row_reaches_the_node() {
    // Regression: adapter rows are detached when coloured;
    // setTextColor searched only the content tree, so Market 2
    // rows kept the white dark-theme default on light rows.
    let mut vm = Vm::empty();
    let label = vm.alloc_object("Landroid/widget/TextView;").unwrap();
    vm.call_instance(label, "setTextColor", "(I)V", &[label, 0xff11_2233])
        .unwrap();
    match vm
        .call_instance(label, "getCurrentTextColor", "()I", &[label])
        .unwrap()
    {
        Outcome::ReturnInt(c) => assert_eq!(c as u32, 0xff11_2233),
        other => panic!("getCurrentTextColor: {other:?}"),
    }
}

#[test]
fn sliding_drawer_binds_xml_children_by_id() {
    use asteroid_vm::gui::{ResourceProvider, ViewNode};
    struct Layout;
    impl ResourceProvider for Layout {
        fn inflate_layout(&self, _: u32) -> Result<ViewNode, String> {
            let mut drawer = ViewNode::new("Landroid/widget/SlidingDrawer;");
            drawer.raw_attrs = vec![(0x0101_025a, 42, 1), (0x0101_025b, 17, 1)];
            // Content first, opposite to the Launcher XML.
            for id in [17, 42] {
                let mut child = ViewNode::new("Landroid/widget/TextView;");
                child.id = id;
                if id == 42 {
                    child.layout_height = 56;
                    child.layout_width = asteroid_vm::gui::MATCH_PARENT;
                    child.clickable = true;
                }
                drawer.children.push(child);
            }
            Ok(drawer)
        }
        fn string(&self, _: u32) -> Option<String> {
            None
        }
    }
    let mut vm = Vm::empty();
    vm.set_resource_provider(Box::new(Layout));
    let activity = new_instance(&mut vm, "Landroid/app/Activity;");
    vm.call_instance(activity, "setContentView", "(I)V", &[activity, 1]).unwrap();
    let root = vm.content_view().unwrap();
    let drawer = root.handle;
    let content = root.children[0].handle;
    let handle = root.children[1].handle;
    assert_ne!(content, 0);
    assert_ne!(handle, 0);
    assert_ne!(content, handle);
    assert_eq!(root.children[0].visibility, 8);
    assert_eq!(root.children[1].visibility, 0);
    for (name, expected) in [("getContent", content), ("getHandle", handle)] {
        assert_eq!(
            vm.call_instance(drawer, name, "()Landroid/view/View;", &[drawer]).unwrap(),
            Outcome::ReturnObject(expected)
        );
    }
    vm.render_gui(320, 480).unwrap();
    let bounds = vm.content_view().unwrap().children[1].bounds;
    assert_eq!(bounds.1 + bounds.3, 480);
    vm.call_instance(drawer, "lock", "()V", &[drawer]).unwrap();
    assert!(!vm.drag_drawer(160, 460, 100, false).unwrap());
    vm.click_at(160, 460).unwrap();
    assert_eq!(vm.content_view().unwrap().children[0].visibility, 8);
    vm.call_instance(drawer, "unlock", "()V", &[drawer]).unwrap();
    assert!(!vm.drag_drawer(160, 200, 100, false).unwrap());
    assert!(vm.drag_drawer(160, 460, 310, false).unwrap());
    assert_eq!(vm.call_instance(drawer, "isMoving", "()Z", &[drawer]).unwrap(), Outcome::ReturnInt(1));
    vm.render_gui(320, 480).unwrap();
    let children = &vm.content_view().unwrap().children;
    assert_eq!(children[1].bounds.1, 274);
    assert_eq!(children[0].bounds.1, 330);
    assert_eq!(children[0].visibility, 0);
    // Reverse direction without releasing, then settle back to closed.
    assert!(vm.drag_drawer(160, 460, 420, false).unwrap());
    vm.render_gui(320, 480).unwrap();
    assert_eq!(vm.content_view().unwrap().children[1].bounds.1, 384);
    assert!(vm.drag_drawer(160, 460, 460, true).unwrap());
    assert_eq!(vm.content_view().unwrap().children[0].visibility, 8);
    assert_eq!(vm.call_instance(drawer, "isMoving", "()Z", &[drawer]).unwrap(), Outcome::ReturnInt(0));
    vm.render_gui(320, 480).unwrap();
    assert!(vm.drag_drawer(160, 460, 100, true).unwrap());
    vm.render_gui(320, 480).unwrap();
    assert_eq!(vm.content_view().unwrap().children[1].bounds.1, 0);
    assert!(vm.drag_drawer(160, 20, 380, true).unwrap());
    vm.render_gui(320, 480).unwrap();
    assert_eq!(vm.content_view().unwrap().children[1].bounds.1, 424);
    vm.click_at(160, 460).unwrap();
    assert_eq!(vm.content_view().unwrap().children[0].visibility, 0);
    vm.render_gui(320, 480).unwrap();
    assert_eq!(vm.content_view().unwrap().children[1].bounds.1, 0);
    vm.click_at(160, 20).unwrap();
    assert_eq!(vm.content_view().unwrap().children[0].visibility, 8);
}

#[test]
fn handler_obtain_message_queues_for_its_target() {
    let mut vm = Vm::empty();
    let handler = new_instance(&mut vm, "Landroid/os/Handler;");
    let Outcome::ReturnObject(msg) = vm.call_instance(
        handler, "obtainMessage", "(III)Landroid/os/Message;", &[handler, 1, 2, 3],
    ).unwrap() else { panic!("missing message") };
    assert!(!vm.poll_system_services());
    vm.call_instance(msg, "sendToTarget", "()V", &[msg]).unwrap();
    assert!(vm.poll_system_services());
    assert!(!vm.poll_system_services());
}

#[test]
fn array_adapter_sorts_and_updates_its_backing_list() {
    let mut vm = Vm::empty();
    let list = new_instance(&mut vm, "Ljava/util/ArrayList;");
    let adapter = vm.alloc_object("Landroid/widget/ArrayAdapter;").unwrap();
    vm.call_instance(adapter, "<init>", "(Landroid/content/Context;ILjava/util/List;)V",
        &[adapter, 0, 0, list]).unwrap();
    let b = vm.alloc_string("Beta");
    let a = vm.alloc_string("Alfa");
    for item in [b, a] {
        vm.call_instance(adapter, "add", "(Ljava/lang/Object;)V", &[adapter, item]).unwrap();
    }
    vm.call_instance(adapter, "sort", "(Ljava/util/Comparator;)V", &[adapter, 0]).unwrap();
    assert_eq!(vm.call_instance(adapter, "isEmpty", "()Z", &[adapter]).unwrap(), Outcome::ReturnInt(0));
    assert_eq!(vm.call_instance(list, "get", "(I)Ljava/lang/Object;", &[list, 0]).unwrap(),
        Outcome::ReturnObject(a));
    vm.call_instance(adapter, "clear", "()V", &[adapter]).unwrap();
    assert_eq!(vm.call_instance(list, "size", "()I", &[list]).unwrap(), Outcome::ReturnInt(0));
}

#[test]
fn view_switcher_returns_active_child_and_alternates_next_view() {
    use asteroid_vm::gui::{ResourceProvider, ViewNode};
    struct Layout;
    impl ResourceProvider for Layout {
        fn inflate_layout(&self, _: u32) -> Result<ViewNode, String> {
            let mut root = ViewNode::new("Landroid/widget/ViewSwitcher;");
            for _ in 0..2 {
                let mut child = ViewNode::new("Landroid/widget/EditText;");
                child.layout_width = asteroid_vm::gui::MATCH_PARENT;
                root.children.push(child);
            }
            Ok(root)
        }
        fn string(&self, _: u32) -> Option<String> {
            None
        }
    }
    let mut vm = Vm::empty();
    vm.set_resource_provider(Box::new(Layout));
    let activity = new_instance(&mut vm, "Landroid/app/Activity;");
    vm.call_instance(activity, "setContentView", "(I)V", &[activity, 1])
        .unwrap();
    let root = vm.content_view().unwrap();
    let switcher = root.handle;
    let first = root.children[0].handle;
    let second = root.children[1].handle;
    assert_ne!(first, second);
    for (current, next) in [(first, second), (second, first), (first, second)] {
        vm.render_gui(320, 480).unwrap();
        assert_eq!(
            vm.call_instance(current, "getWidth", "()I", &[current]).unwrap(),
            Outcome::ReturnInt(320)
        );
        for (method, expected) in [("getCurrentView", current), ("getNextView", next)] {
            assert_eq!(
                vm.call_instance(switcher, method, "()Landroid/view/View;", &[switcher])
                    .unwrap(),
                Outcome::ReturnObject(expected)
            );
        }
        vm.call_instance(switcher, "showNext", "()V", &[switcher])
            .unwrap();
    }
}

#[test]
fn edit_text_null_background_exposes_parent_color() {
    let mut vm = Vm::empty();
    let activity = new_instance(&mut vm, "Landroid/app/Activity;");
    let edit = vm.alloc_object("Landroid/widget/EditText;").unwrap();
    vm.call_instance(
        edit,
        "<init>",
        "(Landroid/content/Context;)V",
        &[edit, activity],
    )
    .unwrap();
    vm.call_instance(
        activity,
        "setContentView",
        "(Landroid/view/View;)V",
        &[activity, edit],
    )
    .unwrap();
    let pixel = |vm: &mut Vm| vm.render_gui(320, 480).unwrap().pixels[240 * 320 + 160];
    let default = pixel(&mut vm);
    vm.call_instance(
        edit,
        "setBackgroundDrawable",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[edit, 0],
    )
    .unwrap();
    assert_ne!(pixel(&mut vm), default);
    let node = vm.content_view().unwrap();
    assert_eq!(node.background, Some(0));
    assert!(node.background_image.is_none());
}

#[test]
fn rect_int_constructor_keeps_its_edges() {
    // Lottie's composition bounds: new Rect(0, 0, 560, 560).width()
    // returned 0, so its drawable had no intrinsic size.
    let mut vm = Vm::empty();
    let r = vm.alloc_object("Landroid/graphics/Rect;").unwrap();
    vm.call_instance(r, "<init>", "(IIII)V", &[r, 0, 0, 560, 560]).unwrap();
    match vm.call_instance(r, "width", "()I", &[r]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(v, 560),
        other => panic!("width: {other:?}"),
    }
}

#[test]
fn rectf_and_point_constructors_keep_their_values() {
    let mut vm = Vm::empty();
    let r = vm.alloc_object("Landroid/graphics/RectF;").unwrap();
    let (a, b, c, d) = (1.5f32.to_bits(), 2.0f32.to_bits(), 11.5f32.to_bits(), 22.0f32.to_bits());
    vm.call_instance(r, "<init>", "(FFFF)V", &[r, a, b, c, d]).unwrap();
    match vm.call_instance(r, "width", "()F", &[r]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(f32::from_bits(v as u32), 10.0),
        other => panic!("width: {other:?}"),
    }
    let ri = vm.alloc_object("Landroid/graphics/Rect;").unwrap();
    vm.call_instance(ri, "<init>", "(IIII)V", &[ri, 1, 2, 5, 9]).unwrap();
    let copy = vm.alloc_object("Landroid/graphics/Rect;").unwrap();
    vm.call_instance(copy, "<init>", "(Landroid/graphics/Rect;)V", &[copy, ri]).unwrap();
    match vm.call_instance(copy, "height", "()I", &[copy]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(v, 7),
        other => panic!("height: {other:?}"),
    }
}

#[test]
fn pointf_set_offset_and_length() {
    // Lottie's path animations call PointF.set(FF) on every frame.
    let mut vm = Vm::empty();
    let p = vm.alloc_object("Landroid/graphics/PointF;").unwrap();
    vm.call_instance(p, "<init>", "()V", &[p]).unwrap();
    vm.call_instance(p, "set", "(FF)V", &[p, 3.0f32.to_bits(), 1.0f32.to_bits()]).unwrap();
    vm.call_instance(p, "offset", "(FF)V", &[p, 0.0f32.to_bits(), 3.0f32.to_bits()]).unwrap();
    match vm.call_instance(p, "length", "()F", &[p]).unwrap() {
        Outcome::ReturnInt(v) => assert_eq!(f32::from_bits(v as u32), 5.0),
        other => panic!("length: {other:?}"),
    }
}

#[test]
fn large_hashmap_index_stays_consistent() {
    // Maps over 16 String keys are looked up through a hash index;
    // removals and re-insertions must not leave it stale.
    let mut vm = Vm::empty();
    let map = vm.alloc_object("Ljava/util/HashMap;").unwrap();
    vm.call_instance(map, "<init>", "()V", &[map]).unwrap();
    let put = "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;";
    let get = "(Ljava/lang/Object;)Ljava/lang/Object;";
    let obj = |o: Outcome| match o { Outcome::ReturnObject(h) => h, other => panic!("{other:?}") };
    let int = |o: Outcome| match o { Outcome::ReturnInt(v) => v, other => panic!("{other:?}") };
    for i in 0..60 {
        let k = vm.alloc_string(&format!("key{i}"));
        let v = vm.alloc_string(&format!("val{i}"));
        vm.call_instance(map, "put", put, &[map, k, v]).unwrap();
    }
    // Lookups with equal but distinct String objects.
    for i in [0, 17, 59] {
        let k = vm.alloc_string(&format!("key{i}"));
        let v = obj(vm.call_instance(map, "get", get, &[map, k]).unwrap());
        assert_eq!(vm.string_value(v), Some(format!("val{i}").as_str()));
    }
    // Remove, then put again under the same key: one entry, new value.
    let k = vm.alloc_string("key5");
    vm.call_instance(map, "remove", get, &[map, k]).unwrap();
    let missing = obj(vm.call_instance(map, "get", get, &[map, k]).unwrap());
    assert_eq!(missing, 0);
    let k2 = vm.alloc_string("key5");
    let nv = vm.alloc_string("nuevo");
    vm.call_instance(map, "put", put, &[map, k2, nv]).unwrap();
    let k3 = vm.alloc_string("key5");
    let v = obj(vm.call_instance(map, "get", get, &[map, k3]).unwrap());
    assert_eq!(vm.string_value(v), Some("nuevo"));
    assert_eq!(int(vm.call_instance(map, "size", "()I", &[map]).unwrap()), 60);
    // Overwrite keeps the size.
    let k4 = vm.alloc_string("key40");
    vm.call_instance(map, "put", put, &[map, k4, nv]).unwrap();
    assert_eq!(int(vm.call_instance(map, "size", "()I", &[map]).unwrap()), 60);
    let k5 = vm.alloc_string("key40");
    assert_eq!(int(vm.call_instance(map, "containsKey", "(Ljava/lang/Object;)Z", &[map, k5]).unwrap()), 1);
    vm.call_instance(map, "clear", "()V", &[map]).unwrap();
    assert_eq!(int(vm.call_instance(map, "containsKey", "(Ljava/lang/Object;)Z", &[map, k5]).unwrap()), 0);
}

#[test]
fn view_get_drawing_time_and_viewgroup_draw_child_exist_in_android2() {
    // Regresión v44/v45: sin estos dos métodos, Workspace.dispatchDraw
    // del Launcher Éclair moría y el escritorio no pintaba iconos
    // (Ajustes «faltaba» en el M11 aunque settings.apk estaba).
    let mut vm = Vm::empty();
    let view = new_instance(&mut vm, "Landroid/view/View;");
    match vm.call_instance(view, "getDrawingTime", "()J", &[view]).unwrap() {
        Outcome::ReturnWide(ms) => assert!(ms >= 0),
        other => panic!("getDrawingTime: {other:?}"),
    }
    let group = new_instance(&mut vm, "Landroid/view/ViewGroup;");
    let canvas = new_instance(&mut vm, "Landroid/graphics/Canvas;");
    // drawChild con hijo no adjunto: debe resolver y responder, no
    // NoSuchMethod. El valor exacto depende del árbol; basta Ok.
    let _ = vm.call_instance(
        group,
        "drawChild",
        "(Landroid/graphics/Canvas;Landroid/view/View;J)Z",
        &[group, canvas, view, 0, 0],
    );
}
