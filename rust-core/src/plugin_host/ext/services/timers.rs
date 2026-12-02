//! `swimble.timers` — One-shot/repeating timers delivered on plugin-main. **STUB**.
//!
//! # Contract
//! * No capability needed. Interval ≥ 10 ms (else `SWIMBLE_INVALID_ARG`),
//!   at most 64 live timers per plugin (`SWIMBLE_BUSY`).
//! * A single timer thread posts `SWIMBLE_EV_TIMER` jobs to plugin-main;
//!   `cancel` guarantees no TIMER event for that id is delivered afterwards
//!   (check a cancelled set on plugin-main before delivering).
//! * [`cancel_all`] runs on detach.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimbleTimersV1, SWIMBLE_SERVICE_TIMERS, SWIMBLE_SERVICE_TIMERS_VERSION,
};
use crate::plugin_host::ext::HostInstance;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_TIMERS;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_TIMERS_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleTimersV1> {
    None
}

/// Cancel every timer of a plugin (detach). **STUB**: no-op.
pub fn cancel_all(instance: &HostInstance) {
    let _ = instance;
}
