//! Quitting stops what the app started (#321): a run is cancelled and logged so, and no process
//! outlives the app, grandchildren included (D75).
//!
//! Each tree is a script that starts another, which appends to a file for as long as it lives.

use crate::engine_support;
use crate::support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use async_trait::async_trait;
use crampet_app::App;
use crampet_device_test_support::{ScriptedDriver, ui_driver};
use crampet_engine::session_event::SessionState;
use crampet_engine::{Adapters, Engine, PlatformAdapters};

use crampet_primitives::{CrampetError, ProjectId, SecretRedaction};
use crampet_processes::{ProcessCommand, ProcessRunner, ProcessRunning};
use crampet_projects::{AppTarget, Build, BuildStrategy};
use engine_support::runs::{flows, on_sim_1, screens};
use engine_support::{FakePlatform, FakeXcode};
use gpui::TestAppContext;

/// A build that is a process tree which never ends, as a long `xcodebuild` is.
struct EndlessBuild(ProcessCommand);

#[async_trait]
impl BuildStrategy for EndlessBuild {
    async fn build(
        &self,
        target: &AppTarget,
        _: &ProjectId,
        root: &Path,
        _: bool,
    ) -> Result<Build, CrampetError> {
        ProcessRunner::default().run(&self.0, None, true).await?;
        Ok(Build {
            target: target.clone(),
            fingerprint: "0123456789abcdef".to_owned(),
            artifact: root.join("App.app"),
            created_at: SystemTime::now(),
        })
    }
}

/// The command of a new tree, and the file its grandchild appends to.
fn tree() -> (ProcessCommand, PathBuf) {
    let folder = engine_support::folder();
    fs::create_dir_all(&folder).unwrap();
    let beat = folder.join("beat");
    #[cfg(unix)]
    let command = {
        let grandchild = folder.join("grandchild.sh");
        fs::write(
            &grandchild,
            format!(
                "while :; do echo . >> '{}'; sleep 0.1; done\n",
                beat.display()
            ),
        )
        .unwrap();
        let script = format!("sh '{}' & sleep 100", grandchild.display());
        ProcessCommand::new("/bin/sh", ["-c".to_owned(), script])
    };
    #[cfg(windows)]
    let command = {
        let grandchild = folder.join("grandchild.cmd");
        fs::write(
            &grandchild,
            "@echo off\r\n:again\r\necho .>> \"%~dp0beat\"\r\nping -n 2 127.0.0.1 >nul\r\ngoto again\r\n",
        )
        .unwrap();
        let child = folder.join("child.cmd");
        fs::write(
            &child,
            "@echo off\r\nstart /b cmd /c \"%~dp0grandchild.cmd\"\r\nping -n 100 127.0.0.1 >nul\r\n",
        )
        .unwrap();
        ProcessCommand::new("cmd.exe", ["/c".to_owned(), child.display().to_string()])
    };
    (command, beat)
}

fn length(file: &Path) -> u64 {
    fs::metadata(file).map_or(0, |file| file.len())
}

#[track_caller]
fn wait_until_alive(beat: &Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while length(beat) == 0 {
        assert!(Instant::now() < deadline, "the grandchild never started");
        thread::sleep(Duration::from_millis(20));
    }
}

/// A grandchild that's gone writes no more. It beats every 0.1 s, or every second on Windows.
#[track_caller]
fn assert_stopped(beat: &Path) {
    let (last_beat, several_beats) = if cfg!(windows) {
        (500, 2500)
    } else {
        (200, 500)
    };
    thread::sleep(Duration::from_millis(last_beat));
    let before = length(beat);
    thread::sleep(Duration::from_millis(several_beats));
    assert_eq!(length(beat), before, "the grandchild is still running");
}

/// What the quit hook does, as GPUI calls it.
fn quit(cx: &mut TestAppContext, app: App) {
    cx.update(|cx| {
        app.quit_with(cx);
        cx.shutdown();
    });
}

#[gpui::test]
fn quitting_cancels_a_run_and_stops_its_processes(cx: &mut TestAppContext) {
    // Given a run building in an endless process tree
    let runtime = support::runtime();
    let (command, beat) = tree();
    let platform = FakePlatform::new(
        ui_driver(&Arc::new(ScriptedDriver::new(screens()))),
        None,
        false,
        None,
    );
    let engine: Engine = engine_support::engine_with(Adapters::ios(
        PlatformAdapters {
            builds: Arc::new(EndlessBuild(command)),
            devices: platform.device.clone(),
            drivers: platform.drivers,
        },
        FakeXcode::default(),
    ));
    let root = engine_support::project(None, &flows());
    let run = runtime.block_on(async {
        let project = engine.open_project(&root).await.unwrap();
        engine.start_run(&project, on_sim_1()).await.unwrap()
    });
    wait_until_alive(&beat);

    // When the app quits
    quit(cx, App::new(engine, runtime));

    // Then the tree is gone and the run logged cancelled
    assert_stopped(&beat);
    let entries = Engine::recorded_events(run.folder.path(), 1).unwrap();
    assert_eq!(
        support::final_state(&entries),
        Some(SessionState::Cancelled)
    );
}

/// What no session owns, as Welcome's health checks and an agent's sign-in are.
#[gpui::test]
fn quitting_stops_processes_no_session_owns(cx: &mut TestAppContext) {
    // Given process trees no session owns
    let runtime = support::runtime();
    let engine = engine_support::engine_with(
        FakePlatform::new(
            ui_driver(&Arc::new(ScriptedDriver::new(screens()))),
            None,
            false,
            None,
        )
        .adapters(),
    );
    let (run, run_beat) = tree();
    runtime.spawn(async move { ProcessRunner::default().run(&run, None, true).await });
    let (long_running, started_beat) = tree();
    let child = {
        let _entered = runtime.enter();
        ProcessRunner::default()
            .start(&long_running, None, &SecretRedaction::none())
            .unwrap()
    };
    wait_until_alive(&run_beat);
    wait_until_alive(&started_beat);

    // When the app quits
    quit(cx, App::new(engine, runtime));

    // Then both trees are gone
    assert_stopped(&run_beat);
    assert_stopped(&started_beat);
    drop(child);
}
