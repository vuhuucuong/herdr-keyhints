use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use toml::Value;

use crate::{herdr, Result};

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
    pub action: String,
}

impl Hint {
    fn new(group: &'static str, key: &str, label: &str, action: &str) -> Self {
        Self {
            group,
            key: normalize(key),
            label: label.into(),
            action: action.into(),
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
        "control" => "ctrl",
        "escape" => "esc",
        other => other,
    };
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
    let base = match event.code {
        KeyCode::Char(' ') => "space".into(),
        KeyCode::Char(c) => {
            if c.is_ascii_uppercase()
                || (c.is_ascii_alphabetic() && event.modifiers.contains(KeyModifiers::SHIFT))
            {
                modifiers.push("shift");
            }
            c.to_ascii_lowercase().to_string()
        }
        KeyCode::BackTab => "shift+tab".into(),
        KeyCode::F(n) => format!("f{n}"),
        code => format!("{code:?}").to_lowercase(),
    };
    modifiers.push(&base);
    modifiers.join("+")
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
        let prefix = keys
            .get("prefix")
            .and_then(|v| bindings(v).first().copied())
            .unwrap_or("ctrl+b");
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
        // Explicit assignments take precedence over displaced defaults.
        entries.sort_by_key(|(action, _)| !keys.contains_key(action));
        let mut seen = HashSet::new();
        for command in keys
            .get("command")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(key) = command
                .get("key")
                .and_then(Value::as_str)
                .and_then(|s| s.strip_prefix("prefix+"))
            else {
                continue;
            };
            let cmd = command.get("command").and_then(Value::as_str).unwrap_or("");
            if cmd == "herdr-keyhints.open" {
                continue;
            }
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
            seen.insert(normalize(key));
            hints.push(Hint::new("Custom", key, description, "custom"));
        }
        for (name, default) in entries {
            for key in bindings(keys.get(&name).unwrap_or(&default)) {
                if key.is_empty() {
                    continue;
                }
                if let Some(direction) = name.strip_prefix("navigate_") {
                    navigation.push(Hint::new(
                        "Navigate",
                        key,
                        &direction.replace('_', " "),
                        direction,
                    ));
                }
                let Some(rhs) = key.strip_prefix("prefix+") else {
                    continue;
                };
                if !seen.insert(normalize(rhs)) {
                    continue;
                }
                hints.push(Hint::new(group_for(&name), rhs, &label(&name), &name));
            }
        }
        for (key, direction) in [("h", "left"), ("j", "down"), ("k", "up"), ("l", "right")] {
            resize.push(Hint::new(
                "Resize",
                key,
                direction,
                &format!("resize_pane_{direction}"),
            ));
        }
        navigation.push(Hint::new("Navigate", "1..9", "switch tab", "switch_tab"));
        hints.sort_by_key(|hint| match hint.group {
            "Panes" => 0,
            "Tabs" => 1,
            "Spaces" => 2,
            "Custom" => 3,
            _ => 4,
        });
        Ok(Self {
            prefix: prefix.into(),
            hints,
            navigation,
            resize,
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
        assert_eq!(guide.prefix, "ctrl+a");
        assert_eq!(guide.hints.len(), 2);
        assert_eq!(guide.hints[0].action, "zoom");
        assert_eq!(guide.hints[1].key, ",");
    }
}
