//! Número de serie del dispositivo. ASTEROID se pone el suyo al estrenarse,
//! al azar: no copia el de ningún aparato.
use crate::*;

const PRIVILEGED: &str = "android.permission.READ_PRIVILEGED_PHONE_STATE";

impl Vm {
    /// Desde Android 10 el número de serie solo lo ven los servicios del
    /// sistema: aquí, quien gestiona cuentas y pide ese permiso.
    pub fn set_serial_reader(&mut self, package: &str, permissions: &[String]) {
        let manages = self.authenticators.get(package).is_some_and(|a| !a.is_empty());
        if manages && permissions.iter().any(|p| p == PRIVILEGED) { self.serial_readers.insert(package.to_string()); }
        else { self.serial_readers.remove(package); }
    }

    fn device_serial(&self) -> std::io::Result<String> {
        let file = self.data_root().join("numero-de-serie");
        if let Ok(s) = std::fs::read_to_string(&file) {
            let s = s.trim();
            if s.len() >= 8 && s.bytes().all(|b| b.is_ascii_alphanumeric()) { return Ok(s.to_string()); }
        }
        let serial = format!("ASTR{}", crypto::os_random(6).iter().map(|b| format!("{b:02X}")).collect::<String>());
        accounts17::write_private(&file, serial.as_bytes())?;
        Ok(serial)
    }

    pub(crate) fn get_serial(&mut self) -> Result<Outcome, VmError> {
        if !self.package_name.as_ref().is_some_and(|p| self.serial_readers.contains(p)) {
            return Err(VmError::Throw("Ljava/lang/SecurityException;".into(), format!("getSerial: The user does not meet the requirements to access device identifiers ({PRIVILEGED}).")));
        }
        let s = self.device_serial().map_err(|e| VmError::Io(e.to_string()))?;
        Ok(Outcome::ReturnObject(self.alloc_string(&s)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_numero_de_serie_es_fijo_y_solo_del_sistema() {
        let mut vm = Vm::empty();
        let dir = std::env::temp_dir().join(format!("a2-serie-{}", std::process::id()));
        vm.data_dir = Some(dir.clone());
        vm.package_name = Some("app".into());
        assert!(vm.get_serial().is_err());
        vm.set_serial_reader("app", &[PRIVILEGED.to_string()]);
        assert!(vm.get_serial().is_err());
        let first = vm.device_serial().unwrap();
        assert_eq!(first.len(), 16);
        assert_eq!(vm.device_serial().unwrap(), first);
        let _ = std::fs::remove_dir_all(dir);
    }
}
