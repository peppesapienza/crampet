//! Every SF Symbol the Swift app names has its Lucide icon (D80).

use crampet_design_system::Icon;

/// What `packages/ui` named, at `systemImage:` and `systemName:` or in a `switch`, recorded at
/// the cutover (M8): the Swift tree is frozen, so the list is complete.
const SF_SYMBOLS: &[&str] = &[
    "arrow.clockwise",
    "arrow.up",
    "arrow.up.forward.app",
    "arrow.up.left.and.arrow.down.right",
    "arrow.uturn.backward",
    "bandage",
    "camera",
    "character.cursor.ibeam",
    "checkmark",
    "checkmark.circle",
    "checkmark.circle.fill",
    "checkmark.seal.fill",
    "checkmark.shield",
    "chevron.backward",
    "chevron.down",
    "chevron.left",
    "chevron.right",
    "circle",
    "circle.inset.filled",
    "clock",
    "doc",
    "doc.on.doc",
    "doc.text",
    "doc.text.magnifyingglass",
    "ellipsis",
    "exclamationmark.bubble",
    "exclamationmark.octagon",
    "exclamationmark.triangle",
    "exclamationmark.triangle.fill",
    "eye",
    "film",
    "folder",
    "gearshape",
    "hand.draw",
    "hand.tap",
    "hourglass",
    "info.circle",
    "iphone",
    "key",
    "keyboard.chevron.compact.down",
    "largecircle.fill.circle",
    "list.bullet.indent",
    "list.bullet.rectangle",
    "list.number",
    "lock.fill",
    "magnifyingglass",
    "minus",
    "minus.circle",
    "person.fill",
    "photo",
    "play.circle",
    "play.fill",
    "play.square",
    "plus",
    "plus.square.dashed",
    "point.3.connected.trianglepath.dotted",
    "questionmark.bubble",
    "record.circle",
    "rectangle.split.2x1",
    "server.rack",
    "shippingbox",
    "sidebar.trailing",
    "slider.horizontal.3",
    "sparkles",
    "sparkles.rectangle.stack",
    "square.grid.2x2",
    "stop.fill",
    "terminal",
    "tray.and.arrow.down",
    "wand.and.stars",
    "wrench.adjustable",
    "xmark",
    "xmark.circle",
    "xmark.octagon",
    "xmark.seal.fill",
];

#[test]
fn every_sf_symbol_the_swift_app_named_has_an_icon() {
    let missing: Vec<&str> = SF_SYMBOLS
        .iter()
        .copied()
        .filter(|symbol| Icon::from_sf_symbol(symbol).is_none())
        .collect();
    assert!(missing.is_empty(), "no Lucide icon for {missing:#?}");
}
