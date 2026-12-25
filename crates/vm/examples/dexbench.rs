//! Ejecuta el `main` de un DEX, para medir el intérprete:
//! `dexbench classes.dex Lbench/Main;`

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(path), Some(class)) = (args.next(), args.next()) else {
        eprintln!("uso: dexbench fichero.dex Lpaquete/Clase;");
        std::process::exit(2);
    };
    let run = move || {
        let bytes: asteroid_dex::DexBytes = std::sync::Arc::new(std::fs::read(&path).expect("leer DEX"));
        let mut vm = asteroid_vm::Vm::new(asteroid_dex::DexFile::open(bytes).expect("DEX"));
        let argv = vm.alloc_array("[Ljava/lang/String;", 0).expect("argumentos");
        let result = vm.call_static(&class, "main", &[argv]);
        print!("{}", vm.output());
        if let Err(e) = result {
            eprintln!("{}", vm.describe_error(&e));
            std::process::exit(1);
        }
    };
    std::thread::Builder::new().stack_size(512 << 20).spawn(run).unwrap().join().unwrap();
}
