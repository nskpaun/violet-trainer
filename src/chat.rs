//! Typed chat: its own path, as the original (plan 3.2, last paragraph).
//! The text planner's prompt (`protocoach_base`) with a profile line and the
//! temporal block; the memory note, today's plan and the intake summary; the
//! whole thread (calls and chats are one thread; past 150 messages the
//! oldest 50 stand as one summary); the HARD RULE line; then the message.
//!
//! `violet::agent::Ask` has no tools, so the loop is here: the model answers
//! JSON `{reply, tool_calls: [{name, arguments}]}` under a schema; Trainer runs
//! the calls (data tools only: no timer, celebration, entry or handoff) and
//! asks again with the results, until there is a reply. A turn is a small
//! state machine (`Turn`) so the UI can run each `Ask` off its thread and
//! feed the answer back. A failed ask is tried twice more before an error.
//!
//! Also here: the first message of an empty chat, the quick actions, the
//! morning check-in and the overnight pass that feeds it.
use crate::clock::Clock;
use crate::data::{Data, Role};
use crate::engine::intake;
use crate::personas::Persona;
use crate::timer::Timers;
use crate::tools::{self, Ctx, Mode, Tally};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// (label, the message it sends), as the original's quick actions. The
/// zero-width trigger in front of the first is dropped: a plan created today
/// is what starts the coach here.
pub const QUICK_ACTIONS: [(&str, &str); 4] = [
    ("Today's Workout", "Create a workout for me to do today based on what I've done recently and what my goals are."),
    ("Random Exercise", "Give me a random body weight exercise I can do without any equipment in under 30 seconds."),
    ("Quick Stretch", "Give me a quick 1-2 minute stretch routine I can do right now to relieve tension. No equipment needed."),
    ("5-Min Workout", "Give me an intense 5-minute bodyweight workout I can do right now with no equipment."),
];

/// What shows while a typed reply is on its way (the original's 14 verbs).
pub const THINKING_VERBS: [&str; 14] = [
    "Flexing",
    "Lifting",
    "Rearranging Weights",
    "Gymming",
    "Healthmaxxing",
    "Training",
    "Pumping",
    "Stretching",
    "Spotting",
    "Counting Reps",
    "Adjusting Form",
    "Loading Plates",
    "Tracking PRs",
    "Planning Splits",
];

pub const CHECK_IN: &str = "Let's make a plan for today, how are you feeling?";

/// Messages sent to the model at most, before the oldest are summarised.
pub const THREAD_MAX: usize = 150;
pub const SUMMARISE: usize = 50;
const ROUNDS: u32 = 6;
const RETRIES: u32 = 2;

/// The first message in an empty chat (appendix A83).
pub fn first_message(data: &Data) -> String {
    if !intake::finished(&data.state.intake) {
        "Hi, I'm your Violet Trainer. I'd like to get to know about your workout experience and fitness goals so I can help you with your exercise. Tap the **Speak** button to get started.".into()
    } else {
        let hi = if data.state.profile.name.trim().is_empty() { "Hi".to_string() } else { format!("Hi {}", data.state.profile.name.trim()) };
        format!("{hi} — I'm your Violet Trainer. Tap **Start Workout** to train live. I'll log your exercises, calculate calories burned, manage timers, and help find the right exercises for your goals.")
    }
}

/// Opening the chat: the first message once, and unread cleared.
pub fn open(data: &mut Data, clock: &Clock) {
    if data.chat.iter().all(|m| m.role == Role::Card) && !data.state.chat_opened {
        let text = first_message(data);
        data.add_message(Role::Coach, &text, false, None, clock.utc_ms);
        data.state.chat_opened = true;
    }
    data.state.unread = 0;
    data.save_state();
}

/// The morning check-in (plan 3.5): on the first open at or after 6 am, if
/// Trainer was used before and nothing was said since local midnight, once a
/// day. Returns true when the message was added (unread).
pub fn morning_check_in(data: &mut Data, clock: &Clock) -> bool {
    let today = clock.today();
    if clock.wall().hour < 6 || data.state.checkin_day == Some(today) || data.chat.iter().all(|m| m.role == Role::Card) {
        return false;
    }
    let midnight = clock.midnight(today);
    if data.chat.iter().any(|m| m.role != Role::Card && m.at >= midnight) {
        return false;
    }
    data.add_message(Role::Coach, CHECK_IN, false, None, clock.utc_ms);
    data.state.checkin_day = Some(today);
    data.state.unread += 1;
    data.save_state();
    true
}

