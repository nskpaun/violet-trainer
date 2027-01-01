//! Exercise entries: one record per logged item (a set, a warm-up, a run),
//! with or without a plan, as the original's Exercise protocol entries. The
//! free text is what the coach wrote (`exercise_entry_description`) or what a
//! touch logged; it is what `recent_exercise_entries` gives back, so "last
//! time you used 40 lb" keeps working.
//!
//! Calories, minutes, distance, steps, heart rate and intensity are
//! estimated here on the phone from a table of MET values (the Compendium of
//! Physical Activities, rounded), never by one model request per set: a
//! number the text states ("about 120 calories") wins; a text that states
//! only calories gets only calories, as the original's extraction prompt said.
use crate::clock::Clock;
use crate::engine::names;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// `workout_command ... exercise_entry_description`.
    #[default]
    Coach,
    /// Done tapped on the call or plan screen.
    Touch,
    /// `create_exercise_entry_action` (passive logger, off-plan work).
    Direct,
    /// Brought over from the first version's history.
    Migrated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Entry {
    #[serde(default = "crate::storage::schema")]
    pub v: u32,
    pub id: u64,
    /// UTC milliseconds.
    pub at: i64,
    /// The plan and the selector it logged, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sel: Option<String>,
    /// The description.
    pub text: String,
    /// The short name shown on the card and the top edge ("12 Goblet Squat").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// The movement, for records and "last time" ("Goblet Squat").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kcal: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub km: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hr: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intensity: Option<u32>,
    /// A 2 to 5 word title ("Strength Training").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secs: Option<u32>,
    /// In the units of the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<f32>,
    #[serde(default)]
    pub source: Source,
}

/// (keywords, MET, step-based, title). First match wins; order matters.
const TABLE: &[(&[&str], f32, bool, &str)] = &[
    (&["rest", "break"], 1.3, false, "Rest"),
    (&["sprint"], 12.0, true, "Sprints"),
    (&["jump rope", "skipping rope", "double under"], 11.0, false, "Jump Rope"),
    (&["burpee"], 8.0, false, "Burpees"),
    (&["hiit", "tabata", "emom", "amrap", "interval"], 8.0, false, "HIIT Training"),
    (&["run", "jog", "treadmill"], 9.0, true, "Running"),
    (&["hike", "hiking"], 6.0, true, "Hiking"),
    (&["stair", "step-up", "step up"], 8.0, true, "Stair Climbing"),
    (&["walk", "carry", "farmer"], 4.0, true, "Walking"),
    (&["elliptical"], 5.0, true, "Elliptical"),
    (&["bike", "cycl", "spin"], 7.0, false, "Cycling"),
    (&["row erg", "rower", "rowing"], 7.0, false, "Rowing"),
    (&["swim"], 8.0, false, "Swimming"),
    (&["jumping jack", "mountain climber", "high knee", "box jump", "jump squat"], 8.0, false, "Cardio Drills"),
    (&["yoga"], 2.5, false, "Yoga Session"),
    (&["stretch", "mobility", "cool down", "cooldown", "foam roll"], 2.3, false, "Stretching"),
    (&["warm up", "warm-up", "warmup"], 3.5, false, "Warm Up"),
    (&["plank", "crunch", "sit-up", "sit up", "dead bug", "hollow", "core", "ab "], 3.8, false, "Core Work"),
    (&["circuit", "superset"], 6.0, false, "Circuit Training"),
    (
        &[
            "squat", "deadlift", "press", "bench", "row", "curl", "lunge", "push-up", "push up", "pushup", "pull-up", "pull up", "pullup", "chin", "dip", "thrust",
            "raise", "extension", "kettlebell", "swing", "clean", "snatch", "lift", "goblet", "rdl", "fly",
        ],
        5.0,
        false,
        "Strength Training",
    ),
];

/// What the estimate found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Estimate {
    pub kcal: Option<f32>,
    pub min: Option<f32>,
    pub km: Option<f32>,
    pub steps: Option<u32>,
    pub hr: Option<u32>,
    pub intensity: Option<u32>,
    pub title: String,
}

fn numbers(t: &str) -> Vec<(f32, usize, usize)> {
    let b = t.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let s = i;
            while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && i + 1 < b.len() && b[i + 1].is_ascii_digit())) {
                i += 1;
            }
            if let Ok(n) = t[s..i].parse::<f32>() {
                out.push((n, s, i));
            }
        } else {
            i += 1;
        }
    }
    out
}

