//! `swimble.storage` — Per-plugin persistent key-value store. **STUB**.
//!
//! # Contract
//! * Needs `SWIMBLE_CAP_STORAGE`. Keys ≤ 256 B UTF-8, values ≤ 1 MiB.
//! * Backed by files under [`storage_dir`]: one file per key (key hex-encoded
//!   as the file name), written atomically (tempfile + rename) so `kv_set` is
//!   durable on return. `kv_list` returns a JSON array of keys with a prefix.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimbleStorageV1, SWIMBLE_SERVICE_STORAGE, SWIMBLE_SERVICE_STORAGE_VERSION,
};
use crate::plugin_host::HostError;
use std::path::PathBuf;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_STORAGE;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_STORAGE_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleStorageV1> {
    None
}

/// Directory holding a plugin's key-value files (`<data>/PluginData/<key>/kv`).
/// **STUB**.
pub fn storage_dir(plugin_key: &str) -> Result<PathBuf, HostError> {
    let _ = plugin_key;
    Err(HostError::Unimplemented("storage::storage_dir"))
}