/// The overnight pass's message (the original nightly prompt, verbatim; this
/// phone has no hydration or diet data and the pass has no web).
pub const OVERNIGHT: &str = "1. Review my recent workout, hydration, and diet data to come up with specific actionable insights for my fitness goals.\n   You should use the web to also understand any local weather or environmental context that's relevant.\n\n2. Based on those insights, think about what an optimal workout would be for me today.\n\n3. Write these insights and your thoughts about my workout into your memory using `memory_write`.\n\n4. Finally, respond by prompting me to check in with you so I can add more helpful information for you to optimize my fitness.\n   Consider energy level, injuries, illnesses, and/or how I'm feeling about goals.\n\nYou should not respond with any of the insights right away. Focus on asking me for more information and the check in.\nDo not create any other artifacts except for using `memory_write` to store the insights and thoughts. Do NOT use tools like `create_workout` or `workout_command`.";

/// The notification text for a reply that finished behind: 100 characters,
/// markdown stripped.
pub fn preview(reply: &str) -> String {
    let plain: String = reply.replace("**", "").replace("__", "").replace('#', "").replace('`', "").replace("---", "").split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.chars().count() > 100 {
        format!("{}...", plain.chars().take(100).collect::<String>())
    } else {
        plain
    }
}

/// One ask for the Mac's model.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub system: String,
    pub prompt: String,
    pub schema: Option<String>,
}

