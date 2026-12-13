//! The names, comments and colors a HEM module proposes through the Names
//! and ColorMarker services.
//!
//! A module labels what it parses. HIEW keeps such labels in its names list at
//! once; hiewbie keeps them as proposals of this run, which the report lists
//! and which never reach the annotation sidecar without the user. Lookups see
//! the proposals first and then the user's own names and comments, so a
//! module reads what it wrote and what the user named before.

use hiewbie_core::annotations::{
    AnnotationValue, MAX_ANNOTATION_TEXT, MAX_ANNOTATIONS, MAX_COLOR_MARKS, MarkColor,
};
use hiewbie_hem::abi::{names, status};

/// The longest range one ColorMarker call colors.
pub(crate) const MAX_COLOR_LENGTH: u32 = 0x00FF_FFFF;

/// A name or a comment the module proposes, at a file offset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Label {
    pub(crate) offset: u64,
    /// The local address the module gave, when it added the label by one.
    pub(crate) local: Option<u64>,
    pub(crate) comment: bool,
    pub(crate) text: String,
}

/// A colored range the module proposes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Colored {
    pub(crate) offset: u64,
    pub(crate) length: u32,
    /// The console attribute the module gave: background in the high
    /// nibble, text in the low one.
    pub(crate) attribute: u8,
    pub(crate) color: MarkColor,
}

/// A name or comment the user has, as lookups see it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Existing {
    pub(crate) offset: u64,
    pub(crate) comment: bool,
    pub(crate) text: String,
}

impl Existing {
    /// The user's names and comments from the editor's annotations.
    pub(crate) fn from_values<'a>(
        entries: impl Iterator<Item = (u64, &'a AnnotationValue)>,
    ) -> Vec<Self> {
        entries
            .filter_map(|(offset, value)| match value {
                AnnotationValue::Name(text) => Some(Self {
                    offset,
                    comment: false,
                    text: text.clone(),
                }),
                AnnotationValue::Comment(text) => Some(Self {
                    offset,
                    comment: true,
                    text: text.clone(),
                }),
                AnnotationValue::Color(_) => None,
            })
            .collect()
    }
}

/// The answer to one Names call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Answer {
    pub(crate) status: i32,
    pub(crate) text: String,
    /// For FIND_NAME: the offset, and whether it is a local address.
    pub(crate) found: Option<(u64, bool)>,
}

impl Answer {
    fn status(status: i32) -> Self {
        Self {
            status,
            text: String::new(),
            found: None,
        }
    }
}

/// One Names call, with its local address already turned into a file offset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Call<'a> {
    pub(crate) function: i32,
    /// The file offset the call names: the global offset, or the local one
    /// after conversion. `None` when a local address maps to no file byte.
    pub(crate) offset: Option<u64>,
    /// The local address, for the calls that take one.
    pub(crate) local: Option<u64>,
    pub(crate) comment: bool,
    pub(crate) text: &'a str,
}

/// What the module proposes during one run.
#[derive(Debug, Default)]
pub(crate) struct Labels {
    pub(crate) labels: Vec<Label>,
    pub(crate) colors: Vec<Colored>,
    /// Why calls were refused, for the report.
    pub(crate) refused: Vec<String>,
}

