//! Bounded screen positions for the three document views.

use serde::{Deserialize, Serialize};

use crate::annotations::SourceProvenance;
use crate::instructions::DecodeMode;
use crate::{FileOffset, ViewMode};

/// Numbered screen bookmarks available independently in each view.
pub const BOOKMARK_SLOTS: usize = 8;

/// The adapter's logical viewport coordinates at a saved document cursor.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BookmarkViewport {
    /// File offset of the first visible row.
    pub top: FileOffset,
    /// Horizontal scroll in Text view, measured in character cells.
    pub column: u16,
}

/// Screen bookmark commands use one-based slot numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookmarkCommand {
    Store(BookmarkViewport),
    Recall,
    Select(u8),
    Delete,
    Clear,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bookmark {
    pub offset: FileOffset,
    pub viewport: BookmarkViewport,
    pub decode_mode: Option<DecodeMode>,
    pub show_file_offsets: bool,
    #[serde(default)]
    pub slice: Option<usize>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewBookmarks {
    items: [Option<Bookmark>; BOOKMARK_SLOTS],
    current: usize,
}

impl Default for ViewBookmarks {
    fn default() -> Self {
        Self {
            items: [None; BOOKMARK_SLOTS],
            current: 0,
        }
    }
}

impl ViewBookmarks {
    pub fn store(&mut self, bookmark: Bookmark) {
        let Some(index) = self.items.iter().position(Option::is_none) else {
            return;
        };
        self.items[index] = Some(bookmark);
        self.current = index;
    }

    pub fn recall(&self) -> Option<Bookmark> {
        self.items[self.current]
    }

    pub fn select(&mut self, slot: u8) -> Option<Bookmark> {
        let index = usize::from(slot.checked_sub(1)?);
        let bookmark = self.items.get(index).copied().flatten()?;
        self.current = index;
        Some(bookmark)
    }

    pub fn delete(&mut self) {
        self.items[self.current] = None;
    }

    fn marks(&self) -> [BookmarkMark; BOOKMARK_SLOTS] {
        let mut marks = self.items.map(|item| {
            if item.is_some() {
                BookmarkMark::Stored
            } else {
                BookmarkMark::Empty
            }
        });
        if marks[self.current] == BookmarkMark::Stored {
            marks[self.current] = BookmarkMark::Current;
        }
        marks
    }
}

/// State of one numbered bookmark in the active view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookmarkMark {
    Empty,
    Stored,
    Current,
}

/// Opaque three-view snapshot with eight fixed slots per view.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Bookmarks {
    modes: [ViewBookmarks; 3],
}

impl Bookmarks {
    fn index(mode: ViewMode) -> usize {
        match mode {
            ViewMode::Text => 0,
            ViewMode::Hex => 1,
            ViewMode::Code => 2,
        }
    }

    pub fn validate(&self, len: u64) -> bool {
        self.modes.iter().enumerate().all(|(index, view)| {
            view.current < BOOKMARK_SLOTS
                && view.items.iter().flatten().all(|bookmark| {
                    bookmark.viewport.top <= bookmark.offset
                        && bookmark.offset.get() <= len
                        && (index == 2 || bookmark.decode_mode.is_none())
                })
        })
    }

    pub(crate) fn rebase(&mut self, map: &SourceProvenance, old_len: u64, new_len: u64) {
        let map_point = |point: FileOffset| {
            let at = point.get();
            if at == old_len {
                return Some(FileOffset::new(new_len));
            }
            map.rebase(at..at.checked_add(1)?).map(FileOffset::new)
        };
        for view in &mut self.modes {
            for item in &mut view.items {
                if let Some(bookmark) = item {
                    if let Some(offset) = map_point(bookmark.offset) {
                        bookmark.offset = offset;
                        bookmark.viewport.top = map_point(bookmark.viewport.top)
                            .filter(|&top| top <= offset)
                            .unwrap_or(offset);
                    } else {
                        *item = None;
                    }
                }
            }
        }
    }

    pub(crate) fn get(&self, mode: ViewMode, slot: u8) -> Option<Bookmark> {
        let index = usize::from(slot.checked_sub(1)?);
        *self.modes[Self::index(mode)].items.get(index)?
    }

    pub(crate) fn view_mut(&mut self, mode: ViewMode) -> &mut ViewBookmarks {
        &mut self.modes[Self::index(mode)]
    }

    pub fn marks(&self, mode: ViewMode) -> [BookmarkMark; BOOKMARK_SLOTS] {
        self.modes[Self::index(mode)].marks()
    }
}
