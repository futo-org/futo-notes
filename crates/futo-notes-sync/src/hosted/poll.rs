//! How the waits poll.

use std::time::Duration;

/// A poll's cadence: how soon the first retry comes, how far it backs off, and
/// when the wait gives up.
///
/// Backoff exists because the waits are on a person doing something on
/// another screen, which takes seconds at best and minutes at worst. Starting fast
/// keeps the app responsive when the person is quick; backing off keeps a slow
/// login from being hundreds of requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollSchedule {
    pub first: Duration,
    pub max: Duration,
    pub give_up_after: Duration,
}

impl PollSchedule {
    /// Waiting for a checkout to make the account entitled. Entitlement moves
    /// when the payment provider's webhook lands, which is fast once payment
    /// goes through — the five minutes is for a person reading a card form.
    pub const ENTITLEMENT: Self = Self {
        first: Duration::from_secs(1),
        max: Duration::from_secs(5),
        give_up_after: Duration::from_secs(300),
    };

    /// Waiting for the other device to scan a pairing code and confirm.
    ///
    /// Shorter and flatter than the checkout wait, because this one is on
    /// a person holding a phone in front of a screen rather than reading a
    /// login page. `give_up_after` is a floor, not the real limit: the wait is
    /// rebuilt per call from the relay's own `expires_at`, so it never
    /// outlives the pairing it is waiting on.
    pub const PAIRING: Self = Self {
        first: Duration::from_millis(500),
        max: Duration::from_secs(2),
        give_up_after: Duration::from_secs(300),
    };

    /// The interval after `current`.
    pub(super) fn next(self, current: Duration) -> Duration {
        (current * 2).min(self.max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interval_doubles_up_to_the_ceiling_and_stays_there() {
        let schedule = PollSchedule::ENTITLEMENT;
        let mut interval = schedule.first;
        let mut seen = vec![interval];
        for _ in 0..5 {
            interval = schedule.next(interval);
            seen.push(interval);
        }
        assert_eq!(
            seen,
            vec![
                Duration::from_secs(1),
                Duration::from_secs(2),
                Duration::from_secs(4),
                Duration::from_secs(5),
                Duration::from_secs(5),
                Duration::from_secs(5),
            ]
        );
    }

    /// A schedule whose ceiling is below its first interval must not stretch
    /// the first poll out to the ceiling.
    #[test]
    fn the_ceiling_never_lengthens_an_interval() {
        let schedule = PollSchedule {
            first: Duration::from_millis(10),
            max: Duration::from_millis(5),
            give_up_after: Duration::from_secs(1),
        };
        assert_eq!(
            schedule.next(Duration::from_millis(10)),
            Duration::from_millis(5)
        );
    }
}
