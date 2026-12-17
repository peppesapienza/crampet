//! `crampet services`: which system services the project's simulator goes without (D84), in
//! `crampet.yaml`.

use std::path::PathBuf;

use crampet_engine::Engine;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, SystemService};
use crampet_projects::config::{Services, ServicesChange};

use super::{engine, project_folder};
use crate::help::UsageError;
use crate::parse::Parsed;
use crate::spec::Spec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServicesCommand {
    pub change: Option<ServicesChange>,
    pub project: PathBuf,
}

impl ServicesCommand {
    pub fn new(spec: &Spec, parsed: &Parsed) -> Result<Self, UsageError> {
        Ok(Self {
            change: match spec.name {
                "on" | "off" => Some(ServicesChange::Set(
                    named(&parsed.required_many(spec, "services")?)?,
                    spec.name == "on",
                )),
                "fast" => Some(ServicesChange::Replace(Services::Fast {
                    keep: named(&parsed.many("keep"))?.into_iter().collect(),
                })),
                "reset" => Some(ServicesChange::Replace(Services::default())),
                _ => None,
            },
            project: project_folder(parsed),
        })
    }

    pub async fn execute(self) -> Result<u8, CrampetError> {
        let mut project = engine()?.open_project(&self.project).await?;
        if let Some(change) = &self.change {
            project = Engine::set_services(change, &project)?;
        }
        let Some(ios) = &project.config.device.ios else {
            return Err(CrampetError::new(
                Code::ConfigInvalid,
                "crampet.yaml names no iOS simulator to run on",
            )
            .with_hint("Set device.ios.model, such as iPhone 17"));
        };
        for line in service_lines(&ios.services) {
            println!("{line}");
        }
        Ok(0)
    }
}

fn named(words: &[String]) -> Result<Vec<SystemService>, UsageError> {
    words
        .iter()
        .map(|word| {
            SystemService::from_keyword(word).ok_or_else(|| {
                let all: Vec<&str> = SystemService::ALL.iter().map(|s| s.as_str()).collect();
                UsageError::Validation(format!(
                    "`{word}` isn't a system service. They are: {}.",
                    all.join(", ")
                ))
            })
        })
        .collect()
}

/// The mode, a blank line and every service: whether it's on, and what an app needs it for.
pub fn service_lines(services: &Services) -> Vec<String> {
    let off = services.off().len();
    let mode = match services {
        Services::Fast { keep } if keep.is_empty() => {
            "Fast mode: every system service below is off.".to_owned()
        }
        Services::Fast { keep } => {
            let keep: Vec<&str> = keep.iter().map(|service| service.as_str()).collect();
            format!("Fast mode: off, except {}.", keep.join(", "))
        }
        Services::Without(_) if off == 0 => {
            "Every system service is on. `crampet services fast` turns them off.".to_owned()
        }
        Services::Without(_) => format!("{off} of {} are off.", SystemService::ALL.len()),
    };
    let width = SystemService::ALL
        .iter()
        .map(|service| service.as_str().len())
        .max()
        .unwrap_or_default();
    let rows = SystemService::ALL.iter().map(|service| {
        let state = if services.is_on(*service) {
            "on "
        } else {
            "off"
        };
        format!(
            "  {state}  {:<width$}  {}",
            service.as_str(),
            service.needed_for()
        )
    });
    [mode, String::new()].into_iter().chain(rows).collect()
}
