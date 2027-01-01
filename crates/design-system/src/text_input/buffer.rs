// Adapted from Zed's `crates/gpui/examples/input.rs` (rev 1a851b9): the selection, grapheme
// boundaries, UTF-16 conversions and the replace-and-mark logic of its `TextInput`.
//
// Copyright 2022 - 2025 Zed Industries, Inc.
//
// Licensed under the Apache License, Version 2.0 (the "License"); you may not use this file
// except in compliance with the License. You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software distributed under the
// License is distributed on an "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND,
// either express or implied. See the License for the specific language governing permissions and
// limitations under the License.

//! A text input's content and selection, without a window: what typing, the IME, the keys and
//! the clipboard do to them. Offsets are UTF-8 bytes; the platform's IME speaks UTF-16, which the
//! `*_utf16` methods convert.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// The text, the selection (a caret when empty) and the IME's marked range.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct TextBuffer {
    content: String,
    selected: Range<usize>,
    /// The caret is at the selection's start: it was made leftwards.
    reversed: bool,
    marked: Option<Range<usize>>,
    multi_line: bool,
    /// A secret: shown as bullets, never copied or printed (boundary 7).
    secure: bool,
}

/// What a secure buffer shows for each character.
pub const BULLET: char = '•';

/// How much a click takes: one is a caret, two a word, three a paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionUnit {
    Character,
    Word,
    Paragraph,
}

impl SelectionUnit {
    pub fn of_clicks(count: usize) -> Self {
        match count {
            0 | 1 => Self::Character,
            2 => Self::Word,
            _ => Self::Paragraph,
        }
    }
}

impl std::fmt::Debug for TextBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("TextBuffer");
        if self.secure {
            debug.field("content", &"<secret>");
        } else {
            debug.field("content", &self.content);
        }
        debug
            .field("selected", &self.selected)
            .field("reversed", &self.reversed)
            .field("marked", &self.marked)
            .field("multi_line", &self.multi_line)
            .field("secure", &self.secure)
            .finish()
    }
}

impl TextBuffer {
    /// An empty buffer. A single-line one turns line breaks it's given into spaces.
    pub fn new(multi_line: bool) -> Self {
        Self {
            multi_line,
            ..Self::default()
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }

    pub fn is_multi_line(&self) -> bool {
        self.multi_line
    }

    /// A single-line secret: bullets on screen, no copy or cut, out of `Debug`.
    pub fn new_secure() -> Self {
        Self {
            secure: true,
            ..Self::default()
        }
    }

    pub fn is_secure(&self) -> bool {
        self.secure
    }

    /// The text as it's drawn: a secret's characters each as a bullet.
    pub fn display_text(&self) -> std::borrow::Cow<'_, str> {
        if self.secure {
            std::iter::repeat_n(BULLET, self.content.graphemes(true).count())
                .collect::<String>()
                .into()
        } else {
            self.content.as_str().into()
        }
    }

    /// Where a text offset falls in [`TextBuffer::display_text`].
    pub fn to_display(&self, offset: usize) -> usize {
        if self.secure {
            self.content[..self.clamped(offset)].graphemes(true).count() * BULLET.len_utf8()
        } else {
            offset
        }
    }

    /// The text offset at an offset in [`TextBuffer::display_text`].
    pub fn from_display(&self, offset: usize) -> usize {
        if self.secure {
            let characters = offset / BULLET.len_utf8();
            self.content
                .grapheme_indices(true)
                .nth(characters)
                .map_or(self.content.len(), |(index, _)| index)
        } else {
            offset
        }
    }

    /// The text in a UTF-16 range as the platform's input methods may read it: a secret's code
    /// units each as a bullet, so the IME's offsets still line up without the value.
    pub fn text_for_utf16(&self, range_utf16: &Range<usize>) -> (String, Range<usize>) {
        let range = self.range_from_utf16(range_utf16);
        let actual = self.range_to_utf16(&range);
        let text = if self.secure {
            std::iter::repeat_n(BULLET, actual.len()).collect()
        } else {
            self.content[range].to_owned()
        };
        (text, actual)
    }

    /// Replaces the whole text, the caret at its end.
    pub fn set_text(&mut self, text: &str) {
        self.content = self.normalized(text);
        let end = self.content.len();
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
    }

