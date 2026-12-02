//! Legacy `getMumblePlugin`/`getMumblePlugin2` positional plugins. **STUB**
//! (owner: loader/bundle engineer).
//!
//! # Contract
//!
//! * Legacy plugins expose C++ objects using `std::wstring`, so they are
//!   driven through a small libc++ shim (`native/legacy_plugin.cpp`, to be
//!   split out of today's `native/plugin_host.cpp`), never from Rust directly.
//! * [`load`] validates `MUMBLE_PLUGIN_MAGIC`/`_2` and the function table,
//!   reads the short name (UTF-8) and returns a [`LegacyPlugin`].
//! * [`LegacyPlugin::fetch`] wraps `trylock`/`fetch`/`unlock` and produces a
//!   [`super::positional::PositionalFrame`]; the positional worker treats
//!   legacy and modern plugins alike.
//! * Low practical value on macOS; the realistic positional test case is a
//!   modern "link" plugin. Until this lands, `crate::plugins` (the old host)
//!   keeps serving legacy plugins.

use super::loader::Library;
use super::positional::PositionalFrame;
use super::HostError;

/// A loaded legacy plugin (opaque shim handle).
#[derive(Debug)]
pub struct LegacyPlugin {
    /// Shim handle (never dereferenced in Rust).
    pub handle: usize,
    pub name: String,
}

/// Validate and wrap a legacy plugin. **STUB**.
pub fn load(lib: &Library) -> Result<LegacyPlugin, HostError> {
    let _ = lib;
    Err(HostError::Unimplemented("legacy::load"))
}

impl LegacyPlugin {
    /// One positional sample, or `None` while unlinked. **STUB**.
    pub fn fetch(&self) -> Option<PositionalFrame> {
        None
    }
}
