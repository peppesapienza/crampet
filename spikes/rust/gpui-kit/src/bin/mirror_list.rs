//! `spikes/rust/gpui`'s `mirror_list` on gpui-kit: the same window, phases and table, with the feed
//! on gpui-base's virtual list (`Feed`) and the window opened through gpui-kit's `Root`.
//!
//! Runs a fixed sequence of timed phases on its own, prints a markdown table and quits:
//! `cargo run --release --bin mirror_list`. Environment:
//! - `SPIKE_SECONDS` per phase (default 10);
//! - `SPIKE_PHASES` a comma list of phase names to run (default all, see `PHASES`);
//! - `SPIKE_DROP=0` keeps old frames in the atlas until GPUI evicts them (default: `drop_image` each).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::channel::mpsc;
use gpui_kit::{
    App, AppContext, Bounds, Context, RenderImage, Task, Window, WindowBounds, WindowOptions,
    canvas, prelude::*, px, size,
};
use gpui_kit_spike::{
    Feed, FrameSet, Lcg, RssSampler, Scale, decode, frame_set, ms, percentile, rows, rss_mb,
    window_layout,
};
use image::ImageFormat;

const ROWS: usize = 10_000;
const SCROLL_PX_PER_SECOND: f32 = 4000.0;

#[derive(Clone, Copy)]
enum Scroll {
    None,
    /// Constant speed, bouncing between the ends.
    Smooth,
    /// A random row every frame: every frame lays out rows it hasn't measured.
    Jump,
}

#[derive(Clone, Copy)]
struct Phase {
    name: &'static str,
    /// Redraw every vsync, as an animation would.
    animate: bool,
    scroll: Scroll,
    /// Frames a second, scale of the 1206×2622 screen, encoding.
    mirror: Option<(f64, Scale, ImageFormat)>,
}

const PHASES: &[Phase] = &[
    Phase {
        name: "baseline",
        animate: true,
        scroll: Scroll::None,
        mirror: None,
    },
    Phase {
        name: "scroll",
        animate: true,
        scroll: Scroll::Smooth,
        mirror: None,
    },
    Phase {
        name: "jump",
        animate: true,
        scroll: Scroll::Jump,
        mirror: None,
    },
    Phase {
        name: "mirror-8-third",
        animate: false,
        scroll: Scroll::None,
        mirror: Some((8.0, Scale::Third, ImageFormat::Jpeg)),
    },
    Phase {
        name: "mirror-8-half",
        animate: false,
        scroll: Scroll::None,
        mirror: Some((8.0, Scale::Half, ImageFormat::Jpeg)),
    },
    Phase {
        name: "scroll+mirror-8-half",
        animate: true,
        scroll: Scroll::Smooth,
        mirror: Some((8.0, Scale::Half, ImageFormat::Jpeg)),
    },
    Phase {
        name: "mirror-8-half-png",
        animate: false,
        scroll: Scroll::None,
        mirror: Some((8.0, Scale::Half, ImageFormat::Png)),
    },
    Phase {
        name: "mirror-30-full",
        animate: false,
        scroll: Scroll::None,
        mirror: Some((30.0, Scale::Full, ImageFormat::Jpeg)),
    },
    Phase {
        name: "mirror-60-full",
        animate: false,
        scroll: Scroll::None,
        mirror: Some((60.0, Scale::Full, ImageFormat::Jpeg)),
    },
];

/// receiver goes away.
fn produce(set: FrameSet, fps: f64, tx: mpsc::UnboundedSender<Incoming>, sent: Arc<AtomicU64>) {
    std::thread::spawn(move || {
        let start = Instant::now();
        let period = Duration::from_secs_f64(1.0 / fps);
        for seq in 0.. {
            let due = start + period * seq as u32;
            if let Some(wait) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            }
            let bytes = set.files[seq as usize % set.files.len()].clone();
            let frame = Incoming {
                seq,
                sent_at: Instant::now(),
                bytes,
                format: set.format,
            };
            if tx.unbounded_send(frame).is_err() {
                return;
            }
            sent.fetch_add(1, Ordering::Relaxed);
        }
    });
}

struct Incoming {
    seq: u64,
    sent_at: Instant,
    bytes: Arc<[u8]>,
    format: ImageFormat,
}

// MARK: the view

#[derive(Default)]
struct FrameStats {
    last_paint: Option<Instant>,
    intervals_ms: Vec<f64>,
    cpu_ms: Vec<f64>,
}