impl Request {
    pub fn ask(&self) -> violet::agent::Ask {
        let mut a = violet::agent::Ask::new(&self.prompt);
        if !self.system.is_empty() {
            a = a.system(&self.system);
        }
        match &self.schema {
            Some(s) => a.schema(s),
            None => a,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Send this and call `answer` with what came back.
    Ask(Request),
    /// The reply is in the chat.
    Done { reply: String, tools: Vec<String> },
    Failed(String),
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    reply: String,
    #[serde(default)]
    tool_calls: Vec<Call>,
}

#[derive(Deserialize)]
struct Call {
    name: String,
    #[serde(default)]
    arguments: Value,
}

/// A typed message on its way to a reply.
pub struct Turn {
    message: String,
    /// What tools did this turn: (call, result).
    done: Vec<(String, String)>,
    rounds: u32,
    tries: u32,
    allowed: Vec<&'static str>,
    /// The overnight pass: its reply is discarded.
    silent: bool,
    used: Vec<String>,
}

impl Turn {
    /// A typed message (or a quick action): stored at once, then asked.
    pub fn new(data: &mut Data, clock: &Clock, message: &str) -> (Turn, Request) {
        data.add_message(Role::User, message.trim(), false, None, clock.utc_ms);
        let t = Turn { message: message.trim().into(), done: Vec::new(), rounds: 0, tries: 0, allowed: tools::names_for(Persona::Text).to_vec(), silent: false, used: Vec::new() };
        let r = t.request(data, clock);
        (t, r)
    }

    /// The overnight pass: memory and reading tools only; nothing is stored in the chat.
    pub fn overnight(data: &Data, clock: &Clock) -> (Turn, Request) {
        let allowed = vec![tools::READ_WORKOUTS, tools::RECENT_ENTRIES, tools::MEMORY_READ, tools::MEMORY_WRITE, tools::MEDICAL_INFO];
        let t = Turn { message: OVERNIGHT.into(), done: Vec::new(), rounds: 0, tries: 0, allowed, silent: true, used: Vec::new() };
        let r = t.request(data, clock);
        (t, r)
    }

    fn schema(&self) -> String {
        json!({
            "type": "object",
            "properties": {
                "reply": {"type": "string", "description": "Your message to the user in Markdown; empty while you still call tools."},
                "tool_calls": {"type": "array", "items": {"type": "object", "properties": {
                    "name": {"type": "string", "enum": self.allowed},
                    "arguments": {"type": "string", "description": "The tool's arguments as a JSON object, in text."}
                }, "required": ["name", "arguments"]}}
            },
            "required": ["reply", "tool_calls"]
        })
        .to_string()
    }

    fn request(&self, data: &Data, clock: &Clock) -> Request {
        let mut system = Persona::Text.prompt().to_string();
        let ctx = user_context(data, clock);
        system += &format!("\n# User context:\n{ctx}\n");
        system += &clock.temporal_block();
        system += "\n\n# How to use tools here\n\nAnswer with JSON: `reply` (your message) and `tool_calls` (a list of {name, arguments}). To use tools, list the calls and leave `reply` empty; you get their results and answer again. When you are done with tools, give `reply` and an empty `tool_calls`.\n\n## Tools\n";
        for name in &self.allowed {
            if let Some(t) = tools::definition(name) {
                system += &format!("\n### {}\n{}\nParameters (JSON Schema): {}\n", t.name, t.description, t.parameters);
            }
        }
        let mut prompt = String::new();
        if !data.state.memory.text.trim().is_empty() {
            prompt += &format!("MEMORY:\n{}\n\n", data.state.memory.text);
        }
        if let Some(p) = data.today_plan(clock) {
            prompt += &format!("Today's workout: {}\n\n{}\n\n", p.name, p.board.markdown());
        }
        if let Some(m) = intake::markdown(&data.state.intake) {
            prompt += &format!("{m}\n\n");
        }
        let thread = thread(data);
        // The message just stored is the last of the thread; it goes after the date.
        let upto = if self.silent { thread.len() } else { thread.len().saturating_sub(1) };
        if upto > 0 {
            prompt += "Conversation so far:\n";
            for line in &thread[..upto] {
                prompt += line;
                prompt.push('\n');
            }
            prompt.push('\n');
        }
        prompt += &clock.hard_rule();
        prompt += &format!("\n\nUser: {}\n", self.message);
        if !self.done.is_empty() {
            prompt += "\nTool results so far this turn:\n";
            for (call, result) in &self.done {
                prompt += &format!("→ {call}\n← {result}\n");
            }
        }
        Request { system, prompt, schema: Some(self.schema()) }
    }

    /// The model's answer (its JSON text), or why there was none.
    pub fn answer(&mut self, data: &mut Data, clock: &Clock, answer: Result<&str, &violet::agent::Error>) -> Step {
        let text = match answer {
            Ok(t) => t,
            Err(e) => {
                self.tries += 1;
                if self.tries <= RETRIES {
                    return Step::Ask(self.request(data, clock));
                }
                return Step::Failed(format!("Trainer could not answer: {}", if e.message.is_empty() { &e.code } else { &e.message }));
            }
        };
        let parsed: Reply = match serde_json::from_str(text.trim()) {
            Ok(r) => r,
            // Not JSON: take it as the reply itself.
            Err(_) => Reply { reply: text.trim().to_string(), tool_calls: Vec::new() },
        };
        if !parsed.tool_calls.is_empty() && self.rounds < ROUNDS {
            self.rounds += 1;
            let mut timers = Timers::default();
            let mut tally = Tally::default();
            for c in parsed.tool_calls {
                let args = match &c.arguments {
                    Value::String(s) => s.clone(),
                    Value::Null => "{}".into(),
                    v => v.to_string(),
                };
                let result = if self.allowed.contains(&c.name.as_str()) {
                    let mut cx = Ctx { data, clock, timers: &mut timers, tally: &mut tally };
                    tools::run(&c.name, &args, Mode::Chat, &mut cx).output.unwrap_or_default()
                } else {
                    tools::unknown(&c.name)
                };
                self.used.push(c.name.clone());
                self.done.push((format!("{} {}", c.name, args), result));
            }
            return Step::Ask(self.request(data, clock));
        }
        let reply = if parsed.reply.trim().is_empty() { "Done.".to_string() } else { parsed.reply.trim().to_string() };
        if !self.silent {
            data.add_message(Role::Coach, &reply, false, None, clock.utc_ms);
        }
        Step::Done { reply, tools: std::mem::take(&mut self.used) }
    }
}

/// "# User context:" — the profile line, as the original's basic context.
pub fn user_context(data: &Data, clock: &Clock) -> String {
    let p = &data.state.profile;
    let mut parts = Vec::new();
    if !p.name.trim().is_empty() {
        parts.push(format!("Name: {}", p.name.trim()));
    }
    if let Some(a) = p.age {
        parts.push(format!("Age: {a} years old"));
    }
    if let Some(s) = p.sex.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("Gender: {s}"));
    }
    if let Some(h) = p.height_in {
        parts.push(format!("Height: {} inches ({}'{}\")", h.round() as i64, (h / 12.0).floor() as i64, (h % 12.0).floor() as i64));
    }
    if let Some(w) = p.weight_lb {
        parts.push(format!("Weight: {} lbs", w.round() as i64));
    }
    parts.push(format!("Timezone: {}", clock.zone()));
    parts.join(". ")
}

/// A summary of older messages, stood in for them when the thread is long.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// Messages up to this id are covered.
    pub upto: u64,
    pub text: String,
}

