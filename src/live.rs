//! The live call: Trainer's side of an app session (docs/app-sessions.md in
//! VioletOS). The Agent keeps the microphone and the speaker and the Mac's
//! model is the coach; this runs the tools, feeds the coach what the app
//! knows (touches, timers, mute) and keeps the record of the call.
//!
//! Everything goes through `CoachLink` (the SDK's `violet::agent::Session`
//! on the phone, a fake in the tests) and `Connector` (how a session starts).
//! The UI calls `pump` often (10 Hz); each call answers the tool calls that
//! came in, well within the 5 s the Mac waits, and reports `Update`s.
//!
//! - Start: persona by the start rule, the full start context. A failed
//!   start is retried once, silently, after 2 s; then the reason is shown and
//!   the scripted coach offered. "Connecting" never lasts past 8 s.
//! - A drop mid-workout is said once; timers and the call's log stay, the
//!   scripted coach and touch take over, and the call rejoins with the full
//!   start context and the persona that was active.
//! - End stops every timer and the thinking sound and sends nothing more.
//! - On Violet's call screen (`Surface::Agent`, the default) the Agent draws
//!   the call in purple; Trainer keeps it current with `show` (what's next,
//!   the timer, Done and Skip, the last logged entries), sent when it
//!   changes. A key tapped there is a touch; an aside (the user asking
//!   Violet) holds the coach, and is not a drop.
use crate::clock::Clock;
use crate::data::{self, Card, Celebration, Data, Role};
use crate::engine::{Board, Cell};
use crate::entries::Source;
use crate::fallback::{self, Act, Cue, Scripted};
use crate::personas::{self, Persona};
use crate::timer::Timers;
use crate::tools::{self, Ctx, Effect, Mode, Tally};
use std::time::Duration;
use violet::agent::{Error, Event, Nudge, Phase, Session, SessionConfig, Show, ShowCard, ShowKey, ShowTimer, Surface, Tool};

/// One live session, as the controller uses it.
pub trait CoachLink: Send {
    fn poll(&mut self) -> Option<Event>;
    fn wait(&mut self, timeout: Duration) -> Option<Event>;
    fn tool_result(&mut self, id: &str, output: &str, reply: bool);
    fn nudge(&mut self, n: &Nudge);
    fn cancel_nudge(&mut self, key: &str);
    fn context(&mut self, text: &str);
    fn instructions(&mut self, system: &str, tools: &[Tool], kickoff: Option<&str>, persona: &str);
    fn mute(&mut self, on: bool);
    fn interrupt(&mut self);
    fn end(&mut self);
    /// What the Agent's screen shows (an `Agent`-surface session).
    fn show(&mut self, v: &Show);
}

impl CoachLink for Session {
    fn poll(&mut self) -> Option<Event> {
        Session::poll(self)
    }
    fn wait(&mut self, timeout: Duration) -> Option<Event> {
        Session::wait(self, timeout)
    }
    fn tool_result(&mut self, id: &str, output: &str, reply: bool) {
        Session::tool_result(self, id, output, reply)
    }
    fn nudge(&mut self, n: &Nudge) {
        Session::nudge(self, n)
    }
    fn cancel_nudge(&mut self, key: &str) {
        Session::cancel_nudge(self, key)
    }
    fn context(&mut self, text: &str) {
        Session::context(self, text)
    }
    fn instructions(&mut self, system: &str, tools: &[Tool], kickoff: Option<&str>, persona: &str) {
        Session::instructions(self, system, tools, kickoff, persona)
    }
    fn mute(&mut self, on: bool) {
        Session::mute(self, on)
    }
    fn interrupt(&mut self) {
        Session::interrupt(self)
    }
    fn end(&mut self) {
        Session::end(self)
    }
    fn show(&mut self, v: &Show) {
        Session::show(self, v)
    }
}

/// How a session starts.
pub trait Connector {
    fn start(&mut self, cfg: &SessionConfig) -> Result<Box<dyn CoachLink>, Error>;
}

/// The phone's Agent (`/dev/violet/agent`).
pub struct Agent;

impl Connector for Agent {
    fn start(&mut self, cfg: &SessionConfig) -> Result<Box<dyn CoachLink>, Error> {
        Session::start(cfg).map(|s| Box::new(s) as Box<dyn CoachLink>)
    }
}

