//! The tools against the original's recorded responses and result strings.
use super::*;
use crate::clock::tests::clock;
use crate::data::tests::open;
use crate::data::Data;
use serde_json::Value;

struct World {
    data: Data,
    clock: Clock,
    timers: Timers,
    tally: Tally,
}

impl World {
    fn new(tag: &str) -> World {
        World { data: open(tag), clock: clock(), timers: Timers::default(), tally: Tally::default() }
    }
    fn call(&mut self, name: &str, args: Value) -> Outcome {
        self.call_text(name, &args.to_string(), Mode::Call)
    }
    fn call_text(&mut self, name: &str, args: &str, mode: Mode) -> Outcome {
        let mut cx = Ctx { data: &mut self.data, clock: &self.clock, timers: &mut self.timers, tally: &mut self.tally };
        run(name, args, mode, &mut cx)
    }
    /// The JSON part of a data tool's output (before the footer).
    fn json(&mut self, name: &str, args: Value) -> Value {
        let o = self.call(name, args);
        assert!(o.reply, "{name} must make the coach speak");
        let out = o.output.unwrap();
        let body = out.split("\n\n---\nHARD RULE").next().unwrap();
        assert!(out.contains("HARD RULE: Today is 2027-01-01 (Friday)."), "{name} lacks the footer");
        serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"))
    }
    fn output(&mut self, args: Value) -> String {
        let v = self.json(WORKOUT_COMMAND, args);
        assert_eq!(v["success"], true, "{v}");
        v["output"].as_str().unwrap().to_string()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data.store.dir);
    }
}

fn goblet(w: &mut World) -> String {
    let v = w.json(
        CREATE_WORKOUT,
        json!({"workout_name": "Full Body", "commands": [
            "add \"Warm up: Bike 5 min [300s]\"",
            "add \"Goblet Squat 3x10\" --loop 3",
            "add \"Push/Pull Superset\" --steps \"Push-ups x12\" \"DB Row x10/side\" \"Rest 60s\" --loop 3",
            "add \"Plank [45s]\" --loop 2",
            "add \"Cooldown stretch\""
        ]}),
    );
    assert_eq!(v["success"], true);
    assert_eq!(
        v["tasks_summary"],
        "1  Warm up: Bike 5 min [300s]  [·]\n2  Goblet Squat 3x10  loop 3×  steps[Goblet Squat 3x10]  progress [···]\n3  Push/Pull Superset  loop 3×  steps[Push-ups x12, DB Row x10/side, Rest 60s]  progress [···]\n4  Plank [45s]  loop 2×  steps[Plank [45s]]  progress [··]\n5  Cooldown stretch  [·]"
    );
    v["workout_id"].as_str().unwrap().to_string()
}

const DONE_2_I1: &str = "Marked done: 2.i1

1  Warm up: Bike 5 min [300s]  [✓]

2  Goblet Squat 3x10
  Loop: 3× iterations

  Iter  | s1: Goblet Squat 3x10   |
  ---------------------------------
   i1   | ■ done                  |
   i2   | · todo                  |
   i3   | · todo                  |


3  Push/Pull Superset
  Loop: 3× iterations

  Iter  | s1: Push-ups x12   | s2: DB Row x10/side   | s3: Rest 60s    |
  ----------------------------------------------------------------------
   i1   | · todo             | · todo                | · todo          |
   i2   | · todo             | · todo                | · todo          |
   i3   | · todo             | · todo                | · todo          |


... (2 tasks hidden)";

const SKIP_5_DONE_6: &str = "Marked skipped: 5 (open iterations only)
Marked done: 6

... (4 tasks hidden)


5  Farmer Carry 40m
  Loop: 2× iterations

  Iter  | s1: Farmer Carry 40m   |
  --------------------------------
   i1   | ⦸ skipped              |
   i2   | ⦸ skipped              |

6  Cooldown stretch  [✓]";

