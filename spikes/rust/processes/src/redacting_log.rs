use crate::error::SecretRedaction;

/// A child's output on its way to a log file, with secrets redacted line by line, as
/// `RedactingLog.swift`: only whole lines are redacted and written; the rest waits for its newline.
#[derive(Debug)]
pub struct RedactingLog {
    redaction: SecretRedaction,
    pending: Vec<u8>,
}

impl RedactingLog {
    /// A line this long is written without waiting for its end.
    pub const MAX_LINE_LENGTH: usize = 1 << 20;

    pub fn new(redaction: SecretRedaction) -> Self {
        Self {
            redaction,
            pending: Vec::new(),
        }
    }

    /// Takes the next chunk and returns what can be written now: its whole lines, redacted.
    pub fn write(&mut self, chunk: &[u8]) -> Vec<u8> {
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
    pub fn finish(&mut self) -> Vec<u8> {
        let rest = std::mem::take(&mut self.pending);
        self.redacted(&rest)
    }

    fn redacted(&self, bytes: &[u8]) -> Vec<u8> {
        self.redaction
            .redacting(&String::from_utf8_lossy(bytes))
            .into_bytes()
    }
}
