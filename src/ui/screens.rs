//! Each screen laid out as parts (layout.rs) from the app's state. Nothing is
//! drawn here and nothing changes: drawing and touches both read this. The
//! strings are the original's (docs/plan/ios-ui.md, appendix A 3.3).
use super::draw::GREEN;
use super::layout::{across, Hit, Ink, Kind, Lay, Mark, Page, Part, Tone, Type, BAND_OVER, CHIP_H, LEFT, WIDE};
use super::words::{self, Sort};
use super::{App, Confirm, Screen, Sheet};
use crate::chat;
use crate::data::{CallScreen, Card, Message, Role, Units};
use crate::engine::{intake, Cell};
use crate::live::Status;
use crate::personas::Persona;
use violet::agent::Phase;
use violet::faceplate::{kit, studio as st, Style, Typography};

/// Where words of a page begin, and how wide they may be.
const COLUMN: f32 = st::COLUMN;
const MEASURE: f32 = 360.0 - 2.0 * st::COLUMN;
/// The foot key, and the row over it.
const FOOT: f32 = kit::FOOT_KEY[1];
const UPPER: f32 = kit::FOOT_UPPER;
/// A row of two lines, and of one.
const ROW: f32 = st::GRID_ROW_H;
const ROW_ONE: f32 = st::LINE_H;
/// Inside a tile.
const IN: f32 = 16.0;
/// A small capsule's height, and a set box's.
const PILL_H: f32 = 24.0;
const BOX_H: f32 = 34.0;
/// A set's mark on the overview's exercise rows.
const MARK: f32 = 18.0;
/// A round key at the foot.
const ROUND: f32 = st::KEY_H;

/// The foot key's top (the composer stands there).
pub fn foot_y() -> f32 {
    FOOT
}

/// The large words of a workout's name, read at arm's length.
pub fn huge() -> Style {
    Style { size: 32.0, line: 38.0, weight: 500, tracking_em: -0.02, ..st::text_style() }
}

pub fn style(t: Type) -> Style {
    match t {
        Type::Body => violet::shop::parts::body(),
        Type::Title => violet::shop::parts::title(),
        Type::Huge => huge(),
        Type::Small => Style { size: 12.0, line: 16.0, ..violet::shop::parts::body() },
    }
}

fn line_h(t: Type) -> f32 {
    style(t).line
}

