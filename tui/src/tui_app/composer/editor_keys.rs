use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::editor::ComposerEditor;

pub(crate) fn edit_draft(editor: &mut ComposerEditor, key: KeyEvent) -> bool {
    move_cursor(editor, key) || change_text(editor, key)
}

pub(crate) fn move_cursor(editor: &mut ComposerEditor, key: KeyEvent) -> bool {
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    let by_word = control || key.modifiers.contains(KeyModifiers::ALT);
    match key.code {
        KeyCode::Left if by_word => editor.move_word_left(),
        KeyCode::Right if by_word => editor.move_word_right(),
        KeyCode::Left => editor.move_left(),
        KeyCode::Right => editor.move_right(),
        KeyCode::Home if control => editor.set_cursor(0),
        KeyCode::End if control => editor.move_document_end(),
        _ => return false,
    }
    true
}

pub(crate) fn change_text(editor: &mut ComposerEditor, key: KeyEvent) -> bool {
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        change_text_with_control(editor, key)
    } else if key.modifiers.contains(KeyModifiers::ALT) {
        change_text_with_alt(editor, key.code)
    } else {
        change_text_with_plain_key(editor, key)
    }
}

fn change_text_with_control(editor: &mut ComposerEditor, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Backspace | KeyCode::Char('w') => editor.delete_word_back(),
        KeyCode::Char('h') => editor.backspace(),
        KeyCode::Delete => editor.delete_word_forward(),
        KeyCode::Char('z') if key.modifiers.contains(KeyModifiers::SHIFT) => editor.redo(),
        KeyCode::Char('z') => editor.undo(),
        KeyCode::Char('Z' | 'y') => editor.redo(),
        _ => return false,
    }
    true
}

fn change_text_with_alt(editor: &mut ComposerEditor, code: KeyCode) -> bool {
    match code {
        KeyCode::Backspace => editor.delete_word_back(),
        KeyCode::Delete | KeyCode::Char('d') => editor.delete_word_forward(),
        KeyCode::Enter => editor.insert_char('\n'),
        _ => return false,
    }
    true
}

fn change_text_with_plain_key(editor: &mut ComposerEditor, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => editor.insert_char('\n'),
        KeyCode::Backspace => editor.backspace(),
        KeyCode::Delete => editor.delete(),
        KeyCode::Char(character) => editor.insert_char(character),
        _ => return false,
    }
    true
}
