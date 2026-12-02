//! Swimble Extension ABI v1: handshake, host table and service registry.
//! (owner after the foundation: ext-core engineer)
//!
//! # Implemented here
//! * [`HostInstance`]: the per-plugin `SwimbleHostV1` (first field, so the
//!   `void *host` every service receives converts back with
//!   [`instance_from_host`]). Instances are leaked: the pointer is valid for
//!   the life of the process, and after [`detach`] every call reports
//!   `SWIMBLE_DETACHED`.
//! * `get_service` / `release` / `log` host functions.
//! * Host-allocated buffers: [`write_buf`] fills a `SwimbleBuf`, `release`
//!   frees it (double/unknown releases are ignored; the allocation size comes
//!   from the host's own table, never from the plugin-supplied `token`).
//! * [`ffi_status`]: `catch_unwind` + detached/capability checks for service
//!   entry points; [`ffi_status_buf`] additionally zeroes a `SwimbleBuf` out
//!   parameter first so it is zero on every non-OK status. Host validation is
//!   lock-free (an `ArcSwap` set of live instances), so frame-rate entry
//!   points (`push_pixel_buffer`, `audio.push`) never contend on a mutex.
//! * [`try_attach`] / [`detach`]: the handshake (plan §1.5) and teardown.
//!
//! # Contract for service modules (`services/*.rs`)
//! Each service module exposes `pub const NAME: &str`, `pub const VERSION: u32`
//! and `pub fn vtable() -> Option<&'static SwimbleXxxV1>`; `None` means "not
//! offered yet" and `get_service` returns `SWIMBLE_NOT_FOUND`. Entry points
//! are `unsafe extern "C" fn(host: *const c_void, ...) -> swimble_status_t` and
//! must use [`ffi_status`] / [`ffi_status_cap`] (or [`ffi_status_buf`] when
//! they return a `SwimbleBuf`) as their outermost wrapper.
//!
//! # STUB
//! [`to_swimble_event`] (HostEvent → `SwimbleEvent` JSON payloads per the
//! table in the header) is left to the ext-core engineer.

pub mod abi;
pub mod services;
pub mod ui_tree;

use self::abi::*;
use super::events::HostEvent;
use super::ids::PluginId;
use super::loader::PluginSymbols;
use super::HostError;
use arc_swap::ArcSwap;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_void, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Swimble's own version as reported in `SwimbleHostV1.host_version`.
pub fn host_version() -> u32 {
    let parse = |s: &str| s.parse::<u32>().unwrap_or(0);
    version_pack(
        parse(env!("CARGO_PKG_VERSION_MAJOR")),
        parse(env!("CARGO_PKG_VERSION_MINOR")),
        parse(env!("CARGO_PKG_VERSION_PATCH")),
    )
}

/// Per-plugin host state. `#[repr(C)]` with the ABI table first so a
/// `*const SwimbleHostV1` is also a `*const HostInstance`.
#[repr(C)]
pub struct HostInstance {
    /// The table handed to the plugin. Never mutated after attach.
    pub table: SwimbleHostV1,
    pub plugin_id: PluginId,
    pub plugin_key: String,
    detached: AtomicBool,
    granted: AtomicU64,
}

impl HostInstance {
    /// Whether the plugin has been detached.
    pub fn is_detached(&self) -> bool {
        self.detached.load(Ordering::Acquire)
    }

    /// Currently granted capability bits.
    pub fn granted_caps(&self) -> u64 {
        self.granted.load(Ordering::Acquire)
    }

    /// Update granted capabilities (the user changed grants).
    pub fn set_granted_caps(&self, caps: u64) {
        self.granted
            .store(caps & SWIMBLE_CAP_ALL_V1, Ordering::Release);
    }

    /// The pointer plugins pass back as `void *host`.
    pub fn as_host_ptr(&'static self) -> HostPtr {
        (&self.table as *const SwimbleHostV1).cast()
    }
}

/// Addresses of every leaked [`HostInstance`]. Read lock-free on every
/// service call; written once per attach.
fn live_instances() -> &'static ArcSwap<HashSet<usize>> {
    static SET: OnceLock<ArcSwap<HashSet<usize>>> = OnceLock::new();
    SET.get_or_init(Default::default)
}

