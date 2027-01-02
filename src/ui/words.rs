//! The words and figures the screens show, as the original worded them
//! (docs/plan/ios-ui.md 6, 9.3 and appendix A 3.3): plan durations,
//! intensity, exercise types, section icons, the share texts, day titles, the
//! thinking verbs and the intake's colours. Pure functions, tested here, so
//! the screens only place them.
use crate::clock::Clock;
use crate::data::Celebration;
use crate::engine::{names, Board, Cell, Task};

/// A number as a person writes it: "35", "22.5".
pub fn num(v: f32) -> String {
    let tenths = (v * 10.0).round() as i64;
    if tenths % 10 == 0 {
        format!("{}", tenths / 10)
    } else {
        format!("{}.{}", tenths / 10, (tenths % 10).abs())
    }
}

/// `formattedDuration`: "45s", "2min", "2min 30s", "1h", "1h 5min".
pub fn duration(secs: u32) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        let (m, s) = (secs / 60, secs % 60);
        if s == 0 {
            format!("{m}min")
        } else {
            format!("{m}min {s}s")
        }
    } else {
        let (h, m) = (secs / 3600, secs % 3600 / 60);
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}min")
        }
    }
}

/// "MM:SS" for a timer, from whole seconds.
pub fn clock(secs: u32) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// Intensity from the average step length: <=15 s is 5, <=30 is 4, <=45 is 3,
/// <=60 is 2, else 1; and its label.
pub fn intensity(avg_secs: f32) -> (u8, &'static str) {
    let level = if avg_secs <= 15.0 {
        5
    } else if avg_secs <= 30.0 {
        4
    } else if avg_secs <= 45.0 {
        3
    } else if avg_secs <= 60.0 {
        2
    } else {
        1
    };
    (level, ["Easy", "Light", "Moderate", "Hard", "Intense"][level as usize - 1])
}

/// What an exercise is, by its name (`ExerciseType.detect`, first match wins).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Rest,
    Core,
    Cardio,
    Flexibility,
    Strength,
}

impl Sort {
    pub fn of(name: &str) -> Sort {
        let n = name.to_lowercase();
        let any = |words: &[&str]| words.iter().any(|w| n.contains(w));
        if any(&["rest", "break", "recover"]) {
            Sort::Rest
        } else if any(&["plank", "crunch", "sit up", "situp", "hollow", "dead bug", "bird dog", "bicycle", "russian twist", "leg raise", "v-up", "mountain climber"]) {
            Sort::Core
        } else if any(&["run", "jog", "sprint", "jump", "jack", "burpee", "cardio", "ski", "skip", "rope", "high knee", "butt kick", "lateral shuffle", "box jump"]) {
            Sort::Cardio
        } else if any(&["stretch", "yoga", "flex", "mobility", "foam roll", "pigeon", "child", "downward dog", "cat cow"]) {
            Sort::Flexibility
        } else {
            Sort::Strength
        }
    }
    /// The tag shown on the exercise.
    pub fn tag(self) -> &'static str {
        match self {
            Sort::Rest => "Rest",
            Sort::Core => "Core",
            Sort::Cardio => "Cardio",
            Sort::Flexibility => "Flexibility",
            Sort::Strength => "Strength",
        }
    }
}

/// A section's icon by its name: warm, cool/down/stretch, circuit/hiit/intense,
/// main/workout, core, strength, cardio, else a loop.
pub fn section_icon(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if n.contains("warm") {
        "flame"
    } else if any(&["cool", "down", "stretch"]) {
        "moon"
    } else if any(&["circuit", "hiit", "intense"]) {
        "bolt"
    } else if any(&["main", "workout"]) {
        "timer"
    } else if n.contains("core") {
        "star"
    } else if n.contains("strength") {
        "bolt"
    } else if n.contains("cardio") {
        "heart"
    } else {
        "refresh"
    }
}

/// A section named as a circuit shows "N CIRCUITS" rather than "N× loops".
pub fn is_circuit(name: &str) -> bool {
    let n = name.to_lowercase();
    ["circuit", "hiit", "tabata", "amrap", "emom", "round"].iter().any(|w| n.contains(w))
}

