//! The agent variables the user's login shell exports (ADR-0017).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use crampet_processes::{ProcessCommand, ProcessRunner, ProcessRunning};
use tokio::sync::watch;

use crate::claude_code::is_agent_variable;

/// The agent variables the user's login shell exports: what an app opened from the Dock doesn't
/// inherit, like `ANTHROPIC_API_KEY` in `~/.zshrc`. Faked in tests.
#[async_trait]
pub trait LoginShellReading: Send + Sync {
    /// Only the variables `is_agent_variable` accepts; none when the shell can't be read.
    /// `refresh` reads the shell again instead of answering from an earlier read.
    async fn agent_variables(&self, refresh: bool) -> BTreeMap<String, String>;
}

type Read = watch::Receiver<Option<BTreeMap<String, String>>>;

/// Runs `$SHELL -l -i -c env` once and keeps the answer, since a profile can take a second.
#[derive(Debug)]
pub struct LoginShell {
    runner: Arc<dyn ProcessRunning>,
    environment: BTreeMap<String, String>,
    read: Mutex<Option<Read>>,
}

impl LoginShell {
    pub const MARKER: &'static str = "__CRAMPET_ENV__";

    /// On the real runner, with this process's environment.
    pub fn new() -> Self {
        Self::with_runner(ProcessRunner::default(), std::env::vars().collect())
    }

    pub fn with_runner(
        runner: impl ProcessRunning + 'static,
        environment: BTreeMap<String, String>,
    ) -> Self {
        Self {
            runner: Arc::new(runner),
            environment,
            read: Mutex::new(None),
        }
    }

    /// A CI job's shell is the job itself: its variables are already the process's.
    async fn read_shell(
        runner: Arc<dyn ProcessRunning>,
        environment: BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        let Some(shell) = environment.get("SHELL").filter(|shell| !shell.is_empty()) else {
            return BTreeMap::new();
        };
        if environment.contains_key("CI") {
            return BTreeMap::new();
        }
        // `-i` too: zsh reads ~/.zshrc only for interactive shells. The marker skips whatever the
        // profile prints first.
        let command = ProcessCommand {
            environment: environment
                .iter()
                .filter(|(name, _)| {
                    ["HOME", "USER", "LOGNAME", "PATH", "TMPDIR"].contains(&name.as_str())
                })
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            inherits_environment: false,
            detaches_from_terminal: true,
            ..ProcessCommand::new(
                shell,
                [
                    "-l".to_owned(),
                    "-i".to_owned(),
                    "-c".to_owned(),
                    format!("printf '{}'; /usr/bin/env -0", Self::MARKER),
                ],
            )
        };
        match runner
            .run(&command, Some(Duration::from_secs(5)), false)
            .await
        {
            Ok(output) => Self::agent_variables_in(&output.stdout_text()),
            Err(_) => BTreeMap::new(),
        }
    }

    /// The agent variables in `env -0`'s output after the marker.
    pub fn agent_variables_in(output: &str) -> BTreeMap<String, String> {
        let Some(start) = output.rfind(Self::MARKER) else {
            return BTreeMap::new();
        };
        output[start + Self::MARKER.len()..]
            .split('\0')
            .filter(|entry| !entry.is_empty())
            .filter_map(|entry| entry.split_once('='))
            .filter(|(name, _)| is_agent_variable(name))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }
}

impl Default for LoginShell {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl LoginShellReading for LoginShell {
    async fn agent_variables(&self, refresh: bool) -> BTreeMap<String, String> {
        let mut read = {
            let mut cached = self.read.lock().unwrap_or_else(PoisonError::into_inner);
            match cached.as_ref() {
                Some(read) if !refresh => read.clone(),
                _ => {
                    // A task of its own so callers asking at once share one shell, and a dropped
                    // caller doesn't leave the answer half-read for the others.
                    let (sender, receiver) = watch::channel(None);
                    let (runner, environment) =
                        (Arc::clone(&self.runner), self.environment.clone());
                    tokio::spawn(async move {
                        let variables = Self::read_shell(runner, environment).await;
                        let _ = sender.send(Some(variables));
                    });
                    *cached = Some(receiver.clone());
                    receiver
                }
            }
        };
        read.wait_for(Option::is_some)
            .await
            .ok()
            .and_then(|variables| variables.clone())
            .unwrap_or_default()
    }
}
