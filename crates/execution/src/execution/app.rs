//! Setting up the device and the app as a flow needs.

use std::collections::HashMap;
use std::time::Duration;

use crampet_device::{DeviceSettings, ElementRef, Traits};
use crampet_flows::{AppLaunch, Preconditions, SystemPrompts};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword};

use super::FlowExecution;
use crate::variables::Variables;

impl FlowExecution<'_> {
    /// Sets up the device as a flow needs: system prompts prevented or shown (D28), a fresh
    /// install with `clearState`, permissions, then the launch (D25 for called flows). A flow
    /// that doesn't say prevents the prompts at the top level and keeps its caller's choice when
    /// called.
    pub(super) async fn prepare(
        &mut self,
        preconditions: &Preconditions,
        variables: &Variables,
        is_top_level: bool,
    ) -> Result<(), CrampetError> {
        let (lifecycle, device) = (&self.runner.lifecycle, &self.runner.device);
        let prompts = preconditions
            .system_prompts
            .or(is_top_level.then_some(SystemPrompts::Prevent));
        if let Some(prompts) = prompts {
            let settings = DeviceSettings {
                appearance: None,
                status_bar: None,
                prevents_system_prompts: Some(prompts == SystemPrompts::Prevent),
            };
            lifecycle.prepare(device, &settings).await?;
        }
        // The top level's come before anything has launched the app.
        let is_clear = is_top_level && self.runner.app.is_newly_installed;
        if preconditions.clears_state() && !is_clear {
            self.reinstall().await?;
        }
        let mut permissions: Vec<_> = preconditions.permissions.iter().collect();
        permissions.sort_by_key(|(permission, _)| permission.as_str());
        for (permission, state) in permissions {
            lifecycle
                .set_permission(*permission, *state, self.app_id(), device)
                .await?;
        }
        if let Some(launch) = &preconditions.launch_app {
            self.launch(launch, variables).await?;
        }
        Ok(())
    }

    /// Launches the app (relaunching it if it's running) and waits for it to be in the
    /// foreground.
    pub(super) async fn launch(
        &mut self,
        launch: &AppLaunch,
        variables: &Variables,
    ) -> Result<(), CrampetError> {
        let mut arguments = Vec::new();
        for argument in &launch.arguments {
            arguments.push(self.resolve(argument, variables).await?);
        }
        let mut environment = HashMap::new();
        for (name, value) in &launch.environment {
            environment.insert(name.clone(), self.resolve(value, variables).await?);
        }
        self.runner
            .lifecycle
            .launch(self.app_id(), &self.runner.device, &arguments, &environment)
            .await?;
        self.session
            .wait_until_foreground(self.runner.configuration.default_timeout)
            .await
    }

    pub(super) async fn reinstall(&self) -> Result<(), CrampetError> {
        self.runner
            .lifecycle
            .reinstall(self.app_id(), &self.runner.app.build, &self.runner.device)
            .await
    }

    /// The field that has keyboard focus, for `inputText` without a selector.
    pub(super) async fn focused_field(
        &self,
        timeout: Duration,
    ) -> Result<ElementRef, CrampetError> {
        let snapshot = self.settled_screen(timeout).await?;
        snapshot
            .root
            .first(&|node| node.traits.contains(Traits::FOCUSED))
            .map(|field| field.r#ref.clone())
            .ok_or_else(|| {
                CrampetError::new(Code::NotFocused, "No field has keyboard focus")
                    .with_hint("Give inputText a selector, or tap the field in an earlier step")
            })
    }
}
