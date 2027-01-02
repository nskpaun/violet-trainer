//! The screens driven as a person would, against the call controller's fake
//! link (live/tests.rs) and a fake model: the call key, a failed start and
//! the scripted coach, the timer's keys, touch Done, a drop, End, typed chat
//! and its cards, the celebration, history, the morning check-in, a voice
//! change during a call, and the confirmations.
use super::layout::{Hit, Kind, Page};
use super::*;
use crate::data::tests::open;
use crate::engine::{intake, Board};
use crate::live::tests::{FakeConnector, Sent, Shared};
use serde_json::json;
use std::collections::VecDeque;
use std::sync::Mutex;
use violet::agent::{Event, Phase};

struct Rig {
    app: App,
    wire: Shared,
    f: Typography,
}

impl Rig {
    fn new(tag: &str, answers: Vec<Result<String, Error>>) -> Rig {
        let wire: Shared = Arc::default();
        let queue = Arc::new(Mutex::new(VecDeque::from(answers)));
        let asker: Asker = Arc::new(move |_| queue.lock().unwrap().pop_front().unwrap_or_else(|| Err(Error { code: "offline".into(), message: String::new() })));
        let c = crate::clock::tests::clock();
        let mut app = App::new(open(tag), Box::new(FakeConnector(wire.clone())), asker, c.clone());
        app.still = Some(c.utc_ms);
        Rig { app, wire, f: Typography::load() }
    }
    fn page(&self) -> Page {
        self.app.page(&self.f)
    }
    /// Every hit on the page (and its sheet).
    fn hits(&self) -> Vec<Hit> {
        let p = self.page();
        p.parts.iter().chain(&p.sheet).filter_map(|x| x.hit).collect()
    }
    /// Every word on the page.
    fn words(&self) -> String {
        let p = self.page();
        let mut out = String::new();
        for part in p.parts.iter().chain(&p.sheet) {
            match &part.kind {
                Kind::Text { lines, .. } | Kind::Bubble { lines, .. } => out += &lines.join(" "),
                Kind::Key { word, .. } | Kind::Chip { word, .. } | Kind::Pill { word, .. } | Kind::SetBox { word, .. } => out += word,
                Kind::Row { first, second, end } => out += &format!("{first} {second} {end}"),
                Kind::Name(n) => out += n,
                Kind::NameLine(n, l) => out += &format!("{n} {l}"),
                Kind::Figure { value, counts } => out += &format!("{value} {counts}"),
                Kind::Group { name, end } => out += &format!("{name} {end}"),
                Kind::Switch { first, .. } => out += first,
                Kind::Stats(cells) => cells.iter().for_each(|(v, w)| out += &format!("{v} {w} ")),
                _ => {}
            }
            out.push('\n');
        }
        out
    }
    fn push(&self, e: Event) {
        self.wire.lock().unwrap().events.push_back(e);
    }
    fn sent(&self) -> Vec<Sent> {
        std::mem::take(&mut self.wire.lock().unwrap().sent)
    }
    fn step(&mut self) {
        self.app.step(&self.f);
    }
    fn later(&mut self, ms: i64) {
        self.app.still = self.app.still.map(|t| t + ms);
        self.step();
    }
    /// Steps until `done` (the model's answers come from other threads).
    fn until(&mut self, done: impl Fn(&App) -> bool) {
        for _ in 0..400 {
            self.step();
            if done(&self.app) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("never happened");
    }
    fn finished_intake(&mut self) {
        for s in 1..=6 {
            intake::command(&mut self.app.data.state.intake, &[format!("add \"fact {s}\" --after {s}")]).unwrap();
        }
    }
    fn plan(&mut self) -> String {
        let c = self.app.clock();
        let mut b = Board::default();
        for cmd in [r#"add "Goblet Squat 3x10" --loop 3"#, r#"add "Plank [45s]" --loop 2"#] {
            b.run(cmd).unwrap();
        }
        self.app.data.add_plan("Legs", b, &c)
    }
    fn ready(&mut self) {
        self.push(Event::Ready { backend: "codex".into(), voice: "spencer".into() });
        self.push(Event::State { phase: Phase::Listening, barge_in: false });
        self.step();
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.app.data.store.dir);
    }
}

