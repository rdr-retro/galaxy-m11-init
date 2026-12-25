//! Binder protocol constants (mirroring `binder.h` / `binder_ioctl`).
//!
//! The full constant table is declared here as public API even where the
//! current driver model only exercises a subset; the rest is ready for the
//! VM `transact` integration and the kernel-command translation layer.
#![allow(dead_code)]

/// Binder driver commands issued from userspace to the kernel driver.
pub const BC_TRANSACTION: u32 = 0;
pub const BC_RELEASE: u32 = 1;
pub const BC_ACQUIRE: u32 = 2;
pub const BC_REQUEST_DEATH_NOTIFICATION: u32 = 3;
pub const BC_CLEAR_DEATH_NOTIFICATION: u32 = 4;
pub const BC_DEAD_BINDER_DONE: u32 = 5;

/// Binder driver replies issued from the kernel driver to userspace.
pub const BR_OKAY: u32 = 0x784f;      // 'xO'
pub const BR_ERROR: u32 = 0x7252;     // 'rR'
pub const BR_TRANSACTION: u32 = 0x7258; // 'rX'
pub const BR_REPLY: u32 = 0x7259;     // 'rY'
pub const BR_ACQUIRE_RESULT: u32 = 0x7250; // 'rP'
pub const BR_DEAD_REPLY: u32 = 0x7253;   // 'rS'
pub const BR_TRANSACTION_COMPLETE: u32 = 0x7254; // 'rT'
pub const BR_DEAD_BINDER: u32 = 0x7255;     // 'rU'

/// Flat binder object types.
pub const BINDER_TYPE_BINDER: u32 = 1;
pub const BINDER_TYPE_HANDLE: u32 = 2;
pub const BINDER_TYPE_WEAK_BINDER: u32 = 3;
pub const BINDER_TYPE_WEAK_HANDLE: u32 = 4;
pub const BINDER_TYPE_FD: u32 = 6;

/// Service manager transaction codes.
pub const SVC_MGR_ADD_SERVICE: u32 = 1;
pub const SVC_MGR_CHECK_SERVICE: u32 = 2;
pub const SVC_MGR_LIST_SERVICE: u32 = 3;
pub const SVC_MGR_GET_SERVICE: u32 = 4;
pub const SVC_MGR_CHECK_SERVICE_WITH_PID: u32 = 11;

/// Serialized size of a `flat_binder_object` (5 little-endian u32).
pub const FLAT_BINDER_OBJECT_SIZE: usize = 20;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_constants() {
        assert_eq!(BC_TRANSACTION, 0);
        assert_eq!(BR_OKAY, 0x784f);
        assert_eq!(BR_TRANSACTION, 0x7258);
        assert_eq!(BR_REPLY, 0x7259);
        assert_eq!(BINDER_TYPE_BINDER, 1);
        assert_eq!(BINDER_TYPE_HANDLE, 2);
        assert_eq!(SVC_MGR_ADD_SERVICE, 1);
        assert_eq!(SVC_MGR_CHECK_SERVICE, 2);
        assert_eq!(FLAT_BINDER_OBJECT_SIZE, 20);
    }
}
