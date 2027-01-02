//! The engine against the original's recorded outputs (be-workout.md 1.7,
//! 1.8 and 2.2, produced by running `loop_tasks.py` itself), plus the
//! defects fixed on purpose.
use super::*;

fn run(b: &mut Board, cmds: &[&str]) {
    for c in cmds {
        b.run(c).unwrap_or_else(|e| panic!("{c}: {e}"));
    }
}

/// The five-task plan behind the recorded `ls` outputs.
fn recorded() -> Board {
    let mut b = Board::default();
    run(
        &mut b,
        &[
            r#"add "Warm up for 5 minutes""#,
            r#"add "Run 400m" --loop 4"#,
            r#"add "Bench/Squat Superset" --steps "Bench Press" "Squats" "Rest 45s" --loop 4"#,
            r#"add "Stretch" --steps "Hamstring" "Quad""#,
            r#"add "Rest 120s""#,
            "done 1",
            "done 2.i1",
            "done 2.i2",
            "done 2.i3",
            "done 3.s3",
            "done 3.i1.s1",
            "skip 3.i2.s1",
            "skip 3.i2.s2",
            "skip 5",
        ],
    );
    b
}

const LS_COMPACT: &str = "1  Warm up for 5 minutes  [✓]
2  Run 400m  loop 4×  steps[Run 400m]  progress [■■■·]
3  Bench/Squat Superset  loop 4×  steps[Bench Press, Squats, Rest 45s]  progress [····]
4  Stretch  loop 1×  steps[Hamstring, Quad]  progress [·]
5  Rest 120s  [⦸]";

const LS: &str = "1  Warm up for 5 minutes  [✓]

2  Run 400m
  Loop: 4× iterations

  Iter  | s1: Run 400m    |
  -------------------------
   i1   | ■ done          |
   i2   | ■ done          |
   i3   | ■ done          |
   i4   | · todo          |


3  Bench/Squat Superset
  Loop: 4× iterations

  Iter  | s1: Bench Press   | s2: Squats      | s3: Rest 45s    |
  ---------------------------------------------------------------
   i1   | ■ done            | · todo          | ■ done          |
   i2   | ⦸ skipped         | ⦸ skipped       | ■ done          |
   i3   | · todo            | · todo          | ■ done          |
   i4   | · todo            | · todo          | ■ done          |


4  Stretch
  Loop: 1× iterations

  Iter  | s1: Hamstring   | s2: Quad        |
  -------------------------------------------
   i1   | · todo          | · todo          |

5  Rest 120s  [⦸]";

const LS_CONTEXT_3: &str = "... (1 tasks hidden)


2  Run 400m
  Loop: 4× iterations

  Iter  | s1: Run 400m    |
  -------------------------
   i1   | ■ done          |
   i2   | ■ done          |
   i3   | ■ done          |
   i4   | · todo          |


3  Bench/Squat Superset
  Loop: 4× iterations

  Iter  | s1: Bench Press   | s2: Squats      | s3: Rest 45s    |
  ---------------------------------------------------------------
   i1   | ■ done            | · todo          | ■ done          |
   i2   | ⦸ skipped         | ⦸ skipped       | ■ done          |
   i3   | · todo            | · todo          | ■ done          |
   i4   | · todo            | · todo          | ■ done          |


4  Stretch
  Loop: 1× iterations

  Iter  | s1: Hamstring   | s2: Quad        |
  -------------------------------------------
   i1   | · todo          | · todo          |


... (1 tasks hidden)";

const LS_CONTEXT_5: &str = "... (3 tasks hidden)


4  Stretch
  Loop: 1× iterations

  Iter  | s1: Hamstring   | s2: Quad        |
  -------------------------------------------
   i1   | · todo          | · todo          |

5  Rest 120s  [⦸]";

const AFTER_INSERTS: &str = "4  Bench/Squat Superset
  Loop: 5× iterations

  Iter  | s1: Bench Press   | s4: Extra rest 30s   | s2: Squats      | s3: Rest 45s    |
  --------------------------------------------------------------------------------------
   i1   | ■ done            | · todo               | · todo          | ■ done          |
   i2   | ⦸ skipped         | · todo               | ⦸ skipped       | ■ done          |
   i3   | · todo            | · todo               | · todo          | · todo          |
   i4   | · todo            | · todo               | · todo          | ■ done          |
   i5   | · todo            | · todo               | · todo          | ■ done          |";

const MARKDOWN: &str = "## 1. Warm up for 5 minutes

Status: ⬜ todo

## 2. Run 400m

**Loop:** 4× iterations

| Iteration | 1. Run 400m |
| --- | --- |
| **1** | ✅ |
| **2** | ✅ |
| **3** | ✅ |
| **4** | ⏭️ |

## 4. zz

**Loop:** 4× iterations

| Iteration | 1. Incline Bench | 4. Extra rest 30s | 3. Rest 45s |
| --- | --- | --- | --- |
| **1** | ✅ | ⬜ | ✅ |
| **2** | ⏭️ | ⬜ | ✅ |
| **3** | ⬜ | ⬜ | ⬜ |
| **4** | ⬜ | ⬜ | ✅ |
";

