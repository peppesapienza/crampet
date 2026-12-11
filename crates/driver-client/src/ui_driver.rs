use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_device::{
    ActionOutcome, AlertAction, AppState, DeviceAlert, DeviceButton, DeviceFrame, ElementAction,
    ElementQuery, ElementTarget, Method, Snapshot, UIDriver, UIDriverHealth,
};
use crampet_driver_api as api;
use crampet_driver_api::commands::{
    ActCommand, ActivateCommand, AlertCommand, AppStateCommand, HealthCommand, HideKeyboardCommand,
    PressButtonCommand, ScreenFrameCommand, SnapshotCommand, SwipeCommand, VERSION,
};
use crampet_driver_api::{
    ActAction, ActMethod, ActPayload, ActResult, ActTarget, AlertPayload, AppPayload, AppStatus,
    ButtonPayload, ElementType, EmptyPayload, FramePayload, HealthInfo, ScreenFrame,
    SnapshotPayload, SwipePayload,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Point, Size};

use crate::DriverClient;
use crate::normalization::SnapshotRules;

/// The `UIDriver` port over a `/v1` driver: translates the Device context's queries and actions
/// into the driver's wire types and sends them through `DriverClient`, which turns driver errors
/// into `CrampetError`s with the same code (`TARGET_NOT_FOUND`, `ALERT_NOT_FOUND`, …). The
/// platform's `SnapshotRules` normalise its snapshots.
#[derive(Debug, Clone)]
pub struct HttpUIDriver {
    pub client: DriverClient,
    rules: Arc<dyn SnapshotRules>,
}

/// Room above a command's own timeout for the driver's waits (`XCTest`'s idle wait, scrolling,
/// the coordinate fallback, a prompt settling) before the HTTP request gives up.
const TRANSPORT_MARGIN: Duration = Duration::from_secs(30);

/// A capture takes ~100 ms; one that takes this long is lost, and the next request replaces it.
const FRAME_TIMEOUT: Duration = Duration::from_secs(5);

impl HttpUIDriver {
    pub fn new(client: DriverClient, rules: impl SnapshotRules + 'static) -> Self {
        Self {
            client,
            rules: Arc::new(rules),
        }
    }

    async fn send_alert(
        &self,
        action: api::AlertAction,
        app_id: &str,
        timeout: Duration,
    ) -> Result<Option<DeviceAlert>, CrampetError> {
        let payload = AlertPayload {
            action,
            app_id: Some(app_id.to_owned()),
            timeout_ms: milliseconds(timeout),
        };
        let result = self
            .client
            .send(AlertCommand, payload, Some(timeout + TRANSPORT_MARGIN))
            .await?;
        Ok(result.alert.map(|alert| DeviceAlert {
            title: alert.title,
            message: alert.message,
            buttons: alert.buttons,
        }))
    }
}

#[async_trait]
impl UIDriver for HttpUIDriver {
    async fn health(&self) -> Result<UIDriverHealth, CrampetError> {
        let health = self
            .client
            .send(HealthCommand, EmptyPayload {}, None)
            .await?;
        if health.protocol_version != VERSION {
            return Err(CrampetError::new(
                Code::DriverProtocolMismatch,
                format!(
                    "The driver speaks protocol v{}; this host needs v{VERSION}",
                    health.protocol_version
                ),
            )
            .with_hint("Rebuild the driver"));
        }
        Ok(health.into_device())
    }

    async fn app_state(&self, app_id: &str) -> Result<AppState, CrampetError> {
        let status = self
            .client
            .send(AppStateCommand, AppPayload::new(app_id), None)
            .await?;
        Ok(status.into_device())
    }

    async fn activate(&self, app_id: &str) -> Result<AppState, CrampetError> {
        let status = self
            .client
            .send(ActivateCommand, AppPayload::new(app_id), None)
            .await?;
        Ok(status.into_device())
    }

    async fn snapshot(
        &self,
        app_id: &str,
        generation: u64,
        including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        let payload = SnapshotPayload {
            include_system_surfaces: including_system_surfaces,
            ..SnapshotPayload::new(app_id)
        };
        let raw = self.client.send(SnapshotCommand, payload, None).await?;
        Ok(self
            .rules
            .snapshot(&raw, generation, app_id, SystemTime::now()))
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        app_id: &str,
        timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        let payload = ActPayload {
            timeout_ms: milliseconds(timeout),
            ..ActPayload::new(app_id, wire_target(target)?, wire_action(action))
        };
        let result = self
            .client
            .send(ActCommand, payload, Some(timeout + TRANSPORT_MARGIN))
            .await?;
        Ok(result.into_device())
    }

    async fn swipe(
        &self,
        start: Point,
        end: Point,
        duration: Duration,
    ) -> Result<(), CrampetError> {
        let payload = SwipePayload {
            from: start,
            to: end,
            duration_ms: milliseconds(duration),
        };
        self.client
            .send(SwipeCommand, payload, Some(duration + TRANSPORT_MARGIN))
            .await?;
        Ok(())
    }

    async fn alert(
        &self,
        app_id: &str,
        timeout: Duration,
    ) -> Result<Option<DeviceAlert>, CrampetError> {
        self.send_alert(api::AlertAction::Get {}, app_id, timeout)
            .await
    }

