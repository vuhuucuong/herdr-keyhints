use crate::{herdr, Hint, Mode, Result};
use serde_json::Value;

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

pub enum Action<'a> {
    Mode(Mode),
    Pane(&'a str, &'a str),
    Focus(&'a str, &'a str, &'a str),
    Command(&'static [&'static str]),
    Native,
}

impl<'a> Action<'a> {
    pub fn from_hint(hint: &'a Hint) -> Self {
        let action = hint.action.as_str();
        for (prefix, op) in [
            ("resize_pane_", "resize"),
            ("focus_pane_", "focus"),
            ("pane_", "focus"),
        ] {
            if let Some(direction) = action.strip_prefix(prefix) {
                return Self::Pane(op, direction);
            }
        }
        match action {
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
            _ => Self::Native,
        }
    }

    pub fn run(self, mode: Mode, key: &str) -> Result<Option<Mode>> {
        match self {
            Self::Mode(next) => return Ok(Some(next)),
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
            Self::Native => return Err("Use the native prefix for this action".into()),
        }
        Ok((mode != Mode::Prefix).then_some(mode))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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
