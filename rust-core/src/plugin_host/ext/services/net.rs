//! `swimble.net` — Plugin-data transport with Mumble's limits. **STUB**.
//!
//! # Contract
//! * `send_plugin_data` enforces exactly the `sendData` rules (payload ≤ 1000 B
//!   → else `SWIMBLE_TOO_LARGE`; data id ≤ 100 B → else `SWIMBLE_INVALID_ARG`;
//!   unknown receiver → `SWIMBLE_NOT_FOUND`, nothing sent; server < 1.4 →
//!   `SWIMBLE_UNSUPPORTED`) and needs `SWIMBLE_CAP_NET_PLUGIN_DATA`. Shares its
//!   validation helper with `api_v1::send_data`.
//! * A per-connection token bucket (4 msg/s, burst 15, shared by *all*
//!   plugins, also charged by Mumble-API `sendData`) estimates Murmur's
//!   budget; empty bucket → `SWIMBLE_RATE_LIMITED`. [`charge`] is the single
//!   accounting entry point; [`rate_budget`] reports it.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::connections::ConnId;
use crate::plugin_host::ext::abi::{
    SwimbleNetV1, SWIMBLE_SERVICE_NET, SWIMBLE_SERVICE_NET_VERSION,
};

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_NET;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_NET_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleNetV1> {
    None
}

/// Murmur's plugin-data refill rate (messages per second).
pub const RATE_PER_SECOND: f64 = 4.0;
/// Murmur's plugin-data burst.
pub const BURST: f64 = 15.0;

/// Take one token for `conn`; `false` when the estimated budget is exhausted.
/// **STUB**: always allows.
pub fn charge(conn: ConnId) -> bool {
    let _ = conn;
    true
}

/// `(tokens_per_second, available)` for `conn`. **STUB**: reports a full bucket.
pub fn rate_budget(conn: ConnId) -> (f64, f64) {
    let _ = conn;
    (RATE_PER_SECOND, BURST)
}
