//! Android Binder IPC driver and service manager.
//!
//! In-process model of the binder kernel driver (Phase 4 of the Android
//! 2.0 -> Rust port). Threads issue `BC_TRANSACTION` and receive
//! `BR_REPLY`/`BR_ERROR`/`BR_DEAD_REPLY`. A local object (`BBinder`)
//! handles `on_transact`; the driver maps exported handles to local
//! objects so a client can `transact` to a service. A `ServiceManager`
//! maps service names to exported handles.

mod driver;
mod parcel;
mod protocol;
mod servicemanager;

pub use driver::{Binder, BinderDriver, BinderError, flat_local, flat_proxy};
pub use parcel::{FlatBinderObject, Parcel, ParcelError};
pub use protocol::{
    BINDER_TYPE_BINDER, BINDER_TYPE_HANDLE, BC_TRANSACTION, BR_DEAD_REPLY, BR_ERROR, BR_OKAY,
    BR_REPLY, BR_TRANSACTION, FLAT_BINDER_OBJECT_SIZE, SVC_MGR_ADD_SERVICE, SVC_MGR_CHECK_SERVICE,
    SVC_MGR_GET_SERVICE, SVC_MGR_LIST_SERVICE,
};
pub use servicemanager::{ServiceManager, ServiceManagerError};
