// hello-swimble — a Swimble extension plugin in plain C (C11).
//
// SPDX-License-Identifier: MIT
//
// One file, two headers: Mumble's MumblePlugin.h (rust-core/native) and
// swimble_plugin.h (rust-core/include). Build with
// scripts/package_plugin_example.sh hello-swimble, or by hand:
//
//   cc -std=c11 -shared -fPIC -I rust-core/native -I rust-core/include
//      examples/hello-swimble/hello_swimble.c -o libhello_swimble.so
//   (macOS: -dynamiclib ... -o libhello_swimble.dylib)
//
// What it shows:
//   * It is an ordinary Mumble 1.2-API plugin. In stock Mumble (or when the
//     user switched its extension off) attach is never called, and it just
//     writes a line to the chat log.
//   * In Swimble, swimble_plugin_attach runs before mumble_init. The plugin
//     then contributes a sui/1 tree to EVERY UI slot: settings, window:hello,
//     hud/inspector/stage/toolbar of the bound window, user_menu,
//     channel_menu, app_menu, channel/user decorations, menubar, status and
//     the speaker overlay.
//   * It reacts to UI events (a click counter patched in place, menu
//     commands, a plugin window opened from menus) and logs every event to
//     Swimble's plugin log.
//   * Per-window slots follow the binding: when Swimble rebinds the plugin
//     to another window, the trees move with it.
//
// Threading: every callback below runs on Swimble's plugin-main thread (the
// Qt main thread in Mumble), so no locking is needed.

#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#include "MumblePlugin.h"
#include "swimble_plugin.h"

// --------------------------------------------------------------- state

static struct MumbleAPI_v_1_2_x mumble;
static int have_api;
static mumble_plugin_id_t plugin_id;

static const SwimbleHostV1 *H; // non-NULL exactly when attached
static const SwimbleUiV1 *ui;
static const SwimbleOverlayV1 *overlay;
static const SwimbleConnectionsV1 *connections;

static mumble_connection_t shown_conn = -1; // window holding our per-window trees
static unsigned clicks;
static int enabled = 1;

// --------------------------------------------------------------- helpers

static SwimbleStr S(const char *s) {
	SwimbleStr r = { s, strlen(s) };
	return r;
}

// Swimble's plugin log when attached, else stderr. (Mumble's log API writes
// to the chat instead; see mumble_init.)
static void logf_(int level, const char *fmt, ...) {
	char line[1024];
	va_list ap;
	va_start(ap, fmt);
	vsnprintf(line, sizeof(line), fmt, ap);
	va_end(ap);
	if (H && H->log) {
		H->log(H, level, S(line));
	} else {
		fprintf(stderr, "[hello-swimble] %s\n", line);
	}
}

static void set_tree(const char *slot, const char *json) {
	if (!ui)
		return;
	swimble_status_t s = ui->set_tree(H, S(slot), S(json));
	if (s != SWIMBLE_OK)
		logf_(SWIMBLE_LOG_WARN, "set_tree %s failed: %d", slot, s);
}

static void clear_tree(const char *slot) {
	if (ui)
		ui->clear_tree(H, S(slot));
}

static void patch_tree(const char *slot, const char *json) {
	if (!ui)
		return;
	swimble_status_t s = ui->patch_tree(H, S(slot), S(json));
	if (s != SWIMBLE_OK)
		logf_(SWIMBLE_LOG_WARN, "patch_tree %s failed: %d", slot, s);
}

static void *service(const char *name) {
	const void *vt = NULL;
	uint32_t version = 0;
	if (!H || !H->get_service || H->get_service(H, name, 1, &vt, &version) != SWIMBLE_OK)
		return NULL;
	return (void *) vt;
}

// --------------------------------------------------------------- trees

