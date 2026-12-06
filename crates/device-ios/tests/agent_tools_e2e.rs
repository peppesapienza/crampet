//! `AgentToolsE2ETests`: the navigation tools of `DeviceTools` on the fixture app, as an agent
//! drives them: through the real driver, by ref.
//!
//!     CRAMPET_E2E=1 cargo nextest run -p crampet-device-ios --test agent_tools_e2e --run-ignored all
#![cfg(target_os = "macos")]

mod support;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crampet_agent_tools::{AgentTool, DeviceTools, LifecycleRelauncher, ToolOutput};
use crampet_device::DeviceSession;
use crampet_device_ios::{IosRules, SimctlLifecycle};
use crampet_driver_client::HttpUIDriver;
use crampet_processes::ProcessRunner;
use serde_json::{Value, json};
use support::{APP_ID, enabled, fixture_build};

const SIGNED_IN: [&str; 2] = ["-crampetSkipLogin", "-crampetDisableAnimations"];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
// One scripted session, as the Swift test is: splitting it would relaunch the fixture per part.
#[allow(clippy::too_many_lines)]
async fn navigation_tools_drive_the_fixture() {
    if !enabled() {
        return;
    }
    support::with_fixture(
        &SIGNED_IN,
        true,
        None,
        "agent-tools",
        |client, device| async move {
            let session = Arc::new(DeviceSession::new(
                APP_ID,
                Arc::new(HttpUIDriver::new(client, IosRules)),
            ));
            let relauncher = LifecycleRelauncher::new(
                Arc::new(SimctlLifecycle::new(ProcessRunner::default())),
                device,
                APP_ID,
                fixture_build().await.artifact,
                SIGNED_IN
                    .iter()
                    .map(|&argument| argument.to_owned())
                    .collect(),
                HashMap::new(),
            );
            let tools = DeviceTools::with_options(
                session,
                crampet_agent_tools::DeviceToolsOptions {
                    relauncher: Some(Arc::new(relauncher)),
                    ..Default::default()
                },
            );
            let agent = Agent::new(tools.tools()?);

            let home = agent.call("observe", json!({})).await;
            assert!(home.text.contains("home.greeting"), "{}", home.text);

            let shot = agent.call("screenshot", json!({})).await;
            assert!(!shot.is_error, "{}", shot.text);
            let picture = shot.image.expect("a screenshot");
            assert!(picture.mime_type == "image/jpeg" && picture.data.starts_with(&[0xFF, 0xD8]));

            // A permission prompt over the app: answered with handle_alert, not a ref.
            agent.tap("Settings").await;
            agent
                .call("tap", json!({"ref": agent.ref_of("settings.location")}))
                .await;
            let alert = agent
                .call("handle_alert", json!({"action": "dismiss"}))
                .await;
            assert!(
                !alert.is_error && alert.text.starts_with("Answered the alert (dismiss)."),
                "{}",
                alert.text
            );
            let denied = agent
                .call(
                    "wait_for",
                    json!({"text": "Location: denied", "timeout_ms": 5000}),
                )
                .await;
            assert!(
                denied.text.starts_with(r#""Location: denied" is visible."#),
                "{}",
                denied.text
            );
            let none = agent
                .call("handle_alert", json!({"action": "accept"}))
                .await;
            assert!(none.is_error, "no prompt is showing");

            // A pushed screen, left with back.
            let about = agent.tap("About (UIKit)").await;
            assert!(about.text.contains("Tapped"), "{}", about.text);
            let back = agent.call("back", json!({})).await;
            assert!(
                !back.is_error && back.text.starts_with("Went back. The screen changed:"),
                "{}",
                back.text
            );
            assert!(back.text.contains("settings.location"), "{}", back.text);
            let root = agent.call("back", json!({})).await;
            assert!(root.is_error, "the root screen has no back button");

            // Gestures on the Settings list.
            let scrolled = agent.call("scroll", json!({"direction": "down"})).await;
            assert!(
                !scrolled.is_error && scrolled.text.starts_with("Scrolled down."),
                "{}",
                scrolled.text
            );
            let swiped = agent.call("swipe", json!({"direction": "down"})).await;
            assert!(
                !swiped.is_error && swiped.text.starts_with("Swiped down."),
                "{}",
                swiped.text
            );
            let pressed = agent
                .call(
                    "long_press",
                    json!({"ref": agent.ref_of("Help (Web)"), "duration_ms": 600}),
                )
                .await;
            assert!(
                !pressed.is_error && pressed.text.starts_with("Long-pressed"),
                "{}",
                pressed.text
            );

            let gone = agent
                .call(
                    "wait_for",
                    json!({"text": "No such text", "state": "gone", "timeout_ms": 500}),
                )
                .await;
            assert!(
                gone.text.starts_with(r#""No such text" is gone."#),
                "{}",
                gone.text
            );
            let timed_out = agent
                .call(
                    "wait_for",
                    json!({"text": "No such text", "timeout_ms": 500}),
                )
                .await;
            assert!(
                timed_out.text.starts_with("Timed out after 500 ms"),
                "{}",
                timed_out.text
            );

            // Back to the first screen: signed in, on Home.
            let reopened = agent.call("relaunch", json!({"clear_state": false})).await;
            assert!(
                reopened.text.starts_with("Relaunched."),
                "{}",
                reopened.text
            );
            assert!(reopened.text.contains("home.greeting"), "{}", reopened.text);

            // Reinstalled from the build, it still opens on Home, with nothing left of the visit.
            agent.tap("Settings").await;
            let reset = agent.call("relaunch", json!({"clear_state": true})).await;
            assert!(
                reset.text.starts_with("Relaunched with a clean state."),
                "{}",
                reset.text
            );
            assert!(reset.text.contains("home.greeting"), "{}", reset.text);
            Ok(())
        },
    )
    .await;
}

/// Calls tools by name, as the MCP endpoint does, and finds refs in the last screen it showed.
struct Agent {
    tools: HashMap<String, AgentTool>,
    last_screen: Mutex<String>,
}

impl Agent {
    fn new(tools: Vec<AgentTool>) -> Self {
        Self {
            tools: tools
                .into_iter()
                .map(|tool| (tool.name.clone(), tool))
                .collect(),
            last_screen: Mutex::default(),
        }
    }

    async fn call(&self, name: &str, arguments: Value) -> ToolOutput {
        let tool = self
            .tools
            .get(name)
            .unwrap_or_else(|| panic!("no tool {name}"));
        let Value::Object(arguments) = arguments else {
            unreachable!("arguments are an object")
        };
        let output = tool.call(arguments).await;
        if output.text.contains('[') {
            output
                .text
                .clone_into(&mut self.last_screen.lock().unwrap());
        }
        output
    }

    async fn tap(&self, name: &str) -> ToolOutput {
        let output = self.call("tap", json!({"ref": self.ref_of(name)})).await;
        assert!(!output.is_error, "{}", output.text);
        output
    }

    /// The ref of the line of the last screen that has `name` as its label or identifier.
    fn ref_of(&self, name: &str) -> String {
        let screen = self.last_screen.lock().unwrap();
        let line = screen
            .lines()
            .find(|line| {
                line.contains(&format!("\"{name}\"")) || line.contains(&format!("id={name}"))
            })
            .unwrap_or_else(|| panic!("no {name} on the last screen"));
        line.split(' ')
            .find(|word| word.starts_with('e'))
            .unwrap_or_else(|| panic!("no ref on {line:?}"))
            .to_owned()
    }
}
