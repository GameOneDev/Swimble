//! uniffi surface of the plugin host for Swift.
//!
//! * [`PluginManagerFfi`] — the object Swift's `PluginCenter` owns. It wraps
//!   the process-wide [`crate::plugin_host::manager`]; creating several is
//!   harmless.
//! * [`PluginUiDelegate`] — implemented by Swift (`PluginCenter`). Called from
//!   plugin-main or service threads, never while host locks are held; Swift
//!   must hop to the MainActor itself and must not block (in particular it
//!   must never synchronously wait for the MainActor inside a delegate call).
//!
//! Lifecycle methods that load, initialise or shut down plugins (`bootstrap`,
//! `install`, `enable`, `disable`, `remove`) are `async`: the work runs on a
//! helper thread and plugin-main, and the Swift caller just awaits, so the
//! MainActor is never blocked by a slow `mumble_init`. Binding and grant
//! changes are non-blocking (applied on plugin-main).
//!
//! Every method is live. Per-plugin failures of background enables
//! (bootstrap auto-load, re-enable after an update install) are reported in
//! `PluginInfo.error` until the next successful enable or a disable.

use crate::plugin_host::binding::BindingPolicy;
use crate::plugin_host::connections::ConnId;
use crate::plugin_host::events::HostEvent;
use crate::plugin_host::ext::abi::{caps_to_names, names_to_caps};
use crate::plugin_host::ext::services;
use crate::plugin_host::loader::PluginKind;
use crate::plugin_host::records::PluginRecord;
use crate::plugin_host::{bundle, keycodes, manager, HostError, LegacyEntry, LoadedPlugin};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Last enable failure per plugin key (shown as `PluginInfo.error`).
static LOAD_ERRORS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
/// Code-signing identity per plugin key, cached for the hash it was computed
/// for: `key -> (sha256, identity)`.
static SIGNING: Mutex<BTreeMap<String, (String, Option<String>)>> = Mutex::new(BTreeMap::new());

/// Remember the outcome of an enable attempt for `PluginInfo.error`.
fn note_enable_result(key: &str, result: &Result<(), HostError>) {
    let mut errors = LOAD_ERRORS.lock();
    match result {
        Ok(()) => {
            errors.remove(key);
        }
        Err(e) => {
            errors.insert(key.to_string(), PluginError::from(e.clone()).to_string());
        }
    }
}

/// Refresh the cached signing identity of `key` for its current hash through
/// the delegate (`SecStaticCode` in Swift). Blocking-ish: helper threads only,
/// no host lock held.
fn refresh_signing(key: &str) {
    let Ok(Some((path, Some(sha)))) =
        manager().with_records(|s| s.get(key).map(|r| (r.path.clone(), r.lib_sha256.clone())))
    else {
        return;
    };
    if SIGNING
        .lock()
        .get(key)
        .is_some_and(|(cached, _)| *cached == sha)
    {
        return;
    }
    let Some(delegate) = manager().delegate() else {
        return;
    };
    let identity = delegate.verify_code_signature(path.to_string_lossy().into_owned());
    SIGNING.lock().insert(key.to_string(), (sha, identity));
}

/// Enable `key` and record the outcome (error text, signing identity).
fn enable_and_note(key: &str) -> Result<(), HostError> {
    let r = manager().enable(key);
    refresh_signing(key);
    note_enable_result(key, &r);
    r
}

/// Run blocking host work on a fresh helper thread and await its result
/// without blocking the caller's executor (runtime-agnostic oneshot).
async fn off_thread<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, PluginError> + Send + 'static,
) -> Result<T, PluginError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("swimble-plugin-lifecycle".into())
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .unwrap_or_else(|_| Err(PluginError::Internal("panic in plugin lifecycle".into())));
            let _ = tx.send(r);
        })
        .map_err(|e| PluginError::Internal(format!("cannot spawn lifecycle thread: {e}")))?;
    rx.await
        .map_err(|_| PluginError::Internal("lifecycle thread vanished".into()))?
}

// ---------------------------------------------------------------------------
// Records and enums
// ---------------------------------------------------------------------------

/// How a plugin talks to Swimble.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginApiKind {
    /// Not loaded/probed yet.
    Unknown,
    /// `getMumblePlugin` positional plugin.
    Legacy,
    /// Mumble plugin API 1.0/1.2.
    Modern,
    /// Modern plugin with the Swimble extension ABI.
    Extension,
}

impl From<Option<PluginKind>> for PluginApiKind {
    fn from(k: Option<PluginKind>) -> Self {
        match k {
            None => PluginApiKind::Unknown,
            Some(PluginKind::Legacy) => PluginApiKind::Legacy,
            Some(PluginKind::Modern) => PluginApiKind::Modern,
            Some(PluginKind::Extension) => PluginApiKind::Extension,
        }
    }
}

/// Multi-connection policy (plan §1.4).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginBinding {
    BoundConnection,
    AllConnections,
}

impl From<BindingPolicy> for PluginBinding {
    fn from(p: BindingPolicy) -> Self {
        match p {
            BindingPolicy::BoundConnection => PluginBinding::BoundConnection,
            BindingPolicy::AllConnections => PluginBinding::AllConnections,
        }
    }
}

impl From<PluginBinding> for BindingPolicy {
    fn from(p: PluginBinding) -> Self {
        match p {
            PluginBinding::BoundConnection => BindingPolicy::BoundConnection,
            PluginBinding::AllConnections => BindingPolicy::AllConnections,
        }
    }
}