#[test]
fn the_call_key_connects_cancels_and_goes_into_the_call() {
    let mut r = Rig::new("ui-call-key", Vec::new());
    assert!(r.words().contains("Speak"), "Speak until the Fitness Profile is done");
    r.finished_intake();
    assert!(r.words().contains("Start Workout"));
    assert!(r.hits().contains(&Hit::Quick(0)) && r.hits().contains(&Hit::JustLog));
    r.app.act(Hit::Call);
    assert_eq!(r.app.screen, Screen::Call, "one tap goes into the call");
    assert!(r.words().contains("Connecting..."));
    assert!(!r.hits().contains(&Hit::End), "End comes once connected");
    r.app.act(Hit::Call);
    assert_eq!(r.app.screen, Screen::Today, "tapping again cancels");
    assert!(!r.app.live.active());
    r.app.act(Hit::Call);
    r.app.act(Hit::Back);
    assert!(!r.hits().contains(&Hit::Quick(0)), "the quick actions hide while connecting");
    assert!(r.words().contains("Connecting..."), "and Today's key says so too");
    r.app.act(Hit::Call);
    assert!(!r.app.live.active(), "where it cancels too");
    r.app.act(Hit::Call);
    r.ready();
    assert_eq!(r.app.live.status, Status::Live);
    let hits = r.hits();
    assert!(hits.contains(&Hit::End) && hits.contains(&Hit::Mute));
    // the first call ever shows the welcome card; Got it! sends a silent note
    assert!(r.words().contains("Welcome to Trainer") && r.words().contains("Speak naturally"));
    let got = hits.iter().find_map(|h| match h {
        Hit::WelcomeGotIt(m) => Some(*m),
        _ => None,
    });
    r.sent();
    r.app.act(Hit::WelcomeGotIt(got.expect("Got it!")));
    assert_eq!(r.sent(), vec![Sent::Context("User dismissed the welcome message.".into())]);
    assert!(r.words().contains("Tell trainer what you're doing and you'll see what gets logged here."));
    r.app.act(Hit::Mute);
    assert!(r.app.live.muted && r.words().contains("Muted"));
    assert!(r.sent().contains(&Sent::Mute(true)));
    r.app.act(Hit::End);
    assert_eq!(r.app.screen, Screen::Today, "End closes the call screen");
    assert!(!r.app.live.active() && !r.app.live.muted);
    assert_eq!(r.sent(), vec![Sent::End], "End says nothing to the model");
}

#[test]
fn the_timer_counts_down_and_its_keys_tell_the_coach_nothing() {
    let mut r = Rig::new("ui-timer", Vec::new());
    r.finished_intake();
    r.app.act(Hit::Call);
    r.ready();
    r.sent();
    r.push(Event::Tool { id: "t1".into(), name: "set_a_timer".into(), arguments: json!({"exercise_name": "Plank", "reasoning": "hold", "duration": 45}).to_string() });
    r.step();
    assert!(matches!(&r.sent()[..], [Sent::Result { output, .. }] if output == "Timer started for 45 seconds"));
    assert!(r.words().contains("00:45 Plank"), "{}", r.words());
    r.later(1_500);
    assert!(r.words().contains("00:44"), "ceil of what is left: {}", r.words());
    assert!(r.hits().contains(&Hit::TimerPause) && r.hits().contains(&Hit::TimerDismiss) && r.hits().contains(&Hit::TimerReset));
    r.app.act(Hit::TimerPause);
    assert!(r.hits().contains(&Hit::TimerStart) && r.words().contains("Paused"));
    r.later(10_000);
    assert!(r.words().contains("00:44"), "a paused timer stands still");
    r.app.act(Hit::TimerReset);
    assert!(r.words().contains("00:45"));
    r.app.act(Hit::TimerStart);
    r.later(46_000);
    assert!(r.app.live.timers.current.is_none(), "a finished timer leaves by itself");
    let sent = r.sent();
    assert_eq!(sent.len(), 1, "only the finish reaches the coach: {sent:?}");
    assert!(matches!(&sent[0], Sent::Nudge { text, reply: true, .. } if text == "Timer ran for 45 seconds and finished"));
}