/// Create (and leak) a host instance for a plugin.
pub fn new_instance(
    plugin_id: PluginId,
    plugin_key: &str,
    granted_caps: u64,
) -> &'static HostInstance {
    let inst: &'static HostInstance = Box::leak(Box::new(HostInstance {
        table: SwimbleHostV1 {
            struct_size: struct_size_of::<SwimbleHostV1>(),
            abi: SWIMBLE_EXT_ABI_VERSION,
            host_version: host_version(),
            plugin_id: plugin_id.raw(),
            granted_caps: granted_caps & SWIMBLE_CAP_ALL_V1,
            get_service: Some(host_get_service),
            release: Some(host_release),
            log: Some(host_log),
        },
        plugin_id,
        plugin_key: plugin_key.to_string(),
        detached: AtomicBool::new(false),
        granted: AtomicU64::new(granted_caps & SWIMBLE_CAP_ALL_V1),
    }));
    let addr = inst as *const HostInstance as usize;
    live_instances().rcu(|set| {
        let mut next = HashSet::clone(set);
        next.insert(addr);
        Arc::new(next)
    });
    inst
}

/// Convert a `void *host` back into its instance. Unknown pointers yield
/// `None` (never dereferenced).
pub fn instance_from_host(host: HostPtr) -> Option<&'static HostInstance> {
    let addr = host as usize;
    if live_instances().load().contains(&addr) {
        // SAFETY: the address is a leaked, never-freed HostInstance.
        Some(unsafe { &*(addr as *const HostInstance) })
    } else {
        None
    }
}

/// Outermost wrapper for service entry points: catches panics
/// (`SWIMBLE_INTERNAL`), rejects unknown hosts (`SWIMBLE_INVALID_ARG`) and
/// detached plugins (`SWIMBLE_DETACHED`).
pub fn ffi_status(
    host: HostPtr,
    f: impl FnOnce(&'static HostInstance) -> swimble_status_t,
) -> swimble_status_t {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(inst) = instance_from_host(host) else {
            return SWIMBLE_INVALID_ARG;
        };
        if inst.is_detached() {
            return SWIMBLE_DETACHED;
        }
        f(inst)
    }))
    .unwrap_or(SWIMBLE_INTERNAL)
}

