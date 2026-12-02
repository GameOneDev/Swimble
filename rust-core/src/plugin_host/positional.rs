//! Positional-audio polling for modern plugins. **PARTIAL STUB**
//! (owner: positional/audio engineer).
//!
//! # Contract
//!
//! * [`start`] is called after a plugin with `MUMBLE_FEATURE_POSITIONAL`
//!   (and positional enabled in its record) becomes active. A worker calls
//!   `initPositionalData(programNames, pids, count)` every 1 s until it returns
//!   `MUMBLE_PDEC_OK` (`ERROR_PERM` stops retrying for this plugin), then
//!   `fetchPositionalData` on a 20 ms timer while linked; a `false` return
//!   unlinks and calls `shutdownPositionalData`.
//! * Frames are published with [`publish`] (lock-free `ArcSwap`); each audio
//!   mixer reads [`current`] without taking any lock, replacing the polling
//!   under the mixer mutex (`audio_mixer.rs`).
//! * `UserState.plugin_context`/`plugin_identity` are sent only on change
//!   (context = `getPositionalDataContextPrefix()` + returned context) via
//!   `HostConnection::set_plugin_context` on the plugin's
//!   `LoadedPlugin::audio_connection()`; unlinking sends an empty context.
//! * [`stop`] runs in the disable sequence *before* `mumble_shutdown` and calls
//!   `shutdownPositionalData` if linked.
//! * Only one plugin is linked at a time (Mumble semantics).
//!
//! Implemented now: the frame type and the lock-free publish/read slot.

use super::ids::PluginId;
use super::LoadedPlugin;
use arc_swap::ArcSwapOption;
use std::sync::{Arc, OnceLock};

/// One positional sample in Mumble's left-handed coordinate system (metres).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PositionalFrame {
    /// Plugin that produced it.
    pub plugin: Option<PluginId>,
    pub avatar_pos: [f32; 3],
    pub avatar_dir: [f32; 3],
    pub avatar_axis: [f32; 3],
    pub camera_pos: [f32; 3],
    pub camera_dir: [f32; 3],
    pub camera_axis: [f32; 3],
    /// Context prefix + context bytes (as sent in `UserState.plugin_context`).
    pub context: Vec<u8>,
    pub identity: String,
}

fn slot() -> &'static ArcSwapOption<PositionalFrame> {
    static SLOT: OnceLock<ArcSwapOption<PositionalFrame>> = OnceLock::new();
    SLOT.get_or_init(ArcSwapOption::empty)
}

/// Publish the latest frame (`None` = unlinked). Wait-free for readers.
pub fn publish(frame: Option<PositionalFrame>) {
    slot().store(frame.map(Arc::new));
}

/// Latest frame, if a plugin is linked. Lock-free; safe on audio threads.
pub fn current() -> Option<Arc<PositionalFrame>> {
    slot().load_full()
}

/// Start polling `plugin`. **STUB**: no-op.
pub fn start(plugin: &Arc<LoadedPlugin>) {
    let _ = plugin;
}

/// Stop polling `plugin` (calls `shutdownPositionalData` if linked). **STUB**: no-op.
pub fn stop(plugin: &LoadedPlugin) {
    let _ = plugin;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_and_read() {
        publish(Some(PositionalFrame {
            identity: "p".into(),
            ..Default::default()
        }));
        assert_eq!(current().unwrap().identity, "p");
        publish(None);
        assert!(current().is_none());
    }
}