#[test]
fn touch_done_logs_the_set_and_the_card_can_be_deleted() {
    let mut r = Rig::new("ui-touch", Vec::new());
    r.finished_intake();
    r.plan();
    r.app.act(Hit::Call);
    r.ready();
    assert_eq!(r.app.live.persona, crate::personas::Persona::Coach);
    r.sent();
    assert!(r.words().contains("Next: Goblet Squat 3x10 \u{b7} set 1 of 3"), "{}", r.words());
    r.app.act(Hit::TouchDone);
    assert!(r.sent().iter().any(|s| matches!(s, Sent::Nudge { text, .. } if text.starts_with("User tapped Done: Goblet Squat 3x10 set 1"))));
    assert_eq!(r.app.data.entries.len(), 1);
    let id = r.app.data.entries[0].id;
    assert!(r.hits().contains(&Hit::DeleteEntry(id)), "the logged card has a trash key");
    assert!(r.words().contains("Logged"));
    assert!(r.words().contains("set 2 of 3"));
    r.app.act(Hit::TouchSkip);
    assert!(r.words().contains("set 3 of 3"));
    r.app.act(Hit::DeleteEntry(id));
    assert!(r.app.data.entries.is_empty());
    assert!(r.app.live.tally.entries.is_empty(), "and out of the call's totals");
    // the plan screens show the marks, and a set box ticks
    r.app.act(Hit::OpenOverview);
    assert_eq!(r.app.screen, Screen::Overview);
    assert!(r.words().contains("Today's Workout") && r.words().contains("3x"));
    r.app.screen = Screen::Plan;
    let page = r.page();
    let marks: Vec<_> = page
        .parts
        .iter()
        .filter_map(|p| match &p.kind {
            Kind::SetBox { mark, .. } => Some(*mark),
            _ => None,
        })
        .collect();
    assert_eq!(marks[..3], [layout::Mark::Open, layout::Mark::Skipped, layout::Mark::Open], "the deleted set is open again, the skip kept");
    r.app.act(Hit::SetBox(1, 1, 1));
    assert_eq!(r.app.data.entries.len(), 1, "a box ticked on the plan logs the set");
}

#[test]
fn a_failed_start_offers_the_scripted_coach_and_never_hangs_on_connecting() {
    let mut r = Rig::new("ui-failed", Vec::new());
    r.finished_intake();
    r.plan();
    let e = || Err(Error { code: "unreachable".into(), message: String::new() });
    r.wire.lock().unwrap().starts.extend([e(), e()]);
    r.app.act(Hit::Call);
    assert!(r.words().contains("Connecting..."), "the silent retry");
    r.later(2_100);
    assert!(matches!(&r.app.sheet, Some(Sheet::Failed { reason }) if reason == "No connection to your Mac"));
    assert!(r.words().contains("Use Scripted Coach"));
    r.app.act(Hit::Scripted);
    assert_eq!(r.app.screen, Screen::Call);
    assert!(r.app.live.scripted());
    assert!(r.words().contains("Scripted coach"));
    assert!(r.app.cue.is_some(), "the scripted coach says what is next");
    assert!(r.hits().contains(&Hit::TouchDone));
    // a start that never answers is a failure: never a stuck Connecting...
    let mut r = Rig::new("ui-timeout", Vec::new());
    r.finished_intake();
    r.app.act(Hit::Call);
    r.later(8_100);
    r.later(2_100);
    r.later(8_100);
    assert!(matches!(r.app.sheet, Some(Sheet::Failed { .. })), "{:?}", r.app.live.status);
    r.app.act(Hit::Cancel);
    assert_eq!(r.app.screen, Screen::Today);
    // a refused microphone has its own sheet
    let mut r = Rig::new("ui-mic", Vec::new());
    r.wire.lock().unwrap().starts.push_back(Err(Error { code: "mic_denied".into(), message: String::new() }));
    r.app.act(Hit::Call);
    assert_eq!(r.app.sheet, Some(Sheet::Mic));
    assert!(r.words().contains("Microphone Access Required") && r.words().contains("Open Settings") && r.words().contains("Cancel"));
}

