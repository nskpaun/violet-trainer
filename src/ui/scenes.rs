//! Previews: every screen and state with data made by hand, so each can be
//! looked at on the Mac without a phone, the Agent or a workout
//! (`TRAINER_SCENE=<name>`). The clock stands still in them, no call
//! connects and nothing reaches a model; their files are in a folder of
//! their own under the system's temporary folder.
use super::{App, Asker, Confirm, Screen, Sheet, Shown};
use crate::clock::Clock;
use crate::data::{self, Card, Celebration, Data, Role};
use crate::engine::{intake, Board};
use crate::entries::Source;
use crate::live::{CoachLink, Connector, Status};
use crate::personas::Persona;
use crate::storage::Store;
use crate::timer::Timers;
use crate::tools::{self, Ctx, Tally};
use std::sync::Arc;
use std::time::Duration;
use violet::agent::{Error, Event, Nudge, Phase, SessionConfig, Tool};

/// The scenes there are. A name ending in `-end` is the same scene scrolled as far as it goes.
pub const ALL: [&str; 34] = [
    "today-new",
    "today",
    "today-end",
    "today-connecting",
    "call-connecting",
    "call-empty",
    "call-intake",
    "call-cards",
    "call-cards-end",
    "call-timer",
    "call-paused",
    "call-scripted",
    "call-failed",
    "call-mic",
    "call-notice",
    "plan",
    "plan-end",
    "plan-text",
    "overview",
    "profile-empty",
    "profile",
    "chat-new",
    "chat",
    "chat-typing",
    "history",
    "history-empty",
    "celebration",
    "share",
    "share-workout",
    "settings",
    "voices",
    "memory",
    "clear-history",
    "clear-all",
];

/// A link that hears nothing and says nothing: a preview's call.
struct Quiet;

impl CoachLink for Quiet {
    fn poll(&mut self) -> Option<Event> {
        None
    }
    fn wait(&mut self, _: Duration) -> Option<Event> {
        None
    }
    fn tool_result(&mut self, _: &str, _: &str, _: bool) {}
    fn nudge(&mut self, _: &Nudge) {}
    fn cancel_nudge(&mut self, _: &str) {}
    fn context(&mut self, _: &str) {}
    fn instructions(&mut self, _: &str, _: &[Tool], _: Option<&str>, _: &str) {}
    fn mute(&mut self, _: bool) {}
    fn interrupt(&mut self) {}
    fn end(&mut self) {}
    fn show(&mut self, _: &violet::agent::Show) {}
}

pub struct Nowhere;

impl Connector for Nowhere {
    fn start(&mut self, _: &SessionConfig) -> Result<Box<dyn CoachLink>, Error> {
        Ok(Box::new(Quiet))
    }
}

/// 2027-01-01 09:05 in Los Angeles.
pub fn clock() -> Clock {
    let ms = (violet::time::days_from_civil(2027, 1, 1) * 86_400 + 17 * 3600 + 5 * 60) * 1000;
    Clock::at(ms, "PST8PDT,M3.2.0,M11.1.0", "Los Angeles")
}

fn offline() -> Asker {
    Arc::new(|_| Err(Error { code: "offline".into(), message: String::new() }))
}

