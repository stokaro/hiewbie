use hiewbie_core::formats::FileRange;
use hiewbie_core::transform::{
    MAX_TRANSFORM_SOURCE, TRANSFORM_REGISTERS, TransformDirection, TransformProgram,
    TransformSource, TransformWidth, instruction_lines,
};
use hiewbie_core::{ByteSource, Command, Effect, Error, FileOffset, TransformAction, ViewControl};
use serde::{Deserialize, Serialize};

use super::Session;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct CryptDraft {
    source: String,
    width: usize,
    backward: bool,
}

impl From<&TransformSource> for CryptDraft {
    fn from(settings: &TransformSource) -> Self {
        Self {
            source: settings.source.clone(),
            width: settings.width.bytes(),
            backward: settings.direction == TransformDirection::Backward,
        }
    }
}

impl CryptDraft {
    fn settings(self) -> Result<TransformSource, Error> {
        let width = TransformWidth::ALL
            .into_iter()
            .find(|width| width.bytes() == self.width)
            .ok_or(Error::Unavailable("Choose a supported Crypt width"))?;
        let source = validated_text(&self.source)?;
        if !source.trim().is_empty() {
            TransformProgram::parse(&source)?;
        }
        Ok(TransformSource {
            source,
            width,
            direction: if self.backward {
                TransformDirection::Backward
            } else {
                TransformDirection::Forward
            },
        })
    }
}

