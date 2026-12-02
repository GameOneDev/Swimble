//! `swimble.server_actions` — Murmur-checked server actions. **STUB**.
//!
//! # Contract
//! * Needs `SWIMBLE_CAP_SERVER_ACTIONS`. [`parse_action`] turns the JSON
//!   documented in the header into `connections::ServerAction`; `perform`
//!   allocates a request id, calls
//!   `HostConnection::perform_server_action(plugin_id, request, action)` and
//!   tells Swift which plugin acted (attribution). The connection later posts
//!   `HostEvent::ServerActionResult { plugin, request, .. }`, which the manager
//!   routes to that plugin only as `SWIMBLE_EV_SERVER_ACTION_RESULT`
//!   (`PermissionDenied` from Murmur → status `SWIMBLE_DENIED`; `query_users`
//!   replies carry `{"users":[...]}`). If `perform_server_action` returns
//!   `Err`, `perform` returns the error and no event follows.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::connections::ServerAction;
use crate::plugin_host::ext::abi::{
    SwimbleServerActionsV1, SWIMBLE_SERVICE_SERVER_ACTIONS, SWIMBLE_SERVICE_SERVER_ACTIONS_VERSION,
};
use crate::plugin_host::HostError;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_SERVER_ACTIONS;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_SERVER_ACTIONS_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleServerActionsV1> {
    None
}

/// Parse an action JSON. **STUB**.
pub fn parse_action(json: &str) -> Result<ServerAction, HostError> {
    let _ = json;
    Err(HostError::Unimplemented("server_actions::parse_action"))
}
