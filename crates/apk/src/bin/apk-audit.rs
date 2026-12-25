//! apk-audit: lists the framework/libcore references of one or more
//! APKs that the ASTEROID VM cannot resolve.
//!
//! For every method reference in `classes.dex` whose class is not
//! defined by the APK itself, the tool walks the VM's registered
//! superclass chain (as runtime resolution does) and reports what is
//! missing: whole classes first, then individual methods. Output is
//! TSV sorted by the number of APKs and call sites that need it, so
//! the next compatibility work can be chosen by measured impact.
//!
//! Usage: apk-audit [--summary] [--methods] APK...
//! `--methods` lists the referenced methods of each absent class.

use asteroid_apk::Apk;
use asteroid_vm::Vm;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

struct Api {
    supers: HashMap<String, Option<String>>,
    methods: HashMap<String, HashSet<(String, String)>>,
}

impl Api {
    fn load() -> Api {
        let vm = Vm::empty();
        let mut supers = HashMap::new();
        let mut methods = HashMap::new();
        for (class, superclass, ms) in vm.registered_api() {
            methods.insert(class.clone(), ms.into_iter().collect::<HashSet<_>>());
            supers.insert(class, superclass);
        }
        Api { supers, methods }
    }

    fn has_class(&self, c: &str) -> bool {
        self.supers.contains_key(c)
    }

    /// Resolves through registered superclasses. Interface methods
    /// are dispatched on the receiver at runtime, so a reference on a
    /// registered interface with any same-named method counts.
    fn resolves(&self, class: &str, name: &str, sig: &str) -> bool {
        let mut cur = Some(class.to_string());
        let mut guard = 0;
        while let Some(c) = cur {
            if let Some(ms) = self.methods.get(&c) {
                if ms.contains(&(name.to_string(), sig.to_string())) {
                    return true;
                }
            }
            cur = self.supers.get(&c).cloned().flatten();
            guard += 1;
            if guard > 64 {
                break;
            }
        }
        // Every object answers java.lang.Object's methods.
        self.methods
            .get("Ljava/lang/Object;")
            .is_some_and(|ms| ms.contains(&(name.to_string(), sig.to_string())))
    }
}

fn signature(dex: &asteroid_dex::DexFile, proto_index: usize) -> String {
    let p = &dex.protos[proto_index];
    format!("({}){}", p.parameters.concat(), p.return_type)
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let summary = args.iter().any(|a| a == "--summary");
    let detail = args.iter().any(|a| a == "--methods");
    args.retain(|a| a != "--summary" && a != "--methods");
    if args.is_empty() {
        eprintln!("Uso: apk-audit [--summary] [--methods] APK...");
        std::process::exit(2);
    }
    let api = Api::load();
    // key -> (apps, call-site count)
    let mut missing_classes: BTreeMap<String, (BTreeSet<String>, usize)> = BTreeMap::new();
    let mut missing_methods: BTreeMap<String, (BTreeSet<String>, usize)> = BTreeMap::new();
    let mut class_methods: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut per_app: Vec<(String, usize, usize, usize)> = Vec::new();
    for path in &args {
        let app = std::path::Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        let apk = match Apk::open_path(std::path::Path::new(path)) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("{app}: no se pudo abrir: {e:?}");
                continue;
            }
        };
        let own: HashSet<&str> = apk.dex.classes.iter().map(|c| c.class_descriptor.as_str()).collect();
        let (mut total, mut miss_c, mut miss_m) = (0usize, 0usize, 0usize);
        // invoke-interface dispatches on the receiver's class at run
        // time, so a known interface counts as resolved.
        let mut interface_refs: HashSet<usize> = HashSet::new();
        for c in &apk.dex.classes {
            let Some(data) = &c.class_data else { continue };
            for m in data.direct_methods.iter().chain(&data.virtual_methods) {
                let Some(code) = &m.code else { continue };
                let Ok(entries) = asteroid_dex::opcode::disassemble(&code.insns) else { continue };
                for e in entries {
                    if let asteroid_dex::opcode::DisasmEntry::Instruction { decoded, .. } = e {
                        if decoded.opcode == 0x72 || decoded.opcode == 0x78 {
                            interface_refs.insert(decoded.v_b as usize);
                        }
                    }
                }
            }
        }
        let mut seen = HashSet::new();
        for (idx, m) in apk.dex.methods.iter().enumerate() {
            let class = m.class_type.as_str();
            if class.starts_with('[') || own.contains(class) {
                continue;
            }
            let sig = signature(&apk.dex, m.proto_index);
            if !seen.insert((class.to_string(), m.name.clone(), sig.clone())) {
                continue;
            }
            total += 1;
            if interface_refs.contains(&idx) {
                // Resolved on the receiver; checked only at run time.
                continue;
            }
            if !api.has_class(class) {
                miss_c += 1;
                let e = missing_classes.entry(class.to_string()).or_default();
                e.0.insert(app.clone());
                e.1 += 1;
                class_methods.entry(class.to_string()).or_default().insert(format!("{}{sig}", m.name));
            } else if !api.resolves(class, &m.name, &sig) {
                miss_m += 1;
                let e = missing_methods.entry(format!("{class}\t{}\t{sig}", m.name)).or_default();
                e.0.insert(app.clone());
                e.1 += 1;
            }
        }
        per_app.push((app, total, miss_c, miss_m));
    }
    println!("# app\treferencias externas\tsin clase\tsin método\tresueltas %");
    for (app, total, c, m) in &per_app {
        let ok = total - c - m;
        let pct = if *total == 0 { 100.0 } else { ok as f64 * 100.0 / *total as f64 };
        println!("{app}\t{total}\t{c}\t{m}\t{pct:.1}");
    }
    if summary {
        return;
    }
    let sort = |map: BTreeMap<String, (BTreeSet<String>, usize)>| {
        let mut v: Vec<_> = map.into_iter().collect();
        v.sort_by(|a, b| b.1 .0.len().cmp(&a.1 .0.len()).then(b.1 .1.cmp(&a.1 .1)).then(a.0.cmp(&b.0)));
        v
    };
    println!("\n# clase ausente\tapps\tmétodos referenciados\tlista de apps");
    for (k, (apps, n)) in sort(missing_classes) {
        println!("{k}\t{}\t{n}\t{}", apps.len(), apps.into_iter().collect::<Vec<_>>().join(","));
        if detail {
            for m in class_methods.get(&k).into_iter().flatten() {
                println!("\t{m}");
            }
        }
    }
    println!("\n# clase\tmétodo\tfirma\tapps\tlista de apps");
    for (k, (apps, _)) in sort(missing_methods) {
        println!("{k}\t{}\t{}", apps.len(), apps.into_iter().collect::<Vec<_>>().join(","));
    }
}