/// The thread as the model reads it: the summary, then "User:" / "Trainer:" lines.
pub fn thread(data: &Data) -> Vec<String> {
    let s = data.state_summary();
    let mut out = Vec::new();
    if let Some(s) = &s {
        out.push(format!("(Compressed Context) {}", s.text));
    }
    let upto = s.map_or(0, |s| s.upto);
    for m in data.chat.iter().filter(|m| m.role != Role::Card && !m.text.trim().is_empty() && m.id > upto) {
        out.push(format!("{}: {}", if m.role == Role::User { "User" } else { "Trainer" }, m.text));
    }
    out
}

/// Past 150 messages after the summary: the prompt that folds the oldest 50
/// in (the original's chat compression prompt) and the id it will cover.
pub fn compression(data: &Data) -> Option<(String, u64)> {
    let prev = data.state_summary();
    let upto = prev.as_ref().map_or(0, |s| s.upto);
    let open: Vec<_> = data.chat.iter().filter(|m| m.role != Role::Card && !m.text.trim().is_empty() && m.id > upto).collect();
    if open.len() <= THREAD_MAX {
        return None;
    }
    let batch = &open[..SUMMARISE];
    let messages: Vec<String> = batch.iter().map(|m| format!("{}: {}", if m.role == Role::User { "User" } else { "Assistant" }, m.text)).collect();
    let prompt = format!(
        "You are an AI assistant tasked with creating a concise summary of a conversation history.\n\nYour task is to compress the following chat messages into a single, natural summary that preserves key information, context, and any important decisions or data points from the conversation.\n\nGuidelines:\n1. Write in a conversational, assistant voice as if continuing the conversation\n2. Preserve important facts, data, decisions, and context\n3. Keep the summary under 1200 words\n4. Focus on information that might be relevant for future conversations\n5. Maintain chronological flow where important\n6. Include any user preferences, goals, or specific requests that were discussed\n\nPrevious compressed context (if any):\n{}\n\nMessages to compress:\n{}\n\nWrite your summary as a natural continuation of the conversation, as if you're the assistant recapping what was discussed. Start with something like \"Previously in our conversation...\" or similar natural phrasing.",
        prev.map(|s| s.text).unwrap_or_default(),
        messages.join("\n")
    );
    Some((prompt, batch.last().map_or(upto, |m| m.id)))
}

pub fn summarised(data: &mut Data, upto: u64, text: &str) {
    if !text.trim().is_empty() {
        data.set_summary(Some(Summary { upto, text: text.trim().into() }));
    }
}

/// Work for the Mac's model after a call, never during one.
#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    /// The memory note past 12,000 characters.
    Memory,
    /// Typed chat's oldest 50 messages into the summary, up to this id.
    Thread { upto: u64 },
}

/// What is due, with the ask for each.
pub fn jobs(data: &Data) -> Vec<(Job, Request)> {
    let mut out = Vec::new();
    if let Some(p) = data.state.memory.compression_prompt() {
        out.push((Job::Memory, Request { system: String::new(), prompt: p, schema: None }));
    }
    if let Some((p, upto)) = compression(data) {
        out.push((Job::Thread { upto }, Request { system: String::new(), prompt: p, schema: None }));
    }
    out
}

