//! `gallery`: the design system's components in a window. `gallery --screenshots <dir>` (with the
//! `screenshots` feature) draws each page in both appearances offscreen into PNGs instead.

use gpui::prelude::*;
use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

use crampet_design_system::Theme;
use crampet_gallery::{Gallery, pages};

/// Wide enough for a project window's page beside the list of pages.
const WIDTH: f32 = 1440.;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(index) = args.iter().position(|arg| arg == "--screenshots") {
        let Some(dir) = args.get(index + 1) else {
            eprintln!("usage: gallery --screenshots <dir>");
            std::process::exit(2);
        };
        screenshots(std::path::Path::new(dir));
        return;
    }
    let smoke = args.iter().any(|arg| arg == "--smoke");
    gpui_platform::application().run(move |cx: &mut App| {
        Theme::set(cx.window_appearance().into(), cx);
        crampet_design_system::tokens::load_fonts(cx);
        crampet_design_system::text_input::bind_keys(cx);
        crampet_features::runtime::Runtime::init(cx);
        let bounds = Bounds::centered(None, size(px(WIDTH), px(860.)), cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Crampet design system".into()),
                    ..TitlebarOptions::default()
                }),
                ..WindowOptions::default()
            },
            |_, cx| cx.new(|_| Gallery::new("Design system", pages::all())),
        );
        cx.spawn(async move |cx| {
            if let Err(error) = window.await {
                eprintln!("gallery: no window: {error:#}");
                cx.update(|cx| cx.quit());
                return;
            }
            cx.update(|cx| cx.activate(true));
            // `--smoke` opens the window, lets it draw, and quits: proof the gallery runs on a
            // host whose screen nobody's looking at.
            if smoke {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                println!("gallery: window opened");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}

#[cfg(feature = "screenshots")]
fn screenshots(dir: &std::path::Path) {
    use std::sync::Arc;

    use crampet_design_system::Appearance;
    use gpui::{AnyWindowHandle, HeadlessAppContext};

    std::fs::create_dir_all(dir).expect("the screenshots' folder");
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(|cx| {
        crampet_features::runtime::Runtime::init(cx);
        crampet_design_system::tokens::load_fonts(cx);
    });
    let window: AnyWindowHandle = cx
        .open_window(size(px(WIDTH), px(1100.)), |_, cx| {
            cx.new(|_| Gallery::new("Design system", pages::all()))
        })
        .expect("a headless window")
        .into();
    cx.simulate_window_scale_factor_change(window, 2.0);
    let pages = pages::all();
    for appearance in Appearance::ALL {
        for (index, page) in pages.iter().enumerate() {
            cx.update_window(window, |root, window, cx| {
                let gallery = root.downcast::<Gallery>().expect("the gallery");
                gallery.update(cx, |gallery, cx| {
                    Gallery::set_appearance(appearance, cx);
                    gallery.select(index, cx);
                });
                window.draw(cx).clear(cx);
            })
            .expect("a frame");
            cx.run_until_parked();
            let file = dir.join(format!("{}-{}.png", page.slug(), appearance.name()));
            cx.capture_screenshot(window)
                .expect("a screenshot")
                .save(&file)
                .expect("the PNG");
            println!("{}", file.display());
        }
    }
}

#[cfg(not(feature = "screenshots"))]
fn screenshots(_: &std::path::Path) {
    eprintln!("gallery: built without the `screenshots` feature");
    std::process::exit(2);
}