#[test]
fn a_drop_is_said_once_and_the_scripted_coach_takes_over() {
    let mut r = Rig::new("ui-drop", Vec::new());
    r.finished_intake();
    r.plan();
    r.app.act(Hit::Call);
    r.ready();
    r.push(Event::State { phase: Phase::Lost, barge_in: false });
    r.step();
    assert!(r.app.notice.as_ref().is_some_and(|(n, _)| n.starts_with("Lost the connection to your Mac.")));
    assert!(r.words().contains("Connection lost"));
    assert!(r.hits().contains(&Hit::TouchDone) && r.hits().contains(&Hit::End));
    r.push(Event::State { phase: Phase::Lost, barge_in: false });
    r.step();
    r.later(7_000);
    assert!(r.app.notice.is_none(), "said once, then it goes");
}

#[test]
fn typed_chat_shows_the_verbs_then_the_reply_and_its_workout_card() {
    let create = json!({"reply": "", "tool_calls": [{"name": "create_workout", "arguments": "{\"workout_name\": \"Quick Legs\", \"commands\": [\"add \\\"Squats x15\\\" --loop 3\"]}"}]}).to_string();
    let reply = json!({"reply": "## Quick Legs\nTap **Start Workout** when you're ready.", "tool_calls": []}).to_string();
    let mut r = Rig::new("ui-chat", vec![Ok(create), Ok(reply)]);
    r.finished_intake();
    r.app.act(Hit::Quick(0));
    assert_eq!(r.app.screen, Screen::Chat);
    assert!(r.app.typing.is_some());
    let verb = r.app.typing.as_ref().unwrap().verbs.word();
    assert!(crate::chat::THINKING_VERBS.iter().any(|v| verb == format!("{v}...")));
    assert!(r.words().contains(&verb));
    let first = r.app.data.chat.iter().find(|m| m.role == Role::User).unwrap().text.clone();
    assert_eq!(first, crate::chat::QUICK_ACTIONS[0].1);
    r.until(|a| a.typing.is_none());
    assert!(r.words().contains("Quick Legs") && r.words().contains("Tap Start Workout when you're ready."), "markdown shown plain: {}", r.words());
    assert!(r.words().contains("Your Workout") && r.words().contains("Ready to start") && r.words().contains("Tap to expand"));
    let card = r.app.data.chat.iter().find(|m| matches!(m.card, Some(Card::Workout { .. }))).unwrap().id;
    r.app.act(Hit::OpenPlan(card));
    assert_eq!(r.app.screen, Screen::Plan);
    assert!(r.words().contains("Workout Plan") && r.words().contains("Set 3"));
    r.app.act(Hit::SharePlan);
    assert!(r.words().contains("## 1. Squats x15"));
    assert!(r.app.copy_text().starts_with("Quick Legs\n\nQuick Legs\n\n## 1. Squats x15\nLoop: 3\u{d7} iterations"));
    r.app.act(Hit::Back);
    assert!(r.app.sheet.is_none());
    // the Today strip shows today's plan now
    r.app.act(Hit::Back);
    r.app.act(Hit::Back);
    assert_eq!(r.app.screen, Screen::Today);
    assert!(r.words().contains("Today's Workout"));
    // a failed ask says so in the chat
    let mut r = Rig::new("ui-chat-fail", Vec::new());
    r.app.act(Hit::OpenChat);
    assert!(r.words().contains("I'd like to get to know about your workout experience"), "the first message of an empty chat");
    r.app.send("hello");
    r.until(|a| a.typing.is_none());
    assert!(r.app.chat_error.as_deref().is_some_and(|e| e.starts_with("Trainer could not answer")));
}

