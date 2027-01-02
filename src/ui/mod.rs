//! The screens and the event loop (plan 3.4).
//!
//! - **Today**: the one call key ("Speak" until the Fitness Profile is done,
//!   then "Start Workout"), today's plan strip, the quick actions (typed
//!   chats), "Just log", and the ways to the chat, history and profile.
//! - **Call**: the headline (countdown, workout name, or "Fitness Profile"),
//!   the timer's keys, the call's cards, touch Done and Skip, and the key row
//!   (plan or profile, mute, End). The edge of the glass glows while you or
//!   the coach speak.
//! - **Plan** (full, "Workout Plan") and **Overview** ("Today's Workout").
//! - **Profile** (the Fitness Profile), **Chat**, **History**,
//!   **Celebration**, **Share**, **Settings**, **Voices**, **Memory**.
//!
//! The loop pumps the call (`live::Live::pump`, 10 Hz while one is up), runs
//! typed chat and the after-call jobs off the UI thread, plays the chime and
//! the scripted coach's cues (audio.rs), holds the audio stream for the whole
//! call (so Trainer keeps running behind other apps) and shows the timer at
//! the top edge while Trainer is behind. The SDK sends the heartbeat.
mod compose;
mod draw;
mod layout;
mod scenes;
mod screens;
pub(crate) mod words;

use crate::audio::{self, Cmd, Engine};
use crate::chat::{self, Job, Step, Turn};
use crate::clock::Clock;
use crate::coach::Tone;
use crate::data::{CallScreen, Card, Celebration, Data, Role, Units};
use crate::engine::Cell;
use crate::live::{self, Live, Status, Update};
use crate::personas::Persona;
use crate::storage::{self, Store};
use compose::Compose;
use layout::{Hit, Scroll};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use violet::agent::Error;
use violet::faceplate::{self as fp, look, touch::Touch, Typography};
use violet::{device, top, Canvas, Rect, Screen as Glass};

/// While a call is up the loop wakes this often: tool calls are answered well
/// inside the Mac's 5 s and the countdown shows every second.
const PUMP: Duration = Duration::from_millis(100);
/// How long a notice stays.
const NOTICE_MS: i64 = 6_000;
/// The flash after the plan changed.
const FLASH_MS: i64 = 900;
/// The thinking sound's beat.
const THINK_EVERY: Duration = Duration::from_millis(1200);
/// The wake lock lapses after ten minutes; it is taken again before that.
const WAKE_EVERY: Duration = Duration::from_secs(300);
/// A finger that goes this far is moving the page, not pressing a key.
const DRAG: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Screen {
    Today,
    Call,
    Plan,
    Overview,
    Profile,
    Chat,
    History,
    Celebration,
    Share,
    Settings,
    Voices,
    Memory,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Confirm {
    History,
    All,
    Memory,
}

/// What stands over a screen.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Sheet {
    /// The microphone was refused.
    Mic,
    /// The call could not start: why, and the scripted coach offered.
    Failed { reason: String },
    Confirm(Confirm),
    /// The plan as text, to copy.
    PlanText,
    /// The chat's menu.
    ChatMenu,
}

/// Asks the Mac's model (the Agent's `Ask`); a fake in the tests.
pub(crate) type Asker = Arc<dyn Fn(&chat::Request) -> Result<String, Error> + Send + Sync>;

/// A typed message on its way to a reply.
pub(crate) struct Typing {
    turn: Turn,
    rx: Receiver<Result<String, Error>>,
    pub verbs: words::Verbs,
    turned: i64,
    /// The tools this reply has used so far, in order.
    pub tools: Vec<String>,
}

/// Work for the model after a call (or before the morning check-in).
enum Work {
    After(Job, chat::Request),
    Overnight,
}

enum Running {
    After(Job, Receiver<Result<String, Error>>),
    Overnight(Turn, Receiver<Result<String, Error>>),
}

/// The celebration on the screen: its card, and when it came (the ring's clock).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    pub msg: u64,
    pub c: Celebration,
    pub at: f64,
}

/// A finger on the glass: where it came down, on what, and whether it moves the page.
struct Finger {
    x: f32,
    y: f32,
    hit: Option<Hit>,
    drags: bool,
    /// The composer has it.
    typing: bool,
}