/// The one sentence a failed start shows (appendix A5, A12, A26, A132).
pub fn reason(e: &Error) -> String {
    match e.code.as_str() {
        "unreachable" | "offline" | "unavailable" => "No connection to your Mac".into(),
        "timeout" => "Connection timed out".into(),
        "unpaired" => "Authentication failed".into(),
        "mic_denied" | "denied" => "Microphone Access Required. Please enable microphone access in Settings to use voice calls.".into(),
        "in_call" => "Please try again after your call ends".into(),
        "busy" => "Please try again after your call or other audio ends".into(),
        "no_live" => "Live calls need the Violet companion on your Mac, with the phone's Agent in Mac mode.".into(),
        "not_front" => "Open Trainer and unlock the phone to start a call.".into(),
        "too_large" | "invalid" => "The call could not start (Trainer sent something the Agent refused).".into(),
        _ if !e.message.is_empty() => e.message.clone(),
        _ => "The call could not start.".into(),
    }
}

/// Start failures worth the one silent retry (not a refusal by the person).
fn retryable(e: &Error) -> bool {
    !matches!(e.code.as_str(), "mic_denied" | "denied" | "in_call" | "not_front" | "no_live" | "invalid" | "too_large")
}

/// What the screens need to know.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// Spinner and "Connecting...".
    Connecting,
    /// The call is up (success haptic); `welcome`: the first call ever (the card).
    Ready { backend: String, welcome: bool },
    Phase { phase: Phase, barge_in: bool },
    User { text: String, final_: bool },
    Coach { text: String, final_: bool },
    PlanChanged(String),
    IntakeChanged,
    Logged(u64),
    Celebrate(Celebration),
    TimerStarted,
    /// Play the chime (and a short tap on the G Play, in front).
    TimerFinished { label: String },
    /// The thinking sound on or off.
    Thinking(bool),
    /// One sentence for the person.
    Notice(String),
    /// The start failed twice: say why, offer the scripted coach.
    Failed { reason: String, code: String },
    /// The link dropped mid-workout; the scripted coach has the workout.
    Lost,
    /// Back live after a drop.
    Rejoined,
    /// The scripted coach speaks (tones and the cue's text).
    Say(Cue),
    Ended { reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    Idle,
    Connecting { since: i64 },
    /// Waiting to try the start again.
    Retry { at: i64 },
    Live,
    /// The Agent reported the Mac gone; it reopens the session itself.
    Lost { since: i64 },
    /// The session ended under us; trying to start it again at `at`.
    Rejoining { at: i64 },
    /// No live call: the scripted coach alone.
    Scripted,
    Failed,
}

const CONNECT_LIMIT_MS: i64 = 8_000;
const RETRY_MS: i64 = 2_000;
const REJOIN_EVERY_MS: i64 = 5_000;
const THINKING_AFTER_MS: i64 = 1_000;

pub struct Live {
    connector: Box<dyn Connector>,
    link: Option<Box<dyn CoachLink>>,
    pub status: Status,
    pub phase: Phase,
    pub barge_in: bool,
    pub persona: Persona,
    pub muted: bool,
    pub timers: Timers,
    /// What this workout logged; cleared only by End.
    pub tally: Tally,
    pub backend: String,
    /// The words on screen now (partial).
    pub user_words: String,
    pub coach_words: String,
    pub thinking: bool,
    thinking_since: Option<i64>,
    attempts: u32,
    just_log: bool,
    rejoin: bool,
    /// The call dropped (or restarts) mid-workout: the scripted coach covers
    /// until a rejoin is Ready, and the rejoin keeps trying.
    covering: bool,
    welcome: bool,
    scripted: Scripted,
    /// What happened while the call was down, told to the coach on rejoin.
    offline: Vec<String>,
    lost_said: bool,
    celebrated: Option<Celebration>,
    /// Where the session in progress is shown.
    pub surface: Surface,
    /// The last `show` sent on this link (None: nothing yet).
    shown: Option<Show>,
    /// The user is talking to Violet; the coach is held (not a drop).
    pub aside: bool,
}

impl Live {
    pub fn new(connector: Box<dyn Connector>) -> Live {
        Live {
            connector,
            link: None,
            status: Status::Idle,
            phase: Phase::Connecting,
            barge_in: false,
            persona: Persona::Planner,
            muted: false,
            timers: Timers::default(),
            tally: Tally::default(),
            backend: String::new(),
            user_words: String::new(),
            coach_words: String::new(),
            thinking: false,
            thinking_since: None,
            attempts: 0,
            just_log: false,
            rejoin: false,
            covering: false,
            welcome: false,
            scripted: Scripted::default(),
            offline: Vec::new(),
            lost_said: false,
            celebrated: None,
            surface: Surface::App,
            shown: None,
            aside: false,
        }
    }

    /// A call is up or on its way (the quick actions and typed entry hide).
    pub fn active(&self) -> bool {
        !matches!(self.status, Status::Idle | Status::Failed)
    }

