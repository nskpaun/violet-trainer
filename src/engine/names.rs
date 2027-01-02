//! What a task or step title says about the work, read the way the original
//! read it: a duration at the end in brackets (`Plank [45s]`, the planner's
//! rule "use [XXs] at the end of the names"), a rest (`Rest 45s`), minutes
//! (`Warm up for 5 minutes`), reps (`Push-ups x12`, `Goblet Squat 3x10`).
//! The engine itself gives titles no meaning; the plan screen, the scripted
//! coach and calorie estimates use these.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Reading {
    /// Timed work or rest, seconds.
    pub secs: Option<u32>,
    /// A rep target.
    pub reps: Option<u32>,
    /// The title names a rest.
    pub rest: bool,
}

/// Digits ending just before byte `end` of `s`.
fn number_before(s: &str, end: usize) -> Option<(u32, usize)> {
    let b = s.as_bytes();
    let mut i = end;
    while i > 0 && b[i - 1].is_ascii_digit() {
        i -= 1;
    }
    (i < end).then(|| s[i..end].parse().ok().map(|n| (n, i))).flatten()
}

/// Digits starting at byte `start` of `s`.
fn number_after(s: &str, start: usize) -> Option<(u32, usize)> {
    let b = s.as_bytes();
    let mut i = start;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    (i > start).then(|| s[start..i].parse().ok().map(|n| (n, i))).flatten()
}

/// Seconds named in a title, if any.
pub fn secs(title: &str) -> Option<u32> {
    let t = title.to_ascii_lowercase();
    // "[45s]" anywhere, the last one winning (the original's `\[(\d+)s\]`).
    let mut found = None;
    let mut from = 0;
    while let Some(p) = t[from..].find('[') {
        let start = from + p + 1;
        if let Some((n, e)) = number_after(&t, start) {
            if t[e..].starts_with("s]") {
                found = Some(n);
            }
        }
        from = start;
    }
    if found.is_some() {
        return found;
    }
    // "45s", "45 s", "45 sec", "45 seconds", "5 min", "5 minutes", "1:30".
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_alphanumeric() && b[i - 1] != b'x') {
            let (n, e) = number_after(&t, i).unwrap_or((0, i + 1));
            let rest = t[e..].trim_start();
            if let Some(after_colon) = t[e..].strip_prefix(':') {
                if let Some((s2, _)) = number_after(after_colon, 0) {
                    return Some(n * 60 + s2);
                }
            }
            let word_end = |w: &str| rest.starts_with(w) && !rest[w.len()..].starts_with(|c: char| c.is_ascii_alphabetic());
            if word_end("s") || word_end("sec") || word_end("secs") || word_end("second") || word_end("seconds") {
                return Some(n);
            }
            if let Some(w) = ["minutes", "minute", "mins", "min"].into_iter().find(|w| word_end(w)) {
                // "1min 15s", "2 minutes 30 seconds": the seconds that follow count too
                let more = rest[w.len()..].trim_start();
                let extra = number_after(more, 0).and_then(|(s2, e2)| {
                    let unit = more[e2..].trim_start();
                    let ends = |u: &str| unit.starts_with(u) && !unit[u.len()..].starts_with(|c: char| c.is_ascii_alphabetic());
                    ["s", "sec", "secs", "second", "seconds"].into_iter().any(ends).then_some(s2)
                });
                return Some(n * 60 + extra.unwrap_or(0));
            }
            i = e;
        } else {
            i += 1;
        }
    }
    None
}

/// A rep target: "x12", "12 reps", "3x10" (the number after the x).
pub fn reps(title: &str) -> Option<u32> {
    let t = title.to_ascii_lowercase();
    let b = t.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c == b'x' {
            let before_ok = i == 0 || !b[i - 1].is_ascii_alphabetic();
            if before_ok {
                if let Some((n, _)) = number_after(&t, i + 1) {
                    return Some(n);
                }
            }
        }
    }
    if let Some(p) = t.find("×") {
        if let Some((n, _)) = number_after(&t, p + "×".len()) {
            return Some(n);
        }
    }
    let mut from = 0;
    while let Some(p) = t[from..].find("rep") {
        let at = from + p;
        let before = t[..at].trim_end();
        if let Some((n, _)) = number_before(before, before.len()) {
            return Some(n);
        }
        from = at + 3;
    }
    None
}

pub fn is_rest(title: &str) -> bool {
    let t = title.trim().to_ascii_lowercase();
    (t.starts_with("rest") && !t[4..].starts_with(|c: char| c.is_ascii_alphabetic())) || t == "break"
}

pub fn read(title: &str) -> Reading {
    Reading { secs: secs(title), reps: if secs(title).is_some() && is_rest(title) { None } else { reps(title) }, rest: is_rest(title) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_reps_and_rests_come_from_names() {
        assert_eq!(secs("Plank [45s]"), Some(45));
        assert_eq!(secs("Warm up: Bike 5 min [300s]"), Some(300));
        assert_eq!(secs("Rest 45s"), Some(45));
        assert_eq!(secs("Rest 120s"), Some(120));
        assert_eq!(secs("Plank 60s"), Some(60));
        assert_eq!(secs("Warm up for 5 minutes"), Some(300));
        assert_eq!(secs("Rest 1min 15s"), Some(75));
        assert_eq!(secs("Rest 2 minutes 30 seconds"), Some(150));
        assert_eq!(secs("Bike 5 min 20 rpm"), Some(300));
        assert_eq!(secs("Run 400m"), None);
        assert_eq!(secs("Farmer Carry 40m"), None);
        assert_eq!(secs("Goblet Squat 3x10"), None);
        assert_eq!(reps("Push-ups x12"), Some(12));
        assert_eq!(reps("Goblet Squat 3x10"), Some(10));
        assert_eq!(reps("DB Row x10/side"), Some(10));
        assert_eq!(reps("Squats 12 reps"), Some(12));
        assert_eq!(reps("Plank [45s]"), None);
        assert_eq!(reps("Box jumps"), None);
        assert!(is_rest("Rest 45s") && is_rest("rest") && !is_rest("Restorative yoga flow [60s]"));
        assert!(read("Rest 60s").rest);
        assert_eq!(read("Rest 60s").secs, Some(60));
    }
}