pub(crate) struct App {
    pub screen: Screen,
    /// The screens under this one (Back goes there).
    under: Vec<Screen>,
    pub sheet: Option<Sheet>,
    pub data: Data,
    pub live: Live,
    /// The zone, and a still instant (previews, tests); None: the wall clock.
    zone: Clock,
    pub still: Option<i64>,
    asker: Asker,
    pub typing: Option<Typing>,
    /// A typed message that failed, said in the chat.
    pub chat_error: Option<String>,
    work: Vec<Work>,
    running: Option<Running>,
    pub compose: Compose,
    /// The plan the Plan and Overview screens show; None: today's.
    pub plan_id: Option<String>,
    pub collapsed: Vec<u32>,
    pub flash_at: Option<i64>,
    /// Cards taken off the call's list (Done, Got it!).
    pub hidden: Vec<u64>,
    pub shown: Option<Shown>,
    pub share_workout: bool,
    pub share_on: words::Shown,
    pub notice: Option<(String, i64)>,
    /// What the scripted coach said last.
    pub cue: Option<String>,
    engine: Option<Engine>,
    held: bool,
    /// The scripted coach's lines, rendered (48 kHz).
    clips: HashMap<String, Vec<i16>>,
    clips_rx: Option<Receiver<(String, Vec<i16>)>>,
    /// Asking the person for the model and the microphone before a call, one after the other
    /// (the answer to each, and whether the call is "just log").
    asking: Option<(Receiver<Result<(), &'static str>>, bool)>,
    clips_for: Option<String>,
    /// The voice being heard: its index, and the demo on its way.
    pub playing: Option<usize>,
    preview_rx: Option<Receiver<Result<Vec<i16>, Error>>>,
    thought_at: Option<Instant>,
    /// What the top edge says now.
    top_said: String,
    pub in_front: bool,
    scroll: Scroll,
    /// The list keeps its newest in view (the call's cards, the chat).
    stick: bool,
    touch: Touch<Hit>,
    finger: Option<Finger>,
    woke: Option<Instant>,
    seed: u64,
    damage: Rect,
    seen: Option<layout::Page>,
}

fn wall_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn nothing() -> Rect {
    Rect::new(0, 0, 0, 0)
}

fn everything() -> Rect {
    Rect::new(0, 0, violet::W as i32, violet::H as i32)
}

/// A place in points as the device pixels to draw again, a little wider for the give of a key.
fn area([x, y, w, h]: [f32; 4]) -> Rect {
    fp::bounds(x - 4.0, y - 4.0, w + 8.0, h + 8.0)
}

/// The model's answer as text: the JSON a schema asked for, else the words.
fn answer_text(a: violet::agent::Answer) -> String {
    match a.json {
        Some(j) => to_serde(&j).to_string(),
        None => a.text,
    }
}

fn to_serde(j: &violet::agent::Json) -> serde_json::Value {
    use violet::agent::Json;
    match j {
        Json::Null => serde_json::Value::Null,
        Json::Bool(b) => (*b).into(),
        Json::Number(n) => serde_json::Number::from_f64(*n).map_or(serde_json::Value::Null, serde_json::Value::Number),
        Json::String(s) => s.clone().into(),
        Json::Array(a) => a.iter().map(to_serde).collect(),
        Json::Object(o) => serde_json::Value::Object(o.iter().map(|(k, v)| (k.clone(), to_serde(v))).collect()),
    }
}

/// The phone's way of asking: the Agent's `Ask`.
fn agent_asker() -> Asker {
    Arc::new(|r: &chat::Request| r.ask().send().map(answer_text))
}

/// Whether the morning check-in is due (chat::morning_check_in's own test):
/// after 6 am, once a day, for a thread that exists, nothing said since midnight.
fn checkin_due(d: &Data, c: &Clock) -> bool {
    let talk = |m: &&crate::data::Message| m.role != Role::Card;
    c.wall().hour >= 6 && d.state.checkin_day != Some(c.today()) && d.chat.iter().any(|m| talk(&m)) && !d.chat.iter().filter(talk).any(|m| m.at >= c.midnight(c.today()))
}

/// The names of the tools a typed answer calls, read before the turn runs them.
fn calls_in(text: &str) -> Vec<String> {
    serde_json::from_str::<serde_json::Value>(text.trim())
        .ok()
        .and_then(|v| v.get("tool_calls").and_then(|c| c.as_array()).map(|a| a.iter().filter_map(|c| c.get("name").and_then(|n| n.as_str()).map(String::from)).collect()))
        .unwrap_or_default()
}

impl App {
    pub(crate) fn new(data: Data, connector: Box<dyn live::Connector>, asker: Asker, zone: Clock) -> App {
        let seed = zone.utc_ms as u64;
        App {
            screen: Screen::Today,
            under: Vec::new(),
            sheet: None,
            data,
            live: Live::new(connector),
            zone,
            still: None,
            asker,
            typing: None,
            chat_error: None,
            work: Vec::new(),
            running: None,
            compose: Compose::new(),
            plan_id: None,
            collapsed: Vec::new(),
            flash_at: None,
            hidden: Vec::new(),
            shown: None,
            share_workout: false,
            share_on: words::Shown::default(),
            notice: None,
            cue: None,
            engine: None,
            held: false,
            clips: HashMap::new(),
            clips_rx: None,
            asking: None,
            clips_for: None,
            playing: None,
            preview_rx: None,
            thought_at: None,
            top_said: String::new(),
            in_front: true,
            scroll: Scroll::default(),
            stick: false,
            touch: Touch::default(),
            finger: None,
            woke: None,
            seed,
            damage: everything(),
            seen: None,
        }
    }

    /// The app as it was left, on the phone: its files (a first version's
    /// moved over), the Agent for calls and questions, and the morning's check-in.
    fn load() -> App {
        let zone = Clock::now();
        let data = Data::open(Store::open(storage::default_dir()), &zone);
        let mut app = App::new(data, Box::new(live::Agent), agent_asker(), zone);
        app.opened();
        app
    }

    /// On open: the check-in's overnight pass when it is due.
    fn opened(&mut self) {
        let c = self.clock();
        let queued = self.work.iter().any(|w| matches!(w, Work::Overnight)) || matches!(self.running, Some(Running::Overnight(..)));
        if !queued && checkin_due(&self.data, &c) {
            self.work.push(Work::Overnight);
        }
    }

    /// Now, in the phone's zone.
    pub fn clock(&self) -> Clock {
        self.zone.with_ms(self.still.unwrap_or_else(wall_ms))
    }

    fn now(&self) -> i64 {
        self.clock().utc_ms
    }

    /// The ring's clock, seconds.
    fn t(&self) -> f64 {
        match self.still {
            Some(ms) => ms as f64 / 1000.0,
            None => fp::ring::clock(),
        }
    }

    fn go(&mut self, screen: Screen) {
        if screen == self.screen {
            return;
        }
        self.under.push(self.screen);
        if self.under.len() > 8 {
            self.under.remove(0);
        }
        self.enter(screen);
    }

    fn enter(&mut self, screen: Screen) {
        if self.screen == Screen::Chat && screen != Screen::Chat {
            self.compose.close();
        }
        self.screen = screen;
        self.scroll.reset();
        self.stick = matches!(screen, Screen::Call | Screen::Chat);
        self.touch.rest();
        self.finger = None;
        if screen == Screen::Chat {
            let c = self.clock();
            chat::open(&mut self.data, &c);
        }
        self.redraw();
    }

