//! `swimble.settings` — Schema-driven plugin settings and Keychain secrets. **STUB**.
//!
//! # Contract
//! * Values persist in `<data_dir>/settings.json` per plugin; `register_schema`
//!   validates the schema and forwards it to Swift for the native settings
//!   page (rendered under slot `settings` below any custom tree).
//! * `get` returns the stored value or the schema default
//!   (`SWIMBLE_NOT_FOUND` for unknown keys once a schema exists).
//! * Secrets (`SWIMBLE_CAP_SECRETS`) go through `PluginUiDelegate::keychain_get/
//!   keychain_set` with service `"Swimble Plugin <plugin_key>"`; documented as
//!   not isolated between plugins.
//! * User edits from Swift arrive via [`settings_changed`] →
//!   `SWIMBLE_EV_SETTINGS_CHANGED`.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimbleSettingsV1, SWIMBLE_SERVICE_SETTINGS, SWIMBLE_SERVICE_SETTINGS_VERSION,
};
use crate::plugin_host::HostError;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_SETTINGS;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_SETTINGS_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleSettingsV1> {
    None
}

/// Swift changed settings of a plugin. **STUB**.
pub fn settings_changed(plugin_key: &str, keys: Vec<String>) -> Result<(), HostError> {
    let _ = (plugin_key, keys);
    Err(HostError::Unimplemented("settings::settings_changed"))
}
