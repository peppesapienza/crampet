//! Every port of `crampet-workspace`, through `EngineServices`, without a window.

#[path = "../../engine/tests/support/mod.rs"]
mod engine_support;
mod support;

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_agents::{AgentBackend, ClaudeCodeResult, Turn};
use crampet_engine::session_event::SessionState;
use crampet_engine::{AuthoringReply, AuthoringRequest};

use crampet_execution::StepPath;
use crampet_flows::StepId;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SessionId};
use crampet_projects::AppTarget;
use crampet_projects::XcodeApp;
use crampet_projects::config::{AgentProgram, AgentRole, Container, IosTarget};
use crampet_workspace::authoring::AuthoringSessions;
use crampet_workspace::device::DeviceStreaming;
use crampet_workspace::evidence::EvidenceReading;
use crampet_workspace::flows::FlowCatalog;
use crampet_workspace::runs::RunLauncher;
use crampet_workspace::sessions::{SessionEvents, SessionListing};
use crampet_workspace::settings::{AgentAccess, ProjectConfiguring};
use crampet_workspace::welcome::{Doctoring, ProjectInitializing, RecentProjectListing};
use crampet_workspace::window::{ProjectOpening, ProjectServices};
use engine_support::runs::{HangingDriver, Setup, flow, on_sim_1, set_up};
use support::{Harness, MirroredDevice, block_on, eventually, final_state, runtime, services};

fn only(flow: &str) -> crampet_engine::RunRequest {
    crampet_engine::RunRequest {
        flows: vec![FlowId::new(flow)],
        ..on_sim_1()
    }
}

/// Runs `flow` to its end and returns the session.
fn ran(harness: &Harness, flow: &str) -> SessionId {
    block_on(async {
        let session = harness
            .services
            .launch(&harness.project, only(flow))
            .await
            .unwrap();
        let entries = harness.services.events(&session, 1).await.collect().await;
        assert_eq!(
            final_state(&entries.unwrap()),
            Some(SessionState::Completed)
        );
        session
    })
}

/// A window takes one value for all of them.
#[test]
fn the_services_are_what_a_project_window_needs() {
    fn takes<S: ProjectServices + Doctoring + RecentProjectListing + ProjectInitializing>(_: &S) {}
    takes(&*Harness::new(Setup::default()).services);
}

#[test]
fn launches_a_run_follows_its_events_and_lists_it() {
    let harness = Harness::new(Setup::default());
    let session = ran(&harness, "a.home");
    block_on(async {
        let all = harness.services.events(&session, 1).await.collect().await;
        let from_the_second = harness.services.events(&session, 2).await.collect().await;
        assert_eq!(from_the_second.unwrap(), all.unwrap()[1..]);

        let sessions = harness.services.sessions(&harness.project, 10).await;
        let ids: Vec<SessionId> = sessions.unwrap().iter().map(|s| s.id).collect();
        assert_eq!(ids, [session]);

        let simulators = harness.services.simulators().await.unwrap();
        assert_eq!(simulators[0].name, "iPhone 17");
    });
}

#[test]
fn a_cancelled_run_has_ended_when_cancel_returns() {
    let harness = Harness::new(Setup {
        ui: Some(crampet_device_test_support::ui_driver(&Arc::new(
            HangingDriver,
        ))),
        ..Setup::default()
    });
    block_on(async {
        let session = harness
            .services
            .launch(&harness.project, only("b.next"))
            .await
            .unwrap();
        RunLauncher::cancel(&*harness.services, &session).await;
        let entries = harness.services.events(&session, 1).await.collect().await;
        assert_eq!(
            final_state(&entries.unwrap()),
            Some(SessionState::Cancelled)
        );
    });
}

#[test]
fn reads_checks_and_saves_flows() {
    let harness = Harness::new(Setup::default());
    let (services, project) = (&harness.services, &harness.project);
    assert_eq!(
        services.flows_folder(project),
        project.root.join(".crampet").join("flows")
    );
    block_on(async {
        let before = services.all_flows(project).await.unwrap().len();
        let text = flow(
            "e.new",
            r#"assertVisible: { selector: { id: "home.title" } }"#,
            None,
        );

        let checked = services.check_flow(&text, None, project).await.unwrap();
        assert_eq!(checked.id, FlowId::new("e.new"));
        assert_eq!(services.all_flows(project).await.unwrap().len(), before);
        let error = services
            .check_flow(&text, Some(&FlowId::new("a.home")), project)
            .await
            .unwrap_err();
        assert_eq!(error.code, Code::FlowInvalid);

        services.save_flow(&text, None, project).await.unwrap();
        assert_eq!(services.all_flows(project).await.unwrap().len(), before + 1);
        assert!(services.last_results(project).await.unwrap().is_empty());
    });
    ran(&harness, "a.home");
    let results = block_on(services.last_results(project)).unwrap();
    assert!(results.contains_key(&FlowId::new("a.home")));
}

