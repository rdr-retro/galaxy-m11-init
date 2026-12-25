//! `java.util.stream`, `java.util.function`, `Comparator` y `Optional*` para
//! las apps modernas. Una tubería guarda su origen y sus pasos, y no se
//! recorre hasta la operación final, elemento a elemento, como en Java.
use super::*;

type Res<T> = Result<T, VmError>;
type Reply = Option<Res<Outcome>>;
const OBJ: &str = "Ljava/lang/Object;";
const COLLECTOR: &str = "Ljava/util/stream/Collector;";
const COMPARATOR: &str = "Ljava/util/Comparator;";
const PIPES: &str = "Ljava/util/stream/";

/// Lo que lleva un elemento: R = objeto; I, J, D = número (guardado en su caja).
type Kind = u8;

fn stream_class(k: Kind) -> &'static str {
    match k { b'I' => "Ljava/util/stream/IntStream;", b'J' => "Ljava/util/stream/LongStream;", b'D' => "Ljava/util/stream/DoubleStream;", _ => "Ljava/util/stream/Stream;" }
}
fn stream_kind(class: &str) -> Option<Kind> {
    [b'R', b'I', b'J', b'D'].into_iter().find(|k| stream_class(*k) == class)
}
fn desc(k: Kind) -> &'static str { match k { b'I' => "I", b'J' => "J", b'D' => "D", b'Z' => "Z", b'V' => "V", _ => OBJ } }
fn optional_class(k: Kind) -> &'static str {
    match k { b'I' => "Ljava/util/OptionalInt;", b'J' => "Ljava/util/OptionalLong;", _ => "Ljava/util/OptionalDouble;" }
}
fn missing(msg: &str) -> VmError { VmError::Throw("Ljava/util/NoSuchElementException;".into(), msg.into()) }

/// Un paso intermedio; `f` es su función y `n` su número.
#[derive(Clone, Copy)]
struct Step { op: u8, f: u32, n: i64, from: Kind, to: Kind }
const FILTER: u8 = 1; const MAP: u8 = 2; const FLAT: u8 = 3; const PEEK: u8 = 4; const LIMIT: u8 = 5;
const SKIP: u8 = 6; const DISTINCT: u8 = 7; const TAKE: u8 = 8; const DROP: u8 = 9; const SORT: u8 = 10; const CAST: u8 = 11;

#[derive(Default)]
struct State { count: i64, seen: Vec<u32>, open: bool }

impl Vm {
    fn put(&mut self, o: u32, key: &str, v: u32) {
        let c = self.object_class(o).unwrap_or(OBJ).to_string();
        self.set_obj_field(o, &c, &format!("a2:{key}"), OBJ, v);
    }
    fn take(&self, o: u32, key: &str) -> u32 {
        self.object_class(o).map_or(0, |c| self.obj_field(o, c, &format!("a2:{key}"), OBJ))
    }
    fn put_num(&mut self, o: u32, key: &str, v: i32) {
        let c = self.object_class(o).unwrap_or(OBJ).to_string();
        self.set_obj_field(o, &c, &format!("a2:{key}"), "I", v as u32);
    }
    fn take_num(&self, o: u32, key: &str) -> i32 {
        self.object_class(o).map_or(0, |c| self.obj_field(o, c, &format!("a2:{key}"), "I") as i32)
    }
    fn number(&self, h: u32) -> (i64, f64) {
        match self.cell_of(h) {
            CursorCell::Int(v) => (v, v as f64),
            CursorCell::Real(v) => (v as i64, v),
            _ => match self.object(h).map(|o| &o.kind) { Some(ObjectKind::BoxedChar(c)) => (*c as i64, *c as f64), _ => (0, 0.0) },
        }
    }
    fn words(&self, k: Kind, h: u32, out: &mut Vec<u32>) {
        let (i, d) = self.number(h);
        match k {
            b'I' => out.push(i as u32),
            b'J' => out.extend([i as u32, (i >> 32) as u32]),
            b'D' => { let b = d.to_bits(); out.extend([b as u32, (b >> 32) as u32]); }
            _ => out.push(h),
        }
    }
    fn boxed(&mut self, k: Kind, r: Outcome) -> u32 {
        let h = match (k, r) {
            (b'I', Outcome::ReturnInt(v)) => self.box_for_type(v as u32, "I"),
            (b'J' | b'D', Outcome::ReturnWide(v)) => self.box_wide(k, v),
            (_, Outcome::ReturnObject(h)) => h,
            _ => 0,
        };
        self.extra_gc_roots.push(h);
        h
    }
    fn unboxed(&self, k: Kind, h: u32) -> Outcome {
        let (i, d) = self.number(h);
        match k { b'I' => Outcome::ReturnInt(i as i32), b'J' => Outcome::ReturnWide(i), b'D' => Outcome::ReturnWide(d.to_bits() as i64), _ => Outcome::ReturnObject(h) }
    }

    /// Llama a un objeto función con elementos en sus cajas; devuelve en caja
    /// (`Z`: 0 o 1).
    fn apply(&mut self, f: u32, name: &str, args: &[(Kind, u32)], ret: Kind) -> Res<u32> {
        if f == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let sig = format!("({}){}", args.iter().map(|a| desc(a.0)).collect::<String>(), desc(ret));
        let mut words = vec![f];
        for (k, h) in args { self.words(*k, *h, &mut words); }
        let r = match self.function17_call(&words, &sig, name) { Some(r) => r?, None => self.call_instance(f, name, &sig, &words)? };
        Ok(match (ret, r) { (b'Z', Outcome::ReturnInt(v)) => (v != 0) as u32, (b'Z' | b'V', _) => 0, (k, r) => self.boxed(k, r) })
    }
    fn mapped(&mut self, f: u32, x: (Kind, u32), to: Kind) -> Res<u32> {
        self.apply(f, match to { b'I' => "applyAsInt", b'J' => "applyAsLong", b'D' => "applyAsDouble", _ => "apply" }, &[x], to)
    }

