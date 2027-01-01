//! Every tool the coach can call, run on the phone, with the original's
//! names, descriptions, argument shapes, defaults and result strings
//! (be-workout.md 2-3, be-prompts.md 4.3-4.4, ios-tools.md 3). Prompts port
//! nearly verbatim because of that.
//!
//! What makes the coach speak (plan 3.3): after every data tool, also when
//! it fails, the result goes back with `reply: true`; timer start and the
//! celebration do too. Only the entry note that `workout_command` leaves
//! when it logs is silent (a `context` note). Pause, resume, reset and
//! dismiss by touch send nothing (timer.rs). A tool the persona was not
//! given still runs, as the original; only a name Trainer does not know, or
//! arguments that are not JSON, get the corrective message.
use crate::clock::Clock;
use crate::data::{Card, Celebration, Data, Role};
use crate::engine::{self, intake, Board};
use crate::entries::{self, Entry, Source};
use crate::personas::Persona;
use crate::timer::Timers;
use serde_json::{json, Value};
use violet::agent::Tool;

pub const CREATE_WORKOUT: &str = "create_workout";
pub const WORKOUT_COMMAND: &str = "workout_command";
pub const READ_WORKOUTS: &str = "read_workouts";
pub const RECENT_ENTRIES: &str = "recent_exercise_entries";
pub const MEMORY_READ: &str = "memory_read";
pub const MEMORY_WRITE: &str = "memory_write";
pub const MEDICAL_INFO: &str = "basic_medical_info";
pub const INTAKE: &str = "trainer_intake_command";
pub const SET_TIMER: &str = "set_a_timer";
pub const CHECK_TIMER: &str = "check_timer_status";
pub const CELEBRATE: &str = "celebrate_workout_completion";
pub const ENTRY: &str = "create_exercise_entry_action";
pub const HANDOFF: &str = "handoff_agent";

pub const ALL: [&str; 13] = [
    CREATE_WORKOUT,
    WORKOUT_COMMAND,
    READ_WORKOUTS,
    RECENT_ENTRIES,
    MEMORY_READ,
    MEMORY_WRITE,
    MEDICAL_INFO,
    INTAKE,
    SET_TIMER,
    CHECK_TIMER,
    CELEBRATE,
    ENTRY,
    HANDOFF,
];

/// Tools that only exist in a call (never in typed chat, as the original).
pub const CALL_ONLY: [&str; 5] = [SET_TIMER, CHECK_TIMER, CELEBRATE, ENTRY, HANDOFF];

/// The tools each persona is given (plan 3.3).
pub fn names_for(p: Persona) -> &'static [&'static str] {
    match p {
        Persona::Planner => &[CREATE_WORKOUT, WORKOUT_COMMAND, READ_WORKOUTS, RECENT_ENTRIES, MEMORY_READ, MEMORY_WRITE, MEDICAL_INFO, SET_TIMER, CHECK_TIMER, HANDOFF],
        Persona::Coach => &[CREATE_WORKOUT, WORKOUT_COMMAND, READ_WORKOUTS, RECENT_ENTRIES, MEMORY_READ, MEMORY_WRITE, MEDICAL_INFO, SET_TIMER, CHECK_TIMER, CELEBRATE],
        Persona::Passive => &[READ_WORKOUTS, RECENT_ENTRIES, MEMORY_READ, MEMORY_WRITE, MEDICAL_INFO, SET_TIMER, CHECK_TIMER, ENTRY],
        Persona::Intake => &[MEMORY_READ, MEMORY_WRITE, MEDICAL_INFO, INTAKE],
        Persona::Text => &[CREATE_WORKOUT, WORKOUT_COMMAND, READ_WORKOUTS, RECENT_ENTRIES, MEMORY_READ, MEMORY_WRITE, MEDICAL_INFO],
    }
}

pub fn for_persona(p: Persona) -> Vec<Tool> {
    names_for(p).iter().filter_map(|n| definition(n)).collect()
}

fn tool(name: &str, description: &str, parameters: Value) -> Tool {
    Tool { name: name.into(), description: description.trim_matches('\n').into(), parameters: parameters.to_string() }
}

fn strings(description: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "description": description})
}

