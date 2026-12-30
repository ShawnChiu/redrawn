//! What has gone wrong, and how long the stage stays away because of it: better the real windows than a wrong picture of them.
use std::time::{Duration, Instant};

/// How long to step aside after something failed.
const RETRY: Duration = Duration::from_secs(1);

#[derive(Debug, Default, PartialEq)]
pub struct Trouble {
    until: Option<Instant>,
    /// What was said about it last.
    text: String,
}

impl Trouble {
    /// Nothing can be drawn any more, and at the time `now` it is of no use to try again at once.
    pub fn begin(&mut self, now: Instant) {
        self.until = Some(now + RETRY);
    }

    pub fn is_waiting(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| until > now)
    }

    /// True if that is to be said: the same only once, until it is over.
    pub fn is_new(&mut self, text: &str) -> bool {
        let is_new = self.text != text;
        self.text = text.into();
        is_new
    }

    /// Everything has been drawn.
    pub fn end(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_afresh_a_little_later() {
        let now = Instant::now();
        let after = |ms| now + Duration::from_millis(ms);
        let mut trouble = Trouble::default();
        assert!(!trouble.is_waiting(now));
        trouble.begin(now);
        assert!(trouble.is_waiting(now) && trouble.is_waiting(after(999)));
        assert!(!trouble.is_waiting(after(1000)));
        // It fails again, and then no more.
        trouble.begin(after(1000));
        assert!(trouble.is_waiting(after(1999)) && !trouble.is_waiting(after(2000)));
        trouble.end();
        assert!(!trouble.is_waiting(after(1001)));
    }

    #[test]
    fn says_the_same_only_once_until_it_is_over() {
        let mut trouble = Trouble::default();
        assert!(trouble.is_new("no device"));
        assert!(!trouble.is_new("no device"));
        trouble.begin(Instant::now());
        assert!(!trouble.is_new("no device"));
        assert!(trouble.is_new("no wallpaper"));
        assert!(trouble.is_new("no device"));
        trouble.end();
        assert!(trouble.is_new("no device"));
    }
}
