//! Moving a first-version install over (same package: its folder
//! /data/trainer/, read through `Store::first_version`). The first version kept `profile.json`, `plan.json`,
//! `live.json` (a workout in progress), `history.jsonl` and `voice/` (one
//! clip per coach line).
//!
//! - The profile becomes done facts in the intake (goal, experience,
//!   limits, schedule, equipment, notes), so nobody is sent through questions
//!   they already answered; units carry over.
//! - Every logged set in the history (and in a workout left in progress)
//!   becomes an entry, so "last time" and records work on day one.
//! - The plan (and the one in progress, with its marks) becomes a grid plan.
//! - The voice cache is deleted first: it frees the quota and the files the
//!   new layout needs (storage.rs).
//!
//! It runs once: the new state file, written last, says it is done; a run
//! cut short is done again from the old files, which go only after that.
use crate::clock::Clock;
use crate::data::{Plan, State, Units};
use crate::engine::{intake, Board};
use crate::entries::{self, Entry, Source};
use crate::model;
use crate::storage::{self, Store};

const OLD: [&str; 4] = ["profile.json", "plan.json", "live.json", "history.jsonl"];

pub fn run(store: &Store, clock: &Clock) {
    let old = store.first_version();
    if store.exists(storage::STATE) {
        // Done before; anything left from a cut-short clean-up goes now.
        if old.dir.exists() {
            let _ = std::fs::remove_dir_all(&old.dir);
        }
        return;
    }
    if !OLD.iter().any(|f| old.exists(f)) && !old.exists("voice") {
        return;
    }
    old.remove("voice");
    let profile: Option<model::Profile> = old.read_json("profile.json");
    let plan: Option<model::Plan> = old.read_json("plan.json");
    let live: Option<LiveIn> = old.read_json("live.json");
    let history: Vec<model::SessionLog> = std::fs::read_to_string(old.path("history.jsonl")).map(|t| crate::history::parse(&t)).unwrap_or_default();

    let mut state = State::default();
    let mut next = 1u64;
    let mut id = || {
        next += 1;
        next - 1
    };
    if let Some(p) = &profile {
        state.profile.units = match p.units {
            model::Units::Lb => Units::Lb,
            model::Units::Kg => Units::Kg,
        };
        state.intake = intake::new_assessment(&state.profile.demographics());
        for (section, facts) in profile_facts(p) {
            intake::prefill(&mut state.intake, section, &facts);
        }
    }
    let weight = state.profile.weight_kg();
    let mut entries: Vec<Entry> = Vec::new();
    for s in &history {
        for set in &s.sets {
            if let Some(e) = set_entry(set, s.units, weight) {
                entries.push(Entry { id: id(), ..e });
            }
        }
    }
    let mut plans: Vec<Plan> = Vec::new();
    if let Some(p) = &plan {
        plans.push(convert(p, &format!("w{}", id()), None));
    }
    if let Some(l) = &live {
        let sets: Vec<model::SetLog> = serde_json::from_value(l.session.get("sets").cloned().unwrap_or_default()).unwrap_or_default();
        let units = profile.as_ref().map_or(model::Units::Lb, |p| p.units);
        for set in &sets {
            if let Some(e) = set_entry(set, units, weight) {
                entries.push(Entry { id: id(), ..e });
            }
        }
        let converted = convert(&l.plan, &format!("w{}", id()), Some(&sets));
        // The same plan as plan.json, now with its progress: keep one.
        plans.retain(|p| !(p.name == converted.name && p.created == converted.created));
        plans.push(converted);
    }
    entries.sort_by_key(|e| e.at);
    plans.sort_by_key(|p| p.created);
    state.next_id = next;
    state.migrated = true;

    // Entries and plans first, the state last (it marks the move done).
    let ok = store.write_lines(storage::ENTRIES, &entries).is_ok()
        && store.write_json(storage::PLANS, &serde_json::json!({"v": storage::SCHEMA, "plans": []})).is_ok()
        && store.write_json(storage::TODAY, &serde_json::json!({"v": storage::SCHEMA, "plans": plans})).is_ok()
        && store.write_json(storage::STATE, &state).is_ok();
    if ok {
        let _ = std::fs::remove_dir_all(&old.dir);
        let _ = clock;
    } else {
        eprintln!("trainer: could not move the first version's files over; tried again next start");
        store.remove(storage::STATE);
    }
}

