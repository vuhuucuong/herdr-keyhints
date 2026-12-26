# Herdr Keyhints

**See your [Herdr](https://herdr.dev) shortcuts and run them from the same popup.** Open Keyhints, find the action you want, then press the key beside it. No need to close the guide or repeat the prefix.

![Keyhints popup showing pane, tab, workspace, and custom shortcuts with their keys highlighted in teal](docs/images/keyhints.png)

Keyhints reads your Herdr bindings each time it opens. The screenshot shows a custom setup with directional splits and shortcuts for other plugins.

## Quick start

Requires Herdr 0.9.5 or later and Rust with Cargo on Linux, WSL, or macOS. Herdr builds the plugin during installation. On macOS, install the Xcode Command Line Tools for the C compiler and system headers.

Run these commands inside Herdr to install and try Keyhints before changing any bindings.

```sh
herdr plugin install vuhuucuong/herdr-keyhints
herdr plugin action invoke herdr-keyhints.open
```

Try pressing `w` to see navigation shortcuts, then `Esc` to go back. Press `Esc` again to close the guide.

## Bind a shortcut

Choose one setup in `~/.config/herdr/config.toml`.

### Open Keyhints with Ctrl+B

With this setup, **Ctrl+B → z** opens the guide and toggles pane zoom. **Ctrl+A** remains available for native Herdr commands.

Herdr reserves its native prefix. In the existing `[keys]` section, set the prefix to Ctrl+A.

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

### Keep Ctrl+B as the native prefix

Leave your prefix unchanged. Add the same command block above with `key = "prefix+space"`. Press **Ctrl+B → Space** to open Keyhints.

### Apply the change

```sh
herdr config check && herdr server reload-config
```

## Using the guide

The table shows default keys **after opening Keyhints**. Uppercase letters in the popup mean Shift. Use ←/→ or Page Up/Page Down to browse. Shortcuts work from any page.

| Key | Action |
| --- | --- |
| `h` `j` `k` `l` | Focus the pane to the left, below, above, or right |
| `v` / `-` | Split right or down |
| `z` | Toggle pane zoom |
| `q` | Detach from Herdr and leave panes running |
| `c` / `1`–`9` | Create a tab or switch to a numbered tab |
| `p` / `n` | Switch to the previous or next tab |
| `r` | Resize repeatedly with `h` `j` `k` `l` |
| `w` | Navigate workspaces with ↑/↓, focus panes with the direction keys, or select a tab with `1`–`9` |
| `Shift+P` / `Shift+T` / `Shift+W` | Rename the focused pane, tab, or workspace |
| `x` / `Shift+X` / `Shift+D` | Close the focused pane, tab, or workspace after confirmation |

In **Resize** and **Navigate**, press Enter to finish or Esc to return to the guide. Selecting a tab closes the popup so you can open it again in the destination tab. If the tab doesn't exist, try another number.

For **rename** and **close**, press Enter to save or confirm, or Esc to cancel.

Press `q` to detach from any page, including **Resize** and **Navigate**. This shortcut follows Herdr’s default `prefix+q` binding. If you remap detach, use the new key from the main guide. A custom Navigate binding for `q` takes priority there.

**Detach** works with a single local interactive client in the current session, including named sessions. Keyhints sends that client `SIGINT` so Herdr can detach cleanly and leave your panes running.

- On macOS, Keyhints uses native socket information and a process audit token.
- On Linux and WSL, it uses `ss` (iproute2), `/proc`, and Linux pidfds.

If several clients share the session, or Keyhints cannot verify the client or signal it safely, the guide shows the native shortcut. For the Ctrl+B setup above, press Esc, then Ctrl+A → q.

## Which shortcuts appear?

Keyhints combines `herdr --default-config` with your local configuration, respecting `HERDR_CONFIG_PATH` and `XDG_CONFIG_HOME`. It shows supported `prefix+` bindings, including two kinds of custom commands.

- **`shell`** runs in the background with the focused pane’s working directory and `HERDR_ACTIVE_*` variables.
- **`plugin_action`** closes Keyhints before launching the other plugin, so it can open its own popup. For example, binding Herdr Bar to `prefix+f` lets you press `f` in the guide.

Use the native prefix for settings, sidebar toggling, and custom `pane` or `popup` commands. Direct bindings such as Alt+P work outside the guide. Keyhints doesn't read remote client overrides or legacy indexed tables.

## Build from source

For a local installation, run these commands from the repository root.

```sh
cargo build --release --locked
herdr plugin link "$PWD" --enabled
herdr plugin action invoke herdr-keyhints.open
```

Rebuild after changing the source. Unlink a local installation before installing from GitHub.

To test detach after a release build, run `python3 tests/detach.py` with Python 3.11 or later. It opens temporary default and named sessions, checks that the same shell survives reattachment, and tests the fallback with two attached clients.

## Remove

Delete the Keyhints command block, restore your previous prefix if you changed it, and reload the configuration. Then run the command for your installation.

- GitHub · `herdr plugin uninstall herdr-keyhints`
- Local checkout · `herdr plugin unlink herdr-keyhints`