/// A step's name without its "[45s]".
pub fn bare(title: &str) -> String {
    let t = title.trim_end();
    if let Some(i) = t.rfind('[') {
        let inner = &t[i + 1..];
        if let Some(n) = inner.strip_suffix("s]") {
            if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
                return t[..i].trim().to_string();
            }
        }
    }
    t.trim().to_string()
}

/// One exercise of a section as the plan screens show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Exercise {
    pub step: u32,
    pub title: String,
    pub name: String,
    pub secs: Option<u32>,
    pub sort: Sort,
    /// One mark per set (iteration), or one for a simple task.
    pub cells: Vec<Cell>,
}

/// One task of the plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub id: u32,
    pub name: String,
    /// 0: a simple task.
    pub rounds: u32,
    pub exercises: Vec<Exercise>,
    /// Seconds, all sets together (exercises without a time count for nothing).
    pub secs: u32,
}

impl Section {
    /// "3× loops", "3 CIRCUITS", or the duration (nothing when untimed).
    pub fn loops(&self) -> String {
        if self.rounds <= 1 && self.secs == 0 {
            String::new()
        } else if self.rounds > 1 {
            if is_circuit(&self.name) {
                format!("{} CIRCUITS", self.rounds)
            } else {
                format!("{}\u{d7} loops", self.rounds)
            }
        } else {
            duration(self.secs)
        }
    }
    /// What the overview says beside it: "3x", or its duration (nothing when untimed).
    pub fn short(&self) -> String {
        if self.rounds > 1 {
            format!("{}x", self.rounds)
        } else if self.secs == 0 {
            String::new()
        } else {
            duration(self.secs)
        }
    }
}

/// The selector of one cell: "2", "2.i3", "3.i1.s2".
pub fn selector(t: &Task, iteration: u32, step: u32) -> String {
    if !t.is_looped() {
        format!("{}", t.id)
    } else if t.steps.len() <= 1 {
        format!("{}.i{iteration}", t.id)
    } else {
        format!("{}.i{iteration}.s{step}", t.id)
    }
}

/// The plan as sections and exercises.
pub fn sections(board: &Board) -> Vec<Section> {
    board
        .tasks
        .values()
        .map(|t| {
            let rounds = if t.is_looped() { t.rounds() } else { 0 };
            let steps: Vec<(u32, String)> = if t.steps.is_empty() { vec![(0, t.title.clone())] } else { t.steps.iter().map(|s| (s.id, s.title.clone())).collect() };
            let exercises: Vec<Exercise> = steps
                .into_iter()
                .map(|(id, title)| {
                    let cells = if t.is_looped() { (1..=rounds).map(|i| t.cell(i, id).map_or(Cell::Todo, |c| c.status)).collect() } else { vec![t.status] };
                    Exercise { step: id, name: bare(&title), secs: names::secs(&title), sort: Sort::of(&title), title, cells }
                })
                .collect();
            let one: u32 = exercises.iter().filter_map(|e| e.secs).sum();
            Section { id: t.id, name: t.title.clone(), rounds, secs: one * rounds.max(1), exercises }
        })
        .collect()
}

/// About how long an untimed work set takes (8 to 12 reps and setting up).
pub const REP_SET_SECS: u32 = 40;

/// About how long the plan takes, for Today's "~N min": the timed work and
/// rests as `totals` counts them, plus `REP_SET_SECS` for each untimed work
/// set (twice for one done per side), which `totals` counts as nothing.
pub fn estimate(s: &[Section]) -> u32 {
    let untimed: u32 = s
        .iter()
        .flat_map(|x| x.exercises.iter().map(move |e| (x.rounds.max(1), e)))
        .filter(|(_, e)| e.secs.is_none() && !names::is_rest(&e.title))
        .map(|(n, e)| {
            let t = e.title.to_ascii_lowercase();
            let sides = if t.contains("/side") || t.contains("per side") || t.contains("each side") || t.contains("/leg") || t.contains("/arm") { 2 } else { 1 };
            n * sides * REP_SET_SECS
        })
        .sum();
    totals(s).0 + untimed
}

