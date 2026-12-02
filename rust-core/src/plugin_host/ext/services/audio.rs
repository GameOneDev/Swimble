//! `swimble.audio` — Virtual audio sources mixed by the host. **STUB**.
//!
//! # Contract
//! * Needs `SWIMBLE_CAP_AUDIO_SOURCE` (+ `_AUDIO_TRANSMIT` for transmitted
//!   sources). Each source has a lock-free SPSC ring (~500 ms at 48 kHz);
//!   `push` resamples to 48 kHz mono/stereo and returns `SWIMBLE_BUSY`
//!   without consuming when the ring cannot take all frames.
//! * The playback mixer calls [`mix_local`]; the capture/encode path calls
//!   [`mix_transmitted`] *after* the transmission gate (PTT/VAD/mute) decided
//!   to send, so plugin audio obeys it. Both are real-time safe (no locks,
//!   no allocation).
//! * [`destroy_all`] runs on detach.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::connections::ConnId;
use crate::plugin_host::ext::abi::{
    SwimbleAudioV1, SWIMBLE_SERVICE_AUDIO, SWIMBLE_SERVICE_AUDIO_VERSION,
};
use crate::plugin_host::ext::HostInstance;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_AUDIO;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_AUDIO_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleAudioV1> {
    None
}

/// Mix local-playback sources into `out` (48 kHz interleaved). **STUB**: no-op.
pub fn mix_local(out: &mut [f32], channels: u32) {
    let _ = (out, channels);
}

/// Mix transmitted sources for `conn` into the outgoing mono 48 kHz frame.
/// Returns true if anything was mixed. **STUB**: false.
pub fn mix_transmitted(conn: ConnId, out: &mut [f32]) -> bool {
    let _ = (conn, out);
    false
}

/// Destroy every source of a plugin (detach). **STUB**: no-op.
pub fn destroy_all(instance: &HostInstance) {
    let _ = instance;
}
