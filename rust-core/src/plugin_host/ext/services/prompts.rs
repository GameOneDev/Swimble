//! `swimble.prompts` — Rate-limited native prompt sheets. **STUB**.
//!
//! # Contract
//! * Needs `SWIMBLE_CAP_PROMPTS`. At most one visible prompt per plugin and at
//!   most 5 per minute (`SWIMBLE_RATE_LIMITED`). Request ids are per-process
//!   unique `u64`s.
//! * `show` validates the JSON and calls `PluginUiDelegate::show_prompt(
//!   plugin_key, request, json)`; Swift titles it "‹Plugin› asks".
//! * Swift answers through `PluginManagerFfi::prompt_result` → [`prompt_result`]
//!   → `SWIMBLE_EV_PROMPT_RESULT`. `cancel` → delegate `cancel_prompt` and a
//!   `{"cancelled":true}` result.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimblePromptsV1, SWIMBLE_SERVICE_PROMPTS, SWIMBLE_SERVICE_PROMPTS_VERSION,
};
use crate::plugin_host::HostError;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_PROMPTS;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_PROMPTS_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimblePromptsV1> {
    None
}

/// Deliver a prompt answer from Swift. **STUB**.
pub fn prompt_result(plugin_key: &str, request: u64, json: &str) -> Result<(), HostError> {
    let _ = (plugin_key, request, json);
    Err(HostError::Unimplemented("prompts::prompt_result"))
}