#[test]
fn the_celebration_plays_then_done_leaves_the_call_on() {
    let mut r = Rig::new("ui-celebrate", Vec::new());
    r.finished_intake();
    r.plan();
    r.app.act(Hit::Call);
    r.ready();
    r.app.act(Hit::TouchDone);
    r.push(Event::Tool { id: "c1".into(), name: "celebrate_workout_completion".into(), arguments: json!({"workout_name": "Legs", "motivational_message": "You nailed it!", "shareable_message": "Just crushed leg day!"}).to_string() });
    r.step();
    assert_eq!(r.app.screen, Screen::Celebration);
    let w = r.words();
    assert!(w.contains("Workout Complete!") && w.contains("You nailed it!") && w.contains("Share Achievement") && w.contains("Done"));
    assert!(w.contains("Personal Records"));
    r.app.act(Hit::ShareAchievement);
    assert_eq!(r.app.screen, Screen::Share);
    assert!(r.words().contains("Just crushed leg day!") && r.words().contains("Tracked with Violet"));
    assert!(r.app.copy_text().starts_with("\u{1f3c6} Just crushed leg day!"));
    r.app.act(Hit::ShareToggle(1));
    assert!(!r.app.share_on.calories);
    r.app.act(Hit::Back);
    assert_eq!(r.app.screen, Screen::Celebration);
    r.app.act(Hit::Finish);
    assert_eq!(r.app.screen, Screen::Call, "Done does not end the call");
    assert!(r.app.live.active());
    assert!(!r.words().contains("Share Achievement"), "the card left the call's list");
    r.app.act(Hit::End);
    r.app.act(Hit::OpenChat);
    assert!(r.words().contains("Share Achievement"), "and stays in the chat");
}

#[test]
fn history_lists_by_day_with_calories_and_deletes() {
    let mut r = Rig::new("ui-history", Vec::new());
    r.app.act(Hit::OpenHistory);
    assert!(r.words().contains("No exercise data"));
    let c = r.app.clock();
    let (mut timers, mut tally) = (crate::timer::Timers::default(), crate::tools::Tally::default());
    for (text, ago) in [("30 minute easy run", 86_400_000), ("Goblet squats 3x10 at 40 lb", 0)] {
        let c = c.with_ms(c.utc_ms - ago);
        let mut cx = crate::tools::Ctx { data: &mut r.app.data, clock: &c, timers: &mut timers, tally: &mut tally };
        crate::tools::log(&mut cx, text, text, text, None, None, crate::entries::Source::Coach);
    }
    let w = r.words();
    assert!(w.contains("Today") && w.contains("Yesterday") && w.contains("calories"), "{w}");
    let id = r.app.data.entries[1].id;
    r.app.act(Hit::DeleteEntry(id));
    assert_eq!(r.app.data.entries.len(), 1);
    assert!(!r.words().contains("Goblet"));
}

