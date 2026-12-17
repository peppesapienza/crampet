//! What several suites share: the fake project the Swift tests' `Project.fake` builds.

#![allow(dead_code, reason = "each test binary uses some of the support")]

use std::collections::BTreeMap;
use std::path::PathBuf;

use crampet_primitives::ProjectId;
use crampet_projects::config::{Container, Environment, IosDevice, IosTarget, Services, Targets};
use crampet_projects::{Project, ProjectConfig};

pub const PROJECT_ID: &str = "3F2504E0-4F89-41D3-9A0C-0305E82C3301";

/// `/work/app`, on every OS.
pub fn work_app() -> PathBuf {
    PathBuf::from("/work/app")
}

/// `Project.fake`: an iOS app at `/work/app`, with these environments and the pinned model.
pub fn project(environments: &[&str], model: Option<&str>) -> Project {
    project_at(work_app(), environments, model)
}

pub fn project_at(root: PathBuf, environments: &[&str], model: Option<&str>) -> Project {
    let target = IosTarget::new(
        Container::Project("App.xcodeproj".to_owned()),
        "App",
        "com.example.app",
    );
    let mut config = ProjectConfig::new(ProjectId::new(PROJECT_ID), Targets { ios: Some(target) })
        .expect("a config with a target");
    config.environments = environments
        .iter()
        .map(|name| {
            (
                (*name).to_owned(),
                Environment::new(Vec::new(), Vec::new()).expect("an empty environment"),
            )
        })
        .collect::<BTreeMap<_, _>>();
    config.device.ios = model.map(|model| IosDevice {
        model: model.to_owned(),
        os: None,
        services: Services::default(),
    });
    Project::new(root, config)
}

pub fn fake() -> Project {
    project(&[], None)
}

/// An entry as the log numbers and stamps it.
pub fn entry(
    seq: u64,
    at: std::time::SystemTime,
    event: crampet_engine::session_event::SessionEvent,
) -> crampet_engine::session_event::SessionEntry {
    crampet_engine::session_event::SessionEntry { seq, at, event }
}

/// `Date(timeIntervalSince1970: seconds)`.
pub fn date(seconds: f64) -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(seconds)
}
