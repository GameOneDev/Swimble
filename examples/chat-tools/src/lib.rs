//! Chat Tools — a sample Swimble plugin written with the `swimble-plugin` SDK.
//!
//! * Slash commands with autocompletion: `/roll 2d6`, `/shrug`,
//!   `/tableflip`, `/lenny`, `/remind 10 tea is ready`.
//! * An outgoing chat filter that expands `:shrug:`, `:tableflip:` and
//!   `:lenny:` in messages you type.
//! * Message cards: dice results and reminders are posted as native cards.
//! * Timers: one-shot `/remind` timers and a repeating reminder configured
//!   in the plugin's settings page.
//!
//! In stock Mumble (or with the extension switched off) it loads as a plain
//! Mumble plugin and only logs that the chat features need Swimble.

use std::collections::HashMap;
use swimble_plugin::prelude::*;
use swimble_plugin::{CommandSpec, Field, SettingsSchema, Target};

/// Text emoticons (`:name:` in messages, `/name` as a command).
const EMOTES: [(&str, &str); 3] = [
    ("shrug", "¯\\_(ツ)_/¯"),
    ("tableflip", "(╯°□°)╯︵ ┻━┻"),
    ("lenny", "( ͡° ͜ʖ ͡°)"),
];

/// The plugin state (one instance per enable).
pub struct ChatTools {
    rng: u64,
    /// Repeating reminder timer from the settings.
    reminder: Option<u64>,
    /// One-shot `/remind` timers: id → (connection, text).
    oneshots: HashMap<u64, (ConnId, String)>,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A parsed dice expression `NdM(+K|-K)`.
#[derive(Debug, PartialEq, Eq)]
struct Dice {
    count: u32,
    sides: u32,
    modifier: i64,
}

fn parse_dice(spec: &str) -> Option<Dice> {
    let spec = spec.trim().to_ascii_lowercase();
    if spec.is_empty() {
        return Some(Dice {
            count: 1,
            sides: 6,
            modifier: 0,
        });
    }
    let (dice, modifier) = match spec.find(['+', '-']) {
        Some(i) => (&spec[..i], spec[i..].parse::<i64>().ok()?),
        None => (&spec[..], 0),
    };
    let (n, m) = dice.split_once('d')?;
    let count = if n.is_empty() { 1 } else { n.parse().ok()? };
    let sides = m.parse().ok()?;
    if !(1..=100).contains(&count) || !(2..=1000).contains(&sides) || modifier.abs() > 10_000 {
        return None;
    }
    Some(Dice {
        count,
        sides,
        modifier,
    })
}

impl ChatTools {
    fn next(&mut self) -> u64 {
        // xorshift64*: good enough for dice.
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn target(channel: ChannelId) -> Target {
        if channel >= 0 {
            Target::Channel {
                id: channel,
                tree: false,
            }
        } else {
            Target::Current
        }
    }

    fn card(ctx: &Context, conn: ConnId, title: &str, body: sui::Node) {
        if let Some(chat) = ctx.host().and_then(|h| h.chat()) {
            if let Err(e) = chat.post_card(conn, Some(title), &sui::doc(body)) {
                ctx.log(&format!("post_card failed: {e}"));
            }
        }
    }

    fn roll(&mut self, ctx: &Context, cmd: &ChatCommand) {
        let Some(d) = parse_dice(&cmd.args) else {
            Self::card(
                ctx,
                cmd.conn,
                "Dice",
                sui::vstack().child(
                    sui::label(&format!("Cannot roll “{}”. Try /roll 2d6+1", cmd.args))
                        .symbol("exclamationmark.triangle")
                        .color("orange"),
                ),
            );
            return;
        };
        let rolls: Vec<u32> = (0..d.count)
            .map(|_| (self.next() % u64::from(d.sides)) as u32 + 1)
            .collect();
        let total = rolls.iter().map(|&r| i64::from(r)).sum::<i64>() + d.modifier;
        let spec = match d.modifier {
            0 => format!("{}d{}", d.count, d.sides),
            m => format!("{}d{}{m:+}", d.count, d.sides),
        };
        let list = rolls
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let html = format!("🎲 rolled {spec}: [{list}] = <b>{total}</b>");
        if let Some(chat) = ctx.host().and_then(|h| h.chat()) {
            if let Err(e) = chat.send_message(cmd.conn, &Self::target(cmd.channel), &html) {
                ctx.log(&format!("send_message failed: {e}"));
            }
        }
        let faces = sui::hstack().spacing(6.0).children(
            rolls
                .iter()
                .take(24)
                .map(|r| sui::badge(&r.to_string()).symbol("die.face.5")),
        );
        Self::card(
            ctx,
            cmd.conn,
            "Dice",
            sui::vstack()
                .child(faces)
                .child(sui::label(&format!("{spec} = {total}")).style("headline")),
        );
    }

    fn emote(ctx: &Context, cmd: &ChatCommand, face: &str) {
        let text = if cmd.args.is_empty() {
            face.to_string()
        } else {
            format!("{} {face}", escape(&cmd.args))
        };
        if let Some(chat) = ctx.host().and_then(|h| h.chat()) {
            let _ = chat.send_message(cmd.conn, &Self::target(cmd.channel), &text);
        }
    }

    fn remind(&mut self, ctx: &Context, cmd: &ChatCommand) {
        let (mins, text) = cmd.args.split_once(' ').unwrap_or((cmd.args.as_str(), ""));
        let Some(timers) = ctx.host().and_then(|h| h.timers()) else {
            return;
        };
        let Ok(mins) = mins.parse::<f64>() else {
            Self::card(
                ctx,
                cmd.conn,
                "Reminder",
                sui::label("Usage: /remind <minutes> <text>"),
            );
            return;
        };
        let ms = (mins * 60_000.0).clamp(10.0, 24.0 * 3_600_000.0) as u32;
        let text = if text.trim().is_empty() {
            "Reminder"
        } else {
            text.trim()
        };
        match timers.start(ms, false) {
            Ok(id) => {
                self.oneshots.insert(id, (cmd.conn, text.to_string()));
                Self::card(
                    ctx,
                    cmd.conn,
                    "Reminder",
                    sui::label(&format!("I will remind you in {mins} min: {text}")).symbol("alarm"),
                );
            }
            Err(e) => ctx.log(&format!("timer failed: {e}")),
        }
    }

    fn show_reminder(ctx: &Context, conn: Option<ConnId>, text: &str) {
        let Some(host) = ctx.host() else { return };
        let conn = conn.or_else(|| host.connections().and_then(|c| c.bound().ok()));
        if let Some(conn) = conn {
            Self::card(
                ctx,
                conn,
                "Reminder",
                sui::label(text).symbol("alarm").style("headline"),
            );
        }
        if let Some(n) = host.notify() {
            // Needs CAP_NOTIFY; silently skipped when not granted.
            let _ = n.simple("Chat Tools", text);
        }
    }

    /// (Re)configure the outgoing filter and the repeating reminder from the
    /// current settings.
    fn apply_settings(&mut self, ctx: &Context) {
        let Some(host) = ctx.host() else { return };
        let Some(settings) = host.settings() else {
            return;
        };
        if let Some(chat) = host.chat() {
            let _ = chat.set_outgoing_filter(settings.get_bool("expand_emotes", true));
        }
        if let (Some(timers), Some(id)) = (host.timers(), self.reminder.take()) {
            let _ = timers.cancel(id);
        }
        if settings.get_bool("reminder_enabled", false) {
            let mins = settings.get_i64("reminder_minutes", 30).clamp(1, 240) as u32;
            if let Some(timers) = host.timers() {
                self.reminder = timers.start(mins * 60_000, true).ok();
            }
        }
    }

    fn publish_settings_page(ctx: &Context) {
        let Some(ui) = ctx.host().and_then(|h| h.ui()) else {
            return;
        };
        let mut help = String::from("**Commands**\n\n");
        help.push_str("- `/roll 2d6+1` rolls dice and posts a card\n");
        for (name, face) in EMOTES {
            help.push_str(&format!(
                "- `/{name} [text]` sends {face}; `:{name}:` expands in messages\n"
            ));
        }
        help.push_str("- `/remind 10 tea is ready` sets a one-shot reminder\n");
        let doc =
            sui::doc(
                sui::form()
                    .child(sui::section("Chat Tools").child(sui::markdown(&help)))
                    .child(sui::section("Reminder").child(
                        sui::button("test_reminder", "Show the reminder now").symbol("alarm"),
                    )),
            );
        if let Err(e) = ui.set_tree(Slot::Settings, &doc) {
            ctx.log(&format!("settings tree rejected: {e}"));
        }
    }
}

/// Expand `:name:` emoticons; `None` when nothing changed.
fn expand_emotes(html: &str) -> Option<String> {
    let mut out = html.to_string();
    for (name, face) in EMOTES {
        out = out.replace(&format!(":{name}:"), face);
    }
    (out != html).then_some(out)
}

impl SwimblePlugin for ChatTools {
    fn name() -> &'static str {
        "Chat Tools"
    }
    fn version() -> Version {
        Version::new(1, 0, 0)
    }
    fn author() -> &'static str {
        "The Swimble Authors"
    }
    fn description() -> &'static str {
        "Slash commands, emoticon expansion, dice cards and reminders (Swimble sample)"
    }
    fn requested_caps() -> Caps {
        Caps::UI | Caps::CHAT_WRITE | Caps::CHAT_FILTER | Caps::NOTIFY
    }

    fn on_init(ctx: &Context) -> Result<Self, MumbleError> {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9E37_79B9, |d| d.as_nanos() as u64)
            | 1;
        let mut me = ChatTools {
            rng: seed,
            reminder: None,
            oneshots: HashMap::new(),
        };
        let Some(host) = ctx.host() else {
            ctx.log("Chat Tools: not running in Swimble; slash commands are unavailable");
            return Ok(me);
        };
        if let Some(settings) = host.settings() {
            let schema = SettingsSchema::new()
                .field(
                    Field::bool("expand_emotes", "Expand :shrug: and friends", true)
                        .help("Rewrites messages you send before they leave Swimble."),
                )
                .field(Field::bool("reminder_enabled", "Repeating reminder", false))
                .field(Field::int(
                    "reminder_minutes",
                    "Every (minutes)",
                    30,
                    1,
                    240,
                ))
                .field(Field::string(
                    "reminder_text",
                    "Reminder text",
                    "Stand up and stretch",
                ));
            if let Err(e) = settings.register_schema(&schema) {
                ctx.log(&format!("settings schema rejected: {e}"));
            }
        }
        if let Some(chat) = host.chat() {
            let mut specs = vec![
                CommandSpec::new("roll", "Roll dice and post the result", "/roll 2d6+1")
                    .completions(&["1d6", "2d6", "1d20", "3d8+2", "1d100"]),
                CommandSpec::new("remind", "Remind me later", "/remind <minutes> <text>")
                    .completions(&["5", "10", "30", "60"]),
            ];
            for (name, face) in EMOTES {
                specs.push(CommandSpec::new(
                    name,
                    &format!("Send {face}"),
                    &format!("/{name} [text]"),
                ));
            }
            for spec in &specs {
                if let Err(e) = chat.register_command(spec) {
                    ctx.log(&format!("/{} not registered: {e}", spec.name));
                }
            }
        }
        Self::publish_settings_page(ctx);
        me.apply_settings(ctx);
        Ok(me)
    }

    fn on_shutdown(&mut self, ctx: &Context) {
        // Commands, filters and timers are dropped by the host on detach;
        // cancel timers anyway so a quick re-enable starts clean.
        if let Some(timers) = ctx.host().and_then(|h| h.timers()) {
            for id in self
                .reminder
                .take()
                .into_iter()
                .chain(self.oneshots.keys().copied())
            {
                let _ = timers.cancel(id);
            }
        }
    }

    fn on_event(&mut self, ctx: &Context, event: &Event) {
        match event {
            Event::ChatCommand(cmd) => match cmd.name.as_str() {
                "roll" => self.roll(ctx, cmd),
                "remind" => self.remind(ctx, cmd),
                name => {
                    if let Some((_, face)) = EMOTES.iter().find(|(n, _)| *n == name) {
                        Self::emote(ctx, cmd, face);
                    }
                }
            },
            Event::Timer { timer, .. } => {
                if let Some((conn, text)) = self.oneshots.remove(timer) {
                    Self::show_reminder(ctx, Some(conn), &text);
                } else if Some(*timer) == self.reminder {
                    let text = ctx
                        .host()
                        .and_then(|h| h.settings())
                        .map(|s| s.get_string("reminder_text", "Stand up and stretch"))
                        .unwrap_or_default();
                    Self::show_reminder(ctx, None, &text);
                }
            }
            Event::SettingsChanged { .. } => self.apply_settings(ctx),
            Event::Ui(ui) if ui.slot == "settings" && ui.node == "test_reminder" => {
                let text = ctx
                    .host()
                    .and_then(|h| h.settings())
                    .map(|s| s.get_string("reminder_text", "Stand up and stretch"))
                    .unwrap_or_default();
                Self::show_reminder(ctx, None, &text);
            }
            _ => {}
        }
    }

    fn on_chat_filter(&mut self, _ctx: &Context, message: &TextMessage) -> FilterVerdict {
        if !message.outgoing {
            return FilterVerdict::Pass;
        }
        match expand_emotes(&message.html) {
            Some(html) => FilterVerdict::Replace(html),
            None => FilterVerdict::Pass,
        }
    }
}

export_swimble_plugin!(ChatTools);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dice_parsing() {
        assert_eq!(
            parse_dice(""),
            Some(Dice {
                count: 1,
                sides: 6,
                modifier: 0
            })
        );
        assert_eq!(
            parse_dice("2d6+1"),
            Some(Dice {
                count: 2,
                sides: 6,
                modifier: 1
            })
        );
        assert_eq!(
            parse_dice("d20-2"),
            Some(Dice {
                count: 1,
                sides: 20,
                modifier: -2
            })
        );
        assert_eq!(parse_dice("0d6"), None);
        assert_eq!(parse_dice("2x6"), None);
        assert_eq!(parse_dice("1d1"), None);
    }

    #[test]
    fn emote_expansion() {
        assert_eq!(
            expand_emotes("hi :shrug:").as_deref(),
            Some("hi ¯\\_(ツ)_/¯")
        );
        assert_eq!(expand_emotes("plain"), None);
    }
}