    /// The scripted coach has the workout now.
    pub fn scripted(&self) -> bool {
        matches!(self.status, Status::Lost { .. } | Status::Rejoining { .. } | Status::Scripted)
            || (self.covering && matches!(self.status, Status::Connecting { .. } | Status::Retry { .. }))
    }

    pub fn celebration(&self) -> Option<&Celebration> {
        self.celebrated.as_ref()
    }

    /// Tap on Start Workout / Speak (or "Just log").
    pub fn start(&mut self, data: &mut Data, clock: &Clock, just_log: bool) -> Vec<Update> {
        if self.active() {
            return Vec::new();
        }
        self.just_log = just_log;
        self.attempts = 0;
        self.rejoin = data.state.live.is_some();
        self.muted = false;
        if !self.rejoin {
            self.tally = Tally::default();
            self.celebrated = None;
        }
        self.connect(data, clock)
    }

    /// A new voice mid-call: the session starts again as a rejoin, keeping
    /// the timers, the persona, the plan in progress and the tally.
    pub fn restart(&mut self, data: &mut Data, clock: &Clock) -> Vec<Update> {
        if self.status != Status::Live || data.state.live.is_none() {
            return Vec::new();
        }
        if let Some(mut l) = self.link.take() {
            l.end();
        }
        self.rejoin = true;
        self.covering = true;
        self.attempts = 0;
        self.connect(data, clock)
    }

    /// Tap again while connecting: cancel. A rejoin's cancel ends the call.
    pub fn cancel(&mut self, data: &mut Data) -> Vec<Update> {
        if let Some(mut l) = self.link.take() {
            l.end();
        }
        if self.rejoin && matches!(self.status, Status::Connecting { .. } | Status::Retry { .. }) {
            return self.finish(data, "cancelled");
        }
        if matches!(self.status, Status::Connecting { .. } | Status::Retry { .. }) {
            self.status = Status::Idle;
            if !self.rejoin {
                data.state.live = None;
            }
            return vec![Update::Ended { reason: "cancelled".into() }];
        }
        Vec::new()
    }

    fn connect(&mut self, data: &mut Data, clock: &Clock) -> Vec<Update> {
        self.persona = personas::choose(data, clock, self.just_log);
        let cfg = personas::config(data, clock, self.persona, self.rejoin);
        self.welcome = !self.rejoin && cfg.kickoff == personas::FIRST_CALL;
        self.attempts += 1;
        self.surface = cfg.surface;
        self.shown = None;
        self.aside = false;
        match self.connector.start(&cfg) {
            Ok(link) => {
                self.link = Some(link);
                self.status = Status::Connecting { since: clock.utc_ms };
                vec![Update::Connecting]
            }
            Err(e) => self.start_failed(e, data, clock),
        }
    }

    fn start_failed(&mut self, e: Error, data: &mut Data, clock: &Clock) -> Vec<Update> {
        if let Some(mut l) = self.link.take() {
            l.end();
        }
        if self.covering || matches!(self.status, Status::Rejoining { .. } | Status::Lost { .. }) {
            // A rejoin keeps trying while the scripted coach has the workout.
            self.covering = true;
            self.status = Status::Rejoining { at: clock.utc_ms + REJOIN_EVERY_MS };
            return self.dropped(data, clock);
        }
        if self.attempts < 2 && retryable(&e) {
            self.status = Status::Retry { at: clock.utc_ms + RETRY_MS };
            return vec![Update::Connecting];
        }
        self.status = Status::Failed;
        vec![Update::Failed { reason: reason(&e), code: e.code }]
    }

    /// The person chose the scripted coach (after a failed start, or offline).
    pub fn start_scripted(&mut self, data: &mut Data, clock: &Clock) -> Vec<Update> {
        if let Some(mut l) = self.link.take() {
            l.end();
        }
        let id = match data.today_plan(clock) {
            Some(p) if !p.board.complete() => p.id.clone(),
            _ => fallback::offline_plan(data, clock),
        };
        data.state.live = Some(data::Live { persona: Persona::Coach, plan: Some(id.clone()), started: clock.utc_ms, screen: data.state.call_screen });
        data.save_state();
        data.save_plans(clock);
        self.status = Status::Scripted;
        self.persona = Persona::Coach;
        let mut out = vec![Update::PlanChanged(id.clone())];
        let board = data.plan(&id).map(|p| p.board.clone()).unwrap_or_default();
        let acts = self.scripted.next_up(&board);
        out.extend(self.act(acts, data, clock, &id));
        out
    }

