//! The searchable Text catalog shares the F8 table palette. Its function bar
//! and Help come from the same bindings as the picker in the parent module.
use super::{DetectedEncoding, EncodingPicker, TextDecoder, TextEncoding, family_name};
use crate::terminal::escaped_text;
use crate::terminal::render::{FOCUSED_ROW, HEADER, centered_table, row};
use hiewbie_core::encoding::{self, DecodeStatus, EncodingId};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &mut EncodingPicker,
    encoding: &TextEncoding,
    detected: DetectedEncoding,
) {
    let mode = if picker.filter_favorites {
        "Favorites"
    } else if picker.filter_recent {
        "Recent"
    } else {
        "Catalog"
    };
    let count = picker.choices.len();
    let selected = picker.selected_row();
    let position = (selected + 1).min(count);
    let surface = centered_table(
        frame,
        area,
        76,
        22,
        Line::from(" Native encodings ").centered(),
        Line::from(format!(" {mode}    {position}/{count} ")).centered(),
    );
    let content = surface.content;
    // Keep the filter and at least one choice before allocating preview rows.
    // Moving to a profile with more detail must not move the selection.
    let footer = content.height.saturating_sub(2).min(4);
    let mut list = content;
    list.y = list.y.saturating_add(1);
    list.height = content.height.saturating_sub(1 + footer);
    let visible = usize::from(list.height).max(1);
    picker.first = picker
        .first
        .clamp(selected.saturating_sub(visible - 1), selected)
        .min(count.saturating_sub(visible));
    picker
        .pointer
        .frame(list, picker.first, count, surface.close);
    if content.is_empty() {
        return;
    }
    let mut filter = row(content, 0);
    let label = "Find: ";
    if filter.width > label.len() as u16 {
        frame.render_widget(Paragraph::new(label).style(HEADER), filter);
        filter.x += label.len() as u16;
        filter.width -= label.len() as u16;
    }
    picker
        .filter
        .render(frame, filter, picker.has_caret(), true);
    if list.is_empty() {
        return;
    }
    if count == 0 {
        frame.render_widget(
            Paragraph::new("No matching encodings").style(HEADER),
            row(list, 0),
        );
        return;
    }
    render_choices(frame, list, picker, encoding);
    if footer > 0 {
        let details = Rect::new(content.x, list.bottom(), content.width, footer);
        render_preview(
            frame,
            details,
            picker,
            encoding.decoder_for(picker.selected, detected),
            detected,
        );
    }
}

fn render_choices(
    frame: &mut Frame<'_>,
    list: Rect,
    picker: &EncodingPicker,
    encoding: &TextEncoding,
) {
    let mut last_family = None;
    for (offset, &index) in picker
        .choices
        .iter()
        .skip(picker.first)
        .take(usize::from(list.height))
        .enumerate()
    {
        let id = encoding.native_id(index);
        let family = match id {
            Some(id) => family_name(id.profile().family),
            None if encoding.is_xlt(index) => "User XLT",
            None => "Quick",
        };
        let star = if id.is_some_and(|id| encoding.favorites.contains(&id)) {
            '*'
        } else {
            ' '
        };
        // Some registry names include their family. Keep the full label
        // when there isn't space for a group heading or it's a user table.
        let name = encoding.name(index);
        let short = name
            .rsplit_once(" (")
            .filter(|(_, suffix)| id.is_some() && suffix.strip_suffix(')') == Some(family))
            .map_or(name, |(label, _)| label);
        let room = Line::from(short).width() + 4 + family.len() <= usize::from(list.width);
        let name = Line::from(format!("{star} {}", if room { short } else { name }));
        let show_family = last_family != Some(family) && room;
        last_family = room.then_some(family);
        let style = if index == picker.selected.index {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        let line = row(list, offset as u16);
        frame.render_widget(Paragraph::new(name).style(style), line);
        if show_family {
            frame.render_widget(Line::from(family).right_aligned().style(style), line);
        }
    }
}

fn render_preview(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &EncodingPicker,
    decoder: TextDecoder<'_>,
    detected: DetectedEncoding,
) {
    let (preview, warning) = preview_text(picker, decoder);
    let reason = if warning {
        Some("Malformed or truncated preview, or conflicting BOM")
    } else if picker.selected.index == 0 {
        Some(auto_reason(detected))
    } else {
        None
    };
    let mut bottom = area.bottom();
    // In a short window give warnings priority over optional preview data.
    let mut put = |line: String| {
        if bottom > area.y {
            bottom -= 1;
            frame.render_widget(
                Paragraph::new(line).style(HEADER),
                row(area, bottom - area.y),
            );
        }
    };
    if let Some(message) = reason {
        put(message.to_owned());
    }
    put(format!("Text: {preview}"));
    let hex = picker
        .preview
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    put(format!("@{:X}: {hex}", picker.preview_offset));
    if let TextDecoder::Native(id) = decoder {
        put(capabilities(id));
    }
}

fn capabilities(id: EncodingId) -> String {
    let caps = id.profile().capabilities;
    let flag = |enabled| if enabled { '+' } else { '-' };
    format!(
        "{}  Decode{} Encode{} Search{} Edit{} Export{}",
        id.as_str(),
        flag(caps.decode),
        flag(caps.encode),
        flag(caps.search),
        flag(caps.edit),
        flag(caps.export)
    )
}

fn preview_text(picker: &EncodingPicker, decoder: TextDecoder<'_>) -> (String, bool) {
    if let TextDecoder::Native(id) = decoder {
        match encoding::decode(id, &picker.preview, picker.preview_offset) {
            Ok(units) => {
                let warning = units.iter().any(|unit| {
                    !matches!(
                        unit.status,
                        DecodeStatus::Valid | DecodeStatus::Bom | DecodeStatus::Control
                    )
                });
                let text = units.into_iter().fold(String::new(), |mut text, unit| {
                    text.push_str(&unit.text);
                    text
                });
                (escaped_text(&text), warning)
            }
            Err(error) => (escaped_text(&error.to_string()), true),
        }
    } else {
        (
            escaped_text(
                &picker
                    .preview
                    .iter()
                    .copied()
                    .map(|byte| decoder.glyph(byte))
                    .collect::<String>(),
            ),
            false,
        )
    }
}

fn auto_reason(detected: DetectedEncoding) -> &'static str {
    match detected {
        DetectedEncoding::Utf32(_) => "Auto: UTF-32 BOM at file start",
        DetectedEncoding::Utf16(_) => "Auto: UTF-16 BOM at file start",
        DetectedEncoding::Utf8 => "Auto: valid UTF-8 sample, ASCII-only text is ambiguous",
        DetectedEncoding::Utf16Heuristic(_) => {
            "Auto: likely UTF-16 from byte-position structure, heuristic, no BOM"
        }
        DetectedEncoding::Utf32Heuristic(_) => {
            "Auto: likely UTF-32 from byte-position structure, heuristic, no BOM"
        }
        DetectedEncoding::Native(_) => {
            "Auto: statistical legacy suggestion passed native code-page checks"
        }
        DetectedEncoding::Cp437 => "Auto: unknown legacy encoding, CP437 fallback",
    }
}