/// [`ffi_status`] plus a capability check (`SWIMBLE_DENIED` when any bit of
/// `cap` is not granted).
pub fn ffi_status_cap(
    host: HostPtr,
    cap: u64,
    f: impl FnOnce(&'static HostInstance) -> swimble_status_t,
) -> swimble_status_t {
    ffi_status(host, |inst| {
        if inst.granted_caps() & cap != cap {
            SWIMBLE_DENIED
        } else {
            f(inst)
        }
    })
}

/// [`ffi_status_cap`] for entry points with a `SwimbleBuf` out parameter:
/// a non-NULL `out` is zeroed *before* any check, so the header's promise
/// "on any other status the buffer is zeroed" holds for every error path
/// (unknown host, detached, denied, panic). `cap` may be 0.
///
/// # Safety
/// `out` must be NULL or valid for writes.
pub unsafe fn ffi_status_buf(
    host: HostPtr,
    cap: u64,
    out: *mut SwimbleBuf,
    f: impl FnOnce(&'static HostInstance, *mut SwimbleBuf) -> swimble_status_t,
) -> swimble_status_t {
    if !out.is_null() {
        out.write(SwimbleBuf::ZERO);
    }
    ffi_status_cap(host, cap, |inst| {
        if out.is_null() {
            return SWIMBLE_INVALID_ARG;
        }
        let status = f(inst, out);
        if status != SWIMBLE_OK {
            // Never leave a half-filled buffer behind on error.
            release_buf(out);
            out.write(SwimbleBuf::ZERO);
        }
        status
    })
}

// ---------------------------------------------------------------------------
// Host-allocated buffers
// ---------------------------------------------------------------------------

/// Live host buffers: pointer → allocation length.
fn live_buffers() -> &'static Mutex<HashMap<usize, usize>> {
    static MAP: OnceLock<Mutex<HashMap<usize, usize>>> = OnceLock::new();
    MAP.get_or_init(Default::default)
}

/// Fill `*out` with a host-allocated copy of `bytes` (NUL-terminated).
/// Returns `SWIMBLE_INVALID_ARG` for a NULL `out`.
///
/// # Safety
/// `out` must be NULL or valid for writes.
pub unsafe fn write_buf(out: *mut SwimbleBuf, bytes: &[u8]) -> swimble_status_t {
    if out.is_null() {
        return SWIMBLE_INVALID_ARG;
    }
    let mut v = Vec::with_capacity(bytes.len() + 1);
    v.extend_from_slice(bytes);
    v.push(0);
    let boxed: Box<[u8]> = v.into_boxed_slice();
    let cap = boxed.len();
    let ptr = Box::into_raw(boxed) as *mut u8;
    live_buffers().lock().insert(ptr as usize, cap);
    out.write(SwimbleBuf {
        ptr,
        len: bytes.len(),
        token: cap as u64,
    });
    SWIMBLE_OK
}

/// Free a buffer produced by [`write_buf`] and zero it. Unknown, zeroed or
/// already released buffers are ignored. The allocation length is taken from
/// the host's table; the plugin-visible `token` is not trusted.
///
/// # Safety
/// `buf` must be NULL or valid for reads and writes.
pub unsafe fn release_buf(buf: *mut SwimbleBuf) {
    if buf.is_null() {
        return;
    }
    let b = buf.read();
    if b.ptr.is_null() {
        return;
    }
    let Some(cap) = live_buffers().lock().remove(&(b.ptr as usize)) else {
        return;
    };
    let slice = std::ptr::slice_from_raw_parts_mut(b.ptr.cast_mut(), cap);
    drop(Box::from_raw(slice));
    buf.write(SwimbleBuf::ZERO);
}

// ---------------------------------------------------------------------------
// SwimbleHostV1 functions
// ---------------------------------------------------------------------------

unsafe extern "C" fn host_get_service(
    host: HostPtr,
    name: *const c_char,
    min_version: u32,
    out_vtable: *mut *const c_void,
    out_version: *mut u32,
) -> swimble_status_t {
    ffi_status(host, |_| {
        if name.is_null() || out_vtable.is_null() {
            return SWIMBLE_INVALID_ARG;
        }
        let Ok(name) = CStr::from_ptr(name).to_str() else {
            return SWIMBLE_INVALID_ARG;
        };
        match services::lookup(name, min_version) {
            Some((vtable, version)) => {
                out_vtable.write(vtable);
                if !out_version.is_null() {
                    out_version.write(version);
                }
                SWIMBLE_OK
            }
            None => SWIMBLE_NOT_FOUND,
        }
    })
}

unsafe extern "C" fn host_release(_host: HostPtr, buf: *mut SwimbleBuf) {
    // Releasing works even after detach so plugins can clean up.
    let _ = catch_unwind(AssertUnwindSafe(|| release_buf(buf)));
}

unsafe extern "C" fn host_log(host: HostPtr, level: i32, message: SwimbleStr) {
    let _ = ffi_status(host, |inst| {
        let text = message
            .as_bytes()
            .map(String::from_utf8_lossy)
            .unwrap_or_else(|| "<invalid>".into());
        let tag = match level {
            SWIMBLE_LOG_ERROR => "error",
            SWIMBLE_LOG_WARN => "warn",
            SWIMBLE_LOG_INFO => "info",
            _ => "debug",
        };
        eprintln!(
            "[plugin {} {}] {tag}: {text}",
            inst.plugin_key, inst.plugin_id
        );
        SWIMBLE_OK
    });
}

// ---------------------------------------------------------------------------
// Handshake
// ---------------------------------------------------------------------------

/// A successfully attached extension plugin.
pub struct Attachment {
    pub instance: &'static HostInstance,
    /// The plugin's table as returned by attach (fields beyond its
    /// `struct_size` are zero).
    pub plugin: SwimblePluginV1,
}

// SAFETY: `plugin.user_data` and the callbacks are only ever used on
// plugin-main (`deliver`, `detach`); the struct is shared between threads
// solely to read `instance` and `requested_caps`.
unsafe impl Send for Attachment {}
unsafe impl Sync for Attachment {}

impl Attachment {
    /// Capabilities the plugin asked for.
    pub fn requested_caps(&self) -> u64 {
        self.plugin.requested_caps & SWIMBLE_CAP_ALL_V1
    }

    /// Deliver an ABI event to `on_host_event`. Must run on plugin-main.
    pub fn deliver(&self, event: &SwimbleEvent) {
        if self.instance.is_detached() {
            return;
        }
        if let Some(cb) = self.plugin.on_host_event {
            // SAFETY: plugin callback with the documented signature; `event`
            // outlives the call.
            unsafe { cb(self.plugin.user_data, event) };
        }
    }
}

/// Run the handshake (plan §1.5) for a plugin whose symbols are `syms`.
/// Must run on plugin-main, after `registerAPIFunctions` and before
/// `mumble_init`. The caller decides trust/extension-enabled; this checks the
/// symbols and versions and calls `swimble_plugin_attach`.
///
/// Returns `Ok(None)` when the plugin is not an extension plugin or declines
/// (it then continues as a plain Mumble plugin).
pub fn try_attach(
    syms: &PluginSymbols,
    plugin_id: PluginId,
    plugin_key: &str,
    granted_caps: u64,
) -> Result<Option<Attachment>, HostError> {
    let (Some(abi_version), Some(attach)) = (syms.swimble_abi_version, syms.swimble_attach) else {
        return Ok(None);
    };
    // SAFETY: plugin exports with the documented signatures.
    let plugin_abi = unsafe { abi_version() };
    if abi_major_of(plugin_abi) != SWIMBLE_EXT_ABI_MAJOR {
        return Ok(None);
    }
    let instance = new_instance(plugin_id, plugin_key, granted_caps);
    let mut out = SwimblePluginV1 {
        struct_size: struct_size_of::<SwimblePluginV1>(),
        abi: 0,
        requested_caps: 0,
        user_data: std::ptr::null_mut(),
        on_host_event: None,
        on_detach: None,
    };
    // SAFETY: `instance.table` is valid forever; `out` is a valid, zeroed table
    // of the size we announce.
    let status = unsafe { attach(&instance.table, &mut out) };
    if status != SWIMBLE_OK || abi_major_of(out.abi) != SWIMBLE_EXT_ABI_MAJOR {
        instance.detached.store(true, Ordering::Release);
        return Ok(None);
    }
    // Ignore fields beyond what the plugin claims to have written.
    let size = out.struct_size as usize;
    let ptr = std::mem::size_of::<usize>();
    if size < std::mem::offset_of!(SwimblePluginV1, on_host_event) + ptr {
        out.on_host_event = None;
    }
    if size < std::mem::offset_of!(SwimblePluginV1, on_detach) + ptr {
        out.on_detach = None;
    }
    Ok(Some(Attachment {
        instance,
        plugin: out,
    }))
}

/// Detach (plugin disabled): mark the instance detached and call
/// `on_detach` once. Must run on plugin-main after `mumble_shutdown`.
pub fn detach(att: &Attachment) {
    if att.instance.detached.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Some(cb) = att.plugin.on_detach {
        // SAFETY: plugin callback with the documented signature.
        unsafe { cb(att.plugin.user_data) };
    }
}

/// An ABI event with the storage its pointers refer to.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnedEvent {
    /// JSON text plus a trailing NUL (the ABI promises NUL termination).
    json: String,
    pub data: Option<Arc<[u8]>>,
    pub kind: u32,
    pub connection: i32,
    pub id: u64,
    pub value: i64,
}