#[test]
fn listings_match_the_recorded_outputs() {
    let mut b = recorded();
    assert_eq!(b.run("ls --compact").unwrap(), LS_COMPACT);
    assert_eq!(b.clone().run("ls").unwrap(), LS);
    assert_eq!(b.clone().run("ls --context 3").unwrap(), LS_CONTEXT_3);
    assert_eq!(b.clone().run("ls --context 5").unwrap(), LS_CONTEXT_5);
    assert_eq!(b.clone().run("ls --context 9"), Err("Error: Task 9 not found.".into()));
    assert_eq!(Board::default().run("ls").unwrap(), "No tasks.");
}

#[test]
fn step_and_iteration_inserts_match_the_recorded_grid() {
    let mut b = recorded();
    // A task inserted after 2 renumbers the superset to 4.
    assert_eq!(b.run(r#"add "Sled push" --after 2"#).unwrap(), "Added task 3: Sled push");
    assert_eq!(b.run(r#"add "Extra rest 30s" --after 4.s1"#).unwrap(), "Added step s4 to task 4: 'Extra rest 30s'");
    assert_eq!(b.run("add --after 4.i2").unwrap(), "Added iteration i3 to task 4");
    let ctx = b.run("ls --context 4").unwrap();
    assert!(ctx.contains(AFTER_INSERTS), "{ctx}");
    // The original's next_id skips one after an insert: 1..6 then 8.
    assert_eq!(b.run(r#"add "Walk""#).unwrap(), "Added task 8: Walk");
}

#[test]
fn markdown_matches_the_recorded_output() {
    let mut b = recorded();
    run(
        &mut b,
        &[
            r#"add "Sled push" --after 2"#,
            r#"add "Extra rest 30s" --after 4.s1"#,
            "add --after 4.i2",
            "undo 1",
            "skip 2.i4",
            "remove 3",
            "remove 5",
            "remove 6",
            r#"sub 4 "zz""#,
            r#"sub 4.s1 "Incline Bench""#,
            "remove 4.s2",
            "remove 4.i5",
        ],
    );
    assert_eq!(b.markdown(), MARKDOWN.trim_end_matches('\n').to_string() + "\n");
    assert_eq!(Board::default().markdown(), "No tasks in this workout.");
}

/// The plan of the recorded `workout_command` responses.
pub fn goblet_plan() -> Board {
    let mut b = Board::default();
    run(
        &mut b,
        &[
            r#"add "Warm up: Bike 5 min [300s]""#,
            r#"add "Goblet Squat 3x10" --loop 3"#,
            r#"add "Push/Pull Superset" --steps "Push-ups x12" "DB Row x10/side" "Rest 60s" --loop 3"#,
            r#"add "Plank [45s]" --loop 2"#,
            r#"add "Cooldown stretch""#,
        ],
    );
    b
}

#[test]
fn messages_and_grammar_match_the_original() {
    let mut b = goblet_plan();
    assert_eq!(b.run("done 1").unwrap(), "Marked done: 1");
    assert_eq!(b.run("done 1.i1").unwrap(), "Marked done: 1.i1");
    assert_eq!(b.run("done 2.i1").unwrap(), "Marked done: 2.i1");
    assert_eq!(b.run("done 3.i1.s1").unwrap(), "Marked done: 3.i1.s1");
    assert_eq!(b.run("skip 2").unwrap(), "Marked skipped: 2 (open iterations only)");
    assert_eq!(b.run("undo 3.s2").unwrap(), "Marked todo: 3.s2 (open iterations only)");
    assert_eq!(b.run(r#"done "2 ""#).unwrap(), "Marked done: 2 (open iterations only)");
    assert_eq!(b.run("done 3.s1.i2").unwrap(), "Marked done: 3.i2.s1");
    assert_eq!(b.run(r#"sub 4 "Side Plank [30s]""#).unwrap(), "Renamed task 4: 'Plank [45s]' → 'Side Plank [30s]'");
    // The original's quirk: the implicit step keeps its old title.
    assert_eq!(b.tasks[&4].steps[0].title, "Plank [45s]");
    assert_eq!(b.run(r#"sub 4.s1 "Side Plank [30s]""#).unwrap(), "Renamed step 4.s1: 'Plank [45s]' → 'Side Plank [30s]'");
    assert_eq!(b.run(r#"add "Farmer Carry 40m" --loop 2 --after 4"#).unwrap(), "Added task 5: Farmer Carry 40m");
    assert_eq!(b.run("remove 5.i2").unwrap(), "Removed iteration 5.i2: i2");
    assert_eq!(b.run("remove 5.i1").unwrap(), "Removed iteration 5.i1: i1");
    assert!(!b.tasks[&5].is_looped());
    assert_eq!(b.run("remove 3.s3").unwrap(), "Removed step 3.s3: 'Rest 60s'");
    assert_eq!(b.run("remove 6").unwrap(), "Removed task 6: 'Cooldown stretch'");
    // Selector errors, in the original's words.
    for (cmd, err) in [
        ("done 1.2.3.4", "Error: Invalid selector: 1.2.3.4"),
        ("done abc", "Error: Invalid task ID in selector: abc"),
        ("done 4.x1", "Error: Invalid selector part: x1"),
        ("done 2.I1", "Error: Invalid selector part: I1"),
        ("done 4.i1.i2", "Error: Duplicate iteration in selector: 4.i1.i2"),
        ("done 4.ix", "Error: Invalid iteration in selector: ix"),
        ("done 77", "Error: Task 77 not found."),
        ("done 0", "Error: Task 0 not found."),
        ("remove 77", "Error: Task 77 not found."),
        ("remove 4.i9", "Error: Iteration 9 out of range (1-2)."),
        ("remove 1.i1", "Error: Task 1 is not looped."),
        ("remove 4.s9", "Error: Step 9 not found."),
        ("sub 4.s9 \"zz\"", "Error: Step 9 not found in task 4."),
        ("add \"S\" --after 1.s1", "Error: Task 1 is not looped."),
        ("add --after 4.i9", "Error: Iteration 9 out of range (1-2)."),
        ("add \"X\" --after 99", "Error: Task 99 not found"),
        ("add", "Error: Title required when adding a task"),
        ("add \"unterminated", "No closing quotation"),
    ] {
        assert_eq!(b.clone().run(cmd), Err(err.to_string()), "{cmd}");
    }
    assert!(b.clone().run("frobnicate 1").unwrap_err().contains("unknown command 'frobnicate'"));
}

#[test]
fn fixed_defects() {
    let mut b = goblet_plan();
    // A target that does not exist is an error (the original printed "Marked").
    assert_eq!(b.run("done 2.i99"), Err("Error: Iteration 99 out of range (1-3).".into()));
    assert_eq!(b.run("done 2.s99"), Err("Error: Step 99 not found in task 2.".into()));
    // Insert at the start works (the original failed with "Task 0 not found").
    assert_eq!(b.run(r#"add "Jumping jacks [60s]" --after 0"#).unwrap(), "Added task 1: Jumping jacks [60s]");
    assert_eq!(b.tasks[&2].title, "Warm up: Bike 5 min [300s]");
    assert_eq!(b.tasks.len(), 6);
    let mut e = Board::default();
    assert_eq!(e.run(r#"add "First" --after 0"#).unwrap(), "Added task 1: First");
    assert_eq!(e.run(r#"add "Second""#).unwrap(), "Added task 2: Second");
}

#[test]
fn sticky_rules() {
    let mut b = Board::default();
    run(&mut b, &[r#"add "Run" --loop 4"#, "done 1.i1", "done 1.i2", "skip 1"]);
    assert_eq!(b.tasks[&1].progress(), "[■■⦸⦸]");
    run(&mut b, &["undo 1"]);
    assert_eq!(b.tasks[&1].progress(), "[■■··]");
    run(&mut b, &["skip 1", "done 1"]);
    assert_eq!(b.tasks[&1].progress(), "[■■■■]");
    run(&mut b, &["undo 1.i1"]);
    assert_eq!(b.tasks[&1].progress(), "[·■■■]");
    // A step added to a circuit is done in finished rounds.
    let mut c = Board::default();
    run(&mut c, &[r#"add "C" --steps "A" "B" --loop 3"#, "done 1.i1", r#"add "D" --after 1.s2"#]);
    assert_eq!(c.tasks[&1].cell(1, 3).unwrap().status, Cell::Done);
    assert_eq!(c.tasks[&1].cell(2, 3).unwrap().status, Cell::Todo);
    // A round between two finished ones is done; between done and todo, todo.
    run(&mut c, &["done 1.i2", "add --after 1.i1"]);
    assert_eq!(c.tasks[&1].progress(), "[■■■·]");
    run(&mut c, &["add --after 1.i3"]);
    assert_eq!(c.tasks[&1].progress(), "[■■■··]");
    // `--loop 0` is a simple task, as the original.
    run(&mut c, &[r#"add "Zero" --loop 0"#]);
    assert!(!c.tasks[&2].is_looped());
}

#[test]
fn stored_form_round_trips() {
    let mut b = recorded();
    run(&mut b, &[r#"add "Extra" --after 3.s1"#, r#"sub 2 "Run 800m""#]);
    let text = serde_json::to_string(&b).unwrap();
    let mut back: Board = serde_json::from_str(&text).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), text);
    assert_eq!(back.run("ls").unwrap(), b.clone().run("ls").unwrap());
    assert!(text.len() < 600, "{} bytes: {text}", text.len());
}

#[test]
fn shlex_quotes_like_posix() {
    assert_eq!(shlex(r#"add "Height: 6'0, Weight: 185 lbs" --after 1"#).unwrap(), ["add", "Height: 6'0, Weight: 185 lbs", "--after", "1"]);
    assert_eq!(shlex(r#"add 'He said "hi"' x\ y"#).unwrap(), ["add", "He said \"hi\"", "x y"]);
    assert_eq!(shlex(r#"a "b\"c""#).unwrap(), ["a", "b\"c"]);
    assert_eq!(shlex("a ''").unwrap(), ["a", ""]);
}