impl Labels {
    /// Serves one Names call against the proposals and the user's entries.
    /// `length` is the document length; `to_local` gives the local address of
    /// a file offset, which tells local user names from global ones.
    pub(crate) fn names(
        &mut self,
        call: &Call<'_>,
        length: u64,
        existing: &[Existing],
        to_local: impl Fn(u64) -> Option<u64>,
    ) -> Answer {
        match call.function {
            names::ADD_GLOBAL | names::ADD_LOCAL => self.add(call, length),
            names::DELETE_GLOBAL | names::DELETE_LOCAL => {
                let Some(offset) = call.offset else {
                    return Answer::status(status::ERROR);
                };
                let before = self.labels.len();
                self.labels
                    .retain(|label| label.offset != offset || label.comment != call.comment);
                if self.labels.len() < before {
                    Answer::status(status::OK)
                } else if existing
                    .iter()
                    .any(|entry| entry.offset == offset && entry.comment == call.comment)
                {
                    self.refused
                        .push(format!("kept your {} at {offset:X}", kind(call.comment)));
                    Answer::status(status::ERROR)
                } else {
                    Answer::status(status::ERROR)
                }
            }
            names::DELETE_NAME => {
                let before = self.labels.len();
                self.labels
                    .retain(|label| label.comment || label.text != call.text);
                Answer::status(if self.labels.len() < before {
                    status::OK
                } else {
                    status::ERROR
                })
            }
            names::CLEAR => {
                // The user's entries stay: only what this run proposed goes.
                self.labels.clear();
                Answer::status(status::OK)
            }
            names::COUNT_LOCAL | names::COUNT_GLOBAL | names::COUNT_NAME => {
                // A name is local or global as FIND_NAME reports it.
                let counted = |local: bool| match call.function {
                    names::COUNT_LOCAL => local,
                    names::COUNT_GLOBAL => !local,
                    _ => true,
                };
                let proposed = self
                    .labels
                    .iter()
                    .filter(|label| !label.comment && counted(label.local.is_some()))
                    .count();
                let users = existing
                    .iter()
                    .filter(|entry| {
                        !entry.comment
                            && !self
                                .labels
                                .iter()
                                .any(|label| !label.comment && label.offset == entry.offset)
                            && counted(user_local(&to_local, entry.offset).is_some())
                    })
                    .count();
                let count = proposed.saturating_add(users);
                Answer::status(i32::try_from(count).unwrap_or(i32::MAX))
            }
            names::GET_GLOBAL | names::GET_LOCAL => {
                let Some(offset) = call.offset else {
                    return Answer::status(status::ERROR);
                };
                let text = self
                    .labels
                    .iter()
                    .rev()
                    .find(|label| label.offset == offset && label.comment == call.comment)
                    .map(|label| label.text.clone())
                    .or_else(|| {
                        existing
                            .iter()
                            .find(|entry| entry.offset == offset && entry.comment == call.comment)
                            .map(|entry| entry.text.clone())
                    });
                match text {
                    Some(text) => Answer {
                        status: status::OK,
                        text,
                        found: None,
                    },
                    None => Answer::status(status::ERROR),
                }
            }
            names::FIND_NAME => {
                let proposed = self
                    .labels
                    .iter()
                    .rev()
                    .find(|label| !label.comment && label.text == call.text)
                    .map(|label| match label.local {
                        Some(local) => (local, true),
                        None => (label.offset, false),
                    });
                let found = proposed.or_else(|| {
                    existing
                        .iter()
                        .find(|entry| !entry.comment && entry.text == call.text)
                        .map(|entry| match user_local(&to_local, entry.offset) {
                            Some(local) => (local, true),
                            None => (entry.offset, false),
                        })
                });
                match found {
                    Some(found) => Answer {
                        status: status::OK,
                        text: String::new(),
                        found: Some(found),
                    },
                    None => Answer::status(status::ERROR),
                }
            }
            _ => Answer::status(status::PARAMETER_INVALID),
        }
    }

    fn add(&mut self, call: &Call<'_>, length: u64) -> Answer {
        let Some(offset) = call.offset.filter(|&offset| offset < length) else {
            return Answer::status(status::ERROR);
        };
        let text = call.text.trim_end();
        if text.is_empty() || text.len() > MAX_ANNOTATION_TEXT || text.chars().any(char::is_control)
        {
            self.refused.push(format!(
                "refused a {} at {offset:X}: empty, longer than {MAX_ANNOTATION_TEXT} bytes or with control characters",
                kind(call.comment)
            ));
            return Answer::status(status::PARAMETER_INVALID);
        }
        // One name and one comment per byte, as in the annotation list.
        self.labels
            .retain(|label| label.offset != offset || label.comment != call.comment);
        if self.labels.len() >= MAX_ANNOTATIONS {
            self.refused
                .push(format!("refused names past {MAX_ANNOTATIONS} entries"));
            return Answer::status(status::ERROR);
        }
        self.labels.push(Label {
            offset,
            local: (call.function == names::ADD_LOCAL)
                .then_some(call.local)
                .flatten(),
            comment: call.comment,
            text: text.to_owned(),
        });
        Answer::status(status::OK)
    }

