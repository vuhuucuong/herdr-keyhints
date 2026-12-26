use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use toml::Value;

use crate::{herdr, Action, Result};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    Prefix,
    Resize,
    Navigate,
}

#[derive(Debug)]
pub struct Hint {
    pub group: &'static str,
    pub key: String,
    pub label: String,
    pub action: Action,
}

impl Hint {
    fn new(group: &'static str, key: &str, label: &str, action: Action) -> Self {
        Self {
            group,
            key: normalize(key),
            label: label.into(),
            action,
        }
    }
}

pub struct Guide {
    pub prefix: String,
    pub hints: Vec<Hint>,
    pub navigation: Vec<Hint>,
    pub resize: Vec<Hint>,
}

fn normalize(key: &str) -> String {
    let mut parts: Vec<_> = key.split('+').collect();
    let base = match parts.pop().unwrap_or_default() {
        "comma" => ",",
        "minus" => "-",
        "plus" => "+",
        "ampersand" => "&",
        "backtick" => "`",
        "escape" => "esc",
        other => other,
    };
    for modifier in &mut parts {
        *modifier = match *modifier {
            "control" => "ctrl",
            "cmd" => "super",
            other => other,
        };
    }
    parts.sort_unstable();
    parts.push(base);
    parts.join("+")
}

pub fn key_name(event: KeyEvent) -> String {
    let mut modifiers = Vec::new();
    if event.modifiers.contains(KeyModifiers::ALT) {
        modifiers.push("alt");
    }
    if event.modifiers.contains(KeyModifiers::CONTROL) {
        modifiers.push("ctrl");
    }
    let shifted = matches!(event.code, KeyCode::BackTab)
        || matches!(event.code, KeyCode::Char(c) if c.is_ascii_uppercase())
        || (event.modifiers.contains(KeyModifiers::SHIFT)
            && !matches!(event.code, KeyCode::Char(c) if c.is_ascii_punctuation()));
    if shifted {
        modifiers.push("shift");
    }
    if event.modifiers.contains(KeyModifiers::SUPER) {
        modifiers.push("super");
    }
    let base = match event.code {
        KeyCode::Char(' ') => "space".into(),
        KeyCode::Char(c) => c.to_ascii_lowercase().to_string(),
        KeyCode::BackTab => "tab".into(),
        KeyCode::F(n) => format!("f{n}"),
        code => format!("{code:?}").to_lowercase(),
    };
    modifiers.push(&base);
    modifiers.join("+")
}

fn matches_key(binding: &str, key: &str) -> bool {
    if let Some(prefix) = binding.strip_suffix("1..9") {
        return key
            .strip_prefix(prefix)
            .is_some_and(|s| matches!(s.as_bytes(), [b'1'..=b'9']));
    }
    binding == key
}

fn bindings(value: &Value) -> Vec<&str> {
    if let Some(keys) = value.as_array() {
        keys.iter().filter_map(Value::as_str).collect()
    } else {
        value.as_str().into_iter().collect()
    }
}

fn group_for(action: &str) -> &'static str {
    if action.contains("pane")
        || action.starts_with("split")
        || matches!(action, "zoom" | "resize_mode" | "edit_scrollback")
    {
        "Panes"
    } else if action.contains("tab") && action != "toggle_sidebar" {
        "Tabs"
    } else if action.contains("workspace") || action.contains("worktree") {
        "Spaces"
    } else {
        "Herdr"
    }
}

fn label(action: &str) -> String {
    match action {
        "split_horizontal" => "split down".into(),
        "split_vertical" => "split right".into(),
        "workspace_picker" => "navigate".into(),
        "open_notification_target" => "notification".into(),
        "cycle_pane_next" => "next pane".into(),
        "cycle_pane_previous" => "previous pane".into(),
        "resize_mode" => "resize".into(),
        _ => action.replace('_', " "),
    }
}

fn config_path() -> Result<PathBuf> {
    if let Some(path) = env::var_os("HERDR_CONFIG_PATH") {
        return Ok(path.into());
    }
    let base = match env::var_os("XDG_CONFIG_HOME") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env::var("HOME")?).join(".config"),
    };
    Ok(base.join("herdr/config.toml"))
}

