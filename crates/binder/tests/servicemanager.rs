use asteroid_binder::{Binder, BinderError, ServiceManager, ServiceManagerError};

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
