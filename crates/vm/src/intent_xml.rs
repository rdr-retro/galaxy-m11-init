//! `Intent.parseIntent`: la etiqueta `<intent>` de los menús de preferencias
//! (con ella abre Ajustes las pantallas de otras apps).
use super::*;

const INTENT: &str = "Landroid/content/Intent;";
const STRING: &str = "Ljava/lang/String;";
const OBJECT_SETTER: &str = "(Ljava/lang/String;)Landroid/content/Intent;";

impl Vm {
    pub(crate) fn intent_xml_call(&mut self, declaring: &str, args: &[u32], name: &str) -> Option<Result<Outcome, VmError>> {
        if declaring != INTENT || name != "parseIntent" { return None; }
        let [res, parser, _] = *args else { return None };
        let kept = self.extra_gc_roots.len();
        let intent = self.parse_intent(res, parser);
        self.extra_gc_roots.truncate(kept);
        Some(intent.map(Outcome::ReturnObject))
    }

    /// Un atributo de la etiqueta en curso, con sus recursos ya leídos.
    fn tag_text(&mut self, res: u32, parser: u32, name: &str) -> Result<Option<String>, VmError> {
        let class = self.object_class(parser).unwrap_or("").to_string();
        let i = self.obj_field(parser, &class, "xml:index", "I");
        for j in 0..self.obj_field(parser, &class, &format!("xml:ev{i}:attrcount"), "I") {
            let field = |vm: &Vm, what: &str, ty| vm.obj_field(parser, &class, &format!("xml:ev{i}:attr{j}:{what}"), ty);
            if self.string_value(field(self, "name", STRING)) != Some(name) { continue; }
            let (kind, data) = (field(self, "datatype", "I"), field(self, "data", "I"));
            let mut text = field(self, "value", STRING);
            if kind == 1 && data != 0 {
                let Outcome::ReturnObject(h) = self.call_instance(res, "getString", "(I)Ljava/lang/String;", &[res, data])? else { return Ok(None) };
                text = h;
            }
            return Ok(self.string_value(text).map(str::to_string));
        }
        Ok(None)
    }

    fn parse_intent(&mut self, res: u32, parser: u32) -> Result<u32, VmError> {
        let intent = self.alloc_object(INTENT)?;
        self.extra_gc_roots.push(intent);
        self.call_instance(intent, "<init>", "()V", &[intent])?;
        for (attribute, setter) in [("action", "setAction"), ("mimeType", "setType")] {
            if let Some(text) = self.tag_text(res, parser, attribute)?.filter(|t| !t.is_empty()) {
                let h = self.alloc_string(&text);
                self.call_instance(intent, setter, OBJECT_SETTER, &[intent, h])?;
            }
        }
        if let Some(data) = self.tag_text(res, parser, "data")?.filter(|t| !t.is_empty()) {
            let h = self.alloc_string(&data);
            if let Outcome::ReturnObject(uri) = self.call_static("Landroid/net/Uri;", "parse", &[h])? {
                // Con setData se perdería el tipo.
                let kind = self.obj_field(intent, INTENT, "mType", STRING);
                self.call_instance(intent, "setDataAndType", "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;", &[intent, uri, kind])?;
            }
        }
        if let (Some(package), Some(class)) = (self.tag_text(res, parser, "targetPackage")?, self.tag_text(res, parser, "targetClass")?) {
            let (p, c) = (self.alloc_string(&package), self.alloc_string(&class));
            self.call_instance(intent, "setClassName", "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[intent, p, c])?;
        }
        // Hasta su etiqueta de cierre, con las categorías y los extras de dentro.
        let mut open = 1;
        while open > 0 {
            match self.call_instance(parser, "next", "()I", &[parser])? {
                Outcome::ReturnInt(2) => {
                    open += 1;
                    let tag = match self.call_instance(parser, "getName", "()Ljava/lang/String;", &[parser])? {
                        Outcome::ReturnObject(h) => self.string_value(h).unwrap_or("").to_string(),
                        _ => String::new(),
                    };
                    let Some(key) = self.tag_text(res, parser, "name")? else { continue };
                    let k = self.alloc_string(&key);
                    if tag == "category" {
                        self.call_instance(intent, "addCategory", OBJECT_SETTER, &[intent, k])?;
                    } else if tag == "extra" {
                        let value = self.tag_text(res, parser, "value")?.unwrap_or_default();
                        let v = self.alloc_string(&value);
                        self.call_instance(intent, "putExtra", "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[intent, k, v])?;
                    }
                }
                Outcome::ReturnInt(3) => open -= 1,
                Outcome::ReturnInt(1) => break,
                _ => {}
            }
        }
        Ok(intent)
    }
}
