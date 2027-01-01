//! `crampet run`: runs the project's flows on a simulator, deterministically: no LLM, so no API
//! key (boundary 4). Each option is one of `RunRequest`'s (D51). Healing comes after the run,
//! unless its mode is `off` (docs/07-healing.md).

use std::io::BufRead;
use std::path::PathBuf;
use std::time::Duration;

use crampet_device::{DeviceId, DeviceLocale};
use crampet_engine::{Engine, KeepsDriver, ProjectWatch, Recording, RunRequest};
use crampet_execution::{HealMode, Trigger};
use crampet_primitives::{CrampetError, FlowId, RunId, SessionId};
use crampet_projects::Project;
use tokio::sync::mpsc;

use super::heal::{self, Healed, run_exit_code};
use super::{VariableAssignment, absolute, device_options, engine, heal_mode, variable_values};
use crate::help::UsageError;
use crate::interrupt::Interrupt;
use crate::output::report_error;
use crate::parse::Parsed;
use crate::report::RunReport;
use crate::spec::Spec;

/// The exit code of a run a Ctrl-C cancelled.
const CANCELLED: u8 = 130;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCommand {
    pub flows: Vec<FlowId>,
    pub tags: Vec<String>,
    pub env: Option<String>,
    pub variables: Vec<VariableAssignment>,
    pub locale: Option<DeviceLocale>,
    pub device: Option<DeviceId>,
    pub heal: Option<HealMode>,
    pub retries: Option<u32>,
    pub ci: bool,
    pub watch: bool,
    pub no_recording: bool,
    pub artifacts_directory: Option<String>,
    pub junit: Option<String>,
    pub project: PathBuf,
}

impl RunCommand {
    pub fn new(spec: &Spec, parsed: &Parsed) -> Result<Self, UsageError> {
        let variables = parsed.transformed_many(spec, "var", VariableAssignment::new)?;
        let (locale, device) = device_options(spec, parsed)?;
        let heal = parsed.chosen(spec, "heal", heal_mode)?;
        let retries = parsed.transformed(spec, "retries", |word| {
            word.parse()
                .map_err(|_| format!("'{word}' isn't a number of retries"))
        })?;
        let watch = parsed.flag("watch");
        for other in ["ci", "junit"] {
            if watch && (parsed.flag(other) || parsed.one(other).is_some()) {
                return Err(UsageError::Validation(format!(
                    "--watch can't be used with --{other}"
                )));
            }
        }
        Ok(Self {
            flows: parsed.many("flow").into_iter().map(FlowId::new).collect(),
            tags: parsed.many("tag"),
            env: parsed.one("env").map(str::to_owned),
            variables,
            locale,
            device,
            heal,
            retries,
            ci: parsed.flag("ci"),
            watch,
            no_recording: parsed.flag("no-recording"),
            artifacts_directory: parsed.one("artifacts-dir").map(str::to_owned),
            junit: parsed.one("junit").map(str::to_owned),
            project: super::project_folder(parsed),
        })
    }

    pub fn request(&self) -> RunRequest {
        RunRequest {
            flows: self.flows.clone(),
            tags: self.tags.clone(),
            environment: self.env.clone(),
            variables: variable_values(&self.variables),
            locale: self.locale.clone(),
            device: self.device.clone(),
            // A heal on every save would spend an agent on a half-written flow.
            heal: self.heal.or(self.watch.then_some(HealMode::Off)),
            retries: self.retries,
            trigger: if self.ci { Trigger::Ci } else { Trigger::Cli },
            recording: if self.no_recording {
                Recording::Off
            } else if self.ci {
                Recording::Steps
            } else {
                Recording::Continuous
            },
            keeps_driver: self.keeps_driver(),
            artifacts_directory: self.artifacts_directory.as_deref().map(absolute),
        }
    }

