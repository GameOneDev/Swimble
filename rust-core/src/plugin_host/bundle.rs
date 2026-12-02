//! `.mumble_plugin` bundles and plain-library installation. **STUB**
//! (owner: loader/bundle engineer).
//!
//! # Contract (plan §1.6)
//!
//! * [`parse_manifest`] parses `manifest.xml` with `roxmltree`:
//!   `<bundle version="1.0.0">` → `<assets>` → `<plugin os=".." arch="..">path</plugin>`
//!   entries (Mumble rules; unknown root elements ignored) plus the optional
//!   root `<swimble abi="1">` block: `<component id os arch sha256 href?>path</component>`,
//!   `<permission>name</permission>` (capability names), `<service min="N">name</service>`
//!   and `<update url=".."/>`. Paths are relative, must not escape the bundle
//!   (`..`, absolute) → [`HostError::InvalidArgument`].
//! * [`select_library`] picks `os="macos"` (or `"linux"` on Linux) with arch
//!   order universal → native → x86_64.
//! * [`install`] accepts a `.mumble_plugin` (zip, `deflate`) or a plain
//!   `.dylib`/`.so`; extracts/copies to
//!   `<plugins_dir>/<slug>/<version>/`, verifies every `<swimble>` component
//!   sha256 (mismatch → error, nothing installed), runs a validation load
//!   (`loader::probe`, no `mumble_init`) and returns a [`PluginRecord`]
//!   (disabled, untrusted) for the caller to store. The record carries
//!   everything the trust dialog needs before the first enable: `lib_sha256`,
//!   `name`/`version`/`author`/`description` (from the probe),
//!   `requested_caps` (`<permission>`), `services`, `update_url` and
//!   `install_dir` (the bundle root, reported as `swimble.core` `bundle_dir`). Zip entries are size
//!   capped (256 MiB total) and path-sanitised.
//! * [`scan_mumble_plugin_dirs`] lists libraries in Mumble's own plugin
//!   folders (read-only, non-recursive) for "Found in Mumble".

use super::records::PluginRecord;
use super::HostError;
use std::path::{Path, PathBuf};

/// One `<assets><plugin>` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestPlugin {
    pub os: String,
    pub arch: String,
    pub path: String,
}

/// One `<swimble><component>` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestComponent {
    pub id: String,
    pub os: String,
    pub arch: String,
    pub sha256: String,
    pub path: String,
    /// Optional on-demand download URL.
    pub href: Option<String>,
}

/// The optional `<swimble abi="1">` block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SwimbleBlock {
    pub abi: u32,
    pub components: Vec<ManifestComponent>,
    pub permissions: Vec<String>,
    /// `(service name, minimum version)`.
    pub services: Vec<(String, u32)>,
    pub update_url: Option<String>,
}

/// A parsed `manifest.xml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub bundle_version: String,
    pub name: Option<String>,
    pub version: Option<String>,
    pub plugins: Vec<ManifestPlugin>,
    pub swimble: Option<SwimbleBlock>,
}

/// Outcome of [`install`].
#[derive(Clone, Debug)]
pub struct Installed {
    /// New record (disabled, untrusted, hash filled in).
    pub record: PluginRecord,
    /// Directory the bundle was extracted to.
    pub dir: PathBuf,
    pub manifest: Option<Manifest>,
}

/// Parse `manifest.xml`. **STUB**.
pub fn parse_manifest(xml: &str) -> Result<Manifest, HostError> {
    let _ = xml;
    Err(HostError::Unimplemented("bundle::parse_manifest"))
}

/// Pick the library entry for `os`/`native_arch`. **STUB**.
pub fn select_library<'a>(
    manifest: &'a Manifest,
    os: &str,
    native_arch: &str,
) -> Option<&'a ManifestPlugin> {
    let _ = (manifest, os, native_arch);
    None
}

/// Install a bundle or plain library into `plugins_dir`. **STUB**.
pub fn install(source: &Path, plugins_dir: &Path) -> Result<Installed, HostError> {
    let _ = (source, plugins_dir);
    Err(HostError::Unimplemented("bundle::install"))
}

/// Libraries in Mumble's own plugin folders. **STUB**: empty.
pub fn scan_mumble_plugin_dirs() -> Vec<PathBuf> {
    Vec::new()
}

/// Default install root: `<data dir>/Plugins`.
pub fn default_plugins_dir() -> Option<PathBuf> {
    super::records::default_data_dir().map(|d| d.join("Plugins"))
}
