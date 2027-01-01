//! Every behaviour that needs only the fixture and a driver, as scenarios on one driver.

use crate::support::{SIGNED_IN, SIGNED_OUT, Scenario, enabled, run_on_one_driver};
use crate::{agent_tools, alerts, elements, screen_frames, scrolling};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn the_driver_does_what_the_host_asks() {
    if !enabled() {
        return;
    }
    let scenarios = vec![
        Scenario::new(
            "home button and back",
            SIGNED_IN,
            elements::leaves_and_returns,
        ),
        Scenario::new("typing", SIGNED_OUT, elements::types_only_into_the_target),
        Scenario::new("gestures", SIGNED_OUT, elements::performs_every_gesture),
        Scenario::new(
            "refusals",
            SIGNED_OUT,
            elements::refuses_rather_than_guesses,
        ),
        Scenario::new(
            "identical matches",
            SIGNED_IN,
            elements::taps_the_indexed_twin,
        ),
        Scenario::new("hide keyboard", SIGNED_OUT, elements::hides_the_keyboard),
        Scenario::new("raw swipe", SIGNED_IN, scrolling::a_swipe_dismisses_a_sheet),
        Scenario::new(
            "long list",
            SIGNED_IN,
            scrolling::scrolls_to_the_end_and_back,
        ),
        Scenario::new(
            "under the tab bar",
            SIGNED_IN,
            scrolling::taps_clear_of_the_tab_bar,
        ),
        Scenario::new("app's alert", SIGNED_IN, alerts::answers_the_apps_alert),
        Scenario::new(
            "permission prompt",
            SIGNED_IN,
            alerts::answers_a_permission_prompt,
        )
        .on_a_fresh_install(),
        Scenario::new(
            "frame rate",
            SIGNED_IN,
            screen_frames::arrive_in_order_at_the_rate,
        ),
        Scenario::new(
            "frame fallback",
            SIGNED_IN,
            screen_frames::fall_back_between_commands,
        ),
        Scenario::new("agent tools", SIGNED_IN, agent_tools::drive_the_fixture)
            .on_a_fresh_install(),
    ];

    run_on_one_driver(scenarios, "driver-scenarios.log").await;
}
