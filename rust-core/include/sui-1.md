# `sui/1` — Swimble declarative UI

Extension plugins describe UI as JSON; Swimble renders it with native SwiftUI
(Liquid Glass) controls. Plugins never ship views or touch AppKit.

## Documents

```json
{ "v": "sui/1", "root": { "type": "vstack", "children": [ ... ] } }
```

Send with `ui->set_tree(host, slot, json)`. Update parts with
`ui->patch_tree(host, slot, patch)` (see [Patches](#patches)). The host
validates every document and forwards complete trees to the UI.

### Limits

| Limit | Value | Error |
|---|---|---|
| JSON size (document or patch) | 256 KiB | `SWIMBLE_TOO_LARGE` |
| Nesting depth (root = 1) | 32 | `SWIMBLE_TOO_LARGE` |
| Nodes per document | 4096 | `SWIMBLE_TOO_LARGE` |
| Any single string | 64 KiB | `SWIMBLE_TOO_LARGE` |
| Ops per patch | 256 | `SWIMBLE_TOO_LARGE` |

### Forward compatibility

* Unknown node `type`s render as nothing (they are kept in the tree).
* Unknown fields are ignored.
* Required fields of known types are enforced (`SWIMBLE_INVALID_ARG`).

## Slots

| Slot | Where | Notes |
|---|---|---|
| `settings` | Settings › Plugins › ‹plugin› | Below the native settings-schema form. |
| `window:<id>` | A plugin window | `id` is `[A-Za-z0-9_.-]{1,64}`; open with `ui->open_window`. |
| `hud:<conn>` | Floating voice HUD of a server window | |
| `inspector:<conn>` | Side panel of a server window | |
| `stage:<conn>` | Area above the chat | Video tiles go here. |
| `toolbar:<conn>` | Toolbar of a server window | Buttons/menus only. |
| `user_menu` | User context menu | Events carry `context.conn`, `context.session`. |
| `channel_menu` | Channel context menu | Events carry `context.conn`, `context.channel`. |
| `app_menu` | The Plugins menu | |
| `menubar` | MenuBarExtra | |
| `channel_decoration` / `user_decoration` | Badges/icons in the channel tree | Root children carry `"for": <channel id / session>` and `"conn"`. |
| `status` | Window status chips | |
| `overlay` | Floating speaker overlay | Usually via `swimble.overlay`. |

Menu-like slots (`user_menu`, `channel_menu`, `app_menu`, `menubar`) render
`button`, `toggle`, `menu`, `divider` and `label`; other nodes are ignored
there. `<conn>` is a `mumble_connection_t` visible to the plugin.

## Nodes

Every node is an object with `"type"`. `"id"` (string, ≤ 128 bytes, unique in
the document) is optional except for interactive nodes, where it is required
and is what events report.

### Layout

| Type | Fields |
|---|---|
| `vstack`, `hstack` | `children`, `spacing?` |
| `zstack`, `scroll`, `form`, `list` | `children` |
| `section` | `title?`, `footer?`, `children` |
| `menu` | `label`, `symbol?`, `children` (submenu / pull-down) |
| `spacer` | `min?` |
| `divider` | — |

### Content

| Type | Fields |
|---|---|
| `label` | `text`, `style?` (`body`, `headline`, `caption`, `title`, `monospaced`), `symbol?`, `color?` |
| `markdown` | `text` (CommonMark subset: emphasis, code, links) |
| `image` | `symbol` (SF Symbol name), `color?`, `size?` |
| `badge` | `text`, `color?`, `symbol?` |
| `progress` | `value?` (absent = indeterminate), `total?` (default 1), `label?` |
| `link` | `label`, `url` (`http`, `https`, `mailto` only) |
| `video` | `surface_id` (from `video->create_surface`), `aspect?`, `fit?` (`fit`/`fill`) |

### Controls (require `id`)

| Type | Fields | Event `action` / `value` |
|---|---|---|
| `button` | `label`, `symbol?`, `role?` (`destructive`, `cancel`), `style?` (`borderedProminent`, `bordered`, `plain`, `glass`), `disabled?` | `click` / — |
| `toggle` | `label`, `value`, `disabled?` | `change` / bool |
| `picker` | `label?`, `options: [{value, label}]`, `value?`, `style?` (`menu`, `segmented`, `radio`), `disabled?` | `change` / option value |
| `slider` | `label?`, `min`, `max`, `step?`, `value`, `disabled?` | `change` / number (sent on release) |
| `stepper` | `label`, `min`, `max`, `step?`, `value`, `disabled?` | `change` / number |
| `text_field` | `label?`, `placeholder?`, `value?`, `disabled?` | `submit` / string (on Return) |
| `secure_field` | `label?`, `placeholder?`, `disabled?` | `submit` / string |

Controls are not two-way bound: the host shows the user's change immediately
and the plugin confirms (or reverts) it by updating the tree.

## Events

Interaction arrives as `SWIMBLE_EV_UI` on plugin-main. `SwimbleEvent.json`:

```json
{
  "slot": "user_menu",
  "node": "kick",
  "action": "click",
  "value": null,
  "context": { "conn": 0, "session": 17 }
}
```

`SwimbleEvent.connection` is the context connection, or -1.

## Patches

```json
{ "v": "sui/1", "ops": [
  { "op": "update",  "id": "status", "props": { "text": "Live" } },
  { "op": "replace", "id": "tiles",  "node": { "type": "hstack", "id": "tiles", "children": [] } },
  { "op": "insert",  "parent": "tiles", "index": 0, "node": { "type": "video", "id": "t1", "surface_id": 3 } },
  { "op": "remove",  "id": "spinner" }
]}
```

* `update` merges `props` into the node (`type` and `children` cannot be changed).
* `replace` swaps the node and its subtree.
* `insert` adds to `parent.children` at `index` (default: end).
* `remove` deletes a node (not the root).

Ops apply in order; the result is validated again. If any op fails, the
whole patch is rejected and the tree is unchanged.

## Example: settings page plus HUD button

```json
{ "v": "sui/1", "root": { "type": "form", "children": [
  { "type": "section", "title": "Playback", "children": [
    { "type": "toggle", "id": "autoplay", "label": "Play clips automatically", "value": true },
    { "type": "slider", "id": "gain", "label": "Volume", "min": 0, "max": 1, "step": 0.05, "value": 0.8 },
    { "type": "picker", "id": "quality", "label": "Quality", "style": "segmented",
      "options": [ { "value": "low", "label": "Low" }, { "value": "high", "label": "High" } ], "value": "high" }
  ]},
  { "type": "section", "title": "About", "children": [
    { "type": "markdown", "text": "Made by **Example**. [Website](https://example.org)" }
  ]}
]}}
```

```json
{ "v": "sui/1", "root": { "type": "hstack", "children": [
  { "type": "button", "id": "share", "label": "Share Screen", "symbol": "rectangle.on.rectangle", "style": "glass" },
  { "type": "badge", "id": "viewers", "text": "3", "symbol": "eye" }
]}}
```
