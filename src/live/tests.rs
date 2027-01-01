//! The call controller against a fake link and a fake connector: what it
//! sends the coach for tools, touches, timers, mute, drops and End.
use super::*;
use crate::clock::tests::clock;
use crate::data::tests::open;
use crate::engine::intake;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Everything the app sent, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Sent {
    Result { id: String, output: String, reply: bool },
    Nudge { text: String, reply: bool, key: Option<String> },
    Cancel(String),
    Context(String),
    Instructions { system: String, tools: Vec<String>, kickoff: Option<String>, persona: String },
    Mute(bool),
    Interrupt,
    End,
}

#[derive(Default)]
pub struct Wire {
    pub sent: Vec<Sent>,
    pub events: VecDeque<Event>,
    pub configs: Vec<SessionConfig>,
    /// Start results to give, in order (Ok when empty).
    pub starts: VecDeque<Result<(), Error>>,
}

pub type Shared = Arc<Mutex<Wire>>;

pub struct FakeLink(pub Shared);

impl CoachLink for FakeLink {
    fn poll(&mut self) -> Option<Event> {
        self.0.lock().unwrap().events.pop_front()
    }
    fn wait(&mut self, _: Duration) -> Option<Event> {
        self.poll()
    }
    fn tool_result(&mut self, id: &str, output: &str, reply: bool) {
        self.0.lock().unwrap().sent.push(Sent::Result { id: id.into(), output: output.into(), reply });
    }
    fn nudge(&mut self, n: &Nudge) {
        self.0.lock().unwrap().sent.push(Sent::Nudge { text: n.text.clone(), reply: n.reply, key: n.key.clone() });
    }
    fn cancel_nudge(&mut self, key: &str) {
        self.0.lock().unwrap().sent.push(Sent::Cancel(key.into()));
    }
    fn context(&mut self, text: &str) {
        self.0.lock().unwrap().sent.push(Sent::Context(text.into()));
    }
    fn instructions(&mut self, system: &str, tools: &[Tool], kickoff: Option<&str>, persona: &str) {
        self.0.lock().unwrap().sent.push(Sent::Instructions {
            system: system.into(),
            tools: tools.iter().map(|t| t.name.clone()).collect(),
            kickoff: kickoff.map(String::from),
            persona: persona.into(),
        });
    }
    fn mute(&mut self, on: bool) {
        self.0.lock().unwrap().sent.push(Sent::Mute(on));
    }
    fn interrupt(&mut self) {
        self.0.lock().unwrap().sent.push(Sent::Interrupt);
    }
    fn end(&mut self) {
        self.0.lock().unwrap().sent.push(Sent::End);
    }
}

pub struct FakeConnector(pub Shared);

impl Connector for FakeConnector {
    fn start(&mut self, cfg: &SessionConfig) -> Result<Box<dyn CoachLink>, Error> {
        let mut w = self.0.lock().unwrap();
        w.configs.push(cfg.clone());
        match w.starts.pop_front() {
            Some(Err(e)) => Err(e),
            _ => Ok(Box::new(FakeLink(self.0.clone()))),
        }
    }
}

struct Call {
    wire: Shared,
    live: Live,
    data: Data,
    clock: Clock,
}

impl Call {
    fn new(tag: &str) -> Call {
        let wire: Shared = Arc::default();
        Call { live: Live::new(Box::new(FakeConnector(wire.clone()))), wire, data: open(tag), clock: clock() }
    }
    fn push(&self, e: Event) {
        self.wire.lock().unwrap().events.push_back(e);
    }
    fn pump(&mut self) -> Vec<Update> {
        self.live.pump(&mut self.data, &self.clock)
    }
    fn later(&mut self, ms: i64) -> Vec<Update> {
        self.clock = self.clock.with_ms(self.clock.utc_ms + ms);
        self.pump()
    }
    fn sent(&self) -> Vec<Sent> {
        std::mem::take(&mut self.wire.lock().unwrap().sent)
    }
    fn tool(&mut self, id: &str, name: &str, args: serde_json::Value) -> Vec<Update> {
        self.push(Event::Tool { id: id.into(), name: name.into(), arguments: args.to_string() });
        self.pump()
    }
    fn ready(&mut self) -> Vec<Update> {
        self.push(Event::Ready { backend: "codex".into(), voice: "ash".into() });
        self.pump()
    }
    fn finished_intake(&mut self) {
        for s in 1..=6 {
            intake::command(&mut self.data.state.intake, &[format!("add \"fact {s}\" --after {s}")]).unwrap();
        }
    }
    fn plan(&mut self) -> String {
        let mut b = Board::default();
        for c in [r#"add "Goblet Squat 3x10" --loop 3"#, r#"add "Plank [45s]" --loop 2"#] {
            b.run(c).unwrap();
        }
        self.data.add_plan("Legs", b, &self.clock)
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data.store.dir);
    }
}

