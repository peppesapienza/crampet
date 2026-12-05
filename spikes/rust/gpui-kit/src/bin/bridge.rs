//! `spikes/rust/gpui`'s `bridge` on gpui-kit's GPUI (gpui-pre), unchanged but for `open_window`.
//! Spike #268: the app owns a tokio runtime on its own threads, and an `Engine`-shaped session
//! (a tokio task streaming recorded `events.ndjson` lines) feeds a GPUI entity through a channel
//! read from `cx.spawn`. Runs its scenarios one window each, prints a table and quits:
//! `cargo run --release --bin bridge`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::{
    App, AppContext, AsyncApp, Bounds, Context, Global, Task, Window, WindowBounds, WindowHandle,
    WindowOptions, canvas, div, prelude::*, px, rgb, size,
};
use gpui_kit_spike::percentile;
use tokio::sync::mpsc;

/// The app's tokio runtime, separate from GPUI's executors; `Engine` will run on it.
struct Tokio(tokio::runtime::Runtime);

impl Global for Tokio {}

/// Counts the session tasks alive on tokio, and when the last one went away.
static ALIVE: AtomicUsize = AtomicUsize::new(0);

struct AliveGuard(Arc<std::sync::Mutex<Option<Instant>>>);

impl AliveGuard {
    fn new(dropped_at: Arc<std::sync::Mutex<Option<Instant>>>) -> Self {
        ALIVE.fetch_add(1, Ordering::SeqCst);
        Self(dropped_at)
    }
}

impl Drop for AliveGuard {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = Some(Instant::now());
        ALIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Event {
    sent_at: Instant,
    line: Arc<str>,
}

#[derive(Clone, Copy, Debug)]
enum Ending {
    /// The session ends after `n` events.
    Ends(usize),
    /// The session fails with an error after `n` events.
    Fails(usize),
    /// The session task panics after `n` events.
    Panics(usize),
    /// Until the view goes away.
    Never,
}

#[derive(Clone, Copy)]
struct Scenario {
    name: &'static str,
    per_second: u32,
    ending: Ending,
    /// Close the window after this long (cancellation from the UI).
    close_after: Option<Duration>,
}

const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "realistic, ends",
        per_second: 100,
        ending: Ending::Ends(1000),
        close_after: None,
    },
    Scenario {
        name: "high, ends",
        per_second: 10_000,
        ending: Ending::Ends(50_000),
        close_after: None,
    },
    Scenario {
        name: "session fails",
        per_second: 100,
        ending: Ending::Fails(200),
        close_after: None,
    },
    Scenario {
        name: "session panics",
        per_second: 100,
        ending: Ending::Panics(200),
        close_after: None,
    },
    Scenario {
        name: "window closed, realistic",
        per_second: 100,
        ending: Ending::Never,
        close_after: Some(Duration::from_secs(3)),
    },
    Scenario {
        name: "window closed, high",
        per_second: 10_000,
        ending: Ending::Never,
        close_after: Some(Duration::from_secs(3)),
    },
];

fn recorded_lines() -> Vec<Arc<str>> {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../packages/ui/Fixtures/sessions"
    );
    let mut lines = Vec::new();
    let mut sessions: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    sessions.sort();
    for session in sessions {
        let text = std::fs::read_to_string(session.join("events.ndjson")).unwrap();
        lines.extend(text.lines().map(Arc::from));
    }
    lines
}