    pub fn selected_range(&self) -> Range<usize> {
        self.selected.clone()
    }

    pub fn is_reversed(&self) -> bool {
        self.reversed
    }

    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    pub fn selected_text(&self) -> &str {
        &self.content[self.selected.clone()]
    }

    /// Where the caret is: the selection's moving end.
    pub fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    /// A caret at `offset`, clamped to the text and to a character boundary.
    pub fn move_to(&mut self, offset: usize) {
        let offset = self.clamped(offset);
        self.selected = offset..offset;
        self.reversed = false;
    }

    /// Moves the caret to `offset`, keeping the selection's other end.
    pub fn select_to(&mut self, offset: usize) {
        let offset = self.clamped(offset);
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
    }

    /// Left: a selection collapses to its start, a caret moves one character back.
    pub fn move_left(&mut self) {
        if self.selected.is_empty() {
            self.move_to(self.previous_boundary(self.cursor()));
        } else {
            self.move_to(self.selected.start);
        }
    }

    /// Right: a selection collapses to its end, a caret moves one character on.
    pub fn move_right(&mut self) {
        if self.selected.is_empty() {
            self.move_to(self.next_boundary(self.selected.end));
        } else {
            self.move_to(self.selected.end);
        }
    }

    pub fn select_left(&mut self) {
        self.select_to(self.previous_boundary(self.cursor()));
    }

    pub fn select_right(&mut self) {
        self.select_to(self.next_boundary(self.cursor()));
    }

    pub fn select_all(&mut self) {
        self.move_to(0);
        self.select_to(self.content.len());
    }

    /// The `unit` at `offset`: nothing but the offset, the word or run of spaces and punctuation
    /// there, or the paragraph without its break.
    pub fn unit_at(&self, offset: usize, unit: SelectionUnit) -> Range<usize> {
        let offset = self.clamped(offset);
        match unit {
            SelectionUnit::Character => offset..offset,
            SelectionUnit::Word => self
                .content
                .split_word_bound_indices()
                .map(|(start, word)| start..start + word.len())
                // Past the last character, the last word.
                .find(|word| offset < word.end || word.end == self.content.len())
                .unwrap_or(offset..offset),
            SelectionUnit::Paragraph => {
                let start = self.content[..offset]
                    .rfind('\n')
                    .map_or(0, |index| index + 1);
                let end = self.content[offset..]
                    .find('\n')
                    .map_or(self.content.len(), |index| offset + index);
                start..end
            }
        }
    }

    /// Selects from `anchor` through `head`, whichever comes first, as a drag that started on
    /// `anchor` does; the caret ends on `head`'s side.
    pub fn select_span(&mut self, anchor: &Range<usize>, head: &Range<usize>) {
        if head.start < anchor.start {
            self.move_to(anchor.end.max(head.end));
            self.select_to(head.start);
        } else {
            self.move_to(anchor.start);
            self.select_to(head.end.max(anchor.end));
        }
    }

    /// The start of the caret's line: the text's in a single-line buffer, the paragraph's in a
    /// multi-line one.
    pub fn line_start(&self) -> usize {
        self.content[..self.cursor()]
            .rfind('\n')
            .map_or(0, |index| index + 1)
    }

    pub fn line_end(&self) -> usize {
        let cursor = self.cursor();
        self.content[cursor..]
            .find('\n')
            .map_or(self.content.len(), |index| cursor + index)
    }

    /// Deletes the selection, or the character before the caret; `false` when there was nothing
    /// to delete (the caller rings the bell).
    pub fn backspace(&mut self) -> bool {
        if self.selected.is_empty() {
            let previous = self.previous_boundary(self.cursor());
            if previous == self.cursor() {
                return false;
            }
            self.select_to(previous);
        }
        self.replace_selection("");
        true
    }

    /// Deletes the selection, or the character after the caret; `false` when there was nothing
    /// to delete.
    pub fn delete(&mut self) -> bool {
        if self.selected.is_empty() {
            let next = self.next_boundary(self.cursor());
            if next == self.cursor() {
                return false;
            }
            self.select_to(next);
        }
        self.replace_selection("");
        true
    }

    /// Types `text` over the selection.
    pub fn insert(&mut self, text: &str) {
        self.replace_selection(text);
    }

