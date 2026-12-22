# Herdr Keyhints

An interactive shortcut guide for Herdr 0.9.5 on Linux, WSL and macOS. Open it to see your prefix bindings, then press a key to run an action. The popup changes as you enter Resize or Navigate. Herdr owns the native bottom row, so the guide uses a centered popup.

## Build and link

Install Rust with Cargo and Herdr. From this checkout run

```sh
cargo build --release --locked
herdr plugin link "$PWD" --enabled
herdr plugin action invoke herdr-keyhints.open
```

Rebuild after changing the source. To install from a published GitHub repository instead, run `herdr plugin install OWNER/herdr-keyhints` with your GitHub username in place of `OWNER`. Herdr runs the release build in the manifest. Unlink a previous local installation first.

## Open on Ctrl+B

In `~/.config/herdr/config.toml`, change the existing prefix in the **[keys]** section to the following value. Ctrl+A becomes the native fallback for all existing `prefix+…` bindings.

```toml
prefix = "ctrl+a"
```

Add this block after the last setting in that section.

```toml
[[keys.command]]
key = "ctrl+b"
type = "plugin_action"
command = "herdr-keyhints.open"
description = "Show shortcuts"
```

To keep Ctrl+B as your native prefix, skip the prefix change and use `key = "prefix+space"` in the block. Open the guide with Ctrl+B then Space.

Validate and apply the change with `herdr config check` followed by `herdr server reload-config`. Herdr's native prefix is reserved, so it must differ from the direct shortcut for the guide.

## Using the guide

- Teal keys run in the popup. Uppercase letters mean Shift. Left and Right page through the guide. Shortcuts work across pages.
- Press `r` for repeated resizing with `h j k l`. Press `w` to navigate workspaces with ↑/↓, focus panes with the configured directions, or select tabs with 1–9. Enter finishes and Esc returns to the guide. Esc at the top level closes it.
- Dim entries marked `·` need the native prefix. Press one to see its exact sequence. This includes close and rename dialogs, custom shell commands, and other plugins. Direct bindings such as Alt+P work outside the popup.
- Each opening reads `herdr --default-config` and the local TOML file, honoring `HERDR_CONFIG_PATH` and `XDG_CONFIG_HOME`. The guide shows prefix actions, including custom command descriptions. It uses the Herdr CLI for pane focus, splits, resizing, zoom, tab and workspace navigation, creation, and configuration reload. Remote client overrides and legacy indexed tables are outside this version's scope.

## Remove

Remove the command block, restore your previous prefix, reload Herdr, then run `herdr plugin unlink herdr-keyhints` for a local checkout.
