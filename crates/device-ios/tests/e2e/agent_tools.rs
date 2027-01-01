//! `DeviceTools` on the fixture app as an agent uses them: through the real driver, by ref.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crampet_agent_tools::{
    AgentTool, DeviceTools, DeviceToolsOptions, LifecycleRelauncher, ToolOutput,
};
use crampet_device::DeviceSession;
use crampet_device_ios::SimctlLifecycle;
use crampet_primitives::CrampetError;
use crampet_processes::ProcessRunner;
use serde_json::{Value, json};

use crate::support::{APP_ID, Fixture, SIGNED_IN};

/// Location's prompt, a pushed screen, the gestures and a relaunch, as an agent asks for them.
pub async fn drive_the_fixture(fixture: Fixture) -> Result<(), CrampetError> {
    // Given an agent looking at Home
    let relauncher = LifecycleRelauncher::new(
        Arc::new(SimctlLifecycle::new(ProcessRunner::default())),
        fixture.device,
        APP_ID,
        fixture.app,
        SIGNED_IN.iter().map(|&word| word.to_owned()).collect(),
        HashMap::new(),
    );
    let tools = DeviceTools::with_options(
        Arc::new(DeviceSession::new(APP_ID, fixture.driver)),
        DeviceToolsOptions {
            relauncher: Some(Arc::new(relauncher)),
            ..Default::default()
        },
    );
    let agent = Agent::new(tools.tools()?);
    agent.expect("observe", json!({}), "home.greeting").await;

    // When / Then it can see the screen
    let shot = agent.call("screenshot", json!({})).await;
    let picture = shot.image.expect("a screenshot");
    assert!(picture.mime_type == "image/jpeg" && picture.data.starts_with(&[0xFF, 0xD8]));

    // When / Then it answers a permission prompt over the app, and waits for what that changes
    agent.tap("Settings").await;
    agent.tap("settings.location").await;
    let dismissed = "Answered the alert (dismiss).";
    agent
        .expect("handle_alert", json!({"action": "dismiss"}), dismissed)
        .await;
    let denied = json!({"text": "Location: denied", "timeout_ms": 5000});
    agent
        .expect("wait_for", denied, r#""Location: denied" is visible."#)
        .await;

    // When / Then it opens a screen and leaves it
    agent.tap("About (UIKit)").await;
    agent
        .expect("back", json!({}), "Went back. The screen changed:")
        .await;
    let root = agent.call("back", json!({})).await;
    assert!(root.is_error, "the root screen has no back button");

    // When / Then its gestures reach the list
    agent
        .expect("scroll", json!({"direction": "down"}), "Scrolled down.")
        .await;
    agent
        .expect("swipe", json!({"direction": "down"}), "Swiped down.")
        .await;
    let press = json!({"ref": agent.ref_of("Help (Web)"), "duration_ms": 600});
    agent.expect("long_press", press, "Long-pressed").await;

    // When / Then it starts over, keeping the app's data or not
    for (clear_state, says) in [
        (false, "Relaunched."),
        (true, "Relaunched with a clean state."),
    ] {
        let relaunch = json!({"clear_state": clear_state});
        let home = agent.expect("relaunch", relaunch, says).await;
        assert!(home.contains("home.greeting"), "{home}");
    }
    Ok(())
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

    /// Calls a tool that has to work and say `text`; returns all it says.
    async fn expect(&self, tool: &str, arguments: Value, text: &str) -> String {
        let output = self.call(tool, arguments).await;
        assert!(
            !output.is_error && output.text.contains(text),
            "{tool}: {}",
            output.text
        );
        output.text
    }

    async fn tap(&self, name: &str) {
        let target = json!({"ref": self.ref_of(name)});
        self.expect("tap", target, "Tapped").await;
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
