//! The memory note: one text the coach reads and appends to, each append
//! dated `[YYYY-MM-DD]`, as the original's `user_memory`. Past 12,000
//! characters it is compressed (by the Mac's model, after the call, never
//! during it) to under 8,000; it never holds more than 15,000, the oldest text
//! cut first. If compression cannot run, the note is kept whole and tried
//! again after the next call.
use serde::{Deserialize, Serialize};

pub const COMPRESS_PAST: usize = 12_000;
pub const CAP: usize = 15_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    pub text: String,
    /// Past the threshold: compress when the call ends.
    pub compress: bool,
}

/// The newest `CAP` characters of `s`.
fn cap(s: &str) -> (String, bool) {
    let n = s.chars().count();
    if n <= CAP {
        (s.to_string(), false)
    } else {
        (s.chars().skip(n - CAP).collect(), true)
    }
}

impl Memory {
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }

    /// `memory_read`, before the footer.
    pub fn read(&self) -> String {
        if self.text.trim().is_empty() {
            "No memory stored for this user yet.".into()
        } else {
            format!("User memory:\n{}", self.text)
        }
    }

    /// `memory_write`: append `[date] text`; the result text, before the footer.
    pub fn write(&mut self, text: &str, ymd: &str) -> String {
        let entry = format!("[{ymd}] {}", text.trim());
        if self.text.trim().is_empty() {
            let (t, cut) = cap(&entry);
            self.text = t;
            let mut out = "Memory stored successfully. This is the first memory for this user.".to_string();
            if cut {
                out += " Note: Memory was truncated to fit limit.";
            }
            return out;
        }
        let joined = format!("{}\n\n{entry}", self.text);
        let (t, _) = cap(&joined);
        self.text = t;
        let n = self.len();
        if joined.chars().count() > COMPRESS_PAST {
            self.compress = true;
            format!("Memory appended successfully. Compression triggered in background. Total length: {n} characters.")
        } else {
            format!("Memory appended successfully. Total length: {n} characters.")
        }
    }

    /// The original's compression prompt, when one is due.
    pub fn compression_prompt(&self) -> Option<String> {
        if !self.compress || self.text.trim().is_empty() {
            return None;
        }
        let (existing, newest) = match self.text.rfind("\n\n[") {
            Some(i) if i > 0 => (&self.text[..i], &self.text[i + 2..]),
            _ => ("", self.text.as_str()),
        };
        Some(format!(
            "You are compressing user memory notes. Combine and summarize these memories into a concise but comprehensive summary.\n\nExisting memory:\n{existing}\n\nNew memory to add:\n{newest}\n\nCreate a merged summary that:\n1. Preserves all important facts and preferences\n2. Removes redundancies\n3. Organizes information logically\n4. Keeps critical health/medical information intact\n5. Maintains personal preferences and key biographical details\n\nKeep the summary under 8000 characters but be thorough. Write in a clear, factual style."
        ))
    }

    /// The model's summary, or None when it failed (kept whole, tried again).
    pub fn compressed(&mut self, summary: Option<&str>) {
        if let Some(s) = summary.map(str::trim).filter(|s| !s.is_empty()) {
            self.text = cap(s).0;
            self.compress = false;
        }
    }

    pub fn clear(&mut self) {
        *self = Memory::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_writes_and_compresses_like_the_original() {
        let mut m = Memory::default();
        assert_eq!(m.read(), "No memory stored for this user yet.");
        assert_eq!(m.write("Likes kettlebells", "2027-01-01"), "Memory stored successfully. This is the first memory for this user.");
        assert_eq!(m.read(), "User memory:\n[2027-01-01] Likes kettlebells");
        let r = m.write("Left knee sore", "2027-01-02");
        assert_eq!(r, format!("Memory appended successfully. Total length: {} characters.", m.len()));
        assert_eq!(m.text, "[2027-01-01] Likes kettlebells\n\n[2027-01-02] Left knee sore");
        assert!(m.compression_prompt().is_none());
        let big = "x".repeat(12_100);
        assert!(m.write(&big, "2027-01-03").contains("Compression triggered in background."));
        let p = m.compression_prompt().unwrap();
        assert!(p.contains("Existing memory:\n[2027-01-01] Likes kettlebells\n\n[2027-01-02] Left knee sore\n\nNew memory to add:\n[2027-01-03] xxx"));
        m.compressed(None);
        assert!(m.compress, "a failed compression is tried again");
        m.compressed(Some("Likes kettlebells; left knee sore."));
        assert!(!m.compress && m.text == "Likes kettlebells; left knee sore.");
        // Never past the cap, the oldest text cut first.
        m.write(&"y".repeat(20_000), "2027-01-04");
        assert_eq!(m.len(), CAP);
        assert!(m.text.ends_with('y'));
    }
}