    fn new_stream(&mut self, k: Kind, items: &[u32]) -> Res<u32> {
        let s = self.alloc_object(stream_class(k))?;
        self.extra_gc_roots.push(s);
        let arr = self.alloc_array("[Ljava/lang/Object;", items.len())?;
        self.put(s, "src", arr);
        for (i, h) in items.iter().enumerate() { self.array_set(arr, i as i32, *h as u64, 0)?; }
        Ok(s)
    }
    fn chained(&mut self, up: u32, op: u8, f: u32, n: i64, to: Kind) -> Res<u32> {
        let s = self.alloc_object(stream_class(to))?;
        self.put(s, "up", up);
        self.put(s, "f", f);
        self.put_num(s, "op", op as i32);
        self.put_wide(s, stream_class(to), "a2:n", n);
        Ok(s)
    }

    /// Recorre la tubería; `sink` devuelve false para parar.
    fn drain(&mut self, s: u32, sink: &mut dyn FnMut(&mut Vm, u32) -> Res<bool>) -> Res<()> {
        let mut steps = Vec::new();
        let mut src = s;
        while self.take_num(src, "op") != 0 {
            let up = self.take(src, "up");
            let kind = |vm: &Vm, h: u32| vm.object_class(h).and_then(stream_kind).unwrap_or(b'R');
            let class = self.object_class(src).unwrap_or("").to_string();
            steps.push(Step { op: self.take_num(src, "op") as u8, f: self.take(src, "f"), n: self.take_wide(src, &class, "a2:n"), from: kind(self, up), to: kind(self, src) });
            src = up;
        }
        steps.reverse();
        let mut ready: Option<Vec<u32>> = None;
        let mut rest = &steps[..];
        while let Some(k) = rest.iter().position(|s| s.op == SORT) {
            let mut all = Vec::new();
            self.pump(src, ready.take(), &rest[..k], &mut |_, x| { all.push(x); Ok(true) })?;
            ready = Some(self.sorted_by(all, rest[k].f)?);
            rest = &rest[k + 1..];
        }
        self.pump(src, ready, rest, sink)
    }

    fn pump(&mut self, src: u32, ready: Option<Vec<u32>>, steps: &[Step], sink: &mut dyn FnMut(&mut Vm, u32) -> Res<bool>) -> Res<()> {
        let mut st: Vec<State> = steps.iter().map(|_| State::default()).collect();
        // limit(0) no pide ningún elemento.
        if steps.iter().any(|s| s.op == LIMIT && s.n == 0) { return Ok(()); }
        if let Some(items) = ready {
            for x in items { if !self.push(steps, &mut st, x, sink)? { break; } }
            return Ok(());
        }
        let gen = self.take(src, "gen");
        if gen != 0 {
            let k = self.object_class(src).and_then(stream_kind).unwrap_or(b'R');
            let (mut x, more, supplier) = (self.take(src, "seed"), self.take(src, "more"), self.take_num(src, "supplier") != 0);
            let get = match k { b'I' => "getAsInt", b'J' => "getAsLong", b'D' => "getAsDouble", _ => "get" };
            loop {
                if supplier { x = self.apply(gen, get, &[], k)?; }
                if more != 0 && self.apply(more, "test", &[(k, x)], b'Z')? == 0 { return Ok(()); }
                if !self.push(steps, &mut st, x, sink)? { return Ok(()); }
                if !supplier { x = self.mapped(gen, (k, x), k)?; }
            }
        }
        let arr = self.take(src, "src");
        for i in 0..self.array_len(arr).unwrap_or(0) {
            let x = self.array_get_at(arr, i).unwrap_or(0) as u32;
            if !self.push(steps, &mut st, x, sink)? { break; }
        }
        Ok(())
    }

    fn push(&mut self, steps: &[Step], st: &mut [State], x: u32, sink: &mut dyn FnMut(&mut Vm, u32) -> Res<bool>) -> Res<bool> {
        let Some((s, rest)) = steps.split_first() else { return sink(self, x) };
        let (own, st) = st.split_first_mut().expect("un estado por paso");
        let item = [(s.from, x)];
        let y = match s.op {
            FILTER => { if self.apply(s.f, "test", &item, b'Z')? == 0 { return Ok(true); } x }
            TAKE => { if self.apply(s.f, "test", &item, b'Z')? == 0 { return Ok(false); } x }
            DROP => {
                if !own.open && self.apply(s.f, "test", &item, b'Z')? != 0 { return Ok(true); }
                own.open = true;
                x
            }
            PEEK => { self.apply(s.f, "accept", &item, b'V')?; x }
            MAP => self.mapped(s.f, item[0], s.to)?,
            CAST => {
                let (i, d) = self.number(x);
                self.boxed(s.to, if s.to == b'D' { Outcome::ReturnWide(d.to_bits() as i64) } else { Outcome::ReturnWide(i) })
            }
            FLAT => {
                let inner = self.apply(s.f, "apply", &item, b'R')?;
                let mut go = true;
                if inner != 0 { self.drain(inner, &mut |vm, y| { go = vm.push(rest, st, y, sink)?; Ok(go) })?; }
                return Ok(go);
            }
            SKIP => { own.count += 1; if own.count <= s.n { return Ok(true); } x }
            LIMIT => { own.count += 1; return Ok(self.push(rest, st, x, sink)? && own.count < s.n); }
            _ => {
                for k in 0..own.seen.len() { if self.key_equals_mut(own.seen[k], x, 0) { return Ok(true); } }
                own.seen.push(x);
                x
            }
        };
        self.push(rest, st, y, sink)
    }

    fn drained(&mut self, s: u32) -> Res<Vec<u32>> {
        let mut out = Vec::new();
        self.drain(s, &mut |_, x| { out.push(x); Ok(true) })?;
        Ok(out)
    }

