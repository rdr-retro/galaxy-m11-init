//! Reflexión del perfil Android 17: anotaciones, tipos genéricos,
//! modificadores reales y `Proxy`, leídos del DEX de la app. Para las clases
//! del framework, `api37_generics.txt` da modificadores y firmas genéricas.
use super::*;
use asteroid_dex::{Annotation, AnnotationValue as Av, ClassAnnotations, EncodedValue as Ev};

const OBJ: &str = "Ljava/lang/Object;";
const TYPE: &str = "Ljava/lang/reflect/Type;";
const PARAM: &str = "Ljava/lang/reflect/ParameterizedType;";
const VAR: &str = "Ljava/lang/reflect/TypeVariable;";
const WILD: &str = "Ljava/lang/reflect/WildcardType;";
const GARR: &str = "Ljava/lang/reflect/GenericArrayType;";
const ANN: &str = "Ljava/lang/annotation/Annotation;";
const ANNS: &str = "[Ljava/lang/annotation/Annotation;";
/// Clase de los campos que guardan los elementos de una anotación.
const VALUES: &str = "a2:ann";
type Reply = Option<Result<Outcome, VmError>>;

/// Lo que el DEX dice de una clase además de su código.
pub(crate) struct ClassMeta {
    flags: u32,
    interfaces: Vec<String>,
    ann: ClassAnnotations,
    renames: Option<Arc<asteroid_dex::RawDex>>,
}

/// Tipo de una firma genérica (JVMS 4.7.9.1).
#[derive(Debug, Clone, PartialEq)]
enum Sig {
    Class(String),
    Param { raw: String, owner: Option<Box<Sig>>, args: Vec<Sig> },
    Var(String),
    Array(Box<Sig>),
    Wild { upper: Option<Box<Sig>>, lower: Option<Box<Sig>> },
}
type Formals = Vec<(String, Vec<Sig>)>;

struct Parser<'a> { s: &'a str, at: usize, depth: u32 }

impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self { Parser { s, at: 0, depth: 0 } }
    fn peek(&self) -> u8 { self.s.as_bytes().get(self.at).copied().unwrap_or(0) }
    fn eat(&mut self, c: u8) -> bool { let ok = self.peek() == c; self.at += ok as usize; ok }
    fn until(&mut self, stop: &[char]) -> Option<&'a str> {
        let rest = self.s.get(self.at..)?;
        let n = rest.find(stop)?;
        self.at += n;
        Some(&rest[..n])
    }
    fn ty(&mut self) -> Option<Sig> {
        self.depth += 1;
        if self.depth > 64 { return None; }
        let r = self.ty_inner();
        self.depth -= 1;
        r
    }
    fn ty_inner(&mut self) -> Option<Sig> {
        let c = self.peek();
        self.at += 1;
        Some(match c {
            b'T' => {
                let n = self.until(&[';'])?.to_string();
                self.at += 1;
                Sig::Var(n)
            }
            b'[' => match self.ty()? {
                Sig::Class(d) => Sig::Class(format!("[{d}")),
                t => Sig::Array(Box::new(t)),
            },
            b'*' => Sig::Wild { upper: None, lower: None },
            b'+' => Sig::Wild { upper: Some(Box::new(self.ty()?)), lower: None },
            b'-' => Sig::Wild { upper: None, lower: Some(Box::new(self.ty()?)) },
            b'L' => {
                let mut name = String::from("L");
                let mut owner: Option<Sig> = None;
                loop {
                    name.push_str(self.until(&['<', ';', '.'])?);
                    let mut args = Vec::new();
                    if self.eat(b'<') {
                        while !self.eat(b'>') { args.push(self.ty()?); }
                    }
                    let raw = format!("{name};");
                    let this = if args.is_empty() && !matches!(owner, Some(Sig::Param { .. })) { Sig::Class(raw) }
                        else { Sig::Param { raw, owner: owner.take().map(Box::new), args } };
                    if self.eat(b';') { break this; }
                    if !self.eat(b'.') { return None; }
                    owner = Some(this);
                    name.push('$');
                }
            }
            b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' | b'V' => Sig::Class((c as char).to_string()),
            _ => return None,
        })
    }
    fn formals(&mut self) -> Option<Formals> {
        let mut out = Vec::new();
        if !self.eat(b'<') { return Some(out); }
        while !self.eat(b'>') {
            let name = self.until(&[':'])?.to_string();
            let mut bounds = Vec::new();
            while self.eat(b':') {
                // El límite de clase puede faltar: `T::Ljava/lang/Runnable;`.
                if self.peek() != b':' { bounds.push(self.ty()?); }
            }
            out.push((name, bounds));
        }
        Some(out)
    }
    fn list(&mut self) -> Option<Vec<Sig>> {
        let mut out = Vec::new();
        while self.at < self.s.len() && self.peek() != b'^' { out.push(self.ty()?); }
        Some(out)
    }
    /// Parámetros de tipo, tipos entre paréntesis y tipo devuelto.
    fn method(&mut self) -> Option<(Formals, Vec<Sig>, Sig)> {
        let f = self.formals()?;
        if !self.eat(b'(') { return None; }
        let mut params = Vec::new();
        while !self.eat(b')') { params.push(self.ty()?); }
        Some((f, params, self.ty()?))
    }
}

/// Elemento con anotaciones: clase, método o campo.
#[derive(Clone)]
enum Member { Class(String), Method(String, String, String, bool), Field(String, String, String) }

impl Member {
    fn class(&self) -> &str { match self { Member::Class(c) | Member::Method(c, ..) | Member::Field(c, ..) => c } }
}

fn system<'a>(list: &'a [Annotation], name: &str, element: &str) -> Option<&'a Av> {
    list.iter().find(|a| a.class_type.strip_prefix("Ldalvik/annotation/").and_then(|t| t.strip_suffix(';')) == Some(name))
        .and_then(|a| a.elements.iter().find(|(n, _)| n == element)).map(|(_, v)| v)
}

