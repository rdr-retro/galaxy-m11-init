use asteroid_vm::{Outcome, Vm};

const BIG_DEX: &str = "../../../android-2.0-aosp/cts/tools/dex-tools/dex/classes.dex";

fn load() -> Vm {
    let data = std::fs::read(BIG_DEX).expect("real classes.dex from the AOSP tree");
    let dex = asteroid_dex::DexFile::parse(&data).expect("parse classes.dex");
    Vm::new(dex)
}

fn call_str(vm: &mut Vm, recv: u32, name: &str, sig: &str, args: &[u32]) -> String {
    match vm.call_instance(recv, name, sig, args).unwrap() {
        Outcome::ReturnObject(h) => vm.string_value(h).unwrap().to_string(),
        other => panic!("String.{name}{sig} must return String, got {other:?}"),
    }
}

fn indent(vm: &mut Vm, s: &str, n: i32) -> String {
    let h = vm.alloc_string(s);
    call_str(vm, h, "indent", "(I)Ljava/lang/String;", &[h, n as u32])
}

fn strip_indent(vm: &mut Vm, s: &str) -> String {
    let h = vm.alloc_string(s);
    call_str(vm, h, "stripIndent", "()Ljava/lang/String;", &[h])
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_indent_positive_and_negative() {
    let mut vm = load();
    // JDK 17: indent adds a trailing newline and normalizes terminators.
    assert_eq!(indent(&mut vm, "a\nb", 2), "  a\n  b\n");
    assert_eq!(indent(&mut vm, "a\n\nb", 2), "  a\n  \n  b\n");
    assert_eq!(indent(&mut vm, "a\n", 2), "  a\n");
    assert_eq!(indent(&mut vm, "\na", 2), "  \n  a\n");
    assert_eq!(indent(&mut vm, "\n", 2), "  \n");
    assert_eq!(indent(&mut vm, "\n\n", 2), "  \n  \n");
    assert_eq!(indent(&mut vm, "", 2), "");
    assert_eq!(indent(&mut vm, "a\r\nb", 2), "  a\n  b\n");
    assert_eq!(indent(&mut vm, "a\rb", 2), "  a\n  b\n");
    // Tabs are preserved; spaces are prepended.
    assert_eq!(indent(&mut vm, "\ta\n\tb", 2), "  \ta\n  \tb\n");
    // Negative n removes up to -n whitespace characters (tabs count as one).
    assert_eq!(indent(&mut vm, "  a\n    b", -2), "a\n  b\n");
    assert_eq!(indent(&mut vm, "\ta", -1), "a\n");
    assert_eq!(indent(&mut vm, " \ta", -2), "a\n");
    assert_eq!(indent(&mut vm, " \ta", -3), "a\n");
    assert_eq!(indent(&mut vm, " a", -5), "a\n");
    // n == 0 only normalizes/terminates.
    assert_eq!(indent(&mut vm, "  a\n b", 0), "  a\n b\n");
    assert_eq!(indent(&mut vm, "a\n", 0), "a\n");
    assert_eq!(indent(&mut vm, "", 0), "");
}

#[ignore = "requires the real AOSP tree at ../../../android-2.0-aosp/... (not in repo); see HITO 1 / PORTING.md"]
#[test]
fn string_strip_indent() {
    let mut vm = load();
    assert_eq!(strip_indent(&mut vm, "  a\n b\n   c"), " a\nb\n  c");
    assert_eq!(strip_indent(&mut vm, "a\n\nb"), "a\n\nb");
    assert_eq!(strip_indent(&mut vm, "\ta\n\tb"), "a\nb");
    assert_eq!(strip_indent(&mut vm, "  \ta\n b"), " \ta\nb");
    // Trailing whitespace on every line goes.
    assert_eq!(strip_indent(&mut vm, "  a  \n  b  "), "a\nb");
    assert_eq!(strip_indent(&mut vm, "a  \nb"), "a\nb");
    // Blank whitespace-only lines collapse.
    assert_eq!(strip_indent(&mut vm, "  a\n  \n  b"), "a\n\nb");
    assert_eq!(strip_indent(&mut vm, "   \n  a"), "\na");
    assert_eq!(strip_indent(&mut vm, "   \n  "), "\n");
    assert_eq!(strip_indent(&mut vm, "  a\n\t\n  b"), "a\n\nb");
    // Terminators normalize to '\n'.
    assert_eq!(strip_indent(&mut vm, "  a\r\n  b"), "a\nb");
    assert_eq!(strip_indent(&mut vm, "  a\r  b"), "a\nb");
    // No common indentation: only trailing whitespace is removed.
    assert_eq!(strip_indent(&mut vm, "a\n b  \n  c"), "a\n b\n  c");
    assert_eq!(strip_indent(&mut vm, "    a"), "a");
    assert_eq!(strip_indent(&mut vm, ""), "");
}
