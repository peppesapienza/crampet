use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crampet_device::{AlertAction, ElementNode};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_primitives::text::quoted;
use tracing::debug;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The project's `dangerousLabels` (`crampet.yaml`): the tool layer refuses to tap, long-press or
/// answer an alert with them until the user confirms (docs/06-agents.md §2). A label matches an
/// element's label or text, or those of anything inside it, or an alert's button, as a whole,
/// ignoring case, accents and how spaces are written, since `crampet.yaml` writes them as the app
/// shows them. Clones share the confirmations and refusals.
#[derive(Debug, Clone, Default)]
pub struct DangerousLabels {
    inner: Arc<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    /// By folded form, as `crampet.yaml` writes them: a refusal quotes these, never the app's
    /// text, which stays inside the untrusted screen.
    labels: HashMap<String, String>,
    /// Folded labels the user allowed, each for one action.
    confirmed: Mutex<HashSet<String>>,
    /// Labels refused since the host last took them, as `crampet.yaml` writes them.
    refused: Mutex<BTreeSet<String>>,
    /// Nobody can confirm, so a refusal is final.
    is_final: AtomicBool,
}

impl DangerousLabels {
    pub fn new<S: AsRef<str>>(labels: impl IntoIterator<Item = S>) -> Self {
        let mut folded = HashMap::new();
        for label in labels {
            let label = label.as_ref();
            folded
                .entry(fold(label))
                .or_insert_with(|| label.trim().to_owned());
        }
        Self {
            inner: Arc::new(Inner {
                labels: folded,
                ..Inner::default()
            }),
        }
    }

    /// Lets the next action on `label` through, once: what the host calls when the user says yes
    /// to the agent's `ask_user`.
    pub fn confirm(&self, label: &str) {
        lock(&self.inner.confirmed).insert(fold(label));
    }

    /// The labels refused since the last call, sorted, and forgets them: what the host asks the
    /// user to confirm when the agent's turn ends on a question about them.
    pub fn take_refused(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.inner.refused))
            .into_iter()
            .collect()
    }

    /// For a session nobody answers: a refusal stops saying to ask.
    pub(crate) fn forbid_confirmation(&self) {
        self.inner.is_final.store(true, Ordering::Relaxed);
    }

    /// One action's check (`tap e3`). End it with `Attempt::end`, so a confirmation it used is
    /// spent only if the action goes through: one that fails (a stale ref, a moved element) gives
    /// it back.
    pub(crate) fn attempt(&self, action: String) -> Attempt {
        Attempt {
            dangerous: self.clone(),
            action,
            held: Mutex::default(),
        }
    }
}

/// One action's check: refuses it when it would press a dangerous label the user hasn't
/// confirmed, and holds the confirmations it used until the action ends.
#[derive(Debug)]
pub(crate) struct Attempt {
    dangerous: DangerousLabels,
    action: String,
    held: Mutex<HashSet<String>>,
}

impl Attempt {
    /// Also checks what's inside it: a cell is tapped by what its texts say.
    pub(crate) fn check_node(&self, node: &ElementNode) -> Result<(), CrampetError> {
        let names: Vec<&str> = node
            .pre_order()
            .into_iter()
            .flat_map(|node| [node.label.as_deref(), node.text.as_deref()])
            .flatten()
            .collect();
        self.check(&names)
    }

    /// Checks `answer` now when its label says what it presses; `true` when the prompt's buttons
    /// must be checked too (`check_buttons`), so the session looks for one only when it must.
    /// `dismiss` presses the declining button, which is the way out.
    pub(crate) fn check_answer(&self, answer: &AlertAction) -> Result<bool, CrampetError> {
        match answer {
            AlertAction::Dismiss => Ok(false),
            AlertAction::TapButton(label) => self.check(&[label.as_str()]).map(|()| false),
            // Which button agrees is the driver's call, so any dangerous one refuses it.
            AlertAction::Accept => Ok(!self.dangerous.inner.labels.is_empty()),
        }
    }

    pub(crate) fn check_buttons(&self, buttons: &[String]) -> Result<(), CrampetError> {
        let names: Vec<&str> = buttons.iter().map(String::as_str).collect();
        self.check(&names)
    }

    /// `result`, after giving back the confirmations held when it failed.
    pub(crate) fn end<T>(&self, result: Result<T, CrampetError>) -> Result<T, CrampetError> {
        if result.is_err() {
            let held = std::mem::take(&mut *lock(&self.held));
            lock(&self.dangerous.inner.confirmed).extend(held);
        }
        result
    }

    fn check(&self, names: &[&str]) -> Result<(), CrampetError> {
        let inner = &self.dangerous.inner;
        if inner.labels.is_empty() {
            return Ok(());
        }
        let matches: HashSet<String> = names
            .iter()
            .map(|name| fold(name))
            .filter(|folded| inner.labels.contains_key(folded))
            .collect();
        if matches.is_empty() {
            return Ok(());
        }
        // All or nothing, so a refusal spends none of the ones that were confirmed.
        let unconfirmed: Vec<String> = {
            let mut confirmed = lock(&inner.confirmed);
            let missing: Vec<String> = matches.difference(&confirmed).cloned().collect();
            if missing.is_empty() {
                for label in &matches {
                    confirmed.remove(label);
                }
            }
            missing
        };
        let labels: Vec<String> = unconfirmed
            .iter()
            .filter_map(|folded| inner.labels.get(folded).cloned())
            .collect();
        let Some(missing) = labels.iter().min().cloned() else {
            lock(&self.held).extend(matches);
            return Ok(());
        };
        debug!(
            code = %Code::ConfirmationRequired, action = self.action, label = %missing,
            "guard refused action"
        );
        lock(&inner.refused).extend(labels);
        if inner.is_final.load(Ordering::Relaxed) {
            return Err(CrampetError::new(
                Code::ConfirmationRequired,
                format!(
                    "{} is a dangerous action in this project, so you may not {}: nobody can \
                     confirm it during a repair",
                    quoted(&missing),
                    self.action
                ),
            )
            .with_hint("Reach the intent without it, or call `report_unreachable`"));
        }
        Err(CrampetError::new(
            Code::ConfirmationRequired,
            format!(
                "{} is a dangerous action in this project, so you may not {} without the \
                 user's confirmation",
                quoted(&missing),
                self.action
            ),
        )
        .with_hint(
            "Call `ask_user` asking whether to go ahead, then end your turn; if the user \
             agrees, do it again",
        ))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whitespace runs (a no-break space included) as one space, without case, accents or width:
/// Foundation's `folding(options: [.caseInsensitive, .diacriticInsensitive,
/// .widthInsensitive])`. Compatibility decomposition covers width (a full-width letter is its
/// ASCII one) and splits accents off to drop.
fn fold(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .nfkd()
        .filter(|&character| !is_combining_mark(character))
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_case_accents_spaces_and_width() {
        for (text, expected) in [
            (
                "  R\u{E9}initialiser\u{A0}le  COMPTE ",
                "reinitialiser le compte",
            ),
            ("\u{FF24}elete", "delete"),
        ] {
            // When / Then the label is folded
            assert_eq!(fold(text), expected);
        }
    }

    #[test]
    fn quotes_as_swift_does() {
        // When / Then quotes and newlines are escaped onto one line
        assert_eq!(quoted("a \"b\"\n"), r#""a \"b\"\n""#);
    }
}
