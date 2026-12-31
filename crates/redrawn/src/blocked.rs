//! What to say of a program that keeps redrawn from drawing, because Windows does not let redrawn go below its window, and
//! when to say it with a notification.
use std::time::{Duration, Instant};

/// A window that is only there for a moment is not worth a notification.
const LASTS: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Notices {
    /// The program that is in the way, and since when.
    now: Option<(String, Instant)>,
    /// Those that the user has heard of. There is nothing new to say of them.
    told: Vec<String>,
}

impl Notices {
    /// Whether to notify the user of `program`, which is in the way at the time `now`. None if there is no such program.
    pub fn is_due(&mut self, program: Option<&str>, now: Instant) -> bool {
        let Some(program) = program else {
            self.now = None;
            return false;
        };
        let since = match &self.now {
            Some((known, since)) if known == program => *since,
            _ => {
                self.now = Some((program.into(), now));
                now
            }
        };
        let is_due = now - since >= LASTS && !self.told.iter().any(|told| told == program);
        if is_due {
            self.told.push(program.into());
        }
        is_due
    }
}

/// For the console. The name of `program` is empty if nobody knows it.
pub fn line(program: &str) -> String {
    let program = match program {
        "" => "another program",
        name => name,
    };
    format!(
        "stepping aside: Windows does not let redrawn go below a window of {program}, which has more rights. Run redrawn as administrator to avoid this"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_told_of_once_and_only_if_it_stays() {
        let start = Instant::now();
        let mut notices = Notices::default();
        let mut due =
            |program, second| notices.is_due(program, start + Duration::from_secs(second));
        let (a, b) = (Some("a.exe"), Some("b.exe"));
        // It comes for a moment, twice.
        assert!(!due(a, 0) && !due(a, 4) && !due(None, 5));
        assert!(!due(a, 6) && !due(a, 10));
        assert!(due(a, 11));
        assert!(!due(a, 12) && !due(a, 100));
        // Nor when it comes back.
        assert!(!due(None, 101) && !due(a, 102) && !due(a, 200));
        // The time of another one counts from when that came, also if nobody knows its name.
        assert!(!due(b, 201) && !due(b, 205) && due(b, 206));
        assert!(!due(Some(""), 207) && due(Some(""), 212));
    }
}
