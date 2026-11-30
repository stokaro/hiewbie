use std::collections::VecDeque;

use crate::analysis::{Interpretation, MAX_NAVIGATION_HISTORY};
use crate::instructions::DecodeMode;
use crate::{BookmarkViewport, FileOffset, ViewMode};

#[derive(Clone, Copy, Debug)]
pub(crate) struct NavigationPosition {
    pub offset: FileOffset,
    pub mode: ViewMode,
    pub viewport: BookmarkViewport,
    pub interpretation: Interpretation,
    pub show_file_offsets: bool,
    pub symbol_mode: Option<DecodeMode>,
    pub generation: u64,
    pub hex_reference: bool,
}

#[derive(Debug, Default)]
pub(crate) struct NavigationHistory {
    pub viewport: Option<(ViewMode, FileOffset, BookmarkViewport)>,
    pub search_origin: Option<NavigationPosition>,
    pub returns: VecDeque<(u64, NavigationPosition)>,
    order: u64,
}

impl NavigationHistory {
    pub fn order(&self) -> u64 {
        self.order
    }

    pub fn next_order(&mut self) -> u64 {
        self.order = self.order.saturating_add(1);
        self.order
    }

    pub fn remember(&mut self, position: NavigationPosition) {
        if self.returns.len() == MAX_NAVIGATION_HISTORY {
            self.returns.pop_front();
        }
        let order = self.next_order();
        self.returns.push_back((order, position));
    }

    pub fn clear(&mut self) {
        self.returns.clear();
        self.search_origin = None;
        self.viewport = None;
    }
}
