//! Soundboard — a sample Swimble plugin written with the `swimble-plugin` SDK.
//!
//! * Clips are generated procedurally (no binary assets): an airhorn, a
//!   beep, a chime, a sad trombone and a laser.
//! * They play through a Swimble **audio source** that is transmitted to the
//!   channel (following PTT/VAD like the microphone) and optionally monitored
//!   locally.
//! * Every clip is a named **shortcut** the user binds in Swimble's
//!   Shortcuts settings, a glass button in the voice **HUD**, and a button
//!   on the plugin's **settings** page next to the volume/transmit/monitor
//!   settings.
//!
//! Audio is fed in 50 ms blocks, up to [`AHEAD_MS`] ahead of playback, from a
//! repeating timer on plugin-main, so the plugin needs no threads.
//!
//! In stock Mumble (or with the extension switched off) it loads as a plain
//! Mumble plugin and does nothing.

use std::collections::VecDeque;
use std::f32::consts::TAU;
use swimble_plugin::prelude::*;
use swimble_plugin::{AudioSourceOptions, ConnectionState, Field, SettingsSchema, ShortcutAction};

/// Mixing rate of the generated clips (the host resamples anyway).
pub const RATE: u32 = 48_000;
/// Block size pushed to the host.
const BLOCK: usize = RATE as usize / 20; // 50 ms
/// How far ahead of playback the queue is kept filled.
pub const AHEAD_MS: usize = 300;
/// Pump timer period.
const PUMP_MS: u32 = 40;

/// `(id, label, SF Symbol)` of every clip.
pub const CLIPS: [(&str, &str, &str); 5] = [
    ("airhorn", "Airhorn", "megaphone.fill"),
    ("beep", "Beep", "dot.radiowaves.left.and.right"),
    ("chime", "Chime", "bell.fill"),
    ("trombone", "Sad trombone", "music.note"),
    ("laser", "Laser", "bolt.fill"),
];