fn word_after(t: &str, at: usize) -> &str {
    let rest = t[at..].trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_alphabetic())).unwrap_or(rest.len());
    &rest[..end]
}

/// "about 120 calories", "60 kcal".
pub fn stated_kcal(text: &str) -> Option<f32> {
    let t = text.to_ascii_lowercase();
    numbers(&t).into_iter().find(|(_, _, e)| matches!(word_after(&t, *e), "cal" | "cals" | "kcal" | "kcals" | "calorie" | "calories")).map(|(n, _, _)| n)
}

/// A load: "at 40 lb", "40lbs", "20 kg", "35 pounds".
pub fn stated_load(text: &str) -> Option<f32> {
    let t = text.to_ascii_lowercase();
    numbers(&t).into_iter().find(|(_, _, e)| matches!(word_after(&t, *e), "lb" | "lbs" | "pound" | "pounds" | "kg" | "kgs" | "kilo" | "kilos")).map(|(n, _, _)| n)
}

/// Reps: "12 reps", "x12".
pub fn stated_reps(text: &str) -> Option<u32> {
    let t = text.to_ascii_lowercase();
    if let Some((n, _, _)) = numbers(&t).into_iter().find(|(_, _, e)| matches!(word_after(&t, *e), "rep" | "reps" | "repetitions")) {
        return Some(n as u32);
    }
    names::reps(text)
}

/// Sets: "3 sets of 10".
fn stated_sets(t: &str) -> Option<f32> {
    numbers(t).into_iter().find(|(_, _, e)| matches!(word_after(t, *e), "set" | "sets" | "round" | "rounds")).map(|(n, _, _)| n)
}

/// Kilometres: "2 miles", "400m", "5 km".
fn stated_km(t: &str) -> Option<f32> {
    for (n, _, e) in numbers(t) {
        match word_after(t, e) {
            "km" | "k" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => return Some(n),
            "mi" | "mile" | "miles" => return Some(n * 1.609),
            "m" | "meter" | "meters" | "metre" | "metres" => return Some(n / 1000.0),
            _ => {}
        }
    }
    None
}

/// Minutes: "10 minute run", "45 seconds", "[60s]".
fn stated_min(t: &str) -> Option<f32> {
    for (n, _, e) in numbers(t) {
        match word_after(t, e) {
            "min" | "mins" | "minute" | "minutes" => return Some(n),
            "h" | "hr" | "hrs" | "hour" | "hours" => return Some(n * 60.0),
            "s" | "sec" | "secs" | "second" | "seconds" => return Some(n / 60.0),
            _ => {}
        }
    }
    names::secs(t).map(|s| s as f32 / 60.0)
}

fn intensity_of(met: f32) -> u32 {
    match met {
        m if m < 2.0 => 2,
        m if m < 3.0 => 3,
        m if m < 4.0 => 4,
        m if m < 5.0 => 5,
        m if m < 6.0 => 6,
        m if m < 8.0 => 7,
        m if m < 10.0 => 8,
        _ => 9,
    }
}

fn round1(x: f32) -> f32 {
    (x * 10.0).round() / 10.0
}

/// Estimate from the free text, for someone of `weight_kg`.
pub fn estimate(text: &str, weight_kg: f32) -> Estimate {
    let t = format!(" {} ", text.to_ascii_lowercase());
    let kcal = stated_kcal(&t);
    let said_only_calories = kcal.is_some() && {
        let words: Vec<&str> = t.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| w.len() > 2).collect();
        words.iter().all(|w| matches!(*w, "cal" | "cals" | "kcal" | "calorie" | "calories" | "burned" | "burnt" | "workout" | "about" | "approximately" | "around" | "the" | "and"))
    };
    if said_only_calories {
        return Estimate { kcal, ..Estimate::default() };
    }
    let (met, step_based, title) = TABLE
        .iter()
        .find(|(keys, ..)| keys.iter().any(|k| t.contains(k)))
        .map(|(_, m, s, title)| (*m, *s, title.to_string()))
        .unwrap_or((4.5, false, "Exercise Session".into()));
    let km = stated_km(&t);
    let min = stated_min(&t).or_else(|| {
        // A distance at a typical pace, else reps at about 3 s each, else a minute a set.
        if let Some(k) = km {
            return Some(if step_based && met >= 8.0 { k * 6.0 } else if step_based { k * 12.0 } else { k * 3.0 });
        }
        let sets = stated_sets(&t).unwrap_or(1.0).max(1.0);
        match stated_reps(text) {
            Some(r) => Some((r as f32 * 3.0 / 60.0).max(0.5) * sets),
            None => Some(sets),
        }
    });
    let weight = if weight_kg > 20.0 { weight_kg } else { 75.0 };
    let kcal = kcal.or_else(|| min.map(|m| round1(met * weight * m / 60.0)));
    let steps = if step_based {
        km.map(|k| (k * if met >= 8.0 { 1250.0 } else { 1400.0 }) as u32).or_else(|| min.map(|m| (m * if met >= 8.0 { 160.0 } else { 110.0 }) as u32))
    } else {
        Some(0)
    };
    let intensity = intensity_of(met);
    Estimate { kcal, min: min.map(round1), km: km.map(|k| (k * 100.0).round() / 100.0), steps, hr: Some(60 + intensity * 12), intensity: Some(intensity), title }
}

