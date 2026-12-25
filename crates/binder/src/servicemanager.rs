//! In-process service manager.
//!
//! Maps service names to exported binder handles, mirroring
//! `servicemanager`'s `add_service`/`check_service`/`list_service`.

use std::collections::HashMap;

use crate::{Binder, BinderDriver};

/// The Android service manager: a name -> exported-handle registry backed
/// by a binder driver.
#[derive(Debug)]
pub struct ServiceManager {
    driver: BinderDriver,
    services: HashMap<String, u32>, // name -> exported handle
}

impl Default for ServiceManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ServiceManager {
    pub fn new() -> Self {
        Self {
            driver: BinderDriver::new(),
            services: HashMap::new(),
        }
    }

    pub fn driver(&mut self) -> &mut BinderDriver {
        &mut self.driver
    }

    pub fn driver_ref(&self) -> &BinderDriver {
        &self.driver
    }

    /// Register a local binder as a service, returning the exported handle
    /// clients use to reach it.
    pub fn add_service(&mut self, name: &str, binder: Box<dyn Binder>) -> u32 {
        let handle = self.driver.register_local(binder);
        self.services.insert(name.to_string(), handle);
        handle
    }

    /// Look up a previously added service, returning its exported handle.
    pub fn check_service(&self, name: &str) -> Option<u32> {
        self.services.get(name).copied()
    }

    /// Look up a service by name (the `SVC_MGR_GET_SERVICE` transaction
    /// code), returning its exported handle. Mirrors `check_service` in this
    /// in-process model; kept as a distinct method for protocol parity with
    /// the real `servicemanager`.
    pub fn get_service(&self, name: &str) -> Option<u32> {
        self.check_service(name)
    }

    /// Return every registered service name.
    pub fn list_service(&self) -> Vec<String> {
        self.services.keys().cloned().collect()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.services.contains_key(name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceManagerError {
    AlreadyExists,
    NotFound,
}

impl ServiceManager {
    /// Add a service, failing if a service with that name already exists.
    pub fn add_service_unique(
        &mut self,
        name: &str,
        binder: Box<dyn Binder>,
    ) -> Result<u32, ServiceManagerError> {
        if self.services.contains_key(name) {
            return Err(ServiceManagerError::AlreadyExists);
        }
        Ok(self.add_service(name, binder))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BinderError;

    struct EchoService;
    impl Binder for EchoService {
        fn on_transact(
            &mut self,
            _code: u32,
            data: &[u8],
            reply: &mut Vec<u8>,
        ) -> Result<(), BinderError> {
            reply.extend_from_slice(data);
            Ok(())
        }
    }

    #[test]
    fn add_then_check_service_returns_handle() {
        let mut sm = ServiceManager::new();
        let h = sm.add_service("power", Box::new(EchoService));
        assert_eq!(sm.check_service("power"), Some(h));
        assert_eq!(sm.check_service("unknown"), None);
        assert!(sm.contains("power"));
        assert!(!sm.contains("unknown"));
    }

    #[test]
    fn check_service_handle_routes_through_driver() {
        let mut sm = ServiceManager::new();
        let h = sm.add_service("vibrator", Box::new(EchoService));
        let mut reply = Vec::new();
        sm.driver().transact(h, 7, b"buzz", &mut reply).unwrap();
        assert_eq!(reply, b"buzz");
    }

    #[test]
    fn list_service_returns_registered_names() {
        let mut sm = ServiceManager::new();
        sm.add_service("a", Box::new(EchoService));
        sm.add_service("b", Box::new(EchoService));
        let mut list = sm.list_service();
        list.sort();
        assert_eq!(list, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn add_service_unique_rejects_duplicates() {
        let mut sm = ServiceManager::new();
        sm.add_service("dup", Box::new(EchoService));
        assert!(matches!(
            sm.add_service_unique("dup", Box::new(EchoService)),
            Err(ServiceManagerError::AlreadyExists)
        ));
    }

    #[test]
    fn get_service_returns_registered_handle() {
        let mut sm = ServiceManager::new();
        let h = sm.add_service("power", Box::new(EchoService));
        assert_eq!(sm.get_service("power"), Some(h));
        assert_eq!(sm.get_service("unknown"), None);
    }
}