fn validated_text(input: &str) -> Result<String, Error> {
    let source = input.replace("\r\n", "\n");
    if source.len() > MAX_TRANSFORM_SOURCE {
        return Err(Error::Unavailable("Crypt source exceeds 16 KiB"));
    }
    if source
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
    {
        return Err(Error::Unavailable(
            "Crypt source contains a control character",
        ));
    }
    Ok(source)
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CryptControl {
    Inspect,
    Trace,
    Next,
    Previous,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct TraceFrame {
    lines: Vec<usize>,
    arrow: usize,
    registers: [String; 16],
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
#[serde(rename_all = "snake_case")]
enum State {
    Draft,
    Scanning,
    Ready,
}

pub(super) struct CryptPanel {
    ticket: u32,
    action: TransformAction,
    range: Option<FileRange>,
    state: State,
    program_file: Option<String>,
    // Keep an incomplete draft separate from the last accepted settings.
    listing: Option<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct CryptFrame {
    ticket: u32,
    title: &'static str,
    state: State,
    offset: Option<String>,
    length: Option<String>,
    input_bytes: usize,
    output_preview: String,
    processed: usize,
    read_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    trace: Option<TraceFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_draft: Option<CryptDraft>,
    #[serde(skip_serializing_if = "Option::is_none")]
    program_file: Option<String>,
}

impl<S: ByteSource> Session<S> {
    pub(super) fn crypt_open(
        &mut self,
        ticket: u32,
        action: &str,
        draft: Option<CryptDraft>,
    ) -> Result<(), Error> {
        let action = match action {
            "block" => TransformAction::Block,
            "value" => TransformAction::Value,
            "settings" => TransformAction::Settings,
            _ => return Err(Error::Unavailable("Unknown Crypt workflow")),
        };
        let control = ViewControl::Crypt(action);
        let effect = self.editor.dispatch(Command::ViewControl(control))?;
        debug_assert_eq!(effect, Effect::ViewControl(control));
        let settings = draft.map(CryptDraft::settings).transpose()?;
        let width = settings.as_ref().unwrap_or(&self.crypt_settings).width;
        let range = self.editor.transform_range(action, width)?;
        self.editor.cancel_transform();
        if let Some(settings) = settings {
            self.crypt_settings = settings;
        }
        self.crypt_panel = Some(CryptPanel {
            ticket,
            action,
            range,
            state: State::Draft,
            program_file: None,
            listing: None,
        });
        self.crypt_changed_draft = true;
        if action == TransformAction::Value && !self.crypt_settings.source.trim().is_empty() {
            let range = range.ok_or(Error::Unavailable("No current Crypt range"))?;
            self.run_crypt(ticket, range)?;
        }
        Ok(())
    }

    pub(super) fn crypt_run(
        &mut self,
        ticket: u32,
        draft: CryptDraft,
        offset: &str,
        length: &str,
    ) -> Result<(), Error> {
        self.crypt_panel_mut(ticket, State::Draft)?;
        self.crypt_settings = draft.settings()?;
        let offset =
            hiewbie_core::parse_goto(offset, FileOffset::new(0), self.editor.document().len())
                .map_err(|error| Error::Analysis(error.to_string()))?;
        let len = hiewbie_core::parse_virtual_address(length)
            .map_err(|error| Error::Analysis(error.to_string()))?
            .get();
        self.run_crypt(ticket, FileRange { offset, len })
    }

    fn run_crypt(&mut self, ticket: u32, range: FileRange) -> Result<(), Error> {
        let action = self.crypt_panel_mut(ticket, State::Draft)?.action;
        let settings = &self.crypt_settings;
        self.editor.start_transform(
            action,
            range,
            TransformProgram::parse(&settings.source)?,
            settings.width,
            settings.direction,
        )?;
        let panel = self.crypt_panel_mut(ticket, State::Draft)?;
        panel.state = State::Scanning;
        panel.listing = None;
        panel.range = Some(range);
        self.status = "Running Crypt preview · Esc cancels".into();
        Ok(())
    }

    pub(super) fn crypt_load(&mut self, ticket: u32, input: &str) -> Result<(), Error> {
        let panel = self.crypt_panel_mut(ticket, State::Draft)?;
        let settings = TransformSource::load(input)?;
        panel.listing = None;
        self.crypt_settings = settings;
        self.editor.reset_transform();
        self.crypt_changed_draft = true;
        Ok(())
    }

    pub(super) fn crypt_store(&mut self, ticket: u32, draft: CryptDraft) -> Result<(), Error> {
        self.crypt_panel_mut(ticket, State::Draft)?;
        let settings = draft.settings()?;
        let payload = settings.store()?;
        self.crypt_settings = settings;
        self.crypt_panel_mut(ticket, State::Draft)?.program_file = Some(payload);
        Ok(())
    }

    pub(super) fn crypt_save_settings(
        &mut self,
        ticket: u32,
        draft: CryptDraft,
    ) -> Result<(), Error> {
        if self.crypt_panel_mut(ticket, State::Draft)?.action != TransformAction::Settings {
            return Err(Error::Unavailable("Open CrySet to save Crypt settings"));
        }
        self.crypt_settings = draft.settings()?;
        self.crypt_panel = None;
        self.status = "Crypt settings saved".into();
        Ok(())
    }

    pub(super) fn crypt_clear(&mut self, ticket: u32, program: bool) -> Result<(), Error> {
        let panel = self.crypt_panel_mut(ticket, State::Draft)?;
        if program {
            panel.listing = None;
            self.crypt_settings.source.clear();
            self.editor.reset_transform();
            self.crypt_changed_draft = true;
        } else {
            self.editor.clear_transform_registers();
        }
        Ok(())
    }

    pub(super) fn crypt_control(
        &mut self,
        ticket: u32,
        command: CryptControl,
        source: String,
    ) -> Result<(), Error> {
        self.crypt_panel_mut(ticket, State::Draft)?;
        let source = validated_text(&source)?;
        match command {
            CryptControl::Inspect => {}
            CryptControl::Next => self.editor.next_transform_start(&source),
            CryptControl::Previous => self.editor.previous_transform_start(&source),
            CryptControl::Trace => {
                let program = TransformProgram::parse(&source)?;
                self.editor.trace_transform(&program)?;
            }
        }
        self.crypt_panel_mut(ticket, State::Draft)?.listing = Some(source);
        Ok(())
    }

    pub(super) fn crypt_step(&mut self, ticket: u32) -> Result<(), Error> {
        let Some(panel) = &self.crypt_panel else {
            return Ok(());
        };
        if panel.ticket != ticket || panel.state != State::Scanning {
            return Ok(());
        }
        match self.editor.advance_transform() {
            Ok(false) => Ok(()),
            Ok(true) => {
                self.crypt_panel_mut(ticket, State::Scanning)?.state = State::Ready;
                self.status = "Crypt preview ready".into();
                Ok(())
            }
            Err(error) => {
                self.crypt_panel_mut(ticket, State::Scanning)?.state = State::Draft;
                Err(error)
            }
        }
    }

    pub(super) fn crypt_apply(&mut self, ticket: u32) -> Result<(), Error> {
        self.crypt_panel_mut(ticket, State::Ready)?;
        self.editor.apply_transform()?;
        self.crypt_panel = None;
        self.low_nibble = false;
        self.status = "Crypt applied to pending edits".into();
        Ok(())
    }

    pub(super) fn crypt_cancel(&mut self, close: bool) {
        self.editor.cancel_transform();
        if close {
            self.crypt_panel = None;
        } else if let Some(panel) = &mut self.crypt_panel {
            panel.state = State::Draft;
        }
        self.status = "Crypt preview canceled".into();
    }

    pub(crate) fn crypt_output(&self, ticket: u32) -> Option<&[u8]> {
        self.crypt_panel
            .as_ref()
            .filter(|panel| panel.ticket == ticket && panel.state == State::Ready)?;
        self.editor.transform_output()
    }

    fn crypt_panel_mut(&mut self, ticket: u32, state: State) -> Result<&mut CryptPanel, Error> {
        self.crypt_panel
            .as_mut()
            .filter(|panel| panel.ticket == ticket && panel.state == state)
            .ok_or(Error::Unavailable(
                "Crypt dialog changed; reopen the command",
            ))
    }

    pub(super) fn crypt_frame(&mut self) -> Option<CryptFrame> {
        let panel = self.crypt_panel.as_mut()?;
        let trace = (panel.state == State::Draft).then(|| {
            let source = panel
                .listing
                .as_deref()
                .unwrap_or(&self.crypt_settings.source);
            let values = self.editor.transform_registers();
            TraceFrame {
                lines: instruction_lines(source).collect(),
                arrow: self.editor.transform_start_line(source),
                registers: TRANSFORM_REGISTERS.map(|(name, index)| {
                    let value = values[index];
                    format!("{name:<3}={:08X}`{:08X}", value >> 32, value & 0xFFFF_FFFF)
                }),
            }
        });
        let (processed, input_bytes) = self.editor.transform_progress().unwrap_or_default();
        let output_preview = self
            .editor
            .transform_output()
            .map(|bytes| {
                bytes
                    .iter()
                    .take(24)
                    .map(|byte| format!("{byte:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        Some(CryptFrame {
            ticket: panel.ticket,
            title: match panel.action {
                TransformAction::Block => "CryBlk",
                TransformAction::Value => "Crypt",
                TransformAction::Settings => "CrySet",
            },
            state: panel.state,
            offset: panel.range.map(|range| format!("{:X}", range.offset.get())),
            length: panel.range.map(|range| format!("{:X}", range.len)),
            input_bytes,
            output_preview,
            processed,
            read_only: self.editor.is_read_only(),
            trace,
            changed_draft: std::mem::take(&mut self.crypt_changed_draft)
                .then(|| CryptDraft::from(&self.crypt_settings)),
            program_file: panel.program_file.take(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::{Document, Editor, MemorySource, ViewMode};

    fn session(input: &[u8], read_only: bool) -> Session<MemorySource> {
        let mut session = Session::new(MemorySource::new(input.to_vec()));
        session.editor = Editor::new(Document::new(MemorySource::new(input.to_vec())), read_only);
        session
            .editor
            .dispatch(Command::SetMode(ViewMode::Hex))
            .unwrap();
        session
    }

    fn mark(session: &mut Session<MemorySource>, last: u64) {
        session.editor.dispatch(Command::ToggleBlock).unwrap();
        session
            .editor
            .dispatch(Command::Goto(FileOffset::new(last)))
            .unwrap();
        session.editor.dispatch(Command::ToggleBlock).unwrap();
    }

    fn draft(source: &str) -> CryptDraft {
        CryptDraft {
            source: source.into(),
            width: 1,
            backward: false,
        }
    }

    fn run(session: &mut Session<MemorySource>, ticket: u32) {
        while session.crypt_frame().unwrap().state == State::Scanning {
            session.crypt_step(ticket).unwrap();
        }
    }

    fn bytes(session: &mut Session<MemorySource>) -> [u8; 4] {
        let mut bytes = [0; 4];
        session
            .editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        bytes
    }

    #[test]
    fn crypt_trace_uses_instruction_numbers_and_never_touches_the_input() {
        let input = [0x71, 0x72, 0x73, 0x74];
        let mut session = session(&input, true);
        mark(&mut session, 3);
        session.crypt_open(7, "block", None).unwrap();
        let source = "; note\nADD BL,1\n\nXOR AL,55 ; toggle\nLOOP 2";
        let mut control = |command| {
            session.crypt_control(7, command, source.into()).unwrap();
            session.crypt_frame().unwrap().trace.unwrap()
        };
        let initial = control(CryptControl::Inspect);
        assert_eq!(initial.lines, [1, 3, 4]);
        assert_eq!(initial.arrow, 1);
        assert_eq!(control(CryptControl::Next).arrow, 3);
        assert_eq!(control(CryptControl::Previous).arrow, 1);
        assert_eq!(control(CryptControl::Previous).arrow, 1);
        let traced = control(CryptControl::Trace);
        assert_eq!(traced.arrow, 3);
        assert_eq!(traced.registers[1], "rbx=00000000`00000001");
        let traced = control(CryptControl::Trace);
        assert_eq!(traced.arrow, 4);
        assert_eq!(traced.registers[0], "rax=00000000`00000055");
        assert_eq!(control(CryptControl::Next).arrow, 4);
        assert_eq!(control(CryptControl::Trace).arrow, 3);
        assert_eq!(
            control(CryptControl::Trace).registers[0],
            "rax=00000000`00000000"
        );
        assert_eq!(session.editor.cursor(), FileOffset::new(3));
        assert_eq!(bytes(&mut session), input);
        assert!(!session.dirty());
        assert!(session.crypt_output(7).is_none());
    }

    #[test]
    fn crypt_trace_rejects_stale_requests_and_preserves_a_failed_step() {
        let mut session = session(&[0xAA; 4], false);
        session.editor.dispatch(Command::BeginEdit).unwrap();
        session.crypt_open(8, "settings", None).unwrap();
        let source = "MOV AL,55\nDIV BL";
        for invalid in ["", "; comment\n\n", "JMP 1", "LOOP 2"] {
            assert!(
                session
                    .crypt_control(8, CryptControl::Trace, invalid.into())
                    .is_err()
            );
        }
        assert!(
            session
                .crypt_control(9, CryptControl::Trace, source.into())
                .is_err()
        );
        assert_eq!(session.editor.transform_start(), 0);
        session
            .crypt_control(8, CryptControl::Trace, source.into())
            .unwrap();
        let before = session.crypt_frame().unwrap().trace.unwrap();
        assert_eq!(before.arrow, 1);
        assert!(
            session
                .crypt_control(8, CryptControl::Trace, source.into())
                .is_err()
        );
        assert_eq!(session.crypt_frame().unwrap().trace.unwrap(), before);
        assert!(session.crypt_load(8, "bad header").is_err());
        assert_eq!(session.crypt_frame().unwrap().trace.unwrap(), before);
        session.crypt_clear(8, false).unwrap();
        assert_eq!(session.editor.transform_start(), 1);
        assert_eq!(session.editor.transform_registers(), [0; 16]);
        session
            .crypt_control(8, CryptControl::Trace, "MOV AL,2\nMOV AL,1".into())
            .unwrap();
        assert_eq!(session.editor.transform_registers()[0], 1);
        session
            .crypt_load(8, "[HiewCrypt 7.40]\r\n.Byte\r\n.Forward\r\nADD AL,1\r\n")
            .unwrap();
        assert_eq!(session.editor.transform_start(), 0);
        assert_eq!(session.editor.transform_registers(), [0; 16]);
        assert_eq!(session.crypt_frame().unwrap().trace.unwrap().lines, [0]);
        assert_eq!(bytes(&mut session), [0xAA; 4]);
        assert!(!session.dirty());
    }

    #[test]
    fn crypt_preview_starts_at_the_arrow_and_cannot_be_stepped_during_preview() {
        let mut session = session(&[0, 1, 2, 3], false);
        mark(&mut session, 3);
        session.crypt_open(3, "block", None).unwrap();
        let source = "ADD BL,1\nMOV AL,BL\nLOOP 1";
        session
            .crypt_control(3, CryptControl::Next, source.into())
            .unwrap();
        session.crypt_run(3, draft(source), "0", "4").unwrap();
        assert!(
            session
                .crypt_control(3, CryptControl::Trace, source.into())
                .is_err()
        );
        run(&mut session, 3);
        assert!(
            session
                .crypt_control(3, CryptControl::Previous, source.into())
                .is_err()
        );
        assert_eq!(session.crypt_output(3).unwrap(), &[0, 1, 2, 3]);
        session.crypt_cancel(false);
        assert_eq!(session.editor.transform_start(), 1);
        assert_eq!(session.editor.transform_registers(), [0; 16]);
        session.crypt_clear(3, true).unwrap();
        assert_eq!(session.editor.transform_start(), 0);
        assert!(
            session
                .crypt_frame()
                .unwrap()
                .trace
                .unwrap()
                .lines
                .is_empty()
        );
    }

    #[test]
    fn browser_crypt_preview_cancel_apply_and_history_share_one_transaction() {
        let input = [0x00, 0x55, 0xAA, 0x15];
        let expected = [0xBA, 0x10, 0x0F, 0x90];
        let program = "XOR AL,55\nROL AL,1\nADD AL,10\nLOOP 1";
        let mut session = session(&input, false);
        assert!(session.crypt_open(7, "block", None).is_err());
        mark(&mut session, 3);
        session.crypt_open(7, "block", None).unwrap();
        assert!(session.crypt_run(7, draft("JMP 1"), "0", "4").is_err());
        assert!(session.crypt_run(7, draft(program), "0", "10001").is_err());
        session.crypt_run(7, draft(program), "0", "4").unwrap();
        session.crypt_cancel(false);
        assert_eq!(bytes(&mut session), input);
        assert!(!session.dirty());
        session.crypt_run(7, draft(program), "0", "4").unwrap();
        run(&mut session, 7);
        assert_eq!(session.crypt_output(7).unwrap(), &expected);
        assert_eq!(bytes(&mut session), input);
        assert!(session.crypt_apply(8).is_err());
        session.crypt_apply(7).unwrap();
        assert_eq!(bytes(&mut session), expected);
        session.editor.dispatch(Command::Undo).unwrap();
        assert_eq!(bytes(&mut session), input);
        session.editor.dispatch(Command::Redo).unwrap();
        assert_eq!(bytes(&mut session), expected);
    }

    #[test]
    fn browser_crypt_configures_value_mode_and_validates_read_only_apply() {
        let input = [0; 4];
        let mut editor = session(&input, false);
        editor.editor.dispatch(Command::BeginEdit).unwrap();
        assert!(editor.crypt_open(1, "block", None).is_err());
        editor.crypt_open(1, "settings", None).unwrap();
        let program = "[HiewCrypt 7.40]\r\n.Byte\r\n.Forward\r\nADD AL,1\r\n";
        editor.crypt_load(1, program).unwrap();
        editor.crypt_store(1, draft("ADD AL,1")).unwrap();
        assert_eq!(
            editor.crypt_frame().unwrap().program_file.as_deref(),
            Some(program)
        );
        editor.crypt_save_settings(1, draft("ADD AL,1")).unwrap();
        editor.crypt_open(2, "value", None).unwrap();
        run(&mut editor, 2);
        editor.crypt_apply(2).unwrap();
        assert_eq!(editor.editor.cursor(), FileOffset::new(1));
        assert_eq!(bytes(&mut editor), [1, 0, 0, 0]);

        let mut read_only = session(&input, true);
        mark(&mut read_only, 3);
        read_only.crypt_open(3, "block", None).unwrap();
        read_only.crypt_run(3, draft("ADD AL,1"), "0", "4").unwrap();
        run(&mut read_only, 3);
        assert_eq!(read_only.crypt_output(3).unwrap(), &[1; 4]);
        assert!(matches!(read_only.crypt_apply(3), Err(Error::ReadOnly)));
        assert_eq!(bytes(&mut read_only), input);
        assert!(!read_only.dirty());
    }
}