/// The numbers at the head of a plan: (total seconds, sections, exercises, intensity).
pub fn totals(s: &[Section]) -> (u32, usize, usize, (u8, &'static str)) {
    let secs: u32 = s.iter().map(|x| x.secs).sum();
    let exercises: usize = s.iter().map(|x| x.exercises.len()).sum();
    let timed: Vec<u32> = s.iter().flat_map(|x| x.exercises.iter().filter_map(|e| e.secs)).collect();
    let avg = if timed.is_empty() { 61.0 } else { timed.iter().sum::<u32>() as f32 / timed.len() as f32 };
    (secs, s.len(), exercises, intensity(avg))
}

/// The plan as text (`shareText` with the name first): "## 1. Warm-up",
/// "Loop: 3× iterations", "- Plank [45s]".
pub fn plan_text(name: &str, board: &Board) -> String {
    let mut out = format!("{name}\n\n{name}\n\n");
    for (n, s) in sections(board).iter().enumerate() {
        out += &format!("## {}. {}\n", n + 1, s.name);
        if s.rounds > 1 {
            out += &format!("Loop: {}\u{d7} iterations\n\n", s.rounds);
        }
        for e in &s.exercises {
            out += &format!("- {} [{}s]\n", e.name, e.secs.unwrap_or(0));
        }
        out.push('\n');
    }
    out.trim_end().to_string() + "\n"
}

/// What the share card carries: which lines are on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub duration: bool,
    pub calories: bool,
    pub records: bool,
    pub count: bool,
    pub sections: bool,
    pub details: bool,
    pub durations: bool,
    pub total: bool,
}

impl Default for Shown {
    fn default() -> Self {
        Shown { duration: true, calories: true, records: true, count: true, sections: true, details: true, durations: true, total: true }
    }
}

/// The Achievement toggles, then the Workout ones, as `Shown` flips them.
pub const ACHIEVEMENT_TOGGLES: [&str; 4] = ["Duration", "Calories", "Personal Records", "Exercise Count"];
pub const WORKOUT_TOGGLES: [&str; 5] = ["Show Sections", "Exercise Details", "Exercise Durations", "Total Duration", "Exercise Count"];

impl Shown {
    pub fn get(&self, workout: bool, i: usize) -> bool {
        match (workout, i) {
            (false, 0) => self.duration,
            (false, 1) => self.calories,
            (false, 2) => self.records,
            (true, 0) => self.sections,
            (true, 1) => self.details,
            (true, 2) => self.durations,
            (true, 3) => self.total,
            _ => self.count,
        }
    }
    pub fn flip(&mut self, workout: bool, i: usize) {
        let v = !self.get(workout, i);
        match (workout, i) {
            (false, 0) => self.duration = v,
            (false, 1) => self.calories = v,
            (false, 2) => self.records = v,
            (true, 0) => self.sections = v,
            (true, 1) => self.details = v,
            (true, 2) => self.durations = v,
            (true, 3) => self.total = v,
            _ => self.count = v,
        }
    }
}

/// `generateShareContent`: "🏆 <shareable>", the workout name, then the lines
/// that are on (each only above 0), then "Tracked with Violet".
pub fn achievement_text(c: &Celebration, on: &Shown) -> String {
    let mut out = format!("\u{1f3c6} {}\n\n{}\n", c.shareable_message, c.workout_name);
    if on.duration && c.duration_min > 0 {
        out += &format!("\u{23f1}\u{fe0f} Duration: {} minutes\n", c.duration_min);
    }
    if on.calories && c.calories > 0 {
        out += &format!("\u{1f525} Calories: {} kcal\n", c.calories);
    }
    if on.count && c.exercises > 0 {
        out += &format!("\u{1f4aa} Exercises: {} completed\n", c.exercises);
    }
    if on.records && c.records > 0 {
        out += &format!("\u{1f3af} Personal Records: {}\n", c.records);
    }
    out + "\nTracked with Violet"
}

