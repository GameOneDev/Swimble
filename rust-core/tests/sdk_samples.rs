//! The sample plugins (`examples/`) and the Rust SDK (`rust-core/sdk/`)
//! through the real host.
//!
//! `scripts/package_plugin_example.sh all --debug` builds every sample
//! (the C one with `cc`, the Rust ones from the SDK workspace with
//! `cargo --locked`) and packages it as a `.mumble_plugin`. Each test then
//! goes through the production path: `bundle::install` → a trusted
//! `plugins.json` record → `PluginManager::enable` (`loader::open` +
//! `loader::classify` + the enable sequence with the extension handshake),
//! against `FakeConnection`s and a `RecordingDelegate` standing in for Swift.

use mumble_core::plugin_host::connections::{
    ConnId, HostConnection, SnapChannel, SnapUser, TextTarget,
};
use mumble_core::plugin_host::dispatcher::plugin_main;
use mumble_core::plugin_host::ext::abi::*;
use mumble_core::plugin_host::ext::services::{self, chat, chat::FilterOutcome, shortcuts, ui};
use mumble_core::plugin_host::ext::ui_tree;
use mumble_core::plugin_host::loader::{self, PluginKind};
use mumble_core::plugin_host::testing::{self, FakeCall, FakeConnection, RecordingDelegate};
use mumble_core::plugin_host::{bundle, manager, LoadedPlugin, PluginState};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Build and package every sample once per test binary.
fn bundles() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let out = std::env::temp_dir().join(format!("swimble-sdk-samples-{}", std::process::id()));
        let script = repo_root().join("scripts/package_plugin_example.sh");
        let output = Command::new("bash")
            .arg(&script)
            .args(["all", "--debug", "--out"])
            .arg(&out)
            .output()
            .expect("run package_plugin_example.sh");
        assert!(
            output.status.success(),
            "packaging the samples failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        out
    })
}

fn flush() {
    plugin_main().call_api(|| ()).unwrap();
}

/// One test's host environment: data root, records, delegate.
struct Env {
    work: tempfile::TempDir,
    delegate: Arc<RecordingDelegate>,
    conns: Vec<ConnId>,
    keys: Vec<String>,
}

impl Env {
    fn new() -> Env {
        let work = tempfile::tempdir().unwrap();
        services::core::set_data_root(Some(work.path().join("data")));
        manager()
            .load_records(work.path().join("plugins.json"))
            .unwrap();
        let delegate = RecordingDelegate::new();
        manager().set_delegate(Some(delegate.clone()));
        Env {
            work,
            delegate,
            conns: Vec::new(),
            keys: Vec::new(),
        }
    }

    /// A synchronized connection with users 1 (us) and 2, channels 0 and 1.
    fn connection(&mut self) -> (Arc<FakeConnection>, ConnId) {
        let conn = FakeConnection::new();
        conn.update(|s| {
            s.synchronized = true;
            s.local_session = Some(1);
            s.server_version = Some((1, 5, 0));
            s.title = "Test server".into();
            s.users = vec![
                Arc::new(SnapUser {
                    session: 1,
                    name: "me".into(),
                    ..Default::default()
                }),
                Arc::new(SnapUser {
                    session: 2,
                    name: "bob".into(),
                    ..Default::default()
                }),
            ];
            s.channels = vec![
                Arc::new(SnapChannel {
                    id: 0,
                    name: "Root".into(),
                    ..Default::default()
                }),
                Arc::new(SnapChannel {
                    id: 1,
                    parent: Some(0),
                    name: "Lobby".into(),
                    ..Default::default()
                }),
            ];
        });
        let dynconn: Arc<dyn HostConnection> = conn.clone();
        let cid = manager().connections.register(&dynconn, 1);
        self.conns.push(cid);
        (conn, cid)
    }

    /// Install `<example>.mumble_plugin` and add a trusted record with
    /// `caps` granted. Returns the record key and the installed library.
    fn install(&mut self, example: &str, caps: u64, extension: bool) -> (String, PathBuf) {
        let bundle_path = bundles().join(format!("{example}.mumble_plugin"));
        let installed = bundle::install(&bundle_path, &self.work.path().join("plugins"))
            .unwrap_or_else(|e| panic!("install {example}: {e}"));
        let manifest = installed.manifest.expect("bundle has a manifest");
        assert_eq!(manifest.bundle_version, "1.0.0");
        assert_eq!(manifest.swimble.as_ref().map(|s| s.abi), Some(1));
        let mut rec = installed.record;
        // The manifest's <permission> list is what the trust dialog shows.
        assert!(!rec.requested_caps.is_empty(), "{rec:?}");
        rec.trusted_sha256 = rec.lib_sha256.clone();
        rec.grants = caps_to_names(caps);
        rec.extension_enabled = extension;
        rec.follow_focus = false;
        let (key, lib) = (rec.key.clone(), rec.path.clone());
        manager()
            .with_records(|s| {
                s.upsert(rec);
                s.save()
            })
            .unwrap()
            .unwrap();
        // The library classifies as an extension plugin without running it.
        let opened = loader::open(&lib).unwrap();
        let (kind, syms) = loader::classify(&opened).unwrap();
        assert_eq!(kind, PluginKind::Extension, "{example}");
        if example != "hello-swimble" {
            // export_swimble_plugin! emits the optional metadata exports too.
            assert!(syms.set_mumble_info.is_some() && syms.get_version.is_some());
            assert!(syms.on_server_synchronized.is_some() && syms.on_receive_data.is_some());
        }
        self.keys.push(key.clone());
        (key, lib)
    }

