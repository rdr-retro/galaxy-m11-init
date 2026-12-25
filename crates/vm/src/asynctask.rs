//! Resultado y estado de `android.os.AsyncTask`: `get()` espera a que acabe
//! `doInBackground`, desde cualquier hilo, y `getStatus()` dice cómo va.
//! Con el `get()` que devolvía null, una app creía que su tarea no había
//! producido nada y seguía con un puntero nulo.
use crate::{Outcome, Vm, VmError};

const TASK: &str = "Landroid/os/AsyncTask;";
const STATUS: &str = "Landroid/os/AsyncTask$Status;";
const OBJ: &str = "Ljava/lang/Object;";
const STATE: &str = "a2:state";
const RUNNING: u32 = 1;
const DONE: u32 = 2;
const FAILED: u32 = 3;
pub(crate) const STATUSES: [&str; 3] = ["PENDING", "RUNNING", "FINISHED"];

impl Vm {
    pub(crate) fn async_started(&mut self, task: u32) { self.set_obj_field(task, TASK, STATE, "I", RUNNING); }

    /// `doInBackground` terminó: guarda lo que devolvió o lanzó.
    pub(crate) fn async_result(&mut self, task: u32, r: &Result<Outcome, VmError>) {
        let (state, h) = match r {
            Ok(Outcome::ReturnObject(h)) => (DONE, *h),
            Ok(_) => (DONE, 0),
            Err(VmError::UncaughtException(h)) => (FAILED, *h),
            Err(_) => (FAILED, 0),
        };
        self.set_obj_field(task, TASK, "a2:result", OBJ, h);
        self.set_obj_field(task, TASK, STATE, "I", state);
        self.wake_polls(task);
    }

    pub(crate) fn async_get(&mut self, task: u32, sig: &str, args: &[u32]) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let until = if sig.starts_with("(J") { self.timeout_deadline(a(1), a(2), a(3)) } else { None };
        let thrown = |class: &str| VmError::Throw(format!("Ljava/util/concurrent/{class};"), String::new());
        let over = |vm: &Vm| vm.obj_field(task, TASK, STATE, "I") >= DONE || vm.obj_field(task, TASK, "mCancelled", "Z") != 0;
        if !over(self) && !self.interruptible_wait_on(task, until, |vm| over(vm))? { return Err(thrown("TimeoutException")); }
        if self.obj_field(task, TASK, "mCancelled", "Z") != 0 { return Err(thrown("CancellationException")); }
        let h = self.obj_field(task, TASK, "a2:result", OBJ);
        if self.obj_field(task, TASK, STATE, "I") == FAILED {
            let e = self.alloc_object("Ljava/util/concurrent/ExecutionException;")?;
            self.call_instance(e, "<init>", "(Ljava/lang/Throwable;)V", &[e, h])?;
            return Err(VmError::UncaughtException(e));
        }
        Ok(Outcome::ReturnObject(h))
    }

    /// FINISHED solo después de onPostExecute, como en Android.
    pub(crate) fn async_status(&self, task: u32) -> u32 {
        let name = if self.obj_field(task, TASK, "asteroid:finished", "Z") != 0 { "FINISHED" }
            else if self.obj_field(task, TASK, STATE, "I") != 0 { "RUNNING" } else { "PENDING" };
        self.statics.get(&(STATUS.into(), name.into(), STATUS.into())).copied().unwrap_or(0)
    }

    pub(crate) fn register_async_status(&mut self) {
        use crate::object::{FieldInfo, FieldMap, Object, ObjectKind};
        for (ordinal, name) in STATUSES.iter().enumerate() {
            if let Some(c) = self.classes.get_mut(STATUS) {
                c.static_fields.push(FieldInfo { name: name.to_string(), type_desc: STATUS.into(), access_flags: 0x4019 });
            }
            let label = self.alloc_string(name);
            let mut fields = FieldMap::default();
            fields.insert(("Ljava/lang/Enum;".into(), "name".into(), "Ljava/lang/String;".into()), label);
            fields.insert(("Ljava/lang/Enum;".into(), "ordinal".into(), "I".into()), ordinal as u32);
            let h = self.push_object(Object { class: STATUS.into(), fields, kind: ObjectKind::Ordinary, marked: false });
            self.statics.insert((STATUS.into(), name.to_string(), STATUS.into()), h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_devuelve_lo_que_produjo_la_tarea() {
        let _turn = crate::profile_turn();
        let mut vm = Vm::empty();
        vm.register_android_framework();
        let task = vm.alloc_object(TASK).unwrap();
        let text = vm.alloc_string("listo");
        let name = |vm: &Vm| { let s = vm.async_status(task); vm.string_value(vm.obj_field(s, "Ljava/lang/Enum;", "name", "Ljava/lang/String;")).unwrap_or("").to_string() };
        assert_eq!(name(&vm), "PENDING");
        vm.async_started(task);
        assert_eq!(name(&vm), "RUNNING");
        vm.async_result(task, &Ok(Outcome::ReturnObject(text)));
        assert!(matches!(vm.async_get(task, "()Ljava/lang/Object;", &[task]), Ok(Outcome::ReturnObject(h)) if h == text));
        vm.async_result(task, &Err(VmError::UncaughtException(0)));
        assert!(vm.async_get(task, "()Ljava/lang/Object;", &[task]).is_err());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn el_reloj_de_java_es_el_del_nucleo() {
        let vm = Vm::empty();
        let near = |a: i64, b: i64| (a - b).abs() < 1_000_000_000;
        assert!(near(vm.boot_instant.elapsed().as_nanos() as i64, vm.uptime_ns()));
    }
}