    /// Call often (10 Hz): events in, tool answers out, timers, retries.
    pub fn pump(&mut self, data: &mut Data, clock: &Clock) -> Vec<Update> {
        let mut out = Vec::new();
        while let Some(e) = self.link.as_mut().and_then(|l| l.poll()) {
            out.extend(self.event(e, data, clock));
        }
        let now = clock.utc_ms;
        match self.status {
            Status::Connecting { since } if now - since >= CONNECT_LIMIT_MS => {
                out.extend(self.start_failed(Error { code: "timeout".into(), message: String::new() }, data, clock));
            }
            Status::Retry { at } | Status::Rejoining { at } if now >= at => out.extend(self.connect(data, clock)),
            _ => {}
        }
        if let Some(f) = self.timers.tick(now) {
            out.push(Update::TimerFinished { label: f.label.clone() });
            let text = format!("Timer ran for {} seconds and finished", f.secs);
            match self.status {
                Status::Live => {
                    if let Some(l) = self.link.as_mut() {
                        l.nudge(&Nudge { text, reply: true, key: Some(format!("timer-{}", f.id)), expires_ms: 60_000, urgent: false });
                    }
                }
                _ if self.scripted() => {
                    self.offline.push(format!("The {} timer finished while the call was down.", f.label));
                    if let Some(id) = active_plan(data) {
                        let board = data.plan(&id).map(|p| p.board.clone()).unwrap_or_default();
                        let acts = self.scripted.timer_finished(&board);
                        out.extend(self.act(acts, data, clock, &id));
                    }
                }
                // No call at all: the chime alone (nothing is put in the person's mouth).
                _ => {}
            }
        }
        let want = self.thinking_since.is_some_and(|t| now - t >= THINKING_AFTER_MS) && self.status == Status::Live;
        if want != self.thinking {
            self.thinking = want;
            out.push(Update::Thinking(want));
        }
        out.extend(data.notices.drain(..).map(Update::Notice));
        self.sync_show(data, clock);
        out
    }

    /// What the Agent's screen should show now: what's next (or in
    /// progress), a short status, the timer, Done and Skip, and the call's
    /// last three logged entries, newest first.
    pub fn show_for(&self, data: &Data, clock: &Clock) -> Show {
        let plan = active_plan(data)
            .and_then(|id| data.plan(&id))
            .or_else(|| data.today_plan(clock).filter(|_| self.persona == Persona::Coach));
        let started = data.state.live.as_ref().map_or(i64::MAX, |l| l.started);
        let logged: Vec<&crate::entries::Entry> = data.entries.iter().rev().filter(|e| e.at >= started).take(violet::agent::SHOW_CARDS).collect();
        let last = logged.first().map(|e| format!("Last: {}", e.text));
        let mut v = Show::default();
        match plan.map(|p| (p, fallback::next(&p.board))) {
            Some((p, Some(spot))) => {
                v.title = step_words(&p.board, &spot);
                let mut after = p.board.clone();
                let then = after.run(&format!("done {}", spot.selector(&p.board))).ok().and_then(|_| fallback::next(&after));
                v.line = match then {
                    Some(t) => format!("Then: {}", step_words(&after, &t)),
                    None => last.unwrap_or_else(|| "The last one".into()),
                };
                v.keys = vec![ShowKey { id: "done".into(), label: "Done".into() }, ShowKey { id: "skip".into(), label: "Skip".into() }];
            }
            Some((p, None)) => {
                v.title = p.name.clone();
                v.line = "Workout complete".into();
            }
            None => {
                let intake = &data.state.intake;
                match self.persona {
                    Persona::Planner | Persona::Passive => v.title = self.persona.indicator().into(),
                    _ if !crate::engine::intake::finished(intake) => {
                        v.title = "Fitness Profile".into();
                        let filled = crate::engine::intake::sections(intake).iter().filter(|s| !s.facts.is_empty()).count();
                        v.line = format!("{filled}/6 complete");
                    }
                    p => v.title = p.indicator().into(),
                }
                if v.line.is_empty() {
                    v.line = last.unwrap_or_default();
                }
            }
        }
        if let Some(t) = &self.timers.current {
            v.timer = Some(match t.run {
                crate::timer::Run::Running { end_ms } => ShowTimer { label: t.label.clone(), end_ms, paused_ms: None },
                crate::timer::Run::Paused { left_ms } => ShowTimer { label: t.label.clone(), end_ms: 0, paused_ms: Some(left_ms.clamp(0, u32::MAX as i64) as u32) },
            });
        }
        v.cards = logged
            .iter()
            .map(|e| ShowCard {
                title: e.text.clone(),
                line: match e.kcal.map(|k| k.round() as i64).filter(|k| *k > 0) {
                    Some(k) => format!("Logged \u{b7} {k} Calories"),
                    None => "Logged".into(),
                },
            })
            .collect();
        v
    }

