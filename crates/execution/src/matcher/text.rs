//! Comparing strings as Swift's `String` does once both sides are normalised (D16): by
//! grapheme cluster, so `e` isn't in `q́` and `🇹🇫` isn't in `🇮🇹🇫🇷`.

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// Trimmed, runs of whitespace collapsed to one space, Unicode NFC (D16). Whitespace is a
/// grapheme whose first scalar is, as Swift's `Character.isWhitespace`.
pub(crate) fn normalised_for_matching(string: &str) -> String {
    let composed: String = string.nfc().collect();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    for grapheme in composed.graphemes(true) {
        if grapheme.chars().next().is_some_and(char::is_whitespace) {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
        } else {
            word.push_str(grapheme);
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words.join(" ")
}

/// Whether `needle` is in `haystack` on grapheme boundaries; never for an empty `needle`, as
/// Foundation's `contains`.
pub(super) fn contains(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let boundaries: Vec<usize> = haystack
        .grapheme_indices(true)
        .map(|(index, _)| index)
        .chain(std::iter::once(haystack.len()))
        .collect();
    // Every boundary, not `match_indices`: a match that isn't on a boundary may overlap one that is.
    boundaries.iter().any(|&start| {
        haystack[start..].starts_with(needle)
            && boundaries.binary_search(&(start + needle.len())).is_ok()
    })
}