    /// Orden estable; `cmp` 0 = orden natural.
    fn sorted_by(&mut self, items: Vec<u32>, cmp: u32) -> Res<Vec<u32>> {
        if items.len() < 2 { return Ok(items); }
        let mut right = items;
        let mut left = right.drain(..right.len() / 2).collect::<Vec<_>>();
        left = self.sorted_by(left, cmp)?;
        right = self.sorted_by(right, cmp)?;
        let mut out = Vec::with_capacity(left.len() + right.len());
        let (mut i, mut j) = (0, 0);
        while i < left.len() && j < right.len() {
            if self.compared(cmp, right[j], left[i])? < 0 { out.push(right[j]); j += 1; } else { out.push(left[i]); i += 1; }
        }
        out.extend(&left[i..]);
        out.extend(&right[j..]);
        Ok(out)
    }

    fn natural(&mut self, a: u32, b: u32) -> Res<i32> {
        if a == 0 || b == 0 { return Err(VmError::NullPointer { pc: 0 }); }
        let o = match (self.cell_of(a), self.cell_of(b)) {
            (CursorCell::Int(x), CursorCell::Int(y)) => x.cmp(&y),
            (CursorCell::Real(x), CursorCell::Real(y)) => x.total_cmp(&y),
            (CursorCell::Text(x), CursorCell::Text(y)) => x.encode_utf16().cmp(y.encode_utf16()),
            _ => return Ok(match self.call_instance(a, "compareTo", "(Ljava/lang/Object;)I", &[a, b])? { Outcome::ReturnInt(v) => v, _ => 0 }),
        };
        Ok(o as i32)
    }

    /// Comparator.compare; los que se fabrican aquí se evalúan sin salir.
    fn compared(&mut self, c: u32, a: u32, b: u32) -> Res<i32> {
        if c == 0 { return self.natural(a, b); }
        let (f, g) = (self.take(c, "f"), self.take(c, "g"));
        match if self.object_class(c) == Some(COMPARATOR) { self.take_num(c, "op") } else { 0 } {
            1 => {
                let k = self.take_num(c, "kind") as Kind;
                let (x, y) = (self.mapped(f, (b'R', a), k)?, self.mapped(f, (b'R', b), k)?);
                self.compared(g, x, y)
            }
            2 => self.natural(a, b),
            3 => self.compared(f, b, a),
            4 => match self.compared(f, a, b)? { 0 => self.compared(g, a, b), v => Ok(v) },
            5 => {
                let first = if self.take_num(c, "kind") != 0 { -1 } else { 1 };
                match (a, b) {
                    (0, 0) => Ok(0), (0, _) => Ok(first), (_, 0) => Ok(-first),
                    _ if f == 0 => Ok(0),
                    _ => self.compared(f, a, b),
                }
            }
            _ => Ok(match self.call_instance(c, "compare", "(Ljava/lang/Object;Ljava/lang/Object;)I", &[c, a, b])? { Outcome::ReturnInt(v) => v, _ => 0 }),
        }
    }

    fn made(&mut self, class: &str, op: i32, f: u32, g: u32, kind: i32) -> Res<Outcome> {
        let o = self.alloc_object(class)?;
        self.put(o, "f", f);
        self.put(o, "g", g);
        self.put_num(o, "op", op);
        self.put_num(o, "kind", kind);
        Ok(Outcome::ReturnObject(o))
    }

    fn comparator17_call(&mut self, a: &[u32], sig: &str, name: &str) -> Reply {
        let at = |i: usize| a.get(i).copied().unwrap_or(0);
        let kind = match name.rsplit("omparing").next() { Some("Int") => b'I', Some("Long") => b'J', Some("Double") => b'D', _ => b'R' } as i32;
        Some(match name {
            "compare" if self.take_num(at(0), "op") != 0 => self.compared(at(0), at(1), at(2)).map(Outcome::ReturnInt),
            "comparing" | "comparingInt" | "comparingLong" | "comparingDouble" => self.made(COMPARATOR, 1, at(0), at(1), kind),
            "naturalOrder" => self.made(COMPARATOR, 2, 0, 0, 0),
            "reverseOrder" => self.made(COMPARATOR, 2, 0, 0, 0).and_then(|n| match n { Outcome::ReturnObject(n) => self.made(COMPARATOR, 3, n, 0, 0), o => Ok(o) }),
            "reversed" => self.made(COMPARATOR, 3, at(0), 0, 0),
            "nullsFirst" | "nullsLast" => self.made(COMPARATOR, 5, at(0), 0, (name == "nullsFirst") as i32),
            "thenComparing" if sig.starts_with("(Ljava/util/Comparator;)") => self.made(COMPARATOR, 4, at(0), at(1), 0),
            "thenComparing" | "thenComparingInt" | "thenComparingLong" | "thenComparingDouble" => {
                self.made(COMPARATOR, 1, at(1), at(2), kind).and_then(|n| match n { Outcome::ReturnObject(n) => {
                    self.extra_gc_roots.push(n);
                    self.made(COMPARATOR, 4, at(0), n, 0)
                } o => Ok(o) })
            }
            _ => return None,
        })
    }

    /// Métodos con cuerpo de `java.util.function`, y las funciones que crean.
    fn function17_call(&mut self, a: &[u32], sig: &str, name: &str) -> Reply {
        let recv = *a.first()?;
        let class = self.object_class(recv)?.to_string();
        if !class.starts_with("Ljava/util/function/") { return None; }
        let (f, g) = (self.take(recv, "f"), self.take(recv, "g"));
        // Los mismos argumentos, para otra función.
        let with = |f: u32| { let mut v = a.to_vec(); v[0] = f; v };
        let truth = |vm: &mut Vm, f: u32| -> Res<bool> {
            let w = with(f);
            Ok(matches!(match vm.function17_call(&w, sig, "test") { Some(r) => r?, None => vm.call_instance(f, "test", sig, &w)? }, Outcome::ReturnInt(v) if v != 0))
        };
        let run = |vm: &mut Vm, f: u32, w: Vec<u32>, sig: &str| match vm.function17_call(&w, sig, name) { Some(r) => r, None => vm.call_instance(f, name, sig, &w) };
        let one = "(Ljava/lang/Object;)Ljava/lang/Object;";
        Some(match self.take_num(recv, "op") {
            1 => Ok(Outcome::ReturnObject(a.get(1).copied().unwrap_or(0))),
            2 => truth(self, f).map(|v| Outcome::ReturnInt(!v as i32)),
            3 => truth(self, f).and_then(|v| Ok(Outcome::ReturnInt((v && truth(self, g)?) as i32))),
            4 => truth(self, f).and_then(|v| Ok(Outcome::ReturnInt((v || truth(self, g)?) as i32))),
            5 => Ok(Outcome::ReturnInt(self.key_equals_mut(f, a.get(1).copied().unwrap_or(0), 0) as i32)),
            // f y luego g con su resultado.
            6 => run(self, f, with(f), sig).and_then(|r| {
                let mid = self.boxed(b'R', r);
                run(self, g, vec![g, mid], one)
            }),
            7 => run(self, f, with(f), sig).and_then(|_| run(self, g, with(g), sig)),
            _ => return None,
        })
    }