    /// Keep the Agent's screen current: a `show` when what it shows changed.
    fn sync_show(&mut self, data: &Data, clock: &Clock) {
        if self.surface != Surface::Agent || self.status != Status::Live || self.link.is_none() {
            return;
        }
        let v = self.show_for(data, clock);
        if self.shown.as_ref() == Some(&v) {
            return;
        }
        if let Some(l) = self.link.as_mut() {
            l.show(&v);
        }
        self.shown = Some(v);
    }

    fn event(&mut self, e: Event, data: &mut Data, clock: &Clock) -> Vec<Update> {
        let mut out = Vec::new();
        match e {
            Event::Ready { backend, .. } => {
                let was = self.status;
                self.status = Status::Live;
                self.covering = false;
                self.backend = backend.clone();
                self.lost_said = false;
                let plan = data.today_plan(clock).map(|p| p.id.clone()).filter(|_| self.persona == Persona::Coach);
                match &mut data.state.live {
                    Some(l) => l.persona = self.persona,
                    None => {
                        let screen = if self.surface == Surface::Agent { data::CallScreen::Violet } else { data::CallScreen::Trainer };
                        data.state.live = Some(data::Live { persona: self.persona, plan, started: clock.utc_ms, screen })
                    }
                }
                data.save_state();
                if self.muted {
                    if let Some(l) = self.link.as_mut() {
                        l.mute(true);
                    }
                }
                if matches!(was, Status::Lost { .. } | Status::Rejoining { .. }) || (self.rejoin && was != Status::Live) {
                    self.tell_offline();
                    out.push(Update::Rejoined);
                }
                out.push(Update::Ready { backend, welcome: self.welcome });
                if self.welcome {
                    data.add_message(Role::Card, "", true, Some(Card::Welcome), clock.utc_ms);
                    self.welcome = false;
                }
            }
            Event::State { phase, barge_in } => {
                self.phase = phase;
                self.barge_in = barge_in;
                self.thinking_since = match phase {
                    Phase::Thinking => self.thinking_since.or(Some(clock.utc_ms)),
                    _ => None,
                };
                if phase == Phase::Lost && self.status == Status::Live {
                    self.status = Status::Lost { since: clock.utc_ms };
                    out.extend(self.dropped(data, clock));
                }
                out.push(Update::Phase { phase, barge_in });
            }
            Event::User { text, final_ } => {
                if final_ {
                    self.user_words.clear();
                    if !text.trim().is_empty() {
                        data.add_message(Role::User, text.trim(), true, None, clock.utc_ms);
                    }
                } else {
                    self.user_words = text.clone();
                }
                out.push(Update::User { text, final_ });
            }
            Event::Coach { text, final_, .. } => {
                if final_ {
                    self.coach_words.clear();
                    if !text.trim().is_empty() {
                        data.add_message(Role::Coach, text.trim(), true, None, clock.utc_ms);
                    }
                } else {
                    self.coach_words = text.clone();
                }
                out.push(Update::Coach { text, final_ });
            }
            Event::Tool { id, name, arguments } => out.extend(self.tool(&id, &name, &arguments, data, clock)),
            Event::Error(e) => {
                if matches!(self.status, Status::Connecting { .. }) {
                    out.extend(self.start_failed(e, data, clock));
                } else if e.code != "failed" {
                    // The rest come just before Ended; that decides.
                } else if !e.message.is_empty() {
                    eprintln!("trainer: a turn failed: {}", e.message);
                }
            }
            Event::Key { id } => match id.as_str() {
                // a key on the Agent's screen is the touch row's Done or Skip
                "done" => out.extend(self.touch_done(data, clock, None, None, None)),
                "skip" => out.extend(self.touch_skip(data, clock, None)),
                _ => {}
            },
            Event::Aside { on } => {
                // The Mac holds the coach and its nudges meanwhile; the call goes on.
                self.aside = on;
            }
            Event::Ended { reason } => {
                self.link = None;
                match (self.status, reason.as_str()) {
                    (Status::Connecting { .. }, r) if r != "user" => {
                        out.extend(self.start_failed(Error { code: if r == "lost" { "unreachable".into() } else { r.into() }, message: String::new() }, data, clock));
                    }
                    (Status::Live | Status::Lost { .. }, "lost" | "error" | "frozen") if data.state.live.is_some() => {
                        // Dropped under us: keep the workout, rejoin with the persona that was active.
                        let was_live = self.status == Status::Live;
                        self.status = Status::Rejoining { at: clock.utc_ms + RETRY_MS };
                        self.rejoin = true;
                        self.covering = true;
                        self.attempts = 0;
                        if was_live {
                            out.extend(self.dropped(data, clock));
                        }
                    }
                    _ => out.extend(self.finish(data, &reason)),
                }
            }
        }
        out
    }

