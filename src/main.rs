mod actions;
mod keybindings;
mod renderer;

use actions::Action;
use crossterm::event::{self, Event, KeyEventKind};
use keybindings::{key_name, Guide, Hint, Mode};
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
    let mut mode = Mode::Prefix;
    let mut page = 0;
    let mut message = String::new();
    loop {
        terminal.draw(|f| renderer::draw(f, guide, mode, &mut page, &message))?;
        let Event::Key(event) = event::read()? else {
            continue;
        };
        if event.kind != KeyEventKind::Press {
            continue;
        }
        let key = key_name(event);
        message.clear();
        match key.as_str() {
            "ctrl+c" => break,
            "esc" if mode == Mode::Prefix => break,
            "esc" => {
                mode = Mode::Prefix;
                page = 0;
                continue;
            }
            "enter" if mode != Mode::Prefix => break,
            "right" | "pagedown" => {
                page += 1;
                continue;
            }
            "left" | "pageup" => {
                page = page.saturating_sub(1);
                continue;
            }
            _ => {}
        }
        let Some(hint) = guide
            .rows(mode)
            .iter()
            .find(|hint| matches_key(&hint.key, &key))
        else {
            message = format!("{key} is unassigned here");
            continue;
        };
        let action = Action::from_hint(hint);
        if matches!(action, Action::Native) {
            message = format!("Esc, then {} → {}  {}", guide.prefix, key, hint.label);
            continue;
        }
        match action.run(mode, &key) {
            Ok(None) => break,
            Ok(Some(next)) => {
                mode = next;
                page = 0;
            }
            Err(err) => message = err.to_string(),
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let guide = Guide::load()?;
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &guide);
    ratatui::restore();
    result
}
