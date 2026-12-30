use crate::analysis::{Interpretation, Location, MAX_NAVIGATION_HISTORY, MapView};
use crate::instructions::DecodeMode;
use crate::{BookmarkViewport, FileOffset, ViewMode};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NavigationKind {
    Position,
    Analysis,
    HexReference,
    ReferenceList,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NavigationPosition {
    pub offset: FileOffset,
    pub mode: ViewMode,
    pub viewport: BookmarkViewport,
    pub interpretation: Interpretation,
    pub symbol_mode: Option<DecodeMode>,
    /// The banks and the mirror of an extension's address map.
    pub map_view: MapView,
    pub generation: u64,
    pub kind: NavigationKind,
}

impl NavigationPosition {
    pub fn same_location(self, other: Self) -> bool {
        self.offset == other.offset
            && self.mode == other.mode
            && self.map_view == other.map_view
            && self.interpretation == other.interpretation
            && self.symbol_mode == other.symbol_mode
            && self.generation == other.generation
            && self.kind == other.kind
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ReturnCursor {
    order: u64,
    include_current: bool,
}

/// A place that a return left.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ForwardStep {
    pub position: NavigationPosition,
    pub show_file_offsets: bool,
    /// Where the history stood, so that the same return can follow again.
    pub returned_from: Option<ReturnCursor>,
    /// The branch or the reference hit that the return took from the history of
    /// Decode, and its place there.
    pub code: Option<(usize, Location)>,
}

#[derive(Debug, Default)]
pub(crate) struct NavigationHistory {
    pub viewport: Option<(ViewMode, FileOffset, BookmarkViewport)>,
    pub different_byte_origin: Option<NavigationPosition>,
    returns: Vec<(u64, NavigationPosition)>,
    cursor: Option<ReturnCursor>,
    /// The places that returns left, the last one at the end.
    forward: Vec<ForwardStep>,
    pending_search_viewport: Option<u64>,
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

    pub const fn returned_from(&self) -> Option<ReturnCursor> {
        self.cursor
    }

    /// Remember the place that a return left.
    pub fn left(&mut self, step: ForwardStep) {
        if self.forward.len() == MAX_NAVIGATION_HISTORY {
            self.forward.remove(0);
        }
        self.forward.push(step);
    }

    pub fn next_forward(&self) -> Option<ForwardStep> {
        self.forward.last().copied()
    }

    /// The last return is undone, and the next one goes the same way.
    pub fn went_forward(&mut self) {
        if let Some(step) = self.forward.pop() {
            self.cursor = step.returned_from;
        }
    }

    /// A new jump starts another way.
    pub fn forget_forward(&mut self) {
        self.forward.clear();
    }

    pub fn remember(&mut self, position: NavigationPosition) -> u64 {
        self.forget_forward();
        let current = self.cursor_index();
        let mut index = current.map_or(self.returns.len(), |index| index + 1);
        // After returning from a branch, a file jump from that very spot
        // supersedes the visited analysis origin. Retaining both would make
        // the next Backspace return to the same instruction twice. Keep the
        // file origin, which survives a change of decoder.
        if position.kind == NavigationKind::Position
            && position.mode == ViewMode::Code
            && self.cursor.is_some_and(|cursor| !cursor.include_current)
            && let Some(previous) = current
            && self.returns[previous].1.same_location(NavigationPosition {
                kind: NavigationKind::Analysis,
                ..position
            })
        {
            self.returns.remove(previous);
            index = previous;
        }
        if let Some(duplicate) = self
            .returns
            .iter()
            .position(|(_, saved)| saved.same_location(position))
        {
            self.returns.remove(duplicate);
            index -= usize::from(duplicate < index);
        }
        if self.returns.len() == MAX_NAVIGATION_HISTORY {
            let oldest = self
                .returns
                .iter()
                .enumerate()
                .min_by_key(|(_, (order, _))| *order)
                .map_or(0, |(index, _)| index);
            self.returns.remove(oldest);
            index -= usize::from(oldest < index);
        }
        let order = self.next_order();
        self.returns.insert(index, (order, position));
        self.cursor = Some(ReturnCursor {
            order,
            include_current: true,
        });
        order
    }

    pub fn remember_search_hit(&mut self, position: NavigationPosition) {
        self.pending_search_viewport = Some(self.remember(position));
    }

    pub fn set_viewport(&mut self, mode: ViewMode, offset: FileOffset, viewport: BookmarkViewport) {
        self.viewport = Some((mode, offset, viewport));
        if let Some(order) = self.pending_search_viewport.take()
            && let Some((_, position)) = self.returns.iter_mut().find(|(saved, _)| *saved == order)
            && position.mode == mode
            && position.offset == offset
        {
            position.viewport = viewport;
        }
    }

    pub fn next_return(
        &self,
        wrap: bool,
        eligible: impl Fn(u64, NavigationPosition) -> bool,
    ) -> Option<(u64, NavigationPosition)> {
        let end = self.cursor_index().map_or(self.returns.len(), |index| {
            index
                + usize::from(
                    self.cursor
                        .as_ref()
                        .is_some_and(|cursor| cursor.include_current),
                )
        });
        let after = if wrap { &self.returns[end..] } else { &[] };
        self.returns[..end]
            .iter()
            .rev()
            .chain(after.iter().rev())
            .copied()
            .find(|&(order, position)| eligible(order, position))
    }

    pub fn visited(&mut self, order: u64) {
        self.cursor = Some(ReturnCursor {
            order,
            include_current: false,
        });
    }

    fn cursor_index(&self) -> Option<usize> {
        let order = self.cursor.as_ref()?.order;
        self.returns.iter().position(|(saved, _)| *saved == order)
    }

    pub fn invalidate_analysis_origins(
        &mut self,
        interpretation: Interpretation,
        symbol_mode: Option<DecodeMode>,
    ) {
        self.forget_forward();
        self.returns
            .retain_mut(|(_, position)| match position.kind {
                NavigationKind::Position => true,
                NavigationKind::Analysis | NavigationKind::HexReference => false,
                NavigationKind::ReferenceList => {
                    position.interpretation = interpretation;
                    position.symbol_mode = symbol_mode;
                    true
                }
            });
    }

    pub fn clear(&mut self) {
        self.returns.clear();
        self.forget_forward();
        self.cursor = None;
        self.pending_search_viewport = None;
        self.different_byte_origin = None;
        self.viewport = None;
    }
}