/// The workout card's lines: sections (or not), at most 6 exercises then "+ N more".
pub fn workout_card_lines(board: &Board, on: &Shown) -> Vec<String> {
    let secs = sections(board);
    let mut lines = Vec::new();
    let mut shown = 0;
    let all: usize = secs.iter().map(|s| s.exercises.len()).sum();
    for s in &secs {
        if on.details && shown >= 6 {
            break;
        }
        if on.sections {
            lines.push(if s.rounds > 1 { format!("{} \u{b7} {}", s.name, s.loops()) } else { s.name.clone() });
        }
        if on.details {
            for e in &s.exercises {
                if shown >= 6 {
                    break;
                }
                let time = match (on.durations, e.secs) {
                    (true, Some(t)) => format!(" \u{b7} {}", duration(t)),
                    _ => String::new(),
                };
                lines.push(format!("  {}{time}", e.name));
                shown += 1;
            }
        }
    }
    if on.details && all > 6 {
        lines.push(format!("+ {} more", all - 6));
    }
    let (total, _, count, _) = totals(&secs);
    let mut foot = Vec::new();
    if on.total && total > 0 {
        foot.push(duration(total));
    }
    if on.count {
        foot.push(format!("{count} exercises"));
    }
    if !foot.is_empty() {
        lines.push(foot.join(" \u{b7} "));
    }
    lines
}

/// "Today", "Yesterday", or "Wednesday, December 30".
pub fn day_title(clock: &Clock, day: i64) -> String {
    let today = clock.today();
    if day == today {
        "Today".into()
    } else if day == today - 1 {
        "Yesterday".into()
    } else {
        clock.long_day(day)
    }
}

/// Markdown as plain lines for a bubble: no emphasis marks, headings as lines,
/// list marks as a dot.
pub fn plain(md: &str) -> String {
    md.lines()
        .map(|l| {
            let t = l.trim_start().trim_start_matches('#').trim_start();
            let t = match t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
                Some(rest) => format!("\u{2022} {rest}"),
                None => t.to_string(),
            };
            t.replace("**", "").replace("__", "").replace('`', "")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The first line of an entry's text, as the history lists it.
pub fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_string()
}

/// "N Calories Burned", only above 0.
pub fn burned(kcal: Option<f32>) -> Option<String> {
    kcal.map(|k| k.round() as i64).filter(|k| *k > 0).map(|k| format!("{k} Calories Burned"))
}

/// The 14 verbs that turn while a typed reply is on its way: a random first,
/// a new one every 3 s, never one of the last four.
#[derive(Clone, Debug)]
pub struct Verbs {
    seed: u64,
    pub now: usize,
    last: Vec<usize>,
}

pub const VERB_EVERY_MS: u64 = 3000;

impl Verbs {
    pub fn new(seed: u64) -> Verbs {
        let mut v = Verbs { seed: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, now: 0, last: Vec::new() };
        v.now = (v.roll() % crate::chat::THINKING_VERBS.len() as u64) as usize;
        v.last.push(v.now);
        v
    }
    fn roll(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }
    /// The next verb.
    pub fn turn(&mut self) -> usize {
        let n = crate::chat::THINKING_VERBS.len();
        let free: Vec<usize> = (0..n).filter(|i| !self.last.contains(i)).collect();
        let pick = free[(self.roll() % free.len() as u64) as usize];
        self.now = pick;
        self.last.push(pick);
        if self.last.len() > 4 {
            self.last.remove(0);
        }
        pick
    }
    pub fn word(&self) -> String {
        format!("{}...", crate::chat::THINKING_VERBS[self.now])
    }
}

/// A tool's name in words, for the row under the verb.
pub fn tool_words(name: &str) -> &'static str {
    match name {
        crate::tools::READ_WORKOUTS => "Past Workouts",
        crate::tools::RECENT_ENTRIES => "Recent Exercise",
        crate::tools::CREATE_WORKOUT => "Creating Workout",
        crate::tools::WORKOUT_COMMAND => "Updating Workout",
        crate::tools::MEMORY_READ => "Reading Memory",
        crate::tools::MEMORY_WRITE => "Saving to Memory",
        crate::tools::MEDICAL_INFO => "Your Profile",
        crate::tools::INTAKE => "Fitness Profile",
        _ => "Working",
    }
}

/// An intake section's colour by the words of its title (the Trainer's
/// list): workout green, strength orange, cardio red, flexibility purple,
/// recovery blue, injury yellow, goal mint, body cyan, else indigo.
pub fn section_colour(title: &str) -> u32 {
    let n = title.to_lowercase();
    let any = |w: &[&str]| w.iter().any(|x| n.contains(x));
    if any(&["workout", "exercise", "training"]) {
        0xFF34C759
    } else if any(&["strength", "resistance"]) {
        0xFFFF9500
    } else if any(&["cardio", "endurance"]) {
        0xFFFF3B30
    } else if any(&["flexibility", "mobility", "stretch"]) {
        0xFFAF52DE
    } else if any(&["recovery", "rest"]) {
        0xFF007AFF
    } else if any(&["injury", "injuries", "pain", "health"]) {
        0xFFFFCC00
    } else if any(&["goal", "objective"]) {
        0xFF00C7BE
    } else if any(&["body", "composition", "weight", "basic"]) {
        0xFF32ADE6
    } else {
        0xFF5856D6
    }
}

