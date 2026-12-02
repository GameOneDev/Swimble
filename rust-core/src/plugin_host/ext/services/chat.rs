//! `swimble.chat` — Chat integration: send, filters, slash commands, cards. **STUB**.
//!
//! # Contract
//! * `send_message` (`SWIMBLE_CAP_CHAT_WRITE`) parses the target JSON into
//!   `connections::TextTarget` and calls `HostConnection::send_text_message`.
//! * Filters (`SWIMBLE_CAP_CHAT_FILTER`): when enabled, incoming/outgoing
//!   messages are offered to plugins in enable order as
//!   `SWIMBLE_EV_TEXT_MESSAGE` with `SWIMBLE_TEXTF_FILTER`; each plugin has
//!   50 ms to `resolve_filter` (default PASS). [`filter_incoming`] /
//!   [`filter_outgoing`] are **asynchronous**: they return immediately with a
//!   `oneshot::Receiver` that resolves to the final outcome. Callers await it
//!   (`client.rs` inside its reader task, Swift via the uniffi surface) and
//!   never block a tokio worker, the MainActor or plugin-main. The chain is
//!   driven from plugin-main by events and per-request deadlines, never by
//!   waiting there.
//! * Messages sent by plugins (`send_message`) skip the outgoing filter
//!   chain: only user-composed messages are filtered.
//! * Slash commands: [`run_command`] is called by the composer before sending;
//!   [`commands`] lists registered commands for autocompletion; registry
//!   changes call `PluginUiDelegate::chat_commands_changed`.
//! * `post_card` → `PluginUiDelegate::post_chat_card(conn, plugin_key, json)`.
//!
//! Until implemented, [`vtable`] returns `None` and `get_service` reports
//! `SWIMBLE_NOT_FOUND`, so plugins degrade gracefully. Entry points must be
//! `unsafe extern "C"` functions wrapped in `ext::ffi_status`/`ffi_status_cap`.

use crate::plugin_host::connections::ConnId;
use crate::plugin_host::ext::abi::{
    SwimbleChatV1, SWIMBLE_SERVICE_CHAT, SWIMBLE_SERVICE_CHAT_VERSION,
};
use tokio::sync::oneshot;

/// Service name.
pub const NAME: &str = SWIMBLE_SERVICE_CHAT;
/// Offered version.
pub const VERSION: u32 = SWIMBLE_SERVICE_CHAT_VERSION;

/// The service vtable, or `None` while not offered. **STUB**.
pub fn vtable() -> Option<&'static SwimbleChatV1> {
    None
}

/// Result of running a message through plugin filters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterOutcome {
    Pass,
    Replace(String),
    Drop,
}

/// A registered composer command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    pub plugin_key: String,
    pub name: String,
    pub summary: String,
    pub usage: String,
    /// Static argument completions offered by the composer.
    pub completions: Vec<String>,
}

/// Run an incoming message through enabled incoming filters. Returns at
/// once; the receiver yields the final outcome (Pass if no plugin filters).
/// **STUB**: resolves to Pass immediately.
pub fn filter_incoming(
    conn: ConnId,
    actor: Option<u32>,
    html: &str,
) -> oneshot::Receiver<FilterOutcome> {
    let _ = (conn, actor, html);
    resolved(FilterOutcome::Pass)
}

/// Run a user-composed outgoing message through enabled outgoing filters.
/// Returns at once; see [`filter_incoming`]. **STUB**: resolves to Pass.
pub fn filter_outgoing(conn: ConnId, html: &str) -> oneshot::Receiver<FilterOutcome> {
    let _ = (conn, html);
    resolved(FilterOutcome::Pass)
}

fn resolved(outcome: FilterOutcome) -> oneshot::Receiver<FilterOutcome> {
    let (tx, rx) = oneshot::channel();
    let _ = tx.send(outcome);
    rx
}

/// If `line` is `/name args` for a registered command, deliver
/// `SWIMBLE_EV_CHAT_COMMAND` and return true (the line is not sent).
/// **STUB**: false.
pub fn run_command(conn: ConnId, channel: i32, line: &str) -> bool {
    let _ = (conn, channel, line);
    false
}

/// Registered commands, for autocompletion. **STUB**: empty.
pub fn commands() -> Vec<CommandSpec> {
    Vec::new()
}