    /// A line break at the caret; `false` in a single-line buffer, which has none.
    pub fn newline(&mut self) -> bool {
        if !self.multi_line {
            return false;
        }
        self.replace_selection("\n");
        true
    }

    /// The selection, to put on the clipboard; `None` when nothing is selected or it's a secret.
    pub fn copy(&self) -> Option<String> {
        (!self.secure && !self.selected.is_empty()).then(|| self.selected_text().to_owned())
    }

    /// The selection, removed.
    pub fn cut(&mut self) -> Option<String> {
        let copied = self.copy()?;
        self.replace_selection("");
        Some(copied)
    }

    /// Text from the clipboard over the selection, its line breaks as the buffer takes them.
    pub fn paste(&mut self, text: &str) {
        self.replace_selection(text);
    }

    fn replace_selection(&mut self, text: &str) {
        self.replace(self.selected.clone(), text);
    }

    /// `range` replaced by `text`, the caret after it and nothing marked.
    fn replace(&mut self, range: Range<usize>, text: &str) {
        let text = self.normalized(text);
        self.content.replace_range(range.clone(), &text);
        let end = range.start + text.len();
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
    }

    /// Line breaks as the buffer keeps them: `\n`, or a space in a single line.
    fn normalized(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.multi_line {
            text
        } else {
            text.replace('\n', " ")
        }
    }