#[test]
fn reads_a_sessions_evidence() {
    let harness = Harness::new(Setup::default());
    // Leaves the app on the screen `b.next` looks for.
    ran(&harness, "a.home");
    let first = ran(&harness, "b.next");
    let second = ran(&harness, "b.next");
    block_on(async {
        let evidence = harness.services.evidence(&second).await.unwrap();
        let file = evidence
            .files
            .iter()
            .find(|file| file.path.ends_with(".snapshot.json"))
            .expect("a passed step leaves its snapshot");
        let snapshot = harness.services.snapshot(&file.file).await.unwrap();
        assert_ne!(snapshot.root.children.len(), 0);

        let step = StepPath::new(vec![StepId("s1".to_owned())]);
        let green = harness
            .services
            .last_green_evidence(&FlowId::new("b.next"), &step, &second)
            .await
            .unwrap()
            .expect("the first run passed");
        assert_eq!(green.session, first);

        let error = harness.services.evidence(&SessionId::new()).await;
        assert_eq!(error.unwrap_err().code, Code::InvalidArguments);
    });
}

/// Agents that never answer, so a session stays where it is.
#[derive(Debug)]
struct SilentAgents;

#[async_trait]
impl AgentBackend for SilentAgents {
    async fn run(&self, _: Turn) -> Result<ClaudeCodeResult, CrampetError> {
        std::future::pending().await
    }
}

#[test]
fn starts_replies_to_and_cancels_an_authoring_session() {
    let runtime = runtime();
    let (_, platform, project) = runtime.block_on(set_up(Setup::default()));
    let engine = engine_support::engine_with(platform.adapters().with_agents(SilentAgents));
    let services = services(&runtime, &engine);
    block_on(async {
        let request = AuthoringRequest {
            device: on_sim_1().device,
            ..AuthoringRequest::new("Go to the next screen")
        };
        let session = services
            .start_authoring_session(&project, request)
            .await
            .unwrap();
        // It's planning: there's no plan to approve yet.
        services
            .reply(&session, AuthoringReply::ApprovePlan)
            .await
            .unwrap_err();
        AuthoringSessions::cancel(&*services, &session).await;
        let entries = services.events(&session, 1).await.collect().await;
        assert_ne!(entries.unwrap().len(), 0);
        let after = services.reply(&session, AuthoringReply::ApprovePlan).await;
        assert_eq!(after.unwrap_err().code, Code::InvalidArguments);
    });
}

#[test]
fn streams_a_running_sessions_frames() {
    let device = Arc::new(MirroredDevice::default());
    let harness = Harness::new(Setup {
        ui: Some(device.driver()),
        ..Setup::default()
    });
    block_on(async {
        let unknown = harness.services.frames(&SessionId::new(), 0.25).await;
        assert_eq!(unknown.unwrap_err().code, Code::InvalidArguments);

        let session = harness
            .services
            .launch(&harness.project, only("b.next"))
            .await
            .unwrap();
        let mut frames = harness.services.frames(&session, 0.25).await.unwrap();
        for _ in 0..3 {
            frames.next().await.unwrap().unwrap();
        }
        // The other scale is the session's screen recording (0.33).
        let mut scales = device.scales();
        scales.retain(|scale| scale.to_bits() != 0.33_f64.to_bits());
        assert!(scales.len() >= 3);
        assert_eq!(scales, vec![0.25; scales.len()]);
        RunLauncher::cancel(&*harness.services, &session).await;
    });
}

#[test]
fn sets_a_roles_agent_in_the_project() {
    let harness = Harness::new(Setup::default());
    let project = block_on(harness.services.set_agent(
        AgentRole::Planner,
        Some(AgentProgram::Claude),
        Some("opus"),
        &harness.project,
    ))
    .unwrap();
    let reopened = block_on(harness.services.open_project(&project.root)).unwrap();
    assert_eq!(reopened.config, project.config);
    let yaml = fs::read_to_string(project.root.join(".crampet/crampet.yaml")).unwrap();
    assert!(yaml.contains("opus"), "{yaml}");
}

#[test]
fn opens_a_project_and_lists_it_as_recent() {
    let harness = Harness::new(Setup::default());
    block_on(async {
        let root = &harness.project.root;
        let opened = harness.services.open_project(&root.join(".crampet")).await;
        assert_eq!(opened.unwrap().id(), harness.project.id());
        let recent = harness.services.recent_projects().await;
        assert!(recent.iter().any(|known| known.id == *harness.project.id()));
        let nothing = harness
            .services
            .open_project(&engine_support::folder())
            .await;
        assert!(nothing.is_err());
    });
}