    fn keeps_driver(&self) -> KeepsDriver {
        match (self.watch, self.ci) {
            (true, _) => KeepsDriver::InProcess,
            // A clean start, and no process left behind.
            (false, true) => KeepsDriver::No,
            (false, false) => KeepsDriver::InBackground,
        }
    }

    /// Where `--junit` writes, against the current directory as it is when parsed.
    pub fn junit_file(&self) -> Option<PathBuf> {
        self.junit.as_deref().map(absolute)
    }

    pub async fn execute(self, mut interrupt: Interrupt) -> Result<u8, CrampetError> {
        let engine = engine()?;
        let project = engine.open_project(&self.project).await?;
        if self.watch {
            return Ok(self.watch(&engine, &project, interrupt).await);
        }
        let report = self.run(&engine, &project, &mut interrupt).await?;
        // Written before healing, which takes minutes and may be stopped.
        if let Some(file) = self.junit_file()
            && let Err(error) = report.junit().write(&file)
        {
            // CI would read a missing report as no tests: a run that passed fails without it.
            report_error(&error);
            super::background::say_if_started(&engine).await;
            return Ok(match report.exit_code() {
                0 => 2,
                code => code,
            });
        }
        let code = self
            .follow_up(&engine, &project, &report, &mut interrupt)
            .await;
        super::background::say_if_started(&engine).await;
        Ok(code)
    }

    /// Runs until Ctrl-C: 130 when it stops a run, else 0.
    async fn watch(&self, engine: &Engine, project: &Project, interrupt: Interrupt) -> u8 {
        let mut interrupt = interrupt.or_terminated();
        let mut enter = enter_presses();
        let mut changes = ProjectWatch::new(project);
        let code = loop {
            changes.mark();
            match self.run(engine, project, &mut interrupt).await {
                Ok(report) if report.exit_code() == CANCELLED => break CANCELLED,
                Ok(report) => {
                    self.follow_up(engine, project, &report, &mut interrupt)
                        .await;
                }
                // A flow being edited may not read yet: the next change may fix it.
                Err(error) => {
                    report_error(&error);
                    tracing::error!("{error:#}");
                }
            }
            // Enter during the run isn't a wish for another.
            while enter.try_recv().is_ok() {}
            println!(
                "\nWaiting for a change to a flow or crampet.yaml. Enter runs again, Ctrl-C ends."
            );
            tokio::select! {
                () = interrupt.pressed() => break 0,
                () = changes.changed() => {}
                Some(()) = enter.recv() => {}
            }
            println!();
        };
        engine.shutdown().await;
        code
    }

    /// What comes after a run: the heals of its failures and the fallbacks it passed through, as
    /// its heal mode has them. Returns the command's exit code; nothing here changes the run's
    /// results.
    async fn follow_up(
        &self,
        engine: &Engine,
        project: &Project,
        report: &RunReport,
        interrupt: &mut Interrupt,
    ) -> u8 {
        let code = report.exit_code();
        let Some(run) = report.progress().run.as_ref().map(|run| run.id) else {
            return code;
        };
        if code == CANCELLED {
            return code;
        }
        let (causes, healed) = self.heal_failures(engine, project, &run, interrupt).await;
        // Nothing else names the run that `heal` takes.
        let is_left = causes == 0 || healed.interrupted || healed.unstarted;
        if code == 1 && is_left && self.artifacts_directory.is_none() {
            println!("\nTo repair what failed: crampet heal {run}");
        }
        let promotions = promote(engine, project, &run).await;
        if healed.interrupted || interrupt.is_pressed() {
            return code;
        }
        // The failures' repairs first: one of a file supersedes a promotion in it.
        let applied = heal::auto_apply(engine, project, healed.proposed()).await;
        let promoted = heal::auto_apply(engine, project, promotions).await;
        run_exit_code(code, causes, healed.seen_passing(&applied), promoted.len())
    }

