//! Cancellation across the bridge, both ways (docs/spikes/11-tokio-gpui-bridge.md): what the UI
//! drops stops on tokio, and what ends or fails on tokio reaches the UI.

use crate::engine_support;
use crate::support;

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::sync::mpsc;
use std::task::{Context, Waker};
use std::time::Duration;

use crampet_app::App;
use crampet_app::bridge::{Bridge, flatten};
use crampet_engine::RunRequest;
use crampet_engine::session_event::SessionState;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SessionId};
use crampet_workspace::device::DeviceStreaming;
use crampet_workspace::runs::RunLauncher;
use crampet_workspace::sessions::SessionEvents;
use crampet_workspace::welcome::RecentProjectListing;
use engine_support::runs::{Setup, on_sim_1};
use gpui::TestAppContext;
use support::{Harness, MirroredDevice, block_on, eventually, final_state, runtime};

/// A run that stays running until it's cancelled.
fn running() -> (Harness, Arc<MirroredDevice>, SessionId) {
    let device = Arc::new(MirroredDevice::default());
    let harness = Harness::new(Setup {
        ui: Some(device.driver()),
        ..Setup::default()
    });
    let request = RunRequest {
        flows: vec![FlowId::new("b.next")],
        ..on_sim_1()
    };
    let session = block_on(harness.services.launch(&harness.project, request)).unwrap();
    // The session's screen recording is one of its tasks: count it before a test counts them.
    eventually("the recording starts", || device.captures() > 0);
    (harness, device, session)
}

fn stop(harness: &Harness, session: &SessionId) {
    block_on(RunLauncher::cancel(&*harness.services, session));
}

/// Holds a channel open for as long as the work that owns it lives.
fn held() -> (mpsc::Sender<()>, impl Fn() -> bool) {
    let (alive, gone) = mpsc::channel::<()>();
    let dropped = move || gone.try_recv() == Err(mpsc::TryRecvError::Disconnected);
    (alive, dropped)
}

fn poll_once<F: Future>(future: std::pin::Pin<&mut F>) {
    assert!(
        future
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
}

#[test]
fn dropping_a_call_stops_its_work() {
    // Given a pending call
    let runtime = runtime();
    let bridge = Bridge::new(runtime.handle().clone());
    let (alive, dropped) = held();
    {
        // When it's dropped after a first poll
        let mut call = pin!(bridge.cancellable(async move {
            let _alive = alive;
            std::future::pending::<()>().await;
        }));
        poll_once(call.as_mut());
        assert!(!dropped());
    }

    // Then its work is dropped
    eventually("the work is dropped", dropped);
}

#[test]
fn dropping_a_write_lets_it_finish() {
    // Given a write waiting to finish
    let runtime = runtime();
    let bridge = Bridge::new(runtime.handle().clone());
    let (finished, done) = mpsc::channel();
    let (release, released) = tokio::sync::oneshot::channel::<()>();
    {
        // When its call is dropped
        let mut call = pin!(bridge.detached(async move {
            released.await.unwrap();
            finished.send(()).unwrap();
        }));
        poll_once(call.as_mut());
    }

    // Then it still finishes
    release.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(60)).unwrap();
}

fn panics() -> Result<(), CrampetError> {
    panic!("the driver went away")
}

#[test]
fn a_panic_reaches_the_caller_as_a_failed_call() {
    // Given a bridge
    let runtime = runtime();
    let bridge = Bridge::new(runtime.handle().clone());

    // When the work panics
    let joined = block_on(bridge.cancellable(async { panics() }));

    // Then the call fails as internal
    assert_eq!(flatten(joined).unwrap_err().code, Code::Internal);
}

#[test]
fn dropping_the_events_stops_following_a_quiet_session() {
    // Given a followed, quiet run
    let (harness, _, session) = running();
    let before = harness.tasks();
    let mut entries = block_on(harness.services.events(&session, 1));
    block_on(entries.next()).unwrap().unwrap();
    assert!(harness.tasks() > before);

    // When its events are dropped
    // The session records nothing more, so only the drop can tell the forwarding.
    drop(entries);

    // Then the forwarding ends
    eventually("the forwarding task ends", || harness.tasks() <= before);
    stop(&harness, &session);
}

