//! The 38 Mumble API functions and the two API tables. **PARTIAL STUB**
//! (owner: Mumble-API engineer).
//!
//! # Contract
//!
//! * Version negotiation ([`negotiate`], implemented): a plugin requesting
//!   `[1.0, 1.2)` gets [`api_table_v1_0`], `[1.2, 1.3)` gets [`api_table_v1_2`];
//!   anything else (including 1.3+) is rejected and the plugin is not loaded.
//! * Every function is an `extern "C"` entry point wrapped in `catch_unwind`
//!   (panics become `MUMBLE_EC_INTERNAL_ERROR`) and runs its body through
//!   [`run_api`]: inline on plugin-main, otherwise via
//!   `Dispatcher::call_api` with the 800 ms timeout →
//!   `MUMBLE_EC_API_REQUEST_TIMEOUT`; a panicking body →
//!   `MUMBLE_EC_INTERNAL_ERROR` on either path. Bodies compute plain values; out-params
//!   are written on the calling thread only after success.
//! * Error codes must match Mumble exactly (plan §1.3): unknown caller id → 9
//!   (every function except `freeMemory`), dead/unbound connection → 5 (use
//!   [`super::PluginManager::resolve_connection`]), unsynchronized → 11,
//!   `sendData` payload > 1000 B → 17, data id > 100 B → 18, unknown receiver →
//!   3 (nothing sent), server < 1.4 → 20; comments/descriptions not fetched →
//!   13; `setMumbleSetting_int` always 15; no bool/string setting keys.
//! * Strings/arrays returned to plugins come from `manager().curator` with the
//!   API function name, so `freeMemory` and leak reports work.
//! * Write-backs (self mute/deaf, transmission mode, local mutes, settings,
//!   `log`, `playSample`) go through the UI delegate; the mirror is updated
//!   when Swift echoes the change.
//!
//! Implemented now: `negotiate`, the tables, `freeMemory`,
//! `getActiveServerConnection`, `isConnectionSynchronized`. Every other entry
//! point validates the caller id and returns `MUMBLE_EC_GENERIC_ERROR`.

use super::connections::ConnId;
use super::dispatcher::{plugin_main, CallError};
use super::ids::PluginId;
use super::manager;
use super::mumble_ffi::*;
use std::ffi::{c_char, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Negotiated API table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiTable {
    V1_0,
    V1_2,
}

impl ApiTable {
    /// Pointer passed to `mumble_registerAPIFunctions`. The tables are static,
    /// but each plugin gets its own copy in Mumble; plugins only read it.
    pub fn as_ptr(self) -> *mut c_void {
        match self {
            ApiTable::V1_0 => (api_table_v1_0() as *const MumbleAPI_v_1_0_x)
                .cast_mut()
                .cast(),
            ApiTable::V1_2 => (api_table_v1_2() as *const MumbleAPI_v_1_2_x)
                .cast_mut()
                .cast(),
        }
    }
}

/// Choose the API table for the version a plugin requests.
pub fn negotiate(requested: MumbleVersion) -> Option<ApiTable> {
    match (requested.major, requested.minor) {
        (1, 0..=1) => Some(ApiTable::V1_0),
        (1, 2) => Some(ApiTable::V1_2),
        _ => None,
    }
}

/// Run an API body on plugin-main (inline when already there). A timeout maps
/// to `MUMBLE_EC_API_REQUEST_TIMEOUT`, a panic to `MUMBLE_EC_INTERNAL_ERROR`.
pub fn run_api<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, i32> + Send + 'static,
) -> Result<T, i32> {
    match plugin_main().call_api(f) {
        Ok(r) => r,
        Err(CallError::Timeout) => Err(ErrorCode::API_REQUEST_TIMEOUT),
        Err(CallError::Panicked) => Err(ErrorCode::INTERNAL_ERROR),
    }
}

/// Wrap an entry point body: panics become `MUMBLE_EC_INTERNAL_ERROR`.
fn guard(f: impl FnOnce() -> mumble_error_t) -> mumble_error_t {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(ErrorCode::INTERNAL_ERROR)
}

/// `Ok(())` if `caller` is a loaded plugin, else `MUMBLE_EC_INVALID_PLUGIN_ID`.
fn check_caller(caller: mumble_plugin_id_t) -> Result<(), i32> {
    manager()
        .plugin(PluginId(caller))
        .map(|_| ())
        .ok_or(ErrorCode::INVALID_PLUGIN_ID)
}

/// Write `value` to `out` when non-NULL; returns the status code.
///
/// # Safety
/// `out` must be NULL or valid for writes.
unsafe fn write_out<T>(out: *mut T, r: Result<T, i32>) -> mumble_error_t {
    match r {
        Ok(v) => {
            if out.is_null() {
                return ErrorCode::GENERIC_ERROR;
            }
            out.write(v);
            ErrorCode::OK
        }
        Err(code) => code,
    }
}

