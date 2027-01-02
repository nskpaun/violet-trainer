//! One countdown at a time, as the original's `set_a_timer`: it knows
//! nothing about the plan. The coach starts it (and may check or dismiss
//! it); pause, resume and reset are touch only. It runs on a wall-clock end
//! time, so it is right after the screen was off or the app was behind.
//!
//! Only start and finish reach the coach; pause, resume, reset, a touch
//! dismiss and replacement by a new timer send nothing (ios-tools.md 3.1).

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Run {
    /// Counting to `end_ms`.
    Running { end_ms: i64 },
    /// Stopped with this much left (paused, or reset to the full length).
    Paused { left_ms: i64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Timer {
    /// Unique for the life of the app: the key of its "finished" nudge.
    pub id: u64,
    /// What the call screen and the top edge show: `exercise_name`, else the reasoning.
    pub label: String,
    pub reasoning: String,
    /// The length it was started with.
    pub duration_ms: i64,
    pub run: Run,
}

/// A timer reached zero.
#[derive(Debug, Clone, PartialEq)]
pub struct Finished {
    pub id: u64,
    pub label: String,
    /// The original length, whole seconds (the result text names it).
    pub secs: i64,
}

impl Timer {
    pub fn left_ms(&self, now_ms: i64) -> i64 {
        match self.run {
            Run::Running { end_ms } => (end_ms - now_ms).max(0),
            Run::Paused { left_ms } => left_ms.max(0),
        }
    }
    pub fn running(&self) -> bool {
        matches!(self.run, Run::Running { .. })
    }
    /// "MM:SS" from the ceiling of the time left, so no second is skipped.
    pub fn display(&self, now_ms: i64) -> String {
        let s = (self.left_ms(now_ms) + 999) / 1000;
        format!("{:02}:{:02}", s / 60, s % 60)
    }
    pub fn key(&self) -> String {
        format!("timer-{}", self.id)
    }
}

/// "1:05" at a minute or more, else "45 seconds" (whole seconds, truncated).
pub fn words(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 60 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{s} seconds")
    }
}

/// A label the top edge shows but does not keep as the latest exercise.
pub fn is_rest_label(label: &str) -> bool {
    label.trim().eq_ignore_ascii_case("rest")
}

#[derive(Debug, Default)]
pub struct Timers {
    pub current: Option<Timer>,
    next_id: u64,
}

impl Timers {
    /// `set_a_timer`: replaces any timer (silently) and starts at once.
    /// Returns the result text and the id of the timer it replaced.
    pub fn start(&mut self, exercise_name: &str, reasoning: &str, secs: f64, now_ms: i64) -> (String, Option<u64>) {
        let secs = if secs.is_finite() && secs > 0.0 { secs } else { 60.0 };
        let replaced = self.current.take().map(|t| t.id);
        self.next_id += 1;
        let label = if exercise_name.trim().is_empty() { reasoning.trim() } else { exercise_name.trim() };
        let duration_ms = (secs * 1000.0).round() as i64;
        self.current = Some(Timer {
            id: self.next_id,
            label: label.to_string(),
            reasoning: reasoning.to_string(),
            duration_ms,
            run: Run::Running { end_ms: now_ms + duration_ms },
        });
        (format!("Timer started for {} seconds", secs as i64), replaced)
    }

    /// `check_timer_status {shouldDismiss}`.
    pub fn check(&mut self, dismiss: bool, now_ms: i64) -> String {
        let Some(t) = &self.current else { return "No active timer found".into() };
        let left = t.left_ms(now_ms);
        if dismiss {
            let ran = t.duration_ms - left;
            self.current = None;
            return format!(
                "Timer dismissed. Had {} remaining out of original duration. Timer ran for {} before dismissal.",
                words(left),
                words(ran)
            );
        }
        if t.running() {
            format!("Timer is running with {} remaining", words(left))
        } else {
            format!("Timer is paused with {} remaining", words(left))
        }
    }

    /// Touch: Pause. Nothing reaches the coach.
    pub fn pause(&mut self, now_ms: i64) {
        if let Some(t) = self.current.as_mut() {
            if let Run::Running { end_ms } = t.run {
                t.run = Run::Paused { left_ms: (end_ms - now_ms).max(0) };
            }
        }
    }

    /// Touch: Start (resume from the time left).
    pub fn resume(&mut self, now_ms: i64) {
        if let Some(t) = self.current.as_mut() {
            if let Run::Paused { left_ms } = t.run {
                if left_ms > 0 {
                    t.run = Run::Running { end_ms: now_ms + left_ms };
                }
            }
        }
    }

    /// Touch: Reset, back to the full length, paused.
    pub fn reset(&mut self) {
        if let Some(t) = self.current.as_mut() {
            t.run = Run::Paused { left_ms: t.duration_ms };
        }
    }

    /// Touch: X. Returns the dismissed timer's id.
    pub fn dismiss(&mut self) -> Option<u64> {
        self.current.take().map(|t| t.id)
    }

    /// Called often (10 Hz): a timer that reached zero is removed and returned.
    pub fn tick(&mut self, now_ms: i64) -> Option<Finished> {
        let t = self.current.as_ref()?;
        match t.run {
            Run::Running { end_ms } if now_ms >= end_ms => {
                let t = self.current.take()?;
                Some(Finished { id: t.id, label: t.label, secs: t.duration_ms / 1000 })
            }
            _ => None,
        }
    }

    /// End of the call: every timer stops, telling nobody.
    pub fn stop_all(&mut self) {
        self.current = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_check_pause_resume_finish() {
        let mut t = Timers::default();
        assert_eq!(t.check(false, 0), "No active timer found");
        assert_eq!(t.start("Rest", "rest between sets", 35.0, 0), ("Timer started for 35 seconds".into(), None));
        assert_eq!(t.check(false, 10_000), "Timer is running with 25 seconds remaining");
        t.pause(10_000);
        assert_eq!(t.check(false, 99_000), "Timer is paused with 25 seconds remaining");
        assert!(t.tick(99_000).is_none(), "a paused timer never finishes");
        t.resume(100_000);
        assert!(t.tick(124_999).is_none());
        assert_eq!(t.tick(125_000), Some(Finished { id: 1, label: "Rest".into(), secs: 35 }));
        assert!(t.current.is_none());
        // Missing or nonsense duration: 60 s, as the original.
        assert_eq!(t.start("", "plank hold", f64::NAN, 0).0, "Timer started for 60 seconds");
        assert_eq!(t.current.as_ref().unwrap().label, "plank hold");
        assert_eq!(t.check(false, 0), "Timer is running with 1:00 remaining");
        // A new timer replaces the old one and names it.
        let (_, replaced) = t.start("Plank", "", 90.0, 0);
        assert_eq!(replaced, Some(2));
        assert_eq!(t.check(true, 30_500), "Timer dismissed. Had 59 seconds remaining out of original duration. Timer ran for 30 seconds before dismissal.");
        assert!(t.current.is_none());
        t.start("Bike", "", 300.0, 0);
        t.reset();
        assert_eq!(t.current.as_ref().unwrap().display(1_000_000), "05:00");
    }

    #[test]
    fn countdown_shows_every_second_once() {
        let mut t = Timers::default();
        t.start("Plank", "", 30.0, 0);
        let mut seen: Vec<String> = Vec::new();
        let mut ms = 0;
        while ms <= 30_000 {
            let d = t.current.as_ref().unwrap().display(ms);
            if seen.last() != Some(&d) {
                seen.push(d);
            }
            ms += 100;
        }
        let want: Vec<String> = (0..=30).rev().map(|s| format!("00:{s:02}")).collect();
        assert_eq!(seen, want);
    }
}
