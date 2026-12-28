//! Commands that keep their driver in the background service (ADR-0020), on a fake platform: the
//! service is an engine of its own in this process, reached over its real connection.

mod support;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crampet_device::DeviceId;
use crampet_device_test_support::{ScriptedDriver, ui_driver};
use crampet_engine::session_event::{SessionEvent, SessionState};
use crampet_engine::{
    DeviceRequest, Engine, EngineConfiguration, KeepsDriver, RunHandle, RunRequest,
};
use crampet_primitives::FlowId;
use crampet_projects::Project;
use support::runs::{Foreground, HangingDriver, Setup, flow, on_sim_1, screens, set_up};
use support::{FakePlatform, Stops, collect};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// A service, and the commands of one store.
struct Commands {
    project: Project,
    platform: FakePlatform,
    configuration: EngineConfiguration,
    service: Option<(oneshot::Sender<()>, JoinHandle<()>)>,
}

impl Commands {
    async fn new(setup: Setup) -> Self {
        let (engine, platform, project) = set_up(setup).await;
        // Nothing can be started from it, so only the service started here answers.
        let configuration = engine
            .configuration()
            .clone()
            .with_background(Some("/nowhere/crampet".into()));
        let mut commands = Self {
            project,
            platform,
            configuration,
            service: None,
        };
        commands.serve().await;
        commands
    }

    async fn serve(&mut self) {
        let engine = self.engine();
        let (end, ended) = oneshot::channel();
        let serving = tokio::spawn(async move {
            engine
                .serve_background(async {
                    let _ = ended.await;
                })
                .await
                .unwrap();
        });
        self.service = Some((end, serving));
        while self.engine().background_status().await.is_none() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Ends the service in order, as SIGTERM does.
    async fn end_service(&mut self) {
        let (end, serving) = self.service.take().unwrap();
        let _ = end.send(());
        serving.await.unwrap();
    }

    /// Each command is an engine of its own.
    fn engine(&self) -> Engine {
        Engine::with_adapters(self.configuration.clone(), self.platform.adapters())
    }

    async fn run(&self, request: RunRequest) -> (RunHandle, SessionState) {
        let engine = self.engine();
        let handle = engine.start_run(&self.project, request).await.unwrap();
        let entries = collect(engine.events(&handle.session, 1).await).await;
        let SessionEvent::StateChanged { state, .. } = entries.last().unwrap().event else {
            panic!("a session ends with a state")
        };
        (handle, state)
    }

    /// What happened to drivers, in order.
    fn drivers(&self) -> Vec<String> {
        let mut log = self.platform.log();
        log.retain(|call| {
            call.ends_with("Driver") && call != "buildDriver"
                || call.starts_with("startDriver")
                || call == "abortDriverStart"
        });
        log
    }

    async fn wait_for(&self, last: &str) {
        let waiting = async {
            while self.drivers().last().is_none_or(|call| call != last) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .unwrap_or_else(|_| panic!("no {last}: {:?}", self.drivers()));
    }
}

fn in_background() -> RunRequest {
    RunRequest {
        flows: vec![FlowId::new("b.next")],
        keeps_driver: KeepsDriver::InBackground,
        ..on_sim_1()
    }
}

fn in_staging() -> RunRequest {
    RunRequest {
        environment: Some("staging".to_owned()),
        ..in_background()
    }
}

const STARTED: &str = "startDriver sim-1";

#[tokio::test]
async fn the_next_command_uses_the_driver_until_the_service_ends() {
    let mut commands = Commands::new(Setup::default()).await;

    for _ in 0..2 {
        assert_eq!(
            commands.run(in_background()).await.1,
            SessionState::Completed
        );
    }
    let status = commands.engine().background_status().await.unwrap();
    assert_eq!((status.in_use, status.kept.len()), (0, 1));
    assert_eq!(status.kept[0].device, support::sim_1());
    commands.end_service().await;

    assert_eq!(
        commands.drivers(),
        [
            STARTED,
            "restDriver",
            "reuseDriver",
            "restDriver",
            "stopDriver"
        ]
    );
    assert!(commands.engine().background_status().await.is_none());
}

#[tokio::test]
async fn each_command_gets_its_log_and_the_store_no_secret() {
    let commands = Commands::new(Setup {
        typed: Some("4321"),
        staging: Some("SECRET_PIN=4321\n"),
        ..Setup::default()
    })
    .await;

    let (first, _) = commands.run(in_staging()).await;
    let (second, _) = commands.run(in_staging()).await;

    for handle in [first, second] {
        let log = fs::read_to_string(handle.folder.artifacts().join("driver.log")).unwrap();
        assert_eq!(log, "Type '${secrets.PIN}' into Application\n");
    }
    assert!(commands.drivers().contains(&"reuseDriver".to_owned()));
    assert_no_file_holds("4321", &commands.configuration.store);
}

fn assert_no_file_holds(secret: &str, folder: &Path) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            assert_no_file_holds(secret, &path);
        } else if path.extension().is_none_or(|extension| extension != "lock") {
            // A held lock can't be read on Windows, and nothing is written to one.
            let holds = fs::read(&path)
                .unwrap()
                .windows(secret.len())
                .any(|window| window == secret.as_bytes());
            assert!(!holds, "{}", path.display());
        }
    }
}