/// Everything the Plugins tab shows about one plugin.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct PluginInfo {
    pub key: String,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub path: String,
    pub enabled: bool,
    pub loaded: bool,
    /// Negotiated/requested Mumble API version, e.g. "1.2.0".
    pub api_version: Option<String>,
    pub kind: PluginApiKind,
    /// Mumble features: "positional", "audio".
    pub features: Vec<String>,
    pub requested_caps: Vec<String>,
    pub granted_caps: Vec<String>,
    pub positional: bool,
    pub keyboard: bool,
    pub audio_hooks: bool,
    pub extension_enabled: bool,
    pub binding: PluginBinding,
    pub follow_focus: bool,
    /// Bound connection id, if any.
    pub bound_connection: Option<i32>,
    pub error: Option<String>,
    pub found_in_mumble: bool,
    pub sha256: Option<String>,
    pub trusted: bool,
    /// Trusted before for a different SHA-256: the library changed since.
    pub trust_outdated: bool,
    /// Code-signing identity as reported by `verify_code_signature`.
    pub signing: Option<String>,
    /// `<update url>` from the bundle manifest.
    pub update_url: Option<String>,
}

/// A composer slash command registered by a plugin (`swimble.chat`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct ChatCommand {
    pub plugin_key: String,
    pub name: String,
    pub summary: String,
    pub usage: String,
    pub completions: Vec<String>,
}

/// One stored `sui/1` tree of a plugin.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct UiTree {
    pub slot: String,
    pub json: String,
}

/// Errors returned to Swift.
#[derive(uniffi::Error, Debug, Clone, PartialEq, Eq)]
pub enum PluginError {
    NotFound(String),
    InvalidArgument(String),
    LoadFailed(String),
    Denied(String),
    /// The library (sha256 attached) must be trusted first: show the trust
    /// dialog, then call `trust(key, sha256)` and retry.
    TrustRequired(String),
    Io(String),
    Unimplemented(String),
    Internal(String),
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PluginError::NotFound(s) => write!(f, "plugin not found: {s}"),
            PluginError::InvalidArgument(s) => write!(f, "invalid argument: {s}"),
            PluginError::LoadFailed(s) => write!(f, "could not load plugin: {s}"),
            PluginError::Denied(s) => write!(f, "denied: {s}"),
            PluginError::TrustRequired(s) => write!(f, "library {s} must be trusted first"),
            PluginError::Io(s) => write!(f, "I/O error: {s}"),
            PluginError::Unimplemented(s) => write!(f, "not implemented yet: {s}"),
            PluginError::Internal(s) => write!(f, "internal error: {s}"),
        }
    }
}

impl std::error::Error for PluginError {}

impl From<HostError> for PluginError {
    fn from(e: HostError) -> Self {
        match e {
            HostError::Unimplemented(s) => PluginError::Unimplemented(s.to_string()),
            HostError::NotFound(s) => PluginError::NotFound(s),
            HostError::InvalidArgument(s) => PluginError::InvalidArgument(s),
            HostError::Load(s) | HostError::InitFailed(s) => PluginError::LoadFailed(s),
            HostError::Denied(s) => PluginError::Denied(s),
            HostError::TrustRequired { sha256 } => PluginError::TrustRequired(sha256),
            HostError::Io(s) => PluginError::Io(s),
            other => PluginError::Internal(other.to_string()),
        }
    }
}

// ---------------------------------------------------------------------------
// Swift delegate
// ---------------------------------------------------------------------------

/// Implemented by Swift. All methods must return promptly; long work is
/// dispatched to the MainActor/background by the Swift side.
#[uniffi::export(with_foreign)]
pub trait PluginUiDelegate: Send + Sync {
    /// The plugin list or a plugin's state changed; call `list_plugins`.
    fn plugins_changed(&self);
    /// A `sui/1` tree for `slot` changed (`json` empty = removed).
    fn ui_tree_changed(&self, plugin_key: String, slot: String, json: String);
    /// Open/raise a plugin window whose tree lives in `window:<window_id>`.
    fn open_window(&self, plugin_key: String, window_id: String, options_json: String);
    fn close_window(&self, plugin_key: String, window_id: String);
    /// Present a "‹Plugin› asks" sheet; answer via `prompt_result`.
    fn show_prompt(&self, plugin_key: String, request: u64, json: String);
    fn cancel_prompt(&self, plugin_key: String, request: u64);
    fn post_notification(&self, plugin_key: String, json: String);
    /// A plugin line in the chat of `conn` (Mumble API `log`; -1 = focused window).
    fn post_chat_line(&self, conn: i32, plugin_key: String, html: String);
    /// A local-only card in the chat of `conn`.
    fn post_chat_card(&self, conn: i32, plugin_key: String, json: String);
    /// Mumble API `playSample` through SoundManager; false if not playable.
    fn play_sample(&self, path: String, volume: f32) -> bool;
    /// Keychain read (secrets live in Swift).
    fn keychain_get(&self, service: String, account: String) -> Option<String>;
    /// Keychain write; `None` deletes. Returns success.
    fn keychain_set(&self, service: String, account: String, value: Option<String>) -> bool;
    /// `SecStaticCode` signing identity of a file, if signed and valid.
    fn verify_code_signature(&self, path: String) -> Option<String>;
    /// Write-back of a Swift-owned value requested by a plugin. Keys:
    /// `self_mute`, `self_deaf`, `transmission_mode` (MUMBLE_TM_*),
    /// `local_mute` (`{"conn","session","muted"}`), `mic_activation_override`,
    /// `mumble_setting:<MUMBLE_SK_*>`. `value_json` is JSON. Swift echoes the
    /// result through the mirror setters.
    fn apply_setting(&self, key: String, value_json: String);
    /// The settings schema of a plugin changed (native settings page).
    fn settings_schema_changed(&self, plugin_key: String, json: String);
    /// The declared shortcut actions of a plugin changed.
    fn shortcuts_changed(&self, plugin_key: String, json: String);
    /// Start a capture stream for a plugin (screen/window/camera/system audio).
    fn capture_request(&self, plugin_key: String, stream: u64, json: String);
    fn capture_stop(&self, plugin_key: String, stream: u64);
    /// Show/hide the "‹Plugin›: sharing \[Stop\]" chip.
    fn set_capture_chip(&self, plugin_key: String, json: String, active: bool);
    fn surface_created(&self, plugin_key: String, surface: u64, conn: i32, json: String);
    fn surface_ended(&self, plugin_key: String, surface: u64);
    /// A plugin performed a server action (UI attribution).
    fn plugin_action_attributed(&self, plugin_key: String, conn: i32, summary: String);
    /// Open an http(s)/mailto URL. Returns success.
    fn open_url(&self, url: String) -> bool;
    /// The set of plugin composer commands changed; call `chat_commands`.
    fn chat_commands_changed(&self);
    /// A plugin asks to be used in the window of `conn` ("Use ‹plugin› in
    /// this window"). On consent call `bind_to_connection`; declining needs
    /// no answer.
    fn request_bind(&self, plugin_key: String, conn: i32);
    /// A plugin asks for more capabilities (names from the ABI). Show the
    /// permission sheet with `reason`; answer with `permission_result` and the
    /// same `request`.
    fn request_permissions(
        &self,
        plugin_key: String,
        request: u64,
        caps: Vec<String>,
        reason: String,
    );
}

