//! crampet-device's `ScreenFrames` (the live mirror, D62) over `HttpUIDriver`: its behaviour is
//! the device crate's tests'; these check that it runs over HTTP, and that a lost capture gives
//! up on tokio's clock.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use crampet_device::{ScreenFrames, UIDriver};
use crampet_driver_api::commands::ScreenFrameCommand;
use crampet_driver_api::{FramePayload, ScreenFrame};
use crampet_driver_client::{DriverClient, HttpUIDriver};
use crampet_primitives::error::Code;
use support::{PlainRules, Router, TOKEN, free_port, recorder, serve_router, taken};

#[tokio::test]
async fn frames_stream_over_the_client() {
    let scales = recorder::<f64>();
    let recording = scales.clone();
    let captures = Arc::new(AtomicU64::new(0));
    let mut router = Router::new();
    router.handle_raw(ScreenFrameCommand, move |payload: FramePayload| {
        recording.lock().unwrap().push(payload.scale);
        let capture = captures.fetch_add(1, Ordering::SeqCst);
        async move {
            Ok(ScreenFrame {
                jpeg: vec![0xFF, 0xD8, 0xFF, 0xD9],
                width: 201,
                height: 437,
                capture: payload.capture,
                captured_at: UNIX_EPOCH + Duration::from_millis(1_792_000_000_000 + capture),
                capture_ms: 1,
            })
        }
    });
    let server = serve_router(Some(TOKEN), router).await;
    let driver: Arc<dyn UIDriver> = Arc::new(server.driver());
    let mut frames = ScreenFrames::of(driver, 20.0, 0.5).unwrap().start();

    let mut times = Vec::new();
    for _ in 0..3 {
        let frame = frames.next().await.unwrap().unwrap();
        assert_eq!((frame.size.width, frame.size.height), (201.0, 437.0));
        times.push(frame.captured_at);
    }
    assert!(times.windows(2).all(|pair| pair[0] < pair[1]), "{times:?}");
    #[expect(clippy::float_cmp, reason = "sent as given, never computed")]
    let at_the_scale_asked = taken(&scales).iter().all(|scale| *scale == 0.5);
    assert!(at_the_scale_asked);
}

#[tokio::test]
async fn frames_end_when_the_driver_is_gone() {
    let port = free_port().await;
    let driver: Arc<dyn UIDriver> = Arc::new(HttpUIDriver::new(
        DriverClient::on_port(port, Some(TOKEN.into())),
        PlainRules,
    ));
    let mut frames = ScreenFrames::of(driver, 20.0, 0.5).unwrap().start();
    let error = frames.next().await.unwrap().unwrap_err();
    assert_eq!(error.code, Code::DriverUnavailable);
    assert!(frames.next().await.is_none());
}

/// A capture that never answers is given up after 5 s on tokio's clock, so `ScreenFrames`'s next
/// request replaces it.
#[tokio::test(start_paused = true)]
async fn a_lost_frame_times_out_on_tokios_clock() {
    let mut router = Router::new();
    router.handle_raw(ScreenFrameCommand, |_: FramePayload| async {
        std::future::pending::<()>().await;
        unreachable!()
    });
    let server = serve_router(Some(TOKEN), router).await;
    let started = tokio::time::Instant::now();
    let error = server.driver().screen_frame(0.5).await.unwrap_err();
    assert_eq!(error.code, Code::Timeout);
    assert_eq!(
        error.message,
        "The driver didn't answer POST /v1/screen/frame in 5.0 seconds"
    );
    assert_eq!(started.elapsed(), Duration::from_secs(5));
}