/// A late line of the driver's could show the first run's secret, which the second can't hide.
#[tokio::test]
async fn a_command_without_the_last_one_s_secrets_gets_its_own_driver() {
    let commands = Commands::new(Setup {
        staging: Some("SECRET_PIN=4321\n"),
        ..Setup::default()
    })
    .await;

    commands.run(in_background()).await;
    commands.run(in_staging()).await;
    commands.run(in_background()).await;

    assert_eq!(
        commands.drivers(),
        [
            STARTED,
            "restDriver",
            // One that knows more secrets can use it.
            "reuseDriver",
            "restDriver",
            "stopDriver",
            STARTED,
            "restDriver"
        ]
    );
}

#[tokio::test]
async fn a_command_that_dies_has_its_driver_stopped() {
    let commands = Commands::new(Setup {
        ui: Some(ui_driver(&Arc::new(HangingDriver))),
        ..Setup::default()
    })
    .await;

    // A runtime of its own, whose end takes the command's connection with it, as a kill does.
    let (engine, project) = (commands.engine(), commands.project.clone());
    let command = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let handle = engine.start_run(&project, in_background()).await.unwrap();
            let mut events = engine.events(&handle.session, 1).await;
            while let Some(entry) = events.next().await {
                if matches!(entry.unwrap().event, SessionEvent::RunStepStarted { .. }) {
                    break;
                }
            }
        });
        runtime.shutdown_background();
    });
    tokio::task::spawn_blocking(move || command.join().unwrap())
        .await
        .unwrap();

    commands.wait_for("stopDriver").await;
    assert_eq!(commands.drivers(), [STARTED, "stopDriver"]);
}

#[tokio::test]
async fn a_cancelled_command_stops_its_driver() {
    let commands = Commands::new(Setup {
        ui: Some(ui_driver(&Arc::new(HangingDriver))),
        ..Setup::default()
    })
    .await;
    let engine = commands.engine();

    let handle = engine
        .start_run(&commands.project, in_background())
        .await
        .unwrap();
    let mut stream = engine.events(&handle.session, 1).await;
    while let Some(entry) = stream.next().await {
        if matches!(entry.unwrap().event, SessionEvent::RunStepStarted { .. }) {
            engine.cancel(&handle.session).await;
        }
    }

    assert_eq!(commands.drivers(), [STARTED, "stopDriver"]);
}

#[tokio::test]
async fn a_command_cancelled_while_its_driver_starts_ends_the_start() {
    let commands = Commands::new(Setup::default()).await;
    commands.platform.drivers.hold_start();
    let engine = commands.engine();

    let handle = engine
        .start_run(&commands.project, in_background())
        .await
        .unwrap();
    commands.wait_for(STARTED).await;
    engine.cancel(&handle.session).await;

    commands.wait_for("abortDriverStart").await;
}

