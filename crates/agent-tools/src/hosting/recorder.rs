use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use crampet_device::trace::{Action, AlertResponse, Entry, Kind, Outcome, Target};
use crampet_device::{ElementRef, InteractionTrace, Snapshot};
use crampet_primitives::SecretRedaction;

use super::scope::SecretScope;

/// One tool session's `InteractionTrace`, in memory: `DeviceTools` records the agent's calls into
/// it, the host the human's replies. Every string is redacted through `scope` as it is recorded,
/// screens included (boundary 7). Persisting and logging it is the host's, from `trace`.
#[derive(Debug)]
pub struct TraceRecorder {
    pub scope: SecretScope,
    /// The entries, then the screen the latest action left: one lock, so `screen_left` never
    /// names another entry.
    state: Mutex<(InteractionTrace, Option<ScreenLeft>)>,
}

/// The screen the latest action left, unredacted: only ever compared and checked, never kept.
#[derive(Debug, Clone)]
pub struct ScreenLeft {
    /// The action's index in `trace().entries()`.
    pub entry: usize,
    pub screen: Snapshot,
}

impl TraceRecorder {
    pub fn new(scope: SecretScope) -> Self {
        Self {
            scope,
            state: Mutex::new((InteractionTrace::default(), None)),
        }
    }

    /// A copy of what was recorded so far.
    pub fn trace(&self) -> InteractionTrace {
        self.lock().0.clone()
    }

    /// What the latest action left, when it took a snapshot of it.
    pub fn screen_left(&self) -> Option<ScreenLeft> {
        self.lock().1.clone()
    }

    /// Forgets what was recorded: a rejected recording starts over from a clean launch, and the
    /// draft is written from the new one only.
    pub fn restart(&self) {
        *self.lock() = (InteractionTrace::default(), None);
    }

    /// The human's feedback or answer, as the agent gets it.
    pub fn record_user(&self, text: &str) {
        self.record(Entry::User {
            at: SystemTime::now(),
            text: self.scope.redaction().redacting(text),
        });
    }

    /// A device tool call, its target `ref` resolved on `screen`, the one the call started from;
    /// `leaving` is the screen it ended on. Not recorded when the call needs an element and
    /// `ref` isn't on `screen`: the trace has nothing to name.
    pub(crate) fn record_action(
        &self,
        at: SystemTime,
        kind: Kind,
        target: Option<(ElementRef, Snapshot)>,
        outcome: Outcome,
        leaving: Option<Snapshot>,
    ) {
        let redaction = self.scope.redaction();
        let resolved = target.and_then(|(r#ref, screen)| {
            Target::of(&r#ref, screen.redacting_secrets(self.scope.resolved()))
        });
        let outcome = match outcome {
            Outcome::Failed { message } => Outcome::Failed {
                message: redaction.redacting(&message),
            },
            outcome => outcome,
        };
        let Ok(action) = Action::new(at, redacting(kind, &redaction), resolved, outcome) else {
            return;
        };
        let mut state = self.lock();
        state.0.append(Entry::Action(action));
        let entry = state.0.entries().len() - 1;
        state.1 = leaving.map(|screen| ScreenLeft { entry, screen });
    }

    /// Redacts nothing itself: the entries `DeviceTools` builds are redacted already. Public only
    /// for Engine's `TraceLog` tests, which Swift's `@testable` import reached it from.
    #[doc(hidden)]
    pub fn record(&self, entry: Entry) {
        self.lock().0.append(entry);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (InteractionTrace, Option<ScreenLeft>)> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `kind` with the text the agent sent redacted: it never saw a secret's value, but its text can
/// still hold one (a variable with the same value), and the trace leaves the process.
fn redacting(kind: Kind, redaction: &SecretRedaction) -> Kind {
    match kind {
        Kind::Fill { text } => Kind::Fill {
            text: redaction.redacting(&text),
        },
        Kind::HandleAlert {
            response: AlertResponse::Tap { button },
        } => Kind::HandleAlert {
            response: AlertResponse::Tap {
                button: redaction.redacting(&button),
            },
        },
        Kind::WaitFor {
            state,
            text,
            waited,
        } => Kind::WaitFor {
            state,
            text: text.map(|text| redaction.redacting(&text)),
            waited,
        },
        kind @ (Kind::Tap
        | Kind::LongPress
        | Kind::FillSecret { .. }
        | Kind::Scroll { .. }
        | Kind::Swipe { .. }
        | Kind::Back
        | Kind::HideKeyboard
        | Kind::HandleAlert { .. }
        | Kind::Relaunch { .. }) => kind,
    }
}
