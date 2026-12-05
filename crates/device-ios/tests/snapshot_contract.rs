//! The roles and texts iOS's rules give the contract's snapshots, the half of
//! `every_response_decodes_into_the_device_value` (driver-client's `contract.rs`) that is
//! iOS's own.
#![cfg(target_os = "macos")]

use std::path::Path;
use std::time::SystemTime;

use crampet_device::Snapshot;
use crampet_device_ios::IosRules;
use crampet_driver_api::{DriverResponse, RawSnapshot};
use crampet_driver_client::SnapshotRules;
use crampet_primitives::Role;

fn snapshot(file: &str) -> Snapshot {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/driver/commands/snapshot")
        .join(file);
    let data = std::fs::read(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
    let raw: DriverResponse<RawSnapshot> = serde_json::from_slice(&data).unwrap();
    IosRules.snapshot(&raw.get().unwrap(), 7, "app", SystemTime::now())
}

/// The roles and texts (or values) of a snapshot's nodes, in pre-order.
fn nodes(snapshot: &Snapshot) -> Vec<(Role, Option<String>)> {
    std::iter::once(&snapshot.root)
        .chain(&snapshot.system)
        .flat_map(|surface| surface.pre_order())
        .map(|node| (node.role, node.text.clone().or_else(|| node.value.clone())))
        .collect()
}

#[test]
fn the_contracts_snapshots_take_ios_roles_and_texts() {
    let text = |text: &str| Some(text.to_owned());
    assert_eq!(
        nodes(&snapshot("response.json")),
        [
            (Role::Application, None),
            (Role::NavigationBar, None),
            (Role::StaticText, text("Sign in")),
            (Role::TextField, text("a@b.c")),
            (Role::SecureTextField, None),
            (Role::Switch, text("1")),
            (Role::Button, text("Sign in")),
            (
                Role::StaticText,
                text("Café — “quoted” / back\\slash\ttab\nnew line\u{1}\u{7f}\u{2028}")
            ),
            (Role::Keyboard, None),
            (Role::Button, None),
        ]
    );
    for file in ["response.landscape-right.json", "response.upside-down.json"] {
        assert_eq!(
            nodes(&snapshot(file)),
            [(Role::Application, None)],
            "{file}"
        );
    }
    let foreign = snapshot("response.unknown-element-type.json");
    let roles: Vec<Role> = foreign
        .root
        .pre_order()
        .into_iter()
        .map(|node| node.role)
        .collect();
    assert!(roles.iter().all(|role| *role == Role::Unknown), "{roles:?}");
}
