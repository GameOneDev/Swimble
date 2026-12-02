//! `swimble.ui` — Declarative `sui/1` trees in UI slots and plugin windows. **STUB**.
//!
//! # Contract
//! * Every call needs `SWIMBLE_CAP_UI`. Slots are parsed with
//!   `ui_tree::UiSlot::parse` (unknown → `SWIMBLE_INVALID_ARG`); per-connection
//!   slots must name a connection visible to the plugin.
//! * `set_tree` validates with `ui_tree::validate_document`, stores the tree
//!   per (plugin, slot) and forwards the complete JSON to
//!   `PluginUiDelegate::ui_tree_changed(plugin_key, slot, json)`.
//!   `patch_tree` = `validate_patch` + `apply_patch` on the stored tree, then
//!   the same forward. `clear_tree` forwards an empty string.
//! * `open_window`/`close_window` → delegate `open_window`/`close_window`.
//! * Swift reports interaction through `PluginManagerFfi::ui_event` →
//!   [`ui_event`] → `SWIMBLE_EV_UI` to the owning plugin on plugin-main.
//! * On detach, [`clear_plugin`] removes every tree of the plugin.
//! * [`snapshot`] returns every stored tree of a plugin, so Swift can render
//!   trees pushed before its delegate or view existed
//!   (`PluginManagerFfi::ui_snapshot`).
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{SwimbleUiV1, SWIMBLE_SERVICE_UI, SWIMBLE_SERVICE_UI_VERSION};
use crate::plugin_host::ext::HostInstance;
use crate::plugin_host::HostError;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_UI;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_UI_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleUiV1> {
    None
}

/// Route a UI interaction from Swift to the owning plugin. **STUB**.
pub fn ui_event(plugin_key: &str, json: &str) -> Result<(), HostError> {
    let _ = (plugin_key, json);
    Err(HostError::Unimplemented("ui::ui_event"))
}

/// Every stored `(slot, json)` of a plugin. **STUB**: empty.
pub fn snapshot(plugin_key: &str) -> Vec<(String, String)> {
    let _ = plugin_key;
    Vec::new()
}

/// Drop every stored tree of a detached plugin and tell Swift. **STUB**: no-op.
pub fn clear_plugin(instance: &HostInstance) {
    let _ = instance;
}