pub fn definition(name: &str) -> Option<Tool> {
    Some(match name {
        CREATE_WORKOUT => tool(
            name,
            CREATE_WORKOUT_DOC,
            json!({"type": "object", "properties": {
                "workout_name": {"type": "string", "description": "Name of the workout (max 500 chars)", "minLength": 1, "maxLength": 500},
                "commands": strings("List of add commands following the syntax above")
            }, "required": ["workout_name", "commands"]}),
        ),
        WORKOUT_COMMAND => tool(
            name,
            WORKOUT_COMMAND_DOC,
            json!({"type": "object", "properties": {
                "commands": strings("List of commands to execute in order following the syntax above"),
                "exercise_entry_description": {"type": "string", "description": "DO NOT USE UNLESS the param is mentioned by name in your prompt! Optional description of exercise performed to create an exercise entry."}
            }, "required": ["commands"]}),
        ),
        READ_WORKOUTS => tool(
            name,
            READ_WORKOUTS_DOC,
            json!({"type": "object", "properties": {
                "first": {"type": "integer", "default": 3, "description": "Number of workouts to return (default 1, max 100)"},
                "after": {"type": "integer", "default": 0, "description": "Number of workouts to skip for pagination (default 0)"}
            }, "required": []}),
        ),
        RECENT_ENTRIES => tool(
            name,
            RECENT_DOC,
            json!({"type": "object", "properties": {
                "days": {"type": "integer", "default": 14, "description": "Number of days to look back (default: 14, max: 14)"},
                "before": {"type": "string", "description": "Optional end date (YYYY-MM-DD) in user's timezone."}
            }, "required": []}),
        ),
        MEMORY_READ => tool(name, MEMORY_READ_DOC, json!({"type": "object", "properties": {}, "required": []})),
        MEMORY_WRITE => tool(
            name,
            MEMORY_WRITE_DOC,
            json!({"type": "object", "properties": {"memory": {"type": "string", "description": "New information to remember about the user"}}, "required": ["memory"]}),
        ),
        MEDICAL_INFO => tool(
            name,
            MEDICAL_DOC,
            json!({"type": "object", "properties": {"days": {"type": "integer", "default": 30, "description": "Number of days to look back (default: 30)"}}, "required": []}),
        ),
        INTAKE => tool(
            name,
            INTAKE_DOC,
            json!({"type": "object", "properties": {"commands": strings("List of commands to execute in order following the syntax above")}, "required": ["commands"]}),
        ),
        SET_TIMER => tool(
            name,
            "Suggest setting a timer for a specified duration. The timer will automatically start after a brief delay and notify the user when complete.\n\nImportant Rules:\n- Duration should be in seconds\n- Timer starts automatically when suggested\n- User can pause, restart, or reset the timer\n- Use this for cooking, workouts, meditation, or any timed activity",
            json!({"type": "object", "properties": {
                "exercise_name": {"type": "string", "description": "REQUIRED: The EXACT exercise or activity name shown on the lock screen. Must be concise and direct.\n\nFor workouts: Just the exercise name (e.g., 'Push-ups', 'Squats', 'Plank', 'Lunges')\nFor activities: Just the activity (e.g., 'Tea', 'Meditation', 'Rest')\n\nNEVER use: phrases ('Check workout status', 'Time for push-ups', 'Let's do'), full sentences, or instructions\nThis appears on the user's lock screen - keep it SHORT and direct (under 20 characters)"},
                "reasoning": {"type": "string", "description": "Brief explanation of why you're suggesting this timer (e.g., 'for the workout rest period', 'to steep the tea')"},
                "duration": {"type": "number", "description": "Duration of the timer in seconds"}
            }, "required": ["exercise_name", "reasoning", "duration"]}),
        ),
        CHECK_TIMER => tool(
            name,
            "Check the current status of an active timer including time remaining.\nReturns the current state and precise time left accounting for any latency.\nUse this whenever the user asks about how much time is left on a timer.\nCan also dismiss an active timer by setting shouldDismiss to true.\nWhen dismissed, the timer is permanently stopped and removed.",
            json!({"type": "object", "properties": {"shouldDismiss": {"type": "boolean", "description": "If true, dismiss and permanently stop the active timer. Defaults to false."}}, "required": []}),
        ),
        CELEBRATE => tool(
            name,
            // "WHEN TO CALL THIS" aligned with the prompt's Celebration Gate
            // (the original told the model to call it at once, the prompt to list first).
            "Celebrate the completion of a workout with a delightful animation, sound, and shareable summary.\nThis tool creates a dopamine-inducing celebration with confetti, trophy animation, and workout stats.\n\nWHEN TO CALL THIS:\n- After ANY workout command (done, skip, etc.), check the task list output you receive\n- If ALL tasks show 'done' or 'skipped' status OR all exercises are marked complete, confirm it with a full listing (workout_command ls), then call this tool right away\n- Do NOT wait for the user to say \"complete the workout\" or \"I'm done\" - be proactive!\n- Never call it on a partial view of the workout\n\nImportant Rules:\n- Only call this when the workout is fully complete (all tasks done or skipped)\n- Provide an encouraging motivational message\n- Include workout stats when available (duration, calories, exercises, personal records)\n- The celebration will auto-play with confetti, haptics, and sound\n- User can share their achievement or dismiss the celebration",
            json!({"type": "object", "properties": {
                "workout_name": {"type": "string", "description": "Name of the completed workout (e.g., 'Morning Strength Training', 'HIIT Cardio')"},
                "duration_minutes": {"type": "number", "description": "Duration of the workout in minutes"},
                "calories_burned": {"type": "number", "description": "Estimated calories burned during the workout"},
                "exercises_completed": {"type": "number", "description": "Number of exercises completed"},
                "personal_records": {"type": "number", "description": "Number of personal records achieved (0 if none)"},
                "motivational_message": {"type": "string", "description": "Personalized motivational message celebrating their achievement (user-facing, e.g., 'You nailed it! Great effort today!')"},
                "shareable_message": {"type": "string", "description": "Message written from the user's perspective for sharing on social media (e.g., 'Just crushed a tough leg day!' or 'Completed an intense HIIT session!')"}
            }, "required": ["workout_name", "motivational_message", "shareable_message"]}),
        ),
        ENTRY => tool(
            name,
            "Suggest creating a new exercise entry. Use aggressively if you happen to be suggesting an exercise.\nIf the user accepts the suggestion, the app will parse the entry for duration, type of exercise, and calories burned and add the information to the users's log of exercise entries.\n\nImportant Rules:\n- Bear in mind that these updates are immutable. i.e. Don't try to \"update\" previous entries by adding what was previously done plus something new.\n- Keep the content focused on the exercise performed.\n- Also note the approximate calories burned, intensity, duration, distance if applicable and steps if applicable.\n- Do not use this action for any other type of entry. Just exercise entries only.",
            json!({"type": "object", "properties": {
                "exercise_name": {"type": "string", "description": "REQUIRED: The EXACT exercise name shown on the lock screen during workouts. Must be concise and direct.\n\nFormat: quantity + exercise (e.g., '20 Push-ups', '30s Plank', '10 Squats', '5 min Run')\nJust the exercise - NO conversational text, NO phrases, NO instructions\n\nNEVER use: 'Check workout status', 'Time for push-ups', 'Let's do squats', or any full sentences\nThis appears on the user's lock screen - keep it SHORT (under 20 characters)"},
                "reasoning": {"type": "string", "description": "Explain to the user why you're suggesting this exercise with context and motivation"},
                "content": {"type": "string", "description": "Brief textual description of the exercise performed (e.g., '10 minute run', '10 pushups', '1 minute plank')."}
            }, "required": ["exercise_name", "reasoning", "content"]}),
        ),
        HANDOFF => tool(
            name,
            "Perform a handoff to another agent. This transfers the conversation to a different AI agent with specific capabilities or personality.\n\nImportant Rules:\n- Only available in realtime (voice) mode\n- The new agent will continue the conversation with the provided context\n- Use this when the user requests a different persona or when specialized assistance is needed",
            json!({"type": "object", "properties": {
                "agent_name": {"type": "string", "description": "The name of the agent to hand off to (e.g., 'coach', 'assistant', 'specialist')"},
                "prompt": {"type": "string", "description": "Initial prompt or context for the next agent to understand what's needed"}
            }, "required": ["agent_name", "prompt"]}),
        ),
        _ => return None,
    })
}

