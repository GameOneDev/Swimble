//! `swimble.permissions` — Capability queries and requests. **STUB**.
//!
//! # Contract
//! * `query` returns `HostInstance::granted_caps()` (no capability needed).
//! * `request` asks Swift via `PluginUiDelegate::request_permissions(plugin_key,
//!   request, caps, reason)`; Swift answers with
//!   `PluginManagerFfi::permission_result(plugin_key, request, granted)`, which
//!   persists the grants (record + `PluginManager::set_grants`) and delivers
//!   [`permission_result`] as `SWIMBLE_EV_PERMISSION`.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimblePermissionsV1, SWIMBLE_SERVICE_PERMISSIONS, SWIMBLE_SERVICE_PERMISSIONS_VERSION,
};
use crate::plugin_host::HostError;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_PERMISSIONS;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_PERMISSIONS_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimblePermissionsV1> {
    None
}

/// Deliver the outcome of a capability request. **STUB**.
pub fn permission_result(plugin_key: &str, request: u64, granted: u64) -> Result<(), HostError> {
    let _ = (plugin_key, request, granted);
    Err(HostError::Unimplemented("permissions::permission_result"))
}
