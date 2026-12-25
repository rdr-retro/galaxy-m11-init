use asteroid_dex::{CodeItem, DexFile};
use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> (DexFile, Vm) {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = DexFile::parse(&data).expect("parse classes.dex");
    let vm = Vm::new(dex.clone());
    (dex, vm)
}

fn code(registers: u16, ins: u16, outs: u16, insns: Vec<u16>) -> CodeItem {
    CodeItem {
        registers_size: registers,
        ins_size: ins,
        outs_size: outs,
        tries_size: 0,
        debug_info_off: 0,
        insns,
        tries: Vec::new(),
        handlers: Vec::new(),
        line_table: Vec::new(),
        debug_file: None,
    }
}

fn string_idx(dex: &DexFile, s: &str) -> u16 {
    dex.strings
        .iter()
        .position(|t| t == s)
        .unwrap_or_else(|| panic!("no string {s}")) as u16
}

fn type_idx(dex: &DexFile, desc: &str) -> u16 {
    dex.types
        .iter()
        .position(|t| t == desc)
        .unwrap_or_else(|| panic!("no type {desc}")) as u16
}

fn field_idx(dex: &DexFile, class: &str, name: &str, ty: &str) -> u16 {
    dex.fields
        .iter()
        .position(|f| f.class_type == class && f.name == name && f.field_type == ty)
        .unwrap_or_else(|| panic!("no field {class}->{name}:{ty}")) as u16
}

fn method_idx(dex: &DexFile, class: &str, name: &str, sig: &str) -> u16 {
    dex.methods
        .iter()
        .position(|m| {
            if m.class_type != class || m.name != name {
                return false;
            }
            let p = &dex.protos[m.proto_index];
            format!("({}){}", p.parameters.join(""), p.return_type) == sig
        })
        .unwrap_or_else(|| panic!("no ref {class}->{name}{sig}")) as u16
}