// ---------------------------------------------------------------------------
// Manager object
// ---------------------------------------------------------------------------

/// Swift's handle on the plugin host.
#[derive(uniffi::Object)]
pub struct PluginManagerFfi {}

fn record_to_info(rec: &PluginRecord, loaded: Option<&Arc<LoadedPlugin>>) -> PluginInfo {
    let legacy = if loaded.is_none() {
        manager().legacy_plugin(&rec.key)
    } else {
        None
    };
    let mut info = record_to_info_with(rec, loaded, legacy.as_ref());
    info.error = LOAD_ERRORS.lock().get(&rec.key).cloned();
    info.signing = SIGNING
        .lock()
        .get(&rec.key)
        .filter(|(sha, _)| rec.lib_sha256.as_deref() == Some(sha.as_str()))
        .and_then(|(_, id)| id.clone());
    info
}

fn record_to_info_with(
    rec: &PluginRecord,
    loaded: Option<&Arc<LoadedPlugin>>,
    legacy: Option<&LegacyEntry>,
) -> PluginInfo {
    // Live from the instance; the last-seen features for an unloaded plugin.
    let feature_names = if let Some(p) = loaded {
        crate::plugin_host::mumble_feature_names(p.symbols.features())
    } else if legacy.is_some() {
        vec!["positional".to_string()]
    } else {
        rec.features.clone()
    };
    PluginInfo {
        key: rec.key.clone(),
        name: loaded
            .map(|p| p.name.clone())
            .or_else(|| legacy.map(|l| l.name.clone()).filter(|n| !n.is_empty()))
            .or_else(|| rec.name.clone())
            .unwrap_or_else(|| rec.key.clone()),
        version: rec.version.clone(),
        author: rec.author.clone(),
        description: rec.description.clone(),
        path: rec.path.to_string_lossy().into_owned(),
        enabled: rec.enabled,
        loaded: loaded.is_some() || legacy.is_some(),
        api_version: loaded.map(|p| {
            let v = p.api_version;
            format!("{}.{}.{}", v.major, v.minor, v.patch)
        }),
        kind: if legacy.is_some() {
            PluginApiKind::Legacy
        } else {
            loaded.map(|p| p.symbols.kind()).unwrap_or(None).into()
        },
        features: feature_names,
        requested_caps: loaded
            .and_then(|p| p.attachment())
            .map(|a| caps_to_names(a.requested_caps()))
            .unwrap_or_else(|| rec.requested_caps.clone()),
        granted_caps: rec.grants.clone(),
        positional: rec.positional_enabled,
        keyboard: rec.keyboard_enabled,
        audio_hooks: loaded.map_or(rec.audio_hooks_enabled, |p| p.audio_hooks_enabled()),
        extension_enabled: rec.extension_enabled,
        binding: rec.binding.into(),
        follow_focus: rec.follow_focus,
        bound_connection: loaded.and_then(|p| p.audio_connection()).map(ConnId::raw),
        error: None,
        found_in_mumble: rec.found_in_mumble,
        sha256: rec.lib_sha256.clone(),
        trusted: rec.is_trusted(),
        trust_outdated: rec.trust_outdated(),
        signing: None,
        update_url: rec.update_url.clone(),
    }
}

impl PluginManagerFfi {
    fn update_record(
        &self,
        key: &str,
        f: impl FnOnce(&mut PluginRecord),
    ) -> Result<(), PluginError> {
        manager().with_records(|store| {
            let rec = store
                .get_mut(key)
                .ok_or_else(|| HostError::NotFound(key.to_string()))?;
            f(rec);
            store.save()
        })??;
        manager().notify_plugins_changed();
        Ok(())
    }
}

