use crate::{
    dispatch::{self, call, current_id},
    herdr, Mode, Result,
};
use serde_json::{json, Value};

fn list(resource: &str, collection: &str) -> Result<Vec<Value>> {
    let mut response: Value = serde_json::from_str(&herdr(&[resource, "list"])?)?;
    let items = response["result"][collection].take();
    if let Value::Array(values) = items {
        Ok(values)
    } else {
        Err(format!("Missing {collection} in Herdr response").into())
    }
}

fn target(mut items: Vec<Value>, resource: &str, direction: &str, key: &str) -> Result<String> {
    if resource == "tab" {
        // Herdr returns tabs across all workspaces, with repeated tab numbers.
        let workspace = items
            .iter()
            .find(|item| item["focused"] == true)
            .and_then(|item| item["workspace_id"].as_str())
            .ok_or("No active workspace")?
            .to_owned();
        items.retain(|item| item["workspace_id"] == workspace);
    }
    let current = items
        .iter()
        .position(|item| item["focused"] == true)
        .ok_or("No focused item")?;
    let index = match direction {
        "previous" | "up" => (current + items.len() - 1) % items.len(),
        "next" | "down" => (current + 1) % items.len(),
        _ => {
            let number = key
                .chars()
                .last()
                .and_then(|c| c.to_digit(10))
                .ok_or("Invalid shortcut")?;
            items
                .iter()
                .position(|item| item["number"] == number)
                .ok_or("No such tab or workspace")?
        }
    };
    let id = items[index][format!("{resource}_id")]
        .as_str()
        .ok_or("Missing target id")?;
    Ok(id.to_owned())
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Detach,
    Mode(Mode),
    Pane(&'static str, &'static str),
    Focus(&'static str, &'static str, &'static str),
    Command(&'static [&'static str]),
    Cycle(&'static str),
    PaneRequest(&'static str),
    Close(&'static str),
    Rename(&'static str),
    Shell(String),
    Plugin(String),
}

impl Action {
    pub fn builtin(action: &str) -> Option<Self> {
        for (prefix, op) in [
            ("resize_pane_", "resize"),
            ("focus_pane_", "focus"),
            ("pane_", "focus"),
        ] {
            for direction in ["left", "right", "up", "down"] {
                if action.strip_prefix(prefix) == Some(direction) {
                    return Some(Self::Pane(op, direction));
                }
            }
        }
        for resource in ["pane", "tab", "workspace"] {
            if action.strip_prefix("close_") == Some(resource) {
                return Some(Self::Close(resource));
            }
            if action.strip_prefix("rename_") == Some(resource) {
                return Some(Self::Rename(resource));
            }
        }
        Some(match action {
            "detach" => Self::Detach,
            "cycle_pane_previous" => Self::Cycle("previous"),
            "cycle_pane_next" => Self::Cycle("next"),
            "edit_scrollback" => Self::PaneRequest("pane.edit_scrollback"),
            "clear_pane" => Self::PaneRequest("pane.clear"),
            "split_vertical" => Self::Pane("split", "right"),
            "split_horizontal" => Self::Pane("split", "down"),
            "zoom" => Self::Command(&["pane", "zoom", "--toggle"]),
            "new_tab" => Self::Command(&["tab", "create", "--focus"]),
            "previous_tab" => Self::Focus("tab", "tabs", "previous"),
            "next_tab" => Self::Focus("tab", "tabs", "next"),
            "switch_tab" => Self::Focus("tab", "tabs", "number"),
            "switch_workspace" => Self::Focus("workspace", "workspaces", "number"),
            "workspace_up" | "previous_workspace" => {
                Self::Focus("workspace", "workspaces", "previous")
            }
            "workspace_down" | "next_workspace" => Self::Focus("workspace", "workspaces", "next"),
            "new_workspace" => Self::Command(&["workspace", "create", "--focus"]),
            "resize_mode" => Self::Mode(Mode::Resize),
            "workspace_picker" => Self::Mode(Mode::Navigate),
            "reload_config" => Self::Command(&["server", "reload-config"]),
            _ => return None,
        })
    }

    pub fn closes_on_success(&self, mode: Mode) -> bool {
        mode == Mode::Prefix
            || (mode == Mode::Navigate && matches!(self, Self::Focus("tab", _, "number")))
    }

    pub fn run(&self, key: &str) -> Result<()> {
        match self {
            Self::Shell(script) => dispatch::shell(script)?,
            Self::Plugin(action) => dispatch::plugin(action)?,
            Self::PaneRequest(method) => {
                call(method, json!({"pane_id":current_id("pane")?}))?;
            }
            Self::Cycle(direction) => {
                let mut response = call("pane.layout", json!({}))?;
                let Value::Array(panes) = response["layout"]["panes"].take() else {
                    return Err("Missing tab panes".into());
                };
                let pane_id = target(panes, "pane", direction, key)?;
                call("pane.focus", json!({"pane_id":pane_id}))?;
            }
            Self::Pane("split", direction) => {
                herdr(&["pane", "split", "--direction", direction, "--focus"])?;
            }
            Self::Pane(op, direction) => {
                herdr(&["pane", op, "--direction", direction])?;
            }
            Self::Command(args) => {
                herdr(args)?;
            }
            Self::Focus(resource, collection, direction) => {
                let id = target(list(resource, collection)?, resource, direction, key)?;
                herdr(&[resource, "focus", &id])?;
            }
            Self::Detach | Self::Close(_) | Self::Rename(_) | Self::Mode(_) => {
                unreachable!("handled by guide")
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selecting_a_tab_finishes_navigation_but_movement_repeats() {
        let tab = Action::builtin("switch_tab").unwrap();
        assert!(tab.closes_on_success(Mode::Navigate));
        assert!(tab.closes_on_success(Mode::Prefix));
        for name in ["pane_left", "workspace_up", "workspace_down"] {
            assert!(!Action::builtin(name)
                .unwrap()
                .closes_on_success(Mode::Navigate));
        }
        assert!(!Action::Pane("resize", "left").closes_on_success(Mode::Resize));
    }

    #[test]
    fn tab_navigation_stays_in_workspace() {
        let tabs = vec![
            json!({"workspace_id":"a","tab_id":"a1","number":1}),
            json!({"workspace_id":"b","tab_id":"b1","number":1,"focused":true}),
            json!({"workspace_id":"b","tab_id":"b2","number":2}),
        ];
        assert_eq!(target(tabs.clone(), "tab", "number", "1").unwrap(), "b1");
        assert_eq!(target(tabs, "tab", "previous", "p").unwrap(), "b2");
    }
}