fn signature(list: &[Annotation]) -> Option<String> {
    let Some(Av::Array(parts)) = system(list, "Signature", "value") else { return None };
    Some(parts.iter().filter_map(|p| match p { Av::Plain(Ev::String(s)) => Some(s.as_str()), _ => None }).collect())
}

/// Modificadores y firma genérica de un tipo del framework.
fn api_generic(desc: &str) -> Option<(u32, Option<&'static str>)> {
    static TABLE: std::sync::OnceLock<HashMap<&'static str, (u32, Option<&'static str>)>> = std::sync::OnceLock::new();
    let name = desc.strip_prefix('L')?.strip_suffix(';')?;
    TABLE.get_or_init(|| include_str!("api37_generics.txt").lines().filter_map(|l| {
        let mut it = l.splitn(3, ' ');
        let (name, flags, sig) = (it.next()?, u32::from_str_radix(it.next()?, 16).ok()?, it.next()?);
        Some((name, (flags, (sig != "-").then_some(sig))))
    }).collect()).get(name).copied()
}

impl Vm {
    pub(super) fn register_reflect_types(&mut self) {
        let nm = |name: &str, sig: &str| MethodInfo {
            name: name.into(), access_flags: 1, signature: sig.into(), kind: MethodKind::Native(NativeFn::AndroidFrameworkFn),
        };
        const TYPES: &str = "()[Ljava/lang/reflect/Type;";
        const ONE: &str = "()Ljava/lang/reflect/Type;";
        let object = [nm("equals", "(Ljava/lang/Object;)Z"), nm("hashCode", "()I"), nm("toString", "()Ljava/lang/String;"), nm("getTypeName", "()Ljava/lang/String;")];
        self.classes.entry(TYPE.into()).or_insert_with(|| ClassInfo {
            descriptor: TYPE.into(), superclass: Some(OBJ.into()), static_fields: vec![], instance_fields: vec![],
            methods: vec![nm("getTypeName", "()Ljava/lang/String;")],
        });
        for (desc, own) in [
            (PARAM, vec![nm("getActualTypeArguments", TYPES), nm("getRawType", ONE), nm("getOwnerType", ONE)]),
            (VAR, vec![nm("getBounds", TYPES), nm("getName", "()Ljava/lang/String;"), nm("getGenericDeclaration", "()Ljava/lang/reflect/GenericDeclaration;")]),
            (WILD, vec![nm("getUpperBounds", TYPES), nm("getLowerBounds", TYPES)]),
            (GARR, vec![nm("getGenericComponentType", ONE)]),
        ] {
            self.classes.insert(desc.into(), ClassInfo {
                descriptor: desc.into(), superclass: Some(TYPE.into()), static_fields: vec![], instance_fields: vec![],
                methods: own.into_iter().chain(object.iter().cloned()).collect(),
            });
        }
        let annotated = [
            nm("getAnnotation", "(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;"),
            nm("getDeclaredAnnotation", "(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;"),
            nm("getAnnotations", "()[Ljava/lang/annotation/Annotation;"),
            nm("getDeclaredAnnotations", "()[Ljava/lang/annotation/Annotation;"),
            nm("isAnnotationPresent", "(Ljava/lang/Class;)Z"),
        ];
        let vars = nm("getTypeParameters", "()[Ljava/lang/reflect/TypeVariable;");
        let executable = [
            vars.clone(), nm("getGenericParameterTypes", TYPES), nm("getParameterAnnotations", "()[[Ljava/lang/annotation/Annotation;"),
            nm("getExceptionTypes", "()[Ljava/lang/Class;"), nm("isBridge", "()Z"), nm("isDefault", "()Z"),
            nm("isVarArgs", "()Z"), nm("isSynthetic", "()Z"), nm("getModifiers", "()I"),
        ];
        let class = [
            vars, nm("getGenericSuperclass", ONE), nm("getGenericInterfaces", TYPES), nm("getTypeName", "()Ljava/lang/String;"),
            nm("isAnnotation", "()Z"), nm("isAnonymousClass", "()Z"), nm("isMemberClass", "()Z"), nm("isLocalClass", "()Z"), nm("isSynthetic", "()Z"),
        ];
        for (desc, more) in [
            ("Ljava/lang/Class;", &class[..]), ("Ljava/lang/reflect/Method;", &executable[..]),
            ("Ljava/lang/reflect/Constructor;", &executable[..]), ("Ljava/lang/reflect/Field;", &[nm("getGenericType", ONE)][..]),
        ] {
            let Some(info) = self.classes.get_mut(desc) else { continue };
            for m in annotated.iter().chain(more) {
                if !info.methods.iter().any(|x| x.name == m.name && x.signature == m.signature) { info.methods.push(m.clone()); }
            }
        }
        self.method_cache.borrow_mut().clear();
    }

    fn class_meta(&mut self, desc: &str) -> Option<Arc<ClassMeta>> {
        let (dex, n) = self.classes.origin(desc)?;
        let id = Arc::as_ptr(dex) as usize ^ n;
        if let Some((known, m)) = self.class_meta.get(desc) {
            if *known == id { return Some(m.clone()); }
        }
        let def = dex.peek_class(n, false).ok()?;
        let raw = dex.raw.clone();
        let ann = raw.as_ref().and_then(|r| r.annotations(n).ok()).unwrap_or_default();
        let meta = Arc::new(ClassMeta { flags: def.access_flags, interfaces: def.interfaces, ann, renames: raw });
        self.class_meta.insert(desc.to_string(), (id, meta.clone()));
        Some(meta)
    }

    /// Modificadores de una clase; None si no se conocen.
    fn class_flags(&mut self, desc: &str) -> Option<u32> {
        if desc.len() == 1 || desc.starts_with('[') { return Some(0x411); }
        if let Some(m) = self.class_meta(desc) {
            return Some(match system(&m.ann.class, "InnerClass", "accessFlags") {
                Some(Av::Plain(Ev::Int(v))) => *v as u32,
                _ => m.flags,
            } & !0x20);
        }
        api_generic(desc).map(|(f, _)| f)
    }

