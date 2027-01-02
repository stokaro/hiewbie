//! Native PE resource rows and checked payload selection.

use std::borrow::Cow;
use std::cmp::Reverse;

use hiewbie_core::formats::{Executable, PeResource, PeResourceId};

use hiewbie_core::encoding::is_display_control;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::render::{list_surface, popup};
use super::symbols::render_rows;
use super::{AnalysisDialog, escaped_text};

#[derive(Clone, Copy)]
pub(super) enum Sort {
    Type,
    Offset,
    Size,
}

impl AnalysisDialog {
    pub(super) fn sort_pe_resources(&mut self, image: &Executable, sort: Sort) {
        let Some(order) = &mut self.pe_resource_order else {
            return;
        };
        let selected = order.get(self.selected).copied();
        let data = image.pe_resources();
        order.sort_unstable_by(|&left, &right| {
            let a = &data[left];
            let b = &data[right];
            let ordering = match sort {
                Sort::Type => a.kind.cmp(&b.kind),
                Sort::Offset => {
                    let key = |resource: &PeResource| {
                        image.records[resource.record_index]
                            .target
                            .map(|range| range.offset)
                    };
                    let a = key(a);
                    let b = key(b);
                    (a.is_none(), a).cmp(&(b.is_none(), b))
                }
                Sort::Size => Reverse(a.size).cmp(&Reverse(b.size)),
            };
            ordering.then(left.cmp(&right))
        });
        self.selected = selected
            .and_then(|index| order.iter().position(|&candidate| candidate == index))
            .unwrap_or(0);
    }

    pub(super) fn selected_pe_resource<'a>(&self, image: &'a Executable) -> Option<&'a PeResource> {
        let index = *self.pe_resource_order.as_ref()?.get(self.selected)?;
        image.pe_resources().get(index)
    }
}

/// The names of HIEW 8.63. It shows other types by their number.
fn standard_type(kind: &PeResourceId) -> Option<&'static str> {
    Some(match kind {
        PeResourceId::Number(1) => "Cursor",
        PeResourceId::Number(2) => "Bitmap",
        PeResourceId::Number(3) => "Icon",
        PeResourceId::Number(4) => "Menu",
        PeResourceId::Number(5) => "Dialog",
        PeResourceId::Number(6) => "Strings",
        PeResourceId::Number(7) => "FontDir",
        PeResourceId::Number(8) => "Font",
        PeResourceId::Number(9) => "Accelert",
        PeResourceId::Number(10) => "RCData",
        PeResourceId::Number(11) => "Messages",
        PeResourceId::Number(12) => "GrpCurs",
        PeResourceId::Number(14) => "GrpIcon",
        PeResourceId::Number(16) => "Version",
        PeResourceId::Number(17) => "DlgIncl",
        PeResourceId::Number(19) => "PnP",
        PeResourceId::Number(20) => "VXD",
        PeResourceId::Number(21) => "AniCurs",
        PeResourceId::Number(22) => "AniIcon",
        PeResourceId::Number(23) => "HTML",
        PeResourceId::Number(24) => "Manifest",
        _ => return None,
    })
}

pub(super) fn type_label(kind: &PeResourceId) -> Cow<'static, str> {
    standard_type(kind).map_or_else(|| kind.text().into(), Cow::Borrowed)
}

pub(super) fn identity(id: Option<&PeResourceId>) -> String {
    id.map(PeResourceId::text).unwrap_or_default()
}

/// The columns of HIEW. It calls the added one `Offset`, but that is the address.
fn row_text(resource: &PeResource, address: bool) -> String {
    let kind = escaped_text(&type_label(&resource.kind));
    let (size, language) = (resource.size, identity(resource.language.as_ref()));
    let name = escaped_text(&identity(resource.name.as_ref()));
    if address {
        let rva = resource.rva;
        format!("{kind:<8.8} {rva:08X} {size:>8}  {language:>4} {name}")
    } else {
        format!("{kind:<12.12}{size:>9}  {language:>4} {name}")
    }
}

/// The frame of HIEW has 72 columns on every screen, and is six rows lower than it.
const WIDTH: u16 = 76;

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    dialog: &AnalysisDialog,
) {
    let below_title = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(1),
    );
    let title = if dialog.pe_resource_addresses {
        "═  Type  |   RVA  |    Size|   ID|Name "
    } else {
        "═    Type    |    Size|   ID|Name "
    };
    let body = list_surface(
        frame,
        area,
        popup(below_title, WIDTH, area.height.saturating_sub(4)),
        Line::from(title),
        Line::default(),
    );
    let resources = image.pe_resources();
    let order = dialog.pe_resource_order.as_deref().unwrap_or_default();
    let first = dialog
        .selected
        .saturating_sub(usize::from(body.height).saturating_sub(1));
    render_rows(frame, body, first, dialog.selected, order.len(), |row| {
        order
            .get(row)
            .and_then(|&index| resources.get(index))
            .map_or_else(String::new, |resource| {
                row_text(resource, dialog.pe_resource_addresses)
            })
    });
}

/// Use one portable filename component even when a stored name contains separators.
pub(super) fn filename(resource: &PeResource) -> String {
    let stored = |id: &PeResourceId| match id {
        PeResourceId::Name(name) => name.clone(),
        PeResourceId::Number(id) => id.to_string(),
    };
    let kind = standard_type(&resource.kind).map_or_else(|| stored(&resource.kind), str::to_owned);
    let name = resource.name.as_ref().map(stored).unwrap_or_default();
    let mut filename = format!("{kind}_{name}");
    filename = filename
        .chars()
        .map(|value| {
            if is_display_control(value)
                || matches!(value, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                '_'
            } else {
                value
            }
        })
        .collect();
    filename.trim_end_matches(['.', ' ']).to_owned()
}
