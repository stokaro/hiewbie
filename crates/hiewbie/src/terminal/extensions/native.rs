use std::path::{Path, PathBuf};

use hiewbie_core::{ByteSource, DocumentRevision};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
};

use crate::native_plugin::{Prepared, Run};

use super::{Dialog, ExtensionPicker, Info, Row, Ui, escaped_text, is_control_char, render};

pub(super) struct Module {
    pub(super) path: PathBuf,
    pub(super) offered: bool,
    pub(super) last_result: Option<String>,
}

impl Module {
    pub(super) fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

pub(super) struct Invocation {
    index: usize,
    stage: Stage,
}

enum Stage {
    Authorize {
        prepared: Prepared,
        path: String,
    },
    Running {
        run: Run,
        revision: DocumentRevision,
    },
}

impl Invocation {
    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        match &self.stage {
            Stage::Authorize { prepared, path } => render::render_question(
                frame,
                area,
                &[
                    "Run this Native SDK library once?",
                    "Native code runs with your OS permissions.",
                    render::visible_tail(path, area.width.saturating_sub(8).min(68)),
                    &format!("SHA-256 {}", prepared.digest),
                ],
            ),
            Stage::Running { .. } => {
                render::render_progress(frame, area, vec!["Running native extension".into()], true)
            }
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn register_native(&mut self, path: &Path) -> Result<Row, String> {
        let path = path.canonicalize().map_err(|error| error.to_string())?;
        if !path.is_file() {
            return Err("Expected a native library file".into());
        }
        let modules = &mut self.extension_discovery.native;
        if let Some(index) = modules.iter().position(|module| module.path == path) {
            modules[index].offered = true;
            return Ok(Row::Native(index));
        }
        let index = modules.len();
        modules.push(Module {
            path,
            offered: true,
            last_result: None,
        });
        Ok(Row::Native(index))
    }

    pub(super) fn ask_native(&mut self, picker: &mut ExtensionPicker, index: usize) {
        let module = &mut self.extension_discovery.native[index];
        if !module.offered {
            picker.error = Some("Not loaded. F10 loads it".into());
            return;
        }
        match Prepared::stage(&module.path) {
            Ok(prepared) => {
                picker.error = None;
                let path = escaped_text(&module.path.to_string_lossy());
                picker.native = Some(Box::new(Invocation {
                    index,
                    stage: Stage::Authorize { prepared, path },
                }));
            }
            Err(error) => {
                let error = escaped_text(&error);
                module.last_result = Some(error.clone());
                picker.error = Some(error);
            }
        }
    }

    pub(super) fn native_key(&mut self, picker: &mut ExtensionPicker, key: KeyEvent) {
        let Some(invocation) = picker.native.take() else {
            return;
        };
        let Invocation { index, stage } = *invocation;
        match stage {
            Stage::Authorize { prepared, .. }
                if matches!(key.code, KeyCode::Char('y' | 'Y'))
                    && (key.modifiers - KeyModifiers::SHIFT).is_empty() =>
            {
                match self.start_native(prepared) {
                    Ok(stage) => picker.native = Some(Box::new(Invocation { index, stage })),
                    Err(error) => self.native_failure(picker, index, error),
                }
            }
            Stage::Authorize { .. }
                if matches!(key.code, KeyCode::Char('n' | 'N') | KeyCode::Esc)
                    || is_control_char(key, 'c') =>
            {
                self.native_failure(picker, index, "Native execution declined".into())
            }
            Stage::Running { .. } if key.code == KeyCode::Esc || is_control_char(key, 'c') => {
                self.native_failure(picker, index, "Native execution canceled".into());
            }
            stage => picker.native = Some(Box::new(Invocation { index, stage })),
        }
    }

    fn start_native(&mut self, prepared: Prepared) -> Result<Stage, String> {
        let revision = self
            .editor
            .document()
            .revision()
            .map_err(|error| error.to_string())?;
        let run = prepared.start(&mut self.editor)?;
        Ok(Stage::Running { run, revision })
    }

    fn native_failure(&mut self, picker: &mut ExtensionPicker, index: usize, error: String) {
        let error = escaped_text(&error);
        self.extension_discovery.native[index].last_result = Some(error.clone());
        picker.error = Some(error);
    }

    pub(in super::super) fn step_native(&mut self) -> bool {
        let Some(Dialog::Extensions(picker)) = &mut self.dialog else {
            return false;
        };
        let Some(Invocation {
            index,
            stage: Stage::Running { run, revision },
        }) = picker.native.as_deref_mut()
        else {
            return false;
        };
        let result = match run.poll() {
            Ok(None) => return false,
            Ok(Some(report))
                if self
                    .editor
                    .document()
                    .revision()
                    .is_ok_and(|now| now == *revision) =>
            {
                Ok(report)
            }
            Ok(Some(_)) => Err("Native result is stale because the document changed".into()),
            Err(error) => Err(error),
        };
        let module = &mut self.extension_discovery.native[*index];
        picker.native = None;
        picker.clear_pointer();
        match result {
            Ok(report) => {
                module.last_result = Some("OK".into());
                picker.info = Some(Box::new(Info::new(
                    format!("{} · Native SDK", escaped_text(&module.name())),
                    report.lines().map(escaped_text).collect(),
                )));
            }
            Err(error) => {
                let error = escaped_text(&error);
                module.last_result = Some(error.clone());
                picker.error = Some(error);
            }
        }
        true
    }
}
