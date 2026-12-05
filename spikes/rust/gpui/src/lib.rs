//! What the spike binaries share: the agent-feed rows, the mirror's frames, percentiles and a
//! resident-memory sampler.

use std::io::Cursor;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::{
    Div, FontWeight, ImageSource, ListState, ObjectFit, RenderImage, SharedString, div, img, list,
    prelude::*, px, rgb,
};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{Frame, ImageFormat};
use smallvec::smallvec;

/// The `p`th percentile (0–100) of `values`, in their unit; `NaN` when empty.
pub fn percentile(values: &[f64], p: f64) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = ((p / 100.0) * (sorted.len() - 1) as f64).round() as usize;
    sorted[rank.min(sorted.len() - 1)]
}

/// Resident set size of this process in MB, through `ps` (macOS and Linux; Windows has no `ps`).
pub fn rss_mb() -> Option<f64> {
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    let kb: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    Some(kb / 1024.0)
}

/// Samples RSS every 250 ms on its own thread, for the process's life, and keeps the peak since
/// the last `take_peak_mb`.
#[derive(Clone)]
pub struct RssSampler {
    peak_kb: Arc<AtomicU64>,
}

impl RssSampler {
    pub fn start() -> Self {
        let sampler = Self {
            peak_kb: Arc::new(AtomicU64::new(0)),
        };
        let s = sampler.clone();
        std::thread::spawn(move || {
            loop {
                if let Some(mb) = rss_mb() {
                    s.peak_kb.fetch_max((mb * 1024.0) as u64, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
        sampler
    }

    pub fn take_peak_mb(&self) -> f64 {
        self.peak_kb.swap(0, Ordering::Relaxed) as f64 / 1024.0
    }
}

// MARK: the feed

#[cfg(target_os = "macos")]
pub const MONO: &str = "Menlo";
#[cfg(target_os = "windows")]
const MONO: &str = "Consolas";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const MONO: &str = "DejaVu Sans Mono";

#[derive(Clone)]
pub enum Row {
    User(SharedString),
    Agent {
        title: SharedString,
        body: SharedString,
    },
    Trace(SharedString),
    Checklist(Vec<(bool, SharedString)>),
}

pub struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }
}

const WORDS: &[&str] = &[
    "tap",
    "the",
    "Continue",
    "button",
    "on",
    "welcome",
    "screen",
    "then",
    "wait",
    "for",
    "home",
    "to",
    "appear",
    "and",
    "check",
    "that",
    "balance",
    "shows",
    "selector",
    "identifier",
    "label",
    "matched",
    "snapshot",
    "settled",
    "after",
    "ms",
    "flow",
    "step",
    "sign",
    "in",
    "with",
    "account",
];

fn sentence(rng: &mut Lcg) -> String {
    let n = 6 + rng.next(14);
    let words: Vec<&str> = (0..n).map(|_| WORDS[rng.next(WORDS.len())]).collect();
    let mut s = words.join(" ");
    s.push('.');
    s[..1].to_uppercase() + &s[1..]
}

pub fn rows(count: usize) -> Vec<Row> {
    let mut rng = Lcg(42);
    (0..count)
        .map(|ix| match rng.next(4) {
            0 => Row::User(
                (0..1 + rng.next(3))
                    .map(|_| sentence(&mut rng))
                    .collect::<Vec<_>>()
                    .join(" ")
                    .into(),
            ),
            1 => Row::Agent {
                title: format!("Step {ix}").into(),
                body: (0..1 + rng.next(6))
                    .map(|_| sentence(&mut rng))
                    .collect::<Vec<_>>()
                    .join(" ")
                    .into(),
            },
            2 => Row::Trace(
                (0..1 + rng.next(12))
                    .map(|i| {
                        format!(
                            "{:>3}  tap {{ identifier: \"login.{}\" }}  → ok  {} ms",
                            i,
                            WORDS[rng.next(WORDS.len())],
                            200 + rng.next(600)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
                    .into(),
            ),
            _ => Row::Checklist(
                (0..3 + rng.next(6))
                    .map(|_| (rng.next(2) == 0, sentence(&mut rng).into()))
                    .collect(),
            ),
        })
        .collect()
}

pub fn render_row(row: &Row) -> gpui::AnyElement {
    let base = div()
        .w_full()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(rgb(0xe5e5e5))
        .flex()
        .flex_col()
        .gap_1()
        .text_sm();
    match row {
        Row::User(text) => base
            .child(
                div()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(0xeef2ff))
                    .child(text.clone()),
            )
            .into_any_element(),
        Row::Agent { title, body } => base
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
            .child(div().text_color(rgb(0x404040)).child(body.clone()))
            .into_any_element(),
        Row::Trace(text) => base
            .child(
                div()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(0xf5f5f5))
                    .font_family(MONO)
                    .text_xs()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(text.clone()),
            )
            .into_any_element(),
        Row::Checklist(items) => base
            .children(items.iter().map(|(done, text)| {
                div()
                    .flex()
                    .gap_2()
                    .child(if *done { "☑" } else { "☐" })
                    .child(text.clone())
            }))
            .into_any_element(),
    }
}

/// The spike's window: the feed on the left, the mirror on the right.
pub fn window_layout(
    list_state: ListState,
    rows: std::rc::Rc<Vec<Row>>,
    image: Option<Arc<RenderImage>>,
    status: String,
) -> Div {
    div()
        .size_full()
        .flex()
        .bg(rgb(0xffffff))
        .text_color(rgb(0x171717))
        .child(
            list(list_state, move |ix, _, _| render_row(&rows[ix]))
                .flex_1()
                .h_full(),
        )
        .child(
            div()
                .w(px(340.))
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .p_2()
                .border_l_1()
                .border_color(rgb(0xe5e5e5))
                .bg(rgb(0xfafafa))
                .child(div().text_xs().child(status))
                .child(match image {
                    Some(image) => img(ImageSource::Render(image))
                        .w(px(300.))
                        .h(px(652.))
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    None => div()
                        .w(px(300.))
                        .h(px(652.))
                        .bg(rgb(0xe5e5e5))
                        .into_any_element(),
                }),
        )
}

// MARK: frames

/// Which share of the 1206×2622 screen a frame has.
#[derive(Clone, Copy, PartialEq)]
pub enum Scale {
    Third,
    Half,
    Full,
}

pub struct FrameSet {
    pub format: ImageFormat,
    pub files: Vec<Arc<[u8]>>,
}

/// The fixture's recorded frames (0.33×, JPEG, as the driver sends them), resized and re-encoded for
/// the other scales and for PNG.
pub fn frame_set(scale: Scale, format: ImageFormat) -> FrameSet {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../packages/ui/Fixtures/sessions/fixture-flows/frames"
    );
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    let files = paths
        .iter()
        .map(|path| {
            let bytes = std::fs::read(path).unwrap();
            if scale == Scale::Third && format == ImageFormat::Jpeg {
                return Arc::from(bytes);
            }
            let (w, h) = match scale {
                Scale::Third => (398, 865),
                Scale::Half => (603, 1311),
                Scale::Full => (1206, 2622),
            };
            let resized = image::load_from_memory(&bytes)
                .unwrap()
                .resize_exact(w, h, image::imageops::FilterType::Triangle)
                .to_rgb8();
            let mut out = Vec::new();
            match format {
                ImageFormat::Png => resized
                    .write_with_encoder(PngEncoder::new(Cursor::new(&mut out)))
                    .unwrap(),
                // The driver's default quality (docs/device-layer/ios.md).
                _ => resized
                    .write_with_encoder(JpegEncoder::new_with_quality(Cursor::new(&mut out), 60))
                    .unwrap(),
            }
            Arc::from(out)
        })
        .collect();
    FrameSet { format, files }
}

pub struct Decoded {
    pub image: Arc<RenderImage>,
    pub decode_ms: f64,
    pub swizzle_ms: f64,
}

/// What GPUI's own `Image` path does (`decode_static_image`), timed in two parts: decode to
/// RGBA, then swap R and B in place for the BGRA atlas; then the buffer moves into the image.
pub fn decode(bytes: &[u8], format: ImageFormat) -> Decoded {
    let t = Instant::now();
    let mut rgba = image::load_from_memory_with_format(bytes, format)
        .unwrap()
        .into_rgba8();
    let decode_ms = ms(t.elapsed());
    let t = Instant::now();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let swizzle_ms = ms(t.elapsed());
    // Not `SmallVec::from_elem`, which clones the frame (decode_bench).
    let image = Arc::new(RenderImage::new(smallvec![Frame::new(rgba)]));
    Decoded {
        image,
        decode_ms,
        swizzle_ms,
    }
}

/// The driver's poller stand-in: one frame every `1 / fps` s on a plain thread, until the
pub fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