#[test]
fn the_morning_check_in_comes_after_the_overnight_pass() {
    let pass = json!({"reply": "", "tool_calls": [{"name": "memory_write", "arguments": "{\"content\": \"Legs were heavy on Wednesday.\"}"}]}).to_string();
    let done = json!({"reply": "How are you feeling today?", "tool_calls": []}).to_string();
    let mut r = Rig::new("ui-morning", vec![Ok(pass), Ok(done)]);
    let c = r.app.clock();
    r.app.data.add_message(Role::User, "legs felt heavy", false, None, c.utc_ms - 86_400_000);
    r.app.opened();
    r.until(|a| a.data.state.unread > 0);
    assert_eq!(r.app.data.chat.last().unwrap().text, crate::chat::CHECK_IN);
    assert!(r.words().contains("Message from Your Trainer"));
    r.app.opened();
    r.later(1_000);
    assert_eq!(r.app.data.chat.iter().filter(|m| m.text == crate::chat::CHECK_IN).count(), 1, "once a day");
    r.app.act(Hit::OpenChat);
    assert_eq!(r.app.data.state.unread, 0);
}

#[test]
fn a_new_voice_during_a_call_starts_the_call_again_in_it() {
    let mut r = Rig::new("ui-voice", Vec::new());
    r.finished_intake();
    r.app.act(Hit::Settings);
    assert!(r.words().contains("Choose Voice") && r.words().contains("Spencer"));
    r.app.act(Hit::Voices);
    assert!(r.words().contains("Tap a voice to hear it and make it Trainer's."));
    r.app.act(Hit::Voice(3));
    assert_eq!(r.app.data.state.voice.as_deref(), Some("zoey"));
    assert!(r.wire.lock().unwrap().configs.is_empty(), "no call, nothing restarts");
    r.app.act(Hit::Back);
    r.app.act(Hit::Back);
    r.app.act(Hit::Call);
    r.ready();
    assert_eq!(r.wire.lock().unwrap().configs[0].voice.as_deref(), Some("zoey"));
    r.app.screen = Screen::Voices;
    r.app.act(Hit::Voice(2));
    let configs = r.wire.lock().unwrap().configs.clone();
    assert_eq!(configs.len(), 2, "the call started again");
    assert_eq!(configs[1].voice.as_deref(), Some("bryony"));
    assert!(r.sent().contains(&Sent::End));
}

#[test]
fn clearing_asks_first_and_clears_only_what_it_says() {
    let mut r = Rig::new("ui-clear", Vec::new());
    let c = r.app.clock();
    r.app.data.add_message(Role::User, "hello", false, None, c.utc_ms);
    r.app.data.state.memory.write("Likes short rests.", "2027-01-01");
    r.plan();
    r.app.act(Hit::Settings);
    r.app.act(Hit::ClearHistory);
    assert!(r.words().contains("Are you sure you want to clear all Trainer conversation history? This cannot be undone."));
    r.app.act(Hit::Cancel);
    assert_eq!(r.app.data.chat.len(), 1);
    r.app.act(Hit::ClearHistory);
    r.app.act(Hit::Confirm);
    assert!(r.app.data.chat.is_empty());
    assert!(!r.app.data.state.memory.text.is_empty() && !r.app.data.plans.is_empty(), "memory and plans stay");
    r.app.act(Hit::Memory);
    assert!(r.words().contains("Likes short rests."));
    r.app.act(Hit::ClearMemory);
    r.app.act(Hit::Confirm);
    assert!(r.app.data.state.memory.text.is_empty());
    r.app.act(Hit::Back);
    r.app.act(Hit::ClearAll);
    r.app.act(Hit::Confirm);
    assert!(r.app.data.plans.is_empty());
    assert_eq!(r.app.screen, Screen::Today);
}

#[test]
fn the_fitness_profile_fills_in_live() {
    let mut r = Rig::new("ui-profile", Vec::new());
    r.app.act(Hit::OpenProfile);
    assert!(r.words().contains("Start Your Intake") && r.words().contains("to share your fitness background."));
    intake::command(&mut r.app.data.state.intake, &["add \"Get stronger\" --after 2".to_string()]).unwrap();
    let w = r.words();
    assert!(w.contains("Categories") && w.contains("1/6 Complete") && w.contains("Fitness Goals") && w.contains("1 item") && w.contains("Get stronger"), "{w}");
}

