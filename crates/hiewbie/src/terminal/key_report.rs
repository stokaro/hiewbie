//! An opt-in terminal replay with no editor, inspected file, or pasted content.

use std::{
    collections::VecDeque,
    env,
    io::{self, Write},
};

use ratatui::{
    Terminal,
    backend::{Backend, CrosstermBackend},
    crossterm::event::{Event, KeyCode, KeyEventKind},
    layout::{Constraint, Layout},
    text::Line,
    widgets::Paragraph,
};

use super::{TerminalGuard, input::InputEvent, lifecycle, render::BASE};

const EVENT_LIMIT: usize = 64;
const INSTRUCTIONS: &str = "Press a test key. Press Esc twice to finish and print the report.";

pub(crate) fn run() -> io::Result<()> {
    let report = lifecycle::finish(collect())?;
    report.write(&mut io::stdout().lock())
}

fn collect() -> io::Result<KeyReport> {
    let mut guard = TerminalGuard::enter(false)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    terminal.backend_mut().clear()?;
    let mut report = KeyReport {
        transport: guard.keyboard_transport(),
        size: terminal.size()?,
        events: VecDeque::with_capacity(EVENT_LIMIT),
        discarded: 0,
    };
    let mut escape_pressed = false;
    loop {
        terminal.draw(|frame| {
            let [heading, entries] =
                Layout::vertical([Constraint::Length(3), Constraint::Fill(1)]).areas(frame.area());
            frame.render_widget(
                Paragraph::new(vec![
                    Line::from("Hiewbie terminal key report"),
                    Line::from(report.transport),
                    Line::from(INSTRUCTIONS),
                ])
                .style(BASE),
                heading,
            );
            let visible = report
                .events
                .len()
                .saturating_sub(usize::from(entries.height));
            let lines: Vec<_> = report.events.iter().skip(visible).map(Line::raw).collect();
            frame.render_widget(Paragraph::new(lines).style(BASE), entries);
        })?;
        match guard.wait_for_input()? {
            InputEvent::Terminal(Event::Key(key)) => {
                if key.kind == KeyEventKind::Press {
                    let escape = key.code == KeyCode::Esc && key.modifiers.is_empty();
                    if escape && escape_pressed {
                        return Ok(report);
                    }
                    escape_pressed = escape;
                }
                report.record(super::escaped_text(&format!(
                    "key code={:?} modifiers={:?} kind={:?} state={:?}",
                    key.code, key.modifiers, key.kind, key.state
                )));
            }
            InputEvent::Terminal(Event::Paste(_)) => {
                escape_pressed = false;
                report.record("bracketed paste (content omitted)".into());
            }
            InputEvent::Terminal(Event::FocusLost) => {
                escape_pressed = false;
                report.record("focus lost".into());
            }
            InputEvent::Terminal(Event::FocusGained) => report.record("focus gained".into()),
            InputEvent::Terminal(Event::Resize(width, height)) => {
                report.record(format!("resize {width}x{height}"));
            }
            InputEvent::Terminal(_) => {}
            #[cfg(unix)]
            InputEvent::Resumed => {
                super::redraw_terminal(&mut terminal)?;
                escape_pressed = false;
                report.record("resumed".into());
            }
            #[cfg(windows)]
            InputEvent::Modifier { held, pressed } => {
                escape_pressed = false;
                let edge = if pressed { "press" } else { "release" };
                report.record(format!("console modifier {edge} held={held:?}"));
            }
        }
    }
}

struct KeyReport {
    transport: &'static str,
    size: ratatui::layout::Size,
    events: VecDeque<String>,
    discarded: usize,
}

impl KeyReport {
    fn record(&mut self, event: String) {
        if self.events.len() == EVENT_LIMIT {
            self.events.pop_front();
            self.discarded = self.discarded.saturating_add(1);
        }
        self.events.push_back(event);
    }

    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        writeln!(
            output,
            "Hiewbie {} terminal key report",
            env!("CARGO_PKG_VERSION")
        )?;
        writeln!(
            output,
            "Platform {} {}; protocol {}; initial size {}x{}",
            env::consts::OS,
            env::consts::ARCH,
            self.transport,
            self.size.width,
            self.size.height
        )?;
        writeln!(
            output,
            "SSH {}; tmux {}",
            env::var_os("SSH_CONNECTION").is_some(),
            env::var_os("TMUX").is_some()
        )?;
        writeln!(output, "Terminal family {}", terminal_family())?;
        writeln!(output, "Events after terminal decoding (no wire bytes)")?;
        if self.discarded > 0 {
            writeln!(output, "Earlier events omitted: {}", self.discarded)?;
        }
        for event in &self.events {
            writeln!(output, "{event}")?;
        }
        output.flush()
    }
}

fn terminal_family() -> &'static str {
    if env::var_os("WT_SESSION").is_some() {
        return "Windows Terminal";
    }
    match env::var("TERM_PROGRAM").as_deref() {
        Ok("Apple_Terminal") => "Terminal.app",
        Ok("iTerm.app") => "iTerm2",
        Ok("WezTerm") => "WezTerm",
        Ok("ghostty") => "Ghostty",
        _ => match env::var("TERM").as_deref() {
            Ok("xterm-kitty") => "Kitty",
            Ok("alacritty") => "Alacritty",
            Ok("foot" | "foot-extra") => "foot",
            Ok("linux") => "Linux console",
            Ok("xterm" | "xterm-256color") => "xterm-compatible",
            _ => "unspecified",
        },
    }
}
