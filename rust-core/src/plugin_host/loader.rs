//! Library loading and symbol resolution. **STUB** (owner: loader engineer).
//!
//! # Contract
//!
//! * [`open`] — `dlopen(path, RTLD_NOW | RTLD_LOCAL | RTLD_NODELETE)` **once per
//!   (realpath, inode)**; a second call for the same file returns the same
//!   [`Arc<Library>`]. Libraries are never `dlclose`d (ObjC/libwebrtc images
//!   cannot be unloaded safely). Before opening on macOS, [`check_architecture`]
//!   inspects the Mach-O header/fat slices and fails with
//!   [`HostError::Load`] "Intel-only plugin cannot load in native arm64
//!   Swimble" (or the reverse) instead of an opaque `dlopen` error.
//! * [`resolve`] — applies Mumble's symbol rules: all six
//!   [`MANDATORY_EXPORTS`] present →
//!   [`PluginKind::Modern`] (or [`PluginKind::Extension`] when both
//!   `swimble_plugin_abi_version` and `swimble_plugin_attach` are present too);
//!   otherwise `getMumblePlugin` present → [`PluginKind::Legacy`]; otherwise
//!   [`HostError::Load`]. Every optional `mumble_*` export is resolved into
//!   [`PluginSymbols`]. Resolution must not call any plugin function.
//! * [`probe`] — open + resolve + read name/version/author/description/API
//!   version/features *without* calling `mumble_init` (validation load used by
//!   the installer and the Plugins tab).
//!
//! Tests build [`PluginSymbols`] directly from Rust `extern "C"` functions
//! (see `plugin_host::testing`), so nothing outside this file depends on
//! `dlopen` details.

use super::ext::abi::{SwimblePluginAbiVersionFn, SwimblePluginAttachFn};
use super::mumble_ffi::*;
use super::HostError;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How a library talks to the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    /// `getMumblePlugin`/`getMumblePlugin2` positional plugin (see `legacy.rs`).
    Legacy,
    /// Mumble plugin API 1.x.
    Modern,
    /// Modern plugin that also exports the Swimble extension symbols.
    Extension,
}

/// An opened library. Never closed; dropping it only drops the bookkeeping.
#[derive(Debug)]
pub struct Library {
    /// `dlopen` handle as an integer (never dereferenced in Rust).
    pub handle: usize,
    /// Canonical path the library was opened from.
    pub realpath: PathBuf,
    /// Inode of the file at open time (0 where unavailable).
    pub inode: u64,
}

/// Every export a plugin may provide. `None` = not exported.
#[derive(Clone, Copy, Default)]
pub struct PluginSymbols {
    // Mandatory for modern plugins.
    pub init: Option<MumbleInitFn>,
    pub shutdown: Option<MumbleShutdownFn>,
    pub get_name: Option<MumbleGetNameFn>,
    pub get_api_version: Option<MumbleGetApiVersionFn>,
    pub register_api_functions: Option<MumbleRegisterApiFunctionsFn>,
    pub release_resource: Option<MumbleReleaseResourceFn>,
    // Optional.
    pub set_mumble_info: Option<MumbleSetMumbleInfoFn>,
    pub get_version: Option<MumbleGetVersionFn>,
    pub get_author: Option<MumbleGetAuthorFn>,
    pub get_description: Option<MumbleGetDescriptionFn>,
    pub get_features: Option<MumbleGetFeaturesFn>,
    pub deactivate_features: Option<MumbleDeactivateFeaturesFn>,
    pub init_positional_data: Option<MumbleInitPositionalDataFn>,
    pub fetch_positional_data: Option<MumbleFetchPositionalDataFn>,
    pub shutdown_positional_data: Option<MumbleShutdownPositionalDataFn>,
    pub get_positional_data_context_prefix: Option<MumbleGetPositionalDataContextPrefixFn>,
    pub on_server_connected: Option<MumbleOnServerConnectedFn>,
    pub on_server_disconnected: Option<MumbleOnServerDisconnectedFn>,
    pub on_channel_entered: Option<MumbleOnChannelEnteredFn>,
    pub on_channel_exited: Option<MumbleOnChannelExitedFn>,
    pub on_user_talking_state_changed: Option<MumbleOnUserTalkingStateChangedFn>,
    pub on_audio_input: Option<MumbleOnAudioInputFn>,
    pub on_audio_source_fetched: Option<MumbleOnAudioSourceFetchedFn>,
    pub on_audio_output_about_to_play: Option<MumbleOnAudioOutputAboutToPlayFn>,
    pub on_receive_data: Option<MumbleOnReceiveDataFn>,
    pub on_user_added: Option<MumbleOnUserAddedFn>,
    pub on_user_removed: Option<MumbleOnUserRemovedFn>,
    pub on_channel_added: Option<MumbleOnChannelAddedFn>,
    pub on_channel_removed: Option<MumbleOnChannelRemovedFn>,
    pub on_channel_renamed: Option<MumbleOnChannelRenamedFn>,
    pub on_key_event: Option<MumbleOnKeyEventFn>,
    pub on_server_synchronized: Option<MumbleOnServerSynchronizedFn>,
    pub has_update: Option<MumbleHasUpdateFn>,
    pub get_update_download_url: Option<MumbleGetUpdateDownloadUrlFn>,
    // Swimble extension.
    pub swimble_abi_version: Option<SwimblePluginAbiVersionFn>,
    pub swimble_attach: Option<SwimblePluginAttachFn>,
}

