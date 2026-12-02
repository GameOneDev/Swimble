//! `swimble.capture` — Host-driven screen/camera/system-audio capture. **STUB**.
//!
//! # Contract
//! * Needs `SWIMBLE_CAP_CAPTURE_SCREEN`/`_CAMERA`/`_AUDIO` per kind.
//! * `start` copies the sink, asks Swift (`PluginUiDelegate::capture_request`)
//!   and returns a stream id; Swift's capture services feed frames through the
//!   C bridge (`include/swimble_bridge.h`: `swimble_capture_deliver_video`,
//!   `swimble_capture_deliver_audio`, `swimble_capture_end` →
//!   [`deliver_video`]/[`deliver_audio`]/[`end_stream`]) into the sink
//!   (capture threads) and report [`capture_started`]/[`capture_ended`] →
//!   `SWIMBLE_EV_CAPTURE_STARTED/_ENDED`. `on_ended` is always the final sink
//!   callback.
//! * `list_devices` returns the device list Swift last pushed with
//!   `PluginManagerFfi::set_capture_devices` → [`set_devices`].
//! * `declare_capture_active` only toggles the sharing chip (delegate).
//! * [`stop_all`] runs on detach and waits for `on_ended` of every stream.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    swimble_status_t, SwimbleCaptureV1, SWIMBLE_NOT_FOUND, SWIMBLE_SERVICE_CAPTURE,
    SWIMBLE_SERVICE_CAPTURE_VERSION,
};
use crate::plugin_host::ext::HostInstance;
use crate::plugin_host::HostError;
use std::ffi::c_void;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_CAPTURE;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_CAPTURE_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleCaptureV1> {
    None
}

/// Swift started a capture stream. **STUB**.
pub fn capture_started(plugin_key: &str, stream: u64, json: &str) -> Result<(), HostError> {
    let _ = (plugin_key, stream, json);
    Err(HostError::Unimplemented("capture::capture_started"))
}

/// Swift ended a capture stream (`status` is a `swimble_status_t`). **STUB**.
pub fn capture_ended(plugin_key: &str, stream: u64, status: i32) -> Result<(), HostError> {
    let _ = (plugin_key, stream, status);
    Err(HostError::Unimplemented("capture::capture_ended"))
}

/// Swift's current capture devices, JSON `[{"id","kind","name"}]`. **STUB**.
pub fn set_devices(json: &str) -> Result<(), HostError> {
    let _ = json;
    Err(HostError::Unimplemented("capture::set_devices"))
}

/// A video frame of `stream` from Swift (capture thread) → the plugin's sink.
/// `cvpixelbuffer` is borrowed for the call. **STUB**: `SWIMBLE_NOT_FOUND`.
pub fn deliver_video(
    stream: u64,
    cvpixelbuffer: *mut c_void,
    pts_us: i64,
    flags: u32,
) -> swimble_status_t {
    let _ = (stream, cvpixelbuffer, pts_us, flags);
    SWIMBLE_NOT_FOUND
}

/// Interleaved float PCM of `stream` from Swift → the plugin's sink.
/// **STUB**: `SWIMBLE_NOT_FOUND`.
pub fn deliver_audio(
    stream: u64,
    pcm: &[f32],
    channels: u32,
    sample_rate: u32,
    pts_us: i64,
) -> swimble_status_t {
    let _ = (stream, pcm, channels, sample_rate, pts_us);
    SWIMBLE_NOT_FOUND
}

/// Swift finished `stream`: call the sink's `on_ended(status)` (exactly once)
/// and forget the stream. **STUB**: `SWIMBLE_NOT_FOUND`.
pub fn end_stream(stream: u64, status: swimble_status_t) -> swimble_status_t {
    let _ = (stream, status);
    SWIMBLE_NOT_FOUND
}

/// Stop every stream of a plugin (detach). **STUB**: no-op.
pub fn stop_all(instance: &HostInstance) {
    let _ = instance;
}
