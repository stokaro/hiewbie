//! A read-only child suspends the complete parent, including its HXE list.

use super::{ByteSource, Editor, FileNavigation, Ui, UiAction};

impl<S: ByteSource> Ui<S> {
    pub(super) fn enter_member(&mut self, editor: Editor<S>) {
        let Some(origin) = editor.member_origin() else {
            return;
        };
        let mut next = Self::new_inner(editor, origin.label().into(), true);
        next.source_label = Some(origin.caption());
        next.source_path.clear();
        next.annotation_visit.checked = true;
        next.state_enabled = false;
        next.code_colors = self.code_colors;
        next.theme = self.theme;
        next.profile_layout = self.profile_layout;
        next.hex_rows = self.hex_rows;
        next.inspector_enabled = self.inspector_enabled;
        next.later_keys = self.later_keys;
        next.profile_text = self.profile_text;
        next.text.encoding.copy_tables_from(&self.text.encoding);
        next.text.set_profile(next.profile_text);
        next.code_opcode_bytes = self.code_opcode_bytes;
        next.symbolic_operands = self.symbolic_operands;
        next.undecorated_exports = self.undecorated_exports;
        next.control_digits_differ = self.control_digits_differ;
        next.alert_sound = self.alert_sound;
        next.cooperative_analysis = self.cooperative_analysis;
        // Share validated modules, never guest instances, retained results,
        // grants for external effects, decoder choices or file paths.
        next.extensions = self.extensions.clone();
        next.extension_plugins = self
            .extension_plugins
            .iter()
            .map(super::extensions::LoadedPlugin::for_member)
            .collect();
        next.install_contributions();
        let parent = std::mem::replace(self, next);
        self.member_parent = Some(Box::new(parent));
    }

    pub(super) fn return_from_member(&mut self) {
        if let Some(parent) = self.member_parent.take() {
            *self = *parent;
        }
    }

    pub(super) fn handle_member_action(&mut self, action: &UiAction) -> bool {
        match action {
            UiAction::Continue
            | UiAction::CaptureScreen
            | UiAction::CaptureEditorScreen
            | UiAction::SaveScreen
            | UiAction::SaveStrings
            | UiAction::SaveExtensionOutput { .. } => return false,
            UiAction::Exit
            | UiAction::ExitKeepTimestamp
            | UiAction::NavigateFile(FileNavigation::Close) => {
                self.return_from_member();
            }
            _ => self.notice("Return to the parent file with Backspace first"),
        }
        true
    }
}