/// Words wrapped to `w`, at most `most` lines (the last shortened to fit).
fn wrap(f: &Typography, t: Type, text: &str, w: f32, most: usize) -> Vec<String> {
    let s = style(t);
    let mut lines: Vec<String> = Vec::new();
    for para in text.split('\n') {
        if para.trim().is_empty() {
            if !lines.is_empty() && lines.len() < most {
                lines.push(String::new());
            }
            continue;
        }
        lines.extend(violet::faceplate::parts::balanced(f, s, para.trim(), w));
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    if lines.len() > most {
        let rest = lines.split_off(most - 1).join(" ");
        lines.push(f.fit(s, &rest, w));
    }
    lines.iter().map(|l| f.fit(s, l, w)).collect()
}

fn text(lines: Vec<String>, style: Type, ink: Ink, mid: bool) -> Kind {
    Kind::Text { lines, style, ink, mid }
}

fn icon(icon: &'static str) -> Kind {
    Kind::Icon { icon, tone: Tone::Light, on: false }
}

fn head_back(lay: &mut Lay) {
    lay.fixed([kit::KEY_LEFT, st::HEAD_TOP, st::HEAD_KEY, st::HEAD_KEY], icon("chevron-left"), Some(Hit::Back));
}

fn head_right(lay: &mut Lay, sign: &'static str, hit: Hit) {
    lay.fixed([kit::KEY_RIGHT, st::HEAD_TOP, st::HEAD_KEY, st::HEAD_KEY], icon(sign), Some(hit));
}

fn name(lay: &mut Lay, n: &str) {
    lay.fixed([0.0, st::NAME_TOP, 360.0, 22.0], Kind::Name(n.into()), None);
}

fn name_line(lay: &mut Lay, n: &str, line: &str) {
    lay.fixed([0.0, st::NAME_TOP, 360.0, 22.0], Kind::NameLine(n.into(), line.into()), None);
}

fn key(lay: &mut Lay, at: [f32; 4], word: &str, tone: Tone, hit: Hit) {
    lay.fixed(at, Kind::Key { word: word.into(), tone, ring: false }, Some(hit));
}

fn foot_key() -> [f32; 4] {
    let [x, y, w] = kit::FOOT_KEY;
    [x, y, w, st::KEY_H]
}

fn upper_key() -> [f32; 4] {
    let [x, _, w] = kit::FOOT_KEY;
    [x, UPPER, w, st::KEY_H]
}

/// A paragraph in the column of the page's words.
fn para(lay: &mut Lay, f: &Typography, t: Type, ink: Ink, s: &str) {
    let lines = wrap(f, t, s, MEASURE, 60);
    let h = lines.len() as f32 * line_h(t);
    lay.flow_at([COLUMN, lay.y, MEASURE, h], text(lines, t, ink, false), None);
    lay.gap(h);
}

/// Words in the middle of the page.
fn middle(lay: &mut Lay, f: &Typography, t: Type, ink: Ink, s: &str) {
    let lines = wrap(f, t, s, MEASURE, 6);
    let h = lines.len() as f32 * line_h(t);
    lay.flow_at([COLUMN, lay.y, MEASURE, h], text(lines, t, ink, true), None);
    lay.gap(h);
}

fn row(lay: &mut Lay, first: &str, second: &str, end: &str, hit: Option<Hit>) {
    let h = if second.is_empty() { ROW_ONE } else { ROW };
    lay.flow(h, Kind::Row { first: first.into(), second: second.into(), end: end.into() }, hit);
    lay.gap(st::GAP);
}

/// A capsule as wide as its words.
fn pill_w(f: &Typography, word: &str) -> f32 {
    (f.width(style(Type::Small), word) + 20.0).ceil()
}

/// Capsules in a line from `x`: where the line ends.
fn pills(lay: &mut Lay, f: &Typography, x: f32, y: f32, list: &[(String, Tone)]) -> f32 {
    let mut at = x;
    for (word, tone) in list {
        let w = pill_w(f, word);
        lay.flow_at([at, y, w, PILL_H], Kind::Pill { word: word.clone(), tone: *tone }, None);
        at += w + 6.0;
    }
    at
}

impl App {
    /// The screen as it stands now, with a sheet and a notice over it.
    pub(super) fn page(&self, f: &Typography) -> Page {
        let mut page = match self.screen {
            Screen::Today => self.today(f),
            Screen::Call => self.call(f),
            Screen::Plan => self.plan(f),
            Screen::Overview => self.overview(f),
            Screen::Profile => self.profile(f),
            Screen::Chat => self.chat(f),
            Screen::History => self.history(f),
            Screen::Celebration => self.celebration(f),
            Screen::Share => self.share(f),
            Screen::Settings => self.settings(f),
            Screen::Voices => self.voices(f),
            Screen::Memory => self.memory(f),
        };
        if let Some((words, _)) = &self.notice {
            let lines = wrap(f, Type::Body, words, WIDE - 28.0, 3);
            let h = 20.0 + lines.len() as f32 * 20.0;
            page.parts.push(Part { at: [LEFT, st::HEAD_END + 6.0, WIDE, h], kind: Kind::Bubble { lines, mine: true }, hit: None, scrolls: false });
        }
        if let Some(sheet) = &self.sheet {
            page.sheet = self.sheet_parts(f, sheet);
        }
        page
    }

    // ---------------------------------------------------------------- Today

    /// The call key's word, and whether Violet's ring turns before it.
    fn call_word(&self) -> (String, bool) {
        match self.live.status {
            Status::Connecting { .. } | Status::Retry { .. } => ("Connecting...".into(), true),
            _ if self.live.active() => ("Back to Call".into(), false),
            _ if !intake::finished(&self.data.state.intake) => ("Speak".into(), false),
            _ => ("Start Workout".into(), false),
        }
    }

    fn today(&self, f: &Typography) -> Page {
        let c = self.clock();
        let mut lay = Lay::footed(st::BELOW, FOOT);
        name_line(&mut lay, "Trainer", "Ready to train?");
        head_right(&mut lay, "more", Hit::Settings);
        let unread = self.data.state.unread;
        if unread > 0 {
            let last = self.data.chat.iter().rev().find(|m| m.role == Role::Coach).map(|m| chat::preview(&m.text)).unwrap_or_default();
            row(&mut lay, "Message from Your Trainer", &last, &format!("{unread} new"), Some(Hit::OpenChat));
            lay.gap(st::APART - st::GAP);
        }
        // today's plan strip: a green dot, the name, "Today's Workout", "~N min"
        if let Some(p) = self.live_plan().or_else(|| self.data.today_plan(&c)) {
            let secs = words::estimate(&words::sections(&p.board));
            let y = lay.y;
            lay.flow_at([LEFT, y, WIDE, ROW], Kind::Tile { glow: self.glow() }, Some(Hit::OpenOverview));
            lay.flow_at([LEFT + IN, y + ROW / 2.0 - 5.0, 10.0, 10.0], Kind::Dot(GREEN), None);
            let room = WIDE - 2.0 * IN - 60.0;
            lay.flow_at([LEFT + IN + 20.0, y + 20.0, room, 20.0], text(vec![f.fit(style(Type::Body), &p.name, room)], Type::Body, Ink::Ink, false), None);
            let mins = if secs > 0 { format!("Today's Workout \u{b7} ~{}min", (secs / 60).max(1)) } else { "Today's Workout".into() };
            lay.flow_at([LEFT + IN + 20.0, y + 42.0, room, 20.0], text(vec![mins], Type::Body, Ink::Soft, false), None);
            lay.flow_at([LEFT + WIDE - IN - 28.0, y + ROW / 2.0 - 14.0, 28.0, 28.0], Kind::Icon { icon: "chevron-down", tone: Tone::Light, on: false }, None);
            lay.gap(ROW + st::APART);
        }
        // the Fitness Profile comes first while it is unfinished (A80)
        let (done, _) = intake::progress(&self.data.state.intake);
        let filled = intake::sections(&self.data.state.intake).iter().filter(|s| !s.facts.is_empty()).count();
        if !intake::finished(&self.data.state.intake) {
            row(&mut lay, "Fitness Profile", &format!("{filled}/6 Complete \u{b7} Tap \u{201c}Speak\u{201d} to begin"), "", Some(Hit::OpenProfile));
            lay.gap(st::APART - st::GAP);
        }
        let _ = done;
        // the quick actions are typed chats; they hide while a call is on or coming
        if !self.live.active() {
            lay.group("Quick Actions", "");
            let labels: Vec<String> = chat::QUICK_ACTIONS.iter().map(|(l, _)| l.to_string()).collect();
            lay.chips(&labels, 2, Hit::Quick, |_| false);
            lay.gap(st::APART);
            row(&mut lay, "Just log", "Work out your way; Trainer logs it", "", Some(Hit::JustLog));
        }
        let last = self.data.chat.iter().rev().find(|m| m.role != Role::Card && !m.text.is_empty()).map(|m| chat::preview(&m.text)).unwrap_or_else(|| "Type to your Trainer".into());
        row(&mut lay, "Chat", &last, "", Some(Hit::OpenChat));
        let today: Vec<_> = self.data.entries.iter().filter(|e| c.day_of(e.at) == c.today()).collect();
        let kcal: f32 = today.iter().filter_map(|e| e.kcal).sum();
        let line = if today.is_empty() { "Recent sessions".to_string() } else { format!("{} today \u{b7} {} kcal", today.len(), kcal.round() as i64) };
        row(&mut lay, "Exercise History", &line, "", Some(Hit::OpenHistory));
        let (word, ring) = self.call_word();
        lay.fixed(foot_key(), Kind::Key { word, tone: Tone::Dark, ring }, Some(Hit::Call));
        lay.done()
    }

    /// How strongly a plan that just changed glows (0 to 1).
    fn glow(&self) -> f32 {
        self.flash_at.map_or(0.0, |at| (1.0 - (self.now() - at) as f32 / super::FLASH_MS as f32).clamp(0.0, 1.0))
    }

    // ---------------------------------------------------------------- the call

    /// The headline without a timer: the workout, the persona's word, or "Fitness Profile".
    fn headline(&self) -> String {
        if let Some(p) = self.live_plan() {
            return p.name.clone();
        }
        let c = self.clock();
        if let (Persona::Coach, Some(p)) = (self.live.persona, self.data.today_plan(&c)) {
            return p.name.clone();
        }
        match self.live.persona {
            Persona::Planner | Persona::Passive => self.live.persona.indicator().into(),
            _ if !intake::finished(&self.data.state.intake) => "Fitness Profile".into(),
            p => p.indicator().into(),
        }
    }

    /// How the call stands, in a word or two.
    fn phase_words(&self) -> &'static str {
        match self.live.status {
            Status::Connecting { .. } | Status::Retry { .. } => "Connecting...",
            Status::Lost { .. } | Status::Rejoining { .. } => "Connection lost \u{b7} Reconnecting",
            Status::Scripted => "Scripted coach",
            Status::Idle | Status::Failed => "",
            Status::Live if self.live.aside => "With Violet",
            Status::Live if self.live.muted => "Muted",
            Status::Live => match self.live.phase {
                Phase::Connecting => "Connecting...",
                Phase::Listening => "Listening",
                Phase::User => "Listening to you",
                Phase::Thinking => "Thinking",
                Phase::Speaking => "Speaking \u{b7} tap to cut in",
                Phase::Muted => "Muted",
                Phase::Lost => "Reconnecting...",
            },
        }
    }

    /// The cards this call made, oldest first (no workout or timer cards: those live in the bar).
    fn call_cards(&self) -> Vec<&Message> {
        let Some(started) = self.data.state.live.as_ref().map(|l| l.started) else { return Vec::new() };
        self.data
            .chat
            .iter()
            .filter(|m| m.call && m.at >= started && !self.hidden.contains(&m.id))
            .filter(|m| matches!(m.card, Some(Card::Entry { .. } | Card::Celebration(_) | Card::Welcome)))
            .filter(|m| !(m.card == Some(Card::Welcome) && self.data.state.welcome_seen))
            .collect()
    }

    fn call(&self, f: &Typography) -> Page {
        let now = self.now();
        let connecting = matches!(self.live.status, Status::Connecting { .. } | Status::Retry { .. } | Status::Idle | Status::Failed);
        let plan = self.live_plan().filter(|p| !p.board.complete());
        let next = plan.and_then(|p| crate::fallback::next(&p.board).map(|s| (p, s)));
        let touch_row = !connecting && next.is_some();
        let bottom = if touch_row { UPPER - 30.0 } else { FOOT } - BAND_OVER;
        let mut top = st::BELOW;
        // the headline: the countdown when there is a timer
        let mut lay = Lay::new(0.0, bottom);
        head_back(&mut lay);
        let speaking = self.live.status == Status::Live && matches!(self.live.phase, Phase::Speaking | Phase::Thinking);
        if let Some(t) = &self.live.timers.current {
                        let label = if t.running() { t.label.clone() } else { format!("Paused \u{b7} {}", t.label) };
            lay.fixed([60.0, st::HEAD_TOP - 8.0, 240.0, st::FIGURE_H], Kind::Figure { value: t.display(now), counts: f.fit(style(Type::Body), &label, 230.0) }, if speaking { Some(Hit::Interrupt) } else { None });
            let y = st::HEAD_TOP + st::FIGURE_H + 2.0;
            let mid = if t.running() { ("Pause", Hit::TimerPause) } else { ("Start", Hit::TimerStart) };
            lay.fixed([90.0, y + 2.0, 40.0, 40.0], icon("close"), Some(Hit::TimerDismiss));
            lay.fixed([140.0, y, 80.0, 44.0], Kind::Chip { word: mid.0.into(), on: t.running() }, Some(mid.1));
            lay.fixed([230.0, y + 2.0, 40.0, 40.0], icon("refresh"), Some(Hit::TimerReset));
            lay.fixed([COLUMN, y + 52.0, MEASURE, 20.0], text(vec![self.phase_words().into()], Type::Body, Ink::Soft, true), None);
            top = y + 80.0;
        } else {
            let head = self.headline();
            let words = wrap(f, Type::Title, &head, 240.0, 1);
            lay.fixed([60.0, st::NAME_TOP, 240.0, 22.0], text(words, Type::Title, Ink::Ink, true), if speaking { Some(Hit::Interrupt) } else { None });
            lay.fixed([COLUMN, st::NAME_TOP + 28.0, MEASURE, 20.0], text(vec![self.phase_words().into()], Type::Body, Ink::Soft, true), None);
        }
        // the scripted coach's words stand over the list while it has the workout
        if self.live.scripted() {
            let said = self.cue.clone().unwrap_or_else(|| "Tap Done when you finish each set.".into());
            let lines = wrap(f, Type::Title, &said, WIDE - 2.0 * IN, 3);
            let h = 14.0 + 16.0 + 6.0 + lines.len() as f32 * 22.0 + 14.0;
            lay.fixed([LEFT, top, WIDE, h], Kind::Tile { glow: 0.0 }, None);
            lay.fixed([LEFT + IN, top + 14.0, WIDE - 2.0 * IN, 16.0], text(vec!["Scripted coach".into()], Type::Small, Ink::Soft, false), None);
            lay.fixed([LEFT + IN, top + 36.0, WIDE - 2.0 * IN, lines.len() as f32 * 22.0], text(lines, Type::Title, Ink::Ink, false), None);
            top += h + st::UNDER;
        }
        lay.page.window = (top, bottom);
        lay.y = top;
        let cards = self.call_cards();
        if cards.is_empty() && !connecting {
            lay.gap(48.0);
            middle(&mut lay, f, Type::Body, Ink::Faint, "Tell trainer what you're doing and you'll see what gets logged here.");
        }
        for m in cards {
            self.card(&mut lay, f, m, true);
        }
        // touch Done and Skip, for the next set of the plan
        if let (true, Some((p, spot))) = (touch_row, next) {
            let t = p.board.tasks.get(&spot.task);
            let set = t.filter(|t| t.rounds() > 1).map_or(String::new(), |_| format!(" \u{b7} set {} of {}", spot.iteration, spot.of.max(1)));
            let line = f.fit(style(Type::Body), &format!("Next: {}{set}", words::bare(&spot.title)), MEASURE);
            lay.fixed([COLUMN, UPPER - 26.0, MEASURE, 20.0], text(vec![line], Type::Body, Ink::Soft, true), None);
            let [x, y, w, _] = across(UPPER, 0, 2);
            lay.fixed([x, y, w, st::KEY_H], Kind::Chip { word: "Done".into(), on: true }, Some(Hit::TouchDone));
            let [x, y, w, _] = across(UPPER, 1, 2);
            lay.fixed([x, y, w, st::KEY_H], Kind::Chip { word: "Skip".into(), on: false }, Some(Hit::TouchSkip));
        }
        // the key row: plan or profile, mute, End
        if connecting {
            lay.fixed(foot_key(), Kind::Key { word: "Connecting...".into(), tone: Tone::Dark, ring: true }, Some(Hit::Call));
        } else {
            let mut x = st::FOOT_SIDE;
            let intake_data = intake::sections(&self.data.state.intake).iter().any(|s| !s.facts.is_empty());
            let left = if self.shown_plan().is_some() { Some(("list", Hit::OpenOverview)) } else if intake_data { Some(("file", Hit::OpenProfile)) } else { None };
            if let Some((sign, hit)) = left {
                lay.fixed([x, FOOT, ROUND, ROUND], icon(sign), Some(hit));
                x += ROUND + st::KEYS_APART;
            }
            if self.live.status == Status::Live {
                let hearing = self.live.phase == Phase::User && !self.live.muted;
                let tone = if hearing { Tone::Green } else { Tone::Light };
                lay.fixed([x, FOOT, ROUND, ROUND], Kind::Icon { icon: "mic", tone, on: self.live.muted }, Some(Hit::Mute));
                x += ROUND + st::KEYS_APART;
            }
            let w = 360.0 - st::FOOT_SIDE - x;
            key(&mut lay, [x, FOOT, w, st::KEY_H], "End", Tone::Red, Hit::End);
        }
        // the edge glows while the coach speaks, or while you do
        if self.live.status == Status::Live {
            match self.live.phase {
                Phase::Speaking => lay.fixed([0.0, 0.0, 360.0, 800.0], Kind::Glow { coach: true }, None),
                Phase::User if !self.live.muted => lay.fixed([0.0, 0.0, 360.0, 800.0], Kind::Glow { coach: false }, None),
                _ => {}
            }
        }
        lay.done()
    }

    // ---------------------------------------------------------------- cards (the call's list and the chat)

    fn card(&self, lay: &mut Lay, f: &Typography, m: &Message, in_call: bool) {
        let y = lay.y;
        let inner = WIDE - 2.0 * IN;
        match &m.card {
            Some(Card::Entry { id }) => {
                let Some(e) = self.data.entries.iter().find(|e| e.id == *id) else { return };
                let lines = wrap(f, Type::Body, &e.text, inner - 48.0, 3);
                let h = 14.0 + lines.len() as f32 * 20.0 + 10.0 + PILL_H + 14.0;
                lay.flow_at([LEFT, y, WIDE, h], Kind::Tile { glow: 0.0 }, None);
                lay.flow_at([LEFT + IN, y + 14.0, inner - 48.0, lines.len() as f32 * 20.0], text(lines.clone(), Type::Body, Ink::Ink, false), None);
                let mut list = vec![("Logged".to_string(), Tone::Green)];
                if let Some(b) = words::burned(e.kcal) {
                    list.push((b, Tone::Light));
                }
                pills(lay, f, LEFT + IN, y + 14.0 + lines.len() as f32 * 20.0 + 10.0, &list);
                lay.flow_at([LEFT + WIDE - IN - 40.0, y + (h - 40.0) / 2.0, 40.0, 40.0], icon("trash"), Some(Hit::DeleteEntry(*id)));
                lay.gap(h + st::UNDER);
            }
            Some(Card::Workout { plan }) => {
                let Some(p) = self.data.plan(plan) else { return };
                let s = words::sections(&p.board);
                let (secs, n, ex, _) = words::totals(&s);
                let h = 14.0 + 22.0 + 4.0 + 18.0 + 12.0 + PILL_H + 10.0 + PILL_H + 14.0;
                let glow = if self.data.today_plan(&self.clock()).map(|t| &t.id) == Some(plan) { self.glow() } else { 0.0 };
                lay.flow_at([LEFT, y, WIDE, h], Kind::Tile { glow }, Some(Hit::OpenPlan(m.id)));
                lay.flow_at([LEFT + IN, y + 20.0, 10.0, 10.0], Kind::Dot(GREEN), None);
                lay.flow_at([LEFT + IN + 18.0, y + 14.0, inner - 18.0, 22.0], text(vec![f.fit(style(Type::Title), &p.name, inner - 18.0)], Type::Title, Ink::Ink, false), None);
                lay.flow_at([LEFT + IN + 18.0, y + 40.0, inner, 16.0], text(vec!["Your Workout".into()], Type::Small, Ink::Soft, false), None);
                let mut badges = Vec::new();
                if secs > 0 {
                    badges.push((words::duration(secs), Tone::Light));
                }
                badges.push((format!("{n} section{}", if n == 1 { "" } else { "s" }), Tone::Light));
                badges.push((format!("{ex} exercise{}", if ex == 1 { "" } else { "s" }), Tone::Light));
                pills(lay, f, LEFT + IN, y + 70.0, &badges);
                let end = pills(lay, f, LEFT + IN, y + 70.0 + PILL_H + 10.0, &[("Ready to start".into(), Tone::Green)]);
                lay.flow_at([end + 4.0, y + 70.0 + PILL_H + 14.0, inner, 16.0], text(vec!["Tap to expand".into()], Type::Small, Ink::Faint, false), None);
                lay.gap(h + st::UNDER);
            }
            Some(Card::Celebration(c)) => {
                let msg = wrap(f, Type::Body, &c.motivational_message, inner, 3);
                let stats = [format!("Duration {} min", c.duration_min), format!("Calories {} kcal", c.calories), format!("Personal Records {}", c.records)];
                let keys_h = CHIP_H;
                let h = 16.0 + 56.0 + 10.0 + 22.0 + 6.0 + msg.len() as f32 * 20.0 + 10.0 + 3.0 * 20.0 + 14.0 + keys_h + 16.0;
                lay.flow_at([LEFT, y, WIDE, h], Kind::Tile { glow: 0.0 }, None);
                lay.flow_at([180.0 - 28.0, y + 16.0, 56.0, 56.0], Kind::Trophy, None);
                let mut at = y + 82.0;
                lay.flow_at([LEFT + IN, at, inner, 22.0], text(vec![f.fit(style(Type::Title), &c.workout_name, inner)], Type::Title, Ink::Ink, true), None);
                at += 28.0;
                lay.flow_at([LEFT + IN, at, inner, msg.len() as f32 * 20.0], text(msg.clone(), Type::Body, Ink::Soft, true), None);
                at += msg.len() as f32 * 20.0 + 10.0;
                lay.flow_at([LEFT + IN, at, inner, 60.0], text(stats.to_vec(), Type::Body, Ink::Ink, true), None);
                at += 74.0;
                if in_call {
                    let w = (inner - 8.0) / 2.0;
                    lay.flow_at([LEFT + IN, at, w, keys_h], Kind::Chip { word: "Share Achievement".into(), on: false }, Some(Hit::CelebrationShare(m.id)));
                    lay.flow_at([LEFT + IN + w + 8.0, at, w, keys_h], Kind::Chip { word: "Done".into(), on: true }, Some(Hit::CelebrationDone(m.id)));
                } else {
                    lay.flow_at([LEFT + IN, at, inner, keys_h], Kind::Chip { word: "Share Achievement".into(), on: false }, Some(Hit::CelebrationShare(m.id)));
                }
                lay.gap(h + st::UNDER);
            }
            Some(Card::Welcome) => {
                let body = wrap(f, Type::Body, "Your always-available personal fitness coach. I'll create workouts, set timers, and track your progress \u{2014} wherever you are.", inner, 5);
                let line = wrap(f, Type::Body, "Just talk like you would to a friend. I'm listening and ready to help.", inner - 30.0, 3);
                let got = in_call && !self.data.state.welcome_seen;
                let h = 16.0 + 22.0 + 8.0 + body.len() as f32 * 20.0 + 14.0 + 20.0 + 4.0 + line.len() as f32 * 20.0 + 16.0 + if got { CHIP_H + 14.0 } else { 0.0 };
                lay.flow_at([LEFT, y, WIDE, h], Kind::Tile { glow: 0.0 }, None);
                let mut at = y + 16.0;
                lay.flow_at([LEFT + IN, at, inner, 22.0], text(vec!["Welcome to Trainer".into()], Type::Title, Ink::Ink, false), None);
                at += 30.0;
                lay.flow_at([LEFT + IN, at, inner, body.len() as f32 * 20.0], text(body.clone(), Type::Body, Ink::Soft, false), None);
                at += body.len() as f32 * 20.0 + 14.0;
                lay.flow_at([LEFT + IN, at - 2.0, 22.0, 22.0], Kind::Icon { icon: "mic", tone: Tone::Green, on: false }, None);
                lay.flow_at([LEFT + IN + 30.0, at, inner - 30.0, 20.0], text(vec!["Speak naturally".into()], Type::Body, Ink::Ink, false), None);
                at += 24.0;
                lay.flow_at([LEFT + IN + 30.0, at, inner - 30.0, line.len() as f32 * 20.0], text(line.clone(), Type::Body, Ink::Soft, false), None);
                at += line.len() as f32 * 20.0 + 16.0;
                if got {
                    lay.flow_at([LEFT + IN, at, inner, CHIP_H], Kind::Chip { word: "Got it!".into(), on: true }, Some(Hit::WelcomeGotIt(m.id)));
                }
                lay.gap(h + st::UNDER);
            }
            Some(Card::Timer { label, secs }) => {
                row(lay, "Timer", &format!("{label} \u{b7} {}", words::clock(*secs)), "", None);
                lay.gap(st::UNDER - st::GAP);
            }
            None => {}
        }
    }

    // ---------------------------------------------------------------- the plan

    fn plan(&self, f: &Typography) -> Page {
        let mut lay = Lay::new(st::BELOW, 800.0);
        name(&mut lay, "Workout Plan");
        head_back(&mut lay);
        let Some(p) = self.shown_plan() else {
            lay.gap(160.0);
            middle(&mut lay, f, Type::Body, Ink::Soft, "No workout yet. Ask your Trainer for one.");
            return lay.done();
        };
        head_right(&mut lay, "share", Hit::SharePlan);
        let glow = self.glow();
        let touches = self.plan_takes_touches();
        let secs = words::sections(&p.board);
        let (total, n, ex, (_, level)) = words::totals(&secs);
        para(&mut lay, f, Type::Title, Ink::Ink, &p.name);
        lay.gap(st::UNDER);
        let minutes = if total >= 60 { format!("{}min", (total + 30) / 60) } else { words::duration(total) };
        lay.flow(80.0, Kind::Stats(vec![(minutes, "Duration".into()), (n.to_string(), "Sections".into()), (ex.to_string(), "Exercises".into()), (level.into(), "Intensity".into())]), None);
        lay.gap(st::APART);
        let inner = WIDE - 2.0 * IN;
        for (k, s) in secs.iter().enumerate() {
            let y = lay.y;
            let open = !self.collapsed.contains(&s.id);
            lay.flow_at([LEFT, y, WIDE, ROW], Kind::Tile { glow }, Some(Hit::Section(s.id)));
            lay.flow_at([LEFT + IN - 4.0, y + (ROW - 32.0) / 2.0, 32.0, 32.0], Kind::Icon { icon: words::section_icon(&s.name), tone: Tone::Dark, on: false }, None);
            lay.flow_at([LEFT + IN + 38.0, y + 20.0, inner - 80.0, 22.0], text(vec![f.fit(style(Type::Title), &format!("{}. {}", k + 1, words::bare(&s.name)), inner - 80.0)], Type::Title, Ink::Ink, false), None);
            let count = format!("{} exercise{}", s.exercises.len(), if s.exercises.len() == 1 { "" } else { "s" });
            let line = match (s.rounds > 1, s.secs > 0) {
                (true, true) => format!("{} \u{b7} {count} \u{b7} {}", s.loops(), words::duration(s.secs)),
                (true, false) => format!("{} \u{b7} {count}", s.loops()),
                (false, true) => format!("{count} \u{b7} {}", words::duration(s.secs)),
                (false, false) => count,
            };
            lay.flow_at([LEFT + IN + 38.0, y + 46.0, inner - 80.0, 16.0], text(vec![line], Type::Small, Ink::Soft, false), None);
            lay.flow_at([LEFT + WIDE - IN - 24.0, y + ROW / 2.0 - 12.0, 24.0, 24.0], icon(if open { "chevron-down" } else { "chevron-right" }), None);
            lay.gap(ROW + st::GAP);
            if !open {
                lay.gap(st::UNDER);
                continue;
            }
            let t = p.board.tasks.get(&s.id);
            for (j, e) in s.exercises.iter().enumerate() {
                let y = lay.y;
                let per_row = 4usize;
                let boxes = if s.rounds > 1 { e.cells.len().div_ceil(per_row) } else { 1 };
                let h = 14.0 + 22.0 + 8.0 + 28.0 + 10.0 + boxes as f32 * (BOX_H + 6.0) + 8.0;
                lay.flow_at([LEFT + 12.0, y, WIDE - 12.0, h], Kind::Tile { glow: 0.0 }, None);
                let x = LEFT + 12.0 + IN;
                let room = WIDE - 12.0 - 2.0 * IN;
                lay.flow_at([x, y + 14.0, room, 22.0], text(vec![f.fit(style(Type::Title), &format!("{}. {}", j + 1, e.name), room)], Type::Title, Ink::Ink, false), None);
                let tag_end = pills(&mut lay, f, x, y + 46.0, &[(e.sort.tag().to_string(), if e.sort == Sort::Rest { Tone::Light } else { Tone::Green })]);
                let share = e.secs.map_or(0.0, |s| (s as f32 / 120.0).min(1.0));
                let dur = e.secs.map_or_else(|| "untimed".to_string(), words::duration);
                lay.flow_at([tag_end + 6.0, y + 44.0, 120.0, 28.0], Kind::Dial { share, words: dur }, None);
                let top = y + 44.0 + 28.0 + 10.0;
                let bw = (room - (per_row as f32 - 1.0) * 6.0) / per_row as f32;
                let task = t.map_or(0, |t| t.id);
                if s.rounds > 1 {
                    for (i, cell) in e.cells.iter().enumerate() {
                        let at = [x + (i % per_row) as f32 * (bw + 6.0), top + (i / per_row) as f32 * (BOX_H + 6.0), bw, BOX_H];
                        let hit = touches.then_some(Hit::SetBox(task, i as u32 + 1, e.step));
                        lay.flow_at(at, Kind::SetBox { word: format!("Set {}", i + 1), mark: mark(*cell) }, hit);
                    }
                } else {
                    let cell = e.cells.first().copied().unwrap_or(Cell::Todo);
                    let word = if cell == Cell::Done { "Completed" } else { "Mark Complete" };
                    let (iteration, step) = if s.rounds == 1 { (1, e.step) } else { (0, 0) };
                    lay.flow_at([x, top, room, BOX_H], Kind::SetBox { word: word.into(), mark: mark(cell) }, touches.then_some(Hit::SetBox(task, iteration, step)));
                }
                lay.gap(h + st::GAP);
            }
            lay.gap(st::UNDER);
        }
        lay.done()
    }

    fn overview(&self, f: &Typography) -> Page {
        let mut lay = Lay::new(st::BELOW, 800.0);
        name(&mut lay, "Today's Workout");
        head_back(&mut lay);
        let Some(p) = self.shown_plan() else {
            lay.gap(160.0);
            middle(&mut lay, f, Type::Body, Ink::Soft, "No workout planned today.");
            return lay.done();
        };
        head_right(&mut lay, "share", Hit::SharePlan);
        let glow = self.glow();
        let lines = wrap(f, Type::Huge, &p.name, MEASURE, 2);
        let h = lines.len() as f32 * line_h(Type::Huge);
        lay.flow_at([COLUMN, lay.y, MEASURE, h], text(lines, Type::Huge, Ink::Ink, true), None);
        lay.gap(h + st::APART);
        let inner = WIDE - 2.0 * IN;
        for s in words::sections(&p.board) {
            let y = lay.y;
            let h = 16.0 + 22.0 + 10.0 + s.exercises.len() as f32 * 24.0 + 12.0;
            lay.flow_at([LEFT, y, WIDE, h], Kind::Tile { glow }, None);
            let short = s.short();
            let sw = f.width(style(Type::Body), &short);
            lay.flow_at([LEFT + IN, y + 16.0, inner - sw - 12.0, 22.0], text(vec![f.fit(style(Type::Title), &words::bare(&s.name), inner - sw - 12.0)], Type::Title, Ink::Ink, false), None);
            lay.flow_at([LEFT + WIDE - IN - sw, y + 18.0, sw, 20.0], text(vec![short], Type::Body, Ink::Soft, false), None);
            for (i, e) in s.exercises.iter().enumerate() {
                let ey = y + 48.0 + i as f32 * 24.0;
                let d = e.secs.map(words::duration).unwrap_or_default();
                let dw = f.width(style(Type::Body), &d);
                // one small box per set (one for a simple task), ticked as the sets are marked
                let marks = e.cells.len() as f32 * (MARK + 4.0);
                let mut mx = LEFT + WIDE - IN - dw - if d.is_empty() { 0.0 } else { 8.0 } - marks + 4.0;
                let room = mx - LEFT - IN - 8.0;
                lay.flow_at([LEFT + IN, ey, room, 20.0], text(vec![f.fit(style(Type::Body), &e.name, room)], Type::Body, Ink::Ink, false), None);
                for cell in &e.cells {
                    lay.flow_at([mx, ey + 1.0, MARK, MARK], Kind::SetBox { word: String::new(), mark: mark(*cell) }, None);
                    mx += MARK + 4.0;
                }
                if !d.is_empty() {
                    lay.flow_at([LEFT + WIDE - IN - dw, ey, dw, 20.0], text(vec![d], Type::Body, Ink::Soft, false), None);
                }
            }
            lay.gap(h + st::UNDER);
        }
        lay.done()
    }

    // ---------------------------------------------------------------- the Fitness Profile

    fn profile(&self, f: &Typography) -> Page {
        let mut lay = Lay::new(st::BELOW, 800.0);
        name(&mut lay, "Fitness Profile");
        head_back(&mut lay);
        let secs = intake::sections(&self.data.state.intake);
        if secs.iter().all(|s| s.facts.is_empty()) {
            lay.gap(170.0);
            middle(&mut lay, f, Type::Title, Ink::Ink, "Start Your Intake");
            lay.gap(8.0);
            middle(&mut lay, f, Type::Body, Ink::Soft, "Tap \u{201c}Speak\u{201d} to share your fitness background.");
            return lay.done();
        }
        let filled = secs.iter().filter(|s| !s.facts.is_empty()).count();
        lay.group("Categories", &format!("{filled}/{} Complete", secs.len()));
        let inner = WIDE - 2.0 * IN;
        for s in &secs {
            let y = lay.y;
            let facts: Vec<(Vec<String>, bool)> = s.facts.iter().map(|(t, done)| (wrap(f, Type::Body, t, inner - 30.0, 4), *done)).collect();
            let body: f32 = if facts.is_empty() { 2.0 * 22.0 } else { facts.iter().map(|(l, _)| l.len() as f32 * 20.0 + 8.0).sum() };
            let h = 16.0 + 22.0 + 4.0 + 16.0 + 12.0 + body + 10.0;
            lay.flow_at([LEFT, y, WIDE, h], Kind::Tile { glow: 0.0 }, None);
            lay.flow_at([LEFT + IN, y + 22.0, 12.0, 12.0], Kind::Dot(words::section_colour(s.title)), None);
            lay.flow_at([LEFT + IN + 22.0, y + 16.0, inner - 22.0, 22.0], text(vec![f.fit(style(Type::Title), s.title, inner - 22.0)], Type::Title, Ink::Ink, false), None);
            lay.flow_at([LEFT + IN + 22.0, y + 42.0, inner, 16.0], text(vec![words::items(s.facts.len())], Type::Small, Ink::Soft, false), None);
            let mut at = y + 70.0;
            if facts.is_empty() {
                lay.flow_at([LEFT + IN, at + 4.0, inner * 0.8, 12.0], Kind::Skeleton, None);
                lay.flow_at([LEFT + IN, at + 26.0, inner * 0.55, 12.0], Kind::Skeleton, None);
            }
            for (lines, done) in facts {
                let lh = lines.len() as f32 * 20.0;
                lay.flow_at([LEFT + IN, at, 20.0, 20.0], Kind::Icon { icon: "check", tone: if done { Tone::Green } else { Tone::Light }, on: false }, None);
                lay.flow_at([LEFT + IN + 30.0, at, inner - 30.0, lh], text(lines, Type::Body, Ink::Ink, false), None);
                at += lh + 8.0;
            }
            lay.gap(h + st::UNDER);
        }
        lay.done()
    }

    // ---------------------------------------------------------------- chat

    fn chat(&self, f: &Typography) -> Page {
        let bottom = self.compose.top(FOOT) - 8.0 - BAND_OVER;
        let mut lay = Lay::new(st::BELOW, bottom);
        lay.page.window.1 = bottom;
        name_line(&mut lay, "Trainer", if self.typing.is_some() { "Thinking" } else { "" });
        head_back(&mut lay);
        head_right(&mut lay, "more", Hit::ChatMenu);
        let room = WIDE * 0.8;
        for m in &self.data.chat {
            match m.role {
                Role::Card => self.card(&mut lay, f, m, false),
                Role::User | Role::Coach => {
                    if m.text.trim().is_empty() {
                        continue;
                    }
                    let mine = m.role == Role::User;
                    let shown = if mine { m.text.clone() } else { words::plain(&m.text) };
                    let lines = wrap(f, Type::Body, &shown, room - 28.0, 80);
                    let w = lines.iter().map(|l| f.width(style(Type::Body), l)).fold(0.0f32, f32::max) + 28.0;
                    let h = 20.0 + lines.len() as f32 * 20.0;
                    let x = if mine { LEFT + WIDE - w } else { LEFT };
                    lay.flow_at([x, lay.y, w.min(room), h], Kind::Bubble { lines, mine }, None);
                    lay.gap(h + 8.0);
                }
            }
        }
        if let Some(t) = &self.typing {
            let y = lay.y;
            lay.flow_at([LEFT, y, 28.0, 28.0], Kind::Ring, None);
            lay.flow_at([LEFT + 38.0, y + 4.0, WIDE - 38.0, 20.0], text(vec![t.verbs.word()], Type::Body, Ink::Green, false), None);
            lay.gap(36.0);
            if let Some(last) = t.tools.last() {
                let mut seen: Vec<&str> = Vec::new();
                for n in &t.tools {
                    if !seen.contains(&words::tool_words(n)) {
                        seen.push(words::tool_words(n));
                    }
                }
                let _ = last;
                let list: Vec<(String, Tone)> = seen.iter().map(|w| (w.to_string(), Tone::Light)).collect();
                let y = lay.y;
                pills(&mut lay, f, LEFT + 38.0, y, &list);
                lay.gap(PILL_H + 8.0);
            }
        }
        if let Some(e) = &self.chat_error {
            para(&mut lay, f, Type::Body, Ink::Red, e);
            lay.gap(8.0);
        }
        // the quick actions, while nothing is typed and no call is on
        if self.typing.is_none() && self.compose.typed.is_empty() && !self.live.active() && !self.compose.up() {
            lay.gap(st::UNDER);
            let labels: Vec<String> = chat::QUICK_ACTIONS.iter().map(|(l, _)| l.to_string()).collect();
            lay.chips(&labels, 2, Hit::Quick, |_| false);
        }
        // the round key beside the field: send with words in it, else the call key
        if let Some(at) = self.compose.key_at(FOOT) {
            let (sign, hit) = if self.compose.typed.trim().is_empty() { ("wave", Hit::Call) } else { ("arrow-up", Hit::Send) };
            lay.fixed(at, Kind::Icon { icon: sign, tone: Tone::Dark, on: false }, Some(hit));
        }
        lay.done()
    }

    // ---------------------------------------------------------------- history

    fn history(&self, f: &Typography) -> Page {
        let c = self.clock();
        let mut lay = Lay::new(st::BELOW, 800.0);
        name(&mut lay, "Exercise History");
        head_back(&mut lay);
        if self.data.entries.is_empty() {
            lay.gap(180.0);
            middle(&mut lay, f, Type::Body, Ink::Soft, "No exercise data");
            return lay.done();
        }
        let mut days: Vec<(i64, Vec<&crate::entries::Entry>)> = Vec::new();
        let mut newest: Vec<&crate::entries::Entry> = self.data.entries.iter().collect();
        newest.sort_by(|a, b| b.at.cmp(&a.at));
        for e in newest {
            let d = c.day_of(e.at);
            match days.last_mut() {
                Some((day, list)) if *day == d => list.push(e),
                _ => days.push((d, vec![e])),
            }
        }
        let inner = WIDE - 2.0 * IN;
        for (day, list) in days {
            let kcal: f32 = list.iter().filter_map(|e| e.kcal).sum();
            lay.group(&words::day_title(&c, day), &if kcal > 0.0 { format!("{} calories", kcal.round() as i64) } else { String::new() });
            for e in list {
                let y = lay.y;
                let h = 14.0 + 20.0 + 6.0 + PILL_H + 14.0;
                lay.flow_at([LEFT, y, WIDE, h], Kind::Tile { glow: 0.0 }, None);
                lay.flow_at([LEFT + IN, y + 14.0, inner - 48.0, 20.0], text(vec![f.fit(style(Type::Body), &words::first_line(&e.text), inner - 48.0)], Type::Body, Ink::Ink, false), None);
                let mut list = vec![(c.hhmm_ampm(e.at), Tone::Light)];
                if let Some(k) = e.kcal.map(|k| k.round() as i64).filter(|k| *k > 0) {
                    list.push((format!("{k} calories"), Tone::Green));
                }
                if let Some(km) = e.km.filter(|k| *k > 0.0) {
                    list.push((format!("{} km", words::num(km)), Tone::Light));
                }
                if let Some(steps) = e.steps.filter(|s| *s > 0) {
                    list.push((format!("{steps} steps"), Tone::Light));
                }
                pills(&mut lay, f, LEFT + IN, y + 40.0, &list);
                lay.flow_at([LEFT + WIDE - IN - 40.0, y + (h - 40.0) / 2.0, 40.0, 40.0], icon("trash"), Some(Hit::DeleteEntry(e.id)));
                lay.gap(h + st::GAP);
            }
            lay.gap(st::APART - st::GAP);
        }
        lay.done()
    }

    // ---------------------------------------------------------------- celebration and share

    fn celebration(&self, f: &Typography) -> Page {
        let mut lay = Lay::new(800.0, 800.0);
        let Some(s) = &self.shown else { return lay.done() };
        let c = &s.c;
        lay.fixed([180.0 - 48.0, 110.0, 96.0, 96.0], Kind::Trophy, None);
        lay.fixed([COLUMN, 222.0, MEASURE, 16.0], text(vec!["Workout Complete!".into()], Type::Small, Ink::Green, true), None);
        let name = wrap(f, Type::Huge, &c.workout_name, MEASURE, 2);
        let nh = name.len() as f32 * line_h(Type::Huge);
        lay.fixed([COLUMN, 246.0, MEASURE, nh], text(name, Type::Huge, Ink::Ink, true), None);
        let msg = wrap(f, Type::Body, &c.motivational_message, MEASURE, 4);
        let mh = msg.len() as f32 * 20.0;
        lay.fixed([COLUMN, 256.0 + nh, MEASURE, mh], text(msg, Type::Body, Ink::Soft, true), None);
        let y = 290.0 + nh + mh;
        lay.fixed([LEFT, y, WIDE, 80.0], Kind::Stats(vec![(format!("{} min", c.duration_min), "Duration".into()), (format!("{} kcal", c.calories), "Calories".into()), (c.records.to_string(), "Personal Records".into())]), None);
        key(&mut lay, upper_key(), "Share Achievement", Tone::Light, Hit::ShareAchievement);
        key(&mut lay, foot_key(), "Done", Tone::Dark, Hit::Finish);
        lay.fixed([0.0, 0.0, 360.0, 800.0], Kind::Confetti { start: s.at }, None);
        lay.done()
    }

    fn share(&self, f: &Typography) -> Page {
        let mut lay = Lay::footed(st::BELOW, FOOT);
        name(&mut lay, "Share");
        head_back(&mut lay);
        let plan = self.shown_plan();
        let workout = self.share_workout && plan.is_some();
        let tabs: Vec<String> = if plan.is_some() { vec!["Achievement".into(), "Workout".into()] } else { vec!["Achievement".into()] };
        let n = tabs.len();
        lay.chips(&tabs, n, |i| Hit::ShareTab(i == 1), |i| (i == 1) == workout);
        lay.gap(st::APART - 8.0);
        let inner = WIDE - 2.0 * IN;
        let (title, name, lines) = match (workout, plan, &self.shown) {
            (true, Some(p), _) => (p.name.clone(), String::new(), words::workout_card_lines(&p.board, &self.share_on)),
            (_, _, Some(s)) => {
                let t = words::achievement_text(&s.c, &self.share_on);
                let mut body: Vec<String> = t.lines().skip(3).filter(|l| !l.trim().is_empty() && !l.starts_with("Tracked")).map(String::from).collect();
                body.iter_mut().for_each(|l| *l = l.chars().skip_while(|c| !c.is_ascii_alphabetic()).collect());
                (s.c.shareable_message.clone(), s.c.workout_name.clone(), body)
            }
            _ => (String::new(), String::new(), Vec::new()),
        };
        let title_lines = wrap(f, Type::Title, &title, inner, 3);
        let h = 20.0 + if workout { 0.0 } else { 64.0 } + title_lines.len() as f32 * 22.0 + 6.0 + if name.is_empty() { 0.0 } else { 22.0 } + 10.0 + lines.len() as f32 * 20.0 + 16.0 + 16.0 + 20.0;
        let y = lay.y;
        lay.flow_at([LEFT, y, WIDE, h], Kind::Tile { glow: 0.0 }, None);
        let mut at = y + 20.0;
        if !workout {
            lay.flow_at([180.0 - 28.0, at, 56.0, 56.0], Kind::Trophy, None);
            at += 64.0;
        }
        let th = title_lines.len() as f32 * 22.0;
        lay.flow_at([LEFT + IN, at, inner, th], text(title_lines, Type::Title, Ink::Ink, true), None);
        at += th + 6.0;
        if !name.is_empty() {
            lay.flow_at([LEFT + IN, at, inner, 20.0], text(vec![f.fit(style(Type::Body), &name, inner)], Type::Body, Ink::Soft, true), None);
            at += 22.0;
        }
        at += 10.0;
        let lh = lines.len() as f32 * 20.0;
        let lines: Vec<String> = lines.iter().map(|l| f.fit(style(Type::Body), l.trim_start(), inner)).collect();
        lay.flow_at([LEFT + IN, at, inner, lh], text(lines, Type::Body, Ink::Ink, true), None);
        at += lh + 16.0;
        lay.flow_at([LEFT + IN, at, inner, 16.0], text(vec!["Tracked with Violet".into()], Type::Small, Ink::Faint, true), None);
        lay.gap(h + st::APART);
        lay.group("Customize", "");
        let toggles: &[&str] = if workout { &words::WORKOUT_TOGGLES } else { &words::ACHIEVEMENT_TOGGLES };
        for (i, t) in toggles.iter().enumerate() {
            lay.flow(ROW_ONE, Kind::Switch { first: t.to_string(), second: String::new(), on: self.share_on.get(workout, i) }, Some(Hit::ShareToggle(i)));
            lay.gap(st::GAP);
        }
        key(&mut lay, foot_key(), "Copy Text", Tone::Dark, Hit::Copy);
        lay.done()
    }

    // ---------------------------------------------------------------- settings

    fn settings(&self, f: &Typography) -> Page {
        let mut lay = Lay::new(st::BELOW, 800.0);
        name(&mut lay, "Settings");
        head_back(&mut lay);
        row(&mut lay, "Choose Voice", words::voice_name(self.data.state.voice.as_deref()), "", Some(Hit::Voices));
        lay.gap(st::APART - st::GAP);
        lay.group("Call screen", "");
        let screen = self.data.state.call_screen;
        lay.chips(&["Violet".into(), "Trainer".into()], 2, Hit::CallScreen, |i| (i == 0) == (screen == CallScreen::Violet));
        lay.gap(st::APART);
        lay.group("Weights in", "");
        let units = self.data.state.profile.units;
        lay.chips(&["Pounds".into(), "Kilos".into()], 2, Hit::Units, |i| (i == 0) == (units == Units::Lb));
        lay.gap(st::APART);
        let filled = intake::sections(&self.data.state.intake).iter().filter(|s| !s.facts.is_empty()).count();
        if filled > 0 {
            row(&mut lay, "Fitness Profile", &format!("{filled}/6 Complete"), "", Some(Hit::OpenProfile));
        }
        let mem = self.data.state.memory.len();
        row(&mut lay, "Memory", &if mem == 0 { "Nothing saved yet".to_string() } else { format!("{mem} characters") }, "", Some(Hit::Memory));
        row(&mut lay, "Exercise History", "Everything you logged, by day", "", Some(Hit::OpenHistory));
        lay.gap(st::APART - st::GAP);
        lay.group("Your data", "");
        row(&mut lay, "Clear History", "Conversation and call transcripts", "", Some(Hit::ClearHistory));
        row(&mut lay, "Clear All Data", "Plans, history, profile, memory and chat", "", Some(Hit::ClearAll));
        lay.gap(st::APART - st::GAP);
        lay.group("About", "");
        para(
            &mut lay,
            f,
            Type::Body,
            Ink::Soft,
            "Trainer: fitness coaching and wellness support. Your coach talks with you live through Violet's Agent and the companion on your Mac. With Codex or Claude, what you say, your plan, your profile and Trainer's memory of you go to that model's maker; with Inkling nothing leaves your Mac. Your data stays on this phone.",
        );
        lay.done()
    }

    fn voices(&self, f: &Typography) -> Page {
        let mut lay = Lay::new(st::BELOW, 800.0);
        name(&mut lay, "Choose Voice");
        head_back(&mut lay);
        para(&mut lay, f, Type::Body, Ink::Soft, "Tap a voice to hear it and make it Trainer's.");
        lay.gap(st::UNDER);
        let chosen = self.data.state.voice.as_deref().unwrap_or(words::DEFAULT_VOICE);
        for (i, (shown, id)) in words::VOICES.iter().enumerate() {
            let end = if self.playing == Some(i) { "Playing..." } else if *id == chosen { "Selected" } else { "" };
            row(&mut lay, shown, &format!("({id})"), end, Some(Hit::Voice(i)));
        }
        if self.live.status == Status::Live {
            lay.gap(st::UNDER);
            para(&mut lay, f, Type::Body, Ink::Faint, "Choosing another voice starts the call again in it.");
        }
        lay.done()
    }

    fn memory(&self, f: &Typography) -> Page {
        let mut lay = Lay::footed(st::BELOW, FOOT);
        name(&mut lay, "Memory");
        head_back(&mut lay);
        let text = self.data.state.memory.text.trim();
        if text.is_empty() {
            para(&mut lay, f, Type::Body, Ink::Soft, "Nothing saved yet. Trainer keeps short notes here about your goals, what works for you and what to avoid.");
        } else {
            para(&mut lay, f, Type::Body, Ink::Ink, text);
        }
        key(&mut lay, foot_key(), "Clear Memory", Tone::Light, Hit::ClearMemory);
        lay.done()
    }

    // ---------------------------------------------------------------- sheets

    fn sheet_parts(&self, f: &Typography, sheet: &Sheet) -> Vec<Part> {
        match sheet {
            Sheet::Mic => sheet_of(
                f,
                "Microphone Access Required",
                "Please enable microphone access in Settings to use voice calls.",
                &[("Open Settings", Tone::Dark, Hit::OpenSettings), ("Cancel", Tone::Light, Hit::Cancel)],
            ),
            Sheet::Failed { reason } => sheet_of(
                f,
                "The call could not start",
                &format!("{reason}\n\nThe scripted coach can take you through today's plan by touch."),
                &[("Use Scripted Coach", Tone::Dark, Hit::Scripted), ("Try Again", Tone::Light, Hit::TryAgain), ("Cancel", Tone::Light, Hit::Cancel)],
            ),
            Sheet::Confirm(Confirm::History) => sheet_of(
                f,
                "Clear History",
                "Are you sure you want to clear all Trainer conversation history? This cannot be undone.",
                &[("Clear History", Tone::Red, Hit::Confirm), ("Cancel", Tone::Light, Hit::Cancel)],
            ),
            Sheet::Confirm(Confirm::All) => sheet_of(
                f,
                "Clear All Data",
                "Are you sure you want to clear all Trainer data? Your plans, exercise history, Fitness Profile, memory and conversations are removed. This cannot be undone.",
                &[("Clear All Data", Tone::Red, Hit::Confirm), ("Cancel", Tone::Light, Hit::Cancel)],
            ),
            Sheet::Confirm(Confirm::Memory) => sheet_of(
                f,
                "Clear Memory",
                "Are you sure you want Trainer to forget what it remembers about you? This cannot be undone.",
                &[("Clear Memory", Tone::Red, Hit::Confirm), ("Cancel", Tone::Light, Hit::Cancel)],
            ),
            Sheet::PlanText => {
                let text = self.shown_plan().map(|p| words::plan_text(&p.name, &p.board)).unwrap_or_default();
                let body: String = text.lines().skip(2).collect::<Vec<_>>().join("\n");
                sheet_of(f, "Share Workout", &body, &[("Copy", Tone::Dark, Hit::Copy), ("Done", Tone::Light, Hit::Cancel)])
            }
            Sheet::ChatMenu => sheet_of(f, "Trainer", "", &[("Clear History", Tone::Red, Hit::Confirm), ("Cancel", Tone::Light, Hit::Cancel)]),
        }
    }
}