#[test]
fn workout_command_matches_the_recorded_responses() {
    let mut w = World::new("wc");
    let v = w.json(WORKOUT_COMMAND, json!({"commands": ["ls"]}));
    assert_eq!(v["error"], "No workouts found. Create a workout first using create_workout.");
    goblet(&mut w);
    assert_eq!(w.output(json!({"commands": ["done 1"]})).lines().next(), Some("Marked done: 1"));
    assert_eq!(w.output(json!({"commands": ["done 2.i1"]})), DONE_2_I1);
    let two = w.output(json!({"commands": ["done 3.i1.s1", "done 3.i1.s2"]}));
    assert!(two.starts_with("Marked done: 3.i1.s1\nMarked done: 3.i1.s2\n\n... (1 tasks hidden)\n\n\n2  Goblet Squat 3x10"), "{two}");
    let swap = w.output(json!({"commands": ["sub 4 \"Side Plank [30s]\"", "add \"Farmer Carry 40m\" --loop 2 --after 4"]}));
    assert!(swap.starts_with("Renamed task 4: 'Plank [45s]' → 'Side Plank [30s]'\nAdded task 5: Farmer Carry 40m\n\n... (3 tasks hidden)"), "{swap}");
    assert!(swap.contains("\n6  Cooldown stretch  [·]"));
    assert_eq!(w.output(json!({"commands": ["skip 5", "done 6"]})), SKIP_5_DONE_6);
}

#[test]
fn workout_command_fixes_the_listed_defects() {
    let mut w = World::new("wc-fix");
    let id = goblet(&mut w);
    // A wrong selector is an error the model sees, and nothing of the call is applied.
    let v = w.json(WORKOUT_COMMAND, json!({"commands": ["done 1", "done 99"]}));
    assert_eq!(v["success"], false);
    assert_eq!(v["error"], "Failed to execute command 'done 99': Error: Task 99 not found. No command in this call was applied.");
    assert_eq!(w.data.plan(&id).unwrap().board.tasks[&1].status, engine::Cell::Todo);
    // A plain list is answered once.
    let ls = w.output(json!({"commands": ["ls"]}));
    assert_eq!(ls.matches("2  Goblet Squat 3x10").count(), 1);
    let compact = w.output(json!({"commands": ["ls --compact"]}));
    assert!(!compact.contains("Iter  |"), "{compact}");
    // Insert at the start works.
    let first = w.output(json!({"commands": ["add \"Jumping jacks [60s]\" --after 0"]}));
    assert!(first.starts_with("Added task 1: Jumping jacks [60s]\n\n1  Jumping jacks [60s]  [·]"), "{first}");
    // A failed create leaves nothing behind.
    let before = w.data.plans.len();
    let v = w.json(CREATE_WORKOUT, json!({"workout_name": "Bad", "commands": ["add \"A\"", "add \"B\" --after 9"]}));
    assert_eq!(v["success"], false);
    assert!(v["error"].as_str().unwrap().starts_with("Failed to execute command 'add \"B\" --after 9': Error: Task 9 not found"));
    assert_eq!(w.data.plans.len(), before);
    assert_eq!(w.json(CREATE_WORKOUT, json!({"workout_name": "Empty", "commands": []}))["success"], false);
}

#[test]
fn done_with_a_description_logs_an_entry_silently() {
    let mut w = World::new("wc-entry");
    let id = goblet(&mut w);
    let o = w.call(WORKOUT_COMMAND, json!({"commands": ["done 2.i1"], "exercise_entry_description": "Goblet squat set 1, 12 reps at 40 lb, moderate, about 8 calories"}));
    assert!(o.reply);
    let note = o.effects.iter().find_map(|e| if let Effect::Context(t) = e { Some(t.clone()) } else { None }).unwrap();
    assert_eq!(note, "Function output (no response required): Successfully started creating exercise entry: Goblet squat set 1, 12 reps at 40 lb, moderate, about 8 calories");
    let e = w.data.entries.last().unwrap();
    assert_eq!((e.plan.as_deref(), e.sel.as_deref(), e.reps, e.load, e.kcal), (Some(id.as_str()), Some("2.i1"), Some(12), Some(40.0), Some(8.0)));
    assert_eq!(e.name, "Goblet Squat 3x10");
    assert_eq!(w.tally.entries, vec![e.id]);
    assert!(o.effects.contains(&Effect::PlanChanged(id)));
}