    async fn handle_alert(
        &self,
        action: &AlertAction,
        app_id: &str,
        timeout: Duration,
    ) -> Result<DeviceAlert, CrampetError> {
        let action = match action {
            AlertAction::Accept => api::AlertAction::Accept {},
            AlertAction::Dismiss => api::AlertAction::Dismiss {},
            AlertAction::TapButton(label) => api::AlertAction::TapButton {
                label: label.clone(),
            },
        };
        // The driver answers ALERT_NOT_FOUND rather than act on no alert.
        self.send_alert(action, app_id, timeout)
            .await?
            .ok_or_else(|| {
                CrampetError::new(
                    Code::DriverProtocolMismatch,
                    "The driver answered an alert, but returned none",
                )
            })
    }

    async fn press_button(&self, button: DeviceButton) -> Result<(), CrampetError> {
        let button = match button {
            DeviceButton::Home => api::Button::Home,
            DeviceButton::Back => api::Button::Back,
        };
        self.client
            .send(PressButtonCommand, ButtonPayload { button }, None)
            .await?;
        Ok(())
    }

    async fn hide_keyboard(&self, app_id: &str) -> Result<(), CrampetError> {
        self.client
            .send(HideKeyboardCommand, AppPayload::new(app_id), None)
            .await?;
        Ok(())
    }

    async fn screen_frame(&self, scale: f64) -> Result<DeviceFrame, CrampetError> {
        let payload = FramePayload {
            scale,
            ..FramePayload::default()
        };
        let frame = self
            .client
            .send_raw(ScreenFrameCommand, payload, Some(FRAME_TIMEOUT))
            .await?;
        Ok(frame.into_device())
    }
}

/// Whole milliseconds, truncated as Swift's `Duration.milliseconds` does.
fn milliseconds(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

fn wire_target(target: &ElementTarget) -> Result<ActTarget, CrampetError> {
    Ok(match target {
        ElementTarget::Element {
            query,
            expected_frame,
        } => ActTarget::Element {
            query: wire_query(query)?,
            expected_frame: *expected_frame,
        },
        ElementTarget::Point(point) => ActTarget::Point {
            x: point.x,
            y: point.y,
        },
    })
}

/// The wire query for a Device query: the same keys, with `native_type` as the element type.
fn wire_query(query: &ElementQuery) -> Result<api::ElementQuery, CrampetError> {
    api::ElementQuery::from_fields(
        query.native_type_value().map(ElementType::new),
        query.identifier_value().map(str::to_owned),
        query.label_value().map(str::to_owned),
        query.text_value().map(str::to_owned),
        query
            .index_value()
            .map(|index| i64::try_from(index).unwrap_or(i64::MAX)),
    )
    .ok_or_else(|| {
        CrampetError::new(
            Code::InvalidArguments,
            format!("{query} has no identity key"),
        )
    })
}

fn wire_action(action: &ElementAction) -> ActAction {
    match action {
        ElementAction::Tap => ActAction::Tap {},
        ElementAction::DoubleTap => ActAction::DoubleTap {},
        ElementAction::LongPress(duration) => ActAction::LongPress {
            duration_ms: milliseconds(*duration),
        },
        ElementAction::TypeText { text, replace } => ActAction::TypeText {
            text: text.clone(),
            replace: *replace,
        },
        ElementAction::Clear => ActAction::Clear {},
        ElementAction::ScrollIntoView => ActAction::ScrollIntoView {},
    }
}

/// A wire answer as the Device value it stands for.
trait IntoDevice {
    type Device;
    fn into_device(self) -> Self::Device;
}

impl IntoDevice for ActResult {
    type Device = ActionOutcome;

    fn into_device(self) -> ActionOutcome {
        ActionOutcome {
            method: match self.method {
                ActMethod::Element => Method::Element,
                ActMethod::CoordinateAtResolvedFrame => Method::CoordinateAtResolvedFrame,
                ActMethod::Point => Method::Point,
            },
            resolved_frame: self.resolved_frame,
            matches: usize::try_from(self.matches).unwrap_or(0),
        }
    }
}

impl IntoDevice for HealthInfo {
    type Device = UIDriverHealth;

    fn into_device(self) -> UIDriverHealth {
        UIDriverHealth {
            driver_version: self.driver_version,
            os_version: self.os_version,
            device_name: self.device_name,
            uptime: Duration::from_millis(u64::try_from(self.uptime_ms).unwrap_or(0)),
        }
    }
}

impl IntoDevice for AppStatus {
    type Device = AppState;

    fn into_device(self) -> AppState {
        match self.state {
            api::AppState::NotRunning => AppState::NotRunning,
            api::AppState::Background => AppState::Background,
            api::AppState::Foreground => AppState::Foreground,
            api::AppState::Unknown => AppState::Unknown,
        }
    }
}

impl IntoDevice for ScreenFrame {
    type Device = DeviceFrame;

    #[expect(
        clippy::cast_precision_loss,
        reason = "a screen's pixels are far below 2^52"
    )]
    fn into_device(self) -> DeviceFrame {
        DeviceFrame {
            jpeg: self.jpeg,
            size: Size::new(self.width as f64, self.height as f64),
            captured_at: self.captured_at,
        }
    }
}