    fn class_signature(&mut self, desc: &str) -> Option<String> {
        match self.class_meta(desc) {
            Some(m) => signature(&m.ann.class),
            None => api_generic(desc)?.1.map(str::to_string),
        }
    }

    /// Clase que contiene a otra: la que la declara o en cuyo método vive.
    fn enclosing_class(&mut self, desc: &str) -> Option<String> {
        if let Some(m) = self.class_meta(desc) {
            if let Some(Av::Plain(Ev::Type(t))) = system(&m.ann.class, "EnclosingClass", "value") { return Some(t.clone()); }
            // EnclosingMethod guarda un método, que el lector no resuelve: basta el nombre.
            system(&m.ann.class, "EnclosingMethod", "value")?;
        }
        let mut outer = desc.strip_suffix(';')?;
        loop {
            outer = outer.rsplit_once('$')?.0;
            let d = format!("{outer};");
            if self.classes.contains_key(&d) || crate::api37::api_type(&d).is_some() { return Some(d); }
        }
    }

    fn member_signature(&mut self, m: &Member) -> Option<String> {
        if let Member::Class(c) = m { return self.class_signature(c); }
        signature(&self.member_annotations(m))
    }

    fn member_annotations(&mut self, m: &Member) -> Vec<Annotation> {
        let Some(meta) = self.class_meta(m.class()) else { return vec![] };
        match m {
            Member::Class(_) => meta.ann.class.clone(),
            Member::Method(_, n, s, _) => meta.ann.methods.iter().find(|x| x.0 == *n && x.1 == *s).map(|x| x.2.clone()).unwrap_or_default(),
            Member::Field(_, n, t) => meta.ann.fields.iter().find(|x| x.0.name == *n && x.0.field_type == *t).map(|x| x.1.clone()).unwrap_or_default(),
        }
    }

    // ---- anotaciones ----

    fn annotation_word(&mut self, v: &Av, ty: &str) -> Result<u64, VmError> {
        if let Some(elem) = ty.strip_prefix('[') {
            let one = std::slice::from_ref(v);
            let items: &[Av] = if let Av::Array(items) = v { items } else { one };
            let arr = self.alloc_array(ty, items.len())?;
            for (i, item) in items.iter().enumerate() {
                let w = self.annotation_word(item, elem)?;
                self.array_set_at(arr, i, w)?;
            }
            return Ok(arr as u64);
        }
        Ok(match v {
            Av::Plain(Ev::Int(n)) if ty == "J" => *n as u64,
            Av::Plain(Ev::Int(n)) => *n as u32 as u64,
            Av::Plain(Ev::Bool(b)) => *b as u64,
            Av::Plain(Ev::Float(f)) => f.to_bits() as u64,
            Av::Plain(Ev::Double(d)) => d.to_bits(),
            Av::Plain(Ev::String(s)) => self.alloc_string(s) as u64,
            Av::Plain(Ev::Type(t)) => self.class_object_for(t)? as u64,
            Av::Enum(class, name) => {
                self.ensure_initialized(class)?;
                self.statics.get(&(class.clone(), name.clone(), class.clone())).copied().unwrap_or(0) as u64
            }
            Av::Nested(a) => self.make_annotation(a)? as u64,
            Av::Plain(_) | Av::Array(_) => 0,
        })
    }

    /// Objeto de una anotación: un `Proxy` de su interfaz con sus valores.
    fn make_annotation(&mut self, a: &Annotation) -> Result<u32, VmError> {
        let mut elements = a.elements.clone();
        if let Some(meta) = self.class_meta(&a.class_type) {
            if let Some(Av::Nested(d)) = system(&meta.ann.class, "AnnotationDefault", "value") {
                for (n, v) in &d.elements {
                    if !elements.iter().any(|(k, _)| k == n) { elements.push((n.clone(), v.clone())); }
                }
            }
        }
        let interfaces = vec![self.class_object_for(&a.class_type)?, self.class_object_for(ANN)?];
        let h = self.push_object(Object {
            class: "Ljava/lang/reflect/Proxy;".into(), fields: Default::default(),
            kind: ObjectKind::RustProxy { handler: 0, interfaces }, marked: false,
        });
        for (name, v) in &elements {
            let ty = self.classes.get(&a.class_type)
                .and_then(|i| i.methods.iter().find(|m| m.name == *name).map(|m| sig_return_desc(&m.signature)));
            let Some(ty) = ty else { continue };
            let w = self.annotation_word(v, &ty)?;
            self.set_obj_field(h, VALUES, name, &ty, w as u32);
            if matches!(ty.as_str(), "J" | "D") { self.set_obj_field(h, VALUES, &format!("{name}#hi"), &ty, (w >> 32) as u32); }
        }
        Ok(h)
    }

    /// Anotaciones visibles en ejecución; en clases, con las heredables.
    fn visible_annotations(&mut self, m: &Member, inherited: bool) -> Vec<Annotation> {
        let mut out: Vec<Annotation> = self.member_annotations(m).into_iter().filter(|a| a.visibility == 1).collect();
        if let (Member::Class(c), true) = (m, inherited) {
            let mut up = self.classes.get(c).and_then(|i| i.superclass.clone());
            while let Some(c) = up {
                let Some(meta) = self.class_meta(&c) else { break };
                for a in meta.ann.class.iter().filter(|a| a.visibility == 1) {
                    let inherits = self.class_meta(&a.class_type).is_some_and(|m| m.ann.class.iter().any(|x| x.class_type == "Ljava/lang/annotation/Inherited;"));
                    if inherits && !out.iter().any(|o| o.class_type == a.class_type) { out.push(a.clone()); }
                }
                up = self.classes.get(&c).and_then(|i| i.superclass.clone());
            }
        }
        out
    }

    fn annotation_array(&mut self, list: &[Annotation]) -> Result<u32, VmError> {
        let arr = self.alloc_array(ANNS, list.len())?;
        for (i, a) in list.iter().enumerate() {
            let h = self.make_annotation(a)?;
            self.array_set_at(arr, i, h as u64)?;
        }
        Ok(arr)
    }