#[test]
fn the_events_end_when_the_session_does() {
    // Given a followed run
    let (harness, _, session) = running();
    let entries = block_on(harness.services.events(&session, 1));

    // When it's cancelled
    stop(&harness, &session);

    // Then the stream ends on cancelled
    let entries = block_on(entries.collect()).unwrap();
    assert_eq!(final_state(&entries), Some(SessionState::Cancelled));
}

#[test]
fn an_engine_failure_reaches_the_events_reader() {
    // Given no such session
    let harness = Harness::new(Setup::default());

    // When its events are read
    let entries = block_on(harness.services.events(&SessionId::new(), 1));
    let error = block_on(entries.collect()).unwrap_err();

    // Then the engine's error arrives
    assert_eq!(error.code, Code::InvalidArguments);
}

#[test]
fn dropping_the_frames_stops_the_capture() {
    // Given a mirrored run
    let (harness, device, session) = running();
    let before = harness.tasks();
    let mut frames = block_on(harness.services.frames(&session, 0.5)).unwrap();
    block_on(frames.next()).unwrap().unwrap();

    // When the frames are dropped
    drop(frames);
    eventually("the polling tasks end", || harness.tasks() <= before);

    // Then no more are captured at that scale
    let mirrored = || {
        device
            .scales()
            .iter()
            .filter(|scale| scale.to_bits() == 0.5_f64.to_bits())
            .count()
    };
    let captured = mirrored();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(mirrored(), captured);
    stop(&harness, &session);
}

#[test]
fn the_frames_end_when_the_session_does() {
    // Given a mirrored run
    let (harness, device, session) = running();
    let mut frames = block_on(harness.services.frames(&session, 0.5)).unwrap();
    block_on(frames.next()).unwrap().unwrap();

    // When the session and its driver stop
    // Ending the session stops its driver, which is what ends the frames, without an error.
    stop(&harness, &session);
    device.stop();

    // Then the stream ends without an error
    block_on(async {
        while let Some(frame) = frames.next().await {
            frame.unwrap();
        }
    });
}

/// What a view does: read in a task of GPUI's, which it drops when it closes.
#[gpui::test]
fn closing_a_view_stops_its_stream(cx: &mut TestAppContext) {
    // Given a GPUI task reading a run's events
    // The entries come from tokio's threads, which GPUI's test executor can't schedule.
    cx.executor().allow_parking();
    let (harness, _, session) = running();
    let before = harness.tasks();
    let services = harness.services.clone();
    let (read, received) = mpsc::channel();
    let reading = cx.spawn(async move |_| {
        let mut entries = services.events(&session, 1).await;
        while let Some(entry) = entries.next().await {
            let _ = read.send(entry);
        }
    });
    eventually("an entry reaches GPUI", || {
        cx.run_until_parked();
        received.try_recv().is_ok()
    });
    assert!(harness.tasks() > before);

    // When the view drops it
    drop(reading);
    cx.run_until_parked();

    // Then the forwarding ends
    eventually("the forwarding task ends", || harness.tasks() <= before);
    stop(&harness, &session);
}

#[gpui::test]
fn a_sessions_end_reaches_a_gpui_task(cx: &mut TestAppContext) {
    // Given a GPUI task reading a run's events
    cx.executor().allow_parking();
    let (harness, _, session) = running();
    let services = harness.services.clone();
    let (ended, end) = mpsc::channel();
    let _reading = cx.spawn(async move |_| {
        let entries = services.events(&session, 1).await.collect().await;
        let _ = ended.send(entries);
    });
    cx.run_until_parked();

    // When the run is cancelled
    stop(&harness, &session);

    // Then the task gets the end
    let mut entries = None;
    eventually("the end reaches GPUI", || {
        cx.run_until_parked();
        entries = end.try_recv().ok();
        entries.is_some()
    });
    let entries = entries.unwrap().unwrap();
    assert_eq!(final_state(&entries), Some(SessionState::Cancelled));
}

#[test]
fn the_app_answers_a_thread_outside_its_runtime_until_it_quits() {
    // Given a started app
    let app = App::start(engine_support::configuration(&[])).unwrap();

    // When a foreign thread calls it
    block_on(app.services.recent_projects());

    // Then it answers, and quits
    // The timer is made inside the task: making one needs the runtime.
    let timer = app
        .runtime()
        .spawn(async { tokio::time::sleep(Duration::from_millis(5)).await });
    block_on(timer).unwrap();
    app.quit();
}
