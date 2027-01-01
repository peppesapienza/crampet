use std::fmt;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_projects::config::Budget;

/// Which of a budget's limits was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Limit {
    Turns,
    Dollars,
    Time,
}

/// What one tool session may spend (`agents.<role>.budget`, D38), enforced in the tool layer
/// (docs/06-agents.md §3): once a limit is reached, every tool but those that end the turn
/// refuses with `BUDGET_EXCEEDED`, so the agent wraps up. Time runs from the session's start;
/// turns and dollars are the agent's, which only its stream knows, so the host reports them with
/// `add`.
#[derive(Debug)]
pub struct ToolBudget {
    pub budget: Budget,
    start: Instant,
    spent: Mutex<(i64, f64)>,
}

impl ToolBudget {
    pub fn new(budget: Budget) -> Self {
        Self::starting(budget, Instant::now())
    }

    /// `start`: when the session began, when that was before its tools were served.
    pub fn starting(budget: Budget, start: Instant) -> Self {
        Self {
            budget,
            start,
            spent: Mutex::new((0, 0.0)),
        }
    }

    /// Adds what one `claude` invocation spent, from its result (`num_turns`, `total_cost_usd`):
    /// each turn of a resumed conversation (`claude --resume`) reports only its own.
    pub fn add(&self, turns: i64, usd: f64) {
        let mut spent = self.spent.lock().unwrap_or_else(PoisonError::into_inner);
        *spent = (spent.0 + turns, spent.1 + usd);
    }

    /// The first limit reached, if any: the host stops the agent once it's had a grace period to
    /// call `finish`.
    pub fn exceeded(&self) -> Option<Limit> {
        let (turns, usd) = *self.spent.lock().unwrap_or_else(PoisonError::into_inner);
        if turns >= self.budget.max_turns {
            Some(Limit::Turns)
        } else if usd >= self.budget.max_usd {
            Some(Limit::Dollars)
        } else if self.start.elapsed() >= self.budget.max_time {
            Some(Limit::Time)
        } else {
            None
        }
    }

    /// What a tool that doesn't end the turn gets instead of running, or `None` while it may run.
    /// `ends`: the session's tools that do, which the agent is told to call.
    pub(crate) fn refusal<'a>(&self, ends: impl Iterator<Item = &'a str>) -> Option<CrampetError> {
        let limit = self.exceeded()?;
        let ends: Vec<&str> = ends.collect();
        // `finish` takes the summary the hint asks for, and authoring's text is a contract.
        let hint = if ends.contains(&"finish") {
            "Call `finish` saying what you did and what's left, then end your turn".to_owned()
        } else {
            format!("Call `{}`, then end your turn", ends.join("` or `"))
        };
        Some(
            CrampetError::new(
                Code::BudgetExceeded,
                format!("This session's budget of {} is spent", self.describe(limit)),
            )
            .with_hint(hint),
        )
    }

    fn describe(&self, limit: Limit) -> String {
        match limit {
            Limit::Turns => format!("{} turns", self.budget.max_turns),
            Limit::Dollars => format!("${:.2}", self.budget.max_usd),
            Limit::Time => WideUnits(self.budget.max_time).to_string(),
        }
    }
}

/// A duration as `Duration.formatted(.units(allowed: [.hours, .minutes, .seconds], width:
/// .wide))` prints it in English: "1 hour, 20 minutes", "1 minute", whole units, zeros left out.
struct WideUnits(Duration);

impl fmt::Display for WideUnits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a budget's time is positive and far below `u64::MAX` seconds"
        )]
        let total = (self.0.as_secs_f64().round()) as u64;
        let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
        let parts: Vec<String> = [(hours, "hour"), (minutes, "minute"), (seconds, "second")]
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, unit)| format!("{count} {unit}{}", if count == 1 { "" } else { "s" }))
            .collect();
        if parts.is_empty() {
            return f.write_str("0 seconds");
        }
        f.write_str(&parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_durations_in_wide_units() {
        // Given a printer of seconds
        let printed = |seconds| WideUnits(Duration::from_secs(seconds)).to_string();

        // When / Then units are spelled out, plural when more than one
        assert_eq!(printed(60), "1 minute");
        assert_eq!(printed(1200), "20 minutes");
        assert_eq!(printed(3661), "1 hour, 1 minute, 1 second");
        assert_eq!(printed(7200), "2 hours");
    }
}