// Slots that do not depend on a connection.
static void publish_global_slots(void) {
	set_tree("settings",
			 "{\"v\":\"sui/1\",\"root\":{\"type\":\"form\",\"children\":["
			 "{\"type\":\"section\",\"title\":\"Hello Swimble\",\"children\":["
			 "{\"type\":\"markdown\",\"text\":\"A **C** plugin contributing to every UI slot. "
			 "[Mumble](https://www.mumble.info/)\"},"
			 "{\"type\":\"label\",\"id\":\"clicks\",\"text\":\"Not clicked yet\",\"symbol\":\"hand.tap\"},"
			 "{\"type\":\"button\",\"id\":\"count\",\"label\":\"Click me\",\"style\":\"borderedProminent\"},"
			 "{\"type\":\"toggle\",\"id\":\"enabled\",\"label\":\"Greet new windows\",\"value\":true}]},"
			 "{\"type\":\"section\",\"title\":\"Controls\",\"footer\":\"Every control reports to the plugin log.\","
			 "\"children\":["
			 "{\"type\":\"slider\",\"id\":\"volume\",\"label\":\"Volume\",\"min\":0,\"max\":1,\"step\":0.1,"
			 "\"value\":0.5},"
			 "{\"type\":\"stepper\",\"id\":\"count_step\",\"label\":\"Repeat\",\"min\":1,\"max\":5,\"value\":1},"
			 "{\"type\":\"picker\",\"id\":\"mood\",\"label\":\"Mood\",\"style\":\"segmented\",\"value\":\"happy\","
			 "\"options\":[{\"value\":\"happy\",\"label\":\"Happy\"},{\"value\":\"calm\",\"label\":\"Calm\"}]},"
			 "{\"type\":\"text_field\",\"id\":\"greeting\",\"label\":\"Greeting\",\"placeholder\":\"Hello!\"},"
			 "{\"type\":\"progress\",\"value\":0.3,\"label\":\"Progress\"},"
			 "{\"type\":\"link\",\"label\":\"Mumble plugin docs\",\"url\":\"https://www.mumble.info/\"}]}]}}");

	set_tree("window:hello",
			 "{\"v\":\"sui/1\",\"root\":{\"type\":\"vstack\",\"spacing\":12,\"children\":["
			 "{\"type\":\"image\",\"symbol\":\"hand.wave.fill\",\"size\":48,\"color\":\"accent\"},"
			 "{\"type\":\"label\",\"text\":\"Hello from a plugin window\",\"style\":\"title\"},"
			 "{\"type\":\"button\",\"id\":\"close\",\"label\":\"Close\",\"role\":\"cancel\"}]}}");

	set_tree("user_menu",
			 "{\"v\":\"sui/1\",\"root\":{\"type\":\"vstack\",\"children\":["
			 "{\"type\":\"button\",\"id\":\"wave\",\"label\":\"Wave at user\",\"symbol\":\"hand.wave\"}]}}");

	set_tree("channel_menu",
			 "{\"v\":\"sui/1\",\"root\":{\"type\":\"vstack\",\"children\":["
			 "{\"type\":\"button\",\"id\":\"say_hi\",\"label\":\"Say hi to this channel\",\"symbol\":\"text.bubble\"}]}}");

	set_tree("app_menu",
			 "{\"v\":\"sui/1\",\"root\":{\"type\":\"menu\",\"label\":\"Hello Swimble\",\"children\":["
			 "{\"type\":\"button\",\"id\":\"open_window\",\"label\":\"Open Hello window\"},"
			 "{\"type\":\"divider\"},"
			 "{\"type\":\"toggle\",\"id\":\"enabled\",\"label\":\"Greet new windows\",\"value\":true}]}}");

	set_tree("menubar",
			 "{\"v\":\"sui/1\",\"root\":{\"type\":\"vstack\",\"children\":["
			 "{\"type\":\"label\",\"text\":\"Hello Swimble\",\"symbol\":\"hand.wave\"},"
			 "{\"type\":\"button\",\"id\":\"open_window\",\"label\":\"Open Hello window\"}]}}");

	set_tree("status",
			 "{\"v\":\"sui/1\",\"root\":{\"type\":\"hstack\",\"children\":["
			 "{\"type\":\"badge\",\"id\":\"chip\",\"text\":\"Hello\",\"symbol\":\"hand.wave\",\"color\":\"green\"}]}}");

	if (overlay) {
		swimble_status_t s = overlay->set_contribution(
			H, S("{\"v\":\"sui/1\",\"placement\":\"top\",\"root\":{\"type\":\"hstack\",\"children\":["
				 "{\"type\":\"image\",\"symbol\":\"hand.wave.fill\"},"
				 "{\"type\":\"label\",\"text\":\"Hello\",\"style\":\"caption\"}]}}"));
		if (s != SWIMBLE_OK)
			logf_(SWIMBLE_LOG_WARN, "overlay failed: %d", s);
	}
}

