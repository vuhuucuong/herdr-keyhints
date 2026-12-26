use crate::{Action, Guide, Mode};
use ratatui::{
    layout::Rect,
    style::{Color, Stylize},
    text::Line,
    widgets::Paragraph,
    Frame,
};

const BLUE: Color = Color::Rgb(137, 180, 250);
const TEXT: Color = Color::Rgb(205, 214, 244);
const TEAL: Color = Color::Rgb(148, 226, 213);
const MUTED: Color = Color::Rgb(166, 173, 200);
const BASE: Color = Color::Rgb(30, 30, 46);

pub fn draw(
    frame: &mut Frame,
    guide: &Guide,
    mode: Mode,
    page: &mut usize,
    message: &str,
    prompting: bool,
) {
    let area = frame.area();
    frame.render_widget(Paragraph::new("").bg(BASE), area);
    let hints = guide.rows(mode);
    let rows = usize::from(area.height.saturating_sub(2)).max(1);
    // Start each section with a heading and repeat it across column breaks.
    let mut cells = Vec::new();
    let mut group = "";
    let mut detach_row = None;
    for hint in hints {
        if mode == Mode::Prefix && rows >= 3 {
            if hint.group != group && cells.len() % rows == rows - 1 {
                cells.push(Line::default());
            }
            if hint.group != group || cells.len() % rows == 0 {
                group = hint.group;
                cells.push(Line::from(format!("  {group}").bold().fg(BLUE)));
            }
        }
        if hint.key == "q" && hint.action == Action::Detach {
            detach_row = Some(cells.len());
        }
        cells.push(shortcut(hint));
    }
    let cols = usize::from(area.width / 29)
        .max(1)
        .min(cells.len().div_ceil(rows).max(1));
    let size = rows * cols;
    let pages = cells.len().div_ceil(size).max(1);
    *page %= pages;
    let width = area.width / cols as u16;
    let mode_name = match mode {
        Mode::Prefix => " PREFIX ",
        Mode::Resize => " RESIZE ",
        Mode::Navigate => " NAVIGATE ",
    };
    let mut title = vec![mode_name.bold().fg(BASE).bg(BLUE), "  ".fg(TEXT)];
    if pages > 1 {
        title.push(format!("← →  {}/{}   ", *page + 1, pages).fg(MUTED));
    }
    title.push(
        if prompting {
            "Esc cancel"
        } else if mode == Mode::Prefix {
            "Esc close"
        } else {
            "Esc back"
        }
        .fg(MUTED),
    );
    if !prompting
        && detach_row.map(|row| row / size) != Some(*page)
        && guide.action(mode, "q") == Some(&Action::Detach)
    {
        title.extend(["   q".bold().fg(TEAL), " detach".fg(TEXT)]);
    }
    frame.render_widget(Line::from(title), area);
    if area.height < 3 {
        return;
    }
    for (i, line) in cells.into_iter().skip(*page * size).take(size).enumerate() {
        let column = (i / rows) as u16;
        let y = (i % rows) as u16 + 1;
        let rect = Rect::new(column * width, y, width, 1);
        frame.render_widget(line, rect);
    }
    let footer = if !message.is_empty() {
        format!(" {message}").fg(Color::Rgb(249, 226, 175))
    } else {
        match mode {
            Mode::Prefix => " Press a key to run   uppercase = Shift".fg(MUTED),
            Mode::Navigate => " 1–9 switch tab and close guide   Enter done   Esc back".fg(MUTED),
            Mode::Resize => " Repeat keys to adjust   Enter done   Esc back".fg(MUTED),
        }
    };
    frame.render_widget(
        Line::from(footer),
        Rect::new(0, area.height - 1, area.width, 1),
    );
}

fn shortcut(hint: &crate::Hint) -> Line<'static> {
    let key = if let Some(letter) = hint.key.strip_prefix("shift+") {
        if letter.len() == 1 {
            letter.to_uppercase()
        } else {
            format!("⇧{letter}")
        }
    } else {
        hint.key.clone()
    };
    Line::from(vec![
        format!("  {key:<7} ").bold().fg(TEAL),
        hint.label.clone().fg(TEXT),
    ])
}
