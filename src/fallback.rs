//! The scripted coach, used only when no live call is possible (the
//! companion cannot be reached, or the person chose it after a failed start)
//! and while a dropped call rejoins. It has no ears: it walks the plan's
//! grid in order, says what is next, runs rest steps on the timer by itself
//! and waits for Done or Skip on the screen for everything else. Its words
//! and tones are the first version's cues (coach.rs); nothing here is ever
//! used while a live call is up.
use crate::coach::Tone;
use crate::data::Data;
use crate::engine::{names, Board, Cell};
use crate::timer::Timers;

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub text: String,
    pub tone: Option<Tone>,
}

/// What the scripted coach wants done.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Say(Cue),
    /// Start a timer now (a rest step).
    Start { label: String, secs: u32 },
    /// Set a timer at its full length, paused: the person taps Start (timed work).
    Arm { label: String, secs: u32 },
    /// Mark a cell (a rest step whose timer ran out).
    Mark { selector: String, status: Cell },
}

fn say(text: &str, tone: Option<Tone>) -> Act {
    Act::Say(Cue { text: text.into(), tone })
}

const LAST_SET: [&str; 3] = ["Last set. Make it count.", "Last set. Finish strong.", "Last set. Everything you've got."];
const FINISHED: [&str; 3] = ["That's the workout. Great work today.", "And that's a wrap. Strong session today.", "All done. That was a solid workout."];
const PRAISE: [&str; 3] = ["Logged. Nice work.", "Logged. Strong set.", "Logged. Good one."];

/// One cell of the plan, as the scripted coach reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub task: u32,
    pub iteration: u32,
    pub step: u32,
    pub title: String,
    pub of: u32,
}

impl Spot {
    pub fn selector(&self, board: &Board) -> String {
        let t = &board.tasks[&self.task];
        if !t.is_looped() {
            format!("{}", self.task)
        } else if t.steps.len() <= 1 {
            format!("{}.i{}", self.task, self.iteration)
        } else {
            format!("{}.i{}.s{}", self.task, self.iteration, self.step)
        }
    }
}

/// The open cell to do next: the first one after the furthest marked cell,
/// else the first open cell. Cells the coach passed by unmarked (a warm-up it
/// never ticked, the rest it ran on a timer) stay open in the board, as the
/// original's engine keeps them, but no longer hold "Next" behind the set the
/// person is on. Marked in order, as the scripted coach marks, this is the
/// first open cell.
pub fn next(board: &Board) -> Option<Spot> {
    let mut cells: Vec<(u32, u32, u32, Cell)> = Vec::new();
    for t in board.tasks.values() {
        if t.is_looped() {
            for i in 1..=t.rounds() {
                for s in &t.steps {
                    if let Some(c) = t.cell(i, s.id) {
                        cells.push((t.id, i, s.id, c.status));
                    }
                }
            }
        } else {
            cells.push((t.id, 0, 0, t.status));
        }
    }
    let open = |c: &&(u32, u32, u32, Cell)| c.3 == Cell::Todo;
    let after = cells.iter().rposition(|c| c.3 != Cell::Todo).map_or(0, |k| k + 1);
    let &(task, iteration, step, _) = cells[after..].iter().find(open).or_else(|| cells.iter().find(open))?;
    let t = &board.tasks[&task];
    let title = t.step(step).map_or_else(|| t.title.clone(), |s| s.title.clone());
    Some(Spot { task, iteration, step, title, of: t.rounds() })
}

#[derive(Debug, Default)]
pub struct Scripted {
    turn: usize,
    /// The rest cell the running timer belongs to.
    resting: Option<String>,
    /// Timed work armed on the timer.
    timed: bool,
}

impl Scripted {
    /// Say what is next, and start a rest at once.
    pub fn next_up(&mut self, board: &Board) -> Vec<Act> {
        self.resting = None;
        self.timed = false;
        let Some(spot) = next(board) else {
            self.turn += 1;
            return vec![say(FINISHED[self.turn % 3], Some(Tone::Finish))];
        };
        let r = names::read(&spot.title);
        if r.rest {
            let secs = r.secs.unwrap_or(60);
            self.resting = Some(spot.selector(board));
            return vec![Act::Start { label: "Rest".into(), secs }, say(&format!("Rest {secs} seconds."), None)];
        }
        let set = if spot.of > 1 { format!(", set {} of {}", spot.iteration, spot.of) } else { String::new() };
        let mut out = Vec::new();
        if spot.of > 1 && spot.iteration == spot.of {
            self.turn += 1;
            out.push(say(LAST_SET[self.turn % 3], None));
        }
        match r.secs {
            Some(secs) => {
                self.timed = true;
                out.push(Act::Arm { label: short(&spot.title), secs });
                out.push(say(&format!("Next: {}{set}. Tap Start when you're ready.", spot.title), Some(Tone::Go)));
            }
            None => out.push(say(&format!("Next: {}{set}. Tap Done when you finish.", spot.title), Some(Tone::Go))),
        }
        out
    }

    /// A Done was tapped (the cell is already marked and logged).
    pub fn done(&mut self, board: &Board) -> Vec<Act> {
        self.turn += 1;
        let mut out = vec![say(PRAISE[self.turn % 3], Some(Tone::Done))];
        out.extend(self.next_up(board));
        out
    }