const CREATE_WORKOUT_DOC: &str = r#"
Create a new workout plan using cli commands.

This tool creates a workout using structured cli commands.
Workouts are stored in JSON format that allows for progress tracking.

Command Syntax:
    add "Exercise Name"                                                                - Simple exercise, single set
    add "Exercise Name" --loop N                                                       - Exercise with done in N sets
    add "Circuit Name" --steps "Exercise 1" "Exercise 2" ... "Exercise M" --loop N     - A circuit of M exercises looped N times
    add "Super Set Name" --steps "Exercise 1" "Exercise 2" --loop N                    - A superset of 2 exercises looped N times

Examples:
    Simple exercises:
        add "Warm up for 5 minutes"
        add "Cool down and stretch"
        add "Rest 120s"

    Exercise with sets:
        add "Run 400m" --loop 4
        (Creates 4 sets of "Run 400m")

    Super Set:
        add "Bench/Squat Superset" --steps "Bench Press" "Squats" "Rest 45s" --loop 4
        (Creates 4 iteration sof the super set)

    Looped task with steps:
        add "Circuit" --steps "Push-ups x20" "Squats x20" "Plank 60s" "Rest 90s" --loop 3
        (Creates a 3x3 grid: 3 iterations × 3 steps = 9 cells to complete)

Args:
    workout_name: Name of the workout (max 500 chars)
    commands: List of add commands following the syntax above

Returns:
    Dict with:
    - success: Whether creation was successful
    - workout_id: The created workout's UUID
    - tasks_summary: Compact listing of created tasks (from `ls --compact`)
    - error: Error message if creation failed
"#;

const WORKOUT_COMMAND_DOC: &str = r#"
Execute workout commands on your most recently updated workout.

This tool provides an interactive interface to the workout system,
allowing you to execute one or more commands that get applied in order. It automatically
operates on your most recently updated workout plan. After executing all commands,
it shows the relevant exercise context.

IMPORTANT: Always provide a selector when adding, removing, modifying, marking, or renaming exercises.