    /// Said once: the call dropped; timers and the log stay.
    fn dropped(&mut self, data: &mut Data, clock: &Clock) -> Vec<Update> {
        let mut out = Vec::new();
        if self.thinking {
            self.thinking = false;
            out.push(Update::Thinking(false));
        }
        self.thinking_since = None;
        if !self.lost_said {
            self.lost_said = true;
            out.push(Update::Lost);
            out.push(Update::Notice("Lost the connection to your Mac. Your timers and log are kept; tap Done or Skip until the call is back.".into()));
            if let Some(id) = active_plan(data) {
                let board = data.plan(&id).map(|p| p.board.clone()).unwrap_or_default();
                if self.timers.current.is_none() {
                    let acts = self.scripted.next_up(&board);
                    out.extend(self.act(acts, data, clock, &id));
                }
            }
        }
        out
    }

    fn tell_offline(&mut self) {
        if self.offline.is_empty() {
            return;
        }
        let text = format!("While the call was down: {}", self.offline.join(" "));
        self.offline.clear();
        if let Some(l) = self.link.as_mut() {
            l.context(&text);
        }
    }

    fn tool(&mut self, id: &str, name: &str, arguments: &str, data: &mut Data, clock: &Clock) -> Vec<Update> {
        let mut cx = Ctx { data, clock, timers: &mut self.timers, tally: &mut self.tally };
        let outcome = tools::run(name, arguments, Mode::Call, &mut cx);
        let mut out = Vec::new();
        let Some(link) = self.link.as_mut() else { return out };
        // The silent notes go first, so the reply the result asks for sees them.
        for e in &outcome.effects {
            match e {
                Effect::Context(t) => link.context(t),
                Effect::CancelNudge(k) => link.cancel_nudge(k),
                _ => {}
            }
        }
        if let Some(text) = &outcome.output {
            link.tool_result(id, text, outcome.reply);
        }
        for e in outcome.effects {
            match e {
                Effect::Handoff { to, prompt } => {
                    self.persona = to;
                    let tools = tools::for_persona(to);
                    link.instructions(&to.system(clock), &tools, Some(&prompt), to.label());
                    let today = data.today_plan(clock).map(|p| p.id.clone());
                    if let Some(l) = data.state.live.as_mut() {
                        l.persona = to;
                        if to == Persona::Coach && l.plan.is_none() {
                            l.plan = today;
                        }
                    }
                    data.save_state();
                }
                Effect::PlanChanged(p) => {
                    if let Some(l) = data.state.live.as_mut() {
                        if l.plan.is_none() && matches!(self.persona, Persona::Coach | Persona::Planner) {
                            l.plan = Some(p.clone());
                            data.save_state();
                        }
                    }
                    out.push(Update::PlanChanged(p));
                }
                Effect::Celebrate(c) => {
                    self.celebrated = Some(c.clone());
                    out.push(Update::Celebrate(c));
                }
                Effect::Logged(i) => out.push(Update::Logged(i)),
                Effect::TimerStarted => out.push(Update::TimerStarted),
                Effect::IntakeChanged => out.push(Update::IntakeChanged),
                Effect::Context(_) | Effect::CancelNudge(_) | Effect::MemoryChanged => {}
            }
        }
        out
    }

    /// Run what the scripted coach asked for on the plan `id`.
    fn act(&mut self, acts: Vec<Act>, data: &mut Data, clock: &Clock, id: &str) -> Vec<Update> {
        let mut board = data.plan(id).map(|p| p.board.clone()).unwrap_or_default();
        fallback::apply(&acts, &mut board, &mut self.timers, clock.utc_ms);
        let mut out = Vec::new();
        if data.plan(id).is_some_and(|p| p.board != board) {
            if let Some(p) = data.plan_mut(id) {
                p.board = board;
                p.updated = clock.utc_ms;
            }
            data.save_plans(clock);
            out.push(Update::PlanChanged(id.into()));
        }
        for a in acts {
            match a {
                Act::Say(c) => out.push(Update::Say(c)),
                Act::Start { .. } | Act::Arm { .. } => out.push(Update::TimerStarted),
                Act::Mark { .. } => {}
            }
        }
        out
    }

    /// Done on the screen: marks the cell, logs it, and tells the coach
    /// ("User tapped Done: ..."), who then speaks. `selector` None: the
    /// first open cell.
    pub fn touch_done(&mut self, data: &mut Data, clock: &Clock, selector: Option<&str>, reps: Option<u32>, load: Option<f32>) -> Vec<Update> {
        self.touch(data, clock, selector, Cell::Done, reps, load)
    }

