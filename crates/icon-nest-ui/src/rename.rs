//! UTF-16 text selection and IME composition.
use icon_nest_domain::{FenceId, ItemId};
use std::ops::Range;

pub(crate) fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

pub(crate) fn normalize_utf16_index(value: &str, index: usize) -> usize {
    let target = index.min(utf16_len(value));
    let mut units = 0;
    for character in value.chars() {
        let next = units + character.len_utf16();
        if next > target {
            break;
        }
        units = next;
    }
    units
}

pub(crate) fn utf16_to_byte_index(value: &str, index: usize) -> usize {
    let target = normalize_utf16_index(value, index);
    let mut units = 0;
    for (byte_index, character) in value.char_indices() {
        if units >= target {
            return byte_index;
        }
        units += character.len_utf16();
    }
    value.len()
}

pub(crate) fn byte_to_utf16_index(value: &str, index: usize) -> usize {
    let mut byte_index = index.min(value.len());
    while !value.is_char_boundary(byte_index) {
        byte_index = byte_index.saturating_sub(1);
    }
    utf16_len(&value[..byte_index])
}

pub(crate) fn previous_utf16_boundary(value: &str, index: usize) -> usize {
    let target = normalize_utf16_index(value, index);
    let mut units = 0;
    for character in value.chars() {
        let next = units + character.len_utf16();
        if next >= target {
            return units;
        }
        units = next;
    }
    units
}

