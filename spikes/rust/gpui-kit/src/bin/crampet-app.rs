//! `spikes/rust/gpui`'s `crampet-app` on gpui-kit, for the binary size: the same window through
//! `gpui_kit::open_window` (gpui-base's `Root`); `--features components` links gpui-component and
//! its assets as gpui-kit's defaults do. Spike #269: the smallest app worth packaging. One GPUI window that says where it found the
//! command-line tool and the driver products, laid out as D55 says an install holds them, and a
//! Quit menu. `--smoke` prints the same and quits after the window has opened (no display needed
//! to get that far on Linux; on macOS the window opens even with the screen locked).

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{
    App, Bounds, Context, KeyBinding, Menu, MenuItem, SharedString, Window, WindowBounds,
    WindowOptions, actions, div, prelude::*, px, rgb, size,
};

actions!(crampet, [Quit]);

/// Where the install put this binary's neighbours (D55): the CLI and the driver's products.
struct Layout {
    exe: PathBuf,
    cli: Option<PathBuf>,
    driver: Option<PathBuf>,
}

impl Layout {
    fn find() -> Self {
        let exe = std::env::current_exe()
            .and_then(|p| p.canonicalize())
            .unwrap_or_default();
        let dir = exe.parent().unwrap_or(Path::new(".")).to_path_buf();
        let cli_name = if cfg!(windows) {
            "crampet.exe"
        } else {
            "crampet"
        };
        // macOS: Contents/Helpers/crampet (Contents/MacOS/Crampet is the same name on a
        // case-insensitive volume). Linux: next to the app, whose binary is `crampet-app`. Windows
        // is an open question (docs/spikes/12-packaging.md).
        let cli = [dir.join("../Helpers").join(cli_name), dir.join(cli_name)]
            .into_iter()
            .find(|p| p.is_file());
        let driver = [
            dir.join("../Resources/driver"),
            dir.join("../share/crampet/driver"),
            dir.join("driver"),
        ]
        .into_iter()
        .find(|p| p.is_dir());
        Self { exe, cli, driver }
    }

    fn lines(&self) -> Vec<String> {
        let show = |p: &Option<PathBuf>| {
            p.as_ref()
                .and_then(|p| p.canonicalize().ok())
                .map_or("not found".to_owned(), |p| p.display().to_string())
        };
        vec![
            format!("Crampet {} (packaging spike)", env!("CARGO_PKG_VERSION")),
            format!("app: {}", self.exe.display()),
            format!("crampet: {}", show(&self.cli)),
            format!("driver: {}", show(&self.driver)),
        ]
    }
}

struct Main {
    lines: Vec<SharedString>,
}

impl Render for Main {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x171717))
            .children(self.lines.iter().cloned())
    }
}

fn main() {
    let smoke = std::env::args().any(|a| a == "--smoke");
    let layout = Layout::find();
    for line in layout.lines() {
        println!("{line}");
    }
    gpui_kit::application().run(move |cx: &mut App| {
        gpui_kit::init(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.set_menus([Menu::new("Crampet").items([MenuItem::action("Quit Crampet", Quit)])]);
        let lines = layout.lines().into_iter().map(SharedString::from).collect();
        let bounds = Bounds::centered(None, size(px(640.), px(240.)), cx);
        let opened = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| Main { lines }),
        );
        cx.activate(true);
        cx.spawn(async move |cx| {
            println!(
                "window: {}",
                if opened.is_ok() { "opened" } else { "failed" }
            );
            if let Err(error) = opened {
                eprintln!("{error:#}");
            }
            if smoke {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}