    pub fn touch_skip(&mut self, data: &mut Data, clock: &Clock, selector: Option<&str>) -> Vec<Update> {
        self.touch(data, clock, selector, Cell::Skipped, None, None)
    }

    fn touch(&mut self, data: &mut Data, clock: &Clock, selector: Option<&str>, status: Cell, reps: Option<u32>, load: Option<f32>) -> Vec<Update> {
        let Some(id) = active_plan(data).or_else(|| data.today_plan(clock).map(|p| p.id.clone())) else { return Vec::new() };
        let mut board = data.plan(&id).map(|p| p.board.clone()).unwrap_or_default();
        let sel = match selector {
            Some(s) => s.to_string(),
            None => match fallback::next(&board) {
                Some(spot) => spot.selector(&board),
                None => return vec![Update::Notice("Everything in today's plan is done.".into())],
            },
        };
        let word = if status == Cell::Done { "done" } else { "skip" };
        if let Err(e) = board.run(&format!("{word} {sel}")) {
            return vec![Update::Notice(e)];
        }
        let (title, _) = tools::step_title(&board, &sel).unwrap_or_default();
        let set = set_words(&board, &sel);
        let units = data.state.profile.units.word();
        if let Some(p) = data.plan_mut(&id) {
            p.board = board.clone();
            p.updated = clock.utc_ms;
        }
        data.save_plans(clock);
        let mut out = vec![Update::PlanChanged(id.clone())];
        let what = match (reps, load) {
            (Some(r), Some(l)) => format!("{r} reps at {} {units}", num(l)),
            (Some(r), None) => format!("{r} reps"),
            (None, Some(l)) => format!("at {} {units}", num(l)),
            (None, None) => String::new(),
        };
        let note = if status == Cell::Done && crate::engine::names::is_rest(&title) {
            // a rest is marked, never logged as exercise (no entry, no calories)
            format!("User tapped Done: {title}{set}")
        } else if status == Cell::Done {
            let text = [format!("{title}{set}"), what.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(": ");
            let label = match reps {
                Some(r) => format!("{r} {}", title.split('[').next().unwrap_or(&title).trim()),
                None => title.clone(),
            };
            let mut cx = Ctx { data, clock, timers: &mut self.timers, tally: &mut self.tally };
            let entry = tools::log(&mut cx, &text, &label, &title, Some(id.clone()), Some(sel.clone()), Source::Touch);
            out.push(Update::Logged(entry));
            let metrics = if what.is_empty() { String::new() } else { format!(", {what}") };
            format!("User tapped Done: {title}{set}{metrics}, logged")
        } else {
            format!("User tapped Skip: {title}{set}, skipped")
        };
        match self.status {
            Status::Live => {
                if let Some(l) = self.link.as_mut() {
                    l.nudge(&Nudge { text: note, reply: true, key: Some("touch".into()), expires_ms: 60_000, urgent: false });
                }
            }
            _ if self.scripted() => {
                self.offline.push(format!("{note}."));
                let acts = if status == Cell::Done { self.scripted.done(&board) } else { self.scripted.skipped(&board) };
                out.extend(self.act(acts, data, clock, &id));
            }
            _ => {}
        }
        out
    }

    /// A stepper on the screen changed a number: a silent note.
    pub fn stepper(&mut self, what: &str) {
        self.note(&format!("On the screen the user changed {what}."));
    }

    /// A check box was unticked on the plan: the cell goes back to do, quietly.
    pub fn uncheck(&mut self, data: &mut Data, clock: &Clock, plan: &str, selector: &str) -> Vec<Update> {
        let Some(p) = data.plan_mut(plan) else { return Vec::new() };
        if p.board.run(&format!("undo {selector}")).is_err() {
            return Vec::new();
        }
        p.updated = clock.utc_ms;
        let (title, _) = tools::step_title(&p.board, selector).unwrap_or_default();
        let set = set_words(&p.board, selector);
        data.save_plans(clock);
        self.note(&format!("The user unchecked {title}{set} on the plan; it is to do again."));
        vec![Update::PlanChanged(plan.into())]
    }

    /// The trash on a logged card: the entry goes, with it the call's totals,
    /// and a cell it marked is open again.
    pub fn delete_entry(&mut self, data: &mut Data, clock: &Clock, id: u64) -> Vec<Update> {
        let Some(e) = data.delete_entry(id) else { return Vec::new() };
        self.tally.remove(&e);
        data.chat.retain(|m| m.card != Some(Card::Entry { id }));
        data.save_chat();
        let mut out = Vec::new();
        if let (Some(p), Some(sel)) = (&e.plan, &e.sel) {
            if let Some(plan) = data.plan_mut(p) {
                if plan.board.run(&format!("undo {sel}")).is_ok() {
                    plan.updated = clock.utc_ms;
                    data.save_plans(clock);
                    out.push(Update::PlanChanged(p.clone()));
                }
            }
        }
        self.note(&format!("The user deleted the logged entry: {}", e.text));
        out
    }

    fn note(&mut self, text: &str) {
        match self.status {
            Status::Live => {
                if let Some(l) = self.link.as_mut() {
                    l.context(text);
                }
            }
            _ if self.scripted() => self.offline.push(text.into()),
            _ => {}
        }
    }

    /// Mute is privacy only: no audible change; the coach is told.
    pub fn mute(&mut self, on: bool) {
        self.muted = on;
        if let Some(l) = self.link.as_mut() {
            l.mute(on);
            l.context(if on { "The user muted their microphone." } else { "The user unmuted their microphone." });
        }
    }

    /// The audio output changed (headphones in or out).
    pub fn route(&mut self, words: &str) {
        self.note(&format!("Audio output changed: {words}."));
    }

    /// Tap to interrupt: only while the coach is speaking or thinking.
    pub fn interrupt(&mut self) {
        if matches!(self.phase, Phase::Speaking | Phase::Thinking) {
            if let Some(l) = self.link.as_mut() {
                l.interrupt();
            }
        }
    }

    /// The timer's touch controls: nothing reaches the coach.
    pub fn timer_pause(&mut self, clock: &Clock) {
        self.timers.pause(clock.utc_ms);
    }
    pub fn timer_resume(&mut self, clock: &Clock) {
        self.timers.resume(clock.utc_ms);
    }
    pub fn timer_reset(&mut self) {
        self.timers.reset();
    }
    pub fn timer_dismiss(&mut self) {
        self.timers.dismiss();
    }

    /// The welcome card's "Got it!": a silent note.
    pub fn welcome_dismissed(&mut self, data: &mut Data) {
        data.state.welcome_seen = true;
        data.save_state();
        self.note("User dismissed the welcome message.");
    }

    /// End (button, top edge, app exit): every timer stops, the thinking
    /// sound stops, mute resets, the tally clears, nothing goes to the model.
    pub fn end(&mut self, data: &mut Data) -> Vec<Update> {
        if let Some(mut l) = self.link.take() {
            if self.shown.as_ref().is_some_and(|s| *s != Show::default()) {
                l.show(&Show::default());
            }
            l.end();
        }
        self.finish(data, "end")
    }

    fn finish(&mut self, data: &mut Data, reason: &str) -> Vec<Update> {
        self.link = None;
        self.timers.stop_all();
        self.tally = Tally::default();
        self.muted = false;
        self.thinking_since = None;
        self.user_words.clear();
        self.coach_words.clear();
        self.offline.clear();
        self.scripted = Scripted::default();
        self.status = Status::Idle;
        self.rejoin = false;
        self.covering = false;
        self.shown = None;
        self.aside = false;
        data.state.live = None;
        data.save_state();
        let mut out = Vec::new();
        if self.thinking {
            self.thinking = false;
            out.push(Update::Thinking(false));
        }
        out.push(Update::Ended { reason: reason.into() });
        out
    }
}

/// The plan the workout in progress uses.
fn active_plan(data: &Data) -> Option<String> {
    data.state.live.as_ref().and_then(|l| l.plan.clone()).filter(|id| data.plan(id).is_some())
}

/// "Romanian deadlift \u{b7} set 2 of 3": a step as the call screen's "Next:" line names it.
fn step_words(board: &Board, spot: &fallback::Spot) -> String {
    let set = board.tasks.get(&spot.task).filter(|t| t.rounds() > 1).map_or(String::new(), |_| format!(" \u{b7} set {} of {}", spot.iteration, spot.of.max(1)));
    format!("{}{set}", crate::ui::words::bare(&spot.title))
}

/// " set 2" for a looped task's iteration selector, "" otherwise.
fn set_words(board: &Board, selector: &str) -> String {
    let Ok(sel) = crate::engine::Selector::parse(selector) else { return String::new() };
    match (sel.iteration, board.tasks.get(&(sel.task.max(0) as u32))) {
        (Some(i), Some(t)) if t.rounds() > 1 => format!(" set {i}"),
        _ => String::new(),
    }
}

fn num(x: f32) -> String {
    if (x - x.round()).abs() < 0.05 {
        format!("{}", x.round() as i64)
    } else {
        format!("{x:.1}")
    }
}

#[cfg(test)]
pub mod tests;