impl PluginSymbols {
    /// Kind implied by the resolved symbols (`None` = not a modern plugin).
    pub fn kind(&self) -> Option<PluginKind> {
        let modern = self.init.is_some()
            && self.shutdown.is_some()
            && self.get_name.is_some()
            && self.get_api_version.is_some()
            && self.register_api_functions.is_some()
            && self.release_resource.is_some();
        if !modern {
            None
        } else if self.swimble_abi_version.is_some() && self.swimble_attach.is_some() {
            Some(PluginKind::Extension)
        } else {
            Some(PluginKind::Modern)
        }
    }

    /// Features the plugin declares (`getFeatures`, default NONE).
    pub fn features(&self) -> u32 {
        // SAFETY: plugin export with the documented signature.
        self.get_features.map_or(Feature::NONE, |f| unsafe { f() })
    }
}

impl std::fmt::Debug for PluginSymbols {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginSymbols")
            .field("kind", &self.kind())
            .finish_non_exhaustive()
    }
}

/// Metadata read by a validation load (no `mumble_init`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProbeInfo {
    pub kind: Option<PluginKind>,
    pub name: String,
    pub version: Option<MumbleVersion>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub api_version: Option<MumbleVersion>,
    pub features: u32,
    pub has_update_check: bool,
}

/// Open a library (see module docs). **STUB**.
pub fn open(path: &Path) -> Result<Arc<Library>, HostError> {
    let _ = path;
    Err(HostError::Unimplemented("loader::open"))
}

/// Resolve every export of `lib` (see module docs). **STUB**.
pub fn resolve(lib: &Library) -> Result<PluginSymbols, HostError> {
    let _ = lib;
    Err(HostError::Unimplemented("loader::resolve"))
}

/// Check that `path` contains a slice for the running architecture. On Linux
/// this may be a no-op returning `Ok`. **STUB**.
pub fn check_architecture(path: &Path) -> Result<(), HostError> {
    let _ = path;
    Err(HostError::Unimplemented("loader::check_architecture"))
}

/// Validation load: open, resolve and read metadata without `mumble_init`. **STUB**.
pub fn probe(path: &Path) -> Result<(Arc<Library>, PluginSymbols, ProbeInfo), HostError> {
    let _ = path;
    Err(HostError::Unimplemented("loader::probe"))
}

/// Copy a `MumbleStringWrapper` into a Rust string and release it through
/// `releaseResource` when `needsReleasing` is set. NULL yields `""`.
///
/// # Safety
/// `w` must come from `syms` and follow the Mumble string contract.
pub unsafe fn take_string(syms: &PluginSymbols, w: MumbleStringWrapper) -> String {
    let s = if w.data.is_null() {
        String::new()
    } else {
        let bytes = std::slice::from_raw_parts(w.data.cast::<u8>(), w.size);
        String::from_utf8_lossy(bytes).into_owned()
    };
    if w.needsReleasing && !w.data.is_null() {
        if let Some(release) = syms.release_resource {
            release(w.data.cast());
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_follows_mumble_rules() {
        let mut s = crate::plugin_host::testing::fake_symbols();
        assert_eq!(s.kind(), Some(PluginKind::Modern));
        s.swimble_abi_version = Some(crate::plugin_host::testing::fake_abi_version);
        assert_eq!(s.kind(), Some(PluginKind::Modern));
        s.swimble_attach = Some(crate::plugin_host::testing::fake_attach_refuse);
        assert_eq!(s.kind(), Some(PluginKind::Extension));
        s.release_resource = None;
        assert_eq!(s.kind(), None);
        assert_eq!(PluginSymbols::default().kind(), None);
    }

    #[test]
    fn stubs_report_unimplemented() {
        assert!(matches!(
            open(Path::new("/nope")),
            Err(HostError::Unimplemented(_))
        ));
    }
}