/// "1 item", "3 items".
pub fn items(n: usize) -> String {
    format!("{n} item{}", if n == 1 { "" } else { "s" })
}

/// The Phonon voices Trainer may speak in: (shown name, id). Spencer stands
/// first as the default, the one nearest the original's "ash" until a
/// listening test says otherwise.
pub const VOICES: [(&str, &str); 4] = [("Spencer", "spencer"), ("Easton", "easton"), ("Bryony", "bryony"), ("Zoey", "zoey")];
pub const DEFAULT_VOICE: &str = "spencer";
pub const VOICE_DEMO: &str = "Hi! Ready to get started? I'm here to assist and guide you today.";

/// The voice in use: the one chosen, else the default.
pub fn voice_name(chosen: Option<&str>) -> &'static str {
    let id = chosen.unwrap_or(DEFAULT_VOICE);
    VOICES.iter().find(|(_, v)| *v == id).map_or(VOICES[0].0, |(n, _)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Board {
        let mut b = Board::default();
        for cmd in [r#"add "Warm-up" --steps "Jumping jacks [60s]" "Arm circles [30s]""#, r#"add "Strength Circuit" --steps "Push-ups x12 [40s]" "Rest [20s]" --loop 3"#, r#"add "Cooldown stretch [120s]""#] {
            b.run(cmd).unwrap();
        }
        b
    }

    #[test]
    fn durations_read_as_the_original_wrote_them() {
        assert_eq!(duration(45), "45s");
        assert_eq!(duration(120), "2min");
        assert_eq!(duration(150), "2min 30s");
        assert_eq!(duration(3600), "1h");
        assert_eq!(duration(3900), "1h 5min");
        assert_eq!(clock(65), "01:05");
        assert_eq!(intensity(15.0), (5, "Intense"));
        assert_eq!(intensity(30.0), (4, "Hard"));
        assert_eq!(intensity(45.0), (3, "Moderate"));
        assert_eq!(intensity(60.0), (2, "Light"));
        assert_eq!(intensity(61.0), (1, "Easy"));
    }

    #[test]
    fn types_and_icons_come_from_names_in_the_original_order() {
        assert_eq!(Sort::of("Rest 60s"), Sort::Rest);
        assert_eq!(Sort::of("Plank [45s]"), Sort::Core);
        assert_eq!(Sort::of("Mountain climbers"), Sort::Core, "core before cardio");
        assert_eq!(Sort::of("Burpees"), Sort::Cardio);
        assert_eq!(Sort::of("Hamstring stretch"), Sort::Flexibility);
        assert_eq!(Sort::of("Goblet Squat 3x10"), Sort::Strength);
        assert_eq!(Sort::of("Something new"), Sort::Strength);
        assert_eq!(section_icon("Warm-up"), "flame");
        assert_eq!(section_icon("Cool down"), "moon");
        assert!(is_circuit("Strength Circuit") && is_circuit("EMOM 10") && !is_circuit("Main"));
        assert_eq!(bare("Plank [45s]"), "Plank");
        assert_eq!(bare("Push [hard]"), "Push [hard]");
    }

    #[test]
    fn a_plan_reads_as_sections_with_sets_and_a_share_text() {
        let mut b = board();
        b.run("done 2.i1.s1").unwrap();
        b.run("skip 2.i1.s2").unwrap();
        let s = sections(&b);
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].loops(), "1min 30s");
        assert_eq!(s[1].loops(), "3 CIRCUITS");
        assert_eq!(s[1].short(), "3x");
        assert_eq!(s[1].exercises[0].cells, [Cell::Done, Cell::Todo, Cell::Todo]);
        assert_eq!(s[1].exercises[1].cells[0], Cell::Skipped);
        assert_eq!(s[2].exercises.len(), 1, "a simple task is its own exercise");
        assert_eq!(s[2].exercises[0].name, "Cooldown stretch");
        let (secs, n, ex, _) = totals(&s);
        assert_eq!((secs, n, ex), (90 + 180 + 120, 3, 5));
        let t = plan_text("Quick Legs", &b);
        assert!(t.starts_with("Quick Legs\n\nQuick Legs\n\n## 1. Warm-up\n- Jumping jacks [60s]\n"), "{t}");
        assert!(t.contains("## 2. Strength Circuit\nLoop: 3\u{d7} iterations\n\n- Push-ups x12 [40s]"));
        let t2 = b.tasks.get(&2).unwrap();
        assert_eq!(selector(t2, 2, 1), "2.i2.s1");
        assert_eq!(selector(b.tasks.get(&3).unwrap(), 0, 0), "3");
    }

    #[test]
    fn the_estimate_counts_rep_sets_sides_and_loop_rests() {
        let mut b = Board::default();
        for c in [
            r#"add "Easy upper-body and hip warm-up [180s]""#,
            r#"add "Romanian deadlift sets" --steps "Dumbbell Romanian deadlift x8-10" "Rest 1min 15s" --loop 3"#,
            r#"add "Row sets" --steps "One-arm dumbbell row x10/side" "Rest 1min" --loop 3"#,
            r#"add "Glute bridge sets" --steps "Glute bridge x12" "Rest 60s" --loop 2"#,
        ] {
            b.run(c).unwrap();
        }
        let s = sections(&b);
        // timed: 180 + 3 x 75 + 3 x 60 + 2 x 60; rep sets: 3 x 40 + 3 x 2 x 40 + 2 x 40
        assert_eq!(totals(&s).0, 705);
        assert_eq!(estimate(&s), 705 + 440);
    }

    #[test]
    fn the_share_texts_carry_what_is_switched_on() {
        let c = Celebration { workout_name: "Leg Day".into(), shareable_message: "Just crushed leg day!".into(), duration_min: 32, calories: 210, exercises: 6, records: 0, ..Default::default() };
        let mut on = Shown::default();
        let t = achievement_text(&c, &on);
        assert!(t.starts_with("\u{1f3c6} Just crushed leg day!\n\nLeg Day\n"));
        assert!(t.contains("Duration: 32 minutes") && t.contains("Calories: 210 kcal") && t.contains("Exercises: 6 completed"));
        assert!(!t.contains("Personal Records"), "records only above 0");
        assert!(t.ends_with("Tracked with Violet"));
        on.flip(false, 1);
        assert!(!achievement_text(&c, &on).contains("Calories"));
        let mut b = Board::default();
        b.run(r#"add "Main" --steps "A [30s]" "B [30s]" "C [30s]" "D [30s]" "E [30s]" "F [30s]" "G [30s]" "H [30s]" --loop 2"#).unwrap();
        let lines = workout_card_lines(&b, &Shown::default());
        assert_eq!(lines.iter().filter(|l| l.starts_with("  ")).count(), 6);
        assert!(lines.contains(&"+ 2 more".to_string()), "{lines:?}");
    }

    #[test]
    fn verbs_turn_without_repeating_the_last_four() {
        let mut v = Verbs::new(7);
        let mut seen = vec![v.now];
        for _ in 0..200 {
            let n = v.turn();
            assert!(!seen.iter().rev().take(4).any(|&x| x == n), "{n} repeats one of {seen:?}");
            seen.push(n);
        }
        assert!(v.word().ends_with("..."));
    }

    #[test]
    fn days_and_markdown() {
        let c = crate::clock::tests::clock();
        assert_eq!(day_title(&c, c.today()), "Today");
        assert_eq!(day_title(&c, c.today() - 1), "Yesterday");
        assert_eq!(day_title(&c, c.today() - 2), "Wednesday, December 30");
        assert_eq!(plain("## Quick Legs\n- **Squats** x15"), "Quick Legs\n\u{2022} Squats x15");
        assert_eq!(burned(Some(0.4)), None);
        assert_eq!(burned(Some(12.6)).as_deref(), Some("13 Calories Burned"));
        assert_eq!(voice_name(None), "Spencer");
        assert_eq!(voice_name(Some("zoey")), "Zoey");
    }
}