    /// Back to the screen under this one (Today at the bottom).
    fn back(&mut self) {
        if self.sheet.take().is_some() {
            self.redraw();
            return;
        }
        let to = loop {
            match self.under.pop() {
                // (a call that has ended is not gone back to, nor a celebration that is done)
                Some(Screen::Call) if !self.live.active() => continue,
                Some(Screen::Celebration) if self.shown.is_none() => continue,
                Some(s) if s != self.screen => break s,
                Some(_) => continue,
                None => break Screen::Today,
            }
        };
        self.enter(to);
    }

    fn redraw(&mut self) {
        self.damage = everything();
    }

    fn feel(&self, kind: &'static str) {
        if self.in_front && self.still.is_none() {
            fp::feel::haptic(kind);
        }
    }

    fn say(&mut self, text: &str) {
        self.notice = Some((text.into(), self.now() + NOTICE_MS));
        self.redraw();
    }

    // ---------------------------------------------------------------- sound

    fn engine(&mut self) -> Option<&Engine> {
        if self.still.is_some() {
            return None;
        }
        Some(self.engine.get_or_insert_with(Engine::start))
    }

    fn tone(&mut self, tone: Tone, urgent: bool) {
        if let Some(e) = self.engine() {
            e.send(Cmd::Play { clip: None, tone: Some(tone), urgent });
        }
    }

    /// The stream stays open for the whole call: Trainer keeps running behind.
    fn hold(&mut self, on: bool) {
        if on == self.held {
            return;
        }
        self.held = on;
        if let Some(e) = self.engine() {
            e.send(Cmd::Hold(on));
        }
    }