impl OwnedEvent {
    /// An event with JSON payload `json` (`"{}"` when empty) and no binary data.
    pub fn new(kind: u32, connection: i32, id: u64, value: i64, json: impl Into<String>) -> Self {
        let mut json = json.into();
        if json.is_empty() {
            json.push_str("{}");
        }
        json.push('\0');
        Self {
            json,
            data: None,
            kind,
            connection,
            id,
            value,
        }
    }

    /// The JSON payload (without the trailing NUL).
    pub fn json(&self) -> &str {
        &self.json[..self.json.len() - 1]
    }

    /// Borrow as a `SwimbleEvent` (valid while `self` lives). `json.ptr` is
    /// NUL-terminated; `json.len` excludes the NUL.
    pub fn as_abi(&self) -> SwimbleEvent {
        SwimbleEvent {
            struct_size: struct_size_of::<SwimbleEvent>(),
            kind: self.kind,
            connection: self.connection,
            reserved: 0,
            id: self.id,
            value: self.value,
            json: SwimbleStr::new(self.json()),
            data: self
                .data
                .as_ref()
                .map_or(std::ptr::null(), |d| d.as_ptr().cast()),
            data_len: self.data.as_ref().map_or(0, |d| d.len()),
        }
    }
}

/// `SWIMBLE_EV_CONNECTION_STATE` for a binding delivery (the extension
/// counterpart of onServerConnected/Synchronized/Disconnected). `Replay` has
/// no extension counterpart (extension plugins query the snapshot instead).
pub fn lifecycle_event(d: super::binding::Delivery) -> Option<OwnedEvent> {
    use super::binding::Delivery;
    let (conn, value, state) = match d {
        Delivery::Connected(c) => (c, SWIMBLE_CONN_CONNECTED, "connected"),
        Delivery::Synchronized(c) => (c, SWIMBLE_CONN_SYNCHRONIZED, "synchronized"),
        Delivery::Disconnected(c) => (c, SWIMBLE_CONN_DISCONNECTED, "disconnected"),
        Delivery::Replay(_) => return None,
    };
    Some(OwnedEvent::new(
        SWIMBLE_EV_CONNECTION_STATE,
        conn.raw(),
        0,
        value,
        format!("{{\"state\":\"{state}\"}}"),
    ))
}