    pub fn skipped(&mut self, board: &Board) -> Vec<Act> {
        let mut out = vec![say("Skipped.", None)];
        out.extend(self.next_up(board));
        out
    }

    /// The timer reached zero.
    pub fn timer_finished(&mut self, board: &Board) -> Vec<Act> {
        if let Some(sel) = self.resting.take() {
            let mut b = board.clone();
            let _ = b.run(&format!("done {sel}"));
            let mut out = vec![Act::Mark { selector: sel, status: Cell::Done }, say("Rest over.", Some(Tone::Done))];
            out.extend(self.next_up(&b));
            return out;
        }
        if self.timed {
            self.timed = false;
            return vec![say("Time. Tap Done to log it.", Some(Tone::Done))];
        }
        vec![say("Time.", Some(Tone::Done))]
    }
}

/// A timer label under 20 characters.
fn short(title: &str) -> String {
    let t = title.split('[').next().unwrap_or(title).trim();
    t.chars().take(19).collect()
}

/// Every line the scripted coach can say for this plan, for the voice
/// cache to render while the Mac is still reachable.
pub fn lines(board: &Board) -> Vec<String> {
    let mut out: Vec<String> = LAST_SET.iter().chain(FINISHED.iter()).chain(PRAISE.iter()).map(|s| s.to_string()).collect();
    out.extend(["Skipped.", "Rest over.", "Time. Tap Done to log it.", "Time."].map(String::from));
    for t in board.tasks.values() {
        let titles: Vec<String> = if t.steps.is_empty() { vec![t.title.clone()] } else { t.steps.iter().map(|s| s.title.clone()).collect() };
        for title in titles {
            let r = names::read(&title);
            if r.rest {
                out.push(format!("Rest {} seconds.", r.secs.unwrap_or(60)));
                continue;
            }
            for i in 1..=t.rounds().max(1) {
                let set = if t.rounds() > 1 { format!(", set {i} of {}", t.rounds()) } else { String::new() };
                out.push(if r.secs.is_some() { format!("Next: {title}{set}. Tap Start when you're ready.") } else { format!("Next: {title}{set}. Tap Done when you finish.") });
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|l| seen.insert(l.clone()));
    out
}

/// A plan for the scripted coach when there is none today: the first
/// version's offline planner, its output turned into engine commands.
pub fn offline_plan(data: &mut Data, clock: &crate::clock::Clock) -> String {
    let profile = crate::model::Profile::default();
    let plan = crate::planner::local(&profile, &crate::model::Ask::default(), &[], clock.utc_ms.max(0) as u64, clock.utc_ms as u64);
    let grid = crate::migrate::convert(&plan, "", None);
    data.add_plan(&grid.name, grid.board, clock)
}

/// Apply the acts that touch state (timers, marks); the rest are for the UI.
pub fn apply(acts: &[Act], board: &mut Board, timers: &mut Timers, now_ms: i64) {
    for a in acts {
        match a {
            Act::Start { label, secs } => {
                timers.start(label, "", *secs as f64, now_ms);
            }
            Act::Arm { label, secs } => {
                timers.start(label, "", *secs as f64, now_ms);
                timers.pause(now_ms);
            }
            Act::Mark { selector, status } => {
                let word = match status {
                    Cell::Done => "done",
                    Cell::Skipped => "skip",
                    Cell::Todo => "undo",
                };
                let _ = board.run(&format!("{word} {selector}"));
            }
            Act::Say(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_the_grid_rests_by_itself_and_waits_for_touch() {
        let mut b = Board::default();
        for c in [r#"add "Goblet Squat x10" --loop 2"#, r#"add "Circuit" --steps "Plank [30s]" "Rest 45s" --loop 1"#] {
            b.run(c).unwrap();
        }
        let mut s = Scripted::default();
        let mut timers = Timers::default();
        let acts = s.next_up(&b);
        assert_eq!(acts, vec![say("Next: Goblet Squat x10, set 1 of 2. Tap Done when you finish.", Some(Tone::Go))]);
        b.run("done 1.i1").unwrap();
        let acts = s.done(&b);
        assert!(matches!(&acts[1], Act::Say(c) if c.text.starts_with("Last set")));
        b.run("done 1.i2").unwrap();
        let acts = s.done(&b);
        assert!(acts.contains(&Act::Arm { label: "Plank".into(), secs: 30 }));
        fallback_apply(&acts, &mut b, &mut timers);
        assert!(!timers.current.as_ref().unwrap().running());
        b.run("done 2.i1.s1").unwrap();
        let acts = s.done(&b);
        assert!(acts.contains(&Act::Start { label: "Rest".into(), secs: 45 }));
        fallback_apply(&acts, &mut b, &mut timers);
        let acts = s.timer_finished(&b);
        assert_eq!(acts[0], Act::Mark { selector: "2.i1.s2".into(), status: Cell::Done });
        fallback_apply(&acts, &mut b, &mut timers);
        assert!(b.complete());
        assert!(matches!(acts.last(), Some(Act::Say(c)) if c.tone == Some(Tone::Finish)));
        let l = lines(&b);
        assert!(l.contains(&"Next: Goblet Squat x10, set 2 of 2. Tap Done when you finish.".to_string()));
        assert!(l.contains(&"Rest 45 seconds.".to_string()));
    }

    fn fallback_apply(acts: &[Act], b: &mut Board, t: &mut Timers) {
        apply(acts, b, t, 0);
    }
}