/// The movement a title names, for records: "Goblet Squat 3x10" → "goblet squat".
pub fn movement(title: &str) -> String {
    let t = title.to_ascii_lowercase();
    let cut = t.find('[').unwrap_or(t.len());
    t[..cut]
        .split(|c: char| !c.is_ascii_alphabetic() && c != '-')
        .filter(|w| !w.is_empty() && !matches!(*w, "x" | "reps" | "rep" | "set" | "sets" | "s" | "sec" | "min" | "lb" | "lbs" | "kg" | "at" | "of" | "side"))
        .filter(|w| !(w.starts_with('x') && w[1..].chars().all(|c| c.is_ascii_digit())))
        .collect::<Vec<_>>()
        .join(" ")
}

fn num(x: f32) -> String {
    if (x - x.round()).abs() < 0.05 {
        format!("{}", x.round() as i64)
    } else {
        format!("{x:.1}")
    }
}

/// `recent_exercise_entries(days, before)`, before the footer.
pub fn recent(entries: &[Entry], clock: &Clock, days: i64, before: Option<&str>) -> String {
    let days = days.clamp(1, 14);
    let window: Vec<&Entry> = match before.and_then(crate::clock::parse_ymd) {
        Some(end) => entries.iter().filter(|e| (end - days..=end).contains(&clock.day_of(e.at))).collect(),
        None => {
            let from = clock.utc_ms - days * 86_400_000;
            entries.iter().filter(|e| e.at >= from).collect()
        }
    };
    if window.is_empty() {
        return "No recent exercise entries found.".into();
    }
    let mut dates: Vec<(i64, Vec<&Entry>)> = Vec::new();
    let mut sorted = window;
    sorted.sort_by(|a, b| b.at.cmp(&a.at));
    for e in sorted {
        let d = clock.day_of(e.at);
        match dates.last_mut() {
            Some((day, list)) if *day == d => list.push(e),
            _ => dates.push((d, vec![e])),
        }
    }
    let mut blocks = Vec::new();
    for (_, list) in dates {
        let mut lines = vec![format!("Date: {}", clock.ymd_of(list[0].at)), String::new()];
        lines.push(format!("Exercise ({} {}):", list.len(), if list.len() == 1 { "entry" } else { "entries" }));
        for e in list {
            let mut metrics = Vec::new();
            if let Some(m) = e.min {
                metrics.push(format!("duration: {} min", num(m)));
            }
            if let Some(i) = e.intensity {
                metrics.push(format!("intensity: {i}"));
            }
            let m = if metrics.is_empty() { String::new() } else { format!(" ({})", metrics.join(", ")) };
            lines.push(format!("  [{}] {}{m}", clock.hhmm_ampm(e.at), e.text));
        }
        blocks.push(lines.join("\n"));
    }
    blocks.join("\n\n")
}