#[tokio::test]
async fn a_command_that_never_got_to_its_flows_gives_the_driver_back() {
    let commands = Commands::new(Setup::default()).await;
    commands.run(in_background()).await;

    commands.platform.builds.fail_next();
    let (_, state) = commands.run(in_background()).await;
    assert_eq!(state, SessionState::Error);
    commands.run(in_background()).await;

    let log = commands.drivers();
    assert_eq!(log.iter().filter(|call| *call == STARTED).count(), 1);
    assert!(!log.contains(&"stopDriver".to_owned()), "{log:?}");
}

#[tokio::test]
async fn a_driver_s_failed_start_is_the_command_s_error() {
    let commands = Commands::new(Setup::default()).await;
    commands.platform.drivers.fail_start(
        crampet_primitives::CrampetError::new(
            crampet_primitives::error::Code::DriverStartFailed,
            "The driver exited",
        )
        .with_hint("Its log says why"),
    );
    let engine = commands.engine();

    let handle = engine
        .start_run(&commands.project, in_background())
        .await
        .unwrap();
    let entries = collect(engine.events(&handle.session, 1).await).await;

    let SessionEvent::StateChanged {
        error: Some(error), ..
    } = &entries.last().unwrap().event
    else {
        panic!("the run fails")
    };
    assert_eq!(error.message, "The driver exited");
    assert_eq!(error.hint.as_deref(), Some("Its log says why"));
}

#[tokio::test]
async fn without_a_service_or_with_the_setting_off_a_command_runs_its_own_driver() {
    let mut commands = Commands::new(Setup::default()).await;
    commands.engine().set_keeps_simulator_ready(false).unwrap();
    // It was told to stop too.
    let (_end, serving) = commands.service.take().unwrap();
    serving.await.unwrap();
    commands.run(in_background()).await;

    commands.engine().set_keeps_simulator_ready(true).unwrap();
    let (_, state) = commands.run(in_background()).await;

    assert_eq!(state, SessionState::Completed);
    assert_eq!(
        commands.drivers(),
        [STARTED, "stopDriver", STARTED, "stopDriver"]
    );
}

#[tokio::test]
async fn another_build_s_command_retires_the_service() {
    let mut commands = Commands::new(Setup::default()).await;
    commands.run(in_background()).await;

    commands
        .configuration
        .environment
        .insert("DEVELOPER_DIR".to_owned(), "/Other.app".to_owned());
    let (_, state) = commands.run(in_background()).await;

    assert_eq!(state, SessionState::Completed);
    assert_eq!(
        commands.drivers(),
        [STARTED, "restDriver", "stopDriver", STARTED, "stopDriver"]
    );
    let (_end, serving) = commands.service.take().unwrap();
    serving.await.unwrap();
}

#[tokio::test]
async fn a_service_told_to_stop_lets_the_run_in_progress_end() {
    let commands = Commands::new(Setup::default()).await;
    commands.platform.drivers.hold_start();
    let running = commands.run(in_background());
    let stopping = async {
        commands.wait_for(STARTED).await;
        let status = commands.engine().stop_background().await.unwrap();
        assert_eq!(status.in_use, 1);
        commands.platform.drivers.release_start();
    };

    let ((_, state), ()) = tokio::join!(running, stopping);

    assert_eq!(state, SessionState::Completed);
    commands.wait_for("stopDriver").await;
    assert_eq!(commands.drivers(), [STARTED, "stopDriver"]);
}

/// Whoever can't read the token gets nothing, a web page's request included.
#[tokio::test]
async fn a_stranger_gets_no_answer() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let commands = Commands::new(Setup::default()).await;
    let file = commands.configuration.store.join("background/service.json");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let address: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    let port = u16::try_from(address["port"].as_u64().unwrap()).unwrap();

    for line in [
        "{\"token\":\"guess\",\"wants\":\"stop\"}\n",
        "POST / HTTP/1.1\r\n\r\n",
    ] {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        stream.write_all(line.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        // Closing on unread input can be a reset: no answer either way.
        let _ = stream.read_to_end(&mut answer).await;
        assert_eq!(answer, b"");
    }
    assert!(commands.engine().background_status().await.is_some());
}