    /// Serves one ColorMarker call. A length of zero removes the color that
    /// starts at the offset.
    pub(crate) fn color(&mut self, offset: u64, length: u32, attribute: u8, document: u64) -> i32 {
        if length == 0 {
            let before = self.colors.len();
            self.colors.retain(|colored| colored.offset != offset);
            return if self.colors.len() < before {
                status::OK
            } else {
                status::ERROR
            };
        }
        let end = offset.checked_add(u64::from(length));
        if length > MAX_COLOR_LENGTH || end.is_none_or(|end| end > document) {
            self.refused.push(format!(
                "refused a color at {offset:X}+{length:X} outside the file"
            ));
            return status::PARAMETER_INVALID;
        }
        self.colors.retain(|colored| colored.offset != offset);
        if self.colors.len() >= MAX_COLOR_MARKS {
            self.refused
                .push(format!("refused colors past {MAX_COLOR_MARKS} ranges"));
            return status::ERROR;
        }
        self.colors.push(Colored {
            offset,
            length,
            attribute,
            color: mark_color(attribute),
        });
        status::OK
    }
}

/// The local address of a user's name, when the editor gives its offset one
/// of its own: such a name is local, and any other is global.
fn user_local(to_local: impl Fn(u64) -> Option<u64>, offset: u64) -> Option<u64> {
    to_local(offset).filter(|&local| local != offset)
}

fn kind(comment: bool) -> &'static str {
    if comment { "comment" } else { "name" }
}

