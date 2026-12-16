//! `crampet run`: runs the project's flows on a simulator, deterministically: no LLM, so no API
//! key (boundary 4). Each option is one of `RunRequest`'s (D51).

use std::collections::BTreeMap;
use std::path::PathBuf;

use crampet_device::{DeviceId, DeviceLocale};
use crampet_engine::RunRequest;
use crampet_execution::{HealMode, Trigger};
use crampet_primitives::{CrampetError, FlowId};

use super::{VariableAssignment, absolute, device_options, engine, heal_mode};
use crate::help::UsageError;
use crate::interrupt::Interrupt;
use crate::output::report_error;
use crate::parse::Parsed;
use crate::report::RunReport;
use crate::spec::Spec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCommand {
    pub flows: Vec<FlowId>,
    pub tags: Vec<String>,
    pub env: Option<String>,
    pub variables: Vec<VariableAssignment>,
    pub locale: Option<DeviceLocale>,
    pub device: Option<DeviceId>,
    pub heal: HealMode,
    pub ci: bool,
    pub no_recording: bool,
    pub artifacts_directory: Option<String>,
    pub junit: Option<String>,
    pub project: PathBuf,
}

impl RunCommand {
    pub fn new(spec: &Spec, parsed: &Parsed) -> Result<Self, UsageError> {
        let variables = parsed.transformed_many(spec, "var", VariableAssignment::new)?;
        let (locale, device) = device_options(spec, parsed)?;
        let heal = parsed
            .chosen(spec, "heal", heal_mode)?
            .unwrap_or(HealMode::Off);
        Ok(Self {
            flows: parsed.many("flow").into_iter().map(FlowId::new).collect(),
            tags: parsed.many("tag"),
            env: parsed.one("env").map(str::to_owned),
            variables,
            locale,
            device,
            heal,
            ci: parsed.flag("ci"),
            no_recording: parsed.flag("no-recording"),
            artifacts_directory: parsed.one("artifacts-dir").map(str::to_owned),
            junit: parsed.one("junit").map(str::to_owned),
            project: super::project_folder(parsed),
        })
    }

    pub fn request(&self) -> RunRequest {
        // A later `--var` with the same name wins.
        let variables: BTreeMap<String, String> = self
            .variables
            .iter()
            .map(|assignment| (assignment.name.clone(), assignment.value.clone()))
            .collect();
        RunRequest {
            flows: self.flows.clone(),
            tags: self.tags.clone(),
            environment: self.env.clone(),
            variables,
            locale: self.locale.clone(),
            device: self.device.clone(),
            heal: self.heal,
            trigger: if self.ci { Trigger::Ci } else { Trigger::Cli },
            record_screen: !self.no_recording,
            keeps_driver: false,
            artifacts_directory: self.artifacts_directory.as_deref().map(absolute),
        }
    }

    /// Where `--junit` writes, against the current directory as it is when parsed.
    pub fn junit_file(&self) -> Option<PathBuf> {
        self.junit.as_deref().map(absolute)
    }

    pub async fn execute(self, mut interrupt: Interrupt) -> Result<u8, CrampetError> {
        let engine = engine()?;
        let project = engine.open_project(&self.project).await?;
        let handle = engine.start_run(&project, self.request()).await?;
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
        if let Some(file) = self.junit_file()
            && let Err(error) = report.junit().write(&file)
        {
            // CI would read a missing report as no tests: a run that passed fails without it.
            report_error(&error);
            return Ok(match report.exit_code() {
                0 => 2,
                code => code,
            });
        }
        Ok(report.exit_code())
    }
}