/// The `Engine` session stand-in: paces recorded lines into `tx` on tokio. Sending fails once the
/// view drops its receiver, which ends the task: that's cancellation from the UI.
async fn session(
    lines: Vec<Arc<str>>,
    per_second: u32,
    ending: Ending,
    tx: mpsc::Sender<Event>,
    alive: AliveGuard,
) -> Result<(), String> {
    let _alive = alive;
    // tokio's timer has 1 ms resolution: above 1,000 a second, send a batch each tick.
    let (tick, batch) = if per_second > 1000 {
        (Duration::from_millis(1), (per_second / 1000) as usize)
    } else {
        (Duration::from_secs_f64(1.0 / f64::from(per_second)), 1)
    };
    let mut interval = tokio::time::interval(tick);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut sent = 0usize;
    loop {
        tokio::select! {
            _ = interval.tick() => {}
            () = tx.closed() => return Ok(()),
        }
        for _ in 0..batch {
            match ending {
                Ending::Ends(n) if sent >= n => return Ok(()),
                Ending::Fails(n) if sent >= n => return Err("the driver went away".into()),
                Ending::Panics(n) if sent >= n => panic!("session panicked on purpose"),
                _ => {}
            }
            let line = lines[sent % lines.len()].clone();
            if tx
                .send(Event {
                    sent_at: Instant::now(),
                    line,
                })
                .await
                .is_err()
            {
                return Ok(());
            }
            sent += 1;
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Status {
    Running,
    Ended,
    Failed(String),
}

#[derive(Default)]
struct Measures {
    /// Sent on tokio → applied to the entity.
    handoff_ms: Vec<f64>,
    /// Sent on tokio → painted.
    paint_ms: Vec<f64>,
    /// Applied but not yet painted.
    pending: Vec<Instant>,
    updates: usize,
    first_applied: Option<Instant>,
    last_applied: Option<Instant>,
    /// When the view learnt the session ended, and when it painted that.
    status_changed_at: Option<Instant>,
    status_painted_at: Option<Instant>,
}

struct SessionView {
    status: Status,
    events: usize,
    last_line: Arc<str>,
    measures: Rc<RefCell<Measures>>,
    /// When the session's tokio task ended, by its own clock.
    task_ended_at: Arc<std::sync::Mutex<Option<Instant>>>,
    _pump: Task<()>,
}

impl SessionView {
    fn new(scenario: Scenario, lines: Vec<Arc<str>>, cx: &mut Context<Self>) -> Self {
        let task_ended_at = Arc::new(std::sync::Mutex::new(None));
        let (tx, mut rx) = mpsc::channel::<Event>(1024);
        let alive = AliveGuard::new(task_ended_at.clone());
        let join = cx.global::<Tokio>().0.spawn(session(
            lines,
            scenario.per_second,
            scenario.ending,
            tx,
            alive,
        ));
        // Dropping a JoinHandle detaches the task, so the view holds an abort guard as well: the
        // closed channel stops a task that's sending, the abort one that's waiting on something else.
        let abort = AbortOnDrop(join.abort_handle());
        let pump = cx.spawn(async move |this, cx: &mut AsyncApp| {
            let _abort = abort;
            while let Some(first) = rx.recv().await {
                let mut batch = vec![first];
                while let Ok(more) = rx.try_recv() {
                    batch.push(more);
                    if batch.len() >= 4096 {
                        break;
                    }
                }
                let applied = this.update(cx, |view, cx| view.apply(batch, cx));
                if applied.is_err() {
                    return;
                }
            }
            // The channel closed: the session ended, failed or panicked. Its result says which.
            let status = match join.await {
                Ok(Ok(())) => Status::Ended,
                Ok(Err(message)) => Status::Failed(message),
                Err(error) if error.is_panic() => Status::Failed("the session panicked".into()),
                Err(error) => Status::Failed(error.to_string()),
            };
            this.update(cx, |view, cx| {
                view.status = status;
                view.measures.borrow_mut().status_changed_at = Some(Instant::now());
                cx.notify();
            })
            .ok();
        });
        Self {
            status: Status::Running,
            events: 0,
            last_line: Arc::from(""),
            measures: Rc::default(),
            task_ended_at,
            _pump: pump,
        }
    }

    fn apply(&mut self, batch: Vec<Event>, cx: &mut Context<Self>) {
        let now = Instant::now();
        let mut m = self.measures.borrow_mut();
        m.updates += 1;
        m.first_applied.get_or_insert(now);
        m.last_applied = Some(now);
        for event in &batch {
            m.handoff_ms.push(ms(now - event.sent_at));
            m.pending.push(event.sent_at);
        }
        self.events += batch.len();
        if let Some(last) = batch.into_iter().last() {
            self.last_line = last.line;
        }
        cx.notify();
    }
}

struct AbortOnDrop(tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Render for SessionView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let measures = self.measures.clone();
        let status_known = self.status != Status::Running;
        let preview: String = self.last_line.chars().take(160).collect();
        div()
            .size_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x171717))
            .child(format!("{:?} · {} events", self.status, self.events))
            .child(div().text_xs().child(preview))
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, _, _| {
                        let now = Instant::now();
                        let mut m = measures.borrow_mut();
                        let pending = std::mem::take(&mut m.pending);
                        m.paint_ms
                            .extend(pending.into_iter().map(|sent| ms(now - sent)));
                        if status_known && m.status_painted_at.is_none() {
                            m.status_painted_at = Some(now);
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size(px(1.)),
            )
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

async fn run_scenario(scenario: Scenario, cx: &mut AsyncApp) -> String {
    let lines = recorded_lines();
    let opened_at = Instant::now();
    let window: WindowHandle<SessionView> = cx
        .update(|cx| {
            let bounds = Bounds::centered(None, size(px(700.), px(200.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                move |_, cx| cx.new(|cx| SessionView::new(scenario, lines, cx)),
            )
        })
        // gpui-pre (Zed at a36d485) opens windows synchronously; Zed made it a `Task` on
        // 2026-12-04 (#66285), which the monorepo spike awaits.
        .unwrap();
    let view = window.update(cx, |_, _, cx| cx.entity()).unwrap();
    let measures = view.read_with(cx, |v, _| v.measures.clone());
    let task_ended_at = view.read_with(cx, |v, _| v.task_ended_at.clone());

    let mut closed_at = None;
    if let Some(after) = scenario.close_after {
        cx.background_executor().timer(after).await;
        closed_at = Some(Instant::now());
        window
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
    } else {
        // Wait for the view to learn the session's end, then give it a moment to paint it (it
        // can't while the screen is locked: macOS stops driving the window's frames).
        while measures.borrow().status_changed_at.is_none()
            && opened_at.elapsed() < Duration::from_secs(60)
        {
            cx.background_executor()
                .timer(Duration::from_millis(5))
                .await;
        }
        let changed = Instant::now();
        while measures.borrow().status_painted_at.is_none()
            && changed.elapsed() < Duration::from_millis(500)
        {
            cx.background_executor()
                .timer(Duration::from_millis(1))
                .await;
        }
    }
    let (events, status) = view.read_with(cx, |v, _| (v.events, v.status.clone()));
    drop(view);
    if closed_at.is_none() {
        window
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
    }
    // Leak check: the session task has to be gone from tokio, and its guard dropped.
    let deadline = Instant::now() + Duration::from_secs(5);
    while ALIVE.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
        cx.background_executor()
            .timer(Duration::from_millis(1))
            .await;
    }
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    let tokio_alive = cx.update(|cx| cx.global::<Tokio>().0.metrics().num_alive_tasks());
    let ended_at = *task_ended_at.lock().unwrap();

    let m = measures.borrow();
    let rate = match (m.first_applied, m.last_applied) {
        (Some(first), Some(last)) if last > first => {
            m.handoff_ms.len() as f64 / (last - first).as_secs_f64()
        }
        _ => f64::NAN,
    };
    let cancel = match (closed_at, ended_at) {
        (Some(closed), Some(ended)) => format!(
            "UI → tokio: task gone {:.2} ms after close",
            ms(ended - closed)
        ),
        (None, Some(ended)) => match (m.status_changed_at, m.status_painted_at) {
            (Some(changed), Some(painted)) => format!(
                "tokio → UI: view updated {:.2} ms, painted {:.2} ms after the task ended",
                ms(changed.saturating_duration_since(ended)),
                ms(painted.saturating_duration_since(ended))
            ),
            (Some(changed), None) => format!(
                "tokio → UI: view updated {:.2} ms after the task ended (not painted)",
                ms(changed.saturating_duration_since(ended))
            ),
            _ => "tokio → UI: the view never learnt the end".to_owned(),
        },
        _ => "task never ended".to_owned(),
    };
    format!(
        "| {} | {} | {} | {:.0} | {} | {:.3} / {:.3} | {:.2} / {:.2} / {:.1} | {:?} | {} | {} |",
        scenario.name,
        scenario.per_second,
        events,
        rate,
        m.updates,
        percentile(&m.handoff_ms, 50.0),
        percentile(&m.handoff_ms, 99.0),
        percentile(&m.paint_ms, 50.0),
        percentile(&m.paint_ms, 99.0),
        m.paint_ms.iter().copied().fold(0.0, f64::max),
        status,
        cancel,
        tokio_alive,
    )
}

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("crampet-tokio")
        .enable_all()
        .build()
        .unwrap();
    gpui_kit::platform::application().run(move |cx: &mut App| {
        cx.set_global(Tokio(runtime));
        cx.activate(true);
        cx.spawn(async move |cx| {
            let mut table = vec![
                "| Scenario | Events/s asked | Events | Events/s seen | Entity updates | Handoff p50 / p99 (ms) | Event → paint p50 / p99 / max (ms) | Status | Cancellation | tokio tasks alive after |".to_owned(),
                "|---|---|---|---|---|---|---|---|---|---|".to_owned(),
            ];
            for scenario in SCENARIOS {
                let row = run_scenario(*scenario, cx).await;
                eprintln!("{row}");
                table.push(row);
            }
            println!("\n{}", table.join("\n"));
            // The runtime goes with the app: shut it down without waiting on a stuck task.
            cx.update(|cx| {
                if let Some(Tokio(runtime)) = cx.try_global::<Tokio>().is_some().then(|| cx.remove_global::<Tokio>()) {
                    runtime.shutdown_timeout(Duration::from_secs(1));
                }
                cx.quit();
            });
        })
        .detach();
    });
}
