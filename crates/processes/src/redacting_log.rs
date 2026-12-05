use crampet_primitives::SecretRedaction;

/// A child's output on its way to a log file, with secrets redacted line by line, as
/// `RedactingLog.swift`: only whole lines are redacted and written; the rest waits for its newline.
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

/// `RedactingLogTests.swift`'s unit cases; the process case is in `tests/redacting_log.rs`.
#[cfg(test)]
mod tests {
    use super::*;

    fn redaction() -> SecretRedaction {
        SecretRedaction::new([("PASSWORD", "hunter2")])
    }

    #[test]
    fn a_value_split_across_chunks_is_redacted() {
        let mut log = RedactingLog::new(redaction());
        let mut written = log.write(b"t = 1.2s Type 'hun");
        assert!(written.is_empty(), "the line waits for its end");
        written.extend(log.write(b"ter2' into Application\nt = 1.3s Tap"));
        written.extend(log.finish());
        assert_eq!(
            String::from_utf8(written).unwrap(),
            "t = 1.2s Type '${secrets.PASSWORD}' into Application\nt = 1.3s Tap"
        );
    }

    #[test]
    fn whole_lines_are_written_at_once() {
        let mut log = RedactingLog::new(redaction());
        let written = log.write(b"one hunter2\ntwo\n");
        assert_eq!(
            String::from_utf8(written).unwrap(),
            "one ${secrets.PASSWORD}\ntwo\n"
        );
        assert_eq!(log.finish(), b"");
    }

    #[test]
    fn a_line_without_an_end_is_written_once_its_too_long() {
        let mut log = RedactingLog::new(redaction());
        let written = log.write(&vec![b'x'; RedactingLog::MAX_LINE_LENGTH]);
        assert_eq!(written.len(), RedactingLog::MAX_LINE_LENGTH);
        assert_eq!(log.finish(), b"");
    }
}
