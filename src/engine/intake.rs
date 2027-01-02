//! The voice intake ("Fitness Profile" on screen, "Training Assessment" to
//! the coach): the same engine with six fixed sections, each a task looped
//! once whose steps are the facts the coach writes down. Ported from the
//! original's `trainer_intake_sections.py`, `mcp_intake_handlers.py`,
//! `intake_prefill.py` and `persona_intake.py`.
//!
//! Finished means every section has at least one fact, whatever its marks;
//! there is no finish tool. Fixed on purpose: a fact with a quote or an
//! apostrophe is kept whole (the original's regex cut it at the quote), an
//! execution error reaches the model, and `ls` is not printed twice.
use super::{shlex, Board, Cell, GridCell, Step, Task};
use std::collections::BTreeMap;

/// (title, "Questions to ask"), in order: the ids are 1 to 6.
pub const SECTIONS: [(&str, &str); 6] = [
    (
        "Basic Information",
        "Collect basic body metrics and demographics: Height, Weight, Age, Sex, Body fat percentage (if known), Body composition goals (e.g., lose fat, gain muscle, recomposition).",
    ),
    (
        "Fitness Goals",
        "Understand the user's primary fitness objectives. Ask about: Strength gains, Hypertrophy/muscle building, Endurance improvement, Weight loss/fat loss, Sport-specific performance (specify sport), Flexibility and mobility, General fitness and health, Event preparation (marathon, obstacle race, etc.). Prioritize which goals matter most.",
    ),
    (
        "Exercise History & Current Routine",
        "Document fitness background and current training. Ask about: Experience level (beginner, intermediate, advanced), How long they have been training consistently, Current workout frequency (days per week), Types of exercise they currently do (weightlifting, running, cycling, swimming, yoga, HIIT, CrossFit, calisthenics, martial arts, etc.), Current program or split (push/pull/legs, upper/lower, full body, bro split, etc.), Favorite and least favorite exercises, Any recent changes to their routine.",
    ),
    (
        "Health Considerations & Injuries",
        "Document health factors that affect training. Ask about: Past injuries (sprains, tears, fractures, dislocations), Current injuries or pain points, Chronic conditions (asthma, heart conditions, diabetes, arthritis), Mobility limitations or joint issues, Doctor restrictions or clearances for exercise, Surgeries that affect movement (ACL, rotator cuff, spinal, etc.), Any areas they need to avoid or modify exercises for.",
    ),
    (
        "Lifestyle & Availability",
        "Understand schedule and lifestyle factors. Ask about: Available training days per week, Preferred session duration (30 min, 45 min, 60 min, 90 min), Preferred time of day for training (morning, afternoon, evening), Occupation type (active/physical vs. sedentary/desk job), Sleep patterns (average hours, quality), Stress level (low, moderate, high), Recovery capacity and how they feel between sessions.",
    ),
    (
        "Equipment & Environment",
        "Assess training environment and available equipment. Ask about: Primary training location (commercial gym, home gym, outdoors, hotel/travel), Available equipment (barbell and plates, dumbbells, machines, cables, kettlebells, resistance bands, pull-up bar, bench, squat rack, cardio machines), Any equipment they prefer or want to use more, Whether they have a training partner or prefer solo training.",
    ),
];

pub const LABEL: &str = "Training Assessment";

/// What prefills Basic Information.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Demographics {
    pub age: Option<u32>,
    pub sex: Option<String>,
    /// Inches.
    pub height_in: Option<f32>,
    /// Pounds.
    pub weight_lb: Option<f32>,
}

fn num(x: f32) -> String {
    if (x - x.round()).abs() < 0.05 {
        format!("{}", x.round() as i64)
    } else {
        format!("{x:.1}")
    }
}

/// `format_demographics`: only the values that exist, in this order.
pub fn demographic_facts(d: &Demographics) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(a) = d.age.filter(|&a| a > 0) {
        out.push(format!("Age: {a} years old"));
    }
    if let Some(s) = d.sex.as_deref().filter(|s| !s.trim().is_empty()) {
        out.push(format!("Sex: {s}"));
    }
    if let Some(h) = d.height_in.filter(|&h| h > 0.0) {
        out.push(format!("Height: {}'{}\" ({} in)", (h / 12.0).floor() as i64, (h % 12.0).floor() as i64, num(h)));
    }
    if let Some(w) = d.weight_lb.filter(|&w| w > 0.0) {
        out.push(format!("Weight: {} lbs", num(w)));
    }
    out
}

