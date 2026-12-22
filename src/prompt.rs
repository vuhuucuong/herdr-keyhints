use crate::{dispatch, Result};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{json, Value};

pub struct Prompt {
    resource: &'static str,
    id: String,
    label: Option<String>,
}

pub enum Response {
    Cancel,
    Editing,
    Submit,
}

impl Prompt {
    pub fn new(resource: &'static str, rename: bool) -> Result<Self> {
        Ok(Self {
            resource,
            id: dispatch::current_id(resource)?,
            label: rename.then(String::new),
        })
    }

    pub fn message(&self) -> String {
        match &self.label {
            None => format!(
                "Close {} {}?  Enter confirm   Esc cancel",
                self.resource, self.id
            ),
            Some(label) => format!(
                "Rename {} {}  › {label}▏  Enter save   Esc cancel",
                self.resource, self.id
            ),
        }
    }

    pub fn input(&mut self, event: KeyEvent) -> Response {
        match event.code {
            KeyCode::Esc => return Response::Cancel,
            KeyCode::Enter if !self.label.as_ref().is_some_and(|s| s.trim().is_empty()) => {
                return Response::Submit
            }
            _ => {}
        }
        if let Some(label) = &mut self.label {
            match event.code {
                KeyCode::Backspace => {
                    label.pop();
                }
                KeyCode::Char(c)
                    if !c.is_control() && (event.modifiers - KeyModifiers::SHIFT).is_empty() =>
                {
                    label.push(c)
                }
                _ => {}
            }
        }
        Response::Editing
    }

    fn request(&self) -> (String, Value) {
        let mut params = json!({format!("{}_id", self.resource):self.id});
        let op = if let Some(label) = &self.label {
            params["label"] = json!(label);
            "rename"
        } else {
            "close"
        };
        (format!("{}.{op}", self.resource), params)
    }

    pub fn submit(&self) -> Result<()> {
        let (method, params) = self.request();
        dispatch::call(&method, params)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn close_requires_enter_and_can_be_cancelled() {
        for resource in ["pane", "tab", "workspace"] {
            let mut prompt = Prompt {
                resource,
                id: "original".into(),
                label: None,
            };
            assert!(matches!(
                prompt.input(key(KeyCode::Char('x'))),
                Response::Editing
            ));
            assert!(matches!(prompt.input(key(KeyCode::Esc)), Response::Cancel));
            assert!(matches!(
                prompt.input(key(KeyCode::Enter)),
                Response::Submit
            ));
            let (method, params) = prompt.request();
            assert_eq!(method, format!("{resource}.close"));
            assert_eq!(params[format!("{resource}_id")], "original");
            assert!(params.get("close_group").is_none());
        }
    }

    #[test]
    fn rename_edits_text_without_running_shortcuts() {
        let mut prompt = Prompt {
            resource: "tab",
            id: "t2".into(),
            label: Some(String::new()),
        };
        assert!(matches!(
            prompt.input(key(KeyCode::Enter)),
            Response::Editing
        ));
        for c in "Test x".chars() {
            assert!(matches!(
                prompt.input(key(KeyCode::Char(c))),
                Response::Editing
            ));
        }
        prompt.input(key(KeyCode::Backspace));
        prompt.input(key(KeyCode::Char('λ')));
        assert!(matches!(
            prompt.input(key(KeyCode::Enter)),
            Response::Submit
        ));
        assert_eq!(
            prompt.request(),
            ("tab.rename".into(), json!({"tab_id":"t2","label":"Test λ"}))
        );
        assert!(matches!(prompt.input(key(KeyCode::Esc)), Response::Cancel));
    }
}
