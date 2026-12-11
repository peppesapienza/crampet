//! What the soak's numbers may move by (contracts/baseline/README.md, "Run path"): compare.sh's
//! awk, with its arithmetic.

/// A median slower than the baseline's by more than this percentage, and by more than
/// [`SLACK_MS`], is a difference.
pub const PERCENT: f64 = 20.0;
pub const SLACK_MS: f64 = 1000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Seconds,
    Milliseconds,
}

impl Unit {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Seconds => "s",
            Self::Milliseconds => "ms",
        }
    }

    fn slack(self) -> f64 {
        match self {
            Self::Seconds => SLACK_MS / 1000.0,
            Self::Milliseconds => SLACK_MS,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Median {
    Within,
    /// Reported, not failed.
    Faster,
    Slower,
}

impl Median {
    /// `now` against `baseline`, both as the files print them (awk reads a non-number as 0).
    pub fn compare(now: &str, baseline: &str, unit: Unit) -> Self {
        let number = |text: &str| text.trim().parse::<f64>().unwrap_or(0.0);
        let (now, baseline) = (number(now), number(baseline));
        let over = now - baseline;
        let limit = (baseline * PERCENT / 100.0).max(unit.slack());
        if over > limit {
            Self::Slower
        } else if -over > limit {
            Self::Faster
        } else {
            Self::Within
        }
    }
}

/// How many of `runs` soak runs may fail: the baseline's rate over as many runs, plus one, since
/// a loaded Mac breaks a run now and then (a `simctl launch` timeout).
pub fn allowed_failures(runs: u64, baseline_passed: u64, baseline_runs: u64) -> u64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a soak has tens of runs, far inside f64"
    )]
    let allowed =
        (baseline_runs as f64 - baseline_passed as f64) * runs as f64 / baseline_runs as f64 + 1.0;
    // awk's `%d` truncates.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "awk's `%d` truncates too"
    )]
    let allowed = allowed.max(0.0) as u64;
    allowed
}

/// The min, median (the lower middle) and max of `values`, each as it was written.
pub fn stats(values: &[String]) -> Option<(String, String, String)> {
    let mut sorted: Vec<&String> = values.iter().collect();
    // `sort -n`: by value; a non-number is 0.
    sorted.sort_by(|a, b| {
        let number = |text: &str| text.trim().parse::<f64>().unwrap_or(0.0);
        number(a).total_cmp(&number(b))
    });
    let first = sorted.first()?;
    Some((
        (*first).clone(),
        sorted[sorted.len().div_ceil(2) - 1].clone(),
        sorted[sorted.len() - 1].clone(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_median_moves_within_twenty_percent_and_the_slack() {
        // 114 s: 20% is 22.8 s.
        assert_eq!(Median::compare("136", "114", Unit::Seconds), Median::Within);
        assert_eq!(Median::compare("137", "114", Unit::Seconds), Median::Slower);
        assert_eq!(Median::compare("91", "114", Unit::Seconds), Median::Faster);
        // 2 s: the slack (1 s) is larger than 20%.
        assert_eq!(Median::compare("3", "2", Unit::Seconds), Median::Within);
        assert_eq!(Median::compare("3.1", "2", Unit::Seconds), Median::Slower);
        assert_eq!(
            Median::compare("10868", "9868", Unit::Milliseconds),
            Median::Within
        );
        assert_eq!(
            Median::compare("11868", "9868", Unit::Milliseconds),
            Median::Slower
        );
    }

    #[test]
    fn allows_the_baseline_rate_plus_one() {
        // The baseline: 18 of 20 passed.
        assert_eq!(allowed_failures(20, 18, 20), 3);
        assert_eq!(allowed_failures(5, 18, 20), 1);
        assert_eq!(allowed_failures(10, 18, 20), 2);
    }

    #[test]
    fn the_median_is_the_lower_middle() {
        let values = |list: &[&str]| list.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            stats(&values(&["115", "107", "230", "114"])),
            Some(("107".into(), "114".into(), "230".into()))
        );
        assert_eq!(
            stats(&values(&["9", "10", "8"])),
            Some(("8".into(), "9".into(), "10".into()))
        );
        assert_eq!(stats(&[]), None);
    }
}