/// A new assessment: six empty sections (next id 7), then Basic
/// Information prefilled, each fact done, the section itself left to do.
pub fn new_assessment(d: &Demographics) -> Board {
    let mut tasks = BTreeMap::new();
    for (i, (title, _)) in SECTIONS.iter().enumerate() {
        let id = i as u32 + 1;
        tasks.insert(id, Task { id, title: title.to_string(), steps: Vec::new(), repeat_count: Some(1), grid: Vec::new(), status: Cell::Todo });
    }
    let mut b = Board { next_id: SECTIONS.len() as u32 + 1, tasks };
    prefill(&mut b, 1, &demographic_facts(d));
    b
}

/// `_inject_steps_into_section`: done facts with the board's global ids,
/// skipping titles already there.
pub fn prefill(b: &mut Board, section: u32, facts: &[String]) {
    for f in facts {
        let id = b.next_id;
        let Some(t) = b.tasks.get_mut(&section) else { return };
        if t.steps.iter().any(|s| &s.title == f) {
            continue;
        }
        t.steps.push(Step { id, title: f.clone() });
        t.grid.push(GridCell { iteration: 1, step_id: id, status: Cell::Done });
        b.next_id += 1;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Todo,
    Partial,
    Done,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub id: u32,
    pub title: &'static str,
    pub description: &'static str,
    pub status: Status,
    /// (title, done), duplicates shown once.
    pub facts: Vec<(String, bool)>,
}

pub fn sections(b: &Board) -> Vec<Section> {
    SECTIONS
        .iter()
        .enumerate()
        .map(|(i, (title, description))| {
            let id = i as u32 + 1;
            let mut facts: Vec<(String, bool)> = Vec::new();
            let mut status = Status::Todo;
            if let Some(t) = b.tasks.get(&id) {
                for s in &t.steps {
                    if !facts.iter().any(|(f, _)| f == &s.title) {
                        facts.push((s.title.clone(), t.cell(1, s.id).is_some_and(|c| c.status == Cell::Done)));
                    }
                }
                if !t.steps.is_empty() {
                    let cells: Vec<_> = t.grid.iter().filter(|c| c.iteration == 1).collect();
                    status = if !cells.is_empty() && cells.iter().all(|c| c.status == Cell::Done) {
                        Status::Done
                    } else if cells.iter().any(|c| c.status == Cell::Done) {
                        Status::Partial
                    } else {
                        Status::Todo
                    };
                } else if t.status == Cell::Done {
                    status = Status::Done;
                }
            }
            Section { id, title, description, status, facts }
        })
        .collect()
}

/// Every section has at least one fact.
pub fn finished(b: &Board) -> bool {
    sections(b).iter().all(|s| !s.facts.is_empty())
}

/// (done sections, partial sections).
pub fn progress(b: &Board) -> (usize, usize) {
    let s = sections(b);
    (s.iter().filter(|x| x.status == Status::Done).count(), s.iter().filter(|x| x.status == Status::Partial).count())
}

/// The assessment as the coach's context gives it; None while no section
/// has a fact.
pub fn markdown(b: &Board) -> Option<String> {
    let secs = sections(b);
    if secs.iter().all(|s| s.facts.is_empty()) {
        return None;
    }
    let done = secs.iter().filter(|s| s.status == Status::Done).count();
    let mut lines = vec![format!("# {LABEL}"), String::new(), format!("**Progress:** {done}/{} sections complete", secs.len()), String::new()];
    for s in secs.iter().filter(|s| !s.facts.is_empty()) {
        let icon = match s.status {
            Status::Done => "✓",
            Status::Partial => "◐",
            Status::Todo => "○",
        };
        lines.push(format!("## {icon} {}", s.title));
        for (f, d) in &s.facts {
            lines.push(format!("- [{}] {f}", if *d { "✓" } else { "○" }));
        }
        lines.push(String::new());
    }
    let remaining: Vec<&Section> = secs.iter().filter(|s| s.status != Status::Done).collect();
    if !remaining.is_empty() {
        lines.push(format!("**Remaining sections ({}):**", remaining.len()));
        for (i, s) in remaining.iter().enumerate() {
            lines.push(format!("- {}{}", s.title, if i == 0 { " ← next" } else { "" }));
        }
        lines.push(String::new());
    }
    Some(lines.join("\n"))
}

/// `validate_command`.
fn validate(command: &str) -> Result<(), String> {
    let parts: Vec<&str> = command.split_whitespace().collect();
    let Some(cmd) = parts.first() else { return Err("Empty command".into()) };
    if !["ls", "add", "done", "undo", "remove"].contains(cmd) {
        return Err(match *cmd {
            "skip" => "Skip is not supported for intake".into(),
            "sub" => "Rename (sub) is not supported for intake".into(),
            other => format!("Unknown command: {other}"),
        });
    }
    for flag in ["--loop", "--steps"] {
        if parts.contains(&flag) {
            return Err(format!("{flag} is not supported for intake"));
        }
    }
    if *cmd == "remove" && !parts.get(1).is_some_and(|s| s.contains(".s")) {
        return Err("Cannot remove sections, only sub-tasks (use <section>.s<n>)".into());
    }
    if *cmd == "add" && !parts.contains(&"--after") {
        return Err("add command requires --after <section_id> or --after <section>.s<n>".into());
    }
    Ok(())
}

/// The first number in a command, optionally with `.sN`: the section it touches.
fn first_number(command: &str) -> Option<u32> {
    let b = command.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            return command[start..i].parse().ok();
        }
        i += 1;
    }
    None
}