fn mark(c: Cell) -> Mark {
    match c {
        Cell::Todo => Mark::Open,
        Cell::Done => Mark::Done,
        Cell::Skipped => Mark::Skipped,
    }
}

/// Inside a sheet: from 16 in.
const IN_SHEET: f32 = 2.0 * st::POP_IN;
const SHEET_W: f32 = 360.0 - 2.0 * IN_SHEET;

/// A sheet over the foot: its title, words and keys.
fn sheet_of(f: &Typography, title: &str, body: &str, keys: &[(&str, Tone, Hit)]) -> Vec<Part> {
    let body = wrap(f, Type::Body, body, SHEET_W - 16.0, 16);
    let body_h = body.len() as f32 * 20.0;
    let h = 28.0 + 22.0 + if body.is_empty() { 0.0 } else { 12.0 + body_h } + 24.0 + keys.len() as f32 * (st::KEY_H + st::GAP) + st::POP_IN;
    let top = 800.0 - st::POP_IN - h;
    let mut parts = vec![Part { at: [st::POP_IN, top, 360.0 - 2.0 * st::POP_IN, h], kind: Kind::Sheet, hit: None, scrolls: false }];
    let mut push = |at, kind, hit| parts.push(Part { at, kind, hit, scrolls: false });
    push([IN_SHEET, top + 28.0, SHEET_W, 22.0], text(vec![f.fit(style(Type::Title), title, SHEET_W)], Type::Title, Ink::Ink, true), None);
    let mut y = top + 50.0;
    if !body.is_empty() {
        push([IN_SHEET + 8.0, y + 12.0, SHEET_W - 16.0, body_h], text(body, Type::Body, Ink::Soft, true), None);
        y += 12.0 + body_h;
    }
    y += 24.0;
    for (word, tone, hit) in keys {
        push([IN_SHEET, y, SHEET_W, st::KEY_H], Kind::Key { word: word.to_string(), tone: *tone, ring: false }, Some(*hit));
        y += st::KEY_H + st::GAP;
    }
    parts
}
