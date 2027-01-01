//! `unsafe` stays in the FFI modules D78 names, and the check catches each way of allowing it.

use std::fs;
use std::path::Path;

use crampet_architecture::{UNSAFE_ALLOWED, lowers_unsafe_code, unsafe_violations};

#[test]
fn only_the_listed_ffi_modules_allow_unsafe_code() {
    // Given the crates folder
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");

    // When its unsafe code is checked
    let found = unsafe_violations(&crates);

    // Then only the listed modules allow it, and each still needs listing
    assert!(found.is_empty(), "{}", found.join("\n"));
    for module in UNSAFE_ALLOWED {
        let source = fs::read_to_string(crates.join(module)).expect("a listed module exists");
        assert!(
            lowers_unsafe_code(&source),
            "{module} no longer needs listing"
        );
    }
}

// The attributes are put together here so that this file doesn't hold one itself.
#[test]
fn every_way_of_allowing_unsafe_code_is_seen() {
    // Given each way of allowing the lint, as source
    let lint = "unsafe_code";

    // When / Then each one is seen as allowing it
    for source in [
        format!("#![allow({lint})]"),
        format!("#[allow({lint})]\nfn f() {{}}"),
        format!("#[allow(dead_code, {lint})]"),
        format!("#[allow(clippy::all, {lint}, reason = \"ffi\")]"),
        format!("#[allow(\n    {lint}\n)]"),
        format!("#[expect({lint})]"),
        format!("#![warn({lint})]"),
        format!("#[cfg_attr(windows, allow({lint}))]"),
    ] {
        assert!(lowers_unsafe_code(&source), "{source}");
    }
}

#[test]
fn denying_or_mentioning_unsafe_code_is_fine() {
    // Given ways of denying or mentioning the lint, as source
    let lint = "unsafe_code";

    // When / Then none of them counts as allowing it
    for source in [
        format!("#![deny({lint})]"),
        format!("#![forbid({lint})]"),
        format!("//! This module alone has `allow({lint})`."),
        format!("    // allow({lint})"),
        format!("let lint = \"{lint}\";"),
    ] {
        assert!(!lowers_unsafe_code(&source), "{source}");
    }
}

#[test]
fn an_allow_outside_the_list_fails_and_a_crate_without_the_lints_is_seen() {
    // Given a listed module that allows it, and an unlisted file and a crate without the lints that do too
    let crates = Path::new(env!("CARGO_TARGET_TMPDIR")).join("unsafe-allow-list");
    let _ = fs::remove_dir_all(&crates);
    let write = |file: &str, text: &str| {
        let file = crates.join(file);
        fs::create_dir_all(file.parent().expect("a folder")).expect("folders");
        fs::write(file, text).expect("a file");
    };
    let allow = format!("#![allow({})]\n", "unsafe_code");
    let inherits = "[package]\n[lints]\nworkspace = true\n";
    write("processes/Cargo.toml", inherits);
    write("processes/src/ffi.rs", &allow);
    assert_eq!(unsafe_violations(&crates), Vec::<String>::new());

    // When the same file name is in another crate, and another module of a listed one allows it
    write("flows/Cargo.toml", inherits);
    write("flows/src/ffi.rs", &allow);
    write("processes/src/spawn.rs", &allow);
    write("device/Cargo.toml", "[package]\n[dependencies]\n");
    let found = unsafe_violations(&crates);

    // Then the three violations are reported in order
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[0].starts_with("device/Cargo.toml"), "{found:?}");
    assert!(found[1].starts_with("flows/src/ffi.rs"), "{found:?}");
    assert!(found[2].starts_with("processes/src/spawn.rs"), "{found:?}");
}