#[uniffi::export]
impl PluginManagerFfi {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        let _ = manager();
        Arc::new(Self {})
    }

    /// Install the Swift delegate (replaces any previous one).
    pub fn set_delegate(&self, delegate: Arc<dyn PluginUiDelegate>) {
        manager().set_delegate(Some(delegate));
    }

    /// Load `plugins.json`, migrate legacy `ClientPreferences.pluginPaths`
    /// and, unless `safe_mode` (Option held at launch), auto-load enabled
    /// plugins (per-plugin failures such as `TrustRequired` go to
    /// `PluginInfo.error` and do not fail bootstrap). Libraries in Mumble's
    /// own plugin folders that have no record yet are added disabled with
    /// `found_in_mumble` set (read-only scan; never auto-enabled). Returns the
    /// plugin list.
    pub async fn bootstrap(
        &self,
        legacy_paths: Vec<String>,
        safe_mode: bool,
    ) -> Result<Vec<PluginInfo>, PluginError> {
        off_thread(move || {
            let m = manager();
            m.set_safe_mode(safe_mode);
            m.load_default_records()?;
            let paths: Vec<_> = legacy_paths
                .into_iter()
                .map(std::path::PathBuf::from)
                .collect();
            let found = bundle::scan_mumble_plugin_dirs();
            m.with_records(|s| {
                s.migrate_legacy_paths(&paths, true);
                for path in found {
                    if let Some(r) = s.records().iter().find(|r| r.path == path) {
                        if !r.found_in_mumble {
                            let key = r.key.clone();
                            if let Some(r) = s.get_mut(&key) {
                                r.found_in_mumble = true;
                            }
                        }
                        continue;
                    }
                    s.upsert(PluginRecord {
                        found_in_mumble: true,
                        ..PluginRecord::for_path(path)
                    });
                }
                s.save()
            })??;
            if !safe_mode {
                let enabled: Vec<String> = m.with_records(|s| {
                    s.records()
                        .iter()
                        .filter(|r| r.enabled)
                        .map(|r| r.key.clone())
                        .collect()
                })?;
                for key in enabled {
                    if let Err(e) = enable_and_note(&key) {
                        eprintln!("[plugins] auto-load of {key} failed: {e}");
                    }
                }
            }
            m.notify_plugins_changed();
            Ok(())
        })
        .await?;
        Ok(self.list_plugins())
    }

    /// Every known plugin (records plus anything loaded without a record).
    pub fn list_plugins(&self) -> Vec<PluginInfo> {
        let m = manager();
        let loaded = m.plugins();
        let mut out: Vec<PluginInfo> = m
            .with_records(|s| {
                s.records()
                    .iter()
                    .map(|r| record_to_info(r, loaded.iter().find(|p| p.key == r.key)))
                    .collect()
            })
            .unwrap_or_default();
        for p in &loaded {
            if !out.iter().any(|i| i.key == p.key) {
                let rec = PluginRecord {
                    key: p.key.clone(),
                    ..PluginRecord::for_path(&p.path)
                };
                out.push(record_to_info(&rec, Some(p)));
            }
        }
        out
    }

    /// Install a `.mumble_plugin` bundle or plain library (extraction,
    /// hashing and a validation load run off the caller's thread).
    ///
    /// Installing a new version of an already installed plugin (same record
    /// key, or same `<slug>/` install folder) updates that record in place:
    /// the user's switches, grants, binding and trust decision are kept (the
    /// new hash needs trusting again), a running instance is disabled and,
    /// if it was enabled, re-enabled from the new files (failures such as
    /// `TrustRequired` go to `PluginInfo.error`), and the old version's
    /// folder is deleted.
    pub async fn install(&self, path: String) -> Result<PluginInfo, PluginError> {
        off_thread(move || {
            let dir = bundle::default_plugins_dir()
                .ok_or_else(|| PluginError::Io("no data directory".into()))?;
            install_into(std::path::Path::new(&path), &dir)
        })
        .await
    }

    /// Load and initialise a plugin. Fails with `TrustRequired(sha256)` when
    /// the library is not trusted for its current hash (first enable or the
    /// file changed); `PluginInfo.signing` then carries the signing identity
    /// for the trust dialog. Legacy positional plugins are registered with
    /// the positional poller.
    pub async fn enable(&self, key: String) -> Result<(), PluginError> {
        off_thread(move || {
            let r = enable_and_note(&key);
            manager().notify_plugins_changed();
            Ok(r?)
        })
        .await
    }

    /// Shut a plugin down (it stays mapped; re-enable gets a new id).
    pub async fn disable(&self, key: String) -> Result<(), PluginError> {
        off_thread(move || {
            LOAD_ERRORS.lock().remove(&key);
            manager().disable(&key)?;
            manager().notify_plugins_changed();
            Ok(())
        })
        .await
    }

    /// Disable and forget a plugin. Files Swimble installed (the
    /// `<slug>/<version>/` folder under the plugins directory) are deleted;
    /// libraries added from elsewhere (or found in Mumble's folders) are
    /// never touched. The library stays mapped until Swimble quits.
    pub async fn remove(&self, key: String) -> Result<(), PluginError> {
        off_thread(move || {
            let dir = bundle::default_plugins_dir();
            remove_from(&key, dir.as_deref())
        })
        .await
    }

    /// Replace the capability grants (names from the ABI, e.g. "ui").
    /// Non-blocking; revoking `multi_connection` downgrades the binding.
    pub fn set_grants(&self, key: String, grants: Vec<String>) -> Result<(), PluginError> {
        let caps = names_to_caps(&grants);
        self.update_record(&key, |r| r.grants = caps_to_names(caps))?;
        manager().set_grants(&key, caps)?;
        Ok(())
    }

    /// Trust the library with this sha256 (from the trust dialog).
    pub fn trust(&self, key: String, sha256: String) -> Result<(), PluginError> {
        self.update_record(&key, |r| {
            r.trusted_sha256 = Some(sha256.to_ascii_lowercase())
        })
    }

    /// Change the binding policy and follow-focus switch. Non-blocking; an
    /// active plugin is rebound on plugin-main.
    pub fn set_binding(
        &self,
        key: String,
        policy: PluginBinding,
        follow_focus: bool,
    ) -> Result<(), PluginError> {
        self.update_record(&key, |r| {
            r.binding = policy.into();
            r.follow_focus = follow_focus;
        })?;
        manager().set_binding(&key, policy.into(), follow_focus)?;
        Ok(())
    }

    /// Per-plugin switches. `keyboard` and `audio_hooks` apply at once;
    /// `positional` and `extension` on next enable.
    pub fn set_switches(
        &self,
        key: String,
        positional: bool,
        keyboard: bool,
        audio_hooks: bool,
        extension: bool,
    ) -> Result<(), PluginError> {
        self.update_record(&key, |r| {
            r.positional_enabled = positional;
            r.keyboard_enabled = keyboard;
            r.audio_hooks_enabled = audio_hooks;
            r.extension_enabled = extension;
        })?;
        if let Some(p) = manager().plugin_by_key(&key) {
            p.set_keyboard_enabled(keyboard);
            p.set_audio_hooks_enabled(audio_hooks);
        }
        Ok(())
    }

    /// "Use ‹plugin› in this window".
    pub fn bind_to_connection(&self, key: String, conn_id: i32) -> Result<(), PluginError> {
        Ok(manager().bind_to_connection(&key, ConnId(conn_id))?)
    }

    pub fn set_safe_mode(&self, enabled: bool) {
        manager().set_safe_mode(enabled);
    }

    // -- events from Swift ----------------------------------------------------

    /// User interaction with a plugin `sui` tree. **STUB** (ui service).
    pub fn ui_event(&self, plugin_key: String, json: String) -> Result<(), PluginError> {
        Ok(services::ui::ui_event(&plugin_key, &json)?)
    }

    /// Answer to `show_prompt`. **STUB** (prompts service).
    pub fn prompt_result(
        &self,
        plugin_key: String,
        request: u64,
        json: String,
    ) -> Result<(), PluginError> {
        Ok(services::prompts::prompt_result(
            &plugin_key,
            request,
            &json,
        )?)
    }

    /// Visibility/size of a video surface. **STUB** (video service).
    pub fn surface_visibility(
        &self,
        plugin_key: String,
        surface: u64,
        visible: bool,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<(), PluginError> {
        Ok(services::video::surface_visibility(
            &plugin_key,
            surface,
            visible,
            width,
            height,
            scale,
        )?)
    }

    /// A bound plugin shortcut was pressed/released. **STUB** (shortcuts service).
    pub fn shortcut_pressed(
        &self,
        plugin_key: String,
        action: String,
        pressed: bool,
    ) -> Result<(), PluginError> {
        Ok(services::shortcuts::shortcut_pressed(
            &plugin_key,
            &action,
            pressed,
        )?)
    }

    /// The user edited plugin settings. **STUB** (settings service).
    pub fn settings_changed(
        &self,
        plugin_key: String,
        keys: Vec<String>,
    ) -> Result<(), PluginError> {
        Ok(services::settings::settings_changed(&plugin_key, keys)?)
    }

    /// The user edited setting `key` of a plugin in the native settings page:
    /// validate `value_json` against the schema, persist it and notify the
    /// plugin (`SETTINGS_CHANGED`). Swift never writes `settings.json` itself.
    pub fn settings_user_set(
        &self,
        plugin_key: String,
        key: String,
        value_json: String,
    ) -> Result<(), PluginError> {
        Ok(services::settings::user_set(
            &plugin_key,
            &key,
            &value_json,
        )?)
    }

    /// JSON object of a plugin's stored setting values (for the native
    /// settings page; schema defaults apply to absent keys).
    pub fn settings_values(&self, plugin_key: String) -> Result<String, PluginError> {
        Ok(services::settings::values_json(&plugin_key)?)
    }

    /// Answer to `request_permissions`: `granted` are the capabilities the
    /// user granted from that request. They are added to the persisted grants
    /// (and applied live) before the plugin is told. Delivery is **STUB**
    /// (permissions service).
    pub fn permission_result(
        &self,
        plugin_key: String,
        request: u64,
        granted: Vec<String>,
    ) -> Result<(), PluginError> {
        let granted = names_to_caps(&granted);
        let mut all = 0;
        self.update_record(&plugin_key, |r| {
            all = names_to_caps(&r.grants) | granted;
            r.grants = caps_to_names(all);
        })?;
        manager().set_grants(&plugin_key, all)?;
        Ok(services::permissions::permission_result(
            &plugin_key,
            request,
            granted,
        )?)
    }

    // -- composer, shortcuts, capture devices, UI state ----------------------

    /// Registered plugin slash commands, for composer autocompletion.
    pub fn chat_commands(&self) -> Vec<ChatCommand> {
        services::chat::commands()
            .into_iter()
            .map(|c| ChatCommand {
                plugin_key: c.plugin_key,
                name: c.name,
                summary: c.summary,
                usage: c.usage,
                completions: c.completions,
            })
            .collect()
    }

    /// Offer a composer line to plugin commands before sending. Returns true
    /// when a plugin command consumed it (do not send it to the server).
    pub fn run_chat_command(&self, conn_id: i32, channel: i32, line: String) -> bool {
        services::chat::run_command(ConnId(conn_id), channel, &line)
    }

    /// Push the user's bindings for a plugin's declared shortcut actions:
    /// `{"action_id":"⌥F5"|null}`. **STUB** (shortcuts service).
    pub fn set_shortcut_bindings(
        &self,
        plugin_key: String,
        json: String,
    ) -> Result<(), PluginError> {
        Ok(services::shortcuts::set_bindings(&plugin_key, &json)?)
    }

    /// Push the current capture devices `[{"id","kind","name"}]` (call again
    /// when devices change). **STUB** (capture service).
    pub fn set_capture_devices(&self, json: String) -> Result<(), PluginError> {
        Ok(services::capture::set_devices(&json)?)
    }

    /// Every stored `sui/1` tree of a plugin, so views created after the
    /// tree was pushed (or before `set_delegate`) can render it.
    pub fn ui_snapshot(&self, plugin_key: String) -> Vec<UiTree> {
        services::ui::snapshot(&plugin_key)
            .into_iter()
            .map(|(slot, json)| UiTree { slot, json })
            .collect()
    }

    /// A capture stream started. **STUB** (capture service).
    pub fn capture_started(
        &self,
        plugin_key: String,
        stream: u64,
        json: String,
    ) -> Result<(), PluginError> {
        Ok(services::capture::capture_started(
            &plugin_key,
            stream,
            &json,
        )?)
    }

    /// A capture stream ended (`status` is a `swimble_status_t`). **STUB**.
    pub fn capture_ended(
        &self,
        plugin_key: String,
        stream: u64,
        status: i32,
    ) -> Result<(), PluginError> {
        Ok(services::capture::capture_ended(
            &plugin_key,
            stream,
            status,
        )?)
    }

    /// Key event from the focused-window monitor (`kVK_*` code). Delivered to
    /// plugins that opted in to keyboard events.
    pub fn report_key_event(&self, kvk: u16, pressed: bool) {
        if let Some(code) = keycodes::mumble_keycode_for_kvk(kvk) {
            manager().events.post(HostEvent::KeyEvent { code, pressed });
        }
    }

    /// The focused server window changed (`None` = no server window focused).
    pub fn set_focused_connection(&self, conn_id: Option<i32>) {
        manager().set_focused_connection(conn_id.map(ConnId));
    }

    /// App moved to foreground/background.
    pub fn set_app_foreground(&self, foreground: bool) {
        manager().events.post(HostEvent::AppState { foreground });
    }

    // -- host mirror setters ----------------------------------------------------

    /// `MUMBLE_TM_*` (0 continuous, 1 voice activation, 2 push-to-talk).
    pub fn set_transmission_mode(&self, mode: i32) {
        manager().mirror.set_transmission_mode(mode);
    }

    /// Voice hold in 10 ms frames.
    pub fn set_voice_hold(&self, frames: i64) {
        manager().mirror.set_voice_hold(frames);
    }

    pub fn set_vad_thresholds(&self, silence: f64, speech: f64) {
        manager().mirror.set_vad_thresholds(silence, speech);
    }

    pub fn set_positional_settings(
        &self,
        min_distance: f64,
        max_distance: f64,
        bloom: f64,
        min_volume: f64,
    ) {
        manager()
            .mirror
            .set_positional_settings(min_distance, max_distance, bloom, min_volume);
    }

    pub fn set_self_mute_deaf(&self, muted: bool, deafened: bool) {
        let m = &manager().mirror;
        m.set_self_mute(muted);
        m.set_self_deaf(deafened);
    }

    pub fn set_local_mute(&self, conn_id: i32, session: u32, muted: bool) {
        manager()
            .mirror
            .set_local_mute(ConnId(conn_id), session, muted);
    }

    pub fn replace_local_mutes(&self, conn_id: i32, sessions: Vec<u32>) {
        manager()
            .mirror
            .replace_local_mutes(ConnId(conn_id), &sessions);
    }

    /// Plugins' global microphone-activation override (read by the audio engine).
    pub fn mic_activation_override(&self) -> bool {
        manager().mirror.mic_activation_override()
    }

    /// Diagnostics: events dropped because the plugin event queue overflowed.
    pub fn dropped_event_count(&self) -> u64 {
        manager().events.dropped()
    }
}

