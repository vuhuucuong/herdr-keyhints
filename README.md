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

Press **Ctrl+B**, then the displayed key. For example, `Ctrl+B` then `z` toggles zoom, and `Ctrl+B` then `f` opens Herdr Bar if you bound it to `prefix+f`. One-shot actions close the guide. Uppercase letters mean Shift. Shortcuts work across pages. Use Left/Right or Page Up/Page Down to browse.

- Press `x`, `Shift+X`, or `Shift+D` to close the focused pane, tab, or workspace. Check the target and press Enter to confirm. Esc cancels.
- Press `Shift+P`, `Shift+T`, or `Shift+W` to rename a pane, tab, or workspace. Type a new name, use Backspace to edit, and press Enter to save or Esc to cancel.
- Press `w` then `1`–`9` to switch tabs. A successful selection closes the guide so you can press Ctrl+B again in the destination tab. If the tab doesn't exist, the guide stays open so you can try another number.
- In Navigate mode, use ↑/↓ to switch workspaces and the configured directions to focus panes. Press `r` from the main guide for repeated resizing with `h j k l`. In either mode, Enter finishes and Esc returns to the guide. Esc at the top level closes it.

The examples use default bindings unless you override them. Keyhints reads `herdr --default-config` and your local TOML on each opening, honoring `HERDR_CONFIG_PATH` and `XDG_CONFIG_HOME`. It uses the Herdr CLI and socket API.

Configured `prefix+` commands of type `shell` run in the background with the focused pane’s working directory and `HERDR_ACTIVE_*` variables. Commands of type `plugin_action` close Keyhints before launching the plugin so it can open its own popup. A failed handoff after closing is reported through a Herdr notification.

The guide lists only shortcuts it can run. Use the native prefix (Ctrl+A in the setup above) for other bindings, including settings, sidebar toggling, and custom `pane` and `popup` commands. Direct bindings such as Alt+P work outside the guide. Remote client overrides and legacy indexed tables are outside this version’s scope.

## Remove

Remove the command block, restore your previous prefix, reload Herdr, then run `herdr plugin unlink herdr-keyhints` for a local checkout.
