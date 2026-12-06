//! `EngineDevicesTests.swift`.

mod support;

use std::sync::Arc;

use crampet_device_test_support::{ScriptedDriver, ui_driver};
use support::{FakePlatform, booted_device};

#[tokio::test]
async fn lists_the_simulators_a_run_can_pick() {
    let platform = FakePlatform::new(
        ui_driver(&Arc::new(ScriptedDriver::new(vec![]))),
        None,
        false,
        None,
    );
    let engine = support::engine_with(platform.adapters());

    let simulators = engine.simulators().await.unwrap();

    assert_eq!(simulators, [booted_device()]);
}