#[test]
fn a_first_call_starts_in_the_intake_with_the_welcome() {
    let mut c = Call::new("live-first");
    assert_eq!(c.live.start(&mut c.data, &c.clock.clone(), false), vec![Update::Connecting]);
    let cfg = c.wire.lock().unwrap().configs[0].clone();
    assert_eq!(cfg.persona, "intake");
    assert_eq!(cfg.kickoff, personas::FIRST_CALL);
    assert!(cfg.tools.iter().any(|t| t.name == "trainer_intake_command"));
    let up = c.ready();
    assert!(up.contains(&Update::Ready { backend: "codex".into(), welcome: true }));
    assert!(c.data.chat.iter().any(|m| m.card == Some(Card::Welcome)));
    // Only final words are kept, as heard.
    c.push(Event::User { text: "I want to get".into(), final_: false });
    c.push(Event::User { text: "I want to get stronger".into(), final_: true });
    c.push(Event::Coach { text: "Great, strength it is. How often".into(), final_: true, heard: false });
    c.push(Event::User { text: "  ".into(), final_: true });
    c.pump();
    let talk: Vec<(Role, String)> = c.data.chat.iter().filter(|m| m.role != Role::Card).map(|m| (m.role, m.text.clone())).collect();
    assert_eq!(talk, vec![(Role::User, "I want to get stronger".into()), (Role::Coach, "Great, strength it is. How often".into())]);
    // A tool call is answered at once, with a reply asked for.
    let up = c.tool("t1", "trainer_intake_command", serde_json::json!({"commands": ["add \"Get stronger\" --after 2"]}));
    assert!(up.contains(&Update::IntakeChanged));
    match &c.sent()[..] {
        [Sent::Result { id, output, reply: true }] => {
            assert_eq!(id, "t1");
            assert!(output.contains("Added step s1 to task 2: 'Get stronger'"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn planner_hands_off_silently_to_the_coach() {
    let mut c = Call::new("live-handoff");
    c.finished_intake();
    c.data.add_message(Role::User, "hi", false, None, c.clock.utc_ms - 7_200_000);
    c.live.start(&mut c.data, &c.clock.clone(), false);
    assert_eq!(c.wire.lock().unwrap().configs[0].persona, "planner");
    c.ready();
    c.sent();
    c.tool("t1", "create_workout", serde_json::json!({"workout_name": "Legs", "commands": ["add \"Goblet Squat 3x10\" --loop 3"]}));
    assert!(matches!(&c.sent()[..], [Sent::Result { reply: true, .. }]));
    c.tool("t2", "handoff_agent", serde_json::json!({"agent_name": "protocoach_live_workout", "prompt": "Workout: Legs. 1 Goblet Squat 3x10, 3 sets."}));
    match &c.sent()[..] {
        [Sent::Instructions { system, tools, kickoff, persona }] => {
            assert!(system.starts_with("You are a personal fitness trainer."));
            assert!(tools.contains(&"celebrate_workout_completion".to_string()) && !tools.contains(&"handoff_agent".to_string()));
            assert_eq!(kickoff.as_deref(), Some("Workout: Legs. 1 Goblet Squat 3x10, 3 sets."));
            assert_eq!(persona, "coach");
        }
        other => panic!("no tool result for a handoff: {other:?}"),
    }
    assert_eq!(c.live.persona, Persona::Coach);
    let live = c.data.state.live.clone().unwrap();
    assert_eq!(live.persona, Persona::Coach);
    assert!(live.plan.is_some());
}

#[test]
fn timers_touch_and_mute_reach_the_coach_as_the_plan_says() {
    let mut c = Call::new("live-coach");
    c.finished_intake();
    let plan = c.plan();
    c.live.start(&mut c.data, &c.clock.clone(), false);
    assert_eq!(c.wire.lock().unwrap().configs[0].persona, "coach");
    c.ready();
    c.sent();
    // Timer start speaks; a replaced timer's nudge is cancelled; the end nudges.
    c.tool("t1", "set_a_timer", serde_json::json!({"exercise_name": "Rest", "reasoning": "rest", "duration": 30}));
    c.tool("t2", "set_a_timer", serde_json::json!({"exercise_name": "Rest", "reasoning": "rest", "duration": 60}));
    let s = c.sent();
    assert!(s.contains(&Sent::Cancel("timer-1".into())));
    assert!(s.contains(&Sent::Result { id: "t2".into(), output: "Timer started for 60 seconds".into(), reply: true }));
    let up = c.later(60_000);
    assert!(up.contains(&Update::TimerFinished { label: "Rest".into() }));
    assert_eq!(c.sent(), vec![Sent::Nudge { text: "Timer ran for 60 seconds and finished".into(), reply: true, key: Some("timer-2".into()) }]);
    // Pausing sends nothing.
    c.tool("t3", "set_a_timer", serde_json::json!({"exercise_name": "Plank", "reasoning": "", "duration": 45}));
    c.sent();
    c.live.timer_pause(&c.clock.clone());
    c.later(90_000);
    assert!(c.sent().is_empty(), "a paused timer leaves the coach silent");
    c.live.timer_dismiss();
    // Touch Done marks the cell, logs it and asks the coach to speak.
    let up = c.live.touch_done(&mut c.data, &c.clock.clone(), None, Some(12), Some(40.0));
    assert!(up.iter().any(|u| matches!(u, Update::Logged(_))));
    assert_eq!(c.data.plan(&plan).unwrap().board.tasks[&1].progress(), "[■··]");
    assert_eq!(c.sent(), vec![Sent::Nudge { text: "User tapped Done: Goblet Squat 3x10 set 1, 12 reps at 40 lb, logged".into(), reply: true, key: Some("touch".into()) }]);
    c.live.touch_skip(&mut c.data, &c.clock.clone(), Some("1.i2"));
    assert_eq!(c.sent(), vec![Sent::Nudge { text: "User tapped Skip: Goblet Squat 3x10 set 2, skipped".into(), reply: true, key: Some("touch".into()) }]);
    // Steppers, unchecking and deleting are silent notes.
    c.live.stepper("the reps for Goblet Squat 3x10 set 3 to 10");
    c.live.uncheck(&mut c.data, &c.clock.clone(), &plan, "1.i2");
    let entry = c.live.tally.entries[0];
    c.live.delete_entry(&mut c.data, &c.clock.clone(), entry);
    let s = c.sent();
    assert!(s.iter().all(|x| matches!(x, Sent::Context(_))), "{s:?}");
    assert_eq!(s.len(), 3);
    assert_eq!(c.data.plan(&plan).unwrap().board.tasks[&1].progress(), "[···]");
    assert!(c.live.tally.entries.is_empty());
    // Mute is told.
    c.live.mute(true);
    assert_eq!(c.sent(), vec![Sent::Mute(true), Sent::Context("The user muted their microphone.".into())]);
    // End: nothing but the end, timers gone, the workout over.
    c.tool("t4", "set_a_timer", serde_json::json!({"exercise_name": "Rest", "reasoning": "", "duration": 60}));
    c.sent();
    let up = c.live.end(&mut c.data);
    assert!(up.contains(&Update::Ended { reason: "end".into() }));
    assert_eq!(c.sent(), vec![Sent::End]);
    assert!(c.live.timers.current.is_none() && !c.live.muted && c.data.state.live.is_none());
    c.later(120_000);
    assert!(c.sent().is_empty());
}

#[test]
fn a_failed_start_retries_once_then_says_why() {
    let mut c = Call::new("live-fail");
    c.finished_intake();
    {
        let mut w = c.wire.lock().unwrap();
        w.starts.push_back(Err(Error { code: "unreachable".into(), message: String::new() }));
        w.starts.push_back(Err(Error { code: "unreachable".into(), message: String::new() }));
    }
    assert_eq!(c.live.start(&mut c.data, &c.clock.clone(), false), vec![Update::Connecting]);
    assert!(c.later(1_000).is_empty(), "the retry is silent");
    let up = c.later(1_000);
    assert_eq!(up, vec![Update::Failed { reason: "No connection to your Mac".into(), code: "unreachable".into() }]);
    assert_eq!(c.wire.lock().unwrap().configs.len(), 2);
    // The scripted coach takes a plan of its own when there is none.
    let up = c.live.start_scripted(&mut c.data, &c.clock.clone());
    assert!(up.iter().any(|u| matches!(u, Update::Say(_))));
    assert!(c.live.scripted());
    // Connecting never lasts past 8 s.
    let mut d = Call::new("live-timeout");
    d.finished_intake();
    d.live.start(&mut d.data, &d.clock.clone(), false);
    d.later(8_000);
    assert!(matches!(d.live.status, Status::Retry { .. }));
    d.later(2_000);
    let up = d.later(8_000);
    assert_eq!(up, vec![Update::Failed { reason: "Connection timed out".into(), code: "timeout".into() }]);
    // A refusal is not retried.
    let mut e = Call::new("live-denied");
    e.wire.lock().unwrap().starts.push_back(Err(Error { code: "mic_denied".into(), message: String::new() }));
    let up = e.live.start(&mut e.data, &e.clock.clone(), false);
    assert!(matches!(&up[..], [Update::Failed { code, .. }] if code == "mic_denied"));
}

#[test]
fn a_drop_keeps_the_workout_and_rejoins_with_the_full_context() {
    let mut c = Call::new("live-drop");
    c.finished_intake();
    let plan = c.plan();
    c.live.start(&mut c.data, &c.clock.clone(), false);
    c.ready();
    c.tool("t1", "set_a_timer", serde_json::json!({"exercise_name": "Rest", "reasoning": "", "duration": 90}));
    c.sent();
    c.push(Event::Ended { reason: "lost".into() });
    let up = c.pump();
    assert!(up.contains(&Update::Lost));
    assert_eq!(up.iter().filter(|u| matches!(u, Update::Notice(_))).count(), 1);
    assert!(c.live.scripted() && c.live.timers.current.is_some(), "timers keep running");
    // Touch works meanwhile and is kept for the coach.
    c.live.touch_done(&mut c.data, &c.clock.clone(), None, Some(10), Some(35.0));
    assert_eq!(c.data.plan(&plan).unwrap().board.tasks[&1].progress(), "[■··]");
    // The rejoin starts a new session with the persona that was active.
    c.later(2_000);
    let cfg = c.wire.lock().unwrap().configs.last().unwrap().clone();
    assert_eq!((cfg.persona.as_str(), cfg.resume, cfg.kickoff.as_str()), ("coach", true, personas::REJOIN));
    assert!(cfg.context.iter().any(|x| x.contains("## 1. Goblet Squat 3x10")));
    let up = c.ready();
    assert!(up.contains(&Update::Rejoined));
    let s = c.sent();
    assert!(matches!(&s[..], [Sent::Context(t)] if t.starts_with("While the call was down: User tapped Done: Goblet Squat 3x10 set 1, 10 reps at 35 lb, logged.")), "{s:?}");
    assert_eq!(c.live.tally.entries.len(), 1, "the log survives the drop");
    // The Agent's own reopen (state lost, then ready) works the same way.
    c.push(Event::State { phase: Phase::Lost, barge_in: false });
    assert!(c.pump().contains(&Update::Lost));
    c.live.stepper("the load to 45 lb");
    let up = c.ready();
    assert!(up.contains(&Update::Rejoined));
    assert!(matches!(&c.sent()[..], [Sent::Context(t)] if t.contains("the load to 45 lb")));
}

#[test]
fn celebration_reaches_the_screen() {
    let mut c = Call::new("live-celebrate");
    c.finished_intake();
    c.plan();
    c.live.start(&mut c.data, &c.clock.clone(), false);
    c.ready();
    let up = c.tool("t1", "celebrate_workout_completion", serde_json::json!({"workout_name": "Legs", "motivational_message": "Strong!", "shareable_message": "Leg day done"}));
    assert!(up.iter().any(|u| matches!(u, Update::Celebrate(x) if x.workout_name == "Legs")));
    assert!(c.sent().contains(&Sent::Result { id: "t1".into(), output: "Workout celebration displayed for 'Legs'".into(), reply: true }));
    assert!(c.live.celebration().is_some());
}

/// A call with a plan, live, a rest timer of `secs` running.
fn live_with_timer(tag: &str, secs: u32) -> (Call, String) {
    let mut c = Call::new(tag);
    c.finished_intake();
    let plan = c.plan();
    c.live.start(&mut c.data, &c.clock.clone(), false);
    c.ready();
    c.tool("t1", "set_a_timer", serde_json::json!({"exercise_name": "Rest", "reasoning": "", "duration": secs}));
    c.sent();
    (c, plan)
}

#[test]
fn a_rejoin_after_a_drop_keeps_trying() {
    let (mut c, _) = live_with_timer("live-rejoin-retry", 900);
    c.push(Event::Ended { reason: "lost".into() });
    c.pump();
    for _ in 0..4 {
        // Each attempt opens, then the Agent says the Mac is unreachable.
        c.later(REJOIN_EVERY_MS);
        assert!(matches!(c.live.status, Status::Connecting { .. }), "{:?}", c.live.status);
        assert!(c.live.scripted(), "the scripted coach covers while the rejoin connects");
        c.push(Event::Error(Error { code: "unreachable".into(), message: String::new() }));
        let up = c.pump();
        assert!(!up.iter().any(|u| matches!(u, Update::Failed { .. })), "{up:?}");
        assert!(matches!(c.live.status, Status::Rejoining { .. }), "{:?}", c.live.status);
    }
    assert!(c.data.state.live.is_some() && c.live.timers.current.is_some());
    c.later(REJOIN_EVERY_MS);
    assert!(c.ready().contains(&Update::Rejoined));
}

#[test]
fn a_timer_or_touch_while_a_rejoin_connects_reaches_the_coach() {
    let (mut c, plan) = live_with_timer("live-rejoin-connecting", 5);
    c.push(Event::Ended { reason: "lost".into() });
    c.pump();
    c.later(2_000);
    assert!(matches!(c.live.status, Status::Connecting { .. }));
    c.live.touch_done(&mut c.data, &c.clock.clone(), None, Some(10), None);
    assert_eq!(c.data.plan(&plan).unwrap().board.tasks[&1].progress(), "[■··]");
    let up = c.later(3_500);
    assert!(up.iter().any(|u| matches!(u, Update::TimerFinished { .. })));
    assert!(matches!(c.live.status, Status::Connecting { .. }));
    assert!(!c.data.chat.iter().any(|m| m.role == Role::User && m.text.contains("Timer finished")), "no made-up user line");
    c.ready();
    let s = c.sent();
    assert!(
        matches!(&s[..], [Sent::Context(t)] if t.contains("User tapped Done: Goblet Squat 3x10 set 1") && t.contains("timer finished while the call was down")),
        "{s:?}"
    );
}

#[test]
fn a_timer_with_no_call_puts_nothing_in_the_chat() {
    let mut c = Call::new("live-timer-idle");
    c.live.timers.start("Rest", "", 5.0, c.clock.utc_ms);
    let up = c.later(5_000);
    assert!(up.iter().any(|u| matches!(u, Update::TimerFinished { .. })));
    assert!(c.data.chat.is_empty(), "{:?}", c.data.chat);
}

#[test]
fn cancelling_a_rejoin_ends_the_call() {
    let (mut c, _) = live_with_timer("live-rejoin-cancel", 90);
    c.push(Event::Ended { reason: "lost".into() });
    c.pump();
    c.later(2_000);
    assert!(matches!(c.live.status, Status::Connecting { .. }));
    let up = c.live.cancel(&mut c.data);
    assert!(up.contains(&Update::Ended { reason: "cancelled".into() }));
    assert_eq!(c.live.status, Status::Idle);
    assert!(c.live.timers.current.is_none(), "End stops every timer");
    assert!(c.data.state.live.is_none());
    assert!(!c.later(90_000).iter().any(|u| matches!(u, Update::TimerFinished { .. })));
}

#[test]
fn a_new_voice_mid_call_rejoins_keeping_the_workout() {
    let (mut c, plan) = live_with_timer("live-voice", 90);
    c.live.touch_done(&mut c.data, &c.clock.clone(), None, Some(10), None);
    c.sent();
    let up = c.live.restart(&mut c.data, &c.clock.clone());
    assert!(!up.iter().any(|u| matches!(u, Update::Ended { .. })), "{up:?}");
    assert!(c.sent().contains(&Sent::End), "the old session ends");
    let cfg = c.wire.lock().unwrap().configs.last().unwrap().clone();
    assert_eq!((cfg.persona.as_str(), cfg.resume, cfg.kickoff.as_str()), ("coach", true, personas::REJOIN));
    assert!(c.live.timers.current.is_some(), "the rest timer keeps running");
    assert_eq!(c.data.state.live.as_ref().and_then(|l| l.plan.clone()), Some(plan));
    assert_eq!(c.live.tally.entries.len(), 1);
    assert!(c.ready().contains(&Update::Rejoined));
    // A restart that cannot reach the Mac keeps trying, the scripted coach covering.
    c.live.restart(&mut c.data, &c.clock.clone());
    c.push(Event::Error(Error { code: "unreachable".into(), message: String::new() }));
    let up = c.pump();
    assert!(!up.iter().any(|u| matches!(u, Update::Failed { .. })), "{up:?}");
    assert!(matches!(c.live.status, Status::Rejoining { .. }) && c.live.scripted());
}