static void clear_window_slots(mumble_connection_t c) {
	char slot[48];
	static const char *const kinds[] = { "hud", "inspector", "stage", "toolbar" };
	for (size_t i = 0; i < sizeof(kinds) / sizeof(kinds[0]); i++) {
		snprintf(slot, sizeof(slot), "%s:%d", kinds[i], c);
		clear_tree(slot);
	}
}

// Slots of one server window, plus the decorations that name its channel
// and local user.
static void publish_window_slots(mumble_connection_t c) {
	char slot[48], json[1024];
	if (c < 0)
		return;
	if (shown_conn >= 0 && shown_conn != c)
		clear_window_slots(shown_conn);
	shown_conn = c;

	snprintf(slot, sizeof(slot), "hud:%d", c);
	set_tree(slot, "{\"v\":\"sui/1\",\"root\":{\"type\":\"hstack\",\"children\":["
				   "{\"type\":\"button\",\"id\":\"hud_wave\",\"label\":\"Wave\",\"symbol\":\"hand.wave\","
				   "\"style\":\"glass\"},"
				   "{\"type\":\"badge\",\"text\":\"Hi\",\"color\":\"blue\"}]}}");

	snprintf(slot, sizeof(slot), "inspector:%d", c);
	snprintf(json, sizeof(json),
			 "{\"v\":\"sui/1\",\"root\":{\"type\":\"section\",\"title\":\"Hello\",\"children\":["
			 "{\"type\":\"label\",\"text\":\"Bound to connection %d\",\"style\":\"caption\"},"
			 "{\"type\":\"button\",\"id\":\"open_window\",\"label\":\"Open Hello window\"}]}}",
			 c);
	set_tree(slot, json);

	snprintf(slot, sizeof(slot), "stage:%d", c);
	set_tree(slot, "{\"v\":\"sui/1\",\"root\":{\"type\":\"hstack\",\"children\":["
				   "{\"type\":\"image\",\"symbol\":\"sparkles\"},"
				   "{\"type\":\"markdown\",\"text\":\"*Hello Swimble* is active in this window.\"}]}}");

	snprintf(slot, sizeof(slot), "toolbar:%d", c);
	set_tree(slot, "{\"v\":\"sui/1\",\"root\":{\"type\":\"hstack\",\"children\":["
				   "{\"type\":\"button\",\"id\":\"open_window\",\"label\":\"Hello\",\"symbol\":\"hand.wave\"}]}}");

	// Decorate the root channel and ourselves.
	snprintf(json, sizeof(json),
			 "{\"v\":\"sui/1\",\"root\":{\"type\":\"vstack\",\"children\":["
			 "{\"type\":\"badge\",\"for\":0,\"conn\":%d,\"text\":\"hi\",\"symbol\":\"hand.wave\"}]}}",
			 c);
	set_tree("channel_decoration", json);

	mumble_userid_t me = 0;
	if (have_api && mumble.getLocalUserID(plugin_id, c, &me) == MUMBLE_EC_OK) {
		snprintf(json, sizeof(json),
				 "{\"v\":\"sui/1\",\"root\":{\"type\":\"vstack\",\"children\":["
				 "{\"type\":\"image\",\"for\":%u,\"conn\":%d,\"symbol\":\"star.fill\",\"color\":\"yellow\"}]}}",
				 me, c);
		set_tree("user_decoration", json);
	}
}

// --------------------------------------------------------------- events

// Minimal JSON helpers for the flat event payloads ("key":"value").
static int json_str(const char *json, const char *key, char *out, size_t cap) {
	char pat[64];
	snprintf(pat, sizeof(pat), "\"%s\":\"", key);
	const char *p = strstr(json, pat);
	if (!p || cap == 0)
		return 0;
	p += strlen(pat);
	size_t n = 0;
	while (p[n] && p[n] != '"' && n + 1 < cap) {
		out[n] = p[n];
		n++;
	}
	out[n] = 0;
	return 1;
}