Command Syntax:

    List Commands:
        ls                                  - List all exercises
        ls --compact                        - Show compact summary view
        ls --context <selector>             - Show specific exercise with surrounding context

        Examples:
            ls --context 5                  - Show exercise 5 with 1 exercise before and after

    Add Commands (ALWAYS require --after selector):
        add "Exercise name" --after <selector>                                           - Add simple exercise after position
        add "Exercise name" --loop N --after <selector>                                  - Add exercise with N sets after position
        add "Circuit name" --steps "Exercise1" "Exercise2" --loop N --after <selector>   - Add exercise with steps and sets after position

        Examples:
            add "Warm up 5 minutes" --after 0                                                       - Add simple exercise at start (0 means at beginning)
            add "Burpees" --loop 3 --after 5                                                        - Add exercise with 3 sets after exercise 5
            add "Core Circuit" --steps "Plank 60s" "Crunches x20" "Rest 45s" --loop 3 --after 7     - Add circuit after exercise 7
            add "Cooldown stretch" --after 8                                                        - Add simple exercise after exercise 8
            add "Extra rest 30s" --after 12.s1                                                      - Add step after step 1 of exercise 12
            add --after 12.i2                                                                       - Add set after set 2 of exercise 12

    Rename Commands (require selector):
        sub <selector> "New Name"                                              - Rename exercise or step

        Examples:
            sub 12 "Updated Exercise Name"                                     - Rename exercise 12
            sub 12.s1 "New Step Name"                                          - Rename step 1 of exercise 12

    Marking Commands (require selector):
        done <selector>                                                        - Mark exercise/set/step/cell as complete
        skip <selector>                                                        - Skip exercise/set/step
        undo <selector>                                                        - Reset to todo state

        Examples:
            done 12                                                            - Mark entire exercise 12 as done
            done 12.i2                                                         - Mark set 2 of exercise 12 as done
            done 12.i2.s1                                                      - Mark step 1 of set 2 of exercise 12 as done
            skip 12.i2                                                         - Skip set 2 of exercise 12
            undo 12.i2.s1                                                      - Reset cell back to todo

    Edit Commands (require selector):
        remove <selector>                                                      - Remove exercise/set/step

        Examples:
            remove 12                                                          - Remove entire exercise 12
            remove 12.i5                                                       - Remove set 5 from exercise 12
            remove 12.s2                                                       - Remove step 2 from exercise 12

Selector Format:
    <exercise>                - e.g., "12" (refers to exercise 12)
    <exercise>.i<set>         - e.g., "12.i2" (refers to set 2 of exercise 12)
    <exercise>.s<step>        - e.g., "9.s1" (refers to exercise 1 of circuit 9)
    <exercise>.i<set>.s<step> - e.g., "9.i2.s1" (refers to exercise 1 of round 2 of circuit 9)

Args:
    commands: List of commands to execute in order following the syntax above
    exercise_entry_description: DO NOT USE UNLESS the param is mentioned by name in your prompt! Optional description of exercise performed to create an exercise entry.
                               If provided, an exercise entry will be created asynchronously with extracted
                               properties (steps, calories, distance, duration, heartRate, intensity).
                               Example: "10 minute run at moderate pace, approximately 120 calories burned".

Returns:
    Dict with:
    - success: Whether command execution was successful
    - output: Combined output from all commands and workout context
    - error: Error message if execution failed
"#;

const READ_WORKOUTS_DOC: &str = r#"
Read workout plans with pagination.

Args:
    first: Number of workouts to return (default 1, max 100)
    after: Number of workouts to skip for pagination (default 0)

Returns:
    Dict with:
    - success: Whether read was successful
    - workouts: List of workout plans in reverse chronological order
    - total_count: Total number of workouts
    - error: Error message if read failed
"#;

const RECENT_DOC: &str = r#"
Retrieve recent exercise entries to analyze workout patterns and provide fitness insights.

This tool supports two modes:
1. Recent entries from now: recent_exercise_entries(days=14) - Get entries from last 14 days
2. Historical window: recent_exercise_entries(days=14, before="2025-01-01") - Get entries from 14 days before Jan 1, 2025

For data farther back than 14 days, use the 'before' parameter to specify an end date.

Args:
    days: Number of days to look back (default: 14, max: 14)
    before: Optional end date (YYYY-MM-DD) in user's timezone.
            If provided, returns entries from (before - days) to before (inclusive).
            If not provided, returns entries from (now - days) to now.

Returns:
    Formatted string of exercise entry data
"#;

const MEMORY_READ_DOC: &str = r#"
Retrieve stored memory about the user from previous conversations.

Returns:
    The stored memory content or a message if no memory exists
"#;

const MEMORY_WRITE_DOC: &str = r#"
Append new memory about the user to their existing memory.

The new memory will be added to existing memories with a timestamp.
When the total memory gets too long, it will be intelligently compressed
to preserve important information while staying within limits.

Args:
    memory: New information to remember about the user

Returns:
    Confirmation message
"#;

// Medications, supplements and HealthKit are not on Violet (plan 3.3 drops them).
const MEDICAL_DOC: &str = r#"
Retrieve comprehensive basic medical information for the user.

Returns the basic information Trainer has about the user:
- Demographics: age, gender, height, weight, timezone
- Health considerations, injuries, schedule and equipment from the user's Fitness Profile

Args:
    days: Number of days to look back (default: 30)

Returns:
    Formatted string with comprehensive medical information organized by category
"#;

const INTAKE_DOC: &str = r#"
Manage trainer intake sections and sub-tasks for fitness assessment.

This tool provides an interface to manage the 6 training intake sections,
allowing you to add sub-tasks (collected information), mark sections as done,
and track progress through the training assessment process.

