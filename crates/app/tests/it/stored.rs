//! What the app keeps between launches, as its file holds it.

use crate::engine_support;

use crampet_app::stored::{Stored, WindowState};
use crampet_primitives::SessionId;
use crampet_workspace::window::{Appearance, CheckoutReference, Route};

#[test]
fn a_new_store_starts_dark_with_no_windows() {
    // Given an empty folder
    let store = engine_support::folder();

    // When it's loaded
    let stored = Stored::load(&store);

    // Then it's dark with no windows, and nothing is written
    assert_eq!(stored.appearance(), Appearance::Dark);
    assert_eq!(stored.open_checkouts(), []);
    // Reading creates nothing.
    assert_eq!(std::fs::read_dir(&store).unwrap().count(), 0);
}

#[test]
fn what_is_set_is_read_back_by_the_next_launch() {
    // Given a store folder that isn't there yet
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

    // When appearance and windows are set
    let mut stored = Stored::load(&folder);
    stored.set_appearance(Appearance::System);
    stored.opened(&first);
    stored.opened(&second);
    stored.opened(&first);
    stored.set_window(&first, session);
    stored.closed(&second);

    // Then the next launch reads them
    let read = Stored::load(&folder);
    assert_eq!(read.appearance(), Appearance::System);
    assert_eq!(read.open_checkouts(), std::slice::from_ref(&first));
    assert_eq!(read.window(&first), Some(session));
    assert_eq!(read.window(&second), None);
}

#[test]
fn a_file_that_does_not_read_is_replaced() {
    // Given a corrupt file
    let store = engine_support::folder();
    std::fs::write(store.join("app.json"), "{ not json").unwrap();

    // When it's loaded and changed
    let mut stored = Stored::load(&store);
    assert_eq!(stored.appearance(), Appearance::Dark);
    stored.set_appearance(Appearance::Light);

    // Then it's replaced by what was set
    assert_eq!(Stored::load(&store).appearance(), Appearance::Light);
}
