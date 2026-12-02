//! `swimble.notify` — User notifications. **STUB**.
//!
//! # Contract
//! * Needs `SWIMBLE_CAP_NOTIFY`; at most 10 per minute per plugin.
//! * `post` validates `{"id"?,"title","body","sound","conn"?}` and calls
//!   `PluginUiDelegate::post_notification(plugin_key, json)`; `withdraw` calls
//!   it with `{"id":..,"withdraw":true}`.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimbleNotifyV1, SWIMBLE_SERVICE_NOTIFY, SWIMBLE_SERVICE_NOTIFY_VERSION,
};

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_NOTIFY;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_NOTIFY_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleNotifyV1> {
    None
}
