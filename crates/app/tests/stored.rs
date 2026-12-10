//! What the app keeps between launches, as its file holds it.

#[path = "../../engine/tests/support/mod.rs"]
mod engine_support;

use crampet_app::stored::{Stored, WindowState};
use crampet_primitives::SessionId;
use crampet_workspace::window::{Appearance, CheckoutReference, Route};

#[test]
fn a_new_store_starts_dark_with_no_windows() {
    let store = engine_support::folder();
    let stored = Stored::load(&store);
    assert_eq!(stored.appearance(), Appearance::Dark);
    assert_eq!(stored.open_checkouts(), []);
    // Reading creates nothing.
    assert_eq!(std::fs::read_dir(&store).unwrap().count(), 0);
}

#[test]
fn what_is_set_is_read_back_by_the_next_launch() {
    let store = engine_support::folder();
    // A store that isn't there yet.
    let folder = store.join("Crampet");
    let (first, second) = (
        CheckoutReference::new("/tmp/first"),
        CheckoutReference::new("/tmp/second"),
    );
    let session = WindowState {
        route: Route::Session(SessionId::new()),
        inspector: false,
    };

    let mut stored = Stored::load(&folder);
    stored.set_appearance(Appearance::System);
    stored.opened(&first);
    stored.opened(&second);
    stored.opened(&first);
    stored.set_window(&first, session);
    stored.closed(&second);

    let read = Stored::load(&folder);
    assert_eq!(read.appearance(), Appearance::System);
    assert_eq!(read.open_checkouts(), std::slice::from_ref(&first));
    assert_eq!(read.window(&first), Some(session));
    assert_eq!(read.window(&second), None);
}

#[test]
fn a_file_that_does_not_read_is_replaced() {
    let store = engine_support::folder();
    std::fs::write(store.join("app.json"), "{ not json").unwrap();

    let mut stored = Stored::load(&store);
    assert_eq!(stored.appearance(), Appearance::Dark);
    stored.set_appearance(Appearance::Light);

    assert_eq!(Stored::load(&store).appearance(), Appearance::Light);
}