#[derive(Default)]
struct MirrorStats {
    image: Option<Arc<RenderImage>>,
    seq: u64,
    sent_at: Option<Instant>,
    painted_seq: Option<u64>,
    received: u64,
    coalesced: u64,
    painted: u64,
    latency_ms: Vec<f64>,
    decode_ms: Vec<f64>,
    swizzle_ms: Vec<f64>,
    bytes: Vec<f64>,
}

struct Spike {
    feed: Feed,
    phase: Option<Phase>,
    scroll_dir: f32,
    last_render: Option<Instant>,
    rng: Lcg,
    render_started: Rc<Cell<Option<Instant>>>,
    frames: Rc<RefCell<FrameStats>>,
    mirror: Rc<RefCell<MirrorStats>>,
    mirror_task: Option<Task<()>>,
    sent: Arc<AtomicU64>,
    drop_images: bool,
    _driver: Task<()>,
}

impl Spike {
    fn new(cx: &mut Context<Self>) -> Self {
        let seconds: u64 = std::env::var("SPIKE_SECONDS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(10);
        let only: Option<Vec<String>> = std::env::var("SPIKE_PHASES")
            .ok()
            .map(|s| s.split(',').map(str::to_owned).collect());
        let phases: Vec<Phase> = PHASES
            .iter()
            .copied()
            .filter(|p| only.as_ref().is_none_or(|o| o.iter().any(|n| n == p.name)))
            .collect();
        let rss = RssSampler::start();
        let driver = cx.spawn(async move |this, cx| {
            let mut table = vec![
                "| Phase | Frames | Interval p50 / p99 / max (ms) | > 1.5× p50 | CPU p50 / p99 (ms) | Mirror sent / received / painted / coalesced | Frame → paint p50 / p99 (ms) | Decode p50 (ms) | Swizzle p50 (ms) | KB/frame | RSS end / peak (MB) |".to_owned(),
                "|---|---|---|---|---|---|---|---|---|---|---|".to_owned(),
            ];
            cx.background_executor().timer(Duration::from_secs(1)).await;
            for phase in phases {
                let set = phase.mirror.map(|(_, scale, format)| frame_set(scale, format));
                rss.take_peak_mb();
                this.update(cx, |s, cx| s.start(phase, set, cx)).ok();
                cx.background_executor().timer(Duration::from_secs(seconds)).await;
                let row = this.update(cx, |s, cx| s.finish(cx)).unwrap();
                cx.background_executor().timer(Duration::from_millis(300)).await;
                let line = format!(
                    "{row} {:.0} / {:.0} |",
                    rss_mb().unwrap_or(f64::NAN),
                    rss.take_peak_mb()
                );
                eprintln!("{line}");
                table.push(line);
            }
            let measure = this
                .update(cx, |s, _| s.feed.measure_ms.clone())
                .unwrap_or_default();
            println!("\n{}", table.join("\n"));
            println!("\nRow heights measured {} times, ms each: {measure:.1?}", measure.len());
            cx.update(|cx| cx.quit());
        });
        Self {
            feed: Feed::new(rows(ROWS)),
            phase: None,
            scroll_dir: 1.0,
            last_render: None,
            rng: Lcg(7),
            render_started: Rc::default(),
            frames: Rc::default(),
            mirror: Rc::default(),
            mirror_task: None,
            sent: Arc::default(),
            drop_images: std::env::var("SPIKE_DROP").as_deref() != Ok("0"),
            _driver: driver,
        }
    }

    fn start(&mut self, phase: Phase, set: Option<FrameSet>, cx: &mut Context<Self>) {
        self.phase = Some(phase);
        *self.frames.borrow_mut() = FrameStats::default();
        let old = std::mem::take(&mut *self.mirror.borrow_mut()).image;
        if let (Some(old), true) = (old, self.drop_images) {
            cx.drop_image(old, None);
        }
        self.sent = Arc::default();
        self.last_render = None;
        self.mirror_task = phase.mirror.zip(set).map(|((fps, ..), set)| {
            let (tx, mut rx) = mpsc::unbounded::<Incoming>();
            produce(set, fps, tx, self.sent.clone());
            cx.spawn(async move |this, cx| {
                while let Some(mut frame) = rx.next().await {
                    // Newest wins, as `ScreenFrames` does: a frame that waited behind another is dropped.
                    let mut coalesced = 0;
                    while let Ok(newer) = rx.try_recv() {
                        frame = newer;
                        coalesced += 1;
                    }
                    let (bytes, format) = (frame.bytes.clone(), frame.format);
                    let decoded = cx
                        .background_executor()
                        .spawn(async move { decode(&bytes, format) })
                        .await;
                    let shown = this.update(cx, |s, cx| {
                        let mut m = s.mirror.borrow_mut();
                        m.received += 1 + coalesced;
                        m.coalesced += coalesced;
                        m.decode_ms.push(decoded.decode_ms);
                        m.swizzle_ms.push(decoded.swizzle_ms);
                        m.bytes.push(frame.bytes.len() as f64);
                        m.seq = frame.seq;
                        m.sent_at = Some(frame.sent_at);
                        let old = m.image.replace(decoded.image);
                        drop(m);
                        if let (Some(old), true) = (old, s.drop_images) {
                            cx.drop_image(old, None);
                        }
                        cx.notify();
                    });
                    if shown.is_err() {
                        break;
                    }
                }
            })
        });
        cx.notify();
    }

    fn finish(&mut self, cx: &mut Context<Self>) -> String {
        let phase = self.phase.take().unwrap();
        // Dropping the task drops the receiver, which stops the producer thread.
        self.mirror_task = None;
        cx.notify();
        let f = self.frames.borrow();
        let m = self.mirror.borrow();
        let p50 = percentile(&f.intervals_ms, 50.0);
        let late = f.intervals_ms.iter().filter(|i| **i > p50 * 1.5).count();
        let max = f.intervals_ms.iter().copied().fold(0.0, f64::max);
        let mirror = if phase.mirror.is_some() {
            format!(
                "{} / {} / {} / {} | {:.1} / {:.1} | {:.2} | {:.2} | {:.0} |",
                self.sent.load(Ordering::Relaxed),
                m.received,
                m.painted,
                m.coalesced,
                percentile(&m.latency_ms, 50.0),
                percentile(&m.latency_ms, 99.0),
                percentile(&m.decode_ms, 50.0),
                percentile(&m.swizzle_ms, 50.0),
                percentile(&m.bytes, 50.0) / 1024.0,
            )
        } else {
            "– | – | – | – | – |".to_owned()
        };
        format!(
            "| {} | {} | {:.2} / {:.2} / {:.1} | {} | {:.2} / {:.2} | {mirror}",
            phase.name,
            f.intervals_ms.len(),
            p50,
            percentile(&f.intervals_ms, 99.0),
            max,
            late,
            percentile(&f.cpu_ms, 50.0),
            percentile(&f.cpu_ms, 99.0),
        )
    }
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if std::env::var("SPIKE_DEBUG").is_ok() {
            eprintln!("render");
        }
        self.render_started.set(Some(now));
        let dt = self.last_render.map_or(0.0, |t| (now - t).as_secs_f32());
        self.last_render = Some(now);
        self.feed.measure(window, cx);
        if let Some(phase) = self.phase {
            if phase.animate {
                window.request_animation_frame();
            }
            match phase.scroll {
                Scroll::None => {}
                Scroll::Smooth => {
                    let top = self.feed.top_row();
                    if top + 40 >= ROWS {
                        self.scroll_dir = -1.0;
                    } else if top == 0 && self.scroll_dir < 0.0 {
                        self.scroll_dir = 1.0;
                    }
                    self.feed.scroll_by(
                        px(SCROLL_PX_PER_SECOND * dt * self.scroll_dir),
                        window.viewport_size().height,
                    );
                }
                Scroll::Jump => self.feed.scroll_to_row(self.rng.next(ROWS - 40)),
            }
        }

        let (frames, mirror, started) = (
            self.frames.clone(),
            self.mirror.clone(),
            self.render_started.clone(),
        );
        let (image, status) = {
            let m = self.mirror.borrow();
            (
                m.image.clone(),
                format!(
                    "frame {} · received {} · painted {}",
                    m.seq, m.received, m.painted
                ),
            )
        };
        window_layout(self.feed.element(cx.entity()), image, status)
            // Painted last: when it runs, the frame's elements have all been painted.
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, _, _| {
                        let now = Instant::now();
                        let mut f = frames.borrow_mut();
                        if let Some(last) = f.last_paint {
                            f.intervals_ms.push(ms(now - last));
                        }
                        f.last_paint = Some(now);
                        if let Some(start) = started.get() {
                            f.cpu_ms.push(ms(now - start));
                        }
                        let mut m = mirror.borrow_mut();
                        if m.image.is_some() && m.painted_seq != Some(m.seq) {
                            m.painted_seq = Some(m.seq);
                            m.painted += 1;
                            if let Some(sent) = m.sent_at {
                                m.latency_ms.push(ms(now - sent));
                            }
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

fn main() {
    gpui_kit::platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        gpui_kit::init(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(Spike::new),
        )
        .unwrap();
        cx.activate(true);
    });
}