    fn function17_make(&mut self, declaring: &str, a: &[u32], name: &str) -> Reply {
        let at = |i: usize| a.get(i).copied().unwrap_or(0);
        let (op, f, g) = match name {
            "identity" => (1, 0, 0),
            "negate" | "not" => (2, at(0), 0),
            "and" => (3, at(0), at(1)),
            "or" => (4, at(0), at(1)),
            "isEqual" => (5, at(0), 0),
            "andThen" if declaring.ends_with("Consumer;") => (7, at(0), at(1)),
            "andThen" => (6, at(0), at(1)),
            "compose" => (6, at(1), at(0)),
            _ => return None,
        };
        Some(self.made(declaring, op, f, g, 0))
    }

    fn some(&mut self, k: Kind, x: Option<u32>) -> Res<Outcome> {
        if k == b'R' {
            return match x {
                Some(0) => Err(VmError::NullPointer { pc: 0 }),
                x => self.call_static_sig("Ljava/util/Optional;", "ofNullable", "(Ljava/lang/Object;)Ljava/util/Optional;", &[x.unwrap_or(0)]),
            };
        }
        let o = self.alloc_object(optional_class(k))?;
        self.put(o, "v", x.unwrap_or(0));
        Ok(Outcome::ReturnObject(o))
    }

    fn optional17_call(&mut self, declaring: &str, a: &[u32], sig: &str, name: &str) -> Reply {
        let k = match declaring { "Ljava/util/OptionalInt;" => b'I', "Ljava/util/OptionalLong;" => b'J', "Ljava/util/OptionalDouble;" => b'D', _ => b'R' };
        let at = |i: usize| a.get(i).copied().unwrap_or(0);
        if k != b'R' && matches!(name, "of" | "empty") {
            let x = (name == "of").then(|| self.boxed(k, if k == b'I' { Outcome::ReturnInt(at(0) as i32) } else { Outcome::ReturnWide(at(0) as i64 | (at(1) as i64) << 32) }));
            return Some(self.some(k, x));
        }
        let recv = at(0);
        let v = if k == b'R' { self.obj_field(recv, declaring, "value", OBJ) } else { self.take(recv, "v") };
        let get = match k { b'I' => "getAsInt", b'J' => "getAsLong", b'D' => "getAsDouble", _ => "get" };
        Some(match name {
            "isPresent" => Ok(Outcome::ReturnInt((v != 0) as i32)),
            "isEmpty" => Ok(Outcome::ReturnInt((v == 0) as i32)),
            "get" | "getAsInt" | "getAsLong" | "getAsDouble" | "orElseThrow" if v != 0 => Ok(self.unboxed(k, v)),
            "orElseThrow" if !sig.starts_with("()") => self.apply(at(1), "get", &[], b'R').and_then(|e| Err(VmError::UncaughtException(e))),
            "get" | "getAsInt" | "getAsLong" | "getAsDouble" | "orElseThrow" => Err(missing("No value present")),
            "orElse" | "orElseGet" if v != 0 => Ok(self.unboxed(k, v)),
            "orElse" if k == b'I' => Ok(Outcome::ReturnInt(at(1) as i32)),
            "orElse" if k != b'R' => Ok(Outcome::ReturnWide(at(1) as i64 | (at(2) as i64) << 32)),
            "orElse" => Ok(Outcome::ReturnObject(at(1))),
            "orElseGet" => self.apply(at(1), get, &[], k).map(|h| self.unboxed(k, h)),
            "ifPresent" | "ifPresentOrElse" if v != 0 => self.apply(at(1), "accept", &[(k, v)], b'V').map(|_| Outcome::ReturnVoid),
            "ifPresent" => Ok(Outcome::ReturnVoid),
            "ifPresentOrElse" => self.call_instance(at(2), "run", "()V", &[at(2)]).map(|_| Outcome::ReturnVoid),
            "filter" if v != 0 => self.apply(at(1), "test", &[(k, v)], b'Z').and_then(|ok| if ok != 0 { Ok(Outcome::ReturnObject(recv)) } else { self.some(k, None) }),
            "map" if v != 0 => self.apply(at(1), "apply", &[(k, v)], b'R').and_then(|x| self.some(k, (x != 0).then_some(x))),
            "flatMap" if v != 0 => self.apply(at(1), "apply", &[(k, v)], b'R').map(Outcome::ReturnObject),
            "or" if v == 0 => self.apply(at(1), "get", &[], b'R').map(Outcome::ReturnObject),
            "filter" | "map" | "flatMap" | "or" => Ok(Outcome::ReturnObject(recv)),
            _ => return None,
        })
    }

