//! The commands that set a project up and check the machine: `doctor`, `init`, `inspect`,
//! `build` and `env`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crampet_engine::ValueSummary;
use crampet_engine::doctor::{Item, Requirement, Status, Verdict};
use crampet_engine::value_summary::{Kind, Source};
use crampet_primitives::{CrampetError, Platform};
use crampet_projects::{AppTarget, ProjectDescriptor};

use super::{absolute, engine, folder, platform, project_folder, shown_folder};
use crate::help::UsageError;
use crate::output::Shown;
use crate::parse::Parsed;
use crate::spec::Spec;

/// `crampet doctor`: whether this machine has what Crampet needs, and what to do about what's
/// missing.
pub async fn doctor(clean: bool) -> Result<u8, CrampetError> {
    let engine = engine()?;
    if clean {
        let deleted = engine.delete_created_simulators().await?;
        if deleted.is_empty() {
            println!("No simulators Crampet created.\n");
        } else {
            let names: Vec<&str> = deleted.iter().map(|device| device.name.as_str()).collect();
            println!("Deleted {}.\n", names.join(", "));
        }
    }
    println!("Checking this Mac; the first run from sources builds CrampetDriver…\n");
    let report = engine.doctor().report().await;
    for line in doctor_lines(&report) {
        println!("{line}");
    }
    Ok(if report.verdict() == Verdict::NotReady {
        2
    } else {
        0
    })
}

/// The checks, a blank line and the verdict, as `doctor` prints them.
pub fn doctor_lines(report: &crampet_engine::doctor::DoctorReport) -> Vec<String> {
    let width = Item::ALL
        .iter()
        .map(|item| item.title().chars().count())
        .max()
        .unwrap_or_default();
    let indent = " ".repeat(width + 4);
    let mut lines = Vec::new();
    for check in &report.checks {
        let symbol = match check.status {
            Status::Passed => "✓",
            Status::Warned => "!",
            Status::Failed => "✗",
            Status::Skipped => "-",
        };
        lines.push(format!(
            "{symbol} {:<width$}  {}",
            check.item.title(),
            check.summary
        ));
        if check.status == Status::Failed && check.item.requirement() == Requirement::Agents {
            lines.push(format!(
                "{indent}needed only by `crampet author` and healing"
            ));
        }
        if let Some(hint) = &check.hint {
            lines.push(format!("{indent}hint: {hint}"));
        }
    }
    lines.push(String::new());
    let verdict = match report.verdict() {
        Verdict::Ready => "Ready: runs and agents.",
        Verdict::ReadyForRuns => "Ready for runs; agents (author, healing) need the fixes above.",
        Verdict::NotReady => "Not ready: fix the checks above.",
    };
    lines.push(if report.has_warnings() {
        format!("{verdict} Check the warnings (!) above.")
    } else {
        verdict.to_owned()
    });
    lines
}

/// `crampet init`: makes the app's folder a Crampet project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitCommand {
    pub folder: PathBuf,
    pub scheme: Option<String>,
    pub bundle_id: Option<String>,
    pub device: Option<String>,
}

impl InitCommand {
    pub fn new(_spec: &Spec, parsed: &Parsed) -> Self {
        Self {
            folder: folder(parsed.one("path").unwrap_or(".")),
            scheme: parsed.one("scheme").map(str::to_owned),
            bundle_id: parsed.one("bundle-id").map(str::to_owned),
            device: parsed.one("device").map(str::to_owned),
        }
    }

    pub async fn execute(self) -> Result<u8, CrampetError> {
        println!("Inspecting {}…", shown_folder(&self.folder));
        let project = engine()?
            .init_project(
                &self.folder,
                self.scheme.as_deref(),
                self.bundle_id.as_deref(),
                self.device.as_deref(),
            )
            .await?;
        let app = project.config.targets.ios.as_ref().map_or_else(
            || "none".to_owned(),
            |ios| AppTarget::Ios(ios.clone()).to_string(),
        );
        let pinned = project.config.device.ios.as_ref().map_or_else(
            || "none".to_owned(),
            |ios| {
                format!(
                    "{}, iOS {}",
                    ios.model,
                    ios.os.as_deref().unwrap_or("newest")
                )
            },
        );
        println!(
            "Created .crampet/ in {}\n  \
             crampet.yaml  project id {}\n                \
             app: {app}\n                \
             device: {pinned}\n  \
             flows/        for the project's flow files\n  \
             .gitignore    keeps local files and environments' values out of git\n\
             \n\
             Commit .crampet/, then build the app with `crampet build`.",
            shown_folder(&project.root),
            project.id(),
        );
        Ok(0)
    }
}

/// `crampet inspect`: what kind of app a folder holds and which apps Crampet could test in it.
pub async fn inspect(folder: &Path) -> Result<u8, CrampetError> {
    let descriptor = engine()?.inspect(folder).await?;
    println!("{}", inspection(&descriptor));
    Ok(0)
}

