use std::fs::File;
use std::io::Write;

use crampet_primitives::SecretRedaction;

/// Where a child's output goes: a file that can be replaced while the child runs, or nowhere.
#[derive(Debug)]
pub(crate) struct OutputLog {
    file: Option<File>,
    redaction: SecretRedaction,
    /// `None` when there is nothing to hide: the output is then copied as it comes.
    redacting: Option<RedactingLog>,
    /// Whether the output so far ends inside a line.
    is_mid_line: bool,
    /// Whether the rest of the current line belongs to the file before this one.
    is_skipping: bool,
}

impl OutputLog {
    pub(crate) fn new(file: File, redaction: SecretRedaction) -> Self {
        Self {
            file: Some(file),
            redacting: (!redaction.is_empty()).then(|| RedactingLog::new(redaction.clone())),
            redaction,
            is_mid_line: false,
            is_skipping: false,
        }
    }

    /// From the next line on, writes to `file`, hiding `redaction`'s secrets too; with no file,
    /// drops the output and lets go of every secret. A line cut by the change is dropped: either
    /// half could hold half a secret.
    pub(crate) fn switch(&mut self, file: Option<File>, redaction: &SecretRedaction) {
        self.redaction = if file.is_some() {
            self.redaction.joined(redaction)
        } else {
            SecretRedaction::none()
        };
        self.redacting =
            (!self.redaction.is_empty()).then(|| RedactingLog::new(self.redaction.clone()));
        self.file = file;
        self.is_skipping = self.is_mid_line;
    }

    /// A failed write is dropped: the child's output must still be drained.
    pub(crate) fn write(&mut self, mut chunk: &[u8]) {
        if self.is_skipping {
            let Some(newline) = chunk.iter().position(|&b| b == b'\n') else {
                return;
            };
            chunk = &chunk[newline + 1..];
            self.is_skipping = false;
            self.is_mid_line = false;
        }
        let Some(last) = chunk.last() else { return };
        self.is_mid_line = *last != b'\n';
        let Some(file) = &mut self.file else { return };
        let _ = match &mut self.redacting {
            Some(redacting) => file.write_all(&redacting.write(chunk)),
            None => file.write_all(chunk),
        };
    }

    /// The child's output has ended.
    pub(crate) fn finish(&mut self) {
        if let (Some(file), Some(redacting)) = (&mut self.file, &mut self.redacting) {
            let _ = file.write_all(&redacting.finish());
        }
    }
}

/// A child's output on its way to a log file, with secrets redacted line by line: only whole lines are redacted and written; the rest waits for its newline.
#[derive(Debug)]
pub(crate) struct RedactingLog {
    redaction: SecretRedaction,
    pending: Vec<u8>,
}

impl RedactingLog {
    /// A line this long is written without waiting for its end.
    pub(crate) const MAX_LINE_LENGTH: usize = 1 << 20;

    pub(crate) fn new(redaction: SecretRedaction) -> Self {
        Self {
            redaction,
            pending: Vec::new(),
        }
    }

    /// Takes the next chunk and returns what can be written now: its whole lines, redacted.
    pub(crate) fn write(&mut self, chunk: &[u8]) -> Vec<u8> {
        self.pending.extend_from_slice(chunk);
        let Some(newline) = self.pending.iter().rposition(|&b| b == b'\n') else {
            return if self.pending.len() >= Self::MAX_LINE_LENGTH {
                self.finish()
            } else {
                Vec::new()
            };
        };
        let rest = self.pending.split_off(newline + 1);
        let lines = std::mem::replace(&mut self.pending, rest);
        self.redacted(&lines)
    }

    /// What's left once the child's output has ended: its last line, redacted.
    pub(crate) fn finish(&mut self) -> Vec<u8> {
        let rest = std::mem::take(&mut self.pending);
        self.redacted(&rest)
    }

    fn redacted(&self, bytes: &[u8]) -> Vec<u8> {
        self.redaction
            .redacting(&String::from_utf8_lossy(bytes))
            .into_bytes()
    }
}

/// The unit cases; the process case is in `tests/redacting_log.rs`.
#[cfg(test)]
mod tests {
    use super::*;

    fn redaction() -> SecretRedaction {
        SecretRedaction::new([("PASSWORD", "hunter2")])
    }

    #[test]
    fn a_value_split_across_chunks_is_redacted() {
        // Given a secret cut in two by a chunk
        let mut log = RedactingLog::new(redaction());

        // When the chunks are written
        let mut written = log.write(b"t = 1.2s Type 'hun");
        assert!(written.is_empty(), "the line waits for its end");
        written.extend(log.write(b"ter2' into Application\nt = 1.3s Tap"));
        written.extend(log.finish());

        // Then it's redacted
        assert_eq!(
            String::from_utf8(written).unwrap(),
            "t = 1.2s Type '${secrets.PASSWORD}' into Application\nt = 1.3s Tap"
        );
    }

    #[test]
    fn a_switched_log_takes_whole_lines_only_and_a_dropped_one_forgets_its_secrets() {
        // Given a log with a secret, mid-line
        let folder = std::env::temp_dir().join(format!("crampet-switch-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = |name: &str| File::create(folder.join(name)).unwrap();
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        let mut log = OutputLog::new(file("first"), redaction());
        log.write(b"first\nType 'hun");

        // When switched to another file
        log.switch(
            Some(file("second")),
            &SecretRedaction::new([("PIN", "4321")]),
        );
        log.write(b"ter2'");
        log.write(b" late\n4321 hunter2\nType 'hun");

        // And to none, which forgets the secrets
        log.switch(None, &SecretRedaction::none());
        assert!(log.redaction.is_empty());
        log.write(b"ter2' into Application\nbetween runs\n");

        // And to a third
        log.switch(Some(file("third")), &redaction());
        log.write(b"hunter2 late\nlast");
        log.finish();

        // Then no file has half a line or a secret
        assert_eq!(read("first"), "first\n");
        assert_eq!(read("second"), "${secrets.PIN} ${secrets.PASSWORD}\n");
        assert_eq!(read("third"), "${secrets.PASSWORD} late\nlast");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_line_without_an_end_is_written_once_its_too_long() {
        // Given a redacting log
        let mut log = RedactingLog::new(redaction());

        // When a line reaches the limit
        let written = log.write(&vec![b'x'; RedactingLog::MAX_LINE_LENGTH]);

        // Then it's written without its end
        assert_eq!(written.len(), RedactingLog::MAX_LINE_LENGTH);
        assert_eq!(log.finish(), b"");
    }
}