// ---------------------------------------------------------------------------
// Install / remove helpers (blocking; helper threads only)
// ---------------------------------------------------------------------------

/// The `<slug>/` folder a record's install directory lives in.
fn slug_dir(rec: &PluginRecord, plugins_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    bundle::installed_dir(rec, plugins_dir).and_then(|d| d.parent().map(|p| p.to_path_buf()))
}

/// See [`PluginManagerFfi::install`].
fn install_into(
    source: &std::path::Path,
    plugins_dir: &std::path::Path,
) -> Result<PluginInfo, PluginError> {
    let m = manager();
    let installed = bundle::install(source, plugins_dir)?;
    let mut rec = installed.record;
    let new_slug = installed.dir.parent().map(|p| p.to_path_buf());
    let previous = m.with_records(|s| {
        s.records()
            .iter()
            .find(|r| {
                r.key == rec.key || (new_slug.is_some() && slug_dir(r, plugins_dir) == new_slug)
            })
            .cloned()
    })?;
    let mut reenable = false;
    if let Some(old) = &previous {
        // Keep the user's decisions; the new hash still has to be trusted.
        rec.key = old.key.clone();
        rec.enabled = old.enabled;
        rec.positional_enabled = old.positional_enabled;
        rec.keyboard_enabled = old.keyboard_enabled;
        rec.audio_hooks_enabled = old.audio_hooks_enabled;
        rec.binding = old.binding;
        rec.follow_focus = old.follow_focus;
        rec.extension_enabled = old.extension_enabled;
        rec.grants = old.grants.clone();
        rec.trusted_sha256 = old.trusted_sha256.clone();
        rec.found_in_mumble = old.found_in_mumble;
        if m.plugin_by_key(&old.key).is_some() || m.legacy_plugin(&old.key).is_some() {
            m.disable(&old.key)?;
            reenable = old.enabled;
        }
    }
    let key = rec.key.clone();
    m.with_records(|s| {
        s.upsert(rec.clone());
        s.save()
    })??;
    if let Some(old) = &previous {
        if bundle::installed_dir(old, plugins_dir)
            .zip(std::fs::canonicalize(&installed.dir).ok())
            .is_some_and(|(o, n)| o != n)
        {
            if let Err(e) = bundle::remove_installed(old, plugins_dir) {
                eprintln!("[plugins] could not delete the previous version of {key}: {e}");
            }
        }
    }
    LOAD_ERRORS.lock().remove(&key);
    refresh_signing(&key);
    if reenable {
        // The record keeps enabled = true either way; a failure is shown.
        let _ = enable_and_note(&key);
    }
    m.notify_plugins_changed();
    let rec = m
        .with_records(|s| s.get(&key).cloned())?
        .ok_or_else(|| PluginError::NotFound(key.clone()))?;
    let loaded = m.plugin_by_key(&key);
    Ok(record_to_info(&rec, loaded.as_ref()))
}