    fn annotated_call(&mut self, m: &Member, args: &[u32], name: &str) -> Reply {
        let declared = name.contains("Declared");
        Some(match name {
            "getAnnotation" | "getDeclaredAnnotation" | "isAnnotationPresent" => {
                let want = match self.object(args.get(1).copied().unwrap_or(0)).map(|o| &o.kind) {
                    Some(ObjectKind::ClassObject(d)) => d.clone(),
                    _ => return Some(Err(VmError::NullPointer { pc: 0 })),
                };
                let found = self.visible_annotations(m, !declared).into_iter().find(|a| a.class_type == want);
                if name == "isAnnotationPresent" { return Some(Ok(Outcome::ReturnInt(found.is_some() as i32))); }
                found.map_or(Ok(0), |a| self.make_annotation(&a)).map(Outcome::ReturnObject)
            }
            "getAnnotations" | "getDeclaredAnnotations" => {
                let list = self.visible_annotations(m, !declared);
                self.annotation_array(&list).map(Outcome::ReturnObject)
            }
            _ => return None,
        })
    }

    // ---- tipos genéricos ----

    fn type_array(&mut self, list: &[Sig], scope: &Member) -> Result<u32, VmError> {
        let arr = self.alloc_array("[Ljava/lang/reflect/Type;", list.len())?;
        for (i, t) in list.iter().enumerate() {
            let h = self.make_type(t, scope)?;
            self.array_set_at(arr, i, h as u64)?;
        }
        Ok(arr)
    }

    fn make_type(&mut self, t: &Sig, scope: &Member) -> Result<u32, VmError> {
        let local = |vm: &mut Vm, d: &str| -> String {
            let core = d.trim_start_matches('[');
            let name = vm.class_meta(scope.class()).and_then(|m| m.renames.as_ref().map(|r| r.renamed(core))).unwrap_or_else(|| core.to_string());
            format!("{}{name}", &d[..d.len() - core.len()])
        };
        Ok(match t {
            Sig::Class(d) => { let d = local(self, d); self.class_object_for(&d)? }
            Sig::Param { raw, owner, args } => {
                let raw = local(self, raw);
                let h = self.alloc_object(PARAM)?;
                let r = self.class_object_for(&raw)?;
                self.set_obj_field(h, PARAM, "a2:raw", OBJ, r);
                let a = self.type_array(args, scope)?;
                self.set_obj_field(h, PARAM, "a2:args", OBJ, a);
                let o = match owner {
                    Some(o) => self.make_type(o, scope)?,
                    None if raw.contains('$') => match self.enclosing_class(&raw) { Some(c) => self.class_object_for(&c)?, None => 0 },
                    None => 0,
                };
                self.set_obj_field(h, PARAM, "a2:owner", OBJ, o);
                h
            }
            Sig::Array(c) => {
                let h = self.alloc_object(GARR)?;
                let c = self.make_type(c, scope)?;
                self.set_obj_field(h, GARR, "a2:component", OBJ, c);
                h
            }
            Sig::Wild { upper, lower } => {
                let h = self.alloc_object(WILD)?;
                let object = Sig::Class(OBJ.into());
                let up = self.type_array(&[upper.as_deref().unwrap_or(&object).clone()], scope)?;
                self.set_obj_field(h, WILD, "a2:upper", OBJ, up);
                let low: Vec<Sig> = lower.iter().map(|l| (**l).clone()).collect();
                let low = self.type_array(&low, scope)?;
                self.set_obj_field(h, WILD, "a2:lower", OBJ, low);
                h
            }
            Sig::Var(name) => match self.variable_owner(name, scope) {
                Some(owner) => self.make_variable(name, &owner)?,
                None => self.class_object_for(OBJ)?,
            },
        })
    }

    fn formals(&mut self, m: &Member) -> Formals {
        self.member_signature(m).and_then(|s| Parser::new(&s).formals()).unwrap_or_default()
    }

    /// Quién declara la variable: el método, la clase o una que la contiene.
    fn variable_owner(&mut self, name: &str, scope: &Member) -> Option<Member> {
        if matches!(scope, Member::Method(..)) && self.formals(scope).iter().any(|f| f.0 == name) { return Some(scope.clone()); }
        let mut class = Some(scope.class().to_string());
        for _ in 0..32 {
            let c = Member::Class(class?);
            if self.formals(&c).iter().any(|f| f.0 == name) { return Some(c); }
            class = self.enclosing_class(c.class());
        }
        None
    }

    fn make_variable(&mut self, name: &str, owner: &Member) -> Result<u32, VmError> {
        let h = self.alloc_object(VAR)?;
        let n = self.alloc_string(name);
        self.set_obj_field(h, VAR, "a2:name", OBJ, n);
        let d = match owner {
            Member::Class(c) => self.class_object_for(c)?,
            Member::Method(c, n, s, ctor) => self.alloc_reflect_method(c, n, s, *ctor),
            Member::Field(..) => 0,
        };
        self.set_obj_field(h, VAR, "a2:owner", OBJ, d);
        Ok(h)
    }

    fn variables(&mut self, m: &Member) -> Result<u32, VmError> {
        let list = self.formals(m);
        let arr = self.alloc_array("[Ljava/lang/reflect/TypeVariable;", list.len())?;
        for (i, (name, _)) in list.iter().enumerate() {
            let h = self.make_variable(name, m)?;
            self.array_set_at(arr, i, h as u64)?;
        }
        Ok(arr)
    }

    fn member_of(&self, h: u32) -> Option<Member> {
        Some(match &self.object(h)?.kind {
            ObjectKind::ClassObject(d) => Member::Class(d.clone()),
            ObjectKind::RustReflectMethod { class_desc, name, sig, is_ctor } => Member::Method(class_desc.clone(), name.clone(), sig.clone(), *is_ctor),
            ObjectKind::RustReflectField { class_desc, name, type_desc } => Member::Field(class_desc.clone(), name.clone(), type_desc.clone()),
            _ => return None,
        })
    }

