//! `swimble.shortcuts` — Plugin actions bindable in Swimble's Shortcuts settings. **STUB**.
//!
//! # Contract
//! * Needs `SWIMBLE_CAP_SHORTCUTS`. `declare` validates
//!   `[{"id","label","hold"}]` and forwards it to Swift
//!   (`PluginUiDelegate::plugins_changed` + shortcut list) — Swift owns the
//!   bindings (GlobalPTT); plugins never see raw keys.
//! * Presses arrive via `PluginManagerFfi::shortcut_pressed` →
//!   [`shortcut_pressed`] → `SWIMBLE_EV_SHORTCUT`.
//! * Swift pushes the user's current bindings with
//!   `PluginManagerFfi::set_shortcut_bindings` → [`set_bindings`]
//!   (`{"action_id":"⌥F5"|null}`); `get_bindings` returns the stored JSON.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimbleShortcutsV1, SWIMBLE_SERVICE_SHORTCUTS, SWIMBLE_SERVICE_SHORTCUTS_VERSION,
};
use crate::plugin_host::HostError;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_SHORTCUTS;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_SHORTCUTS_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleShortcutsV1> {
    None
}

/// Store the user's bindings for a plugin's actions (from Swift). **STUB**.
pub fn set_bindings(plugin_key: &str, json: &str) -> Result<(), HostError> {
    let _ = (plugin_key, json);
    Err(HostError::Unimplemented("shortcuts::set_bindings"))
}

/// Deliver a bound shortcut press/release. **STUB**.
pub fn shortcut_pressed(plugin_key: &str, action: &str, pressed: bool) -> Result<(), HostError> {
    let _ = (plugin_key, action, pressed);
    Err(HostError::Unimplemented("shortcuts::shortcut_pressed"))
}
