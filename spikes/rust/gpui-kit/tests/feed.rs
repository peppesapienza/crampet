//! Can gpui-kit's UI tests drive a Crampet-shaped view headlessly (M7's gallery and screen parity
//! checks)? The spike's window, 10,000 rows on the virtual list beside the mirror panel, in a
//! `#[gpui_kit::test]`: find rows, read their role and bounds, scroll the list by a wheel event,
//! and see which rows are drawn after.

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, Bounds, Context, ElementId, IntoElement, Point, Render, Role, ScrollDelta,
    TestAppContext, Window, WindowBounds, WindowOptions, point, px, size,
};
use gpui_kit_spike::{Feed, rows, window_layout};

struct View {
    feed: Feed,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.feed.measure(window, cx);
        window_layout(self.feed.element(cx.entity()), None, "frame 0".into())
    }
}

fn row(ix: usize) -> ElementId {
    ElementId::from(("row", ix))
}

#[gpui_kit::test]
fn drives_the_feed_headlessly(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(1200.), px(800.)),
                })),
                ..Default::default()
            },
            cx,
            |_, cx| {
                cx.new(|_| View {
                    feed: Feed::new(rows(10_000)),
                })
            },
        )
        .unwrap()
    });

    let drawn = cx
        .update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let feed = window.find("feed");
            assert_eq!(feed.role(), Some(Role::List));
            assert_eq!(feed.label(), Some("Agent feed"));

            let first = window.find(row(0));
            assert_eq!(first.role(), Some(Role::ListItem));
            assert!(first.visible());
            assert!(first.bounds().size.height > px(0.));
            // Only what's on screen is drawn, so only that can be found.
            assert!(window.try_find(row(5_000)).is_none());
            (0..10_000)
                .filter(|ix| window.try_find(row(*ix)).is_some())
                .count()
        })
        .unwrap();
    assert!((5..100).contains(&drawn), "{drawn} rows drawn");

    let (top, content) = view.read_with(cx, |v, _| (v.feed.top_row(), v.feed.content_height()));
    assert_eq!(top, 0);
    assert!(content > px(100_000.), "content is {content:?}");

    cx.update_window(window, |_, window, cx| {
        window.scroll("feed", ScrollDelta::Pixels(point(px(0.), px(-20_000.))), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let top = view.read_with(cx, |v, _| v.feed.top_row());
    assert!(top > 0, "the wheel scrolled the list");
    cx.update_window(window, |_, window, _| {
        assert!(window.try_find(row(0)).is_none());
        let shown = window.find(row(top));
        assert_eq!(shown.role(), Some(Role::ListItem));
    })
    .unwrap();
}
