//! A line diff for the `.diff` files a difference leaves for a human: `diff -u`'s markers over the
//! whole file, without hunks. The verdict compares bytes; this only shows where they differ.

/// The diff of `before` and `after`, or `None` when their bytes are the same.
pub fn diff(before_label: &str, before: &str, after_label: &str, after: &str) -> Option<String> {
    if before == after {
        return None;
    }
    let old: Vec<&str> = before.split_inclusive('\n').collect();
    let new: Vec<&str> = after.split_inclusive('\n').collect();
    // The longest common subsequence's lengths from each pair of suffixes.
    let mut lcs = vec![vec![0_usize; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            lcs[i][j] = if old[i] == new[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut out = format!("--- {before_label}\n+++ {after_label}\n");
    let mut line = |marker: char, text: &str| {
        out.push(marker);
        out.push_str(text);
        if !text.ends_with('\n') {
            out.push_str("\n\\ No newline at end of file\n");
        }
    };
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            line(' ', old[i]);
            i += 1;
            j += 1;
        } else if i < old.len() && (j == new.len() || lcs[i + 1][j] >= lcs[i][j + 1]) {
            line('-', old[i]);
            i += 1;
        } else {
            line('+', new[j]);
            j += 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_text_has_no_diff_and_changes_are_marked() {
        // Given two texts that differ in one line
        let (old, new) = ("x\ny\nz\n", "x\nY\nz");

        // When / Then identical text has no diff, and changes are marked
        assert_eq!(diff("a", "x\n", "b", "x\n"), None);
        assert_eq!(
            diff("a", old, "b", new).unwrap(),
            "--- a\n+++ b\n x\n-y\n-z\n+Y\n+z\n\\ No newline at end of file\n"
        );
    }
}