Command Syntax:

    List Commands:
        ls                                  - List all sections with status
        ls --compact                        - Show compact summary view
        ls --context <section_id>           - Show specific section with prev/next context

        Examples:
            ls --context 4                  - Show Health Considerations section with context

    Add Commands (require --after):
        add "<sub-task>" --after <section_id>              - Add sub-task to end of section
        add "<sub-task>" --after <section_id>.s<step_id>   - Add sub-task after specific step

        Examples:
            add "Height: 6'0, Weight: 185 lbs" --after 1        - Add to Basic Information
            add "Strength + hypertrophy focus" --after 2         - Add goal info
            add "Left knee ACL tear 2019, fully recovered" --after 4.s1  - Add after first injury item

    Marking Commands:
        done <section_id>                   - Mark entire section as complete
        done <section_id>.s<step_id>        - Mark specific sub-task as complete

        Examples:
            done 1                          - Mark Basic Information complete
            done 4.s2                       - Mark second health item complete

    Undo Commands:
        undo <section_id>                   - Reset section to todo
        undo <section_id>.s<step_id>        - Reset sub-task to todo

    Remove Commands:
        remove <section_id>.s<step_id>      - Remove a sub-task (cannot remove sections)

Section IDs (1-6):
    1: Basic Information, 2: Fitness Goals, 3: Exercise History & Current Routine,
    4: Health Considerations & Injuries, 5: Lifestyle & Availability,
    6: Equipment & Environment

Args:
    commands: List of commands to execute in order following the syntax above

Returns:
    Dict with:
    - success: Whether command execution was successful
    - output: Combined output from all commands and section context with descriptions
    - error: Error message if execution failed
"#;

// ---------------------------------------------------------------------------

/// Where a tool is called from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Call,
    Chat,
}

/// What the current call has logged: the celebration's numbers and the top
/// edge's tally. Kept across a drop and rejoin; cleared only by End.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tally {
    pub entries: Vec<u64>,
    pub first_at: Option<i64>,
    pub calories: f32,
    /// The latest exercise the top edge names (a "rest" timer does not replace it).
    pub latest: String,
}

impl Tally {
    pub fn add(&mut self, e: &Entry) {
        self.entries.push(e.id);
        self.first_at.get_or_insert(e.at);
        self.calories += e.kcal.unwrap_or(0.0);
        if !e.label.is_empty() {
            self.latest = e.label.clone();
        } else if !e.text.is_empty() {
            self.latest = e.text.chars().take(40).collect();
        }
    }
    pub fn remove(&mut self, e: &Entry) {
        if let Some(i) = self.entries.iter().position(|&x| x == e.id) {
            self.entries.remove(i);
            self.calories = (self.calories - e.kcal.unwrap_or(0.0)).max(0.0);
        }
    }
}

/// What running a tool asks of the caller, besides its result.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Swap persona (no tool result: the `instructions` frame answers the call).
    Handoff { to: Persona, prompt: String },
    /// A silent note for the coach's next turn.
    Context(String),
    /// A queued "finished" nudge that must go (the timer was replaced or dismissed).
    CancelNudge(String),
    TimerStarted,
    Celebrate(Celebration),
    Logged(u64),
    PlanChanged(String),
    IntakeChanged,
    MemoryChanged,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// None: no result is sent (a handoff).
    pub output: Option<String>,
    pub reply: bool,
    pub effects: Vec<Effect>,
}

impl Outcome {
    fn say(output: String) -> Outcome {
        Outcome { output: Some(output), reply: true, effects: Vec::new() }
    }
    fn with(mut self, e: Effect) -> Outcome {
        self.effects.push(e);
        self
    }
}

pub struct Ctx<'a> {
    pub data: &'a mut Data,
    pub clock: &'a Clock,
    pub timers: &'a mut Timers,
    pub tally: &'a mut Tally,
}

/// An error as a sentence: ends with a full stop.
fn sentence(e: &str) -> String {
    if e.ends_with('.') {
        e.to_string()
    } else {
        format!("{e}.")
    }
}

pub fn unknown(name: &str) -> String {
    format!("Unknown tool '{name}' was called. This tool is not available.")
}

/// Ordered JSON text: `{"k":v,...}`.
fn obj(pairs: &[(&str, Value)]) -> String {
    let body: Vec<String> = pairs.iter().map(|(k, v)| format!("{}:{}", Value::String((*k).into()), v)).collect();
    format!("{{{}}}", body.join(","))
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn list(v: &Value, k: &str) -> Vec<String> {
    match v.get(k) {
        Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).collect(),
        Some(Value::String(one)) => vec![one.clone()],
        _ => Vec::new(),
    }
}