    /// Enable `key` and make sure it is bound to `cid`.
    fn enable(&self, key: &str, cid: Option<ConnId>) -> Arc<LoadedPlugin> {
        manager()
            .enable(key)
            .unwrap_or_else(|e| panic!("enable {key}: {e}"));
        let plugin = manager().plugin_by_key(key).expect("loaded");
        assert_eq!(plugin.state(), PluginState::Active);
        if let Some(cid) = cid {
            if plugin.binding().bound() != Some(cid) {
                manager().bind_to_connection(key, cid).unwrap();
            }
        }
        flush();
        flush();
        plugin
    }

    fn calls(&self) -> Vec<String> {
        self.delegate.take()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        for key in &self.keys {
            let _ = manager().disable(key);
        }
        flush();
        for cid in &self.conns {
            manager().connections.retire(*cid);
        }
        flush();
        manager().set_delegate(None);
        services::core::set_data_root(None);
    }
}

/// Every stored tree of `key`, validated as `sui/1`.
fn trees(key: &str) -> Vec<(String, String)> {
    let snap = ui::snapshot(key);
    for (slot, json) in &snap {
        assert!(ui_tree::UiSlot::parse(slot).is_some(), "bad slot {slot}");
        ui_tree::validate_document(json).unwrap_or_else(|e| panic!("{slot}: {e}\n{json}"));
    }
    snap
}

fn tree(key: &str, slot: &str) -> Option<String> {
    trees(key)
        .into_iter()
        .find(|(s, _)| s == slot)
        .map(|(_, j)| j)
}