#[derive(serde::Deserialize)]
struct LiveIn {
    plan: model::Plan,
    session: serde_json::Value,
}

/// The first version's profile as intake facts: (section, facts).
pub fn profile_facts(p: &model::Profile) -> Vec<(u32, Vec<String>)> {
    let mut out = vec![(2, vec![format!("Goal: {}", p.goal.label())])];
    out.push((3, vec![format!("Experience: {}", p.experience.label()), format!("Trains {} days a week", p.days_per_week)]));
    if !p.limits.is_empty() {
        out.push((4, vec![format!("Go easy on: {}", p.limits.iter().map(|l| l.label()).collect::<Vec<_>>().join(", "))]));
    }
    out.push((5, vec![format!("Sessions of about {} minutes, {} days a week", p.minutes, p.days_per_week)]));
    out.push((6, vec![format!("Equipment: {}", p.equipment.iter().map(|e| e.label()).collect::<Vec<_>>().join(", "))]));
    if !p.notes.trim().is_empty() {
        out[0].1.push(format!("Notes: {}", p.notes.trim()));
    }
    out
}

fn num(x: f32) -> String {
    if (x - x.round()).abs() < 0.05 {
        format!("{}", x.round() as i64)
    } else {
        format!("{x:.1}")
    }
}

/// One logged set as an entry (skipped sets are not entries).
fn set_entry(set: &model::SetLog, units: model::Units, weight_kg: f32) -> Option<Entry> {
    if set.skipped {
        return None;
    }
    let what = match (set.reps, set.secs) {
        (Some(r), _) => format!("{r} reps"),
        (None, Some(s)) => format!("{s} seconds"),
        (None, None) => set.target.label(),
    };
    let load = set.load.map(|l| format!(" at {} {}", num(l), units.word())).unwrap_or_default();
    let text = format!("{} set {}: {what}{load}", set.name, set.set);
    let est = entries::estimate(&text, weight_kg);
    Some(Entry {
        v: storage::SCHEMA,
        id: 0,
        at: set.at_ms as i64,
        plan: None,
        sel: None,
        label: match set.reps {
            Some(r) => format!("{r} {}", set.name),
            None => set.name.clone(),
        },
        name: set.name.clone(),
        kcal: est.kcal,
        min: est.min,
        km: est.km,
        steps: est.steps,
        hr: est.hr,
        intensity: est.intensity,
        title: est.title,
        reps: set.reps.map(u32::from),
        secs: set.secs.map(u32::from),
        load: set.load,
        source: Source::Migrated,
        text,
    })
}

/// A work label the new plans read: "Goblet squat 8-10 reps", "Plank [45s]".
fn step_name(e: &model::Exercise) -> String {
    match e.work {
        model::Work::Time { secs } => format!("{} [{secs}s]", e.name),
        model::Work::Reps { min, max } if min == max => format!("{} x{max}", e.name),
        model::Work::Reps { min, max } => format!("{} {min}-{max} reps", e.name),
    }
}