/// The kind, the apps, and what the inspector saw.
pub fn inspection(descriptor: &ProjectDescriptor) -> String {
    let mut lines = vec![format!("Kind: {}", descriptor.kind.title())];
    if let Err(error) = descriptor.check_supported() {
        lines.push(format!("Not supported: {}", error.message));
        if let Some(hint) = &error.hint {
            lines.push(format!("hint: {hint}"));
        }
    }
    if !descriptor.targets.is_empty() {
        lines.push(String::new());
        lines.push("Apps:".to_owned());
        lines.extend(
            descriptor
                .targets
                .iter()
                .map(|target| format!("  {target}")),
        );
    }
    if !descriptor.evidence.is_empty() {
        lines.push(String::new());
        lines.push("Evidence:".to_owned());
        lines.extend(descriptor.evidence.iter().map(|seen| format!("  {seen}")));
    }
    lines.join("\n")
}

/// `crampet build`: builds the app under test as a run would (D47).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildCommand {
    pub platform: Platform,
    pub force: bool,
    pub project: PathBuf,
}

impl BuildCommand {
    pub fn new(spec: &Spec, parsed: &Parsed) -> Result<Self, UsageError> {
        Ok(Self {
            platform: parsed
                .chosen(spec, "platform", platform)?
                .unwrap_or(Platform::Ios),
            force: parsed.flag("force"),
            project: project_folder(parsed),
        })
    }

    pub async fn execute(self) -> Result<u8, CrampetError> {
        let engine = engine()?;
        let project = engine.open_project(&self.project).await?;
        println!("Building{}…", if self.force { " from clean" } else { "" });
        let start = Instant::now();
        let build = engine.build(&project, self.platform, self.force).await?;
        println!(
            "Built {} in {}\n  app          {}\n  fingerprint  {}",
            build.target,
            start.elapsed().shown(),
            build.artifact.display(),
            build.fingerprint
        );
        Ok(0)
    }
}

/// `crampet env import`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvImportCommand {
    pub file: String,
    pub env: String,
    pub project: PathBuf,
}

impl EnvImportCommand {
    pub fn new(spec: &Spec, parsed: &Parsed) -> Result<Self, UsageError> {
        Ok(Self {
            file: parsed.required(spec, "file")?,
            env: parsed.required(spec, "env")?,
            project: project_folder(parsed),
        })
    }

    pub async fn execute(self) -> Result<u8, CrampetError> {
        let source = absolute(&self.file);
        let engine = engine()?;
        let project = engine.open_project(&self.project).await?;
        let names = engine.import_environment(&source, &self.env, &project)?;
        println!(
            "Imported {} value{} into .crampet/env/{}.env",
            names.len(),
            if names.len() == 1 { "" } else { "s" },
            self.env
        );
        for name in names {
            println!("  {name}");
        }
        Ok(0)
    }
}

/// `crampet env list`: an environment's variables and secrets, by name only (D39, D40).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvListCommand {
    pub env: Option<String>,
    pub project: PathBuf,
}

impl EnvListCommand {
    pub fn new(parsed: &Parsed) -> Self {
        Self {
            env: parsed.one("env").map(str::to_owned),
            project: project_folder(parsed),
        }
    }

    pub async fn execute(self) -> Result<u8, CrampetError> {
        let engine = engine()?;
        let project = engine.open_project(&self.project).await?;
        let values = engine.values(self.env.as_deref(), &project)?;
        println!("{}", value_listing(&values, self.env.as_deref()));
        Ok(0)
    }
}

/// Each value's name, kind and where a run gets it, or why there's nothing.
pub fn value_listing(values: &[ValueSummary], environment: Option<&str>) -> String {
    if values.is_empty() {
        return match environment {
            None => "Nothing. Pass --env <name>, or set SECRET_<NAME>.".to_owned(),
            Some(environment) => {
                format!("Nothing: {environment} declares no vars or secrets in crampet.yaml.")
            }
        };
    }
    let width = values
        .iter()
        .map(|value| value.name.chars().count())
        .max()
        .unwrap_or_default();
    values
        .iter()
        .map(|value| {
            let kind = match value.kind {
                Kind::Secret => "secret  ",
                Kind::Variable => "variable",
            };
            format!(
                "{:<pad$}{kind}  {}",
                value.name,
                origin(value, environment),
                pad = width + 2
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where a run gets the value, and what it overrides.
fn origin(value: &ValueSummary, environment: Option<&str>) -> String {
    let places: Vec<String> = value
        .sources
        .iter()
        .map(|source| match source {
            Source::Environment => {
                let prefix = if value.kind == Kind::Secret {
                    "SECRET_"
                } else {
                    ""
                };
                format!("${prefix}{}", value.name)
            }
            Source::File => format!(".crampet/env/{}.env", environment.unwrap_or_default()),
        })
        .collect();
    match places.as_slice() {
        [] => "not set".to_owned(),
        [only] => only.clone(),
        [first, rest @ ..] => format!("{first} (overrides {})", rest.join(", ")),
    }
}
