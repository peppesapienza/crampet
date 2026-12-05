use crampet_primitives::SecretRedaction;
use serde::{Deserialize, Serialize};

/// An alert-style prompt over the app: a system prompt (a permission request, "Save Password?")
/// or an alert of the app itself. Its texts come from the app or the system, so they're
/// untrusted, like any screen text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceAlert {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Button labels, in the order the prompt shows them.
    pub buttons: Vec<String>,
}

/// How to answer a prompt. Encoded as Swift's `Codable` encodes the enum: `{"accept":{}}`,
/// `{"tapButton":{"_0":"Allow"}}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "AlertActionWire", into = "AlertActionWire")]
pub enum AlertAction {
    /// The button that agrees ("Allow", "OK", "Continue"…), else the last one.
    Accept,
    /// The button that declines ("Don't Allow", "Cancel", "Not Now"…), else the first one.
    Dismiss,
    /// The button with exactly this label.
    TapButton(String),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum AlertActionWire {
    Accept {},
    Dismiss {},
    TapButton {
        #[serde(rename = "_0")]
        label: String,
    },
}

impl From<AlertActionWire> for AlertAction {
    fn from(wire: AlertActionWire) -> Self {
        match wire {
            AlertActionWire::Accept {} => Self::Accept,
            AlertActionWire::Dismiss {} => Self::Dismiss,
            AlertActionWire::TapButton { label } => Self::TapButton(label),
        }
    }
}

impl From<AlertAction> for AlertActionWire {
    fn from(action: AlertAction) -> Self {
        match action {
            AlertAction::Accept => Self::Accept {},
            AlertAction::Dismiss => Self::Dismiss {},
            AlertAction::TapButton(label) => Self::TapButton { label },
        }
    }
}

impl DeviceAlert {
    /// With secrets' values shown as `${secrets.NAME}` in its texts, which are screen text.
    #[must_use]
    pub fn redacting(&self, redaction: &SecretRedaction) -> DeviceAlert {
        DeviceAlert {
            title: self.title.as_deref().map(|t| redaction.redacting(t)),
            message: self.message.as_deref().map(|m| redaction.redacting(m)),
            buttons: self
                .buttons
                .iter()
                .map(|b| redaction.redacting(b))
                .collect(),
        }
    }
}

/// An OS prompt that isn't part of any journey, and the button that answers it (D15): iOS's
/// "Save Password?" sheet, say. Adapters know their platform's prompts; a project adds its own in
/// `crampet.yaml`. The runner answers one only while a step waits, and records it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Interruption {
    /// The prompt's title, exactly, in the device's language.
    pub title: String,
    /// When set, the prompt's buttons must be exactly these, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buttons: Option<Vec<String>>,
    pub press: String,
}

impl Interruption {
    /// Whether `alert` is this prompt, with the button to press.
    pub fn matches(&self, alert: &DeviceAlert) -> bool {
        alert.title.as_deref() == Some(self.title.as_str())
            && self
                .buttons
                .as_ref()
                .is_none_or(|buttons| *buttons == alert.buttons)
            && alert.buttons.contains(&self.press)
    }
}
