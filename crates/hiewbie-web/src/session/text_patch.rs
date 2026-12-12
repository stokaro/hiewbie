use hiewbie_core::encoding::{IsoPatchDraft, IsoPatchPreview, IsoPatchProgress};
use hiewbie_core::{ByteSource, Command, Error, ViewMode};
use serde::Serialize;

use super::{Session, hex_bytes};
use crate::text::TextEncoding;

const STALE: Error = Error::Unavailable("The Text patch review expired. Prepare a new preview.");

pub(super) struct TextPatch {
    pub(super) ticket: u32,
    progress: TextPatchProgress,
}

enum TextPatchProgress {
    Preparing {
        draft: Box<IsoPatchDraft>,
        status: String,
    },
    Ready(IsoPatchPreview),
    Failed(String),
}

#[derive(Debug, Serialize)]
pub(super) struct TextPatchFrame {
    ticket: u32,
    #[serde(flatten)]
    state: PatchFrameState,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum PatchFrameState {
    Preparing {
        status: String,
    },
    Ready {
        offset: String,
        length: String,
        bytes: String,
        transitions: Vec<String>,
        delta: String,
    },
    Failed {
        status: String,
    },
}

impl TextPatch {
    pub(super) fn frame(&self) -> TextPatchFrame {
        let state = match &self.progress {
            TextPatchProgress::Preparing { status, .. } => PatchFrameState::Preparing {
                status: status.clone(),
            },
            TextPatchProgress::Ready(preview) => PatchFrameState::Ready {
                offset: format!("{:016X}", preview.range().offset.get()),
                length: format!("{:X}", preview.range().len),
                bytes: hex_bytes(preview.bytes()),
                transitions: preview
                    .transitions()
                    .iter()
                    .map(|transition| {
                        format!(
                            "+{:X}  {}",
                            transition.replacement_offset,
                            hex_bytes(&transition.designation)
                        )
                    })
                    .collect(),
                delta: format!("{:+}", preview.length_change()),
            },
            TextPatchProgress::Failed(status) => PatchFrameState::Failed {
                status: status.clone(),
            },
        };
        TextPatchFrame {
            ticket: self.ticket,
            state,
        }
    }

    pub(super) fn is_preparing(&self) -> bool {
        matches!(self.progress, TextPatchProgress::Preparing { .. })
    }
}

impl<S: ByteSource> Session<S> {
    pub(super) fn prepare_text_patch(
        &mut self,
        ticket: u32,
        offset: &str,
        length: &str,
        input: String,
    ) -> Result<(), Error> {
        if self.editor.is_read_only() {
            return Err(Error::ReadOnly);
        }
        let options = self.active_text_options();
        let TextEncoding::Native(id) = options.encoding else {
            return Err(Error::Unavailable("Select ISO-2022-JP in Text first"));
        };
        if self.editor.mode() != ViewMode::Text || self.editor.is_searching() {
            return Err(Error::Unavailable("Select ISO-2022-JP in Text first"));
        }
        let range = IsoPatchDraft::parse_range(offset, length)?;
        let draft = IsoPatchDraft::begin(self.editor.document(), id, range, input)?;
        self.text_patch = Some(TextPatch {
            ticket,
            progress: TextPatchProgress::Preparing {
                draft: Box::new(draft),
                status: "Checking decoder context".into(),
            },
        });
        Ok(())
    }

    pub(super) fn step_text_patch(&mut self, ticket: u32) {
        let Some(patch) = self
            .text_patch
            .as_mut()
            .filter(|patch| patch.ticket == ticket)
        else {
            return;
        };
        let TextPatchProgress::Preparing { draft, status } = &mut patch.progress else {
            return;
        };
        match draft.step(self.editor.document_mut(), 16 * 1024) {
            Ok(IsoPatchProgress::Indexing(position)) => {
                *status = format!(
                    "Indexing decoder context · {:X} / {:X}",
                    position.indexed_until, position.target
                );
            }
            Ok(IsoPatchProgress::Reading { read, total }) => {
                *status = format!("Reading source context · {read} / {total} bytes");
            }
            Ok(IsoPatchProgress::Ready(preview)) => {
                patch.progress = TextPatchProgress::Ready(preview)
            }
            Err(error) => patch.progress = TextPatchProgress::Failed(error.to_string()),
        }
    }

    pub(super) fn apply_text_patch(&mut self, ticket: u32) -> Result<(), Error> {
        if self.text_patch.as_ref().is_none_or(|patch| {
            patch.ticket != ticket || !matches!(patch.progress, TextPatchProgress::Ready(_))
        }) {
            return Err(STALE);
        }
        let Some(TextPatch {
            progress: TextPatchProgress::Ready(preview),
            ..
        }) = self.text_patch.take()
        else {
            return Err(STALE);
        };
        let opened = !self.editor.is_editing();
        if opened {
            self.capture_viewport();
            self.editor.dispatch(Command::BeginEdit)?;
            self.text_edit_encoding = Some(self.text_options.encoding);
        }
        let result = self.editor.stage_iso_text_patch(&preview);
        if opened && !matches!(result, Ok(true)) {
            self.dispatch(Command::DiscardEdit)?;
        }
        self.status = if result? {
            "Text patch staged · Undo or save as usual".into()
        } else {
            "The reviewed bytes already match the document".into()
        };
        Ok(())
    }
}
