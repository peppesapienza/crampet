//! `spikes/rust/gpui`'s `frame_bench` on gpui-kit's GPUI (gpui-pre) and its virtual list.
//! GPUI's headless app context draws `mirror_list`'s window
//! offscreen, with the platform's real text system and (on macOS) the headless Metal renderer, so
//! each frame's cost can be timed against a 120 Hz budget while nothing drives a display link.
//! `cargo run --release --features bench --bin frame_bench`; `SPIKE_FRAMES` per scenario (600).
//! Writes a screenshot of the last frame of each scenario to `target/frame_bench-<name>.png`.

use std::sync::Arc;
use std::time::Instant;

use gpui_kit::{
    AnyWindowHandle, AppContext, Context, HeadlessAppContext, IntoElement, Render, RenderImage,
    Window, px, size,
};
use gpui_kit_spike::{
    Feed, Lcg, Scale, decode, frame_set, ms, percentile, rows, rss_mb, window_layout,
};
use image::ImageFormat;

const ROWS: usize = 10_000;
const BUDGET_MS: f64 = 1000.0 / 120.0;

struct View {
    feed: Feed,
    image: Option<Arc<RenderImage>>,
    status: String,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.feed.measure(window, cx);
        window_layout(
            self.feed.element(cx.entity()),
            self.image.clone(),
            self.status.clone(),
        )
    }
}

#[derive(Clone, Copy)]
enum Change {
    Nothing,
    /// 4,000 px/s at 120 Hz.
    Scroll,
    /// A random row each frame.
    Jump,
    /// A new mirror frame every `n` frames (15 → 8 fps at 120 Hz).
    Mirror(usize, Scale),
    Both(usize, Scale),
}

fn fresh(image: &RenderImage) -> Arc<RenderImage> {
    let size = image.size(0);
    let pixels = image.as_bytes(0).unwrap().to_vec();
    let buffer =
        image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels).unwrap();
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
        buffer
    )]))
}

fn main() {
    let frames: usize = std::env::var("SPIKE_FRAMES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(600);
    let text_system = gpui_kit::platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_kit::platform::current_headless_renderer()
    });
    let window: AnyWindowHandle = cx
        .open_window(size(px(1200.), px(800.)), |_, cx| {
            cx.new(|_| View {
                feed: Feed::new(rows(ROWS)),
                image: None,
                status: String::new(),
            })
        })
        .unwrap()
        .into();
    // A Retina display: four device pixels to a point.
    cx.simulate_window_scale_factor_change(window, 2.0);

    // The first draw measures all 10,000 rows' heights (`Feed`); keep it out of the scenarios.
    let t = Instant::now();
    cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .unwrap();
    println!("First draw, measuring every row: {:.0} ms", ms(t.elapsed()));
    let measure = cx
        .update_window(window, |root, _, cx| {
            let view = root.downcast::<View>().ok().unwrap();
            view.read(cx).feed.measure_ms.clone()
        })
        .unwrap();
    println!("Of which measuring: {measure:.0?} ms\n");

    let scenarios = [
        ("static", Change::Nothing),
        ("scroll", Change::Scroll),
        ("jump", Change::Jump),
        ("mirror 8 fps, 0.33×", Change::Mirror(15, Scale::Third)),
        ("mirror 8 fps, 0.5×", Change::Mirror(15, Scale::Half)),
        ("scroll + mirror 8 fps, 0.5×", Change::Both(15, Scale::Half)),
        ("mirror every frame, 1.0×", Change::Mirror(1, Scale::Full)),
    ];
    println!(
        "| Scenario | Frames | Draw (layout + paint + atlas upload) p50 / p99 / max (ms) | Draws over {BUDGET_MS:.2} ms | GPU render + readback of the last scene p50 / p99 (ms) | RSS after (MB) |"
    );
    println!("|---|---|---|---|---|---|");
    let mut rng = Lcg(7);
    for (name, change) in scenarios {
        // Mirror frames are decoded ahead: decode cost is decode_bench's, off the main thread.
        let images: Vec<Arc<RenderImage>> = match change {
            Change::Mirror(_, scale) | Change::Both(_, scale) => {
                let set = frame_set(scale, ImageFormat::Jpeg);
                set.files
                    .iter()
                    .map(|f| decode(f, set.format).image)
                    .collect()
            }
            _ => vec![],
        };
        let mut draw = vec![];
        for i in 0..frames {
            let d = cx
                .update_window(window, |root, window, cx| {
                    let view = root.downcast::<View>().ok().unwrap();
                    view.update(cx, |v, cx| {
                        let scroll = |v: &mut View| v.feed.scroll_by(px(4000.0 / 120.0), px(800.));
                        match change {
                            Change::Nothing => {}
                            Change::Scroll => scroll(v),
                            Change::Jump => v.feed.scroll_to_row(rng.next(ROWS - 40)),
                            Change::Mirror(every, _) | Change::Both(every, _) => {
                                if matches!(change, Change::Both(..)) {
                                    scroll(v);
                                }
                                if i % every == 0 {
                                    // A new image each time, as the stream gives: a new id the
                                    // atlas hasn't seen, uploaded when it's painted.
                                    let next = fresh(&images[(i / every) % images.len()]);
                                    if let Some(old) = v.image.replace(next) {
                                        cx.drop_image(old, None);
                                    }
                                }
                            }
                        }
                        v.status = format!("frame {i}");
                        cx.notify();
                    });
                    let t = Instant::now();
                    window.draw(cx).clear(cx);
                    ms(t.elapsed())
                })
                .unwrap();
            draw.push(d);
            cx.run_until_parked();
        }
        // The GPU's share: render the last scene and read it back, which waits for the GPU. An
        // upper bound for presenting it (no readback there).
        let mut gpu = vec![];
        let mut shot = None;
        for _ in 0..20 {
            let t = Instant::now();
            shot = cx.capture_screenshot(window).ok();
            gpu.push(ms(t.elapsed()));
        }
        if let Some(shot) = shot {
            let file = format!(
                "{}/target/frame_bench-kit-{}.png",
                env!("CARGO_MANIFEST_DIR"),
                name.split([' ', ',']).next().unwrap()
            );
            shot.save(file).ok();
        }
        let over = draw.iter().filter(|d| **d > BUDGET_MS).count();
        println!(
            "| {name} | {frames} | {:.2} / {:.2} / {:.1} | {over} | {:.2} / {:.2} | {:.0} |",
            percentile(&draw, 50.0),
            percentile(&draw, 99.0),
            draw.iter().copied().fold(0.0, f64::max),
            percentile(&gpu, 50.0),
            percentile(&gpu, 99.0),
            rss_mb().unwrap_or(f64::NAN),
        );
        // Back to the top for the next scenario.
        cx.update_window(window, |root, _, cx| {
            let view = root.downcast::<View>().ok().unwrap();
            view.update(cx, |v, _| v.feed.scroll_to_row(0));
        })
        .unwrap();
    }
}