impl Guide {
    pub fn load() -> Result<Self> {
        let defaults = herdr(&["--default-config"])?;
        let config = match fs::read_to_string(config_path()?) {
            Ok(data) => data,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err.into()),
        };
        Self::parse(&defaults, &config)
    }

    fn parse(defaults: &str, config: &str) -> Result<Self> {
        let config = config.parse::<toml::Table>()?;
        let keys = config
            .get("keys")
            .and_then(Value::as_table)
            .cloned()
            .unwrap_or_default();
        let mut hints = Vec::new();
        let mut navigation = Vec::new();
        let mut resize = Vec::new();
        // Herdr prints the default [keys] entries as commented TOML.
        let mut in_keys = false;
        let mut entries = Vec::new();
        for line in defaults.lines() {
            let line = line.trim_start_matches("# ").trim();
            if line.starts_with('[') {
                in_keys = line == "[keys]";
            } else if in_keys && line.contains(" = \"") {
                let Ok(table) = line.parse::<toml::Table>() else {
                    continue;
                };
                entries.extend(table);
            }
        }
        if entries.is_empty() {
            return Err("cannot read Herdr's default keys".into());
        }
        let prefix = keys
            .get("prefix")
            .or_else(|| {
                entries
                    .iter()
                    .find(|(name, _)| name == "prefix")
                    .map(|(_, value)| value)
            })
            .and_then(Value::as_str)
            .unwrap_or("ctrl+b")
            .to_owned();
        // Explicit assignments take precedence over displaced defaults.
        entries.sort_by_key(|(action, _)| !keys.contains_key(action));
        let mut seen = HashSet::new();
        for command in keys
            .get("command")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(keys) = command.get("key") else {
                continue;
            };
            let cmd = command.get("command").and_then(Value::as_str).unwrap_or("");
            let kind = command.get("type").and_then(Value::as_str);
            let description = command
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    if cmd.contains("herdr pane swap") && cmd.contains("--direction left") {
                        "split left"
                    } else if cmd.contains("herdr pane swap") && cmd.contains("--direction up") {
                        "split up"
                    } else {
                        "custom command"
                    }
                });
            for key in bindings(keys)
                .into_iter()
                .filter_map(|s| s.strip_prefix("prefix+"))
            {
                if !seen.insert(normalize(key)) || cmd.trim().is_empty() {
                    continue;
                }
                let action = match kind {
                    Some("shell") => Action::Shell(cmd.into()),
                    Some("plugin_action") if cmd != "herdr-keyhints.open" => {
                        Action::Plugin(cmd.into())
                    }
                    _ => continue,
                };
                hints.push(Hint::new("Custom", key, description, action));
            }
        }
        for (name, default) in entries {
            for key in bindings(keys.get(&name).unwrap_or(&default)) {
                if key.is_empty() {
                    continue;
                }
                if let Some(direction) = name.strip_prefix("navigate_") {
                    if let Some(action) = Action::builtin(direction) {
                        navigation.push(Hint::new(
                            "Navigate",
                            key,
                            &direction.replace('_', " "),
                            action,
                        ));
                    }
                    continue;
                }
                let Some(rhs) = key.strip_prefix("prefix+") else {
                    continue;
                };
                if !seen.insert(normalize(rhs)) {
                    continue;
                }
                if let Some(action) = Action::builtin(&name) {
                    hints.push(Hint::new(group_for(&name), rhs, &label(&name), action));
                }
            }
        }
        for (key, direction) in [("h", "left"), ("j", "down"), ("k", "up"), ("l", "right")] {
            resize.push(Hint::new(
                "Resize",
                key,
                direction,
                Action::Pane("resize", direction),
            ));
        }
        navigation.push(Hint::new(
            "Navigate",
            "1..9",
            "switch tab",
            Action::Focus("tab", "tabs", "number"),
        ));
        hints.retain(|hint| !matches!(hint.key.as_str(), "esc" | "ctrl+c" | ""));
        hints.sort_by_key(|hint| match hint.group {
            "Panes" => 0,
            "Tabs" => 1,
            "Spaces" => 2,
            "Custom" => 3,
            _ => 4,
        });
        Ok(Self {
            prefix,
            hints,
            navigation,
            resize,
        })
    }

    pub fn action(&self, mode: Mode, key: &str) -> Option<&Action> {
        let lookup = |mode| {
            self.rows(mode)
                .iter()
                .find(|hint| matches_key(&hint.key, key))
                .map(|hint| &hint.action)
        };
        // Only inherit q when it means detach. Mode-specific bindings win.
        lookup(mode).or_else(|| {
            if mode != Mode::Prefix && key == "q" {
                lookup(Mode::Prefix).filter(|action| matches!(action, Action::Detach))
            } else {
                None
            }
        })
    }

    pub fn rows(&self, mode: Mode) -> &[Hint] {
        match mode {
            Mode::Prefix => &self.hints,
            Mode::Resize => &self.resize,
            Mode::Navigate => &self.navigation,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overrides_defaults_and_filters_direct_keys() {
        let guide = Guide::parse("[keys]\n# new_tab = \"prefix+c\"\n# zoom = \"prefix+z\"\n# close_tab = \"prefix+shift+x\"",r#"
[keys]
prefix = "ctrl+a"
zoom = ["prefix+c", "alt+z"]
close_tab = ""
[[keys.command]]
key = "alt+p"
command = "hidden"
[[keys.command]]
key = "prefix+comma"
type = "plugin_action"
description = "Settings"
command = "scope.settings"
"#).unwrap();
        assert_eq!(guide.hints.len(), 2);
        assert_eq!(guide.hints[0].action, Action::builtin("zoom").unwrap());
        assert_eq!(guide.hints[1].key, ",");
    }
    #[test]
    fn only_executable_bindings_are_listed() {
        let guide = Guide::parse(
            r#"[keys]
# settings = "prefix+s"
# split_vertical = "prefix+v"
# close_pane = "prefix+x"
# zoom = "prefix+z"
"#,
            r#"
[[keys.command]]
key = "prefix+v"
type = "shell"
command = "run split"
[[keys.command]]
key = "prefix+x"
type = "popup"
command = "other"
[[keys.command]]
key = "prefix+z"
type = "plugin_action"
command = "herdr-keyhints.open"
[[keys.command]]
key = "prefix+comma"
type = "plugin_action"
command = "scope.settings"
"#,
        )
        .unwrap();
        assert_eq!(guide.hints.len(), 2);
        assert_eq!(guide.hints[0].action, Action::Shell("run split".into()));
        assert_eq!(
            guide.hints[1].action,
            Action::Plugin("scope.settings".into())
        );
    }

    #[test]
    fn detach_respects_native_prefix_and_overrides() {
        let defaults = r#"[keys]
# prefix = "ctrl+b"
# detach = "prefix+q"
"#;
        let guide = Guide::parse(defaults, "").unwrap();
        assert_eq!(guide.prefix, "ctrl+b");
        assert_eq!(guide.hints[0].key, "q");
        assert_eq!(guide.hints[0].action, Action::Detach);
        let guide = Guide::parse(
            defaults,
            r#"[keys]
prefix = "ctrl+a"
detach = ["prefix+d", "alt+q"]"#,
        )
        .unwrap();
        assert_eq!(guide.prefix, "ctrl+a");
        assert_eq!(guide.hints.len(), 1);
        assert_eq!(guide.hints[0].key, "d");
        assert!(Guide::parse(defaults, "[keys]\ndetach = ''")
            .unwrap()
            .hints
            .is_empty());
        let guide = Guide::parse(
            defaults,
            r#"[[keys.command]]
key = "prefix+q"
type = "shell"
command = "true""#,
        )
        .unwrap();
        assert_eq!(guide.hints.len(), 1);
        assert_eq!(guide.hints[0].action, Action::Shell("true".into()));
    }

    #[test]
    fn detach_on_q_is_available_unless_overridden() {
        let defaults = r#"[keys]
# detach = "prefix+q"
# navigate_pane_left = "h""#;
        let guide = Guide::parse(defaults, "").unwrap();
        for mode in [Mode::Prefix, Mode::Navigate, Mode::Resize] {
            assert_eq!(guide.action(mode, "q"), Some(&Action::Detach));
            assert_eq!(guide.action(mode, "shift+q"), None);
        }
        let guide = Guide::parse(defaults, "[keys]\nnavigate_pane_left = 'q'").unwrap();
        assert_eq!(
            guide.action(Mode::Navigate, "q"),
            Some(&Action::Pane("focus", "left"))
        );
        let guide = Guide::parse(defaults, "[keys]\ndetach = 'prefix+d'").unwrap();
        assert_eq!(guide.action(Mode::Resize, "q"), None);
        assert_eq!(guide.action(Mode::Navigate, "q"), None);
    }

    #[test]
    fn modifiers_match_terminal_key_events() {
        for (code, mods, name) in [
            (KeyCode::Char('h'), KeyModifiers::CONTROL, "ctrl+h"),
            (KeyCode::Char('j'), KeyModifiers::CONTROL, "ctrl+j"),
            (KeyCode::Char('T'), KeyModifiers::SHIFT, "shift+t"),
            (KeyCode::BackTab, KeyModifiers::SHIFT, "shift+tab"),
            (
                KeyCode::Left,
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
                "shift+ctrl+left",
            ),
            (KeyCode::Char(','), KeyModifiers::NONE, "comma"),
        ] {
            assert_eq!(key_name(KeyEvent::new(code, mods)), normalize(name));
        }
    }
}