/// The first version's plan as a grid: straight sets become one task per
/// exercise looped by its sets; a superset or circuit one task with a step
/// per exercise looped by its rounds; warm-up and cool-down moves simple
/// tasks. `sets` marks the cells a workout in progress had done or skipped.
pub fn convert(p: &model::Plan, id: &str, sets: Option<&[model::SetLog]>) -> Plan {
    let mut b = Board::default();
    // (block, exercise) -> (task id, step id or 0 for a task of its own)
    let mut at: Vec<((usize, usize), (u32, u32))> = Vec::new();
    for (bi, block) in p.blocks.iter().enumerate() {
        match block.kind {
            model::BlockKind::Superset | model::BlockKind::Circuit if block.exercises.len() > 1 => {
                let mut steps: Vec<String> = block.exercises.iter().map(step_name).collect();
                if block.round_rest_secs > 0 {
                    steps.push(format!("Rest {}s", block.round_rest_secs));
                }
                let t = b.add_task(&block.name, Some(steps), Some(block.rounds.max(1) as u32), None).unwrap_or(0);
                for ei in 0..block.exercises.len() {
                    at.push(((bi, ei), (t, ei as u32 + 1)));
                }
            }
            _ => {
                for (ei, e) in block.exercises.iter().enumerate() {
                    let sets = e.sets.max(1);
                    let t = if sets <= 1 && matches!(block.kind, model::BlockKind::Warmup | model::BlockKind::Cooldown) {
                        b.add_task(&step_name(e), None, None, None).unwrap_or(0)
                    } else {
                        b.add_task(&step_name(e), None, Some(sets as u32), None).unwrap_or(0)
                    };
                    at.push(((bi, ei), (t, 0)));
                }
            }
        }
    }
    for s in sets.unwrap_or(&[]) {
        let Some(&(_, (task, step))) = at.iter().find(|(k, _)| *k == (s.block, s.exercise)) else { continue };
        let word = if s.skipped { "skip" } else { "done" };
        let looped = b.tasks.get(&task).is_some_and(|t| t.is_looped());
        let sel = match (looped, step) {
            (false, _) => format!("{task}"),
            (true, 0) => format!("{task}.i{}", s.set),
            (true, st) => format!("{task}.i{}.s{st}", s.set),
        };
        let _ = b.run(&format!("{word} {sel}"));
    }
    let created = p.created_ms as i64;
    let updated = sets.and_then(|s| s.iter().map(|x| x.at_ms as i64).max()).unwrap_or(created);
    Plan { v: storage::SCHEMA, id: id.into(), name: p.title.clone(), created, updated, board: b }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::tests::clock;
    use crate::data::Data;
    use crate::model::{Ask, Block, BlockKind, Equipment, Exercise, Focus, Goal, Limit, SessionLog, SetLog, Source as PlanSource, Work};

    fn old_plan(created_ms: u64) -> model::Plan {
        let ex = |name: &str, sets, work, load| Exercise { name: name.into(), key: None, sets, work, load, per_side: false, rest_secs: 60, cue: String::new(), rpe: None };
        model::Plan {
            id: "p1".into(),
            title: "Legs and Core".into(),
            summary: "Squats first.".into(),
            minutes: 30,
            intensity: 3,
            blocks: vec![
                Block { name: "Warm-up".into(), kind: BlockKind::Warmup, rounds: 1, round_rest_secs: 0, exercises: vec![ex("March in place", 1, Work::Time { secs: 60 }, None)] },
                Block { name: "Main".into(), kind: BlockKind::Straight, rounds: 1, round_rest_secs: 0, exercises: vec![ex("Goblet squat", 3, Work::Reps { min: 8, max: 10 }, Some(35.0))] },
                Block {
                    name: "Core circuit".into(),
                    kind: BlockKind::Circuit,
                    rounds: 2,
                    round_rest_secs: 45,
                    exercises: vec![ex("Plank", 1, Work::Time { secs: 30 }, None), ex("Dead bug", 1, Work::Reps { min: 10, max: 10 }, None)],
                },
            ],
            source: PlanSource::Local,
            created_ms,
            ask: Ask::default(),
        }
    }

    fn set(block: usize, exercise: usize, name: &str, set: u8, reps: Option<u16>, load: Option<f32>, at_ms: u64) -> SetLog {
        SetLog { block, exercise, name: name.into(), set, target: Work::Reps { min: 8, max: 10 }, reps, secs: None, load, skipped: false, at_ms }
    }

    /// The first version's own writers make the files.
    fn first_version_files(dir: &std::path::Path, now_ms: u64) {
        std::fs::create_dir_all(dir.join("voice")).unwrap();
        for i in 0..5 {
            std::fs::write(dir.join("voice").join(format!("clip{i}")), vec![0u8; 2000]).unwrap();
        }
        let profile = model::Profile {
            goal: Goal::Muscle,
            equipment: vec![Equipment::Dumbbells, Equipment::Bench],
            minutes: 45,
            days_per_week: 4,
            limits: vec![Limit::Knees],
            units: model::Units::Kg,
            notes: "Half marathon in May".into(),
            ..model::Profile::default()
        };
        std::fs::write(dir.join("profile.json"), serde_json::to_vec(&profile).unwrap()).unwrap();
        let plan = old_plan(now_ms - 3_600_000);
        std::fs::write(dir.join("plan.json"), serde_json::to_vec(&plan).unwrap()).unwrap();
        let log = SessionLog {
            plan_id: "p0".into(),
            title: "Upper".into(),
            focus: Focus::Upper,
            started_ms: now_ms - 3 * 86_400_000,
            ended_ms: now_ms - 3 * 86_400_000 + 1_800_000,
            sets: vec![set(0, 0, "Goblet squat", 1, Some(10), Some(30.0), now_ms - 3 * 86_400_000), set(0, 0, "Goblet squat", 2, Some(9), Some(30.0), now_ms - 3 * 86_400_000 + 120_000)],
            efforts: vec![],
            completed: true,
            units: model::Units::Kg,
            debrief: None,
        };
        std::fs::write(dir.join("history.jsonl"), crate::history::line(&log) + "\n").unwrap();
        // A workout in progress, as the first version's session snapshot wrote it.
        let session = crate::session::Session::new(plan.clone(), now_ms - 600_000);
        let mut snap = session.snapshot();
        snap["sets"] = serde_json::to_value(vec![set(1, 0, "Goblet squat", 1, Some(10), Some(35.0), now_ms - 300_000)]).unwrap();
        std::fs::write(dir.join("live.json"), serde_json::to_vec(&serde_json::json!({"plan": plan, "session": snap})).unwrap()).unwrap();
    }

    #[test]
    fn a_first_version_install_moves_over_once() {
        let c = clock();
        let dir = storage::temp_dir("migrate");
        // (the first version's folder, /data/trainer/; the new files sit directly in /data)
        first_version_files(&dir.join("trainer"), c.utc_ms as u64);
        let d = Data::open(Store::named(dir.clone(), "trainer".into()), &c);
        assert!(d.state.migrated);
        assert_eq!(d.state.profile.units, Units::Kg);
        // Old files and the voice cache are gone; only the new layout is left.
        assert!(d.store.others(&[storage::STATE, storage::TODAY, storage::PLANS, storage::ENTRIES, storage::CHAT]).is_empty(), "{:?}", d.store.others(&[]));
        assert!(!dir.join("trainer").exists(), "the first version's folder is gone once moved over");
        // Profile facts prefill the intake, marked done.
        let secs = intake::sections(&d.state.intake);
        assert_eq!(secs[1].facts[0], ("Goal: Build muscle".into(), true));
        assert!(secs[1].facts.iter().any(|(f, _)| f == "Notes: Half marathon in May"));
        assert!(secs[3].facts[0].0.contains("Knees"));
        assert!(secs[5].facts[0].0.contains("Dumbbells, Bench"));
        assert!(!intake::finished(&d.state.intake), "Basic Information still needs a fact");
        // History and the workout in progress become entries.
        assert_eq!(d.entries.len(), 3);
        assert_eq!(d.entries[0].text, "Goblet squat set 1: 10 reps at 30 kg");
        assert_eq!(d.entries[2].load, Some(35.0));
        assert!(d.entries.iter().all(|e| e.source == Source::Migrated && e.kcal.is_some()));
        // The plan is converted once, with the in-progress set marked done.
        assert_eq!(d.plans.len(), 1);
        let b = &d.plans[0].board;
        assert_eq!(b.tasks[&1].title, "March in place [60s]");
        assert_eq!(b.tasks[&2].title, "Goblet squat 8-10 reps");
        assert_eq!(b.tasks[&2].progress(), "[■··]");
        assert_eq!(b.tasks[&3].steps.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Plank [30s]", "Dead bug x10", "Rest 45s"]);
        assert!(d.today_plan(&c).is_some());
        // A second open changes nothing.
        let again = Data::open(Store::named(dir.clone(), "trainer".into()), &c);
        assert_eq!(again.entries.len(), 3);
        assert_eq!(again.plans.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