/// The mark color nearest to the background of a console attribute.
/// hiewbie marks ranges in four colors; neutral backgrounds (black, grays and
/// white) take yellow, the default highlight.
#[must_use]
pub(crate) fn mark_color(attribute: u8) -> MarkColor {
    match attribute >> 4 {
        0x1 | 0x3 | 0x9 | 0xB => MarkColor::Cyan,
        0x2 | 0xA => MarkColor::Green,
        0x4 | 0x5 | 0xC | 0xD => MarkColor::Magenta,
        _ => MarkColor::Yellow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(function: i32, offset: Option<u64>, comment: bool, text: &str) -> Call<'_> {
        Call {
            function,
            offset,
            local: None,
            comment,
            text,
        }
    }

    #[test]
    fn names_and_comments_are_added_read_found_and_deleted() {
        let mut labels = Labels::default();
        let user = [Existing {
            offset: 0x20,
            comment: false,
            text: "user".into(),
        }];
        let none = |_| None;
        let add = call(names::ADD_GLOBAL, Some(0x10), false, "entry  ");
        assert_eq!(labels.names(&add, 0x100, &user, none).status, status::OK);
        let note = call(names::ADD_GLOBAL, Some(0x10), true, "a comment");
        assert_eq!(labels.names(&note, 0x100, &user, none).status, status::OK);
        let get = call(names::GET_GLOBAL, Some(0x10), false, "");
        assert_eq!(labels.names(&get, 0x100, &user, none).text, "entry");
        let get = call(names::GET_GLOBAL, Some(0x20), false, "");
        assert_eq!(labels.names(&get, 0x100, &user, none).text, "user");
        let find = call(names::FIND_NAME, None, false, "user");
        assert_eq!(
            labels
                .names(&find, 0x100, &user, |offset| Some(offset + 0x1000))
                .found,
            Some((0x1020, true))
        );
        let count = call(names::COUNT_GLOBAL, None, false, "");
        assert_eq!(labels.names(&count, 0x100, &user, none).status, 2);
        // The user's name stays.
        let delete = call(names::DELETE_GLOBAL, Some(0x20), false, "");
        assert_eq!(
            labels.names(&delete, 0x100, &user, none).status,
            status::ERROR
        );
        assert_eq!(labels.refused, ["kept your name at 20"]);
        let delete = call(names::DELETE_GLOBAL, Some(0x10), true, "");
        assert_eq!(labels.names(&delete, 0x100, &user, none).status, status::OK);
        let delete = call(names::DELETE_NAME, None, false, "entry");
        assert_eq!(labels.names(&delete, 0x100, &user, none).status, status::OK);
        assert!(labels.labels.is_empty());
    }

    #[test]
    fn name_counts_tell_local_and_global_names_apart() {
        let mut labels = Labels::default();
        // The user's name at 20 has a local address of its own; the one at
        // 30 does not.
        let user = [
            Existing {
                offset: 0x20,
                comment: false,
                text: "near".into(),
            },
            Existing {
                offset: 0x30,
                comment: false,
                text: "far".into(),
            },
        ];
        let to_local = |offset| {
            Some(if offset == 0x30 {
                offset
            } else {
                offset + 0x1000
            })
        };
        for (function, offset, local, comment, text) in [
            (names::ADD_GLOBAL, 0x10, None, false, "first"),
            (names::ADD_GLOBAL, 0x11, None, false, "second"),
            (names::ADD_LOCAL, 0x12, Some(0x1012), false, "third"),
            (names::ADD_GLOBAL, 0x10, None, true, "a comment"),
            (
                names::ADD_LOCAL,
                0x12,
                Some(0x1012),
                true,
                "a local comment",
            ),
        ] {
            let add = Call {
                function,
                offset: Some(offset),
                local,
                comment,
                text,
            };
            assert_eq!(
                labels.names(&add, 0x100, &user, to_local).status,
                status::OK
            );
        }
        let mut count = |function| {
            labels
                .names(&call(function, None, false, ""), 0x100, &user, to_local)
                .status
        };
        assert_eq!(count(names::COUNT_LOCAL), 2);
        assert_eq!(count(names::COUNT_GLOBAL), 3);
        assert_eq!(count(names::COUNT_NAME), 5);
        // A global proposal at 20 takes the place of the user's local name.
        let over = call(names::ADD_GLOBAL, Some(0x20), false, "over");
        assert_eq!(
            labels.names(&over, 0x100, &user, to_local).status,
            status::OK
        );
        let mut count = |function| {
            labels
                .names(&call(function, None, false, ""), 0x100, &user, to_local)
                .status
        };
        assert_eq!(count(names::COUNT_LOCAL), 1);
        assert_eq!(count(names::COUNT_GLOBAL), 4);
        assert_eq!(count(names::COUNT_NAME), 5);
    }

    #[test]
    fn invalid_names_offsets_and_colors_are_refused() {
        let mut labels = Labels::default();
        let none = |_| None;
        let past = call(names::ADD_GLOBAL, Some(0x100), false, "x");
        assert_eq!(labels.names(&past, 0x100, &[], none).status, status::ERROR);
        let unmapped = call(names::ADD_LOCAL, None, false, "x");
        assert_eq!(
            labels.names(&unmapped, 0x100, &[], none).status,
            status::ERROR
        );
        let long = "x".repeat(MAX_ANNOTATION_TEXT + 1);
        let long = call(names::ADD_GLOBAL, Some(1), false, &long);
        assert_eq!(
            labels.names(&long, 0x100, &[], none).status,
            status::PARAMETER_INVALID
        );
        let control = call(names::ADD_GLOBAL, Some(1), true, "a\u{7}b");
        assert_eq!(
            labels.names(&control, 0x100, &[], none).status,
            status::PARAMETER_INVALID
        );
        assert_eq!(
            labels.color(0xF0, 0x20, 0x1F, 0x100),
            status::PARAMETER_INVALID
        );
        assert_eq!(
            labels.color(0, MAX_COLOR_LENGTH + 1, 0x1F, u64::MAX),
            status::PARAMETER_INVALID
        );
        assert_eq!(
            labels.color(u64::MAX, 2, 0x1F, u64::MAX),
            status::PARAMETER_INVALID
        );
        assert_eq!(labels.color(0x10, 0, 0x1F, 0x100), status::ERROR);
        assert!(labels.labels.is_empty() && labels.colors.is_empty());
    }

    #[test]
    fn colors_replace_at_the_same_offset_and_map_by_background() {
        let mut labels = Labels::default();
        assert_eq!(labels.color(0x10, 4, 0xF9, 0x100), status::OK);
        assert_eq!(labels.color(0x20, 4, 0x9F, 0x100), status::OK);
        assert_eq!(labels.color(0x10, 8, 0x2E, 0x100), status::OK);
        assert_eq!(labels.colors.len(), 2);
        assert_eq!(labels.colors[1].length, 8);
        assert_eq!(labels.colors[1].color, MarkColor::Green);
        // kiewtai alternates white and light blue backgrounds.
        assert_eq!(mark_color(0xF9), MarkColor::Yellow);
        assert_eq!(mark_color(0x9F), MarkColor::Cyan);
        assert_eq!(mark_color(0x5F), MarkColor::Magenta);
        assert_eq!(labels.color(0x20, 0, 0, 0x100), status::OK);
        assert_eq!(labels.colors.len(), 1);
    }
}
