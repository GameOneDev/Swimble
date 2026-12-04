# Sample plugins

Three Swimble extension plugins. Each is an ordinary Mumble plugin (API 1.2)
that also loads in stock Mumble 1.5+, where it runs without the Swimble
extras.

| Sample | Language | Shows |
|---|---|---|
| `hello-swimble/` | C (one file) | A `sui/1` tree in **every** UI slot (settings, window, HUD, inspector, stage, toolbar, user/channel/app menus, channel/user decorations, menu bar, status, overlay), UI events, patches, following the binding. |
| `chat-tools/` | Rust (`swimble-plugin`) | `/roll`, `/shrug`, `/tableflip`, `/lenny`, `/remind` with autocompletion, an outgoing filter expanding `:shrug:`, message cards, one-shot and repeating timers, a settings schema. |
| `soundboard/` | Rust (`swimble-plugin`) | Procedurally generated clips played through a transmitted audio source, named shortcuts, HUD buttons, settings. |

## Build a `.mumble_plugin`

```sh
scripts/package_plugin_example.sh chat-tools          # → build/plugins/chat-tools.mumble_plugin
scripts/package_plugin_example.sh all --out /tmp/out  # every sample
SWIMBLE_ARCHS="arm64 x86_64" scripts/package_plugin_example.sh soundboard  # universal macOS dylib
```

The bundle holds `manifest.xml` (Mumble's `<bundle version="1.0.0">` /
`<assets>` rules plus Swimble's optional `<swimble abi="1">` block with the
requested permissions and services) and the library (`lib<name>.dylib` on
macOS, `lib<name>.so` on Linux). Install it with Swimble's *Install Plugin…*
or Mumble's plugin installer.

The Rust samples are members of the SDK workspace (`rust-core/sdk`), so
`cargo build --manifest-path rust-core/sdk/Cargo.toml --workspace` builds
them too. `rust-core/tests/sdk_samples.rs` packages every sample, installs it
and runs it through the real plugin host.
