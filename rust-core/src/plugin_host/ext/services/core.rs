//! `swimble.core` — Process-level information and URL opening. **STUB**.
//!
//! # Contract
//! * `get_info` → JSON `{"app_version","abi","bundle_dir","data_dir","plugin_key","plugin_id","platform"}`
//!   via [`info_json`]; `bundle_dir` is the directory of the loaded library
//!   (extracted bundle root for installed `.mumble_plugin`s), `data_dir` is
//!   `<data>/PluginData/<plugin_key>/`, created on first request.
//! * `open_url` needs `SWIMBLE_CAP_OPEN_URL`; only `http`, `https` and
//!   `mailto` (see `ui_tree::is_allowed_url`) are forwarded to
//!   `PluginUiDelegate::open_url`, others are `SWIMBLE_INVALID_ARG`.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimbleCoreV1, SWIMBLE_SERVICE_CORE, SWIMBLE_SERVICE_CORE_VERSION,
};
use crate::plugin_host::ext::HostInstance;
use crate::plugin_host::HostError;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_CORE;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_CORE_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleCoreV1> {
    None
}

/// JSON for `get_info`. **STUB**.
pub fn info_json(instance: &HostInstance) -> Result<String, HostError> {
    let _ = instance;
    Err(HostError::Unimplemented("core::info_json"))
}