fn invoke35(opcode: u16, method: u16, regs: &[u16]) -> Vec<u16> {
    let count = regs.len() as u16;
    let mut unit0 = opcode | (count << 12);
    if count == 5 {
        unit0 |= regs[4] << 8;
    }
    let mut list = 0u16;
    for (i, r) in regs.iter().take(4).enumerate() {
        list |= r << (4 * i);
    }
    vec![unit0, method, list]
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn hello_bare_return() {
    let (_dex, mut vm) = load();
    // return-void
    let c = code(1, 0, 0, vec![0x000e]);
    assert_eq!(vm.execute_code(&c, &[]).unwrap(), Outcome::ReturnVoid);
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn hello_const_string() {
    let (dex, mut vm) = load();
    let want = dex.strings[0].clone();
    let idx = string_idx(&dex, &want);
    // const-string v0, #idx ; return-object v0
    let c = code(1, 0, 0, vec![0x001a, idx, 0x0011]);
    let outcome = vm.execute_code(&c, &[]).unwrap();
    match outcome {
        Outcome::ReturnObject(0) => panic!("const-string returned null"),
        Outcome::ReturnObject(h) => {
            assert_eq!(vm.string_value(h), Some(want.as_str()));
        }
        other => panic!("expected ReturnObject, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn hello_const_string_null_arg() {
    let (dex, mut vm) = load();
    let want = dex.strings[0].clone();
    let idx = string_idx(&dex, &want);
    // const-string v0, #idx ; return-object v0, with a null incoming arg
    let c = code(2, 1, 0, vec![0x001a, idx, 0x0011]);
    let outcome = vm.execute_code(&c, &[0]).unwrap();
    match outcome {
        Outcome::ReturnObject(h) if h != 0 => {
            assert_eq!(vm.string_value(h), Some(want.as_str()));
        }
        other => panic!("expected non-null ReturnObject, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn hello_field_and_method() {
    let (dex, mut vm) = load();
    let rect = vm.alloc_object("Landroid/graphics/Rect;").unwrap();
    let field = field_idx(&dex, "Landroid/graphics/Rect;", "left", "I");
    // regs=3, ins=1 -> this in v2
    // const/4 v0, #7 ; iput v0, v2, left ; iget v0, v2, left ; return v0
    let c = code(3, 1, 0, vec![0x7012, 0x2059, field, 0x2052, field, 0x000f]);
    assert_eq!(vm.execute_code(&c, &[rect]).unwrap(), Outcome::ReturnInt(7));
    // Real Rect.width() bytecode reads back right-left (0-7 = -7 here).
    assert_eq!(
        vm.call_instance(rect, "width", "()I", &[rect]).unwrap(),
        Outcome::ReturnInt(-7)
    );
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn hello_missing_field_and_method() {
    let (dex, mut vm) = load();
    let rect = vm.alloc_object("Landroid/graphics/Rect;").unwrap();
    // iget v0, v1, #bogus-field
    let c = code(2, 1, 0, vec![0x1052, 0xffff, 0x000f]);
    assert!(vm.execute_code(&c, &[rect]).is_err());
    // invoke-virtual {v1}, #bogus-method ; return-void
    let mut insns = invoke35(0x6e, 0xffff, &[1]);
    insns.push(0x000e);
    let c = code(2, 1, 1, insns);
    assert!(vm.execute_code(&c, &[rect]).is_err());
    let _ = dex;
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn hello_object_creation() {
    let (dex, mut vm) = load();
    let rect_type = type_idx(&dex, "Landroid/graphics/Rect;");
    let init_idx = method_idx(&dex, "Landroid/graphics/Rect;", "<init>", "()V");
    // new-instance v0, Rect ; invoke-direct {v0}, Rect.<init>()V ; return-object v0
    let mut insns = vec![0x0022, rect_type];
    insns.extend(invoke35(0x70, init_idx, &[0]));
    insns.push(0x0011);
    let c = code(2, 0, 1, insns);
    match vm.execute_code(&c, &[]).unwrap() {
        Outcome::ReturnObject(h) => {
            assert_eq!(vm.object_class(h), Some("Landroid/graphics/Rect;"));
        }
        other => panic!("expected ReturnObject, got {other:?}"),
    }
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn hello_sparse_array() {
    let (_dex, mut vm) = load();
    let sa = vm.alloc_object("Landroid/util/SparseArray;").unwrap();
    assert_eq!(
        vm.call_instance(sa, "<init>", "()V", &[sa]).unwrap(),
        Outcome::ReturnVoid
    );
    let val = vm.alloc_string("seven");
    assert_eq!(
        vm.call_instance(sa, "put", "(ILjava/lang/Object;)V", &[sa, 7, val])
            .unwrap(),
        Outcome::ReturnVoid
    );
    match vm
        .call_instance(sa, "get", "(I)Ljava/lang/Object;", &[sa, 7])
        .unwrap()
    {
        Outcome::ReturnObject(h) => {
            assert_eq!(vm.string_value(h), Some("seven"));
        }
        other => panic!("expected ReturnObject, got {other:?}"),
    }
    assert_eq!(
        vm.call_instance(sa, "get", "(I)Ljava/lang/Object;", &[sa, 8])
            .unwrap(),
        Outcome::ReturnObject(0)
    );
}

fn load_exec() -> Vm {
    let path = "../../../android-2.0-aosp/dalvik/libcore/support/src/test/java/tests/resources/cts_dalvikExecTest_classes.dex";
    let data = std::fs::read(path).expect("cts_dalvikExecTest_classes.dex from the AOSP tree");
    let dex = DexFile::parse(&data).expect("parse cts_dalvikExecTest_classes.dex");
    Vm::new(dex)
}

fn run_resource_dumper(with_arg: bool) -> String {
    let mut vm = load_exec();
    // The JAR entry created by DalvikExecTest.test_execCreatedJar.
    vm.add_resource(
        "dalvikExecTest/myResource",
        b"This Resource contains some text.".to_vec(),
    );
    let args = vm
        .alloc_array("[Ljava/lang/String;", if with_arg { 1 } else { 0 })
        .unwrap();
    if with_arg {
        let name = vm.alloc_string("myResource");
        vm.array_set_at(args, 0, name as u64).unwrap();
    }
    let outcome = vm
        .call_static("LdalvikExecTest/ResourceDumper;", "main", &[args])
        .expect("ResourceDumper.main runs");
    assert_eq!(outcome, Outcome::ReturnVoid);
    vm.output().to_string()
}

#[test]
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
fn executes_resource_dumper_with_argument() {
    let out = run_resource_dumper(true);
    assert_eq!(
        out,
        "Android Resource Dumper started for argument 'myResource'.\n\
         Resource obtained and being dumped:\n\
         This Resource contains some text.\n"
    );
}

#[test]
#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
fn executes_resource_dumper_standard_resource() {
    let out = run_resource_dumper(false);
    assert_eq!(
        out,
        "Android Resource Dumper started standard for standard 'myResource'.\n\
         Resource obtained and being dumped:\n\
         This Resource contains some text.\n"
    );
}