#[test]
fn the_coach_marks_sets_and_next_and_the_overview_follow() {
    let mut r = Rig::new("ui-coach-marks", Vec::new());
    r.finished_intake();
    r.app.act(Hit::Call);
    r.ready();
    r.sent();
    // the plan of the emulator run: a timed warm-up, then sets with a rest step in each
    let plan = json!({"workout_name": "30-Minute Knee-Friendly Full-Body Strength", "commands": [
        "add \"Easy upper-body and hip warm-up [180s]\"",
        "add \"Romanian deadlift sets\" --steps \"Dumbbell Romanian deadlift x8-10\" \"Rest 1min 15s\" --loop 3",
        "add \"Bench press sets\" --steps \"Dumbbell bench press x8-10\" \"Rest 1min 15s\" --loop 3",
        "add \"Glute bridge sets\" --steps \"Glute bridge x12\" \"Rest 45s\" --loop 2"
    ]});
    let tool = |r: &mut Rig, id: &str, name: &str, args: serde_json::Value| {
        r.push(Event::Tool { id: id.into(), name: name.into(), arguments: args.to_string() });
        r.step();
        r.sent()
    };
    tool(&mut r, "c1", "create_workout", plan);
    let ls = tool(&mut r, "c2", "workout_command", json!({"commands": ["ls"]}));
    assert!(matches!(&ls[..], [Sent::Result { output, .. }] if output.contains("1  Easy upper-body and hip warm-up [180s]  [\u{b7}]") && output.contains("s1: Dumbbell Romanian deadlift x8-10")), "{ls:?}");
    assert!(r.words().contains("Next: Easy upper-body and hip warm-up"), "{}", r.words());
    // the warm-up goes unmarked; the coach logs deadlift sets 1 and 2 and runs the rests on the timer
    for (n, reps) in [(1, 10), (2, 9)] {
        let d = format!("Dumbbell Romanian deadlift: {reps} reps with 30-pound dumbbells");
        tool(&mut r, "d", "workout_command", json!({"commands": [format!("done 2.i{n}.s1")], "exercise_entry_description": d}));
        tool(&mut r, "t", "set_a_timer", json!({"exercise_name": "Rest", "reasoning": "rest", "duration": 75}));
    }
    let id = r.app.live_plan().unwrap().id.clone();
    let cells: Vec<_> = crate::ui::words::sections(&r.app.data.plan(&id).unwrap().board)[1].exercises[0].cells.clone();
    assert_eq!(cells, [crate::engine::Cell::Done, crate::engine::Cell::Done, crate::engine::Cell::Todo], "the board the screens read is marked");
    let saved = open_again(&r);
    assert_eq!(saved.plan(&id).unwrap().board, r.app.data.plan(&id).unwrap().board, "and saved");
    assert!(r.words().contains("Next: Rest 1min 15s \u{b7} set 2 of 3"), "Next is past the unmarked warm-up and the rest already run: {}", r.words());
    // Done on the touch row marks what Next says (a rest: marked, never logged as exercise)
    let logged = r.app.data.entries.len();
    r.app.act(Hit::TouchDone);
    assert_eq!(r.app.data.entries.len(), logged, "a rest tapped done logs no entry");
    assert!(r.words().contains("Next: Dumbbell Romanian deadlift x8-10"), "{}", r.words());
    let spot = crate::fallback::next(&r.app.live_plan().unwrap().board).unwrap();
    assert_eq!((spot.task, spot.iteration, spot.step), (2, 3, 1), "set 3 of the deadlifts");
    // the overview ticks each set
    r.app.act(Hit::OpenOverview);
    assert_eq!(r.app.screen, Screen::Overview);
    let marks: Vec<_> = r
        .page()
        .parts
        .iter()
        .filter_map(|p| match &p.kind {
            Kind::SetBox { mark, .. } => Some(*mark),
            _ => None,
        })
        .collect();
    use layout::Mark::{Done, Open};
    assert_eq!(marks.len(), 1 + 6 + 6 + 4, "a box per set of every exercise");
    assert_eq!(marks[..7], [Open, Done, Done, Open, Open, Done, Open], "warm-up open; deadlifts 1 and 2 done; rest 2 done by touch");
}