/// Generate a clip as mono samples at [`RATE`] (peak ≤ 0.8).
pub fn generate(id: &str) -> Vec<f32> {
    let secs = |s: f32| (s * RATE as f32) as usize;
    let t = |n: usize| n as f32 / RATE as f32;
    // Short fades avoid clicks.
    let env = |n: usize, len: usize| {
        let f = secs(0.005).max(1);
        ((n.min(len - n) as f32) / f as f32).min(1.0)
    };
    match id {
        "airhorn" => {
            // Three blasts of a bright A-major chord.
            let blast = secs(0.28);
            let gap = secs(0.07);
            let mut out = Vec::new();
            for _ in 0..3 {
                for n in 0..blast {
                    let x = t(n);
                    let s: f32 = [440.0f32, 554.37, 659.25]
                        .iter()
                        .map(|f| {
                            let p = (x * f).fract();
                            // Softened square wave.
                            (TAU * p).sin().signum() * 0.6 + (TAU * p).sin() * 0.4
                        })
                        .sum::<f32>()
                        / 3.0;
                    out.push(0.8 * s * env(n, blast));
                }
                out.extend(std::iter::repeat_n(0.0, gap));
            }
            out
        }
        "beep" => {
            let len = secs(0.25);
            (0..len)
                .map(|n| 0.8 * (TAU * 1000.0 * t(n)).sin() * env(n, len))
                .collect()
        }
        "chime" => {
            // C5-E5-G5 arpeggio with exponential decay.
            let note = secs(0.18);
            let tail = secs(0.6);
            let len = note * 2 + tail;
            (0..len)
                .map(|n| {
                    let mut s = 0.0;
                    for (i, f) in [523.25f32, 659.25, 783.99].iter().enumerate() {
                        let start = i * note;
                        if n >= start {
                            let x = t(n - start);
                            s += (TAU * f * x).sin() * (-4.0 * x).exp();
                        }
                    }
                    0.8 * s / 3.0 * env(n, len)
                })
                .collect()
        }
        "trombone" => {
            // Four descending notes, the last one wobbling.
            let mut out = Vec::new();
            let mut phase = 0.0f32;
            for (i, f) in [392.0f32, 369.99, 349.23, 329.63].iter().enumerate() {
                let len = if i == 3 { secs(0.9) } else { secs(0.35) };
                for n in 0..len {
                    let wobble = if i == 3 {
                        1.0 + 0.015 * (TAU * 5.0 * t(n)).sin()
                    } else {
                        1.0
                    };
                    phase = (phase + f * wobble / RATE as f32).fract();
                    let s = (TAU * phase).sin() * 0.7 + (TAU * 2.0 * phase).sin() * 0.3;
                    out.push(0.8 * s * env(n, len));
                }
            }
            out
        }
        "laser" => {
            // Exponential sweep 2.4 kHz → 200 Hz.
            let len = secs(0.4);
            let mut phase = 0.0f32;
            (0..len)
                .map(|n| {
                    let f = 2400.0 * (200.0f32 / 2400.0).powf(n as f32 / len as f32);
                    phase = (phase + f / RATE as f32).fract();
                    0.8 * (TAU * phase).sin() * env(n, len)
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The plugin state (one instance per enable).
pub struct Soundboard {
    /// The host audio source (created on first play).
    source: Option<u64>,
    /// Connection the source transmits to.
    source_conn: Option<ConnId>,
    /// Samples not yet accepted by the host.
    queue: VecDeque<f32>,
    pump: Option<u64>,
    /// Connection whose HUD shows our buttons.
    hud: Option<ConnId>,
}

impl Soundboard {
    fn settings_page(ctx: &Context) {
        let Some(ui) = ctx.host().and_then(|h| h.ui()) else {
            return;
        };
        let buttons = CLIPS.iter().map(|(id, label, symbol)| {
            sui::button(&format!("play_{id}"), label)
                .symbol(symbol)
                .style("bordered")
        });
        let doc = sui::doc(
            sui::form()
                .child(
                    sui::section("Clips")
                        .footer("Bind clips to keys in Settings › Shortcuts.")
                        .child(sui::hstack().spacing(8.0).children(buttons))
                        .child(
                            sui::button("stop", "Stop")
                                .symbol("stop.fill")
                                .role("destructive"),
                        ),
                )
                .child(sui::section("About").child(sui::markdown(
                    "All clips are synthesized on the fly — the plugin ships no audio files.",
                ))),
        );
        if let Err(e) = ui.set_tree(Slot::Settings, &doc) {
            ctx.log(&format!("settings tree rejected: {e}"));
        }
    }

    /// Show the HUD buttons on `conn` (removing them from the previous one).
    fn set_hud(&mut self, ctx: &Context, conn: Option<ConnId>) {
        let Some(ui) = ctx.host().and_then(|h| h.ui()) else {
            return;
        };
        if let Some(old) = self.hud.take() {
            if Some(old) != conn {
                let _ = ui.clear_tree(Slot::Hud(old));
            }
        }
        let Some(conn) = conn else { return };
        let row = sui::hstack()
            .spacing(6.0)
            .children(CLIPS.iter().map(|(id, label, symbol)| {
                sui::button(&format!("play_{id}"), label)
                    .symbol(symbol)
                    .style("glass")
            }))
            .child(
                sui::button("stop", "Stop")
                    .symbol("stop.fill")
                    .style("glass"),
            );
        match ui.set_tree(Slot::Hud(conn), &sui::doc(row)) {
            Ok(()) => self.hud = Some(conn),
            Err(e) => ctx.log(&format!("HUD tree rejected: {e}")),
        }
    }

    fn ensure_source(&mut self, ctx: &Context) -> Option<u64> {
        let host = ctx.host()?;
        let audio = host.audio()?;
        let bound = host.connections().and_then(|c| c.bound().ok());
        if self.source.is_some() && self.source_conn == bound {
            return self.source;
        }
        if let Some(old) = self.source.take() {
            let _ = audio.destroy_source(old);
        }
        let settings = host.settings();
        let gain = settings.map_or(0.8, |s| s.get_f64("volume", 0.8)) as f32;
        let transmit = settings.is_none_or(|s| s.get_bool("transmit", true)) && bound.is_some();
        let monitor = settings.is_none_or(|s| s.get_bool("monitor", true));
        let mut opts = AudioSourceOptions {
            label: "Soundboard".into(),
            transmit,
            local: monitor || !transmit,
            gain: gain.clamp(0.0, 1.0),
        };
        let id = match audio.create_source(bound, &opts) {
            Ok(id) => id,
            Err(Error::Denied) if transmit => {
                // AUDIO_TRANSMIT not granted: play locally only.
                opts.transmit = false;
                opts.local = true;
                audio.create_source(bound, &opts).ok()?
            }
            Err(e) => {
                ctx.log(&format!("audio source failed: {e}"));
                return None;
            }
        };
        self.source = Some(id);
        self.source_conn = bound;
        Some(id)
    }

    fn play(&mut self, ctx: &Context, clip: &str) {
        let samples = generate(clip);
        if samples.is_empty() || self.ensure_source(ctx).is_none() {
            return;
        }
        self.queue.extend(samples);
        self.pump_audio(ctx);
    }

    fn stop(&mut self, ctx: &Context) {
        self.queue.clear();
        if let Some(audio) = ctx.host().and_then(|h| h.audio()) {
            if let Some(id) = self.source.take() {
                // Destroying discards what the host already queued.
                let _ = audio.destroy_source(id);
            }
        }
        self.stop_pump(ctx);
    }

    /// Push queued audio in 50 ms blocks until the host is [`AHEAD_MS`] ahead.
    fn pump_audio(&mut self, ctx: &Context) {
        let (Some(host), Some(source)) = (ctx.host(), self.source) else {
            return;
        };
        let Some(audio) = host.audio() else { return };
        let mut pushed = 0;
        while !self.queue.is_empty() && pushed < AHEAD_MS * RATE as usize / 1000 {
            let n = self.queue.len().min(BLOCK);
            let block: Vec<f32> = self.queue.iter().take(n).copied().collect();
            match audio.push(source, &block, 1, RATE) {
                Ok(()) => {
                    self.queue.drain(..n);
                    pushed += n;
                }
                Err(Error::Busy) => break,
                Err(e) => {
                    ctx.log(&format!("audio push failed: {e}"));
                    self.queue.clear();
                    break;
                }
            }
        }
        if self.queue.is_empty() {
            self.stop_pump(ctx);
        } else if self.pump.is_none() {
            self.pump = host.timers().and_then(|t| t.start(PUMP_MS, true).ok());
        }
    }

    fn stop_pump(&mut self, ctx: &Context) {
        if let (Some(id), Some(t)) = (self.pump.take(), ctx.host().and_then(|h| h.timers())) {
            let _ = t.cancel(id);
        }
    }

    fn handle_action(&mut self, ctx: &Context, action: &str) {
        if action == "stop" {
            self.stop(ctx);
        } else if let Some(clip) = action.strip_prefix("play_") {
            self.play(ctx, clip);
        }
    }
}

impl SwimblePlugin for Soundboard {
    fn name() -> &'static str {
        "Soundboard"
    }
    fn version() -> Version {
        Version::new(1, 0, 0)
    }
    fn author() -> &'static str {
        "The Swimble Authors"
    }
    fn description() -> &'static str {
        "Synthesized sound clips sent to your channel (Swimble sample)"
    }
    fn requested_caps() -> Caps {
        Caps::UI | Caps::SHORTCUTS | Caps::AUDIO_SOURCE | Caps::AUDIO_TRANSMIT
    }

    fn on_init(ctx: &Context) -> Result<Self, MumbleError> {
        let mut me = Soundboard {
            source: None,
            source_conn: None,
            queue: VecDeque::new(),
            pump: None,
            hud: None,
        };
        let Some(host) = ctx.host() else {
            ctx.log("Soundboard: not running in Swimble; nothing to do");
            return Ok(me);
        };
        if let Some(settings) = host.settings() {
            let schema = SettingsSchema::new()
                .field(Field::double("volume", "Volume", 0.8, 0.0, 1.0))
                .field(
                    Field::bool("transmit", "Send clips to the channel", true)
                        .help("Follows push-to-talk / voice activation like your microphone."),
                )
                .field(Field::bool("monitor", "Hear clips locally", true));
            if let Err(e) = settings.register_schema(&schema) {
                ctx.log(&format!("settings schema rejected: {e}"));
            }
        }
        if let Some(sc) = host.shortcuts() {
            let mut actions: Vec<ShortcutAction> = CLIPS
                .iter()
                .map(|(id, label, _)| {
                    ShortcutAction::new(&format!("play_{id}"), &format!("Play {label}"))
                })
                .collect();
            actions.push(ShortcutAction::new("stop", "Stop all clips"));
            if let Err(e) = sc.declare(&actions) {
                ctx.log(&format!("shortcuts rejected: {e}"));
            }
        }
        Self::settings_page(ctx);
        let bound = host.connections().and_then(|c| c.bound().ok());
        me.set_hud(ctx, bound);
        Ok(me)
    }

    fn on_shutdown(&mut self, ctx: &Context) {
        self.stop(ctx);
    }

    fn on_event(&mut self, ctx: &Context, event: &Event) {
        match event {
            Event::Shortcut {
                action,
                pressed: true,
            } => self.handle_action(ctx, action),
            Event::Ui(ui) if ui.action == "click" => self.handle_action(ctx, &ui.node),
            Event::Timer { timer, .. } if Some(*timer) == self.pump => self.pump_audio(ctx),
            Event::BindingChanged { new, .. } => {
                self.set_hud(ctx, *new);
                // A transmitted source is tied to its connection.
                if self.source_conn != *new {
                    self.stop(ctx);
                }
            }
            Event::ConnectionState { conn, state } => match state {
                ConnectionState::Synchronized => self.set_hud(ctx, Some(*conn)),
                ConnectionState::Disconnected if self.hud == Some(*conn) => self.set_hud(ctx, None),
                _ => {}
            },
            // Recreate the source with the new gain/destinations on next play.
            Event::SettingsChanged { .. } if self.queue.is_empty() => self.stop(ctx),
            _ => {}
        }
    }
}

export_swimble_plugin!(Soundboard);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_are_audible_and_bounded() {
        for (id, _, _) in CLIPS {
            let s = generate(id);
            assert!(s.len() > RATE as usize / 10, "{id} too short");
            let peak = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.1 && peak <= 0.8 + 1e-4, "{id}: peak {peak}");
            assert!(s.iter().all(|x| x.is_finite()));
        }
        assert!(generate("nope").is_empty());
    }
}