    /// Heals what Engine says the run has to heal on its own; returns how many causes that was.
    async fn heal_failures(
        &self,
        engine: &Engine,
        project: &Project,
        run: &RunId,
        interrupt: &mut Interrupt,
    ) -> (usize, Healed) {
        let mut requests = match engine.automatic_heal_requests(project, run).await {
            Ok(requests) => requests,
            Err(error) => {
                report_error(&error);
                return (0, Healed::default());
            }
        };
        heal::prepare(
            &mut requests,
            &variable_values(&self.variables),
            self.device.as_ref(),
            self.keeps_driver(),
        );
        let causes = requests.len();
        let healed = heal::heal_each(engine, project, requests, interrupt).await;
        if let Some(error) = &healed.no_agent {
            let later = if self.artifacts_directory.is_none() {
                format!("then `crampet heal {run}`")
            } else {
                "then run again".to_owned()
            };
            println!("\nHealing was skipped: {}", error.message);
            println!(
                "hint: sign in with `crampet auth login`, {later}; --heal off runs without healing"
            );
        }
        (causes, healed)
    }

    /// One run session, printed to its end.
    async fn run(
        &self,
        engine: &Engine,
        project: &Project,
        interrupt: &mut Interrupt,
    ) -> Result<RunReport, CrampetError> {
        let handle = engine.start_run(project, self.request()).await?;
        println!("{}", RunReport::header(&handle));
        let stream = engine.events(&handle.session, 1).await;
        let following = RunReport::new(handle.folder.clone()).following(stream);
        tokio::pin!(following);
        let mut cancelling = false;
        // A Ctrl-C cancels the session, and its events are still read to its end for the
        // summary.
        let (report, failure) = loop {
            tokio::select! {
                result = &mut following => break result,
                () = interrupt.pressed(), if !cancelling => {
                    cancelling = true;
                    let engine = engine.clone();
                    let session = handle.session;
                    tokio::spawn(async move { engine.cancel(&session).await });
                }
            }
        };
        println!("{}", report.summary());
        if let Some(error) = report.error() {
            report_error(error);
        }
        if let Some(failure) = &failure {
            report_error(failure);
        }
        Ok(report)
    }
}

/// Proposes the fallbacks the run passed through, and returns the proposals.
async fn promote(engine: &Engine, project: &Project, run: &RunId) -> Vec<SessionId> {
    let proposed = match engine.promote_fallbacks(project, run).await {
        Ok(proposed) => proposed,
        Err(error) => {
            report_error(&error);
            return Vec::new();
        }
    };
    for id in &proposed {
        match heal::repaired_flows(engine, project, id).await {
            Ok(flows) => println!(
                "\nA fallback passed in {flows}. To make it the selector: crampet proposals show {id}"
            ),
            Err(error) => report_error(&error),
        }
    }
    proposed
}

/// Each line read from stdin; none once it's closed, as when a script runs the command.
fn enter_presses() -> mpsc::UnboundedReceiver<()> {
    let (sender, presses) = mpsc::unbounded_channel();
    // A thread, not a runtime's: the read can't be cancelled, and would hold up the exit.
    std::thread::spawn(move || {
        let mut line = Vec::new();
        loop {
            while is_in_background() {
                std::thread::sleep(Duration::from_secs(1));
            }
            line.clear();
            // Bytes: what's typed before Enter may not be UTF-8, and doesn't matter.
            match std::io::stdin().lock().read_until(b'\n', &mut line) {
                Ok(read) if read > 0 && sender.send(()).is_ok() => {}
                _ => return,
            }
        }
    });
    presses
}

/// Whether the shell runs this as a background job (`&`): reading the terminal would suspend it.
#[cfg(unix)]
fn is_in_background() -> bool {
    rustix::termios::tcgetpgrp(std::io::stdin())
        .is_ok_and(|foreground| foreground != rustix::process::getpgrp())
}

#[cfg(not(unix))]
fn is_in_background() -> bool {
    false
}