#[test]
fn inspects_a_folder_and_makes_it_a_project() {
    let app = XcodeApp {
        target: "App".to_owned(),
        bundle_id: "com.example.app".to_owned(),
        configuration: "Debug".to_owned(),
    };
    let engine = engine_support::engine_with(engine_support::fake_adapters(
        vec![engine_support::simulator("iPhone 17", "27.0")],
        BTreeMap::from([("App".to_owned(), vec![app])]),
        Arc::new(engine_support::FakeBuildStrategy::default()),
    ));
    let runtime = runtime();
    let services = services(&runtime, &engine);
    let root = engine_support::folder();
    fs::create_dir_all(root.join("App.xcodeproj")).unwrap();
    block_on(async {
        services.inspect(&root).await.unwrap();
        let target = AppTarget::Ios(IosTarget::new(
            Container::Project("App.xcodeproj".to_owned()),
            "App",
            "com.example.app",
        ));
        let project = services.init_project(&root, target, None).await.unwrap();
        assert_eq!(services.open_project(&root).await.unwrap(), project);
    });
}

#[test]
fn keeps_the_agents_sign_in_settings() {
    let harness = Harness::new(Setup::default());
    let services = &harness.services;
    assert_eq!(
        services.isolated_claude_config_directory(),
        harness.engine.isolated_claude_config_directory()
    );
    block_on(async {
        let empty = services.save_api_key("  ").await.unwrap_err();
        assert_eq!(empty.code, Code::InvalidArguments);
        services.save_api_key("sk-ant-test").await.unwrap();
        services.remove_api_key().await.unwrap();

        services
            .set_agent_variable("AWS_REGION", "eu-west-1", false)
            .await
            .unwrap();
        let listed = harness.engine.agent_variables().await.unwrap();
        assert!(listed.iter().any(|variable| variable.name == "AWS_REGION"));
        services.remove_agent_variable("AWS_REGION").await.unwrap();
        assert_eq!(harness.engine.agent_variables().await.unwrap().len(), 0);

        let directory = engine_support::folder();
        services
            .set_claude_config_directory(Some(&directory))
            .await
            .unwrap();
        services.set_claude_config_directory(None).await.unwrap();

        let missing = directory.join("no-claude-here");
        let error = services.set_claude_path(Some(&missing)).await.unwrap_err();
        assert_eq!(error.code, Code::AgentBackendUnavailable);
        services.set_claude_path(None).await.unwrap();
    });
}

/// With a `claude` that only fails, so nothing reaches the machine's own: signing in would open
/// a browser.
#[cfg(unix)]
#[test]
fn reaches_claude_to_sign_in_and_out() {
    use std::os::unix::fs::PermissionsExt;

    let harness = Harness::new(Setup::default());
    let services = &harness.services;
    let claude = engine_support::folder().join("claude");
    fs::write(&claude, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
    block_on(async {
        services.set_claude_path(Some(&claude)).await.unwrap();
        services.save_api_key("sk-ant-test").await.unwrap();
        let sign_in = services.agent_sign_in(None, false).await;
        assert_eq!(sign_in.claude_path.as_deref(), Some(claude.as_path()));
        assert!(sign_in.has_stored_key);
        let again = services.agent_sign_in(Some(&sign_in), true).await;
        assert_eq!(again.claude_path, sign_in.claude_path);

        let command = services.claude_login_command().await.unwrap();
        assert!(command.contains("auth login"), "{command}");
        services.sign_in_with_claude().await.unwrap_err();
        services.sign_out_of_claude().await.unwrap_err();
        services.test_agent_sign_in().await.unwrap_err();
    });
}

/// The real checks of this host, whatever they find. Dropping them after the first stops the
/// rest, which take the better part of a minute.
#[test]
fn streams_the_doctors_checks_until_dropped() {
    let harness = Harness::new(Setup::default());
    #[cfg(unix)]
    {
        // Not the machine's `claude`: its checks would read the user's own login.
        use std::os::unix::fs::PermissionsExt;
        let claude = engine_support::folder().join("claude");
        fs::write(&claude, "#!/bin/sh\nexit 1\n").unwrap();
        fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
        harness.engine.set_claude_path(Some(&claude)).unwrap();
    }
    let before = harness.tasks();
    let mut checks = harness.services.doctor();
    assert!(block_on(checks.next()).is_some());

    drop(checks);
    eventually("the doctor's tasks end", || harness.tasks() <= before);
}