fn int(v: &Value, k: &str) -> Option<i64> {
    match v.get(k)? {
        Value::Number(n) => n.as_f64().map(|f| f as i64),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn number(v: &Value, k: &str) -> Option<f64> {
    match v.get(k)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Run a tool call. `arguments` is the JSON object text from the model.
pub fn run(name: &str, arguments: &str, mode: Mode, cx: &mut Ctx) -> Outcome {
    let name = name.trim();
    if !ALL.contains(&name) || (mode == Mode::Chat && CALL_ONLY.contains(&name)) {
        return Outcome::say(unknown(name));
    }
    let text = arguments.trim();
    let args: Value = if text.is_empty() {
        json!({})
    } else {
        match serde_json::from_str::<Value>(text) {
            Ok(v @ Value::Object(_)) => v,
            Ok(Value::Null) => json!({}),
            _ => return Outcome::say(unknown(name)),
        }
    };
    let footer = cx.clock.footer();
    match name {
        CREATE_WORKOUT => create_workout(&args, cx).map_output(|o| o + &footer),
        WORKOUT_COMMAND => workout_command(&args, cx).map_output(|o| o + &footer),
        READ_WORKOUTS => Outcome::say(read_workouts(&args, cx) + &footer),
        RECENT_ENTRIES => {
            let days = int(&args, "days").unwrap_or(14);
            let before = s(&args, "before");
            Outcome::say(entries::recent(&cx.data.entries, cx.clock, days, before.as_deref()) + &footer)
        }
        MEMORY_READ => Outcome::say(cx.data.state.memory.read() + &footer),
        MEMORY_WRITE => {
            let m = s(&args, "memory").unwrap_or_default();
            if m.trim().is_empty() {
                return Outcome::say(format!("Failed to store memory: memory is empty{footer}"));
            }
            let out = cx.data.state.memory.write(&m, &cx.clock.ymd());
            cx.data.save_state();
            Outcome::say(out + &footer).with(Effect::MemoryChanged)
        }
        MEDICAL_INFO => Outcome::say(medical_info(cx) + &footer),
        INTAKE => {
            let commands = list(&args, "commands");
            let result = intake::command(&mut cx.data.state.intake, &commands);
            cx.data.save_state();
            let out = match result {
                Ok(o) => obj(&[("success", json!(true)), ("output", json!(o)), ("error", Value::Null)]),
                Err(e) => obj(&[("success", json!(false)), ("output", Value::Null), ("error", json!(e))]),
            };
            Outcome::say(out + &footer).with(Effect::IntakeChanged)
        }
        SET_TIMER => {
            let label = s(&args, "exercise_name").unwrap_or_default();
            let reasoning = s(&args, "reasoning").unwrap_or_default();
            let secs = number(&args, "duration").unwrap_or(60.0);
            let (out, replaced) = cx.timers.start(&label, &reasoning, secs, cx.clock.utc_ms);
            let mut o = Outcome::say(out).with(Effect::TimerStarted);
            if let Some(id) = replaced {
                o = o.with(Effect::CancelNudge(format!("timer-{id}")));
            }
            o
        }
        CHECK_TIMER => {
            let dismiss = args.get("shouldDismiss").and_then(Value::as_bool) == Some(true);
            let key = cx.timers.current.as_ref().map(|t| t.key());
            let mut o = Outcome::say(cx.timers.check(dismiss, cx.clock.utc_ms));
            if dismiss {
                if let Some(k) = key {
                    o = o.with(Effect::CancelNudge(k));
                }
            }
            o
        }
        CELEBRATE => celebrate(&args, cx),
        ENTRY => {
            let content = s(&args, "content").unwrap_or_default();
            if content.trim().is_empty() {
                return Outcome::say("Failed to create exercise entry: the content is empty".into());
            }
            let label = s(&args, "exercise_name").unwrap_or_default();
            let id = log(cx, content.trim(), label.trim(), label.trim(), None, None, Source::Direct);
            Outcome::say(format!("Successfully started creating exercise entry: {}", content.trim())).with(Effect::Logged(id))
        }
        HANDOFF => {
            let (Some(agent), Some(prompt)) = (s(&args, "agent_name").filter(|a| !a.trim().is_empty()), s(&args, "prompt").filter(|p| !p.trim().is_empty())) else {
                return Outcome::say("handoff_agent needs both agent_name and prompt.".into());
            };
            Outcome { output: None, reply: false, effects: vec![Effect::Handoff { to: Persona::handoff_target(&agent), prompt }] }
        }
        _ => Outcome::say(unknown(name)),
    }
}

trait MapOutput {
    fn map_output(self, f: impl FnOnce(String) -> String) -> Outcome;
}

impl MapOutput for Outcome {
    fn map_output(mut self, f: impl FnOnce(String) -> String) -> Outcome {
        self.output = self.output.map(f);
        self
    }
}

fn create_workout(args: &Value, cx: &mut Ctx) -> Outcome {
    let name = s(args, "workout_name").unwrap_or_default();
    let commands = list(args, "commands");
    let fail = |e: String| Outcome::say(obj(&[("success", json!(false)), ("workout_id", Value::Null), ("tasks_summary", Value::Null), ("error", json!(e))]));
    if name.trim().is_empty() || name.chars().count() > 500 {
        return fail("workout_name must be 1 to 500 characters".into());
    }
    if commands.is_empty() {
        return fail("commands is empty: give at least one add command".into());
    }
    // Built apart and stored only whole: a failed create leaves nothing behind.
    let mut board = Board::default();
    for c in &commands {
        if let Err(e) = board.run(c) {
            return fail(format!("Failed to execute command '{c}': {} No workout was created.", sentence(&e)));
        }
    }
    let summary = board.list(engine::View::Compact).unwrap_or_default();
    let id = cx.data.add_plan(name.trim(), board, cx.clock);
    cx.data.add_message(Role::Card, "", false, Some(Card::Workout { plan: id.clone() }), cx.clock.utc_ms);
    Outcome::say(obj(&[("success", json!(true)), ("workout_id", json!(id)), ("tasks_summary", json!(summary)), ("error", Value::Null)])).with(Effect::PlanChanged(id))
}

/// The task a command names: for an `add` of a task, the new one; else the
/// first number in the command (the original's `\b(\d+)(?:\.[is]\d+)*\b`).
fn touched(command: &str, output: &str) -> Option<i64> {
    if command.trim_start().starts_with("add ") {
        let rest = output.strip_prefix("Added task ")?;
        return rest.split(':').next()?.trim().parse().ok();
    }
    let b = command.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) {
            let st = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i == b.len() || !(b[i].is_ascii_alphanumeric() || b[i] == b'_') || b[i] == b'.' {
                return command[st..i].parse().ok();
            }
        }
        i += 1;
    }
    None
}

/// The plan the coach's commands act on: the one in progress, else the newest.
fn active_plan_id(data: &Data) -> Option<String> {
    data.state.live.as_ref().and_then(|l| l.plan.clone()).filter(|id| data.plan(id).is_some()).or_else(|| data.newest_plan().map(|p| p.id.clone()))
}

fn workout_command(args: &Value, cx: &mut Ctx) -> Outcome {
    let commands = list(args, "commands");
    let description = s(args, "exercise_entry_description").filter(|d| !d.trim().is_empty());
    let result = |ok: bool, out: Value, err: Value| Outcome::say(obj(&[("success", json!(ok)), ("output", out), ("error", err)]));
    let Some(id) = active_plan_id(cx.data) else {
        return result(false, Value::Null, json!("No workouts found. Create a workout first using create_workout."));
    };
    if commands.is_empty() {
        return result(false, Value::Null, json!("commands is empty: give at least one command, for example ls"));
    }
    let mut board = cx.data.plan(&id).map(|p| p.board.clone()).unwrap_or_default();
    let mut outputs = Vec::new();
    let mut last: Option<i64> = None;
    let mut last_done: Option<String> = None;
    // Validated on a copy and kept only whole (the original stopped midway).
    for c in &commands {
        match board.run(c) {
            Ok(out) => {
                if let Some(t) = touched(c, &out) {
                    last = Some(t);
                }
                if let Ok(engine::Command::Mark { selector, status: engine::Cell::Done }) = engine::parse(c) {
                    last_done = Some(selector);
                }
                if !out.trim().is_empty() {
                    outputs.push(out);
                }
            }
            Err(e) => {
                return result(false, Value::Null, json!(format!("Failed to execute command '{c}': {} No command in this call was applied.", sentence(&e))));
            }
        }
    }
    // The listing around the touched exercise; a call of listings only is answered once.
    let last_is_ls = commands.last().is_some_and(|c| c.split_whitespace().next() == Some("ls"));
    let listing = if last_is_ls {
        String::new()
    } else {
        match last.and_then(|n| board.list(engine::View::Context(n)).ok()) {
            Some(l) => l,
            None => board.list(engine::View::Full).unwrap_or_default(),
        }
    };
    let joined = outputs.join("\n");
    let output = match (joined.is_empty(), listing.is_empty()) {
        (_, true) => joined,
        (true, false) => listing,
        (false, false) => format!("{joined}\n\n{listing}"),
    };
    let changed = cx.data.plan(&id).is_some_and(|p| p.board != board);
    let mut o = result(true, json!(output), Value::Null);
    if changed {
        if let Some(p) = cx.data.plan_mut(&id) {
            p.board = board.clone();
            p.updated = cx.clock.utc_ms;
        }
        cx.data.save_plans(cx.clock);
        o = o.with(Effect::PlanChanged(id.clone()));
    }
    if let Some(d) = description {
        // The entry half of the original's `workout_command`, logged here.
        let (label, movement) = last_done.as_deref().and_then(|sel| step_title(&board, sel)).unwrap_or_default();
        let entry = log(cx, d.trim(), &label, &movement, Some(id), last_done, Source::Coach);
        o = o
            .with(Effect::Logged(entry))
            .with(Effect::Context(format!("Function output (no response required): Successfully started creating exercise entry: {}", d.trim())));
    }
    o
}

/// (label, movement) for a selector: the step's or the task's title.
pub fn step_title(board: &Board, selector: &str) -> Option<(String, String)> {
    let sel = engine::Selector::parse(selector).ok()?;
    let t = board.tasks.get(&u32::try_from(sel.task).ok()?)?;
    let title = match sel.step.and_then(|s| t.step(s as u32)) {
        Some(st) => st.title.clone(),
        None if t.steps.len() == 1 => t.steps[0].title.clone(),
        None => t.title.clone(),
    };
    Some((title.clone(), title))
}

/// Log an entry: estimated here, saved at once, counted in the call's tally.
pub fn log(cx: &mut Ctx, text: &str, label: &str, movement: &str, plan: Option<String>, sel: Option<String>, source: Source) -> u64 {
    let est = entries::estimate(text, cx.data.state.profile.weight_kg());
    let e = Entry {
        v: crate::storage::SCHEMA,
        id: 0,
        at: cx.clock.utc_ms,
        plan,
        sel,
        text: text.into(),
        label: label.into(),
        name: movement.into(),
        kcal: est.kcal,
        min: est.min,
        km: est.km,
        steps: est.steps,
        hr: est.hr,
        intensity: est.intensity,
        title: est.title,
        reps: entries::stated_reps(text),
        secs: engine::names::secs(text),
        load: entries::stated_load(text),
        source,
    };
    let id = cx.data.add_entry(e);
    if let Some(e) = cx.data.entries.iter().find(|x| x.id == id).cloned() {
        cx.tally.add(&e);
    }
    cx.data.add_message(Role::Card, "", true, Some(Card::Entry { id }), cx.clock.utc_ms);
    id
}

fn read_workouts(args: &Value, cx: &mut Ctx) -> String {
    let first = int(args, "first").unwrap_or(3).clamp(1, 100) as usize;
    let after = int(args, "after").unwrap_or(0).max(0) as usize;
    let mut plans: Vec<_> = cx.data.plans.iter().collect();
    plans.sort_by(|a, b| b.created.cmp(&a.created));
    let total = plans.len();
    let workouts: Vec<Value> = plans
        .into_iter()
        .skip(after)
        .take(first)
        .map(|p| {
            let content = p.board.clone().run("ls").unwrap_or_else(|e| format!("Error generating content: {e}"));
            Value::String(obj(&[
                ("id", json!(p.id)),
                ("workout_name", json!(p.name)),
                ("content", json!(content)),
                ("created_at", json!(cx.clock.iso(p.created))),
                ("updated_at", json!(cx.clock.iso(p.updated))),
            ]))
        })
        .collect();
    let list = format!("[{}]", workouts.iter().map(|w| w.as_str().unwrap_or("{}").to_string()).collect::<Vec<_>>().join(","));
    format!("{{\"success\":true,\"workouts\":{list},\"error\":null,\"total_count\":{total}}}")
}

fn medical_info(cx: &mut Ctx) -> String {
    let p = &cx.data.state.profile;
    let mut demo = Vec::new();
    if let Some(a) = p.age {
        demo.push(format!("Age: {a} years old"));
    }
    if let Some(s) = p.sex.as_deref().filter(|s| !s.is_empty()) {
        demo.push(format!("Gender: {s}"));
    }
    if let Some(h) = p.height_in {
        demo.push(format!("Height: {} inches ({}'{}\")", h.round() as i64, (h / 12.0).floor() as i64, (h % 12.0).floor() as i64));
    }
    if let Some(w) = p.weight_lb {
        demo.push(format!("Weight: {} lbs", w.round() as i64));
    }
    let mut out = String::from("=== DEMOGRAPHICS ===\n");
    if demo.is_empty() {
        out += "No demographic data found\n";
    } else {
        out += &demo.join("\n");
        out.push('\n');
    }
    out += &format!("Timezone: {}\n", cx.clock.zone());
    let secs = intake::sections(&cx.data.state.intake);
    let mut any = false;
    let mut more = String::from("\n=== FROM THE FITNESS PROFILE ===\n");
    for s in secs.iter().filter(|s| [4, 5, 6].contains(&s.id)) {
        if s.facts.is_empty() {
            continue;
        }
        any = true;
        more += &format!("{}:\n", s.title);
        for (f, _) in &s.facts {
            more += &format!("  • {f}\n");
        }
    }
    if any {
        out += &more;
    }
    out.trim_end().to_string()
}

fn celebrate(args: &Value, cx: &mut Ctx) -> Outcome {
    let text = |k: &str, d: &str| s(args, k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).unwrap_or_else(|| d.to_string());
    let whole = |k: &str| number(args, k).filter(|n| n.is_finite() && *n >= 0.0).map(|n| n.round() as u32);
    let session: Vec<Entry> = cx.data.entries.iter().filter(|e| cx.tally.entries.contains(&e.id)).cloned().collect();
    let before: Vec<Entry> = cx.data.entries.iter().filter(|e| !cx.tally.entries.contains(&e.id)).cloned().collect();
    let calories = cx.tally.calories.round() as u32;
    let count = cx.tally.entries.len() as u32;
    let minutes = cx.tally.first_at.map(|f| ((cx.clock.utc_ms - f) / 60_000).max(0) as u32).unwrap_or(0);
    let c = Celebration {
        workout_name: text("workout_name", "Workout"),
        motivational_message: text("motivational_message", "Great job!"),
        shareable_message: text("shareable_message", "Just completed a great workout!"),
        duration_min: if minutes > 0 { minutes } else { whole("duration_minutes").unwrap_or(0) },
        calories: if calories > 0 { calories } else { whole("calories_burned").unwrap_or(0) },
        exercises: if count > 0 { count } else { whole("exercises_completed").unwrap_or(0) },
        records: entries::records(&before, &session) as u32,
    };
    cx.data.add_message(Role::Card, "", true, Some(Card::Celebration(c.clone())), cx.clock.utc_ms);
    Outcome::say(format!("Workout celebration displayed for '{}'", c.workout_name)).with(Effect::Celebrate(c))
}

#[cfg(test)]
mod tests;
