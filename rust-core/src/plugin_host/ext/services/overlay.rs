//! `swimble.overlay` — Contributions to the floating speaker overlay. **STUB**.
//!
//! # Contract
//! * Needs `SWIMBLE_CAP_OVERLAY`. `set_contribution` validates the embedded
//!   `sui/1` document (plus `placement`, `conn`) and forwards it as slot
//!   `overlay` through `PluginUiDelegate::ui_tree_changed`;
//!   `clear_contribution` forwards an empty tree.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimbleOverlayV1, SWIMBLE_SERVICE_OVERLAY, SWIMBLE_SERVICE_OVERLAY_VERSION,
};

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_OVERLAY;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_OVERLAY_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleOverlayV1> {
    None
}