    fn clamped(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.content.len());
        while !self.content.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    pub fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }

    pub fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.content.len())
    }

    // The IME's side, in UTF-16 code units.

    pub fn len_utf16(&self) -> usize {
        self.content.encode_utf16().count()
    }

    pub fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        let mut utf8 = 0;
        for ch in self.content.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    pub fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.content.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    pub fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    pub fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    /// The IME selects `range`.
    pub fn select_utf16(&mut self, range: &Range<usize>) {
        self.selected = self.range_from_utf16(range);
        self.reversed = false;
    }

    /// The IME commits `text` over `range`, else over what's marked, else over the selection.
    pub fn replace_utf16(&mut self, range: Option<&Range<usize>>, text: &str) {
        let range = self.target(range);
        self.replace(range, text);
    }

    /// The IME composes: `text` replaces `range` (as `replace_utf16` picks it) and is marked,
    /// `selected` being the selection within it.
    pub fn replace_and_mark_utf16(
        &mut self,
        range: Option<&Range<usize>>,
        text: &str,
        selected: Option<&Range<usize>>,
    ) {
        let range = self.target(range);
        let text = self.normalized(text);
        self.content.replace_range(range.clone(), &text);
        self.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        let start = self.offset_to_utf16(range.start);
        let length = text.encode_utf16().count();
        self.selected = selected.map_or_else(
            || {
                let end = range.start + text.len();
                end..end
            },
            |selected| {
                self.range_from_utf16(
                    &(start + selected.start.min(length)..start + selected.end.min(length)),
                )
            },
        );
        self.reversed = false;
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    fn target(&self, range: Option<&Range<usize>>) -> Range<usize> {
        range
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selected.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> TextBuffer {
        let mut buffer = TextBuffer::new(true);
        buffer.set_text(text);
        buffer
    }

    #[test]
    fn typing_replaces_the_selection_and_leaves_the_caret_after_it() {
        // Given a selected word
        let mut buffer = buffer("Open Settings");
        buffer.move_to(5);
        buffer.select_to(13);

        // When another is typed
        buffer.insert("Home");

        // Then it replaces it, the caret after
        assert_eq!(buffer.text(), "Open Home");
        assert_eq!(buffer.selected_range(), 9..9);
    }

    #[test]
    fn arrows_move_by_grapheme_and_collapse_a_selection() {
        // Given text with an emoji of two scalars
        let mut buffer = buffer("a👍🏽b");

        // When / Then arrows step over it whole
        buffer.move_left();
        assert_eq!(buffer.cursor(), "a👍🏽".len());
        buffer.move_left();
        assert_eq!(buffer.cursor(), 1);

        // When it's selected, then arrowed away from
        buffer.select_right();

        // Then the selection collapses to that side
        assert_eq!(buffer.selected_text(), "👍🏽");
        buffer.move_left();
        assert_eq!(buffer.selected_range(), 1..1);
        buffer.select_right();
        buffer.move_right();
        assert_eq!(buffer.cursor(), "a👍🏽".len());
    }

    #[test]
    fn selecting_back_past_the_anchor_reverses_the_selection() {
        // Given a selection from the middle
        let mut buffer = buffer("abc");
        buffer.move_to(1);
        buffer.select_right();

        // When it's extended back past its start
        buffer.select_left();
        buffer.select_left();

        // Then it's reversed, the caret in front
        assert_eq!(buffer.selected_range(), 0..1);
        assert!(buffer.is_reversed());
        assert_eq!(buffer.cursor(), 0);
    }

    #[test]
    fn backspace_and_delete_take_a_character_or_the_selection() {
        // Given some text
        let mut buffer = buffer("héllo");

        // When / Then backspace takes the one before, if any
        assert!(buffer.backspace());
        assert_eq!(buffer.text(), "héll");
        buffer.move_to(0);
        assert!(!buffer.backspace(), "nothing before the caret");

        // When / Then delete takes the one after, or the selection, if any
        assert!(buffer.delete());
        assert_eq!(buffer.text(), "éll");
        buffer.select_all();
        assert!(buffer.delete());
        assert_eq!(buffer.text(), "");
        assert!(!buffer.delete(), "nothing after the caret");
    }

    #[test]
    fn copy_cut_and_paste_go_through_the_selection() {
        // Given some text
        let mut buffer = buffer("Tap Next");

        // Then nothing selected copies nothing
        assert_eq!(buffer.copy(), None);

        // When a word is copied, cut and pasted over
        buffer.move_to(4);
        buffer.select_to(8);
        assert_eq!(buffer.copy().as_deref(), Some("Next"));
        assert_eq!(buffer.cut().as_deref(), Some("Next"));

        // Then the paste's CRLF is one break
        assert_eq!(buffer.text(), "Tap ");
        buffer.paste("Back\r\nthen Home");
        assert_eq!(buffer.text(), "Tap Back\nthen Home");
    }

    #[test]
    fn a_single_line_buffer_takes_line_breaks_as_spaces() {
        // Given a single-line buffer
        let mut buffer = TextBuffer::new(false);

        // When breaks are pasted, typed and set
        buffer.paste("one\ntwo");
        assert!(!buffer.newline());
        buffer.set_text("three\r\nfour");

        // Then they're spaces or refused
        assert_eq!(buffer.text(), "three four");
    }

    #[test]
    fn a_multi_line_buffer_breaks_lines_and_finds_their_ends() {
        // Given a multi-line buffer
        let mut buffer = buffer("first");

        // When a second line is added
        assert!(buffer.newline());
        buffer.insert("second");
        buffer.move_to(8);

        // Then each line's ends are found
        assert_eq!(buffer.text(), "first\nsecond");
        assert_eq!(buffer.line_start(), 6);
        assert_eq!(buffer.line_end(), 12);
        buffer.move_to(2);
        assert_eq!((buffer.line_start(), buffer.line_end()), (0, 5));
    }

    #[test]
    fn offsets_past_the_text_or_inside_a_character_are_clamped() {
        // Given a two-byte character
        let mut buffer = buffer("é");

        // When / Then moves land on a boundary inside the text
        buffer.move_to(1);
        assert_eq!(buffer.cursor(), 0);
        buffer.move_to(99);
        assert_eq!(buffer.cursor(), 2);
    }

    #[test]
    fn native_selection_and_length_use_utf16() {
        // Given characters of different widths
        let mut buffer = buffer("e🙂漢");

        // When / Then the IME's ranges are in UTF-16
        assert_eq!(buffer.len_utf16(), 4);
        buffer.select_utf16(&(1..3));
        assert_eq!(buffer.selected_range(), 1..5);
        assert_eq!(buffer.range_to_utf16(&buffer.selected_range()), 1..3);
        buffer.select_utf16(&(3..99));
        assert_eq!(buffer.selected_range(), 5..8);
    }

    #[test]
    fn marked_selection_is_relative_to_inserted_text() {
        // Given some text
        let mut buffer = buffer("A🙂Z");

        // When the IME marks, re-marks and clears
        buffer.replace_and_mark_utf16(Some(&(1..3)), "é🙂", Some(&(1..3)));
        assert_eq!(buffer.text(), "Aé🙂Z");
        assert_eq!(buffer.marked_range(), Some(1..7));
        assert_eq!(buffer.selected_range(), 3..7);

        buffer.replace_and_mark_utf16(None, "漢", Some(&(1..1)));
        assert_eq!(buffer.text(), "A漢Z");
        assert_eq!(buffer.marked_range(), Some(1..4));
        assert_eq!(buffer.selected_range(), 4..4);

        buffer.replace_and_mark_utf16(None, "", Some(&(0..0)));

        // Then the marked range and selection follow
        assert_eq!(buffer.text(), "AZ");
        assert_eq!(buffer.marked_range(), None);
        assert_eq!(buffer.selected_range(), 1..1);
    }

    #[test]
    fn committing_replaces_what_is_marked() {
        // Given a marked composition
        let mut buffer = buffer("ka");
        buffer.replace_and_mark_utf16(Some(&(0..2)), "か", None);

        // When it's committed
        buffer.replace_utf16(None, "カ");

        // Then the commit replaces it
        assert_eq!(buffer.text(), "カ");
        assert_eq!(buffer.marked_range(), None);
        assert_eq!(buffer.selected_range(), 3..3);
    }

    #[test]
    fn a_secret_shows_bullets_and_maps_its_offsets_to_them() {
        // Given a secret
        let mut buffer = TextBuffer::new_secure();
        buffer.set_text("pé🙂d");

        // When / Then it shows bullets, with offsets mapped both ways
        assert_eq!(buffer.display_text(), "••••");
        assert_eq!(
            buffer.to_display(buffer.text().len()),
            4 * BULLET.len_utf8()
        );
        assert_eq!(buffer.to_display(1), BULLET.len_utf8());
        assert_eq!(buffer.from_display(2 * BULLET.len_utf8()), "pé".len());
        assert_eq!(
            buffer.from_display(9 * BULLET.len_utf8()),
            buffer.text().len()
        );
        // The IME reads a bullet per UTF-16 unit, so its offsets match the text's.
        let (text, range) = buffer.text_for_utf16(&(0..5));
        assert_eq!((text.as_str(), range), ("•••••", 0..5));
    }

    #[test]
    fn two_clicks_take_a_word_and_three_a_paragraph() {
        // Given two lines
        let buffer = buffer("Tap Next, then wait\nCheck Home");
        let at = |offset, clicks| {
            let range = buffer.unit_at(offset, SelectionUnit::of_clicks(clicks));
            &buffer.text()[range]
        };

        // When / Then clicks pick the unit
        assert_eq!(at(5, 2), "Next");
        assert_eq!(at(8, 2), ",");
        assert_eq!(at(buffer.text().len(), 2), "Home");
        assert_eq!(at(5, 3), "Tap Next, then wait");
        assert_eq!(at(22, 3), "Check Home");
        assert_eq!(at(22, 7), "Check Home");
        assert_eq!(at(5, 1), "");
    }

    #[test]
    fn dragging_from_a_word_keeps_it_selected_either_way() {
        // Given a double-clicked word
        let mut buffer = buffer("one two three");
        let two = buffer.unit_at(4, SelectionUnit::Word);

        // When the drag goes forward
        buffer.select_span(&two, &buffer.unit_at(9, SelectionUnit::Word));

        // Then both words, forwards
        assert_eq!(buffer.selected_text(), "two three");
        assert!(!buffer.is_reversed());

        // When the drag goes back
        buffer.select_span(&two, &buffer.unit_at(0, SelectionUnit::Word));

        // Then both words, reversed
        assert_eq!(buffer.selected_text(), "one two");
        assert!(buffer.is_reversed());
    }

    #[test]
    fn a_secret_is_never_copied_cut_or_printed() {
        // Given a selected secret
        let mut buffer = TextBuffer::new_secure();
        buffer.set_text("hunter2");
        buffer.select_all();

        // When / Then copy, cut and Debug never give it
        assert_eq!(buffer.copy(), None);
        assert_eq!(buffer.cut(), None);
        assert_eq!(buffer.text(), "hunter2");
        assert!(!format!("{buffer:?}").contains("hunter2"));
        assert!(!format!("{buffer:#?}").contains("hunter2"));
    }
}
