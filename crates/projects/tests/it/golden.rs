//! `crampet.yaml` is a contract (13 §2): every one in the repo reads into the typed model, the
//! ported `ConfigWriter` writes it back byte for byte, and what it writes reads back as the same
//! config. This is the model-level check `crates/yaml`'s node-level golden test leaves to #276
//! (docs/spikes/07-yaml.md).

use std::fs;
use std::path::{Path, PathBuf};

use crampet_projects::ProjectConfig;

/// Every `crampet.yaml`, found by walking the repo rather than asking git, so the test runs
/// wherever the sources are (`git ls-files '*crampet.yaml'`).
fn configs() -> Vec<PathBuf> {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                // Build output and dependencies, not the repo's own files.
                let skipped = [".git", ".build", "target", "node_modules", "DerivedData"];
                if !skipped.contains(&name.as_str()) {
                    walk(&path, found);
                }
            } else if name == "crampet.yaml" {
                found.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    walk(&root, &mut found);
    found.sort();
    found
}

#[test]
fn every_config_in_the_repo_is_written_back_byte_for_byte() {
    // Given every `crampet.yaml` in the repo
    let configs = configs();
    assert!(
        configs
            .iter()
            .any(|path| path.ends_with("fixtures/sample-ios-app/.crampet/crampet.yaml")),
        "{configs:?}"
    );

    // When each is read and written; Then the bytes are the same
    for path in configs {
        // A checkout with `core.autocrlf` adds CRs; the canonical form has none.
        let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let source = path.display().to_string();
        let config = ProjectConfig::from_yaml_text(&text, Some(&source))
            .unwrap_or_else(|error| panic!("{error}"));
        let written = config.yaml();
        assert_eq!(written, text, "{source}");
        assert_eq!(
            ProjectConfig::from_yaml_text(&written, None).unwrap(),
            config,
            "{source}"
        );
    }
}
