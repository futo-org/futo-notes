use super::{EditorSelectionChange, EditorSessionError, EditorUtf16Range, NativeEditorSession};
use futo_notes_editor::Revision;

#[uniffi::export]
impl NativeEditorSession {
    pub fn current_selection(&self) -> Result<EditorSelectionChange, EditorSessionError> {
        self.with_session(|session| Ok(session.current_selection().into()))
    }

    pub fn select_in_composition_utf16(
        &self,
        expected: u64,
        range: EditorUtf16Range,
    ) -> Result<(), EditorSessionError> {
        self.with_revision(expected, |session| {
            Ok(session.select_in_composition_utf16(Revision(expected), range.try_into()?)?)
        })
    }
}