/// Records in `session` over everything logged before it: a heavier load, or
/// more reps at the best load, for the same movement. A first time sets none.
pub fn records(before: &[Entry], session: &[Entry]) -> usize {
    let mut seen: Vec<String> = Vec::new();
    let mut count = 0;
    for e in session {
        let key = if e.name.is_empty() { movement(&e.label) } else { movement(&e.name) };
        if key.is_empty() || seen.contains(&key) {
            continue;
        }
        let same = |x: &&Entry| {
            let k = if x.name.is_empty() { movement(&x.label) } else { movement(&x.name) };
            k == key
        };
        let then: Vec<&Entry> = before.iter().filter(same).collect();
        let now: Vec<&Entry> = session.iter().filter(same).collect();
        if then.is_empty() {
            continue;
        }
        let best_load = |v: &[&Entry]| v.iter().filter_map(|x| x.load).fold(0.0f32, f32::max);
        let (ln, lt) = (best_load(&now), best_load(&then));
        let reps_at = |v: &[&Entry], at: f32| v.iter().filter(|x| x.load.unwrap_or(0.0) >= at - 0.01).filter_map(|x| x.reps).max().unwrap_or(0);
        let better = if ln > 0.0 || lt > 0.0 { ln > lt + 0.01 || ((ln - lt).abs() <= 0.01 && reps_at(&now, ln) > reps_at(&then, ln)) } else { reps_at(&now, 0.0) > reps_at(&then, 0.0) };
        if better {
            count += 1;
            seen.push(key);
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::tests::clock;

    #[test]
    fn estimates_follow_the_text() {
        let e = estimate("10 minute run at moderate pace, approximately 120 calories burned", 80.0);
        assert_eq!(e.kcal, Some(120.0));
        assert_eq!(e.min, Some(10.0));
        assert_eq!(e.title, "Running");
        assert!(e.steps.unwrap() > 1000);
        let only = estimate("100 calorie workout", 80.0);
        assert_eq!(only, Estimate { kcal: Some(100.0), ..Estimate::default() });
        let set = estimate("Goblet squat, 12 reps at 40 lb", 80.0);
        assert_eq!(set.title, "Strength Training");
        assert_eq!(set.steps, Some(0));
        assert!(set.kcal.unwrap() > 2.0 && set.kcal.unwrap() < 10.0, "{set:?}");
        let jog = estimate("30 minute easy jog for 2 miles", 70.0);
        assert!((jog.km.unwrap() - 3.22).abs() < 0.01);
        assert_eq!(stated_load("12 reps at 40 lbs"), Some(40.0));
        assert_eq!(stated_reps("12 reps at 40 lbs"), Some(12));
        assert_eq!(movement("Goblet Squat 3x10"), "goblet squat");
        assert_eq!(movement("DB Row x10/side"), "db row");
    }

    #[test]
    fn recent_groups_by_local_day_newest_first() {
        let c = clock();
        let e = |id, at: i64, text: &str| Entry { id, at, text: text.into(), min: Some(6.0), intensity: Some(6), ..Entry::default() };
        let day = 86_400_000;
        let list = vec![e(1, c.utc_ms - 3 * day, "Bike 5 minutes easy"), e(2, c.utc_ms - 60_000, "Goblet squat 12 at 40 lb"), e(3, c.utc_ms, "Push-ups x12")];
        let out = recent(&list, &c, 14, None);
        assert_eq!(
            out,
            "Date: 2027-01-01\n\nExercise (2 entries):\n  [09:05 AM] Push-ups x12 (duration: 6 min, intensity: 6)\n  [09:04 AM] Goblet squat 12 at 40 lb (duration: 6 min, intensity: 6)\n\nDate: 2026-12-29\n\nExercise (1 entry):\n  [09:05 AM] Bike 5 minutes easy (duration: 6 min, intensity: 6)"
        );
        assert_eq!(recent(&list, &c, 1, Some("2026-12-30")), "Date: 2026-12-29\n\nExercise (1 entry):\n  [09:05 AM] Bike 5 minutes easy (duration: 6 min, intensity: 6)");
        assert_eq!(recent(&[], &c, 14, None), "No recent exercise entries found.");
    }

    #[test]
    fn records_need_an_earlier_entry() {
        let e = |name: &str, reps, load| Entry { name: name.into(), reps: Some(reps), load: Some(load), ..Entry::default() };
        let before = vec![e("Goblet Squat", 10, 35.0), e("Bench", 8, 100.0)];
        assert_eq!(records(&before, &[e("Goblet Squat 3x10", 10, 40.0), e("Goblet Squat", 12, 40.0)]), 1);
        assert_eq!(records(&before, &[e("Bench", 9, 100.0)]), 1);
        assert_eq!(records(&before, &[e("Bench", 8, 100.0), e("Lunge", 20, 0.0)]), 0);
    }
}