/// Poll `cond` (flushing plugin-main) for up to `secs`.
fn wait_for(secs: u64, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        flush();
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

// ---------------------------------------------------------------------------

#[test]
fn hello_swimble_fills_every_ui_slot_and_reacts_to_events() {
    let _g = testing::fake_lock();
    let mut env = Env::new();
    let (_conn, cid) = env.connection();
    let c = cid.raw();
    let (key, _) = env.install("hello-swimble", SWIMBLE_CAP_UI | SWIMBLE_CAP_OVERLAY, true);
    let plugin = env.enable(&key, Some(cid));
    let att = plugin.attachment().expect("attach happened before init");
    assert_eq!(att.requested_caps(), SWIMBLE_CAP_UI | SWIMBLE_CAP_OVERLAY);

    let mut expected: Vec<String> = [
        "settings",
        "window:hello",
        "user_menu",
        "channel_menu",
        "app_menu",
        "channel_decoration",
        "user_decoration",
        "menubar",
        "status",
        "overlay",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for kind in ["hud", "inspector", "stage", "toolbar"] {
        expected.push(format!("{kind}:{c}"));
    }
    expected.sort();
    let mut slots: Vec<String> = trees(&key).into_iter().map(|(s, _)| s).collect();
    slots.sort();
    assert_eq!(slots, expected);
    // The user decoration names our session from the Mumble API.
    assert!(tree(&key, "user_decoration")
        .unwrap()
        .contains(&format!(r#""conn":{c}"#)));

    // A click patches the settings page in place.
    env.calls();
    ui::ui_event(
        &key,
        r#"{"slot":"settings","node":"count","action":"click"}"#,
    )
    .unwrap();
    assert!(wait_for(2, || tree(&key, "settings")
        .unwrap()
        .contains("Clicked 1 time")));
    assert!(env
        .calls()
        .iter()
        .any(|c| c.starts_with(&format!("ui_tree_changed:{key}:settings:"))));
    // A user-menu command carries its context.
    ui::ui_event(
        &key,
        &format!(r#"{{"slot":"user_menu","node":"wave","action":"click","context":{{"conn":{c},"session":2}}}}"#),
    )
    .unwrap();
    assert!(wait_for(2, || tree(&key, "status")
        .unwrap()
        .contains("Waved at 2")));
    // Menus open the plugin window.
    ui::ui_event(
        &key,
        r#"{"slot":"app_menu","node":"open_window","action":"click"}"#,
    )
    .unwrap();
    assert!(wait_for(2, || env
        .delegate
        .calls
        .lock()
        .iter()
        .any(|x| x.starts_with(&format!("open_window:{key}:hello:")))));

    // Rebinding moves the per-window slots.
    let (_conn2, cid2) = env.connection();
    manager().bind_to_connection(&key, cid2).unwrap();
    let c2 = cid2.raw();
    assert!(wait_for(2, || {
        let slots: Vec<String> = trees(&key).into_iter().map(|(s, _)| s).collect();
        slots.contains(&format!("hud:{c2}")) && !slots.contains(&format!("hud:{c}"))
    }));

    // Disabling withdraws everything.
    manager().disable(&key).unwrap();
    flush();
    assert!(ui::snapshot(&key).is_empty());
}

#[test]
fn samples_run_as_plain_mumble_plugins_without_the_extension() {
    let _g = testing::fake_lock();
    let mut env = Env::new();
    let (_conn, cid) = env.connection();
    for example in ["hello-swimble", "chat-tools", "soundboard"] {
        // Everything granted, but the user switched the extension off.
        let (key, _) = env.install(example, SWIMBLE_CAP_ALL_V1, false);
        let plugin = env.enable(&key, Some(cid));
        assert!(plugin.attachment().is_none(), "{example} attached");
        assert_eq!(plugin.state(), PluginState::Active, "{example}");
        assert!(ui::snapshot(&key).is_empty(), "{example}");
        assert!(chat::commands().iter().all(|c| c.plugin_key != key));
        assert!(shortcuts::declared(&key).is_empty());
        manager().disable(&key).unwrap();
        flush();
    }
    // The C sample says hello through the Mumble API's log (chat line).
    let calls = env.calls();
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("post_chat_line:")
                && c.contains("running as a plain Mumble plugin")),
        "{calls:#?}"
    );
}

#[test]
fn chat_tools_commands_filter_cards_and_timers() {
    let _g = testing::fake_lock();
    let mut env = Env::new();
    let (conn, cid) = env.connection();
    let c = cid.raw();
    let caps =
        SWIMBLE_CAP_UI | SWIMBLE_CAP_CHAT_WRITE | SWIMBLE_CAP_CHAT_FILTER | SWIMBLE_CAP_NOTIFY;
    let (key, _) = env.install("chat-tools", caps, true);
    let plugin = env.enable(&key, Some(cid));
    assert!(plugin.attachment().is_some());
    assert!(tree(&key, "settings").unwrap().contains("test_reminder"));
    let calls = env.calls();
    assert!(
        calls.iter().any(
            |x| x.starts_with(&format!("settings_schema_changed:{key}:"))
                && x.contains("expand_emotes")
        ),
        "{calls:#?}"
    );

    // Commands with completions.
    let cmds = chat::commands();
    let roll = cmds.iter().find(|c| c.name == "roll").expect("/roll");
    assert_eq!(roll.plugin_key, key);
    assert!(roll.completions.contains(&"2d6".to_string()));
    for name in ["shrug", "tableflip", "lenny", "remind"] {
        assert!(cmds.iter().any(|c| c.name == name), "/{name}");
    }

    // /roll sends the result to the channel and posts a card.
    assert!(chat::run_command(cid, 1, "/roll 2d6"));
    assert!(wait_for(2, || conn.calls().iter().any(|x| matches!(
        x,
        FakeCall::SendTextMessage { html, .. } if html.contains("rolled 2d6")
    ))));
    let sent = conn
        .calls()
        .into_iter()
        .find_map(|x| match x {
            FakeCall::SendTextMessage { target, html } if html.contains("rolled 2d6") => {
                Some((target, html))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(
        sent.0,
        TextTarget {
            channels: vec![1],
            ..Default::default()
        }
    );
    assert!(wait_for(2, || env.delegate.calls.lock().iter().any(|x| x
        .starts_with(&format!("post_chat_card:{c}:{key}:"))
        && x.contains("2d6 = "))));

    // /shrug with text.
    assert!(chat::run_command(cid, 0, "/shrug oh well"));
    assert!(wait_for(2, || conn.calls().iter().any(|x| matches!(
        x,
        FakeCall::SendTextMessage { html, .. } if html == "oh well ¯\\_(ツ)_/¯"
    ))));

    // The outgoing filter expands emoticons in typed messages.
    let rx = chat::filter_outgoing(cid, "hi :shrug:");
    assert_eq!(
        rx.blocking_recv().unwrap(),
        FilterOutcome::Replace("hi ¯\\_(ツ)_/¯".into())
    );
    let rx = chat::filter_outgoing(cid, "nothing to do");
    assert_eq!(rx.blocking_recv().unwrap(), FilterOutcome::Pass);

    // A one-shot reminder (clamped to the 10 ms timer minimum) fires as a card.
    assert!(chat::run_command(cid, 0, "/remind 0 tea is ready"));
    assert!(wait_for(3, || env
        .delegate
        .calls
        .lock()
        .iter()
        .any(|x| x.starts_with("post_chat_card:")
            && x.contains("tea is ready")
            && !x.contains("I will remind"))));

    // Settings: the repeating reminder starts after a user edit.
    services::settings::user_set(&key, "reminder_minutes", "1").unwrap();
    services::settings::user_set(&key, "reminder_enabled", "true").unwrap();
    flush();
    flush();
    // The settings page button shows it right away.
    ui::ui_event(
        &key,
        r#"{"slot":"settings","node":"test_reminder","action":"click"}"#,
    )
    .unwrap();
    assert!(wait_for(2, || env
        .delegate
        .calls
        .lock()
        .iter()
        .any(|x| x.contains("Stand up and stretch"))));

    // Disable and enable again: a fresh instance re-registers everything.
    manager().disable(&key).unwrap();
    flush();
    assert!(chat::commands().iter().all(|c| c.plugin_key != key));
    let plugin = env.enable(&key, Some(cid));
    assert!(plugin.attachment().is_some());
    assert!(chat::commands()
        .iter()
        .any(|c| c.name == "roll" && c.plugin_key == key));
}

#[test]
fn soundboard_plays_clips_through_a_transmitted_audio_source() {
    let _g = testing::fake_lock();
    let mut env = Env::new();
    let (_conn, cid) = env.connection();
    let c = cid.raw();
    let caps = SWIMBLE_CAP_UI
        | SWIMBLE_CAP_SHORTCUTS
        | SWIMBLE_CAP_AUDIO_SOURCE
        | SWIMBLE_CAP_AUDIO_TRANSMIT;
    let (key, _) = env.install("soundboard", caps, true);
    let plugin = env.enable(&key, Some(cid));
    assert!(plugin.attachment().is_some());

    // Shortcuts, settings page and HUD buttons.
    let declared: Vec<String> = shortcuts::declared(&key)
        .into_iter()
        .map(|a| a.id)
        .collect();
    for id in [
        "play_airhorn",
        "play_beep",
        "play_chime",
        "play_trombone",
        "play_laser",
        "stop",
    ] {
        assert!(declared.contains(&id.to_string()), "{id}: {declared:?}");
    }
    assert!(tree(&key, "settings").unwrap().contains("play_chime"));
    assert!(wait_for(2, || tree(&key, &format!("hud:{c}"))
        .is_some_and(|t| t.contains("play_beep"))));

    let mut frame = vec![0.0f32; 960];
    assert!(
        !services::audio::mix_transmitted(cid, &mut frame),
        "silent before"
    );

    // A shortcut press queues the clip; it comes out of the encoder path.
    shortcuts::shortcut_pressed(&key, "play_beep", true).unwrap();
    flush();
    flush();
    let sources = services::audio::sources();
    assert!(sources.iter().any(|s| s.plugin_key == key), "{sources:?}");
    let mut frame = vec![0.0f32; 960];
    assert!(services::audio::mix_transmitted(cid, &mut frame));
    let peak = frame.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.1, "peak {peak}");
    // Not for other connections.
    let mut other = vec![0.0f32; 960];
    assert!(!services::audio::mix_transmitted(
        ConnId(c + 1000),
        &mut other
    ));

    // The HUD stop button discards the rest.
    ui::ui_event(
        &key,
        &format!(r#"{{"slot":"hud:{c}","node":"stop","action":"click","context":{{"conn":{c}}}}}"#),
    )
    .unwrap();
    flush();
    flush();
    let mut frame = vec![0.0f32; 960];
    assert!(
        !services::audio::mix_transmitted(cid, &mut frame),
        "stopped"
    );

    // A long clip is fed by the pump timer while it plays (~1 s airhorn).
    shortcuts::shortcut_pressed(&key, "play_airhorn", true).unwrap();
    flush();
    let mut audible = 0;
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut next = Instant::now();
    while Instant::now() < deadline && audible < 40 {
        let mut frame = vec![0.0f32; 960];
        // The clip is also monitored locally: play the part of the playback
        // mixer too, or the local queue fills up and the source stalls.
        let mut stereo = vec![0.0f32; 1920];
        services::audio::mix_local(&mut stereo, 2);
        let got = services::audio::mix_transmitted(cid, &mut frame);
        let loud = frame.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        if got && loud > 0.05 {
            audible += 1;
        }
        next += Duration::from_millis(20);
        if let Some(d) = next.checked_duration_since(Instant::now()) {
            std::thread::sleep(d);
        }
    }
    // 1.05 s of audio (three blasts with short gaps) gives over 40 audible
    // 20 ms frames only if the plugin kept refilling the 500 ms host queue.
    assert!(audible >= 40, "only {audible} audible frames");
}