static long json_num(const char *json, const char *key, long fallback) {
	char pat[64];
	snprintf(pat, sizeof(pat), "\"%s\":", key);
	const char *p = strstr(json, pat);
	long v;
	if (!p || sscanf(p + strlen(pat), "%ld", &v) != 1)
		return fallback;
	return v;
}

static void on_ui(const SwimbleEvent *ev) {
	char slot[80] = "", node[80] = "", action[32] = "";
	const char *json = ev->json.ptr;
	json_str(json, "slot", slot, sizeof(slot));
	json_str(json, "node", node, sizeof(node));
	json_str(json, "action", action, sizeof(action));
	logf_(SWIMBLE_LOG_INFO, "ui %s %s %s %s", slot, node, action, json);

	char patch[512];
	if (strcmp(node, "count") == 0) {
		clicks++;
		snprintf(patch, sizeof(patch),
				 "{\"v\":\"sui/1\",\"ops\":[{\"op\":\"update\",\"id\":\"clicks\",\"props\":"
				 "{\"text\":\"Clicked %u time%s\"}}]}",
				 clicks, clicks == 1 ? "" : "s");
		patch_tree("settings", patch);
	} else if (strcmp(node, "enabled") == 0) {
		enabled = strstr(json, "\"value\":true") != NULL;
		snprintf(patch, sizeof(patch),
				 "{\"v\":\"sui/1\",\"ops\":[{\"op\":\"update\",\"id\":\"enabled\",\"props\":{\"value\":%s}}]}",
				 enabled ? "true" : "false");
		patch_tree("settings", patch); // confirm the change (controls are not two-way bound)
	} else if (strcmp(node, "open_window") == 0 && ui) {
		ui->open_window(H, S("hello"), S("{\"title\":\"Hello Swimble\",\"width\":320,\"height\":220}"));
	} else if (strcmp(node, "close") == 0 && ui) {
		ui->close_window(H, S("hello"));
	} else if (strcmp(node, "wave") == 0 || strcmp(node, "say_hi") == 0 || strcmp(node, "hud_wave") == 0) {
		// Menu events carry their context: {"conn","session"} or {"conn","channel"}.
		long session = json_num(json, "session", -1), channel = json_num(json, "channel", -1);
		char text[64];
		if (session >= 0)
			snprintf(text, sizeof(text), "Waved at %ld", session);
		else if (channel >= 0)
			snprintf(text, sizeof(text), "Hi channel %ld", channel);
		else
			snprintf(text, sizeof(text), "Waved");
		snprintf(patch, sizeof(patch),
				 "{\"v\":\"sui/1\",\"ops\":[{\"op\":\"update\",\"id\":\"chip\",\"props\":{\"text\":\"%s\"}}]}",
				 text);
		patch_tree("status", patch);
	}
}

static void SWIMBLE_CALL on_host_event(void *user_data, const SwimbleEvent *ev) {
	(void) user_data;
	switch (ev->kind) {
		case SWIMBLE_EV_UI:
			on_ui(ev);
			break;
		case SWIMBLE_EV_BINDING_CHANGED:
			logf_(SWIMBLE_LOG_INFO, "bound to %d (was %lld)", ev->connection, (long long) ev->value);
			if (ev->connection >= 0)
				publish_window_slots(ev->connection);
			else if (shown_conn >= 0) {
				clear_window_slots(shown_conn);
				shown_conn = -1;
			}
			break;
		case SWIMBLE_EV_CONNECTION_STATE:
			if (ev->value == SWIMBLE_CONN_SYNCHRONIZED && enabled)
				publish_window_slots(ev->connection);
			logf_(SWIMBLE_LOG_INFO, "connection %d %s", ev->connection, ev->json.ptr);
			break;
		default:
			logf_(SWIMBLE_LOG_DEBUG, "event %u conn %d id %llu value %lld %s", ev->kind, ev->connection,
				  (unsigned long long) ev->id, (long long) ev->value, ev->json.ptr);
			break;
	}
}

