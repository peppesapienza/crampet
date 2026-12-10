//! Every SF Symbol the Swift app names has its Lucide icon (D80). The Swift tree goes at the
//! cutover (M8); until then this reads it, so a symbol added there can't be missed here.

use std::path::Path;

use crampet_design_system::Icon;

/// Symbols chosen in a `switch` rather than written at `systemImage:`, which the scan can't see.
const IN_SWITCHES: &[&str] = &[
    "hand.tap",
    "character.cursor.ibeam",
    "key",
    "hand.draw",
    "chevron.backward",
    "exclamationmark.bubble",
    "keyboard.chevron.compact.down",
    "arrow.clockwise",
    "hourglass",
    "eye",
    "camera",
    "wrench.adjustable",
    "exclamationmark.triangle",
    "xmark.octagon",
    "info.circle",
    "sparkles.rectangle.stack",
    "point.3.connected.trianglepath.dotted",
    "square.grid.2x2",
    "slider.horizontal.3",
    "bandage",
    "play.circle",
    "doc",
    "photo",
    "list.bullet.indent",
    "record.circle",
    "terminal",
    "exclamationmark.octagon",
    "largecircle.fill.circle",
    "circle",
];

fn swift_files(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            swift_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "swift") {
            files.push(path);
        }
    }
}

#[test]
fn every_sf_symbol_in_packages_ui_has_an_icon() {
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/ui/Sources");
    let mut missing: Vec<String> = IN_SWITCHES
        .iter()
        .filter(|symbol| Icon::from_sf_symbol(symbol).is_none())
        .map(ToString::to_string)
        .collect();
    if sources.is_dir() {
        let mut files = Vec::new();
        swift_files(&sources, &mut files);
        for file in files {
            let text = std::fs::read_to_string(&file).expect("a Swift file");
            for marker in ["systemName: \"", "systemImage: \""] {
                for (start, _) in text.match_indices(marker) {
                    let rest = &text[start + marker.len()..];
                    let symbol = &rest[..rest.find('"').expect("a closing quote")];
                    if Icon::from_sf_symbol(symbol).is_none() {
                        missing.push(format!("{symbol} ({})", file.display()));
                    }
                }
            }
        }
    }
    assert!(missing.is_empty(), "no Lucide icon for {missing:#?}");
}