    fn list_of(&self, arr: u32) -> Vec<u32> {
        (0..self.array_len(arr).unwrap_or(0)).filter_map(|i| self.array_get_at(arr, i).ok()).map(|v| v as u32).collect()
    }

    /// Texto de un tipo como lo escribe Java. Con `key`, además distingue
    /// variables del mismo nombre: sirve para comparar.
    fn generic_text(&mut self, h: u32, key: bool) -> String {
        if h == 0 { return "null".into(); }
        if let Some(Member::Class(d)) = self.member_of(h) {
            let dims = d.bytes().take_while(|c| *c == b'[').count();
            return dotted_class_name(&d[dims..]) + &"[]".repeat(dims);
        }
        let class = self.object_class(h).unwrap_or("").to_string();
        let f = |vm: &Vm, n: &str| vm.obj_field(h, &class, n, OBJ);
        let join = |vm: &mut Vm, arr: u32, sep: &str| {
            let v: Vec<String> = vm.list_of(arr).into_iter().map(|t| vm.generic_text(t, key)).collect();
            v.join(sep)
        };
        match class.as_str() {
            PARAM => {
                let (raw, args, owner) = (f(self, "a2:raw"), f(self, "a2:args"), f(self, "a2:owner"));
                let mut s = self.generic_text(raw, key);
                if self.object_class(owner) == Some(PARAM) {
                    let simple = s.rsplit_once('$').map(|(_, n)| n.to_string()).unwrap_or_default();
                    s = format!("{}${simple}", self.generic_text(owner, key));
                }
                let args = join(self, args, ", ");
                if args.is_empty() { s } else { format!("{s}<{args}>") }
            }
            GARR => { let c = f(self, "a2:component"); self.generic_text(c, key) + "[]" }
            WILD => {
                let (up, low) = (f(self, "a2:upper"), f(self, "a2:lower"));
                if self.array_len(low).unwrap_or(0) > 0 { return format!("? super {}", join(self, low, " & ")); }
                match join(self, up, " & ").as_str() { "java.lang.Object" => "?".into(), s => format!("? extends {s}") }
            }
            VAR => {
                let name = self.string_value(f(self, "a2:name")).unwrap_or("").to_string();
                if !key { return name; }
                match self.member_of(f(self, "a2:owner")) {
                    Some(Member::Method(c, n, s, _)) => format!("{name}@{c}{n}{s}"),
                    Some(m) => format!("{name}@{}", m.class()),
                    None => name,
                }
            }
            // Tipo implementado por la app.
            _ => match self.call_instance(h, "toString", "()Ljava/lang/String;", &[h]) {
                Ok(Outcome::ReturnObject(s)) => self.string_value(s).unwrap_or("").to_string(),
                _ => String::new(),
            },
        }
    }

    fn type_call(&mut self, class: &str, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let me = args[0];
        let f = |vm: &Vm, n: &str| Some(Outcome::ReturnObject(vm.obj_field(me, class, n, OBJ)));
        // Java entrega una copia de la lista en cada llamada.
        let copy = |vm: &mut Vm, n: &str| -> Result<Option<Outcome>, VmError> {
            let list = vm.list_of(vm.obj_field(me, class, n, OBJ));
            let arr = vm.alloc_array("[Ljava/lang/reflect/Type;", list.len())?;
            for (i, h) in list.iter().enumerate() { vm.array_set_at(arr, i, *h as u64)?; }
            Ok(Some(Outcome::ReturnObject(arr)))
        };
        Ok(match (class, name) {
            (PARAM, "getRawType") => f(self, "a2:raw"),
            (PARAM, "getOwnerType") => f(self, "a2:owner"),
            (PARAM, "getActualTypeArguments") => copy(self, "a2:args")?,
            (GARR, "getGenericComponentType") => f(self, "a2:component"),
            (WILD, "getUpperBounds") => copy(self, "a2:upper")?,
            (WILD, "getLowerBounds") => copy(self, "a2:lower")?,
            (VAR, "getName") => f(self, "a2:name"),
            (VAR, "getGenericDeclaration") => f(self, "a2:owner"),
            (VAR, "getBounds") => {
                let name = self.string_value(self.obj_field(me, VAR, "a2:name", OBJ)).unwrap_or("").to_string();
                let Some(owner) = self.member_of(self.obj_field(me, VAR, "a2:owner", OBJ)) else { return Ok(None) };
                let mut bounds = self.formals(&owner).into_iter().find(|x| x.0 == name).map(|x| x.1).unwrap_or_default();
                if bounds.is_empty() { bounds.push(Sig::Class(OBJ.into())); }
                Some(Outcome::ReturnObject(self.type_array(&bounds, &owner)?))
            }
            (_, "toString" | "getTypeName") => {
                let s = self.generic_text(me, false);
                Some(Outcome::ReturnObject(self.alloc_string(&s)))
            }
            (_, "hashCode") => {
                let s = self.generic_text(me, true);
                Some(Outcome::ReturnInt(s.bytes().fold(0i32, |h, b| h.wrapping_mul(31).wrapping_add(b as i32))))
            }
            (_, "equals") => {
                let other = args.get(1).copied().unwrap_or(0);
                let oc = self.object_class(other).unwrap_or("").to_string();
                let same = if me == other { true }
                    else if oc == class { self.generic_text(me, true) == self.generic_text(other, true) }
                    // Una implementación de la app sabe compararse con esta.
                    else if other != 0 && self.is_instance(other, class) {
                        return Ok(Some(self.call_instance(other, "equals", "(Ljava/lang/Object;)Z", &[other, me])?));
                    } else { false };
                Some(Outcome::ReturnInt(same as i32))
            }
            _ => None,
        })
    }

    // ---- Class, Method, Constructor y Field ----

    fn class_list(&mut self, list: &[String]) -> Result<Outcome, VmError> {
        let arr = self.alloc_array("[Ljava/lang/Class;", list.len())?;
        for (i, d) in list.iter().enumerate() {
            let h = self.class_object_for(d)?;
            self.array_set_at(arr, i, h as u64)?;
        }
        Ok(Outcome::ReturnObject(arr))
    }