#[test]
fn read_workouts_and_recent_entries() {
    let mut w = World::new("read");
    let v = w.json(READ_WORKOUTS, json!({}));
    assert_eq!(v, json!({"success": true, "workouts": [], "error": null, "total_count": 0}));
    goblet(&mut w);
    w.clock = w.clock.with_ms(w.clock.utc_ms + 1000);
    w.json(CREATE_WORKOUT, json!({"workout_name": "Second", "commands": ["add \"Run 400m\" --loop 4"]}));
    let v = w.json(READ_WORKOUTS, json!({"first": 500}));
    assert_eq!(v["total_count"], 2);
    assert_eq!(v["workouts"][0]["workout_name"], "Second");
    assert!(v["workouts"][1]["content"].as_str().unwrap().contains("2  Goblet Squat 3x10\n  Loop: 3× iterations"));
    assert_eq!(w.json(READ_WORKOUTS, json!({"first": 1, "after": 1}))["workouts"][0]["workout_name"], "Full Body");
    let o = w.call(RECENT_ENTRIES, json!({}));
    assert!(o.output.unwrap().starts_with("No recent exercise entries found.\n\n---\nHARD RULE"));
    w.call(ENTRY, json!({"exercise_name": "20 Push-ups", "reasoning": "", "content": "20 push-ups"}));
    let o = w.call(RECENT_ENTRIES, json!({"days": 30}));
    assert!(o.output.unwrap().starts_with("Date: 2027-01-01\n\nExercise (1 entry):\n  [09:05 AM] 20 push-ups (duration: 1 min, intensity: 6)"));
}

#[test]
fn memory_and_profile() {
    let mut w = World::new("mem");
    let o = w.call(MEMORY_READ, json!({}));
    assert!(o.output.unwrap().starts_with("No memory stored for this user yet.\n\n---\nHARD RULE"));
    let o = w.call(MEMORY_WRITE, json!({"memory": "Left knee is sore"}));
    assert!(o.output.unwrap().starts_with("Memory stored successfully. This is the first memory for this user."));
    assert!(w.call(MEMORY_READ, json!({})).output.unwrap().starts_with("User memory:\n[2027-01-01] Left knee is sore"));
    let o = w.call(MEDICAL_INFO, json!({}));
    assert!(o.output.unwrap().starts_with("=== DEMOGRAPHICS ===\nNo demographic data found\nTimezone: Los Angeles (PST)"));
    w.data.state.profile.age = Some(35);
    w.data.state.profile.sex = Some("male".into());
    w.data.state.profile.height_in = Some(72.0);
    w.data.state.profile.weight_lb = Some(180.0);
    intake::command(&mut w.data.state.intake, &["add \"Left knee ACL tear 2019\" --after 4".into()]).unwrap();
    let out = w.call(MEDICAL_INFO, json!({})).output.unwrap();
    assert!(out.starts_with("=== DEMOGRAPHICS ===\nAge: 35 years old\nGender: male\nHeight: 72 inches (6'0\")\nWeight: 180 lbs\nTimezone: Los Angeles (PST)\n\n=== FROM THE FITNESS PROFILE ===\nHealth Considerations & Injuries:\n  • Left knee ACL tear 2019"), "{out}");
}

#[test]
fn intake_tool_answers_with_the_next_questions() {
    let mut w = World::new("intake");
    let v = w.json(INTAKE, json!({"commands": ["add \"Strength + hypertrophy focus\" --after 2"]}));
    assert_eq!(v["success"], true);
    assert!(v["output"].as_str().unwrap().contains("--- Section 3: Exercise History & Current Routine ---\nQuestions to ask: Document fitness background"));
    let v = w.json(INTAKE, json!({"commands": ["skip 1"]}));
    assert_eq!(v, json!({"success": false, "output": null, "error": "Invalid command 'skip 1': Skip is not supported for intake"}));
}

#[test]
fn timer_tools_and_their_strings() {
    let mut w = World::new("timer");
    let o = w.call(SET_TIMER, json!({"exercise_name": "Rest", "reasoning": "rest between sets", "duration": 35}));
    assert_eq!((o.output.as_deref(), o.reply), (Some("Timer started for 35 seconds"), true));
    let o = w.call(SET_TIMER, json!({"exercise_name": "Plank", "reasoning": "", "duration": "nope"}));
    assert_eq!(o.output.as_deref(), Some("Timer started for 60 seconds"));
    assert!(o.effects.contains(&Effect::CancelNudge("timer-1".into())), "the replaced timer's nudge goes");
    assert_eq!(w.call(CHECK_TIMER, json!({})).output.as_deref(), Some("Timer is running with 1:00 remaining"));
    assert_eq!(w.call(CHECK_TIMER, json!({"shouldDismiss": "true"})).output.as_deref(), Some("Timer is running with 1:00 remaining"));
    let o = w.call(CHECK_TIMER, json!({"shouldDismiss": true}));
    assert!(o.output.unwrap().starts_with("Timer dismissed. Had 1:00 remaining out of original duration."));
    assert_eq!(w.call(CHECK_TIMER, json!({})).output.as_deref(), Some("No active timer found"));
}