/// Placeholder body for functions not implemented yet.
fn unimplemented_api(caller: mumble_plugin_id_t) -> mumble_error_t {
    match check_caller(caller) {
        Ok(()) => ErrorCode::GENERIC_ERROR,
        Err(code) => code,
    }
}

// ---------------------------------------------------------------------------
// Implemented entry points
// ---------------------------------------------------------------------------

unsafe extern "C" fn free_memory(
    _caller: mumble_plugin_id_t,
    pointer: *const c_void,
) -> mumble_error_t {
    // Like upstream, freeMemory does not validate the caller id.
    guard(|| manager().curator.free(pointer))
}

unsafe extern "C" fn get_active_server_connection(
    caller: mumble_plugin_id_t,
    connection: *mut mumble_connection_t,
) -> mumble_error_t {
    guard(|| {
        let r = run_api(move || {
            let m = manager();
            let plugin = m
                .plugin(PluginId(caller))
                .ok_or(ErrorCode::INVALID_PLUGIN_ID)?;
            plugin
                .active_connection(m)
                .map(ConnId::raw)
                .ok_or(ErrorCode::NO_ACTIVE_CONNECTION)
        });
        write_out(connection, r)
    })
}

unsafe extern "C" fn is_connection_synchronized(
    caller: mumble_plugin_id_t,
    connection: mumble_connection_t,
    synchronized: *mut bool,
) -> mumble_error_t {
    guard(|| {
        let r = run_api(move || {
            let m = manager();
            let plugin = m
                .plugin(PluginId(caller))
                .ok_or(ErrorCode::INVALID_PLUGIN_ID)?;
            let (_, conn) = m
                .resolve_connection(&plugin, connection)
                .map_err(|e| e.to_mumble())?;
            Ok(conn.snapshot().synchronized)
        });
        write_out(synchronized, r)
    })
}

// ---------------------------------------------------------------------------
// Stubbed entry points (exact signatures; bodies to be implemented)
// ---------------------------------------------------------------------------

macro_rules! stub_api {
    ($( $name:ident ( $($arg:ident : $ty:ty),* ) ; )*) => {
        $(
            unsafe extern "C" fn $name(caller: mumble_plugin_id_t $(, $arg: $ty)*) -> mumble_error_t {
                $( let _ = $arg; )*
                guard(|| unimplemented_api(caller))
            }
        )*
    };
}

stub_api! {
    get_local_user_id(connection: mumble_connection_t, user_id: *mut mumble_userid_t);
    get_user_name(connection: mumble_connection_t, user_id: mumble_userid_t, name: *mut *const c_char);
    get_channel_name(connection: mumble_connection_t, channel_id: mumble_channelid_t, name: *mut *const c_char);
    get_all_users(connection: mumble_connection_t, users: *mut *mut mumble_userid_t, count: *mut usize);
    get_all_channels(connection: mumble_connection_t, channels: *mut *mut mumble_channelid_t, count: *mut usize);
    get_channel_of_user(connection: mumble_connection_t, user_id: mumble_userid_t, channel: *mut mumble_channelid_t);
    get_users_in_channel(connection: mumble_connection_t, channel_id: mumble_channelid_t, users: *mut *mut mumble_userid_t, count: *mut usize);
    get_local_user_transmission_mode(mode: *mut mumble_transmission_mode_t);
    is_user_locally_muted(connection: mumble_connection_t, user_id: mumble_userid_t, muted: *mut bool);
    is_local_user_muted(muted: *mut bool);
    is_local_user_deafened(deafened: *mut bool);
    get_user_hash(connection: mumble_connection_t, user_id: mumble_userid_t, hash: *mut *const c_char);
    get_server_hash(connection: mumble_connection_t, hash: *mut *const c_char);
    get_user_comment(connection: mumble_connection_t, user_id: mumble_userid_t, comment: *mut *const c_char);
    get_channel_description(connection: mumble_connection_t, channel_id: mumble_channelid_t, description: *mut *const c_char);
    request_local_user_transmission_mode(mode: mumble_transmission_mode_t);
    request_user_move(connection: mumble_connection_t, user_id: mumble_userid_t, channel_id: mumble_channelid_t, password: *const c_char);
    request_microphone_activation_overwrite(activate: bool);
    request_local_mute(connection: mumble_connection_t, user_id: mumble_userid_t, muted: bool);
    request_local_user_mute(muted: bool);
    request_local_user_deaf(deafened: bool);
    request_set_local_user_comment(connection: mumble_connection_t, comment: *const c_char);
    find_user_by_name(connection: mumble_connection_t, name: *const c_char, user_id: *mut mumble_userid_t);
    find_channel_by_name(connection: mumble_connection_t, name: *const c_char, channel_id: *mut mumble_channelid_t);
    get_mumble_setting_bool(key: mumble_settings_key_t, out: *mut bool);
    get_mumble_setting_int(key: mumble_settings_key_t, out: *mut i64);
    get_mumble_setting_double(key: mumble_settings_key_t, out: *mut f64);
    get_mumble_setting_string(key: mumble_settings_key_t, out: *mut *const c_char);
    set_mumble_setting_bool(key: mumble_settings_key_t, value: bool);
    set_mumble_setting_int(key: mumble_settings_key_t, value: i64);
    set_mumble_setting_double(key: mumble_settings_key_t, value: f64);
    set_mumble_setting_string(key: mumble_settings_key_t, value: *const c_char);
    send_data(connection: mumble_connection_t, users: *const mumble_userid_t, user_count: usize, data: *const u8, data_len: usize, data_id: *const c_char);
    log_message(message: *const c_char);
    play_sample_v1_0(path: *const c_char);
    play_sample_v1_2(path: *const c_char, volume: f32);
}

