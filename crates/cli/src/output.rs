//! How every command reports: `error:` and `hint:` on stderr, and durations the same in every
//! locale.

use std::time::Duration;

use crampet_primitives::CrampetError;

/// `error: …`, then the error's `hint: …`, as every command reports one.
pub fn report_error(error: &CrampetError) {
    eprint!("{}", error_report(error));
}

/// What `report_error` writes.
pub fn error_report(error: &CrampetError) -> String {
    match &error.hint {
        Some(hint) => format!("error: {}\nhint: {hint}\n", error.message),
        None => format!("error: {}\n", error.message),
    }
}

pub trait Shown {
    /// `0.4 s`, `1 min 23.4 s`: the same on every machine, whatever its locale.
    fn shown(&self) -> String;
}

impl Shown for Duration {
    fn shown(&self) -> String {
        // Rounded half away from zero, as Swift's `rounded()`.
        let tenths = (self.as_secs_f64() * 10.0).round();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "whole tenths of a duration, which is never negative and never near `u64::MAX`"
        )]
        let tenths = tenths as u64;
        let (minutes, rest) = (tenths / 600, tenths % 600);
        let seconds = format!("{}.{} s", rest / 10, rest % 10);
        if minutes > 0 {
            format!("{minutes} min {seconds}")
        } else {
            seconds
        }
    }
}
