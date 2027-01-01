//! Native PE resource rows and checked payload selection.

use std::borrow::Cow;
use std::cmp::Reverse;

use hiewbie_core::formats::{Executable, PeResource, PeResourceId};

use hiewbie_core::encoding::is_display_control;

use super::AnalysisDialog;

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

/// The name of a standard type.
fn standard_type(kind: &PeResourceId) -> Option<&'static str> {
    Some(match kind {
        PeResourceId::Number(1) => "Cursor",
        PeResourceId::Number(2) => "Bitmap",
        PeResourceId::Number(3) => "Icon",
        PeResourceId::Number(4) => "Menu",
        PeResourceId::Number(5) => "Dialog",
        PeResourceId::Number(6) => "String",
        PeResourceId::Number(9) => "Accelerator",
        PeResourceId::Number(10) => "RCData",
        PeResourceId::Number(11) => "MessageTable",
        PeResourceId::Number(12) => "GroupCursor",
        PeResourceId::Number(14) => "GroupIcon",
        PeResourceId::Number(16) => "Version",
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

/// HIEW calls the added column `Offset`, but it has the address of the entry.
pub(super) fn row(resource: &PeResource, address: bool) -> String {
    let address = if address {
        format!(" {:08X}", resource.rva)
    } else {
        String::new()
    };
    format!(
        "{:<15}{address} {:>10}  {:>8}  {}",
        type_label(&resource.kind),
        resource.size,
        identity(resource.language.as_ref()),
        identity(resource.name.as_ref()),
    )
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