    /// Superclase e interfaces directas, en el orden en que se declaran.
    fn supertypes(&mut self, desc: &str) -> Option<(Option<String>, Vec<String>)> {
        let interface = self.class_flags(desc)? & 0x200 != 0;
        let sup = self.classes.get(desc).and_then(|i| i.superclass.clone());
        if let Some(m) = self.class_meta(desc) { return Some(((!interface).then_some(sup).flatten(), m.interfaces.clone())); }
        let api = crate::api37::api_type(desc)?;
        let full = |n: &str| format!("L{n};");
        Some(((!interface).then(|| full(api.superclass)), api.interfaces.iter().map(|n| full(n)).collect()))
    }

    fn class_call(&mut self, desc: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let me = Member::Class(desc.to_string());
        let int = |v: i32| Some(Outcome::ReturnInt(v));
        Ok(match name {
            "isInterface" => self.class_flags(desc).and_then(|f| int((f & 0x200 != 0) as i32)),
            "isAnnotation" => int(self.class_flags(desc).is_some_and(|f| f & 0x2000 != 0) as i32),
            "isSynthetic" => int(self.class_flags(desc).is_some_and(|f| f & 0x1000 != 0) as i32),
            "getModifiers" => self.class_flags(desc).and_then(|f| int((f & 0x7fff) as i32)),
            "isAnonymousClass" | "isMemberClass" | "isLocalClass" => {
                let Some(m) = self.class_meta(desc) else { return Ok(int(0)) };
                let inner = system(&m.ann.class, "InnerClass", "name");
                let anonymous = matches!(inner, Some(Av::Plain(Ev::Null)));
                let in_method = system(&m.ann.class, "EnclosingMethod", "value").is_some();
                int(match name {
                    "isAnonymousClass" => anonymous,
                    "isLocalClass" => in_method && !anonymous,
                    _ => inner.is_some() && !anonymous && !in_method,
                } as i32)
            }
            // Solo lo tienen las clases creadas dentro de un método. Cuál de
            // ellos no se sabe (el lector no resuelve el índice): vale el
            // primero, porque las apps solo miran si es null.
            "getEnclosingMethod" | "getEnclosingConstructor" => {
                let inside = match self.class_meta(desc) { Some(m) => system(&m.ann.class, "EnclosingMethod", "value").is_some(), None => false };
                let outer = if inside && name == "getEnclosingMethod" { self.enclosing_class(desc) } else { None };
                let Some(c) = outer else { return Ok(Some(Outcome::ReturnObject(0))) };
                let c = self.class_object_for(&c)?;
                let Outcome::ReturnObject(all) = self.call_instance(c, "getDeclaredMethods", "()[Ljava/lang/reflect/Method;", &[c])? else { return Ok(None) };
                Some(Outcome::ReturnObject(if self.array_len(all).unwrap_or(0) > 0 { self.array_get_at(all, 0)? as u32 } else { 0 }))
            }
            "getDeclaringClass" | "getEnclosingClass" => {
                let Some(m) = self.class_meta(desc) else { return Ok(None) };
                let inner = system(&m.ann.class, "InnerClass", "name");
                let member = matches!(inner, Some(Av::Plain(Ev::String(_)))) && system(&m.ann.class, "EnclosingMethod", "value").is_none();
                if inner.is_none() || (name == "getDeclaringClass" && !member) { return Ok(Some(Outcome::ReturnObject(0))); }
                match self.enclosing_class(desc) {
                    Some(c) => Some(Outcome::ReturnObject(self.class_object_for(&c)?)),
                    None => Some(Outcome::ReturnObject(0)),
                }
            }
            "getTypeName" => { let h = self.class_object_for(desc)?; let s = self.generic_text(h, false); Some(Outcome::ReturnObject(self.alloc_string(&s))) }
            "getInterfaces" => match self.supertypes(desc) { Some((_, i)) => Some(self.class_list(&i)?), None => None },
            "getSuperclass" => match self.supertypes(desc) {
                Some((None, _)) => Some(Outcome::ReturnObject(0)),
                _ => None,
            },
            "getTypeParameters" => Some(Outcome::ReturnObject(self.variables(&me)?)),
            "getGenericSuperclass" | "getGenericInterfaces" => {
                let supers = self.supertypes(desc);
                let parsed = self.class_signature(desc).and_then(|s| {
                    let mut p = Parser::new(&s);
                    p.formals()?;
                    p.list()
                });
                let one = name == "getGenericSuperclass";
                match (parsed, supers) {
                    (_, Some((None, _))) if one => Some(Outcome::ReturnObject(0)),
                    (Some(list), _) if !list.is_empty() => Some(Outcome::ReturnObject(
                        if one { self.make_type(&list[0], &me)? } else { self.type_array(&list[1..], &me)? })),
                    (_, supers) if one => {
                        let sup = supers.and_then(|s| s.0).or_else(|| self.classes.get(desc).and_then(|i| i.superclass.clone()));
                        Some(Outcome::ReturnObject(match sup { Some(s) => self.class_object_for(&s)?, None => 0 }))
                    }
                    (_, supers) => {
                        let list: Vec<Sig> = supers.map(|s| s.1).unwrap_or_default().into_iter().map(Sig::Class).collect();
                        Some(Outcome::ReturnObject(self.type_array(&list, &me)?))
                    }
                }
            }
            _ => None,
        })
    }