macro_rules! api_table {
    ($ty:ident, $play:ident) => {
        $ty {
            freeMemory: free_memory,
            getActiveServerConnection: get_active_server_connection,
            isConnectionSynchronized: is_connection_synchronized,
            getLocalUserID: get_local_user_id,
            getUserName: get_user_name,
            getChannelName: get_channel_name,
            getAllUsers: get_all_users,
            getAllChannels: get_all_channels,
            getChannelOfUser: get_channel_of_user,
            getUsersInChannel: get_users_in_channel,
            getLocalUserTransmissionMode: get_local_user_transmission_mode,
            isUserLocallyMuted: is_user_locally_muted,
            isLocalUserMuted: is_local_user_muted,
            isLocalUserDeafened: is_local_user_deafened,
            getUserHash: get_user_hash,
            getServerHash: get_server_hash,
            getUserComment: get_user_comment,
            getChannelDescription: get_channel_description,
            requestLocalUserTransmissionMode: request_local_user_transmission_mode,
            requestUserMove: request_user_move,
            requestMicrophoneActivationOvewrite: request_microphone_activation_overwrite,
            requestLocalMute: request_local_mute,
            requestLocalUserMute: request_local_user_mute,
            requestLocalUserDeaf: request_local_user_deaf,
            requestSetLocalUserComment: request_set_local_user_comment,
            findUserByName: find_user_by_name,
            findChannelByName: find_channel_by_name,
            getMumbleSetting_bool: get_mumble_setting_bool,
            getMumbleSetting_int: get_mumble_setting_int,
            getMumbleSetting_double: get_mumble_setting_double,
            getMumbleSetting_string: get_mumble_setting_string,
            setMumbleSetting_bool: set_mumble_setting_bool,
            setMumbleSetting_int: set_mumble_setting_int,
            setMumbleSetting_double: set_mumble_setting_double,
            setMumbleSetting_string: set_mumble_setting_string,
            sendData: send_data,
            log: log_message,
            playSample: $play,
        }
    };
}

static API_V1_0: MumbleAPI_v_1_0_x = api_table!(MumbleAPI_v_1_0_x, play_sample_v1_0);
static API_V1_2: MumbleAPI_v_1_2_x = api_table!(MumbleAPI_v_1_2_x, play_sample_v1_2);

/// The API 1.0 table.
pub fn api_table_v1_0() -> &'static MumbleAPI_v_1_0_x {
    &API_V1_0
}

/// The API 1.2 table.
pub fn api_table_v1_2() -> &'static MumbleAPI_v_1_2_x {
    &API_V1_2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiation_ranges() {
        let v = MumbleVersion::new;
        assert_eq!(negotiate(v(1, 0, 0)), Some(ApiTable::V1_0));
        assert_eq!(negotiate(v(1, 1, 7)), Some(ApiTable::V1_0));
        assert_eq!(negotiate(v(1, 2, 0)), Some(ApiTable::V1_2));
        assert_eq!(negotiate(v(1, 2, 9)), Some(ApiTable::V1_2));
        assert_eq!(negotiate(v(1, 3, 0)), None);
        assert_eq!(negotiate(v(2, 0, 0)), None);
        assert_eq!(negotiate(v(0, 9, 0)), None);
    }

    #[test]
    fn unknown_plugin_id_is_rejected_except_free_memory() {
        let bogus = u32::MAX - 7;
        let mut conn = 0;
        // SAFETY: entry points accept any arguments; out pointer is valid.
        unsafe {
            assert_eq!(
                (api_table_v1_2().getActiveServerConnection)(bogus, &mut conn),
                ErrorCode::INVALID_PLUGIN_ID
            );
            assert_eq!(
                (api_table_v1_2().log)(bogus, c"x".as_ptr()),
                ErrorCode::INVALID_PLUGIN_ID
            );
            let x = 1u8;
            assert_eq!(
                (api_table_v1_0().freeMemory)(bogus, (&x as *const u8).cast()),
                ErrorCode::POINTER_NOT_FOUND
            );
        }
    }

    #[test]
    fn tables_are_distinct_and_stable() {
        assert_ne!(ApiTable::V1_0.as_ptr(), ApiTable::V1_2.as_ptr());
        assert_eq!(ApiTable::V1_2.as_ptr(), ApiTable::V1_2.as_ptr());
    }
}
