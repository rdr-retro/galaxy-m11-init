use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn textutils_is_empty() {
    let mut vm = load();

    // TextUtils.isEmpty(null) == true
    let r = vm
        .call_static("Landroid/text/TextUtils;", "isEmpty", &[0])
        .expect("TextUtils.isEmpty(null)");
    match r {
        Outcome::ReturnInt(v) => assert_eq!(v, 1),
        other => panic!("isEmpty must return Z, got {other:?}"),
    }

    // TextUtils.isEmpty("") == true
    let empty = vm.alloc_string("");
    let r = vm.call_static("Landroid/text/TextUtils;", "isEmpty", &[empty]);
    match r {
        Ok(Outcome::ReturnInt(v)) => assert_eq!(v, 1),
        other => panic!("isEmpty(\"\") must return Z=1, got {other:?}"),
    }

    // TextUtils.isEmpty("hello") == false
    let hello = vm.alloc_string("hello");
    let r = vm.call_static("Landroid/text/TextUtils;", "isEmpty", &[hello]);
    match r {
        Ok(Outcome::ReturnInt(v)) => assert_eq!(v, 0),
        other => panic!("isEmpty(\"hello\") must return Z=0, got {other:?}"),
    }
}
