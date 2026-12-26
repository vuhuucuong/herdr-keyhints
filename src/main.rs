mod actions;
mod detach;
mod dispatch;
mod keybindings;
mod prompt;
mod renderer;

use actions::Action;
use crossterm::event::{self, Event, KeyEventKind};
use dispatch::Handoff;
use keybindings::{key_name, Guide, Hint, Mode};
use prompt::{Prompt, Response};
use std::process::Command;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn herdr(args: &[&str]) -> Result<String> {
    let binary = std::env::var_os("HERDR_BIN_PATH").unwrap_or_else(|| "herdr".into());
    let output = Command::new(binary).args(args).output()?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&error) {
            if let Some(message) = value["error"]["message"].as_str() {
                return Err(message.into());
            }
        }
        return Err(error.trim().to_string().into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn matches_key(binding: &str, key: &str) -> bool {
    if let Some(prefix) = binding.strip_suffix("1..9") {
        return key
            .strip_prefix(prefix)
            .is_some_and(|s| matches!(s.as_bytes(), [b'1'..=b'9']));
    }
    binding == key
}

fn run(terminal: &mut ratatui::DefaultTerminal, guide: &Guide) -> Result<()> {
    let mut mode = if std::env::var("KEYHINTS_NAVIGATE").as_deref() == Ok("1") {
        Mode::Navigate
    } else {
        Mode::Prefix
    };
    let mut page = 0;
    let mut message = String::new();
    let mut prompt: Option<Prompt> = None;
    loop {
        terminal.draw(|f| renderer::draw(f, guide, mode, &mut page, &message, prompt.is_some()))?;
        let Event::Key(event) = event::read()? else {
            continue;
        };
        if event.kind != KeyEventKind::Press {
            continue;
        }
        let key = key_name(event);
        message.clear();
        if key == "ctrl+c" {
            break;
        }
        if let Some(active) = &mut prompt {
            match active.input(event) {
                Response::Cancel => prompt = None,
                Response::Editing => message = active.message(),
                Response::Submit => match active.submit() {
                    Ok(()) => break,
                    Err(err) => {
                        prompt = None;
                        message = err.to_string();
                    }
                },
            }
            continue;
        }
        match key.as_str() {
            "esc" if mode == Mode::Prefix => break,
            "esc" => {
                mode = Mode::Prefix;
                page = 0;
                continue;
            }
            "enter" if mode != Mode::Prefix => break,
            _ => {}
        }
        let Some(hint) = guide
            .rows(mode)
            .iter()
            .find(|hint| matches_key(&hint.key, &key))
        else {
            match key.as_str() {
                "right" | "pagedown" => page += 1,
                "left" | "pageup" => page = page.saturating_sub(1),
                _ => message = format!("{key} is unassigned here"),
            }
            continue;
        };
        match &hint.action {
            Action::Detach => {
                if dispatch::in_guide() && detach::try_detach() {
                    break;
                }
                message = format!("Esc, then {} → {key} to detach", guide.prefix);
            }
            Action::Mode(next) => {
                mode = *next;
                page = 0;
            }
            Action::Close(resource) | Action::Rename(resource) => {
                match Prompt::new(resource, matches!(hint.action, Action::Rename(_))) {
                    Ok(next) => {
                        message = next.message();
                        prompt = Some(next);
                    }
                    Err(err) => message = err.to_string(),
                }
            }
            action => match action.run(&key) {
                Ok(()) if action.closes_on_success(mode) => break,
                // Herdr keeps a popup attached to its original tab. Reopen it
                // on the new workspace so movement can continue there.
                Ok(())
                    if matches!(action, Action::Focus("workspace", _, _))
                        && dispatch::in_guide() =>
                {
                    dispatch::resume_navigation()?;
                    break;
                }
                Ok(()) => page = 0,
                Err(err) => message = err.to_string(),
            },
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--handoff") => {
            return dispatch::handoff(Handoff::Plugin(args.next().ok_or("Missing plugin action")?))
        }
        Some("--resume-navigation") => return dispatch::handoff(Handoff::Navigate),
        _ => {}
    }
    let guide = Guide::load()?;
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &guide);
    ratatui::restore();
    result
}