pub(crate) fn next_utf16_boundary(value: &str, index: usize) -> usize {
    let target = normalize_utf16_index(value, index);
    let mut units = 0;
    for character in value.chars() {
        let next = units + character.len_utf16();
        if next > target {
            return next;
        }
        units = next;
    }
    units
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RenameTarget {
    Fence(FenceId),
    FenceIcon(FenceId),
    Item(ItemId),
}

#[derive(Debug, Clone)]
pub(crate) struct RenameDraft {
    pub(crate) target: RenameTarget,
    pub(crate) text: String,
    pub(crate) placeholder: String,
    pub(crate) replace_on_type: bool,
    pub(crate) is_new_fence: bool,
    pub(crate) anchor: usize,
    pub(crate) head: usize,
    pub(crate) marked_range: Option<Range<usize>>,
}

impl RenameDraft {
    pub(crate) fn new(
        target: RenameTarget,
        text: String,
        placeholder: String,
        replace_on_type: bool,
        is_new_fence: bool,
    ) -> Self {
        let end = utf16_len(&text);
        Self {
            target,
            text,
            placeholder,
            replace_on_type,
            is_new_fence,
            anchor: 0,
            head: end,
            marked_range: None,
        }
    }

    pub(crate) fn selected_range(&self) -> Range<usize> {
        let anchor = normalize_utf16_index(&self.text, self.anchor);
        let head = normalize_utf16_index(&self.text, self.head);
        anchor.min(head)..anchor.max(head)
    }

    pub(crate) fn set_selection(&mut self, start: usize, end: usize) {
        self.anchor = normalize_utf16_index(&self.text, start);
        self.head = normalize_utf16_index(&self.text, end);
    }

    pub(crate) fn set_caret(&mut self, index: usize) {
        let caret = normalize_utf16_index(&self.text, index);
        self.anchor = caret;
        self.head = caret;
        self.replace_on_type = false;
        self.marked_range = None;
    }

    pub(crate) fn replace(
        &mut self,
        requested_range: Option<Range<usize>>,
        replacement: &str,
        next_selection: Option<Range<usize>>,
        mark: bool,
    ) -> (bool, Range<usize>, Option<Range<usize>>) {
        let old_text = self.text.clone();
        let old_selection = self.selected_range();
        let old_marked = self.marked_range.clone();
        let max = utf16_len(&self.text);
        let all = 0..max;
        let requested = requested_range.map(|range| {
            let start = normalize_utf16_index(&self.text, range.start);
            let end = normalize_utf16_index(&self.text, range.end);
            start.min(end)..start.max(end)
        });
        let mut range = requested
            .clone()
            .or_else(|| old_marked.clone())
            .unwrap_or_else(|| self.selected_range());
        if self.replace_on_type
            && !replacement.is_empty()
            && (requested.as_ref() == Some(&all) || (requested.is_none() && old_selection == all))
        {
            range = all;
        }
        if !replacement.is_empty() {
            self.replace_on_type = false;
        }
        let byte_start = utf16_to_byte_index(&self.text, range.start);
        let byte_end = utf16_to_byte_index(&self.text, range.end);
        self.text.replace_range(byte_start..byte_end, replacement);
        let inserted_start = byte_to_utf16_index(&self.text, byte_start);
        let inserted_len = utf16_len(replacement);
        let selected = if let Some(relative) = next_selection {
            let start = normalize_utf16_index(replacement, relative.start);
            let end = normalize_utf16_index(replacement, relative.end);
            (inserted_start + start)..(inserted_start + end)
        } else {
            (inserted_start + inserted_len)..(inserted_start + inserted_len)
        };
        self.anchor = selected.start;
        self.head = selected.end;
        self.marked_range = (mark && !replacement.is_empty())
            .then_some(inserted_start..inserted_start + inserted_len);
        let changed = self.text != old_text
            || self.selected_range() != old_selection
            || self.marked_range != old_marked;
        (changed, self.selected_range(), self.marked_range.clone())
    }

    pub(crate) fn backspace(&mut self) -> (bool, Range<usize>, Option<Range<usize>>) {
        let selection = self.selected_range();
        if selection.is_empty() {
            let start = previous_utf16_boundary(&self.text, selection.start);
            self.replace(Some(start..selection.start), "", None, false)
        } else {
            self.replace(Some(selection), "", None, false)
        }
    }

    pub(crate) fn delete_forward(&mut self) -> (bool, Range<usize>, Option<Range<usize>>) {
        let selection = self.selected_range();
        if selection.is_empty() {
            let end = next_utf16_boundary(&self.text, selection.end);
            self.replace(Some(selection.start..end), "", None, false)
        } else {
            self.replace(Some(selection), "", None, false)
        }
    }

    pub(crate) fn move_left(&mut self, extend: bool) {
        let selection = self.selected_range();
        if !extend && !selection.is_empty() {
            self.set_caret(selection.start);
            return;
        }
        let target = previous_utf16_boundary(&self.text, self.head);
        if extend {
            self.head = target;
            self.replace_on_type = false;
            self.marked_range = None;
        } else {
            self.set_caret(target);
        }
    }

    pub(crate) fn move_right(&mut self, extend: bool) {
        let selection = self.selected_range();
        if !extend && !selection.is_empty() {
            self.set_caret(selection.end);
            return;
        }
        let target = next_utf16_boundary(&self.text, self.head);
        if extend {
            self.head = target;
            self.replace_on_type = false;
            self.marked_range = None;
        } else {
            self.set_caret(target);
        }
    }

    pub(crate) fn move_home(&mut self, extend: bool) {
        if extend {
            self.head = 0;
            self.replace_on_type = false;
            self.marked_range = None;
        } else {
            self.set_caret(0);
        }
    }

    pub(crate) fn move_end(&mut self, extend: bool) {
        let end = utf16_len(&self.text);
        if extend {
            self.head = end;
            self.replace_on_type = false;
            self.marked_range = None;
        } else {
            self.set_caret(end);
        }
    }

    pub(crate) fn select_all(&mut self) {
        let end = utf16_len(&self.text);
        self.anchor = 0;
        self.head = end;
        self.replace_on_type = false;
        self.marked_range = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn composition_replaces_previous_mark_without_splitting_surrogates() {
        let mut draft = RenameDraft::new(
            RenameTarget::Item("file".into()),
            "📁.txt".into(),
            String::new(),
            false,
            false,
        );
        draft.set_caret(2);
        draft.replace(None, "n", Some(1..1), true);
        draft.replace(None, "ni", Some(2..2), true);
        assert_eq!(draft.marked_range, Some(2..4));
        draft.replace(None, "你", None, false);
        assert_eq!(draft.text, "📁你.txt");
        assert_eq!(draft.selected_range(), 3..3);
        draft.move_left(false);
        draft.backspace();
        assert_eq!(draft.text, "你.txt");
    }
}
