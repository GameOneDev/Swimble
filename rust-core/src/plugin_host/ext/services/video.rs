//! `swimble.video` — Host-rendered video surfaces. **STUB**.
//!
//! # Contract
//! * Needs `SWIMBLE_CAP_VIDEO`. Surface ids are process-unique `u64`s, never
//!   reused. `create_surface` tells Swift (`PluginUiDelegate::surface_created`),
//!   `end_surface` → `surface_ended`.
//! * `push_pixel_buffer` (macOS only, else `SWIMBLE_UNSUPPORTED`) hands the
//!   CVPixelBuffer to Swift through the video bridge table that Swift installs
//!   with `swimble_bridge_install` (`include/swimble_bridge.h`,
//!   [`crate::plugin_host::bridge::video_bridge`]): `present_pixel_buffer`,
//!   wait-free, latest frame wins. `push_i420` calls `present_i420`, which
//!   copies the planes into a pooled IOSurface-backed NV12 buffer before it
//!   returns. Without an installed bridge both return `SWIMBLE_UNSUPPORTED`.
//! * Visibility from Swift → [`surface_visibility`] →
//!   `SWIMBLE_EV_SURFACE_VISIBILITY`. [`end_all`] runs on detach.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::ext::abi::{
    SwimbleVideoV1, SWIMBLE_SERVICE_VIDEO, SWIMBLE_SERVICE_VIDEO_VERSION,
};
use crate::plugin_host::ext::HostInstance;
use crate::plugin_host::HostError;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_VIDEO;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_VIDEO_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleVideoV1> {
    None
}

/// Swift reports a surface's visibility/size. **STUB**.
pub fn surface_visibility(
    plugin_key: &str,
    surface: u64,
    visible: bool,
    width: u32,
    height: u32,
    scale: f64,
) -> Result<(), HostError> {
    let _ = (plugin_key, surface, visible, width, height, scale);
    Err(HostError::Unimplemented("video::surface_visibility"))
}

/// End every surface of a plugin (detach). **STUB**: no-op.
pub fn end_all(instance: &HostInstance) {
    let _ = instance;
}
