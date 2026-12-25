use asteroid_binder::{Binder, BinderDriver, BinderError};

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

struct FailService;
impl Binder for FailService {
    fn on_transact(
        &mut self,
        _code: u32,
        _data: &[u8],
        _reply: &mut Vec<u8>,
    ) -> Result<(), BinderError> {
        Err(BinderError::TransactionFailed("boom".into()))
    }
}

#[test]
fn register_and_transact_routes_to_local_binder() {
    let mut driver = BinderDriver::new();
    let handle = driver.register_local(Box::new(EchoService));
    let mut reply = Vec::new();
    driver.transact(handle, 42, b"hello", &mut reply).unwrap();
    assert_eq!(reply, b"hello");
}

#[test]
fn transact_bad_handle_errors() {
    let mut driver = BinderDriver::new();
    let mut reply = Vec::new();
    assert_eq!(
        driver.transact(999, 0, b"", &mut reply).unwrap_err(),
        BinderError::BadHandle
    );
}

#[test]
fn transact_binder_error_propagates() {
    let mut driver = BinderDriver::new();
    let handle = driver.register_local(Box::new(FailService));
    let mut reply = Vec::new();
    let err = driver.transact(handle, 0, b"", &mut reply).unwrap_err();
    assert!(matches!(err, BinderError::TransactionFailed(_)));
}

#[test]
fn multiple_services_independent_handles() {
    let mut driver = BinderDriver::new();
    let h1 = driver.register_local(Box::new(EchoService));
    let h2 = driver.register_local(Box::new(EchoService));
    assert_ne!(h1, h2);
    let mut r1 = Vec::new();
    driver.transact(h1, 0, b"one", &mut r1).unwrap();
    let mut r2 = Vec::new();
    driver.transact(h2, 0, b"two", &mut r2).unwrap();
    assert_eq!(r1, b"one");
    assert_eq!(r2, b"two");
}

#[test]
fn handle_for_cookie() {
    let mut driver = BinderDriver::new();
    // register_local consumes the binder; cookie isn't exposed directly,
    // so exercise via two distinct handles being independent.
    let h1 = driver.register_local(Box::new(EchoService));
    let h2 = driver.register_local(Box::new(EchoService));
    assert_ne!(h1, h2);
}