#[test]
fn celebration_prefers_the_session_numbers() {
    let mut w = World::new("celebrate");
    // Empty or whitespace arguments take the defaults.
    let o = w.call_text(CELEBRATE, "   ", Mode::Call);
    assert_eq!(o.output.as_deref(), Some("Workout celebration displayed for 'Workout'"));
    let Some(Effect::Celebrate(c)) = o.effects.iter().find(|e| matches!(e, Effect::Celebrate(_))).cloned() else { panic!() };
    assert_eq!((c.motivational_message.as_str(), c.shareable_message.as_str()), ("Great job!", "Just completed a great workout!"));
    let o = w.call(CELEBRATE, json!({"workout_name": "Morning Strength Training", "motivational_message": "You crushed it today — that was a tough session.", "shareable_message": "Done!", "duration_minutes": 42, "calories_burned": 385, "exercises_completed": 7}));
    let Some(Effect::Celebrate(c)) = o.effects.iter().find(|e| matches!(e, Effect::Celebrate(_))).cloned() else { panic!() };
    assert_eq!((c.duration_min, c.calories, c.exercises, c.records), (42, 385, 7, 0));
    // With logged work, the log's numbers win.
    w.call(ENTRY, json!({"exercise_name": "5 min Run", "reasoning": "", "content": "5 minute run, about 50 calories"}));
    w.clock = w.clock.with_ms(w.clock.utc_ms + 20 * 60_000);
    let o = w.call(CELEBRATE, json!({"workout_name": "Run", "motivational_message": "m", "shareable_message": "s", "calories_burned": 999, "exercises_completed": 9}));
    let Some(Effect::Celebrate(c)) = o.effects.iter().find(|e| matches!(e, Effect::Celebrate(_))).cloned() else { panic!() };
    assert_eq!((c.duration_min, c.calories, c.exercises), (20, 50, 1));
}

#[test]
fn handoff_unknown_tools_and_typed_chat_limits() {
    let mut w = World::new("misc");
    let o = w.call(HANDOFF, json!({"agent_name": "protocoach_live_workout", "prompt": "Plan: Legs"}));
    assert_eq!(o.output, None);
    assert_eq!(o.effects, vec![Effect::Handoff { to: Persona::Coach, prompt: "Plan: Legs".into() }]);
    let o = w.call(HANDOFF, json!({"agent_name": "nobody", "prompt": "x"}));
    assert_eq!(o.effects, vec![Effect::Handoff { to: Persona::Coach, prompt: "x".into() }]);
    let o = w.call(HANDOFF, json!({"agent_name": "passive_realtime_trainer"}));
    assert!(o.reply && o.output.unwrap().contains("needs both"));
    assert_eq!(w.call("frobnicate", json!({})).output.as_deref(), Some("Unknown tool 'frobnicate' was called. This tool is not available."));
    assert_eq!(w.call_text(MEMORY_WRITE, "{not json", Mode::Call).output.as_deref(), Some("Unknown tool 'memory_write' was called. This tool is not available."));
    // Typed chat has no timer, celebration, entry or handoff.
    assert!(w.call_text(SET_TIMER, "{\"duration\": 5}", Mode::Chat).output.unwrap().starts_with("Unknown tool 'set_a_timer'"));
    assert!(w.timers.current.is_none());
    // Every advertised tool has a schema that parses.
    for name in ALL {
        let t = definition(name).unwrap();
        let v: Value = serde_json::from_str(&t.parameters).unwrap();
        assert_eq!(v["type"], "object", "{name}");
        assert!(!t.description.is_empty() && !t.description.contains("protobot"), "{name}");
    }
}
