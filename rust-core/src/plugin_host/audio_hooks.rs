//! Mumble audio hooks (`onAudioInput`, `onAudioSourceFetched`,
//! `onAudioOutputAboutToPlay`). **STUB** (owner: positional/audio engineer).
//!
//! # Contract
//!
//! * Hooks run only for plugins with `MUMBLE_FEATURE_AUDIO` and
//!   [`LoadedPlugin::audio_hooks_enabled`](super::LoadedPlugin::audio_hooks_enabled),
//!   and only for audio of
//!   [`LoadedPlugin::audio_connection`](super::LoadedPlugin::audio_connection)
//!   (the bound connection; under `AllConnections` the focused/first one).
//!   Both are lock-free atomics; the manager republishes the connection and
//!   calls [`refresh`] after **every** binding change (lifecycle rebinds,
//!   follow-focus, `bind_to_connection`, policy/grant changes) and after the
//!   audio-hook switch is toggled, so the hook list never goes stale.
//! * Calls are serialized per hook type, made from the audio thread *outside*
//!   the mixer lock (three-phase render: decode → hooks → mix), in plugin
//!   enable order; each plugin may modify the buffer in place and returns
//!   whether it did.
//! * Budget: [`BUDGET_PER_FRAME`] per plugin per frame. A plugin exceeding it
//!   [`OVERRUN_LIMIT`] times in a row is bypassed until re-enabled (documented
//!   deviation from Mumble).
//! * Functions here must be real-time safe: no allocation, no blocking locks
//!   (use an `ArcSwap` list of hook targets rebuilt on enable/disable).

use super::connections::ConnId;
use std::time::Duration;

/// Time budget per plugin per audio frame.
pub const BUDGET_PER_FRAME: Duration = Duration::from_millis(2);
/// Consecutive overruns before a plugin is bypassed.
pub const OVERRUN_LIMIT: u32 = 50;

/// Captured microphone PCM before encoding. Returns true if modified. **STUB**.
pub fn on_audio_input(
    conn: ConnId,
    pcm: &mut [i16],
    channels: u16,
    sample_rate: u32,
    is_speech: bool,
) -> bool {
    let _ = (conn, pcm, channels, sample_rate, is_speech);
    false
}

/// One remote user's decoded PCM before mixing. Returns true if modified. **STUB**.
pub fn on_audio_source_fetched(
    conn: ConnId,
    pcm: &mut [f32],
    channels: u16,
    sample_rate: u32,
    is_speech: bool,
    session: u32,
) -> bool {
    let _ = (conn, pcm, channels, sample_rate, is_speech, session);
    false
}

/// The final mix before playback. Returns true if modified. **STUB**.
pub fn on_audio_output_about_to_play(
    conn: ConnId,
    pcm: &mut [f32],
    channels: u16,
    sample_rate: u32,
) -> bool {
    let _ = (conn, pcm, channels, sample_rate);
    false
}

/// Rebuild the real-time hook list (an `ArcSwap` snapshot of
/// `(plugin, symbols, audio_connection)`) after enable/disable, binding
/// changes and switch toggles. Called on plugin-main/FFI threads, never on the
/// audio thread. **STUB**: no-op.
pub fn refresh() {}