/// See [`PluginManagerFfi::remove`].
fn remove_from(key: &str, plugins_dir: Option<&std::path::Path>) -> Result<(), PluginError> {
    let m = manager();
    m.disable(key)?;
    let rec = m.with_records(|s| -> Result<PluginRecord, HostError> {
        let rec = s
            .remove(key)
            .ok_or_else(|| HostError::NotFound(key.to_string()))?;
        s.save()?;
        Ok(rec)
    })??;
    LOAD_ERRORS.lock().remove(key);
    SIGNING.lock().remove(key);
    if let Some(dir) = plugins_dir {
        if let Err(e) = bundle::remove_installed(&rec, dir) {
            eprintln!("[plugins] could not delete the files of {key}: {e}");
        }
    }
    m.notify_plugins_changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_host::loader::fixtures::{build, LIB_EXT};
    use crate::plugin_host::positional;
    use crate::plugin_host::testing::fake_lock;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// Point the global manager at a fresh `plugins.json` in a tempdir.
    fn fresh_records() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        manager()
            .load_records(dir.path().join("plugins.json"))
            .unwrap();
        dir
    }

    fn record(key: &str) -> PluginRecord {
        manager()
            .with_records(|s| s.get(key).cloned())
            .unwrap()
            .unwrap()
    }

    fn add_record(path: &Path, trusted: bool) -> String {
        let mut rec = PluginRecord::for_path(path);
        if trusted {
            rec.trusted_sha256 = Some(crate::plugin_host::records::sha256_file(path).unwrap());
        }
        let key = rec.key.clone();
        manager()
            .with_records(|s| {
                s.upsert(rec);
                s.save()
            })
            .unwrap()
            .unwrap();
        key
    }

    fn info(key: &str) -> PluginInfo {
        PluginManagerFfi::new()
            .list_plugins()
            .into_iter()
            .find(|i| i.key == key)
            .unwrap()
    }

    fn write_bundle(path: &Path, lib: &Path, version: &str) {
        let lib_name = format!("libupd.{LIB_EXT}");
        let os = bundle::native_os();
        let xml = format!(
            r#"<?xml version="1.0"?>
<bundle version="1.0.0">
  <assets><plugin os="{os}" arch="universal">{lib_name}</plugin></assets>
  <name>Update Test</name>
  <version>{version}</version>
</bundle>"#
        );
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        z.start_file("manifest.xml", opts).unwrap();
        z.write_all(xml.as_bytes()).unwrap();
        z.start_file(lib_name.as_str(), opts).unwrap();
        z.write_all(&std::fs::read(lib).unwrap()).unwrap();
        z.finish().unwrap();
    }

    fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if f() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for {what}");
    }

    #[test]
    fn enable_failures_show_in_plugin_info_until_cleared() {
        let _g = fake_lock();
        let _dir = fresh_records();
        let lib = build("probe_plugin.c", "ffi_err", &["PLUGIN_NAME=\"FfiErr\""]);
        let key = add_record(&lib, false);
        let r = enable_and_note(&key);
        assert!(matches!(r, Err(HostError::TrustRequired { .. })));
        let i = info(&key);
        assert!(!i.loaded);
        assert!(
            i.error.as_deref().unwrap_or("").contains("must be trusted"),
            "{:?}",
            i.error
        );
        // Trust it: the next enable succeeds and clears the error.
        let sha = record(&key).lib_sha256.unwrap();
        manager()
            .with_records(|s| s.get_mut(&key).unwrap().trusted_sha256 = Some(sha))
            .unwrap();
        enable_and_note(&key).unwrap();
        let i = info(&key);
        assert!(i.loaded && i.enabled);
        assert_eq!(i.error, None);
        assert_eq!(i.kind, PluginApiKind::Modern);
        assert_eq!(i.name, "FfiErr");
        manager().disable(&key).unwrap();
        assert!(!info(&key).loaded);
    }

    #[test]
    fn legacy_plugins_enable_through_the_manager() {
        let _g = fake_lock();
        let _dir = fresh_records();
        let lib = build("legacy_plugin.cpp", "ffi_legacy", &[]);
        let key = add_record(&lib, true);
        manager()
            .with_records(|s| s.get_mut(&key).unwrap().positional_enabled = true)
            .unwrap();
        enable_and_note(&key).unwrap();
        let entry = manager().legacy_plugin(&key).expect("legacy entry");
        assert!(entry.handle.is_some());
        let i = info(&key);
        assert!(i.loaded && i.enabled, "{i:?}");
        assert_eq!(i.kind, PluginApiKind::Legacy);
        assert!(i.name.starts_with("Legacy Fixture"), "{}", i.name);
        assert_eq!(i.features, vec!["positional".to_string()]);
        assert_eq!(i.error, None);
        // Polled: frames arrive from the shim.
        wait_for("legacy frame", || {
            positional::current().is_some_and(|f| f.context.starts_with(b"Legacy Fixture"))
        });
        // Enabling again is a no-op; the path-loaded positional plugin reuses
        // the manager's instance instead of opening a second one.
        enable_and_note(&key).unwrap();
        let canon = std::fs::canonicalize(&lib).unwrap();
        assert!(manager().legacy_active_for(&canon));
        crate::plugins::load(lib.to_str().unwrap()).unwrap();
        assert!(!crate::plugins::legacy_path_loaded(&canon));
        crate::plugins::unload();
        assert!(manager().legacy_plugin(&key).is_some(), "still enabled");

        manager().disable(&key).unwrap();
        assert!(manager().legacy_plugin(&key).is_none());
        assert!(!info(&key).loaded);
        assert!(!record(&key).enabled);
        wait_for("legacy unlinked", || {
            positional::current().is_none_or(|f| !f.context.starts_with(b"Legacy Fixture"))
        });

        // The reverse: path-loaded first, enabling from the list is refused.
        crate::plugins::load(lib.to_str().unwrap()).unwrap();
        assert!(crate::plugins::legacy_path_loaded(&canon));
        let r = enable_and_note(&key);
        assert!(matches!(r, Err(HostError::Denied(_))), "{r:?}");
        assert!(info(&key).error.is_some());
        crate::plugins::unload();
    }

    #[test]
    fn install_updates_in_place_and_remove_deletes_files() {
        let _g = fake_lock();
        let records_dir = fresh_records();
        let plugins = records_dir.path().join("Plugins");
        let work = tempfile::tempdir().unwrap();
        let lib_v1 = build("probe_plugin.c", "ffi_upd_v1", &["PLUGIN_NAME=\"Upd\""]);
        let lib_v2 = build("probe_plugin.c", "ffi_upd_v2", &["PLUGIN_NAME=\"Upd2\""]);

        // v1: fresh record, disabled and untrusted.
        let src1 = work.path().join("v1.mumble_plugin");
        write_bundle(&src1, &lib_v1, "1.0.0");
        let i1 = install_into(&src1, &plugins).unwrap();
        assert!(!i1.enabled && !i1.trusted);
        assert_eq!(i1.version.as_deref(), Some("1.0.0"));
        let key = i1.key.clone();
        let dir1 = plugins.join("update-test").join("1.0.0");
        assert!(dir1.is_dir());

        // The user trusts, grants and enables it.
        let sha1 = record(&key).lib_sha256.unwrap();
        manager()
            .with_records(|s| {
                let r = s.get_mut(&key).unwrap();
                r.trusted_sha256 = Some(sha1.clone());
                r.grants = vec!["ui".into()];
                r.keyboard_enabled = true;
            })
            .unwrap();
        enable_and_note(&key).unwrap();
        assert!(info(&key).loaded);

        // v2 (different library): same record, settings kept, old folder
        // gone, re-enable needs the new hash trusted.
        let src2 = work.path().join("v2.mumble_plugin");
        write_bundle(&src2, &lib_v2, "2.0.0");
        let i2 = install_into(&src2, &plugins).unwrap();
        assert_eq!(i2.key, key);
        assert_eq!(i2.version.as_deref(), Some("2.0.0"));
        assert!(i2.enabled, "stays enabled");
        assert!(!i2.loaded, "new hash is not trusted yet");
        assert!(i2.error.as_deref().unwrap_or("").contains("trusted"));
        assert_eq!(i2.granted_caps, vec!["ui".to_string()]);
        assert!(i2.keyboard);
        assert!(!dir1.exists(), "old version deleted");
        let dir2 = plugins.join("update-test").join("2.0.0");
        assert!(dir2.is_dir());
        let count = manager().with_records(|s| s.records().len()).unwrap();
        assert_eq!(count, 1, "no duplicate record");
        assert_eq!(record(&key).trusted_sha256.as_deref(), Some(sha1.as_str()));

        // Trusting the new hash and enabling loads it from the new folder.
        let sha2 = record(&key).lib_sha256.unwrap();
        assert_ne!(sha1, sha2);
        manager()
            .with_records(|s| s.get_mut(&key).unwrap().trusted_sha256 = Some(sha2))
            .unwrap();
        enable_and_note(&key).unwrap();
        let p = manager().plugin_by_key(&key).unwrap();
        assert!(p.path.starts_with(&dir2), "{}", p.path.display());
        assert_eq!(info(&key).name, "Upd2");

        // Remove: disabled, record gone, files deleted (slug folder too).
        remove_from(&key, Some(&plugins)).unwrap();
        assert!(manager().plugin_by_key(&key).is_none());
        assert!(manager().with_records(|s| s.get(&key).is_none()).unwrap());
        assert!(!plugins.join("update-test").exists());
        assert!(matches!(
            remove_from(&key, Some(&plugins)),
            Err(PluginError::NotFound(_))
        ));
    }

    #[test]
    fn remove_never_deletes_foreign_libraries() {
        let _g = fake_lock();
        let records_dir = fresh_records();
        let plugins = records_dir.path().join("Plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        // A library the user added from elsewhere.
        let work = tempfile::tempdir().unwrap();
        let foreign = work.path().join(format!("libforeign.{LIB_EXT}"));
        std::fs::copy(build("probe_plugin.c", "ffi_foreign", &[]), &foreign).unwrap();
        let key = add_record(&foreign, false);
        remove_from(&key, Some(&plugins)).unwrap();
        assert!(foreign.is_file());
        // A folder inside Plugins without an owner marker is kept too.
        let stray: PathBuf = plugins.join("stray").join("1.0");
        std::fs::create_dir_all(&stray).unwrap();
        let lib = stray.join(format!("libstray.{LIB_EXT}"));
        std::fs::write(&lib, b"x").unwrap();
        let key = add_record(&lib, false);
        remove_from(&key, Some(&plugins)).unwrap();
        assert!(lib.is_file());
    }

    #[test]
    fn reinstalling_a_plain_library_keeps_its_record() {
        let _g = fake_lock();
        let records_dir = fresh_records();
        let plugins = records_dir.path().join("Plugins");
        let work = tempfile::tempdir().unwrap();
        let src = work.path().join(format!("libplainre.{LIB_EXT}"));
        std::fs::copy(build("probe_plugin.c", "ffi_plain_re", &[]), &src).unwrap();
        let i1 = install_into(&src, &plugins).unwrap();
        manager()
            .with_records(|s| s.get_mut(&i1.key).unwrap().grants = vec!["storage".into()])
            .unwrap();
        let i2 = install_into(&src, &plugins).unwrap();
        assert_eq!(i1.key, i2.key);
        assert_eq!(i2.granted_caps, vec!["storage".to_string()]);
        assert_eq!(manager().with_records(|s| s.records().len()).unwrap(), 1);
        assert!(Path::new(&i2.path).is_file());
    }

    #[test]
    fn bootstrap_auto_loads_enabled_plugins_unless_safe_mode() {
        let _g = fake_lock();
        let _dir = fresh_records();
        let good = build("probe_plugin.c", "ffi_boot_ok", &["PLUGIN_NAME=\"BootOk\""]);
        let untrusted = build("probe_plugin.c", "ffi_boot_untrusted", &[]);
        let k_good = add_record(&good, true);
        let k_bad = add_record(&untrusted, false);
        manager()
            .with_records(|s| {
                s.get_mut(&k_good).unwrap().enabled = true;
                s.get_mut(&k_bad).unwrap().enabled = true;
            })
            .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let ffi = PluginManagerFfi::new();

        // Safe mode: nothing loads.
        let list = rt.block_on(ffi.bootstrap(vec![], true)).unwrap();
        let g = list.iter().find(|i| i.key == k_good).unwrap();
        assert!(g.enabled && !g.loaded);

        let list = rt.block_on(ffi.bootstrap(vec![], false)).unwrap();
        let g = list.iter().find(|i| i.key == k_good).unwrap();
        assert!(g.loaded && g.error.is_none(), "{g:?}");
        let b = list.iter().find(|i| i.key == k_bad).unwrap();
        assert!(!b.loaded && b.enabled);
        assert!(b.error.as_deref().unwrap_or("").contains("trusted"));

        // disable clears the error; remove disables a running plugin.
        rt.block_on(ffi.disable(k_bad.clone())).unwrap();
        assert_eq!(info(&k_bad).error, None);
        assert!(!record(&k_bad).enabled);
        manager().set_safe_mode(false);
        manager().disable(&k_good).unwrap();
    }
}