/// A fresh folder for a scene.
fn data(tag: &str, c: &Clock) -> Data {
    let dir = std::env::temp_dir().join(format!("trainer-scene-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut store = Store::open(dir);
    store.sync = false;
    Data::open(store, c)
}

/// The Fitness Profile, filled in.
fn finished(d: &mut Data) {
    let facts: [&[&str]; 6] = [
        &["Age: 34", "Height: 5'10\"", "Weight: 172 lb"],
        &["Build strength, mainly legs and back", "Lose about 8 lb by spring"],
        &["Intermediate, lifting on and off for 4 years", "3 days a week now, full body"],
        &["Left knee: old meniscus tear, no deep lunges"],
        &["45 minutes before work, 6:30 am"],
        &["Home gym: dumbbells to 50 lb, bench, pull-up bar"],
    ];
    for (i, f) in facts.iter().enumerate() {
        intake::prefill(&mut d.state.intake, i as u32 + 1, &f.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    }
    d.state.profile.name = "Sam".into();
    d.state.profile.weight_lb = Some(172.0);
    d.save_state();
}

fn partial(d: &mut Data) {
    intake::prefill(&mut d.state.intake, 2, &["Build strength, mainly legs and back".into()]);
    intake::prefill(&mut d.state.intake, 4, &["Left knee: old meniscus tear, no deep lunges".into()]);
    d.save_state();
}

/// Today's plan, some of it done.
fn plan(d: &mut Data, c: &Clock) -> String {
    let mut b = Board::default();
    for cmd in [
        r#"add "Warm-up" --steps "Jumping jacks [60s]" "Bodyweight squats [45s]" "Arm circles [30s]""#,
        r#"add "Goblet Squat 3x10" --loop 3"#,
        r#"add "Strength Circuit" --steps "Push-ups x12 [40s]" "DB Row x10/side [40s]" "Rest [30s]" --loop 3"#,
        r#"add "Plank [45s]" --loop 2"#,
        r#"add "Cooldown stretch [120s]""#,
    ] {
        b.run(cmd).expect("a plan");
    }
    for done in ["done 1", "done 2.i1", "done 2.i2", "skip 2.i3"] {
        b.run(done).expect("marks");
    }
    d.add_plan("Legs and a Strong Back", b, c)
}

fn log(d: &mut Data, c: &Clock, text: &str, label: &str, at: i64, plan: Option<String>) -> u64 {
    let (mut timers, mut tally) = (Timers::default(), Tally::default());
    let c = c.with_ms(at);
    let mut cx = Ctx { data: d, clock: &c, timers: &mut timers, tally: &mut tally };
    tools::log(&mut cx, text, label, label, plan, None, Source::Coach)
}

/// A call that is up, started `ago` ms before now.
fn live(a: &mut App, persona: Persona, plan: Option<String>, ago: i64) {
    let now = a.now();
    a.live.status = Status::Live;
    a.live.phase = Phase::Listening;
    a.live.persona = persona;
    a.live.backend = "codex".into();
    a.data.state.live = Some(data::Live { persona, plan, started: now - ago, screen: Default::default() });
}

fn celebration() -> Celebration {
    Celebration {
        workout_name: "Legs and a Strong Back".into(),
        motivational_message: "You nailed it! Every squat set at a new weight, and that plank never broke.".into(),
        shareable_message: "Just crushed a tough leg day!".into(),
        duration_min: 41,
        calories: 286,
        exercises: 9,
        records: 2,
    }
}

/// The app showing scene `name` (an unknown one shows Today).
pub fn app(name: &str) -> App {
    if let Some(base) = name.strip_suffix("-end") {
        let mut a = app(base);
        a.stick = true;
        return a;
    }
    let c = clock();
    let mut d = data(name, &c);
    let now = c.utc_ms;
    let history = |d: &mut Data| {
        let yesterday = now - 86_400_000;
        log(d, &c, "30 minute easy run", "30 min Run", yesterday - 3_600_000, None);
        log(d, &c, "Goblet squats 3x10 at 40 lb", "30 Squats", yesterday, None);
        log(d, &c, "Plank 3 x 45 seconds", "45s Plank", now - 3 * 86_400_000, None);
    };
    match name {
        "today-new" => {}
        "today" | "today-connecting" => {
            finished(&mut d);
            plan(&mut d, &c);
            history(&mut d);
            d.add_message(Role::User, "Can we do legs today? My back is a bit tight.", false, None, now - 7_200_000);
            d.add_message(Role::Coach, chat::CHECK_IN, false, None, now - 600_000);
            d.state.unread = 1;
        }
        "call-connecting" => finished(&mut d),
        "call-empty" | "call-intake" => {
            if name == "call-intake" {
                partial(&mut d);
            } else {
                finished(&mut d);
            }
        }
        "call-cards" | "call-timer" | "call-paused" | "call-scripted" | "call-notice" | "call-failed" | "call-mic" => {
            finished(&mut d);
            let id = plan(&mut d, &c);
            d.add_message(Role::Card, "", true, Some(Card::Welcome), now - 900_000);
            log(&mut d, &c, "Jumping jacks 60 seconds", "60s Jumping Jacks", now - 800_000, Some(id.clone()));
            log(&mut d, &c, "Goblet squat 10 reps at 40 lb", "10 Goblet Squat", now - 500_000, Some(id.clone()));
            log(&mut d, &c, "Goblet squat 10 reps at 45 lb", "10 Goblet Squat", now - 300_000, Some(id));
        }
        "plan" | "plan-text" | "overview" | "share-workout" => {
            finished(&mut d);
            plan(&mut d, &c);
        }
        "profile" => partial(&mut d),
        "chat" | "chat-typing" => {
            finished(&mut d);
            d.add_message(Role::Coach, "Hi Sam \u{2014} I'm your Violet Trainer. Tap **Start Workout** to train live.", false, None, now - 86_400_000);
            d.add_message(Role::User, "Can we do legs today? My back is a bit tight.", false, None, now - 7_200_000);
            let id = plan(&mut d, &c);
            let _ = id;
            d.add_message(Role::Coach, "## Legs and a Strong Back\nI kept the deadlifts out for your back. Goblet squats lead, then a push-pull circuit.\n- **Warm-up** 2 min\n- **Goblet Squat** 3x10", false, None, now - 7_100_000);
            log(&mut d, &c, "Goblet squat 10 reps at 40 lb", "10 Goblet Squat", now - 3_600_000, None);
            d.add_message(Role::User, "Done with the squats, that felt heavy.", true, None, now - 3_500_000);
            d.add_message(Role::Coach, "Great work. Shake it out, then push-ups.", true, None, now - 3_490_000);
            d.add_message(Role::Card, "", true, Some(Card::Celebration(celebration())), now - 1_800_000);
        }
        "history" => history(&mut d),
        "celebration" | "share" => {
            finished(&mut d);
            d.add_message(Role::Card, "", true, Some(Card::Celebration(celebration())), now);
        }
        "settings" | "voices" | "memory" | "clear-history" | "clear-all" => {
            finished(&mut d);
            d.state.memory.write("Sam trains at 6:30 am at home. Left knee: no deep lunges. Prefers short rests. Goblet squat is at 45 lb for 10.", "2026-12-30");
            d.save_state();
        }
        _ => {}
    }
    let mut a = App::new(d, Box::new(Nowhere), offline(), c.clone());
    a.still = Some(now);
    let plan_id = a.data.today_plan(&c).map(|p| p.id.clone());
    match name {
        "today" => {}
        "today-connecting" => a.live.status = Status::Connecting { since: now },
        "call-connecting" => {
            a.live.status = Status::Connecting { since: now };
            a.screen = Screen::Call;
        }
        "call-empty" => {
            live(&mut a, Persona::Planner, None, 60_000);
            a.screen = Screen::Call;
        }
        "call-intake" => {
            live(&mut a, Persona::Intake, None, 60_000);
            a.live.phase = Phase::Speaking;
            a.screen = Screen::Call;
        }
        "call-cards" => {
            live(&mut a, Persona::Coach, plan_id, 1_000_000);
            a.live.phase = Phase::Speaking;
            a.screen = Screen::Call;
        }
        "call-timer" | "call-paused" => {
            live(&mut a, Persona::Coach, plan_id, 1_000_000);
            a.live.timers.start("Plank", "hold the plank", 45.0, now - 14_000);
            if name == "call-paused" {
                a.live.timers.pause(now);
            } else {
                a.live.phase = Phase::User;
            }
            a.screen = Screen::Call;
        }
        "call-scripted" => {
            live(&mut a, Persona::Coach, plan_id, 1_000_000);
            a.live.status = Status::Rejoining { at: now + 5_000 };
            a.cue = Some("Goblet squat, set 3. Chest up, sit between your heels.".into());
            a.screen = Screen::Call;
        }
        "call-notice" => {
            live(&mut a, Persona::Coach, plan_id, 1_000_000);
            a.live.status = Status::Lost { since: now };
            a.notice = Some(("Lost the connection to your Mac. Your timers and log are kept; tap Done or Skip until the call is back.".into(), now + 6_000));
            a.screen = Screen::Call;
        }
        "call-failed" => {
            a.live.status = Status::Failed;
            a.sheet = Some(Sheet::Failed { reason: "No connection to your Mac".into() });
            a.screen = Screen::Call;
        }
        "call-mic" => {
            a.sheet = Some(Sheet::Mic);
            a.screen = Screen::Call;
        }
        "plan" => a.screen = Screen::Plan,
        "plan-text" => {
            a.screen = Screen::Plan;
            a.sheet = Some(Sheet::PlanText);
        }
        "overview" => a.screen = Screen::Overview,
        "profile-empty" | "profile" => a.screen = Screen::Profile,
        "chat-new" => {
            a.screen = Screen::Chat;
            crate::chat::open(&mut a.data, &c);
        }
        "chat" => a.screen = Screen::Chat,
        "chat-typing" => {
            a.screen = Screen::Chat;
            let (turn, _) = crate::chat::Turn::new(&mut a.data, &c, "What should I eat after?");
            let (_tx, rx) = std::sync::mpsc::channel();
            std::mem::forget(_tx);
            let mut verbs = super::words::Verbs::new(3);
            verbs.turn();
            a.typing = Some(super::Typing { turn, rx, verbs, turned: now, tools: vec![tools::READ_WORKOUTS.into(), tools::RECENT_ENTRIES.into()] });
        }
        "history" | "history-empty" => a.screen = Screen::History,
        "celebration" | "share" => {
            let msg = a.data.chat.iter().rev().find(|m| matches!(m.card, Some(Card::Celebration(_)))).map_or(0, |m| m.id);
            // (the confetti is half way down)
            a.shown = Some(Shown { msg, c: celebration(), at: now as f64 / 1000.0 - 1.6 });
            a.screen = if name == "share" { Screen::Share } else { Screen::Celebration };
        }
        "share-workout" => {
            a.shown = Some(Shown { msg: 0, c: celebration(), at: 0.0 });
            a.share_workout = true;
            a.screen = Screen::Share;
        }
        "settings" => a.screen = Screen::Settings,
        "voices" => {
            a.screen = Screen::Voices;
            a.playing = Some(1);
        }
        "memory" => a.screen = Screen::Memory,
        "clear-history" => {
            a.screen = Screen::Settings;
            a.sheet = Some(Sheet::Confirm(Confirm::History));
        }
        "clear-all" => {
            a.screen = Screen::Settings;
            a.sheet = Some(Sheet::Confirm(Confirm::All));
        }
        "today-new" => {}
        _ => eprintln!("trainer: no scene {name}; there are {}", ALL.join(", ")),
    }
    a.stick = matches!(a.screen, Screen::Chat | Screen::Call) || name.ends_with("-end");
    a
}

use crate::chat;

#[cfg(test)]
mod tests {
    use super::*;
    use violet::faceplate::{kit::shots, Typography};

    /// Every scene lays out and draws, every target stays on the glass; with
    /// SHOTS=dir each is kept as a picture.
    #[test]
    fn every_scene_draws() {
        let f = Typography::load();
        shots::wear(&[]);
        for name in ALL {
            let mut app = app(name);
            let mut cv = violet::Canvas::new(violet::W, violet::H);
            let all = cv.bounds();
            app.draw(&mut cv, &f, all);
            let page = app.page(&f);
            assert!(!page.parts.is_empty(), "{name} has something on it");
            for p in page.parts.iter().chain(&page.sheet) {
                let [x, y, w, h] = p.at;
                assert!(x >= -0.5 && x + w <= 360.5 && (p.scrolls || y + h <= 800.5), "{name}: {:?} stays on the glass at {:?}", p.kind, p.at);
            }
            shots::keep(&format!("trainer-{name}"), &cv);
        }
    }
}
