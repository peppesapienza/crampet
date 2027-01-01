//! Every port of `crampet-workspace`, through `EngineServices`, without a window.

use crate::engine_support;
use crate::support;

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
use crampet_workspace::window::ProjectOpening;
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

#[test]
fn launches_a_run_follows_its_events_and_lists_it() {
    // Given a fake project
    let harness = Harness::new(Setup::default());

    // When a flow runs through the services
    let session = ran(&harness, "a.home");
    block_on(async {
        // Then its events, listing and simulators read back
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
    // Given a run whose steps hang
    let harness = Harness::new(Setup {
        ui: Some(crampet_device_test_support::ui_driver(&Arc::new(
            HangingDriver,
        ))),
        ..Setup::default()
    });
    block_on(async {
        // When it's launched and cancelled
        let session = harness
            .services
            .launch(&harness.project, only("b.next"))
            .await
            .unwrap();
        RunLauncher::cancel(&*harness.services, &session).await;

        // Then its log already says cancelled
        let entries = harness.services.events(&session, 1).await.collect().await;
        assert_eq!(
            final_state(&entries.unwrap()),
            Some(SessionState::Cancelled)
        );
    });
}

#[test]
fn reads_checks_and_saves_flows() {
    // Given a project and a new flow's text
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

        // When it's checked, also under another flow's id
        let checked = services.check_flow(&text, None, project).await.unwrap();

        // Then nothing is written and the id can't change
        assert_eq!(checked.id, FlowId::new("e.new"));
        assert_eq!(services.all_flows(project).await.unwrap().len(), before);
        let error = services
            .check_flow(&text, Some(&FlowId::new("a.home")), project)
            .await
            .unwrap_err();
        assert_eq!(error.code, Code::FlowInvalid);

        // When it's saved
        services.save_flow(&text, None, project).await.unwrap();

        // Then it's listed, with no result yet
        assert_eq!(services.all_flows(project).await.unwrap().len(), before + 1);
        assert!(services.last_results(project).await.unwrap().is_empty());
    });

    // When a flow runs
    ran(&harness, "a.home");

    // Then its result is listed
    let results = block_on(services.last_results(project)).unwrap();
    assert!(results.contains_key(&FlowId::new("a.home")));
}

#[test]
fn reads_a_sessions_evidence() {
    // Given the same flow run twice
    let harness = Harness::new(Setup::default());
    // Leaves the app on the screen `b.next` looks for.
    ran(&harness, "a.home");
    let first = ran(&harness, "b.next");
    let second = ran(&harness, "b.next");
    block_on(async {
        // When the second run's evidence is read
        let evidence = harness.services.evidence(&second).await.unwrap();

        // Then files, snapshots and the last green run come, and unknown sessions don't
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
    // Given agents that never answer
    let runtime = runtime();
    let (_, platform, project) = runtime.block_on(set_up(Setup::default()));
    let engine = engine_support::engine_with(platform.adapters().with_agents(SilentAgents));
    let services = services(&runtime, &engine);
    block_on(async {
        // When a session starts, is replied to early, and is cancelled
        let request = AuthoringRequest {
            device: on_sim_1().device,
            ..AuthoringRequest::new("Go to the next screen")
        };
        let session = services
            .start_authoring_session(&project, request)
            .await
            .unwrap();
        // It's planning: there's no plan to approve yet.
        let early = services.reply(&session, AuthoringReply::ApprovePlan).await;
        AuthoringSessions::cancel(&*services, &session).await;

        // Then both early and late replies are refused, and the log reads
        early.unwrap_err();
        let entries = services.events(&session, 1).await.collect().await;
        assert_ne!(entries.unwrap().len(), 0);
        let after = services.reply(&session, AuthoringReply::ApprovePlan).await;
        assert_eq!(after.unwrap_err().code, Code::InvalidArguments);
    });
}

#[test]
fn streams_a_running_sessions_frames() {
    // Given a device with a screen
    let device = Arc::new(MirroredDevice::default());
    let harness = Harness::new(Setup {
        ui: Some(device.driver()),
        ..Setup::default()
    });
    block_on(async {
        // When frames are asked of no session, then of a run
        let unknown = harness.services.frames(&SessionId::new(), 0.25).await;
        assert_eq!(unknown.unwrap_err().code, Code::InvalidArguments);

        let session = harness
            .services
            .launch(&harness.project, only("b.next"))
            .await
            .unwrap();

        // Then they stream at the scale asked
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
    // Given a project
    let harness = Harness::new(Setup::default());

    // When the planner's model is set
    let project = block_on(harness.services.set_agent(
        AgentRole::Planner,
        Some(AgentProgram::Claude),
        Some("opus"),
        &harness.project,
    ))
    .unwrap();

    // Then it's in crampet.yaml
    let reopened = block_on(harness.services.open_project(&project.root)).unwrap();
    assert_eq!(reopened.config, project.config);
    let yaml = fs::read_to_string(project.root.join(".crampet/crampet.yaml")).unwrap();
    assert!(yaml.contains("opus"), "{yaml}");
}

#[test]
fn opens_a_project_and_lists_it_as_recent() {
    // Given a project
    let harness = Harness::new(Setup::default());
    block_on(async {
        // When it's opened by its .crampet folder
        let root = &harness.project.root;
        let opened = harness.services.open_project(&root.join(".crampet")).await;

        // Then it's listed as recent, and a plain folder doesn't open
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
    // Given a folder with an Xcode project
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
        // When it's inspected and set up
        services.inspect(&root).await.unwrap();
        let target = AppTarget::Ios(IosTarget::new(
            Container::Project("App.xcodeproj".to_owned()),
            "App",
            "com.example.app",
        ));
        let project = services.init_project(&root, target, None).await.unwrap();

        // Then it opens as that project
        assert_eq!(services.open_project(&root).await.unwrap(), project);
    });
}

#[test]
fn keeps_the_agents_sign_in_settings() {
    // Given the services
    let harness = Harness::new(Setup::default());
    let services = &harness.services;
    assert_eq!(
        services.isolated_claude_config_directory(),
        harness.engine.isolated_claude_config_directory()
    );
    block_on(async {
        // When a key, a variable, a directory and a path are set and removed
        let empty = services.save_api_key("  ").await.unwrap_err();

        // Then each reaches Engine, and bad values are refused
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

    // Given a `claude` that only fails
    let harness = Harness::new(Setup::default());
    let services = &harness.services;
    let claude = engine_support::folder().join("claude");
    fs::write(&claude, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
    block_on(async {
        // When it's used to read, sign in, sign out and test
        services.set_claude_path(Some(&claude)).await.unwrap();
        services.save_api_key("sk-ant-test").await.unwrap();
        let sign_in = services.agent_sign_in(None, false).await;

        // Then the settings read back and each action fails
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
    // Given the doctor, checking this host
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

    // When the first check is read and the stream dropped
    let mut checks = harness.services.doctor();
    assert!(block_on(checks.next()).is_some());

    // Then the rest stop
    drop(checks);
    eventually("the doctor's tasks end", || harness.tasks() <= before);
}