/// `SWIMBLE_EV_BINDING_CHANGED`: the plugin's bound connection changed from
/// `old` to `new` (`None` = unbound, reported as -1).
pub fn binding_changed_event(
    new: Option<super::connections::ConnId>,
    old: Option<super::connections::ConnId>,
    policy: super::binding::BindingPolicy,
) -> OwnedEvent {
    let raw = |c: Option<super::connections::ConnId>| c.map_or(-1, |c| c.raw());
    let policy = match policy {
        super::binding::BindingPolicy::BoundConnection => "bound",
        super::binding::BindingPolicy::AllConnections => "all",
    };
    OwnedEvent::new(
        SWIMBLE_EV_BINDING_CHANGED,
        raw(new),
        0,
        i64::from(raw(old)),
        format!("{{\"policy\":\"{policy}\"}}"),
    )
}

/// `SWIMBLE_EV_SERVER_ACTION_RESULT` for `request` on `conn`: `status` is a
/// `swimble_status_t`; `json` is the payload (`{"error"?, "users"?...}`).
pub fn server_action_result_event(
    conn: super::connections::ConnId,
    request: u64,
    status: i32,
    json: &str,
) -> OwnedEvent {
    OwnedEvent::new(
        SWIMBLE_EV_SERVER_ACTION_RESULT,
        conn.raw(),
        request,
        i64::from(status),
        json,
    )
}