/// A job's answer; a failure leaves things whole, to be tried after the next call.
pub fn job_done(data: &mut Data, job: &Job, answer: Result<&str, &violet::agent::Error>) {
    let Ok(text) = answer else { return };
    match job {
        Job::Memory => {
            data.state.memory.compressed(Some(text));
            data.save_state();
        }
        Job::Thread { upto } => summarised(data, *upto, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::tests::clock;
    use crate::data::tests::open as fresh;

    #[test]
    fn a_typed_turn_runs_data_tools_then_replies() {
        let mut d = fresh("chat");
        let c = clock();
        let (mut turn, req) = Turn::new(&mut d, &c, QUICK_ACTIONS[0].1);
        assert!(req.system.starts_with("\nYou are \"trainer\""));
        assert!(req.system.contains("# User context:\nTimezone: Los Angeles (PST)"));
        assert!(req.system.contains("### create_workout") && !req.system.contains("### set_a_timer"));
        assert!(req.prompt.contains("HARD RULE: Today is 2027-01-01 (Friday).") && req.prompt.ends_with("User: Create a workout for me to do today based on what I've done recently and what my goals are.\n"));
        let first = json!({"reply": "", "tool_calls": [
            {"name": "read_workouts", "arguments": "{}"},
            {"name": "create_workout", "arguments": "{\"workout_name\": \"Quick Legs\", \"commands\": [\"add \\\"Squats x15\\\" --loop 3\"]}"},
            {"name": "set_a_timer", "arguments": "{\"duration\": 30}"}
        ]})
        .to_string();
        let Step::Ask(again) = turn.answer(&mut d, &c, Ok(&first)) else { panic!() };
        assert!(again.prompt.contains("→ create_workout"));
        assert!(again.prompt.contains("← {\"success\":true,\"workout_id\""));
        assert!(again.prompt.contains("Unknown tool 'set_a_timer' was called."));
        assert_eq!(d.plans.len(), 1);
        let step = turn.answer(&mut d, &c, Ok(r###"{"reply": "## Quick Legs\nReady when you are: tap **Start Workout**.", "tool_calls": []}"###));
        assert!(matches!(&step, Step::Done { tools, .. } if tools.len() == 3));
        let last = d.chat.iter().rev().find(|m| m.role == Role::Coach).unwrap();
        assert!(last.text.starts_with("## Quick Legs"));
        // A failed ask is tried twice more.
        let (mut t2, _) = Turn::new(&mut d, &c, "hello");
        let e = violet::agent::Error { code: "offline".into(), message: String::new() };
        assert!(matches!(t2.answer(&mut d, &c, Err(&e)), Step::Ask(_)));
        assert!(matches!(t2.answer(&mut d, &c, Err(&e)), Step::Ask(_)));
        assert!(matches!(t2.answer(&mut d, &c, Err(&e)), Step::Failed(_)));
        let _ = std::fs::remove_dir_all(&d.store.dir);
    }

    #[test]
    fn first_message_check_in_and_preview() {
        let mut d = fresh("chat-open");
        let c = clock();
        open(&mut d, &c);
        assert!(d.chat[0].text.starts_with("Hi, I'm your Violet Trainer. I'd like to get to know"));
        open(&mut d, &c);
        assert_eq!(d.chat.len(), 1, "once only");
        // Said something today already: no check-in.
        assert!(!morning_check_in(&mut d, &c));
        let tomorrow_5am = c.with_ms(c.midnight(c.today() + 1) + 5 * 3_600_000);
        assert!(!morning_check_in(&mut d, &tomorrow_5am), "not before 6 am");
        let tomorrow_7am = c.with_ms(c.midnight(c.today() + 1) + 7 * 3_600_000);
        assert!(morning_check_in(&mut d, &tomorrow_7am));
        assert_eq!(d.chat.last().unwrap().text, CHECK_IN);
        assert_eq!(d.state.unread, 1);
        assert!(!morning_check_in(&mut d, &tomorrow_7am.with_ms(tomorrow_7am.utc_ms + 3_600_000)), "once a day");
        assert_eq!(preview("## Plan\n**Bold** move"), "Plan Bold move");
        assert!(preview(&"word ".repeat(40)).ends_with("..."));
        let _ = std::fs::remove_dir_all(&d.store.dir);
    }

    #[test]
    fn long_threads_fold_the_oldest_fifty() {
        let mut d = fresh("chat-long");
        let c = clock();
        for i in 0..160 {
            d.add_message(if i % 2 == 0 { Role::User } else { Role::Coach }, &format!("message {i}"), false, None, c.utc_ms + i);
        }
        let (prompt, upto) = compression(&d).unwrap();
        assert!(prompt.contains("User: message 0\nAssistant: message 1") && prompt.contains("message 49") && !prompt.contains("message 50"));
        summarised(&mut d, upto, "Previously in our conversation, we counted to 49.");
        let t = thread(&d);
        assert_eq!(t[0], "(Compressed Context) Previously in our conversation, we counted to 49.");
        assert_eq!(t[1], "User: message 50");
        assert_eq!(t.len(), 111);
        assert!(compression(&d).is_none());
        assert_eq!(d.chat.len(), 160, "the screen keeps the whole history");
        // After-call jobs: memory past its threshold is compressed once answered.
        assert!(jobs(&d).is_empty());
        d.state.memory.write(&"x".repeat(12_500), "2027-01-01");
        d.state.memory.write("one more", "2027-01-01");
        let j = jobs(&d);
        assert_eq!(j.len(), 1);
        assert!(j[0].1.prompt.starts_with("You are compressing user memory notes."));
        let e = violet::agent::Error { code: "offline".into(), message: String::new() };
        job_done(&mut d, &j[0].0, Err(&e));
        assert_eq!(jobs(&d).len(), 1, "kept whole, tried again");
        job_done(&mut d, &j[0].0, Ok("Short summary."));
        assert!(jobs(&d).is_empty() && d.state.memory.text == "Short summary.");
        let _ = std::fs::remove_dir_all(&d.store.dir);
    }
}