/// Run `trainer_intake_command(commands)`. Ok is the tool's output; Err the
/// error of the first command that failed (the commands before it stay
/// applied, as the original).
pub fn command(b: &mut Board, commands: &[String]) -> Result<String, String> {
    let mut outputs: Vec<String> = Vec::new();
    let mut last: Option<u32> = None;
    let mut only_ls = !commands.is_empty();
    for command in commands {
        validate(command).map_err(|e| format!("Invalid command '{command}': {e}"))?;
        let word = command.split_whitespace().next().unwrap_or("");
        only_ls &= word == "ls";
        let fail = |e: String| format!("Failed to execute command '{command}': {e}");
        if word == "add" {
            // `add "<fact>" --after N` appends to section N; `--after N.sM`
            // inserts after fact M (the engine's own step insert).
            let args = shlex(command).map_err(fail)?;
            let after = args.iter().position(|a| a == "--after").and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
            let mut title = None;
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--after" {
                    i += 2;
                    continue;
                }
                if !args[i].starts_with("--") && title.is_none() {
                    title = Some(args[i].clone());
                }
                i += 1;
            }
            let Some(title) = title.filter(|t| !t.trim().is_empty()) else {
                return Err(fail("Error: Title required when adding a step".into()));
            };
            let (section, step) = match after.split_once(".s") {
                Some((s, st)) => (s.trim().parse::<i64>().ok(), Some(st.trim().parse::<i64>().map_err(|_| fail(format!("Error: Invalid step in selector: s{st}")))?)),
                None => (after.trim().parse::<i64>().ok(), None),
            };
            let Some(section) = section else {
                return Err(fail(format!("Error: Invalid task ID in selector: {after}")));
            };
            if !(1..=SECTIONS.len() as i64).contains(&section) {
                return Err(fail(format!("Error: Task {section} not found.")));
            }
            let out = b.add_step(section, &title, step).map_err(fail)?;
            outputs.push(out);
            last = Some(section as u32);
            continue;
        }
        let out = b.run(command).map_err(fail)?;
        if !out.trim().is_empty() {
            outputs.push(out);
        }
        if let Some(n) = first_number(command) {
            last = Some(n);
        }
    }
    // A call that was only listings answers with those listings, once.
    let listing = if only_ls {
        String::new()
    } else {
        match last.filter(|n| b.tasks.contains_key(n)) {
            Some(n) => b.run(&format!("ls --context {n}")).unwrap_or_default(),
            None => b.run("ls").unwrap_or_default(),
        }
    };
    let shown = if only_ls { outputs.join("\n") } else { listing.clone() };
    let mut ids: Vec<u32> = Vec::new();
    for line in shown.lines() {
        let digits: String = line.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && line[digits.len()..].starts_with(char::is_whitespace) {
            if let Ok(n) = digits.parse::<u32>() {
                if !ids.contains(&n) {
                    ids.push(n);
                }
            }
        }
    }
    let mut described = if only_ls { String::new() } else { listing };
    let mut notes = Vec::new();
    for id in ids {
        if let Some((title, desc)) = SECTIONS.get(id as usize - 1).filter(|_| id >= 1) {
            notes.push(format!("\n--- Section {id}: {title} ---"));
            notes.push(format!("Questions to ask: {desc}"));
        }
    }
    if !notes.is_empty() {
        described.push('\n');
        described.push_str(&notes.join("\n"));
    }
    let combined = outputs.join("\n");
    Ok(match (combined.is_empty(), described.is_empty()) {
        (_, true) => combined,
        (true, false) => described,
        (false, false) if only_ls => format!("{combined}{described}"),
        (false, false) => format!("{combined}\n\n{described}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Demographics {
        Demographics { age: Some(35), sex: Some("male".into()), height_in: Some(72.0), weight_lb: Some(180.0) }
    }

    fn cmds(c: &[&str]) -> Vec<String> {
        c.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn prefill_matches_the_original_snapshot() {
        let b = new_assessment(&profile());
        assert_eq!(b.next_id, 11);
        let expanded = b.clone().run("ls --context 1").unwrap();
        assert!(expanded.starts_with(
            "1  Basic Information\n  Loop: 1× iterations\n\n  Iter  | s7: Age: 35 years old   | s8: Sex: male   | s9: Height: 6'0\" (72 in)   | s10: Weight: 180 lbs   |\n  ---------------------------------------------------------------------------------------------------------\n   i1   | ■ done                  | ■ done          | ■ done                     | ■ done                 |\n\n\n2  Fitness Goals\n  Loop: 1× iterations\n\n  Iter  |\n  -------\n   i1   |"
        ), "{expanded}");
        assert_eq!(
            b.clone().run("ls --compact").unwrap(),
            "1  Basic Information  loop 1×  steps[Age: 35 years old, Sex: male, Height: 6'0\" (72 in), Weight: 180 lbs]  progress [■]\n2  Fitness Goals  loop 1×  steps[]  progress [·]\n3  Exercise History & Current Routine  loop 1×  steps[]  progress [·]\n4  Health Considerations & Injuries  loop 1×  steps[]  progress [·]\n5  Lifestyle & Availability  loop 1×  steps[]  progress [·]\n6  Equipment & Environment  loop 1×  steps[]  progress [·]"
        );
        // Section 1 alone does not finish it; the section stays todo itself.
        assert!(!finished(&b));
        assert_eq!(b.tasks[&1].status, Cell::Todo);
        assert_eq!(sections(&b)[0].status, Status::Done);
        // No profile: nothing prefilled.
        assert!(new_assessment(&Demographics::default()).tasks[&1].steps.is_empty());
        // A fact already there is not added again.
        let mut again = b.clone();
        prefill(&mut again, 1, &demographic_facts(&profile()));
        assert_eq!(again, b);
    }

    #[test]
    fn commands_follow_the_original_handler() {
        let mut b = new_assessment(&profile());
        let out = command(&mut b, &cmds(&[r#"add "Height: 6'0, Weight: 185 lbs" --after 1"#])).unwrap();
        assert!(out.starts_with("Added step s11 to task 1: 'Height: 6'0, Weight: 185 lbs'\n\n1  Basic Information"), "{out}");
        assert!(out.contains("--- Section 1: Basic Information ---\nQuestions to ask: Collect basic body metrics"));
        assert!(out.contains("--- Section 2: Fitness Goals ---"));
        assert!(!out.contains("--- Section 3:"));
        // The prefilled section was all done, so the new fact is done too.
        assert_eq!(b.tasks[&1].cell(1, 11).unwrap().status, Cell::Done);
        let out = command(&mut b, &cmds(&[r#"add "Strength + hypertrophy focus" --after 2"#])).unwrap();
        assert!(out.starts_with("Added step s1 to task 2: 'Strength + hypertrophy focus'"));
        assert_eq!(b.tasks[&2].cell(1, 1).unwrap().status, Cell::Todo);
        command(&mut b, &cmds(&[r#"add "Left knee ACL tear 2019" --after 4"#, r#"add "Right shoulder impingement" --after 4.s1"#])).unwrap();
        assert_eq!(b.tasks[&4].steps.len(), 2);
        let out = command(&mut b, &cmds(&["done 4.s2", "undo 4.s2", "done 2"])).unwrap();
        assert!(out.starts_with("Marked done: 4.s2 (open iterations only)\nMarked todo: 4.s2 (open iterations only)\nMarked done: 2 (open iterations only)\n\n1  Basic Information"), "{out}");
        command(&mut b, &cmds(&["remove 4.s2"])).unwrap();
        assert_eq!(b.tasks[&4].steps.len(), 1);
        // Rejections, in the original's words, stop the batch.
        for (c, e) in [
            ("skip 1", "Invalid command 'skip 1': Skip is not supported for intake"),
            ("sub 1 \"x\"", "Invalid command 'sub 1 \"x\"': Rename (sub) is not supported for intake"),
            ("frob 1", "Invalid command 'frob 1': Unknown command: frob"),
            ("add \"x\" --after 1 --loop 2", "Invalid command 'add \"x\" --after 1 --loop 2': --loop is not supported for intake"),
            ("remove 4", "Invalid command 'remove 4': Cannot remove sections, only sub-tasks (use <section>.s<n>)"),
            ("add \"x\"", "Invalid command 'add \"x\"': add command requires --after <section_id> or --after <section>.s<n>"),
            ("", "Invalid command '': Empty command"),
        ] {
            assert_eq!(command(&mut b.clone(), &cmds(&[c])), Err(e.to_string()), "{c}");
        }
        // Earlier commands in a failed batch stay applied.
        let mut c = b.clone();
        assert!(command(&mut c, &cmds(&[r#"add "3 days a week" --after 5"#, "skip 5"])).is_err());
        assert_eq!(c.tasks[&5].steps.len(), 1);
        // An engine error reaches the model.
        assert_eq!(command(&mut c, &cmds(&["remove 4.s9"])), Err("Failed to execute command 'remove 4.s9': Error: Step 9 not found.".into()));
        assert!(command(&mut c, &cmds(&[r#"add "x" --after 9"#])).unwrap_err().contains("Task 9 not found"));
    }

    #[test]
    fn ls_is_printed_once_with_every_section_described() {
        let mut b = new_assessment(&profile());
        let out = command(&mut b, &cmds(&["ls"])).unwrap();
        assert_eq!(out.matches("1  Basic Information").count(), 1);
        for (i, (t, _)) in SECTIONS.iter().enumerate() {
            assert!(out.contains(&format!("--- Section {}: {t} ---", i + 1)));
        }
    }

    #[test]
    fn finished_and_markdown() {
        let mut b = new_assessment(&Demographics::default());
        assert_eq!(markdown(&b), None);
        command(&mut b, &cmds(&[r#"add "Age: 40" --after 1"#, r#"add "Lose fat" --after 2"#, "done 1"])).unwrap();
        assert_eq!(
            markdown(&b).unwrap(),
            "# Training Assessment\n\n**Progress:** 1/6 sections complete\n\n## ✓ Basic Information\n- [✓] Age: 40\n\n## ○ Fitness Goals\n- [○] Lose fat\n\n**Remaining sections (5):**\n- Fitness Goals ← next\n- Exercise History & Current Routine\n- Health Considerations & Injuries\n- Lifestyle & Availability\n- Equipment & Environment\n"
        );
        for s in 3..=6 {
            command(&mut b, &cmds(&[&format!("add \"fact {s}\" --after {s}")])).unwrap();
        }
        assert!(finished(&b));
        assert_eq!(progress(&b), (1, 0));
    }
}