static void SWIMBLE_CALL on_detach(void *user_data) {
	(void) user_data;
	// The host withdraws every tree itself; just forget the tables.
	H = NULL;
	ui = NULL;
	overlay = NULL;
	connections = NULL;
	shown_conn = -1;
}

// --------------------------------------------------------------- Swimble exports

uint32_t swimble_plugin_abi_version(void) {
	return SWIMBLE_EXT_ABI_VERSION;
}

swimble_status_t swimble_plugin_attach(const SwimbleHostV1 *host, SwimblePluginV1 *out) {
	if (!host || !out)
		return SWIMBLE_INVALID_ARG;
	if (SWIMBLE_ABI_MAJOR_OF(host->abi) != SWIMBLE_EXT_ABI_MAJOR || !SWIMBLE_HAS(host, log))
		return SWIMBLE_UNSUPPORTED;
	SwimblePluginV1 mine;
	memset(&mine, 0, sizeof(mine));
	size_t size = out->struct_size < sizeof(mine) ? out->struct_size : sizeof(mine);
	mine.struct_size = (uint32_t) size;
	mine.abi = SWIMBLE_EXT_ABI_VERSION;
	mine.requested_caps = SWIMBLE_CAP_UI | SWIMBLE_CAP_OVERLAY;
	mine.on_host_event = on_host_event;
	mine.on_detach = on_detach;
	memcpy(out, &mine, size); // never write past what the host can accept

	H = host;
	ui = (const SwimbleUiV1 *) service(SWIMBLE_SERVICE_UI);
	overlay = (const SwimbleOverlayV1 *) service(SWIMBLE_SERVICE_OVERLAY);
	connections = (const SwimbleConnectionsV1 *) service(SWIMBLE_SERVICE_CONNECTIONS);
	return SWIMBLE_OK;
}

// --------------------------------------------------------------- Mumble exports

mumble_error_t mumble_init(mumble_plugin_id_t id) {
	plugin_id = id;
	clicks = 0;
	if (!H) {
		// Plain Mumble plugin: no extension services.
		if (have_api)
			mumble.log(id, "Hello Swimble: running as a plain Mumble plugin");
		return MUMBLE_STATUS_OK;
	}
	logf_(SWIMBLE_LOG_INFO, "attached to Swimble %u.%u.%u as plugin %u", H->host_version >> 16,
		  (H->host_version >> 8) & 0xFF, H->host_version & 0xFF, id);
	publish_global_slots();
	mumble_connection_t bound = -1;
	if (connections && connections->get_bound(H, &bound) == SWIMBLE_OK)
		publish_window_slots(bound);
	return MUMBLE_STATUS_OK;
}

void mumble_shutdown(void) {
	logf_(SWIMBLE_LOG_INFO, "shutdown after %u clicks", clicks);
	shown_conn = -1;
}

struct MumbleStringWrapper mumble_getName(void) {
	static const char name[] = "Hello Swimble";
	struct MumbleStringWrapper w = { name, sizeof(name) - 1, false };
	return w;
}

struct MumbleStringWrapper mumble_getAuthor(void) {
	static const char author[] = "The Swimble Authors";
	struct MumbleStringWrapper w = { author, sizeof(author) - 1, false };
	return w;
}

struct MumbleStringWrapper mumble_getDescription(void) {
	static const char text[] = "Contributes to every Swimble UI slot (C sample).";
	struct MumbleStringWrapper w = { text, sizeof(text) - 1, false };
	return w;
}

mumble_version_t mumble_getVersion(void) {
	mumble_version_t v = { 1, 0, 0 };
	return v;
}

mumble_version_t mumble_getAPIVersion(void) {
	return MUMBLE_PLUGIN_API_VERSION;
}

void mumble_registerAPIFunctions(void *apiStruct) {
	// Only valid during this call: copy it.
	mumble = *(struct MumbleAPI_v_1_2_x *) apiStruct;
	have_api = 1;
}

void mumble_releaseResource(const void *pointer) {
	(void) pointer; // every string above is static
}

void mumble_onServerSynchronized(mumble_connection_t connection) {
	if (!H && have_api)
		mumble.log(plugin_id, "Hello Swimble: server synchronized");
	(void) connection;
}