/// A killed service leaves its address behind, and any process can get its port.
#[tokio::test]
async fn whoever_has_a_dead_service_s_port_is_sent_no_secret() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let mut commands = Commands::new(Setup::default()).await;
    commands.end_service().await;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let folder = commands.configuration.store.join("background");
    let address = format!(r#"{{"port":{port},"token":"old","proof":"known to the user's files"}}"#);
    fs::write(folder.join("service.json"), address).unwrap();
    let stranger = tokio::spawn(async move {
        let mut heard = Vec::new();
        let (stream, _) = listener.accept().await.unwrap();
        let mut stream = BufReader::new(stream);
        stream.read_until(b'\n', &mut heard).await.unwrap();
        let answers = b"{\"welcome\":{\"proof\":\"guess\"}}\n\"leased\"\n";
        stream.write_all(answers).await.unwrap();
        while stream.read_until(b'\n', &mut heard).await.unwrap_or(0) > 0 {}
        String::from_utf8(heard).unwrap()
    });

    let (_, state) = commands.run(in_background()).await;
    assert_eq!(state, SessionState::Completed);

    let heard = stranger.await.unwrap();
    assert_eq!(heard.lines().count(), 1, "only the hello: {heard}");
    assert_eq!(commands.drivers(), [STARTED, "stopDriver"]);
}

#[tokio::test]
async fn a_device_session_dropped_in_a_call_stops_its_driver() {
    for is_cut_short in [false, true] {
        let commands = Commands::new(Setup {
            ui: Some(ui_driver(&Arc::new(Foreground(Arc::new(
                ScriptedDriver::new(screens()),
            ))))),
            ..Setup::default()
        })
        .await;
        let request = DeviceRequest {
            device: Some(DeviceId::new("sim-1")),
            keeps_driver: KeepsDriver::InBackground,
            ..DeviceRequest::default()
        };
        let engine = commands.engine();
        let bench = engine
            .open_device(&commands.project, request)
            .await
            .unwrap();
        if is_cut_short {
            let call = bench.call("wait_for", r#"{"text":"nowhere","timeout_ms":5000}"#);
            let cut_short = tokio::time::timeout(Duration::from_millis(50), call).await;
            assert!(cut_short.is_err());
        }
        bench.stop().await;
        let end = if is_cut_short {
            "stopDriver"
        } else {
            "restDriver"
        };
        commands.wait_for(end).await;
        assert_eq!(commands.drivers(), [STARTED, end]);
    }
}

#[tokio::test]
async fn a_driver_that_stops_is_started_again_in_the_service() {
    let title = r#"assertVisible: { selector: { id: "home.title" } }"#;
    let mut commands = Commands::new(Setup {
        extra_flows: ["t.1", "t.2"]
            .map(|id| (format!("{id}.flow.yaml"), flow(id, title, None)))
            .into(),
        ..Setup::default()
    })
    .await;
    // `xcodebuild` outlives its test runner, so only the service can tell it stopped answering.
    commands
        .platform
        .drivers
        .stop_in_use(Stops::NotAnswering, 1);

    let (_, state) = commands
        .run(RunRequest {
            flows: vec![FlowId::new("t.1"), FlowId::new("t.2")],
            ..in_background()
        })
        .await;

    assert_eq!(state, SessionState::Completed);
    // The new one is the one kept.
    assert_eq!(
        commands.drivers(),
        [STARTED, "stopDriver", STARTED, "restDriver"]
    );
    commands.end_service().await;
    assert_eq!(commands.drivers().last().unwrap(), "stopDriver");
}

#[tokio::test]
async fn a_driver_that_stopped_during_the_last_flow_isnt_left_to_the_service() {
    let commands = Commands::new(Setup::default()).await;
    commands
        .platform
        .drivers
        .stop_in_use(Stops::NotAnswering, 1);

    commands.run(in_background()).await;

    commands.wait_for("stopDriver").await;
    assert_eq!(commands.drivers(), [STARTED, "stopDriver"]);
}