/// Convert a host event to its ABI form for extension plugins (see the
/// event table in `swimble_plugin.h`). **STUB**: returns `None` (nothing
/// delivered) until implemented.
pub fn to_swimble_event(event: &HostEvent) -> Option<OwnedEvent> {
    let _ = event;
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_host::testing;

    #[test]
    fn buffers_roundtrip_and_double_release_is_ignored() {
        let mut b = SwimbleBuf::ZERO;
        assert_eq!(unsafe { write_buf(&mut b, b"{\"a\":1}") }, SWIMBLE_OK);
        assert_eq!(b.len, 7);
        assert_eq!(unsafe { *b.ptr.add(7) }, 0);
        let copy = b;
        // A corrupted token must not influence deallocation.
        b.token = 0;
        unsafe { release_buf(&mut b) };
        assert!(b.ptr.is_null());
        let mut again = copy;
        unsafe { release_buf(&mut again) }; // ignored, no double free
        unsafe { release_buf(std::ptr::null_mut()) };
        assert_eq!(
            unsafe { write_buf(std::ptr::null_mut(), b"") },
            SWIMBLE_INVALID_ARG
        );
    }

    #[test]
    fn instance_lookup_and_detach_semantics() {
        let inst = new_instance(PluginId(4242), "k", SWIMBLE_CAP_UI);
        let host = inst.as_host_ptr();
        assert!(instance_from_host(host).is_some());
        assert!(instance_from_host(std::ptr::null()).is_none());
        assert_eq!(ffi_status(host, |_| SWIMBLE_OK), SWIMBLE_OK);
        assert_eq!(
            ffi_status_cap(host, SWIMBLE_CAP_VIDEO, |_| SWIMBLE_OK),
            SWIMBLE_DENIED
        );
        assert_eq!(ffi_status(host, |_| panic!("x")), SWIMBLE_INTERNAL);
        assert_eq!(
            ffi_status(std::ptr::null(), |_| SWIMBLE_OK),
            SWIMBLE_INVALID_ARG
        );
        inst.detached.store(true, Ordering::Release);
        assert_eq!(ffi_status(host, |_| SWIMBLE_OK), SWIMBLE_DETACHED);
    }

    #[test]
    fn buf_wrapper_zeroes_out_on_every_error() {
        let inst = new_instance(PluginId(4244), "k", SWIMBLE_CAP_UI);
        let host = inst.as_host_ptr();
        let garbage = SwimbleBuf {
            ptr: 0x1234 as *const u8,
            len: 99,
            token: 7,
        };
        let check = |status: i32, b: SwimbleBuf| {
            assert_ne!(status, SWIMBLE_OK);
            assert!(b.ptr.is_null() && b.len == 0 && b.token == 0);
        };
        let mut b = garbage;
        check(
            unsafe { ffi_status_buf(std::ptr::null(), 0, &mut b, |_, _| SWIMBLE_OK) },
            b,
        );
        let mut b = garbage;
        check(
            unsafe { ffi_status_buf(host, SWIMBLE_CAP_VIDEO, &mut b, |_, _| SWIMBLE_OK) },
            b,
        );
        let mut b = garbage;
        check(
            unsafe { ffi_status_buf(host, 0, &mut b, |_, _| panic!("x")) },
            b,
        );
        // A body that filled the buffer and then failed leaves nothing behind.
        let mut b = garbage;
        check(
            unsafe {
                ffi_status_buf(host, 0, &mut b, |_, out| {
                    write_buf(out, b"partial");
                    SWIMBLE_NOT_FOUND
                })
            },
            b,
        );
        let mut b = garbage;
        let status = unsafe { ffi_status_buf(host, 0, &mut b, |_, out| write_buf(out, b"ok")) };
        assert_eq!(status, SWIMBLE_OK);
        assert_eq!(b.len, 2);
        unsafe { release_buf(&mut b) };
        assert_eq!(
            unsafe { ffi_status_buf(host, 0, std::ptr::null_mut(), |_, _| SWIMBLE_OK) },
            SWIMBLE_INVALID_ARG
        );
    }

    #[test]
    fn event_json_is_nul_terminated() {
        let ev = OwnedEvent::new(SWIMBLE_EV_APP_STATE, -1, 0, 1, "");
        assert_eq!(ev.json(), "{}");
        let abi = ev.as_abi();
        assert_eq!(abi.json.len, 2);
        assert_eq!(unsafe { *abi.json.ptr.add(2) }, 0);
    }

    #[test]
    fn get_service_reports_not_found_for_unoffered_services() {
        let inst = new_instance(PluginId(4243), "k", SWIMBLE_CAP_ALL_V1);
        let host = inst.as_host_ptr();
        let get = inst.table.get_service.unwrap();
        let mut vt: *const c_void = std::ptr::null();
        let mut ver = 0;
        let status = unsafe { get(host, c"swimble.nope".as_ptr(), 1, &mut vt, &mut ver) };
        assert_eq!(status, SWIMBLE_NOT_FOUND);
        let status = unsafe { get(host, std::ptr::null(), 1, &mut vt, &mut ver) };
        assert_eq!(status, SWIMBLE_INVALID_ARG);
    }

    #[test]
    fn attach_handshake() {
        let mut syms = testing::fake_symbols();
        assert!(try_attach(&syms, PluginId(1), "k", 0).unwrap().is_none());
        syms.swimble_abi_version = Some(testing::fake_abi_version);
        syms.swimble_attach = Some(testing::fake_attach_refuse);
        assert!(try_attach(&syms, PluginId(2), "k", 0).unwrap().is_none());
        syms.swimble_attach = Some(testing::fake_attach_accept);
        let att = try_attach(&syms, PluginId(3), "k", SWIMBLE_CAP_UI)
            .unwrap()
            .unwrap();
        assert_eq!(att.requested_caps(), SWIMBLE_CAP_UI | SWIMBLE_CAP_STORAGE);
        assert_eq!(att.instance.table.plugin_id, 3);
        detach(&att);
        detach(&att);
        assert!(att.instance.is_detached());
        assert!(testing::FAKE_DETACH_CALLS.load(Ordering::SeqCst) >= 1);
    }

    #[test]
    fn host_version_is_packed() {
        assert_eq!(abi_major_of(SWIMBLE_EXT_ABI_VERSION), 1);
        assert!(host_version() > 0);
    }
}
