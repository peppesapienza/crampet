use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// A subprocess to run.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProcessCommand {
    pub executable: PathBuf,
    pub arguments: Vec<String>,
    /// Merged over this process's environment, or the whole environment when
    /// `inherits_environment` is false. The `SECRET_*` variables are never inherited: Xcode writes
    /// its environment into build records, and an agent mustn't see them (boundary 7).
    pub environment: BTreeMap<String, String>,
    pub inherits_environment: bool,
    /// Variables not to inherit either, for this command only.
    pub withheld_variables: &'static [&'static str],
    pub current_directory: Option<PathBuf>,
    /// Starts the child in a session of its own (Unix), with no controlling terminal.
    pub detaches_from_terminal: bool,
}

impl ProcessCommand {
    /// Logs the start of a child: the program's file name and the argument count, never the
    /// arguments or the environment (they can hold prompts and tokens).
    pub(crate) fn log_started(&self, mode: &'static str) {
        tracing::debug!(
            program = %self.executable.file_name().unwrap_or_default().to_string_lossy(),
            args = self.arguments.len(),
            cwd = ?self.current_directory,
            mode,
            "process started"
        );
    }

    /// The program's file name, for the log.
    pub(crate) fn program(&self) -> String {
        self.executable
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    pub fn new<I, S>(executable: impl Into<PathBuf>, arguments: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            executable: executable.into(),
            arguments: arguments.into_iter().map(Into::into).collect(),
            environment: BTreeMap::new(),
            inherits_environment: true,
            withheld_variables: &[],
            current_directory: None,
            detaches_from_terminal: false,
        }
    }
}

/// Shell-like rendering for logs and error messages (not for execution).
impl fmt::Display for ProcessCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.executable.file_name().map_or_else(
            || self.executable.to_string_lossy(),
            |n| n.to_string_lossy(),
        );
        let parts = std::iter::once(name.as_ref()).chain(self.arguments.iter().map(String::as_str));
        let rendered: Vec<String> = parts
            .map(|part| {
                if part.is_empty() || part.chars().any(char::is_whitespace) {
                    format!("'{part}'")
                } else {
                    part.to_owned()
                }
            })
            .collect();
        f.write_str(&rendered.join(" "))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessOutput {
    pub command: ProcessCommand,
    /// The exit status, or 128 + signal number when the process was killed by a signal.
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl ProcessOutput {
    pub fn succeeded(&self) -> bool {
        self.exit_code == 0
    }

    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }

    /// `PROCESS_FAILED` with the command, status and the tail of its output.
    #[track_caller]
    pub fn failure(&self) -> CrampetError {
        let bytes = if self.stderr.is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        let tail = &bytes[bytes.len().saturating_sub(2000)..];
        let detail = String::from_utf8_lossy(tail).trim().to_owned();
        let suffix = if detail.is_empty() {
            String::new()
        } else {
            format!(": {detail}")
        };
        CrampetError::new(
            Code::ProcessFailed,
            format!(
                "`{}` exited with status {}{suffix}",
                self.command, self.exit_code
            ),
        )
    }
}