    fn method_call(&mut self, me: &Member, name: &str) -> Result<Option<Outcome>, VmError> {
        let Member::Method(class, mname, sig, _) = me else { return Ok(None) };
        let flags = self.classes.get(class).and_then(|i| i.methods.iter().find(|m| m.name == *mname && m.signature == *sig)).map_or(1, |m| m.access_flags);
        let bit = |b: u32| Some(Outcome::ReturnInt((flags & b != 0) as i32));
        Ok(match name {
            "getModifiers" => Some(Outcome::ReturnInt((flags & 0xd3f) as i32)),
            "isSynthetic" => bit(0x1000),
            "isBridge" => bit(0x40),
            "isVarArgs" => bit(0x80),
            "isDefault" => {
                let interface = self.class_flags(class).is_some_and(|f| f & 0x200 != 0);
                Some(Outcome::ReturnInt((interface && flags & 0x409 == 1) as i32))
            }
            "getTypeParameters" => Some(Outcome::ReturnObject(self.variables(me)?)),
            "getGenericReturnType" | "getGenericParameterTypes" => {
                let raw = sig_param_descs(sig);
                let parsed = self.member_signature(me).and_then(|s| Parser::new(&s).method());
                Some(Outcome::ReturnObject(if name == "getGenericReturnType" {
                    let ret = parsed.map_or_else(|| Sig::Class(sig_return_desc(sig)), |p| p.2);
                    self.make_type(&ret, me)?
                } else {
                    // Los parámetros sintéticos no están en la firma genérica.
                    let list = parsed.map(|p| p.1).filter(|p| p.len() == raw.len()).unwrap_or_else(|| raw.into_iter().map(Sig::Class).collect());
                    self.type_array(&list, me)?
                }))
            }
            "getParameterAnnotations" => {
                let count = sig_param_descs(sig).len();
                let mut sets = self.class_meta(class).and_then(|m| m.ann.parameters.iter().find(|p| p.0 == *mname && p.1 == *sig).map(|p| p.2.clone())).unwrap_or_default();
                while sets.len() < count { sets.insert(0, vec![]); }
                let arr = self.alloc_array("[[Ljava/lang/annotation/Annotation;", sets.len())?;
                for (i, set) in sets.iter().enumerate() {
                    let list: Vec<Annotation> = set.iter().filter(|a| a.visibility == 1).cloned().collect();
                    let h = self.annotation_array(&list)?;
                    self.array_set_at(arr, i, h as u64)?;
                }
                Some(Outcome::ReturnObject(arr))
            }
            "getExceptionTypes" => {
                let ann = self.member_annotations(me);
                let list: Vec<String> = match system(&ann, "Throws", "value") {
                    Some(Av::Array(v)) => v.iter().filter_map(|t| match t { Av::Plain(Ev::Type(t)) => Some(t.clone()), _ => None }).collect(),
                    _ => vec![],
                };
                Some(self.class_list(&list)?)
            }
            _ => None,
        })
    }

    fn field_call(&mut self, me: &Member, args: &[u32], name: &str) -> Result<Option<Outcome>, VmError> {
        let Member::Field(class, fname, ty) = me else { return Ok(None) };
        let flags = self.classes.get(class).and_then(|i| i.static_fields.iter().chain(&i.instance_fields)
            .find(|f| f.name == *fname && f.type_desc == *ty)).map_or(1, |f| f.access_flags);
        let target = args.get(1).copied().unwrap_or(0);
        let wide = matches!(ty.as_str(), "J" | "D");
        Ok(match name {
            "getModifiers" => Some(Outcome::ReturnInt((flags & 0xdf) as i32)),
            "isSynthetic" => Some(Outcome::ReturnInt((flags & 0x1000 != 0) as i32)),
            "isEnumConstant" => Some(Outcome::ReturnInt((flags & 0x4000 != 0) as i32)),
            "getGenericType" => {
                let t = self.member_signature(me).and_then(|s| Parser::new(&s).ty()).unwrap_or_else(|| Sig::Class(ty.clone()));
                Some(Outcome::ReturnObject(self.make_type(&t, me)?))
            }
            "get" | "getLong" | "getDouble" if wide => {
                if self.field_is_static(class, fname, ty) { self.ensure_initialized(class)?; }
                let v = self.field_read_wide(class, fname, ty, target, 0)?;
                Some(if name == "get" { self.box_outcome(Outcome::ReturnWide(v), ty) } else { Outcome::ReturnWide(v) })
            }
            "set" | "setLong" | "setDouble" if wide => {
                let v = if name == "set" {
                    let w = self.unpack_reflect_args(std::slice::from_ref(ty), &[args.get(2).copied().unwrap_or(0)]);
                    wide_arg(&w, 0)
                } else { wide_arg(args, 2) };
                self.field_write_wide(class, fname, ty, target, v, 0)?;
                Some(Outcome::ReturnVoid)
            }
            _ => {
                if (name.starts_with("get") || name.starts_with("set")) && args.len() > 1 && self.field_is_static(class, fname, ty) {
                    self.ensure_initialized(class)?;
                }
                None
            }
        })
    }

    /// Reflexión del perfil Android 17; None deja paso a la implementación común.
    pub(crate) fn reflect_call(&mut self, args: &[u32], _sig: &str, name: &str) -> Reply {
        if self.api_profile != crate::profile::ApiProfile::Android17 { return None; }
        let recv = *args.first()?;
        let r = match self.member_of(recv) {
            Some(m) => {
                if let Some(r) = self.annotated_call(&m, args, name) { return Some(r); }
                match &m {
                    Member::Class(d) => self.class_call(d, name),
                    Member::Method(..) => self.method_call(&m, name),
                    Member::Field(..) => self.field_call(&m, args, name),
                }
            }
            None => {
                let class = self.object_class(recv)?.to_string();
                if !matches!(class.as_str(), PARAM | VAR | WILD | GARR) { return None; }
                self.type_call(&class, args, name)
            }
        };
        r.transpose()
    }

    /// Resultado de una llamada como objeto: los primitivos, en su caja.
    pub(crate) fn box_outcome(&mut self, r: Outcome, ty: &str) -> Outcome {
        if self.api_profile != crate::profile::ApiProfile::Android17 { return r; }
        let kind = match (&r, ty) {
            (Outcome::ReturnVoid, _) => return Outcome::ReturnObject(0),
            (Outcome::ReturnWide(v), "J") => ("Ljava/lang/Long;", ObjectKind::BoxedLong(*v)),
            (Outcome::ReturnWide(v), "D") => ("Ljava/lang/Double;", ObjectKind::BoxedDouble(*v as u64)),
            (Outcome::ReturnInt(v), "Z" | "B" | "S" | "C" | "I" | "F") => return Outcome::ReturnObject(self.box_for_type(*v as u32, ty)),
            _ => return r,
        };
        Outcome::ReturnObject(self.push_object(Object { class: kind.0.into(), fields: Default::default(), kind: kind.1, marked: false }))
    }