    fn gathered(&mut self, c: u32, items: &[u32]) -> Res<u32> {
        let kind = if self.object_class(c) == Some(COLLECTOR) { self.take(c, "name") } else { 0 };
        let name = self.string_value(kind).unwrap_or("").to_string();
        let p: [u32; 4] = std::array::from_fn(|i| self.take(c, &format!("p{i}")));
        let obj = |r: Outcome| match r { Outcome::ReturnObject(h) => h, _ => 0 };
        let new = |vm: &mut Vm, class: &str| -> Res<u32> {
            let h = vm.alloc_object(class)?;
            vm.extra_gc_roots.push(h);
            vm.call_instance(h, "<init>", "()V", &[h])?;
            Ok(h)
        };
        let fill = |vm: &mut Vm, into: u32, items: &[u32]| -> Res<u32> {
            for x in items { vm.call_instance(into, "add", "(Ljava/lang/Object;)Z", &[into, *x])?; }
            Ok(into)
        };
        const PUT: &str = "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;";
        let number = name.strip_prefix("summing").or(name.strip_prefix("averaging"));
        Ok(match name.as_str() {
            "toList" | "toUnmodifiableList" => self.new_list(items)?,
            "toSet" | "toUnmodifiableSet" => { let s = new(self, "Ljava/util/HashSet;")?; fill(self, s, items)? }
            "toCollection" => { let s = self.apply(p[0], "get", &[], b'R')?; fill(self, s, items)? }
            "joining" => {
                let mut parts = Vec::new();
                for x in items { let s = obj(self.call_instance(*x, "toString", "()Ljava/lang/String;", &[*x])?); parts.push(self.string_value(s).unwrap_or("").to_string()); }
                let mut text = |h: u32| -> Res<String> {
                    if h == 0 { return Ok(String::new()); }
                    let s = obj(self.call_instance(h, "toString", "()Ljava/lang/String;", &[h])?);
                    Ok(self.string_value(s).unwrap_or("").to_string())
                };
                let t = format!("{}{}{}", text(p[1])?, parts.join(&text(p[0])?), text(p[2])?);
                self.alloc_string(&t)
            }
            "toMap" | "toUnmodifiableMap" | "toConcurrentMap" => {
                let m = if p[3] != 0 { self.apply(p[3], "get", &[], b'R')? } else { new(self, "Ljava/util/HashMap;")? };
                for x in items {
                    let (k, mut v) = (self.apply(p[0], "apply", &[(b'R', *x)], b'R')?, self.apply(p[1], "apply", &[(b'R', *x)], b'R')?);
                    if v == 0 { return Err(VmError::NullPointer { pc: 0 }); }
                    let old = obj(self.call_instance(m, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", &[m, k])?);
                    if old != 0 {
                        if p[2] == 0 { return Err(VmError::Throw("Ljava/lang/IllegalStateException;".into(), "Duplicate key".into())); }
                        v = self.apply(p[2], "apply", &[(b'R', old), (b'R', v)], b'R')?;
                    }
                    if v == 0 { self.call_instance(m, "remove", "(Ljava/lang/Object;)Ljava/lang/Object;", &[m, k])?; }
                    else { self.call_instance(m, "put", PUT, &[m, k, v])?; }
                }
                m
            }
            "groupingBy" | "groupingByConcurrent" | "partitioningBy" => {
                let split = name == "partitioningBy";
                let mut groups: Vec<(u32, Vec<u32>)> = Vec::new();
                if split { for v in [0, 1] { let b = self.box_for_type(v, "Z"); self.extra_gc_roots.push(b); groups.push((b, Vec::new())); } }
                for x in items {
                    if split { let k = self.apply(p[0], "test", &[(b'R', *x)], b'Z')? as usize; groups[k].1.push(*x); continue; }
                    let k = self.apply(p[0], "apply", &[(b'R', *x)], b'R')?;
                    let mut hit = None;
                    for (i, g) in groups.iter().enumerate() { if self.key_equals_mut(g.0, k, 0) { hit = Some(i); break; } }
                    match hit { Some(i) => groups[i].1.push(*x), None => groups.push((k, vec![*x])) }
                }
                let m = if p[1] != 0 { self.apply(p[1], "get", &[], b'R')? } else { new(self, "Ljava/util/HashMap;")? };
                for (k, g) in groups {
                    let v = if p[2] != 0 { self.gathered(p[2], &g)? } else { self.new_list(&g)? };
                    self.call_instance(m, "put", PUT, &[m, k, v])?;
                }
                m
            }
            "counting" => self.box_wide(b'J', items.len() as i64),
            "mapping" | "filtering" | "flatMapping" => {
                let mut out = Vec::new();
                for x in items {
                    match name.as_str() {
                        "mapping" => out.push(self.apply(p[0], "apply", &[(b'R', *x)], b'R')?),
                        "filtering" => if self.apply(p[0], "test", &[(b'R', *x)], b'Z')? != 0 { out.push(*x) },
                        _ => { let s = self.apply(p[0], "apply", &[(b'R', *x)], b'R')?; if s != 0 { out.extend(self.drained(s)?) } }
                    }
                }
                self.gathered(p[1], &out)?
            }
            "collectingAndThen" => { let r = self.gathered(p[0], items)?; self.apply(p[1], "apply", &[(b'R', r)], b'R')? }
            "minBy" | "maxBy" => { let x = self.extreme(items, p[0], name == "maxBy")?; obj(self.some(b'R', x)?) }
            "reducing" => {
                let n = self.take_num(c, "n");
                let (mut acc, op) = match n { 1 => (None, p[0]), 2 => (Some(p[0]), p[1]), _ => (Some(p[0]), p[2]) };
                for x in items {
                    let x = if n == 3 { self.apply(p[1], "apply", &[(b'R', *x)], b'R')? } else { *x };
                    acc = Some(match acc { Some(v) => self.apply(op, "apply", &[(b'R', v), (b'R', x)], b'R')?, None => x });
                }
                if n == 1 { obj(self.some(b'R', acc)?) } else { acc.unwrap_or(0) }
            }
            _ if number.is_some() => {
                let k = match number { Some("Int") => b'I', Some("Long") => b'J', _ => b'D' };
                let (mut i, mut d) = (0i64, 0f64);
                for x in items { let v = self.mapped(p[0], (b'R', *x), k)?; let n = self.number(v); i = i.wrapping_add(n.0); d += n.1; }
                if name.starts_with('a') { self.box_wide(b'D', (if items.is_empty() { 0.0 } else { d / items.len() as f64 }).to_bits() as i64) }
                else if k == b'I' { self.box_for_type(i as u32, "I") } else { self.box_wide(k, if k == b'J' { i } else { d.to_bits() as i64 }) }
            }
            // Collector.of(...) o una clase de la app.
            _ => {
                let part = |vm: &mut Vm, i: usize, m: &str, t: &str| -> Res<u32> {
                    if name == "of" { return Ok(p[i]); }
                    let h = obj(vm.call_instance(c, m, &format!("()Ljava/util/function/{t};"), &[c])?);
                    vm.extra_gc_roots.push(h);
                    Ok(h)
                };
                let (make, add) = (part(self, 0, "supplier", "Supplier")?, part(self, 1, "accumulator", "BiConsumer")?);
                let end = part(self, 3, "finisher", "Function")?;
                let acc = self.apply(make, "get", &[], b'R')?;
                for x in items { self.apply(add, "accept", &[(b'R', acc), (b'R', *x)], b'V')?; }
                if end == 0 { acc } else { self.apply(end, "apply", &[(b'R', acc)], b'R')? }
            }
        })
    }

    fn extreme(&mut self, items: &[u32], cmp: u32, max: bool) -> Res<Option<u32>> {
        let mut best = None;
        for &x in items {
            best = Some(match best {
                Some(b) => { let c = self.compared(cmp, x, b)?; if max && c >= 0 || !max && c < 0 { x } else { b } }
                None => x,
            });
        }
        Ok(best)
    }

    fn collectors17_call(&mut self, a: &[u32], sig: &str, name: &str) -> Reply {
        if !sig.ends_with(")Ljava/util/stream/Collector;") { return None; }
        let n = sig[1..sig.find(')')?].matches(';').count();
        let at = |i: usize| a.get(i).copied().unwrap_or(0);
        // groupingBy(f, down): el segundo hueco es la fábrica del mapa.
        let p = match (name, n) {
            ("groupingBy" | "groupingByConcurrent" | "partitioningBy", 2) => [at(0), 0, at(1), 0],
            // Collector.of sin «finisher»: el resto es el array de rasgos.
            ("of", _) => [at(0), at(1), at(2), if sig.contains("Function;[") { at(3) } else { 0 }],
            _ => std::array::from_fn(|i| if i < n { at(i) } else { 0 }),
        };
        Some((|| {
            let c = self.alloc_object(COLLECTOR)?;
            self.extra_gc_roots.push(c);
            let label = self.alloc_string(name);
            self.put(c, "name", label);
            self.put_num(c, "n", n as i32);
            for (i, h) in p.into_iter().enumerate() { self.put(c, &format!("p{i}"), h); }
            Ok(Outcome::ReturnObject(c))
        })())
    }

    /// Streams que nacen de otra cosa: colecciones, arrays, textos, rangos.
    fn stream17_source(&mut self, declaring: &str, a: &[u32], sig: &str, name: &str) -> Reply {
        let to = stream_kind(sig.rsplit(')').next()?)?;
        let at = |i: usize| a.get(i).copied().unwrap_or(0);
        let in_pipes = declaring.starts_with(PIPES);
        let array = |vm: &mut Vm, arr: u32, from: usize, end: usize| -> Vec<u32> {
            (from..end).map(|i| {
                let v = vm.array_get_at(arr, i).unwrap_or(0);
                match to { b'I' => vm.boxed(b'I', Outcome::ReturnInt(v as i32)), b'R' => v as u32, k => vm.boxed(k, Outcome::ReturnWide(v as i64)) }
            }).collect()
        };
        let items = match name {
            "stream" if declaring == "Ljava/util/Arrays;" => {
                if at(0) == 0 { return Some(Err(VmError::NullPointer { pc: 0 })); }
                let len = self.array_len(at(0)).unwrap_or(0);
                if sig.contains("II)") { array(self, at(0), at(1) as usize, (at(2) as usize).min(len)) } else { array(self, at(0), 0, len) }
            }
            "stream" if declaring == "Ljava/util/Optional;" => Some(self.obj_field(at(0), declaring, "value", OBJ)).filter(|v| *v != 0).into_iter().collect(),
            "stream" | "parallelStream" if !in_pipes => match self.iterable_elements(at(0)) { Ok(v) => v, Err(e) => return Some(Err(e)) },
            "chars" | "codePoints" => {
                let s = match self.call_instance(at(0), "toString", "()Ljava/lang/String;", &[at(0)]) { Ok(Outcome::ReturnObject(s)) => s, Ok(_) => 0, Err(e) => return Some(Err(e)) };
                let t = self.string_value(s).unwrap_or("").to_string();
                let units: Vec<i32> = if name == "chars" { t.encode_utf16().map(i32::from).collect() } else { t.chars().map(|c| c as i32).collect() };
                units.into_iter().map(|v| self.boxed(b'I', Outcome::ReturnInt(v))).collect()
            }
            "empty" if in_pipes => Vec::new(),
            "of" if sig.starts_with("([") => { let len = self.array_len(at(0)).unwrap_or(0); array(self, at(0), 0, len) }
            "of" => vec![match to { b'R' => at(0), b'I' => self.boxed(b'I', Outcome::ReturnInt(at(0) as i32)), k => self.boxed(k, Outcome::ReturnWide(at(0) as i64 | (at(1) as i64) << 32)) }],
            "ofNullable" => Some(at(0)).filter(|v| *v != 0).into_iter().collect(),
            "concat" => match self.drained(at(0)).and_then(|mut v| { v.extend(self.drained(at(1))?); Ok(v) }) { Ok(v) => v, Err(e) => return Some(Err(e)) },
            "range" | "rangeClosed" => {
                let (from, end) = if to == b'I' { (at(0) as i32 as i64, at(1) as i32 as i64) } else { (at(0) as i64 | (at(1) as i64) << 32, at(2) as i64 | (at(3) as i64) << 32) };
                let end = end + (name == "rangeClosed") as i64;
                (from..end).map(|v| self.boxed(to, if to == b'I' { Outcome::ReturnInt(v as i32) } else { Outcome::ReturnWide(v) })).collect()
            }
            "iterate" | "generate" => {
                let mut i = 0;
                let seed = if name == "generate" { 0 } else {
                    i = if matches!(to, b'J' | b'D') { 2 } else { 1 };
                    match to { b'R' => at(0), b'I' => self.boxed(b'I', Outcome::ReturnInt(at(0) as i32)), k => self.boxed(k, Outcome::ReturnWide(at(0) as i64 | (at(1) as i64) << 32)) }
                };
                let bounded = sig.contains("Predicate;");
                return Some(self.new_stream(to, &[]).map(|s| {
                    self.put(s, "seed", seed);
                    self.put(s, "more", if bounded { at(i) } else { 0 });
                    self.put(s, "gen", at(i + bounded as usize));
                    self.put_num(s, "supplier", (name == "generate") as i32);
                    Outcome::ReturnObject(s)
                }));
            }
            _ => return None,
        };
        Some(self.new_stream(to, &items).map(Outcome::ReturnObject))
    }

    fn stream17_op(&mut self, s: u32, a: &[u32], sig: &str, name: &str) -> Reply {
        let k = stream_kind(self.object_class(s)?)?;
        let at = |i: usize| a.get(i).copied().unwrap_or(0);
        let wide = at(1) as i64 | (at(2) as i64) << 32;
        let to = sig.rsplit(')').next().and_then(stream_kind);
        let step = match name {
            "filter" => Some((FILTER, at(1), 0)),
            "map" | "mapToObj" | "mapToInt" | "mapToLong" | "mapToDouble" => Some((MAP, at(1), 0)),
            "flatMap" | "flatMapToInt" | "flatMapToLong" | "flatMapToDouble" => Some((FLAT, at(1), 0)),
            "peek" => Some((PEEK, at(1), 0)),
            "limit" | "skip" if wide < 0 => return Some(Err(VmError::IllegalArgument(wide.to_string()))),
            "limit" => Some((LIMIT, 0, wide)),
            "skip" => Some((SKIP, 0, wide)),
            "distinct" => Some((DISTINCT, 0, 0)),
            "takeWhile" => Some((TAKE, at(1), 0)),
            "dropWhile" => Some((DROP, at(1), 0)),
            "sorted" => Some((SORT, at(1), 0)),
            "boxed" | "asLongStream" | "asDoubleStream" => Some((if name == "boxed" { PEEK } else { CAST }, 0, 0)),
            "parallel" | "sequential" | "unordered" | "onClose" => return Some(Ok(Outcome::ReturnObject(s))),
            _ => None,
        };
        if let Some((op, f, n)) = step {
            // Cambiar de tipo sin tocar los elementos: saltarse cero.
            let op = if name == "boxed" { SKIP } else { op };
            return Some(self.chained(s, op, f, n, to.unwrap_or(k)).map(Outcome::ReturnObject));
        }
        Some((|| {
            Ok(match name {
                "close" => Outcome::ReturnVoid,
                "forEach" | "forEachOrdered" => { self.drain(s, &mut |vm, x| { vm.apply(at(1), "accept", &[(k, x)], b'V')?; Ok(true) })?; Outcome::ReturnVoid }
                "anyMatch" | "allMatch" | "noneMatch" => {
                    let (stop, mut r) = (name != "allMatch", name != "anyMatch");
                    self.drain(s, &mut |vm, x| {
                        let hit = vm.apply(at(1), "test", &[(k, x)], b'Z')? != 0;
                        if hit == stop { r = name == "anyMatch"; }
                        Ok(hit != stop)
                    })?;
                    Outcome::ReturnInt(r as i32)
                }
                "findFirst" | "findAny" => { let mut hit = None; self.drain(s, &mut |_, x| { hit = Some(x); Ok(false) })?; self.some(k, hit)? }
                "count" => Outcome::ReturnWide(self.drained(s)?.len() as i64),
                "toList" => { let v = self.drained(s)?; Outcome::ReturnObject(self.new_list(&v)?) }
                "iterator" => {
                    let v = self.drained(s)?;
                    let l = self.new_list(&v)?;
                    self.call_instance(l, "iterator", "()Ljava/util/Iterator;", &[l])?
                }
                "collect" if sig.starts_with("(Ljava/util/stream/Collector;)") => { let v = self.drained(s)?; Outcome::ReturnObject(self.gathered(at(1), &v)?) }
                "collect" => {
                    let acc = self.apply(at(1), "get", &[], b'R')?;
                    self.drain(s, &mut |vm, x| { vm.apply(at(2), "accept", &[(b'R', acc), (k, x)], b'V')?; Ok(true) })?;
                    Outcome::ReturnObject(acc)
                }
                "toArray" => {
                    let v = self.drained(s)?;
                    let arr = if k == b'R' && at(1) != 0 { let n = self.boxed(b'I', Outcome::ReturnInt(v.len() as i32)); self.apply(at(1), "apply", &[(b'I', n)], b'R')? }
                        else { self.alloc_array(match k { b'I' => "[I", b'J' => "[J", b'D' => "[D", _ => "[Ljava/lang/Object;" }, v.len())? };
                    for (i, x) in v.iter().enumerate() {
                        let w = match self.unboxed(k, *x) { Outcome::ReturnInt(v) => v as u32 as u64, Outcome::ReturnWide(v) => v as u64, _ => *x as u64 };
                        self.array_set(arr, i as i32, w, 0)?;
                    }
                    Outcome::ReturnObject(arr)
                }
                "min" | "max" => { let v = self.drained(s)?; let x = self.extreme(&v, at(1), name == "max")?; self.some(k, x)? }
                "reduce" => {
                    let op = match k { b'I' => "applyAsInt", b'J' => "applyAsLong", b'D' => "applyAsDouble", _ => "apply" };
                    let bare = sig.starts_with("(Ljava/util/function/");
                    let (mut acc, f) = if bare { (None, at(1)) } else {
                        match k {
                            b'R' => (Some(at(1)), at(2)),
                            b'I' => (Some(self.boxed(b'I', Outcome::ReturnInt(at(1) as i32))), at(2)),
                            _ => (Some(self.boxed(k, Outcome::ReturnWide(wide))), at(3)),
                        }
                    };
                    self.drain(s, &mut |vm, x| { acc = Some(match acc { Some(v) => vm.apply(f, op, &[(k, v), (k, x)], k)?, None => x }); Ok(true) })?;
                    if bare { self.some(k, acc)? } else { self.unboxed(k, acc.unwrap_or(0)) }
                }
                "sum" | "average" => {
                    let v = self.drained(s)?;
                    let (i, d) = v.iter().map(|x| self.number(*x)).fold((0i64, 0f64), |t, n| (t.0.wrapping_add(n.0), t.1 + n.1));
                    if name == "average" {
                        let mean = (!v.is_empty()).then(|| self.boxed(b'D', Outcome::ReturnWide((d / v.len() as f64).to_bits() as i64)));
                        return self.some(b'D', mean);
                    }
                    match k { b'I' => Outcome::ReturnInt(i as i32), b'J' => Outcome::ReturnWide(i), _ => Outcome::ReturnWide(d.to_bits() as i64) }
                }
                _ => return Err(VmError::Throw("Ljava/lang/UnsupportedOperationException;".into(), format!("Stream.{name}{sig}"))),
            })
        })())
    }

    /// Los comparadores hechos aquí son objetos de la propia interfaz.
    pub(crate) fn register_streams17(&mut self) {
        let Some(c) = self.classes.get_mut(COMPARATOR) else { return };
        for m in c.methods.iter_mut().filter(|m| m.name == "compare") { m.kind = MethodKind::Native(NativeFn::AndroidFrameworkFn); }
    }

    pub(crate) fn streams17_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Reply {
        let source = declaring.starts_with(PIPES) || matches!(name, "stream" | "parallelStream" | "chars" | "codePoints");
        let function = declaring.starts_with("Ljava/util/function/");
        if !source && !function && declaring != COMPARATOR && !declaring.starts_with("Ljava/util/Optional") { return None; }
        let mark = self.extra_gc_roots.len();
        let live: Vec<u32> = args.iter().copied().filter(|h| self.object_class(*h).is_some()).collect();
        self.extra_gc_roots.extend(live);
        let r = if function { self.function17_call(args, sig, name).or_else(|| self.function17_make(declaring, args, name)) }
            else if declaring == COMPARATOR { self.comparator17_call(args, sig, name) }
            else if declaring.starts_with("Ljava/util/Optional") && name != "stream" { self.optional17_call(declaring, args, sig, name) }
            else if declaring == "Ljava/util/stream/Collectors;" || declaring == COLLECTOR { self.collectors17_call(args, sig, name) }
            else {
                let recv = args.first().copied().unwrap_or(0);
                let fixed = matches!(name, "of" | "empty" | "ofNullable" | "concat" | "range" | "rangeClosed" | "iterate" | "generate");
                if declaring.starts_with(PIPES) && !fixed { self.stream17_op(recv, args, sig, name) } else { self.stream17_source(declaring, args, sig, name) }
            };
        self.extra_gc_roots.truncate(mark);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(vm: &mut Vm, v: &[i32]) -> u32 {
        let items: Vec<u32> = v.iter().map(|n| vm.box_for_type(*n as u32, "I")).collect();
        vm.new_stream(b'I', &items).unwrap()
    }
    fn call(vm: &mut Vm, s: u32, name: &str, sig: &str, more: &[u32]) -> Outcome {
        let mut a = vec![s];
        a.extend(more);
        vm.streams17_call(stream_class(b'I'), &a, sig, name).unwrap().unwrap()
    }
    fn handle(o: Outcome) -> u32 { match o { Outcome::ReturnObject(h) => h, _ => panic!() } }

    #[test]
    fn pasos_y_operaciones_finales() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let s = numbers(&mut vm, &[5, 3, 5, 1, 4]);
        let s = handle(call(&mut vm, s, "distinct", "()Ljava/util/stream/IntStream;", &[]));
        let s = handle(call(&mut vm, s, "sorted", "()Ljava/util/stream/IntStream;", &[]));
        let s = handle(call(&mut vm, s, "skip", "(J)Ljava/util/stream/IntStream;", &[1, 0]));
        let s = handle(call(&mut vm, s, "limit", "(J)Ljava/util/stream/IntStream;", &[2, 0]));
        let v = vm.drained(s).unwrap();
        assert_eq!(v.iter().map(|h| vm.number(*h).0).collect::<Vec<_>>(), [3, 4]);
        assert!(matches!(call(&mut vm, s, "sum", "()I", &[]), Outcome::ReturnInt(7)));
        let empty = numbers(&mut vm, &[]);
        let none = handle(call(&mut vm, empty, "max", "()Ljava/util/OptionalInt;", &[]));
        assert!(matches!(vm.optional17_call("Ljava/util/OptionalInt;", &[none, 9], "(I)I", "orElse"), Some(Ok(Outcome::ReturnInt(9)))));
    }

    #[test]
    fn recoger_en_conjunto_y_orden_inverso() {
        let mut vm = Vm::empty();
        vm.switch_api_profile(ApiProfile::Android17);
        let items: Vec<u32> = ["b", "a", "b"].iter().map(|t| vm.alloc_string(t)).collect();
        let c = handle(vm.collectors17_call(&[], "()Ljava/util/stream/Collector;", "toSet").unwrap().unwrap());
        let set = vm.gathered(c, &items).unwrap();
        assert!(matches!(vm.call_instance(set, "size", "()I", &[set]), Ok(Outcome::ReturnInt(2))));
        let r = handle(vm.comparator17_call(&[], "()Ljava/util/Comparator;", "reverseOrder").unwrap().unwrap());
        let v = vm.sorted_by(items, r).unwrap();
        assert_eq!(v.iter().map(|h| vm.string_value(*h).unwrap().to_string()).collect::<Vec<_>>(), ["b", "b", "a"]);
    }
}
