//! `swimble.connections` — Connection discovery and binding requests. **STUB**.
//!
//! # Contract
//! * Visibility follows the plugin's [`crate::plugin_host::binding::Binding`]:
//!   with `BoundConnection` only the bound id is listed/accessible (others are
//!   `SWIMBLE_NOT_FOUND`); `AllConnections` requires `SWIMBLE_CAP_MULTI_CONNECTION`.
//! * `get_bound`/`get_focused` read the binding and `ConnectionRegistry::focused`.
//! * `list`, `title`, `get_user`, `get_channel` render JSON from
//!   `HostConnection::snapshot()` (comment/description omitted unless known).
//! * `request_bind` asks Swift via `PluginUiDelegate::request_bind(plugin_key,
//!   conn)`; if the user accepts, Swift calls
//!   `PluginManagerFfi::bind_to_connection`, and the manager delivers
//!   `SWIMBLE_EV_BINDING_CHANGED`. A declined request produces no event.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimbleConnectionsV1, SWIMBLE_SERVICE_CONNECTIONS, SWIMBLE_SERVICE_CONNECTIONS_VERSION,
};
use crate::plugin_host::ext::HostInstance;
use crate::plugin_host::HostError;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_CONNECTIONS;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_CONNECTIONS_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleConnectionsV1> {
    None
}

/// JSON array for `list` as seen by `instance`. **STUB**.
pub fn list_json(instance: &HostInstance) -> Result<String, HostError> {
    let _ = instance;
    Err(HostError::Unimplemented("connections::list_json"))
}
