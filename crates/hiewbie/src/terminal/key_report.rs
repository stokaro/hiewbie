//! An opt-in terminal replay with no editor, inspected file, or pasted content.

use std::{
    collections::VecDeque,
    env,
    io::{self, Write},
};

use ratatui::{
    Terminal,
    backend::{Backend, CrosstermBackend},
    crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, reportable_key},
    layout::{Constraint, Layout},
    text::Line,
    widgets::Paragraph,
};

#[cfg(windows)]
use hiewbie_windows_input::DiagnosticKey;

use super::{TerminalGuard, input::InputEvent, lifecycle, render::BASE};

const EVENT_LIMIT: usize = 64;
const INSTRUCTIONS: &str = "Press a test key. Press Esc twice to finish and print the report.";

pub(crate) fn run() -> io::Result<()> {
    #[cfg(unix)]
    let result = ratatui::crossterm::event::track_key_wire(collect);
    #[cfg(windows)]
    let result = collect();
    let report = lifecycle::finish(result)?;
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
        let input = guard.wait_for_input_report()?;
        #[cfg(windows)]
        let omit_text = input.key == Some(DiagnosticKey::Text);
        #[cfg(unix)]
        let omit_text = false;
        let entry = match input.event {
            Some(InputEvent::Terminal(Event::Key(key))) => {
                if key.kind == KeyEventKind::Press {
                    let escape = key.code == KeyCode::Esc && key.modifiers.is_empty();
                    if escape && escape_pressed {
                        return Ok(report);
                    }
                    escape_pressed = escape;
                }
                Some(decoded_key(key, omit_text))
            }
            Some(InputEvent::Terminal(Event::Paste(_))) => {
                escape_pressed = false;
                Some("bracketed paste (content omitted)".into())
            }
            #[cfg(windows)]
            Some(InputEvent::PasteRejected(_)) => {
                escape_pressed = false;
                Some("bracketed paste rejected (content omitted)".into())
            }
            Some(InputEvent::Terminal(Event::FocusLost)) => {
                escape_pressed = false;
                Some("focus lost".into())
            }
            Some(InputEvent::Terminal(Event::FocusGained)) => Some("focus gained".into()),
            Some(InputEvent::Terminal(Event::Resize(width, height))) => {
                Some(format!("resize {width}x{height}"))
            }
            Some(InputEvent::Terminal(_)) => None,
            #[cfg(unix)]
            Some(InputEvent::Resumed) => {
                super::redraw_terminal(&mut terminal)?;
                escape_pressed = false;
                Some("resumed".into())
            }
            #[cfg(windows)]
            Some(InputEvent::Modifier { held, pressed }) => {
                escape_pressed = false;
                let edge = if pressed { "press" } else { "release" };
                Some(format!("console modifier {edge} held={held:?}"))
            }
            // The report reads records without passing them through modules.
            #[cfg(windows)]
            Some(InputEvent::Record(_)) => None,
            None if omit_text => Some("text key (content omitted; no decoded event)".into()),
            #[cfg(windows)]
            None if input.key.is_some() => Some("key (no decoded event)".into()),
            None => {
                escape_pressed = false;
                Some("unknown VT sequence (content omitted)".into())
            }
        };
        if let Some(entry) = entry {
            #[cfg(windows)]
            let entry = add_console_key(entry, input.key);
            let entry = add_wire_bytes(entry, input.wire.as_deref());
            report.record(entry);
        }
    }
}

fn add_wire_bytes(mut entry: String, wire: Option<&[u8]>) -> String {
    use std::fmt::Write as _;

    if let Some(bytes) = wire {
        entry.push_str(" | VT bytes");
        for byte in bytes {
            let _ = write!(entry, " {byte:02X}");
        }
    }
    entry
}

fn decoded_key(key: KeyEvent, omit_text: bool) -> String {
    if omit_text || !reportable_key(&key) {
        return "text key (content omitted)".into();
    }
    super::escaped_text(&format!(
        "key code={:?} modifiers={:?} kind={:?} state={:?}",
        key.code, key.modifiers, key.kind, key.state
    ))
}

#[cfg(windows)]
fn add_console_key(entry: String, key: Option<DiagnosticKey>) -> String {
    match key {
        Some(DiagnosticKey::Physical {
            virtual_key,
            scan_code,
            repeat,
            control_flags,
            pressed,
            control_unit,
        }) => {
            let unit =
                control_unit.map_or_else(|| "omitted".into(), |unit| format!("0x{unit:04X}"));
            format!(
                "{entry} | Win32 vk=0x{virtual_key:02X} scan=0x{scan_code:02X} repeat={repeat} flags=0x{control_flags:04X} down={pressed} utf16={unit}"
            )
        }
        _ => entry,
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
        #[cfg(windows)]
        if self.transport == "Windows console input with VT" {
            writeln!(
                output,
                "Decoded events, Win32 key records, and VT shortcut bytes"
            )?;
        } else if self.transport.starts_with("Windows console input") {
            writeln!(output, "Decoded events and Win32 key records")?;
        } else {
            writeln!(output, "Decoded events (console records unavailable)")?;
        }
        #[cfg(unix)]
        writeln!(output, "Decoded events and VT shortcut bytes")?;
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