    /// The scripted coach's lines for the plan in progress, rendered once.
    fn fetch_clips(&mut self) {
        if self.still.is_some() {
            return;
        }
        let Some(plan) = self.live_plan().cloned() else { return };
        if self.clips_for.as_deref() == Some(plan.id.as_str()) {
            return;
        }
        self.clips_for = Some(plan.id.clone());
        let lines: Vec<String> = crate::fallback::lines(&plan.board).into_iter().filter(|l| !self.clips.contains_key(l)).take(violet::agent::SPEAK_LINES).collect();
        if lines.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let asked = lines.clone();
            let _ = violet::agent::Speak::new(lines).send_with(
                |c| {
                    let pcm: Vec<i16> = c.mulaw.iter().map(|&b| audio::mulaw(b)).collect();
                    if let Some(line) = asked.get(c.index) {
                        let _ = tx.send((line.clone(), audio::upsample(&pcm)));
                    }
                },
                |_| {},
            );
        });
        self.clips_rx = Some(rx);
    }

    /// The demo line, for the voices screen.
    fn preview(&mut self, i: usize) {
        self.playing = Some(i);
        if self.still.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut pcm = Vec::new();
            let got = violet::agent::Speak::new(vec![words::VOICE_DEMO.into()]).send_with(|c| pcm.extend(c.mulaw.iter().map(|&b| audio::mulaw(b))), |_| {});
            let _ = tx.send(got.map(|_| audio::upsample(&pcm)));
        });
        self.preview_rx = Some(rx);
    }

    // ---------------------------------------------------------------- the call

    /// The one call key.
    fn call_key(&mut self) {
        let c = self.clock();
        match self.live.status {
            Status::Connecting { .. } | Status::Retry { .. } => {
                let ups = self.live.cancel(&mut self.data);
                self.updates(ups);
                if self.screen == Screen::Call {
                    self.back();
                }
            }
            _ if self.live.active() => self.go(Screen::Call),
            _ => self.start_call(&c, false),
        }
    }

    fn start_call(&mut self, c: &Clock, just_log: bool) {
        // On the phone, ask for the model and the microphone first, one prompt at a time and
        // waiting for each answer: `consent` does not wait, and a second prompt asked while the
        // first is up is refused ("not now"), which would end the call before it starts.
        if self.still.is_none() {
            if self.asking.is_some() {
                return;
            }
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(ask_ahead(&["llm", "mic"]));
            });
            self.asking = Some((rx, just_log));
            self.redraw();
            return;
        }
        self.start_call_now(c, just_log);
    }

    fn start_call_now(&mut self, c: &Clock, just_log: bool) {
        self.compose.close();
        let ups = self.live.start(&mut self.data, c, just_log);
        self.go(Screen::Call);
        self.updates(ups);
    }

    /// A new voice while a call is up: the call rejoins in it, keeping the
    /// timers, the persona, the plan in progress and the log.
    fn restart_for_voice(&mut self) {
        let c = self.clock();
        let ups = self.live.restart(&mut self.data, &c);
        self.updates(ups);
    }

    /// What the call said happened.
    pub(crate) fn updates(&mut self, ups: Vec<Update>) {
        if ups.is_empty() {
            return;
        }
        let now = self.now();
        for u in ups {
            match u {
                Update::Connecting | Update::Phase { .. } | Update::User { .. } | Update::Coach { .. } | Update::IntakeChanged | Update::Lost => {}
                Update::Ready { .. } => {
                    self.feel("success");
                    self.hold(true);
                }
                Update::PlanChanged(_) => self.flash_at = Some(now),
                Update::Logged(_) => {
                    self.tone(Tone::Done, false);
                    self.feel("success");
                    self.stick = self.screen == Screen::Call;
                }
                Update::Celebrate(c) => {
                    let msg = self.data.chat.iter().rev().find(|m| matches!(&m.card, Some(Card::Celebration(_)))).map_or(0, |m| m.id);
                    self.shown = Some(Shown { msg, c, at: self.t() });
                    self.tone(Tone::Finish, false);
                    self.feel("success");
                    self.go(Screen::Celebration);
                }
                Update::TimerStarted => self.feel("tick"),
                Update::TimerFinished { .. } => {
                    // The chime is the phone's own; the coach hears a nudge.
                    self.tone(Tone::Done, true);
                    self.feel("success");
                }
                Update::Thinking(on) => self.thought_at = on.then(Instant::now),
                Update::Notice(text) => self.say(&text),
                Update::Failed { reason, code } => {
                    self.sheet = Some(if matches!(code.as_str(), "mic_denied" | "denied") { Sheet::Mic } else { Sheet::Failed { reason } });
                    self.feel("warning");
                }
                Update::Rejoined => self.say("Back with your coach."),
                Update::Say(cue) => {
                    self.fetch_clips();
                    let clip = self.clips.get(&cue.text).cloned();
                    if clip.is_some() || cue.tone.is_some() {
                        if let Some(e) = self.engine() {
                            e.send(Cmd::Play { clip, tone: cue.tone, urgent: false });
                        }
                    }
                    self.cue = Some(cue.text);
                    self.hold(true);
                }
                Update::Ended { .. } => {
                    self.hold(false);
                    self.thought_at = None;
                    self.cue = None;
                    self.hidden.clear();
                    if self.still.is_none() {
                        top::live(None);
                    }
                    self.top_said.clear();
                    for (job, req) in chat::jobs(&self.data) {
                        self.work.push(Work::After(job, req));
                    }
                    if matches!(self.screen, Screen::Call) && self.sheet.is_none() {
                        // (to the screen under the call: Today, or the chat)
                        self.back();
                    }
                }
            }
        }
        self.redraw();
    }

    // ---------------------------------------------------------------- typed chat and the model's jobs

    fn ask(&self, req: chat::Request) -> Receiver<Result<String, Error>> {
        let (tx, rx) = mpsc::channel();
        let asker = self.asker.clone();
        std::thread::spawn(move || {
            let _ = tx.send(asker(&req));
        });
        rx
    }

    /// A typed message (or a quick action): stored at once, then asked.
    pub(crate) fn send(&mut self, text: &str) {
        if self.typing.is_some() || text.trim().is_empty() {
            return;
        }
        let c = self.clock();
        self.chat_error = None;
        let (turn, req) = Turn::new(&mut self.data, &c, text);
        let rx = self.ask(req);
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.typing = Some(Typing { turn, rx, verbs: words::Verbs::new(self.seed), turned: c.utc_ms, tools: Vec::new() });
        self.keep_awake(true);
        self.go(Screen::Chat);
        self.stick = true;
        self.redraw();
    }

    fn typing_news(&mut self) {
        let c = self.clock();
        let now = c.utc_ms;
        let Some(t) = self.typing.as_mut() else { return };
        if now - t.turned >= words::VERB_EVERY_MS as i64 {
            t.verbs.turn();
            t.turned = now;
            self.damage = everything();
        }
        let got = match t.rx.try_recv() {
            Ok(g) => g,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(Error { code: "failed".into(), message: String::new() }),
        };
        if let Ok(text) = &got {
            t.tools.extend(calls_in(text));
        }
        let step = t.turn.answer(&mut self.data, &c, got.as_deref().map_err(|e| e));
        match step {
            Step::Ask(req) => {
                let rx = self.ask(req);
                if let Some(t) = self.typing.as_mut() {
                    t.rx = rx;
                }
            }
            Step::Done { reply, tools } => {
                self.typing = None;
                self.keep_awake(false);
                if tools.iter().any(|t| t == crate::tools::CREATE_WORKOUT || t == crate::tools::WORKOUT_COMMAND) {
                    self.flash_at = Some(c.utc_ms);
                }
                if !self.in_front || self.screen != Screen::Chat {
                    self.data.state.unread += 1;
                    self.data.save_state();
                }
                if !self.in_front && self.still.is_none() {
                    let _ = violet::sys(&format!("notify Trainer has responded: {}", chat::preview(&reply)));
                }
                self.stick = self.screen == Screen::Chat;
            }
            Step::Failed(why) => {
                self.typing = None;
                self.keep_awake(false);
                self.chat_error = Some(why);
            }
        }
        self.redraw();
    }

    /// One job at a time, never during a call.
    fn work_news(&mut self) {
        let c = self.clock();
        match self.running.take() {
            Some(Running::After(job, rx)) => match rx.try_recv() {
                Ok(got) => chat::job_done(&mut self.data, &job, got.as_deref().map_err(|e| e)),
                Err(mpsc::TryRecvError::Empty) => self.running = Some(Running::After(job, rx)),
                Err(mpsc::TryRecvError::Disconnected) => {}
            },
            Some(Running::Overnight(mut turn, rx)) => match rx.try_recv() {
                Ok(got) => match turn.answer(&mut self.data, &c, got.as_deref().map_err(|e| e)) {
                    Step::Ask(req) => {
                        let rx = self.ask(req);
                        self.running = Some(Running::Overnight(turn, rx));
                    }
                    Step::Done { .. } | Step::Failed(_) => self.check_in(),
                },
                Err(mpsc::TryRecvError::Empty) => self.running = Some(Running::Overnight(turn, rx)),
                Err(mpsc::TryRecvError::Disconnected) => self.check_in(),
            },
            None => {}
        }
        if self.running.is_some() || self.live.active() || self.work.is_empty() {
            return;
        }
        match self.work.remove(0) {
            Work::After(job, req) => {
                let rx = self.ask(req);
                self.running = Some(Running::After(job, rx));
            }
            Work::Overnight => {
                let (turn, req) = Turn::overnight(&self.data, &c);
                let rx = self.ask(req);
                self.running = Some(Running::Overnight(turn, rx));
            }
        }
    }

    /// After the overnight pass: the fixed line, unread, and a notification when behind.
    fn check_in(&mut self) {
        let c = self.clock();
        if chat::morning_check_in(&mut self.data, &c) {
            if !self.in_front && self.still.is_none() {
                let _ = violet::sys(&format!("notify Message from Your Trainer: {}", chat::CHECK_IN));
            }
            self.redraw();
        }
    }

    fn keep_awake(&mut self, on: bool) {
        if self.still.is_some() {
            return;
        }
        if on {
            if self.woke.is_none_or(|t| t.elapsed() >= WAKE_EVERY) {
                let _ = violet::sys("wakelock 1");
                self.woke = Some(Instant::now());
            }
        } else if self.woke.take().is_some() {
            let _ = violet::sys("wakelock 0");
        }
    }

    // ---------------------------------------------------------------- what a finger chose

    /// The plan the Plan and Overview screens show.
    pub(crate) fn shown_plan(&self) -> Option<&crate::data::Plan> {
        let c = self.clock();
        match &self.plan_id {
            Some(id) => self.data.plan(id),
            None => self.live_plan().or_else(|| self.data.today_plan(&c)),
        }
    }

    /// The plan of the workout in progress.
    pub(crate) fn live_plan(&self) -> Option<&crate::data::Plan> {
        self.data.state.live.as_ref().and_then(|l| l.plan.as_deref()).and_then(|id| self.data.plan(id))
    }

    /// Whether touches on the shown plan mark it (today's workout, or the one in progress).
    pub(crate) fn plan_takes_touches(&self) -> bool {
        let c = self.clock();
        let Some(shown) = self.shown_plan().map(|p| p.id.clone()) else { return false };
        self.live_plan().map(|p| &p.id) == Some(&shown) || self.data.today_plan(&c).map(|p| &p.id) == Some(&shown)
    }

    pub(crate) fn act(&mut self, hit: Hit) {
        let c = self.clock();
        match hit {
            Hit::Back | Hit::Away => self.back(),
            Hit::Settings => self.go(Screen::Settings),
            Hit::Call => self.call_key(),
            Hit::JustLog => {
                if !self.live.active() {
                    self.start_call(&c, true);
                }
            }
            Hit::Quick(i) => {
                if let Some((_, message)) = chat::QUICK_ACTIONS.get(i) {
                    self.feel("tick");
                    self.send(message);
                }
            }
            Hit::OpenChat => self.go(Screen::Chat),
            Hit::OpenHistory => self.go(Screen::History),
            Hit::OpenProfile => self.go(Screen::Profile),
            Hit::OpenOverview => {
                self.plan_id = None;
                self.go(Screen::Overview);
            }
            Hit::OpenPlan(msg) => {
                self.plan_id = self.data.chat.iter().find(|m| m.id == msg).and_then(|m| match &m.card {
                    Some(Card::Workout { plan }) => Some(plan.clone()),
                    _ => None,
                });
                self.feel("tick");
                self.go(Screen::Plan);
            }
            Hit::Mute => {
                let on = !self.live.muted;
                self.live.mute(on);
                self.feel("tick");
                self.redraw();
            }
            Hit::End => {
                let ups = self.live.end(&mut self.data);
                self.updates(ups);
            }
            Hit::TimerDismiss => {
                self.live.timer_dismiss();
                self.feel("press");
            }
            Hit::TimerPause => {
                self.live.timer_pause(&c);
                self.feel("press");
            }
            Hit::TimerStart => {
                self.live.timer_resume(&c);
                self.feel("tick");
            }
            Hit::TimerReset => {
                self.live.timer_reset();
                self.feel("tick");
            }
            Hit::TouchDone => {
                let ups = self.live.touch_done(&mut self.data, &c, None, None, None);
                self.feel("commit");
                self.updates(ups);
            }
            Hit::TouchSkip => {
                let ups = self.live.touch_skip(&mut self.data, &c, None);
                self.feel("press");
                self.updates(ups);
            }
            Hit::Interrupt => self.live.interrupt(),
            Hit::DeleteEntry(id) => {
                let ups = self.live.delete_entry(&mut self.data, &c, id);
                self.tone(Tone::Tick, false);
                self.updates(ups);
                self.redraw();
            }
            Hit::WelcomeGotIt(msg) => {
                self.live.welcome_dismissed(&mut self.data);
                self.hidden.push(msg);
                self.redraw();
            }
            Hit::CelebrationShare(msg) => {
                let c = self.data.chat.iter().find(|m| m.id == msg).and_then(|m| match &m.card {
                    Some(Card::Celebration(c)) => Some(c.clone()),
                    _ => None,
                });
                if let Some(c) = c.or_else(|| self.live.celebration().cloned()) {
                    if self.shown.as_ref().is_none_or(|s| s.msg != msg) {
                        // (from the chat: no confetti again)
                        self.shown = Some(Shown { msg, c, at: self.t() - 10.0 });
                    }
                    self.share_workout = false;
                    self.go(Screen::Share);
                }
            }
            Hit::CelebrationDone(msg) => {
                self.hidden.push(msg);
                self.finish_celebration();
            }
            Hit::ShareAchievement => {
                self.share_workout = false;
                self.go(Screen::Share);
            }
            Hit::Finish => {
                let msg = self.shown.as_ref().map_or(0, |s| s.msg);
                self.hidden.push(msg);
                self.finish_celebration();
            }
            Hit::ShareTab(workout) => {
                self.share_workout = workout && self.shown_plan().is_some();
                self.redraw();
            }
            Hit::ShareToggle(i) => {
                self.share_on.flip(self.share_workout, i);
                self.redraw();
            }
            Hit::Copy => {
                let text = self.copy_text();
                if self.still.is_some() || violet::clip::copy(&text).is_ok() {
                    self.say("Copied.");
                } else {
                    self.say("Could not copy it.");
                }
                if matches!(self.sheet, Some(Sheet::PlanText)) {
                    self.sheet = None;
                }
            }
            Hit::Section(id) => {
                if let Some(i) = self.collapsed.iter().position(|&x| x == id) {
                    self.collapsed.remove(i);
                } else {
                    self.collapsed.push(id);
                }
                self.feel("tick");
                self.redraw();
            }
            Hit::SetBox(task, iteration, step) => self.set_box(task, iteration, step),
            Hit::SharePlan => {
                self.sheet = Some(Sheet::PlanText);
                self.redraw();
            }
            Hit::Send => {
                if let Some(text) = self.compose.take() {
                    self.send(&text);
                }
            }
            Hit::ChatMenu => {
                self.sheet = Some(Sheet::ChatMenu);
                self.redraw();
            }
            Hit::Voices => self.go(Screen::Voices),
            Hit::Voice(i) => {
                let Some((_, id)) = words::VOICES.get(i) else { return };
                let changed = self.data.state.voice.as_deref().unwrap_or(words::DEFAULT_VOICE) != *id;
                self.data.state.voice = Some(id.to_string());
                self.data.save_state();
                self.feel("tick");
                self.preview(i);
                if changed {
                    self.restart_for_voice();
                }
                self.redraw();
            }
            Hit::Units(i) => {
                let mut p = self.data.state.profile.clone();
                p.units = if i == 0 { Units::Lb } else { Units::Kg };
                self.data.set_profile(p);
                self.redraw();
            }
            Hit::CallScreen(i) => {
                // a call in progress keeps its screen; the next one uses this
                self.data.state.call_screen = if i == 0 { CallScreen::Violet } else { CallScreen::Trainer };
                self.data.save_state();
                self.redraw();
            }
            Hit::Memory => self.go(Screen::Memory),
            Hit::ClearMemory => self.confirm(Confirm::Memory),
            Hit::ClearHistory => self.confirm(Confirm::History),
            Hit::ClearAll => self.confirm(Confirm::All),
            Hit::Confirm => {
                match self.sheet.take() {
                    Some(Sheet::Confirm(Confirm::History)) => {
                        self.data.clear_chat();
                        self.say("Conversation history cleared.");
                    }
                    Some(Sheet::Confirm(Confirm::Memory)) => {
                        self.data.state.memory.clear();
                        self.data.save_state();
                        self.say("Memory cleared.");
                    }
                    Some(Sheet::Confirm(Confirm::All)) => {
                        let ups = self.live.end(&mut self.data);
                        self.updates(ups);
                        self.data.clear_all(&c);
                        self.under.clear();
                        self.enter(Screen::Today);
                        self.say("All Trainer data cleared.");
                    }
                    Some(Sheet::ChatMenu) => self.sheet = Some(Sheet::Confirm(Confirm::History)),
                    _ => {}
                }
                self.redraw();
            }
            Hit::Cancel => {
                let failed = matches!(self.sheet, Some(Sheet::Failed { .. } | Sheet::Mic));
                self.sheet = None;
                if failed && self.screen == Screen::Call && !self.live.active() {
                    self.back();
                }
                self.redraw();
            }
            Hit::Scripted => {
                self.sheet = None;
                let ups = self.live.start_scripted(&mut self.data, &c);
                if self.screen != Screen::Call {
                    self.go(Screen::Call);
                }
                self.updates(ups);
            }
            Hit::TryAgain => {
                self.sheet = None;
                self.start_call(&c, self.live.persona == Persona::Passive);
            }
            Hit::OpenSettings => {
                self.sheet = None;
                if self.still.is_some() || violet::sys("open /apps/settings").trim() != "ok" {
                    self.say("Open Settings, choose Trainer, and allow the microphone.");
                }
                if self.screen == Screen::Call && !self.live.active() {
                    self.back();
                }
                self.redraw();
            }
        }
    }

    fn confirm(&mut self, what: Confirm) {
        self.sheet = Some(Sheet::Confirm(what));
        self.redraw();
    }

    /// Done on the celebration: the card goes and the top edge is live again; the call goes on.
    fn finish_celebration(&mut self) {
        self.shown = None;
        self.top_said.clear();
        if matches!(self.screen, Screen::Celebration | Screen::Share) {
            self.back();
        }
        self.redraw();
    }

    /// A set box on the plan: an open one is done by touch (logged, the coach
    /// told); a done or skipped one is open again (a silent note). Only the
    /// plan of today's workout takes touches.
    fn set_box(&mut self, task: u32, iteration: u32, step: u32) {
        if !self.plan_takes_touches() {
            return;
        }
        let c = self.clock();
        let Some(plan) = self.shown_plan() else { return };
        let id = plan.id.clone();
        let Some(t) = plan.board.tasks.get(&task) else { return };
        let sel = words::selector(t, iteration, step);
        let cell = if t.is_looped() {
            let step = if t.steps.len() <= 1 { t.steps.first().map_or(step, |s| s.id) } else { step };
            t.cell(iteration, step).map(|x| x.status)
        } else {
            Some(t.status)
        };
        let ups = match cell {
            Some(Cell::Todo) => {
                self.feel("commit");
                self.live.touch_done(&mut self.data, &c, Some(&sel), None, None)
            }
            Some(_) => {
                self.feel("tick");
                self.live.uncheck(&mut self.data, &c, &id, &sel)
            }
            None => return,
        };
        self.updates(ups);
        self.redraw();
    }

    /// What Copy copies: the share card's text, or the plan's.
    pub(crate) fn copy_text(&self) -> String {
        match (&self.screen, &self.shown) {
            (Screen::Share, Some(s)) if !self.share_workout => words::achievement_text(&s.c, &self.share_on),
            _ => self.shown_plan().map(|p| words::plan_text(&p.name, &p.board)).unwrap_or_default(),
        }
    }

    // ---------------------------------------------------------------- the loop

    /// How long the loop may sleep.
    fn wait(&self) -> Option<Duration> {
        let mut wait: Option<Duration> = None;
        let mut sooner = |d: Duration| wait = Some(wait.map_or(d, |w| w.min(d)));
        if self.live.active() || self.live.timers.current.is_some() {
            sooner(PUMP);
        }
        if self.typing.is_some() || self.running.is_some() || self.preview_rx.is_some() || self.clips_rx.is_some() || self.asking.is_some() || !self.work.is_empty() && !self.live.active() {
            sooner(PUMP);
        }
        if let Some((_, until)) = &self.notice {
            sooner(Duration::from_millis((until - self.now()).max(0) as u64));
        }
        if self.in_front {
            let moving = self.scroll.moving() || self.touch.alive().next().is_some() || self.compose.moving() || self.animating();
            if moving {
                sooner(violet::frame::due());
            }
            if self.screen == Screen::Chat {
                if let Some(w) = self.compose.wait() {
                    sooner(w);
                }
            }
        }
        if let Some(t) = self.thought_at {
            sooner(THINK_EVERY.saturating_sub(t.elapsed()));
        }
        wait
    }

    /// Something on the screen moves by itself.
    fn animating(&self) -> bool {
        let connecting = matches!(self.live.status, Status::Connecting { .. } | Status::Retry { .. });
        let glow = matches!(self.live.phase, violet::agent::Phase::Speaking | violet::agent::Phase::User) && self.live.status == Status::Live;
        let confetti = self.shown.as_ref().is_some_and(|s| self.screen == Screen::Celebration && self.t() - s.at < 5.0);
        let flash = self.flash_at.is_some_and(|at| self.now() - at < FLASH_MS);
        connecting || glow || confetti || flash || self.typing.is_some()
    }

    /// What the clock brought: the call, answers, timers, movement.
    fn step(&mut self, f: &Typography) {
        let c = self.clock();
        let ups = self.live.pump(&mut self.data, &c);
        self.updates(ups);
        self.typing_news();
        self.work_news();
        if let Some((rx, just_log)) = &self.asking {
            let just_log = *just_log;
            match rx.try_recv() {
                Ok(answer) => {
                    self.asking = None;
                    match answer {
                        Ok(()) => self.start_call_now(&c, just_log),
                        Err("mic") => self.sheet = Some(Sheet::Mic),
                        Err(_) => {
                            self.sheet = Some(Sheet::Failed {
                                reason: "Trainer needs your permission to talk to Violet's model. Allow it when the phone asks, or in Settings › Applications.".into(),
                            })
                        }
                    }
                    self.redraw();
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.asking = None,
            }
        }
        if let Some(rx) = &self.clips_rx {
            loop {
                match rx.try_recv() {
                    Ok((line, pcm)) => {
                        self.clips.insert(line, pcm);
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.clips_rx = None;
                        break;
                    }
                }
            }
        }
        if let Some(rx) = &self.preview_rx {
            match rx.try_recv() {
                Ok(Ok(pcm)) => {
                    self.preview_rx = None;
                    if let Some(e) = self.engine() {
                        e.send(Cmd::Play { clip: Some(pcm), tone: None, urgent: true });
                    }
                    self.playing = None;
                    self.redraw();
                }
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.preview_rx = None;
                    self.playing = None;
                    self.say("Couldn't load voices");
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(t) = self.thought_at {
            if t.elapsed() >= THINK_EVERY {
                self.thought_at = Some(Instant::now());
                self.tone(Tone::Tick, false);
            }
        }
        if self.notice.as_ref().is_some_and(|(_, until)| c.utc_ms >= *until) {
            self.notice = None;
            self.redraw();
        }
        if self.flash_at.is_some_and(|at| c.utc_ms - at >= FLASH_MS) {
            self.flash_at = None;
            self.redraw();
        }
        self.top_edge();
        if self.screen == Screen::Chat {
            let (again, sent) = self.compose.step(violet::frame::time());
            if let Some(text) = sent {
                self.send(&text);
            }
            if again {
                self.redraw();
            }
        }
        // what changed on the page is drawn again, and what moves by itself
        let page = self.page(f);
        self.scroll.bound(page.max_scroll());
        if self.stick {
            self.scroll.off = self.scroll.max;
        }
        let was = self.scroll.off;
        self.scroll.step(1.0 / 60.0);
        if self.scroll.off != was {
            self.damage = everything();
        }
        for hit in self.touch.stepped(violet::frame::time()) {
            if let Some(at) = page.place(hit, self.scroll.off) {
                self.damage = self.damage.union(area(at));
            }
        }
        if self.seen.as_ref() != Some(&page) || (self.in_front && self.animating()) {
            self.damage = everything();
        }
        self.seen = Some(page);
    }

    /// While Trainer is behind, the top edge shows the timer (its one key
    /// pauses it, a paused one's key starts it), else what was logged, or the
    /// celebration until Done.
    fn top_edge(&mut self) {
        if self.still.is_some() {
            return;
        }
        let now = self.now();
        let want: Option<(String, top::Say)> = if self.in_front || !self.live.active() {
            None
        } else if let Some(t) = &self.live.timers.current {
            let left = (t.left_ms(now) + 999) / 1000;
            if t.running() {
                let end = now + t.left_ms(now);
                Some((format!("run {} {}", t.id, end / 1000), top::Say::timer(left as u32)))
            } else {
                Some((format!("pause {} {left}", t.id), top::Say::note(&t.label, &format!("Paused \u{b7} {}", words::clock(left as u32))).key("Start")))
            }
        } else if let Some(s) = &self.shown {
            Some((format!("done {}", s.msg), top::Say::note("Workout Complete!", &format!("{} min \u{b7} {} KCal", s.c.duration_min, s.c.calories))))
        } else if !self.live.tally.entries.is_empty() {
            let kcal = self.live.tally.calories.round() as i64;
            Some((format!("log {} {kcal}", self.live.tally.entries.len()), top::Say::note(&self.live.tally.latest, &format!("Logged \u{b7} {kcal} Calories"))))
        } else {
            Some(("ready".into(), top::Say::note("Ready to workout...", "Trainer")))
        };
        let key = want.as_ref().map_or(String::new(), |(k, _)| k.clone());
        if key == self.top_said {
            return;
        }
        top::live(want.as_ref().map(|(_, s)| s));
        self.top_said = key;
    }

    /// The top edge's answers: the timer's key pauses it, a paused one's starts it.
    fn top_answers(&mut self) {
        let c = self.clock();
        for (key, answer) in top::answers() {
            if !key.starts_with("live") {
                continue;
            }
            match answer.as_str() {
                "end" => self.live.timer_pause(&c),
                "key" => self.live.timer_resume(&c),
                _ => {}
            }
        }
        self.top_edge();
        self.redraw();
    }

    fn event(&mut self, e: &device::Event, f: &Typography) {
        if e.focus_gained() {
            self.in_front = true;
            fp::refresh();
            self.zone = Clock::now();
            self.touch.rest();
            self.finger = None;
            self.top_edge();
            self.opened();
            self.redraw();
        } else if e.focus_lost() {
            self.in_front = false;
            self.touch.rest();
            self.finger = None;
            self.top_edge();
        } else if e.config_changed() {
            if fp::refresh() {
                self.redraw();
            }
        } else if e.kind == device::LIFECYCLE && e.value == device::QUIT {
            // Closing the app ends the call, telling the model nothing.
            let ups = self.live.end(&mut self.data);
            self.updates(ups);
        } else if e.kind == device::TOP {
            self.top_answers();
        } else if matches!(e.kind, device::TOUCH_DOWN | device::TOUCH_MOVE | device::TOUCH_UP) {
            self.finger_at(e.kind, e.x, e.y, f);
        }
    }

    fn finger_at(&mut self, kind: u16, px: i32, py: i32, f: &Typography) {
        let (x, y) = (px as f32 / fp::SCALE, py as f32 / fp::SCALE);
        let page = self.page(f);
        self.scroll.bound(page.max_scroll());
        let t = device::monotonic_us() as f64 / 1e6;
        // the chat's field and keyboard come first
        if self.screen == Screen::Chat && self.sheet.is_none() && self.finger.as_ref().is_none_or(|fg| fg.typing) {
            if let Some(sent) = self.compose.touch(kind, px, py, screens::foot_y()) {
                self.finger = (kind != device::TOUCH_UP).then_some(Finger { x, y, hit: None, drags: false, typing: true });
                if let Some(text) = sent {
                    self.send(&text);
                }
                self.redraw();
                return;
            }
        }
        match kind {
            device::TOUCH_DOWN => {
                let hit = page.hit(x, y, self.scroll.off);
                if let Some(h) = hit {
                    self.touch.down(h);
                    self.feel("press");
                }
                if page.sheet.is_empty() && page.max_scroll() > 0.0 && (page.window.0..page.window.1).contains(&y) {
                    self.scroll.grab(y, t);
                }
                self.finger = Some(Finger { x, y, hit, drags: false, typing: false });
            }
            device::TOUCH_MOVE => {
                let Some(fg) = self.finger.as_mut() else { return };
                if !fg.drags && self.scroll.dragging() && (y - fg.y).abs() > DRAG {
                    fg.drags = true;
                    self.stick = false;
                    self.touch.leave();
                }
                if fg.drags {
                    self.scroll.drag_to(y, t);
                    self.damage = everything();
                } else if let Some(h) = fg.hit {
                    let still_on = page.place(h, self.scroll.off).is_some_and(|at| layout::on(at, x, y) || (x - fg.x).hypot(y - fg.y) < DRAG);
                    if still_on {
                        self.touch.back()
                    } else {
                        self.touch.leave()
                    }
                }
            }
            _ => {
                let Some(fg) = self.finger.take() else { return };
                self.scroll.release();
                let chosen = self.touch.held().copied();
                self.touch.up();
                if fg.drags {
                    return;
                }
                if let Some(h) = chosen.filter(|h| Some(*h) == page.hit(x, y, self.scroll.off) || Some(*h) == fg.hit) {
                    self.act(h);
                }
            }
        }
    }

    fn draw(&mut self, cv: &mut Canvas, f: &Typography, area: Rect) {
        let page = self.page(f);
        self.scroll.bound(page.max_scroll());
        if self.stick {
            self.scroll.off = self.scroll.max;
        }
        draw::page(cv, f, &page, self.scroll.off, &self.touch, self.t(), area);
        if self.screen == Screen::Chat && self.sheet.is_none() {
            cv.set_clip(area);
            self.compose.draw(cv, f, screens::foot_y());
            cv.reset_clip();
        }
    }
}

/// Trainer's loop: draw, wait for what comes next, draw what it changed.
pub fn run() {
    look::dark_by_exchange();
    look::by_day();
    let (Ok(mut glass), Ok(input)) = (Glass::open(), violet::events()) else {
        eprintln!("trainer: no display or input");
        return;
    };
    let mut canvas = glass.canvas();
    let fonts = Typography::load();
    let mut app = match std::env::var("TRAINER_SCENE") {
        Ok(name) => scenes::app(&name),
        Err(_) => App::load(),
    };
    app.draw(&mut canvas, &fonts, everything());
    glass.show_all(&canvas);
    app.damage = nothing();
    println!("trainer: ready");
    loop {
        let event = match app.wait() {
            Some(w) => match input.recv_timeout(w) {
                Ok(e) => Some(e),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match input.recv() {
                Ok(e) => Some(e),
                Err(_) => break,
            },
        };
        if let Some(e) = event {
            app.event(&e, &fonts);
        }
        app.step(&fonts);
        let mut area = std::mem::replace(&mut app.damage, nothing());
        if app.screen == Screen::Chat {
            if let Some(caret) = app.compose.lives() {
                area = area.union(caret);
            }
        }
        if !area.is_empty() && app.in_front {
            app.draw(&mut canvas, &fonts, area);
            glass.show(&canvas, area);
        }
    }
    let ups = app.live.end(&mut app.data);
    app.updates(ups);
}

#[cfg(test)]
mod tests;

/// Ask the phone for each power in turn and wait for the person's answer to each (the system's
/// prompt is up meanwhile; `consent CAP` answers "ask" until it is answered). Err: the power
/// refused, or not answered within 90 s.
fn ask_ahead(caps: &[&'static str]) -> Result<(), &'static str> {
    for cap in caps {
        let since = std::time::Instant::now();
        loop {
            let answer = violet::sys(&format!("consent {cap}"));
            match answer.trim() {
                "allow" => break,
                "deny" => return Err(cap),
                _ if since.elapsed() > Duration::from_secs(90) => return Err(cap),
                _ => std::thread::sleep(Duration::from_millis(400)),
            }
        }
    }
    Ok(())
}