/// The app's data read back from its store, as after a restart.
fn open_again(r: &Rig) -> crate::data::Data {
    crate::data::Data::open(crate::storage::Store::open(r.app.data.store.dir.clone()), &r.app.clock())
}

#[test]
fn the_call_screen_setting_defaults_to_violet_and_is_kept() {
    let mut r = Rig::new("ui-call-screen", Vec::new());
    r.app.act(Hit::Settings);
    let w = r.words();
    assert!(w.contains("Call screen") && w.contains("Violet") && w.contains("Trainer"), "{w}");
    assert!(r.page().parts.iter().any(|p| matches!(&p.kind, Kind::Chip { word, on: true } if word == "Violet")), "Violet is chosen by default");
    r.app.act(Hit::CallScreen(1));
    assert_eq!(r.app.data.state.call_screen, CallScreen::Trainer);
    assert!(r.page().parts.iter().any(|p| matches!(&p.kind, Kind::Chip { word, on: true } if word == "Trainer")));
    let back = Data::open(r.app.data.store.clone(), &r.app.clock());
    assert_eq!(back.state.call_screen, CallScreen::Trainer, "saved with the other settings");
    r.app.act(Hit::Back);
    r.finished_intake();
    r.app.act(Hit::Call);
    assert_eq!(r.wire.lock().unwrap().configs[0].surface, violet::agent::Surface::App);
    // A state file from before the setting reads as Violet's screen.
    let old: crate::data::State = serde_json::from_str(r#"{"v":1,"next_id":3,"voice":"zoey","live":{"persona":"coach","started":5}}"#).unwrap();
    assert_eq!(old.call_screen, CallScreen::Violet);
    assert_eq!(old.live.unwrap().screen, CallScreen::Violet);
}

#[test]
fn on_violets_screen_trainers_call_screen_still_works_and_says_with_violet() {
    let mut r = Rig::new("ui-agent-surface", Vec::new());
    r.finished_intake();
    r.plan();
    r.app.act(Hit::Call);
    assert_eq!(r.app.screen, Screen::Call, "the start is unchanged: Trainer is in front");
    r.ready();
    assert_eq!(r.wire.lock().unwrap().configs[0].surface, violet::agent::Surface::Agent);
    assert!(r.words().contains("Next: Goblet Squat 3x10 \u{b7} set 1 of 3"));
    assert!(r.hits().contains(&Hit::TouchDone) && r.hits().contains(&Hit::End));
    let shown = r.wire.lock().unwrap().shows.last().cloned().unwrap();
    assert_eq!(shown.title, "Goblet Squat 3x10 \u{b7} set 1 of 3");
    // Done on the Agent's screen marks the plan and Trainer's screen follows.
    r.sent();
    r.push(Event::Key { id: "done".into() });
    r.step();
    assert_eq!(r.app.live_plan().unwrap().board.tasks[&1].progress(), "[■··]");
    assert!(r.words().contains("Next: Goblet Squat 3x10 \u{b7} set 2 of 3"), "{}", r.words());
    assert!(matches!(&r.sent()[..], [Sent::Nudge { .. }]));
    // An aside: "With Violet" on Trainer's own screen, and back.
    r.push(Event::Aside { on: true });
    r.step();
    assert!(r.words().contains("With Violet"), "{}", r.words());
    r.push(Event::Aside { on: false });
    r.step();
    assert!(!r.words().contains("With Violet") && r.words().contains("Listening"));
    r.app.act(Hit::End);
    assert_eq!(r.wire.lock().unwrap().shows.last(), Some(&violet::agent::Show::default()), "End clears the Agent's screen");
}