    /// Llamada a un `Proxy`: con argumentos y resultado en caja. Un
    /// manejador 0 es una anotación, que responde con sus valores.
    pub(crate) fn proxy_call(&mut self, me: u32, handler: u32, class: &str, name: &str, sig: &str, args: &[u32]) -> Reply {
        let ret = sig_return_desc(sig);
        if handler == 0 {
            if matches!(name, "hashCode" | "equals" | "toString" | "getClass") { return None; }
            if name == "annotationType" {
                let Some(ObjectKind::RustProxy { interfaces, .. }) = self.object(me).map(|o| &o.kind) else { return None };
                return Some(Ok(Outcome::ReturnObject(interfaces[0])));
            }
            let v = self.obj_field(me, VALUES, name, &ret);
            return Some(Ok(match ret.as_str() {
                "J" | "D" => Outcome::ReturnWide(((self.obj_field(me, VALUES, &format!("{name}#hi"), &ret) as u64) << 32 | v as u64) as i64),
                "Z" | "B" | "S" | "C" | "I" | "F" => Outcome::ReturnInt(v as i32),
                _ => Outcome::ReturnObject(v),
            }));
        }
        // getClass, wait y notify son finales; los otros tres van al manejador.
        if matches!(name, "getClass" | "wait" | "notify" | "notifyAll" | "<init>") { return None; }
        let declaring = if matches!(name, "hashCode" | "equals" | "toString") { OBJ.to_string() }
            else { self.find_method_declaring(class, name, sig).map_or_else(|| class.to_string(), |(d, _)| d.to_string()) };
        Some((|| {
            let method = self.alloc_reflect_method(&declaring, name, sig, false);
            let params = sig_param_descs(sig);
            let list = if params.is_empty() { 0 } else { self.alloc_array("[Ljava/lang/Object;", params.len())? };
            let mut at = 1;
            for (i, ty) in params.iter().enumerate() {
                let word = args.get(at).copied().unwrap_or(0);
                let o = match ty.as_str() {
                    "J" | "D" => { at += 1; Outcome::ReturnWide(wide_arg(args, at - 1)) }
                    "Z" | "B" | "S" | "C" | "I" | "F" => Outcome::ReturnInt(word as i32),
                    _ => Outcome::ReturnObject(word),
                };
                at += 1;
                if let Outcome::ReturnObject(h) = self.box_outcome(o, ty) { self.array_set_at(list, i, h as u64)?; }
            }
            let r = self.call_instance(handler, "invoke",
                "(Ljava/lang/Object;Ljava/lang/reflect/Method;[Ljava/lang/Object;)Ljava/lang/Object;", &[handler, me, method, list])?;
            let Outcome::ReturnObject(h) = r else { return Ok(r) };
            let words = self.unpack_reflect_args(std::slice::from_ref(&ret), &[h]);
            Ok(match ret.as_str() {
                "V" => Outcome::ReturnVoid,
                "J" | "D" => Outcome::ReturnWide(wide_arg(&words, 0)),
                "Z" | "B" | "S" | "C" | "I" | "F" => Outcome::ReturnInt(words[0] as i32),
                _ => Outcome::ReturnObject(h),
            })
        })())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_signatures() {
        let ty = |s: &str| Parser::new(s).ty().unwrap();
        assert_eq!(ty("[Ljava/lang/String;"), Sig::Class("[Ljava/lang/String;".into()));
        assert_eq!(ty("Ljava/util/Map<TK;+Ljava/lang/Number;>;"), Sig::Param {
            raw: "Ljava/util/Map;".into(), owner: None,
            args: vec![Sig::Var("K".into()), Sig::Wild { upper: Some(Box::new(Sig::Class("Ljava/lang/Number;".into()))), lower: None }],
        });
        let Sig::Param { raw, owner, args } = ty("La/B<TT;>.C;") else { panic!() };
        assert_eq!((raw.as_str(), args.len()), ("La/B$C;", 0));
        assert!(matches!(owner.as_deref(), Some(Sig::Param { .. })));
        let (f, p, r) = Parser::new("<T::Ljava/lang/Runnable;>(I[TT;)TT;").method().unwrap();
        assert_eq!((f.len(), f[0].1.len(), p.len(), r), (1, 1, 2, Sig::Var("T".into())));
        // Firmas rotas: sin resultado, no un bloqueo ni un fallo.
        for bad in ["", "L", "Lx<", "Lx<TT;", "<T:", &"[".repeat(500)] { assert!(Parser::new(bad).ty().is_none()); }
    }

    #[test]
    fn array_primitives_by_value() {
        let w = Vm::widen_bits;
        assert_eq!(w("D", 25.5f64.to_bits(), "D"), Some(25.5f64.to_bits()));
        assert_eq!(w("I", -3i32 as u32 as u64, "J"), Some(-3i64 as u64));
        assert_eq!(w("I", 7, "D"), Some(7f64.to_bits()));
        assert_eq!(w("F", 1.5f32.to_bits() as u64, "D"), Some(1.5f64.to_bits()));
        assert_eq!(w("C", 65, "I"), Some(65));
        for (from, to) in [("C", "S"), ("J", "I"), ("D", "F"), ("Z", "I"), ("I", "Z"), ("I", "C")] {
            assert_eq!(w(from, 1, to), None, "{from}->{to}");
        }
    }

    #[test]
    fn framework_generics() {
        let (flags, sig) = api_generic("Ljava/util/List;").unwrap();
        assert!(flags & 0x200 != 0);
        assert!(sig.unwrap().starts_with("<E:"));
    }
}
